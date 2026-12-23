use crate::{
    application::{health, portal, provider, storage},
    config::{save, ProviderConfig, StorageRoots},
    domain::{
        analytics::{TopApplicationDto, UsageStatsDto},
        provider::{ProviderDescriptor, ProviderGrantRequest},
        time::now_millis,
    },
    error::{AppError, CommandResult, PortalError},
    infrastructure::portal_http::{ReqwestPortalHttp, DOC_TIMEOUT},
    state::AppState,
};
use serde_json::Value;
use sqlx::Row;

pub async fn system_health(state: &AppState) -> CommandResult<health::HealthDto> {
    health::from_state(state).await.map_err(Into::into)
}

pub async fn storage_get_roots(state: &AppState) -> CommandResult<StorageRoots> {
    Ok(state.config.read().await.storage.clone())
}

pub async fn storage_set_roots(state: &AppState, roots: StorageRoots) -> CommandResult<()> {
    let mut config = state.config.write().await;
    storage::set_roots(&state.pool, &state.config_path, &mut config, roots)
        .await
        .map_err(Into::into)
}

pub async fn analytics_usage_stats(state: &AppState) -> CommandResult<UsageStatsDto> {
    let (launches, active_ms): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(launch_count), 0), COALESCE(SUM(active_duration_ms), 0) \
         FROM usage_daily_stats WHERE day >= date('now', '-30 days')",
    )
    .fetch_one(&state.pool)
    .await
    .map_err(AppError::from)?;

    let rows = sqlx::query(
        "SELECT application_id, SUM(launch_count) AS launches, MAX(score) AS score \
         FROM usage_daily_stats WHERE day >= date('now', '-30 days') \
         GROUP BY application_id ORDER BY score DESC LIMIT 10",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    let top = rows
        .iter()
        .map(|row| TopApplicationDto {
            application_id: row.get("application_id"),
            launches: row.get("launches"),
            score: row.get("score"),
        })
        .collect();

    Ok(UsageStatsDto {
        tracking_enabled: state.config.read().await.privacy.usage_tracking,
        launches_30d: launches,
        active_minutes_30d: active_ms / 60_000,
        top_applications: top,
    })
}

pub async fn analytics_set_tracking(state: &AppState, enabled: bool) -> CommandResult<()> {
    let mut config = state.config.write().await;
    config.privacy.usage_tracking = enabled;
    save(&state.config_path, &config)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// M3 — Provider framework, adoption & local version check
// ---------------------------------------------------------------------------

pub async fn provider_list(state: &AppState) -> CommandResult<Vec<ProviderDescriptor>> {
    provider::list_providers(&state.pool)
        .await
        .map_err(Into::into)
}

pub async fn provider_get_config(state: &AppState) -> CommandResult<ProviderConfig> {
    Ok(state.config.read().await.provider.clone())
}

pub async fn provider_set_grant(
    state: &AppState,
    request: ProviderGrantRequest,
) -> CommandResult<()> {
    provider::set_grant(&state.pool, request)
        .await
        .map_err(Into::into)
}

pub async fn provider_revoke_grants(state: &AppState, provider_id: String) -> CommandResult<()> {
    provider::revoke_grants(&state.pool, &provider_id)
        .await
        .map_err(Into::into)
}

pub async fn provider_validate_manifest(state: &AppState, manifest: Value) -> CommandResult<()> {
    let config = state.config.read().await.provider.clone();
    crate::infrastructure::provider::manifest::validate_manifest(
        &manifest,
        &config.allowlist,
        config.allow_file_url_manifest,
    )
    .map_err(Into::into)
}

async fn portal_host(state: &AppState) -> portal::WindowsHost {
    portal::WindowsHost {
        pool: state.pool.clone(),
        config: state.config.read().await.provider.clone(),
    }
}

async fn portal_view(state: &AppState) -> CommandResult<portal::PortalView> {
    let root = portal::root_key()?;
    let host = portal_host(state).await;
    let mut view = portal::view(
        &state.pool,
        &root,
        chrono::Utc::now(),
        &host,
        &state.portal_latest,
    )
    .await?;
    // Lỗi lưu thông báo không được làm hỏng danh sách app.
    match portal::sync_notifications(&state.pool, &view, now_millis()).await {
        Ok(list) => view.notifications = list,
        Err(e) => tracing::warn!(code = e.code(), "notification sync failed"),
    }
    Ok(view)
}

/// Đánh dấu đã đọc các cặp (id sản phẩm, phiên bản).
pub async fn notifications_mark_read(
    state: &AppState,
    keys: Vec<(String, String)>,
) -> CommandResult<()> {
    Ok(portal::mark_notifications_read(&state.pool, &keys, now_millis()).await?)
}

pub async fn portal_status(state: &AppState) -> CommandResult<portal::PortalView> {
    portal_view(state).await
}

pub async fn portal_login(
    state: &AppState,
    account_id: String,
    password: String,
) -> CommandResult<portal::PortalView> {
    let root = portal::root_key()?;
    let http = ReqwestPortalHttp::new(DOC_TIMEOUT).map_err(AppError::from)?;
    let now = chrono::Utc::now();
    portal::login(&state.pool, &http, &root, &account_id, &password, now).await?;
    portal::publish(&state.pool, &http, &root, &state.portal_appdata()?, now).await;
    portal::refresh_latest(&state.pool, &http, &root, &state.portal_latest).await?;
    portal_view(state).await
}

/// Kích hoạt tài khoản bằng key quản trị viên cấp, đặt mật khẩu mới, rồi vào như đăng nhập.
pub async fn portal_activate(
    state: &AppState,
    account_id: String,
    key: String,
    password: String,
) -> CommandResult<portal::PortalView> {
    let root = portal::root_key()?;
    let http = ReqwestPortalHttp::new(DOC_TIMEOUT).map_err(AppError::from)?;
    let now = chrono::Utc::now();
    portal::activate(&state.pool, &http, &root, &account_id, &key, &password, now).await?;
    portal::publish(&state.pool, &http, &root, &state.portal_appdata()?, now).await;
    portal::refresh_latest(&state.pool, &http, &root, &state.portal_latest).await?;
    portal_view(state).await
}

/// Xóa phiên PSH và đăng xuất các app: báo `psh-portal.signout` vào hộp thư của chúng (CR-039).
pub async fn portal_logout(state: &AppState) -> CommandResult<portal::PortalView> {
    let root = portal::root_key()?;
    portal::revoke_delivered(&state.pool, &root, &state.portal_appdata()?).await?;
    portal::logout(&state.pool).await?;
    portal_view(state).await
}

pub async fn portal_refresh(state: &AppState) -> CommandResult<portal::PortalView> {
    let root = portal::root_key()?;
    let http = ReqwestPortalHttp::new(DOC_TIMEOUT).map_err(AppError::from)?;
    let result = portal::sync(&state.pool, &http, &root, &state.portal_appdata()?).await;
    // Mất mạng hoặc chưa đăng nhập không phải lỗi hiển thị: giữ phiên + danh mục đã lưu,
    // vẫn tải manifest để danh mục có nút Cài. Các lỗi khác báo lên UI.
    match result {
        Ok(())
        | Err(AppError::Portal(PortalError::NetworkUnavailable | PortalError::SignedOut)) => {}
        Err(e) => return Err(e.into()),
    }
    portal::refresh_latest(&state.pool, &http, &root, &state.portal_latest).await?;
    portal_view(state).await
}

/// Cài mới hoặc cập nhật app từ manifest ký (tải → SHA-256 → Authenticode → `/S` → kiểm bản đã cài).
pub async fn portal_install(
    state: &AppState,
    product_id: String,
) -> CommandResult<portal::PortalView> {
    let root = portal::root_key()?;
    let http = ReqwestPortalHttp::new(portal::INSTALL_DOWNLOAD_TIMEOUT).map_err(AppError::from)?;
    let host = portal_host(state).await;
    let storage = state.config.read().await.storage.clone();
    let now = chrono::Utc::now();
    portal::install(
        &state.pool,
        &http,
        &host,
        &root,
        &product_id,
        &storage.apps,
        &storage.downloads.join("staging"),
        &state.portal_appdata()?,
        now,
    )
    .await?;
    portal::refresh_latest(&state.pool, &http, &root, &state.portal_latest).await?;
    portal_view(state).await
}

/// Tải, kiểm và chạy bộ cài Hub; `Ok` thì giao diện phải thoát Hub để bộ cài ghi được tệp.
pub async fn portal_update_hub(state: &AppState) -> CommandResult<()> {
    let root = portal::root_key()?;
    let http = ReqwestPortalHttp::new(portal::INSTALL_DOWNLOAD_TIMEOUT).map_err(AppError::from)?;
    let host = portal_host(state).await;
    let staging = state.config.read().await.storage.downloads.join("staging");
    Ok(portal::update_hub(&state.pool, &http, &host, &root, &staging).await?)
}

/// Gỡ app đã cài bằng bộ gỡ của nó (không cần phiên), rồi trả danh sách mới.
pub async fn portal_uninstall(
    state: &AppState,
    product_id: String,
) -> CommandResult<portal::PortalView> {
    let root = portal::root_key()?;
    let host = portal_host(state).await;
    portal::uninstall(&state.pool, &host, &root, &product_id).await?;
    portal_view(state).await
}

/// Mở app đã cài. Giao lại vé đang có trước (app mới cài từ ngoài Hub, hoặc app đã xóa vé),
/// để app mở ra là vào luôn; lỗi giao vé không chặn việc mở.
pub async fn portal_open(state: &AppState, product_id: String) -> CommandResult<()> {
    let root = portal::root_key()?;
    if let Err(e) = portal::deliver_from_store(
        &state.pool,
        &root,
        &state.portal_appdata()?,
        chrono::Utc::now(),
    )
    .await
    {
        tracing::warn!(code = e.code(), "portal ticket delivery before open failed");
    }
    let host = portal_host(state).await;
    Ok(portal::open(&state.pool, &host, &root, &product_id).await?)
}

fn worker_http() -> CommandResult<ReqwestPortalHttp> {
    Ok(ReqwestPortalHttp::new(DOC_TIMEOUT).map_err(AppError::from)?)
}

pub async fn admin_accounts(state: &AppState) -> CommandResult<Vec<portal::admin::AdminAccount>> {
    Ok(portal::admin::list_accounts(&state.pool, &worker_http()?).await?)
}

pub async fn admin_create_account(
    state: &AppState,
    id: String,
    display_name: String,
    password: Option<String>,
    permissions: Vec<String>,
) -> CommandResult<Option<portal::admin::Activation>> {
    Ok(portal::admin::create_account(
        &state.pool,
        &worker_http()?,
        &id,
        &display_name,
        password.as_deref(),
        &permissions,
    )
    .await?)
}

pub async fn admin_update_account(
    state: &AppState,
    id: String,
    change: serde_json::Value,
) -> CommandResult<()> {
    Ok(portal::admin::update_account(&state.pool, &worker_http()?, &id, change).await?)
}

pub async fn admin_new_key(
    state: &AppState,
    id: String,
) -> CommandResult<portal::admin::Activation> {
    Ok(portal::admin::new_activation_key(&state.pool, &worker_http()?, &id).await?)
}

pub async fn admin_permission_choices(
    state: &AppState,
    owner: bool,
) -> CommandResult<(
    Vec<portal::admin::PermChoice>,
    Vec<portal::admin::RoleChoice>,
)> {
    Ok(portal::admin::permission_choices(&state.pool, &portal::root_key()?, owner).await?)
}

pub async fn admin_products(state: &AppState) -> CommandResult<Vec<portal::admin::AdminProduct>> {
    Ok(portal::admin::list_products(&state.pool, &worker_http()?).await?)
}

/// Nơi lưu khóa riêng phát hành tạo trong Hub: `%USERPROFILE%\PortableHub\release-keys`.
fn release_key_dir() -> CommandResult<std::path::PathBuf> {
    Ok(dirs::home_dir()
        .ok_or_else(|| AppError::Config("không xác định được thư mục người dùng".into()))?
        .join("PortableHub")
        .join("release-keys"))
}

/// Lưu sản phẩm. `new_key` (luôn đúng khi thêm mới): tạo khóa phát hành trên máy này và gửi
/// khóa công khai; trả đường dẫn tệp khóa riêng. Lưu lên Worker lỗi thì tệp khóa vẫn còn, vô hại.
pub async fn admin_save_product(
    state: &AppState,
    mut product: license_format::Product,
    create: bool,
    new_key: bool,
) -> CommandResult<Option<String>> {
    let key_path = if create || new_key {
        let (public, path) =
            portal::admin::generate_release_key(&release_key_dir()?, product.id.as_str())?;
        product.release_key = public;
        Some(path.to_string_lossy().into_owned())
    } else {
        None
    };
    portal::admin::save_product(&state.pool, &worker_http()?, &product, create, new_key).await?;
    Ok(key_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn state() -> (AppState, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("t.db");
        let pool = crate::infrastructure::database::init_pool(&db)
            .await
            .unwrap();
        let state = AppState::new(pool, Default::default(), dir.path().join("c.toml"), db);
        (state, dir)
    }

    #[tokio::test]
    async fn portal_view_lists_notifications_and_mark_read_is_stored() {
        let (state, _dir) = state().await;
        let offered = portal::PortalView {
            hub_update: Some(portal::HubUpdate {
                version: "99.0.0".into(),
                portable: false,
            }),
            ..Default::default()
        };
        portal::sync_notifications(&state.pool, &offered, 1)
            .await
            .unwrap();
        let read =
            |v: portal::PortalView| v.notifications.iter().map(|n| n.read).collect::<Vec<_>>();
        assert_eq!(read(portal_status(&state).await.unwrap()), [false]);

        let key = ("portable-software-hub".into(), "99.0.0".into());
        notifications_mark_read(&state, vec![key]).await.unwrap();
        assert_eq!(read(portal_status(&state).await.unwrap()), [true]);
    }

    #[tokio::test]
    async fn portal_view_survives_a_notification_storage_failure() {
        let (state, _dir) = state().await;
        sqlx::query("DROP TABLE notifications")
            .execute(&state.pool)
            .await
            .unwrap();
        let view = portal_status(&state).await.unwrap();
        assert!(view.notifications.is_empty());
    }
}

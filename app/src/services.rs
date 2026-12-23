use crate::{
    application::{health, portal, provider, storage},
    config::{self, AppConfig, ProviderConfig},
    domain::{
        analytics::{TopApplicationDto, UsageStatsDto},
        provider::{ProviderDescriptor, ProviderGrantRequest},
        time::now_millis,
    },
    error::{AppError, AppResult, CommandResult, PortalError, StorageError, StorageReason},
    infrastructure::{
        disk,
        portal_http::{ReqwestPortalHttp, DOC_TIMEOUT},
    },
    state::AppState,
};
use serde_json::Value;
use sqlx::Row;
use std::path::{Path, PathBuf};

pub async fn system_health(state: &AppState) -> CommandResult<health::HealthDto> {
    health::from_state(state).await.map_err(Into::into)
}

/// Sáu thư mục lưu trữ; `true`: ổ đĩa của nó đang vắng.
pub async fn storage_roots(state: &AppState) -> CommandResult<Vec<(PathBuf, bool)>> {
    let roots = state.config.read().await.storage.clone();
    // Hỏi ổ đĩa có thể chờ lâu (ổ đang ngủ).
    blocking(move || {
        Ok(roots
            .paths()
            .map(|p| (p.clone(), disk::volume_of(p).is_err()))
            .into())
    })
    .await
}

/// Chỗ người dùng chọn trong hộp thoại thư mục.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageChoice {
    /// Mục được đổi, theo thứ tự `StorageRoots::paths`; `None`: cả sáu.
    pub root: Option<usize>,
    pub picked: PathBuf,
}

/// Xem trước việc chuyển; không đổi gì.
pub async fn storage_preview(
    state: &AppState,
    choice: StorageChoice,
) -> CommandResult<storage::MovePreview> {
    settle_storage(state).await?;
    let places = storage_places(state)?;
    let config = state.config.read().await.clone();
    blocking(move || Ok(plan_choice(&config, &choice, &places)?.preview())).await
}

fn plan_choice(
    config: &AppConfig,
    choice: &StorageChoice,
    places: &storage::Places,
) -> AppResult<storage::MovePlan> {
    let to = storage::targets(&config.storage, choice.root, &choice.picked);
    storage::plan(config, &to, places, &storage::ThisPc)
}

/// Chuyển thật, theo bản xem trước lập lại ngay lúc này: đĩa có thể đã đổi từ lúc người dùng xem.
/// `progress` nhận 0..1.
pub async fn storage_move(
    state: &AppState,
    choice: StorageChoice,
    progress: impl Fn(f32) + Send + 'static,
) -> CommandResult<storage::MoveReport> {
    let places = storage_places(state)?;
    let shared = state.clone();
    let result = blocking(move || {
        let mut untold = shared.storage_job.lock().unwrap_or_else(|e| e.into_inner());
        let (path, pc) = (&shared.config_path, &storage::ThisPc);
        let config = shared.config.blocking_read().clone();
        // Lần chuyển trước chưa dọn xong thì dọn trước: chỉ có một nhật ký chuyển.
        untold.extend(storage::recover(path, &config, pc)?.left);
        let plan = plan_choice(&config, &choice, &places)?;
        let mut report = storage::execute(path, &plan, pc, &progress, || {
            let mut config = shared.config.blocking_write();
            config::update(path, &mut config, |c| plan.apply(c))
        })?;
        report.left.append(&mut untold);
        Ok(report)
    })
    .await;
    // Bảng này chỉ là bản sao của config, lần khởi động sau ghi lại.
    let roots = state.config.read().await.storage.clone();
    if let Err(e) = storage::ensure_roots(&state.pool, &roots).await {
        tracing::warn!(code = e.code(), "saving storage locations failed");
    }
    result
}

/// Làm nốt lần chuyển thư mục còn dở. Chưa được thì không cài hay chuyển thêm gì: bộ cài sẽ ghi vào chỗ mà
/// thư mục cũ phải về.
async fn settle_storage(state: &AppState) -> CommandResult<()> {
    let shared = state.clone();
    blocking(move || {
        let mut untold = shared.storage_job.lock().unwrap_or_else(|e| e.into_inner());
        // Đọc config sau khi có khóa: việc trước đó có thể vừa đổi nó.
        let config = shared.config.blocking_read().clone();
        let report = storage::recover(&shared.config_path, &config, &storage::ThisPc)?;
        if !report.left.is_empty() {
            tracing::warn!(left = ?report.left, "old storage folders still hold files");
        }
        // Báo cùng kết quả của lần chuyển kế tiếp.
        untold.extend(report.left);
        Ok(())
    })
    .await
}

fn storage_places(state: &AppState) -> CommandResult<storage::Places> {
    let mut off_limits = disk::system_folders();
    off_limits.push(release_key_dir()?);
    off_limits.extend(state.config_path.parent().map(Path::to_path_buf));
    let exe = std::env::current_exe().map_err(AppError::from)?;
    off_limits.extend(exe.parent().map(Path::to_path_buf));
    Ok(storage::Places {
        user: disk::user_folders(),
        off_limits,
    })
}

/// Việc đĩa chạy ngoài luồng của tokio. Nó chết giữa chừng thì nhật ký chuyển còn đó cho lần mở sau.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> CommandResult<T> {
    let done = tokio::task::spawn_blocking(work).await;
    let died = |e: tokio::task::JoinError| {
        tracing::error!(%e, "storage work died");
        AppError::from(StorageError {
            reason: StorageReason::NotRestored,
            item: String::new(),
        })
    };
    Ok(done.map_err(died)??)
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
    Ok(config::update(&state.config_path, &mut config, |c| {
        c.privacy.usage_tracking = enabled
    })?)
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
    settle_storage(state).await?;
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
    settle_storage(state).await?;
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
    settle_storage(state).await?;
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
fn release_key_dir() -> CommandResult<PathBuf> {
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
    async fn a_storage_move_updates_the_config_the_database_and_nothing_on_refusal() {
        let (state, _config_dir) = state().await;
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("cũ").join("PortableHub");
        std::fs::create_dir_all(old.join("Apps/Sổ Cái")).unwrap();
        std::fs::write(old.join("Apps/Sổ Cái/app.exe"), "app").unwrap();
        // Không bao giờ để đường dẫn mặc định: đó là thư mục thật của người dùng.
        state.config.write().await.storage = storage::targets(&Default::default(), None, &old);
        config::save(&state.config_path, &*state.config.read().await).unwrap();

        let choice = |picked: PathBuf| StorageChoice { root: None, picked };
        let preview = storage_preview(&state, choice(dir.path().join("mới"))).await;
        assert!(preview.unwrap().leaves_link);
        let untold = dir.path().join("còn sót từ lần trước");
        state.storage_job.lock().unwrap().push(untold.clone());
        let report = storage_move(&state, choice(dir.path().join("mới")), |_| ()).await;
        assert_eq!(report.unwrap().left, [untold]);
        assert!(state.storage_job.lock().unwrap().is_empty());

        let apps = dir.path().join("mới").join("PortableHub").join("Apps");
        assert_eq!(state.config.read().await.storage.apps, apps);
        let saved = config::load_or_init(&state.config_path).unwrap();
        assert_eq!(saved, *state.config.read().await);
        let row: (String,) =
            sqlx::query_as("SELECT path FROM storage_locations WHERE key = 'apps'")
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(row.0, apps.to_string_lossy());
        // App đã cài vẫn mở và gỡ được theo đường dẫn cũ.
        let old_exe = old.join("Apps/Sổ Cái/app.exe");
        assert_eq!(std::fs::read(&old_exe).unwrap(), b"app");
        std::fs::remove_file(old_exe).unwrap();
        assert!(!apps.join("Sổ Cái/app.exe").exists());
        assert_eq!(storage_roots(&state).await.unwrap()[0], (apps, false));

        let refused = storage_move(&state, choice(dir.path().join("mới")), |_| ()).await;
        assert_eq!(refused.unwrap_err().code, "E-STO-014");
        assert_eq!(saved, *state.config.read().await);
    }

    /// Lần chuyển còn dở thì chặn cài, cập nhật, gỡ và chuyển; dọn được thì chạy tiếp không cần mở lại Hub.
    #[tokio::test]
    async fn an_unsettled_move_blocks_installs_until_it_can_be_settled() {
        let (state, dir) = state().await;
        let journal = dir.path().join("move-journal.json");
        std::fs::write(&journal, "hỏng").unwrap();
        let choice = StorageChoice {
            root: None,
            picked: dir.path().join("mới"),
        };
        let codes = [
            portal_install(&state, "x".into()).await.unwrap_err().code,
            portal_uninstall(&state, "x".into()).await.unwrap_err().code,
            portal_update_hub(&state).await.unwrap_err().code,
            storage_preview(&state, choice).await.unwrap_err().code,
        ];
        assert!(codes.iter().all(|c| c == "E-STO-016"), "{codes:?}");
        std::fs::rename(&journal, dir.path().join("để riêng.json")).unwrap();
        settle_storage(&state).await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn only_one_storage_job_runs_at_a_time() {
        let (state, _dir) = state().await;
        let held = state.storage_job.lock().unwrap();
        let other = state.clone();
        let waiting = tokio::spawn(async move { settle_storage(&other).await });
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!waiting.is_finished());
        drop(held);
        waiting.await.unwrap().unwrap();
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

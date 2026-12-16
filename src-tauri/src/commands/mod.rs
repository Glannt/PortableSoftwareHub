use crate::{
    application::{health, portal, provider, storage},
    config::{save, ProviderConfig, StorageRoots},
    domain::{
        analytics::{TopApplicationDto, UsageStatsDto},
        provider::{ProviderDescriptor, ProviderGrantRequest},
    },
    error::{AppError, CommandResult, PortalError},
    infrastructure::portal_http::{ReqwestPortalHttp, DOC_TIMEOUT},
    state::AppState,
};
use serde_json::Value;
use sqlx::Row;
use tauri::State;

#[tauri::command]
pub async fn system_health(state: State<'_, AppState>) -> CommandResult<health::HealthDto> {
    health::from_state(&state).await.map_err(Into::into)
}

#[tauri::command]
pub async fn storage_get_roots(state: State<'_, AppState>) -> CommandResult<StorageRoots> {
    Ok(state.config.read().await.storage.clone())
}

#[tauri::command]
pub async fn storage_set_roots(
    state: State<'_, AppState>,
    roots: StorageRoots,
) -> CommandResult<()> {
    let mut config = state.config.write().await;
    storage::set_roots(&state.pool, &state.config_path, &mut config, roots)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn analytics_usage_stats(state: State<'_, AppState>) -> CommandResult<UsageStatsDto> {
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

#[tauri::command]
pub async fn analytics_set_tracking(
    state: State<'_, AppState>,
    enabled: bool,
) -> CommandResult<()> {
    let mut config = state.config.write().await;
    config.privacy.usage_tracking = enabled;
    save(&state.config_path, &config)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// M3 — Provider framework, adoption & local version check
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn provider_list(state: State<'_, AppState>) -> CommandResult<Vec<ProviderDescriptor>> {
    provider::list_providers(&state.pool)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn provider_get_config(state: State<'_, AppState>) -> CommandResult<ProviderConfig> {
    Ok(state.config.read().await.provider.clone())
}

#[tauri::command]
pub async fn provider_set_grant(
    state: State<'_, AppState>,
    request: ProviderGrantRequest,
) -> CommandResult<()> {
    provider::set_grant(&state.pool, request)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn provider_revoke_grants(
    state: State<'_, AppState>,
    provider_id: String,
) -> CommandResult<()> {
    provider::revoke_grants(&state.pool, &provider_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn provider_validate_manifest(
    state: State<'_, AppState>,
    manifest: Value,
) -> CommandResult<()> {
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
    Ok(portal::view(
        &state.pool,
        &root,
        chrono::Utc::now(),
        &host,
        &state.portal_latest,
    )
    .await?)
}

fn portal_appdata() -> Result<std::path::PathBuf, AppError> {
    dirs::data_dir().ok_or_else(|| AppError::Config("không xác định được thư mục AppData".into()))
}

#[tauri::command]
pub async fn portal_status(state: State<'_, AppState>) -> CommandResult<portal::PortalView> {
    portal_view(&state).await
}

#[tauri::command]
pub async fn portal_login(
    state: State<'_, AppState>,
    account_id: String,
    password: String,
) -> CommandResult<portal::PortalView> {
    let root = portal::root_key()?;
    let http = ReqwestPortalHttp::new(DOC_TIMEOUT).map_err(AppError::from)?;
    let now = chrono::Utc::now();
    portal::login(&state.pool, &http, &root, &account_id, &password, now).await?;
    portal::publish(&state.pool, &http, &root, &portal_appdata()?, now).await;
    portal::refresh_latest(&state.pool, &http, &root, &state.portal_latest).await?;
    portal_view(&state).await
}

/// Chỉ xóa phiên PSH; vé đã giao cho app giữ nguyên (app tự đăng xuất riêng).
#[tauri::command]
pub async fn portal_logout(state: State<'_, AppState>) -> CommandResult<portal::PortalView> {
    portal::logout(&state.pool).await?;
    portal_view(&state).await
}

#[tauri::command]
pub async fn portal_refresh(state: State<'_, AppState>) -> CommandResult<portal::PortalView> {
    let root = portal::root_key()?;
    let http = ReqwestPortalHttp::new(DOC_TIMEOUT).map_err(AppError::from)?;
    let result = portal::sync(&state.pool, &http, &root, &portal_appdata()?).await;
    // Mất mạng không phải lỗi hiển thị: giữ phiên + danh mục đã lưu; các lỗi khác báo lên UI.
    match result {
        Ok(()) | Err(AppError::Portal(PortalError::NetworkUnavailable)) => {}
        Err(e) => return Err(e.into()),
    }
    portal::refresh_latest(&state.pool, &http, &root, &state.portal_latest).await?;
    portal_view(&state).await
}

/// Cài mới hoặc cập nhật app từ manifest ký (tải → SHA-256 → Authenticode → `/S` → kiểm bản đã cài).
#[tauri::command]
pub async fn portal_install(
    state: State<'_, AppState>,
    product_id: String,
) -> CommandResult<portal::PortalView> {
    let root = portal::root_key()?;
    let http = ReqwestPortalHttp::new(portal::INSTALL_DOWNLOAD_TIMEOUT).map_err(AppError::from)?;
    let host = portal_host(&state).await;
    let downloads = std::path::PathBuf::from(&state.config.read().await.storage.downloads);
    let now = chrono::Utc::now();
    portal::install(
        &state.pool,
        &http,
        &host,
        &root,
        &product_id,
        &downloads.join("staging"),
        &portal_appdata()?,
        now,
    )
    .await?;
    portal::refresh_latest(&state.pool, &http, &root, &state.portal_latest).await?;
    portal_view(&state).await
}

/// Mở app đã cài (không cần phiên).
#[tauri::command]
pub async fn portal_open(state: State<'_, AppState>, product_id: String) -> CommandResult<()> {
    let root = portal::root_key()?;
    let host = portal_host(&state).await;
    Ok(portal::open(&state.pool, &host, &root, &product_id).await?)
}

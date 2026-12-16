use crate::infrastructure::provider::process::{ProcessRequest, ProcessResult};
use crate::{
    application::{catalog, health, portal, provider, scanner, storage, update},
    config::{save, ProviderConfig, ScanConfig, StorageRoots, WebUrlMapping},
    domain::{
        adoption::{AdoptRequest, AdoptionPreviewDto, AdoptionRecordDto, VersionCheckDto},
        analytics::{TopApplicationDto, UsageStatsDto},
        catalog::{RepositoryDto, StorageProfileDto},
        installation::InstallationDto,
        provider::{
            CapabilityCheckDto, ProviderCapability, ProviderDescriptor, ProviderGrantRequest,
            ProviderStrategyDto,
        },
        scanning::{
            FindingDto, MappingSuggestionDto, ScanMappingRequest, ScanReportDto, ScanSessionDto,
            StartScanRequest,
        },
        time::millis_to_iso,
        update::{
            InstallerKind, UpdateExecuteRequest, UpdateJobDto, UpdatePrepareRequest,
            UpdatePreviewDto,
        },
    },
    error::{AppError, AppErrorDto, CommandResult, PortalError},
    infrastructure::portal_http::{ReqwestPortalHttp, DOC_TIMEOUT},
    state::AppState,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::Row;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tauri::{AppHandle, Emitter, State};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliRunDto {
    pub operation_id: String,
    pub result: ProcessResult,
}

#[tauri::command]
pub async fn system_health(state: State<'_, AppState>) -> CommandResult<health::HealthDto> {
    health::from_state(&state).await.map_err(Into::into)
}

#[tauri::command]
pub async fn inventory_list(state: State<'_, AppState>) -> CommandResult<Vec<InstallationDto>> {
    let rows = sqlx::query(
        "SELECT i.id, i.application_id, a.canonical_name AS application_name, a.category, \
                i.install_path, i.executable_path, i.install_type, i.management_status, \
                i.installed_version, i.version_confidence, i.provider_id, i.package_id, \
                i.update_capability, i.last_scanned_at \
         FROM installations i \
         JOIN applications a ON a.id = i.application_id \
         ORDER BY a.canonical_name COLLATE NOCASE, i.install_path",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    let items = rows
        .iter()
        .map(|row| InstallationDto {
            id: row.get("id"),
            application_id: row.get("application_id"),
            application_name: row.get("application_name"),
            category: row.get("category"),
            install_path: row.get("install_path"),
            executable_path: row.get("executable_path"),
            install_type: row.get("install_type"),
            management_status: row.get("management_status"),
            installed_version: row.get("installed_version"),
            version_confidence: row.get("version_confidence"),
            provider_id: row.get("provider_id"),
            package_id: row.get("package_id"),
            update_capability: row.get("update_capability"),
            last_scanned_at: millis_to_iso(row.get::<Option<i64>, _>("last_scanned_at")),
        })
        .collect();

    Ok(items)
}

#[tauri::command]
pub async fn scanner_sessions(state: State<'_, AppState>) -> CommandResult<Vec<ScanSessionDto>> {
    let rows = sqlx::query(
        "SELECT id, mode, status, target_path, started_at, finished_at, files_seen, findings_count \
         FROM scan_sessions ORDER BY created_at DESC LIMIT 100",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    let items = rows
        .iter()
        .map(|row| ScanSessionDto {
            id: row.get("id"),
            mode: row.get("mode"),
            status: row.get("status"),
            target_path: row.get("target_path"),
            started_at: row.get("started_at"),
            finished_at: row.get("finished_at"),
            files_seen: row.get("files_seen"),
            findings_count: row.get("findings_count"),
        })
        .collect();

    Ok(items)
}

fn spawn_scan(
    app: AppHandle,
    state: &AppState,
    config: ScanConfig,
    planned: scanner::PlannedScan,
) -> String {
    let id = planned.session_id.clone();
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut flags = state
            .scan_flags
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        flags.insert(id.clone(), flag.clone());
    }

    let returned_id = id.clone();
    let pool = state.pool.clone();
    let flags = state.scan_flags.clone();
    let progress_app = app.clone();
    tauri::async_runtime::spawn(async move {
        let sink: scanner::ProgressSink = Arc::new(move |event| {
            let _ = progress_app.emit("scan://progress", event);
        });
        let result = scanner::run_scan(&pool, config, planned, flag, Some(sink)).await;
        {
            let mut guard = flags
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.remove(&id);
        }
        match result {
            Ok(()) => {
                let cancelled = scanner::get_report(&pool, &id)
                    .await
                    .map(|report| report.status == "cancelled")
                    .unwrap_or(false);
                let event = if cancelled {
                    "scan://cancelled"
                } else {
                    "scan://completed"
                };
                let _ = app.emit(event, serde_json::json!({ "sessionId": id }));
            }
            Err(error) => {
                let dto: AppErrorDto = error.into();
                let _ = app.emit(
                    "scan://failed",
                    serde_json::json!({ "sessionId": id, "error": dto }),
                );
            }
        }
    });
    returned_id
}

#[tauri::command]
pub async fn scanner_start_scan(
    app: AppHandle,
    state: State<'_, AppState>,
    request: StartScanRequest,
) -> CommandResult<String> {
    let config = state.config.read().await.scan.clone();
    let planned = scanner::plan_scan(&state.pool, request).await?;
    Ok(spawn_scan(app, &state, config, planned))
}

#[tauri::command]
pub async fn scanner_cancel_scan(
    state: State<'_, AppState>,
    session_id: String,
) -> CommandResult<()> {
    let flags = state
        .scan_flags
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let flag = flags
        .get(&session_id)
        .cloned()
        .ok_or_else(|| AppError::NotFound(format!("Session `{session_id}` không đang chạy.")))?;
    flag.store(true, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub async fn scanner_resume_scan(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> CommandResult<()> {
    let config = state.config.read().await.scan.clone();
    let planned = scanner::resume_plan(&state.pool, &session_id, &config).await?;
    spawn_scan(app, &state, config, planned);
    Ok(())
}

#[tauri::command]
pub async fn scanner_get_report(
    state: State<'_, AppState>,
    session_id: String,
) -> CommandResult<ScanReportDto> {
    scanner::get_report(&state.pool, &session_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn scanner_list_findings(
    state: State<'_, AppState>,
    session_id: String,
) -> CommandResult<Vec<FindingDto>> {
    scanner::list_findings(&state.pool, &session_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn scanner_set_mapping(
    state: State<'_, AppState>,
    request: ScanMappingRequest,
) -> CommandResult<()> {
    scanner::set_mapping(&state.pool, request)
        .await
        .map_err(Into::into)
}

/// Gợi ý mapping theo identifier/installation/catalog local. Không tự động gán.
#[tauri::command]
pub async fn scanner_suggest_mapping(
    state: State<'_, AppState>,
    finding_id: String,
) -> CommandResult<Vec<MappingSuggestionDto>> {
    scanner::suggest_mapping(&state.pool, &finding_id)
        .await
        .map_err(Into::into)
}

/// Bản đồ đường dẫn installed/portable của một app (dùng trong Inventory).
#[tauri::command]
pub async fn catalog_storage_profile(name: String) -> CommandResult<Option<StorageProfileDto>> {
    Ok(catalog::match_profile(&name))
}

#[tauri::command]
pub async fn inventory_get_installation(
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<InstallationDto> {
    let row = sqlx::query(
        "SELECT i.id, i.application_id, a.canonical_name AS application_name, a.category, \
                i.install_path, i.executable_path, i.install_type, i.management_status, \
                i.installed_version, i.version_confidence, i.provider_id, i.package_id, \
                i.update_capability, i.last_scanned_at \
         FROM installations i \
         JOIN applications a ON a.id = i.application_id \
         WHERE i.id = ?",
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await
    .map_err(AppError::from)?;

    Ok(InstallationDto {
        id: row.get("id"),
        application_id: row.get("application_id"),
        application_name: row.get("application_name"),
        category: row.get("category"),
        install_path: row.get("install_path"),
        executable_path: row.get("executable_path"),
        install_type: row.get("install_type"),
        management_status: row.get("management_status"),
        installed_version: row.get("installed_version"),
        version_confidence: row.get("version_confidence"),
        provider_id: row.get("provider_id"),
        package_id: row.get("package_id"),
        update_capability: row.get("update_capability"),
        last_scanned_at: millis_to_iso(row.get::<Option<i64>, _>("last_scanned_at")),
    })
}

#[tauri::command]
pub async fn catalog_repositories(state: State<'_, AppState>) -> CommandResult<Vec<RepositoryDto>> {
    let rows = sqlx::query(
        "SELECT id, provider_id, name, url, kind, trust_level, enabled \
         FROM repositories ORDER BY name COLLATE NOCASE",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    let items = rows
        .iter()
        .map(|row| RepositoryDto {
            id: row.get("id"),
            provider_id: row.get("provider_id"),
            name: row.get("name"),
            url: row.get("url"),
            kind: row.get("kind"),
            trust_level: row.get("trust_level"),
            enabled: row.get::<i64, _>("enabled") != 0,
        })
        .collect();

    Ok(items)
}

#[tauri::command]
pub async fn update_history(state: State<'_, AppState>) -> CommandResult<Vec<UpdateJobDto>> {
    let rows = sqlx::query(
        "SELECT id, installation_id, state, from_version, to_version, error_code, created_at, \
                signature_status, actual_sha256, staging_path, command_preview_json \
         FROM update_jobs ORDER BY created_at DESC LIMIT 100",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    let items = rows
        .iter()
        .map(|row| UpdateJobDto {
            id: row.get("id"),
            installation_id: row.get("installation_id"),
            state: row.get("state"),
            from_version: row.get("from_version"),
            to_version: row.get("to_version"),
            error_code: row.get("error_code"),
            created_at: row.get("created_at"),
            signature_status: row.get("signature_status"),
            actual_sha256: row.get("actual_sha256"),
            staging_path: row.get("staging_path"),
            command_preview: serde_json::from_str(
                row.get::<Option<String>, _>("command_preview_json")
                    .unwrap_or_default()
                    .as_str(),
            )
            .unwrap_or_default(),
        })
        .collect();

    Ok(items)
}

/// Preview pipeline: không gọi network, không thực thi — chỉ trả argv cố định và blockers.
#[tauri::command]
pub async fn update_preview(
    state: State<'_, AppState>,
    installation_id: String,
    installer_kind: String,
) -> CommandResult<UpdatePreviewDto> {
    let config = state.config.read().await.provider.clone();
    let kind = InstallerKind::parse(&installer_kind)
        .ok_or_else(|| AppError::Validation("Installer kind không hợp lệ.".into()))?;
    update::preview_update(&state.pool, &config, &installation_id, kind)
        .await
        .map_err(Into::into)
}

/// Tải + verify. Bắt buộc consent=true trong request.
#[tauri::command]
pub async fn update_prepare(
    state: State<'_, AppState>,
    request: UpdatePrepareRequest,
) -> CommandResult<UpdateJobDto> {
    let config = state.config.read().await.clone();
    update::prepare_update(
        &state.pool,
        &config.provider,
        request,
        &std::path::PathBuf::from(&config.storage.downloads),
    )
    .await
    .map_err(Into::into)
}

/// Chạy silent installer. Consent được hỏi lại và capability được kiểm tra lại ở đây.
#[tauri::command]
pub async fn update_execute(
    state: State<'_, AppState>,
    request: UpdateExecuteRequest,
) -> CommandResult<UpdateJobDto> {
    let config = state.config.read().await.provider.clone();
    let job_id = request.job_id.clone();
    let operation_id = crate::domain::ids::new_id();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut update_flags = state
            .update_flags
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        update_flags.insert(job_id.clone(), cancel.clone());
    }
    {
        let mut cli_flags = state
            .cli_flags
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cli_flags.insert(operation_id.clone(), cancel.clone());
    }
    let result =
        update::execute_update(&state.pool, &config, request, &cancel, &operation_id).await;
    {
        let mut update_flags = state
            .update_flags
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        update_flags.remove(&job_id);
    }
    {
        let mut cli_flags = state
            .cli_flags
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cli_flags.remove(&operation_id);
    }
    result.map_err(Into::into)
}

#[tauri::command]
pub async fn update_cancel(
    state: State<'_, AppState>,
    job_id: String,
) -> CommandResult<UpdateJobDto> {
    let cancel = state
        .update_flags
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&job_id)
        .cloned();
    update::cancel_update(&state.pool, &job_id, cancel.as_ref())
        .await
        .map_err(Into::into)
}

/// Cấu hình scan (gồm quickOnStartup) để App.vue auto-inventory registry/AppX lúc mở app.
#[tauri::command]
pub async fn scanner_get_scan_config(state: State<'_, AppState>) -> CommandResult<ScanConfig> {
    Ok(state.config.read().await.scan.clone())
}

/// Thư mục quét đã lưu trong config.toml (UI giữ danh sách giữa các lần mở app).
#[tauri::command]
pub async fn scanner_get_targets(state: State<'_, AppState>) -> CommandResult<Vec<String>> {
    Ok(state.config.read().await.scan.targets.clone())
}

/// Thay thế toàn bộ danh sách target bằng danh sách đã validate, normalize, dedup.
#[tauri::command]
pub async fn scanner_set_targets(
    state: State<'_, AppState>,
    targets: Vec<String>,
) -> CommandResult<Vec<String>> {
    let normalized = scanner::validate_targets(&targets)?;
    let mut unique: Vec<String> = Vec::with_capacity(normalized.len());
    for target in normalized {
        if !unique.contains(&target) {
            unique.push(target);
        }
    }
    let mut config = state.config.write().await;
    config.scan.targets = unique.clone();
    save(&state.config_path, &config)?;
    Ok(unique)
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

/// Lưu mapping URL do user cung cấp cho app portable. Chỉ http/https được chấp nhận.
#[tauri::command]
pub async fn provider_set_web_urls(
    state: State<'_, AppState>,
    mappings: Vec<WebUrlMapping>,
) -> CommandResult<Vec<WebUrlMapping>> {
    let mut normalized = Vec::with_capacity(mappings.len());
    for mapping in mappings {
        if mapping.app_name.trim().is_empty() {
            continue;
        }
        normalized.push(WebUrlMapping {
            app_name: mapping.app_name.trim().to_string(),
            url: crate::infrastructure::provider::web::validate_url(&mapping.url)?,
        });
    }
    let mut config = state.config.write().await;
    config.provider.web_urls = normalized.clone();
    save(&state.config_path, &config)?;
    Ok(normalized)
}

#[tauri::command]
pub async fn provider_check_capability(
    state: State<'_, AppState>,
    provider_id: String,
    capability: ProviderCapability,
) -> CommandResult<CapabilityCheckDto> {
    provider::check_capability(&state.pool, &provider_id, capability)
        .await
        .map_err(Into::into)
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
pub async fn provider_strategies(
    state: State<'_, AppState>,
    installation_id: String,
    capability: ProviderCapability,
) -> CommandResult<Vec<ProviderStrategyDto>> {
    provider::resolve_strategies(&state.pool, &installation_id, capability)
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

#[tauri::command]
pub async fn provider_run_cli(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ProcessRequest,
    elevation_confirmed: bool,
) -> CommandResult<CliRunDto> {
    // IPC công khai chỉ dành cho lookup read-only. Installer và signature probe
    // phải đi qua update_execute/update_prepare (consent + grant + audit riêng).
    let basename = request
        .executable
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if matches!(
        basename.as_str(),
        "msiexec.exe" | "powershell.exe" | "powershell"
    ) {
        return Err(AppError::ProcessDenied(format!(
            "`{basename}` chỉ được gọi từ pipeline update đã xác nhận."
        ))
        .into());
    }

    let operation_id = crate::domain::ids::new_id();
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut flags = state
            .cli_flags
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        flags.insert(operation_id.clone(), flag.clone());
    }
    let config = state.config.read().await.provider.clone();
    let result = provider::run_cli(&state.pool, &config, request, elevation_confirmed, &flag).await;
    {
        let mut flags = state
            .cli_flags
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        flags.remove(&operation_id);
    }
    match result {
        Ok(result) => Ok(CliRunDto {
            operation_id,
            result,
        }),
        Err(error) => {
            let dto: AppErrorDto = error.into();
            let _ = app.emit(
                "provider://error",
                serde_json::json!({ "providerId": "cli", "code": dto.code, "operation": "execute" }),
            );
            Err(dto)
        }
    }
}

#[tauri::command]
pub async fn provider_cancel_cli(
    state: State<'_, AppState>,
    operation_id: String,
) -> CommandResult<()> {
    let flags = state
        .cli_flags
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let flag = flags.get(&operation_id).cloned().ok_or_else(|| {
        AppError::NotFound(format!("CLI operation `{operation_id}` không đang chạy."))
    })?;
    flag.store(true, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub async fn adoption_preview(
    state: State<'_, AppState>,
    installation_id: String,
) -> CommandResult<AdoptionPreviewDto> {
    provider::preview_adoption(&state.pool, &installation_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn adoption_list(state: State<'_, AppState>) -> CommandResult<Vec<AdoptionRecordDto>> {
    provider::list_active_adoptions(&state.pool)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn adoption_adopt(
    state: State<'_, AppState>,
    request: AdoptRequest,
) -> CommandResult<AdoptionRecordDto> {
    provider::adopt(&state.pool, request)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn adoption_revoke(state: State<'_, AppState>, record_id: String) -> CommandResult<()> {
    provider::revoke_adoption(&state.pool, &record_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn version_check(
    state: State<'_, AppState>,
    installation_id: String,
) -> CommandResult<VersionCheckDto> {
    provider::check_version(&state.pool, &installation_id)
        .await
        .map_err(Into::into)
}

/// Chỉ gọi khi user bấm "Kiểm tra trên web" — read-only, có timeout, cache local.
/// Ưu tiên URL do user nhập, sau đó catalog, cuối cùng CLI WinGet/Chocolatey/Scoop.
#[tauri::command]
pub async fn version_check_web(
    state: State<'_, AppState>,
    installation_id: String,
) -> CommandResult<VersionCheckDto> {
    let config = state.config.read().await.provider.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    provider::check_version_web(&state.pool, &config, &installation_id, &cancel)
        .await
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

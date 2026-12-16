//! Pipeline M4: preview → download → verify (SHA-256 + Authenticode) → silent install.
//! Mọi bước có side-effect đều require consent + capability gate; không auto update.

use crate::{
    application::provider,
    config::ProviderConfig,
    domain::{
        ids::new_id,
        provider::ProviderCapability,
        time::now_millis,
        update::{
            InstallerKind, UpdateExecuteRequest, UpdateJobDto, UpdatePrepareRequest,
            UpdatePreviewDto, VerificationResultDto,
        },
    },
    error::{AppError, AppResult},
    infrastructure::{
        provider::process::ProcessResult,
        security::{
            hash_matches, parse_authenticode_output, sha256_hex, signature_allowed,
            signature_probe_request, silent_argv,
        },
    },
};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

const MAX_DOWNLOAD_BYTES: usize = 512 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);
const VERIFY_TIMEOUT_MS: u64 = 30_000;

type InstallRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
type ExecuteRow = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
);
type JobRow = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    i64,
);

fn sanitize_file_name(raw: &str) -> String {
    let name = raw.rsplit(['/', '\\']).next().unwrap_or("installer.exe");
    let kept: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let kept = kept.trim_matches('.').to_string();
    if kept.is_empty() {
        "installer.exe".into()
    } else {
        kept
    }
}

fn staged_file_name(url: &str, kind: InstallerKind, job_id: &str) -> String {
    let name = sanitize_file_name(url);
    let wanted = match kind {
        InstallerKind::Msi => ".msi",
        InstallerKind::Inno | InstallerKind::Nsis => ".exe",
    };
    if name.to_lowercase().ends_with(wanted) {
        name
    } else {
        format!("{job_id}{wanted}")
    }
}

/// URL do user nhập được ưu tiên; chỉ http/https, không tải file ở bước preview.
fn user_download_url(config: &ProviderConfig, app_name: &str) -> Option<String> {
    let needle = crate::domain::scanning::normalize_name(app_name);
    config
        .web_urls
        .iter()
        .find(|mapping| {
            let key = crate::domain::scanning::normalize_name(&mapping.app_name);
            !key.is_empty() && (needle == key || needle.contains(&key) || key.contains(&needle))
        })
        .and_then(|mapping| crate::infrastructure::provider::web::validate_url(&mapping.url).ok())
}

async fn audit(
    pool: &SqlitePool,
    event_type: &'static str,
    target_id: &str,
    action: &'static str,
    status: &'static str,
    metadata: Value,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO audit_events \
         (id, event_type, actor, target_type, target_id, action, status, metadata_json, created_at) \
         VALUES (?, ?, 'user', 'update_job', ?, ?, ?, ?, ?)",
    )
    .bind(new_id())
    .bind(event_type)
    .bind(target_id)
    .bind(action)
    .bind(status)
    .bind(metadata.to_string())
    .bind(now_millis())
    .execute(pool)
    .await?;
    Ok(())
}

async fn load_context(pool: &SqlitePool, installation_id: &str) -> AppResult<InstallRow> {
    sqlx::query_as(
        "SELECT a.canonical_name, i.installed_version, i.provider_id, i.package_id, \
                r.version, asset.url, asset.sha256, r.source_url \
         FROM installations i \
         JOIN applications a ON a.id = i.application_id \
         LEFT JOIN packages p ON p.provider_id = i.provider_id \
             AND p.external_package_id = i.package_id \
         LEFT JOIN releases r ON r.package_id = p.id AND r.is_latest = 1 \
         LEFT JOIN assets asset ON asset.release_id = r.id \
             AND asset.kind IN ('installer', 'msix') \
         WHERE i.id = ? ORDER BY asset.created_at DESC LIMIT 1",
    )
    .bind(installation_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Installation `{installation_id}` không tồn tại.")))
}

fn capability_blocker(provider_id: Option<&str>, capability_check: Option<bool>) -> Option<String> {
    match provider_id {
        Some(id) if id != "custom_url" && capability_check == Some(false) => Some(format!(
            "Provider `{id}` chưa được cấp capability `{}`.",
            ProviderCapability::Update.as_str()
        )),
        _ => None,
    }
}

/// App phải có adoption record đang active với capability tương ứng.
/// Đây là grant theo từng app, khác với grant theo provider ở `check_capability`.
async fn adoption_allows(
    pool: &SqlitePool,
    installation_id: &str,
    capability: ProviderCapability,
) -> AppResult<bool> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT granted_capabilities_json FROM adoption_records \
         WHERE installation_id = ? AND state = 'active'",
    )
    .bind(installation_id)
    .fetch_all(pool)
    .await?;
    let wanted = capability.as_str();
    Ok(rows.iter().any(|(json,)| {
        let values: Vec<String> = serde_json::from_str(json).unwrap_or_default();
        values.iter().any(|value| value == wanted)
    }))
}

/// Preview không gọi network: chỉ dùng release đã cache + URL do user nhập.
pub async fn preview_update(
    pool: &SqlitePool,
    config: &ProviderConfig,
    installation_id: &str,
    installer_kind: InstallerKind,
) -> AppResult<UpdatePreviewDto> {
    let (name, current, provider_id, _package_id, latest, asset_url, asset_hash, _source) =
        load_context(pool, installation_id).await?;
    let download_url = user_download_url(config, &name).or(asset_url);
    let expected_sha256 = asset_hash.filter(|value| !value.trim().is_empty());

    let capability_check = match provider_id.as_deref() {
        Some(id) if id != "custom_url" => Some(
            provider::check_capability(pool, id, ProviderCapability::Update)
                .await?
                .allowed,
        ),
        _ => None,
    };

    let mut blockers = Vec::new();
    if latest.is_none() {
        blockers.push("Chưa có version mới nhất được cache. Bấm 'Kiểm tra trên web' trước.".into());
    }
    if download_url.is_none() {
        blockers.push(
            "Không có URL installer. Nhập URL trang/releases/download trong Settings.".into(),
        );
    }
    if expected_sha256.is_none() {
        blockers.push("Thiếu SHA-256 của installer (từ asset hoặc do bạn cung cấp).".into());
    }
    if let Some(block) = capability_blocker(provider_id.as_deref(), capability_check) {
        blockers.push(block);
    }
    if !adoption_allows(pool, installation_id, ProviderCapability::Update).await? {
        blockers.push(
            "App chưa được Adopt với capability `update` (cần xác nhận + grant riêng).".into(),
        );
    }

    let placeholder = match installer_kind {
        InstallerKind::Msi => r"C:\downloads\staging\setup.msi",
        _ => r"C:\downloads\staging\setup.exe",
    };
    let command_preview = silent_argv(installer_kind, placeholder);

    Ok(UpdatePreviewDto {
        installation_id: installation_id.into(),
        application_name: name,
        current_version: current,
        latest_version: latest,
        download_url,
        expected_sha256,
        installer_kind,
        command_preview,
        can_install: blockers.is_empty(),
        blockers,
        provider_id,
    })
}

/// Tải installer xuống staging và xác thực SHA-256 + Authenticode.
/// Trả job ở trạng thái `verifying` (sẵn sàng xác nhận lần cuối) hoặc `failed`.
pub async fn prepare_update(
    pool: &SqlitePool,
    config: &ProviderConfig,
    request: UpdatePrepareRequest,
    downloads_root: &Path,
) -> AppResult<UpdateJobDto> {
    if !request.consent {
        audit(
            pool,
            "update.download",
            &request.installation_id,
            "consent_denied",
            "denied",
            json!({"reason": "consent_false"}),
        )
        .await?;
        return Err(AppError::AdoptionConsent);
    }
    let kind = InstallerKind::parse(&request.installer_kind)
        .ok_or_else(|| AppError::Validation("Installer kind không hợp lệ.".into()))?;
    let preview = preview_update(pool, config, &request.installation_id, kind).await?;
    if !preview.can_install {
        return Err(AppError::Validation(preview.blockers.join("; ")));
    }

    let pending: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM update_jobs WHERE installation_id = ? \
         AND state IN ('queued','staging','verifying','applying') LIMIT 1",
    )
    .bind(&request.installation_id)
    .fetch_optional(pool)
    .await?;
    if pending.is_some() {
        return Err(AppError::Validation(
            "Đã có update job đang hoạt động cho app này.".into(),
        ));
    }

    let job_id = new_id();
    let now = now_millis();
    let download_url = preview.download_url.clone().unwrap_or_default();
    let expected = request
        .expected_sha256
        .as_deref()
        .or(preview.expected_sha256.as_deref())
        .unwrap_or_default();
    let staging_dir = downloads_root.join("staging").join(&job_id);
    let staged = staging_dir.join(staged_file_name(&download_url, kind, &job_id));
    let staged_path = staged.to_string_lossy().into_owned();

    sqlx::query(
        "INSERT INTO update_jobs \
         (id, installation_id, application_id, state, from_version, to_version, download_url, \
          expected_sha256, installer_kind, provider_id, staging_path, command_preview_json, \
          consent_at, signature_status, created_at, updated_at) \
         SELECT ?, i.id, i.application_id, 'queued', i.installed_version, r.version, ?, ?, ?, ?, \
                ?, ?, ?, 'unknown', ?, ? \
         FROM installations i \
         LEFT JOIN packages p ON p.provider_id = i.provider_id \
             AND p.external_package_id = i.package_id \
         LEFT JOIN releases r ON r.package_id = p.id AND r.is_latest = 1 \
         WHERE i.id = ? LIMIT 1",
    )
    .bind(&job_id)
    .bind(&download_url)
    .bind(expected)
    .bind(kind.as_str())
    .bind(preview.provider_id.as_deref())
    .bind(&staged_path)
    .bind(serde_json::to_string(&preview.command_preview).unwrap_or_else(|_| "[]".into()))
    .bind(now)
    .bind(now)
    .bind(&request.installation_id)
    .execute(pool)
    .await?;

    let result = download_and_verify(pool, &download_url, expected, &staged, config).await;
    match result {
        Ok(verification) => {
            sqlx::query(
                "UPDATE update_jobs SET state = 'verifying', actual_sha256 = ?, signature_status = ?, \
                 updated_at = ? WHERE id = ?",
            )
            .bind(verification.sha256.as_deref())
            .bind(verification.signature_status.as_str())
            .bind(now_millis())
            .bind(&job_id)
            .execute(pool)
            .await?;
            audit(
                pool,
                "update.verified",
                &job_id,
                "download_verified",
                "success",
                json!({"signature": verification.signature_status}),
            )
            .await?;
        }
        Err(error) => {
            let _ = tokio::fs::remove_dir_all(&staging_dir).await;
            sqlx::query(
                "UPDATE update_jobs SET state = 'failed', error_code = ?, error_message = ?, \
                 finished_at = ?, updated_at = ? WHERE id = ?",
            )
            .bind(error.code())
            .bind(error.to_string())
            .bind(now_millis())
            .bind(now_millis())
            .bind(&job_id)
            .execute(pool)
            .await?;
            audit(
                pool,
                "update.verification",
                &job_id,
                "download_failed",
                "failure",
                json!({"code": error.code()}),
            )
            .await?;
            return Err(error);
        }
    }
    load_job(pool, &job_id).await
}

async fn download_and_verify(
    pool: &SqlitePool,
    url: &str,
    expected_sha256: &str,
    staged: &Path,
    config: &ProviderConfig,
) -> AppResult<VerificationResultDto> {
    let client = reqwest::Client::builder()
        .timeout(DOWNLOAD_TIMEOUT)
        .user_agent("PortableSoftwareHub/0.1 (local-first desktop)")
        .build()
        .map_err(|e| AppError::Provider(format!("Không tạo được HTTP client: {e}")))?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Provider(format!("Không tải được installer: {e}")))?;
    if !response.status().is_success() {
        return Err(AppError::Provider(format!(
            "URL installer trả HTTP {}",
            response.status()
        )));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| AppError::Provider(format!("Không đọc được installer: {e}")))?;
    if bytes.len() > MAX_DOWNLOAD_BYTES {
        return Err(AppError::Validation("Installer vượt quá 512 MiB.".into()));
    }
    if let Some(parent) = staged.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(staged, &bytes).await?;

    let actual = sha256_hex(&bytes);
    let sha_ok = hash_matches(&actual, expected_sha256);
    if !sha_ok {
        return Err(AppError::Validation(format!(
            "SHA-256 không khớp manifest. actual={actual}"
        )));
    }

    let mut probe_config = config.clone();
    if !probe_config.allowlist.iter().any(|e| e == "powershell.exe") {
        probe_config.allowlist.push("powershell.exe".into());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let probe = signature_probe_request(&staged.to_string_lossy(), VERIFY_TIMEOUT_MS);
    let output: ProcessResult =
        provider::run_cli(pool, &probe_config, probe, false, &cancel).await?;
    let signature = parse_authenticode_output(&output.stdout);
    if !signature_allowed(signature, false) {
        return Err(AppError::Validation(format!(
            "Chữ ký số không hợp lệ ({signature}); từ chối cài đặt."
        )));
    }

    Ok(VerificationResultDto {
        sha256: Some(actual),
        sha256_matches: sha_ok,
        signature_status: signature.into(),
        verified: true,
    })
}

/// Chạy installer đã verify. Chỉ spawn khi job ở `verifying`, consent=true,
/// capability vẫn còn grant và hash/signature vẫn đúng.
pub async fn execute_update(
    pool: &SqlitePool,
    config: &ProviderConfig,
    request: UpdateExecuteRequest,
    cancel: &Arc<AtomicBool>,
    operation_id: &str,
) -> AppResult<UpdateJobDto> {
    if !request.consent {
        audit(
            pool,
            "update.execute",
            &request.job_id,
            "consent_denied",
            "denied",
            json!({"reason": "consent_false"}),
        )
        .await?;
        return Err(AppError::AdoptionConsent);
    }
    let row: Option<ExecuteRow> = sqlx::query_as(
        "SELECT installation_id, state, signature_status, expected_sha256, actual_sha256, \
                installer_kind, staging_path, provider_id, command_preview_json, to_version \
         FROM update_jobs WHERE id = ?",
    )
    .bind(&request.job_id)
    .fetch_optional(pool)
    .await?;
    let Some((
        installation_id,
        state,
        signature,
        expected,
        actual,
        kind_raw,
        staging_path,
        provider_id,
        preview_json,
        to_version,
    )) = row
    else {
        return Err(AppError::NotFound(format!(
            "Update job `{}` không tồn tại.",
            request.job_id
        )));
    };
    if state != "verifying" {
        return Err(AppError::Validation(format!(
            "Job đang ở trạng thái `{state}`, không thể thực thi."
        )));
    }
    if signature != "verified" {
        return Err(AppError::Validation(
            "Installer chưa xác thực chữ ký số hợp lệ.".into(),
        ));
    }
    if !hash_matches(
        actual.as_deref().unwrap_or_default(),
        expected.as_deref().unwrap_or_default(),
    ) {
        return Err(AppError::Validation("SHA-256 installer không khớp.".into()));
    }
    let provider_id = provider_id.filter(|id| id != "custom_url");
    if let Some(id) = provider_id.as_deref() {
        let check = provider::check_capability(pool, id, ProviderCapability::Update).await?;
        if !check.allowed {
            audit(
                pool,
                "update.execute",
                &request.job_id,
                "capability_denied",
                "denied",
                json!({"provider": id, "reason": check.reason}),
            )
            .await?;
            return Err(AppError::Trust(format!(
                "Provider `{id}` không còn capability Update: {}",
                check.reason
            )));
        }
    }
    if !adoption_allows(pool, &installation_id, ProviderCapability::Update).await? {
        audit(
            pool,
            "update.execute",
            &request.job_id,
            "adoption_denied",
            "denied",
            json!({"installation": installation_id}),
        )
        .await?;
        return Err(AppError::AdoptionCapability(
            "App không có adoption record active với capability `update`.".into(),
        ));
    }

    let kind = InstallerKind::parse(kind_raw.as_deref().unwrap_or_default())
        .ok_or_else(|| AppError::Validation("Installer kind của job không hợp lệ.".into()))?;
    let staged = staging_path
        .as_deref()
        .ok_or_else(|| AppError::Validation("Job không có file staging.".into()))?;
    let command: Vec<String> =
        serde_json::from_str(&preview_json).unwrap_or_else(|_| silent_argv(kind, staged));
    if command.first().map(String::as_str) != Some(staged)
        && command.first().map(String::as_str) != Some("msiexec.exe")
    {
        return Err(AppError::Validation(
            "Command preview không khớp installer đã verify.".into(),
        ));
    }

    let mut run_config = config.clone();
    if let Some(executable) = command.first() {
        if !run_config.allowlist.iter().any(|e| e == executable) {
            run_config.allowlist.push(executable.clone());
        }
    }
    sqlx::query(
        "UPDATE update_jobs SET state = 'applying', operation_id = ?, updated_at = ? WHERE id = ? \
         AND state = 'verifying'",
    )
    .bind(operation_id)
    .bind(now_millis())
    .bind(&request.job_id)
    .execute(pool)
    .await?;

    let process_request = crate::infrastructure::provider::process::ProcessRequest {
        executable: command.first().cloned().unwrap_or_default(),
        args: command.iter().skip(1).cloned().collect(),
        working_directory: None,
        timeout_ms: config.default_timeout_ms.min(600_000),
        requires_elevation: false,
    };
    let result = provider::run_cli(pool, &run_config, process_request, false, cancel).await;
    match result {
        Ok(output) if output.exit_code.unwrap_or(1) == 0 => {
            sqlx::query(
                "UPDATE update_jobs SET state = 'completed', finished_at = ?, updated_at = ?, \
                 error_code = NULL, error_message = NULL WHERE id = ?",
            )
            .bind(now_millis())
            .bind(now_millis())
            .bind(&request.job_id)
            .execute(pool)
            .await?;
            audit(
                pool,
                "update.executed",
                &request.job_id,
                "silent_install",
                "success",
                json!({"toVersion": to_version}),
            )
            .await?;
        }
        Ok(output) => {
            let message = format!("Installer thoát với code {:?}", output.exit_code);
            mark_failed(pool, &request.job_id, "E-UPD-005", &message).await?;
            return Err(AppError::Provider(message));
        }
        Err(AppError::Cancelled) => {
            // `update_cancel` đã bật flag; installer bị kill — ghi trạng thái cancelled,
            // không ghi failed để tránh hiểu nhầm là lỗi xác thực/cài đặt.
            mark_cancelled(pool, &request.job_id).await?;
            return Err(AppError::Cancelled);
        }
        Err(error) => {
            mark_failed(pool, &request.job_id, error.code(), &error.to_string()).await?;
            return Err(error);
        }
    }
    load_job(pool, &request.job_id).await
}

async fn mark_failed(pool: &SqlitePool, job_id: &str, code: &str, message: &str) -> AppResult<()> {
    sqlx::query(
        "UPDATE update_jobs SET state = 'failed', error_code = ?, error_message = ?, \
         finished_at = ?, updated_at = ? WHERE id = ?",
    )
    .bind(code)
    .bind(message)
    .bind(now_millis())
    .bind(now_millis())
    .bind(job_id)
    .execute(pool)
    .await?;
    audit(
        pool,
        "update.executed",
        job_id,
        "silent_install",
        "failure",
        json!({"code": code}),
    )
    .await?;
    Ok(())
}

async fn mark_cancelled(pool: &SqlitePool, job_id: &str) -> AppResult<()> {
    sqlx::query(
        "UPDATE update_jobs SET state = 'cancelled', finished_at = ?, updated_at = ? WHERE id = ?",
    )
    .bind(now_millis())
    .bind(now_millis())
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Huỷ job: bật cancel flag để kill installer đang chạy, rồi xoá file staging.
/// Với job `applying` cần flag từ AppState — nếu thiếu thì từ chối để không để process chạy tiếp.
pub async fn cancel_update(
    pool: &SqlitePool,
    job_id: &str,
    cancel: Option<&Arc<AtomicBool>>,
) -> AppResult<UpdateJobDto> {
    let row: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT state, staging_path FROM update_jobs WHERE id = ?")
            .bind(job_id)
            .fetch_optional(pool)
            .await?;
    let Some((state, staging_path)) = row else {
        return Err(AppError::NotFound(format!(
            "Update job `{job_id}` không tồn tại."
        )));
    };
    if state == "applying" {
        let flag = cancel.ok_or_else(|| {
            AppError::Validation("Không tìm thấy cancel flag của installer đang chạy.".into())
        })?;
        flag.store(true, Ordering::Relaxed);
        mark_cancelled(pool, job_id).await?;
        audit(
            pool,
            "update.cancelled",
            job_id,
            "cancel_applying",
            "success",
            json!({"signal": true}),
        )
        .await?;
        return load_job(pool, job_id).await;
    }
    if !matches!(state.as_str(), "queued" | "staging" | "verifying") {
        return Err(AppError::Validation(format!(
            "Không thể huỷ job ở trạng thái `{state}`."
        )));
    }
    if let Some(path) = staging_path {
        if let Some(dir) = Path::new(&path).parent() {
            let _ = tokio::fs::remove_dir_all(dir).await;
        }
    }
    mark_cancelled(pool, job_id).await?;
    audit(
        pool,
        "update.cancelled",
        job_id,
        "cancel",
        "success",
        json!({}),
    )
    .await?;
    load_job(pool, job_id).await
}

pub async fn load_job(pool: &SqlitePool, job_id: &str) -> AppResult<UpdateJobDto> {
    let row: Option<JobRow> = sqlx::query_as(
        "SELECT id, installation_id, state, from_version, to_version, error_code, \
                signature_status, actual_sha256, staging_path, command_preview_json, created_at \
         FROM update_jobs WHERE id = ?",
    )
    .bind(job_id)
    .fetch_optional(pool)
    .await?;
    let (id, installation_id, state, from, to, error, signature, actual, staging, preview, created) =
        row.ok_or_else(|| AppError::NotFound(format!("Update job `{job_id}` không tồn tại.")))?;
    let command_preview: Vec<String> =
        serde_json::from_str(preview.as_deref().unwrap_or("[]")).unwrap_or_default();
    Ok(UpdateJobDto {
        id,
        installation_id,
        state,
        from_version: from,
        to_version: to,
        error_code: error,
        created_at: created,
        signature_status: signature,
        actual_sha256: actual,
        staging_path: staging,
        command_preview,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    async fn test_pool(name: &str) -> SqlitePool {
        let dir = tempfile::tempdir().unwrap();
        crate::infrastructure::database::init_pool(&dir.path().join(name))
            .await
            .unwrap()
    }

    async fn seed_installation(pool: &SqlitePool) -> (String, String) {
        let now = now_millis();
        let app_id = new_id();
        sqlx::query(
            "INSERT INTO applications (id, canonical_name, normalized_name, created_at, updated_at) \
             VALUES (?, 'Antigravity', 'antigravity', ?, ?)",
        )
        .bind(&app_id)
        .bind(now)
        .bind(now)
        .execute(pool)
        .await
        .unwrap();
        let installation_id = new_id();
        sqlx::query(
            "INSERT INTO installations \
             (id, application_id, normalized_install_path, install_path, install_type, \
              management_status, installed_version, version_confidence, update_capability, \
              first_seen_at, created_at, updated_at) \
             VALUES (?, ?, 'c:\\apps\\antigravity', 'C:\\Apps\\Antigravity', 'portable', \
                     'managed', '1.1.0', 'high', 'supported', ?, ?, ?)",
        )
        .bind(&installation_id)
        .bind(&app_id)
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(pool)
        .await
        .unwrap();
        (installation_id, app_id)
    }

    #[tokio::test]
    async fn prepare_requires_explicit_consent() {
        let pool = test_pool("prepare-consent.sqlite3").await;
        let (installation_id, _) = seed_installation(&pool).await;
        let config = AppConfig::default();
        let request = UpdatePrepareRequest {
            installation_id,
            consent: false,
            installer_kind: "nsis".into(),
            expected_sha256: None,
        };
        let result = prepare_update(
            &pool,
            &config.provider,
            request,
            &std::path::PathBuf::from(&config.storage.downloads),
        )
        .await;
        assert!(matches!(result, Err(AppError::AdoptionConsent)));
    }

    #[tokio::test]
    async fn execute_rejects_job_that_was_never_verified() {
        let pool = test_pool("execute-state.sqlite3").await;
        let (installation_id, app_id) = seed_installation(&pool).await;
        let job_id = new_id();
        let now = now_millis();
        sqlx::query(
            "INSERT INTO update_jobs \
             (id, installation_id, application_id, state, signature_status, staging_path, \
              installer_kind, created_at, updated_at) \
             VALUES (?, ?, ?, 'queued', 'unknown', 'C:\\staging\\app.exe', 'nsis', ?, ?)",
        )
        .bind(&job_id)
        .bind(&installation_id)
        .bind(&app_id)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();

        let result = execute_update(
            &pool,
            &AppConfig::default().provider,
            UpdateExecuteRequest {
                job_id: job_id.clone(),
                consent: true,
            },
            &Arc::new(AtomicBool::new(false)),
            &new_id(),
        )
        .await;
        assert!(matches!(result, Err(AppError::Validation(_))));
        let state: (String,) = sqlx::query_as("SELECT state FROM update_jobs WHERE id = ?")
            .bind(&job_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(state.0, "queued");
    }

    #[tokio::test]
    async fn adoption_grant_is_required_for_update_capability() {
        let pool = test_pool("adoption-gate.sqlite3").await;
        let (installation_id, app_id) = seed_installation(&pool).await;
        assert!(
            !adoption_allows(&pool, &installation_id, ProviderCapability::Update)
                .await
                .unwrap()
        );

        let now = now_millis();
        sqlx::query(
            "INSERT INTO adoption_records \
             (id, installation_id, application_id, from_status, to_status, state, \
              granted_capabilities_json, consented_at, created_at, updated_at) \
             VALUES (?, ?, ?, 'discovered', 'managed', 'active', '[\"update\"]', ?, ?, ?)",
        )
        .bind(new_id())
        .bind(&installation_id)
        .bind(&app_id)
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            adoption_allows(&pool, &installation_id, ProviderCapability::Update)
                .await
                .unwrap()
        );
        assert!(
            !adoption_allows(&pool, &installation_id, ProviderCapability::Uninstall)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn preview_blocks_installer_without_url_or_hash() {
        let pool = test_pool("preview-blockers.sqlite3").await;
        let (installation_id, _) = seed_installation(&pool).await;
        let config = AppConfig::default();
        let preview = preview_update(
            &pool,
            &config.provider,
            &installation_id,
            InstallerKind::Nsis,
        )
        .await
        .unwrap();
        assert!(!preview.can_install);
        assert!(preview.blockers.iter().any(|b| b.contains("URL installer")));
        assert!(preview.blockers.iter().any(|b| b.contains("SHA-256")));
        assert_eq!(
            preview.command_preview,
            vec![r"C:\downloads\staging\setup.exe", "/S"]
        );
    }

    #[tokio::test]
    async fn cancel_signals_running_installer_and_marks_job_cancelled() {
        let pool = test_pool("cancel-applying.sqlite3").await;
        let (installation_id, app_id) = seed_installation(&pool).await;
        let job_id = new_id();
        let now = now_millis();
        sqlx::query(
            "INSERT INTO update_jobs \
             (id, installation_id, application_id, state, signature_status, operation_id, \
              installer_kind, created_at, updated_at) \
             VALUES (?, ?, ?, 'applying', 'verified', ?, 'nsis', ?, ?)",
        )
        .bind(&job_id)
        .bind(&installation_id)
        .bind(&app_id)
        .bind(new_id())
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();

        let cancel = Arc::new(AtomicBool::new(false));
        let job = cancel_update(&pool, &job_id, Some(&cancel)).await.unwrap();
        assert_eq!(job.state, "cancelled");
        assert!(cancel.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn cancel_applying_without_flag_is_rejected() {
        let pool = test_pool("cancel-applying-no-flag.sqlite3").await;
        let (installation_id, app_id) = seed_installation(&pool).await;
        let job_id = new_id();
        let now = now_millis();
        sqlx::query(
            "INSERT INTO update_jobs \
             (id, installation_id, application_id, state, installer_kind, created_at, updated_at) \
             VALUES (?, ?, ?, 'applying', 'nsis', ?, ?)",
        )
        .bind(&job_id)
        .bind(&installation_id)
        .bind(&app_id)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();

        let result = cancel_update(&pool, &job_id, None).await;
        assert!(matches!(result, Err(AppError::Validation(_))));
        let state: (String,) = sqlx::query_as("SELECT state FROM update_jobs WHERE id = ?")
            .bind(&job_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(state.0, "applying");
    }
}

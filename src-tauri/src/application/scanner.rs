use crate::{
    application::catalog,
    config::ScanConfig,
    domain::{
        ids::new_id,
        scanning::{
            build_finding, deduplicate, normalize_name, normalize_path, DriveStatusDto, Finding,
            FindingDto, MappingSuggestionDto, ScanEvidence, ScanMappingRequest, ScanMode,
            ScanProgress, ScanReportDto, ScanStage, StartScanRequest,
        },
        time::now_millis,
    },
    error::{AppError, AppResult},
    infrastructure::scanner::sources::{collect_deep, collect_quick, exclusions_hash, RawFinding},
};
use serde::{Deserialize, Serialize};
use sqlx::{SqlitePool, Transaction};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

const DEFAULT_MAX_DEPTH: usize = 5;

pub type ProgressSink = Arc<dyn Fn(ScanProgress) + Send + Sync>;

/// Số file thực tế đếm được: tổng cộng và phân bổ theo volume được walk.
#[derive(Debug, Default)]
struct FileStats {
    total: i64,
    by_drive: BTreeMap<String, i64>,
}

#[derive(Debug, Clone)]
pub struct PlannedScan {
    pub session_id: String,
    pub request: StartScanRequest,
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckpointState {
    stage: String,
    volume: Option<String>,
    exclusions_hash: String,
    concurrency: usize,
    max_depth: usize,
    targets: Vec<String>,
}

fn emit(progress: &Option<ProgressSink>, value: ScanProgress) {
    if let Some(sink) = progress {
        sink(value);
    }
}

fn make_progress(
    session_id: &str,
    stage: ScanStage,
    target: Option<String>,
    status: &str,
    files_seen: i64,
    findings: i64,
) -> ScanProgress {
    ScanProgress {
        session_id: session_id.to_string(),
        stage: stage.as_str().to_string(),
        target,
        status: status.to_string(),
        files_seen,
        findings,
    }
}

/// Dùng chung cho scan request và config targets để nhất quán validation.
pub fn validate_targets(targets: &[String]) -> AppResult<Vec<String>> {
    let mut result = Vec::with_capacity(targets.len());
    for target in targets {
        let path = Path::new(target);
        if !path.is_absolute() || !path.exists() {
            return Err(AppError::Validation(format!(
                "Đường dẫn scan không tồn tại hoặc không tuyệt đối: {target}"
            )));
        }
        result.push(path.to_string_lossy().into_owned());
    }
    Ok(result)
}

fn default_deep_roots() -> Vec<String> {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("C:\\"));
    [
        PathBuf::from("C:\\Program Files"),
        PathBuf::from("C:\\Program Files (x86)"),
        home.join("AppData\\Local\\Programs"),
    ]
    .into_iter()
    .filter(|path| path.exists())
    .map(|path| path.to_string_lossy().into_owned())
    .collect()
}

fn removable_drives() -> Vec<String> {
    ('A'..='Z')
        .filter(|letter| *letter != 'C')
        .map(|letter| format!("{letter}:\\"))
        .filter(|root| Path::new(root).exists())
        .collect()
}

fn plan_targets(request: &StartScanRequest) -> AppResult<Vec<String>> {
    match request.mode {
        ScanMode::Quick => Ok(Vec::new()),
        ScanMode::Targeted => {
            let targets = validate_targets(&request.targets)?;
            if targets.is_empty() {
                return Err(AppError::Validation(
                    "Targeted scan cần ít nhất một đường dẫn hợp lệ.".into(),
                ));
            }
            Ok(targets)
        }
        ScanMode::Removable => Ok(removable_drives()),
        ScanMode::Deep | ScanMode::Incremental => {
            if request.targets.is_empty() {
                Ok(default_deep_roots())
            } else {
                validate_targets(&request.targets)
            }
        }
    }
}

/// Inventory máy (registry/AppX/WinGet/Scoop/Start Menu/known dirs) là toàn máy.
/// Chỉ chạy cho Quick scan hoặc deep scan KHÔNG có target — nếu user đã chọn
/// folder thì mọi finding phải đến từ folder đó, không được trộn nhiễu toàn máy.
fn should_collect_inventory(mode: ScanMode, targets_selected: bool) -> bool {
    match mode {
        ScanMode::Quick => true,
        ScanMode::Deep | ScanMode::Incremental => !targets_selected,
        ScanMode::Targeted | ScanMode::Removable => false,
    }
}

pub async fn plan_scan(pool: &SqlitePool, request: StartScanRequest) -> AppResult<PlannedScan> {
    let targets = plan_targets(&request)?;
    let now = now_millis();
    let id = new_id();
    let target_path = if targets.is_empty() {
        None
    } else {
        Some(targets.join(";"))
    };

    sqlx::query(
        "INSERT INTO scan_sessions (id, mode, status, target_path, started_at, files_seen, findings_count, error_summary_json, created_at) \
         VALUES (?, ?, 'running', ?, ?, 0, 0, '{}', ?)",
    )
    .bind(&id)
    .bind(request.mode.as_str())
    .bind(target_path)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;

    Ok(PlannedScan {
        session_id: id,
        request,
        targets,
    })
}

pub async fn resume_plan(
    pool: &SqlitePool,
    session_id: &str,
    config: &ScanConfig,
) -> AppResult<PlannedScan> {
    let row: Option<(String, Option<String>, String)> =
        sqlx::query_as("SELECT mode, target_path, status FROM scan_sessions WHERE id = ?")
            .bind(session_id)
            .fetch_optional(pool)
            .await?;
    let (mode, target_path, status) = row.ok_or_else(|| {
        AppError::NotFound(format!("Không tìm thấy scan session `{session_id}`."))
    })?;
    if !matches!(status.as_str(), "cancelled" | "failed" | "paused") {
        return Err(AppError::Validation(format!(
            "Session đang ở trạng thái `{status}`, không thể resume."
        )));
    }

    let targets = target_path
        .map(|value| {
            value
                .split(';')
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let request = StartScanRequest {
        mode: ScanMode::parse(&mode).ok_or_else(|| {
            AppError::Validation(format!("Mode `{mode}` không hợp lệ để resume."))
        })?,
        targets,
        max_depth: None,
        exclusions: Some(config.exclusions.clone()),
    };
    let targets = plan_targets(&request)?;

    sqlx::query(
        "UPDATE scan_sessions SET status = 'running', finished_at = NULL, started_at = ? WHERE id = ?",
    )
    .bind(now_millis())
    .bind(session_id)
    .execute(pool)
    .await?;

    Ok(PlannedScan {
        session_id: session_id.to_string(),
        request,
        targets,
    })
}

async fn write_checkpoint(
    pool: &SqlitePool,
    session_id: &str,
    last_path: String,
    files_seen: i64,
    state: &CheckpointState,
) -> AppResult<()> {
    let state_json = serde_json::to_string(state)
        .map_err(|e| AppError::Validation(format!("serialize checkpoint failed: {e}")))?;
    sqlx::query(
        "INSERT INTO scan_checkpoints (scan_session_id, last_path, files_seen, state_json, updated_at) \
         VALUES (?, ?, ?, ?, ?) \
         ON CONFLICT(scan_session_id) DO UPDATE SET \
             last_path = excluded.last_path, files_seen = excluded.files_seen, \
             state_json = excluded.state_json, updated_at = excluded.updated_at",
    )
    .bind(session_id)
    .bind(last_path)
    .bind(files_seen)
    .bind(state_json)
    .bind(now_millis())
    .execute(pool)
    .await?;
    Ok(())
}

async fn resume_after(
    pool: &SqlitePool,
    session_id: &str,
    expected_hash: &str,
) -> AppResult<Option<String>> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT c.last_path, c.state_json FROM scan_checkpoints c WHERE c.scan_session_id = ?",
    )
    .bind(session_id)
    .fetch_optional(pool)
    .await?;
    let Some((last_path, state_json)) = row else {
        return Ok(None);
    };
    let state: CheckpointState = match serde_json::from_str(&state_json) {
        Ok(state) => state,
        Err(_) => return Ok(None),
    };
    if state.exclusions_hash != expected_hash {
        return Ok(None);
    }
    Ok(Some(last_path))
}

fn merge_errors(base: &mut serde_json::Value, extra: serde_json::Value) {
    if let (Some(left), Some(right)) = (base.as_object_mut(), extra.as_object()) {
        for (key, value) in right {
            let delta = value.as_i64().unwrap_or(0);
            let entry = left
                .entry(key.clone())
                .or_insert_with(|| serde_json::json!(0));
            let current = entry.as_i64().unwrap_or(0);
            *entry = serde_json::json!(current + delta);
        }
    }
}

fn install_type_for(finding: &Finding) -> &'static str {
    match finding.source.as_str() {
        "appx" => "msix",
        "winget" | "scoop" => "package_manager",
        "registry" => "installer",
        "known_dir" => "portable",
        "pe_file" if finding.evidence.portable_marker => "portable",
        "pe_file" => "unknown",
        _ => "unknown",
    }
}

/// EXE phụ trợ không phải app chính — không đưa lên inventory.
const SECONDARY_EXE_TOKENS: [&str; 21] = [
    "uninstall",
    "unins",
    "updater",
    "update",
    "helper",
    "crash",
    "repair",
    "cleanup",
    "elevate",
    "server",
    "tunnel",
    "clink",
    "copilot",
    "odoo",
    "cef",
    "shim",
    "uac",
    "service",
    "daemon",
    "remote",
    "loader",
];

/// Các EXE nằm ngay trong thư mục internal (bin/jbr/resources/…) là thành phần
/// của app, không phải app độc lập — tránh 30 finding mà chỉ vài app thật.
const INTERNAL_FOLDER_TOKENS: [&str; 10] = [
    "bin",
    "jbr",
    "resources",
    "extensions",
    "extras",
    "data",
    "locales",
    "runtime",
    "plugins",
    "_",
];

fn is_secondary_exe(path: &Path) -> bool {
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_lowercase();
    SECONDARY_EXE_TOKENS
        .iter()
        .any(|token| stem.contains(token))
}

fn is_internal_exe_folder(path: &Path) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .and_then(|value| value.to_str())
        .is_some_and(|name| INTERNAL_FOLDER_TOKENS.contains(&name.to_ascii_lowercase().as_str()))
}

fn primary_score(path: &Path, folder_name: &str, raw: &RawFinding) -> (i64, String) {
    let stem = normalize_name(
        path.file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or_default(),
    );
    let mut score = 0i64;
    if stem == folder_name {
        score += 100;
    }
    if let Some(product) = raw
        .evidence
        .product_name
        .as_deref()
        .map(normalize_name)
        .filter(|value| !value.is_empty())
    {
        if product == folder_name {
            score += 80;
        } else if product.contains(folder_name) || folder_name.contains(&product) {
            score += 40;
        }
    }
    score += raw
        .evidence
        .file_size
        .unwrap_or_default()
        .min(u64::from(u32::MAX)) as i64
        / 1_000_000;
    (score, path.to_string_lossy().into_owned())
}

/// Mỗi thư mục app chỉ giữ một EXE chính. Các finding registry/package manager
/// được giữ nguyên — chỉ PE finding mới được gom theo folder.
fn consolidate_pe_findings(raw: Vec<RawFinding>) -> Vec<RawFinding> {
    let mut grouped: BTreeMap<String, Vec<RawFinding>> = BTreeMap::new();
    let mut others = Vec::new();
    for finding in raw {
        if finding.source == "pe_file" {
            if let Some(path) = finding.path.as_deref() {
                let exe = Path::new(path);
                if is_secondary_exe(exe) || is_internal_exe_folder(exe) {
                    continue;
                }
                let folder = exe
                    .parent()
                    .map(|value| value.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if !folder.is_empty() {
                    grouped.entry(folder).or_default().push(finding);
                    continue;
                }
            }
        }
        others.push(finding);
    }

    for (folder, candidates) in grouped {
        let usable: Vec<RawFinding> = candidates
            .into_iter()
            .filter(|item| {
                item.path
                    .as_deref()
                    .is_some_and(|path| !is_secondary_exe(Path::new(path)))
            })
            .collect();
        let Some(best) = usable.into_iter().max_by(|left, right| {
            let left_path = Path::new(left.path.as_deref().unwrap_or_default());
            let right_path = Path::new(right.path.as_deref().unwrap_or_default());
            primary_score(left_path, &normalize_name(&folder), left).cmp(&primary_score(
                right_path,
                &normalize_name(&folder),
                right,
            ))
        }) else {
            continue;
        };

        let mut chosen = best;
        let executable = chosen.path.clone().unwrap_or_default();
        let display_name = chosen
            .evidence
            .product_name
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| {
                Path::new(&executable)
                    .file_stem()
                    .and_then(|value| value.to_str())
                    .unwrap_or(&folder)
                    .to_string()
            });
        chosen.name = normalize_name(&display_name);
        chosen.evidence.app_folder = Some(folder.clone());
        chosen.evidence.category = Some(catalog::app_category(&display_name, Some(&folder)).into());
        chosen.evidence.executable = Some(executable);
        chosen.path = Some(folder);
        others.push(chosen);
    }
    others
}

fn confidence_band(finding: &Finding) -> &'static str {
    match finding.confidence {
        crate::domain::scanning::Confidence::High => "high",
        crate::domain::scanning::Confidence::Medium => "medium",
        crate::domain::scanning::Confidence::Low | crate::domain::scanning::Confidence::Unknown => {
            "low"
        }
    }
}

/// Confidence của riêng version — không phải confidence của identity nguồn.
/// Registry/AppX/package manager có version từ metadata → high; PE/Start Menu → medium.
fn version_confidence_band(finding: &Finding) -> &'static str {
    if finding
        .evidence
        .version
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
    {
        return "unknown";
    }
    if crate::domain::scanning::is_authoritative_inventory_source(&finding.source) {
        "high"
    } else {
        "medium"
    }
}

/// AppX/Start Menu thường không có InstallLocation. Vẫn giữ finding và tạo installation
/// với identity path (`appx://<PackageFamilyName>`) thay vì bỏ qua toàn bộ finding.
fn inventory_path(finding: &Finding) -> Option<String> {
    if let Some(path) = finding
        .raw_path
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        return Some(path.to_string());
    }
    if let Some(folder) = finding
        .evidence
        .app_folder
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        return Some(folder.to_string());
    }
    let package = finding
        .evidence
        .package_id
        .as_deref()
        .filter(|value| !value.trim().is_empty())?;
    let provider = finding
        .evidence
        .provider_id
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(finding.source.as_str());
    Some(format!("{provider}://{package}"))
}

async fn ensure_package_source(
    tx: &mut Transaction<'_, sqlx::Sqlite>,
    provider_id: &str,
    display_name: &str,
) -> AppResult<()> {
    let now = now_millis();
    sqlx::query(
        "INSERT OR IGNORE INTO package_sources \
         (id, code, display_name, kind, trust_level, adapter_version, enabled, created_at, updated_at) \
         VALUES (?, ?, ?, 'builtin', 'official', '1', 1, ?, ?)",
    )
    .bind(provider_id)
    .bind(provider_id)
    .bind(display_name)
    .bind(now)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn upsert_application(
    tx: &mut Transaction<'_, sqlx::Sqlite>,
    name: &str,
    publisher: Option<&str>,
    package_id: Option<&str>,
    provider_id: Option<&str>,
    category: Option<&str>,
) -> AppResult<String> {
    let canonical = if name.trim().is_empty() {
        "Unknown Application"
    } else {
        name.trim()
    };
    let normalized = normalize_name(canonical);
    let publisher = publisher.filter(|value| !value.trim().is_empty());
    let publisher_key = publisher.unwrap_or_default();
    let existing: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM applications WHERE normalized_name = ? AND IFNULL(publisher, '') = ?",
    )
    .bind(&normalized)
    .bind(publisher_key)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((id,)) = existing {
        if let Some(category) = category.filter(|value| !value.trim().is_empty()) {
            sqlx::query("UPDATE applications SET category = COALESCE(category, ?) WHERE id = ?")
                .bind(category)
                .bind(&id)
                .execute(&mut **tx)
                .await?;
        }
        return Ok(id);
    }

    let id = new_id();
    let now = now_millis();
    sqlx::query(
        "INSERT INTO applications (id, canonical_name, normalized_name, publisher, category, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(canonical)
    .bind(&normalized)
    .bind(publisher)
    .bind(category)
    .bind(now)
    .bind(now)
    .execute(&mut **tx)
    .await?;

    if let Some(package) = package_id.filter(|value| !value.is_empty()) {
        let kind = "package_id";
        let normalized_value = normalize_name(package);
        sqlx::query(
            "INSERT OR IGNORE INTO application_identifiers \
             (id, application_id, kind, value, normalized_value, provider_id, confidence, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, 'high', ?)",
        )
        .bind(new_id())
        .bind(&id)
        .bind(kind)
        .bind(package)
        .bind(&normalized_value)
        .bind(provider_id)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }

    Ok(id)
}

#[allow(clippy::too_many_arguments)]
async fn upsert_installation(
    tx: &mut Transaction<'_, sqlx::Sqlite>,
    application_id: &str,
    install_path: &str,
    executable_path: Option<&str>,
    install_type: &str,
    version: Option<&str>,
    version_confidence: &str,
    provider_id: Option<&str>,
    package_id: Option<&str>,
    portable_root: bool,
) -> AppResult<String> {
    let normalized = normalize_path(install_path);
    let now = now_millis();

    // Scan cũ lưu install_path = đường dẫn EXE. Khi quét lại đã gom về folder app,
    // cập nhật tại chỗ thay vì tạo installation trùng cho cùng EXE.
    if let Some(executable) = executable_path {
        let legacy: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM installations \
             WHERE application_id = ? AND executable_path IS NOT NULL \
             AND lower(executable_path) = ? LIMIT 1",
        )
        .bind(application_id)
        .bind(normalize_path(executable))
        .fetch_optional(&mut **tx)
        .await?;
        if let Some((legacy_id,)) = legacy {
            let folder_exists: Option<(String,)> = sqlx::query_as(
                "SELECT id FROM installations \
                 WHERE application_id = ? AND normalized_install_path = ? LIMIT 1",
            )
            .bind(application_id)
            .bind(&normalized)
            .fetch_optional(&mut **tx)
            .await?;
            if folder_exists.is_none() {
                sqlx::query(
                    "UPDATE installations SET install_path = ?, normalized_install_path = ?, \
                     installed_version = COALESCE(?, installed_version), \
                     version_confidence = ?, executable_path = COALESCE(?, executable_path), \
                     last_scanned_at = ?, updated_at = ? WHERE id = ?",
                )
                .bind(install_path)
                .bind(&normalized)
                .bind(version)
                .bind(version_confidence)
                .bind(executable_path)
                .bind(now)
                .bind(now)
                .bind(&legacy_id)
                .execute(&mut **tx)
                .await?;
                return Ok(legacy_id);
            }
        }
    }

    let existing: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM installations WHERE application_id = ? AND normalized_install_path = ?",
    )
    .bind(application_id)
    .bind(&normalized)
    .fetch_optional(&mut **tx)
    .await?;

    if let Some((id,)) = existing {
        sqlx::query(
            "UPDATE installations SET installed_version = COALESCE(?, installed_version), \
             version_confidence = ?, executable_path = COALESCE(?, executable_path), \
             last_scanned_at = ?, updated_at = ? WHERE id = ?",
        )
        .bind(version)
        .bind(version_confidence)
        .bind(executable_path)
        .bind(now)
        .bind(now)
        .bind(&id)
        .execute(&mut **tx)
        .await?;
        return Ok(id);
    }

    let id = new_id();
    sqlx::query(
        "INSERT INTO installations \
         (id, application_id, normalized_install_path, install_path, executable_path, install_type, \
          management_status, installed_version, version_confidence, provider_id, package_id, \
          update_capability, is_portable_root, first_seen_at, last_scanned_at, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, 'discovered', ?, ?, ?, ?, 'unknown', ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(application_id)
    .bind(&normalized)
    .bind(install_path)
    .bind(executable_path)
    .bind(install_type)
    .bind(version)
    .bind(version_confidence)
    .bind(provider_id)
    .bind(package_id)
    .bind(i64::from(portable_root))
    .bind(now)
    .bind(now)
    .bind(now)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

fn drive_key(path: Option<&str>) -> String {
    let path = path.unwrap_or_default();
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        format!("{}:", (bytes[0] as char).to_ascii_uppercase())
    } else {
        "system".to_string()
    }
}

/// Nhóm finding theo volume. Đường dẫn `NULL` (registry/AppX không có
/// InstallLocation) được xếp vào nhóm `system` — đây là inventory event, không
/// phải một volume được walk, nên `files_seen` luôn là 0 cho nhóm này.
fn drive_status(entries: &[(Option<String>, i64)]) -> Vec<DriveStatusDto> {
    let mut grouped: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for (path, files) in entries {
        let slot = grouped.entry(drive_key(path.as_deref())).or_default();
        slot.0 += *files;
        slot.1 += 1;
    }
    grouped
        .into_iter()
        .map(|(volume, (files_seen, findings))| DriveStatusDto {
            volume,
            status: "completed".to_string(),
            files_seen,
            findings,
        })
        .collect()
}

async fn reconcile(
    pool: &SqlitePool,
    session_id: &str,
    findings: Vec<Finding>,
    targets: &[String],
    errors: serde_json::Value,
    stats: &FileStats,
    status: &str,
) -> AppResult<(ScanReportDto, i64)> {
    let files_seen = stats.total;
    let mut tx = pool.begin().await?;
    let mut linked_findings = 0i64;
    let findings_count = findings.len() as i64;

    // Mỗi volume được walk có một entry riêng với số file THỰC tế. Các finding
    // chỉ đóng góp số lượng finding, không được mang số file của volume khác.
    let mut drive_entries: Vec<(Option<String>, i64)> = stats
        .by_drive
        .iter()
        .map(|(volume, files)| (Some(format!("{volume}\\")), *files))
        .collect();
    drive_entries.reserve(findings.len());

    for mut finding in findings {
        drive_entries.push((finding.raw_path.clone(), 0));

        if finding.status == crate::domain::scanning::FindingStatus::Linked {
            let path = match inventory_path(&finding) {
                Some(path) => path,
                None => {
                    finding.status = crate::domain::scanning::FindingStatus::Unresolved;
                    String::new()
                }
            };
            if finding.status == crate::domain::scanning::FindingStatus::Linked {
                if let Some(provider) = finding.evidence.provider_id.as_deref() {
                    ensure_package_source(&mut tx, provider, provider).await?;
                }
                let name = finding
                    .evidence
                    .product_name
                    .as_deref()
                    .unwrap_or(&finding.raw_name);
                let category = finding
                    .evidence
                    .category
                    .clone()
                    .or_else(|| {
                        Some(catalog::app_category(name, finding.raw_path.as_deref()).into())
                    })
                    .filter(|value: &String| value != "unknown");
                let application_id = upsert_application(
                    &mut tx,
                    name,
                    finding.evidence.publisher.as_deref(),
                    finding.evidence.package_id.as_deref(),
                    finding.evidence.provider_id.as_deref(),
                    category.as_deref(),
                )
                .await?;
                let installation_id = upsert_installation(
                    &mut tx,
                    &application_id,
                    &path,
                    finding.evidence.executable.as_deref(),
                    install_type_for(&finding),
                    finding.evidence.version.as_deref(),
                    version_confidence_band(&finding),
                    finding.evidence.provider_id.as_deref(),
                    finding.evidence.package_id.as_deref(),
                    finding.evidence.portable_marker,
                )
                .await?;
                finding.application_id = Some(application_id);
                finding.installation_id = Some(installation_id);
                linked_findings += 1;
            }
        }

        let evidence_json = serde_json::to_string(&finding.evidence)
            .map_err(|e| AppError::Validation(format!("serialize evidence failed: {e}")))?;
        sqlx::query(
            "INSERT INTO discovery_findings \
             (id, scan_session_id, installation_id, application_id, source, raw_name, raw_path, \
              evidence_json, confidence, confidence_score, status, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&finding.id)
        .bind(session_id)
        .bind(&finding.installation_id)
        .bind(&finding.application_id)
        .bind(finding.source.clone())
        .bind(finding.raw_name.clone())
        .bind(finding.raw_path.clone())
        .bind(evidence_json)
        .bind(confidence_band(&finding))
        .bind(finding.confidence_score)
        .bind(finding.status.as_str())
        .bind(now_millis())
        .execute(&mut *tx)
        .await?;
    }

    let error_summary = serde_json::to_string(&errors)
        .map_err(|e| AppError::Validation(format!("serialize errors failed: {e}")))?;
    let mut per_drive = drive_status(&drive_entries);
    for target in targets {
        let key = drive_key(Some(target));
        if !per_drive.iter().any(|item| item.volume == key) {
            per_drive.push(DriveStatusDto {
                volume: key,
                status: "completed".to_string(),
                files_seen: 0,
                findings: 0,
            });
        }
    }
    per_drive.sort_by(|a, b| a.volume.cmp(&b.volume));
    let per_drive_json = serde_json::to_string(&per_drive)
        .map_err(|e| AppError::Validation(format!("serialize per_drive failed: {e}")))?;
    sqlx::query(
        "UPDATE scan_sessions SET status = ?, finished_at = ?, files_seen = ?, \
         findings_count = ?, error_summary_json = ?, per_drive_json = ? WHERE id = ?",
    )
    .bind(status)
    .bind(now_millis())
    .bind(files_seen)
    .bind(findings_count)
    .bind(error_summary)
    .bind(per_drive_json)
    .bind(session_id)
    .execute(&mut *tx)
    .await?;

    let metadata = serde_json::json!({
        "files_seen": files_seen,
        "findings": findings_count,
        "linked": linked_findings,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO audit_events (id, event_type, actor, target_type, target_id, action, status, metadata_json, created_at) \
         VALUES (?, ?, 'system', 'scan_session', ?, 'scan.finished', 'success', ?, ?)",
    )
    .bind(new_id())
    .bind(format!("scan.{status}"))
    .bind(session_id)
    .bind(metadata)
    .bind(now_millis())
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok((
        ScanReportDto {
            session_id: session_id.to_string(),
            status: status.to_string(),
            files_seen,
            findings: findings_count,
            errors,
            per_drive,
        },
        findings_count,
    ))
}

async fn mark_failed(pool: &SqlitePool, session_id: &str, error: &AppError) {
    let summary =
        serde_json::json!({ "error": error.code(), "message": error.to_string() }).to_string();
    let _ = sqlx::query(
        "UPDATE scan_sessions SET status = 'failed', finished_at = ?, error_summary_json = ? WHERE id = ?",
    )
    .bind(now_millis())
    .bind(summary)
    .bind(session_id)
    .execute(pool)
    .await;
}

pub async fn run_scan(
    pool: &SqlitePool,
    config: ScanConfig,
    planned: PlannedScan,
    cancel: Arc<AtomicBool>,
    progress: Option<ProgressSink>,
) -> AppResult<()> {
    let run = async {
        let session_id = planned.session_id.clone();
        let mode = planned.request.mode;
        let exclusions = planned
            .request
            .exclusions
            .clone()
            .unwrap_or_else(|| config.exclusions.clone());
        let max_depth = planned
            .request
            .max_depth
            .unwrap_or(DEFAULT_MAX_DEPTH)
            .clamp(1, 12);
        let concurrency = config.max_concurrency.clamp(1, 8);
        let hash = exclusions_hash(&exclusions, max_depth, concurrency);
        let state = CheckpointState {
            stage: ScanStage::Inventory.as_str().to_string(),
            volume: None,
            exclusions_hash: hash.clone(),
            concurrency,
            max_depth,
            targets: planned.targets.clone(),
        };

        let (mut raw, mut errors) = if should_collect_inventory(mode, !planned.targets.is_empty()) {
            emit(
                &progress,
                make_progress(&session_id, ScanStage::Inventory, None, "running", 0, 0),
            );
            let collected = tokio::task::spawn_blocking(collect_quick)
                .await
                .map_err(|e| AppError::Io(std::io::Error::other(e)))?;
            write_checkpoint(pool, &session_id, "inventory::done".into(), 0, &state).await?;
            collected
        } else {
            (Vec::new(), serde_json::json!({}))
        };

        let mut stats = FileStats::default();
        if mode != ScanMode::Quick {
            let target = if planned.targets.is_empty() {
                None
            } else {
                Some(planned.targets.join(";"))
            };
            emit(
                &progress,
                make_progress(
                    &session_id,
                    ScanStage::Deep,
                    target.clone(),
                    "running",
                    0,
                    0,
                ),
            );
            let after = if mode == ScanMode::Incremental {
                resume_after(pool, &session_id, &hash).await?
            } else {
                None
            };
            let roots: Vec<PathBuf> = planned.targets.iter().map(PathBuf::from).collect();
            let exclusions_clone = exclusions.clone();
            let cancel_clone = cancel.clone();
            let deep = tokio::task::spawn_blocking(move || {
                collect_deep(
                    &roots,
                    &exclusions_clone,
                    &cancel_clone,
                    max_depth,
                    after.as_deref(),
                )
            })
            .await
            .map_err(|e| AppError::Io(std::io::Error::other(e)))?;
            raw.extend(consolidate_pe_findings(deep.findings));
            stats = FileStats {
                total: deep.files_seen,
                by_drive: deep.files_by_drive,
            };
            let last_path = deep.last_path;
            merge_errors(
                &mut errors,
                serde_json::to_value(deep.errors).unwrap_or_default(),
            );
            let deep_state = CheckpointState {
                stage: ScanStage::Deep.as_str().to_string(),
                volume: last_path
                    .as_deref()
                    .and_then(|path| drive_key(Some(path)).strip_suffix(':').map(str::to_string)),
                ..state.clone()
            };
            write_checkpoint(
                pool,
                &session_id,
                last_path.unwrap_or_else(|| "deep::start".into()),
                stats.total,
                &deep_state,
            )
            .await?;
        }

        emit(
            &progress,
            make_progress(
                &session_id,
                ScanStage::Reconciliation,
                None,
                "running",
                stats.total,
                raw.len() as i64,
            ),
        );
        let findings: Vec<Finding> = raw
            .into_iter()
            .map(|item| {
                build_finding(
                    new_id(),
                    session_id.clone(),
                    item.source,
                    item.name,
                    item.path,
                    item.evidence,
                )
            })
            .collect();
        let findings = deduplicate(findings);
        let status = if cancel.load(Ordering::Relaxed) {
            "cancelled"
        } else {
            "completed"
        };
        let (report, count) = reconcile(
            pool,
            &session_id,
            findings,
            &planned.targets,
            errors,
            &stats,
            status,
        )
        .await?;
        emit(
            &progress,
            ScanProgress {
                session_id,
                stage: ScanStage::Reconciliation.as_str().to_string(),
                target: None,
                status: status.to_string(),
                files_seen: report.files_seen,
                findings: count,
            },
        );
        Ok::<(), AppError>(())
    }
    .await;

    if let Err(error) = &run {
        mark_failed(pool, &planned.session_id, error).await;
    }
    run
}

pub async fn list_findings(pool: &SqlitePool, session_id: &str) -> AppResult<Vec<FindingDto>> {
    // DTO được dựng lại từ evidence_json để giữ nguyên shape với scanner domain.
    let items: Vec<FindingDto> = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            String,
            Option<String>,
            String,
            f64,
            String,
            Option<String>,
            Option<String>,
            String,
        ),
    >(
        "SELECT id, scan_session_id, source, raw_name, raw_path, confidence, confidence_score, \
         status, application_id, installation_id, evidence_json \
         FROM discovery_findings WHERE scan_session_id = ? ORDER BY created_at, id",
    )
    .bind(session_id)
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(
        |(
            id,
            session,
            source,
            raw_name,
            raw_path,
            confidence,
            score,
            status,
            app,
            install,
            evidence,
        )| {
            FindingDto {
                id,
                session_id: session,
                source,
                raw_name,
                raw_path,
                confidence,
                confidence_score: score,
                status,
                application_id: app,
                installation_id: install,
                version: serde_json::from_str::<serde_json::Value>(&evidence)
                    .ok()
                    .and_then(|value| value.get("version")?.as_str().map(str::to_string)),
                evidence: serde_json::from_str(&evidence).unwrap_or_default(),
            }
        },
    )
    .collect();
    Ok(items)
}

/// Sinh gợi ý đối chiếu từ identifier đã lưu, installation hiện có và catalog nội bộ.
/// Chỉ trả về đề xuất — không tự động gán (AC-11).
pub async fn suggest_mapping(
    pool: &SqlitePool,
    finding_id: &str,
) -> AppResult<Vec<MappingSuggestionDto>> {
    let row: Option<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT raw_name, raw_path, evidence_json FROM discovery_findings WHERE id = ?",
    )
    .bind(finding_id)
    .fetch_optional(pool)
    .await?;
    let Some((raw_name, raw_path, evidence_json)) = row else {
        return Err(AppError::NotFound(format!("finding {finding_id}")));
    };
    let evidence: ScanEvidence = serde_json::from_str(&evidence_json).unwrap_or_default();

    let mut keys: Vec<(String, f64, String)> = Vec::new();
    push_key(&mut keys, &raw_name, 0.80, "tên finding");
    if let Some(name) = &evidence.product_name {
        push_key(&mut keys, name, 0.95, "product name");
    }
    if let Some(id) = &evidence.package_id {
        push_key(&mut keys, id, 0.92, "package id");
    }
    if let Some(exe) = &evidence.executable {
        if let Some(stem) = Path::new(exe).file_stem().and_then(|s| s.to_str()) {
            push_key(&mut keys, stem, 0.88, "executable");
        }
    }
    if let Some(file) = &evidence.original_filename {
        if let Some(stem) = Path::new(file).file_stem().and_then(|s| s.to_str()) {
            push_key(&mut keys, stem, 0.85, "installer filename");
        }
    }

    let app_dir = raw_path.as_deref().unwrap_or("<thư mục app>");
    let profile =
        catalog::match_profile_at(&raw_name, app_dir).or_else(|| catalog::match_profile(&raw_name));

    let mut suggestions: Vec<MappingSuggestionDto> = Vec::new();

    // 1. Identifier đã được scanner ghi nhận ở các lần quét trước.
    let identifiers: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT ai.application_id, a.canonical_name, ai.kind, ai.normalized_value \
         FROM application_identifiers ai JOIN applications a ON a.id = ai.application_id",
    )
    .fetch_all(pool)
    .await?;
    for (app_id, app_name, kind, normalized) in identifiers {
        if let Some((_, base, reason)) = keys.iter().find(|(key, _, _)| {
            *key == normalized || (key.len() >= 4 && normalized.starts_with(key))
        }) {
            let bump = if kind == "package_id" { 0.05 } else { 0.0 };
            let score = (base + bump).min(1.0);
            let installations = installations_for(pool, &app_id, raw_path.as_deref()).await?;
            for (installation_id, install_path) in installations {
                push_suggestion(
                    &mut suggestions,
                    MappingSuggestionDto {
                        application_id: Some(app_id.clone()),
                        installation_id: Some(installation_id),
                        display_name: format!("{app_name} — {install_path}"),
                        reason: format!("{reason} khớp identifier `{normalized}` ({kind})"),
                        source: "identifier".into(),
                        score,
                        storage_profile: profile.clone(),
                    },
                );
            }
        }
    }

    // 2. Installation hiện có cùng tên app (fallback khi chưa có identifier).
    let installed: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT i.id, i.application_id, a.canonical_name, i.install_path \
         FROM installations i JOIN applications a ON a.id = i.application_id",
    )
    .fetch_all(pool)
    .await?;
    for (installation_id, app_id, app_name, install_path) in installed {
        let normalized_app = normalize_name(&app_name);
        if let Some((_, base, reason)) = keys
            .iter()
            .find(|(key, _, _)| *key == normalized_app || normalized_app.starts_with(key))
        {
            push_suggestion(
                &mut suggestions,
                MappingSuggestionDto {
                    application_id: Some(app_id),
                    installation_id: Some(installation_id),
                    display_name: format!("{app_name} — {install_path}"),
                    reason: format!("{reason} khớp tên installation"),
                    source: "installation".into(),
                    score: (base * 0.9).min(1.0),
                    storage_profile: profile.clone(),
                },
            );
        }
    }

    // 3. Catalog nội bộ: vẫn hiển thị bản đồ lưu trữ dù DB chưa có application để gán.
    if let Some(profile) = profile {
        push_suggestion(
            &mut suggestions,
            MappingSuggestionDto {
                application_id: None,
                installation_id: None,
                display_name: profile.display_name.clone(),
                reason: "Nhận diện từ catalog local; chưa có application trong DB để gán.".into(),
                source: "builtin-catalog".into(),
                score: 0.60,
                storage_profile: Some(profile),
            },
        );
    }

    suggestions.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    suggestions.truncate(8);
    Ok(suggestions)
}

fn push_key(keys: &mut Vec<(String, f64, String)>, raw: &str, score: f64, reason: &str) {
    let normalized = normalize_name(raw);
    if normalized.is_empty() || keys.iter().any(|(key, _, _)| *key == normalized) {
        return;
    }
    keys.push((normalized, score, reason.into()));
}

async fn installations_for(
    pool: &SqlitePool,
    app_id: &str,
    raw_path: Option<&str>,
) -> AppResult<Vec<(String, String)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, install_path FROM installations WHERE application_id = ? \
         ORDER BY (CASE WHEN install_type = 'portable' THEN 0 ELSE 1 END), install_path",
    )
    .bind(app_id)
    .fetch_all(pool)
    .await?;
    let mut rows = rows;
    if let Some(path) = raw_path {
        let needle = normalize_path(path);
        rows.sort_by_key(|(_, install)| {
            if normalize_path(install).contains(&needle)
                || needle.contains(&normalize_path(install))
            {
                0
            } else {
                1
            }
        });
    }
    Ok(rows)
}

fn push_suggestion(items: &mut Vec<MappingSuggestionDto>, candidate: MappingSuggestionDto) {
    let duplicate = items.iter().any(|item| {
        item.application_id == candidate.application_id
            && item.installation_id == candidate.installation_id
    });
    if !duplicate {
        items.push(candidate);
    }
}

pub async fn get_report(pool: &SqlitePool, session_id: &str) -> AppResult<ScanReportDto> {
    let row: Option<(String, i64, i64, String, String)> = sqlx::query_as(
        "SELECT status, files_seen, findings_count, error_summary_json, per_drive_json \
         FROM scan_sessions WHERE id = ?",
    )
    .bind(session_id)
    .fetch_optional(pool)
    .await?;
    let (status, files_seen, findings_count, errors_json, per_drive_json) =
        row.ok_or_else(|| {
            AppError::NotFound(format!("Không tìm thấy scan session `{session_id}`."))
        })?;
    let errors: serde_json::Value = serde_json::from_str(&errors_json).unwrap_or_default();

    // Per-drive stats được lưu lúc reconcile; session cũ chưa có thì fallback
    // về finding paths với files_seen = 0 (không bao giờ dồn tổng vào C:).
    let mut per_drive: Vec<DriveStatusDto> =
        serde_json::from_str(&per_drive_json).unwrap_or_default();
    if per_drive.is_empty() {
        let rows: Vec<(Option<String>,)> =
            sqlx::query_as("SELECT raw_path FROM discovery_findings WHERE scan_session_id = ?")
                .bind(session_id)
                .fetch_all(pool)
                .await?;
        let entries: Vec<(Option<String>, i64)> =
            rows.into_iter().map(|(path,)| (path, 0)).collect();
        per_drive = drive_status(&entries);
    }

    Ok(ScanReportDto {
        session_id: session_id.to_string(),
        status,
        files_seen,
        findings: findings_count,
        errors,
        per_drive,
    })
}

pub async fn set_mapping(pool: &SqlitePool, request: ScanMappingRequest) -> AppResult<()> {
    if request.application_id.is_none() && request.installation_id.is_none() {
        return Err(AppError::Validation(
            "Cần application hoặc installation để sửa mapping.".into(),
        ));
    }
    let mut tx = pool.begin().await?;
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT source, raw_name FROM discovery_findings WHERE id = ?")
            .bind(&request.finding_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (source, raw_name) = row.ok_or_else(|| {
        AppError::NotFound(format!("Không tìm thấy finding `{}`.", request.finding_id))
    })?;

    let mut application_id = request.application_id;
    if let Some(installation_id) = &request.installation_id {
        let found: Option<(String,)> =
            sqlx::query_as("SELECT application_id FROM installations WHERE id = ?")
                .bind(installation_id)
                .fetch_optional(&mut *tx)
                .await?;
        let found = found.ok_or_else(|| {
            AppError::NotFound(format!("Không tìm thấy installation `{installation_id}`."))
        })?;
        if let Some(expected) = &application_id {
            if expected != &found.0 {
                return Err(AppError::Validation(
                    "Installation không thuộc application đã chọn.".into(),
                ));
            }
        }
        application_id = Some(found.0);
    }
    if let Some(app) = &application_id {
        let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM applications WHERE id = ?")
            .bind(app)
            .fetch_optional(&mut *tx)
            .await?;
        if exists.is_none() {
            return Err(AppError::NotFound(format!(
                "Không tìm thấy application `{app}`."
            )));
        }
    }

    let kind = match source.as_str() {
        "start_menu" => "shortcut_name",
        "pe_file" | "known_dir" => "executable_name",
        _ => "publisher_product",
    };
    sqlx::query(
        "INSERT OR IGNORE INTO application_identifiers \
         (id, application_id, kind, value, normalized_value, confidence, created_at) \
         VALUES (?, ?, ?, ?, ?, 'medium', ?)",
    )
    .bind(new_id())
    .bind(application_id.as_deref().unwrap_or_default())
    .bind(kind)
    .bind(&raw_name)
    .bind(normalize_name(&raw_name))
    .bind(now_millis())
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE discovery_findings SET application_id = ?, installation_id = ?, status = 'linked' WHERE id = ?",
    )
    .bind(application_id.clone())
    .bind(request.installation_id.clone())
    .bind(&request.finding_id)
    .execute(&mut *tx)
    .await?;

    let metadata = serde_json::json!({
        "application_id": application_id,
        "installation_id": request.installation_id,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO audit_events (id, event_type, actor, target_type, target_id, action, status, metadata_json, created_at) \
         VALUES (?, 'finding.mapping.updated', 'user', 'discovery_finding', ?, 'update', 'success', ?, ?)",
    )
    .bind(new_id())
    .bind(&request.finding_id)
    .bind(metadata)
    .bind(now_millis())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn target_validation_requires_absolute_existing_paths() {
        assert!(validate_targets(&["relative/path".into()]).is_err());
        let valid = validate_targets(&[dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("C:\\"))
            .to_string_lossy()
            .into_owned()])
        .unwrap();
        assert_eq!(valid.len(), 1);
    }

    #[test]
    fn drive_keys_group_windows_volumes() {
        assert_eq!(drive_key(Some("C:\\Apps\\Tool")), "C:");
        assert_eq!(drive_key(Some("e:/portable/app.exe")), "E:");
        assert_eq!(drive_key(None), "system");
    }

    #[test]
    fn pe_findings_collapse_to_one_primary_exe_per_app_folder() {
        let make = |exe: &str, product: &str, size: u64| RawFinding {
            source: "pe_file",
            name: product.to_string(),
            path: Some(format!(r"D:\Dev\IDEs\Antigravity\{exe}")),
            evidence: ScanEvidence {
                product_name: Some(product.to_string()),
                file_size: Some(size),
                ..ScanEvidence::default()
            },
            install_type: "unknown",
        };
        let findings = vec![
            make("Antigravity.exe", "Google Antigravity", 20_000),
            make("uninstall.exe", "Google Antigravity", 90_000),
            make("crashpad_handler.exe", "Google Antigravity", 50_000),
        ];

        let consolidated = consolidate_pe_findings(findings);
        assert_eq!(consolidated.len(), 1);
        let primary = &consolidated[0];
        assert_eq!(primary.path.as_deref(), Some(r"D:\Dev\IDEs\Antigravity"));
        assert_eq!(
            primary.evidence.executable.as_deref(),
            Some(r"D:\Dev\IDEs\Antigravity\Antigravity.exe")
        );
        assert_eq!(
            primary.evidence.app_folder.as_deref(),
            Some(r"D:\Dev\IDEs\Antigravity")
        );
        assert_eq!(primary.evidence.category.as_deref(), Some("ide"));
        assert!(!is_secondary_exe(Path::new(
            r"D:\Dev\IDEs\Antigravity\Antigravity.exe"
        )));
        assert!(is_secondary_exe(Path::new(
            r"D:\Dev\IDEs\Antigravity\uninstall.exe"
        )));
    }

    #[test]
    fn pe_helper_exes_inside_internal_folders_are_dropped() {
        let make = |path: &str| RawFinding {
            source: "pe_file",
            name: Path::new(path)
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_string(),
            path: Some(path.to_string()),
            evidence: ScanEvidence::default(),
            install_type: "unknown",
        };
        let findings = vec![
            make(r"D:\Dev\IDEs\JetBrains\IntelliJ\bin\remote-dev-server.exe"),
            make(r"D:\Dev\IDEs\JetBrains\IntelliJ\jbr\bin\cef_server.exe"),
            make(r"D:\Dev\IDEs\VSCode\data\extensions\odoo\odoo_ls_server.exe"),
            make(r"D:\Dev\IDEs\Antigravity\_\clink_x86.exe"),
            make(r"D:\Dev\IDEs\HandBrake\HandBrake.exe"),
        ];

        let consolidated = consolidate_pe_findings(findings);
        assert_eq!(consolidated.len(), 1);
        assert_eq!(
            consolidated[0].path.as_deref(),
            Some(r"D:\Dev\IDEs\HandBrake")
        );
    }

    #[tokio::test]
    async fn rescan_moves_legacy_exe_path_to_app_folder_without_duplicate() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::infrastructure::database::init_pool(&dir.path().join("legacy.sqlite3"))
            .await
            .unwrap();
        let exe = r"D:\Dev\IDEs\Antigravity\Antigravity.exe";
        let folder = r"D:\Dev\IDEs\Antigravity";
        let mut tx = pool.begin().await.unwrap();
        let app_id = upsert_application(&mut tx, "Antigravity", None, None, None, Some("ide"))
            .await
            .unwrap();
        let old_id = upsert_installation(
            &mut tx,
            &app_id,
            exe,
            Some(exe),
            "unknown",
            None,
            "low",
            None,
            None,
            false,
        )
        .await
        .unwrap();
        let new_id = upsert_installation(
            &mut tx,
            &app_id,
            folder,
            Some(exe),
            "portable",
            Some("1.0.0"),
            "high",
            None,
            None,
            false,
        )
        .await
        .unwrap();
        assert_eq!(old_id, new_id);
        let stored: (String,) =
            sqlx::query_as("SELECT install_path FROM installations WHERE id = ?")
                .bind(&new_id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(stored.0, folder);
        tx.commit().await.unwrap();
    }

    #[test]
    fn inventory_is_only_collected_for_full_scans() {
        assert!(should_collect_inventory(ScanMode::Quick, false));
        assert!(should_collect_inventory(ScanMode::Deep, false));
        assert!(should_collect_inventory(ScanMode::Incremental, false));
        assert!(!should_collect_inventory(ScanMode::Deep, true));
        assert!(!should_collect_inventory(ScanMode::Incremental, true));
        assert!(!should_collect_inventory(ScanMode::Targeted, true));
        assert!(!should_collect_inventory(ScanMode::Removable, true));
    }

    #[tokio::test]
    async fn plan_targets_deep_honors_explicit_targets() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().to_string_lossy().into_owned();
        let pool = crate::infrastructure::database::init_pool(&dir.path().join("plan.sqlite3"))
            .await
            .unwrap();
        let planned = plan_scan(
            &pool,
            StartScanRequest {
                mode: ScanMode::Deep,
                targets: vec![target.clone()],
                max_depth: None,
                exclusions: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(planned.targets, vec![target.clone()]);
        let stored: (Option<String>,) =
            sqlx::query_as("SELECT target_path FROM scan_sessions WHERE id = ?")
                .bind(&planned.session_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored.0.as_deref(), Some(target.as_str()));
    }

    #[tokio::test]
    async fn targeted_scan_does_not_merge_machine_wide_inventory() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().to_string_lossy().into_owned();
        fs::create_dir_all(dir.path().join("Tool")).unwrap();
        fs::write(dir.path().join("Tool\\app.exe"), b"not a pe").unwrap();
        fs::write(dir.path().join("readme.txt"), b"doc").unwrap();
        let db_dir = tempfile::tempdir().unwrap();
        let pool = crate::infrastructure::database::init_pool(&db_dir.path().join("scope.sqlite3"))
            .await
            .unwrap();
        let planned = plan_scan(
            &pool,
            StartScanRequest {
                mode: ScanMode::Targeted,
                targets: vec![target],
                max_depth: None,
                exclusions: None,
            },
        )
        .await
        .unwrap();
        run_scan(
            &pool,
            ScanConfig::default(),
            planned.clone(),
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .await
        .unwrap();

        let sources: Vec<(String,)> =
            sqlx::query_as("SELECT source FROM discovery_findings WHERE scan_session_id = ?")
                .bind(&planned.session_id)
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(sources.len(), 1, "chỉ app.exe trong folder được chọn");
        assert_eq!(sources[0].0, "pe_file");
    }

    #[tokio::test]
    async fn per_drive_files_seen_belongs_to_the_scanned_drive() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().to_string_lossy().into_owned();
        let expected_volume = drive_key(Some(&target));
        fs::write(dir.path().join("a.exe"), b"x").unwrap();
        fs::write(dir.path().join("b.txt"), b"doc").unwrap();
        let db_dir = tempfile::tempdir().unwrap();
        let pool = crate::infrastructure::database::init_pool(&db_dir.path().join("drive.sqlite3"))
            .await
            .unwrap();
        let planned = plan_scan(
            &pool,
            StartScanRequest {
                mode: ScanMode::Targeted,
                targets: vec![target],
                max_depth: None,
                exclusions: None,
            },
        )
        .await
        .unwrap();
        run_scan(
            &pool,
            ScanConfig::default(),
            planned.clone(),
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .await
        .unwrap();

        let report = get_report(&pool, &planned.session_id).await.unwrap();
        assert_eq!(report.files_seen, 2);
        let scanned = report
            .per_drive
            .iter()
            .find(|item| item.volume == expected_volume)
            .unwrap();
        assert_eq!(scanned.files_seen, 2);
        assert!(
            report
                .per_drive
                .iter()
                .filter(|item| item.volume != expected_volume)
                .all(|item| item.files_seen == 0),
            "không được dồn files_seen vào volume đầu tiên"
        );
    }

    #[tokio::test]
    async fn scan_creates_inventory_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::infrastructure::database::init_pool(&dir.path().join("scan.sqlite3"))
            .await
            .unwrap();
        let request = StartScanRequest {
            mode: ScanMode::Quick,
            targets: vec![],
            max_depth: None,
            exclusions: None,
        };
        let planned = plan_scan(&pool, request).await.unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        run_scan(
            &pool,
            ScanConfig::default(),
            planned.clone(),
            cancel.clone(),
            None,
        )
        .await
        .unwrap();

        let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM installations")
            .fetch_one(&pool)
            .await
            .unwrap();
        let app_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM applications")
            .fetch_one(&pool)
            .await
            .unwrap();
        // Registry/AppX là nguồn authoritative: phải populate inventory ngay lần mở app.
        assert!(app_count.0 > 0, "quick scan phải tạo application");
        assert!(
            count.0 >= app_count.0,
            "mỗi application có ít nhất 1 installation"
        );

        // Chạy lại cùng session mode quick: inventory phải idempotent theo identity.
        let report = get_report(&pool, &planned.session_id).await.unwrap();
        assert_eq!(report.status, "completed");
        assert_eq!(
            report.findings,
            report.per_drive.iter().map(|d| d.findings).sum::<i64>()
        );

        let again = plan_scan(
            &pool,
            StartScanRequest {
                mode: ScanMode::Quick,
                targets: vec![],
                max_depth: None,
                exclusions: None,
            },
        )
        .await
        .unwrap();
        run_scan(&pool, ScanConfig::default(), again, cancel, None)
            .await
            .unwrap();
        let count_after: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM installations")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            count_after.0, count.0,
            "quick scan lặp lại không tạo duplicate"
        );
    }

    #[tokio::test]
    async fn pathless_appx_finding_creates_installation_with_identity_path() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::infrastructure::database::init_pool(&dir.path().join("appx.sqlite3"))
            .await
            .unwrap();
        let planned = plan_scan(
            &pool,
            StartScanRequest {
                mode: ScanMode::Quick,
                targets: vec![],
                max_depth: None,
                exclusions: None,
            },
        )
        .await
        .unwrap();
        let finding = build_finding(
            new_id(),
            planned.session_id.clone(),
            "appx",
            "Discord".into(),
            None,
            ScanEvidence {
                source: "appx".into(),
                product_name: Some("Discord".into()),
                package_id: Some("13984F0A.Discord".into()),
                version: Some("1.0.0".into()),
                package_id_match: true,
                ..ScanEvidence::default()
            },
        );
        reconcile(
            &pool,
            &planned.session_id,
            deduplicate(vec![finding]),
            &[],
            serde_json::json!({}),
            &FileStats::default(),
            "completed",
        )
        .await
        .unwrap();

        let row: Option<(String, String, String)> = sqlx::query_as(
            "SELECT install_path, install_type, version_confidence FROM installations",
        )
        .fetch_optional(&pool)
        .await
        .unwrap();
        let (path, install_type, version_confidence) = row.expect("appx phải có installation");
        assert_eq!(path, "appx://13984F0A.Discord");
        assert_eq!(install_type, "msix");
        assert_eq!(version_confidence, "high");
    }

    #[tokio::test]
    async fn registry_finding_without_version_has_unknown_version_confidence() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::infrastructure::database::init_pool(&dir.path().join("registry.sqlite3"))
            .await
            .unwrap();
        let planned = plan_scan(
            &pool,
            StartScanRequest {
                mode: ScanMode::Quick,
                targets: vec![],
                max_depth: None,
                exclusions: None,
            },
        )
        .await
        .unwrap();
        let finding = build_finding(
            new_id(),
            planned.session_id.clone(),
            "registry",
            "Bruno".into(),
            Some(r"C:\Program Files\Bruno".into()),
            ScanEvidence {
                source: "registry".into(),
                product_name: Some("Bruno".into()),
                publisher: Some("Bruno".into()),
                ..ScanEvidence::default()
            },
        );
        assert_eq!(finding.status.as_str(), "linked");
        reconcile(
            &pool,
            &planned.session_id,
            deduplicate(vec![finding]),
            &[],
            serde_json::json!({}),
            &FileStats::default(),
            "completed",
        )
        .await
        .unwrap();

        let version_confidence: Option<(String,)> =
            sqlx::query_as("SELECT version_confidence FROM installations")
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert_eq!(version_confidence.unwrap().0, "unknown");
    }

    #[tokio::test]
    async fn cancellation_marks_session_cancelled_and_keeps_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::infrastructure::database::init_pool(&dir.path().join("cancel.sqlite3"))
            .await
            .unwrap();
        let request = StartScanRequest {
            mode: ScanMode::Quick,
            targets: vec![],
            max_depth: None,
            exclusions: None,
        };
        let planned = plan_scan(&pool, request).await.unwrap();
        let cancel = Arc::new(AtomicBool::new(true));
        run_scan(&pool, ScanConfig::default(), planned.clone(), cancel, None)
            .await
            .unwrap();

        let status: (String,) = sqlx::query_as("SELECT status FROM scan_sessions WHERE id = ?")
            .bind(&planned.session_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status.0, "cancelled");
        let checkpoints: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM scan_checkpoints")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(checkpoints.0, 1);
    }

    #[tokio::test]
    async fn suggest_mapping_uses_identifiers_installations_and_catalog() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::infrastructure::database::init_pool(&dir.path().join("suggest.sqlite3"))
            .await
            .unwrap();
        let now = now_millis();
        sqlx::query(
            "INSERT INTO applications (id, canonical_name, normalized_name, created_at, updated_at) \
             VALUES ('app-1', 'Visual Studio Code', 'visual studio code', ?, ?)",
        )
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO application_identifiers \
             (id, application_id, kind, value, normalized_value, confidence, created_at) \
             VALUES ('id-1', 'app-1', 'package_id', 'Microsoft.VisualStudioCode', 'microsoft.visualstudiocode', 'high', ?)",
        )
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO installations \
             (id, application_id, normalized_install_path, install_path, executable_path, \
              install_type, management_status, version_confidence, update_capability, \
              is_portable_root, first_seen_at, created_at, updated_at) \
             VALUES ('inst-1', 'app-1', 'd:\\tools\\vscode', 'D:\\Tools\\VSCode', \
              'D:\\Tools\\VSCode\\Code.exe', 'portable', 'discovered', 'high', 'unsupported', 1, ?, ?, ?)",
        )
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO scan_sessions (id, mode, status, created_at) VALUES ('scan-1', 'targeted', 'completed', ?)",
        )
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO discovery_findings \
             (id, scan_session_id, source, raw_name, raw_path, evidence_json, confidence, \
              confidence_score, status, created_at) \
             VALUES ('finding-1', 'scan-1', 'known_dir', 'Code.exe', 'D:\\Tools\\VSCode\\Code.exe', \
              ?, 'medium', 0.6, 'unresolved', ?)",
        )
        .bind(r#"{"productName":"Visual Studio Code","packageId":"Microsoft.VisualStudioCode"}"#)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();

        let suggestions = suggest_mapping(&pool, "finding-1").await.unwrap();
        assert!(suggestions.iter().any(|item| {
            item.source == "identifier" && item.installation_id.as_deref() == Some("inst-1")
        }));
        assert!(suggestions.iter().any(|item| {
            item.source == "builtin-catalog"
                && item
                    .storage_profile
                    .as_ref()
                    .is_some_and(|profile| profile.app_key == "vscode")
        }));
    }
}

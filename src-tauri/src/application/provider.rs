use crate::{
    application::catalog,
    config::{ProviderConfig, WebUrlMapping},
    domain::{
        adoption::{AdoptRequest, AdoptionPreviewDto, AdoptionRecordDto, VersionCheckDto},
        ids::new_id,
        provider::{
            BuiltinProvider, CapabilityCheckDto, ProviderCapability, ProviderDescriptor,
            ProviderGrantRequest, ProviderStrategyDto, TrustLevel,
        },
        time::now_millis,
        version::{compare, Version},
    },
    error::{AppError, AppResult},
    infrastructure::provider::{
        builtin::builtin_providers,
        process::{self, ProcessRequest, ProcessResult},
        web::{fetch_latest, validate_url, WebRelease, WebReleaseSource},
    },
};
use serde_json::Value;
use sqlx::{SqlitePool, Transaction};
use std::sync::{atomic::AtomicBool, Arc};

type ProviderRow = (
    String,
    String,
    String,
    String,
    String,
    i64,
    String,
    String,
    Option<String>,
);
type PreviewRow = (
    String,
    String,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
);
type VersionRow = (Option<String>, Option<String>, Option<String>, String);
type WebInstallRow = (
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
);
type AdoptionRow = (String, String, String, String, Option<i64>, String);

struct AuditInput {
    event_type: &'static str,
    target_type: &'static str,
    target_id: String,
    action: &'static str,
    status: &'static str,
    metadata: String,
}

impl AuditInput {
    fn new(
        event_type: &'static str,
        target_type: &'static str,
        target_id: impl Into<String>,
        action: &'static str,
        status: &'static str,
        metadata: String,
    ) -> Self {
        Self {
            event_type,
            target_type,
            target_id: target_id.into(),
            action,
            status,
            metadata,
        }
    }
}

fn audit_json(parts: Vec<(&str, Value)>) -> String {
    Value::Object(
        parts
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
    .to_string()
}

async fn write_audit(tx: &mut Transaction<'_, sqlx::Sqlite>, input: AuditInput) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO audit_events \
         (id, event_type, actor, target_type, target_id, action, status, metadata_json, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(new_id())
    .bind(input.event_type)
    .bind("user")
    .bind(input.target_type)
    .bind(input.target_id.as_str())
    .bind(input.action)
    .bind(input.status)
    .bind(input.metadata.as_str())
    .bind(now_millis())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn audit_event(pool: &SqlitePool, input: AuditInput) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO audit_events \
         (id, event_type, actor, target_type, target_id, action, status, metadata_json, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(new_id())
    .bind(input.event_type)
    .bind("user")
    .bind(input.target_type)
    .bind(input.target_id.as_str())
    .bind(input.action)
    .bind(input.status)
    .bind(input.metadata.as_str())
    .bind(now_millis())
    .execute(pool)
    .await?;
    Ok(())
}

fn parse_capabilities(raw: &str) -> crate::domain::provider::ProviderCapabilities {
    serde_json::from_str(raw).unwrap_or_default()
}

pub async fn seed_builtins(pool: &SqlitePool) -> AppResult<()> {
    async fn seed_one(
        tx: &mut Transaction<'_, sqlx::Sqlite>,
        provider: &BuiltinProvider,
    ) -> AppResult<()> {
        let now = now_millis();
        let capabilities = serde_json::to_string(&provider.capabilities)
            .map_err(|e| AppError::Manifest(e.to_string()))?;
        sqlx::query(
            "INSERT INTO package_sources \
             (id, code, display_name, kind, capabilities_json, trust_level, adapter_version, \
              homepage_url, enabled, created_at, updated_at) \
             VALUES (?, ?, ?, 'builtin', ?, ?, '1', ?, 1, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET \
                 code = excluded.code, display_name = excluded.display_name, \
                 capabilities_json = excluded.capabilities_json, \
                 trust_level = excluded.trust_level, \
                 homepage_url = excluded.homepage_url, enabled = 1, \
                 updated_at = excluded.updated_at",
        )
        .bind(&provider.id)
        .bind(&provider.code)
        .bind(&provider.display_name)
        .bind(capabilities)
        .bind(provider.trust_level.as_str())
        .bind(&provider.homepage_url)
        .bind(now)
        .bind(now)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    let mut tx = pool.begin().await?;
    for provider in builtin_providers() {
        seed_one(&mut tx, &provider).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn load_descriptor(pool: &SqlitePool, id: &str) -> AppResult<Option<ProviderDescriptor>> {
    let row: Option<ProviderRow> = sqlx::query_as(
        "SELECT id, code, display_name, kind, trust_level, enabled, \
                capabilities_json, adapter_version, homepage_url \
         FROM package_sources WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let Some((
        id,
        code,
        display_name,
        kind,
        trust_level,
        enabled,
        capabilities_json,
        adapter_version,
        homepage_url,
    )) = row
    else {
        return Ok(None);
    };
    let grants: Vec<(String, i64)> = sqlx::query_as(
        "SELECT capability, allowed FROM provider_capability_grants \
         WHERE provider_id = ? AND allowed = 1",
    )
    .bind(&id)
    .fetch_all(pool)
    .await?;
    let granted_capabilities = grants
        .into_iter()
        .filter_map(|(cap, allowed)| {
            (allowed != 0)
                .then(|| ProviderCapability::parse(&cap))
                .flatten()
        })
        .collect();

    Ok(Some(ProviderDescriptor {
        id,
        code,
        display_name,
        kind,
        trust_level: TrustLevel::parse(&trust_level).unwrap_or(TrustLevel::Untrusted),
        enabled: enabled != 0,
        capabilities: parse_capabilities(&capabilities_json),
        granted_capabilities,
        adapter_version,
        homepage_url,
    }))
}

pub async fn list_providers(pool: &SqlitePool) -> AppResult<Vec<ProviderDescriptor>> {
    let ids: Vec<(String,)> = sqlx::query_as("SELECT id FROM package_sources")
        .fetch_all(pool)
        .await?;
    let mut providers = Vec::with_capacity(ids.len());
    for (id,) in ids {
        if let Some(descriptor) = load_descriptor(pool, &id).await? {
            providers.push(descriptor);
        }
    }
    providers.sort_by(|a, b| {
        b.trust_level
            .cmp(&a.trust_level)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(providers)
}

fn trust_weight(trust: TrustLevel) -> i64 {
    match trust {
        TrustLevel::Untrusted => 0,
        TrustLevel::Community => 1,
        TrustLevel::Trusted => 2,
        TrustLevel::Official => 3,
    }
}

fn block_reason(provider: &ProviderDescriptor, cap: ProviderCapability) -> &'static str {
    if !provider.enabled {
        "provider_disabled"
    } else if !provider.capabilities.has(cap) {
        "unsupported"
    } else if cap.requires_consent()
        && !(provider.trust_level
            >= if matches!(cap, ProviderCapability::Uninstall) {
                TrustLevel::Trusted
            } else {
                TrustLevel::Community
            })
    {
        "trust_policy"
    } else if cap.requires_consent() && !provider.granted_capabilities.contains(&cap) {
        "consent_required"
    } else {
        "allowed"
    }
}

pub async fn check_capability(
    pool: &SqlitePool,
    provider_id: &str,
    cap: ProviderCapability,
) -> AppResult<CapabilityCheckDto> {
    let provider = load_descriptor(pool, provider_id).await?;
    let (allowed, reason) = match provider {
        Some(provider) => {
            let reason = block_reason(&provider, cap);
            (reason == "allowed", reason)
        }
        None => (false, "provider_not_found"),
    };
    Ok(CapabilityCheckDto {
        provider_id: provider_id.to_string(),
        capability: cap,
        allowed,
        reason: reason.to_string(),
    })
}

pub async fn set_grant(pool: &SqlitePool, request: ProviderGrantRequest) -> AppResult<()> {
    let provider = load_descriptor(pool, &request.provider_id)
        .await?
        .ok_or_else(|| {
            AppError::NotFound(format!("Provider `{}` không tồn tại.", request.provider_id))
        })?;
    if !provider.capabilities.has(request.capability) {
        return Err(AppError::AdoptionCapability(format!(
            "{} không khai báo {}",
            provider.id,
            request.capability.as_str()
        )));
    }
    let check = check_capability(pool, &request.provider_id, request.capability).await?;
    if request.allowed && check.reason == "trust_policy" {
        return Err(AppError::Trust(format!(
            "{} chưa đủ trust để cấp {}",
            provider.id,
            request.capability.as_str()
        )));
    }

    let mut tx = pool.begin().await?;
    let now = now_millis();
    sqlx::query(
        "INSERT INTO provider_capability_grants (provider_id, capability, allowed, granted_at, updated_at) \
         VALUES (?, ?, ?, ?, ?) \
         ON CONFLICT(provider_id, capability) DO UPDATE SET \
             allowed = excluded.allowed, updated_at = excluded.updated_at",
    )
    .bind(&request.provider_id)
    .bind(request.capability.as_str())
    .bind(i64::from(request.allowed))
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    let event_type = if request.allowed {
        "provider.capability.granted"
    } else {
        "provider.capability.revoked"
    };
    let metadata = audit_json(vec![
        (
            "capability",
            Value::String(request.capability.as_str().into()),
        ),
        ("allowed", Value::Bool(request.allowed)),
    ]);
    write_audit(
        &mut tx,
        AuditInput::new(
            event_type,
            "provider",
            &request.provider_id,
            "update",
            "success",
            metadata,
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn revoke_grants(pool: &SqlitePool, provider_id: &str) -> AppResult<()> {
    let provider = load_descriptor(pool, provider_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Provider `{provider_id}` không tồn tại.")))?;
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM provider_capability_grants WHERE provider_id = ?")
        .bind(provider_id)
        .execute(&mut *tx)
        .await?;
    let metadata = audit_json(vec![("all", Value::Bool(true))]);
    write_audit(
        &mut tx,
        AuditInput::new(
            "provider.capability.revoked",
            "provider",
            &provider.id,
            "update",
            "success",
            metadata,
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn resolve_strategies(
    pool: &SqlitePool,
    installation_id: &str,
    cap: ProviderCapability,
) -> AppResult<Vec<ProviderStrategyDto>> {
    let current: Option<(Option<String>,)> =
        sqlx::query_as("SELECT provider_id FROM installations WHERE id = ?")
            .bind(installation_id)
            .fetch_optional(pool)
            .await?;
    let current_provider = current.and_then(|row| row.0);

    let mut strategies: Vec<ProviderStrategyDto> = list_providers(pool)
        .await?
        .into_iter()
        .filter(|provider| provider.allows(cap))
        .map(|provider| {
            let mut score = trust_weight(provider.trust_level) * 10;
            if provider.kind == "builtin" {
                score += 5;
            }
            if current_provider.as_deref() == Some(provider.id.as_str()) {
                score += 10;
            }
            if provider.granted_capabilities.contains(&cap) {
                score += 3;
            }
            ProviderStrategyDto {
                provider_id: provider.id.clone(),
                provider_name: provider.display_name,
                capability: cap,
                score,
                reason: format!(
                    "trust={}, declared={}, granted={}",
                    provider.trust_level.as_str(),
                    provider.capabilities.has(cap),
                    provider.granted_capabilities.contains(&cap)
                ),
                requires_elevation: false,
            }
        })
        .collect();
    strategies.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.provider_id.cmp(&b.provider_id))
    });
    Ok(strategies)
}

pub async fn preview_adoption(
    pool: &SqlitePool,
    installation_id: &str,
) -> AppResult<AdoptionPreviewDto> {
    let row: Option<PreviewRow> = sqlx::query_as(
        "SELECT i.id, i.application_id, a.canonical_name, i.install_path, \
                i.installed_version, i.version_confidence, i.provider_id, i.package_id \
         FROM installations i JOIN applications a ON a.id = i.application_id \
         WHERE i.id = ?",
    )
    .bind(installation_id)
    .fetch_optional(pool)
    .await?;
    let (id, application_id, name, path, version, version_confidence, provider_id, package_id) =
        row.ok_or_else(|| {
            AppError::NotFound(format!("Installation `{installation_id}` không tồn tại."))
        })?;

    let identity_confidence = match version_confidence.as_str() {
        "high" => "high",
        "medium" => "medium",
        _ => "low",
    };
    let provider = match &provider_id {
        Some(provider_id) => load_descriptor(pool, provider_id).await?,
        None => None,
    };
    let available_capabilities = provider
        .as_ref()
        .map(ProviderDescriptor::effective_capabilities)
        .unwrap_or_default();
    let granted_capabilities = available_capabilities
        .iter()
        .copied()
        .filter(|cap| cap.requires_consent())
        .collect();
    let detected_updater = provider
        .as_ref()
        .filter(|provider| provider.capabilities.has(ProviderCapability::Update))
        .map(|provider| provider.code.clone());

    Ok(AdoptionPreviewDto {
        installation_id: id,
        application_id,
        application_name: name,
        install_path: path.clone(),
        identity_confidence: identity_confidence.to_string(),
        provider_id,
        package_id,
        detected_updater,
        instances: vec![path],
        user_data_paths: Vec::new(),
        granted_capabilities,
        available_capabilities,
        requires_elevation: false,
        warnings: vec![
            "Hub không di chuyển hay uninstall ứng dụng bên ngoài.".into(),
            "Không thay thế updater hiện có khi chưa có consent.".into(),
            "userDataPaths chỉ để xem trước; Hub không tự xóa/ghi đè.".into(),
            if version.is_some() {
                "Version được lấy từ scan gần nhất; chưa gọi network.".into()
            } else {
                "Chưa xác định được version; upgrade capability là unknown.".into()
            },
        ],
    })
}

pub async fn adopt(pool: &SqlitePool, request: AdoptRequest) -> AppResult<AdoptionRecordDto> {
    let preview = preview_adoption(pool, &request.installation_id).await?;
    if !request.consent {
        let _ = audit_event(
            pool,
            AuditInput::new(
                "adoption.consent.denied",
                "installation",
                &request.installation_id,
                "adopt",
                "denied",
                audit_json(vec![("reason", Value::String("missing_consent".into()))]),
            ),
        )
        .await;
        return Err(AppError::AdoptionConsent);
    }
    if preview.identity_confidence == "low" {
        return Err(AppError::AdoptionConfidence(
            "Cần sửa mapping/version trước khi Adopt.".into(),
        ));
    }
    let mut capabilities = request.capabilities;
    capabilities.sort();
    capabilities.dedup();
    for cap in &capabilities {
        if !preview.available_capabilities.contains(cap) {
            return Err(AppError::AdoptionCapability(format!(
                "{} không khả dụng cho installation này",
                cap.as_str()
            )));
        }
    }

    let status: Option<(String,)> =
        sqlx::query_as("SELECT management_status FROM installations WHERE id = ?")
            .bind(&request.installation_id)
            .fetch_optional(pool)
            .await?;
    let from_status = status
        .map(|row| row.0)
        .ok_or_else(|| AppError::NotFound("Installation không tồn tại.".into()))?;
    if from_status == "managed" {
        let active: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM adoption_records WHERE installation_id = ? AND state = 'active'",
        )
        .bind(&request.installation_id)
        .fetch_optional(pool)
        .await?;
        if active.is_some() {
            return Err(AppError::Validation(
                "Installation đã managed; hãy revoke trước khi adopt lại.".into(),
            ));
        }
    }

    let update_capability = if capabilities.contains(&ProviderCapability::Update) {
        "supported"
    } else if preview.provider_id.is_some() {
        "conditional"
    } else {
        "unsupported"
    };
    let capabilities_json =
        serde_json::to_string(&capabilities).map_err(|e| AppError::Manifest(e.to_string()))?;
    let user_data_json = serde_json::to_string(&preview.user_data_paths)
        .map_err(|e| AppError::Manifest(e.to_string()))?;
    let now = now_millis();
    let id = new_id();

    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO adoption_records \
         (id, installation_id, application_id, from_status, to_status, state, \
          detected_provider_id, detected_package_id, granted_capabilities_json, \
          user_data_paths_json, requires_elevation, consented_at, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 'managed', 'active', ?, ?, ?, ?, 0, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&request.installation_id)
    .bind(&preview.application_id)
    .bind(&from_status)
    .bind(&preview.provider_id)
    .bind(&preview.package_id)
    .bind(capabilities_json)
    .bind(user_data_json)
    .bind(now)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE installations SET management_status = 'managed', update_capability = ?, \
         updated_at = ? WHERE id = ?",
    )
    .bind(update_capability)
    .bind(now)
    .bind(&request.installation_id)
    .execute(&mut *tx)
    .await?;
    let metadata = audit_json(vec![
        (
            "capabilities",
            Value::Array(
                capabilities
                    .iter()
                    .map(|cap| Value::String(cap.as_str().into()))
                    .collect(),
            ),
        ),
        ("consent", Value::Bool(true)),
    ]);
    write_audit(
        &mut tx,
        AuditInput::new(
            "adoption.granted",
            "installation",
            &request.installation_id,
            "adopt",
            "success",
            metadata,
        ),
    )
    .await?;
    tx.commit().await?;

    Ok(AdoptionRecordDto {
        id,
        installation_id: request.installation_id,
        state: "active".into(),
        granted_capabilities: capabilities,
        consented_at: Some(now),
        management_status: "managed".into(),
    })
}

pub async fn list_active_adoptions(pool: &SqlitePool) -> AppResult<Vec<AdoptionRecordDto>> {
    let rows: Vec<AdoptionRow> = sqlx::query_as(
        "SELECT a.id, a.installation_id, a.state, a.granted_capabilities_json, \
                a.consented_at, i.management_status \
         FROM adoption_records a \
         JOIN installations i ON i.id = a.installation_id \
         WHERE a.state = 'active' \
         ORDER BY a.created_at DESC",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(
            |(id, installation_id, state, capabilities_json, consented_at, management_status)| {
                let granted_capabilities = serde_json::from_str(&capabilities_json)
                    .map_err(|e| AppError::Manifest(e.to_string()))?;
                Ok(AdoptionRecordDto {
                    id,
                    installation_id,
                    state,
                    granted_capabilities,
                    consented_at,
                    management_status,
                })
            },
        )
        .collect()
}

pub async fn revoke_adoption(pool: &SqlitePool, record_id: &str) -> AppResult<()> {
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT installation_id, state FROM adoption_records WHERE id = ?")
            .bind(record_id)
            .fetch_optional(pool)
            .await?;
    let (installation_id, state) = row.ok_or_else(|| {
        AppError::NotFound(format!("Adoption record `{record_id}` không tồn tại."))
    })?;
    if state != "active" {
        return Err(AppError::Validation(format!(
            "Adoption record đang ở trạng thái `{state}`."
        )));
    }

    let now = now_millis();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE adoption_records SET state = 'revoked', revoked_at = ?, updated_at = ? WHERE id = ?",
    )
    .bind(now)
    .bind(now)
    .bind(record_id)
    .execute(&mut *tx)
    .await?;
    // Managed → Unmanaged: giữ nguyên installation/application, không xóa app.
    sqlx::query(
        "UPDATE installations SET management_status = 'unmanaged', update_capability = 'unknown', \
         updated_at = ? WHERE id = ?",
    )
    .bind(now)
    .bind(&installation_id)
    .execute(&mut *tx)
    .await?;
    write_audit(
        &mut tx,
        AuditInput::new(
            "adoption.revoked",
            "installation",
            &installation_id,
            "revoke",
            "success",
            audit_json(vec![("recordId", Value::String(record_id.into()))]),
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn check_version(pool: &SqlitePool, installation_id: &str) -> AppResult<VersionCheckDto> {
    let row: Option<VersionRow> = sqlx::query_as(
        "SELECT provider_id, package_id, installed_version, application_id \
         FROM installations WHERE id = ?",
    )
    .bind(installation_id)
    .fetch_optional(pool)
    .await?;
    let (provider_id, package_id, current_version, application_id) = row.ok_or_else(|| {
        AppError::NotFound(format!("Installation `{installation_id}` không tồn tại."))
    })?;

    let strategies: Vec<(String,)> = sqlx::query_as(
        "SELECT id FROM installation_strategies WHERE application_id = ? AND enabled = 1 \
         ORDER BY priority, id",
    )
    .bind(&application_id)
    .fetch_all(pool)
    .await?;
    let strategy_ids = strategies.into_iter().map(|row| row.0).collect::<Vec<_>>();

    let Some(provider_id) = provider_id else {
        return Ok(VersionCheckDto {
            installation_id: installation_id.into(),
            state: "manual".into(),
            current_version,
            latest_version: None,
            changelog: None,
            strategy_ids: Vec::new(),
            provider_id: None,
            latest_source: "none".into(),
            reason: "Không có provider để đối chiếu version.".into(),
        });
    };
    let provider = load_descriptor(pool, &provider_id).await?;
    let Some(provider) = provider else {
        return Ok(VersionCheckDto {
            installation_id: installation_id.into(),
            state: "unsupported".into(),
            current_version,
            latest_version: None,
            changelog: None,
            strategy_ids: Vec::new(),
            provider_id: Some(provider_id),
            latest_source: "none".into(),
            reason: "Provider không còn khả dụng.".into(),
        });
    };
    if !provider.allows(ProviderCapability::ResolveVersion) {
        return Ok(VersionCheckDto {
            installation_id: installation_id.into(),
            state: "unsupported".into(),
            current_version,
            latest_version: None,
            changelog: None,
            strategy_ids: Vec::new(),
            provider_id: Some(provider_id.clone()),
            latest_source: "none".into(),
            reason: "Provider không hỗ trợ resolveVersion hoặc đang bị disable.".into(),
        });
    }

    let Some(current) = current_version
        .clone()
        .filter(|value| !value.trim().is_empty())
    else {
        return Ok(VersionCheckDto {
            installation_id: installation_id.into(),
            state: "unknown".into(),
            current_version: None,
            latest_version: None,
            changelog: None,
            strategy_ids,
            provider_id: Some(provider_id),
            latest_source: "none".into(),
            reason: "Chưa xác định được version cài đặt.".into(),
        });
    };
    let Some(package_id) = package_id else {
        return Ok(VersionCheckDto {
            installation_id: installation_id.into(),
            state: "unknown".into(),
            current_version: Some(current),
            latest_version: None,
            changelog: None,
            strategy_ids,
            provider_id: Some(provider_id),
            latest_source: "none".into(),
            reason: "Chưa có packageId để đối chiếu release.".into(),
        });
    };

    let latest: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT r.version, r.changelog FROM releases r \
         JOIN packages p ON p.id = r.package_id \
         WHERE p.provider_id = ? AND p.external_package_id = ? AND r.is_latest = 1 \
         ORDER BY r.created_at DESC LIMIT 1",
    )
    .bind(&provider_id)
    .bind(&package_id)
    .fetch_optional(pool)
    .await?;
    let Some((latest_version, changelog)) = latest else {
        return Ok(VersionCheckDto {
            installation_id: installation_id.into(),
            state: "unknown".into(),
            current_version: Some(current),
            latest_version: None,
            changelog: None,
            strategy_ids,
            provider_id: Some(provider_id),
            latest_source: "none".into(),
            reason: "Chưa có release local để đối chiếu; chưa gọi network.".into(),
        });
    };

    let state = match compare(&latest_version, &current) {
        Some(std::cmp::Ordering::Greater) => "update_available",
        Some(_) => "up_to_date",
        None => "unknown",
    };
    Ok(VersionCheckDto {
        installation_id: installation_id.into(),
        state: state.into(),
        current_version: Some(current),
        latest_version: Some(latest_version),
        changelog,
        strategy_ids,
        provider_id: Some(provider_id),
        latest_source: "local".into(),
        reason: "Đối chiếu từ release đã lưu local; không gọi network.".into(),
    })
}

/// Kết quả đối chiếu web thuần logic — tách ra để test không cần network.
fn web_version_result(
    installation_id: &str,
    current_version: Option<String>,
    release: &WebRelease,
    strategy_ids: Vec<String>,
    provider_id: Option<String>,
) -> VersionCheckDto {
    let state = match (
        current_version.as_deref(),
        compare(
            &release.version,
            current_version.as_deref().unwrap_or_default(),
        ),
    ) {
        (Some(_), Some(std::cmp::Ordering::Greater)) => "update_available",
        (Some(_), Some(_)) => "up_to_date",
        _ => "unknown",
    };
    VersionCheckDto {
        installation_id: installation_id.into(),
        state: state.into(),
        current_version,
        latest_version: Some(release.version.clone()),
        latest_source: "web".into(),
        changelog: release.changelog.clone(),
        strategy_ids,
        provider_id,
        reason: format!(
            "Đối chiếu từ {}: {}",
            release.source_label, release.source_url
        ),
    }
}

/// URL do user nhập được ưu tiên trước catalog — đây là nguồn cho app portable
/// không có endpoint công khai đã xác nhận.
fn custom_url_source(
    mappings: &[WebUrlMapping],
    app_name: &str,
    package_id: Option<&str>,
) -> Option<WebReleaseSource> {
    let needle = crate::domain::scanning::normalize_name(app_name);
    let mapping = mappings.iter().find(|mapping| {
        let key = crate::domain::scanning::normalize_name(&mapping.app_name);
        let id_match = package_id
            .map(|id| {
                id == mapping.app_name.trim() || crate::domain::scanning::normalize_name(id) == key
            })
            .unwrap_or(false);
        id_match
            || (key.len() >= 3 && (needle == key || needle.contains(&key) || key.contains(&needle)))
    })?;
    validate_url(&mapping.url)
        .ok()
        .map(|url| WebReleaseSource::CustomUrl { url })
}

fn web_provider_id(source: &WebReleaseSource) -> (&'static str, &'static str) {
    match source {
        WebReleaseSource::GitHub { .. } => ("github", "GitHub Releases"),
        WebReleaseSource::JetBrains { .. } => ("jetbrains", "JetBrains Releases"),
        WebReleaseSource::CustomUrl { .. } => ("custom_url", "User-provided URL"),
    }
}

fn package_manager_label(provider_id: &str) -> Option<&'static str> {
    match provider_id {
        "winget" => Some("WinGet CLI (winget show)"),
        "chocolatey" => Some("Chocolatey CLI (choco list)"),
        "scoop" => Some("Scoop CLI (scoop info)"),
        _ => None,
    }
}

/// Args được dựng cố định trong Rust — không bao giờ lấy từ manifest từ xa.
fn package_manager_request(
    provider_id: &str,
    package_id: &str,
    timeout_ms: u64,
) -> AppResult<ProcessRequest> {
    let timeout_ms = timeout_ms.clamp(1_000, 30_000);
    let (executable, args): (&str, Vec<String>) = match provider_id {
        "winget" => (
            "winget.exe",
            vec![
                "show".into(),
                package_id.into(),
                "--exact".into(),
                "--disable-interactivity".into(),
                "--accept-source-agreements".into(),
            ],
        ),
        "chocolatey" => (
            "choco.exe",
            vec![
                "list".into(),
                package_id.into(),
                "--exact".into(),
                "--by-id-only".into(),
                "--limit-output".into(),
                "--no-color".into(),
            ],
        ),
        "scoop" => ("scoop.cmd", vec!["info".into(), package_id.into()]),
        _ => {
            return Err(AppError::Provider(format!(
                "Provider `{provider_id}` không hỗ trợ tra cứu version qua CLI."
            )))
        }
    };
    Ok(ProcessRequest {
        executable: executable.into(),
        args,
        working_directory: None,
        timeout_ms,
        requires_elevation: false,
    })
}

/// Parse output read-only của winget/choco/scoop. Không chạy shell.
pub fn parse_package_version_output(stdout: &str) -> Option<String> {
    let looks_like_version = |value: &str| -> bool {
        let value = value.trim_start_matches(['v', 'V']);
        value.chars().next().is_some_and(|c| c.is_ascii_digit()) && value.contains('.')
    };
    for line in stdout.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_lowercase();
        let candidate = if let Some(rest) = lower.strip_prefix("version:") {
            Some(rest.trim())
        } else if let Some(rest) = lower.strip_prefix("version ") {
            Some(rest.trim())
        } else if trimmed.contains('|') {
            trimmed
                .split('|')
                .map(str::trim)
                .find(|part| looks_like_version(part))
        } else {
            None
        };
        if let Some(value) = candidate {
            let version = value.trim().trim_start_matches(['v', 'V']).trim();
            if !version.is_empty() {
                return Some(version.to_string());
            }
        }
    }
    None
}

async fn fetch_package_manager_version(
    pool: &SqlitePool,
    config: &ProviderConfig,
    provider_id: &str,
    package_id: &str,
    cancel: &Arc<AtomicBool>,
) -> AppResult<Option<WebRelease>> {
    let label = package_manager_label(provider_id)
        .ok_or_else(|| AppError::Provider("Provider không hỗ trợ tra cứu CLI.".into()))?;
    let request = package_manager_request(provider_id, package_id, config.default_timeout_ms)?;
    let result = run_cli(pool, config, request, false, cancel).await?;
    if result.exit_code.unwrap_or(1) != 0 {
        return Ok(None);
    }
    let Some(version) = parse_package_version_output(&result.stdout) else {
        return Ok(None);
    };
    Ok(Some(WebRelease {
        version,
        changelog: None,
        source_url: format!("{provider_id}:{package_id}"),
        source_label: label.into(),
    }))
}

#[allow(clippy::too_many_arguments)]
async fn cache_web_release(
    pool: &SqlitePool,
    installation_id: &str,
    provider_id: &str,
    display_name: &str,
    source_key: &str,
    app_name: &str,
    release: &WebRelease,
    current_version: Option<String>,
    strategy_ids: Vec<String>,
) -> AppResult<VersionCheckDto> {
    let normalized = Version::parse(&release.version)
        .map(|version| version.normalized())
        .unwrap_or_else(|| release.version.trim().to_lowercase());

    let mut tx = pool.begin().await?;
    let now = now_millis();
    sqlx::query(
        "INSERT OR IGNORE INTO package_sources \
         (id, code, display_name, kind, trust_level, adapter_version, enabled, created_at, updated_at) \
         VALUES (?, ?, ?, 'builtin', 'trusted', '1', 1, ?, ?)",
    )
    .bind(provider_id)
    .bind(provider_id)
    .bind(display_name)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    let existing: Option<(String,)> =
        sqlx::query_as("SELECT id FROM packages WHERE provider_id = ? AND external_package_id = ?")
            .bind(provider_id)
            .bind(source_key)
            .fetch_optional(&mut *tx)
            .await?;
    let package_db_id = if let Some((id,)) = existing {
        id
    } else {
        let id = new_id();
        sqlx::query(
            "INSERT INTO packages \
             (id, provider_id, external_package_id, name, normalized_name, default_install_type, \
              homepage_url, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, 'unknown', ?, ?, ?)",
        )
        .bind(&id)
        .bind(provider_id)
        .bind(source_key)
        .bind(app_name)
        .bind(crate::domain::scanning::normalize_name(app_name))
        .bind(&release.source_url)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        id
    };

    sqlx::query("UPDATE releases SET is_latest = 0 WHERE package_id = ?")
        .bind(&package_db_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO releases \
         (id, package_id, version, normalized_version, changelog, source_url, is_prerelease, is_latest, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, 0, 1, ?)",
    )
    .bind(new_id())
    .bind(&package_db_id)
    .bind(&release.version)
    .bind(&normalized)
    .bind(&release.changelog)
    .bind(&release.source_url)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE releases SET is_latest = 1, changelog = ?, source_url = ? \
         WHERE package_id = ? AND normalized_version = ?",
    )
    .bind(&release.changelog)
    .bind(&release.source_url)
    .bind(&package_db_id)
    .bind(&normalized)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(web_version_result(
        installation_id,
        current_version,
        release,
        strategy_ids,
        Some(provider_id.to_string()),
    ))
}

/// Lấy version mới nhất từ URL do user nhập, endpoint công khai đã xác nhận,
/// hoặc CLI của WinGet/Chocolatey/Scoop. Chỉ được gọi khi user bấm nút —
/// KHÔNG auto chạy, KHÔNG tải file, KHÔNG cài đặt hay đổi updater của app ngoài.
pub async fn check_version_web(
    pool: &SqlitePool,
    config: &ProviderConfig,
    installation_id: &str,
    cancel: &Arc<AtomicBool>,
) -> AppResult<VersionCheckDto> {
    let row: Option<WebInstallRow> = sqlx::query_as(
        "SELECT i.provider_id, i.package_id, i.installed_version, a.canonical_name, i.application_id \
         FROM installations i JOIN applications a ON a.id = i.application_id WHERE i.id = ?",
    )
    .bind(installation_id)
    .fetch_optional(pool)
    .await?;
    let (provider_id, package_id, current_version, app_name, application_id) =
        row.ok_or_else(|| {
            AppError::NotFound(format!("Installation `{installation_id}` không tồn tại."))
        })?;

    let strategies: Vec<(String,)> = sqlx::query_as(
        "SELECT id FROM installation_strategies WHERE application_id = ? AND enabled = 1 \
         ORDER BY priority, id",
    )
    .bind(&application_id)
    .fetch_all(pool)
    .await?;
    let strategy_ids = strategies.into_iter().map(|row| row.0).collect::<Vec<_>>();

    let mut source = custom_url_source(&config.web_urls, &app_name, package_id.as_deref());
    if source.is_none() {
        source = package_id
            .as_deref()
            .filter(|_| provider_id.as_deref() == Some("github"))
            .and_then(catalog::web_release_source);
    }
    if source.is_none() {
        source = catalog::web_release_source(&app_name)
            .or_else(|| package_id.as_deref().and_then(catalog::web_release_source));
    }

    let had_source = source.is_some();
    let fetched = if let Some(source) = source {
        let (provider, display_name) = web_provider_id(&source);
        let source_key = match &source {
            WebReleaseSource::GitHub { owner, repo } => format!("{owner}/{repo}"),
            WebReleaseSource::JetBrains { code } => format!("jetbrains/{code}"),
            WebReleaseSource::CustomUrl { url } => url.clone(),
        };
        fetch_latest(&source)
            .await?
            .map(|release| (release, provider, display_name, source_key))
    } else if let (Some(provider), Some(package)) = (provider_id.as_deref(), package_id.as_deref())
    {
        if package_manager_label(provider).is_some() {
            fetch_package_manager_version(pool, config, provider, package, cancel)
                .await?
                .map(|release| {
                    let display = package_manager_label(provider).unwrap_or(provider);
                    (release, provider, display, format!("{provider}/{package}"))
                })
        } else {
            None
        }
    } else {
        None
    };

    let Some((release, provider, display_name, source_key)) = fetched else {
        return Ok(VersionCheckDto {
            installation_id: installation_id.into(),
            state: "unknown".into(),
            current_version,
            latest_version: None,
            latest_source: "none".into(),
            changelog: None,
            strategy_ids,
            provider_id,
            reason: if had_source {
                "Nguồn web chưa có release công khai nào.".into()
            } else {
                "Chưa có URL do bạn cung cấp, endpoint xác nhận hoặc packageId để tra cứu qua WinGet/Chocolatey/Scoop.".into()
            },
        });
    };

    cache_web_release(
        pool,
        installation_id,
        provider,
        display_name,
        &source_key,
        &app_name,
        &release,
        current_version,
        strategy_ids,
    )
    .await
}

pub async fn run_cli(
    pool: &SqlitePool,
    config: &ProviderConfig,
    request: ProcessRequest,
    elevation_confirmed: bool,
    cancel: &Arc<AtomicBool>,
) -> AppResult<ProcessResult> {
    let target = request.executable.clone();
    if let Err(error) = process::validate(&request, &config.allowlist, elevation_confirmed) {
        let _ = audit_event(
            pool,
            AuditInput::new(
                "process.denied",
                "process",
                &target,
                "execute",
                "denied",
                audit_json(vec![
                    ("code", Value::String(error.code().into())),
                    ("executable", Value::String(target.clone())),
                ]),
            ),
        )
        .await;
        return Err(error);
    }

    let result = process::execute(&request, &config.allowlist, elevation_confirmed, cancel).await;
    match &result {
        Ok(value) => {
            let status = if value.exit_code.unwrap_or(1) == 0 {
                "success"
            } else {
                "failure"
            };
            let _ = audit_event(
                pool,
                AuditInput::new(
                    "process.executed",
                    "process",
                    &target,
                    "execute",
                    status,
                    audit_json(vec![
                        ("exitCode", Value::from(value.exit_code)),
                        ("durationMs", Value::from(value.duration_ms)),
                    ]),
                ),
            )
            .await;
        }
        Err(error) => {
            let _ = audit_event(
                pool,
                AuditInput::new(
                    "process.failed",
                    "process",
                    &target,
                    "execute",
                    "failure",
                    audit_json(vec![("code", Value::String(error.code().into()))]),
                ),
            )
            .await;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_pool(name: &str) -> SqlitePool {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::infrastructure::database::init_pool(&dir.path().join(name))
            .await
            .unwrap();
        seed_builtins(&pool).await.unwrap();
        pool
    }

    async fn insert_installation(
        pool: &SqlitePool,
        provider: Option<&str>,
        version: Option<&str>,
        label: &str,
    ) -> String {
        let now = now_millis();
        let app_id = new_id();
        let name = format!("VS Code {label}");
        sqlx::query(
            "INSERT INTO applications (id, canonical_name, normalized_name, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&app_id)
        .bind(&name)
        .bind(name.to_lowercase())
        .bind(now)
        .bind(now)
        .execute(pool)
        .await
        .unwrap();
        let id = new_id();
        sqlx::query(
            "INSERT INTO installations \
             (id, application_id, normalized_install_path, install_path, install_type, \
              management_status, installed_version, version_confidence, provider_id, package_id, \
              update_capability, first_seen_at, created_at, updated_at) \
             VALUES (?, ?, 'c:\\apps\\vscode', 'C:\\Apps\\VSCode', 'installer', 'discovered', \
                     ?, 'high', ?, 'vscode', 'unknown', ?, ?, ?)",
        )
        .bind(&id)
        .bind(&app_id)
        .bind(version)
        .bind(provider)
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(pool)
        .await
        .unwrap();
        id
    }

    #[tokio::test]
    async fn seeds_builtin_providers_including_chocolatey() {
        let pool = test_pool("providers.sqlite3").await;
        let providers = list_providers(&pool).await.unwrap();
        assert_eq!(providers.len(), 4);
        assert!(providers
            .iter()
            .any(|p| p.id == "github" && !p.capabilities.install));
        assert!(providers.iter().any(|p| p.id == "chocolatey"));
    }

    #[tokio::test]
    async fn side_effect_capability_requires_explicit_grant() {
        let pool = test_pool("grants.sqlite3").await;
        let check = check_capability(&pool, "winget", ProviderCapability::Install)
            .await
            .unwrap();
        assert!(!check.allowed);
        assert_eq!(check.reason, "consent_required");

        set_grant(
            &pool,
            ProviderGrantRequest {
                provider_id: "winget".into(),
                capability: ProviderCapability::Install,
                allowed: true,
            },
        )
        .await
        .unwrap();
        assert!(
            check_capability(&pool, "winget", ProviderCapability::Install)
                .await
                .unwrap()
                .allowed
        );
        assert!(
            check_capability(&pool, "winget", ProviderCapability::Uninstall)
                .await
                .unwrap()
                .reason
                == "consent_required"
        );

        revoke_grants(&pool, "winget").await.unwrap();
        assert!(
            !check_capability(&pool, "winget", ProviderCapability::Install)
                .await
                .unwrap()
                .allowed
        );
    }

    #[tokio::test]
    async fn adopt_requires_consent_and_revoke_keeps_installation() {
        let pool = test_pool("adopt.sqlite3").await;
        let id = insert_installation(&pool, Some("winget"), Some("1.0.0"), "adopt").await;
        let denied = adopt(
            &pool,
            AdoptRequest {
                installation_id: id.clone(),
                capabilities: vec![ProviderCapability::Update],
                consent: false,
            },
        )
        .await;
        assert!(matches!(denied, Err(AppError::AdoptionConsent)));

        let unsupported = adopt(
            &pool,
            AdoptRequest {
                installation_id: id.clone(),
                capabilities: vec![ProviderCapability::Update],
                consent: true,
            },
        )
        .await;
        assert!(matches!(unsupported, Err(AppError::AdoptionCapability(_))));

        set_grant(
            &pool,
            ProviderGrantRequest {
                provider_id: "winget".into(),
                capability: ProviderCapability::Update,
                allowed: true,
            },
        )
        .await
        .unwrap();
        let record = adopt(
            &pool,
            AdoptRequest {
                installation_id: id.clone(),
                capabilities: vec![ProviderCapability::Update],
                consent: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(record.state, "active");
        let status: (String,) =
            sqlx::query_as("SELECT management_status FROM installations WHERE id = ?")
                .bind(&id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status.0, "managed");
        let active = list_active_adoptions(&pool).await.unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, record.id);

        revoke_adoption(&pool, &record.id).await.unwrap();
        let status: (String,) =
            sqlx::query_as("SELECT management_status FROM installations WHERE id = ?")
                .bind(&id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status.0, "unmanaged");
        assert!(list_active_adoptions(&pool).await.unwrap().is_empty());
        let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM installations")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count.0, 1);
    }

    #[tokio::test]
    async fn version_check_distinguishes_unknown_and_update_available() {
        let pool = test_pool("version.sqlite3").await;
        let unknown_id = insert_installation(&pool, Some("winget"), None, "unknown").await;
        let unknown = check_version(&pool, &unknown_id).await.unwrap();
        assert_eq!(unknown.state, "unknown");

        let id = insert_installation(&pool, Some("winget"), Some("1.0.0"), "known").await;
        let now = now_millis();
        let package_id: (String,) =
            sqlx::query_as("SELECT package_id FROM installations WHERE id = ?")
                .bind(&id)
                .fetch_one(&pool)
                .await
                .unwrap();
        sqlx::query(
            "INSERT INTO packages \
             (id, provider_id, external_package_id, name, normalized_name, \
              default_install_type, created_at, updated_at) \
             VALUES (?, 'winget', ?, 'VS Code', 'vs code', 'installer', ?, ?)",
        )
        .bind(new_id())
        .bind(&package_id.0)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO releases \
             (id, package_id, version, normalized_version, is_latest, created_at) \
             VALUES (?, (SELECT id FROM packages WHERE provider_id = 'winget' AND external_package_id = ?), \
                     '1.2.0', '1.2.0', 1, ?)",
        )
        .bind(new_id())
        .bind(&package_id.0)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();

        let result = check_version(&pool, &id).await.unwrap();
        assert_eq!(result.state, "update_available");
        assert_eq!(result.latest_version.as_deref(), Some("1.2.0"));
        assert!(result.strategy_ids.is_empty());
    }

    #[test]
    fn web_result_reports_web_source_and_compares_current_version() {
        let release = WebRelease {
            version: "1.2.0".into(),
            changelog: Some("fixes".into()),
            source_url: "https://github.com/o/r/releases/tag/1.2.0".into(),
            source_label: "GitHub releases API".into(),
        };
        let newer = web_version_result(
            "inst-1",
            Some("1.0.0".into()),
            &release,
            vec![],
            Some("github".into()),
        );
        assert_eq!(newer.state, "update_available");
        assert_eq!(newer.latest_source, "web");
        assert_eq!(newer.current_version.as_deref(), Some("1.0.0"));
        assert_eq!(newer.latest_version.as_deref(), Some("1.2.0"));
        assert!(newer.reason.contains("GitHub releases API"));

        let same = web_version_result(
            "inst-1",
            Some("1.2.0".into()),
            &release,
            vec![],
            Some("github".into()),
        );
        assert_eq!(same.state, "up_to_date");

        let no_current =
            web_version_result("inst-1", None, &release, vec![], Some("github".into()));
        assert_eq!(no_current.state, "unknown");
        assert_eq!(no_current.latest_source, "web");
    }

    #[test]
    fn package_manager_output_parses_winget_choco_and_scoop() {
        assert_eq!(
            parse_package_version_output("Name    Id\nVersion 2.4.1\nAvailable\n"),
            Some("2.4.1".into())
        );
        assert_eq!(
            parse_package_version_output("7zip|24.09\n"),
            Some("24.09".into())
        );
        assert_eq!(
            parse_package_version_output("  Version: v1.9.3  \n"),
            Some("1.9.3".into())
        );
        assert_eq!(parse_package_version_output("nothing useful"), None);
    }

    #[test]
    fn package_manager_requests_are_fixed_and_never_elevated() {
        let config = ProviderConfig::default();
        for provider in ["winget", "chocolatey", "scoop"] {
            let request = package_manager_request(provider, "Some.Package", 120_000).unwrap();
            assert!(process::is_allowed(&request.executable, &config.allowlist));
            assert!(!request.requires_elevation);
            assert!(request.timeout_ms <= 30_000);
        }
        assert!(package_manager_request("unknown", "x", 10_000).is_err());
    }

    #[test]
    fn user_url_mapping_beats_catalog_and_rejects_bad_scheme() {
        let mappings = vec![WebUrlMapping {
            app_name: "Antigravity".into(),
            url: "https://example.com/Antigravity-1.4.0-x64.exe".into(),
        }];
        assert_eq!(
            custom_url_source(&mappings, "Google Antigravity", None),
            Some(WebReleaseSource::CustomUrl {
                url: "https://example.com/Antigravity-1.4.0-x64.exe".into()
            })
        );
        let bad = vec![WebUrlMapping {
            app_name: "Antigravity".into(),
            url: "file:///C:/app.exe".into(),
        }];
        assert!(custom_url_source(&bad, "Antigravity", None).is_none());
    }
}

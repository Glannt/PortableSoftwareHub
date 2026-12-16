use crate::{
    config::ProviderConfig,
    domain::{
        ids::new_id,
        provider::{
            BuiltinProvider, CapabilityCheckDto, ProviderCapability, ProviderDescriptor,
            ProviderGrantRequest, TrustLevel,
        },
        time::now_millis,
    },
    error::{AppError, AppResult},
    infrastructure::provider::{
        builtin::builtin_providers,
        process::{self, ProcessRequest, ProcessResult},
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
}

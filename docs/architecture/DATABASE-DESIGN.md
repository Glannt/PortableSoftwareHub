# Database Design (SQLite + SQLx)

## 1. Conventions

| Quy ước | Giá trị |
|---|---|
| Engine | SQLite ≥ 3.38, WAL, `foreign_keys = ON`, `busy_timeout = 5000ms`, `synchronous = NORMAL` |
| Primary key | `TEXT` UUIDv7 (time-sortable), sinh ở application layer |
| Thời gian | `INTEGER` = unix milliseconds; export/DTO chuyển sang ISO-8601 |
| Boolean | `INTEGER CHECK (... IN (0,1))` |
| Enum | `TEXT CHECK (col IN (...))` — SQLx map sang Rust enum ở boundary |
| JSON | `TEXT` chứa JSON hợp lệ, mặc định `'{}'` hoặc `'[]'` |
| Xóa | Hard delete với `ON DELETE CASCADE/SET NULL`; `audit_events` **append-only** |
| Migration | `app/migrations/0001_core.sql` … `0005_integrity.sql`; chạy bằng `sqlx::migrate!()` |

`Cargo` feature: `sqlx = { version = "0.8", features = ["runtime-tokio", "sqlite", "macros", "uuid", "chrono"] }`. Dùng `query_as!` compile-time checked khi có `DATABASE_URL`; CI dùng `sqlx-data.json` offline mode.

**Không dùng ORM nặng** (ADR-0002): schema có quan hệ rõ, migration kiểm soát được, transaction ảnh hưởng trực tiếp tới update state.

## 2. Migration map

| File | Nội dung |
|---|---|
| `0001_core.sql` | `package_sources`, `applications`, `application_identifiers`, `installations`, `scan_sessions`, `scan_checkpoints`, `discovery_findings` |
| `0002_catalog.sql` | `repositories`, `packages`, `releases`, `assets`, `installation_strategies`, `popularity_snapshots` |
| `0003_lifecycle.sql` | `storage_locations`, `backup_policies`, `adoption_records`, `update_jobs`, `backups`, `export_profiles` |
| `0004_analytics.sql` | `usage_sessions`, `usage_daily_stats`, `audit_events` |
| `0005_integrity.sql` | Index, view, trigger (updated_at, audit append-only) |
| `0011_notifications.sql` | `notifications`: bản cập nhật đã báo, khóa (`product_id`, `version`), `read_at` NULL là chưa đọc; giữ 50 dòng mới nhất |

Thứ tự tạo bảng được chọn để mọi FK tồn tại trước khi DML chạy. `update_jobs.backup_id` là soft reference (không có FK) để tránh cycle với `backups.update_job_id`.

## 3. `0001_core.sql`

```sql
CREATE TABLE package_sources (
    id                TEXT PRIMARY KEY,
    code              TEXT NOT NULL UNIQUE,          -- github | winget | scoop | chocolatey | artcraft | dbx | custom:<name>
    display_name      TEXT NOT NULL,
    kind              TEXT NOT NULL CHECK (kind IN ('builtin','custom')),
    homepage_url      TEXT,
    capabilities_json TEXT NOT NULL DEFAULT '{}',
    trust_level       TEXT NOT NULL CHECK (trust_level IN ('official','trusted','community','untrusted')),
    adapter_version   TEXT NOT NULL DEFAULT '1',
    enabled           INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);

CREATE TABLE applications (
    id              TEXT PRIMARY KEY,
    canonical_name  TEXT NOT NULL,
    normalized_name TEXT NOT NULL,                   -- lowercase + trim
    publisher       TEXT,
    category        TEXT,
    homepage_url    TEXT,
    icon_path       TEXT,
    description     TEXT,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE application_identifiers (
    id               TEXT PRIMARY KEY,
    application_id   TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    kind             TEXT NOT NULL CHECK (kind IN ('package_id','executable_name','publisher_product','msix_family','shortcut_name')),
    value            TEXT NOT NULL,
    normalized_value TEXT NOT NULL,
    provider_id      TEXT REFERENCES package_sources(id) ON DELETE SET NULL,
    confidence       TEXT NOT NULL CHECK (confidence IN ('high','medium','low')),
    created_at       INTEGER NOT NULL
);

CREATE TABLE installations (
    id                   TEXT PRIMARY KEY,
    application_id       TEXT NOT NULL REFERENCES applications(id) ON DELETE RESTRICT,
    normalized_install_path TEXT NOT NULL,           -- internal: canonicalized path, không gửi UI
    install_path         TEXT NOT NULL,
    executable_path      TEXT,
    install_type         TEXT NOT NULL CHECK (install_type IN ('portable','installer','msix','package_manager','unknown')),
    management_status    TEXT NOT NULL CHECK (management_status IN ('discovered','pending_adoption','managed','external','unmanaged')),
    installed_version    TEXT,
    version_confidence   TEXT NOT NULL CHECK (version_confidence IN ('high','medium','low','unknown')),
    provider_id          TEXT REFERENCES package_sources(id) ON DELETE SET NULL,
    package_id           TEXT,
    update_capability    TEXT NOT NULL CHECK (update_capability IN ('supported','conditional','unsupported','unknown')),
    is_portable_root     INTEGER NOT NULL DEFAULT 0 CHECK (is_portable_root IN (0,1)),
    first_seen_at        INTEGER NOT NULL,
    last_scanned_at      INTEGER,
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL,
    UNIQUE (application_id, normalized_install_path) -- INV-01: nhiều installation cho cùng app
);

CREATE TABLE scan_sessions (
    id               TEXT PRIMARY KEY,
    mode             TEXT NOT NULL CHECK (mode IN ('quick','deep','incremental','targeted','removable')),
    status           TEXT NOT NULL CHECK (status IN ('queued','running','paused','completed','cancelled','failed')),
    target_path      TEXT,
    volume_id        TEXT,
    started_at       INTEGER,
    finished_at      INTEGER,
    files_seen       INTEGER NOT NULL DEFAULT 0,
    findings_count   INTEGER NOT NULL DEFAULT 0,
    error_summary_json TEXT NOT NULL DEFAULT '{}',
    created_at       INTEGER NOT NULL
);

CREATE TABLE scan_checkpoints (
    scan_session_id TEXT PRIMARY KEY REFERENCES scan_sessions(id) ON DELETE CASCADE,
    last_path       TEXT NOT NULL,
    files_seen      INTEGER NOT NULL DEFAULT 0,
    state_json      TEXT NOT NULL DEFAULT '{}',     -- exclusions hash, stage cursor
    updated_at      INTEGER NOT NULL
);

CREATE TABLE discovery_findings (
    id               TEXT PRIMARY KEY,
    scan_session_id  TEXT NOT NULL REFERENCES scan_sessions(id) ON DELETE CASCADE,
    installation_id  TEXT REFERENCES installations(id) ON DELETE SET NULL,
    application_id   TEXT REFERENCES applications(id) ON DELETE SET NULL,
    source           TEXT NOT NULL CHECK (source IN ('registry','appx','winget','scoop','start_menu','known_dir','pe_file','shortcut','provider')),
    raw_name         TEXT NOT NULL,
    raw_path         TEXT,
    evidence_json    TEXT NOT NULL DEFAULT '{}',
    confidence       TEXT NOT NULL CHECK (confidence IN ('high','medium','low')),
    confidence_score REAL NOT NULL CHECK (confidence_score >= 0 AND confidence_score <= 1),
    status           TEXT NOT NULL CHECK (status IN ('unresolved','linked','rejected','needs_review')),
    created_at       INTEGER NOT NULL
);
```

## 4. `0002_catalog.sql`

```sql
CREATE TABLE repositories (
    id            TEXT PRIMARY KEY,
    provider_id   TEXT NOT NULL REFERENCES package_sources(id) ON DELETE CASCADE,
    name          TEXT NOT NULL,
    url           TEXT NOT NULL,
    kind          TEXT NOT NULL CHECK (kind IN ('builtin','custom','catalog')),
    trust_level   TEXT NOT NULL CHECK (trust_level IN ('official','trusted','community','untrusted')),
    enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    last_synced_at INTEGER,
    created_at    INTEGER NOT NULL,
    UNIQUE (provider_id, url)
);

CREATE TABLE packages (
    id                  TEXT PRIMARY KEY,
    provider_id         TEXT NOT NULL REFERENCES package_sources(id) ON DELETE CASCADE,
    repository_id       TEXT REFERENCES repositories(id) ON DELETE SET NULL,
    external_package_id TEXT NOT NULL,
    name                TEXT NOT NULL,
    normalized_name     TEXT NOT NULL,
    publisher           TEXT,
    category            TEXT,
    homepage_url        TEXT,
    description         TEXT,
    default_install_type TEXT NOT NULL CHECK (default_install_type IN ('portable','installer','msix','package_manager','unknown')),
    metadata_json       TEXT NOT NULL DEFAULT '{}',
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    UNIQUE (provider_id, external_package_id)
);

CREATE TABLE releases (
    id               TEXT PRIMARY KEY,
    package_id       TEXT NOT NULL REFERENCES packages(id) ON DELETE CASCADE,
    version          TEXT NOT NULL,
    normalized_version TEXT NOT NULL,
    released_at      INTEGER,
    changelog        TEXT,
    source_url       TEXT,
    is_prerelease    INTEGER NOT NULL DEFAULT 0 CHECK (is_prerelease IN (0,1)),
    is_latest        INTEGER NOT NULL DEFAULT 0 CHECK (is_latest IN (0,1)),
    created_at       INTEGER NOT NULL,
    UNIQUE (package_id, normalized_version)
);

CREATE TABLE assets (
    id               TEXT PRIMARY KEY,
    release_id       TEXT NOT NULL REFERENCES releases(id) ON DELETE CASCADE,
    name             TEXT NOT NULL,
    url              TEXT NOT NULL,
    os               TEXT NOT NULL CHECK (os IN ('windows','linux','macos','any')),
    arch             TEXT NOT NULL CHECK (arch IN ('x64','arm64','x86','any')),
    kind             TEXT NOT NULL CHECK (kind IN ('installer','portable_archive','msix','manifest')),
    size_bytes       INTEGER,
    sha256           TEXT,
    signature_status TEXT NOT NULL CHECK (signature_status IN ('verified','unverified','unsigned','unknown')),
    created_at       INTEGER NOT NULL
);

CREATE TABLE installation_strategies (
    id                TEXT PRIMARY KEY,
    package_id        TEXT REFERENCES packages(id) ON DELETE CASCADE,
    application_id    TEXT REFERENCES applications(id) ON DELETE CASCADE,
    name              TEXT NOT NULL,
    kind              TEXT NOT NULL CHECK (kind IN ('portable_archive','installer_silent','winget','scoop','choco','official_launcher','manual')),
    steps_json        TEXT NOT NULL,                  -- chỉ args array / file ops, KHÔNG shell string
    requires_elevation INTEGER NOT NULL DEFAULT 0 CHECK (requires_elevation IN (0,1)),
    supports_backup   INTEGER NOT NULL DEFAULT 0 CHECK (supports_backup IN (0,1)),
    supports_rollback INTEGER NOT NULL DEFAULT 0 CHECK (supports_rollback IN (0,1)),
    supports_uninstall INTEGER NOT NULL DEFAULT 0 CHECK (supports_uninstall IN (0,1)),
    priority          INTEGER NOT NULL DEFAULT 100,
    enabled           INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    CHECK (package_id IS NOT NULL OR application_id IS NOT NULL)
);

CREATE TABLE popularity_snapshots (
    id                   TEXT PRIMARY KEY,
    application_id       TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    source               TEXT NOT NULL,              -- github | winget | scoop | custom
    score                REAL NOT NULL,
    stars                INTEGER,
    downloads            INTEGER,
    release_count_90d    INTEGER,
    captured_at          INTEGER NOT NULL,
    UNIQUE (application_id, source, captured_at)
);
```

## 5. `0003_lifecycle.sql`

```sql
CREATE TABLE storage_locations (
    key        TEXT PRIMARY KEY CHECK (key IN ('apps','downloads','cache','backups','repository','logs')),
    path       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE backup_policies (
    id              TEXT PRIMARY KEY,
    installation_id TEXT NOT NULL REFERENCES installations(id) ON DELETE CASCADE,
    mode            TEXT NOT NULL CHECK (mode IN ('app_only','app_and_config','config_only','provider_managed','none')),
    retention_count INTEGER NOT NULL DEFAULT 2 CHECK (retention_count >= 0 AND retention_count <= 50),
    include_paths_json TEXT NOT NULL DEFAULT '[]',    -- do adapter xác định, không copy bừa
    enabled         INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    UNIQUE (installation_id)                          -- INV-07: policy per installation
);

CREATE TABLE adoption_records (
    id                    TEXT PRIMARY KEY,
    installation_id       TEXT NOT NULL REFERENCES installations(id) ON DELETE RESTRICT,
    application_id        TEXT NOT NULL REFERENCES applications(id) ON DELETE RESTRICT,
    from_status           TEXT NOT NULL,
    to_status             TEXT NOT NULL,
    state                 TEXT NOT NULL CHECK (state IN ('draft','validated','awaiting_consent','active','rejected','revoked')),
    detected_provider_id  TEXT REFERENCES package_sources(id) ON DELETE SET NULL,
    detected_package_id   TEXT,
    granted_capabilities_json TEXT NOT NULL DEFAULT '[]',
    user_data_paths_json  TEXT NOT NULL DEFAULT '[]',
    requires_elevation    INTEGER NOT NULL DEFAULT 0 CHECK (requires_elevation IN (0,1)),
    consented_at          INTEGER,
    revoked_at            INTEGER,
    created_at            INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL
);

CREATE TABLE update_jobs (
    id               TEXT PRIMARY KEY,
    installation_id  TEXT NOT NULL REFERENCES installations(id) ON DELETE RESTRICT,
    application_id   TEXT NOT NULL REFERENCES applications(id) ON DELETE RESTRICT,
    release_id       TEXT REFERENCES releases(id) ON DELETE SET NULL,
    strategy_id      TEXT REFERENCES installation_strategies(id) ON DELETE SET NULL,
    backup_id        TEXT,                            -- soft ref -> backups.id, tránh FK cycle
    state            TEXT NOT NULL CHECK (state IN ('queued','awaiting_consent','backup','staging','verifying','applying','validating','completed','failed','rolled_back','cancelled')),
    from_version     TEXT,
    to_version       TEXT,
    error_code       TEXT,
    error_message    TEXT,
    started_at       INTEGER,
    finished_at      INTEGER,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
);

CREATE TABLE backups (
    id               TEXT PRIMARY KEY,
    installation_id  TEXT NOT NULL REFERENCES installations(id) ON DELETE RESTRICT,
    policy_id        TEXT REFERENCES backup_policies(id) ON DELETE SET NULL,
    update_job_id    TEXT REFERENCES update_jobs(id) ON DELETE SET NULL,
    status           TEXT NOT NULL CHECK (status IN ('creating','completed','failed','restoring','restored','deleted')),
    path             TEXT,
    size_bytes       INTEGER,
    sha256           TEXT,
    version_before   TEXT,
    created_at       INTEGER NOT NULL,
    completed_at     INTEGER,
    expires_at       INTEGER
);

CREATE TABLE export_profiles (
    id            TEXT PRIMARY KEY,
    kind          TEXT NOT NULL CHECK (kind IN ('environment_profile','configuration_backup')),
    name          TEXT NOT NULL,
    schema_version INTEGER NOT NULL,
    payload_json  TEXT NOT NULL,                      -- đã scrub secret
    created_by    TEXT,
    created_at    INTEGER NOT NULL,
    imported_at   INTEGER
);
```

## 6. `0004_analytics.sql`

```sql
CREATE TABLE usage_sessions (
    id                TEXT PRIMARY KEY,
    installation_id   TEXT NOT NULL REFERENCES installations(id) ON DELETE CASCADE,
    application_id    TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    source            TEXT NOT NULL CHECK (source IN ('hub_launch','windows_foreground')),
    started_at        INTEGER NOT NULL,
    ended_at          INTEGER,
    active_duration_ms INTEGER NOT NULL DEFAULT 0,
    is_background     INTEGER NOT NULL DEFAULT 0 CHECK (is_background IN (0,1)),
    created_at        INTEGER NOT NULL
);

CREATE TABLE usage_daily_stats (
    id                TEXT PRIMARY KEY,
    application_id    TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    day               TEXT NOT NULL,                  -- YYYY-MM-DD
    launch_count      INTEGER NOT NULL DEFAULT 0,
    active_duration_ms INTEGER NOT NULL DEFAULT 0,
    score             REAL NOT NULL DEFAULT 0,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    UNIQUE (application_id, day)
);

CREATE TABLE audit_events (
    id             TEXT PRIMARY KEY,
    event_type     TEXT NOT NULL,
    actor          TEXT NOT NULL CHECK (actor IN ('user','system','provider')),
    target_type    TEXT NOT NULL,
    target_id      TEXT,
    action         TEXT NOT NULL,
    status         TEXT NOT NULL CHECK (status IN ('success','failure','denied')),
    metadata_json  TEXT NOT NULL DEFAULT '{}',
    created_at     INTEGER NOT NULL
);
```

## 7. `0005_integrity.sql`

```sql
-- Identity & lookup indexes
CREATE UNIQUE INDEX idx_applications_identity
    ON applications(normalized_name, COALESCE(publisher, ''));
CREATE UNIQUE INDEX idx_identifiers_lookup
    ON application_identifiers(kind, normalized_value, COALESCE(provider_id, ''));
CREATE INDEX idx_installations_app ON installations(application_id);
CREATE INDEX idx_installations_status ON installations(management_status);
CREATE INDEX idx_findings_session ON discovery_findings(scan_session_id);
CREATE INDEX idx_findings_install ON discovery_findings(installation_id);
CREATE INDEX idx_findings_status ON discovery_findings(status);
CREATE INDEX idx_packages_provider_name ON packages(provider_id, normalized_name);
CREATE INDEX idx_releases_latest ON releases(package_id, is_latest DESC, released_at DESC);
CREATE INDEX idx_update_jobs_state ON update_jobs(state, created_at DESC);
CREATE INDEX idx_backups_install ON backups(installation_id, created_at DESC);
CREATE INDEX idx_usage_sessions_app ON usage_sessions(application_id, started_at DESC);
CREATE INDEX idx_audit_created ON audit_events(created_at DESC, event_type);

-- Views
CREATE VIEW v_installation_summary AS
SELECT i.id, a.canonical_name AS application_name, i.install_path, i.install_type,
       i.management_status, i.installed_version, i.version_confidence,
       i.update_capability, i.provider_id, i.package_id, i.last_scanned_at
FROM installations i
JOIN applications a ON a.id = i.application_id;

CREATE VIEW v_latest_release AS
SELECT r.id, r.package_id, r.version, r.released_at, r.source_url, r.changelog
FROM releases r
WHERE r.is_latest = 1;

CREATE VIEW v_usage_rank_30d AS
SELECT application_id,
       SUM(launch_count) AS launches,
       SUM(active_duration_ms) AS active_ms,
       MAX(score) AS score
FROM usage_daily_stats
WHERE day >= date('now', '-30 days')
GROUP BY application_id
ORDER BY score DESC;

-- updated_at triggers (recursive_triggers mặc định OFF)
CREATE TRIGGER trg_applications_updated_at AFTER UPDATE ON applications BEGIN
    UPDATE applications SET updated_at = strftime('%s','now') * 1000 WHERE id = NEW.id;
END;
CREATE TRIGGER trg_installations_updated_at AFTER UPDATE ON installations BEGIN
    UPDATE installations SET updated_at = strftime('%s','now') * 1000 WHERE id = NEW.id;
END;
CREATE TRIGGER trg_packages_updated_at AFTER UPDATE ON packages BEGIN
    UPDATE packages SET updated_at = strftime('%s','now') * 1000 WHERE id = NEW.id;
END;
CREATE TRIGGER trg_update_jobs_updated_at AFTER UPDATE ON update_jobs BEGIN
    UPDATE update_jobs SET updated_at = strftime('%s','now') * 1000 WHERE id = NEW.id;
END;
CREATE TRIGGER trg_backup_policies_updated_at AFTER UPDATE ON backup_policies BEGIN
    UPDATE backup_policies SET updated_at = strftime('%s','now') * 1000 WHERE id = NEW.id;
END;

-- Audit append-only (INV-10 / audit integrity)
CREATE TRIGGER trg_audit_no_update BEFORE UPDATE ON audit_events BEGIN
    SELECT RAISE(ABORT, 'audit_events is append-only');
END;
CREATE TRIGGER trg_audit_no_delete BEFORE DELETE ON audit_events BEGIN
    SELECT RAISE(ABORT, 'audit_events is append-only');
END;
```

## 8. Transaction boundaries

| Thao tác | Trong transaction | Ngoài transaction |
|---|---|---|
| Reconciliation scan | Upsert `applications`, `installations`, `findings`, checkpoint | Traversal filesystem, đọc PE/Registry, HTTP provider |
| Adoption | Insert `adoption_records`, update `management_status`, audit event | Hiển thị wizard, xác nhận user |
| Update job | Compare-and-set `state`, ghi `error_code`, audit | Download, extract, chạy CLI, copy backup |
| Backup | Insert `backups`, update policy counters | File copy, checksum |

Mẫu compare-and-set (tránh race khi cancel):

```rust
let mut tx = pool.begin().await?;
let affected = sqlx::query!(
    "UPDATE update_jobs SET state = 'staging', updated_at = ? \
     WHERE id = ? AND state = 'awaiting_consent'",
    now, job_id
).execute(&mut *tx).await?.rows_affected();
if affected != 1 { return Err(AppError::ConcurrentStateChange); }
tx.commit().await?;
```

Side-effect có idempotency key = `job_id` / `session_id` để retry không tạo duplicate backup/installation.

## 9. Retention cleanup (INV-08)

Chạy sau mỗi update job thành công và lúc startup:

```sql
WITH keep AS (
    SELECT id FROM backups
    WHERE installation_id = ?1
    ORDER BY created_at DESC
    LIMIT ?2                       -- retention_count từ backup_policies
)
DELETE FROM backups
WHERE installation_id = ?1
  AND id NOT IN (SELECT id FROM keep)
  AND id NOT IN (
      SELECT backup_id FROM update_jobs
      WHERE backup_id IS NOT NULL
        AND state IN ('backup','staging','verifying','applying','validating')
  );
```

## 10. ERD (rút gọn)

```mermaid
erDiagram
    APPLICATIONS ||--o{ INSTALLATIONS : "has many"
    APPLICATIONS ||--o{ APPLICATION_IDENTIFIERS : "identified by"
    SCAN_SESSIONS ||--o{ DISCOVERY_FINDINGS : "generates"
    DISCOVERY_FINDINGS }o--o| INSTALLATIONS : "linked to"
    PACKAGE_SOURCES ||--o{ PACKAGES : "publishes"
    PACKAGE_SOURCES ||--o{ INSTALLATIONS : "provides"
    REPOSITORIES ||--o{ PACKAGES : "contains"
    PACKAGES ||--o{ RELEASES : "publishes"
    RELEASES ||--o{ ASSETS : "contains"
    INSTALLATIONS ||--o{ ADOPTION_RECORDS : "adopted by"
    INSTALLATIONS ||--o{ UPDATE_JOBS : "updated by"
    UPDATE_JOBS ||--o{ BACKUPS : "protected by"
    BACKUP_POLICIES ||--o{ BACKUPS : "governs"
    INSTALLATIONS ||--o{ USAGE_SESSIONS : "used in"
    APPLICATIONS ||--o{ POPULARITY_SNAPSHOTS : "ranked in"
```

`STORAGE_LOCATIONS` không có FK tới installations: root lưu cấu hình, installation lưu đường dẫn thực tế (có thể nằm ngoài root khi được Adopt).


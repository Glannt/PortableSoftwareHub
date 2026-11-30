CREATE TABLE storage_locations (
    key        TEXT PRIMARY KEY CHECK (key IN ('apps','downloads','cache','backups','repository','logs')),
    path       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE backup_policies (
    id                TEXT PRIMARY KEY,
    installation_id   TEXT NOT NULL REFERENCES installations(id) ON DELETE CASCADE,
    mode              TEXT NOT NULL CHECK (mode IN ('app_only','app_and_config','config_only','provider_managed','none')),
    retention_count   INTEGER NOT NULL DEFAULT 2 CHECK (retention_count >= 0 AND retention_count <= 50),
    include_paths_json TEXT NOT NULL DEFAULT '[]',
    enabled           INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    UNIQUE (installation_id)
);

CREATE TABLE adoption_records (
    id                       TEXT PRIMARY KEY,
    installation_id          TEXT NOT NULL REFERENCES installations(id) ON DELETE RESTRICT,
    application_id           TEXT NOT NULL REFERENCES applications(id) ON DELETE RESTRICT,
    from_status              TEXT NOT NULL,
    to_status                TEXT NOT NULL,
    state                    TEXT NOT NULL CHECK (state IN ('draft','validated','awaiting_consent','active','rejected','revoked')),
    detected_provider_id     TEXT REFERENCES package_sources(id) ON DELETE SET NULL,
    detected_package_id      TEXT,
    granted_capabilities_json TEXT NOT NULL DEFAULT '[]',
    user_data_paths_json     TEXT NOT NULL DEFAULT '[]',
    requires_elevation       INTEGER NOT NULL DEFAULT 0 CHECK (requires_elevation IN (0,1)),
    consented_at             INTEGER,
    revoked_at               INTEGER,
    created_at               INTEGER NOT NULL,
    updated_at               INTEGER NOT NULL
);

CREATE TABLE update_jobs (
    id               TEXT PRIMARY KEY,
    installation_id  TEXT NOT NULL REFERENCES installations(id) ON DELETE RESTRICT,
    application_id   TEXT NOT NULL REFERENCES applications(id) ON DELETE RESTRICT,
    release_id       TEXT REFERENCES releases(id) ON DELETE SET NULL,
    strategy_id      TEXT REFERENCES installation_strategies(id) ON DELETE SET NULL,
    backup_id        TEXT,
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
    id             TEXT PRIMARY KEY,
    kind           TEXT NOT NULL CHECK (kind IN ('environment_profile','configuration_backup')),
    name           TEXT NOT NULL,
    schema_version INTEGER NOT NULL,
    payload_json   TEXT NOT NULL,
    created_by     TEXT,
    created_at     INTEGER NOT NULL,
    imported_at    INTEGER
);

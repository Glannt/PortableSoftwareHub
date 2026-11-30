CREATE TABLE package_sources (
    id                TEXT PRIMARY KEY,
    code              TEXT NOT NULL UNIQUE,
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
    normalized_name TEXT NOT NULL,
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
    id                      TEXT PRIMARY KEY,
    application_id          TEXT NOT NULL REFERENCES applications(id) ON DELETE RESTRICT,
    normalized_install_path TEXT NOT NULL,
    install_path            TEXT NOT NULL,
    executable_path         TEXT,
    install_type            TEXT NOT NULL CHECK (install_type IN ('portable','installer','msix','package_manager','unknown')),
    management_status       TEXT NOT NULL CHECK (management_status IN ('discovered','pending_adoption','managed','external','unmanaged')),
    installed_version       TEXT,
    version_confidence      TEXT NOT NULL CHECK (version_confidence IN ('high','medium','low','unknown')),
    provider_id             TEXT REFERENCES package_sources(id) ON DELETE SET NULL,
    package_id              TEXT,
    update_capability       TEXT NOT NULL CHECK (update_capability IN ('supported','conditional','unsupported','unknown')),
    is_portable_root        INTEGER NOT NULL DEFAULT 0 CHECK (is_portable_root IN (0,1)),
    first_seen_at           INTEGER NOT NULL,
    last_scanned_at         INTEGER,
    created_at              INTEGER NOT NULL,
    updated_at              INTEGER NOT NULL,
    UNIQUE (application_id, normalized_install_path)
);

CREATE TABLE scan_sessions (
    id                TEXT PRIMARY KEY,
    mode              TEXT NOT NULL CHECK (mode IN ('quick','deep','incremental','targeted','removable')),
    status            TEXT NOT NULL CHECK (status IN ('queued','running','paused','completed','cancelled','failed')),
    target_path       TEXT,
    volume_id         TEXT,
    started_at        INTEGER,
    finished_at       INTEGER,
    files_seen        INTEGER NOT NULL DEFAULT 0,
    findings_count    INTEGER NOT NULL DEFAULT 0,
    error_summary_json TEXT NOT NULL DEFAULT '{}',
    created_at        INTEGER NOT NULL
);

CREATE TABLE scan_checkpoints (
    scan_session_id TEXT PRIMARY KEY REFERENCES scan_sessions(id) ON DELETE CASCADE,
    last_path       TEXT NOT NULL,
    files_seen      INTEGER NOT NULL DEFAULT 0,
    state_json      TEXT NOT NULL DEFAULT '{}',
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

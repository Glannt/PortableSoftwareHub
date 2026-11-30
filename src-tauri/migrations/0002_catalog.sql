CREATE TABLE repositories (
    id             TEXT PRIMARY KEY,
    provider_id    TEXT NOT NULL REFERENCES package_sources(id) ON DELETE CASCADE,
    name           TEXT NOT NULL,
    url            TEXT NOT NULL,
    kind           TEXT NOT NULL CHECK (kind IN ('builtin','custom','catalog')),
    trust_level    TEXT NOT NULL CHECK (trust_level IN ('official','trusted','community','untrusted')),
    enabled        INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    last_synced_at INTEGER,
    created_at     INTEGER NOT NULL,
    UNIQUE (provider_id, url)
);

CREATE TABLE packages (
    id                   TEXT PRIMARY KEY,
    provider_id          TEXT NOT NULL REFERENCES package_sources(id) ON DELETE CASCADE,
    repository_id        TEXT REFERENCES repositories(id) ON DELETE SET NULL,
    external_package_id  TEXT NOT NULL,
    name                 TEXT NOT NULL,
    normalized_name      TEXT NOT NULL,
    publisher            TEXT,
    category             TEXT,
    homepage_url         TEXT,
    description          TEXT,
    default_install_type TEXT NOT NULL CHECK (default_install_type IN ('portable','installer','msix','package_manager','unknown')),
    metadata_json        TEXT NOT NULL DEFAULT '{}',
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL,
    UNIQUE (provider_id, external_package_id)
);

CREATE TABLE releases (
    id                TEXT PRIMARY KEY,
    package_id        TEXT NOT NULL REFERENCES packages(id) ON DELETE CASCADE,
    version           TEXT NOT NULL,
    normalized_version TEXT NOT NULL,
    released_at       INTEGER,
    changelog         TEXT,
    source_url        TEXT,
    is_prerelease     INTEGER NOT NULL DEFAULT 0 CHECK (is_prerelease IN (0,1)),
    is_latest         INTEGER NOT NULL DEFAULT 0 CHECK (is_latest IN (0,1)),
    created_at        INTEGER NOT NULL,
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
    id                 TEXT PRIMARY KEY,
    package_id         TEXT REFERENCES packages(id) ON DELETE CASCADE,
    application_id     TEXT REFERENCES applications(id) ON DELETE CASCADE,
    name               TEXT NOT NULL,
    kind               TEXT NOT NULL CHECK (kind IN ('portable_archive','installer_silent','winget','scoop','choco','official_launcher','manual')),
    steps_json         TEXT NOT NULL,
    requires_elevation INTEGER NOT NULL DEFAULT 0 CHECK (requires_elevation IN (0,1)),
    supports_backup    INTEGER NOT NULL DEFAULT 0 CHECK (supports_backup IN (0,1)),
    supports_rollback  INTEGER NOT NULL DEFAULT 0 CHECK (supports_rollback IN (0,1)),
    supports_uninstall INTEGER NOT NULL DEFAULT 0 CHECK (supports_uninstall IN (0,1)),
    priority           INTEGER NOT NULL DEFAULT 100,
    enabled            INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    created_at         INTEGER NOT NULL,
    updated_at         INTEGER NOT NULL,
    CHECK (package_id IS NOT NULL OR application_id IS NOT NULL)
);

CREATE TABLE popularity_snapshots (
    id                TEXT PRIMARY KEY,
    application_id    TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    source            TEXT NOT NULL,
    score             REAL NOT NULL,
    stars             INTEGER,
    downloads         INTEGER,
    release_count_90d INTEGER,
    captured_at       INTEGER NOT NULL,
    UNIQUE (application_id, source, captured_at)
);

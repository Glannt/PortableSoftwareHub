CREATE TABLE provider_capability_grants (
    provider_id TEXT NOT NULL REFERENCES package_sources(id) ON DELETE CASCADE,
    capability  TEXT NOT NULL CHECK (capability IN
        ('search','listInstalled','resolveVersion','listReleases','download',
         'install','update','uninstall','verifySignature')),
    allowed     INTEGER NOT NULL CHECK (allowed IN (0,1)),
    granted_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (provider_id, capability)
);

CREATE INDEX idx_provider_grants_provider ON provider_capability_grants(provider_id);

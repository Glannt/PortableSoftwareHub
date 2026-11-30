-- M4/M5: download → verify → silent install. Mọi field đều có default để DB cũ migrate được.
ALTER TABLE update_jobs ADD COLUMN consent_at INTEGER;
ALTER TABLE update_jobs ADD COLUMN download_url TEXT;
ALTER TABLE update_jobs ADD COLUMN expected_sha256 TEXT;
ALTER TABLE update_jobs ADD COLUMN actual_sha256 TEXT;
ALTER TABLE update_jobs
    ADD COLUMN signature_status TEXT NOT NULL DEFAULT 'unknown'
    CHECK (signature_status IN ('verified', 'unverified', 'unsigned', 'unknown'));
ALTER TABLE update_jobs ADD COLUMN staging_path TEXT;
ALTER TABLE update_jobs ADD COLUMN command_preview_json TEXT;
ALTER TABLE update_jobs ADD COLUMN operation_id TEXT;
ALTER TABLE update_jobs ADD COLUMN provider_id TEXT;
ALTER TABLE update_jobs ADD COLUMN installer_kind TEXT;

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

CREATE TRIGGER trg_audit_no_update BEFORE UPDATE ON audit_events BEGIN
    SELECT RAISE(ABORT, 'audit_events is append-only');
END;
CREATE TRIGGER trg_audit_no_delete BEFORE DELETE ON audit_events BEGIN
    SELECT RAISE(ABORT, 'audit_events is append-only');
END;

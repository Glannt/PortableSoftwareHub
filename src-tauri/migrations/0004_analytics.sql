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
    day               TEXT NOT NULL,
    launch_count      INTEGER NOT NULL DEFAULT 0,
    active_duration_ms INTEGER NOT NULL DEFAULT 0,
    score             REAL NOT NULL DEFAULT 0,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    UNIQUE (application_id, day)
);

CREATE TABLE audit_events (
    id            TEXT PRIMARY KEY,
    event_type    TEXT NOT NULL,
    actor         TEXT NOT NULL CHECK (actor IN ('user','system','provider')),
    target_type   TEXT NOT NULL,
    target_id     TEXT,
    action        TEXT NOT NULL,
    status        TEXT NOT NULL CHECK (status IN ('success','failure','denied')),
    metadata_json TEXT NOT NULL DEFAULT '{}',
    created_at    INTEGER NOT NULL
);

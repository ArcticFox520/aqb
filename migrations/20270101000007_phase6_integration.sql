-- Phase 6: append-only job events, settings audit and exported file records.
-- Additive only: existing tables are not rebuilt.

CREATE TABLE job_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    event_type TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    created_at INTEGER NOT NULL
);

CREATE INDEX idx_job_events_job_id_id ON job_events(job_id, id);

CREATE TRIGGER trg_job_events_immutable_update
BEFORE UPDATE ON job_events
BEGIN
    SELECT RAISE(ABORT, 'job events are append-only');
END;

CREATE TRIGGER trg_job_events_immutable_delete
BEFORE DELETE ON job_events
BEGIN
    SELECT RAISE(ABORT, 'job events are append-only');
END;

CREATE TABLE settings_audit (
    id TEXT PRIMARY KEY NOT NULL,
    setting_key TEXT NOT NULL,
    old_value_json TEXT CHECK (old_value_json IS NULL OR json_valid(old_value_json)),
    new_value_json TEXT NOT NULL CHECK (json_valid(new_value_json)),
    actor TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version >= 1),
    created_at INTEGER NOT NULL
);

CREATE INDEX idx_settings_audit_key_created ON settings_audit(setting_key, created_at);

CREATE TRIGGER trg_settings_audit_immutable_update
BEFORE UPDATE ON settings_audit
BEGIN
    SELECT RAISE(ABORT, 'settings audit is append-only');
END;

CREATE TRIGGER trg_settings_audit_immutable_delete
BEFORE DELETE ON settings_audit
BEGIN
    SELECT RAISE(ABORT, 'settings audit is append-only');
END;

CREATE TABLE export_files (
    id TEXT PRIMARY KEY NOT NULL,
    job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    filename TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    sha256 TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE INDEX idx_export_files_job_id ON export_files(job_id);
CREATE INDEX idx_export_files_deleted_at ON export_files(deleted_at);

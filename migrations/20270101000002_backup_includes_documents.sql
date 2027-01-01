-- Track whether a backup archive includes document files in addition to uploads.

ALTER TABLE backup_records
ADD COLUMN includes_documents INTEGER NOT NULL DEFAULT 0
CHECK (includes_documents IN (0, 1));

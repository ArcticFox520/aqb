-- Phase 4: idempotent AI generation/extraction requests and job list filtering.

ALTER TABLE ai_generation_jobs ADD COLUMN idempotency_key TEXT;

CREATE UNIQUE INDEX uq_ai_generation_jobs_idempotency
    ON ai_generation_jobs(idempotency_key)
    WHERE idempotency_key IS NOT NULL;

CREATE INDEX idx_jobs_kind_status_created
    ON jobs(kind, status, created_at);

-- Phase 5: learning sessions, grading decisions, reviews, exams and statistics.
-- Additive only: existing tables are not rebuilt.

ALTER TABLE practice_answers
    ADD COLUMN grading_job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL;

ALTER TABLE grading_records ADD COLUMN failure_code TEXT;
ALTER TABLE grading_records ADD COLUMN failure_message TEXT;

ALTER TABLE review_schedules
    ADD COLUMN manual_mastered INTEGER NOT NULL DEFAULT 0
    CHECK (manual_mastered IN (0, 1));
ALTER TABLE review_schedules ADD COLUMN manual_mastered_at INTEGER;

ALTER TABLE learning_daily_stats
    ADD COLUMN attempt_count INTEGER NOT NULL DEFAULT 0
    CHECK (attempt_count >= 0);

CREATE TABLE learning_events (
    id TEXT PRIMARY KEY NOT NULL,
    event_type TEXT NOT NULL CHECK (
        event_type IN ('grading_confirmed', 'grading_adjusted', 'grading_rejected')
    ),
    grading_id TEXT NOT NULL REFERENCES grading_records(id) ON DELETE RESTRICT,
    answer_id TEXT NOT NULL REFERENCES practice_answers(id) ON DELETE RESTRICT,
    question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE RESTRICT,
    session_id TEXT NOT NULL REFERENCES practice_sessions(id) ON DELETE RESTRICT,
    exam_attempt_id TEXT REFERENCES exam_attempts(id) ON DELETE SET NULL,
    decision_version INTEGER NOT NULL CHECK (decision_version >= 1),
    final_score REAL,
    max_score REAL NOT NULL CHECK (max_score > 0),
    review_eligible INTEGER NOT NULL CHECK (review_eligible IN (0, 1)),
    payload_json TEXT CHECK (payload_json IS NULL OR json_valid(payload_json)),
    created_at INTEGER NOT NULL,
    UNIQUE (grading_id, decision_version)
);

CREATE INDEX idx_learning_events_question
    ON learning_events(question_id, created_at);
CREATE INDEX idx_learning_events_answer
    ON learning_events(answer_id, created_at);

CREATE TABLE request_idempotency (
    scope TEXT NOT NULL,
    idempotency_key TEXT NOT NULL,
    request_hash TEXT NOT NULL,
    response_json TEXT NOT NULL CHECK (json_valid(response_json)),
    created_at INTEGER NOT NULL,
    PRIMARY KEY (scope, idempotency_key)
);

CREATE TABLE learning_stats_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    timezone TEXT NOT NULL,
    subjective_correct_ratio REAL NOT NULL,
    caliber_version INTEGER NOT NULL,
    rebuilt_at INTEGER NOT NULL
);

CREATE UNIQUE INDEX uq_grading_records_job
    ON grading_records(job_id) WHERE job_id IS NOT NULL;

CREATE INDEX idx_practice_answers_work
    ON practice_answers(session_id, question_id, is_latest, submission_status);
CREATE INDEX idx_grading_records_question_current
    ON grading_records(question_id, is_current, status);
CREATE INDEX idx_exam_attempts_status_deadline
    ON exam_attempts(status, deadline_at);
CREATE INDEX idx_review_schedules_status_due
    ON review_schedules(status, due_at);
CREATE INDEX idx_exams_status_deleted
    ON exams(status, deleted_at);

CREATE TRIGGER trg_learning_events_immutable_update
BEFORE UPDATE ON learning_events
BEGIN
    SELECT RAISE(ABORT, 'learning events are immutable');
END;

CREATE TRIGGER trg_learning_events_immutable_delete
BEFORE DELETE ON learning_events
BEGIN
    SELECT RAISE(ABORT, 'learning events are immutable');
END;

CREATE TRIGGER trg_review_events_immutable_update
BEFORE UPDATE ON review_events
BEGIN
    SELECT RAISE(ABORT, 'review events are immutable');
END;

CREATE TRIGGER trg_review_events_immutable_delete
BEFORE DELETE ON review_events
BEGIN
    SELECT RAISE(ABORT, 'review events are immutable');
END;

CREATE TRIGGER trg_grading_adjustments_immutable_update
BEFORE UPDATE ON grading_adjustments
BEGIN
    SELECT RAISE(ABORT, 'grading adjustments are immutable');
END;

CREATE TRIGGER trg_grading_adjustments_immutable_delete
BEFORE DELETE ON grading_adjustments
BEGIN
    SELECT RAISE(ABORT, 'grading adjustments are immutable');
END;

INSERT OR IGNORE INTO app_settings
    (id, key, value_json, category, description, version, created_at, updated_at)
VALUES
    ('phase5-review-include-exams', 'review.include_exams', 'false', 'review',
     '考试成绩是否更新复习调度', 1, 0, 0),
    ('phase5-exam-auto-submit', 'exam.auto_submit_on_timeout', 'true', 'exam',
     '考试超时是否自动交卷', 1, 0, 0),
    ('phase5-stats-timezone', 'stats.timezone', '"Asia/Shanghai"', 'stats',
     '统计日期使用的时区', 1, 0, 0),
    ('phase5-stats-subjective-ratio', 'stats.subjective_correct_ratio', '0.6', 'stats',
     '主观题判定为正确的得分率阈值', 1, 0, 0);

-- AQB Next initial schema.
-- IDs are UUID text; timestamps are UTC epoch milliseconds.

CREATE TABLE app_settings (
    id TEXT PRIMARY KEY NOT NULL,
    key TEXT NOT NULL UNIQUE,
    value_json TEXT NOT NULL CHECK (json_valid(value_json)),
    category TEXT NOT NULL,
    description TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE jobs (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN (
        'document_parse', 'ocr', 'document_analysis', 'knowledge_extraction',
        'question_generation', 'question_import', 'question_export',
        'text_grading', 'image_recognition', 'image_grading',
        'backup', 'stats_rebuild'
    )),
    status TEXT NOT NULL CHECK (status IN (
        'pending', 'running', 'succeeded', 'partial', 'failed', 'cancelled'
    )),
    priority INTEGER NOT NULL DEFAULT 0,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    result_json TEXT CHECK (result_json IS NULL OR json_valid(result_json)),
    progress INTEGER NOT NULL DEFAULT 0 CHECK (progress BETWEEN 0 AND 100),
    attempt INTEGER NOT NULL DEFAULT 1 CHECK (attempt >= 1),
    max_attempts INTEGER NOT NULL DEFAULT 3 CHECK (max_attempts >= 1),
    retry_of_job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK (cancel_requested IN (0, 1)),
    timeout_seconds INTEGER CHECK (timeout_seconds IS NULL OR timeout_seconds > 0),
    related_entity_type TEXT,
    related_entity_id TEXT,
    worker_id TEXT,
    lease_expires_at INTEGER,
    heartbeat_at INTEGER,
    error_code TEXT,
    error_message TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER
);

CREATE INDEX idx_jobs_claim ON jobs(status, priority DESC, created_at);
CREATE INDEX idx_jobs_lease ON jobs(status, lease_expires_at);
CREATE INDEX idx_jobs_related ON jobs(related_entity_type, related_entity_id);

CREATE TABLE job_logs (
    id TEXT PRIMARY KEY NOT NULL,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    level TEXT NOT NULL CHECK (level IN ('debug', 'info', 'warning', 'error')),
    message TEXT NOT NULL,
    details_json TEXT CHECK (details_json IS NULL OR json_valid(details_json)),
    created_at INTEGER NOT NULL
);

CREATE INDEX idx_job_logs_job_time ON job_logs(job_id, created_at);

CREATE TABLE backup_records (
    id TEXT PRIMARY KEY NOT NULL,
    filename TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    format_version INTEGER NOT NULL DEFAULT 1 CHECK (format_version >= 1),
    size_bytes INTEGER CHECK (size_bytes IS NULL OR size_bytes >= 0),
    sha256 TEXT,
    status TEXT NOT NULL CHECK (status IN (
        'pending', 'running', 'succeeded', 'failed', 'deleted'
    )),
    backup_type TEXT NOT NULL CHECK (backup_type IN ('manual', 'auto', 'pre_restore')),
    includes_uploads INTEGER NOT NULL DEFAULT 1 CHECK (includes_uploads IN (0, 1)),
    job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    note TEXT,
    error_message TEXT,
    created_at INTEGER NOT NULL,
    completed_at INTEGER,
    deleted_at INTEGER,
    last_restored_at INTEGER,
    restore_count INTEGER NOT NULL DEFAULT 0 CHECK (restore_count >= 0)
);

CREATE INDEX idx_backup_records_status ON backup_records(status);
CREATE INDEX idx_backup_records_created_at ON backup_records(created_at);
CREATE INDEX idx_backup_records_deleted_at ON backup_records(deleted_at);
CREATE INDEX idx_backup_records_job_id ON backup_records(job_id);

CREATE TABLE question_banks (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE UNIQUE INDEX uq_question_banks_name
    ON question_banks(name) WHERE deleted_at IS NULL;
CREATE INDEX idx_question_banks_status ON question_banks(status);
CREATE INDEX idx_question_banks_deleted_at ON question_banks(deleted_at);

CREATE TABLE categories (
    id TEXT PRIMARY KEY NOT NULL,
    bank_id TEXT NOT NULL REFERENCES question_banks(id) ON DELETE CASCADE,
    parent_id TEXT REFERENCES categories(id) ON DELETE RESTRICT,
    name TEXT NOT NULL,
    description TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE UNIQUE INDEX uq_categories_root_name
    ON categories(bank_id, name)
    WHERE parent_id IS NULL AND deleted_at IS NULL;
CREATE UNIQUE INDEX uq_categories_sibling_name
    ON categories(bank_id, parent_id, name)
    WHERE parent_id IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX idx_categories_bank_id ON categories(bank_id);
CREATE INDEX idx_categories_parent_id ON categories(parent_id);
CREATE INDEX idx_categories_deleted_at ON categories(deleted_at);

CREATE TABLE documents (
    id TEXT PRIMARY KEY NOT NULL,
    bank_id TEXT REFERENCES question_banks(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    original_filename TEXT NOT NULL,
    stored_filename TEXT NOT NULL UNIQUE,
    relative_path TEXT NOT NULL,
    file_ext TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    sha256 TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'uploaded' CHECK (status IN (
        'uploaded', 'queued', 'parsing', 'parsed', 'partially_parsed',
        'failed', 'cancelled'
    )),
    page_count INTEGER NOT NULL DEFAULT 0 CHECK (page_count >= 0),
    parsed_page_count INTEGER NOT NULL DEFAULT 0 CHECK (parsed_page_count >= 0),
    ocr_page_count INTEGER NOT NULL DEFAULT 0 CHECK (ocr_page_count >= 0),
    parse_config_json TEXT CHECK (parse_config_json IS NULL OR json_valid(parse_config_json)),
    error_message TEXT,
    latest_job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    parse_started_at INTEGER,
    parse_finished_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE INDEX idx_documents_bank_id ON documents(bank_id);
CREATE INDEX idx_documents_status ON documents(status);
CREATE INDEX idx_documents_sha256 ON documents(sha256);
CREATE INDEX idx_documents_latest_job_id ON documents(latest_job_id);
CREATE INDEX idx_documents_deleted_at ON documents(deleted_at);
CREATE INDEX idx_documents_created_at ON documents(created_at);

CREATE TABLE document_pages (
    id TEXT PRIMARY KEY NOT NULL,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    page_no INTEGER NOT NULL CHECK (page_no >= 1),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN (
        'pending', 'succeeded', 'failed', 'skipped'
    )),
    extraction_method TEXT CHECK (
        extraction_method IN ('text', 'ocr') OR extraction_method IS NULL
    ),
    content_text TEXT,
    ocr_confidence REAL CHECK (
        ocr_confidence BETWEEN 0 AND 1 OR ocr_confidence IS NULL
    ),
    image_relative_path TEXT,
    width INTEGER,
    height INTEGER,
    char_count INTEGER NOT NULL DEFAULT 0 CHECK (char_count >= 0),
    error_message TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (document_id, page_no)
);

CREATE INDEX idx_document_pages_document_id ON document_pages(document_id);
CREATE INDEX idx_document_pages_status ON document_pages(status);

CREATE TABLE document_chunks (
    id TEXT PRIMARY KEY NOT NULL,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    chunk_index INTEGER NOT NULL CHECK (chunk_index >= 0),
    page_numbers_json TEXT NOT NULL CHECK (json_valid(page_numbers_json)),
    content_text TEXT NOT NULL,
    char_start INTEGER NOT NULL CHECK (char_start >= 0),
    char_end INTEGER NOT NULL CHECK (char_end >= char_start),
    content_hash TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE (document_id, chunk_index)
);

CREATE INDEX idx_document_chunks_document_id ON document_chunks(document_id);

CREATE TABLE ai_providers (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    base_url TEXT NOT NULL,
    api_key_ciphertext TEXT,
    api_key_hint TEXT,
    key_version INTEGER NOT NULL DEFAULT 1 CHECK (key_version >= 1),
    timeout_seconds REAL NOT NULL CHECK (timeout_seconds > 0),
    max_retries INTEGER NOT NULL CHECK (max_retries >= 0),
    custom_headers_json TEXT CHECK (
        custom_headers_json IS NULL OR json_valid(custom_headers_json)
    ),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    last_test_at INTEGER,
    last_test_status TEXT CHECK (
        last_test_status IN ('ok', 'failed') OR last_test_status IS NULL
    ),
    last_test_message TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE UNIQUE INDEX uq_ai_providers_name
    ON ai_providers(name) WHERE deleted_at IS NULL;
CREATE INDEX idx_ai_providers_enabled ON ai_providers(enabled);

CREATE TABLE ai_models (
    id TEXT PRIMARY KEY NOT NULL,
    provider_id TEXT NOT NULL REFERENCES ai_providers(id) ON DELETE CASCADE,
    model_name TEXT NOT NULL,
    display_name TEXT,
    context_window INTEGER CHECK (context_window IS NULL OR context_window > 0),
    max_output_tokens INTEGER CHECK (
        max_output_tokens IS NULL OR max_output_tokens > 0
    ),
    default_temperature REAL CHECK (
        default_temperature IS NULL OR (default_temperature BETWEEN 0 AND 2)
    ),
    capabilities_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(capabilities_json)),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    last_probe_at INTEGER,
    last_probe_status TEXT CHECK (
        last_probe_status IN ('ok', 'partial', 'failed') OR last_probe_status IS NULL
    ),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE UNIQUE INDEX uq_ai_models_provider_model
    ON ai_models(provider_id, model_name) WHERE deleted_at IS NULL;
CREATE INDEX idx_ai_models_provider_id ON ai_models(provider_id);
CREATE INDEX idx_ai_models_enabled ON ai_models(enabled);

CREATE TABLE ai_generation_jobs (
    id TEXT PRIMARY KEY NOT NULL,
    job_id TEXT UNIQUE REFERENCES jobs(id) ON DELETE SET NULL,
    task_type TEXT NOT NULL CHECK (
        task_type IN ('knowledge_extraction', 'question_generation')
    ),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN (
        'pending', 'running', 'succeeded', 'partial', 'failed', 'cancelled'
    )),
    provider_id TEXT REFERENCES ai_providers(id) ON DELETE SET NULL,
    model_id TEXT REFERENCES ai_models(id) ON DELETE SET NULL,
    provider_name TEXT,
    model_name TEXT,
    bank_id TEXT REFERENCES question_banks(id) ON DELETE SET NULL,
    document_id TEXT REFERENCES documents(id) ON DELETE SET NULL,
    params_json TEXT NOT NULL CHECK (json_valid(params_json)),
    result_json TEXT CHECK (result_json IS NULL OR json_valid(result_json)),
    result_count INTEGER NOT NULL DEFAULT 0 CHECK (result_count >= 0),
    error_code TEXT,
    error_message TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER
);

CREATE INDEX idx_ai_generation_jobs_status ON ai_generation_jobs(status);
CREATE INDEX idx_ai_generation_jobs_bank_id ON ai_generation_jobs(bank_id);
CREATE INDEX idx_ai_generation_jobs_document_id ON ai_generation_jobs(document_id);

CREATE TABLE ai_usage_logs (
    id TEXT PRIMARY KEY NOT NULL,
    generation_job_id TEXT REFERENCES ai_generation_jobs(id) ON DELETE SET NULL,
    provider_id TEXT REFERENCES ai_providers(id) ON DELETE SET NULL,
    model_id TEXT REFERENCES ai_models(id) ON DELETE SET NULL,
    provider_name TEXT NOT NULL,
    model_name TEXT NOT NULL,
    request_type TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('success', 'error', 'timeout', 'cancelled')),
    request_at INTEGER NOT NULL,
    response_at INTEGER,
    latency_ms INTEGER CHECK (latency_ms IS NULL OR latency_ms >= 0),
    http_status INTEGER,
    prompt_tokens INTEGER,
    completion_tokens INTEGER,
    total_tokens INTEGER,
    error_code TEXT,
    error_message TEXT,
    upstream_request_id TEXT,
    related_entity_type TEXT,
    related_entity_id TEXT,
    metadata_json TEXT CHECK (metadata_json IS NULL OR json_valid(metadata_json)),
    created_at INTEGER NOT NULL
);

CREATE INDEX idx_ai_usage_logs_generation_job_id ON ai_usage_logs(generation_job_id);
CREATE INDEX idx_ai_usage_logs_request_type ON ai_usage_logs(request_type);
CREATE INDEX idx_ai_usage_logs_created_at ON ai_usage_logs(created_at);

CREATE TABLE knowledge_points (
    id TEXT PRIMARY KEY NOT NULL,
    bank_id TEXT NOT NULL REFERENCES question_banks(id) ON DELETE RESTRICT,
    parent_id TEXT REFERENCES knowledge_points(id) ON DELETE RESTRICT,
    name TEXT NOT NULL,
    description TEXT,
    origin TEXT NOT NULL DEFAULT 'manual' CHECK (origin IN ('manual', 'ai', 'import')),
    source_ai_job_id TEXT REFERENCES ai_generation_jobs(id) ON DELETE SET NULL,
    source_document_id TEXT REFERENCES documents(id) ON DELETE SET NULL,
    source_page_numbers_json TEXT CHECK (
        source_page_numbers_json IS NULL OR json_valid(source_page_numbers_json)
    ),
    source_snapshot_json TEXT CHECK (
        source_snapshot_json IS NULL OR json_valid(source_snapshot_json)
    ),
    source_excerpt TEXT,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'merged', 'archived')),
    merged_into_id TEXT REFERENCES knowledge_points(id) ON DELETE SET NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE UNIQUE INDEX uq_knowledge_points_root_name
    ON knowledge_points(bank_id, name)
    WHERE parent_id IS NULL AND deleted_at IS NULL AND status = 'active';
CREATE UNIQUE INDEX uq_knowledge_points_sibling_name
    ON knowledge_points(bank_id, parent_id, name)
    WHERE parent_id IS NOT NULL AND deleted_at IS NULL AND status = 'active';
CREATE INDEX idx_knowledge_points_bank_id ON knowledge_points(bank_id);
CREATE INDEX idx_knowledge_points_parent_id ON knowledge_points(parent_id);
CREATE INDEX idx_knowledge_points_status ON knowledge_points(status);
CREATE INDEX idx_knowledge_points_deleted_at ON knowledge_points(deleted_at);

CREATE TABLE questions (
    id TEXT PRIMARY KEY NOT NULL,
    bank_id TEXT NOT NULL REFERENCES question_banks(id) ON DELETE RESTRICT,
    category_id TEXT REFERENCES categories(id) ON DELETE SET NULL,
    type TEXT NOT NULL CHECK (type IN (
        'single_choice', 'multiple_choice', 'true_false', 'fill_blank',
        'short_answer', 'calculation', 'comprehensive'
    )),
    stem TEXT NOT NULL,
    options_json TEXT CHECK (options_json IS NULL OR json_valid(options_json)),
    answer_json TEXT CHECK (answer_json IS NULL OR json_valid(answer_json)),
    reference_answer TEXT,
    explanation TEXT,
    difficulty TEXT NOT NULL DEFAULT 'medium' CHECK (difficulty IN ('easy', 'medium', 'hard')),
    default_score REAL NOT NULL DEFAULT 1.0 CHECK (default_score > 0),
    scoring_rubric_json TEXT CHECK (
        scoring_rubric_json IS NULL OR json_valid(scoring_rubric_json)
    ),
    review_status TEXT NOT NULL DEFAULT 'approved' CHECK (
        review_status IN ('pending_review', 'approved', 'rejected')
    ),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    created_via TEXT NOT NULL DEFAULT 'manual' CHECK (
        created_via IN ('manual', 'import', 'ai')
    ),
    ai_generated INTEGER NOT NULL DEFAULT 0 CHECK (ai_generated IN (0, 1)),
    ai_generation_job_id TEXT REFERENCES ai_generation_jobs(id) ON DELETE SET NULL,
    source_document_id TEXT REFERENCES documents(id) ON DELETE SET NULL,
    source_page_numbers_json TEXT CHECK (
        source_page_numbers_json IS NULL OR json_valid(source_page_numbers_json)
    ),
    source_snapshot_json TEXT CHECK (
        source_snapshot_json IS NULL OR json_valid(source_snapshot_json)
    ),
    source_excerpt TEXT,
    current_version_no INTEGER NOT NULL DEFAULT 1 CHECK (current_version_no > 0),
    reviewed_at INTEGER,
    rejected_reason TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE INDEX idx_questions_bank_id ON questions(bank_id);
CREATE INDEX idx_questions_category_id ON questions(category_id);
CREATE INDEX idx_questions_type ON questions(type);
CREATE INDEX idx_questions_difficulty ON questions(difficulty);
CREATE INDEX idx_questions_review_status ON questions(review_status);
CREATE INDEX idx_questions_status ON questions(status);
CREATE INDEX idx_questions_created_via ON questions(created_via);
CREATE INDEX idx_questions_ai_generation_job_id ON questions(ai_generation_job_id);
CREATE INDEX idx_questions_source_document_id ON questions(source_document_id);
CREATE INDEX idx_questions_deleted_at ON questions(deleted_at);
CREATE INDEX idx_questions_created_at ON questions(created_at);
CREATE INDEX idx_questions_usable
    ON questions(bank_id, review_status, status, deleted_at);

CREATE TABLE question_versions (
    id TEXT PRIMARY KEY NOT NULL,
    question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE RESTRICT,
    version_no INTEGER NOT NULL CHECK (version_no > 0),
    snapshot_json TEXT NOT NULL CHECK (json_valid(snapshot_json)),
    change_type TEXT NOT NULL CHECK (
        change_type IN ('create', 'edit', 'import', 'ai_generate', 'restore')
    ),
    change_note TEXT,
    created_at INTEGER NOT NULL,
    UNIQUE (question_id, version_no)
);

CREATE INDEX idx_question_versions_question_id ON question_versions(question_id);

CREATE TABLE question_knowledge_points (
    id TEXT PRIMARY KEY NOT NULL,
    question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    knowledge_point_id TEXT NOT NULL REFERENCES knowledge_points(id) ON DELETE CASCADE,
    is_primary INTEGER NOT NULL DEFAULT 0 CHECK (is_primary IN (0, 1)),
    created_at INTEGER NOT NULL,
    UNIQUE (question_id, knowledge_point_id)
);

CREATE UNIQUE INDEX uq_question_knowledge_points_primary
    ON question_knowledge_points(question_id) WHERE is_primary = 1;
CREATE INDEX idx_question_knowledge_points_kp ON question_knowledge_points(knowledge_point_id);

CREATE TABLE question_tags (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT COLLATE NOCASE NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE UNIQUE INDEX uq_question_tags_name_nocase ON question_tags(name);

CREATE TABLE question_tag_relations (
    id TEXT PRIMARY KEY NOT NULL,
    question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    tag_id TEXT NOT NULL REFERENCES question_tags(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    UNIQUE (question_id, tag_id)
);

CREATE INDEX idx_question_tag_relations_tag_id ON question_tag_relations(tag_id);

CREATE TABLE ai_generation_items (
    id TEXT PRIMARY KEY NOT NULL,
    generation_id TEXT NOT NULL REFERENCES ai_generation_jobs(id) ON DELETE CASCADE,
    item_index INTEGER NOT NULL CHECK (item_index >= 0),
    question_id TEXT REFERENCES questions(id) ON DELETE SET NULL,
    question_snapshot_json TEXT NOT NULL CHECK (json_valid(question_snapshot_json)),
    review_status TEXT NOT NULL DEFAULT 'pending_review' CHECK (
        review_status IN ('pending_review', 'approved', 'rejected')
    ),
    validation_warnings_json TEXT CHECK (
        validation_warnings_json IS NULL OR json_valid(validation_warnings_json)
    ),
    created_at INTEGER NOT NULL,
    reviewed_at INTEGER,
    rejected_reason TEXT,
    UNIQUE (generation_id, item_index)
);

CREATE UNIQUE INDEX uq_ai_generation_items_question
    ON ai_generation_items(question_id) WHERE question_id IS NOT NULL;
CREATE INDEX idx_ai_generation_items_generation_id ON ai_generation_items(generation_id);

CREATE TABLE exams (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    description TEXT,
    bank_ids_json TEXT CHECK (bank_ids_json IS NULL OR json_valid(bank_ids_json)),
    status TEXT NOT NULL DEFAULT 'published' CHECK (status IN ('draft', 'published', 'archived')),
    assembly_mode TEXT NOT NULL CHECK (assembly_mode IN ('manual', 'random')),
    assembly_config_json TEXT CHECK (
        assembly_config_json IS NULL OR json_valid(assembly_config_json)
    ),
    total_score REAL NOT NULL CHECK (total_score > 0),
    duration_minutes INTEGER NOT NULL CHECK (duration_minutes > 0),
    question_count INTEGER NOT NULL CHECK (question_count > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE INDEX idx_exams_status ON exams(status);
CREATE INDEX idx_exams_created_at ON exams(created_at);
CREATE INDEX idx_exams_deleted_at ON exams(deleted_at);

CREATE TABLE exam_questions (
    id TEXT PRIMARY KEY NOT NULL,
    exam_id TEXT NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
    question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE RESTRICT,
    question_version_id TEXT NOT NULL REFERENCES question_versions(id) ON DELETE RESTRICT,
    order_no INTEGER NOT NULL CHECK (order_no >= 1),
    score REAL NOT NULL CHECK (score > 0),
    created_at INTEGER NOT NULL,
    UNIQUE (exam_id, question_id),
    UNIQUE (exam_id, order_no)
);

CREATE INDEX idx_exam_questions_question_id ON exam_questions(question_id);

CREATE TABLE practice_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    session_type TEXT NOT NULL CHECK (session_type IN ('practice', 'review', 'exam')),
    mode TEXT NOT NULL CHECK (mode IN (
        'sequential', 'random', 'knowledge', 'difficulty', 'type', 'wrong',
        'favorite', 'custom', 'due', 'manual', 'paper'
    )),
    title TEXT,
    bank_id TEXT REFERENCES question_banks(id) ON DELETE SET NULL,
    exam_id TEXT REFERENCES exams(id) ON DELETE SET NULL,
    status TEXT NOT NULL DEFAULT 'in_progress' CHECK (
        status IN ('in_progress', 'paused', 'finished', 'cancelled')
    ),
    config_json TEXT CHECK (config_json IS NULL OR json_valid(config_json)),
    question_refs_json TEXT NOT NULL CHECK (json_valid(question_refs_json)),
    question_count INTEGER NOT NULL CHECK (question_count >= 0),
    current_index INTEGER NOT NULL DEFAULT 0 CHECK (current_index >= 0),
    started_at INTEGER NOT NULL,
    last_activity_at INTEGER NOT NULL,
    paused_at INTEGER,
    finished_at INTEGER,
    active_duration_ms INTEGER NOT NULL DEFAULT 0 CHECK (active_duration_ms >= 0),
    active_since INTEGER,
    summary_json TEXT CHECK (summary_json IS NULL OR json_valid(summary_json)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX idx_practice_sessions_session_type ON practice_sessions(session_type);
CREATE INDEX idx_practice_sessions_bank_id ON practice_sessions(bank_id);
CREATE INDEX idx_practice_sessions_exam_id ON practice_sessions(exam_id);
CREATE INDEX idx_practice_sessions_status ON practice_sessions(status);
CREATE INDEX idx_practice_sessions_started_at ON practice_sessions(started_at);

CREATE TABLE practice_answers (
    id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL REFERENCES practice_sessions(id) ON DELETE CASCADE,
    question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE RESTRICT,
    question_version_id TEXT NOT NULL REFERENCES question_versions(id) ON DELETE RESTRICT,
    question_index INTEGER NOT NULL CHECK (question_index >= 0),
    attempt_no INTEGER NOT NULL CHECK (attempt_no >= 1),
    submission_status TEXT NOT NULL DEFAULT 'draft' CHECK (
        submission_status IN ('draft', 'submitted', 'cancelled')
    ),
    grading_status TEXT NOT NULL DEFAULT 'ungraded' CHECK (grading_status IN (
        'ungraded', 'queued', 'grading', 'pending_confirmation',
        'confirmed', 'rejected', 'failed'
    )),
    answer_mode TEXT NOT NULL DEFAULT 'text' CHECK (answer_mode IN ('text', 'image', 'mixed')),
    answer_text TEXT,
    answer_json TEXT CHECK (answer_json IS NULL OR json_valid(answer_json)),
    recognition_status TEXT NOT NULL DEFAULT 'none' CHECK (
        recognition_status IN ('none', 'pending', 'recognized', 'confirmed', 'failed')
    ),
    recognized_text TEXT,
    recognition_job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    recognition_confirmed_at INTEGER,
    is_latest INTEGER NOT NULL DEFAULT 1 CHECK (is_latest IN (0, 1)),
    time_spent_ms INTEGER CHECK (time_spent_ms IS NULL OR time_spent_ms >= 0),
    submitted_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (session_id, question_id, attempt_no)
);

CREATE UNIQUE INDEX uq_practice_answers_latest
    ON practice_answers(session_id, question_id) WHERE is_latest = 1;
CREATE INDEX idx_practice_answers_session_id ON practice_answers(session_id);
CREATE INDEX idx_practice_answers_question_id ON practice_answers(question_id);
CREATE INDEX idx_practice_answers_status ON practice_answers(submission_status, grading_status);

CREATE TABLE answer_attachments (
    id TEXT PRIMARY KEY NOT NULL,
    answer_id TEXT NOT NULL REFERENCES practice_answers(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    original_filename TEXT NOT NULL,
    original_relative_path TEXT NOT NULL,
    processed_relative_path TEXT,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    sha256 TEXT NOT NULL,
    width INTEGER,
    height INTEGER,
    rotation_degrees INTEGER NOT NULL DEFAULT 0 CHECK (
        rotation_degrees IN (0, 90, 180, 270)
    ),
    crop_json TEXT CHECK (crop_json IS NULL OR json_valid(crop_json)),
    compress_json TEXT CHECK (compress_json IS NULL OR json_valid(compress_json)),
    recognition_status TEXT NOT NULL DEFAULT 'none' CHECK (
        recognition_status IN ('none', 'pending', 'recognized', 'failed')
    ),
    ocr_text TEXT,
    ocr_confidence REAL CHECK (
        ocr_confidence BETWEEN 0 AND 1 OR ocr_confidence IS NULL
    ),
    recognition_source TEXT CHECK (
        recognition_source IN ('ocr', 'vision_ai') OR recognition_source IS NULL
    ),
    recognition_job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE INDEX idx_answer_attachments_answer_id ON answer_attachments(answer_id);
CREATE INDEX idx_answer_attachments_sort ON answer_attachments(answer_id, sort_order);
CREATE INDEX idx_answer_attachments_deleted_at ON answer_attachments(deleted_at);

CREATE TABLE grading_records (
    id TEXT PRIMARY KEY NOT NULL,
    answer_id TEXT NOT NULL REFERENCES practice_answers(id) ON DELETE CASCADE,
    question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE RESTRICT,
    attempt_no INTEGER NOT NULL CHECK (attempt_no >= 1),
    is_current INTEGER NOT NULL DEFAULT 1 CHECK (is_current IN (0, 1)),
    method TEXT NOT NULL CHECK (method IN ('rule', 'ai')),
    status TEXT NOT NULL CHECK (status IN (
        'pending_confirmation', 'confirmed', 'rejected', 'superseded', 'failed'
    )),
    raw_score REAL,
    max_score REAL NOT NULL CHECK (max_score >= 0),
    final_score REAL,
    scoring_points_json TEXT CHECK (
        scoring_points_json IS NULL OR json_valid(scoring_points_json)
    ),
    reason TEXT,
    loss_reason TEXT,
    reference_answer TEXT,
    suggestions TEXT,
    confidence REAL CHECK (confidence BETWEEN 0 AND 1 OR confidence IS NULL),
    provider_id TEXT REFERENCES ai_providers(id) ON DELETE SET NULL,
    model_id TEXT REFERENCES ai_models(id) ON DELETE SET NULL,
    provider_name TEXT,
    model_name TEXT,
    job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    decision_version INTEGER NOT NULL DEFAULT 0 CHECK (decision_version >= 0),
    confirmed_at INTEGER,
    rejected_at INTEGER,
    reject_reason TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (answer_id, attempt_no)
);

CREATE UNIQUE INDEX uq_grading_records_current
    ON grading_records(answer_id) WHERE is_current = 1;
CREATE INDEX idx_grading_records_answer_id ON grading_records(answer_id);
CREATE INDEX idx_grading_records_question_id ON grading_records(question_id);
CREATE INDEX idx_grading_records_status ON grading_records(status);
CREATE INDEX idx_grading_records_job_id ON grading_records(job_id);

CREATE TABLE grading_adjustments (
    id TEXT PRIMARY KEY NOT NULL,
    grading_id TEXT NOT NULL REFERENCES grading_records(id) ON DELETE CASCADE,
    answer_id TEXT NOT NULL REFERENCES practice_answers(id) ON DELETE CASCADE,
    sequence INTEGER NOT NULL CHECK (sequence >= 1),
    before_score REAL NOT NULL,
    after_score REAL NOT NULL,
    reason TEXT NOT NULL,
    adjusted_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE (grading_id, sequence)
);

CREATE INDEX idx_grading_adjustments_grading_id ON grading_adjustments(grading_id);
CREATE INDEX idx_grading_adjustments_answer_id ON grading_adjustments(answer_id);

CREATE TABLE mistakes (
    id TEXT PRIMARY KEY NOT NULL,
    question_id TEXT NOT NULL UNIQUE REFERENCES questions(id) ON DELETE CASCADE,
    question_version_id TEXT REFERENCES question_versions(id) ON DELETE SET NULL,
    wrong_count INTEGER NOT NULL DEFAULT 1 CHECK (wrong_count >= 1),
    first_wrong_at INTEGER NOT NULL,
    last_wrong_at INTEGER NOT NULL,
    last_answer_id TEXT REFERENCES practice_answers(id) ON DELETE SET NULL,
    last_grading_id TEXT REFERENCES grading_records(id) ON DELETE SET NULL,
    last_session_id TEXT REFERENCES practice_sessions(id) ON DELETE SET NULL,
    wrong_reason TEXT,
    user_note TEXT,
    mastered INTEGER NOT NULL DEFAULT 0 CHECK (mastered IN (0, 1)),
    mastered_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX idx_mistakes_mastered ON mistakes(mastered);
CREATE INDEX idx_mistakes_last_wrong_at ON mistakes(last_wrong_at);

CREATE TABLE favorites (
    id TEXT PRIMARY KEY NOT NULL,
    question_id TEXT NOT NULL UNIQUE REFERENCES questions(id) ON DELETE CASCADE,
    note TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX idx_favorites_created_at ON favorites(created_at);

CREATE TABLE review_schedules (
    id TEXT PRIMARY KEY NOT NULL,
    question_id TEXT NOT NULL UNIQUE REFERENCES questions(id) ON DELETE CASCADE,
    question_version_id TEXT REFERENCES question_versions(id) ON DELETE SET NULL,
    due_at INTEGER NOT NULL,
    interval_days REAL NOT NULL DEFAULT 1.0 CHECK (interval_days >= 0),
    ease_factor REAL NOT NULL DEFAULT 2.5 CHECK (ease_factor >= 1.3),
    repetitions INTEGER NOT NULL DEFAULT 0 CHECK (repetitions >= 0),
    lapses INTEGER NOT NULL DEFAULT 0 CHECK (lapses >= 0),
    mastery_level INTEGER NOT NULL DEFAULT 0 CHECK (mastery_level BETWEEN 0 AND 5),
    last_reviewed_at INTEGER,
    last_quality INTEGER CHECK (last_quality BETWEEN 0 AND 5 OR last_quality IS NULL),
    last_answer_id TEXT REFERENCES practice_answers(id) ON DELETE SET NULL,
    last_grading_id TEXT REFERENCES grading_records(id) ON DELETE SET NULL,
    strategy TEXT NOT NULL DEFAULT 'sm2',
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'paused', 'mastered')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX idx_review_schedules_due_at ON review_schedules(due_at);
CREATE INDEX idx_review_schedules_status ON review_schedules(status);
CREATE INDEX idx_review_schedules_mastery_level ON review_schedules(mastery_level);

CREATE TABLE review_events (
    id TEXT PRIMARY KEY NOT NULL,
    schedule_id TEXT NOT NULL REFERENCES review_schedules(id) ON DELETE CASCADE,
    question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE RESTRICT,
    question_version_id TEXT REFERENCES question_versions(id) ON DELETE SET NULL,
    answer_id TEXT REFERENCES practice_answers(id) ON DELETE SET NULL,
    grading_id TEXT REFERENCES grading_records(id) ON DELETE SET NULL,
    event_kind TEXT NOT NULL CHECK (event_kind IN ('initial', 'confirm', 'adjust', 'manual')),
    event_key TEXT NOT NULL UNIQUE,
    quality INTEGER CHECK (quality BETWEEN 0 AND 5 OR quality IS NULL),
    interval_before REAL,
    ease_before REAL,
    repetitions_before INTEGER,
    lapses_before INTEGER,
    mastery_before INTEGER,
    status_before TEXT,
    interval_after REAL NOT NULL CHECK (interval_after >= 0),
    ease_after REAL NOT NULL CHECK (ease_after >= 1.3),
    repetitions_after INTEGER NOT NULL CHECK (repetitions_after >= 0),
    lapses_after INTEGER NOT NULL CHECK (lapses_after >= 0),
    mastery_after INTEGER NOT NULL CHECK (mastery_after BETWEEN 0 AND 5),
    status_after TEXT NOT NULL CHECK (status_after IN ('active', 'paused', 'mastered')),
    due_after INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX idx_review_events_schedule_id ON review_events(schedule_id);
CREATE INDEX idx_review_events_question_id ON review_events(question_id);
CREATE INDEX idx_review_events_grading_id ON review_events(grading_id);

CREATE TABLE learning_daily_stats (
    id TEXT PRIMARY KEY NOT NULL,
    stat_date TEXT NOT NULL UNIQUE,
    practice_session_count INTEGER NOT NULL DEFAULT 0 CHECK (practice_session_count >= 0),
    review_session_count INTEGER NOT NULL DEFAULT 0 CHECK (review_session_count >= 0),
    exam_count INTEGER NOT NULL DEFAULT 0 CHECK (exam_count >= 0),
    answer_count INTEGER NOT NULL DEFAULT 0 CHECK (answer_count >= 0),
    correct_count INTEGER NOT NULL DEFAULT 0 CHECK (correct_count >= 0),
    wrong_count INTEGER NOT NULL DEFAULT 0 CHECK (wrong_count >= 0),
    review_count INTEGER NOT NULL DEFAULT 0 CHECK (review_count >= 0),
    study_duration_ms INTEGER NOT NULL DEFAULT 0 CHECK (study_duration_ms >= 0),
    confirmed_score_sum REAL NOT NULL DEFAULT 0.0,
    max_score_sum REAL NOT NULL DEFAULT 0.0,
    type_breakdown_json TEXT CHECK (
        type_breakdown_json IS NULL OR json_valid(type_breakdown_json)
    ),
    knowledge_point_breakdown_json TEXT CHECK (
        knowledge_point_breakdown_json IS NULL OR json_valid(knowledge_point_breakdown_json)
    ),
    computed_at INTEGER NOT NULL
);

CREATE TABLE exam_attempts (
    id TEXT PRIMARY KEY NOT NULL,
    exam_id TEXT NOT NULL REFERENCES exams(id) ON DELETE RESTRICT,
    session_id TEXT NOT NULL UNIQUE REFERENCES practice_sessions(id) ON DELETE RESTRICT,
    status TEXT NOT NULL DEFAULT 'in_progress' CHECK (
        status IN ('in_progress', 'submitted', 'confirmed', 'cancelled')
    ),
    submit_reason TEXT CHECK (
        submit_reason IN ('manual', 'timeout') OR submit_reason IS NULL
    ),
    started_at INTEGER NOT NULL,
    deadline_at INTEGER NOT NULL,
    submitted_at INTEGER,
    duration_ms INTEGER CHECK (duration_ms IS NULL OR duration_ms >= 0),
    max_score REAL NOT NULL CHECK (max_score >= 0),
    raw_score REAL,
    confirmed_score REAL,
    confirmed_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX idx_exam_attempts_exam_id ON exam_attempts(exam_id);
CREATE INDEX idx_exam_attempts_status ON exam_attempts(status);
CREATE INDEX idx_exam_attempts_deadline_at ON exam_attempts(deadline_at);
CREATE INDEX idx_exam_attempts_confirmed_at ON exam_attempts(confirmed_at);

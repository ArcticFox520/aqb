-- Phase 3 content safety and concurrency foundation.
-- Additive migration: no table rebuilds.

ALTER TABLE question_banks
ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1);

ALTER TABLE categories
ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1);

ALTER TABLE knowledge_points
ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1);

ALTER TABLE questions
ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1);

ALTER TABLE question_tags
ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1);

ALTER TABLE question_tags
ADD COLUMN deleted_at INTEGER;

DROP INDEX uq_question_tags_name_nocase;
CREATE UNIQUE INDEX uq_question_tags_name_nocase
    ON question_tags(name) WHERE deleted_at IS NULL;
CREATE INDEX idx_question_tags_deleted_at ON question_tags(deleted_at);

ALTER TABLE question_versions
ADD COLUMN snapshot_version INTEGER NOT NULL DEFAULT 1 CHECK (snapshot_version >= 1);

CREATE TABLE question_review_events (
    id TEXT PRIMARY KEY NOT NULL,
    question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    action TEXT NOT NULL CHECK (action IN ('confirm', 'reject')),
    from_status TEXT NOT NULL CHECK (from_status = 'pending_review'),
    to_status TEXT NOT NULL CHECK (to_status IN ('pending_review', 'approved', 'rejected')),
    reason TEXT CHECK (reason IS NULL OR length(reason) <= 2000),
    created_at INTEGER NOT NULL,
    CHECK (
        (action = 'confirm' AND to_status = 'approved')
        OR (action = 'reject' AND to_status = 'rejected')
    ),
    CHECK (action <> 'reject' OR (reason IS NOT NULL AND length(trim(reason)) > 0))
);

CREATE INDEX idx_question_review_events_question_created
    ON question_review_events(question_id, created_at);

CREATE INDEX idx_categories_tree
    ON categories(bank_id, parent_id, sort_order, id);
CREATE INDEX idx_knowledge_points_tree
    ON knowledge_points(bank_id, parent_id, sort_order, id);
CREATE INDEX idx_questions_bank_deleted_created
    ON questions(bank_id, deleted_at, created_at);
CREATE INDEX idx_questions_bank_category_deleted
    ON questions(bank_id, category_id, deleted_at);

-- Version history and review history are append-only.
CREATE TRIGGER trg_question_versions_immutable_update
BEFORE UPDATE ON question_versions
BEGIN
    SELECT RAISE(ABORT, 'question versions are immutable');
END;

CREATE TRIGGER trg_question_versions_immutable_delete
BEFORE DELETE ON question_versions
BEGIN
    SELECT RAISE(ABORT, 'question versions are immutable');
END;

CREATE TRIGGER trg_question_review_events_immutable_update
BEFORE UPDATE ON question_review_events
BEGIN
    SELECT RAISE(ABORT, 'question review events are immutable');
END;

CREATE TRIGGER trg_question_review_events_immutable_delete
BEFORE DELETE ON question_review_events
BEGIN
    SELECT RAISE(ABORT, 'question review events are immutable');
END;

-- A question cannot switch banks after creation.
CREATE TRIGGER trg_questions_bank_immutable
BEFORE UPDATE OF bank_id ON questions
FOR EACH ROW
WHEN NEW.bank_id <> OLD.bank_id
BEGIN
    SELECT RAISE(ABORT, 'question bank is immutable');
END;

-- AI-created questions must enter the review queue.
CREATE TRIGGER trg_questions_ai_pending_insert
BEFORE INSERT ON questions
FOR EACH ROW
WHEN (NEW.created_via = 'ai' OR NEW.ai_generated = 1)
     AND NEW.review_status <> 'pending_review'
BEGIN
    SELECT RAISE(ABORT, 'ai questions must start pending_review');
END;

-- Category tree guards: same bank, non-deleted parent, no cycles.
CREATE TRIGGER trg_categories_parent_guard_insert
BEFORE INSERT ON categories
FOR EACH ROW
WHEN NEW.parent_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'invalid category parent')
    WHERE NEW.parent_id = NEW.id
       OR NOT EXISTS (
           SELECT 1 FROM categories
           WHERE id = NEW.parent_id
             AND bank_id = NEW.bank_id
             AND deleted_at IS NULL
       );
END;

CREATE TRIGGER trg_categories_parent_guard_update
BEFORE UPDATE OF parent_id ON categories
FOR EACH ROW
WHEN NEW.parent_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'invalid category parent')
    WHERE NEW.parent_id = NEW.id
       OR NOT EXISTS (
           SELECT 1 FROM categories
           WHERE id = NEW.parent_id
             AND bank_id = NEW.bank_id
             AND deleted_at IS NULL
       );
END;

CREATE TRIGGER trg_categories_parent_cycle
BEFORE UPDATE OF parent_id ON categories
FOR EACH ROW
WHEN NEW.parent_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'category cycle')
    WHERE EXISTS (
        WITH RECURSIVE descendants(id) AS (
            SELECT id FROM categories WHERE parent_id = NEW.id
            UNION ALL
            SELECT c.id
            FROM categories c
            JOIN descendants d ON c.parent_id = d.id
        )
        SELECT 1 FROM descendants WHERE id = NEW.parent_id
    );
END;

-- Knowledge point tree guards: same bank, active/non-deleted parent, no cycles.
CREATE TRIGGER trg_knowledge_points_parent_guard_insert
BEFORE INSERT ON knowledge_points
FOR EACH ROW
WHEN NEW.parent_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'invalid knowledge point parent')
    WHERE NEW.parent_id = NEW.id
       OR NOT EXISTS (
           SELECT 1 FROM knowledge_points
           WHERE id = NEW.parent_id
             AND bank_id = NEW.bank_id
             AND status = 'active'
             AND deleted_at IS NULL
       );
END;

CREATE TRIGGER trg_knowledge_points_parent_guard_update
BEFORE UPDATE OF parent_id ON knowledge_points
FOR EACH ROW
WHEN NEW.parent_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'invalid knowledge point parent')
    WHERE NEW.parent_id = NEW.id
       OR NOT EXISTS (
           SELECT 1 FROM knowledge_points
           WHERE id = NEW.parent_id
             AND bank_id = NEW.bank_id
             AND status = 'active'
             AND deleted_at IS NULL
       );
END;

CREATE TRIGGER trg_knowledge_points_parent_cycle
BEFORE UPDATE OF parent_id ON knowledge_points
FOR EACH ROW
WHEN NEW.parent_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'knowledge point cycle')
    WHERE EXISTS (
        WITH RECURSIVE descendants(id) AS (
            SELECT id FROM knowledge_points WHERE parent_id = NEW.id
            UNION ALL
            SELECT k.id
            FROM knowledge_points k
            JOIN descendants d ON k.parent_id = d.id
        )
        SELECT 1 FROM descendants WHERE id = NEW.parent_id
    );
END;

-- Knowledge point merge metadata must stay consistent.
CREATE TRIGGER trg_knowledge_points_merge_guard_insert
BEFORE INSERT ON knowledge_points
FOR EACH ROW
WHEN (
    NEW.status = 'merged'
    AND (
        NEW.merged_into_id IS NULL
        OR NEW.merged_into_id = NEW.id
        OR NOT EXISTS (
            SELECT 1 FROM knowledge_points
            WHERE id = NEW.merged_into_id
              AND bank_id = NEW.bank_id
              AND status = 'active'
              AND deleted_at IS NULL
        )
    )
) OR (NEW.status <> 'merged' AND NEW.merged_into_id IS NOT NULL)
BEGIN
    SELECT RAISE(ABORT, 'invalid knowledge point merge');
END;

CREATE TRIGGER trg_knowledge_points_merge_guard_update
BEFORE UPDATE OF status, merged_into_id ON knowledge_points
FOR EACH ROW
WHEN (
    NEW.status = 'merged'
    AND (
        NEW.merged_into_id IS NULL
        OR NEW.merged_into_id = NEW.id
        OR NOT EXISTS (
            SELECT 1 FROM knowledge_points
            WHERE id = NEW.merged_into_id
              AND bank_id = NEW.bank_id
              AND status = 'active'
              AND deleted_at IS NULL
        )
    )
) OR (NEW.status <> 'merged' AND NEW.merged_into_id IS NOT NULL)
BEGIN
    SELECT RAISE(ABORT, 'invalid knowledge point merge');
END;

-- Cross-bank category and knowledge point references.
CREATE TRIGGER trg_questions_category_guard_insert
BEFORE INSERT ON questions
FOR EACH ROW
WHEN NEW.category_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'invalid question category')
    WHERE NOT EXISTS (
        SELECT 1 FROM categories
        WHERE id = NEW.category_id
          AND bank_id = NEW.bank_id
          AND deleted_at IS NULL
    );
END;

CREATE TRIGGER trg_questions_category_guard_update
BEFORE UPDATE OF category_id ON questions
FOR EACH ROW
WHEN NEW.category_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'invalid question category')
    WHERE NOT EXISTS (
        SELECT 1 FROM categories
        WHERE id = NEW.category_id
          AND bank_id = NEW.bank_id
          AND deleted_at IS NULL
    );
END;

CREATE TRIGGER trg_question_knowledge_points_guard_insert
BEFORE INSERT ON question_knowledge_points
FOR EACH ROW
WHEN NOT EXISTS (
    SELECT 1
    FROM knowledge_points kp
    JOIN questions q ON q.id = NEW.question_id
    WHERE kp.id = NEW.knowledge_point_id
      AND kp.bank_id = q.bank_id
      AND kp.status = 'active'
      AND kp.deleted_at IS NULL
)
BEGIN
    SELECT RAISE(ABORT, 'knowledge point does not belong to question bank');
END;

CREATE TRIGGER trg_question_knowledge_points_guard_update
BEFORE UPDATE OF question_id, knowledge_point_id ON question_knowledge_points
FOR EACH ROW
WHEN NOT EXISTS (
    SELECT 1
    FROM knowledge_points kp
    JOIN questions q ON q.id = NEW.question_id
    WHERE kp.id = NEW.knowledge_point_id
      AND kp.bank_id = q.bank_id
      AND kp.status = 'active'
      AND kp.deleted_at IS NULL
)
BEGIN
    SELECT RAISE(ABORT, 'knowledge point does not belong to question bank');
END;

CREATE TRIGGER trg_question_tag_relations_guard_insert
BEFORE INSERT ON question_tag_relations
FOR EACH ROW
WHEN NOT EXISTS (
    SELECT 1 FROM question_tags WHERE id = NEW.tag_id AND deleted_at IS NULL
)
BEGIN
    SELECT RAISE(ABORT, 'tag is deleted');
END;

CREATE TRIGGER trg_question_tag_relations_guard_update
BEFORE UPDATE OF question_id, tag_id ON question_tag_relations
FOR EACH ROW
WHEN NOT EXISTS (
    SELECT 1 FROM question_tags WHERE id = NEW.tag_id AND deleted_at IS NULL
)
BEGIN
    SELECT RAISE(ABORT, 'tag is deleted');
END;

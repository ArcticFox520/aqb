-- Cross-field invariants that SQLite cannot add to existing tables with
-- ALTER TABLE ADD CHECK. Triggers are additive and enforce these rules at the
-- database boundary for every insert and update.

CREATE TRIGGER trg_grading_records_invariants_insert
BEFORE INSERT ON grading_records
FOR EACH ROW
WHEN
    (NEW.raw_score IS NOT NULL AND (NEW.raw_score < 0 OR NEW.raw_score > NEW.max_score))
    OR (NEW.final_score IS NOT NULL AND (NEW.final_score < 0 OR NEW.final_score > NEW.max_score))
    OR (NEW.status = 'confirmed' AND (NEW.final_score IS NULL OR NEW.confirmed_at IS NULL))
    OR (NEW.status = 'rejected' AND NEW.final_score IS NOT NULL)
    OR (NEW.is_current = 1 AND EXISTS (
        SELECT 1 FROM grading_records
        WHERE answer_id = NEW.answer_id AND attempt_no > NEW.attempt_no
    ))
BEGIN
    SELECT RAISE(ABORT, 'grading record invariants violated');
END;

CREATE TRIGGER trg_grading_records_invariants_update
BEFORE UPDATE ON grading_records
FOR EACH ROW
WHEN
    (NEW.raw_score IS NOT NULL AND (NEW.raw_score < 0 OR NEW.raw_score > NEW.max_score))
    OR (NEW.final_score IS NOT NULL AND (NEW.final_score < 0 OR NEW.final_score > NEW.max_score))
    OR (NEW.status = 'confirmed' AND (NEW.final_score IS NULL OR NEW.confirmed_at IS NULL))
    OR (NEW.status = 'rejected' AND NEW.final_score IS NOT NULL)
    OR (NEW.is_current = 1 AND EXISTS (
        SELECT 1 FROM grading_records
        WHERE answer_id = NEW.answer_id
          AND attempt_no > NEW.attempt_no
          AND id <> NEW.id
    ))
BEGIN
    SELECT RAISE(ABORT, 'grading record invariants violated');
END;

CREATE TRIGGER trg_exam_attempts_invariants_insert
BEFORE INSERT ON exam_attempts
FOR EACH ROW
WHEN
    (NEW.raw_score IS NOT NULL AND (NEW.raw_score < 0 OR NEW.raw_score > NEW.max_score))
    OR (NEW.confirmed_score IS NOT NULL
        AND (NEW.confirmed_score < 0 OR NEW.confirmed_score > NEW.max_score))
    OR (NEW.status = 'confirmed' AND (NEW.confirmed_score IS NULL OR NEW.confirmed_at IS NULL))
    OR (NEW.status <> 'confirmed' AND NEW.confirmed_at IS NOT NULL)
BEGIN
    SELECT RAISE(ABORT, 'exam attempt invariants violated');
END;

CREATE TRIGGER trg_exam_attempts_invariants_update
BEFORE UPDATE ON exam_attempts
FOR EACH ROW
WHEN
    (NEW.raw_score IS NOT NULL AND (NEW.raw_score < 0 OR NEW.raw_score > NEW.max_score))
    OR (NEW.confirmed_score IS NOT NULL
        AND (NEW.confirmed_score < 0 OR NEW.confirmed_score > NEW.max_score))
    OR (NEW.status = 'confirmed' AND (NEW.confirmed_score IS NULL OR NEW.confirmed_at IS NULL))
    OR (NEW.status <> 'confirmed' AND NEW.confirmed_at IS NOT NULL)
BEGIN
    SELECT RAISE(ABORT, 'exam attempt invariants violated');
END;

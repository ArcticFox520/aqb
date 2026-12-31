# Phase 5: Wrong Questions, Spaced Review, Mock Exams and Statistics Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver the full Phase 5 learning loop on top of confirmed grading: auto-collected wrong questions, favorites, SM-2 spaced review, mock exams with confirmation gates and timeout handling, and confirmed-only statistics, plus the Phase 5 frontend pages and fresh review.

**Architecture:** Add service modules around the existing Phase 1 tables and Phase 4 confirmed-grading results; never add tables or migrations. A central `learning_service.apply_confirmed_grading()` applies idempotent wrong/review/statistics/exam side effects from one confirmed `GradingResult`. Exam attempts reuse `practice_sessions`/`answer_records` and the existing rule/AI grading workers. Statistics are computed from current confirmed results; `learning_daily_stats` is a rebuildable global daily cache, with live filtering when `bank_id` is supplied. Frontend pages use the existing vanilla ES-module pages, CSS tokens and API client; because ECharts is absent from this checkout and there is no network, the statistics charts use a small local SVG chart module.

**Tech Stack:** Python 3.14, FastAPI, SQLAlchemy 2, SQLite/WAL, existing task worker, pytest; vanilla ES modules, existing design tokens/CSS, local Saira font, no CDN.

**Spec:** `docs/00-implementation-plan.md` (阶段五), `docs/01-database-schema.md` (§3.4 exam tables, §3.7 wrong/review/favorite/statistics tables), `docs/02-api-schema.md` (§7–§9, §1.3), `docs/03-frontend-pages-components.md` (§2.12–§2.16), `docs/04-feasibility-conflicts.md` (C-10, C-11, C-16).

## Global Constraints

- No new tables and no new Alembic migration. All work uses the existing 31 business tables plus `alembic_version`; after implementation `alembic check` must still report no new upgrade operations.
- Only `GradingResult.is_current == 1 AND status == 'confirmed'` is formal. Pending, rejected, superseded, draft and grading-failed data never enter wrong questions, review scheduling, exam formal scores, statistics or exam trends.
- Wrong questions are created/updated only from a confirmed grading with `final_score < max_score`; a later correct answer never removes the record; a wrong answer re-activates a mastered record. Do not increment twice for the same `GradingResult`.
- Review scheduling uses the strategy configured in `review.strategy`, writes `strategy` to the record, and updates only practice/review sessions by default; exams update only when `review.include_exams` is true. `review.strategy.include_exams` is not a second source of truth.
- An exam is formal only when its session is submitted and every exam question has a current confirmed grading; otherwise `exam_records.status` is `submitted` and the API reports `formal: false`.
- A timeout submission uses already-saved drafts; after `deadline_at`, new answer writes are rejected. With `exam.auto_submit_on_timeout=true` the server submits; with `false` the user may submit manually and the answer lock still applies.
- Time zone boundaries for "today", statistics dates and review counts use `stats.timezone`; never use the process local zone.
- Answer history, grading history, exam attempts and audit rows are never overwritten or deleted by Phase 5 operations.
- No fake data, placeholders, fabricated counts or fabricated chart points. Empty states explain the real reason.
- No external CDN and no new third-party frontend dependency in this phase. KaTeX remains the existing safe-source fallback; ECharts is absent from the checkout, so charts are native SVG with the same real API values (see "Decisions locked by this plan").
- Keep Phase 4 behavior and confirmed-grading guards intact. Update Phase 4 tests that asserted `linked: "deferred"` only when the corresponding Phase 5 behavior is actually implemented.
- Final tests must be green, migration check clean, real browser flow run against the isolated smoke data with a fake OpenAI-compatible provider for AI paths, and an independent fresh reviewer must review `main..HEAD`; fix only Critical/Important findings, record Minor findings, do not merge to `main` or start Phase 6.

## Review Focus

These are the five inputs/conditions most likely to break user-visible behavior; each has an owning test in the tasks below.

1. **Repeated confirmation/adjustment of the same grading**: confirming an AI result, then adjusting the already-confirmed score, must not double-count a wrong attempt or double-apply SM-2, but stats and exam formal score must reflect the new score. Owning tests: Task 1 (`test_wrong_question_is_written_only_on_confirmed_and_is_idempotent`), Task 3 (`test_review_schedule_is_idempotent_for_same_grading`), Task 7 (`test_exam_adjust_updates_confirmed_score_once`).
2. **Pending/rejected/superseded data leaking into formal state**: confirming a pending result and checking a non-current or rejected grading must leave wrong/review/stats/exam formal state untouched. Owning tests: Task 1 (`test_wrong_question_is_written_only_on_confirmed`), Task 4 (`test_statistics_exclude_pending_and_noncurrent`), Task 7 (`test_exam_stays_submitted_until_all_current_results_confirmed`).
3. **Day/time-zone boundaries**: `include_overdue=false`, review "today" counts and statistics dates must use `stats.timezone`; a timestamp just before/after local midnight must land on the correct date. Owning tests: Task 3 (`test_review_start_include_overdue_uses_stats_timezone`), Task 4 (`test_daily_cache_uses_stats_timezone`).
4. **Exam deadline and unanswered questions**: a draft saved before `deadline_at` must be submitted; a save after the deadline must be rejected; unanswered questions must receive 0 rule gradings without calling AI; with auto-submit disabled a manual submit must still work. Owning tests: Task 6 (`test_exam_submit_uses_saved_drafts_and_scores_unanswered_zero`), Task 7 (`test_exam_timeout_auto_submits_saved_drafts_and_rejects_late_saves`).
5. **Exam question score differs from the question's default score**: rule scores, AI grading `max_score`, exam totals and confirmed scores must use the exam question's frozen score. Owning tests: Task 6 (`test_exam_rule_score_uses_exam_question_score`), Task 7 (`test_ai_grading_max_score_uses_exam_question_score`).

## File Structure

**Backend services**
- `backend/app/services/wrong_service.py` — confirmed-grading wrong upsert, wrong list filters, note/mastery patch, attempt history.
- `backend/app/services/favorite_service.py` — favorite create/list/patch/delete.
- `backend/app/services/review_strategy.py` — pure strategy interface and SM-2 implementation (no database).
- `backend/app/services/review_service.py` — schedule upsert, review record list/patch/summary, review session start and history.
- `backend/app/services/statistics_service.py` — confirmed-only aggregation, `learning_daily_stats` rebuild, overview/trends/knowledge/wrong-distribution.
- `backend/app/services/exam_service.py` — exam paper assembly, attempts, submit/result/timeout sweep, exam record reconciliation.
- `backend/app/services/learning_service.py` — the single confirmed-grading side-effect orchestrator and `linked` snapshot; imports `exam_service` lazily to avoid cycles.

**Backend API**
- Create `backend/app/api/v1/wrong.py`, `favorites.py`, `review.py`, `exams.py`, `statistics.py`.
- Modify `backend/app/api/v1/__init__.py` to include them.
- Modify `backend/app/services/grading_service.py` and `answer_service.py` to call the learning hook and return real `linked`.
- Modify `backend/app/services/practice_service.py` for review-session serialization and finish/session statistics hooks.
- Modify `backend/app/services/answer_service.py` for exam draft persistence; add exam submission path.
- Modify `backend/app/workers/ai_handlers.py` for exam ref-score max score; `workers/runner.py` and `workers/handlers.py` for the stats rebuild handler and timeout sweep.
- Modify `backend/app/api/v1/system.py` (settings timezone rebuild hook) and possibly `backend/app/core/settings_defs.py` only for validation of the existing review strategy name (no new setting keys).

**Frontend**
- Create `frontend/js/pages/wrong.js`, `favorites.js`, `review.js`, `exams.js`, `exam-detail.js`, `exam-attempt.js`, `exam-result.js`, `statistics.js`, and `frontend/js/charts.js`.
- Modify `frontend/js/app.js`, `shell.js`, `dashboard.js`, `question-detail.js`, `answer-ui.js`, `grading-detail.js`, `index.html`; add `frontend/css/learning.css` (wrong/favorite/review), `exams.css`, `statistics.css`.

**Tests**
- Create `backend/tests/test_wrong_questions.py`, `test_favorites.py`, `test_review_api.py`, `test_statistics.py`, `test_exam_papers.py`, `test_exam_attempts.py`, `test_exam_confirmation.py`, `test_phase5_frontend_static.py`.
- Modify `backend/tests/test_grading_review.py` and existing frontend static tests where they assert the Phase 4 phase-5 note or deferred linkage.

## Decisions locked by this plan

- `linked` always has the four keys below; values are `null` for a system whose data is absent, not strings such as `"deferred"` when the behavior is implemented. In a confirm/adjust response the values describe the side effects applied for that event; in a detail/reject response they describe the current records for the grading's answer.
  ```json
  {
    "wrong_questions": {"id": "…", "question_id": "…", "wrong_count": 1, "mastered": false},
    "review_records": {"id": "…", "status": "active", "due_at": 1767000000000, "mastery_level": 3},
    "statistics": {"dates": ["2026-12-31"]},
    "exam_record": {"id": "…", "status": "submitted", "confirmed_score": 4.0}
  }
  ```
- The review-review session is created by `review_service.start_session`, not by `practice_service.create_session`; it sets `session_type='review'`, `mode='due'|'manual'`, and returns the normal serialized practice-session detail. The practice answer/submit/finish endpoints remain the only way to answer and finish it. `serialize_session` reveals answers/results for `session_type in {'practice','review'}`, never for an exam session.
- `review.include_exams` is the only exam-scheduling switch. `review.strategy.include_exams` is accepted by validation for backward compatibility but is ignored; the plan's review summary returns the effective top-level value.
- The review strategy factory supports `name == "sm2"`; any other name returns a clear `BusinessValidationError("不支持的复习策略")`, and validation for `review.strategy.name` accepts only `"sm2"` in Phase 5.
- Review mastery: `quality` 0–5 maps to `mastery_level`; `repetitions`/interval follow SM-2 (first interval `initial_interval_days`, second 6 days, later `interval * ease`); a quality below 3 resets repetitions/interval and increments lapses; `status` becomes `mastered` when the resulting interval is at least `mastered_interval_days`, unless the record was explicitly `paused`, which stays paused; a later quality below 3 reactivates a mastered record to `active`. `due_at = now + interval_days * 86_400_000`. Ease is `max(min_ease, ease + 0.1 - (5-q)*(0.08+(5-q)*0.02))`.
- Stage 5 adds these missing API capabilities and documents them: `GET /review/summary` for real page counts and strategy summary, `PATCH /review/records/{id}` for pause/resume/master, `GET /favorites?question_id=…` and `GET /practice/sessions?session_type=review` already exists. These additions are Phase 5 UI needs, not hidden behavior changes.
- Chapter/date filters in `GET /statistics/*` and `GET /review/history` use `from`/`to` as `YYYY-MM-DD`; `GET /review/records` accepts millisecond `due_before`/`due_after`. Defaults: trends and review history use the stats timezone's current day; statistics overview uses all time.
- ECharts is not present and cannot be downloaded in this environment. The statistics page uses `frontend/js/charts.js` native SVG bar/line renderers with real API values, no red/green meaning, no animation dependency, and a real empty state. This is a documented Phase 5 deviation; vendoring ECharts belongs to Phase 6 if the user requires it.
- The Phase 6 system settings page and backup/restore remain out of scope. The review page shows the strategy summary from `GET /review/summary`; no dead `/settings` link is rendered until Phase 6 exists. The API remains configurable through `PUT /settings`.
- The dashboard is updated to use `GET /statistics/overview` for confirmed metrics and real review/wrong counts, but the new dashboard redesign is Phase 6.
- No new model, migration or table. `stats_rebuild` is already in `VALID_TASK_TYPES`; Phase 5 registers its handler. The exam timeout sweep is a worker-maintenance call, not a new table or task type.

---

### Task 1: Wrong-question collection and the confirmed-grading linkage skeleton

**Files:**
- Create: `backend/app/services/wrong_service.py`
- Create: `backend/app/services/learning_service.py`
- Create: `backend/app/api/v1/wrong.py`
- Modify: `backend/app/api/v1/__init__.py`
- Modify: `backend/app/services/grading_service.py` (confirm/adjust/detail/reject/regrade `linked`)
- Modify: `backend/app/services/answer_service.py` (rule-grading hook)
- Test: `backend/tests/test_wrong_questions.py`
- Modify test: `backend/tests/test_grading_review.py` (replace the Phase 4 deferred assertions with the new four-key shape)

**Interfaces:**
- Produces `wrong_service.upsert_from_grading(session, grading: GradingResult, answer: AnswerRecord, snapshot: dict) -> WrongQuestion | None`.
- Produces `wrong_service.list_wrong_questions(session, *, knowledge_point_id=None, question_type=None, mastered=False, sort="last_wrong_at", page=1, page_size=20) -> tuple[list[dict], int]`.
- Produces `wrong_service.update_wrong_question(session, record, *, mastered: bool | None, user_note: str | None) -> dict` and `wrong_service.history(session, record) -> dict`.
- Produces `learning_service.apply_confirmed_grading(session, grading) -> dict` and `learning_service.linkage_for_grading(session, grading) -> dict`.
- Consumes existing `PracticeSession`, `AnswerRecord`, `Question`, `QuestionVersion`, `QuestionKnowledgePoint`, `WrongQuestion` models and the Phase 4 grading guard.

- [ ] **Step 1: Write the failing tests** in `backend/tests/test_wrong_questions.py` covering:
  - `test_wrong_question_is_written_only_on_confirmed_and_is_idempotent`: an incorrect objective rule result creates one `WrongQuestion` with `wrong_count == 1`; a repeated call for the same grading id leaves the count at 1; a pending AI result and a rejected grading create no record; a correct result creates no record.
  - `test_mastered_wrong_is_reactivated`: marking mastered hides the default list; a later confirmed wrong re-activates it with count incremented and `mastered == 0`.
  - `test_wrong_api_filters_and_note`: `GET /wrong-questions` filters by type, knowledge point, mastered and sort; `PATCH` changes note/mastered; `GET /wrong-questions/{id}/history` returns prior attempts with current grading status.
  - `test_confirmed_grading_response_has_real_linked`: confirm/adjust returns the four-key `linked` object with the wrong-question summary and `null` for unimplemented review/statistics/exam values.
- [ ] **Step 2: Run tests to verify failure**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_wrong_questions.py -q`
  Expected: FAIL because `wrong_service`, `learning_service` and `/wrong-questions` do not exist.

- [ ] **Step 3: Implement `wrong_service` and the `/wrong-questions` API.**
  - `upsert_from_grading`: only when the caller has confirmed the result, the `final_score` is not None and `final_score < max_score`; create with count 1, first/last now, `question_version_id`, `last_answer_record_id`, `last_grading_result_id`, `last_session_id`, `wrong_reason = grading.loss_reason or grading.reason`, `mastered=0`; if an existing record's `last_grading_result_id == grading.id`, do not increment; otherwise increment, update the last pointers, reset `mastered=0` and `mastered_at=None`. A full-score result is a no-op.
  - `list_wrong_questions`: join `question_version`-based question summaries; default `mastered=False`; filter `type`, `knowledge_point_id` via `QuestionKnowledgePoint`, sort `last_wrong_at|wrong_count|first_wrong_at`, page/page_size bounded; return plain dicts with `id`, `question_id`, stem/type/difficulty/bank, knowledge points, counts and timestamps.
  - `history`: include every non-draft `AnswerRecord` for the question, its current grading (`is_current=1`) and all grading results for that answer in attempt order; include session type and `is_latest`.
  - API routes: `GET /api/v1/wrong-questions`, `PATCH /api/v1/wrong-questions/{id}`, `GET /api/v1/wrong-questions/{id}/history`; use `success_response`; 404 for unknown ids.
- [ ] **Step 4: Implement the linkage skeleton and wire it into grading.**
  - `learning_service.apply_confirmed_grading(session, grading)` resolves the answer/snapshot, calls `wrong_service.upsert_from_grading`, and returns the four-key object with `review_records=None`, `statistics=None`, `exam_record=None` and the wrong record summary.
  - `learning_service.linkage_for_grading(session, grading)` reads the current wrong record and returns the same four-key shape without mutating.
  - Call `apply_confirmed_grading` from `answer_service._rule_grade` after the confirmed rule result is created (flush first so ids exist), from `grading_service.confirm_grading`/`adjust_grading` before commit after fields are set, and from the `reject`/`regrade`/detail responses via `linkage_for_grading`. Remove the static `_linked()` strings.
  - Ensure `linked` is identical for both the `grading` response and `GET /grading/{id}` detail.
  - Update `backend/tests/test_grading_review.py` to assert the four keys and real values/null, not `"deferred"`.
- [ ] **Step 5: Run tests and commit.**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_wrong_questions.py backend/tests/test_grading_review.py -q`
  Expected: PASS.
  ```bash
  git add backend/app/services/wrong_service.py backend/app/services/learning_service.py backend/app/api/v1/wrong.py backend/app/api/v1/__init__.py backend/app/services/grading_service.py backend/app/services/answer_service.py backend/tests/test_wrong_questions.py backend/tests/test_grading_review.py
  git commit -m "feat: collect wrong questions from confirmed grading"
  ```

### Task 2: Favorites backend

**Files:**
- Create: `backend/app/services/favorite_service.py`
- Create: `backend/app/api/v1/favorites.py`
- Modify: `backend/app/api/v1/__init__.py`
- Test: `backend/tests/test_favorites.py`

**Interfaces:**
- `favorite_service.add_favorite(session, *, question_id: str, note: str | None = None) -> Favorite`
- `favorite_service.list_favorites(session, *, tag_id: str | None = None, question_id: str | None = None, page: int = 1, page_size: int = 20) -> tuple[list[dict], int]`
- `favorite_service.update_favorite(session, favorite: Favorite, *, note: str | None) -> dict`
- `favorite_service.delete_favorite(session, favorite: Favorite) -> None`

- [ ] **Step 1: Write failing tests** in `backend/tests/test_favorites.py`:
  - `test_add_list_note_and_delete_favorite`: add returns 201; duplicate returns 409; list shows title/stem/type/note; PATCH note; DELETE removes; filters by `tag_id` and `question_id`; unknown question 404; inaccessible/deleted question is rejected rather than silently collected.
  - `test_favorite_mode_practice_uses_real_favorites`: favorites populate the existing practice `favorite` mode; removing makes it unavailable.
- [ ] **Step 2: Run failing tests** with `.\.venv\Scripts\python.exe -m pytest backend/tests/test_favorites.py -q`; expect import/404 failures.
- [ ] **Step 3: Implement** the service and `GET/POST/PATCH/DELETE /api/v1/favorites`; use `Favorite` unique constraint as the 409 source; return question summaries from the current version/snapshot; allow `tag_id` and `question_id` filters; use `Question.review_status == 'approved'`, active and not deleted for add and listing visibility. Document the added `question_id` filter in `docs/02-api-schema.md` §7.3.
- [ ] **Step 4: Run tests and commit.**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_favorites.py -q` → PASS.
  ```bash
  git add backend/app/services/favorite_service.py backend/app/api/v1/favorites.py backend/app/api/v1/__init__.py backend/tests/test_favorites.py docs/02-api-schema.md
  git commit -m "feat: add favorites API"
  ```

### Task 3: SM-2 review scheduling and review APIs

**Files:**
- Create: `backend/app/services/review_strategy.py`
- Create: `backend/app/services/review_service.py`
- Create: `backend/app/api/v1/review.py`
- Modify: `backend/app/api/v1/__init__.py`
- Modify: `backend/app/services/learning_service.py` (review side effect)
- Modify: `backend/app/services/practice_service.py` (review session serialization and session helper)
- Modify: `backend/app/services/grading_service.py`/`answer_service.py` only through `learning_service`
- Modify: `backend/app/core/settings_defs.py` (`_review_strategy` accepts only `name == "sm2"` in Phase 5; no new setting keys)
- Test: `backend/tests/test_review_api.py`
- Modify: `backend/tests/test_grading_review.py` (review `linked` now real)

**Interfaces:**
- `review_strategy.quality_for_ratio(config: dict, ratio: float) -> int`; `review_strategy.get_strategy(name: str)`; `SM2Strategy.name == "sm2"` and `schedule(state: ReviewState | None, *, quality: int, now: int, config: dict) -> ReviewResult`.
- `review_service.apply_confirmed_grading(session, grading, answer, snapshot, settings_map) -> ReviewRecord | None` and `review_service.start_session(session, *, mode: str, question_ids: list[str], knowledge_point_ids: list[str], limit: int, include_overdue: bool) -> PracticeSession`.
- `review_service.list_records`, `update_record`, `summary`, `history`; API `POST /review/start`, `GET /review/records`, `PATCH /review/records/{id}`, `GET /review/summary`, `GET /review/history`.
- Consumes `answer_service`/`practice_service` without circular top-level imports; `learning_service` calls the review function before statistics.

- [ ] **Step 1: Write failing tests** in `backend/tests/test_review_api.py`:
  - `test_sm2_schedule_quality_transitions`: qualities 5/4 advance interval/ease/repetitions; quality 1 lapses and resets; `mastery_level == quality`; `mastered_interval_days` sets `status="mastered"`; paused stays paused; mastered downgraded by a lapse.
  - `test_review_schedule_is_idempotent_for_same_grading`: a confirmed AI result creates one record; repeating the call for the same grading does not change intervals; a later confirmed result for the same question advances once; an exam grading does not schedule by default and does when `review.include_exams=true`.
  - `test_review_start_due_and_manual`: due selection uses active + due; manual selection by question/KP; 0 candidates returns 409/40901; `include_overdue=false` excludes before today; session is `session_type='review'`, `mode='due'|'manual'`, and returned detail can be answered through existing practice endpoints.
  - `test_review_records_filters_patch_summary_history`: filters by status/mastery/question/KP/due range/due_only; PATCH pause/resume/master; summary returns real due/paused/mastered counts, next due and strategy summary; history uses review sessions and summary.
  - `test_review_schedule_uses_stats_timezone`.
  - `test_review_strategy_setting_rejects_unknown_name`: `PUT /settings` with `review.strategy.name != "sm2"` returns 400; `sm2` remains accepted.
- [ ] **Step 2: Run tests to verify failure** with `.\.venv\Scripts\python.exe -m pytest backend/tests/test_review_api.py -q`.
- [ ] **Step 3: Implement pure strategy + service + API.**
  - SM-2 algorithm as locked above; use `review.strategy` config; ignore `review.strategy.include_exams` and read top-level `review.include_exams`; write `strategy="sm2"`.
  - `apply_confirmed_grading`: skip exams unless include_exams; skip same `last_grading_result_id`; resolve previous state; compute quality from `final_score / max_score`; upsert; set last answer/grading/quality/reviewed timestamps.
  - `start_session`: due mode select active due (include_overdue false bounded to stats-timezone today), manual mode select active/mastered by requested questions/KPs; filter usable approved questions; order deterministically; limit; build a `PracticeSession` with frozen current version refs and default scores; raise `ConflictError("当前没有到期题目", data={"available": 0})` or the manual equivalent.
  - Add `GET /review/summary` (real counts and strategy) and `PATCH /review/records/{id}` to the API; PATCH only status. Document both additions in `docs/02-api-schema.md` §7.2.
  - Modify `practice_service.serialize_session` reveal condition to `session_type in {"practice","review"}`; leave exam hidden. Ensure review completion calls the existing session finish path and summary.
- [ ] **Step 4: Run tests and commit.**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_review_api.py backend/tests/test_grading_review.py -q` → PASS.
  ```bash
  git add backend/app/services/review_strategy.py backend/app/services/review_service.py backend/app/services/learning_service.py backend/app/api/v1/review.py backend/app/api/v1/__init__.py backend/app/services/practice_service.py backend/app/core/settings_defs.py backend/tests/test_review_api.py backend/tests/test_grading_review.py docs/02-api-schema.md
  git commit -m "feat: add spaced review scheduling and review APIs"
  ```

### Task 4: Confirmed-only statistics and the daily cache

**Files:**
- Create: `backend/app/services/statistics_service.py`
- Create: `backend/app/api/v1/statistics.py`
- Modify: `backend/app/api/v1/__init__.py`
- Modify: `backend/app/services/learning_service.py` (statistics side effect)
- Modify: `backend/app/services/practice_service.py` (session finish/answer date refresh)
- Create: `backend/app/workers/learning_handlers.py`; modify `workers/handlers.py`
- Modify: `backend/app/api/v1/system.py` (timezone-change rebuild enqueue)
- Test: `backend/tests/test_statistics.py`

**Interfaces:**
- `statistics_service.refresh_daily_stats(session, settings_map, dates: set[str]) -> list[str]`; `rebuild_daily_stats(session, settings_map) -> int`; `refresh_for_answer(session, settings_map, answer) -> list[str]`.
- `statistics_service.get_overview(session, settings_map, *, bank_id=None, from_date=None, to_date=None) -> dict`, `get_trends`, `get_knowledge_points`, `get_wrong_questions` matching `docs/02` §9.
- `get_stats_map` uses `stats.timezone` and `stats.subjective_correct_ratio`; correct definition is objective full score / subjective ratio threshold.
- Worker handler `stats_rebuild` calls full rebuild; daily cache row fields exactly the existing `LearningDailyStat` columns; cache is global and `bank_id` queries compute live.

- [ ] **Step 1: Write failing tests** in `backend/tests/test_statistics.py`:
  - `test_statistics_exclude_pending_and_noncurrent`: confirmed rule and confirmed AI count; pending AI, rejected, superseded, draft and grading-failed answers do not; non-current gradings do not.
  - `test_overview_correctness_and_score_rates`: objective full score and subjective `stats.subjective_correct_ratio` produce `total_correct`, `accuracy`, `score_rate`; `total_practice_sessions` only finished practice; confirmed exams use only confirmed records; due review count uses current active due.
  - `test_daily_cache_uses_stats_timezone`: timestamps around local midnight and a non-UTC timezone land in the correct `stat_date`; missing dates in trends are zero-filled; bank filter returns live filtered results; rebuild restores the same values.
  - `test_statistics_hooks_refresh_after_confirm_adjust_finish`: confirm/adjust updates stats cache and response; finishing a practice/review session refresh count/duration; failed/rejected flows never alter confirmed totals.
  - `test_knowledge_point_and_wrong_distribution`: knowledge point mastery from `ReviewRecord`, wrong counts from `WrongQuestion`, no fabricated rows; from/to filters.
  - `test_stats_rebuild_worker_task`: enqueue `stats_rebuild`, run `TaskWorker`, cache is rebuilt; timezone setting change enqueues a rebuild.
- [ ] **Step 2: Run tests to verify failure** with `.\.venv\Scripts\python.exe -m pytest backend/tests/test_statistics.py -q`.
- [ ] **Step 3: Implement statistics.**
  - Use current confirmed gradings joined to answers and their frozen `QuestionVersion.snapshot` for type/bank/KP; define correct as locked; aggregate in Python for exact bank/KP and version semantics; no pending rows.
  - `learning_daily_stats` fields: finished practice sessions by started date, finished review sessions by started date, confirmed exam records by confirmed_at date, confirmed answers by submitted_at date, review-coded answer count, study duration from finished session active duration, score/max sums, type and knowledge-point breakdown JSON, computed_at. Global cache for no-bank; live for bank filter.
  - Hooks: `learning_service.apply_confirmed_grading` calls statistics after wrong/review (and exam later); `practice_service.finish_session` calls refresh for the session started date; `reject`/`regrade` may rebuild the answer date but never count pending; `stats_rebuild` handler full rebuild; timezone setting change enqueues `stats_rebuild` through the existing background task mechanism.
  - APIs as in docs; query parsing for `from`/`to`; 400 on bad dates; `bank_id` 404 if unknown.
- [ ] **Step 4: Run tests and commit.**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_statistics.py backend/tests/test_grading_review.py -q` → PASS.
  ```bash
  git add backend/app/services/statistics_service.py backend/app/api/v1/statistics.py backend/app/api/v1/__init__.py backend/app/services/learning_service.py backend/app/services/practice_service.py backend/app/workers/learning_handlers.py backend/app/workers/handlers.py backend/app/api/v1/system.py backend/tests/test_statistics.py docs/02-api-schema.md
  git commit -m "feat: add confirmed-only statistics and daily cache"
  ```

### Task 5: Mock exam paper management

**Files:**
- Create: `backend/app/services/exam_service.py` (paper CRUD first; attempts added in Task 6)
- Create: `backend/app/api/v1/exams.py`
- Modify: `backend/app/api/v1/__init__.py`
- Test: `backend/tests/test_exam_papers.py`

**Interfaces:**
- `exam_service.create_paper(session, *, title, description, bank_ids, publish, duration_minutes, total_score, questions=None, groups=None) -> ExamPaper`
- `exam_service.list_papers`, `get_paper`, `update_paper`, `archive_paper`; `serialize_paper(session, paper, *, detail=False) -> dict`.
- Consumes existing `ExamPaper`, `ExamQuestion`, `ExamRecord`, `Question`, `QuestionVersion`, `QuestionKnowledgePoint`, `Category`, `question_bank_service`.

- [ ] **Step 1: Write failing tests** in `backend/tests/test_exam_papers.py`:
  - `test_manual_paper_validates_total_score_and_question_availability`: questions + scores; total must equal sum; count derived; unapproved/archived/deleted question rejected; duplicate question rejected.
  - `test_random_paper_groups_are_unique_and_report_shortfalls`: groups with types/bank/KP/category/difficulty; insufficient returns 409/40901 with per-group available counts; success freezes versions and scores; total equals sum.
  - `test_paper_crud_and_archive_rules`: list/detail/update; update with exam records returns 409; soft delete/archive preserves records; published/draft status; invalid duration/total rejected.
- [ ] **Step 2: Run tests to verify failure** with `.\.venv\Scripts\python.exe -m pytest backend/tests/test_exam_papers.py -q`.
- [ ] **Step 3: Implement** paper creation/list/detail/update/archive APIs (`GET/POST /exams`, `GET/PUT/DELETE /exams/{id}`), exactly the docs §8 request shapes; use current approved question versions; record assembly config; enforce score and count; never fabricate. Add a `latest_record` summary in list/detail for the frontend later.
- [ ] **Step 4: Run tests and commit.**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_exam_papers.py -q` → PASS.
  ```bash
  git add backend/app/services/exam_service.py backend/app/api/v1/exams.py backend/app/api/v1/__init__.py backend/tests/test_exam_papers.py
  git commit -m "feat: add mock exam paper management"
  ```

### Task 6: Exam attempts, drafts, submission and results

**Files:**
- Modify: `backend/app/services/exam_service.py`
- Modify: `backend/app/services/answer_service.py` (allow exam drafts and add exam submission helper; never allow practice endpoints to submit/finish an exam)
- Modify: `backend/app/services/practice_service.py` (session serialization/terminal behavior for exams as needed)
- Modify: `backend/app/api/v1/exams.py`
- Test: `backend/tests/test_exam_attempts.py`

**Interfaces:**
- `exam_service.start_exam(session, paper, *, shuffle_questions=False) -> dict` (exam record + practice session; response exactly docs §8).
- `exam_service.submit_exam(session, paper_id, *, exam_record_id=None, reason="manual", now=None) -> dict`; returns score summary and `has_tasks`.
- `exam_service.get_result(session, paper_id, *, exam_record_id=None) -> dict`; `exam_service.list_records(session, paper_id) -> list[dict]`.
- `answer_service.save_answer` accepts `session_type='exam'` only while in progress and before deadline; `answer_service.submit_exam_answers(session, practice_session)` creates/submits answers and rule/AI grades without calling the practice exam rejection.

- [ ] **Step 1: Write failing tests** in `backend/tests/test_exam_attempts.py`:
  - `test_exam_start_answer_save_and_reveal_gate`: start returns record/session/deadline/questions without answers; exam draft save works; practice submit/finish/pause still reject exam; session detail hides reveal.
  - `test_exam_submit_uses_saved_drafts_and_scores_unanswered_zero`: answered objective rule; answered subjective queues AI when bound; unanswered objective and subjective get confirmed 0-score rule results and no AI task; exam record status submitted; session finished; 202 when tasks.
  - `test_exam_rule_score_uses_exam_question_score`: grade max/score uses the exam question score, not question default.
  - `test_exam_result_and_multiple_attempts`: result rejects in-progress; result includes question, answer, current grading state, `raw_score`, `confirmed_score`, `max_score`, `formal`; multiple start attempts create separate records/history; result is the latest by default or specified record.
  - `test_exam_accepts_answers_before_deadline_only`: save after deadline rejected; manual submit still allowed based on saved drafts; manual submit after deadline records timeout where appropriate.
- [ ] **Step 2: Run tests to verify failure** with `.\.venv\Scripts\python.exe -m pytest backend/tests/test_exam_attempts.py -q`.
- [ ] **Step 3: Implement** start/submit/result/records APIs (`POST /exams/{id}/start`, `POST /exams/{id}/submit`, `GET /exams/{id}/result`, `GET /exams/{id}/records`); create empty answer records for unanswered questions with zero rule grading; use the frozen exam question score; do not call AI for empty questions; preserve existing Phase 4 grading guards; never leak reference material before submission.
- [ ] **Step 4: Run tests and commit.**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_exam_attempts.py -q` → PASS.
  ```bash
  git add backend/app/services/exam_service.py backend/app/services/answer_service.py backend/app/services/practice_service.py backend/app/api/v1/exams.py backend/tests/test_exam_attempts.py
  git commit -m "feat: add mock exam attempts, submission and results"
  ```

### Task 7: Exam confirmation, timeout sweep, AI max-score fix and final linkage

**Files:**
- Modify: `backend/app/services/learning_service.py` (exam reconcile before statistics, complete `linked`)
- Modify: `backend/app/services/exam_service.py` (`reconcile_exam_record`, `sweep_expired_exams`)
- Modify: `backend/app/services/grading_service.py` / `answer_service.py` (exam reconciliation from every confirmation path; reject/regrade linkage)
- Modify: `backend/app/workers/ai_handlers.py` (AI max score from session ref)
- Modify: `backend/app/workers/runner.py` (periodic timeout sweep in `run_forever`)
- Modify: `backend/app/workers/handlers.py` (register learning handlers)
- Test: `backend/tests/test_exam_confirmation.py`; modify `backend/tests/test_grading_review.py` for final `linked`.

**Interfaces:**
- `exam_service.reconcile_exam_record(session, session_id: str) -> ExamRecord | None` updates `status`, `raw_score`, `confirmed_score`, `confirmed_at` from current gradings.
- `exam_service.sweep_expired_exams(session_factory, settings) -> int` (count auto-submitted).
- `_validate_grading_json` receives the frozen session-ref max score; `_handle_ai_grading` resolves it from the answer's session ref (fallback question default only for standalone answers).
- `learning_service.apply_confirmed_grading` order: wrong → review → exam reconcile → statistics refresh; returns all four `linked` keys with real values.
- `linked` on reject/regrade/detail is a read-only snapshot; no side effects are fabricated.

- [ ] **Step 1: Write failing tests** in `backend/tests/test_exam_confirmation.py`:
  - `test_exam_stays_submitted_until_all_current_results_confirmed`: with one pending and one confirmed result, exam record is submitted and result `formal=false`; after confirming all, exam record is confirmed with sum of final scores, `formal=true`, `confirmed_at`; a rejected/superseded result cannot satisfy confirmation.
  - `test_exam_adjust_updates_confirmed_score_once`: adjusting an already-confirmed exam grading changes `confirmed_score` once, does not double-count wrong/review, and updates stats.
  - `test_exam_timeout_auto_submits_saved_drafts_and_rejects_late_saves`: deadline in the past and auto-submit true → sweep starts the submit; draft saved before deadline included; late save rejected; `submit_reason="timeout"`; tasks queued.
  - `test_exam_auto_submit_disabled_allows_manual_submit`: auto false → sweep does not submit; late saves rejected; manual submit succeeds from drafts; submit_reason/manual policy matches plan.
  - `test_ai_grading_max_score_uses_exam_question_score`: an image/text AI result cannot exceed the exam question's frozen score and `GradingResult.max_score` equals it.
  - `test_linked_has_real_wrong_review_stats_and_exam`: a confirmed exam answer returns actual wrong/review/statistics/exam values; a non-exam confirm has `exam_record=None`; detail/reject returns snapshots.
- [ ] **Step 2: Run tests to verify failure** with `.\.venv\Scripts\python.exe -m pytest backend/tests/test_exam_confirmation.py -q`.
- [ ] **Step 3: Implement** the reconciliation, AI max score, timeout sweep in `TaskWorker.run_forever` (respect `exam.auto_submit_on_timeout`, use a separate sweep interval of at most 5 seconds, log errors but continue), and final `linked` shape. Ensure `answer_service.save_answer` deadline check remains authoritative. Update Phase 4 tests to the final shape.
- [ ] **Step 4: Run tests and commit.**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_exam_confirmation.py backend/tests/test_grading_review.py backend/tests/test_statistics.py -q` → PASS.
  ```bash
  git add backend/app/services/learning_service.py backend/app/services/exam_service.py backend/app/services/grading_service.py backend/app/services/answer_service.py backend/app/workers/ai_handlers.py backend/app/workers/runner.py backend/app/workers/handlers.py backend/tests/test_exam_confirmation.py backend/tests/test_grading_review.py
  git commit -m "feat: confirm exams, enforce timeouts and complete grading linkage"
  ```

### Task 8: Frontend wrong questions, favorites and review

**Files:**
- Create: `frontend/js/pages/wrong.js`, `frontend/js/pages/favorites.js`, `frontend/js/pages/review.js`, `frontend/css/learning.css`
- Modify: `frontend/js/app.js`, `frontend/js/shell.js`, `frontend/js/pages/question-detail.js`, `frontend/js/pages/answer-ui.js` or practice-session card for favorite toggle, `frontend/index.html`
- Test: `backend/tests/test_phase5_frontend_static.py` (first part)

**Interfaces:**
- Pages consume the Task 1–3 APIs; reuse `renderMathText`, question type labels, `el`, `notice`, `statusChip`, `confirm`-style action patterns, and CSS tokens.
- The review page shows `GET /review/summary`, records, history, strategy summary and "start review"; no `/settings` link until Phase 6. The wrong page shows filters, note/mastery, history and re-practice; the favorites page supports note/delete/practice and client-side search of loaded items.

- [ ] **Step 1: Write failing static tests** in `backend/tests/test_phase5_frontend_static.py`:
  - route registrations `/wrong`, `/favorites`, `/review`; nav entries; all three pages call the real APIs and have empty/error states; wrong page has filters, note/mastery and history; favorites page has note/delete; review page has start/pause/resume/master, history and strategy summary; question detail and answer UI have favorite controls wired to `/favorites`.
- [ ] **Step 2: Run tests to verify failure** with `.\.venv\Scripts\python.exe -m pytest backend/tests/test_phase5_frontend_static.py -q`.
- [ ] **Step 3: Implement pages** and wire nav/routes; add favorite controls to question detail and practice question cards; update grading detail's Phase 5 note only after Task 7's real `linked`; add the CSS. Ensure no dead links, no fake counts, empty/error/loading states.
- [ ] **Step 4: Run static tests and commit.**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_phase5_frontend_static.py -q` → PASS.
  ```bash
  git add frontend/js/pages/wrong.js frontend/js/pages/favorites.js frontend/js/pages/review.js frontend/css/learning.css frontend/js/app.js frontend/js/shell.js frontend/js/pages/question-detail.js frontend/js/answer-ui.js frontend/js/pages/practice-session.js frontend/index.html backend/tests/test_phase5_frontend_static.py
  git commit -m "feat: add wrong, favorites and review pages"
  ```

### Task 9: Frontend mock exams

**Files:**
- Create: `frontend/js/pages/exams.js`, `frontend/js/pages/exam-detail.js`, `frontend/js/pages/exam-attempt.js`, `frontend/js/pages/exam-result.js`, `frontend/css/exams.css`
- Modify: `frontend/js/app.js`, `frontend/js/shell.js`, `frontend/js/pages/practice-session.js` (remove the Phase 4 exam notice only if the exam route replaces it), `frontend/index.html`
- Test: `backend/tests/test_phase5_frontend_static.py` (exam part)

**Interfaces:**
- `/exams` list/create manual or random groups with preview and clear shortage errors; `/exams/:id` details, edit/archive rules, attempts; `/exams/:id/attempt?session=…` exam-taking page using the exam session and countdown; `/exams/:id/result?record=…` result with formal/pending distinction.
- The attempt page uses `save_answer` for drafts, `POST /exams/{id}/submit` for finish, never practice submit/finish; it must not show answers before submission and must handle timeout auto-submission.

- [ ] **Step 1: Write failing static tests** for routes, APIs, no pre-submit answer reveal, countdown from server deadline, exact submit endpoint, formal/pending labels and result 409 handling.
- [ ] **Step 2: Run tests to verify failure** with `.\.venv\Scripts\python.exe -m pytest backend/tests/test_phase5_frontend_static.py -q`.
- [ ] **Step 3: Implement** the four pages and nav entries; create form supports manual selection and random groups, validates total before create, shows available counts; attempt page handles countdown/timeout and save state; result page links pending results to `/grading` only when a grading exists.
- [ ] **Step 4: Run static tests and commit.**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_phase5_frontend_static.py -q` → PASS.
  ```bash
  git add frontend/js/pages/exams.js frontend/js/pages/exam-detail.js frontend/js/pages/exam-attempt.js frontend/js/pages/exam-result.js frontend/css/exams.css frontend/js/app.js frontend/js/shell.js frontend/js/pages/practice-session.js frontend/index.html backend/tests/test_phase5_frontend_static.py
  git commit -m "feat: add mock exam pages"
  ```

### Task 10: Frontend statistics, dashboard and SVG charts

**Files:**
- Create: `frontend/js/pages/statistics.js`, `frontend/js/charts.js`, `frontend/css/statistics.css`
- Modify: `frontend/js/app.js`, `frontend/js/shell.js`, `frontend/js/pages/dashboard.js`, `frontend/index.html`
- Test: `backend/tests/test_phase5_frontend_static.py` (statistics part)

**Interfaces:**
- `frontend/js/charts.js` exports `renderBarChart(container, {labels, values, format, ariaLabel})` and `renderLineChart(container, {labels, values, format, ariaLabel})`, drawing real SVG, using only ink/chip/accent tokens, with empty-state handling and no animation requirement.
- The statistics page consumes all four `/statistics/*` APIs, shows range/bank filters, confirmed-only labels, total numbers, trends, type accuracy, knowledge mastery, wrong distribution and exam score trend; it shows explicit empty states for no confirmed data.
- Dashboard consumes `/statistics/overview` for confirmed metrics and uses real wrong/due counts; it does not mix pending with formal numbers.

- [ ] **Step 1: Write failing static tests** for `/statistics` route/nav, all four API calls, confirmed-only copy, range/bank filters, real empty states, SVG chart module (no ECharts/CDN), dashboard overview usage and pending-vs-formal separation.
- [ ] **Step 2: Run tests to verify failure** with `.\.venv\Scripts\python.exe -m pytest backend/tests/test_phase5_frontend_static.py -q`.
- [ ] **Step 3: Implement** charts, statistics page, nav and dashboard metrics. Do not invent data; if a series is empty show a textual empty state. No `/settings` link.
- [ ] **Step 4: Run static tests and commit.**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_phase5_frontend_static.py -q` → PASS.
  ```bash
  git add frontend/js/pages/statistics.js frontend/js/charts.js frontend/css/statistics.css frontend/js/app.js frontend/js/shell.js frontend/js/pages/dashboard.js frontend/index.html backend/tests/test_phase5_frontend_static.py
  git commit -m "feat: add statistics page and real SVG charts"
  ```

### Task 11: Browser verification, documentation, phase report and fresh review

**Files:**
- Create: `docs/phase-reports/phase-5.md`, screenshots under `docs/screenshots/phase5-*.png`
- Modify: `README.md`, `docs/00-implementation-plan.md`, `docs/01-database-schema.md`, `docs/02-api-schema.md`, `docs/03-frontend-pages-components.md`, `docs/04-feasibility-conflicts.md` where Phase 5 status/API/decisions are recorded.
- Update `.superpowers/sdd/` Phase 5 ledger (not committed if ignored; local execution record).

- [ ] **Step 1: Run the full backend suite** with `.\.venv\Scripts\python.exe -m pytest backend/tests -q`; expect 256 prior tests plus Phase 5 tests, zero failures.
- [ ] **Step 2: Run migration checks** in an isolated temp data directory: `alembic upgrade head`, `alembic check` (no new operations), `alembic current` (`initial_schema (head)`), count 31 business tables + `alembic_version`, no new settings.
- [ ] **Step 3: Run a real browser flow** with an isolated data directory and local fake OpenAI-compatible server: create/collect wrong questions, favorite a question, start and answer a review session, create a manual and random exam, start an attempt, save drafts, submit, confirm exam gradings, see formal result only after confirmation, verify stats exclude pending, and exercise timeout auto-submit with a short deadline. Capture dark/light screenshots (`practice`, `wrong`, `favorites`, `review`, `exams`, `exam-result`, `statistics`) and verify console errors are zero.
- [ ] **Step 4: Update documentation and the Phase 5 report** with implemented features, file list, migration result, test count, browser evidence, real limitations (ECharts/SVG deviation, external AI, settings page deferred), and deferred Minor items.
- [ ] **Step 5: Run an independent fresh reviewer** over `main..HEAD` with tests rerun; fix only Critical/Important findings in one pass, record Minor findings, update the report and rerun the full suite. Do not merge `main`, do not start Phase 6.
- [ ] **Step 6: Commit.**

  ```bash
  git add docs README.md backend frontend
  git commit -m "docs: add phase 5 report and status"
  ```

## Self-Review

- **Spec coverage:** wrong questions (§7.1), favorites (§7.3), review (§7.2), exams (§8), statistics (§9), dashboard (§1.3), frontend pages (§2.12–§2.16), settings used by review/stats/exam, confirmed-only gating, no new tables/migrations, tests and report are covered by Tasks 1–11. The Phase 5 checklist's "confirmation/adjustment hooks" is covered by `learning_service` in Tasks 1/3/4/7 and the `linked` response.
- **Step scan:** each task ends with an independent test/commit boundary; test steps name exact assertions; implementation steps name exact signatures, values and APIs; no "handle edge cases" or "write tests" placeholders.
- **Type consistency:** all service names and signatures used by later tasks match earlier Interfaces blocks; `apply_confirmed_grading`, `get_result`, `reconcile_exam_record`, `refresh_daily_stats`, `submit_exam`, and `/review/summary` are defined before they are referenced.
- **Review Focus:** all five conditions have named owning tests in Tasks 1, 3, 4, 6 and 7.
- **Proportion:** the plan names decisions and tests rather than transcribing bodies; frontend pages are specified by responsibility and real API calls, not DOM code.

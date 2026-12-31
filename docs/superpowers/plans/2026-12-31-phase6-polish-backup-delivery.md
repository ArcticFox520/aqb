# Phase 6 Polish, Backup, Recovery and Delivery Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Finish the LAN question-bank application for delivery: system settings, real backup and restore, failure/error surfaces, responsive polish, deployment documentation and a final verification pass.

**Architecture:** Reuse the existing 31-table schema: `backup_records` and the `backup` task type already exist. A new `backup_service` owns zip archives (online SQLite snapshot + optional uploads + manifest), a worker handler creates them, and a synchronous restore coordinator owns the maintenance lock, pre-restore safety backup, validation, replacement, migration and stats rebuild. Settings and backup pages are data-driven clients of the existing settings API plus the new backup API.

**Tech Stack:** Python 3.14 / FastAPI / SQLAlchemy / SQLite stdlib `sqlite3.backup` / `zipfile`; vanilla ES modules; local headless Chrome for verification.

**Spec:** `docs/00-implementation-plan.md` Phase 6; `docs/02-api-schema.md` §10, §1.4–§1.5; `docs/03-frontend-pages-components.md` §2.18–§2.19, §8 validation checklist; `docs/01-database-schema.md` `backup_records`.

## Global Constraints

- No new business tables and no migration: the 31 business tables plus `alembic_version` stay as-is. `backup_records` is reused; maintenance is a file lock under the data directory.
- No network/CDN or new runtime dependency: keep existing local assets and native SVG charts. ECharts/KaTeX absence is documented, not faked.
- Backup archives contain the SQLite snapshot, `manifest.json`, and optionally `uploads/`; never `data/keys`, `data/logs`, `data/backups`, `.env`, or the encryption master key.
- Only existing settings keys are accepted. Unknown keys still return 422. No new setting keys.
- Restore must enter maintenance before replacing anything, create a `pre_restore` backup first, verify the archive before replacement, and clear maintenance on both success and failure.
- Existing confirmed-only learning semantics and Phase 1–5 regression tests must not change.
- The worker is a separate process; maintenance must be visible through the shared data directory, not only in API memory.
- Final acceptance is on the branch; do not merge to `main` until the user accepts.

## Review Focus

1. A backup taken while writes/imports are happening must be a consistent SQLite snapshot, not a torn database.
2. A restore that fails after extraction or after replacement must leave the old database/uploads usable and must clear maintenance.
3. Backups must contain no API-key master key, logs or backup directory, and restore must reject a corrupt/foreign zip and a future schema.
4. Auto-backup and retention must not create duplicate concurrent backups, delete the newest/pre-restore backup, or race a manual delete.
5. Maintenance must reject new writes and worker claims across processes, and restore must wait for running tasks instead of corrupting them.
6. On a narrow viewport, settings/backup forms and lists must remain usable without horizontal overflow; offline/error states must show a request ID and a retry path.

---

### Task 1: Settings page

**Files:**
- Create: `frontend/js/pages/settings.js`
- Create: `frontend/css/system.css`
- Modify: `frontend/js/app.js`, `frontend/js/shell.js`, `frontend/index.html`
- Test: `backend/tests/test_phase6_frontend_static.py`

**Interfaces:**
- `renderSettings(container, params, route)` loads `GET /settings`, groups `items` by `category`, renders scalar booleans/numbers/strings and JSON textareas for object/array values, and saves only changed keys with `PUT /settings` body `{settings: {...}}`.
- Settings page links to `/backups`; backup page links back to `/settings`.

- [ ] Add static test asserting `/settings` route/nav, `GET /settings`, grouped categories, JSON editing, save call, backups link, and no `/settings` dead link elsewhere.
- [ ] Implement the data-driven form and refresh/reload on successful save; surface 422 item errors with request ID.
- [ ] Add route, navigation index 14, and `/css/system.css` to `index.html`.
- [ ] Run `node --check`, static tests, then commit.

### Task 2: Backup create/list/download/delete backend

**Files:**
- Create: `backend/app/services/backup_service.py`
- Create: `backend/app/workers/backup_handlers.py`
- Create: `backend/app/api/v1/backups.py`
- Create: `backend/tests/test_backups.py`
- Modify: `backend/app/workers/handlers.py`, `backend/app/api/v1/__init__.py`

**Interfaces:**
- `serialize_backup(record: BackupRecord) -> dict` returns id, filename, backup_type, status, includes_uploads, size_bytes, sha256, note, task_id, created_at, completed_at, restore_count, last_restored_at, error_message, download_url.
- `create_backup_task(session_factory, *, include_uploads: bool | None = None, note: str = "", backup_type: str = "manual") -> dict` inserts a pending `BackupRecord`, enqueues a `backup` task with max_attempts=1, links `task_id`, and returns `{task_id, backup}`.
- Handler `handle_backup(ctx, settings)` builds the zip from an online SQLite snapshot, optional uploads, and `manifest.json`; writes record status/size/sha/completed_at or failed/error_message. Archive member names are `database.sqlite3`, `manifest.json`, and `uploads/...`.
- Routes: `GET /backups`, `GET /backups/{id}`, `POST /backups` (202), `GET /backups/{id}/download`, `DELETE /backups/{id}` (409 while pending/running). List excludes deleted records.
- Backup zip excludes `keys`, logs, backups and `.env`; the live DB is copied with `sqlite3.Connection.backup`.

- [ ] Write integration test: create task → worker creates a readable zip/manifest/db with sample uploads and data; download returns same bytes; delete removes record/file; active delete conflicts.
- [ ] Implement service, worker and API; register handler/router.
- [ ] Run targeted tests and full suite; commit.

### Task 3: Auto backup schedule and retention

**Files:**
- Modify: `backend/app/services/backup_service.py`, `backend/app/workers/runner.py`
- Test: `backend/tests/test_backups.py`

**Interfaces:**
- `enqueue_auto_backup_if_due(session_factory, settings) -> str | None` checks `backup.auto_enabled`/`backup.auto_interval_hours`, uses the newest non-deleted backup's creation time, and never enqueues when a backup is pending/running.
- `prune_backups(session, settings_map) -> int` keeps the newest `backup.retention_count` non-deleted backups and marks older ones deleted/removes files; pre_restore backups are never pruned while newer than the retention window.
- Worker loop calls the auto scheduler about every 60 seconds; existing exam sweep timing is unchanged.
- Successful backup creation calls prune in its own session after the record is committed.

- [ ] Add tests for auto due/not-due, duplicate suppression, and retention deleting oldest while keeping newest; mock/use a short interval.
- [ ] Implement scheduler, pruning and worker-loop hook.
- [ ] Run tests; commit.

### Task 4: Restore and maintenance mode

**Files:**
- Create: `backend/app/services/maintenance.py`, `backend/tests/test_restore.py`
- Modify: `backend/app/services/backup_service.py`, `backend/app/api/v1/backups.py`, `backend/app/core/middleware.py`, `backend/app/main.py`, `backend/app/workers/runner.py`

**Interfaces:**
- Maintenance: `enter_maintenance(settings, reason: str)`, `leave_maintenance(settings)`, `is_maintenance(settings) -> bool` using `data_dir/maintenance.json`. Middleware rejects non-safe HTTP methods with 503/50302 while active; worker `run_once` does not claim new tasks while active.
- `POST /backups/{id}/restore` body `{confirm: true, restore_uploads?: true}` returns 200 `{restored, backup_id, pre_restore_backup_id}` or a documented 400/409/503. No `confirm` → 422/400.
- Restore sequence: validate archive/manifest/hash/schema and uploads flag → enter maintenance → wait for running tasks (bounded; conflict if not drained) → create `pre_restore` safety backup → extract/validate temp DB and uploads → dispose engine, replace DB and optionally uploads atomically → run Alembic head → reopen session, rebuild stats, invalidate settings cache → update restored record `last_restored_at`/`restore_count` → leave maintenance.
- Any failure after maintenance begins restores the pre_restore DB/uploads when replacement occurred, clears maintenance, and raises a descriptive AppError. A future schema version is rejected before replacement.

- [ ] Add tests: successful restore removes later changes; pre_restore record created; maintenance rejects writes and worker claims; invalid/future/corrupt archive leaves data intact; failed replacement path rolls back; successful restore rebuilds stats and updates restore metadata.
- [ ] Implement maintenance, middleware, restore coordinator, API and tests.
- [ ] Run full suite; commit.

### Task 5: Backups page and restore UX

**Files:**
- Create: `frontend/js/pages/backups.js`
- Modify: `frontend/js/pages/settings.js`, `frontend/js/app.js`, `frontend/js/shell.js`, `frontend/index.html`, `frontend/css/system.css`
- Test: `backend/tests/test_phase6_frontend_static.py`

- [ ] Add static route/nav and page-flow test.
- [ ] Page: create form include-uploads/note, list status/type/size/time, active polling while pending/running, download link, delete with confirmation, restore with explicit confirmation checkbox/typed phrase and second browser confirmation, maintenance/restore progress notice and reload after success.
- [ ] Show errors with request ID; do not fake backup rows or restore success.
- [ ] Add navigation index 15; run static tests and browser smoke; commit.

### Task 6: Error and logging delivery polish

**Files:**
- Modify: `frontend/js/app.js`, `frontend/js/api.js`, `backend/app/core/middleware.py`, `backend/app/core/logging.py`, `backend/tests/test_phase6_frontend_static.py`, `backend/tests/test_platform_foundations.py` (or existing response/log tests)

- [ ] Add fallback page retry and copy-request-ID affordance; keep error response with request ID for 500/503.
- [ ] Add a request-ID assertion for the maintenance/restore 409/503 path; verify task failed records include error_code/message and logs are queryable.
- [ ] Verify log rotation configuration (size/backup count) in a test; no secrets in logs.
- [ ] Run tests; commit.

### Task 7: Responsive/theme and offline audit

**Files:**
- Modify: `frontend/css/app.css` and page CSS as needed (`system.css`, `learning.css`, `exams.css`, `statistics.css`)
- Test: static test for no external asset URLs; browser script at desktop/mobile widths.

- [ ] Audit all routes in `frontend/js/app.js` at 1440px and 390px in dark/light; fix shell/sidebar overflow, form wrapping, tables and chart containers.
- [ ] Check 404 fallback, offline fetch error, disabled actions, and request-ID display.
- [ ] Keep ECharts/KaTeX absence documented; do not add CDN URLs.
- [ ] Capture desktop/mobile screenshots and record findings; commit.

### Task 8: Deployment, usage, troubleshooting, API and final docs

**Files:**
- Create/update: `README.md`, `docs/deployment.md`, `docs/user-guide.md`, `docs/troubleshooting.md`, `docs/api.md`, `docs/openapi.json` or generated reference, `docs/01-database-schema.md`, `docs/02-api-schema.md`, `docs/03-frontend-pages-components.md`, `.env.example`, `scripts/export-openapi.py`
- Test: docs link/static checks where practical.

- [ ] Document Windows/Linux install, Tesseract/OCR, LAN binding/firewall, initial settings, AI setup, backup/restore and master-key handling (backups contain API-key ciphertext but not the master key).
- [ ] Document restore maintenance, auto backup, retention, offline assets, ECharts/KaTeX limitation, real external AI and LAN-other-device checks still required in the target environment.
- [ ] Export OpenAPI via a script and summarize endpoints; finalize the 31-table schema.
- [ ] Verify `.env.example` and startup scripts; commit.

### Task 9: Final verification, report and independent review

**Files:**
- Create: `docs/phase-reports/phase-6.md`
- Test artifacts: screenshots `docs/screenshots/phase6-*.png`

- [ ] Full pytest, migration upgrade/check/current, 31 business tables + Alembic version.
- [ ] Fresh data browser flow: settings save, backup create/download/delete, restore with safety backup, maintenance notice, error/request ID, mobile widths; console errors 0.
- [ ] Dispatch a fresh reviewer over the branch, fix Critical/Important only, record Minors, rerun full tests.
- [ ] Append review results to the report; leave the branch unmerged for user acceptance.

# 阶段四：练习、图片作答与 AI 阅卷实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在既有 31 张表上完成练习会话、多尝试作答、图片答案附件、OCR/视觉识别、规则判分、AI 文字/图片判分与人工评分确认门禁，使 AI 判分只有经确认或人工改分后才进入正式成绩，并提供练习中心、答题页、图片面板和 AI 阅卷确认页面。

**Architecture:** 沿用现有分层：`app/services/` 负责练习会话、作答、附件、识别、判分与确认；`app/api/v1/` 只做输入输出和统一信封；`app/workers/` 执行识别与 AI 判分任务；`ai_services` 复用阶段三的 provider/model/绑定、Fernet 密钥、任务、用量和日志设施。作答历史、图片原始文件和评分历史均保留，不新增表或迁移。

**Tech Stack:** FastAPI、SQLAlchemy 2.1、SQLite/WAL、Pillow、既有 OCRService、httpx、原生 ES Modules、既有本地资源；不新增数据库表或 Alembic 迁移。

**Spec:** `docs/00-implementation-plan.md` 阶段四；`docs/01-database-schema.md` 14–17、28；`docs/02-api-schema.md` 5、6；`docs/03-frontend-pages-components.md` 2.8–2.11；`docs/04-feasibility-conflicts.md` C-02、C-09、C-16。

## Global Constraints

- 不新增/修改 31 张既有表的字段、约束或索引；不新增 Alembic 迁移；不改阶段三已有的 `question_versions`、`grading_results` 等结构语义。
- 题目候选严格过滤 `review_status='approved' AND status='active' AND deleted_at IS NULL`；不生成假题、不重复凑数，数量不足返回 409（40901）并报告可用数量。
- 作答历史不可覆盖：重新作答新增 `answer_records`，旧尝试保留；`question_version_id` 固定题目版本。
- 提交前不返回答案/解析/评分；AI 评分必须 `pending_confirmation`，确认或改分后才成为正式成绩；规则判分自动确认（D-GRADE-01）。
- 图片原图永不覆盖；多图按 `sort_order` 排序；上传/修改/删除只允许草稿；识别文本未确认不得进入评分；识别失败保留旧文本。
- 识别/判分必须通过既有 OpenAI-compatible 客户端、能力门禁、用途绑定、任务、用量与日志；视觉用途必须明确支持视觉，未知不视为支持；失败不得伪造评分或识别结果。
- 阶段四不实现阶段五的错题整理、间隔复习调度、考试、统计和试卷功能；`wrong`/`favorite` 练习模式只读取既有表中可用题目；确认/改分接口返回可扩展联动摘要，但不写阶段五数据。
- 所有 AI 任务使用既有 `text_grading`/`image_grading`/`image_recognition` 任务类型和 `max_attempts=1`；旧尝试不得覆盖新尝试；取消、租约、日志和 `AiTask` 状态沿用阶段三设施。
- 前端不放假按钮、假数据、假识别结果；所有 HTML 文本通过 DOM `textContent` 渲染；不把 AI 待确认分数显示为正式成绩。
- 复用现有设置（含 `security.image_max_file_mb`、`ocr.*`）；如确实需要新设置，先记录 ruling 并同步设置文档，不静默增加。
- 不修改根目录 `AGENT.md`/用户文件；不进入阶段五；完成后停在阶段四验收点。

## Review Focus

- **作答尝试与版本**：同一会话同一题重新作答时，新 `answer_records` 的 `attempt_no` 递增、旧记录 `is_latest=0`，旧历史不丢；提交后再提交/改答案必须拒绝；固定题目版本，题目后续编辑不能改变历史作答或评分。
- **识别确认门禁**：未确认 OCR/视觉文本不得进入规则或 AI 判分；重新识别不自动覆盖已确认文本；识别任务失败保留旧文本；用户确认后才写入 `answer_text`；附件和答案的识别状态同步可见。
- **评分确认门禁**：规则分自动 `confirmed` 仅对客观题；AI 分始终 `pending_confirmation`；确认/改分/驳回/重新判分只作用于当前结果；改分写 `grading_adjustments`；已确认结果不能重新判分/驳回；批量确认逐项独立失败，不伪造成功。
- **图片安全与持久化**：多图上传扩展名/魔数/大小/数量校验、原图与处理图分离、旋转/裁剪/压缩坐标和结果、排序/删除/重传、草稿限制、路径穿越防护、受控读取；提交后图片不可改。
- **会话并发与状态**：暂停/恢复/结束、提交与结束的草稿门禁、AI 任务取消/租约/旧任务、答案不泄漏、会话摘要只统计已确认成绩；AI 任务失败不改变为正式分数。

## 文件地图

**后端新增：** `app/services/practice_service.py`、`app/services/answer_service.py`、`app/services/attachment_service.py`、`app/services/grading_service.py`、`app/services/recognition_service.py`、`app/services/ai_grading_service.py`、`app/api/v1/practice.py`、`app/api/v1/answers.py`、`app/api/v1/grading.py`、`app/workers/answer_handlers.py`、`app/ai/grading_prompts.py`。

**后端修改：** `app/api/v1/__init__.py`、`app/workers/handlers.py`、`app/workers/ai_handlers.py`、`app/services/ai_task_service.py`（仅当任务序列化需要补充）、`app/services/question_service.py`（只增读取当前版本/题目快照的复用接口）。

**前端新增：** `frontend/js/pages/practice.js`、`practice-session.js`、`answer-images.js`、`grading.js`、`grading-detail.js`、`frontend/js/answer-ui.js`、`frontend/css/practice.css`、`frontend/css/grading.css`。

**前端修改：** `frontend/js/app.js`、`router.js`、`shell.js`、`index.html`、`frontend/js/api.js`（仅增加必要的上传/下载辅助）。

**测试新增：** `test_practice_api.py`、`test_answer_lifecycle.py`、`test_answer_images.py`、`test_recognition.py`、`test_ai_grading.py`、`test_grading_review.py`、`test_practice_frontend_static.py`、`test_grading_frontend_static.py`。

**文档：** `README.md`、`docs/00`、`docs/02`、`docs/03`、`docs/phase-reports/phase-4.md`、`docs/screenshots/phase4-*.png`、本计划。

---

### Task 1: 练习会话选择、快照与会话操作

**Files:**
- Create: `backend/app/services/practice_service.py`、`backend/app/api/v1/practice.py`
- Modify: `backend/app/api/v1/__init__.py`
- Test: `backend/tests/test_practice_api.py`

**Interfaces:**
- `create_session(session, *, mode, bank_id=None, category_ids=None, knowledge_point_ids=None, types=None, difficulties=None, count=20, question_ids=None, random_seed=None, title=None) -> PracticeSession`
- `serialize_session(session, practice_session, *, reveal=False) -> dict`
- Endpoints:
  - `POST /api/v1/practice/start` → 201 会话详情（不含答案/解析）
  - `GET /api/v1/practice/sessions`（session_type/status/from/to/分页）
  - `GET /api/v1/practice/sessions/{id}`
  - `POST /api/v1/practice/sessions/{id}/pause`
  - `POST /api/v1/practice/sessions/{id}/resume`
  - `POST /api/v1/practice/sessions/{id}/finish`（`{auto_submit?: false}`）
- 仅实现 `session_type='practice'` 的八种模式：sequential/random/knowledge/difficulty/type/wrong/favorite/custom；`review`/`exam` 留待阶段五，显式错误。
- `question_refs_json` 保存 `{question_id, question_version_id, version_no, score}`；`current_version_id` 和当前题目版本分值按阶段三版本数据解析。

- [ ] **Step 1: 写失败测试**

  `test_practice_api.py` 覆盖：随机/顺序/知识点/难度/题型/自定义选择；`custom` 去重与非法题目；候选过滤（pending/archived/deleted 不可选）；数量不足 409 + 可用数量；无答案/解析泄漏；顺序快照；暂停/恢复/结束；列表/详情/分页；非 practice 会话拒绝。

- [ ] **Step 2: 运行并确认失败**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_practice_api.py -q`
  Expected: 因缺失服务/路由而失败。

- [ ] **Step 3: 实现会话选择、题目快照与状态机**

  在 `practice_service.py` 实现上述接口；排序规则 sequential 按 bank/category/created_at/id，random 服务端洗牌并把顺序写入快照；缓存/快照冻结后题目后续编辑不影响会话。`pause`/`resume`/`finish` 按 `docs/02` 的权限与状态语义实现，`finish` 存在未提交草稿且 `auto_submit=false` 返回 409。会话摘要只按已确认结果汇总，阶段四没有待确认统计。

- [ ] **Step 4: 运行测试并提交**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_practice_api.py -q`
  Expected: PASS。
  Commit: `feat: add practice session selection and lifecycle`.

---

### Task 2: 作答记录、草稿、提交与规则判分

**Files:**
- Create: `backend/app/services/answer_service.py`
- Modify: `backend/app/api/v1/practice.py`（answer/submit 路由）
- Test: `backend/tests/test_answer_lifecycle.py`

**Interfaces:**
- `save_answer(session, practice_session, *, question_id, answer_mode, answer_text, answer_json, time_spent_ms) -> AnswerRecord`
- `submit_answers(session, practice_session, question_ids=None) -> dict`
- `rule_grade(question, answer_record) -> GradingResult`
- `GET /practice/sessions/{id}` 的题目项目含用户答案/草稿与识别状态；仅已提交 practice 题在 reveal 中包含解析、参考答案和当前评分。
- 规则判分：
  - 单选/判断：精确匹配；多选：集合一致才满分；
  - 填空：按空位（`;` 分隔答案数组）计算正确比例，得分为 `max_score * 正确空位数 / 空位数`；
  - 主观题（short_answer/calculation/comprehensive）：不产生规则评分，进入 AI 判分或待处理。
  - `method='rule'` 的结果立即 `confirmed`、`final_score=raw_score`（D-GRADE-01）。
- 草稿可修改；提交后不可修改；practice/review 再次作答创建新 `AnswerRecord`（`attempt_no+1`、旧 `is_latest=0`）；exam 提交后拒绝重新作答。

- [ ] **Step 1: 写失败测试**

  `test_answer_lifecycle.py` 覆盖：草稿自动保存/返回；各题型答案格式校验；提交后禁止编辑；客观题规则分自动确认；填空部分分；主观题不产生假规则分；重复提交 409；再次作答保留旧记录并递增 attempt；`is_latest` 唯一性；未提交题目不 reveal；已提交 reveal 含评分；考试会话限制。

- [ ] **Step 2: 运行并确认失败**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_answer_lifecycle.py -q`
  Expected: FAIL。

- [ ] **Step 3: 实现草稿、提交与规则判分**

  `answer_service.py` 负责状态机、题目版本解析、答案格式校验、规则判分和提交汇总；`POST /answer` 返回 `{answer_record_id, attempt_no, status:"draft"}`；`POST /submit` 返回 `results`（规则题 graded/confirmed；主观题 submitted/pending）。没有答案的题不出现在提交列表。不要把未确认 AI 分写入正式成绩字段。

- [ ] **Step 4: 运行测试并提交**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_answer_lifecycle.py -q`
  Expected: PASS。
  Commit: `feat: add answer drafting, submission and rule grading`.

---

### Task 3: 多图答案附件、排序、处理与受控读取

**Files:**
- Create: `backend/app/services/attachment_service.py`
- Modify: `backend/app/api/v1/answers.py`（新建；附件/处理/文件路由）、`backend/app/api/v1/__init__.py`
- Test: `backend/tests/test_answer_images.py`

**Interfaces:**
- `POST /answers/{id}/attachments`（multipart `files` 多个）→ 201 附件列表
- `PUT /answers/{id}/attachments/{attachment_id}`（rotation_degrees/crop/compress）→ 元数据
- `DELETE /answers/{id}/attachments/{attachment_id}`（草稿）
- `PUT /answers/{id}/attachments/reorder`（`attachment_ids`）
- `GET /answers/{id}/attachments/{attachment_id}/file?variant=original|processed`
- 原图存 `settings.answers_dir/<answer_record_id>/<uuid>.<ext>`，处理图独立路径；原始文件永不覆盖；处理图可重建。
- `GET /answers/{id}` 返回答案、附件（排序、状态）、识别、当前评分、调整历史。
- 限制使用 `security.image_max_file_mb`、允许图片扩展名和文件魔数；路径解析使用服务器生成路径，拒绝穿越。

- [ ] **Step 1: 写失败测试**

  `test_answer_images.py` 覆盖：多图上传与顺序；非法扩展名/魔数/大小/空文件；草稿才可上传/改/删/排序；旋转 90°、裁剪、压缩生成 processed 且 original 保留；文件端点 original/processed 与路径安全；排序持久化；逻辑删除；提交后 409；非答案归属 404；附件数量/多图；图片元数据（尺寸/哈希）。

- [ ] **Step 2: 运行并确认失败**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_answer_images.py -q`
  Expected: FAIL。

- [ ] **Step 3: 实现附件服务与 API**

  用 Pillow 校验和解码、生成 processed；裁剪坐标为原图坐标系，旋转写入 `rotation_degrees`，压缩写 `compress_json`；`sort_order` 稳定；删除只逻辑删除；`GET /answers/{id}` 输出附件列表。所有附件操作检查答案草稿状态和所有权。

- [ ] **Step 4: 运行测试并提交**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_answer_images.py -q`
  Expected: PASS。
  Commit: `feat: add answer image attachments and processing`.

---

### Task 4: OCR/视觉识别与确认

**Files:**
- Create: `backend/app/services/recognition_service.py`、`backend/app/workers/answer_handlers.py`
- Modify: `backend/app/workers/handlers.py`（注册 `image_recognition`）、`app/api/v1/answers.py`（识别/确认路由）
- Test: `backend/tests/test_recognition.py`

**Interfaces:**
- `POST /answers/{id}/recognize` `{attachment_ids?, method: auto|ocr|vision}` → 202 `{task_id}`；`auto` 先本地 OCR，OCR 不可用且绑定了视觉模型才用视觉 AI，并记录实际方式。
- `POST /answers/{id}/recognition/confirm` `{text}` → 保存 `answer_text` 与 `recognition_status='confirmed'`。
- Worker 写 `recognized_text`、各附件 `ocr_text`/置信度/来源，不覆盖用户确认正文；任务失败保留旧文本与原因。
- 视觉识别必须 `image_recognition` 用途且 `vision.supported=true`，否则 40905；识别文本未确认不得进入评分。
- 识别仅草稿阶段允许；重新识别不自动覆盖已确认文本。

- [ ] **Step 1: 写失败测试**

  `test_recognition.py` 覆盖：OCR 识别真实图片文本；视觉 AI 识别；未绑定/视觉不支持的 40905；识别任务状态/日志/失败保留旧文本；确认前 `answer_text` 不变；确认后写入；重新识别不自动覆盖确认文本；只允许草稿；附件顺序/多图文本合并；任务取消/旧任务不覆盖；确认不存在的答案 404。

- [ ] **Step 2: 运行并确认失败**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_recognition.py -q`
  Expected: FAIL。

- [ ] **Step 3: 实现识别任务与确认接口**

  `recognition_service.py` 创建 `BackgroundTask` + `AiTask`（视觉方式）；`answer_handlers.py` 的 `handle_image_recognition` 复用 `OCRService`，视觉调用复用 OpenAI 客户端/图片消息；注册 `image_recognition`。任务写附件状态与文本、记录日志；`recognition/confirm` 校验文本非空并更新答案。

- [ ] **Step 4: 运行测试并提交**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_recognition.py -q`
  Expected: PASS。
  Commit: `feat: add answer image recognition and confirmation`.

---

### Task 5: AI 文字/图片判分任务

**Files:**
- Create: `backend/app/services/ai_grading_service.py`、`backend/app/ai/grading_prompts.py`
- Modify: `backend/app/workers/ai_handlers.py`（注册 `text_grading`、`image_grading`）、`app/api/v1/answers.py`（grade 路由）、`app/services/answer_service.py`（提交主观题时创建 AI 判分任务）
- Test: `backend/tests/test_ai_grading.py`

**Interfaces:**
- `submit` 对主观题创建 `AiTask` + `BackgroundTask`，任务类型 `text_grading` 或 `image_grading`；`POST /answers/{id}/grade` 触发/重新判分，返回 200/202。
- AI 输出 JSON：`raw_score`、`max_score`、`scoring_points`、`reason`、`loss_reason`、`reference_answer`、`suggestions`、`confidence`；严格校验分值范围/结构，缺字段失败不写正式分。
- 评分结果 `method='ai'`、`status='pending_confirmation'`、`final_score=NULL`；记录 provider/model/ai_task；旧结果在重新判分时 `is_current=0`、`superseded`。
- `force=true` 仅允许 `pending_confirmation`/`rejected`；`confirmed` 重新判分返回 409（40904）。
- 失败/无绑定/模型无结构化能力时按阶段三能力门禁明确错误；不得伪造评分。

- [ ] **Step 1: 写失败测试**

  `test_ai_grading.py` 使用 `fake_openai.py` 覆盖：文字主观题成功 → pending；图片主观题带图片成功；非法/缺字段 JSON → 任务失败、无评分；分值越界/建议/置信度缺失；无用途绑定 40905；已确认 force 重新判分 409；重判生成新 `grading_results`（attempt_no+1，旧 superseded）；用量/日志/AI 任务状态；`answer` 状态/grading_failed；任务取消/旧任务不覆盖。

- [ ] **Step 2: 运行并确认失败**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_ai_grading.py -q`
  Expected: FAIL。

- [ ] **Step 3: 实现判分提示词、任务与结果持久化**

  `grading_prompts.py` 构造题目/版本、参考答案、评分标准、已确认文本和图片（vision 支持时）消息；`ai_grading_service.py` 选择 `text_grading`/`image_grading` 用途与绑定、创建任务、记录用量；`ai_handlers.py` 解析并校验 JSON、创建 `GradingResult`、更新答案状态；`force` 只对允许状态执行并保留历史。

- [ ] **Step 4: 运行测试并提交**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_ai_grading.py -q`
  Expected: PASS。
  Commit: `feat: add AI text and image grading tasks`.

---

### Task 6: 阅卷列表、详情、确认、改分、驳回与重新判分

**Files:**
- Create: `backend/app/services/grading_service.py`、`backend/app/api/v1/grading.py`
- Modify: `backend/app/api/v1/__init__.py`、`backend/app/api/v1/answers.py`（`GET /answers/{id}` 评分/调整历史）
- Test: `backend/tests/test_grading_review.py`

**Interfaces:**
- `GET /grades` 过滤 `session_id`/`question_id`/`answer_record_id`/`status`/`method`/`from`/`to`，分页；默认全部、创建时间倒序。
- `GET /grading/{id}` 返回原始分、满分、评分点、理由、失分、参考答案、建议、置信度、模型、调整历史、题目与作答。
- `POST /grading/{id}/confirm`（仅 pending）；`adjust`（pending/confirmed/rejected，分数范围、reason 必填）；`reject`（仅 pending，reason 必填）；`regrade`（仅 pending/rejected，202，新结果）；`POST /grading/batch-confirm`（逐项独立结果）。
- 确认：`final_score=raw_score`、`confirmed`、`confirmed_at`；改分：写 `grading_adjustments`、`before_score`（confirmed 取 final，否则 raw）、更新 final、状态 confirmed；驳回：final_score=NULL、rejected_at/reject_reason；确认后不允许 regrade/reject。
- 阶段四不写错题/复习/统计；响应保留 `linked` 摘要字段，阶段五再接。

- [ ] **Step 1: 写失败测试**

  `test_grading_review.py` 覆盖：列表筛选/分页；详情字段；确认只有 pending；确认后记 confirmed_at；改分 pending/confirmed/rejected 的 before_score 与审计；拒绝空原因/越界分数；驳回原因与 final NULL；驳回归档后可改分/重判；重判新 attempt 旧 superseded；已确认重判/驳回 409；批量确认部分失败独立；不存在/非当前结果 404/409；不写阶段五数据。

- [ ] **Step 2: 运行并确认失败**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_grading_review.py -q`
  Expected: FAIL。

- [ ] **Step 3: 实现评分服务与路由**

  `grading_service.py` 封装状态转换、审计、批量处理和并发/当前结果事务；`grading.py` 暴露上述路由；确认/改分返回评分详情与 `linked` 摘要；批量确认每个 id 独立提交并返回 `succeeded`/`failed`。不要写 `wrong_questions`/`review_records`/统计缓存（阶段五）。

- [ ] **Step 4: 运行测试并提交**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_grading_review.py -q`
  Expected: PASS。
  Commit: `feat: add grading review and confirmation API`.

---

### Task 7: 前端练习中心与答题页

**Files:**
- Create: `frontend/js/pages/practice.js`、`frontend/js/pages/practice-session.js`、`frontend/js/answer-ui.js`、`frontend/css/practice.css`
- Modify: `frontend/js/app.js`、`router.js`、`shell.js`、`index.html`
- Test: `backend/tests/test_practice_frontend_static.py`

**Interfaces:**
- `/practice`：八种模式入口、筛选、可用数量/禁用原因、进行中/暂停/已结束会话列表、继续/查看。
- `/practice/sessions/:id`：题目输入（七种题型、KaTeX 渲染）、题号导航、草稿防抖自动保存、提交、暂停/恢复/结束、真实进度、会话恢复、结果摘要（已确认与待确认分开，正确率只算已确认）；提交后明确展示 AI 待确认与前往阅卷链接，未确认不计正式成绩。
- 图片入口指向 `/answers/:answerId/images` 或内嵌面板。

- [ ] **Step 1: 写静态/行为测试**

  覆盖：路由与导航存在；八种模式；`innerHTML` 不使用；无假按钮；草稿保存调用 answer 接口；提交/暂停/恢复/结束调用真实接口；默认不展示未提交答案；AI 待确认不显示为正式分数；空/不足题禁用；移动端断点与错误提示。

- [ ] **Step 2: 运行并确认失败**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_practice_frontend_static.py -q`
  Expected: FAIL。

- [ ] **Step 3: 实现练习中心与答题页**

  使用真实 `/practice`/session/answer 接口；`answer-ui.js` 负责题型输入、KaTeX/文本渲染和答案格式；草稿保存防抖并显示“保存中/已保存”；提交后仅从接口 reveal 展示解析和评分；AI 待确认链接到 `/grading`。导航加入练习分组，移动端按现有 shell 规则适配。

- [ ] **Step 4: 运行测试并提交**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_practice_frontend_static.py -q`
  Expected: PASS。
  Commit: `feat: add practice center and answer page frontend`.

---

### Task 8: 前端图片面板与 AI 阅卷确认页

**Files:**
- Create: `frontend/js/pages/answer-images.js`、`frontend/js/pages/grading.js`、`frontend/js/pages/grading-detail.js`、`frontend/css/grading.css`
- Modify: `frontend/js/app.js`、`router.js`、`index.html`、`frontend/js/api.js`（仅上传辅助）
- Test: `backend/tests/test_grading_frontend_static.py`

**Interfaces:**
- `/answers/:answerId/images`：多图上传/排序/删除/重传、旋转/裁剪/压缩、OCR/视觉识别、逐图文本与整体文本编辑确认、失败保留旧文本、原图/处理图读取、草稿限制。
- `/grading`：默认待确认队列，已确认/驳回/全部筛选，题目/方式/AI 分数/置信度/模型/时间，会话/题型/状态筛选。
- `/grading/:id`：题目、答案文字/缩略图放大、参考答案、评分点、理由、失分、建议、置信度、模型、调整历史；确认、改分（必填原因且展示前后分）、驳回（必填原因）、重新判分、批量确认逐项结果；已确认隐藏重判/驳回；阶段四不显示阶段五联动结果。

- [ ] **Step 1: 写静态/行为测试**

  覆盖：路由/导航；多图上传和真实附件接口；识别确认不预填为已确认；未确认文本不用于评分提示；确认/改分/驳回/重判/批量确认路径与必填原因；已确认禁重判/驳回；`innerHTML` 不使用；无假数据/假按钮；AI 待确认强调色而非正式分；错误/空态/移动端布局。

- [ ] **Step 2: 运行并确认失败**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_grading_frontend_static.py -q`
  Expected: FAIL。

- [ ] **Step 3: 实现图片面板与阅卷页面**

  使用真实附件、识别、确认和 grading 接口；图片预览只通过受控文件端点；裁剪/旋转/压缩由后端处理；评分操作刷新当前详情并显示调整历史；批量确认逐项展示成功/失败；已确认分数明确标为正式，待确认不进入正式统计。加入导航分组与移动端样式。

- [ ] **Step 4: 运行测试并提交**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests/test_grading_frontend_static.py -q`
  Expected: PASS。
  Commit: `feat: add answer images and grading review frontend`.

---

### Task 9: 文档、阶段报告、真实浏览器验证与最终审查

**Files:**
- Create: `docs/phase-reports/phase-4.md`
- Modify: `README.md`、`docs/00`、`docs/02`、`docs/03`、必要的 `docs/01`
- Test: 全量测试、迁移检查、真实浏览器截图，fresh reviewer

- [ ] **Step 1: 运行全量测试与迁移检查**

  Run: `.\.venv\Scripts\python.exe -m pytest backend/tests -q`
  Expected: 全部通过；临时数据目录 `alembic upgrade head` / `alembic check` 无新升级操作，31 张业务表不变。

- [ ] **Step 2: 真实浏览器验证（AI 使用本地假服务，明确记录）**

  通过界面完成：创建题库/题目 → 开始练习 → 草稿保存 → 主观题提交 → AI 待确认 → 确认/改分/驳回/重判 → 结果摘要；图片多图上传/处理/识别/确认/视觉判分；验证未确认文本不计分、已确认才进入正式成绩、浏览器控制台无错误；截取 `/practice`、`/practice/sessions/:id`、图片面板、`/grading`、`/grading/:id` 的深浅主题截图。

- [ ] **Step 3: 更新文档与阶段报告**

  `README` 当前进度与测试数；`docs/00` 状态；`docs/02` 阶段四实现差异；`docs/03` 页面状态；`docs/phase-reports/phase-4.md` 记录测试、迁移、浏览器、限制和截图。

- [ ] **Step 4: 独立整分支审查**

  由 fresh reviewer 审查 `main..HEAD`；只修复 Critical/Important，Minor 记录；修复后重跑全量测试并在报告记录。不得合并 `phase-4-practice-grading` 到 `main`，不得开始阶段五。

---

**执行方式：** 任务 1–6 有严格接口依赖，任务 7–8 依赖 1–6 的真实 API；建议 **Native** 连续执行，最后单独 fresh reviewer 审查整分支。若选择 Subagent-driven，每个任务需复制本任务的文件/接口/测试契约给实现者与审查者。

# AQB Next Phase 5 实施计划：学习业务

> 状态：**已完成**（2027-01-02）。实现、真实引擎/假 AI HTTP 取证、Tauri 截图、全量门禁与独立整分支审查见 [PHASE_5_REPORT.md](PHASE_5_REPORT.md)。

> **For agentic workers:** REQUIRED SUB-SKILL: Use `executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking. 本计划采用会话内 native 执行 + 结束前独立整分支审查；每个任务先写/更新测试并验证失败，再实现、跑绿并提交。

**Goal:** 按批准的 [PHASE_5_DESIGN.md](PHASE_5_DESIGN.md) 交付本地优先的练习、作答、图片识别/评分、阅卷、错题、收藏、SM-2 复习、考试、统计及对应 HTTP/Tauri/Web 页面。

**Architecture:** `aqb-domain` 放纯学习规则（选择、题目作答校验、规则判分、SM-2、统计正确性、考试状态）；`aqb-application` 放端口、DTO、错误、用例编排和 AI 路由；`aqb-infrastructure` 用 SQLite 事务实现仓储、正式派生重算、文件/图片/OCR 适配和 job 终态同步；`aqb-api`/Tauri 只做薄适配；Web 通过统一 `AqbClient`。正式动作在单事务内写主记录、追加不可变事件并重算派生状态；AI/OCR 异步 job 只产生建议或识别文本。

**Tech Stack:** Rust 1.94+ / SQLx SQLite / Axum / Tauri 2 / React 19 / TypeScript / Vite / Base Nova / TanStack Query / TanStack Table / React Hook Form / Zod / Recharts / Sonner / `chrono` + `chrono-tz` / `caseless` / `image` / Tesseract / reqwest (rustls)。

**Spec:** [PHASE_5_DESIGN.md](PHASE_5_DESIGN.md)（已批准）；[DOMAIN_SPECIFICATION.md](DOMAIN_SPECIFICATION.md) §2.4/2.5/3.5–3.7/4/5.1–5.7/6.2/9；`AGENT_EXECUTION.md` §8/9/10/11/18；[PHASE_4_REPORT.md](PHASE_4_REPORT.md) 延期项。

## Global Constraints

- 旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/`、旧 README/旧 docs 不修改、不删除；`AGENT_EXECUTION.md` 保持未跟踪且不修改。
- Domain 不依赖 SQLx/Axum/Tauri；Application 不依赖 HTTP/Tauri；API/Tauri 只调用 Application；桌面与服务器共用业务规则。
- 迁移只增不改；Phase 5 唯一新增 Migration 6；不重建既有表；调试/验证使用隔离 `/tmp` 数据根。
- 时间存储 UTC 毫秒；统计/复习日期查询为 `YYYY-MM-DD`；SM-2 `due_at` 用 UTC 毫秒，`stats.timezone` 只用于日界。分数 round 到 6 位。
- 正式成绩只来自 `current + confirmed`；AI 评分永不自动确认；AI 失败/取消产生 failed 记录并可人工改分；禁止伪造成功。
- 题目/考试/练习历史快照不可被后续编辑改变；未揭晓时 API 必须裁剪答案/解析/分数。
- 所有正式写事务使用立即写锁；禁止在数据库事务内执行 AI/OCR/图片处理/文件写；job 结果写入必须带 job fence。
- 幂等键通过 HTTP `Idempotency-Key` 和 Tauri 可选参数；回放必须在可变状态校验之前；批次确认逐项独立事务。
- 不新增 `jobs.kind`；复用 `text_grading`/`image_recognition`/`image_grading`；考试超时用共享 bootstrap 的 runtime sweeper。
- 本阶段不实现 SSE/OpenAPI/异步导入导出/备份恢复/LAN/完整设置；Web 用轮询。
- 不自动 push/merge；合并 `main` 等待用户明确确认；每任务结束提交。
- 现有 `AGENT_EXECUTION.md` 不修改；最终阶段报告按 AGENT §18 十节。

## Review Focus

以下五类“规格隐含但最容易破坏用户结果”的输入/状态必须在对应任务里有自动化测试：

1. **空草稿与作答模式**：图片/混合空草稿不能被提交/结束卡死；有图但缺结构化答案的客观题在手动提交必须整体拒绝，但超时自动交卷必须按 0 分完成。
2. **掌握/暂停/考试纳入的改分重算**：人工掌握不能被正确答案或普通改分误清除；改分变未满分必须清除；暂停期间保留 SM-2 与人工掌握；`review.include_exams` 不追溯改写已有调度/事件；到期包含 mastered。
3. **AI 进行中与失败**：queued/grading 不创建无 raw 的 pending 记录；提交/重判/识别取消或旧 job 晚到不得覆盖新 attempt；job 成功、永久失败、取消、重试耗尽、lease 回收、handler 缺失各只落一次结果；无 AI/无视觉必须 failed 而不伪装成功。
4. **考试超时/揭晓/快照**：手动与超时提交的门禁差异；自动交卷开关；多个 in_progress；全部当前 confirmed 才 confirmed；确认前任何 attempt/answer API 不泄露分数/答案/解析；题目编辑后历史题面不变。
5. **幂等与统计缓存**：同 key 同 body 回放、同 key 不同 body 409、并发提交/确认/考试开始/超时扫描只生效一次；统计按每会话每题最新确认答案，改分/新确认导致日期迁移时旧日期也要重算；时区/阈值变化必须全量重建，失败后不返回旧口径。

---

## File Map

- Migration：`migrations/20270101000006_phase5_learning.sql`。
- Domain：`crates/aqb-domain/src/learning/{mod,model,selection,answer,review,stats,exams}.rs`；修改 `lib.rs`、`ai.rs`。
- Application：`crates/aqb-application/src/learning/{mod,dto,error,repository,service,clock,jobs,images,settings}.rs`；修改 `lib.rs`、`ai/{client,prompt,service}.rs`。
- Infrastructure：`crates/aqb-infrastructure/src/learning/{mod,repository,derive,images,ocr,jobs}.rs`；修改 `bootstrap.rs`、`files.rs`、`paths.rs`、`repositories/jobs.rs`、`lib.rs`。
- API：`crates/aqb-api/src/learning.rs`（或目录）和 `lib.rs`；错误 envelope 的 `data`。
- Tauri：`apps/desktop/src-tauri/src/commands_learning.rs` 和 `lib.rs`。
- Web：`apps/web/src/lib/contracts/learning.ts`、`exams.ts`、`statistics.ts`、`settings.ts`；`api-contract.ts`、`http-client.ts`、`tauri-client.ts`、`test/mock-client.ts`；`features/practice/`、`grading/`、`mistakes/`、`favorites/`、`reviews/`、`exams/`、`statistics/`；修改 `settings/`、`ai/`、`dashboard/`、`questions/question-detail-page.tsx`、`app/App.tsx`、`nav-config.ts`、`routes.test.tsx`。
- Tests：domain 单测 + `crates/aqb-infrastructure/tests/phase5_*.rs` + API/Tauri 契约 + Web Vitest。
- Docs：`docs/PHASE_5_REPORT.md`、`NEXT_README.md`、`docs/screenshots/phase5-*.png`；更新本计划和设计状态。

---

### Task 1: Migration 6 与学习域模型

**Files:**
- Create: `migrations/20270101000006_phase5_learning.sql`
- Create: `crates/aqb-domain/src/learning/mod.rs`, `model.rs`
- Modify: `crates/aqb-domain/src/lib.rs`
- Test: `crates/aqb-domain/src/learning/model.rs` 内单测；`crates/aqb-infrastructure/tests/phase5_migration.rs`

**Interfaces:**
- Produces 枚举：`SessionType`、`SessionStatus`、`PracticeMode`、`SessionMode`、`SubmissionStatus`、`AnswerMode`、`AnswerGradingStatus`、`RecognitionStatus`、`RecognitionSource`、`GradingMethod`、`GradingStatus`、`ReviewStatus`、`ExamStatus`、`ExamAssemblyMode`、`ExamAttemptStatus`、`ExamSubmitReason`，均实现 `as_str`/`parse`/serde。
- 迁移产出设计 §6 的列、表、索引、触发器、设置种子。

- [x] **Step 1: Write failing tests**
  - 新库跑完迁移到 version 6，`learning_events`/`request_idempotency`/`learning_stats_state` 存在；四个设置种子存在且值正确；`practice_answers.grading_job_id`、`review_schedules.manual_mastered`、`learning_daily_stats.attempt_count` 等列存在；对 `review_events`/`learning_events`/`grading_adjustments` 的 UPDATE/DELETE 被触发器拒绝；新库 FK check 为零。
  - 枚举每个字符串可 round-trip；非法值返回 None；非法状态名测试。
- [x] **Step 2: Run tests to verify failure**
  - 运行 `cargo test -p aqb-domain -p aqb-infrastructure --test phase5_migration`（新测试名未定义时失败）。
- [x] **Step 3: Implement migration and enums**
  - 按设计 §6 原样建立新表、列、检查、索引和触发器；设置用 `INSERT OR IGNORE`；不修改既有表结构。
  - `model.rs` 定义枚举与基础新实体；`mod.rs` 导出。
- [x] **Step 4: Run tests to verify pass**
  - 运行同一命令，全绿。
- [x] **Step 5: Commit**
  - `git add migrations/20270101000006_phase5_learning.sql crates/aqb-domain/src crates/aqb-infrastructure/tests/phase5_migration.rs && git commit -m "feat: add phase 5 learning schema and domain model"`

### Task 2: 题目选择、预览与确定性随机

**Files:**
- Create: `crates/aqb-domain/src/learning/selection.rs`
- Test: 同文件 `#[cfg(test)]` 单测。

**Interfaces:**
- `QuestionCandidate { id, bank_id, category_id, category_sort_order, created_at, question_type, difficulty, default_score, knowledge_point_ids, is_favorite, is_wrong_unmastered }`
- `SelectionRequest { mode, bank_id, category_ids, knowledge_point_ids, types, difficulties, count, question_ids, random_seed }`
- `SelectionOutcome { valid, available, selected: Vec<QuestionCandidate>, missing_question_ids, shortage, random_seed }`
- `select_questions(request, candidates) -> SelectionOutcome`；`SeededRng`；`generated_seed()` 由上层提供/生成（0..2^53−1）。

- [x] **Step 1: Write failing tests**
  - 八模式各自过滤（含 wrong=mastered 0、favorite、knowledge/type/difficulty、分类子树由上层传入）；非 custom 不足返回 valid=false 且 `available/requested` 准确；custom 顺序保持、去重保序、忽略 count、缺失 ID 列出；顺序模式按 bank/category/created/id；random 同 seed 完全一致、不同 seed 不同；非 random 不改序；边界 count。
- [x] **Step 2: Run tests to verify failure**
  - `cargo test -p aqb-domain learning::selection`
- [x] **Step 3: Implement**
  - `splitmix64` + Fisher–Yates；`select_questions` 不修改输入；custom 在请求顺序下校验；random 只有该模式洗牌。
- [x] **Step 4: Run pass** — 同一命令全绿。
- [x] **Step 5: Commit** — `feat: add learning question selection`.

### Task 3: 作答校验、规则判分与统计正确性

**Files:**
- Create: `crates/aqb-domain/src/learning/answer.rs`, `stats.rs`
- Modify: `crates/aqb-domain/Cargo.toml`（`caseless`）
- Test: 同文件单测。

**Interfaces:**
- `validate_draft(snapshot: &QuestionVersionSnapshot, mode, text: Option<&str>, json: Option<&Value>) -> Result<(), ValidationError>`
- `is_empty_answer(json, text, active_attachment_count) -> bool`
- `validate_submission(snapshot, mode, text, json, active_attachment_count) -> Result<(), ValidationError>`
- `rule_grade(snapshot, answer_json: Option<&Value>, max_score) -> Result<f64, RuleUnavailable>`
- `is_correct(question_type, final_score, max_score, threshold) -> bool`
- `normalize_text` 使用 trim + `caseless::default_case_fold_str`。

- [x] **Step 1: Tests**
  - 各题型合法/非法结构；文本/图片/混合草稿；空草稿定义；提交校验（客观图缺结构化、主观无文本/附件）；规则判分（单选/多选/判断/填空逐空部分分、缺失/多余空、非法标准答案、用户缺失 0、空 max 错误）；正确性阈值/客观满分/主观阈值边界。
- [x] **Step 2: Run failure** — `cargo test -p aqb-domain learning::answer learning::stats`
- [x] **Step 3: Implement** — 按设计 §7.4/7.5/11.1 的精确公式；标准答案只读快照 `answer_json`；错误不静默。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add learning answer rules and statistics correctness`.

### Task 4: SM-2、ReviewEvent 规则与考试状态计算

**Files:**
- Create: `crates/aqb-domain/src/learning/review.rs`, `exams.rs`
- Test: 同文件单测。

**Interfaces:**
- `ReviewState { interval_days, ease_factor, repetitions, lapses, mastery_level, status, manual_mastered }`
- `quality_for_ratio(ratio) -> i64`；`schedule_review(state: Option<ReviewState>, quality, at) -> ReviewResult`；`recompute_review(inputs: &[ReviewInput], paused, manual_mastered, at) -> ReviewResult`（按 confirmed_at 升序；`ReviewInput { quality, confirmed_at, review_eligible }`）。
- `reconcile_exam(raw_sum, confirmed_sum, confirmed_count, question_count, had_confirmed_at) -> ExamReconcile`（all confirmed 才 confirmed；不回落；ready/raw/confirmed 规则）。

- [x] **Step 1: Tests**
  - q 映射 0.9/0.75/0.5/0.25 边界；首次 q=5 interval=1、ease=2.6；前两次 reps 1/6；第三次用新 ease；q<3 lapse/reps reset；暂停保持；人工掌握覆盖；重放保留 confirmed_at；`include_exams` 过滤；考试全 confirmed 才 confirmed，adjust 后保持，rejected/failed 保持 submitted，raw/confirmed 求和。
- [x] **Step 2: Run failure** — `cargo test -p aqb-domain learning::review learning::exams`
- [x] **Step 3: Implement** — 公式和状态按设计 §9.3/10.6。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add SM-2 and exam reconciliation rules`.

### Task 5: AI 新用途、多模态消息、Prompt 与绑定

**Files:**
- Modify: `crates/aqb-domain/src/ai.rs`（新增 `TextGrading`/`ImageRecognition`/`ImageGrading`）
- Modify: `crates/aqb-application/src/ai/client.rs`（图片输入）、`prompt.rs`（三个新 prompt）、`service.rs`（known bindings/用量记录）
- Modify: `crates/aqb-ai/src/{client,prompt}.rs`
- Modify: `crates/aqb-domain/src/lib.rs`（导出）
- Test: `crates/aqb-ai/tests/ai_client.rs`、application/domain 相关单测。

**Interfaces:**
- `AiImagePart { media_type, data_base64 }`；`AiMessage { role, content, images: Vec<AiImagePart> }`（无图时仍发字符串）。
- `AiPromptBuilder::{text_grading_messages, image_grading_messages, image_recognition_messages}` 及对应输入结构。
- `AiService::record_usage_for_entity(connection, request_type, related_entity_type, related_entity_id, attempts)`；绑定已知列表包含 5 用途。
- Fake AI 测试服务支持 JSON/视觉/usage。

- [x] **Step 1: Tests**
  - 新用途 parse/as_str、绑定列表/清理包含新用途；含图消息序列化成 OpenAI content 数组，纯文本仍是字符串；prompt 输出含题目/答案/评分要求且不含本地路径/密钥；usage 记录用途/实体；模型视觉能力 gate 测试。
- [x] **Step 2: Run failure** — `cargo test -p aqb-domain -p aqb-application -p aqb-ai`
- [x] **Step 3: Implement** — 复用 Phase 4 的 provider/能力/probe；不新增 Provider 类型。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add AI grading and recognition purposes`.

### Task 6: 练习核心、会话生命周期、幂等与规则提交

**Files:**
- Create: `crates/aqb-application/src/learning/{mod,dto,error,repository,service,clock}.rs`
- Create: `crates/aqb-infrastructure/src/learning/{mod,repository}.rs`
- Modify: application/infrastructure `lib.rs`、`Application` 装配、workspace deps（`chrono`/`chrono-tz` 按需）
- Test: `crates/aqb-infrastructure/tests/phase5_practice.rs`

**Interfaces:**
- `LearningRepository`：候选、会话、答案查询；`create_session_with_idempotency`、`commit_practice_submission`、`pause/resume/finish`；请求幂等记录。
- `LearningService::{preview_practice, create_practice, list_sessions, get_session, save_answer, submit_practice, pause_session, resume_session, finish_session}`。
- `Clock` 可注入；`LearningError` 可携带 `data: Option<Value>`。
- 幂等 scope：`practice.create`/`practice.submit:<session_id>`。

- [x] **Step 1: Tests**
  - 预览=创建选择；固定 refs 版本/分值；创建、重复 key 回放、同 key 异 body 409；保存/整体覆盖/新 attempt；rule 提交产生 confirmed；重复提交无重复；空草稿忽略；有图缺结构化拒绝；主观无 AI 生成 failed；暂停/恢复/结束计时；结束有非空草稿必须 auto_submit；考试会话拒绝练习生命周期；截断/不存在/冲突错误码。
- [x] **Step 2: Run failure** — `cargo test -p aqb-infrastructure --test phase5_practice`
- [x] **Step 3: Implement**
  - 按设计 §7/§8.1 的事务命令；AI 路由先落最简失败路径（Task 8 接入绑定/job）；领域纯函数不复制进 SQL。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add phase 5 practice core`.

### Task 7: 答案图片、处理、OCR 与识别任务

**Files:**
- Modify: `crates/aqb-infrastructure/src/{files,paths,lib}.rs`（Answers 区）
- Create: application `learning/images.rs`、infrastructure `learning/{images,ocr,jobs}.rs`
- Modify: `aqb-application/src/learning/{repository,service}.rs`
- Test: `crates/aqb-infrastructure/tests/phase5_images.rs`

**Interfaces:**
- 端口 `AnswerFileStore`（保存/读取/解析 Answers）、`AnswerImageProcessor`（校验/裁剪/旋转/压缩/降采样）、`ImageOcr`（能力/识别/语言/超时）。
- 服务：上传、处理、排序、删除、内容、触发识别、确认识别。
- `ImageRecognitionHandler` job；终态失败同步标记答案/附件 failed。

- [x] **Step 1: Tests**
  - 新真实图片魔数/解码；不支持格式/超大/超数量/超总字节；裁剪/旋转/压缩结果尺寸；原始/处理图读取；排序必须覆盖全部；软删除；内容不泄露路径；OCR fake 成功/空/失败/视觉兜底；识别不写 answer_text；确认写文本；提交时 pending 识别收束；晚到 handler 不写已提交答案；job 终态同步。
- [x] **Step 2: Run failure** — `cargo test -p aqb-infrastructure --test phase5_images`
- [x] **Step 3: Implement** — 提取/复用 Phase 4 Tesseract 调用，不复制命令拼装；图片文件写失败清理；处理从原图开始保证幂等。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add answer images and recognition`.

### Task 8: 阅卷、AI 评分 job、失败同步与正式派生

**Files:**
- Create: application `learning/jobs.rs`、infrastructure `learning/{derive,jobs}.rs`
- Modify: application `learning/{repository,service}.rs`、infrastructure `repositories/jobs.rs`（终态同步）
- Modify: AI routing in `commit_practice_submission` and add grading queries/actions
- Test: `crates/aqb-infrastructure/tests/phase5_grading.rs`

**Interfaces:**
- `LearningService`：评分列表（含 queued/grading 条目）、详情、confirm/adjust/reject/regrade/batch-confirm。
- `TextGradingHandler`、`ImageGradingHandler`；job payload 保存 answer/attempt/max/model/purpose；成功落 pending，终态同步落 failed。
- `derive::recompute_grading_effects(tx, question_id, session_id, exam_id, now)`：错题、复习、考试、统计的同步重算框架。

- [x] **Step 1: Tests**
  - AI 成功落 pending 且 answer 状态正确；confirm 转正式；adjust 写调整/事件/改分冲突；reject 清 final/保留 raw；regrade supersede + 新 job + 拒绝 confirmed；批量部分成功；无绑定/视觉失败 failed；job 取消/重试耗尽/lease 回收/缺失 handler 终态只落一次；重复 job 不重复记录；晚到 job 不覆盖新 attempt/确认；评分列表进行中条目与详情；同 key 回放/异 body；并发 confirm 只有一个成功；错题/复习在改分后的初始派生。
- [x] **Step 2: Run failure** — `cargo test -p aqb-infrastructure --test phase5_grading`
- [x] **Step 3: Implement** — AI 评分 raw 校验严格；不使用截断/默认分；job fence/唯一 job_id/answer.grading_job_id；失败码安全；Task 8 先接错题/复习，考试/统计的最终 hook 在 Task 10/11 完成并补集成测试。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add phase 5 grading and AI jobs`.

### Task 9: 错题、收藏与复习读取/手动操作

**Files:**
- Modify: application `learning/{dto,repository,service}.rs`、infrastructure `learning/{repository,derive}.rs`
- Test: `crates/aqb-infrastructure/tests/phase5_review.rs`

**Interfaces:**
- 服务：mistakes list/patch、favorites list/add/patch/delete、reviews list/summary/detail/events/manual actions/review session create。
- ReviewEvent 追加：自动 `grading:{id}:v{n}`、手动 `manual:{uuid}`；创建复习会话使用与练习相同的版本/分值 refs。

- [x] **Step 1: Tests**
  - 错题聚合/计数/答对不消失/新错重置掌握/改分后删除；收藏可见性/重复/不可见隐藏/硬删除；复习 summary due_today/overdue/next_due；到期/手动会话（含 mastered、排除 paused、include_overdue/limit/知识点）；暂停/恢复/掌握/重新学习状态和事件；考试纳入设置只影响后续；ReviewEvent 轨迹、幂等/唯一 key；改分重放 SM-2 保留 confirmed_at；旧日期统计（后续 Task 11 验证 hook）。
- [x] **Step 2: Run failure** — `cargo test -p aqb-infrastructure --test phase5_review`
- [x] **Step 3: Implement** — 读服务 + 手动事务；错题/复习重算函数在 formal 事务中被调用；不物理删除审计。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add mistakes favorites and reviews`.

### Task 10: 考试组卷、快照、交卷与超时 sweeper

**Files:**
- Modify: application `learning/{dto,repository,service}.rs`、infrastructure `learning/{repository,derive}.rs`
- Create: infrastructure `learning/exam_sweeper.rs`（或 application sweeper）
- Test: `crates/aqb-infrastructure/tests/phase5_exams.rs`

**Interfaces:**
- 服务：list/get/create/update/archive/restore/publish/start/list attempts/get attempt/submit/sweep_expired。
- `ExamExpirySweeper` 周期调用 `sweep_expired`；不改 JobKind；`exam.auto_submit_on_timeout` 控制。
- 考试提交复用规则/AI 计划与事务；session_type=exam；session finished。

- [x] **Step 1: Tests**
  - 手工/随机组卷/种子可复现/跨组去重/候选不足诊断/总分校验；有 attempt 禁止编辑；归档/恢复规则；开始快照、shuffle 固定、多 in_progress、幂等；手动交卷客观图片缺结构化拒绝；超时绕过并 0；未答/主观空 0；AI pending 保持 submitted；全 confirmed 才 confirmed；重复提交/并发提交/两个 sweeper 只生效一次；deadline 拒保存；确认前 API 不泄露分数/答案/解析；确认后揭晓；题目编辑后历史快照不变；设置关闭自动交卷保持 in_progress。
- [x] **Step 2: Run failure** — `cargo test -p aqb-infrastructure --test phase5_exams`
- [x] **Step 3: Implement** — 事务条件 claim；AI job 提交同事务；考试 reconcile 接入 grading 派生；不新增 job kind；sweeper 由 bootstrap 装配。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add phase 5 exams and timeout sweeper`.

### Task 11: 统计、缓存/重建与学习设置

**Files:**
- Modify: application `learning/{dto,repository,service,settings}.rs`、infrastructure `learning/{repository,derive}.rs`
- Test: `crates/aqb-infrastructure/tests/phase5_stats.rs`

**Interfaces:**
- 服务：`stats_overview/trends/knowledge_points/mistakes`、`stats_rebuild`、`get_learning_settings`、`update_learning_settings`。
- `stats_overview` 无范围 all-time；trends/KP 默认最近 30 天；day/week（周一）；题库过滤实时。
- 统计 hook 接入 formal 事务、session finish、exam confirmed；`learning_stats_state` 检测时区/阈值/口径。

- [x] **Step 1: Tests**
  - latest 确认 per session+question、attempt_count、未答考试计 0、pending 不计、status/日期；改分/新确认新旧日期重算；题库过滤会话/复习/考试归属；时区/DST；阈值边界；时区或阈值变化全量重建；缓存缺失/版本不一致触发；rebuild 幂等；设置校验/默认值/只读 SM-2；设置变更后的旧口径不返回。
- [x] **Step 2: Run failure** — `cargo test -p aqb-infrastructure --test phase5_stats`
- [x] **Step 3: Implement** — `chrono-tz` 日期计算；缓存/state 与正式记录同事务；不改既有 settings 语义；仅四项设置。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add phase 5 statistics and learning settings`.

### Task 12: HTTP API、错误 data 与幂等 header

**Files:**
- Create: `crates/aqb-api/src/learning.rs`（可按资源拆分）
- Modify: `crates/aqb-api/src/lib.rs`、`aqb-common/src/lib.rs`（`AppError`/`CommandError` 可选 data）、`aqb-api` 错误 envelope
- Test: `crates/aqb-api/tests/phase5_api.rs`（或现有 API harness）

**Interfaces:**
- 全部设计 §14.1 路由；`Idempotency-Key`；错误 `data`；附件 Base64；分页参数。
- 状态码/错误码按设计；不返回路径/密钥。

- [x] **Step 1: Tests**
  - 练习/评分/错题/收藏/复习/考试/统计/设置主路径；错误 data 结构；坏 key/异 body；404/409/422/413/415；未揭晓裁剪；附件 Base64；分页；重复请求回放；HTTP 与 Application 结果一致；既有错误仍 data=null。
- [x] **Step 2: Run failure** — `cargo test -p aqb-api --test phase5_api`
- [x] **Step 3: Implement** — 薄 handler；共享 parse/respond 助手；不复制业务规则。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: expose phase 5 learning API`.

### Task 13: Tauri Commands、bootstrap worker/sweeper 与契约测试

**Files:**
- Create: `apps/desktop/src-tauri/src/commands_learning.rs`
- Modify: `apps/desktop/src-tauri/src/lib.rs`、`aqb-infrastructure/src/bootstrap.rs`、`aqb-application/src/lib.rs`
- Test: `apps/desktop/src-tauri/tests/phase5_commands.rs`

**Interfaces:**
- 所有 API 对应命令；幂等可选参数；错误 data；图片 Base64。
- `AppRuntime` 暴露 worker + sweeper；server 和 desktop 都启动；测试不自动跑后台。

- [x] **Step 1: Tests**
  - 命令参数/响应契约；幂等；错误 data；附件读取；AI job 创建/终态；考试超时/提交；Tauri/HTTP 共享 Application；worker 仍运行。
- [x] **Step 2: Run failure** — `cargo test -p aqb-desktop --test phase5_commands`
- [x] **Step 3: Implement** — 薄适配+bootstrap 装配；不改 server 行为；sweeper 不新增 JobKind。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: expose phase 5 commands and background sweeper`.

### Task 14: Web 客户端契约、HTTP/Tauri、Mock 与查询 hooks

**Files:**
- Create: `apps/web/src/lib/contracts/{learning,exams,statistics,settings}.ts`
- Modify: `api-contract.ts`、`http-client.ts`、`tauri-client.ts`、`test/mock-client.ts`
- Create: `apps/web/src/features/learning/query-keys.ts`、hooks（按页面需要）
- Modify: `package.json`（`recharts`）
- Test: `http-client.test.ts`、`tauri-client.test.ts`、`mock-client.test.ts`、hooks 测试。

**Interfaces:**
- `AqbClient` 新增 `practice/grading/mistakes/favorites/reviews/exams/statistics/settings` namespace，所有 DTO 与 API 对齐；HTTP 发送 `Idempotency-Key`；Tauri 传同名参数。
- Mock 覆盖所有新方法，默认返回可用样例；查询 hooks 的 query key 集中定义。

- [x] **Step 1: Tests**
  - 每个新方法 HTTP URL/方法/body/header/query；Tauri 命令名/参数；错误 data 映射；mock 默认方法/覆盖；hooks query key 稳定；离线/错误/轮询边界。
- [x] **Step 2: Run failure** — `pnpm --dir apps/web exec vitest run src/lib`
- [x] **Step 3: Implement** — 复用 `AqbClientError`、`request` 分页和 `QueryState` 模式；生成幂等键 helper；不引入第二个 HTTP 层。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add phase 5 web client contracts`.

### Task 15: Web 练习、会话 runner 与阅卷页面

**Files:**
- Create: `apps/web/src/features/practice/{practice-page,practice-session-page,components}.*`；`grading/{grading-page,grading-detail-page}.*`
- Modify: `App.tsx`、`nav-config.ts`、`routes.test.tsx`、mock client
- Test: 页面 Vitest（practice/session/grading）。

**Interfaces:**
- `/practice` 表单/预览/列表；`/practice/sessions/:id` 答题/附件/识别/生命周期/揭晓；`/grading` + `/grading/:id`。
- 复用统一客户端、QueryState、轮询和 RHF/Zod；移动端单列。

- [x] **Step 1: Tests**
  - 模式/过滤/预览/创建；自定义选择；随机种子；会话保存/提交/暂停/恢复/结束/auto_submit 提示；各题型输入；附件上传/旋转裁剪/排序/删除/识别确认；empty draft 不阻断；未提交不泄露答案；已提交揭晓；阅卷列表/详情/确认/改分/驳回/重判/批量/进行中轮询；错误/空态/禁用。
- [x] **Step 2: Run failure** — `pnpm --dir apps/web exec vitest run src/features/practice src/features/grading`
- [x] **Step 3: Implement** — 新页面，不破坏既有页面；所有状态由服务端真实状态驱动。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add practice and grading web pages`.

### Task 16: Web 错题、收藏与复习页面

**Files:**
- Create: `apps/web/src/features/{mistakes,favorites,reviews}/*`
- Modify: `App.tsx`、`nav-config.ts`、`routes.test.tsx`、mock client
- Test: 页面 Vitest。

- [x] **Step 1: Tests**
  - 错题列表/掌握/备注/进入错题练习；收藏列表/过滤/备注/删除/题目详情收藏入口；复习 summary/list/due/manual 会话/事件历史/暂停恢复掌握重学；错误/空态/加载/动作 pending。
- [x] **Step 2: Run failure** — `pnpm --dir apps/web exec vitest run src/features/mistakes src/features/favorites src/features/reviews`
- [x] **Step 3: Implement** — 使用统一 client；复习会话复用 runner；题目详情收藏状态通过 question_id 查询。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add mistakes favorites and review web pages`.

### Task 17: Web 考试、统计、Dashboard、设置与 AI 绑定

**Files:**
- Create: `apps/web/src/features/exams/*`、`statistics/*`
- Modify: `settings/settings-page.tsx`、`ai/bindings-section.tsx`、`dashboard/dashboard-page.tsx`、`questions/question-detail-page.tsx`、`App.tsx`、`nav-config.ts`、`routes.test.tsx`、mock client、`package.json`（recharts）
- Test: 页面 Vitest + 路由测试。

- [x] **Step 1: Tests**
  - 考试列表/手工与随机组卷/诊断/种子/发布/归档/恢复/开始/attempt runner/交卷/阅卷中/正式揭晓/历史 attempt；统计筛选/汇总/趋势/题型/KP/错题/重建/空态；Dashboard 学习概览；Settings 四项校验/保存/重建；AI 绑定 5 用途/视觉提示；题目详情收藏；所有导航 ready、无 planned。
- [x] **Step 2: Run failure** — `pnpm --dir apps/web exec vitest run src/features/exams src/features/statistics src/features/settings src/features/ai src/features/dashboard src/features/questions src/app`
- [x] **Step 3: Implement** — 新页面；Recharts 图表；保留既有设置/诊断/生成页面；不伪造设置。
- [x] **Step 4: Run pass**
- [x] **Step 5: Commit** — `feat: add exams statistics and learning settings web`.

### Task 18: 真实验证、全量门禁、独立审查与报告

**Files:**
- Create: `docs/PHASE_5_REPORT.md`、`docs/screenshots/phase5-*.png`
- Modify: `NEXT_README.md`、`docs/PHASE_5_PLAN.md`、`docs/PHASE_5_DESIGN.md`（状态）
- Possibly `/tmp` fake AI/server scripts only（不提交临时证据）

- [x] **Step 1: Real runtime verification**
  - 隔离数据根启动最终 server；本地假 OpenAI-compatible 服务支持 JSON/视觉/usage；真实 Tesseract；完成设计 §16.2 的 HTTP 全流程、AI 成功/失败/取消、图片 OCR/视觉、错题/复习、考试超时、统计/设置、幂等/未揭晓裁剪/DB 约束/脱敏扫描。
  - 记录数据库迁移/约束/FK/重复 current/latest/重复提交/历史快照/ReviewEvent/统计确认口径；保存摘要。
- [x] **Step 2: Tauri real verification**
  - `pnpm --dir apps/desktop tauri build --debug --no-bundle`；Xvfb + openbox + D-Bus（不使用 Wayland）、隔离 app-data 启动；验证/截图全部 Phase 5 页面；检查真实数据。
- [x] **Step 3: Full gates**
  - `cargo fmt --all -- --check`；`cargo clippy --workspace --all-targets -- -D warnings`；`cargo test --workspace`；`pnpm install --frozen-lockfile`；Web lint/typecheck/test/build；Tauri build；记录精确数量/日志。
- [x] **Step 4: Repository hygiene**
  - legacy 路径无 diff；扫描 TODO/FIXME（排除构建产物）；`git diff --check`；`AGENT_EXECUTION.md` 未动；不自动 push/merge。
- [x] **Step 5: Independent whole-branch review**
  - 用 fresh subagent 针对 `main..phase-5-learning` 只报 Critical/Important；修复每个发现并加入回归测试；重跑全量门禁与真实运行取证。
- [x] **Step 6: Report**
  - 按 AGENT §18 十节写 `PHASE_5_REPORT.md`；记录测试数量、真实引擎/假服务版本、验证证据、审查发现/修复、延期项；更新 README/计划/设计状态；提交 `docs: add phase 5 report and verification`；执行 `executing-plans` ledger/task-done；等待用户确认后合并，不自动 push。

---

## Self-Review 记录

- **Spec coverage**：设计 §5–§14 均有对应任务；§16 真实验证/门禁/审查在 Task 18；§20 决策已在设计批准时确认。
- **Step scan**：每任务都有失败测试→实现→通过→提交；未省略关键验证。Task 6–11 的跨聚合 hook 在后续任务完成，Task 18 用集成测试验证最终一致性。
- **Type consistency**：服务/端口/DTO 命名在任务间保持一致；后续实现若需调整接口，先改接口和测试再继续。
- **Review Focus**：空草稿在 Task 3/6；掌握/暂停/纳入在 Task 4/8/9/11；AI 进行中/终态在 Task 7/8；考试超时/揭晓/快照在 Task 4/10；幂等/统计缓存/日期迁移在 Task 6/8/11/12。
- **Proportion**：本计划是任务与接口地图，不转录实现代码；执行细节以设计和任务测试为准。

## Execution Handoff

本计划使用**会话内 native 执行**（仓库既有约定），结束前使用 fresh reviewer 做整分支审查。每个任务完成后提交；任何接口/行为偏离设计必须先更新设计与计划并重新验证。

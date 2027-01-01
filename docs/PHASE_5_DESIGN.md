# AQB Next Phase 5 设计：学习业务

- 状态：**已批准并实现完成**（2027-01-02；见 [PHASE_5_REPORT.md](PHASE_5_REPORT.md)）
- 日期：2027-01-01
- 分支：`phase-5-learning`（基于 `main` `46db820`）
- 依据：`AGENT_EXECUTION.md` 第 5/8/9/10/11/12/13/14/18 节；`docs/DOMAIN_SPECIFICATION.md` 2.4/2.5/3.5–3.7/4/5.1–5.7/6.2/8/9；`docs/MIGRATION_PLAN.md` Phase 5；`docs/FEATURE_MATRIX.md` §4/§7；[PHASE_4_REPORT.md](PHASE_4_REPORT.md) 的延期项。
- 已选路线：**方案 A：同步事务重算 + 不可变学习事件 + 请求幂等键**。
- 结论摘要：Phase 5 在现有题库、版本、AI、任务和双入口之上交付练习、图片作答、评分、错题、收藏、SM-2 复习、考试与统计；所有正式成绩只来自 `current + confirmed` 评分；AI 评分永远只产生待确认建议；超时交卷、改分、错题、复习、考试和统计在同一事务内保持一致。

## 1. 意图与为什么

Phase 4 解决了“内容生产”：资料解析、OCR、AI 生成、人工审核和持久化任务已经可用。Phase 5 要把这些内容变成可学习、可评分、可追溯、可统计的学习过程，同时保持本地优先：

- 没有 AI 时，练习、作答、客观题规则判分、人工阅卷、错题、收藏、复习、考试、统计仍应可用；图片 OCR 在本地 Tesseract 可用时仍能工作。
- AI 是可选增强：主观题 AI 评分、图片视觉识别与图片评分不能伪装成成功，也不能自动成为正式成绩。
- 历史内容必须冻结：练习和考试创建/开始时固定题目版本、分值和顺序；后续编辑题目不能改变已发生的历史。
- 所有正式状态必须可解释：评分有当前/历史区分，改分有审计，复习有追加式事件，考试有快照，统计有冻结口径和可重建缓存。
- 桌面和服务器必须继续共用同一套 Application、仓储、worker 和错误契约。

## 2. 目标、非目标和反目标

### 2.1 目标

- 练习：8 种模式（sequential/random/knowledge/difficulty/type/wrong/favorite/custom）、预览、滚动创建、会话生命周期、草稿保存、提交、暂停/恢复/结束、墙钟活跃时长。
- 作答：文本/图片/混合；客观题结构化答案；主观题文本和图片；图片上传、旋转/裁剪/压缩、排序、软删除；OCR 优先、视觉 AI 兜底；识别结果不自动覆盖答案，必须人工确认。
- 规则判分：单选、多选、判断、填空；客观题立即 confirmed；主观题拒绝规则判分。
- 评分：AI 评分只产生 `pending_confirmation`；人工确认、改分、驳回、重判、批量确认；改分审计；失败/取消可恢复；人工可在没有 AI 时直接评分。
- 错题与收藏：确认且未满分的错题聚合、人工掌握/复发、备注；收藏只在可见题目上创建，重复冲突，硬删除。
- 复习：SM-2 公式冻结；ReviewEvent 可追溯；改分重算；`review.include_exams` 控制考试是否纳入；到期、暂停、掌握、重新学习；到期复习会话与手动复习会话。
- 考试：手工/随机组卷、跨组去重、候选不足诊断；试卷草稿/发布/归档/恢复；固定版本/分值/顺序/总分/deadline；多次尝试；手动/超时交卷；正式分只在全部当前 confirmed 时成立；结果在正式确认后揭晓。
- 统计：只使用当前 confirmed；冻结“每会话每题最新确认作答”口径和尝试次数；题库/题型/知识点/时间维度；可重建缓存；时区与阈值变化触发全量重建。
- 页面：`/practice`、`/practice/sessions/:id`、`/grading`、`/grading/:id`、`/mistakes`、`/favorites`、`/reviews`、`/exams`、`/exams/:id`、`/exams/attempts/:id`、`/statistics`；更新 Dashboard、Settings 和 AI Provider 用途绑定；导航标记为 ready。
- 入口：HTTP API 与 Tauri Commands 行为一致；统一 `AqbClient` 支持全部新能力。
- 交付：设计、计划、实现、测试、真实运行取证、独立审查和 Phase 5 报告。

### 2.2 非目标

- SSE/Last-Event-ID、OpenAPI 生成、异步导入/导出、备份恢复、LAN Token/配对、完整 Settings 配置与审计（Phase 6）。
- 真实外部 AI 凭据联网验收；自动化使用本地假 OpenAI-compatible 服务。
- 防作弊/监考、摄像头、考试暂停、考试取消接口。
- 答案图片的绘图标注、公式编辑/渲染、手写数学公式结构化。
- SM-2 以外的复习策略；本阶段只实现 `sm2`。
- 对旧 `backend/`/`frontend/`/`desktop/`/`packaging/`/`scripts/` 的任何修改。
- 打开或迁移旧 AQB 数据库；不物理删除题目/资料/附件以保护历史。

### 2.3 反目标

- 把 AI 建议分直接写成正式分；在未确认时计入统计、错题、复习或考试正式分。
- 无 AI 绑定、OCR 缺失或模型不支持视觉时伪装成功；必须明确失败并保留人工/重试路径。
- 重复提交产生重复评分、重复错题计数或重复复习调度。
- 在练习/考试进行中把正确答案、参考解析或原始分泄露给考生。
- 修改已创建的练习/考试快照来“修复”当前题目编辑。
- 在日志、API 响应、任务结果或 usage 记录中泄露 API Key、主密钥、本地路径、图片 data URL 或原始 prompt。
- 使用内存队列、跳过数据库约束或用测试专用分支伪造状态。

## 3. 约束

- Domain 不依赖 SQLx/Axum/Tauri；Application 不依赖 HTTP/Tauri；API/Tauri 只调用 Application；桌面和服务器共用业务规则。
- 所有 ID 为 UUID；所有存储时间为 UTC 毫秒。统计/复习日期查询使用 `YYYY-MM-DD`，其余时间过滤使用 epoch 毫秒；DTO 中时间戳统一为毫秒。
- 迁移只增不改；Phase 5 新增 Migration 6，不重建既有表。
- 错误码沿用 `aqb-common::ErrorCode`，不改变既有数值；新增可选错误详情 `data`，既有错误仍为 null。
- 所有正式变更使用事务；SQLite 写事务使用立即写锁（`BEGIN IMMEDIATE`）并设置 busy timeout，冲突返回 409 而不是 500。
- 数据库事务不得包裹 AI、OCR、图片处理或文件写；外部调用后再用短暂事务和 job fence 落库。
- 新增依赖在实施计划中锁定版本并验证：`chrono`/`chrono-tz`（日期与时区）、`caseless`（Unicode casefold）、`image`（复用现有 workspace 能力）；Web 增加 `recharts`（AGENT 要求的图表库）。
- 断网时本地资料、题库和本阶段学习流程可用；AI 断网不得阻塞启动、练习或考试提交。
- 旧 `AGENT_EXECUTION.md` 只读，不修改；不自动 push 或 merge，合并等待用户确认。

## 4. 方案选择

### 方案 A：同步事务重算 + 不可变学习事件 + 请求幂等键（已选）

正式评分动作（确认、改分、驳回、重判确认）、交卷、结束会话等，在同一个 SQLite 写事务内完成：写主记录、写不可变审计/学习事件、重算错题/复习/考试/统计、写请求幂等记录。AI 评分和图片识别仍由后台 job 异步执行，但 job 只负责产生建议或识别文本；正式化动作是同步的，接口返回时派生状态已一致。

理由：本地单用户、SQLite 数据规模小，用户需要“确认/改分后立刻一致”；方案 B 的最终一致窗口、死信和重建复杂度换不到实际收益。不可变事件仍保留，用于审计、去重和重建，而不是作为异步派生的唯一入口。

### 方案 B：异步 outbox/job 派生（未选）

主记录先落账，后台任务再派生错题/复习/考试/统计。写入稍快，但确认接口返回时用户会看到未一致的正式结果，需要处理重复消费、死信、重试和全量重建；与本地优先和“改分后立即重算”的验收直接冲突。

### 关键口径（含 DOMAIN D-01…D-12 的收敛）

| 编号 | 本设计口径 |
|---|---|
| D-01 | 统计/摘要以每个 `(session, question)` 的“最新确认作答”为统计单位：在所有已提交答案中，取有 `current + confirmed` 评分且 `attempt_no` 最大的那个；没有则不计。另存 `attempt_count`（所有已提交、非 draft 的答案数）。错题和复习不受 latest 限制，按所有当前确认评分处理。 |
| D-02 | 改分/确认/驳回/重判在事务内同步重算错题、复习、考试正式状态、会话摘要和统计。复习在改分时按当前确认评分历史重放 SM-2；修改一个已确认评分时保留其原始 `confirmed_at`。 |
| D-03 | 拆分 `practice_answers.submission_status`（draft/submitted/cancelled）和 `grading_status`（ungraded/queued/grading/pending_confirmation/confirmed/rejected/failed）；`grading_records` 只在 AI 结果产生或失败终态时出现，不用 pending 记录冒充“AI 计算中”。队列/计算中状态由 answer 表达。 |
| D-04 | 沿用 Phase 3/4：手工/导入题保持其审核状态；正式查询、练习、复习、考试组卷只接受 `approved + active + deleted_at IS NULL`。Phase 5 不引入全量送审。 |
| D-05 | 考试结果只在全部题目当前 confirmed 后揭晓；提交后到确认前只显示“阅卷中”、本人答案和待确认数量，不显示分数、正确答案、解析或参考材料。练习/复习在答案提交后揭晓正确答案与解析，但未确认的 AI 原始分不显示为正式分。 |
| D-06 | Phase 4 的 Office/OCR/公式延期项保持不变；Phase 5 不扩展文档解析。 |
| D-07 | `document_analysis` 用途/任务不在本阶段启用。 |
| D-08 | 错题和复习是题目级聚合；正式评分永远读取答案固定的 `question_version_id` 快照。错题/复习保存最近一次关联版本，不因题目后续编辑改变历史评分。 |
| D-09 | 复习使用现有 `review_events` 追加表；正式评分决策另增不可变 `learning_events`；两者都加数据库不可变触发器。 |
| D-10 | 旧实现/旧数据不删除、不打开；继续只作为只读参考。 |
| D-11 | 活跃时长=排除暂停后的墙钟累计，不设空闲截断；暂停期间不计；崩溃/离线期间若未暂停仍计入（UI 明示用户可以暂停）；考试以 deadline 强制截止。 |
| D-12 | `learning_daily_stats` 是可重建缓存；任何正式变更后重算受影响日期；时区或主观题正确阈值变化后全量重建；题库过滤的统计实时计算；提供显式全量 rebuild。 |
| 补充 1 | AI 建议只进入 `pending_confirmation`；模型缺失/失败/取消产生 failed 记录，可在有 AI 后重判或直接人工改分。 |
| 补充 2 | 超时自动交卷是显式例外：绕过客观题图片“必须已确认结构化答案”的提交检查，缺失/无效作答按 0 分确认；手动提交仍严格检查。 |
| 补充 3 | `review.include_exams` 只影响设置生效后的正式评分；已形成的 ReviewEvent/调度不追溯改写。后续评分按当时记录决定是否纳入。 |
| 补充 4 | 到期复习包含 effective status 为 active 或 mastered 且已到期的可用题目（paused 除外）；人工掌握在暂停/恢复中保留。只有新的未满分正式结果（包括改分后变为未满分）或人工重新学习才会解除人工掌握；正确的后续评分不解除。人工掌握不是永久锁定，到期仍会进入复习。 |
| 补充 5 | SM-2 的初始间隔/难度默认/最小难度/掌握阈值在本阶段固定为 1/2.5/1.3/21 天，质量映射固定；只通过设置暴露 `review.include_exams`、`exam.auto_submit_on_timeout`、`stats.timezone`、`stats.subjective_correct_ratio` 四项。完整复习策略配置推迟到 Phase 6。 |
| 补充 6 | 错题行在没有任何当前确认未满分评分时删除（例如把所有未满分评分都改成满分）；这会丢失该题的人工备注/掌握状态，改分前应在 UI 明示。当前实现的旧表没有独立错题事件，不伪造保留。 |

## 5. 架构与依赖边界

```text
API (Axum) / Tauri Commands
        │
        ▼
Application
  PracticeService  GradingService  ReviewService  ExamService  StatisticsService
  LearningSettingsService  ImageRecognitionService
        │                    │
        ├── LearningCommandPort（原子事务命令）
        ├── PracticeRepository / GradingRepository / ReviewRepository / ExamRepository
        ├── StatisticsRepository（缓存/重建）
        ├── AnswerFileStore / AnswerImageProcessor / ImageOcr / Clock
        ├── AiService（已有） / AiClient / AiPromptBuilder（扩展）
        └── JobRepository / JobHandler（已有）
        ▼
Infrastructure
  SQLite 仓储与事务、文件存储（Answers 区）、图片处理、Tesseract 适配、共享 bootstrap
        │
        ├── aqb-jobs（worker；新增 3 个评分/识别 handler 注册）
        ├── aqb-document（提取/复用现有 Tesseract 调用与引擎诊断）
        └── aqb-ai（多模态消息、provider 客户端、prompt）
```

- `aqb-domain` 新增学习域实体/状态、`SelectionMode`/`SessionType`、评分状态/动作、错题/复习/SM-2、考试/attempt 状态、统计口径和纯函数。纯函数不返回 SQLx/HTTP 类型。
- `aqb-application` 新增模块 `learning`（practice、grading、review、exams、statistics、settings）和端口；服务负责输入校验、权限/可见性、事务编排和 DTO；跨聚合事务通过 `LearningCommandPort` 的语义化命令完成。
- `aqb-infrastructure` 实现 SQLite 仓储、原子命令、共享 `AppServices` 装配、文件/图片/OCR 适配、job 终态同步和考试超时 sweeper。
- `aqb-ai` 扩展多模态消息和三个评分类用途的 prompt，不实现业务评分规则。
- `aqb-api` 新增学习路由与 DTO，不承载业务规则；`apps/desktop` 增加薄 Commands；`apps/web` 只通过统一 `AqbClient` 访问。

关键端口：

- `LearningCommandPort`：`create_practice_session`、`save_answer`、`submit_practice`、`finish_session`、`apply_grading_action`、`submit_exam`、`sweep_expired_exams` 等原子命令。
- `AnswerFileStore`：保存/读取/解析原始与处理图、按相对路径安全读取；只返回受控字节。
- `AnswerImageProcessor`：校验真实图片、解码、裁剪/旋转/压缩、生成处理图；限制像素与体积。
- `ImageOcr`：本地 OCR 能力查询与识别，复用 Phase 4 的 Tesseract 语言/超时/路径脱敏约定。
- `Clock`：可注入时钟；领域计算接收时间参数，服务使用 `Clock`，测试使用可控时钟，避免睡眠测试。
- 既有 AI/Job 端口复用；不增加新的 job kind。新增 `text_grading`、`image_recognition`、`image_grading` 的 handler 和 AI 用途。

## 6. 数据模型与 Migration 6

复用 Phase 1–4 已存在的表：`exams`、`exam_questions`、`exam_attempts`、`practice_sessions`、`practice_answers`、`answer_attachments`、`grading_records`、`grading_adjustments`、`mistakes`、`favorites`、`review_schedules`、`review_events`、`learning_daily_stats`、`jobs`、`job_logs`、`ai_*`、`app_settings`。不重建任何既有表。

Migration 6（建议命名 `20270101000006_phase5_learning.sql`）只增加：

### 6.1 新列

- `practice_answers.grading_job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL`：当前/最近一次评分 job，用于评分中条目、保存与栅栏校验。
- `grading_records.failure_code TEXT`、`grading_records.failure_message TEXT`：failed 记录的可读失败原因；不保存原始 prompt/图片/密钥。
- `review_schedules.manual_mastered INTEGER NOT NULL DEFAULT 0 CHECK (manual_mastered IN (0, 1))`、`manual_mastered_at INTEGER`：区分人工掌握和 SM-2 自动达到阈值；暂停由 effective `status='paused'` 表达，暂停时保留该标志。
- `learning_daily_stats.attempt_count INTEGER NOT NULL DEFAULT 0 CHECK (attempt_count >= 0)`：尝试次数。

### 6.2 新表

`learning_events`（append-only）：

```text
id TEXT PK
event_type TEXT CHECK (event_type IN ('grading_confirmed','grading_adjusted','grading_rejected'))
grading_id TEXT NOT NULL REFERENCES grading_records(id) ON DELETE RESTRICT
answer_id TEXT NOT NULL REFERENCES practice_answers(id) ON DELETE RESTRICT
question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE RESTRICT
session_id TEXT NOT NULL REFERENCES practice_sessions(id) ON DELETE RESTRICT
exam_attempt_id TEXT REFERENCES exam_attempts(id) ON DELETE SET NULL
decision_version INTEGER NOT NULL CHECK (decision_version >= 1)
final_score REAL
max_score REAL NOT NULL CHECK (max_score > 0)
review_eligible INTEGER NOT NULL CHECK (review_eligible IN (0, 1))
payload_json TEXT CHECK (payload_json IS NULL OR json_valid(payload_json))
created_at INTEGER NOT NULL
UNIQUE (grading_id, decision_version)
```

- 每次正式动作（confirm/adjust/reject）产生唯一事件；`decision_version` 单调递增。confirm/adjust 事件记录最终分和是否纳入复习；reject 事件 `final_score` 为 NULL，`review_eligible` 为 0。
- 事件只追加；`payload_json` 只放安全摘要（动作、改前/改后、reason 摘要、method），不放 prompt、图片 data URL、本地路径、密钥。
- 它是审计/去重/重建依据，不替代当前正式记录；派生状态仍从当前确认记录同步重算，因此任何时刻都可从正式记录重建。

`request_idempotency`：

```text
scope TEXT NOT NULL
idempotency_key TEXT NOT NULL
request_hash TEXT NOT NULL
response_json TEXT NOT NULL CHECK (json_valid(response_json))
created_at INTEGER NOT NULL
PRIMARY KEY (scope, idempotency_key)
```

- `scope` 绑定操作和资源（如 `practice.submit:<session_id>`、`grading.confirm:<grading_id>`）；`request_hash` 是规范化请求 DTO 的 SHA-256；`response_json` 是成功响应 DTO（不含本地路径/密钥）。
- 记录与业务变更同事务写入；事务开始时先查表，再执行业务状态校验。相同 key+相同 hash 直接回放；相同 key+不同 hash 返回 409。失败请求不占用 key。
- 不自动清理；Phase 6 再定义保留策略。批处理 `batch-confirm` 不设批次级 key，每一项独立事务且有自然幂等保护。

`learning_stats_state`（单例）：

```text
id INTEGER PRIMARY KEY CHECK (id = 1)
timezone TEXT NOT NULL
subjective_correct_ratio REAL NOT NULL
caliber_version INTEGER NOT NULL
rebuilt_at INTEGER NOT NULL
```

- 用于检测缓存口径是否过期；无行或字段不一致时，统计入口先全量重建。`caliber_version` 为本阶段统计口径常量 `1`。

### 6.3 约束、索引与触发器

- 唯一索引 `uq_grading_records_job ON grading_records(job_id) WHERE job_id IS NOT NULL`：一个 AI job 只能生成一条评分记录。
- 组合索引：`practice_answers(session_id, question_id, is_latest, submission_status)`、`grading_records(question_id, is_current, status)`、`exam_attempts(status, deadline_at)`、`review_schedules(status, due_at)`、`exams(status, deleted_at)`。
- 为 `learning_events`、`review_events`、`grading_adjustments` 添加禁止 UPDATE/DELETE 的触发器（追加式审计）。题目/资料仍只软删除，因此不依赖物理级联删除。
- 既有唯一约束继续生效：每个答案一个 latest、每个答案一个 current grading、每个 `(session,question,attempt_no)` 唯一、每个 `(answer,grading_attempt)` 唯一、`review_events.event_key` 唯一。
- 不新增 `jobs.kind`；`stats_rebuild` 在本阶段保留但不作为同步统计重建的入口。

### 6.4 设置种子

Migration 6 用 `INSERT OR IGNORE` 写入四项学习设置（已有值不覆盖）：

- `review.include_exams` = `false`
- `exam.auto_submit_on_timeout` = `true`
- `stats.timezone` = `"Asia/Shanghai"`
- `stats.subjective_correct_ratio` = `0.6`

SM-2 参数不写入 `app_settings`，由领域常量给出并在 API 中只读返回。

## 7. 练习与作答

### 7.1 候选与八种模式

- 可用题目条件：`review_status='approved'`、`status='active'`、`deleted_at IS NULL`。
- 过滤维度：题库、分类（默认含未删除子树）、知识点、题型、难度；`bank_id` 若提供必须存在且未删除（否则 404）。
- 选择规则：

| 模式 | 额外约束 | 顺序/规则 |
|---|---|---|
| `sequential` | — | `bank_id, category.sort_order NULL 最后, category.id, question.created_at, question.id` |
| `random` | — | 先用 `created_at, id` 得到确定性基序，再用种子 Fisher–Yates 洗牌；只有此模式打乱 |
| `knowledge` | 必须提供 `knowledge_point_ids` | `created_at, id`；旧行为最旧优先 |
| `difficulty` | 必须提供 `difficulties` | 同上 |
| `type` | 必须提供 `types` | 同上 |
| `wrong` | 候选须有 `mistakes.mastered=0` | 同上；`mastered=1` 不进入错题练习 |
| `favorite` | 候选须有收藏 | 同上；仅可见题 |
| `custom` | 必须提供 `question_ids` | 保持请求顺序，去重保序；**忽略 count**；缺题或不可用返回 422，详情给出缺失 ID |

- `count` 范围 1–500；非 custom 模式在过滤后可用数 < count 时返回 409，错误详情含 `available`/`requested`；不截断、不自动减少。
- 随机种子是 0..2^53−1 的整数；未提供时由服务生成并返回/存入 `config_json`，以便预览与创建可复现。使用 SplitMix64 + Fisher–Yates，不依赖平台随机实现。
- 创建时固定每题的 `question_id`、`question_version_id`、`version_no`、`score`（取该版本快照的 `default_score`）；不预生成作答。
- `question_refs_json` 是上述 ref 的数组，顺序即会话题目顺序。`config_json` 保存模式、过滤条件、种子、count 等创建参数（不含路径/密钥）。

### 7.2 预览

- `POST /api/v1/practice/preview` 与创建共用同一选择器，只读，不写库。
- 请求 DTO 与创建相同（去掉 title）；响应包含 `valid`、`mode`、`available`、`requested`、`selected_count`、`missing_question_ids`、`random_seed`、题目摘要列表；不返回正确答案/解析。
- 验证失败（模式、count、必填过滤）返回 422；候选不足/custom 缺题以 `valid=false` 加结构诊断返回 200，创建仍以 409/422 拒绝，避免预览与创建出现不同结果。
- 创建接口成功返回会话详情；预览使用相同 refs，不产生记录。

### 7.3 会话生命周期与计时

- 状态：`in_progress ↔ paused → finished`；`cancelled` 保留但不提供写入路径。
- 创建：`session_type='practice'`、`mode`、`bank_id`、固定 refs、`status='in_progress'`、`active_since=now`、`active_duration_ms=0`。
- 保存草稿/提交/暂停/恢复/结束更新 `last_activity_at`；`current_index` 在保存/提交某题时更新为该题索引。
- 暂停：仅 `in_progress`；把 `now-active_since` 累加到 `active_duration_ms`，`active_since=NULL`，`paused_at=now`，`status='paused'`。
- 恢复：仅 `paused`；`active_since=now`，`paused_at=NULL`，`status='in_progress'`。
- 结束：允许 `in_progress`/`paused`；先检查非空草稿：`auto_submit=false` 时若有非空草稿返回 409 并列出题目；`auto_submit=true` 时在同一事务中调用提交逻辑；只有提交成功才结束。空草稿不阻止结束（空草稿不算作答）。
- 结束：把 `now-active_since`（若活跃）累加；`active_since=NULL`、`paused_at=NULL`、`finished_at=now`、`status='finished'`；写 `summary_json`；重算对应日期会话统计。
- 练习没有服务端倒计时。暂停/恢复/结束必须拒绝 `session_type='exam'` 会话；考试由考试接口结束。
- 活跃时长是墙钟累计；无空闲截断。应用崩溃/离线期间若未暂停，重启后仍会累计；UI 提供暂停/结束并说明这一口径。
- 会话摘要与 D-01 同源：`confirmed_count`/`confirmed_score`/`confirmed_max_score` 按每个 `(session, question)` 的最新确认作答计算；`submitted_count`/`pending_count`/`failed_count` 按最新答案的提交/评分状态计算；`attempt_count` 统计所有已提交答案；`question_count` 为 refs 数。进行中实时计算，finished 后持久化并在正式评分变化时刷新。

### 7.4 草稿、提交与空草稿

- 保存草稿：会话必须 `in_progress/paused`；考试会话另需 attempt 为 `in_progress` 且 `now < deadline_at`。`question` 必须在 refs 中。
- 最新答案仍是 draft 时整体覆盖；否则新建 `attempt_no = latest.attempt_no + 1`，旧 latest 置 0，新答案 `is_latest=1`、`grading_status='ungraded'`、`submission_status='draft'`。旧答案及其评分保留。
- 客观题文本模式必须有合法 `answer_json`（单选合法 key 字符串、多选非空去重合法 key 数组、判断 bool、填空字符串数组）；图片/混合模式允许草稿暂缺结构化答案（图像识别/结构化确认后再补）。
- 主观题文本模式必须有非空 `answer_text`；图片/混合允许无文本；提交时需要至少一种有效内容（文本或活动附件）。
- 草稿保存不接受 `answer_mode` 与内容矛盾的结构化答案；`answer_json` 只能是合法 JSON 值。
- 空草稿定义：`answer_json` 为 NULL、`answer_text` 去空白后为空、且没有活动附件。空草稿不是作答；提交/结束会忽略它，但记录保留（不生成成绩）。有图片但缺结构化答案的客观题草稿不是空草稿。
- 提交：`POST /practice/sessions/{id}/submit`，body 可选 `question_ids`；只处理被选中题目中最新且非空的 draft。未指定时处理全部题目。若任一非空草稿提交校验失败，整个请求 422，不产生任何提交/评分（原子）。
- 提交校验：
  - 客观题必须已有合法结构化答案；有图片但未确认结构化的 draft 被拒绝，详情含 `question_ids`。
  - 主观题非空草稿必须有非空文本或活动附件；空草稿按上条忽略；若草稿带有非空数据但既无文本也无活动附件（如误存 `answer_json`），提交拒绝。
- 提交副作用：对每个 draft 在同一事务内设置 `submission_status='submitted'`、`submitted_at=now`；客观题立即规则判分并确认；主观题按第 8/12 节创建 AI job 或 failed 记录。规则判分失败（例如标准答案缺失）不是“提交失败”：答案提交成功，但生成 failed 记录并可人工评分。
- 没有任何非空 draft 时，提交返回 200，空结果和当前摘要，不产生新评分。这使重复提交天然幂等；带相同 `Idempotency-Key` 的请求则回放原始成功响应。
- 提交后不可修改该答案的文本/答案/附件；练习仍可对同一题保存新 attempt，新 attempt 从 draft 开始，旧 attempt 及其正式评分保留。
- `question_ids` 包含不在会话中的 ID 返回 422；包含已提交题时跳过，不重复评分。
- 主观题无 AI 可用的提交不失败：生成 failed 记录（method=ai、失败码/消息）并允许人工改分；客观题规则评分失败同理。

### 7.5 规则判分

- 使用答案固定的 `question_version_id` 快照中的标准答案，不使用当前题目行；比较前做 `trim` + Unicode casefold（`caseless`）。
- 公式（`max_score` 来自会话 ref 的 `score`，结果四舍五入到 6 位小数）：

| 题型 | 规则 |
|---|---|
| 单选 | 用户字符串去空白后等于标准字符串 → 满分，否则 0 |
| 多选 | 标准为非空数组；用户数组去空白、无重复、key 合法；集合相等 → 满分，否则 0；无部分分 |
| 判断 | 布尔相等 → 满分，否则 0 |
| 填空 | 标准为非空字符串数组；按位置逐个比较，用户缺失位置算错、额外位置忽略；`max * 命中数 / 标准空数`；不做空内部分分 |
| 主观 | 规则判分不可用，必须 AI 或人工 |

- 客观题标准答案缺失/格式非法时，本次规则判分不可用：创建 `status='failed'`、`method='rule'` 的记录，失败信息指出“标准答案无效，需修复题目或人工评分”。不把缺失标准答案猜成 `reference_answer`；填空题不从参考文本切分。
- 满分判断：`final_score + 1e-9 >= max_score`；统计中的主观题正确性用 `final/max + 1e-9 >= stats.subjective_correct_ratio`。分数写入数据库前 round 到 6 位小数。
- 规则判分立即 confirmed（含任务提交产生的空主观答案 0 分）；生成 `grading_confirmed` 学习事件并同步重算派生状态。

### 7.6 练习会话详情与揭晓

- 详情返回题目顺序、当前状态、题目 stem/options/type/difficulty、每题本次分值、用户最新答案与附件、识别状态、评分状态和摘要；**未作答/未提交题不返回正确答案、参考解析、选项正确性、评分明细或参考答案**。
- 练习/复习一旦该题最新答案已提交（非空、非 draft），返回 `reveal`：正确答案（版本快照）、参考解析、评分标准、当前评分状态；只有 confirmed 才返回最终分；AI pending/failed/rejected 不显示为正式分，只显示状态与查看阅卷入口。
- 若用户提交后又保存了新 draft，最新答案是 draft，则该题暂时不揭晓，直到新 attempt 提交；旧 attempt 仍保留在记录中。
- 完成/结束后的会话仍遵守同一规则；已结束会话只读。
- 考试会话不显示练习揭晓，走第 10.6 节考试揭晓。

## 8. 评分

### 8.1 评分记录与两种状态

- 规则分：提交事务内写入 `method='rule'`、`status='confirmed'`、`final=raw`、`confirmed_at=now`、`decision_version=1` 的记录；答案 `grading_status='confirmed'`。
- AI 分：提交/重判事务创建 `text_grading`/`image_grading` job，并设置答案 `grading_status='queued'`、`grading_job_id=job.id`，此时**不创建** grading 记录；handler 成功后创建 `method='ai'`、`status='pending_confirmation'`、`raw_score`、`final=NULL` 记录，答案变 `pending_confirmation`；handler 终态失败/取消时由 job 终态同步创建 `status='failed'` 记录，答案变 `failed`。
- 因此“AI 计算中”由 answer 的 `grading_status` 表达，不存在没有 raw 的 `pending_confirmation` 记录。评分列表额外包含 `grading_status IN ('queued','grading')` 且没有 current 记录的答案（第 14.2 节）。
- 每条答案最多一个 current 记录；新 attempt 通过 `attempt_no` 递增产生新记录；重判使旧记录 superseded/current=0 后再建新 attempt。旧记录保留。
- 评分记录的 `max_score` 永远取会话 ref 的本次分值；题面/标准答案来自答案固定的版本。
- `answer.grading_status` 与 current 记录状态保持一致：无记录且未排队为 ungraded；job 排队/执行为 queued/grading；成功待确认/确认/驳回/failed 对应记录状态。

### 8.2 评分动作

| 动作 | 允许的前置状态 | 结果 |
|---|---|---|
| `confirm` | current `pending_confirmation` 且 `raw_score` 存在 | `final=raw`、confirmed、`confirmed_at=now`、`decision_version+1`、写 `grading_confirmed` 学习事件，答案 confirmed |
| `adjust` | current 且非 superseded，可为 pending_confirmation/rejected/failed/confirmed | 校验原因非空、分数在 0..max；写 `grading_adjustments`（sequence 递增）；`final=score`、confirmed、`confirmed_at` 保留已有值否则 now；清空 reject/failure 字段；`decision_version+1`；写 `grading_adjusted` 事件；答案 confirmed |
| `reject` | current `pending_confirmation` | `final=NULL`、status rejected、`rejected_at/reason`、`decision_version+1`；保留 raw；写 `grading_rejected` 事件；答案 rejected；不进入正式派生 |
| `regrade` | current 且 status 为 pending_confirmation/rejected/failed；confirmed 拒绝 | 旧记录 current=0、superseded；新建 AI job；答案 queued/grading；旧记录及 raw 保留；成功/失败后产生 `attempt_no+1` 的 pending/failed 新记录 |

- 改分原因必填并限制长度；分数必须在 0..max；`final_score` 与调整分数按 6 位小数写入。
- 改分/确认前必须在事务内验证记录仍为 current、状态仍允许、`decision_version` 未被并发修改；不满足返回 409，不能 500。
- `adjust` 对 failed 记录时 `before_score` 取 `final ?? raw ?? 0`；对 rejected/pending 取 `final ?? raw ?? 0`。调整记录只追加。
- `reject`/`confirm` 后不允许普通 regrade 覆盖 confirmed；已确认只能人工 adjust。
- 失败/驳回原因只保存可读摘要，不保存原始 provider 响应/请求、图片或 prompt。
- 同一评分动作重复请求：带相同幂等键回放成功响应；无键时第二次因状态不再允许返回 409，不产生重复副作用。
- 学习事件中 `review_eligible` 规则：practice/review 会话的正式评分恒为 true；exam 会话取确认/首次正式化当时的 `review.include_exams`；对既有正式评分的 adjust 继承此前事件的 eligibility。对 rejected/failed 的 adjust 视为首次正式化，按当前设置决定。

### 8.3 重判与批量

- `regrade` 只针对 AI 评分（method=ai）；规则评分失败不能通过 regrade 修复，使用人工 adjust 或修复题目后新建会话。
- `regrade` 前先解析对应 AI 用途的模型/能力；不可用时返回 409，保留旧记录，不先把旧记录作废。
- `regrade` 事务：验证旧记录 current/允许；设置旧记录 superseded/current=0；创建新 job 并设置答案 queued/grading；写幂等记录；job 成功/失败后按 attempt_no+1 创建新记录。旧 job 不会覆盖新结果。
- `batch-confirm`：对去重后的 grading ID 逐项调用 confirm，每项独立事务，返回 `succeeded`/`failed` 列表与逐项原因；不因某项失败回滚其他项。批次不设批次级幂等键；每项 confirm 自身的 current/状态约束和原子性保证不重复评分。重复 ID 只处理一次。

### 8.4 评分列表中的进行中条目

- `GET /grading` 的结果由两部分组成：
  1. 所有 current grading 记录（包含 pending/confirmed/rejected/failed），按更新时间排序；带有 `grading_id`、method、分数、状态。
  2. 没有 current 记录但 answer `grading_status IN ('queued','grading')` 的已提交答案；带 `answer_id`、`grading_id=null`、`grading_job_id`、状态 queued/grading。
- 两部分都要求答案属于未删除会话/考试且答案已提交；不会重复（队列中不存在 current 记录）。
- 详情 `/grading/{grading_id}` 只接受记录；进行中条目在列表中轮询，job 结束后自动变为 pending/failed 记录。
- 这保证用户能看到“AI 正在评分”，同时不伪造 raw 为空的待确认记录。

### 8.5 考试/会话派生

- 每次正式评分变化（规则确认、AI 确认、adjust、由 pending/rejected/failed 的 adjust），在同一事务内：
  - 重算该题错题聚合；
  - 若该评分 review_eligible，重算/更新该题复习调度并追加 ReviewEvent；
  - 重算所属考试 attempt 的 raw/confirmed/状态；
  - 若所属会话已 finished，刷新 summary；
  - 重算受影响日期的统计缓存；
  - 写学习事件、幂等记录。
- reject 不改变正式分，不触发错题/复习/统计正式重算；只需刷新考试/会话待确认状态和摘要。
- 会话结束和考试确认也各触发一次会话统计/考试统计刷新；重复刷新是幂等的。

## 9. 错题、收藏与复习

### 9.1 错题

- 来源：所有 `current + confirmed` 且 `final_score + 1e-9 < max_score`、`max_score > 0` 的评分（practice/review/exam 全部包含）；不只看 latest。
- 同一题聚合一行；`wrong_count` 是当前确认未满分评分的数量（每个 grading 只计一次；改分后重算）。`first_wrong_at`/`last_wrong_at` 取这些评分的最小/最大 `confirmed_at`；`last_*` 取最新一条。
- 答对不自动删除：只要仍有任何当前确认未满分评分，错题行保留；最新答对不降低 `wrong_count`。
- 人工掌握：`PATCH /mistakes/{id}` 设置 `mastered` 和 `note`。设为 mastered 记 `mastered_at`；新确认未满分评分在 `mastered_at` 之后出现时，或改分使当前确认评分变为未满分时，自动取消掌握（并清 `mastered_at`）。人工取消掌握可随时执行。
- 改分/删除：若某题已无任何当前确认未满分评分（例如所有未满分评分都 adjust 成满分），删除错题行；这会丢失该行的人工备注/掌握状态，设计上作为“改分重算”的结果，UI 改分前明确提示。
- 错题列表默认隐藏已软删除题目（题目可恢复后重新出现），显示 archived 题但标记不可练习；错题模式只取可用（approved+active+未删除）且未掌握的题。
- 错题本身没有独立事件表；其最后引用和当前聚合可追溯到 grading/learning_events/review_events。`wrong_count` 不从旧值累加，而是从正式记录重算。

### 9.2 收藏

- 每题全局一行；只能收藏当前可见（approved+active+未删除）题目；重复收藏返回 409；备注可空，修改走 PATCH。
- 删除是硬删除；添加/删除不做审计事件。
- 收藏列表只显示当前可见题目；题目变不可见时列表隐藏但行保留，恢复可见后重新出现。
- 提供从题目详情页直接收藏/取消的入口；收藏页也支持按题库/题型筛选和启动收藏模式练习。
- 收藏列表支持按 `question_id` 过滤，题目详情据此显示当前收藏状态；不新增单独的“收藏状态”字段到题目 DTO，避免把学习域状态耦合进内容域。

### 9.3 SM-2 与质量映射

固定参数（本阶段不可编辑）：`initial_interval_days=1`、`ease_default=2.5`、`min_ease=1.3`、`mastered_interval_days=21`。

- 质量（ratio = `final_score / max_score`，先保证 max>0）：
  - `ratio >= 0.9` → 5
  - `ratio >= 0.75` → 4
  - `ratio >= 0.5` → 3
  - `ratio >= 0.25` → 2
  - `ratio >= 0` → 1
- 按旧规则顺序计算（`q` 裁剪到 0..5；`ease'` 先算，再用于第 3 次及以后的间隔）：
  ```text
  ease' = max(1.3, ease + 0.1 - (5-q) * (0.08 + (5-q) * 0.02))
  if q < 3:
      reps' = 0; lapses' = lapses + 1; interval' = 1
  else:
      reps' = reps + 1
      if reps' == 1: interval' = 1
      elif reps' == 2: interval' = 6
      else: interval' = max(interval, 0) * ease'
  mastery_level' = q
  base_status = active if (q < 3 or interval' < 21) else mastered
  due_at' = at + round(interval' * 86_400_000)
  ```
- `interval_days`/`ease_factor` 按 6 位小数保存；`due_at` 是 UTC 毫秒，使用 `at` 作为基准时间（新确认用 now；改分重放用该评分的 `confirmed_at`）。不使用本地日历日计算 due_at；`stats.timezone` 只用于“今天/到期/统计日期”的边界。
- 生效状态：若当前 `status='paused'` 保持 paused；否则 base_status；若 `manual_mastered=1` 且没有新的未满分结果，则 mastered。人工掌握独立于自动阈值，新的未满分正式结果（包括改分后变为未满分）会清除人工掌握。
- 人工掌握不改变 interval/ease/reps/lapses/due；它只保证状态不被自动阈值降级，并在到期列表中继续到期（mastered due）。
- 人工暂停保留 SM-2 字段和 manual_mastered；恢复后按 base + manual_mastered 重新得出状态。暂停期间到达的 due 在恢复后立即到期。
- `review.include_exams` 决定考试正式评分是否写入/更新复习调度；practice 和 review 会话总是纳入。设置的改变只影响之后的正式评分；已有 ReviewEvent 不回写。
- 补：review.include_exams 默认 false；考试错题仍进入错题聚合/错题练习，统计也包含考试（除非另有 bank/日期过滤）。

### 9.4 ReviewEvent 与手动操作

- 自动事件在每次正式确认或改分、且该评分 review_eligible 时追加一条；`event_kind` 为 `confirm`（确认）或 `adjust`（改分）。`initial` 预留给未来导入/重建，不在本阶段作为常规确认动作。手动事件为 `manual`。
- `event_key` 自动：`grading:{grading_id}:v{decision_version}`；手动：`manual:{uuid}`。唯一约束保证同一次评分/改分只应用一次；幂等重试不会新增事件。
- 事件保存 quality、上下文/之后的 interval/ease/reps/lapses/mastery/status、due_after、question/version/answer/grading 引用和创建时间；所有字段可追溯。
- 改分时按该题所有当前确认且 review_eligible 的评分，按 `confirmed_at, id` 升序重放 SM-2，保留每条评分的原始 confirmed_at；重放后应用当前暂停/人工掌握覆盖。追加一条 `adjust` 事件记录整体前后状态。若调整使某条评分从未满分变满分或反之，按新的质量重放；若调整后存在未满分结果，清除该题的人工掌握。
- 手动操作（均需状态许可；日志追加 manual 事件）：
  - 暂停：仅非 paused；status=paused，保留 SM-2 字段与 manual_mastered。
  - 恢复：仅 paused；status=base（若 manual_mastered 且无新未满分则 mastered）。
  - 标记掌握：仅 active/mastered；manual_mastered=1、manual_mastered_at=now、status=mastered。
  - 重新学习：仅 mastered；manual_mastered=0、manual_mastered_at=NULL、status=active、due_at=now；之后的正式评分/改分重新按 SM-2 计算。
- 没有逐题删除 API；复习记录随题目保留。题目软删除后列表隐藏，恢复后重新可见。
- 到期复习会话纳入 effective status 为 active 或 mastered 且 `due_at <= now`、题目可用、非 paused 的调度；因此人工/自动掌握不会形成“永不到期”的死锁。手动复习可显式选择 active/mastered 调度（不受 due 限制）。

### 9.5 复习会话与到期列表

- `POST /api/v1/reviews/sessions`，body：`mode: due|manual`、`question_ids?`、`knowledge_point_ids?`、`limit`（1–100）、`include_overdue`（默认 true）。
- `mode=due`：effective status active/mastered、非 paused、`due_at <= now`、题目可用；若 `include_overdue=false`，只取 `due_at >= 今日零点`（按 stats.timezone）的到期项；可选知识点过滤；按 `due_at, id` 排序，取最多 limit，不足 limit 用全部（不报错）；无结果 409。
- `mode=manual`：必须提供 `question_ids` 或 `knowledge_point_ids`；effective status active/mastered、非 paused、题目可用；按 `due_at, id` 排序取最多 limit；无结果 409。
- 创建 `session_type='review'`、`mode=due|manual`、固定当前版本/默认分 refs 的会话；标题为“间隔复习”/“手动复习”；复用练习的保存/提交/暂停/恢复/结束和评分流程。复习会话的正式评分恒纳入复习调度。
- 列表默认按 due_at 升序，过滤 status、due 范围、是否到期、掌握度、知识点、题目、题库；只隐藏软删除题目。摘要按 stats.timezone 计算 due_now/due_today/overdue/next_due_at、active/paused/mastered 数，并返回只读 SM-2 参数与 `review.include_exams`。
- 复习历史/事件接口按 created_at 区间（YYYY-MM-DD，stats.timezone）和题过滤，分页。

## 10. 考试

### 10.1 组卷

- 试卷：`title` 非空；`description` 可选；`duration_minutes` 1–1440；`total_score` 可选，若提供必须等于题目分值和，否则取计算值；`publish` 默认为 false（草稿，显式发布才可开始）；`bank_ids` 若提供须存在且未删除，否则从选中题目的快照题库推导。
- 手工：`questions=[{question_id, score}]` 非空、题目不重复、score>0、题目必须可用；`question_count` 和 `total_score` 由服务计算；`exam_questions` 顺序按请求顺序，固定当前版本。
- 随机：`groups=[{count, score_each, bank_ids?, category_ids?, knowledge_point_ids?, types?, difficulties?}]`；count/score>0；题型/难度合法；分组按输入顺序处理，每次从全局可用候选中排除此前已选题目后抽样；组内候选不足返回 409，详情含 `group_index`、该组 `available`/`requested` 和全部分组诊断；不创建部分试卷。种子：请求可选，未提供时生成并存入 `assembly_config_json`；跨组不重复；组间顺序按分组顺序，组内按种子抽取顺序。
- 组卷随机使用与练习相同的 SplitMix64 Fisher–Yates；同一 seed 和同一候选集产生确定性结果。
- `exam_questions` 固定 `question_version_id`、`order_no`、`score`；总分等于所有 score 之和；`question_count` 等于题目数。
- 试卷创建/更新必须保证 `exam_questions` 与总额一致；题库字段保存 `bank_ids_json`。

### 10.2 编辑、归档、恢复

- `PUT /exams/{id}` 只有在没有任何 attempt（包括 in_progress）时允许；重新组卷/替换 exam_questions；已有 attempt 时 409。已发布且无 attempt 可编辑，编辑后仍保持请求的 publish 状态。
- `DELETE /exams/{id}` 归档：`status='archived'`，不设置/不依赖 `deleted_at`；保留 exam_questions 和 attempts；可重复调用（幂等）。归档不能开始。
- 归档试卷默认不出现在列表；`status=archived` 可查。详情和 attempt 历史仍可读取/查看。
- `POST /exams/{id}/restore`：仅 archived 且无任何 attempt 时恢复为 draft；有 attempt 时 409（历史考试不可重新进入组卷/编辑流程）。恢复后再 publish 才可开始。
- 旧能力保留：手工组卷、随机组卷、草稿/发布、归档、重新发布（通过恢复为 draft 后 publish）。

### 10.3 开始与快照

- 只有 `status='published'` 且未归档/未删除的试卷可开始。开始创建新的 `exam_attempt` 和 `practice_session`（`session_type='exam'`, `mode='paper'`, `exam_id`），每次调用都是新尝试；同一试卷允许多个 in_progress。
- 开始快照：固定 exam_questions 的顺序与版本（可用请求 `shuffle_questions=true` 按新 seed 洗牌后固定到本次 session refs，seed 存 config）；固定每题分值和总分；`deadline_at=now+duration_minutes*60_000`；`exam_attempts.max_score=exam.total_score`。之后的题目编辑/归档不影响该 attempt 内容。
- 开始不因题目后来被归档/删除而重新校验（快照已固定）；但试卷本身归档后不能开始新尝试。
- 开始响应包含 attempt id、session id、deadline、总分、题目列表（无答案/解析）和 question 分值。
- 开始可选幂等键；相同键重放同一 attempt；无键时两次调用产生两个 attempt（允许）。

### 10.4 作答与交卷

- 考试作答复用 `POST /practice/sessions/{id}/answers`：必须 `attempt.status='in_progress'` 且 `now < deadline_at`；截止后 409。保存/提交不会把考试会话当练习结束。
- 考试提交只通过 `POST /exams/attempts/{attempt_id}/submit`，不接受练习的 submit/finish/pause/resume。
- 手动提交（`now < deadline_at`）：
  - 校验所有最新 draft 中的客观题图片作答：若该题有图片/附件但缺合法结构化答案，整体拒绝 422，详情含题目 ID，不改变任何状态。
  - 无任何答案的题目：创建空答案（`submission_status='submitted'`, `answer_mode='text'`），生成 `method='rule'`、confirmed、0 分的记录（主观题也按无有效作答规则 0 分）；客观题用空输入得到 0。
  - 主观题有效作答：按第 12 节触发 AI；无 AI/能力失败生成 failed 记录，不阻塞提交。
  - 客观题有效/无效结构性答案：合法则规则评分；文本模式的不合法草稿在保存时已被拒绝。缺标准答案的题目生成 failed 记录。
  - 所有最新答案与规则评分/ job 在同一事务内写入；attempt 状态与 session 结束在同一事务内完成。AI job 只创建，不等待。
- 超时提交（手动请求在 deadline 后到达，或 sweeper 触发，`submit_reason='timeout'`）：使用同一内部提交路径，但**跳过**客观题图片结构化检查；缺失结构化/无效/无作答的客观题按 0 分规则确认；主观题有效内容仍走 AI，无有效内容规则 0 分。这是与手动提交的显式差异。
- 提交设置 `submitted_at=now`、`submit_reason=manual|timeout`、`duration_ms=max(0, now-started_at)`；考试 session 置 finished、finalize `active_duration_ms`、记录 summary。session 的 `finished_at` 与 attempt `submitted_at` 同事务。
- 提交幂等：带相同键回放；无键时已 submitted/confirmed 返回 409；重复请求不能产生重复答案、评分或 job。超时 sweeper 的并发通过 `UPDATE ... WHERE status='in_progress' AND deadline_at <= now` 条件 claim + SQLite 立即写锁保证只有一个生效。
- 考试不提供暂停/恢复/取消；`cancelled` 状态保留不用。

### 10.5 超时 sweeper

- 不新增 JobKind；在共享 bootstrap 中创建 `ExamExpirySweeper`，由 server 和 Tauri 启动（与 worker 并列的后台任务）。每 15 秒扫描一次，读取当前 `exam.auto_submit_on_timeout`；为 false 时不自动交卷。
- sweeper 调用 `ExamService::sweep_expired(now)`：以条件 UPDATE/事务 claim `status='in_progress' AND deadline_at <= now` 的 attempt，批量处理，循环直到无到期；使用与手动提交相同的内部超时路径。单进程用 single-flight 防止重入，多进程/多实例仍由条件写保护。
- 自动交卷不可绕过正式评分规则：仍创建/应用规则评分、AI job/failed、正式派生；只是跳过客观图片结构化提交门禁。
- 应用重启后 sweeper 重新扫描；已提交/已确认/已归档跳过。自动交卷设置为关闭时，过期 attempt 保持 in_progress，用户仍可在截止后发起手动提交（会被判定为 timeout）；答案保存仍被 deadline 拒绝，UI 明示。
- 不记录用户答案/图片/密钥；只记录 attempt 数量和安全错误摘要。

### 10.6 正式分、状态与揭晓

- attempt 状态：`in_progress → submitted → confirmed`；`submitted` 表示已交卷但仍有未确认评分；全部题目的最新答案都有 current confirmed 后进入 confirmed（`confirmed_at` 首次设置后不因后续 adjust 清除）。缺答案/失败/待确认/rejected 均保持 submitted。
- `raw_score` = 当前最新答案的 current grading 的 raw 之和（含 pending/rejected 的 raw，空为 0，round 6）；`confirmed_score` = 当前 confirmed 的 final 之和；`max_score` = 试卷总分。`reconcile` 在每次正式评分变化、提交、确认时触发。
- 考试正式结果只在 attempt `confirmed` 后揭晓：
  - in_progress：只显示题目/选项/本人答案/附件/deadline/剩余时间；不显示答案/解析/分数/评分状态明细（可显示本人已保存）。
  - submitted（未确认）：显示“阅卷中”、本人答案/附件、待确认/失败/驳回数量；不显示正确/错误、参考解析、raw/confirmed 分数。
  - confirmed：显示正式分、每题最终分、正确答案、参考解析、评分理由（若存在）。
- 任何考试详情/答案 API 必须在服务端裁剪未揭晓字段，不能依赖前端隐藏。
- 历史考试的快照/attempt 不随题目编辑改变；归档只影响新尝试；改分可更新尚未确认的正式分，已确认 attempt 的调整会更新正式分但保持 confirmed 状态。
- 错题和复习：考试正式评分按正常规则进入错题；复习由 `review.include_exams` 决定是否纳入。

## 11. 统计

### 11.1 冻结口径

- 统计单元：每个 `(session, question)` 的最新确认作答（第 4 节 D-01）。只取 current confirmed；draft/cancelled 不计；答案必须有 submitted_at。
- `answer_count` = 单元数；`correct_count` = 客观题满分或主观题 ratio >= `stats.subjective_correct_ratio`；`wrong_count` = answer_count - correct_count。`attempt_count` = 所有已提交非 draft 答案数（包括被新 attempt 取代的）；不按正确性筛选。
- 日期归属：
  - 答案/正确/错误/尝试：所选答案的 `submitted_at` 按 `stats.timezone` 转本地日期；
  - 练习/复习会话数、学习时长：`practice_sessions.started_at` 当日，`status='finished'`，练习/复习分别计数；学习时长为所有 finished 类型（practice/review/exam）的 `active_duration_ms` 之和；
  - 考试数：`exam_attempts.confirmed_at` 当日且 status=confirmed；
  - 复习次数 `review_count`：所选单元中 session_type='review' 的数量。
- 分数汇总：`confirmed_score_sum`/`max_score_sum` 来自所选单元；`accuracy` = correct/answer；`score_rate` = score/max。
- 题型 breakdown：按版本快照的 `type`；知识点 breakdown：按版本快照的 `knowledge_points[].id`（附名称），一个答案关联多个知识点时分别计入。
- 题库过滤：
  - 答案指标按版本快照 `bank_id`；
  - 练习会话数/时长按 `practice_sessions.bank_id`（未选题库的跨库会话在题库过滤下不计）；
  - 复习会话按 refs 版本快照中的题库（任一匹配）；
  - 考试按 `exams.bank_ids_json`；
  - 无题库过滤时每个会话/考试只计一次；按题库过滤时同一跨库对象可在多个题库过滤下分别出现（UI 说明）。
- 错题分布（统计/错题页）用当前错题聚合与当前题目元数据；不混入错题计数到答案正确率。未掌握/已掌握、按题型/题库统计实时计算。
- 统计只计入确认结果；pending/failed/rejected 不进入 answer_count/正确/分数；考试未确认不计入 exam_count，但已确认的单个答案可以进入答案统计（明确口径）。未作答的考试题在交卷时被创建为空答案并规则 0 确认，因此会计入这些指标（与旧行为一致）；练习未作答不计。

### 11.2 缓存、状态与重建

- `learning_daily_stats` 是可重建缓存；`learning_stats_state` 记录 timezone/threshold/caliber_version。统计入口先比较 state 与当前设置，不一致或缺失则全量重建。
- 正式变更时在同一事务内重算受影响日期：
  - 确认/改分：新、旧“最新确认作答”的 submitted 日期、会话 finish 日期（若结束摘要更新）、考试 confirmed_at 日期（若状态变化）；
  - 提交规则评分：新答案的提交日期及被取代的旧最新确认答案的日期；
  - 会话结束：started_at 日期；
  - 考试确认：confirmed_at 日期；
  - 删除错题/修改掌握/收藏不重算统计（它们不进入上述指标）。
- `stats.timezone` 或 `stats.subjective_correct_ratio` 更新后立即触发全量重建；若重建失败，state 仍不匹配，下一次统计读写强制作废缓存并重建，绝不返回旧口径数据。
- 题库过滤的统计实时计算；无题库过滤使用缓存。全量 rebuild 删除并重建所有日期行，更新 state 和 `rebuilt_at`。
- `GET /statistics/overview`：区间/全时段汇总 + by_type；没有 from/to 时 all-time。`GET /statistics/trends`：日/周（周一起始）序列；默认最近 30 天。`GET /statistics/knowledge-points`：知识点 breakdown。`GET /statistics/mistakes`：当前错题分布。`POST /statistics/rebuild`：显式全量重建，返回重建行数/state。
- 默认日期范围与参数校验：日期为 `YYYY-MM-DD`；from/to 不得反转；trends/KP 默认最近 30 天；overview 未提供范围时为全时段。
- Dashboard 的学习概览使用总览/到期/错题摘要；统计页使用趋势和 breakdown；所有数字明确标注"仅确认"。

## 12. AI 评分与图片识别

### 12.1 用途、绑定与能力

- 扩展 `AiPurpose`：`text_grading`、`image_recognition`、`image_grading`；与已有 `knowledge_extraction`、`question_generation` 一起出现在 AI 绑定设置与界面。绑定清理/引用检查必须包含新用途。
- `image_grading` 和视觉兜底 `image_recognition` 必须解析到 `capabilities.vision.supported == true` 的模型；不满足时，图片评分/识别不发起请求，返回明确失败或 ModelCapability。文本评分不强制视觉。
- AI Provider/Model 仍是 Phase 4 的加密密钥、能力探测、usage 和绑定模型；不增加新的 Provider 类型。
- AI 绑定 UI 显示 5 个用途；对图片用途标注需要视觉能力；绑定本身允许保存，实际使用前强制校验（设置页可提示不兼容）。
- 模型/ Provider 在评分成功时写入 grading 记录的 provider_id/model_id/名称快照；作业 payload 保存所用 model_id，执行时按该 id/绑定解析，避免中途换绑定导致不可解释。

### 12.2 多模态消息与 Prompt

- 扩展 `AiMessage` 支持图片输入（建议新增 `images: Vec<AiImagePart>{media_type, data_base64, ...}`；无图片时保持字符串 content，有图片时序列化为 OpenAI-compatible content 数组）。`AiChatRequest` 其余字段不变。
- Prompt Builder 增加 `text_grading_messages`、`image_grading_messages`、`image_recognition_messages`；默认实现放 `aqb-ai`，API/服务不拼 prompt。
- 文本评分输入：题目版本快照（stem/options/type/reference_answer/scoring_rubric/review 上下文，不含本地路径）、答案文本、满分。图片评分输入额外附处理图（或内存降采样图）；混合答案按第 12.4 节路由。识别输入附图片，只要求转写，不要求解题。
- AI 输出严格校验：
  - 评分类返回 JSON：`score`（有限数，0..max）、`reason`（非空、有长度上限）、可选 `scoring_points`、`loss_reason`、`suggestions`、`confidence`（0..1）。缺字段/类型错误/分数越界/空理由视为无效响应（重试后仍失败则 failed），不得截断成合法分。
  - 识别返回 JSON `{text}`（或由约定解析器解析文本）；空文本视为本图无结果。
  - 使用既有 `parse_json_object`/json_mode 能力；不使用模型输出作为最终确认。
- AI 内容限制：只发送必要的题目/答案/图片；不发送密钥、主密钥、本地路径、其他用户数据。图片使用处理图或内存降采样；单张 AI 图片建议 ≤2 MiB，超过则降采样/重编码，无法满足则失败。
- 不持久化 prompt、原始响应、图片 data URL；日志/usage 仅记录安全元数据（用途、模型、token、耗时、状态/错误码）。错误消息脱敏、截断。
- 视觉失败/无视觉能力时：图片评分不伪装成文本评分结果；有文本时可按第 12.4 节显式回退文本评分，无文本时 failed + 人工。

### 12.3 识别流程

- 识别是 `image_recognition` job，作用的答案必须是 draft 且至少有一个活动附件。触发接口接受 `attachment_ids?` 和 `method: auto|ocr|vision`（默认 auto）。
- 同一答案存在未完成识别 job 时返回 409，错误详情包含当前 `job_id`，不创建重复任务。触发成功后设置答案/附件 `recognition_status='pending'`、`recognition_job_id=job.id`。
- `auto`：优先本地 OCR；OCR 不可用或该图结果为空时，若 `image_recognition` 有视觉模型则逐图回退视觉 AI；否则该图失败。`ocr` 只允许本地 OCR，`vision` 只允许视觉 AI，二者能力不满足时在触发阶段返回明确错误，不创建假成功任务。
- 本地 OCR 复用 Phase 4 的 Tesseract 调用、语言诊断、超时和路径脱敏；不并行复制第二套 OCR 实现。答案 OCR 失败不得破坏原始文件或答案文本。
- job handler 在外部 OCR/AI 调用后，在带 job fence 的短事务中写入各附件的 `ocr_text`、`ocr_confidence`、`recognition_source`、`recognition_status`，聚合 `answer.recognized_text`，设置 `recognition_status='recognized'`（至少一图成功）或 `failed`。不写 `answer_text`/`answer_json`。
- 识别结果必须人工确认：`POST /practice/answers/{id}/recognition/confirm`，body `{text: string}`（必填、trim 非空、长度上限）写入草稿 `answer_text`、`recognition_status='confirmed'`、`recognition_confirmed_at=now`；不自动填结构化客观答案，客观题仍需用户选择并保存 `answer_json`。
- 识别状态是草稿辅助信息；提交后不可重新识别/确认。提交时若识别 job 尚未完成，提交事务取消该 job，并把答案聚合状态收束为 `recognized`（已有识别文本）或 `failed`（没有可用文本），同时把仍为 pending 的附件标记为 failed；晚到写入被 fence/“仍为 draft”检查拒绝。已完成的识别文本保留为附件/答案元数据，但不自动作为答案。
- 附件新增/删除/处理改变会使相关识别结果失效：清除受影响附件/聚合的识别状态；已确认的 `answer_text` 保留，但确认标记清除，需要重新识别/确认。仅排序不失效。
- 无 OCR 且无视觉模型时，用户仍可手工输入答案；UI 展示本地 OCR/视觉绑定可用性和失败原因。

### 12.4 图片评分与回退

- 主观题提交时按答案内容选择：
  1. 有活动图片附件且图片评分用途解析到支持视觉的模型 → `image_grading`（同时带 evaluate 的文本，若有）。
  2. 否则若有非空答案文本 → `text_grading`（纯文本评分；图片可能存在但本次不送入视觉模型）。评分详情/列表通过关联 job 的 kind 标明本次是 text_grading；规则评分 job_id 为空。
  3. 否则 → 立即创建 failed 记录，失败码 `vision_unavailable`，提示人工评分/检查模型；不创建 job。
- 在创建 job 前必须解析对应用途；若绑定缺失、模型/Provider 禁用、视觉能力不满足或模型不可用，直接创建 failed 记录（不创建 job），失败码为 `ai_binding_unavailable` 或 `vision_unavailable`；人工仍可改分或修复绑定后重判。
- 主观题无图片、有文本 → `text_grading`；无文本无图片由提交校验处理（练习拒绝/考试按空规则 0）。
- 客观题一律规则判分；有图片也只要求结构化答案，图片评分用途不用于客观题。
- AI 评分的 raw 只在成功 job 后写入 pending_confirmation；失败/取消不产生 raw 假值。人工可在 failed/pending 等状态 adjust；确认后才进入正式分。
- AI 评分失败不阻塞考试提交或练习提交；考试保持 submitted，待人工处理。

### 12.5 Job 执行与终态同步

- 注册 `text_grading`、`image_grading`、`image_recognition` 三个 handler；job 与业务状态变更在同一事务创建。禁止在数据库事务中等待 AI/OCR。
- handler 执行前用 job fence 在短事务中把 answer 的 grading_status 从 queued 更新为 grading（识别则保持 pending/更新 job 进度）；执行 OCR/AI；成功后用同一 fence 和 job_id 唯一索引落记录；失败/重试由 worker 处理。
- 当 worker 将 job 置为终态 failed/cancelled（包括重试耗尽、handler 缺失、lease 过期回收、显式取消）时，扩展 Phase 4 的 job 终态同步：
  - 评分 job：若无该 job_id 的 grading 记录，且 answer.grading_job_id 仍匹配、answer 仍 submitted、无 current 记录，则创建 failed 记录（保留 job_id、method=ai、max、attempt、failure_code/message），answer 置 failed；不重复创建。
  - 识别 job：仅当 answer 仍为 draft 且 `answer.recognition_job_id` 匹配时，将 pending 附件/答案置 failed；已提交答案由提交事务收束识别状态，终态同步不写；不写答案文本。
- 成功 handler 与终态同步都必须 idempotent：同 job_id 唯一索引、job fence、answer.job id 匹配、唯一 current/latest 约束。晚到/陈旧 handler 不得覆盖新 attempt、新重判或已确认记录。
- 作业日志只记录安全 code/元数据；AI usage 记录通过 `AiService` 的通用记录接口写入 `ai_usage_logs`（request_type 为对应用途，related_entity 为 answer，不存图片/prompt）。
- worker/handler 重启恢复、取消、超时、重试和 lease 回收沿用 Phase 4 机制，不新增队列。

## 13. 幂等、并发与一致性

- 关键写操作可选 `Idempotency-Key`（HTTP header；Tauri 命令同名可选参数）：
  - 创建练习/复习会话、创建考试、开始考试 attempt、提交练习、提交考试、确认/改分/驳回/重判评分。
- 幂等键长度/字符校验；`scope` 含目标和操作；`request_hash` 为规范化请求 DTO 的 SHA-256（无序 JSON 键不影响）；同 key+同 hash 回放写入时的成功响应；同 key+不同 hash 返回 409；失败不占用 key。
- 幂等检查在事务中先于任何可变状态校验/副作用；回放返回存储响应，不重新检查当前状态。幂等记录与业务变更同事务插入。复用时客户端应为同一用户动作复用同一 key。
- 自然幂等同时存在：提交只处理 draft（空重复返回成功、无副作用）；confirm/confirm 第二次因状态冲突；考试已 submitted 重复提交 409；重判没有旧 current 时使用旧记录状态约束；规则评分 job 同 job_id 唯一；错题/复习按 grading/event key 去重。
- 所有正式写事务立即写锁；并发请求返回 409/等待后成功，不返回 500。并发测试至少覆盖：两个提交、两个评分确认、两个考试提交/超时扫描、两个开始考试幂等重放、两个注册识别、两个重判、两个任务领取（已有）、两个重建。
- 正式派生采用“事务内重算”，学习事件/ReviewEvent 是审计和重建依据；重算逻辑必须可由正式记录完整重现，测试通过清空派生表再重建验证。
- 只追加触发器保护 `learning_events`/`review_events`/`grading_adjustments`；业务代码不删除这些行。题目/资料/会话只软删除或不物理删除；附件软删除保留文件。
- 统计缓存与正式记录在同一事务更新；统计 state 不一致时任何读路径强制全量重建后再读。设置变更触发的重建与设置写入顺序明确，失败时不会返回旧口径。

## 14. API、Tauri 与 Web

### 14.1 HTTP API（均以 `/api/v1` 为前缀）

**练习/图片**

| 方法/路径 | 说明 |
|---|---|
| `POST /practice/preview` | 同创建选择逻辑，只读诊断 |
| `POST /practice/sessions` | 创建练习会话；幂等键 |
| `GET /practice/sessions` | 过滤 session_type/status/bank_id/exam_id，分页 |
| `GET /practice/sessions/{id}` | 会话详情，按揭晓规则裁剪 |
| `POST /practice/sessions/{id}/answers` | 保存草稿（整体覆盖/新 attempt） |
| `POST /practice/sessions/{id}/submit` | 提交指定/全部非空草稿；幂等键 |
| `POST /practice/sessions/{id}/pause` | 暂停 |
| `POST /practice/sessions/{id}/resume` | 恢复 |
| `POST /practice/sessions/{id}/finish` | 结束，`auto_submit`；有草稿时需 true |
| `POST /practice/answers/{id}/attachments` | Base64 上传图片（可多张） |
| `PUT /practice/answers/{id}/attachments/order` | 重排 |
| `PUT /practice/answers/{id}/attachments/{attachment_id}` | 旋转/裁剪/压缩处理（整体替换参数） |
| `DELETE /practice/answers/{id}/attachments/{attachment_id}` | 软删除 |
| `GET /practice/attachments/{attachment_id}/content?variant=original|processed` | 返回 `{mime_type, content_base64}`，不暴露路径 |
| `POST /practice/answers/{id}/recognition` | 创建 OCR/视觉识别 job |
| `POST /practice/answers/{id}/recognition/confirm` | 人工确认/写入回答文本 |

**阅卷**

| 方法/路径 | 说明 |
|---|---|
| `GET /grading` | 当前评分记录 + 进行中答案条目；过滤 status/method/session/exam/question |
| `GET /grading/{id}` | 评分详情（答案、题目、附件、调整历史、失败信息） |
| `POST /grading/{id}/confirm` | 确认；幂等键 |
| `POST /grading/{id}/adjust` | 人工改分；`score`,`reason`；幂等键 |
| `POST /grading/{id}/reject` | 驳回；`reason`；幂等键 |
| `POST /grading/{id}/regrade` | 重判 AI；幂等键 |
| `POST /grading/batch-confirm` | 批量确认，逐项结果；不设批次键 |

**错题/收藏/复习**

| 方法/路径 | 说明 |
|---|---|
| `GET /mistakes` | 过滤 mastered/bank/type/分页 |
| `PATCH /mistakes/{id}` | `{mastered?, note?}` |
| `GET /favorites` | 过滤题库/题型/question_id/分页；只返可见题 |
| `POST /favorites` | `{question_id, note?}` |
| `PATCH /favorites/{id}` | 修改备注 |
| `DELETE /favorites/{id}` | 硬删除 |
| `GET /reviews` | 调度列表（due/status/题库/掌握度等） |
| `GET /reviews/summary` | 到期/掌握/暂停计数与只读策略 |
| `GET /reviews/{id}` | 调度详情 + 当前状态 |
| `GET /reviews/{id}/events` | 单题 ReviewEvent |
| `GET /reviews/events` | 全局历史（日期范围/题目/分页） |
| `POST /reviews/{id}/pause` | 暂停 |
| `POST /reviews/{id}/resume` | 恢复 |
| `POST /reviews/{id}/master` | 人工掌握 |
| `POST /reviews/{id}/reopen` | 重新学习 |
| `POST /reviews/sessions` | 创建到期/手动复习会话；幂等键 |

**考试**

| 方法/路径 | 说明 |
|---|---|
| `GET /exams` | 过滤 status/分页；默认隐藏 archived，`status=archived` 可查；attempt 历史仍可由 attempt 端点读取 |
| `POST /exams` | 手工/随机组卷；幂等键 |
| `GET /exams/{id}` | 试卷详情（含快照题与 attempt 概要） |
| `PUT /exams/{id}` | 仅无 attempt 时重新组卷 |
| `DELETE /exams/{id}` | 归档，幂等 |
| `POST /exams/{id}/restore` | 仅无 attempt 的归档试卷恢复为 draft |
| `POST /exams/{id}/publish` | draft → published |
| `POST /exams/{id}/attempts` | 开始 attempt；可选 `shuffle_questions`；幂等键 |
| `GET /exams/attempts` | 按 exam/status 分页 |
| `GET /exams/attempts/{id}` | attempt 详情，按揭晓规则裁剪 |
| `POST /exams/attempts/{id}/submit` | 交卷；幂等键 |

**统计/设置**

| 方法/路径 | 说明 |
|---|---|
| `GET /statistics/overview` | 区间/全时段汇总 + by_type |
| `GET /statistics/trends` | day/week 趋势 |
| `GET /statistics/knowledge-points` | 知识点 breakdown |
| `GET /statistics/mistakes` | 错题分布 |
| `POST /statistics/rebuild` | 全量重建 |
| `GET /settings/learning` | 四项学习设置 + 只读 SM-2 参数/统计口径状态 |
| `PUT /settings/learning` | 更新四项设置，校验并处理统计重建 |

- 列表分页默认 page=1、page_size=20，clamp 1..200；所有列表有稳定排序和总数。
- 路径 ID 仅接受非空字符串；不存在/软删除对象按资源返回 404；不可见题目在新建/收藏/练习中选择不到。
- 错误统一 envelope `{code, message, data?, request_id}`；为候选不足、缺结构化答案等提供 `data`。既有错误仍 data=null。状态码：400 参数、404 不存在、409 状态/并发/候选不足/幂等冲突/模型能力、413 文件过大、415 类型不支持、422 校验、503 本地能力不可用。
- 幂等键通过 `Idempotency-Key` header；长度 1..128，非法返回 400。Tauri Command 接收同名可选参数。
- 请求体大小：附件上传路由单独提升到可容纳 Base64 的 64 MiB；单图 ≤10 MiB、每题活动附件 ≤5 张、总活动字节 ≤25 MiB；解码后/像素上限由服务器校验，超限返回 413/422。
- DTO 不包含本地相对/绝对路径；附件内容仅通过受控内容端点/命令返回。答案/题目/解析在未允许揭晓时不会出现在响应 JSON 中。

### 14.2 Tauri

- 新增 `commands_learning.rs`（练习/评分/错题/收藏/复习）、`commands_exams.rs`、`commands_statistics.rs`（含学习设置）或按现有模块拆分；所有命令是薄适配，只转发 Application。命令名与 Web client 一一对应。
- 注册到 `invoke_handler`；错误继续转为 `CommandError`，扩展可选 `data`。命令参数使用 snake_case；幂等键为可选 `idempotency_key`。
- 写操作与 HTTP 使用同一 application 方法、同一事务、同一 job/worker；不通过 localhost HTTP。
- 桌面测试：命令契约测试（参数/响应字段）、幂等回放、错误 data、图片内容、考试超时 sweeper 与 worker 共享装配。worker 仍由 setup 启动；sweeper 也由 setup 启动。

### 14.3 Web

- 统一 `AqbClient` 新增 namespace：`practice`、`grading`、`mistakes`、`favorites`、`reviews`、`exams`、`statistics`、`settings`（学习）；HTTP 与 Tauri 两实现同步，mock client 全量覆盖。
- 新契约文件建议 `lib/contracts/learning.ts`、`exams.ts`、`statistics.ts`；复用现有分页/DTO 命名、TanStack Query、RHF+Zod、Table、Sonner、QueryState/空态/错误态模式。
- 图片内容以 `{mimeType, base64}` 读取后转 data URL 显示；不在 query cache 中长期保存大图；上传/识别/阅卷轮询在离开页面时停止。
- 使用 `useQuery` + 条件 `refetchInterval` 轮询进行中的 AI/识别 job（无 SSE）；终态后停止并刷新对应详情/列表。失败展示明确状态与重试/人工入口，不假装成功。
- 页面与路由：

| 路由 | 页面职责 |
|---|---|
| `/practice` | 模式/过滤/题库/分类/知识点/题型/难度/count/自定义题目/种子；预览可用数；会话列表与打开 |
| `/practice/sessions/:id` | 题目导航、答题、附件上传/处理/排序、识别与确认、保存/提交、暂停/恢复/结束、已提交题揭晓、摘要；复习会话复用 |
| `/grading` | 过滤、进行中/待确认/已确认/驳回/失败列表、批量确认、轮询 |
| `/grading/:id` | 答案/附件/题目参考/评分建议/评分点/失败原因/调整历史；确认/改分/驳回/重判 |
| `/mistakes` | 错题列表、掌握切换、备注、尝试错题练习 |
| `/favorites` | 收藏列表、备注、删除、开始收藏练习 |
| `/reviews` | 到期/暂停/掌握摘要、列表、到期/手动复习启动、事件历史、手动操作 |
| `/exams` | 试卷列表与创建/编辑（手工与随机组卷、预览诊断/种子） |
| `/exams/:id` | 试卷快照、发布/归档/恢复、开始、attempt 列表；无 attempt 才可编辑 |
| `/exams/attempts/:id` | 考试作答、倒计时显示、交卷、阅卷中状态、正式结果揭晓、轮询确认 |
| `/statistics` | 日期/题库过滤、汇总、趋势（Recharts）、题型/知识点 breakdown、错题分布、重建 |
| `/` | 更新为 Phase 5 学习总览：到期复习、活动错题、今日/近期答案/准确率、快捷入口；保留运行状态 |
| `/settings` | 新增“学习设置”卡片（四项 + 只读 SM-2 参数 + 重建统计），保留引擎诊断 |
| `/ai/providers` | 绑定区扩展到 5 个用途，图片用途标注视觉要求/不兼容提示 |
| `/questions/:id` | 增加收藏/取消收藏入口（调用 favorites）与状态显示 |

- 导航：`practice/grading/mistakes/favorites/reviews/exams/statistics` 全部改为 `ready` 并指向新路由；保留已有 active/alias 逻辑；路由测试覆盖所有 ready 目标。
- 页面遵循 Base Nova 视觉、响应式/移动端单列、无装饰性动画；答题区域优先可读性；长时间操作不丢草稿/不误提交；危险动作（改分、删除收藏、归档、结束会话）有确认或清晰提示。
- 配置/统计设置只做本阶段四项，明确标记“其余设置将在 Phase 6 接入”，不伪装完整配置。
- 不新增 SSE、不引入路由级代码分割要求（除非构建警告需处理）；不改变既有页面契约。

## 15. 安全与隐私

- API/Tauri 不返回附件相对路径、绝对路径、OCR 引擎路径、Prompt、图片 data URL、密钥、主密钥；错误详情也遵守。
- 附件文件存 Answers 区（UUID 文件名），内容接口通过附件 ID 查库并做路径范围校验；拒绝绝对路径、`..`、符号链接逃逸；不静态暴露数据目录。
- 文件类型按真实解码/魔数校验，不只信扩展名；限制单图大小、数量、总字节和像素数，防止解压炸弹；处理失败不留下半成品/孤儿记录。
- 题目可见性和考试揭晓在服务端裁剪；进行中考试不返回答案/解析；提交后未确认不返回分数/正确答案。
- AI 日志、job 日志、usage、错误只记录安全元数据；图片仅以受控 data URL 发送给配置的 Provider，不落库。用户答案/题干不进入系统日志。
- AI Key 仍由 Phase 4 的加密存储/解密边界管理；不进入前端或任务结果。模型/Provider 禁用、绑定缺失、OCR 缺失时有明确失败，不伪装成功。
- 设置校验：时区必须是有效 IANA；阈值 (0,1]；布尔严格；无效值不写入。统计重建不泄露数据。
- 图片识别/评分任务与附件所有权校验，不能通过猜测 ID 读取他人数据（虽然当前单用户，仍保持边界）。
- SQL 全部参数绑定；动态排序字段白名单；分页大小 clamp。
- 新依赖的最小权限/版本锁定；不引入网络服务或遥测。

## 16. 测试与验收

### 16.1 测试层次

- **Domain 单元测试**：八种选择/顺序/种子可复现/预览与创建一致；custom 去重与缺题；count/边界；空草稿；各题型规则判分（含填空部分分、缺失/多余空、非法标准答案）；SM-2 精确序列、质量映射、暂停/人工掌握/改分重放、考试纳入；错题聚合/掌握/删除；统计口径/时区/DST/阈值/周分组；考试状态与正式分。
- **Application/Repository 集成测试（临时 SQLite）**：会话生命周期/计时/自动提交；提交原子性与幂等；AI job 创建与终态失败/取消/重试耗尽/lease 回收；附件上传/处理/排序/删除/识别确认；评分动作状态表/并发冲突/幂等回放；错题/收藏/复习；考试组卷/快照/开始/提交/超时/多 in_progress；统计缓存/重建/题库过滤；设置变更重建；Migration 6 从旧库升级/新库迁移/FK/触发器；追加表不可变。
- **并发测试**：两个相同/不同 key 的创建/提交/确认/考试开始/交卷/超时扫描/重判/识别触发；断言无重复记录、无重复分数、只有一个成功或回放；冲突为 409。
- **API/Tauri 契约**：路由/状态码/错误 envelope+data；幂等 header/命令参数；DTO 不含路径/密钥；未揭晓字段确实缺失；批量确认部分成功；图片端点 base64/大小/类型；Tauri 命令参数/响应对齐；sweeper/worker 共享装配。
- **Web Vitest**：每页面加载/空态/错误/重试/关键动作；练习 runner 各题型/保存/提交/暂停/结束/揭晓；附件上传/处理/识别轮询/确认；阅卷 actions/批量/轮询；错题/收藏；复习到期/手动/事件/手动操作；考试组卷/开始/交卷/阅卷中/正式揭晓；统计筛选/图表/重建；设置四项保存/校验；Dashboard；AI Provider 新用途；路由/导航 ready；轮询在终态/离开后停止。
- **契约防回归**：不泄露未揭晓答案/分数；AI pending 不进入正式统计/错题/复习/考试；重复提交不重复计分；历史考试不被题目编辑改变；ReviewEvent 可追溯。

### 16.2 真实验证

- 真实 Poppler/Tesseract 环境（Phase 4 已验证）用于答案图片 OCR；真实 Tauri debug no-bundle 构建。
- 使用隔离数据根启动最终 server，配置本地假 OpenAI-compatible 服务，覆盖文本评分、视觉识别、图片评分、JSON/视觉能力探测和 usage；覆盖 AI 超时/失败/取消。
- HTTP 全流程：创建题库/多题型题目 → 练习八模式/预览/自定义/随机种子 → 草稿/提交/重复提交 → 客观规则 → 主观 AI pending/confirm/adjust/reject/regrade/batch → 图片上传/旋转裁剪压缩/OCR/确认识别/图片评分 → 错题/掌握/收藏 → 到期复习/手动操作/ReviewEvent → 手工/随机组卷/快照/多 attempt/交卷/正式分/超时 sweeper → 统计/设置/重建 → 校验未揭晓裁剪、权限/错误、幂等重放、数据库约束与无重复。
- 数据核对：Migration 6、表/索引/触发器、FK check、无重复 current/latest、重复提交后单条评分、题目编辑后历史考试题面不变、ReviewEvent 追加、统计只含 confirmed、AI 失败有 failed 记录、任务终态同步。
- 脱敏扫描：API 响应、server 日志、job 日志/结果、usage、数据库文本列不出现测试 API Key、主密钥、数据根路径、图片 data URL、prompt。
- Tauri Xvfb + openbox + D-Bus（不使用 Wayland）使用隔离 app-data 启动，运行/截图 Phase 5 页面（练习/会话/阅卷/错题/收藏/复习/考试/attempt/统计/设置/AI Provider），检查真实数据。
- 全量门禁：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、Web lint/typecheck/test/build、Tauri debug no-bundle；记录精确数量/日志。
- 仓库卫生：legacy 路径无 diff；无遗留 TODO/FIXME（排除构建产物）；`git diff --check`；`AGENT_EXECUTION.md` 未修改；不自动 push/merge。

### 16.3 验收矩阵

| 验收点 | 验证 |
|---|---|
| 8 种练习模式完整；preview/create 一致；固定版本/分值 | 领域+集成+HTTP+Web |
| 练习保存/提交/暂停/恢复/结束/自动提交/计时 | 领域+集成+API+Web |
| 客观题规则公式正确；主观题不误用规则 | 领域表驱动+集成 |
| AI 建议必须人工确认；无 AI/失败不伪装 | 集成+API+真实假 AI/无绑定 |
| 重复提交不产生重复成绩/错题/复习 | 并发+幂等+DB 唯一 |
| 图片上传/处理/OCR/视觉兜底/人工确认 | 集成+真实 Tesseract/假视觉 AI+Tauri |
| 评分的确认/改分/驳回/重判/批量与审计 | 集成+API+Web |
| 改分/驳回后错题/复习/考试/统计最终一致 | 集成+重建验证 |
| 错题不因答对消失；掌握/复发正确 | 领域+集成 |
| 收藏只允许可见题、重复冲突、不可见隐藏 | 集成+Web |
| SM-2 公式/质量映射/ReviewEvent/暂停/掌握 | 领域向量+集成+HTTP |
| `review.include_exams` 只影响后续正式评分；到期包含 mastered | 集成+设置 |
| 考试组卷/跨组去重/候选不足诊断/编辑冻结 | 领域+集成+API |
| 考试快照不受题目编辑影响 | 集成+HTTP+DB |
| 考试提交/超时/幂等/正式分/揭晓策略 | 集成+并发+sweeper+Web |
| 统计只取确认；latest 口径/尝试次数；时区/阈值重建 | 领域+集成+设置+HTTP |
| Tauri/HTTP 一致；错误一致；幂等一致 | 契约测试+真实运行 |
| 页面齐全、导航 ready、移动端不溢出 | Vitest+截图 |
| 旧目录/AGENT 未改；测试/格式/Clippy 全过 | 门禁+仓库卫生 |

## 17. 文档与交付

- 本文档（`docs/PHASE_5_DESIGN.md`）批准后进入 `docs/PHASE_5_PLAN.md`。
- 实施计划按任务拆分，每个任务有文件/测试/提交边界；实现过程中按计划更新 checkbox/ledger。
- 最终报告 `docs/PHASE_5_REPORT.md` 按 AGENT §18 十节记录：目标、完成、文件、修改、架构/决策、测试/证据、结果、未完成/延期、已知问题、下一阶段。
- 更新 `NEXT_README.md`；保留旧项目说明；不修改旧 docs/README。
- 截图存 `docs/screenshots/phase5-*.png`，包含练习、会话、阅卷、错题/收藏、复习、考试组卷/详情/attempt、统计、设置与 Dashboard。
- 报告记录：假 AI/真实 Tesseract 版本与用法、迁移/数据核对、并发/幂等/脱敏结果、独立审查发现与修复、全量门禁精确数量。
- 独立整分支审查：由 fresh subagent 针对 `main..phase-5-learning`，只报 Critical/Important；修复并补回归测试后重跑全量。
- 合并仍等待用户明确确认；不自动 push/merge。

## 18. 非目标与延期

- SSE/Last-Event-ID（Phase 6；本阶段使用轮询）。
- OpenAPI 生成/TypeScript 自动生成（Phase 6）。
- 异步导入导出、备份/恢复、LAN 安全、服务器单进程 worker 与 API 整合（Phase 6；Phase 5 使用已有 worker）。
- Settings 完整配置/审计（Phase 6；Phase 5 仅四项学习设置）。
- 真实外部 AI 凭据联网验收（环境限制）。
- 三平台打包/离线引擎资源/安装升级（Phase 7）。
- 答案图片绘制标注、公式编辑/渲染、自动结构化手写公式。
- SM-2 以外策略、复习计划手动改 due、跨设备学习同步。
- 考试取消、监考/防作弊、暂停考试。
- 题目/资料/附件的物理清理。
- 复习计划/错题的全量重建 API（本阶段提供统计 rebuild；错题/复习通过正式记录重算，若未来需要可复用同一领域函数）。

## 19. 建议的实施计划边界

1. Domain 学习模型 + Migration 6 + 领域纯函数/测试。
2. SQLite 原子命令/仓储/学习事件/幂等/统计状态 + 迁移与并发测试。
3. 练习会话/预览/作答/提交/规则判分/生命周期/摘要。
4. 图片存储/处理/OCR 复用/识别 job/确认 + 附件内容端点。
5. AI 用途/绑定/多模态消息/prompt/job handler/终态同步/usage。
6. 评分动作/调整/重判/批量/派生重算/评分列表。
7. 错题/收藏。
8. SM-2/ReviewEvent/手动操作/复习会话/复习汇总。
9. 考试组卷/编辑/归档/开始快照/交卷/超时 sweeper/正式分/揭晓。
10. 统计服务/缓存/重建/设置 + Dashboard 数据。
11. API 路由/错误 data/幂等 header + Tauri Commands/契约测试。
12. Web client/契约/mock + 练习/阅卷/错题/收藏/复习页面。
13. Web 考试/统计/设置/Dashboard/AI Provider/收藏入口 + 路由/导航。
14. 真实验证、全量门禁、Tauri 截图、独立审查、报告与文档收尾。

计划阶段再细化为可独立提交的任务、精确文件清单、测试命令和每步验收。

## 20. 待批准事项

请确认以下产品/工程口径；批准后我才会写实施计划并开始实现：

1. 方案 A：正式变更同步事务重算，AI/识别 job 异步产生建议/文本；不采用异步 outbox。
2. 统计采用“每会话每题最新确认作答”，另存 `attempt_count`；练习/复习/考试按上述口径归属日期和题库；错题/复习按所有当前确认评分计算。
3. 考试结果只在全部当前 confirmed 后揭晓；练习/复习提交后展示正确答案，但不把未确认 AI 原始分当正式分。
4. 到期复习包含 mastered 且已到期的可用题；人工掌握在暂停/恢复中保留，只有新的未满分正式结果（包括改分后变为未满分）或人工重新学习会解除；正确的后续评分不解除。
5. SM-2 参数本阶段固定，仅四项学习设置暴露；`review.include_exams` 不追溯改写已有调度/事件。
6. 评分中不创建无 raw 的 pending 记录；阅卷列表额外展示 queued/grading 的答案条目；AI 失败/取消由 job 终态同步产生 failed 记录，可人工改分或重试。
7. 错题行在无任何当前确认未满分评分时删除；这会清除该题人工备注/掌握状态，改分前 UI 必须提示。
8. 归档试卷保留全部历史；无 attempt 时可恢复为草稿再发布；有 attempt 时归档为终态。
9. 允许在现有错误 envelope 上增加可选 `data`（不改变既有错误码/数值）；为本设计中的候选不足、缺失结构化答案等提供结构化诊断。
10. 图片支持旋转/裁剪/压缩与 OCR/视觉兜底；未确认识别文本不自动写入答案；附件限制为单图 10 MiB、每题 5 张、总 25 MiB（实现计划可调整常量但需记录）。

批准后我将：
- 提交设计文档；
- 使用 `writing-plans` 编写 `docs/PHASE_5_PLAN.md`；
- 按计划实现、测试、真实验证和独立审查；不自动 push/merge。

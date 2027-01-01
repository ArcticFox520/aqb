# AQB Phase 0：领域规格（旧行为契约与目标基线）

- 目的：把旧系统已经存在的业务规则、状态机、边界条件和必须保持的行为固化成可实现、可测试的规格。
- 定位：本文是 **行为规格**，不是最终数据库设计；具体表名/字段在 Phase 2 依据本文和 `AGENT_EXECUTION.md` 重新设计。
- 来源：`backend/app/models/*`、`backend/app/services/*`、`backend/app/workers/*`、`backend/tests/*`、`docs/architecture.md`、`docs/api.md`。
- 标记约定：
  - **现行**：旧代码当前确实如此；目标实现必须知道。
  - **目标**：重构后必须满足或需要在 Phase 2 冻结的要求。
  - **待确认**：旧行为存在缺陷/歧义，不能静默照搬；已列入第 10 节。
- 配套功能清单见 [FEATURE_MATRIX.md](FEATURE_MATRIX.md)；风险与迁移路线见 [CURRENT_PROJECT_AUDIT.md](CURRENT_PROJECT_AUDIT.md) 和 [MIGRATION_PLAN.md](MIGRATION_PLAN.md)。

---

## 1. 通用语言与聚合边界

| 术语 | 旧实体/实现 | 目标领域对象 | 说明 |
|---|---|---|---|
| 题库 | `QuestionBank` | `QuestionBank` | 题目、分类、知识点的归属容器 |
| 分类 | `Category` | `Category` | 题库内的树形分类 |
| 知识点 | `KnowledgePoint` | `KnowledgePoint` | 题库内的树形知识点；可合并、可 AI 提取 |
| 标签 | `QuestionTag` | `QuestionTag` | 全局标签；与题目多对多 |
| 题目 | `Question` + `QuestionVersion` | `Question` / `QuestionVersion` | 主行保存当前内容；版本保存不可变内容快照 |
| 题目来源 | `QuestionSource` 字段 + `QuestionVersion.snapshot` | `QuestionSource` 值对象 | 资料、页码、摘录、来源快照 |
| 资料 | `Document` + `DocumentPage` | `Document` / `DocumentPage` | 上传资料与逐页解析结果 |
| 文档块 | 旧系统无持久化实体 | `DocumentChunk`（建议） | 长文索引/生成用块；Phase 2/4 决定 |
| AI 服务商 | `AiProvider` | `AiProvider` | Base URL、加密 Key、启用、探测结果 |
| AI 模型 | `AiModel` | `AiModel` | 模型名、参数、能力声明 |
| AI 用途绑定 | `app_settings.ai.purpose_bindings` | `AiPurposeBinding` | 逻辑配置，不一定是独立表 |
| 生成任务 | `AiTask(type=question_generation)` + `Question.ai_task_id` | `Generation` / `GenerationItem` | 目标应有独立生成批次语义，避免把 AI 执行任务、题目归属和审核批次混在一起 |
| 练习会话 | `PracticeSession(session_type=practice/review/exam)` | `PracticeSession`（练习/复习）与 `ExamAttempt`（考试） | 旧系统共用一张会话表；目标可拆分为独立考试尝试聚合，但必须复用同一快照/作答语义 |
| 作答 | `AnswerRecord` | `PracticeAnswer` / `AnswerAttempt` | 一次答题尝试，固定题目版本 |
| 答案附件 | `AnswerAttachment` | `AnswerAttachment` | 图片原图/处理图、识别结果 |
| 评分 | `GradingResult` + `GradingAdjustment` | `GradingRecord` / `GradingAdjustment` | 当前评分、历史评分、人工改分流水 |
| 错题 | `WrongQuestion` | `Mistake` | 按题目聚合；当前只有聚合状态，没有逐次错题事件 |
| 收藏 | `Favorite` | `Favorite` | 按题目唯一 |
| 复习计划 | `ReviewRecord` | `ReviewSchedule` | 每题当前 SM-2 状态 |
| 复习事件 | 旧系统无独立事件表 | `ReviewEvent`（建议新增） | append-only 调度记录，满足“可追溯” |
| 考试试卷 | `ExamPaper` + `ExamQuestion` | `Exam` / `ExamQuestion` | 组卷、版本和分值固定 |
| 考试尝试 | `ExamRecord` + 关联会话 | `ExamAttempt` | 一次开始→提交→确认；固定试卷、deadline、分数 |
| 后台任务 | `BackgroundTask` + `BackgroundTaskLog` | `Job` / `JobLog` | 持久化队列；旧的 AiTask 与 BackgroundTask 有双向关系，目标应简化 |
| 备份 | `BackupRecord` | `BackupRecord` | 手动/自动/pre_restore，含 manifest 与恢复状态 |
| 设置 | `app_settings` | `AppSettings` | 白名单、校验、审计 |
| 学习统计缓存 | `learning_daily_stats` | 可选缓存 | 不是权威数据源 |

**聚合边界建议：**

- 内容聚合：`Question` 是版本与来源的聚合根；`QuestionBank`/`Category`/`KnowledgePoint` 是独立聚合，通过 ID 引用。
- 文档聚合：`Document` 是页/块的聚合根；解析任务通过 Job 应用服务驱动。
- 生成聚合：`Generation` 是 AI 生成与审核批次；生成项可以是题目草稿或与 `Question` 的关联；不能因为生成进程失败而把部分题目伪装成完整批次。
- 练习聚合：`PracticeSession` 管理作答尝试与当前状态；单题提交/评分是明确用例。
- 评分聚合：`GradingRecord` 拥有评分建议、确认状态和调整记录；`PracticeAnswer`/`ExamAttempt` 通过 ID 引用。
- 复习聚合：`ReviewSchedule` 是当前状态，`ReviewEvent` 是历史事件；学习派生不应重复应用同一事件。
- 考试聚合：`Exam` 定义试卷；`ExamAttempt` 固定题目版本、分数、deadline 与提交结果。
- 系统聚合：`Job`、`BackupRecord`、`AppSettings`、`AiProvider`/`AiModel` 独立。

---

## 2. 实体目录

### 2.1 内容域

#### QuestionBank

- 字段（现行）：`name`（非空）、`description`、`sort_order`、`status`（`active/archived`）、软删除。
- 规则（现行）：
  - 未删除范围内名称唯一。
  - 创建默认 `active`。
  - 存在未删除分类或未删除题目时不能删除；删除为软删除并置 `archived`。
- 目标：名称/删除冲突语义保留；考虑唯一性大小写/空白归一化；删除策略须与恢复一致。

#### Category

- 字段：`bank_id`、`parent_id`、`name`、`description`、`sort_order`、软删除。
- 规则：
  - 父分类必须属于同题库。
  - 不能移动到自身或后代（防环）。
  - 同一父节点下名称唯一（根与非根分别约束）。
  - 存在未删除子分类或未删除题目时不能删除。
- 目标：树结构操作必须事务化；所有列表过滤必须排除软删除。

#### KnowledgePoint

- 字段：`bank_id`、`parent_id`、`name`、`description`、`origin`（`manual/ai/import`）、来源资料/AI 任务/页码/摘录、`status`（`active/merged/archived`）、`merged_into_id`、`sort_order`、软删除。
- 规则：
  - 父节点同题库、同层同名唯一；不能成环。
  - `merged` 节点不可编辑；合并源/目标必须同题库且 active。
  - 合并时迁移题目关联，保留/合并主知识点标记；冲突的子节点同名要拒绝。
  - 合并只把源置 `merged` 并指向目标；旧版本快照中的源 ID 可能失效。
  - AI 提取仅按根节点名称精确 upsert；已存在只补空 description。
- 目标：合并与版本引用策略需明确（见待确认 D-08）；历史内容应可解释。

#### QuestionTag

- 字段：`name`（NOCASE 唯一）。
- 规则：全局标签、大小写不敏感唯一；题目关系多对多；标签可硬删除，旧系统和旧版本可能悬空引用。
- 目标：若版本要可恢复，标签删除必须是软删除或版本保存名称快照；需冻结策略。

#### Question

- 字段：
  - 归属：`bank_id`、`category_id`。
  - 内容：`type`、`stem`、`options`、`answer_json`、`reference_answer`、`explanation`、`difficulty`、`default_score`、`scoring_rubric`。
  - 审核：`review_status`、`reviewed_at`、`rejected_reason`。
  - 生命周期：`status`、软删除。
  - 来源：`created_via`、`ai_generated`、`ai_task_id`、`source_document_id`、来源页码/摘录/快照。
  - 版本：`current_version_no`。
  - 关系：知识点/主知识点、标签。
- 题型：
  - `single_choice / multiple_choice / true_false / fill_blank / short_answer / calculation / comprehensive`。
- 答案契约（现行）：

| 类型 | 选项 | answer_json | reference_answer |
|---|---|---|---|
| single_choice | ≥2 项，key 唯一 | 字符串，等于选项 key | 可选 |
| multiple_choice | ≥2 项 | 非空字符串数组，key 唯一、无重复 | 可选 |
| true_false | 禁止非空选项 | bool | 可选 |
| fill_blank | 禁止非空选项 | 非空字符串数组，或仅 reference_answer | 可替代答案数组 |
| short_answer / calculation / comprehensive | 禁止非空选项 | 不约束 | 必须非空 |

- 难度：`easy/medium/hard`。
- 分值：`default_score > 0`。
- 评分标准：数组，每项必须有非空 `point`、数值 `score >= 0`、可选 description。
- 规则：
  - `bank_id` 必须存在；`category_id` 必须同题库。
  - 知识点必须存在、同题库、active、未删除；主知识点必须在知识点列表中。
  - 标签必须存在。
  - 来源页码为正整数、去重排序；来源资料在创建/新快照时校验存在。
  - 编辑不能切换题库；来源字段编辑时不改，保留快照。
  - 只有创建、内容/关系变化、导入、AI 生成、版本恢复生成版本；无变化不生成版本。
- 现行默认：手动创建/导入 `approved`；AI 生成 `pending_review`；数据库不强制“AI 来源 = pending”。

#### QuestionVersion

- 字段：`question_id`、`version_no`、`snapshot_json`、`change_type`（`create/edit/import/ai_generate/restore`）、`change_note`、`created_at`。
- 快照（现行）：`bank_id, category_id, type, stem, options, answer_json, reference_answer, explanation, difficulty, default_score, scoring_rubric, knowledge_point_ids, primary_knowledge_point_id, tag_ids, source_document_id, source_page_numbers, source_snapshot, source_excerpt`。
- 不包含：审核状态、生命周期状态、`created_via`、AI 任务、时间戳、外部名称/描述。
- 规则：
  - `(question_id, version_no)` 唯一，`version_no > 0`。
  - 旧版本只增不改；作答/试卷固定版本 ID。
  - 版本恢复需要重新校验快照内容，且追加新版本（`change_type=restore`）。
  - 没有触发器保证版本行不可变；没有 `question.current_version_no` 与版本表的外键一致性约束。
- 目标：明确版本快照是否自包含；至少保证：
  - 历史作答/考试引用的内容不可变；
  - 版本号与当前版本一致由 Domain 保证；
  - 版本历史 UI/恢复可解释；
  - 版本与外部关系（标签/知识点）删除策略明确。

#### QuestionSource

- 现行字段：资料 ID、来源页码数组、摘录、来源快照（资料 ID/标题/原文件名/页码）。
- 提交来源：AI 生成返回的页码必须落在允许页码集合；知识点来源优先。
- 目标：来源引用不可暴露本地文件路径；资料删除/编辑后，题目详情需显示快照/已删除状态；不伪造来源。

### 2.2 资料域

#### Document

- 字段：题库 ID（可空）、标题、原文件名、存储文件名、相对路径、扩展名、MIME、大小、SHA-256、状态、页数/已解析页数/OCR 页数、解析配置、错误、最新任务、开始/结束时间、软删除。
- 状态（现行）：`uploaded → queued → parsing → parsed / partially_parsed / failed / cancelled`。
- 规则：
  - 扩展名与魔数校验；单文件/请求大小限制；原文件名只展示、落盘名 UUID。
  - 上传时若 `auto_parse=true` 进入 `queued`；有 active 解析/OCR 任务时普通触发 409，`force=true` 取消后新建。
  - `latest_task_id` 是当前任务栅栏；重试旧任务需满足 latest 条件。
  - 删除为软删除并取消 active 任务；旧实现不删除磁盘文件。
- 目标：文件生命周期（删除/清理/孤儿回收）必须定义；不向客户端暴露路径。

#### DocumentPage

- 字段：页码、状态（`pending/succeeded/failed/skipped`）、提取方式（`text/ocr`）、文本、OCR 置信度、图片相对路径、尺寸、字符数、错误。
- 规则：
  - `(document_id, page_no)` 唯一；页码 ≥1。
  - PDF/图片有页图；Office 无法生成页图时不可 OCR。
  - OCR 失败保留旧页内容（现行 OCR handler），解析失败会写 failed。
  - 全量解析重建所有页；子集解析只重建所选页并补 pending 页。
  - 成功/部分成功/失败的状态由页汇总决定；任务结果与文档状态可能口径不同（见风险）。

#### DocumentChunk（目标建议）

- 旧系统无持久化实体；只存在 AI 请求内的字符分块。
- 目标需要明确：
  - 是否持久化文档块用于生成/检索；
  - chunk 与页码/字符区间/版本的关系；
  - 重建/删除策略；
  - 是否引入全文/向量索引（当前没有）。
- 若 Phase 2/4 决定不做持久化 chunk，必须在设计文档中记录“生成时内存分块”的局限和截断行为。

### 2.3 AI 域

#### AiProvider

- 字段：名称、Base URL、API Key 密文、末 4 位提示、超时、最大重试、自定义 Header、启用、最后测试时间/状态/消息、软删除。
- 规则：
  - 未删除名称唯一；超时 >0、重试 ≥0。
  - API Key 加密存储；API 不返回密文/完整 Key；仅返回提示与 has。
  - 删除被用途绑定的 Provider 需要 `force` 或先解绑；级联软删除模型。
  - 主密钥丢失/解密失败时相关 API 返回 503（旧码 50301），不能静默当无 Key。
- 目标：更严格的 Base URL/出站安全策略、密钥轮换（`key_version` 预留）、Header 脱敏、密钥存储跨平台方案。

#### AiModel

- 字段：Provider、模型名、显示名、上下文窗口、最大输出、默认温度、能力 JSON、启用、最后探测时间/状态、软删除。
- 规则：同 Provider 下名称唯一；能力为 `{capability: {supported, source, checked_at, note}}`；vision=true 是图片识别/图片判分硬门禁；json_mode=true 才发送 JSON mode。
- 目标：明确是否需要结构化输出运行时；上下文窗口/token 预算；模型能力校验一致性。

#### Generation

- 现行由 `AiTask(type=question_generation)` 承担：
  - 字段：provider/model 快照、资料、参数 JSON、结果 JSON、结果数量、错误、时间、关联实体、后台任务。
  - 生成项：`Question` 以 `ai_task_id` 关联，初始 `pending_review`；审核接口在生成批次下。
- 目标领域建议：
  - 独立 `Generation` 批次（参数、来源、模型、状态、创建/结束时间）。
  - `GenerationItem`（生成题目内容、校验状态/警告、审核结果、对应 Question ID）。
  - 不把“AI 执行任务”“审核批次”“题目归属”全部混在 `AiTask` 一张表。
  - 保留生成结果不足、部分成功、零有效题失败、失败不伪造题目的语义。

#### AiUsage

- 字段：任务/Provider/Model 快照、请求类型、状态、请求/响应时间、延迟、HTTP 状态、tokens、错误、上游请求 ID、关联实体、metadata。
- 规则：每次 HTTP 尝试一条；成功/错误/超时区分；记录用量用于统计。
- 目标：按租户/任务/用途聚合；成本/Token 预算；脱敏；不记录密钥/完整 prompt 敏感内容（或按隐私策略）。

### 2.4 学习域

#### PracticeSession

- 字段：`session_type`（`practice/review/exam`）、模式、标题、题库、考试试卷、状态、配置、题目引用 JSON（题目、版本、分数、版本号）、题目数、当前索引、开始/最后活动/暂停/结束时间、活跃时长、active_since、摘要。
- 模式（现行）：`sequential/random/knowledge/difficulty/type/wrong/favorite/custom/due/manual/paper`。
- 状态：`in_progress / paused / finished / cancelled`；旧系统 `cancelled` 无写入路径。
- 规则：
  - 创建时固定每题的 `question_version_id` 和本次分值。
  - 新练习候选必须 `approved + active + 未删除`。
  - 8 种练习模式；custom 必须全部可用；非 custom 不足 count 冲突；只有 random 打乱。
  - 练习可暂停/恢复/结束；考试拒绝练习接口的暂停/恢复/结束/提交。
  - 有草稿时结束需 `auto_submit=true`；练习无服务端倒计时。
  - 活跃时长为墙钟累计，没有空闲截断。
- 目标：拆分考试尝试聚合后，练习/复习与考试仍共享“版本快照 + 作答”规则；应明确空闲/暂停计时口径。

#### PracticeAnswer（旧 `AnswerRecord`）

- 字段：会话、题目、题目版本、题索引、attempt_no、状态（`draft/submitted/graded/grading_failed/cancelled`）、作答方式（`text/image/mixed`）、答案文本/JSON、识别状态/文本/任务/确认时间、`is_latest`、用时、提交/评分时间。
- 规则：
  - `(session, question, attempt_no)` 唯一；同会话同题最多一个 latest；提交后新保存产生新 attempt。
  - 客观题必须有合法结构化 answer_json；主观文本要有文本；图片题可无文本。
  - 草稿保存是整体覆盖；只有 draft 可变；提交后不可改附件/答案。
  - 提交只处理最新 draft；重复提交不重复处理。
- 目标：不要在 `AnswerRecord.status` 中混合“提交完成/评分建议存在/正式确认”；用独立状态/聚合表达（待确认 D-03）。

#### AnswerAttachment

- 字段：作答、排序、原/处理相对路径、MIME、大小、SHA、宽高、旋转、裁剪/压缩参数、识别状态/OCR 文本/置信度/来源/任务。
- 规则：
  - draft-only 上传/处理/排序/删除；真实图片格式校验；单张大小限制；路径必须在 answers 目录内。
  - 处理图优先用于识别/判分；删除是软删除且旧文件不清理。
- 目标：附件数量/总量限制；处理图/原图生命周期；软删除/清理策略；避免 data URL 过大。

#### GradingRecord（旧 `GradingResult`）

- 字段：作答、题目、attempt_no、is_current、method（rule/ai）、status（pending_confirmation/confirmed/rejected/superseded）、raw/final/max 分数、评分点、理由/失分/参考答案/建议/置信度、Provider/Model/AI 任务快照、确认/驳回时间与原因。
- 规则：
  - `(answer_record, attempt_no)` 唯一；每作答最多一个 current。
  - 规则评分立即 confirmed；AI 评分先 pending_confirmation。
  - 确认只允许 pending，raw 必须存在；确认后 final=raw。
  - 改分允许 pending/rejected/confirmed，写调整记录；改分直接变 confirmed。
  - 驳回只允许 pending，final 清空。
  - 重判：confirmed 拒绝；pending 旧结果 superseded；rejected 旧结果不再 current。
  - 正式分/错题/复习/统计/考试只看 current + confirmed。
- 目标：把“评分建议”“人工决定”“正式分”“派生态”明确拆分；改分重算派生态。

#### GradingAdjustment

- 字段：评分、作答、改前/改后分、原因、改分时间。
- 规则：只追加；改分审计；旧实现没有校验 adjustment 的 answer 必须等于 grading 的 answer。
- 目标：强制一致性；改分原因必填；改分后重算错题/复习/统计/考试；保留不可变审计。

#### Mistake（旧 `WrongQuestion`）

- 字段：题目、最后版本、错误次数、首/末错误时间、最后作答/评分/会话、原因、备注、掌握状态/时间。
- 规则：
  - 每题全局一条；只在当前 confirmed 且 final<max 时记录；满分为正确、不记录；同一 grading 去重。
  - 答对不自动删除/取消掌握；人工可标记掌握；新错误重新激活。
  - 旧实现无逐次错题事件表。
- 目标：明确错误事件是否保留以支持历史/改分；至少保留最后引用与统计口径；改分后要重算。

#### Favorite

- 字段：题目、备注。
- 规则：每题全局一条；只能收藏 visible 题；重复收藏冲突；硬删除；题目变不可见时列表不显示。
- 目标：题目删除/版本编辑后的收藏行为明确。

#### ReviewSchedule（旧 `ReviewRecord`）

- 字段：题目、due_at、interval_days、ease_factor、repetitions、lapses、mastery_level、last_reviewed_at、last_quality、last answer/grading、strategy、status（active/paused/mastered）。
- 规则：
  - 每题全局一条；当前确认评分会更新；同一 grading 幂等。
  - `review.include_exams` 控制考试是否纳入；`review.strategy.include_exams` 无效。
  - 当前状态由 SM-2 结果与 status 组成；`paused` 保持 paused。
  - 没有逐次历史；`last_reviewed_at` 实际是评分确认时间。
- 目标：增加 ReviewEvent（建议）；明确题目版本/时区/改分策略。

#### ReviewEvent（目标建议）

- 字段：题目、ReviewSchedule、触发评分/作答、quality、改前/改后 interval/ease/reps/lapses/mastery/status、due_at、时间、策略版本。
- 规则：追加不可变；同一评分/改分版本只记一次；用于“复习记录可追溯”。

### 2.5 考试域

#### ExamPaper（目标 `Exam`）

- 字段：标题、描述、题库范围、状态（draft/published/archived）、组卷方式（manual/random）、组卷配置、总分、时长、题目数、软删除。
- 规则：
  - manual：题目不重复、每题分数 >0、总分等于题目分数之和；题目必须可用。
  - random：分组题数/每题分值 >0；题库/分类/知识点/题型/难度过滤；跨组不重复；不足返回冲突诊断。
  - 有考试记录后禁止修改；删除是归档；旧更新接口可重新发布归档试卷（需冻结）。
- 目标：试卷版本/快照策略；组卷种子；归档/恢复语义；不静默改变已有考试。

#### ExamQuestion

- 字段：试卷、题目、题目版本、顺序、分值。
- 规则：题目版本固定；`(paper,question)`、`(paper,order)` 唯一；跨考试历史不受题目编辑影响。
- 目标：题目版本必须属于该题；总分一致性由 Domain 保证。

#### ExamAttempt（旧 `ExamRecord`）

- 字段：试卷、关联练习会话、状态（in_progress/submitted/confirmed/cancelled）、提交原因（manual/timeout）、开始/deadline/提交时间、用时、max/raw/confirmed 分数、确认时间。
- 规则：
  - 仅 published 试卷可开始；每次开始产生新尝试；允许多个 in_progress。
  - 开始固定题目版本/分值；`deadline=now+duration`；考试作答截止后拒绝保存。
  - 手动提交检查客观图片缺结构化答案；超时自动提交绕过该检查。
  - 所有题目当前 confirmed 才把尝试置 confirmed；raw 包含所有 current raw；confirmed_score 只含 confirmed final。
  - 重复提交已完成记录冲突；无请求幂等键。
- 目标：正式分/揭晓时机；原子超时 claim；并发 attempt 处理；取消尝试是否支持。

### 2.6 系统域

#### Job

- 字段：类型、状态、优先级、payload/result、progress、attempt/max_attempts、retry_of、cancel_requested、timeout、related entity、worker/lease/heartbeat、error、时间戳。
- 类型（现行声明）：12 种；实际 11 个 handler。
- 状态：`pending/running/succeeded/partial/failed/cancelled`。
- 规则：claim 原子；租约/心跳；取消协作；重试限制；重启恢复；错误分类；日志。
- 目标：禁止只靠内存队列；区分 IO/CPU/原生进程工作；SSE；幂等；优雅关闭；`document_analysis` 去留。

#### BackupRecord

- 字段：文件名、相对路径、大小、SHA-256、状态、类型（manual/auto/pre_restore）、是否包含 uploads、任务、备注、错误、创建/完成/删除/恢复时间与次数。
- 规则：归档含 SQLite 快照 + manifest + 可选 uploads；排除 key/log/backup/.env；保留策略排除 pre_restore；恢复校验/维护锁/pre_restore/回滚。
- 目标：恢复状态机持久化；进度/取消；解压限额；签名/加密可选；崩溃恢复。

#### AppSetting

- 25 个白名单键（见第 6.12 节）；校验后整批写入；保存后失效缓存；时区变化重建统计；没有版本/审计。
- 目标：权限/审计/缓存一致；清理重复 `review.include_exams` 语义。

---

## 3. 状态机

### 3.1 题目审核

```text
手动创建/导入 ──▶ approved
AI 生成 ──▶ pending_review ──confirm──▶ approved
                         └──reject───▶ rejected
```

- 只有 pending 可以 confirm/reject；审核动作不生成版本；rejected 旧系统没有重新送审。
- 已 approved 的 AI 题编辑后仍保持 approved（旧行为）；当前目标必须明确是否重新送审（待确认 D-04）。
- 约定“正式可用” = `review_status=approved AND status=active AND deleted_at IS NULL`。

### 3.2 题目生命周期

```text
active ──delete(soft)──▶ archived + deleted_at
archived/deleted ──restore──▶ active + deleted_at NULL
```

- 归档不改变审核状态；恢复不重新校验题库/分类/知识点是否已删除。
- 目标：恢复必须保证所有引用仍有效，或显式处理失效引用。

### 3.3 文档与页

```text
Document: uploaded ─▶ queued ─▶ parsing ─▶ parsed
                                        ├▶ partially_parsed
                                        ├▶ failed
                                        └▶ cancelled
Page: pending ─▶ succeeded / failed / skipped
```

- 解析任务全量/子集重建页；OCR 失败保留旧页，解析失败写 failed。
- 重试/重新解析会创建新任务并更新 latest_task_id。
- 目标：文档状态与任务结果要有一致定义，避免“任务 failed 但文档 parsed/partial”的歧义。

### 3.4 Job

```text
pending ─claim─▶ running ─succeed─▶ succeeded
                      ├─partial──▶ partial
                      ├─cancel───▶ cancelled
                      ├─fail─────▶ failed
                      └─transient─▶ pending(attempt+1) ─▶ ... ─▶ failed
pending ─cancel─▶ cancelled
```

- 租约过期按 attempt/cancel 状态重排/失败；handler 必须协作检查取消。
- 取消 running 只置请求，最终由 handler/runner 定状态。
- 目标：任何最终写入必须有 attempt/worker 所有权栅栏；重启后一致恢复。

### 3.5 作答与评分

```text
Answer: draft ─submit─▶ submitted ─rule/AI success─▶ graded
                              └──────────────▶ grading_failed
                                             └─reject/regrade ...
Grading: pending_confirmation ─confirm─▶ confirmed
                         ├─reject──▶ rejected
                         └─regrade─▶ superseded（旧 pending）
          confirmed ──regrade?──▶ 409（旧规则：只可人工改分）
```

- 规则评分直接 confirmed；AI 评分 pending_confirmation。
- 旧实现 answer 在 AI pending 时就变 `graded`；reject 不回退；目标应拆状态（D-03）。
- 同一作答可有多次评分 attempt，但只有一个 current。

### 3.6 复习

```text
ReviewSchedule: active ──manual pause──▶ paused ──manual resume──▶ active
                    ├──manual mastered──▶ mastered
                    └──SM-2 schedule──▶ active/mastered（paused 保持）
```

- 每个确认评分触发调度；同一 grading 不重复；改分目标应重算（D-02）。
- `mastered_interval_days` 是判定阈值；不是永久锁定，后续可再次到期。

### 3.7 考试

```text
ExamAttempt: in_progress ──submit──▶ submitted ──all current confirmed──▶ confirmed
                               └──timeout autosubmit──▶ submitted ...
cancelled（旧模型声明但无写入路径）
```

- 提交后不可再修改答案；正式结果要求全部题目当前 confirmed。
- `raw_score` 可包含 pending/rejected 的 raw；`confirmed_score` 只含 confirmed。
- 目标：明确正式结果、揭晓时机、取消/重试超时并发。

### 3.8 备份

```text
BackupRecord: pending ─▶ running ─▶ succeeded
                         ├───────▶ failed
                         └───────▶ deleted（手工删除）
pre_restore: 由恢复流程同步创建，独立于普通保留清理
```

- 恢复不是后台任务，旧实现是同步 HTTP 请求。
- 目标：建议持久化恢复状态机，支持进度/取消/崩溃恢复。

---

## 4. 核心不变量（必须由 Domain/Application 保证）

### INV-01 题目版本与历史

- 历史作答、考试、评分必须绑定不可变题目版本/快照；题目编辑不得改变已发生历史。
- 每次有效内容修改必须生成新版本；无变化不生成；恢复版本也生成新版本。
- 版本引用的内容和关系必须可解释；删除标签/合并知识点必须不破坏历史语义。

### INV-02 审核门禁

- AI 生成的题目初始必须是 `pending_review`。
- 只有人工确认/批准后，AI 题才可进入正式题目查询、练习、复习、考试组卷。
- 拒绝/删除的待审核题不得出现在正式题目查询中。
- 旧系统手动/导入题免审；目标若保留该规则必须记录，不得误认为“全部题目都强制审核”。

### INV-03 作答/提交幂等

- 重复提交同一答题不得产生重复作答/评分记录。
- 同一会话同一题最多一个最新作答、每条作答最多一个当前评分。
- 提交必须原子化或具备可补偿语义，不能出现“部分题提交、部分未提交”而接口表现为失败。
- 关键写操作目标必须有请求级幂等键或明确冲突语义。

### INV-04 评分正式性

- 只有 `current + confirmed` 的评分进入正式成绩、错题、复习、统计和考试正式分。
- AI 建议分在人工确认前不得成为正式分。
- 改分必须保留审计，并保证正式分/错题/复习/统计/考试最终一致。
- 已确认评分不能通过普通重判覆盖；只能人工改分或明确的受控流程。

### INV-05 错题与复习

- 错题只在确认评分未满分时产生；同一评分只计数一次。
- 错题聚合不能因答对自动消失；掌握由人工/明确规则控制；复发重新激活。
- 复习计划必须有明确 due、interval、ease、重复/遗忘状态。
- 同一评分只产生一次复习调度；改分目标需重算（D-02）。
- 复习事件必须可追溯（ReviewEvent，D-09）。

### INV-06 考试快照与幂等

- 考试开始必须固定题目版本、题目顺序、每题分数、总分、deadline。
- 历史考试不受题目后续编辑影响。
- 考试提交必须幂等；重复提交/并发超时提交不得产生重复成绩。
- 考试正式分只在所有题目当前 confirmed 时成立。
- 超时/自动交卷与手动交卷必须遵循同一答题/门禁规则（或显式记录例外）。

### INV-07 任务持久化与所有权

- 任务不能只存在内存；必须持久化状态、租约、attempt、日志。
- 任务写入必须有 worker/attempt 栅栏；新任务不得被旧任务结果覆盖。
- 重启后待处理/过期任务必须可恢复；取消/重试/失败状态可追踪。
- CPU 密集/原生进程任务不得阻塞 Tokio 核心线程。

### INV-08 备份与恢复

- 备份必须是一致数据库快照；manifest 记录版本、时间、文件哈希与上传范围。
- 恢复必须验证归档、完整性、版本兼容、哈希；失败不得破坏当前数据。
- 恢复前创建 pre_restore；替换后失败可回滚。
- 恢复期间不得有并发写/任务领取；极端情况下重启可安全处理。
- 主密钥不进入普通备份。

### INV-09 安全与访问边界

- 默认只监听 127.0.0.1；LAN 监听必须显式开启。
- LAN 必须有 Token/配对、Origin/CORS、CIDR、限流、上传限制、安全日志。
- AI Key/主密钥不得返回前端或进入日志；API 不暴露本地敏感路径。
- 文件系统中数据目录不得作为静态资源公开。

### INV-10 数据一致性与时区

- ID 统一 UUID；时间统一 UTC；同一项目禁止混用秒/毫秒。
- 数据库事务保证关键写入一致性；不得在事务内执行 AI/OCR/网络请求。
- 日统计/复习日界按 `stats.timezone`；存储仍是 UTC 时间戳。
- 所有查询必须明确软删除可见性，避免漏写过滤。

### INV-11 离线与平台

- 断网时题库、题目、资料本地解析/OCR、练习、评分、错题、收藏、复习、考试、统计、备份恢复必须可用；AI 云端功能是联网可选能力。
- Windows/macOS/Linux 的 OCR/文档解析/字体/公式/图表资源必须可离线安装/打包，不得依赖 CDN。

---

## 5. 业务规则细目

### 5.1 题目选择与练习

- 可用题目条件：`review_status=approved`、`status=active`、`deleted_at IS NULL`。
- 过滤维度：题库、分类（默认含子树）、知识点、题型、难度；错题模式要求 `mastered=0`；收藏模式要求有收藏。
- 8 种练习模式：
  - `sequential`：按题库、分类排序、创建时间顺序。
  - `random`：可复现的随机种子；仅此模式打乱。
  - `knowledge/difficulty/type/wrong/favorite`：按条件过滤后取最旧优先（旧行为）。
  - `custom`：必须全部题目可用；保持请求顺序；**忽略 count**（旧行为，待确认）。
- 非 custom 候选不足 count 返回冲突（`available/requested`）；custom 缺题返回校验错误。
- 会话创建固定版本与题目分值；没有作答草稿预生成。
- 预览必须与创建使用同样的规则（目标修复旧 preview/start 差异）。

### 5.2 作答与提交

- 作答方式：`text/image/mixed`。
- 客观题必须结构化答案：
  - 单选字符串、合法 option key；
  - 多选非空字符串数组、合法 key、无重复；
  - 判断 bool；
  - 填空字符串数组；仅 reference_answer 的填空在旧系统提交时可能因缺少结构化答案失败（待确认/清洗）。
- 主观题文本模式必须有非空文本；图片模式可无文本，由识别/评分处理。
- 草稿保存整体覆盖；未提供字段会置空。
- 同一题再次保存：latest 仍 draft 则更新，否则新建 attempt；旧记录保留。
- 提交只处理最新 draft；未作答不创建答案；重复提交返回剩余 draft。
- 提交前客观题草稿缺结构化答案：整体拒绝，当前草稿不算失败提交。
- 客观题规则判分立即 confirmed；主观题创建 AI 任务。
- 模型能力缺失时旧提交会静默留下无任务/无评分答案；目标必须给用户可恢复路径（显式补判/错误），不能伪装成功。

### 5.3 规则判分公式

| 题型 | 规则 |
|---|---|
| single_choice | `answer == correct`（字符串相等）→ 满分/0 |
| multiple_choice | `set(answer) == set(correct)` 且 correct 非空 → 满分/0；无部分分 |
| true_false | bool 相等 → 满分/0 |
| fill_blank | 逐空 `strip().casefold()` 相等；`score = max_score * correct_count / expected_count`；缺空/多余空处理按位置；无标准空得 0 |
| 主观题 | 规则判分拒绝；必须 AI 或人工 |

- 会话本次分值来自 `question_refs`；否则题目默认分。
- 统计正确性：客观题必须满分；填空部分分在统计中不算“正确”；主观题按 `stats.subjective_correct_ratio`（默认 0.6）。

### 5.4 评分动作

| 动作 | 允许状态 | 结果 | 现状注意 |
|---|---|---|---|
| confirm | 当前 pending_confirmation，且有 raw_score | final=raw，confirmed，写 confirmed_at，作答 graded，触发学习联动 | 已确认不能普通重判 |
| adjust | 当前且非 superseded（可 pending/rejected/confirmed） | final=0..max，confirmed，写调整记录，触发学习联动 | 旧实现允许直接覆盖 rejected；rejected_at/reason 可能残留 |
| reject | 当前 pending_confirmation | status=rejected，final=NULL，写 reject_reason/at | 作答状态不回退 |
| regrade | 当前且非 superseded | confirmed 拒绝；pending→superseded；rejected 不再 current；新建 AI 任务 | 旧任务保护；模型能力缺失失败 |
| batch confirm | 逐项独立事务 | 成功/失败列表 | 无全局事务；重复 ID 去重 |

- 改分原因必填；分数在 0..max。
- 人工改分/确认后应统一重算：
  - 正式分；
  - 错题是否仍应存在/是否新增；
  - 复习调度；
  - 统计；
  - 考试状态（若属于考试）。
- 目标必须定义“同一 grading 重复应用”的幂等键/事件版本，避免旧实现只按 grading ID 去重导致改分不生效。

### 5.5 错题、收藏、复习

**错题：**

- 条件：当前确认、final < max、max >0；满分不写。
- 每题一条聚合；`wrong_count` 递增；首次/最后错误时间；最后作答/评分/会话、原因/备注；`mastered` 可手工切换。
- 同一 grading 重复应用不重复计数；新错误会将 mastered 重置。

**收藏：**

- 只收藏当前可见题；题目全局唯一；备注；重复收藏冲突；硬删除。

**SM-2 现行：

- 默认配置：`initial_interval_days=1`、`ease_default=2.5`、`min_ease=1.3`、`mastered_interval_days=21`。
- 比例→quality：
  - ratio >= 0.9 → 5
  - >= 0.75 → 4
  - >= 0.5 → 3
  - >= 0.25 → 2
  - >= 0 → 1
- 公式（按旧实现顺序）：

```text
ease' = max(min_ease, ease + 0.1 - (5-q) * (0.08 + (5-q) * 0.02))
if q < 3:
    reps' = 0; lapses' = lapses + 1; interval' = initial_interval_days
else:
    reps' = reps + 1
    if reps' == 1: interval' = initial_interval_days
    elif reps' == 2: interval' = 6
    else: interval' = max(interval, 0) * ease'
mastery_level' = q
status' = paused（若原状态 paused）
          active（q<3 或 interval'<mastered_interval_days）
          mastered（q>=3 且 interval'>=mastered_interval_days）
due_at' = now + round(interval' * 86_400_000)
```

- 注意：旧实现先用新 ease 算后续间隔；是否严格遵循标准 SM-2 需确认；目标应锁定公式并测试。
- 同一次确认评分只触发一次；考试纳入由 `review.include_exams` 顶层设置控制；嵌套字段无效。
- 目标：增加 ReviewEvent，明确时区/日历日边界、改分重算、版本引用。

### 5.6 考试

- 组卷：
  - manual：题目不重复、每题分 >0、总分=分值之和、可用题。
  - random：分组计数/分值、过滤条件、跨组唯一、候选不足冲突。
- 试卷状态：`draft/published/archived`；有考试记录后禁止修改；删除是归档；目标需明确归档后是否可再发布。
- 开始：每次生成新 ExamAttempt 和会话；固定版本/分值/顺序；deadline=now+duration；允许多个 in_progress。
- 作答：截止后拒绝保存；考试详情/作答期间不向考生揭示答案。
- 提交：
  - 手动提交检查客观图片缺结构化答案；
  - 未答创建空作答并按 0 分；
  - 客观题规则判分；主观题有效作答创建 AI 任务；无有效作答的主观题规则 0 分；
  - 全部当前确认后尝试状态 confirmed；否则 submitted；
  - raw 与 confirmed 分区分。
- 超时自动交卷由 Worker 扫描；可配置关闭；自动交卷需与手动提交同等门禁或显式说明。
- 目标：目标考试 API 应允许按 `attempt_id` 明确指定，避免“多个 in_progress 时自动选错”；重复提交/超时并发幂等；结果揭晓策略明确。

### 5.7 统计

- 基础记录：当前确认评分、非 draft 作答；旧实现未限制 latest。
- 正确性：客观题满分；主观题 ratio >= 阈值。
- 统计维度：题库（题目快照 bank_id；练习会话 bank_id；考试 paper banks；复习会话反向查找）、日期（answer submitted_at、session started_at、exam confirmed_at）、类型、知识点、错题分布。
- 日缓存：
  - 练习会话数=finished practice started 日；
  - 复习会话数=finished review started 日；
  - 考试数=confirmed exam confirmed 日；
  - 答案/正确/错误=confirmed answer submitted 日；
  - 学习时长=当日开始的 finished 会话 active_duration 总和；
  - 类型/知识点 breakdown。
- 旧缓存只按传入日期刷新；时区变化触发 rebuild；阈值变化不触发。
- 目标必须冻结：
  - 计算 latest 还是 all attempts（D-01）；
  - 日期基准与时区；
  - 缓存策略/失效；
  - 与会话摘要/考试正式分一致；
  - 题库过滤的统一定义。

### 5.8 文档解析

- 上传：扩展名+魔数校验；大小限制；路径/文件名安全；UUID 存储；不覆盖已有文件。
- PDF：最多 2000 页；文本密度阈值决定 OCR；每页渲染预览图；页级错误隔离；加密/损坏拒绝。
- DOCX/PPTX/XLSX：文本/表格抽取；逻辑页不是真实分页；无图片 OCR（目标决策）。
- 图片：单页 OCR。
- OCR：语言、最大边长、超时、可用性诊断；缺引擎/语言明确错误；失败页保留旧 OCR 内容（对已有页）。
- 分类/知识点来源/页码校验；不向客户端暴露文件系统路径。

### 5.9 AI 生成与评分

- **生成输入**：题库、资料或知识点、数量 1–50、题型、难度、模型、补充要求、自动提取。
- **生成前置**：资料至少一页成功解析；知识点同题库 active；题型/难度合法；用途绑定存在且启用。
- **生成输出校验**：
  - `questions` 数组；
  - 题型在请求集合中；
  - 题干非空且批内去重；
  - 知识点必须是请求集合子集（未选集合时必须为空）；
  - 来源页码为整数数组且属于允许页；
  - 完整题目业务校验（选项、答案、分值、评分标准等）。
- **落库**：AI 生成固定 `pending_review`、`created_via=ai`、`ai_generated=true`、AI 任务/来源；不得自动进入正式查询。
- **部分/失败**：生成不足为 partial；零有效题失败；无有效 JSON 失败；不得用占位题伪装成功。
- **评分**：主观题；AI 评分先 pending_confirmation；严格校验 raw/max/评分点/reason/confidence；满分取会话/试卷分；不得接受 AI 返回的 max_score 覆盖业务满分；失败不生成评分；不自动确认。
- **能力**：vision 是图片识别/图片判分硬门禁；json_mode 决定是否请求 JSON mode；structured_output 目标是否强制需明确；超时/重试/用量日志；密钥不出后端。

### 5.10 导入/导出

- 输入 JSON：数组或 `{questions|items: []}`；强制覆盖目标 `bank_id`；单行对象校验。
- XLSX：活动工作表；固定表头；选项 A-F；中文/英文别名；答案分隔符（多选 `;`/`,`；填空 `;`）；标签自动创建；知识点必须存在；分类路径必须存在。
- 输出 XLSX：23 列；JSON 同时含中文/内部字段；默认筛选 approved+active；支持 `review_status=all` 等。
- 约束：
  - 导入只能创建 approved/import 题（旧规则）；是否允许保留审核/来源/版本状态需产品决策；
  - 单行失败不影响已提交行，任务可 partial；
  - 目标应有大小/行数/字段长度限制，失败/取消的副作用可控；
  - 导出不泄露路径/密钥；下载受控。

### 5.11 备份/恢复

- 备份内容、校验、保留、自动调度、并发锁、pre_restore、维护锁、回滚规则见 `CURRENT_PROJECT_AUDIT.md` 第 4.5 节。
- 目标必须保证：
  - 数据库快照一致；
  - manifest 与文件哈希完整；
  - 恢复前验证；
  - 维护期间禁止写/任务领取；
  - 失败可回滚；
  - 恢复后业务验证；
  - 解压安全（路径、大小、成员数）；
  - 崩溃恢复与进度/取消；
  - 主密钥不入普通备份；
  - 不同桌面/服务器实例数据隔离。

### 5.12 系统设置

现行 25 项（详见 `backend/app/core/settings_defs.py`）：

- Security：allowed_cidrs、cors_origins、origin_check、upload_max_file_mb、image_max_file_mb、upload_max_request_mb、allowed_extensions、rate_limit。
- AI：purpose_bindings、chunk_max_chars。
- OCR：languages、tesseract_cmd、max_image_side、text_threshold_chars。
- Review：strategy、include_exams。
- Stats：timezone、subjective_correct_ratio。
- Backup：retention_count、auto_enabled、auto_interval_hours、include_uploads。
- Exam：auto_submit_on_timeout。
- App：theme_default。
- Generation：defaults。

规则：未知键/类型/范围拒绝；整批验证；保存后失效缓存；时区变化入队重建；无请求级并发/审计。
目标：清理重复/无效字段，增加权限/审计/版本；默认安全配置失败关闭。

### 5.13 任务与后台执行

- 任何后台任务必须持久化并可恢复。
- 任务类型需要覆盖文档解析/OCR、AI 生成/提取/评分、导入导出、备份、统计重建；`document_analysis` 去留待确认。
- CPU/原生进程任务使用独立阻塞池/进程，不阻塞 Tokio 核心；数据库写入不包裹 AI/OCR 网络请求。
- 优雅关闭：停止接收新请求、停止领取新任务、等待运行任务、保存状态、释放资源。

---

## 6. 幂等、并发与事务要求

### 6.1 现有实现

- 设置 seed：唯一 key + `ON CONFLICT DO NOTHING`。
- 练习提交：只处理 draft，重复提交不重复处理；没有请求幂等键。
- 考试提交：已完成记录重复提交 409；没有幂等键/原子超时 claim。
- 错题/复习：按 `last_grading_result_id` 去重；并发仍可能重复计数（服务读-改-写）。
- 当前评分/当前作答：部分唯一索引只保证“至多一条”，不保证“至少一条”。
- 任务租约/attempt 栅栏：队列层较强，但 handler 内部事务可能出现部分提交。
- 备份创建/删除/清理：SQLite `BEGIN IMMEDIATE` 串行化；恢复维护锁。

### 6.2 目标强制要求

1. 所有关键写操作提供明确的幂等语义：
   - AI 生成/知识点提取；
   - 练习提交/考试提交；
   - 评分确认/改分/重判；
   - 备份创建/删除/恢复；
   - 创建考试尝试/开始练习会话（若客户端重试）。
2. 幂等键必须与业务对象/请求体绑定，重复请求返回相同结果或明确冲突，不能重复执行副作用。
3. 同一次评分确认/调整产生一个不可变的学习事件，派生态（错题、复习、统计、考试）基于事件幂等消费。
4. 任务创建与业务状态变更应在同一事务内，或使用 outbox/补偿机制；禁止业务循环中途隐式 commit。
5. 并发更新使用乐观锁/版本号或数据库条件更新；冲突返回 409 而不是 500。
6. 数据库事务不得包裹 AI/OCR/网络/原生长任务。
7. 任务领取、超时扫描（考试）、备份调度必须有可靠并发控制（条件 UPDATE / 唯一 claim）。
8. 目标必须提供并发测试：两个提交、两个评分确认、两个超时扫描、两个任务领取、两个恢复。

---

## 7. 时间、ID、数值与集合约定

- 主键：UUID（目标建议明确 UUID 版本；旧系统 UUID4）。
- 时间：存储 UTC；输出/输入时间戳单位统一（旧系统毫秒；目标建议 API 用 RFC 3339 或明确毫秒，但全系统只能选一种）。
- `stats.timezone` 仅用于日界/分组；所有存储时间不受时区影响。
- 日期字符串：统计/复习历史 API 使用 `YYYY-MM-DD`；其他时间过滤使用 epoch 毫秒。
- 金额：当前无货币业务；分数使用 float/decimal；目标需确定精度/舍入（旧系统多为 round 6）。
- 题型/状态/难度等枚举必须集中定义，不能在多个模块硬编码漂移。
- 集合/顺序：
  - 题目选项顺序保存输入顺序；
  - 题目版本按 version_no；
  - 试卷题目按 order_no；
  - 会话题目 refs 按题目顺序；
  - 错题/复习按最后时间/到期时间排序；
  - 统计趋势按日期升序、周一周归并。

---

## 8. 目标实体/表映射建议

> 具体 schema 在 Phase 2 设计；这里只给出概念映射，避免旧表的偶然结构固化。

| 旧表 | 目标聚合/表建议 | 说明 |
|---|---|---|
| `question_banks` | `question_banks` | 保留题库；统一软删除/唯一语义 |
| `categories` | `categories` | 保留树；数据库/领域共同防环 |
| `knowledge_points` | `knowledge_points` | 保留树/合并；考虑历史引用/软删除 |
| `questions` | `questions` + `question_versions` | 主内容 + 不可变版本；版本号一致性由 Domain 保证 |
| `question_knowledge_points` / `question_tags` / `question_tag_relations` | 关系表 | 可保留；明确主知识点唯一约束 |
| `documents` / `document_pages` | `documents` / `document_pages` | 可保留；新增 `document_chunks` 待决定 |
| `ai_providers` / `ai_models` | `ai_providers` / `ai_models` | 密钥存储改为平台安全方案；能力结构统一 |
| `ai_tasks` | `generations` / `jobs` 或 `ai_tasks` | 拆分执行任务与生成批次/生成项，避免混用 |
| `practice_sessions` | `practice_sessions` + `exam_attempts` | 练习/复习与考试可拆分；共享作答/版本快照机制 |
| `answer_records` | `practice_answers` / `answer_attempts` | 拆分答题完成/评分状态；保留尝试历史 |
| `answer_attachments` | `answer_attachments` | 保留文件引用；补生命周期/数量限制 |
| `grading_results` | `grading_records` | 保留当前指针/尝试；增加显式建议/确认/调整状态 |
| `grading_adjustments` | `grading_adjustments` | 不可变审计；校验与 grading/answer 一致 |
| `wrong_questions` | `mistakes` | 保留聚合；可增加错误事件（若需历史/改分） |
| `favorites` | `favorites` | 保留 |
| `review_records` | `review_schedules` + `review_events` | 当前状态 + append-only 调度事件 |
| `exam_papers` / `exam_questions` / `exam_records` | `exams` / `exam_questions` / `exam_attempts` | 保留版本/分数快照；补总分/顺序/状态一致性 |
| `background_tasks` / `background_task_logs` | `jobs` / `job_logs` | 保留租约/心跳/取消/重试；新增 SSE 事件 |
| `backup_records` | `backup_records` | 保留；恢复改状态机/持久化进度 |
| `app_settings` | `app_settings` | 保留；补审计/版本/权限；清理重复字段 |
| `learning_daily_stats` | `learning_daily_stats` | 可选缓存；明确重建/失效 |
| `ai_task_logs` / `ai_usage_logs` | `ai_task_logs` / `ai_usage_logs` | 保留审计；确保密钥/隐私脱敏 |

**建议的新不变量落库：**

- 当前作答/当前评分：至少一条的语义由事务保证；部分唯一索引保留；增加 `is_current`/`is_latest` CHECK。
- 状态与分数/时间一致性：confirmed 必须有 final_score/confirmed_at；rejected 不应有 final；`is_current` 与 attempt_no 的关系校验。
- 题目版本/当前版本：Domain 保证 + 可能的复合 FK/约束。
- 考试总分/题目分值：事务/校验；可加审计。
- 复习/错题派生：事件表或 `last_processed_event_id` 去重。
- 题目审核：`ai_generated` 与审核状态组合约束（由 Domain + 测试强制，必要时 DB CHECK）。
- 软删除：统一可见性/恢复规则，禁止悬空 active 子对象。
- JSON 快照：增加 `snapshot_version` 并在读取时校验。

---

## 9. 验收测试矩阵（领域层必须覆盖）

| 领域 | 必须测试 |
|---|---|
| 题目/版本 | 7 题型正反例、选项/答案/评分标准校验、编辑生成版本、无变化不生成、恢复生成版本、历史引用不变、并发编辑冲突 |
| 审核 | AI 初始 pending、未批准不可用、批准后可练习/组卷、拒绝不进入正式查询、批内范围、批准前再校验 |
| 文档 | PDF 文本/扫描/加密/损坏/页范围/上限、DOCX/PPTX/XLSX 结构、图片 OCR、OCR 缺失/失败、任务取消/重试/租约、页状态 |
| AI | Provider/Model/绑定、能力探测、超时/重试/429/5xx、非法 JSON、Token/用量、生成 pending/部分失败、评分 pending/超分/失败、视觉门禁 |
| 练习 | 8 模式、过滤、候选不足、custom、预览一致、草稿覆盖、attempt 递增、重复提交、暂停/恢复/结束、摘要口径 |
| 评分 | 规则分公式、确认/改分/驳回/重判/批量、当前唯一、confirmed 门禁、调整审计、改分重算派生态 |
| 错题/收藏/复习 | 错题条件/去重/掌握/复发、收藏唯一/可见性、SM-2 公式（含边界/时区/考试纳入）、ReviewEvent 可追溯 |
| 考试 | 手动/随机组卷、总分、候选不足、版本/分数快照、截止/超时、提交幂等、正式分、多 attempt、并发超时 |
| 统计 | confirmed 口径、latest/all attempts 决策、日期/时区/题库过滤、缓存/重建、与摘要/考试一致 |
| 任务 | 领取并发、租约过期、心跳、取消、重试、重启恢复、日志、handler 缺失、CPU 不阻塞 |
| 备份/恢复 | 快照一致、manifest/hash、排除 key、保留策略、pre_restore、版本校验、失败回滚、并发锁、崩溃恢复、解压安全 |
| 安全 | 默认回环、LAN 显式开启、Token/配对、CIDR/Origin/CORS、限流、上传限制、密钥不泄露、安全日志 |
| 前端 | 18 页面、路由、统一客户端、错误/加载/空态、响应式、主题、任务 SSE、关键 E2E |
| 跨平台 | Windows/macOS/Linux 启动、OCR 资源、字体/公式、安装/卸载、数据保留、离线 |

---

## 10. 待确认决策

以下不是审计结论的遗漏，而是旧系统存在真实歧义/缺陷，必须在 Phase 1 设计或 Phase 2 Schema 前冻结；括号中是建议默认值。

| 编号 | 问题 | 旧行为 | 建议目标 |
|---|---|---|---|
| D-01 | 练习统计按所有作答尝试还是仅 latest | 统计 all current confirmed attempts；摘要 latest | 统一按“每会话每题最新确认作答”计摘要/统计，另设“尝试次数”指标；需产品确认 |
| D-02 | 改分是否重算错题/复习 | 不重算 | 重算；以不可变评分事件/版本驱动，幂等 |
| D-03 | 作答状态与评分状态混用 | AI pending 时 answer=graded；reject 不回退 | 拆分提交/评分建议/正式确认状态 |
| D-04 | 手动/导入题是否免审 | 免审 | 保留免审或全量送审；若改变，制定迁移/兼容说明 |
| D-05 | 考试结果揭晓时机 | submitted 即显示答案/解析/AI 原始分 | 正式确认后揭晓，或按产品配置；API 按状态裁剪 |
| D-06 | Office 内嵌图片 OCR/公式渲染/全文分析是否 1.0 必需 | 未实现/源文本 | Phase 4 评估；列入路线图或明确非目标 |
| D-07 | `document_analysis` 是否保留 | 死路径 | 移除或实现；不得留着无行为枚举 |
| D-08 | 错题/复习是否绑定题目版本 | 否 | 明确版本策略；至少保证历史可解释 |
| D-09 | 复习可追溯的实现 | 只有当前记录 | 增加 `ReviewEvent`；否则不满足目标验收 |
| D-10 | 旧代码/旧数据归档方式 | 当前工作区 | Phase 1 保留旧代码；阶段结束前不删除；最终由用户确认归档；新版本不打开旧库 |
| D-11 | 学习时长口径 | 墙钟累计，可能含空闲/离线 | 明确活跃时间/空闲截断/暂停规则；跨设备/崩溃恢复策略 |
| D-12 | 统计缓存策略 | 部分实时、部分缓存、旧行不清理 | 统一缓存/重建/失效；阈值/时区/设置变更处理 |

---

## 11. 结论

旧系统的业务能力已经覆盖 AQB 1.0 的主要产品面，但其领域规则大量依赖服务层约定，且存在若干统计、评分、复习和任务的语义不一致。目标实现不能以“翻译旧代码”为目标，而应以本规格中：

1. **已确认的业务不变量**（INV-01 至 INV-11）；
2. **明确修复口径的开放决策**（第 10 节）；
3. **可自动验证的验收矩阵**（第 9 节）；

作为 Phase 1/2 设计与实现的行为契约。任何无法在 1.0 中保留的旧能力，必须按 `AGENT_EXECUTION.md:103-114` 记录原因、替代方案和 Issue，不得静默删除。

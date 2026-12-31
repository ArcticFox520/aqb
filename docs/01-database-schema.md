# 数据库 Schema 文档

**文档版本：** V1.0（已确认）
**依据：** `AGENT.md` 第八章「数据库设计」
**状态：** 2026-12-29 用户确认按推荐方案执行；阶段一迁移 `initial_schema` 已实现本结构。后续不得在未说明的情况下改表。阶段三、阶段四、阶段五和阶段六均未修改表结构，仍为 31 张业务表与 1 个 Alembic 版本表；阶段四的评分、图片、识别和阅卷功能复用既有 14–17、28 号表；阶段五的错题、收藏、复习、考试、考试记录和每日统计缓存复用既有 18–23、29 号表，未新增表或设置键；阶段六复用 `backup_records` 与 `background_tasks`，维护模式是数据目录中的运行时锁文件。

---

## 0. 总体约定

| 项目 | 约定 |
|---|---|
| 数据库 | SQLite（文件位于 `data/database/app.db`，路径由环境变量 `AQB_DATABASE_PATH` 或 `AQB_DATA_DIR` 可改） |
| ORM | SQLAlchemy 2.x + Alembic（SQLite 下 `render_as_batch=True`） |
| 主键 | 所有业务表主键 `id TEXT`，值为 UUIDv4 字符串（36 字符，含连字符） |
| 时间 | 全部为 UTC Unix 毫秒时间戳，`INTEGER`；API 同样返回毫秒整数 |
| JSON | 统一用 `TEXT` 存 JSON 字符串，字段名以 `_json` 结尾 |
| 布尔 | `INTEGER`，0/1，字段名不带 `is_` 前缀时在文档中说明 |
| 字符串枚举 | 用 `TEXT + CHECK` 约束，不用 SQLite 无约束的枚举类型 |
| 外键 | 连接建立时 `PRAGMA foreign_keys=ON`；所有外键显式声明 `ON DELETE` |
| 连接参数 | `journal_mode=WAL`、`busy_timeout=5000`（可配）、`synchronous=NORMAL`、`foreign_keys=ON` |
| 软删除 | 题目、资料、题库、分类、知识点等采用 `deleted_at` / `archived`，不物理删除历史数据 |
| 命名 | 表名、字段名用 snake_case；唯一索引、普通索引单独命名 |
| 计数表 | `alembic_version`（Alembic 自用）不计入业务表 |

**业务表数量：** 29 张冻结表 + 2 张后台任务队列表 = **31 张**（见 D-DB-01，已确认）。

---

## 1. 关键设计决策

以下决策直接决定字段设计，需用户确认或否决。

### D-DB-01 新增 2 张后台任务表（已确认）

冻结清单只有 `ai_tasks` / `ai_task_logs`，但规范 3.4 要求后台任务至少覆盖文档解析、OCR、AI 任务、阅卷、导入导出、备份，并支持排队、取消、重试、执行日志。仅靠 `ai_tasks` 无法同时表达「通用队列」和「AI 请求记录」。

建议新增：

- `background_tasks`：通用任务队列（所有耗时任务）。
- `background_task_logs`：通用任务执行日志。

关系：AI 类任务同时创建 `background_tasks` 行与 `ai_tasks` 行，`ai_tasks.background_task_id` 指向执行任务；非 AI 任务只落 `background_tasks`。不新增 `answer_submissions` 表：答题历史由 `answer_records` 的多次尝试承担。

**备选方案：** 不新增表，把 `ai_tasks` 当通用任务表使用。该方案会混淆 AI 请求记录与通用任务队列，不推荐。

### D-DB-02 统一答题会话

`practice_sessions` 同时承载三种会话：`practice`（练习）、`review`（间隔复习）、`exam`（考试）。`exam_records.session_id` 指向实际答题会话。不新增会话表。

### D-DB-03 答题历史不可覆盖

`answer_records` 每次重新作答新建一行（`attempt_no` 递增），旧行保留；`is_latest` 标记最新尝试。草稿只在同一行内更新，提交后不可再改。题目内容按 `question_version_id` 固定，历史答题不受题目后续编辑影响。

### D-DB-04 阅卷结果与正式成绩

`grading_results` 每次评分尝试新建一行，`is_current` 标记当前结果。正式成绩的唯一口径：

> `grading_results.is_current = 1 AND grading_results.status = 'confirmed' AND final_score IS NOT NULL`

AI 结果初始为 `pending_confirmation`；用户确认或人工改分后才成为正式成绩。人工改分写入 `grading_adjustments` 审计表，原始 AI 分数保留在 `raw_score`。

**已确认 D-GRADE-01：** 客观题本地规则判分结果直接 `confirmed`（正式成绩），主观题 AI 判分与全部图片 AI 判分必须人工确认。若要求所有结果一律确认，则取消「规则结果自动确认」，但练习统计会大量停留在待确认状态。

### D-DB-05 AI 题目审核门禁

AI 生成的题目直接落入 `questions`，但 `review_status='pending_review'`、`status='active'`。题库查询默认只返回 `approved`；练习、复习、考试选题只允许 `review_status='approved' AND status='active' AND deleted_at IS NULL`。审核通过改 `review_status='approved'`，驳回改 `rejected` 并记录原因，不删除行。

### D-DB-06 资料与题目来源

题目保存 `source_document_id`、`source_page_numbers_json`、`source_excerpt`、`source_snapshot_json`（文档标题、文件名、页码、摘录）。资料采用软删除；即使资料被删除或文件丢失，题目来源仍可从快照展示。删除资料时不物理删除 `document_pages`。知识点同样保存来源快照。

### D-DB-07 间隔复习调度

`review_records` 每题一行，保存当前调度状态（到期时间、间隔、难度因子、重复次数、掌握度）。复习历史不单独建表，由 `session_type='review'` 的 `practice_sessions` + `answer_records` 还原。算法由 `app/services/review_strategy.py` 的策略实现，参数存 `app_settings['review.strategy']`，业务模块不得写死算法。

### D-DB-08 学习统计缓存

`learning_daily_stats` 是可按天重建的缓存，唯一来源是已确认成绩。`stat_date` 采用 `stats.timezone` 指定的时区日期；题目作答指标按 `answer_records.submitted_at` 归属日期，会话数按 `practice_sessions.started_at` 归属日期。缓存可以整表清空后重建。

### D-DB-09 API Key 加密

`ai_providers.api_key_ciphertext` 存 Fernet 密文；主密钥独立保存在 `data/keys/master.key`（或环境变量 `APP_ENCRYPTION_KEY`），不入库、不进备份、不随日志输出。API 永远只返回 `api_key_hint`（末 4 位）。`key_version` 预留轮换。

### D-DB-10 模型用途

`ai_models.capabilities_json` 存模型能力（视觉、结构化输出等，附来源与检测时间）。模型与用途的绑定存 `app_settings['ai.purpose_bindings']`，格式 `{用途: model_id}`，用途枚举：`document_analysis`、`knowledge_extraction`、`question_generation`、`text_grading`、`image_recognition`、`image_grading`。

---

## 2. 表清单

| # | 表名 | 所属模块 | 用途 |
|---|---|---|---|
| 1 | question_banks | 题库基础 | 多题库 |
| 2 | categories | 题库基础 | 题库内多级分类 |
| 3 | questions | 题库基础 | 题目（含 AI 待审核态） |
| 4 | question_versions | 题库基础 | 题目内容版本快照 |
| 5 | knowledge_points | 题库基础 | 知识点层级与来源 |
| 6 | question_knowledge_points | 题库基础 | 题目—知识点多对多 |
| 7 | documents | 资料管理 | 上传资料与解析状态 |
| 8 | document_pages | 资料管理 | 页/幻灯片/工作表/逻辑页内容 |
| 9 | ai_providers | AI 管理 | 服务商与密钥密文 |
| 10 | ai_models | AI 管理 | 模型与能力 |
| 11 | ai_tasks | AI 管理 | AI 业务任务记录 |
| 12 | ai_task_logs | AI 管理 | AI 任务日志 |
| 13 | ai_usage_logs | AI 管理 | 每次 AI HTTP 请求记录 |
| 14 | practice_sessions | 练习和答题 | 练习/复习/考试统一会话 |
| 15 | answer_records | 练习和答题 | 每次作答尝试 |
| 16 | answer_attachments | 练习和答题 | 图片答案附件 |
| 17 | grading_results | 练习和答题 | 每次评分结果 |
| 18 | wrong_questions | 错题和复习 | 错题本 |
| 19 | review_records | 错题和复习 | 间隔复习调度 |
| 20 | favorites | 错题和复习 | 收藏 |
| 21 | exam_papers | 考试管理 | 试卷 |
| 22 | exam_questions | 考试管理 | 试卷题目与分值 |
| 23 | exam_records | 考试管理 | 考试记录 |
| 24 | app_settings | 系统管理 | 系统配置 |
| 25 | backup_records | 系统管理 | 备份与恢复记录 |
| 26 | question_tags | 系统管理 | 标签 |
| 27 | question_tag_relations | 系统管理 | 题目—标签多对多 |
| 28 | grading_adjustments | 补充数据表 | 人工改分审计 |
| 29 | learning_daily_stats | 补充数据表 | 每日统计缓存 |
| 30 | background_tasks | 后台任务（新增） | 通用持久化任务队列 |
| 31 | background_task_logs | 后台任务（新增） | 通用任务日志 |

---

## 3. 表定义

下列各表除特别说明外，均含 `id TEXT PRIMARY KEY`。

### 3.1 题库基础

#### 1. question_banks（题库）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | UUID |
| name | TEXT | NOT NULL | 题库名 |
| description | TEXT | NULL | 描述 |
| sort_order | INTEGER | NOT NULL DEFAULT 0 | 排序 |
| status | TEXT | NOT NULL DEFAULT 'active' CHECK IN ('active','archived') | 状态 |
| created_at | INTEGER | NOT NULL | 创建时间 |
| updated_at | INTEGER | NOT NULL | 更新时间 |
| deleted_at | INTEGER | NULL | 软删除 |

索引：`uq_question_banks_name` 唯一（`name` where `deleted_at IS NULL`）；`idx_question_banks_status(status)`；`idx_question_banks_deleted_at(deleted_at)`。

#### 2. categories（分类）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | UUID |
| bank_id | TEXT | NOT NULL FK→question_banks.id ON DELETE CASCADE | 所属题库 |
| parent_id | TEXT | NULL FK→categories.id ON DELETE RESTRICT | 父分类，NULL 为根 |
| name | TEXT | NOT NULL | 名称 |
| description | TEXT | NULL | 描述 |
| sort_order | INTEGER | NOT NULL DEFAULT 0 | 排序 |
| created_at / updated_at | INTEGER | NOT NULL | |
| deleted_at | INTEGER | NULL | 软删除 |

索引：`idx_categories_bank_id(bank_id)`；`idx_categories_parent_id(parent_id)`；部分唯一索引 `uq_categories_root_name(bank_id, name) WHERE parent_id IS NULL AND deleted_at IS NULL`；`uq_categories_sibling_name(bank_id, parent_id, name) WHERE parent_id IS NOT NULL AND deleted_at IS NULL`。

#### 3. questions（题目）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | UUID |
| bank_id | TEXT | NOT NULL FK→question_banks.id ON DELETE RESTRICT | 所属题库 |
| category_id | TEXT | NULL FK→categories.id ON DELETE SET NULL | 所属分类 |
| type | TEXT | NOT NULL CHECK IN ('single_choice','multiple_choice','true_false','fill_blank','short_answer','calculation','comprehensive') | 题型 |
| stem | TEXT | NOT NULL | 题干（Markdown + LaTeX） |
| options_json | TEXT | NULL | 选项数组 `[{key, text}]`，仅选择题 |
| answer_json | TEXT | NULL | 客观题标准答案：单选 `"A"`、多选 `["A","B"]`、判断 `true/false`、填空 `["..."]` |
| reference_answer | TEXT | NULL | 主观题参考答案 |
| explanation | TEXT | NULL | 解析 |
| difficulty | TEXT | NOT NULL DEFAULT 'medium' CHECK IN ('easy','medium','hard') | 难度 |
| default_score | REAL | NOT NULL DEFAULT 1.0 CHECK > 0 | 默认满分 |
| scoring_rubric_json | TEXT | NULL | 评分标准 `[{point, score, description}]` |
| review_status | TEXT | NOT NULL DEFAULT 'approved' CHECK IN ('pending_review','approved','rejected') | 审核状态 |
| status | TEXT | NOT NULL DEFAULT 'active' CHECK IN ('active','archived') | 归档状态 |
| created_via | TEXT | NOT NULL DEFAULT 'manual' CHECK IN ('manual','import','ai') | 来源 |
| ai_generated | INTEGER | NOT NULL DEFAULT 0 | 是否 AI 生成 |
| ai_task_id | TEXT | NULL FK→ai_tasks.id ON DELETE SET NULL | 生成/审核关联任务 |
| source_document_id | TEXT | NULL FK→documents.id ON DELETE SET NULL | 来源资料 |
| source_page_numbers_json | TEXT | NULL | 来源页码数组 |
| source_excerpt | TEXT | NULL | 来源摘录 |
| source_snapshot_json | TEXT | NULL | 来源快照（标题/文件名/页码） |
| current_version_no | INTEGER | NOT NULL DEFAULT 1 | 当前版本号 |
| reviewed_at | INTEGER | NULL | 审核时间 |
| rejected_reason | TEXT | NULL | 驳回原因 |
| created_at / updated_at | INTEGER | NOT NULL | |
| deleted_at | INTEGER | NULL | 软删除 |

索引：`bank_id`、`category_id`、`type`、`difficulty`、`review_status`、`status`、`deleted_at`、`ai_task_id`、`source_document_id`、`created_via`、`created_at` 各建普通索引；复合索引 `idx_questions_usable(bank_id, review_status, status, deleted_at)` 供选题使用。

约束（服务层校验）：`single_choice`/`multiple_choice` 必须有 `options_json`；选择题必须有 `answer_json`；主观题必须有 `reference_answer`；`fill_blank` 的两者按需至少一个。AI 生成题目由服务层强制 `review_status='pending_review'`。

#### 4. question_versions（题目版本）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| question_id | TEXT | NOT NULL FK→questions.id ON DELETE RESTRICT | |
| version_no | INTEGER | NOT NULL CHECK > 0 | 版本号 |
| snapshot_json | TEXT | NOT NULL | 题目完整内容快照（含 options/answer/explanation/rubric/难度/知识点/标签/来源） |
| change_type | TEXT | NOT NULL CHECK IN ('create','edit','import','ai_generate','restore') | 变更类型 |
| change_note | TEXT | NULL | 变更说明 |
| created_at | INTEGER | NOT NULL | |

唯一：`uq_question_versions_question_version(question_id, version_no)`；索引 `idx_question_versions_question_id(question_id)`。

#### 5. knowledge_points（知识点）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| bank_id | TEXT | NOT NULL FK→question_banks.id ON DELETE RESTRICT | 所属题库 |
| parent_id | TEXT | NULL FK→knowledge_points.id ON DELETE RESTRICT | 父知识点 |
| name | TEXT | NOT NULL | 名称 |
| description | TEXT | NULL | 说明 |
| origin | TEXT | NOT NULL DEFAULT 'manual' CHECK IN ('manual','ai','import') | 来源 |
| ai_task_id | TEXT | NULL FK→ai_tasks.id ON DELETE SET NULL | 提取任务 |
| source_document_id | TEXT | NULL FK→documents.id ON DELETE SET NULL | 来源资料 |
| source_page_numbers_json | TEXT | NULL | 来源页码 |
| source_snapshot_json | TEXT | NULL | 来源快照 |
| source_excerpt | TEXT | NULL | 来源摘录 |
| status | TEXT | NOT NULL DEFAULT 'active' CHECK IN ('active','merged','archived') | 状态 |
| merged_into_id | TEXT | NULL FK→knowledge_points.id ON DELETE SET NULL | 合并目标 |
| sort_order | INTEGER | NOT NULL DEFAULT 0 | 排序 |
| created_at / updated_at | INTEGER | NOT NULL | |
| deleted_at | INTEGER | NULL | 软删除 |

索引：`bank_id`、`parent_id`、`status`、`deleted_at`；部分唯一索引 `uq_knowledge_points_root_name(bank_id, name) WHERE parent_id IS NULL AND deleted_at IS NULL AND status='active'`，以及 `uq_knowledge_points_sibling_name(bank_id, parent_id, name) WHERE parent_id IS NOT NULL AND deleted_at IS NULL AND status='active'`。

合并规则：源知识点 `status='merged'`、`merged_into_id=目标`；其题目关联迁移到目标（去重）；其子知识点 `parent_id` 改为目标；禁止合并到自身或自身后代。

#### 6. question_knowledge_points

| 字段 | 类型 | 约束 |
|---|---|---|
| id | TEXT | PK |
| question_id | TEXT | NOT NULL FK→questions.id ON DELETE CASCADE |
| knowledge_point_id | TEXT | NOT NULL FK→knowledge_points.id ON DELETE CASCADE |
| is_primary | INTEGER | NOT NULL DEFAULT 0 |
| created_at | INTEGER | NOT NULL |

唯一：`uq_question_kp(question_id, knowledge_point_id)`；索引 `idx_question_kp_kp(knowledge_point_id)`。

### 3.2 资料管理

#### 7. documents（资料）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| bank_id | TEXT | NULL FK→question_banks.id ON DELETE SET NULL | 归属题库（生成时用） |
| title | TEXT | NOT NULL | 标题 |
| original_filename | TEXT | NOT NULL | 原始文件名 |
| stored_filename | TEXT | NOT NULL UNIQUE | UUID 文件名 |
| relative_path | TEXT | NOT NULL | 相对 `data/uploads/` 的路径 |
| file_ext | TEXT | NOT NULL | 小写扩展名 |
| mime_type | TEXT | NOT NULL | 服务端检测的 MIME |
| size_bytes | INTEGER | NOT NULL CHECK >= 0 | 大小 |
| sha256 | TEXT | NOT NULL | 内容哈希 |
| status | TEXT | NOT NULL DEFAULT 'uploaded' CHECK IN ('uploaded','queued','parsing','parsed','partially_parsed','failed','cancelled') | 解析状态 |
| page_count | INTEGER | NOT NULL DEFAULT 0 | 总页数 |
| parsed_page_count | INTEGER | NOT NULL DEFAULT 0 | 已成功解析页数 |
| ocr_page_count | INTEGER | NOT NULL DEFAULT 0 | 使用 OCR 的页数 |
| parse_config_json | TEXT | NULL | 解析参数（force_ocr、ocr_languages 等） |
| error_message | TEXT | NULL | 最近错误 |
| latest_task_id | TEXT | NULL FK→background_tasks.id ON DELETE SET NULL | 最近解析任务 |
| parse_started_at / parse_finished_at | INTEGER | NULL | 解析时间 |
| created_at / updated_at | INTEGER | NOT NULL | |
| deleted_at | INTEGER | NULL | 软删除 |

索引：`sha256`、`status`、`bank_id`、`deleted_at`、`created_at`、`latest_task_id`、`stored_filename`（唯一）。

#### 8. document_pages（文档页面）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| document_id | TEXT | NOT NULL FK→documents.id ON DELETE CASCADE | |
| page_no | INTEGER | NOT NULL CHECK >= 1 | 1 起始页码 |
| status | TEXT | NOT NULL DEFAULT 'pending' CHECK IN ('pending','succeeded','failed','skipped') | 页解析状态 |
| extraction_method | TEXT | NULL CHECK IN ('text','ocr') | 实际提取方式 |
| content_text | TEXT | NULL | 提取/识别文本 |
| ocr_confidence | REAL | NULL CHECK BETWEEN 0 AND 1 | OCR 平均置信度 |
| image_relative_path | TEXT | NULL | 页面渲染图（扫描页/预览） |
| width / height | INTEGER | NULL | 页面图尺寸 |
| char_count | INTEGER | NOT NULL DEFAULT 0 | 字符数 |
| error_message | TEXT | NULL | 页错误 |
| created_at / updated_at | INTEGER | NOT NULL | |

唯一：`uq_document_pages_document_page(document_id, page_no)`；索引 `idx_document_pages_document_id(document_id)`、`idx_document_pages_status(status)`。

页码语义：PDF 物理页；PPTX 每张幻灯片一页；XLSX 每个工作表一页（`content_text` 以「工作表名 + 单元格内容」组织）；图片一页；DOCX 按显式分页符/最后渲染分页符切分逻辑页，无分页符时整篇为 1 页（限制见可行性文档）。

### 3.3 AI 管理

#### 9. ai_providers（AI 服务商）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| name | TEXT | NOT NULL | 显示名 |
| base_url | TEXT | NOT NULL | OpenAI-compatible 根地址 |
| api_key_ciphertext | TEXT | NULL | Fernet 密文 |
| api_key_hint | TEXT | NULL | 末 4 位提示 |
| key_version | INTEGER | NOT NULL DEFAULT 1 | 密钥轮换版本 |
| timeout_seconds | REAL | NOT NULL DEFAULT 60 CHECK > 0 | 超时 |
| max_retries | INTEGER | NOT NULL DEFAULT 2 CHECK >= 0 | 最大重试 |
| custom_headers_json | TEXT | NULL | 非敏感自定义头 |
| enabled | INTEGER | NOT NULL DEFAULT 1 | 启用 |
| last_test_at | INTEGER | NULL | 最近测试时间 |
| last_test_status | TEXT | NULL CHECK IN ('ok','failed') | 最近测试结果 |
| last_test_message | TEXT | NULL | 最近测试信息 |
| created_at / updated_at | INTEGER | NOT NULL | |
| deleted_at | INTEGER | NULL | 软删除 |

索引：部分唯一索引 `uq_ai_providers_name(name) WHERE deleted_at IS NULL`；`idx_ai_providers_enabled(enabled)`。

#### 10. ai_models（AI 模型）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| provider_id | TEXT | NOT NULL FK→ai_providers.id ON DELETE CASCADE | |
| model_name | TEXT | NOT NULL | 请求中的模型名 |
| display_name | TEXT | NULL | 显示名 |
| context_window | INTEGER | NULL | 上下文窗口（未知为 NULL） |
| max_output_tokens | INTEGER | NULL | 最大输出 |
| default_temperature | REAL | NULL | 默认温度 |
| capabilities_json | TEXT | NOT NULL DEFAULT '{}' | 能力与检测信息，见下 |
| enabled | INTEGER | NOT NULL DEFAULT 1 | 启用 |
| last_probe_at | INTEGER | NULL | 能力检测时间 |
| last_probe_status | TEXT | NULL CHECK IN ('ok','partial','failed') | 能力检测结果 |
| created_at / updated_at | INTEGER | NOT NULL | |
| deleted_at | INTEGER | NULL | 软删除 |

索引：部分唯一索引 `uq_ai_models_provider_model(provider_id, model_name) WHERE deleted_at IS NULL`；`idx_ai_models_provider_id(provider_id)`；`idx_ai_models_enabled(enabled)`。

`capabilities_json` 结构：

```json
{
  "vision": {"supported": true, "source": "probe", "checked_at": 1767000000000, "note": ""},
  "structured_output": {"supported": false, "source": "probe", "checked_at": 1767000000000, "note": "response_format 不支持 json_schema"},
  "json_mode": {"supported": true, "source": "probe", "checked_at": 1767000000000, "note": ""}
}
```

`supported` 可为 `null`（未知）；`source` 为 `probe` / `manual` / `default`。**未被检测且未手动声明的能力一律视为未知，不得按支持处理**（服务层强制规则，见第五章）。

#### 11. ai_tasks（AI 任务）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| task_type | TEXT | NOT NULL CHECK IN ('document_analysis','knowledge_extraction','question_generation','text_grading','image_recognition','image_grading') | AI 用途 |
| status | TEXT | NOT NULL DEFAULT 'pending' CHECK IN ('pending','running','succeeded','partial','failed','cancelled') | 状态（与执行任务同步） |
| provider_id | TEXT | NULL FK→ai_providers.id ON DELETE SET NULL | |
| model_id | TEXT | NULL FK→ai_models.id ON DELETE SET NULL | |
| provider_name / model_name | TEXT | NULL | 名称快照 |
| background_task_id | TEXT | NULL FK→background_tasks.id ON DELETE SET NULL | 执行任务 |
| document_id | TEXT | NULL FK→documents.id ON DELETE SET NULL | 相关资料 |
| related_entity_type | TEXT | NULL | 例如 `document` / `answer_record` / `exam_record` / `generation` |
| related_entity_id | TEXT | NULL | 关联业务对象 ID |
| params_json | TEXT | NULL | 请求参数（不含密钥） |
| result_json | TEXT | NULL | AI 结果摘要/校验信息 |
| result_count | INTEGER | NOT NULL DEFAULT 0 | 结果数量 |
| error_code / error_message | TEXT | NULL | 错误 |
| created_at | INTEGER | NOT NULL | 创建时间 |
| started_at / finished_at | INTEGER | NULL | 开始/完成时间 |
| updated_at | INTEGER | NOT NULL | 更新时间 |

索引：`task_type`、`status`、`provider_id`、`model_id`、`background_task_id`、`document_id`、`related_entity_type`、`related_entity_id`、`created_at`。

规则：AI 任务被后台任务执行；`ai_tasks.status` 与 `background_tasks.status` 保持一致（`partial` 表示部分成功）。本地 OCR 不产生 `ai_tasks` 行，只产生 `background_tasks` 行：资料页 OCR 的 `task_type='ocr'`，答案图片识别的 `task_type='image_recognition'`。

#### 12. ai_task_logs

| 字段 | 类型 | 约束 |
|---|---|---|
| id | TEXT | PK |
| ai_task_id | TEXT | NOT NULL FK→ai_tasks.id ON DELETE CASCADE |
| level | TEXT | NOT NULL CHECK IN ('debug','info','warning','error') |
| message | TEXT | NOT NULL |
| details_json | TEXT | NULL |
| created_at | INTEGER | NOT NULL |

索引：`idx_ai_task_logs_task_time(ai_task_id, created_at)`。

#### 13. ai_usage_logs（AI 请求）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| ai_task_id | TEXT | NULL FK→ai_tasks.id ON DELETE SET NULL | 关联 AI 任务 |
| provider_id | TEXT | NULL FK→ai_providers.id ON DELETE SET NULL | |
| model_id | TEXT | NULL FK→ai_models.id ON DELETE SET NULL | |
| provider_name / model_name | TEXT | NOT NULL | 历史快照 |
| request_type | TEXT | NOT NULL CHECK IN ('document_analysis','knowledge_extraction','question_generation','text_grading','image_recognition','image_grading','connectivity_test','capability_probe') | 请求类型 |
| status | TEXT | NOT NULL CHECK IN ('success','error','timeout','cancelled') | 请求状态 |
| request_at | INTEGER | NOT NULL | 发起时间 |
| response_at | INTEGER | NULL | 返回时间 |
| latency_ms | INTEGER | NULL | 耗时 |
| http_status | INTEGER | NULL | HTTP 状态码 |
| prompt_tokens / completion_tokens / total_tokens | INTEGER | NULL | 服务商未提供时为 NULL |
| error_code / error_message | TEXT | NULL | 错误 |
| upstream_request_id | TEXT | NULL | 上游请求 ID |
| related_entity_type / related_entity_id | TEXT | NULL | 关联业务 |
| metadata_json | TEXT | NULL | 脱敏元信息（不存提示词与密钥） |
| created_at | INTEGER | NOT NULL | |

索引：`ai_task_id`、`provider_id`、`model_id`、`request_type`、`status`、`related_entity_type`、`related_entity_id`、`created_at`。

规则：每次 AI HTTP 请求（含重试）写一行；重试次数体现在多行记录中。提示词全文不落库，避免隐私与体积问题；必要时在 `ai_task_logs` 记录摘要。

### 3.4 练习和答题

#### 14. practice_sessions（统一会话）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| session_type | TEXT | NOT NULL CHECK IN ('practice','review','exam') | 会话类型 |
| mode | TEXT | NOT NULL CHECK IN ('sequential','random','knowledge','difficulty','type','wrong','favorite','custom','due','manual','paper') | 模式 |
| title | TEXT | NULL | 标题 |
| bank_id | TEXT | NULL FK→question_banks.id ON DELETE SET NULL | 主要题库 |
| exam_paper_id | TEXT | NULL FK→exam_papers.id ON DELETE SET NULL | 考试试卷 |
| status | TEXT | NOT NULL DEFAULT 'in_progress' CHECK IN ('in_progress','paused','finished','cancelled') | 状态 |
| config_json | TEXT | NULL | 选题条件快照 |
| question_refs_json | TEXT | NOT NULL | 有序题目引用 `[{question_id, question_version_id, version_no, score}]` |
| question_count | INTEGER | NOT NULL CHECK >= 0 | 题数 |
| current_index | INTEGER | NOT NULL DEFAULT 0 | 当前题序号（0 基） |
| started_at | INTEGER | NOT NULL | 开始时间 |
| last_activity_at | INTEGER | NOT NULL | 最近活动 |
| paused_at | INTEGER | NULL | 进入暂停时间 |
| finished_at | INTEGER | NULL | 结束时间 |
| active_duration_ms | INTEGER | NOT NULL DEFAULT 0 | 累计活动时长（不含暂停） |
| active_since | INTEGER | NULL | 本段活动开始时间 |
| summary_json | TEXT | NULL | 结束时生成的结果摘要（派生缓存） |
| created_at / updated_at | INTEGER | NOT NULL | |

索引：`session_type`、`status`、`bank_id`、`exam_paper_id`、`started_at`、`last_activity_at`、`created_at`。

#### 15. answer_records（作答记录）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| session_id | TEXT | NOT NULL FK→practice_sessions.id ON DELETE CASCADE | |
| question_id | TEXT | NOT NULL FK→questions.id ON DELETE RESTRICT | |
| question_version_id | TEXT | NOT NULL FK→question_versions.id ON DELETE RESTRICT | 作答时的题目版本 |
| question_index | INTEGER | NOT NULL CHECK >= 0 | 会话内序号 |
| attempt_no | INTEGER | NOT NULL DEFAULT 1 CHECK >= 1 | 第几次作答 |
| status | TEXT | NOT NULL DEFAULT 'draft' CHECK IN ('draft','submitted','graded','grading_failed','cancelled') | 状态 |
| answer_mode | TEXT | NOT NULL DEFAULT 'text' CHECK IN ('text','image','mixed') | 作答方式 |
| answer_text | TEXT | NULL | 文本答案 / 图片识别确认后的文本 |
| answer_json | TEXT | NULL | 结构化答案（客观题） |
| recognition_status | TEXT | NOT NULL DEFAULT 'none' CHECK IN ('none','pending','recognized','confirmed','failed') | 识别状态 |
| recognized_text | TEXT | NULL | 最近一次识别原文（未确认） |
| recognition_task_id | TEXT | NULL FK→background_tasks.id ON DELETE SET NULL | 最近识别任务 |
| recognition_confirmed_at | INTEGER | NULL | 识别文本确认时间 |
| is_latest | INTEGER | NOT NULL DEFAULT 1 | 是否该题最新尝试 |
| time_spent_ms | INTEGER | NULL | 本题用时 |
| submitted_at | INTEGER | NULL | 提交时间 |
| graded_at | INTEGER | NULL | 最新评分产生时间 |
| created_at / updated_at | INTEGER | NOT NULL | |

唯一：`uq_answer_records_session_question_attempt(session_id, question_id, attempt_no)`；部分唯一索引 `uq_answer_records_latest(session_id, question_id) WHERE is_latest = 1`；索引 `session_id`、`question_id`、`question_version_id`、`status`、`is_latest`、`submitted_at`。

规则：

- `draft` 行可修改答案与附件；提交后不可再改。重新作答创建新行并递增 `attempt_no`，旧行 `is_latest` 置 0。
- 考试会话在试卷提交前只允许草稿，不允许为考试创建新的尝试覆盖已提交内容；提交后 `is_latest` 固定。
- 识别是可选步骤；识别结果先写入 `recognized_text`（未确认），只有用户确认后才写入 `answer_text` 并允许评分使用；未确认文本不得进入评分提示词或规则。
- 客观题图片作答以结构化 `answer_json` 为准（识别文本可辅助填写，但仍需用户确认答案）；主观题图片作答可直接用视觉模型基于图片评分，已确认文本作为补充。
- 答题历史永不因再次作答而删除。

#### 16. answer_attachments（答案图片）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| answer_record_id | TEXT | NOT NULL FK→answer_records.id ON DELETE CASCADE | |
| sort_order | INTEGER | NOT NULL DEFAULT 0 | 排序 |
| original_filename | TEXT | NOT NULL | 原文件名 |
| original_relative_path | TEXT | NOT NULL | 原图路径（必存） |
| processed_relative_path | TEXT | NULL | 旋转/裁剪/压缩后的图 |
| mime_type | TEXT | NOT NULL | |
| size_bytes | INTEGER | NOT NULL CHECK >= 0 | 原图大小 |
| sha256 | TEXT | NOT NULL | 原图哈希 |
| width / height | INTEGER | NULL | 原图尺寸 |
| rotation_degrees | INTEGER | NOT NULL DEFAULT 0 CHECK IN (0,90,180,270) | |
| crop_json | TEXT | NULL | `{x,y,w,h}`（原图坐标系） |
| compress_json | TEXT | NULL | `{max_side, quality}` |
| recognition_status | TEXT | NOT NULL DEFAULT 'none' CHECK IN ('none','pending','recognized','failed') | 附件识别状态 |
| ocr_text | TEXT | NULL | 该图识别文本 |
| ocr_confidence | REAL | NULL CHECK BETWEEN 0 AND 1 | |
| recognition_source | TEXT | NULL CHECK IN ('ocr','vision_ai') | |
| recognition_task_id | TEXT | NULL FK→background_tasks.id ON DELETE SET NULL | |
| created_at / updated_at | INTEGER | NOT NULL | |
| deleted_at | INTEGER | NULL | 逻辑删除（原图保留） |

索引：`answer_record_id`、`sort_order`、`deleted_at`、`recognition_task_id`。限制：仅允许服务端检测为图片的文件；原图永不覆盖。

#### 17. grading_results（评分结果）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| answer_record_id | TEXT | NOT NULL FK→answer_records.id ON DELETE CASCADE | |
| question_id | TEXT | NOT NULL FK→questions.id ON DELETE RESTRICT | 冗余便于统计 |
| attempt_no | INTEGER | NOT NULL DEFAULT 1 CHECK >= 1 | 第几次评分 |
| is_current | INTEGER | NOT NULL DEFAULT 1 | 当前结果 |
| method | TEXT | NOT NULL CHECK IN ('rule','ai') | 判分方式 |
| status | TEXT | NOT NULL CHECK IN ('pending_confirmation','confirmed','rejected','superseded') | 状态 |
| raw_score | REAL | NULL | 原始分（AI/规则） |
| max_score | REAL | NOT NULL CHECK >= 0 | 满分 |
| final_score | REAL | NULL | 正式分（仅 confirmed 有值） |
| scoring_points_json | TEXT | NULL | 评分点 `[{point, score, reason}]` |
| reason | TEXT | NULL | 得分理由 |
| loss_reason | TEXT | NULL | 失分原因 |
| reference_answer | TEXT | NULL | 参考答案 |
| suggestions | TEXT | NULL | 改进建议 |
| confidence | REAL | NULL CHECK BETWEEN 0 AND 1 | 置信度（模型自报，仅参考） |
| provider_id / model_id | TEXT | NULL FK→ai_providers.id / ai_models.id ON DELETE SET NULL | |
| provider_name / model_name | TEXT | NULL | 模型信息快照 |
| ai_task_id | TEXT | NULL FK→ai_tasks.id ON DELETE SET NULL | |
| confirmed_at / rejected_at | INTEGER | NULL | |
| reject_reason | TEXT | NULL | 驳回原因 |
| created_at / updated_at | INTEGER | NOT NULL | |

唯一：`uq_grading_results_answer_attempt(answer_record_id, attempt_no)`；部分唯一索引 `uq_grading_results_current(answer_record_id) WHERE is_current = 1`；索引 `answer_record_id`、`question_id`、`status`、`is_current`、`ai_task_id`、`created_at`、`confirmed_at`。

规则：

- 规则判分：`method='rule'`、`status='confirmed'`、`final_score=raw_score`（D-GRADE-01，已确认）。
- AI 判分：`status='pending_confirmation'`、`final_score=NULL`，等待用户确认或改分。
- 已 `confirmed` 的结果不允许重新 AI 判分（返回 409）；改分通过 `grading_adjustments` 审计。
- `pending_confirmation` / `rejected` 可重新判分：新建一行，旧行 `is_current=0`、`status='superseded'`。
- **统计口径：** 只统计 `is_current=1 AND status='confirmed'` 的结果。
- 驳回只允许对 `pending_confirmation` 执行；驳回后不计正式成绩，可重新判分或人工改分（改分时 `before_score=raw_score`，改分后转为 `confirmed`）。

#### 18. wrong_questions（错题）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| question_id | TEXT | NOT NULL UNIQUE FK→questions.id ON DELETE CASCADE | |
| question_version_id | TEXT | NULL FK→question_versions.id ON DELETE SET NULL | 最近错误版本 |
| wrong_count | INTEGER | NOT NULL DEFAULT 1 CHECK >= 1 | 错误次数 |
| first_wrong_at / last_wrong_at | INTEGER | NOT NULL | |
| last_answer_record_id | TEXT | NULL FK→answer_records.id ON DELETE SET NULL | |
| last_grading_result_id | TEXT | NULL FK→grading_results.id ON DELETE SET NULL | |
| last_session_id | TEXT | NULL FK→practice_sessions.id ON DELETE SET NULL | |
| wrong_reason | TEXT | NULL | 最近失分原因 |
| user_note | TEXT | NULL | 用户备注 |
| mastered | INTEGER | NOT NULL DEFAULT 0 | 是否已掌握 |
| mastered_at | INTEGER | NULL | 掌握时间 |
| created_at / updated_at | INTEGER | NOT NULL | |

索引：`question_id`（唯一）、`last_wrong_at`、`wrong_count`、`mastered`。

规则：在评分结果变为 `confirmed`（含规则自动确认与改分）时，按 `final_score < max_score` 判定并写入/更新；不会因为后来答对而自动移除，由用户标记掌握或由再次答错重新激活（`mastered` 置 0）。

#### 19. review_records（间隔复习调度）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| question_id | TEXT | NOT NULL UNIQUE FK→questions.id ON DELETE CASCADE | 每题一条调度 |
| due_at | INTEGER | NOT NULL | 下次到期时间 |
| interval_days | REAL | NOT NULL DEFAULT 1 CHECK >= 0 | 间隔 |
| ease_factor | REAL | NOT NULL DEFAULT 2.5 CHECK >= 1.3 | 难度因子 |
| repetitions | INTEGER | NOT NULL DEFAULT 0 CHECK >= 0 | 连续成功次数 |
| lapses | INTEGER | NOT NULL DEFAULT 0 CHECK >= 0 | 遗忘次数 |
| mastery_level | INTEGER | NOT NULL DEFAULT 0 CHECK BETWEEN 0 AND 5 | 掌握度 |
| last_reviewed_at | INTEGER | NULL | |
| last_quality | INTEGER | NULL CHECK BETWEEN 0 AND 5 | 最近质量分 |
| last_answer_record_id | TEXT | NULL FK→answer_records.id ON DELETE SET NULL | |
| last_grading_result_id | TEXT | NULL FK→grading_results.id ON DELETE SET NULL | |
| strategy | TEXT | NOT NULL DEFAULT 'sm2' | 生成该调度的策略名 |
| status | TEXT | NOT NULL DEFAULT 'active' CHECK IN ('active','paused','mastered') | 调度/提醒状态 |
| created_at / updated_at | INTEGER | NOT NULL | |

索引：`due_at`、`status`、`mastery_level`、`last_reviewed_at`、`question_id`（唯一）。

规则：`active` 且 `due_at <= now` 视为待复习；`paused` 不进入待复习；`mastered` 可继续保留但默认不进待复习。策略参数在 `app_settings['review.strategy']`；默认在练习/复习会话评分确认后更新，考试是否更新由策略配置项 `include_exams` 决定（默认 false）。复习历史通过 `practice_sessions(session_type='review')` 查询。

#### 20. favorites（收藏）

| 字段 | 类型 | 约束 |
|---|---|---|
| id | TEXT | PK |
| question_id | TEXT | NOT NULL UNIQUE FK→questions.id ON DELETE CASCADE |
| note | TEXT | NULL |
| created_at / updated_at | INTEGER | NOT NULL |

索引：`question_id`（唯一）、`created_at`。

### 3.5 考试管理

#### 21. exam_papers（试卷）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| title | TEXT | NOT NULL | 名称 |
| description | TEXT | NULL | 说明 |
| bank_ids_json | TEXT | NULL | 涉及题库 |
| status | TEXT | NOT NULL DEFAULT 'published' CHECK IN ('draft','published','archived') | 状态 |
| assembly_mode | TEXT | NOT NULL CHECK IN ('manual','random') | 组卷方式 |
| assembly_config_json | TEXT | NULL | 随机组卷条件快照 |
| total_score | REAL | NOT NULL CHECK > 0 | 总分 |
| duration_minutes | INTEGER | NOT NULL CHECK > 0 | 时长（分钟） |
| question_count | INTEGER | NOT NULL CHECK > 0 | 题数 |
| created_at / updated_at | INTEGER | NOT NULL | |
| deleted_at | INTEGER | NULL | 软删除 |

索引：`status`、`created_at`、`deleted_at`。

规则：`total_score` 必须等于 `exam_questions.score` 之和；有 `exam_records` 的试卷禁止修改题目与分值，只能归档/复制新卷。

#### 22. exam_questions（试卷题目）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| paper_id | TEXT | NOT NULL FK→exam_papers.id ON DELETE CASCADE | |
| question_id | TEXT | NOT NULL FK→questions.id ON DELETE RESTRICT | |
| question_version_id | TEXT | NOT NULL FK→question_versions.id ON DELETE RESTRICT | 固定版本 |
| order_no | INTEGER | NOT NULL CHECK >= 1 | 题序 |
| score | REAL | NOT NULL CHECK > 0 | 本题满分 |
| created_at | INTEGER | NOT NULL | |

唯一：`uq_exam_questions_paper_question(paper_id, question_id)`；`uq_exam_questions_paper_order(paper_id, order_no)`；索引 `paper_id`、`question_id`。

#### 23. exam_records（考试记录）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| paper_id | TEXT | NOT NULL FK→exam_papers.id ON DELETE RESTRICT | |
| session_id | TEXT | NOT NULL UNIQUE FK→practice_sessions.id ON DELETE RESTRICT | 实际答题会话 |
| status | TEXT | NOT NULL DEFAULT 'in_progress' CHECK IN ('in_progress','submitted','confirmed','cancelled') | 状态 |
| submit_reason | TEXT | NULL CHECK IN ('manual','timeout') | 提交方式 |
| started_at | INTEGER | NOT NULL | 开始 |
| deadline_at | INTEGER | NOT NULL | 截止时间 |
| submitted_at | INTEGER | NULL | 提交时间 |
| duration_ms | INTEGER | NULL | 实际用时 |
| max_score | REAL | NOT NULL | 开始时锁定的总分 |
| raw_score | REAL | NULL | 当前最新评分原始分合计（含待确认，仅展示） |
| confirmed_score | REAL | NULL | 正式成绩合计（仅已确认） |
| confirmed_at | INTEGER | NULL | 全部确认时间 |
| created_at / updated_at | INTEGER | NOT NULL | |

索引：`paper_id`、`session_id`（唯一）、`status`、`started_at`、`confirmed_at`。

规则：

- `status='confirmed'` 当且仅当会话已提交且试卷内每题都有 `is_current=1 AND status='confirmed'` 的评分结果；此时 `confirmed_score` 才可作为正式考试成绩。
- `raw_score` 仅用于页面展示，不进入正式统计。
- 超时由服务端判定：`submit_reason='timeout'`；超时后迟到请求不得改变答案，服务端按已保存草稿提交。
- 允许多次考试尝试（无账号系统，不区分考生），每次一条 `exam_records`。

### 3.6 系统管理

#### 24. app_settings

| 字段 | 类型 | 约束 |
|---|---|---|
| id | TEXT | PK |
| key | TEXT | NOT NULL UNIQUE |
| value_json | TEXT | NOT NULL |
| category | TEXT | NOT NULL DEFAULT 'general' |
| description | TEXT | NULL |
| created_at / updated_at | INTEGER | NOT NULL |

索引：`key`（唯一）、`category`。

默认种子（`seed_settings` 服务在启动时补齐，不覆盖已有值）：

| key | 默认值 | 说明 |
|---|---|---|
| `security.allowed_cidrs` | `["127.0.0.0/8","10.0.0.0/8","172.16.0.0/12","192.168.0.0/16"]` | 允许访问的客户端网段 |
| `security.cors_origins` | `[]` | 额外允许的浏览器 Origin；空=仅同源 |
| `security.origin_check` | `true` | 浏览器跨源写请求校验 |
| `security.upload_max_file_mb` | `100` | 单个文件上限 |
| `security.image_max_file_mb` | `20` | 答案图片上限 |
| `security.upload_max_request_mb` | `200` | 单次请求总上限 |
| `security.allowed_extensions` | `["pdf","docx","pptx","xlsx","png","jpg","jpeg","webp","bmp","tiff"]` | 资料/图片扩展名白名单 |
| `security.rate_limit` | `{"enabled":true,"default_per_minute":120,"ai_per_minute":30,"upload_per_minute":20}` | 限流 |
| `ai.purpose_bindings` | `{}` | 用途→模型 ID |
| `ai.chunk_max_chars` | `12000` | 长文档分块字符上限 |
| `ocr.languages` | `"chi_sim+eng"` | Tesseract 语言 |
| `ocr.tesseract_cmd` | `""` | 空=使用 tesserocr 内置引擎；填写=外部 Tesseract CLI |
| `ocr.max_image_side` | `4000` | 预处理最大边长（像素） |
| `ocr.text_threshold_chars` | `20` | PDF 文本层字符数低于此值则 OCR |
| `review.strategy` | 见下方示例 | 复习策略 |
| `review.include_exams` | `false` | 考试成绩是否更新复习调度 |
| `stats.timezone` | `"Asia/Shanghai"` | 统计日期时区 |
| `stats.subjective_correct_ratio` | `0.6` | 主观题「正确」的得分率阈值（已确认，见 API 文档） |
| `backup.retention_count` | `20` | 保留备份数量 |
| `backup.auto_enabled` | `false` | 自动备份开关 |
| `backup.auto_interval_hours` | `24` | 自动备份间隔 |
| `backup.include_uploads` | `true` | 默认包含 uploads |
| `exam.auto_submit_on_timeout` | `true` | 超时自动交卷 |
| `app.theme_default` | `"dark"` | 新浏览器默认主题（本地可覆盖） |
| `generation.defaults` | `{"count":10,"types":["single_choice","multiple_choice","true_false","short_answer"],"difficulty":"medium"}` | 生成默认参数 |

`review.strategy` 示例：

```json
{
  "name": "sm2",
  "initial_interval_days": 1,
  "ease_default": 2.5,
  "min_ease": 1.3,
  "mastered_interval_days": 21,
  "include_exams": false,
  "quality_from_ratio": [
    {"min_ratio": 0.9, "quality": 5},
    {"min_ratio": 0.75, "quality": 4},
    {"min_ratio": 0.5, "quality": 3},
    {"min_ratio": 0.25, "quality": 2},
    {"min_ratio": 0.0, "quality": 1}
  ]
}
```

#### 25. backup_records

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| filename | TEXT | NOT NULL | 文件名 |
| relative_path | TEXT | NOT NULL | 相对 `data/backups/` |
| size_bytes | INTEGER | NULL | 大小 |
| sha256 | TEXT | NULL | 文件哈希 |
| status | TEXT | NOT NULL DEFAULT 'pending' CHECK IN ('pending','running','succeeded','failed','deleted') | 状态 |
| backup_type | TEXT | NOT NULL DEFAULT 'manual' CHECK IN ('manual','auto','pre_restore') | 类型 |
| includes_uploads | INTEGER | NOT NULL DEFAULT 1 | 是否包含 uploads |
| task_id | TEXT | NULL FK→background_tasks.id ON DELETE SET NULL | 备份任务 |
| note | TEXT | NULL | 备注 |
| error_message | TEXT | NULL | 错误 |
| created_at | INTEGER | NOT NULL | |
| completed_at | INTEGER | NULL | |
| deleted_at | INTEGER | NULL | |
| last_restored_at | INTEGER | NULL | 最近一次被恢复时间 |
| restore_count | INTEGER | NOT NULL DEFAULT 0 | 被恢复次数 |

索引：`status`、`created_at`、`task_id`、`deleted_at`。

规则：备份文件为 zip，内含 `manifest.json`、`app.db`（SQLite 在线备份）与 `uploads/`（可选）；**不包含** `data/keys/` 与日志。恢复为同步管理操作，执行前先生成 `pre_restore` 安全备份；恢复需应用版本兼容检查，成功后执行必要迁移。

#### 26. question_tags

| 字段 | 类型 | 约束 |
|---|---|---|
| id | TEXT | PK |
| name | TEXT | NOT NULL |
| created_at / updated_at | INTEGER | NOT NULL |

唯一：`uq_question_tags_name_nocase(name COLLATE NOCASE)`。

#### 27. question_tag_relations

| 字段 | 类型 | 约束 |
|---|---|---|
| id | TEXT | PK |
| question_id | TEXT | NOT NULL FK→questions.id ON DELETE CASCADE |
| tag_id | TEXT | NOT NULL FK→question_tags.id ON DELETE CASCADE |
| created_at | INTEGER | NOT NULL |

唯一：`uq_question_tag_relations(question_id, tag_id)`；索引 `tag_id`。

### 3.7 补充数据表

#### 28. grading_adjustments（人工改分审计）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| grading_result_id | TEXT | NOT NULL FK→grading_results.id ON DELETE CASCADE | |
| answer_record_id | TEXT | NOT NULL FK→answer_records.id ON DELETE CASCADE | |
| before_score | REAL | NOT NULL | 修改前分数 |
| after_score | REAL | NOT NULL | 修改后分数 |
| reason | TEXT | NOT NULL | 修改原因 |
| adjusted_at | INTEGER | NOT NULL | 修改时间 |
| created_at | INTEGER | NOT NULL | |

索引：`grading_result_id`、`answer_record_id`、`adjusted_at`。只追加，不更新、不删除。

#### 29. learning_daily_stats（每日统计缓存）

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| stat_date | TEXT | NOT NULL UNIQUE | `YYYY-MM-DD`（`stats.timezone`） |
| practice_session_count | INTEGER | NOT NULL DEFAULT 0 | 当日开始的练习会话数 |
| review_session_count | INTEGER | NOT NULL DEFAULT 0 | 当日开始的复习会话数 |
| exam_count | INTEGER | NOT NULL DEFAULT 0 | 当日已确认的考试数 |
| answer_count | INTEGER | NOT NULL DEFAULT 0 | 当日提交且已确认的作答题数 |
| correct_count | INTEGER | NOT NULL DEFAULT 0 | 其中正确数（口径见 API 文档） |
| wrong_count | INTEGER | NOT NULL DEFAULT 0 | 其中错误数 |
| review_count | INTEGER | NOT NULL DEFAULT 0 | 其中属于复习会话的已确认作答题数 |
| study_duration_ms | INTEGER | NOT NULL DEFAULT 0 | 当日学习时长 |
| confirmed_score_sum | REAL | NOT NULL DEFAULT 0 | 已确认得分合计 |
| max_score_sum | REAL | NOT NULL DEFAULT 0 | 对应满分合计 |
| type_breakdown_json | TEXT | NULL | 按题型统计 |
| knowledge_point_breakdown_json | TEXT | NULL | 按知识点统计 |
| computed_at | INTEGER | NOT NULL | 重算时间 |

索引：`stat_date`（唯一）。

### 3.8 后台任务（新增表，D-DB-01 已确认）

#### 30. background_tasks

| 字段 | 类型 | 约束 | 说明 |
|---|---|---|---|
| id | TEXT | PK | |
| task_type | TEXT | NOT NULL CHECK IN ('document_parse','ocr','document_analysis','knowledge_extraction','question_generation','question_import','question_export','text_grading','image_recognition','image_grading','backup','stats_rebuild') | 任务类型 |
| status | TEXT | NOT NULL DEFAULT 'pending' CHECK IN ('pending','running','succeeded','partial','failed','cancelled') | 状态 |
| priority | INTEGER | NOT NULL DEFAULT 0 | 越大越先执行 |
| payload_json | TEXT | NOT NULL DEFAULT '{}' | 任务参数（不含密钥） |
| result_json | TEXT | NULL | 结果摘要 |
| progress | INTEGER | NOT NULL DEFAULT 0 CHECK BETWEEN 0 AND 100 | 进度 |
| attempt | INTEGER | NOT NULL DEFAULT 1 CHECK >= 1 | 当前尝试次数 |
| max_attempts | INTEGER | NOT NULL DEFAULT 3 CHECK >= 1 | 自动重试上限 |
| retry_of_task_id | TEXT | NULL FK→background_tasks.id ON DELETE SET NULL | 手动重试来源 |
| cancel_requested | INTEGER | NOT NULL DEFAULT 0 | 取消请求标志 |
| timeout_seconds | INTEGER | NULL | 单次执行超时 |
| related_entity_type | TEXT | NULL | 业务关联 |
| related_entity_id | TEXT | NULL | 业务关联 ID |
| worker_id | TEXT | NULL | 占用 Worker |
| lease_expires_at | INTEGER | NULL | 租约到期 |
| heartbeat_at | INTEGER | NULL | 最近心跳 |
| error_code / error_message | TEXT | NULL | 最近错误 |
| created_at | INTEGER | NOT NULL | 入队时间 |
| started_at | INTEGER | NULL | 最近一次开始时间 |
| finished_at | INTEGER | NULL | 完成时间 |
| updated_at | INTEGER | NOT NULL | |

索引：`idx_bg_tasks_claim(status, priority DESC, created_at)`、`idx_bg_tasks_type(task_type)`、`idx_bg_tasks_related(related_entity_type, related_entity_id)`、`idx_bg_tasks_lease(status, lease_expires_at)`、`idx_bg_tasks_retry_of(retry_of_task_id)`、`idx_bg_tasks_created_at(created_at)`。

执行语义（详见阶段一计划）：

- Worker 用写事务原子领取 `status='pending'` 的任务，置 `running` 并写入 `worker_id`、`lease_expires_at`、`heartbeat_at`、`started_at`。
- 执行期间定期续租与心跳；进程崩溃后，租约过期的 `running` 任务被回收为 `pending`（计一次尝试），超过 `max_attempts` 则 `failed`。
- 取消：`pending` 直接置 `cancelled`；`running` 置 `cancel_requested=1`，由任务在检查点协作退出，最终置 `cancelled`。
- 自动重试：瞬时错误（`TransientTaskError`）在未超过 `max_attempts` 时回到 `pending`，`attempt+1`；永久错误直接 `failed`。
- 手动重试：仅对 `failed` / `cancelled` 终态创建新任务（`retry_of_task_id` 指向原任务），原任务与日志保留。
- 日志写入 `background_task_logs`，任务详情接口按时间返回。
- 所有任务处理器必须幂等或可安全重入（至少对已完成的子步骤不重复产生副作用）。

#### 31. background_task_logs

| 字段 | 类型 | 约束 |
|---|---|---|
| id | TEXT | PK |
| task_id | TEXT | NOT NULL FK→background_tasks.id ON DELETE CASCADE |
| level | TEXT | NOT NULL CHECK IN ('debug','info','warning','error') |
| message | TEXT | NOT NULL |
| details_json | TEXT | NULL |
| created_at | INTEGER | NOT NULL |

索引：`idx_bg_task_logs_task_time(task_id, created_at)`。

---

## 4. 关系速览

- `question_banks` 1—N `categories`、`questions`、`knowledge_points`、`documents`。
- `categories` 自关联（`parent_id`）；`knowledge_points` 自关联（`parent_id`，合并时 `merged_into_id`）。
- `questions` N—N `knowledge_points`（`question_knowledge_points`）；N—N `question_tags`（`question_tag_relations`）。
- `questions` 1—N `question_versions`；`questions.ai_task_id` → `ai_tasks`。
- `documents` 1—N `document_pages`；`questions.source_document_id` → `documents`（SET NULL + 快照）。
- `practice_sessions` 1—N `answer_records`；`answer_records` 1—N `answer_attachments`、`grading_results`。
- `grading_results` 1—N `grading_adjustments`。
- `exam_papers` 1—N `exam_questions`；`exam_papers` 1—N `exam_records`；`exam_records.session_id` → `practice_sessions`（1:1）。
- `questions` 1—1 `wrong_questions`（可选）、`review_records`（可选）、`favorites`（可选）。
- `ai_providers` 1—N `ai_models`；AI 任务关联 `background_tasks`；`ai_usage_logs` 关联 provider/model/ai_task。
- `backup_records.task_id` → `background_tasks`。

数据保留规则：

1. 删除资料：软删除，`documents` / `document_pages` 保留；题目来源通过 `source_document_id` + `source_snapshot_json` 可追溯。
2. 删除题目：软删除/归档，所有历史 `answer_records`、`grading_results`、`wrong_questions` 保留。
3. 重新作答：新增 `answer_records` 行，不覆盖历史。
4. 重新判分：新增 `grading_results` 行，旧行保留并标 `superseded`。
5. 人工改分：`grading_adjustments` 只追加。

---

## 5. 服务层强制规则（数据库结构无法单独表达）

1. **AI 题目门禁：** 任何正式题库、练习、复习、考试选题查询必须带 `review_status='approved' AND status='active' AND deleted_at IS NULL`；AI 生成结果只能以 `pending_review` 写入。
2. **成绩门禁：** 正式成绩/统计只能基于 `is_current=1 AND status='confirmed'` 的评分结果；`pending_confirmation` 不得进入正确率、正式分数、错题、复习调度与每日统计。
3. **确认流程：** AI 评分创建后为 `pending_confirmation`；用户确认（confirm）或人工改分（adjust）后方可成为正式成绩；改分必须写审计并带原因。
4. **历史保留：** 任何业务删除均不得物理删除题目/版本/答题/评分历史。
5. **来源保留：** 题目与知识点创建时写入来源快照，资料删除不影响来源展示。
6. **模型能力：** 视觉任务要求模型 `vision.supported === true`；结构化输出未知时不得强制使用 `json_schema`，应走提示词 + 严格解析 + 校验，并提示用户；不满足能力时任务失败并给出明确原因。
7. **API Key：** 只存密文；任何日志、API 响应、任务 payload 不得出现明文。
8. **复习策略：** 调度算法通过策略接口调用，禁止在评分、练习、复习等多个业务模块里复制固定算法。
9. **统计重建：** `learning_daily_stats` 可被全量清空后按原始表重建；它不是权威数据源。
10. **分类/知识点树：** 移动父节点时服务层检测环；合并知识点时迁移题目关系与子节点。

---

## 6. 迁移策略

- 阶段一创建**完整初始迁移**（31 张表 + 索引 + CHECK + 种子设置），通过 Alembic 单一版本 `initial_schema`。这样后续阶段不再改动核心结构，只增加服务与少量索引（如需）。
- Alembic 采用 `render_as_batch=True`（SQLite 改列需要 batch），但应尽量避免 `ALTER TABLE`；结构变更必须走迁移并在阶段报告中说明。
- 应用启动时执行 `alembic upgrade head` 还是由部署脚本显式执行：由部署脚本显式执行，应用启动只做只读检查与提示（避免多进程同时迁移）；开发环境可配置自动迁移。阶段一确定并测试两种路径。
- 迁移必须创建 `alembic_version`；外键约束在迁移连接上开启。
- 测试：用临时 SQLite 文件执行 `upgrade head`，校验 31 张业务表存在、关键唯一索引与 CHECK 生效、`downgrade base` 可回退。

---

## 7. 待用户确认事项

| 编号 | 事项 | 建议 |
|---|---|---|
| D-DB-01 | 是否新增 `background_tasks`、`background_task_logs`（29→31 张） | 建议新增 |
| D-GRADE-01 | 客观题规则判分是否自动确认，AI 判分才需人工确认 | 建议自动确认 |
| 其他 | 如需 `answer_submissions` 之类的表，本设计用 `answer_records` 多尝试实现，不新增 | 保持 31 张 |

确认后本 Schema 冻结为 V1.0；后续任何调整需先说明原因、关系变化与迁移方式。

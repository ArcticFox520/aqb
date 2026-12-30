# 阶段完成报告

**阶段名称：** 阶段三：AI 接入与题库生成

**完成状态：** 实现、自动化测试、迁移检查、真实浏览器流程验证和独立代码审查（无 Critical，5 个 Important 已修复）已完成；**2026-12-30 用户验收通过，已合并到 `main`（合并提交 `e809495`）**。本环境未配置真实外部模型，正式部署时仍需用真实 OpenAI-compatible 配置复核；阶段四开始实施。

**本阶段完成内容：**

- 实现 OpenAI-compatible 服务商与模型配置：base URL、模型名、超时、重试、最大输出、温度、启停；API Key 使用 Fernet 加密存库，主密钥来自 `AQB_ENCRYPTION_KEY` 或 `data/keys/master.key`；API 只返回 `has_api_key`/`api_key_hint`，响应、日志和任务参数不出现明文；支持缺省保留、空串清除、强制删除与用途绑定清理。
- 实现 AI 客户端与能力门禁：`/models` 连通性、聊天补全、JSON 模式/结构化输出/视觉三态探测、错误分类、重试、用量日志；探测结果会按 `probe` 来源写入能力；不支持结构化输出时按严格解析降级；用途绑定缺失明确返回 40905，不猜测模型。
- 实现 AI 任务与知识点：任务记录、日志、进度、取消/重试与旧任务防护；知识点提取按 `ai.chunk_max_chars` 分块、保留来源资料/页码/快照、去重合并，并提供人工 CRUD/合并。
- 实现 AI 题目生成与审核：支持资料或知识点来源、题库/分类、数量/题型/难度、模型覆盖、补充要求和最佳努力的自动知识点提取；严格校验题型、选项、答案、知识点范围和来源页码，重复题干跳过；生成结果强制 `pending_review`，写入初始版本与来源快照；数量不足返回 `partial`，不补假题；确认/驳回逐题处理，驳回必填原因，确认前题目不会出现在默认题库列表。
- 实现题库/分类/标签/知识点与题目管理：分类层级/环校验、跨题库校验、重名与删除冲突、标签大小写不敏感判重；题目七种题型、筛选/搜索/排序/分页、知识点/标签关系替换、版本记录、历史恢复、软删除/恢复、来源快照；导入支持 JSON/XLSX，错误行不阻断其他行；同步与异步导出及任务下载。
- 实现前端页面：`/ai`（服务商/模型 CRUD、测试、用途绑定、用量、密钥回填保护）、`/generate`（表单、进度/日志、完成后进入审核、40905 提示）、`/generations`、`/generations/:id`（逐题/批量确认/驳回、skipped 原因、校验警告、编辑入口）、`/banks`（题库切换/新建、搜索/筛选/排序/分页、分类树、知识点/标签筛选、待审核入口、新建题目、导入导出）、`/questions/:id`（内容/来源快照/版本/编辑/归档恢复/版本恢复）；资料上传表单接入真实 `/banks` 归属题库选择器。
- 调整前端请求节奏：服务商/模型/绑定操作使用本地状态，不重复拉取全部 AI 资源；生成任务/审核/历史轮询为 6–8 秒，审核详情仅在终态拉取结果，避免 30 次/分钟的 AI 限流被页面轮询耗尽。

**修改的文件：**

- 后端新增：`backend/app/core/secrets.py`、`backend/app/ai/client.py`、`backend/app/services/ai_service.py`、`ai_task_service.py`、`knowledge_service.py`、`question_bank_service.py`、`question_service.py`、`question_io.py`、`generation_service.py`、`backend/app/api/v1/ai.py`、`banks.py`、`questions.py`、`generation.py`、`backend/app/workers/ai_handlers.py`、`question_handlers.py`。
- 后端修改：`backend/app/ai/prompts.py`、`backend/app/api/v1/__init__.py`、`documents.py`、`tasks.py`、`backend/app/workers/handlers.py`。
- 前端新增：`frontend/js/pages/ai-config.js`、`generate.js`、`generations.js`、`generation-detail.js`、`banks.js`、`question-detail.js`、`frontend/js/question-ui.js`、`question-editor.js`、`frontend/css/ai.css`、`banks.css`。
- 前端修改：`frontend/js/api.js`、`app.js`、`router.js`、`shell.js`、`pages/documents.js`、`frontend/index.html`。
- 测试新增：`test_secret_service.py`、`test_ai_config_api.py`、`test_ai_client.py`、`test_ai_tasks_api.py`、`test_knowledge_extraction.py`、`test_question_bank_api.py`、`test_questions_api.py`、`test_question_import_export.py`、`test_ai_generation.py`、`test_ai_generation_frontend_static.py`、`test_banks_frontend_static.py`。
- 文档：`README.md`、`docs/00`、`docs/01`、`docs/02`、`docs/03`、本报告、`docs/screenshots/phase3-*.png`、阶段三实施计划。

**数据库变更：**

- 无表结构变更；仍为 31 张业务表与 `alembic_version`，无新 Alembic 迁移。
- 沿用既有 `ai.*`、`generation.defaults` 等设置；未新增默认设置。
- 临时数据目录迁移检查：`alembic upgrade head` 成功、`alembic check` 报告 “No new upgrade operations detected.”、`alembic current` 为 `initial_schema (head)`。

**测试情况：**

- 完整测试命令：`.\.venv\Scripts\python.exe -m pytest backend/tests -q`
  - 当前结果：**221 passed in 31.70s**（2026-12-30）。
- 测试覆盖：密钥创建/修改/删除与主密钥异常；服务商/模型/绑定与能力探测；AI 协议错误、JSON 解析与用量；AI 任务取消/重试/旧任务防护；知识点提取与合并；生成门禁、非法/重复/页码/知识点过滤、数量不足 `partial`、确认/驳回与原因；题库/分类/标签/知识点；题目 CRUD/版本/恢复/来源快照；JSON/XLSX 导入导出；前端静态路由、API 接入、无 `innerHTML`、密钥不回填、40905 和审核交互。
- 真实浏览器流程验证（Chrome 无头，连接本机运行的应用；**AI 侧使用本地假 OpenAI-compatible 服务，仅用于验证协议和 UI 工作流，不代表真实外部模型验收**）：
  - 在 `/ai` 创建服务商、模型并绑定 `question_generation`；通过界面运行模型能力测试，确认视图显示连通性/结构化输出/视觉检测结果。
  - 上传并解析真实文本 PDF，在 `/generate` 选择资料、题型、数量，提交生成，观察进度/日志并自动进入 `/generations/:id`。
  - 审核页逐题通过和全部驳回，验证 `pending_review` 门禁、pending 数量变化、驳回原因写入；通过后题目出现在 `/banks` 默认列表。
  - 题目详情编辑生成 v2、版本快照按需读取、归档后刷新/返回题库“已归档”筛选仍可恢复、版本列表与版本恢复；来源资料删除后仍显示创建时的来源快照。
  - `/banks` 的 JSON 导入、XLSX 导出下载、待审核入口、筛选与新建题目表单；`/documents` 上传表单的归属题库选择器。
  - 深色/浅色主题页面截图见末尾；浏览器控制台无异常。
- 文档/路由静态验证：`/ai`、`/generate`、`/generations`、`/generations/:id`、`/banks`、`/questions/:id` 均返回 SPA；静态资源可访问。

**独立审查与修复（2026-12-30）：**

- 独立审查：fresh reviewer，只读审查范围 `47d996d..156c871`（含审查前修复提交 156c871）；结论 **With fixes**，Critical 0、Important 5、Minor 若干。
- **I-1（已修复）**：题目的版本抽屉读取了列表项不存在的 `snapshot`，显示为空。修复：展开时调用 `GET /questions/{id}/versions/{version_no}` 获取快照；静态断言防止回退，并在浏览器中确认 v1/v2 快照可见。
- **I-2（已修复）**：仅修改 `parent_id` 移动分类到存在同名兄弟节点的位置，绕过重名校验并触发数据库唯一索引 500。修复：名称或父节点变化时统一校验同层重名，返回 409；新增移动冲突回归测试。
- **I-3（已修复）**：知识点合并时源节点的活跃子节点与目标节点下已有同名子节点冲突，提交时触发唯一索引 500。修复：合并前检查活跃子节点名称冲突并返回 409 及冲突名称；新增回归测试。
- **I-4（已修复）**：主密钥丢失/损坏时 `POST /ai/test` 触发未处理 500。修复：测试接口捕获 `SecretError` 并返回 50301 的“密钥存储不可用”提示；新增回归测试。
- **I-5（已修复）**：题目归档后刷新 `GET /questions/{id}` 返回 404，题库没有“已归档”入口，离开详情页后无法恢复。修复：详情与版本接口允许读取已归档题目，题库增加“题目范围：正式题目/已归档”筛选和已归档状态标签，后端列表/导出支持 `include_archived`；恢复后回正式题库。新增后端测试和浏览器回归。
- **审查前已修复**：服务商 `last_test_status` 不再因模型视觉/结构化能力不支持而被标记为连接失败（提交 156c871，含回归断言）。
- **审查后验证**：全量测试 **221 passed in 31.70s**；修复后的版本快照、归档后刷新、已归档列表和恢复流程在 Chrome 中重新验证；浏览器控制台无异常。
- **Minor 已记录、未在本次修复**：`PUT /ai/models` 未复用创建时的范围校验且迁移同名模型可能 500；OpenAI 客户端未识别 `finish_reason=length` 截断；导入错误项缺少 `field` 字段；`shell.js` 的 `/questions/:id` 题库导航高亮未连接到 DOM；生成审核卡未展示评分标准、生成表单无分类选择器；题目文本长度上限未实现。这些不影响本阶段验收主流程。
- 需在验收前由用户知悉的环境限制：本机没有可用的真实外部 AI 凭据，因此本报告中的 AI 端到端流程使用本地假 OpenAI-compatible 服务；真实服务商的协议/鉴权/限流/模型能力差异仍待用户使用真实配置验收。

**未解决问题与已知限制：**

- **本环境未验证真实外部模型**：阶段三验收所用的 AI 工作流由本地假 OpenAI-compatible 服务验证；真实服务商配置、鉴权、限流和模型能力差异仍需在正式部署环境按“上传资料 → 生成 → 人工审核 → 正式题库”复核。
- 生成来源超过 `ai.chunk_max_chars` 时只使用前段可见内容并记录 `truncated_source`；`auto_extract_knowledge` 为最佳努力，失败回退正文，超长资料的建议流程是先做知识点提取或拆分资料。
- 生成结果不足请求数量时为 `partial`，不会补造题目；被跳过的非法/重复/越界题只在任务结果/日志中列出，不会写入题库。
- AI 限流为按 IP 的 30 次/分钟（配置可调）；前端轮询已降到 6–8 秒并减少请求，但大量快速手动操作仍可能触发 429，需稍后重试。
- 前端使用本地假服务截图中的“UI 冒烟服务商/smoke-model”仅为验证数据；验收时应忽略这些测试记录或使用新数据目录。
- 阶段一/阶段二已记录的若干 Minor 项（部分错误文本内部路径、轮询无指数退避、系统 Tesseract CLI 未实测等）不在本阶段处理。

**验收与后续（阶段三已合并，进入阶段四）：**

1. 正式部署时在 `/ai` 配置真实 OpenAI-compatible 服务商与模型，执行连通性/能力测试并绑定 `question_generation`（必要时绑定 `knowledge_extraction`）。
2. 上传并解析真实资料，在 `/generate` 生成题目，在 `/generations/:id` 通过/驳回并核对原因，再到 `/banks` 验证审核门禁与题库列表。
3. 阶段四从 `main` 新建分支，按阶段四计划实现练习、图片作答与 AI 阅卷；不把阶段三的假服务验证结果当作真实外部模型验收。

**阶段三截图：**

![AI 模型配置](../screenshots/phase3-ai-config-dark.png)

![AI 题目生成](../screenshots/phase3-generate-dark.png)

![生成任务审核（待审核）](../screenshots/phase3-review-dark.png)

![题库列表](../screenshots/phase3-banks-dark.png)

![题目详情（待审核）](../screenshots/phase3-question-detail-dark.png)

浅色主题：

![题库列表（浅色）](../screenshots/phase3-banks-light.png)

![生成任务审核（浅色）](../screenshots/phase3-review-light.png)

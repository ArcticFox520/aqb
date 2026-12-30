# 阶段三：AI 接入与题库生成实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** 在既有 31 张表上完成 OpenAI-compatible 模型接入、密钥保护、知识点提取、AI 题目生成与审核、题库/分类/标签/知识点/题目管理及对应前端页面，使真实配置的模型生成的题目只有经人工审核后才能进入正式题库。

**Architecture:** 延续阶段二的分层：`app/ai/` 负责对外协议与结构化输出解析；`app/services/` 负责配置、AI 任务、知识点和题库持久化；`app/api/v1/` 只做输入输出和统一信封；Worker handler 执行长任务并同步 `background_tasks` 与 `ai_tasks`。所有 AI 生成题强制 `review_status='pending_review'`，正式题目查询默认只返回 `approved`。

**Tech Stack:** FastAPI、SQLAlchemy 2.1、SQLite/WAL、httpx、cryptography Fernet、原生 ES Modules；不新增数据库表或迁移。

**Spec:** `docs/00-implementation-plan.md` 阶段三；`docs/01-database-schema.md` 3.1、3.3、AI 能力与用量；`docs/02-api-schema.md` 第 2、4 章；`docs/03-frontend-pages-components.md` 2.2、2.3、2.6、2.7、2.17；`docs/04-feasibility-conflicts.md` AI 能力与冲突建议。

## Global Constraints

- 不新增/修改 31 张既有表的字段或约束，不需要 Alembic 迁移；沿用现有设置项 `ai.purpose_bindings`、`ai.chunk_max_chars`、`generation.defaults`。
- API Key 只以 Fernet 密文存库；主密钥来源为 `AQB_ENCRYPTION_KEY` 或 `data/keys/master.key`；响应、日志、任务参数中不得出现明文；API 只返回 `api_key_hint`/`has_api_key`。
- 所有 API 使用统一信封和既有错误码；未绑定用途模型、模型能力不足、未审核题目等必须给出明确的中文错误和下一步动作。
- AI 生成题目只能以 `review_status='pending_review'` 写入，不得伪造数量不足的题目；生成数量不足时任务 `partial`。
- `/questions` 默认只返回 `approved` 且 `status='active'` 且未删除的题目；练习/考试后续只能选这些题。
- 知识点、分类、题目的删除使用软删除/归档；版本快照和来源快照不得丢失；所有长任务可取消/重试，旧任务不得覆盖新任务。
- 前端不放手写假数据、假按钮；所有 HTML 文本通过 DOM textContent 渲染；API Key 永不回填明文；缺模型时提供前往 `/ai` 的链接。
- 默认 AI 协议必须真实调用；测试使用本地假 OpenAI-compatible 服务，不把假调用结果当真实验收。

## Review Focus

- 服务商密钥：创建/修改/删除、缺省不变/空串清除、加密存储、密文不被 API 返回、主密钥丢失或损坏、用途绑定对删除的阻塞与 `force=true` 清理。
- AI 协议异常：错误 Base URL、无 Key、401/403、429、5xx、超时、连接中断、响应非 JSON、缺字段、输出截断、结构化输出不支持时的降级；日志与用量必须记录且不得泄露密钥。
- 生成门禁：AI 返回非法题型/选项/答案/知识点、数量不足、重复题、来源页码错误；未审核题不得被 `/questions` 默认查询、题库统计或后续练习选中；驳回必须记录原因。
- 知识点/题库层级：缺失父节点、跨题库引用、分类/知识点环、合并到自身/后代、删除仍有子节点或有题目的节点、重复名称；来源页码与快照保留。
- 题目版本与删除：编辑生成新版本、历史恢复、内容字段与数组字段替换、软删除后历史答题与来源快照保留；导入错误行不阻断其他行。

---

## 文件地图

**后端新增：** `app/core/secrets.py`、`app/ai/client.py`、`app/ai/prompts.py`、`app/services/ai_service.py`、`app/services/ai_task_service.py`、`app/services/knowledge_service.py`、`app/services/question_bank_service.py`、`app/services/question_service.py`、`app/api/v1/ai.py`、`app/api/v1/banks.py`、`app/api/v1/questions.py`、`app/workers/ai_handlers.py`。

**后端修改：** `app/api/v1/__init__.py`、`app/api/v1/documents.py`、`app/workers/handlers.py`、`app/core/settings_defs.py`（仅在确有需要时，不新增设置）、可能的前端路由/静态资源。

**前端新增：** `frontend/js/pages/ai-config.js`、`generate.js`、`generations.js`、`generation-detail.js`、`banks.js`、`question-detail.js`、`frontend/js/question-ui.js`、`frontend/css/ai.css`、`frontend/css/banks.css`。**前端修改：** `frontend/js/app.js`、`router.js`、`shell.js`、`index.html`、`pages/documents.js`（归属题库选择器）。

**测试新增：** `backend/tests/test_secret_service.py`、`test_ai_config_api.py`、`test_ai_client.py`、`test_ai_tasks_api.py`、`test_knowledge_extraction.py`、`test_question_bank_api.py`、`test_questions_api.py`、`test_ai_generation.py`、`test_ai_generation_frontend_static.py`、`test_banks_frontend_static.py`。

### Task 1: 密钥保护与 AI 服务商/模型/用途绑定

**Files:**
- Create: `backend/app/core/secrets.py`、`backend/app/services/ai_service.py`、`backend/app/api/v1/ai.py`
- Modify: `backend/app/api/v1/__init__.py`
- Test: `backend/tests/test_secret_service.py`、`backend/tests/test_ai_config_api.py`

**Interfaces:**
- `SecretBox(settings)`: `.encrypt(plaintext: str) -> str`、`.decrypt(token: str) -> str`；无参数时由 `settings` 决定密钥来源。
- `ai_service`: `serialize_provider`, `serialize_model`, `create_provider`, `update_provider`, `delete_provider`, `create_model`, `update_model`, `delete_model`, `get_bindings`, `set_bindings`，所有函数接收 `Session`/请求 model/必要 `settings`。
- 路由：`/ai/providers` CRUD、`/ai/models` CRUD、`/ai/bindings` GET/PUT；删除 provider 时检查绑定引用，`force=true` 解除绑定并软删模型。

- [x] 写失败测试覆盖：创建服务商后密文不可见、`api_key_hint`/`has_api_key` 正确；缺省 Key 保持不变、空串清除；Base URL 非法拒绝；绑定引用阻止删除、force 清理；重复名称/模型拒绝。
- [x] 运行失败测试并确认失败。
- [x] 实现 `SecretBox` 与 AI 配置服务/路由，注册路由。
- [x] 运行测试通过并提交。

### Task 2: OpenAI-compatible 客户端、连通性/能力测试

**Files:**
- Create: `backend/app/ai/client.py`、`backend/app/ai/prompts.py`
- Test: `backend/tests/test_ai_client.py`
- Modify: `backend/app/api/v1/ai.py`（`POST /ai/test`）

**Interfaces:**
- `OpenAICompatibleClient(provider, model, *, transport=None, settings=None)`: `.chat(messages, *, temperature=None, max_tokens=None, response_format=None) -> ChatResult`，并暴露 usage/usage 节点；错误分类为可重试/不可重试/超时/无效响应。
- `ChatResult`: `text: str`、`http_status: int | None`、`latency_ms: int | None`、`prompt_tokens/completion_tokens/total_tokens: int | None`、`raw: dict`。
- `test_connection(session, provider, model, checks, settings) -> dict`：按 API 规范返回 `{ok, checks, capabilities_saved}`，写 `ai_usage_logs`，更新 `last_test_*`/`capabilities_json`；视觉/结构化输出三态（支持/不支持/未知），网络错误不得写成“不支持”。

- [x] 用 `httpx.MockTransport` 写失败测试：成功响应、无效 Key、模型不存在、429/5xx 重试、超时、非法 JSON、结构化输出不支持、视觉拒绝/网络错误、usage 解析。
- [x] 运行失败测试并确认失败。
- [x] 实现客户端、模型能力探测与 `/ai/test`，接入用量日志。
- [x] 运行测试通过并提交。

### Task 3: AI 任务与知识点提取

**Files:**
- Create: `backend/app/services/ai_task_service.py`、`backend/app/services/knowledge_service.py`、`backend/app/workers/ai_handlers.py`、`backend/app/api/v1/knowledge.py`（或合并在 `ai.py`）
- Modify: `backend/app/workers/handlers.py`、`backend/app/api/v1/__init__.py`
- Test: `backend/tests/test_knowledge_extraction.py`、`backend/tests/test_ai_tasks_api.py`

**Interfaces:**
- `create_ai_task(session, *, task_type, purpose, payload, provider_id, model_id, document_id, related_entity_type, related_entity_id)` 返回 `(background_task, ai_task)`；`AiTask.status` 与 `BackgroundTask.status` 同步，写 `ai_task_logs`。
- `POST /ai/knowledge-extraction` 返回 `{task_id, ai_task_id}`；后台任务读取文档页、分块、调用模型、校验 JSON、创建/更新知识点，来源页码/摘录快照；重复名称不重复创建。
- `GET /ai/tasks`、`GET /ai/tasks/{id}`、`GET /ai/tasks/{id}/logs`、`GET /ai/usage`；知识点 CRUD 与合并按 API 规范。

- [x] 写失败测试：创建任务需要用途绑定/模型、文档至少一页成功、bank 存在；fake AI 返回合法知识点时写入并带来源；重复名称合并；非法 JSON/缺字段失败；取消/重试/旧任务防护；usage 汇总。
- [x] 运行失败测试并确认失败。
- [x] 实现服务、Worker handler、API。
- [x] 运行测试通过并提交。

### Task 4: 题库、分类、标签 API

**Files:**
- Create: `backend/app/services/question_bank_service.py`、`backend/app/api/v1/banks.py`
- Modify: `backend/app/api/v1/__init__.py`
- Test: `backend/tests/test_question_bank_api.py`

**Interfaces:**
- `/banks`、`/categories`、`/tags` 的 CRUD 按 API 规范；软删除、重名、删除冲突、分类环检测、标签重名 409、分类属于题库校验。
- `serialize_bank`, `serialize_category`, `serialize_tag` 返回统一字段；列表分页/过滤。

- [x] 写失败测试：bank CRUD/重名/删除仍有题目或分类时 409；分类树移动环检测/父节点必须同题库；标签 CRUD；分类/标签在题目中的引用后续可用。
- [x] 运行失败测试并确认失败。
- [x] 实现服务与路由。
- [x] 运行测试通过并提交。

### Task 5: 题目 CRUD、版本、导入导出

**Files:**
- Create: `backend/app/services/question_service.py`、`backend/app/api/v1/questions.py`
- Modify: `backend/app/api/v1/__init__.py`
- Test: `backend/tests/test_questions_api.py`、`backend/tests/test_question_import_export.py`

**Interfaces:**
- `validate_question_payload(payload, *, bank_id, category_id)` 返回规范化 JSON 字段；题型校验、选项/答案格式、知识点/标签/来源引用校验。
- 创建写 `QuestionVersion` v1 `change_type='create'`；编辑内容字段写新版本；数组全量替换；`GET /questions` 默认过滤 `approved`，显式 `review_status` 可查待审/驳回。
- 软删除/恢复、版本列表/快照/恢复；XLSX/JSON 导入与导出，导入错误行不阻断其他行。

- [x] 写失败测试：各题型校验、未审核默认不可见、编辑生成新版本/恢复历史、分类/知识点/标签引用、软删除/恢复、非法 XLSX 行继续导入、导出字段完整。
- [x] 运行失败测试并确认失败。
- [x] 实现服务、路由、导入导出。
- [x] 运行测试通过并提交。

### Task 6: AI 题目生成与审核

**Files:**
- Modify: `backend/app/services/ai_task_service.py`、`backend/app/workers/ai_handlers.py`、`backend/app/api/v1/ai.py`、`backend/app/api/v1/documents.py`
- Test: `backend/tests/test_ai_generation.py`

**Interfaces:**
- `POST /ai/generation` 与 `POST /documents/{id}/generate` 返回 `{generation_id, task_id}`；校验 count 1–50、bank、document/knowledge 至少一个、题型、分类归属、模型/用途绑定。
- 生成任务读取资料/知识点 → 调用模型 → 严格解析 → 校验 → 写入待审核题目、初始版本、知识点/来源快照；不足数量返回 `partial`，不补假题。
- `GET /ai/generation`、`/{id}`、`/{id}/results`、`POST /confirm`、`POST /reject`；确认/驳回逐题处理并返回 skipped 原因；未审核题不会进入正式题库。

- [x] 写失败测试：字段/数量/bank/分类/知识点校验；fake AI 合法/非法/不足数量；生成题 `pending_review`；确认后 `approved`、驳回记录原因；默认 `/questions` 不含待审；任务取消/重试/旧任务不覆盖。
- [x] 运行失败测试并确认失败。
- [x] 实现生成 handler、解析校验、持久化与审核 API。
- [x] 运行测试通过并提交。

### Task 7: 前端 AI 模型配置、生成、生成审核

**Files:**
- Create: `frontend/js/pages/ai-config.js`、`generate.js`、`generations.js`、`generation-detail.js`、`frontend/js/question-ui.js`、`frontend/css/ai.css`
- Modify: `frontend/js/app.js`、`router.js`、`shell.js`、`index.html`
- Test: `backend/tests/test_ai_generation_frontend_static.py`

**Interfaces:**
- `/ai`：服务商/模型 CRUD、测试、用途绑定、用量摘要；密钥只显示提示、表单不回填；无模型绑定给链接/提示。
- `/generate`：表单（资料/知识点、题库、题型、数量、难度、模型覆盖、补充要求）、任务进度/日志、完成后跳审核；40905 显示明确提示。
- `/generations`、`/generations/:id`：列表/详情、逐题审阅、单题/批量确认/驳回（必填原因）、校验警告、编辑仍待审、skipped 原因展示。

- [x] 写静态/行为测试：路由存在、无假按钮、无 `innerHTML`、密钥字段不回填、40905 提示、审核确认/驳回交互。
- [x] 运行失败测试并确认失败。
- [x] 实现页面、路由、导航和样式。
- [x] 运行测试通过并提交。

### Task 8: 前端题库管理、题目详情与资料归属题库

**Files:**
- Create: `frontend/js/pages/banks.js`、`question-detail.js`、`frontend/css/banks.css`
- Modify: `frontend/js/pages/documents.js`（上传题库选择器，资料 API 已支持 bank_id）、`app.js`、`router.js`、`shell.js`、`index.html`
- Test: `backend/tests/test_banks_frontend_static.py`

**Interfaces:**
- `/banks`：题库切换、搜索/筛选/排序/分页、分类树、知识点/标签筛选、新建/编辑/归档题目、待审核筛选入口、导入导出入口。
- `/questions/:id`：题干/选项/答案/解析/评分标准/知识点/标签/来源快照/审核/版本；编辑、归档/恢复、版本列表/恢复；来源资料删除仍显示快照。
- 上传资料表单增加题库选择器，使用 `/banks` 真实数据。

- [x] 写静态/行为测试：路由、无假按钮、默认题目过滤、待审核入口、题库选择器、来源快照提示、导入导出控件。
- [x] 运行失败测试并确认失败。
- [x] 实现页面、路由、导航、样式和资料上传题库选择。
- [x] 运行测试通过并提交。

### Task 9: 文档、阶段报告、最终审查

**Files:**
- Create: `docs/phase-reports/phase-3.md`
- Modify: `README.md`、`docs/00`、`docs/02`、`docs/03`、可能的 `docs/01`
- Test: 全量测试、迁移检查、真实浏览器截图

- [x] 运行完整测试与迁移检查，更新文档和阶段报告。
- [x] 在一个独立、全新上下文中做整分支审查；只修 Critical/Important，Minor 记录。
- [x] 提交报告，停在阶段三验收点，不进入阶段四。

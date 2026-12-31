# API Schema 文档

**文档版本：** V1.0（已确认）
**依据：** `AGENT.md` 第九章「API 接口规范」，并补充推进开发所必需的管理接口。
**状态：** 本文件是行为契约；阶段一、阶段二已实现系统、仪表盘、设置、后台任务与资料接口，阶段三已实现 AI 配置/任务、知识点与题库/题目接口，阶段四起仍待实现；实现时 FastAPI 自动生成的 OpenAPI 必须与本文件一致，差异需在阶段报告中说明。

---

## 0. 通用约定

### 0.1 前缀与格式

- 统一前缀：`/api/v1`
- 请求体/响应体：`application/json; charset=utf-8`（上传为 `multipart/form-data`，下载为二进制流）
- 成功响应统一包装：

```json
{
  "code": 0,
  "message": "success",
  "data": {},
  "request_id": "2f9c3b9e-7f3e-4d0f-9a8c-1b2c3d4e5f60"
}
```

### 0.2 Request ID

- 每个请求生成 UUIDv4，响应头 `X-Request-ID` 与响应体 `request_id` 一致。
- 若客户端传入合法 UUID 的 `X-Request-ID`，可复用它；否则服务端生成。
- 日志必须记录 `request_id`；后台任务在 `background_task_logs` 中记录关联 `request_id`（如有）。

### 0.3 HTTP 状态码与业务错误码

| HTTP | code | 含义 |
|---|---|---|
| 200 | 0 | 成功 |
| 201 | 0 | 创建成功 |
| 202 | 0 | 已接受，后台执行（响应内含 `task_id`） |
| 400 | 40001 | 业务校验失败（参数语义无效、答案格式不对等） |
| 403 | 40301 | 来源 Origin / 网段不被允许 |
| 404 | 40401 | 资源不存在 |
| 405 | 40501 | 方法不允许 |
| 409 | 40901 | 状态冲突（重复操作、当前状态不允许、题目不足等） |
| 409 | 40903 | AI 题目未审核通过，不能用于正式题库/练习/考试 |
| 409 | 40904 | 评分已确认，不能重新判分或驳回（只能人工改分） |
| 409 | 40905 | 模型能力不满足或用途未绑定模型 |
| 409 | 40906 | 还有未提交草稿/有待处理任务，当前操作不允许 |
| 413 | 41301 | 文件或请求过大 |
| 415 | 41501 | 文件类型不支持或内容与扩展名不符 |
| 422 | 42200 | 请求结构校验失败（Pydantic 校验） |
| 429 | 42901 | 请求过于频繁 |
| 500 | 50001 | 服务端内部错误 |
| 502 | 50201 | 上游 AI 服务错误（同步测试接口） |
| 503 | 50301 | 依赖不可用（数据库不可写、Worker 未运行等） |
| 503 | 50302 | 维护中（恢复数据期间） |

错误响应示例：

```json
{
  "code": 40904,
  "message": "该评分已确认，不能重新判分；如需修改请使用人工改分",
  "data": {"grading_result_id": "...", "status": "confirmed"},
  "request_id": "..."
}
```

- 422 时 `data.errors` 给出字段级错误数组。
- 文件下载/图片流不使用 JSON 包装，使用标准 `Content-Type` / `Content-Disposition`。

### 0.4 分页

- 查询参数：`page`（默认 1，≥1）、`page_size`（默认 20，1–200）。
- 列表 `data`：

```json
{"items": [], "total": 0, "page": 1, "page_size": 20}
```

### 0.5 时间与 ID

- 请求/响应时间均为 UTC Unix 毫秒整数（如 `1767000000000`）。
- 统计端点使用 `from`/`to` 的日期字符串 `YYYY-MM-DD`（按 `stats.timezone`）。
- 所有 ID 为 UUID 字符串。

### 0.6 后台任务约定

- 耗时操作返回 `202` 与 `{task_id, status: "pending"}`，通过 `GET /tasks/{id}`、`GET /tasks/{id}/logs` 查询。
- 任务状态：`pending`（等待）/ `running`（执行中）/ `succeeded` / `partial` / `failed` / `cancelled`。
- 取消：`POST /tasks/{id}/cancel`；手动重试：`POST /tasks/{id}/retry`（新任务，保留原任务）。
- 前端轮询建议 1.5–2 秒，失败后指数放宽，最高 10 秒；任务终态停止。
- 任务失败原因写入 `error_code` / `error_message` 与日志，必须能向用户展示可理解的原因。

### 0.7 访问与安全

- 不提供账号/登录/访问密码。
- 服务默认绑定自动探测的局域网 IPv4（可由 `--host` / `AQB_HOST` 指定）；`0.0.0.0` 需显式配置。
- 客户端 IP 必须命中 `security.allowed_cidrs`，否则 403（loopback 始终允许，便于本机调试）。
- 浏览器写请求：若存在 `Origin` 头，必须同源或命中 `security.cors_origins`，否则 403；JSON 写请求要求 `Content-Type: application/json`，上传要求 multipart。
- 限流按客户端 IP（`security.rate_limit`）；超限 429。静态资源与资料页面图（`GET .../pages/{page_no}/image`）不计入 API 限流额度。
- 上传：扩展名白名单 + 魔数/解析校验；文件名不参与存储路径；路径拼接必须做解析后目录约束，防路径穿越。
- `data/database`、`data/uploads`、`data/backups`、`data/keys` 不通过静态文件服务公开，只经 API 受控读取。
- API Key 永不返回；错误信息和日志不得包含明文密钥。

### 0.8 已确认/待确认口径

本 API 文档采用以下口径（已确认）：

1. **客观题规则判分自动确认**（D-GRADE-01）：`method='rule'` 的结果创建即 `confirmed`、`final_score=raw_score`；AI 判分结果必须 `pending_confirmation` → 用户 `confirm` 或 `adjust` 后才计入正式成绩。
2. **统计中的「正确」**：客观题 `final_score >= max_score` 为正确；主观题 `final_score / max_score >= stats.subjective_correct_ratio`（默认 0.6）为正确。正确率 = 正确数 / 已确认作答题数；得分率 = 已确认得分合计 / 已确认满分合计。**二者分开展示，不混用。**
3. **统计只使用** `is_current=1 AND status='confirmed'` 的评分；待确认 AI 分数不进入任何统计字段。
4. **正式考试成绩**只有 `exam_records.status='confirmed'` 后才成立。
5. 没有账号系统，所有客户端共享同一份题库与学习数据；确认、改分、删除等管理操作按「能访问本服务的设备即可操作」处理，部署说明必须明确此风险。

---

## 1. 系统接口

### 1.1 GET /system/health

- 用途：存活与依赖检查。
- 响应 `data`：

```json
{
  "status": "ok",
  "checks": {
    "database": {"ok": true},
    "worker": {"ok": true, "last_heartbeat_at": 1767000000000, "running_tasks": 0},
    "ocr": {"ok": true, "engine": "tesseract", "version": "5.x", "languages": ["chi_sim", "eng"]},
    "storage": {"uploads_writable": true, "backups_writable": true},
    "migrations": {"current": "initial_schema", "head": "initial_schema"}
  }
}
```

- 数据库不可用时 HTTP 503 / code 50301；其他子项失败时 `status="degraded"`、HTTP 200。OCR 不可用属于降级而非服务故障。

### 1.2 GET /system/info

- 响应 `data`：`app_version`、`python_version`、`platform`、`data_dir`（脱敏后的绝对或规范路径）、`database_path`（脱敏）、`lan_addresses`、`port`、`allowed_cidrs`、`upload_limits`、`allowed_extensions`、`ocr`（可用性与语言）、`ai`（服务商数量、已绑定用途）、`worker`（运行状态）、`stats_timezone`、`theme_default`。
- 不返回任何密钥、环境变量全集或堆栈。

### 1.3 GET /dashboard

- 响应 `data`：

```json
{
  "counts": {
    "banks": 3,
    "questions_approved": 420,
    "questions_pending_review": 18,
    "documents": 12,
    "documents_parsing": 1,
    "documents_failed": 0,
    "wrong_active": 25,
    "due_reviews": 8,
    "pending_confirmations": 4,
    "background_pending": 2,
    "background_failed_24h": 1
  },
  "recent_sessions": [
    {"id": "...", "session_type": "practice", "title": "...", "status": "finished", "started_at": 1767000000000, "answer_count": 20, "confirmed_count": 18}
  ],
  "recent_tasks": [
    {"id": "...", "task_type": "document_parse", "status": "running", "progress": 40, "created_at": 1767000000000}
  ]
}
```

- 所有计数必须来自真实数据；`pending_confirmations` 只是运营计数，不参与统计成绩。

### 1.4 GET /settings

- 响应 `data`：

```json
{
  "items": [
    {"key": "security.upload_max_file_mb", "value": 100, "category": "security", "description": "...", "updated_at": 1767000000000}
  ]
}
```

- 不返回任何密钥；`ai.purpose_bindings` 只含模型 ID。

### 1.5 PUT /settings

- 请求体：

```json
{"settings": {"security.upload_max_file_mb": 50, "review.include_exams": false}}
```

- 仅允许白名单 key；类型与范围校验失败 422；未知 key 422。返回更新后的 `GET /settings` 结构。
- 修改 `security.*` 立即生效（限流/网段/上传限制缓存刷新）；`stats.timezone` 修改后统计缓存需重建，由服务自动触发或返回提示。

### 1.6 通用后台任务接口（新增）

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/tasks` | 过滤：`status`、`task_type`、`related_entity_type`、`related_entity_id`、`from`、`to`；分页 |
| GET | `/tasks/{id}` | 任务详情：task 字段 + `ai_task_id`（若有） |
| GET | `/tasks/{id}/logs` | 日志列表 `{items:[{level,message,created_at,details_json}]}` |
| POST | `/tasks/{id}/cancel` | `pending` 直接取消；`running` 置取消标志（协作取消） |
| POST | `/tasks/{id}/retry` | 仅 `failed`/`cancelled`；202，新建任务并返回 `{task_id, retry_of_task_id}` |
| GET | `/tasks/{id}/download` | 仅导出类任务提供结果文件；二进制流；未完成/无文件 404 |

---

## 2. AI 管理接口

### 2.1 服务商

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/ai/providers` | 列表，密钥脱敏；过滤 `enabled` |
| POST | `/ai/providers` | 创建，201 |
| PUT | `/ai/providers/{id}` | 修改；`api_key` 缺省=不变，空串=清除 |
| DELETE | `/ai/providers/{id}` | 软删除；若仍有模型被用途绑定，409 除非 `?force=true`（同时解除绑定并软删模型） |

- 请求/响应字段：`id`、`name`、`base_url`、`api_key_hint`、`has_api_key`、`timeout_seconds`、`max_retries`、`custom_headers`、`enabled`、`last_test_at`、`last_test_status`、`last_test_message`、`created_at`、`updated_at`。
- 创建/修改请求：`{name, base_url, api_key?, timeout_seconds?, max_retries?, custom_headers?, enabled?}`。
- `base_url` 必须为 http/https 绝对地址；`api_key` 只加密保存，明文仅在本请求内存中出现。响应绝不返回 `api_key_ciphertext`。

### 2.2 模型

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/ai/models` | 过滤 `provider_id`、`enabled`；返回能力与 `capabilities_source` |
| POST | `/ai/models` | 创建，201 |
| PUT | `/ai/models/{id}` | 修改；可手动写入能力声明（`capabilities` 对象，`source` 置 `manual`） |
| DELETE | `/ai/models/{id}` | 软删除；被绑定时 409 除非 `?force=true` |

- 字段：`id`、`provider_id`、`model_name`、`display_name`、`context_window`、`max_output_tokens`、`default_temperature`、`capabilities`、`enabled`、`last_probe_at`、`last_probe_status`。
- `capabilities` 结构见数据库文档 10 号表。

### 2.3 连通性与能力测试

`POST /ai/test`

请求：

```json
{
  "provider_id": "...",
  "model_id": "...",
  "checks": ["connectivity", "structured_output", "vision"]
}
```

- `checks` 默认 `["connectivity"]`；`structured_output`/`vision` 需要 `model_id`。
- 响应（同步，HTTP 200/502）：

```json
{
  "ok": false,
  "checks": {
    "connectivity": {"ok": true, "latency_ms": 640, "error": null},
    "structured_output": {"ok": false, "supported": false, "error": "response_format 不受支持"},
    "vision": {"ok": false, "supported": null, "error": "无法判定（网络超时）"}
  },
  "capabilities_saved": true
}
```

规则：

- 视觉检测使用服务端生成的测试小图（真实可识别内容），要求模型回答；模型拒绝/报不支持 → `supported=false`；网络错误/5xx/超时 → 保持 `null` 并报错，不臆断为不支持。
- 结构化输出检测尝试 JSON 约束；不支持时不会影响后续任务自动降级（提示词 + 严格解析 + 校验），但会提示用户。
- 每次实际 HTTP 调用写 `ai_usage_logs`（`connectivity_test` / `capability_probe`），并更新 `ai_models.last_probe_*`。

### 2.4 模型用途绑定（新增）

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/ai/bindings` | 返回 `{bindings: {purpose: model_id|null}}` 与用途枚举/模型摘要 |
| PUT | `/ai/bindings` | 请求 `{bindings: {purpose: model_id|null}}`；校验模型存在且启用；更新 `app_settings.ai.purpose_bindings` |

用途枚举：`document_analysis`、`knowledge_extraction`、`question_generation`、`text_grading`、`image_recognition`、`image_grading`。

### 2.5 AI 任务与用量

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/ai/tasks` | 过滤 `task_type`、`status`、`document_id`、`related_entity_type`、`related_entity_id`、`from`、`to`；分页 |
| GET | `/ai/tasks/{id}` | 详情（含 `background_task_id`、`params_json` 脱敏、`result_json`、`provider_name`、`model_name`） |
| GET | `/ai/tasks/{id}/logs` | 分页日志 |
| GET | `/ai/usage` | 过滤 `provider_id`、`model_id`、`request_type`、`status`、`from`、`to`；分页；`data.summary` 含请求数、成功/失败、token 汇总、平均耗时 |

### 2.6 知识点提取（新增）

`POST /ai/knowledge-extraction`

```json
{
  "document_id": "...",
  "bank_id": "...",
  "model_id": null,
  "instructions": "重点提取定义与公式",
  "page_from": 1,
  "page_to": 20
}
```

- 202：`{task_id, ai_task_id}`。
- 资源：文档已解析（至少有一页成功）否则 409；bank 必须存在；未绑定 `knowledge_extraction` 用途且未传 `model_id` 时 409（40905）。
- 结果：创建/更新知识点（`origin='ai'`，带来源资料与页码）；任务日志记录每个知识点。重复名称在同一父节点下不重复创建（服务端合并到已有点，记录到日志）。

### 2.7 AI 题目生成

`POST /ai/generation`

```json
{
  "bank_id": "...",
  "document_id": "...",
  "knowledge_point_ids": [],
  "category_id": null,
  "count": 10,
  "question_types": ["single_choice", "multiple_choice", "true_false", "short_answer"],
  "difficulty": "medium",
  "model_id": null,
  "instructions": "侧重概念理解",
  "auto_extract_knowledge": true
}
```

- 202：`{generation_id, task_id}`，`generation_id` 即 `ai_tasks.id`。
- 校验：`count` 1–50；`bank_id` 必须存在；`document_id` 与 `knowledge_point_ids` 至少一个；`question_types` 为合法题型；`category_id` 属于该题库。若传 `document_id` 且给了 `knowledge_point_ids`，以知识点为主。
- 流程：后台任务读取资料/知识点 → 调模型 → 校验 → 写入 `questions`（`review_status='pending_review'`、`ai_generated=1`、`created_via='ai'`、`ai_task_id`、来源快照、初始版本）→ 任务终态。生成结果不直接进入题库。
- 生成数量不足时任务 `partial`，不伪造缺少数量的题目。
- 阶段三实现补充：`auto_extract_knowledge=true` 且未传知识点时，生成任务会先用同一模型、同一任务做一次最佳努力的知识点提取；提取成功后以提取/合并后的知识点为来源重点，提取失败则回退资料正文。来源超过 `ai.chunk_max_chars` 时只使用可见范围并记录 `truncated_source`。非法题型、重复题干、越界来源页码、越界知识点、无效选项/答案在写入前跳过并记录 skipped 原因。

`POST /documents/{id}/generate`：同上，`document_id` 由路径固定；返回同上。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/ai/generation` | 生成任务列表（等价于 `/ai/tasks?task_type=question_generation`），分页 |
| GET | `/ai/generation/{id}` | 状态、进度、参数、计数（生成/校验通过/待审/已通过/已驳回） |
| GET | `/ai/generation/{id}/results` | 生成结果题目列表（含完整预览、校验警告）；过滤 `review_status`、分页 |
| POST | `/ai/generation/{id}/confirm` | `{question_ids?: [...], confirm_all?: true}`；逐题校验并置 `review_status='approved'`；非法/缺字段的题不通过，在响应中列出原因 |
| POST | `/ai/generation/{id}/reject` | `{question_ids?: [...], reject_all?: true, reason: "..."}`；置 `rejected` 并写 `rejected_reason` |

- confirm 响应：`{approved: 8, skipped: [{question_id, reason}]}`。
- 未审核题目永远不进入练习/考试/统计；`GET /questions` 默认只返回 `approved`。

---

## 3. 资料接口

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/documents` | 过滤 `status`、`bank_id`、`q`（标题/文件名）、`from`、`to`；分页 |
| POST | `/documents` | 上传单个文件（multipart：`file`，可选 `title`、`bank_id`、`auto_parse=false`）；201 |
| GET | `/documents/{id}` | 详情：状态、页数、OCR 页数、最近任务、解析错误 |
| DELETE | `/documents/{id}` | 软删除；进行中的解析任务取消；返回 `{deleted: true}` |
| POST | `/documents/{id}/parse` | 触发解析/重试；202 |
| POST | `/documents/{id}/ocr` | 对指定页重新 OCR；202（新增） |
| GET | `/documents/{id}/pages` | 分页返回页面内容 ``{items:[{page_no,status,extraction_method,content_text,char_count,ocr_confidence,image_url,updated_at}]}`` |
| GET | `/documents/{id}/pages/{page_no}` | 单页详情（同上，含完整文本） |
| GET | `/documents/{id}/pages/{page_no}/image` | 页面渲染图（二进制）；无图 404 |
| POST | `/documents/{id}/generate` | 生成题目（见 2.7） |

`POST /documents/{id}/parse` 请求：

```json
{"force": false, "force_ocr": false, "pages": [1, 2, 3], "ocr_languages": "chi_sim+eng"}
```

- 202：`{task_id}`。`auto_parse=true` 上传时自动入队。
- 文档已有进行中的解析/OCR 任务且 `force=false` → 409；`force=true` 会取消旧任务后入队。损坏/加密/超大在任务日志与 `documents.status='failed'` 中给出明确原因。加密 PDF 直接说明需要无密码文件（不提供解密能力）。
- 解析规则：PDF 优先提取文本层，文本层为空/极少（阈值可配）才 OCR；扫描页渲染为页面图并 OCR；支持部分页失败（`partially_parsed`）；每页状态持久化，不因单页失败丢失整篇任务状态。DOCX 按分页符切逻辑页（无分页符为 1 页），PPTX 幻灯片、XLSX 工作表、图片各为一页。
- OCR 默认使用 `tesserocr` wheel 内置的 Tesseract 库和 `docfgp-languages` 的 `chi_sim`/`eng` 数据；也可通过 `ocr.tesseract_cmd`/`AQB_TESSERACT_CMD` 指向外部 Tesseract CLI。引擎或语言包缺失时 `/system/health` 报 OCR 不可用，OCR 任务明确失败并提示安装与语言包，不使用假数据。
- 解析/OCR 约束：PDF 页数上限 2000；单页渲染超过 40MP 或边长超过 16000 像素时该页明确失败；单次 OCR 在独立子进程中执行并受 120 秒超时约束；单个解析/OCR 任务最长 30 分钟。超时与超限均返回明确错误，不写入虚假文本。
- 重新 OCR 失败时保留该页已有内容、提取方式和状态，只在任务日志/结果中记录失败页；只有成功的 OCR 才更新页面。全部选中页失败时任务失败，资料状态按现有页面内容重新计算。

`POST /documents/{id}/ocr` 请求：

```json
{"pages": [1, 2], "ocr_languages": "chi_sim+eng"}
```

- 202：`{task_id}`；未传 `pages` 时对已有页面图全部重新 OCR。没有可 OCR 的页面图片、或已有进行中的任务 → 409。

---

## 4. 题库接口

### 4.1 题库与分类（扩展管理接口）

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/banks` | 列表；过滤 `status` |
| POST | `/banks` | `{name, description?, sort_order?}`；201 |
| PUT | `/banks/{id}` | 改名/描述/排序/状态 |
| DELETE | `/banks/{id}` | 软删除；仍有题目/分类时 409（先归档或迁移） |
| GET | `/categories` | 过滤 `bank_id`、`parent_id`；扁平列表（前端组树） |
| POST | `/categories` | `{bank_id, parent_id?, name, description?, sort_order?}`；201 |
| PUT | `/categories/{id}` | 改名、移动父节点（环检测）、排序 |
| DELETE | `/categories/{id}` | 有子分类或题目时 409；否则软删除 |
| GET | `/knowledge-points` | 过滤 `bank_id`、`document_id`、`parent_id`、`status`、`q`；分页；可带 `with_counts=true` 返回 `question_count` |
| POST | `/knowledge-points` | `{bank_id, parent_id?, name, description?, sort_order?}`；201 |
| PUT | `/knowledge-points/{id}` | 编辑、移动（环检测） |
| DELETE | `/knowledge-points/{id}` | 有关联题目或子节点时 409；否则软删除/归档 |
| POST | `/knowledge-points/{id}/merge` | `{target_id, note?}`；合并并迁移题目关联与子节点 |

### 4.2 题目

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/questions` | 列表/搜索/筛选（见下） |
| POST | `/questions` | 手工创建；201；`review_status='approved'` |
| GET | `/questions/{id}` | 详情（含任意审核状态与已归档题目；归档后仍可打开并恢复） |
| PUT | `/questions/{id}` | 编辑；生成新版本；不改变审核状态（审核只走生成接口） |
| DELETE | `/questions/{id}` | 软删除/归档；历史答题保留 |
| POST | `/questions/{id}/restore` | 恢复软删除（新增） |
| GET | `/questions/{id}/versions` | 版本列表（元数据分页；已归档题目也可查看） |
| GET | `/questions/{id}/versions/{version_no}` | 某一版本快照 |
| POST | `/questions/{id}/versions/{version_no}/restore` | 以历史版本内容生成新版本（新增） |
| POST | `/questions/import` | multipart 导入，返回 202 任务 |
| GET | `/questions/export` | 同步导出文件（xlsx/json） |
| POST | `/questions/export` | 异步导出任务（新增，适合大批量） |

`GET /questions` 查询参数：

- `bank_id`、`category_id`、`include_subcategories`（默认 true）、`knowledge_point_id`、`tag_id`、`type`、`difficulty`、`review_status`（默认 `approved`；可传 `pending_review`/`rejected`；阶段三支持 `all` 表示不过滤）、`status`（默认 `active`；阶段三支持 `all`/`archived`）、`include_archived`（默认 false；为 true 时列表不排除已归档题目，题库页的“已归档”筛选使用 `status=archived&include_archived=true`）、`created_via`、`ai_generated`、`source_document_id`、`q`（题干/解析/参考答案/来源摘录的 LIKE，转义 `%_`）、`from`、`to`（created_at 范围）、`sort`（`created_at` 默认 / `updated_at` / `difficulty` / `default_score`）、`order`（`desc` 默认 / `asc`）、分页。
- 列表项（摘要）：`id、bank_id、category_id、type、stem、difficulty、default_score、review_status、status、created_via、ai_generated、knowledge_point_ids、tag_ids、source_document_id、source_page_numbers、created_at、updated_at`。

`POST /questions` 请求：

```json
{
  "bank_id": "...",
  "category_id": null,
  "type": "single_choice",
  "stem": "题干文本，可含 $x^2$",
  "options": [{"key": "A", "text": "选项"}],
  "answer_json": "A",
  "reference_answer": null,
  "explanation": "解析",
  "difficulty": "medium",
  "default_score": 1.0,
  "scoring_rubric": [{"point": "步骤一", "score": 2, "description": "..."}],
  "knowledge_point_ids": ["..."],
  "primary_knowledge_point_id": "...",
  "tag_ids": ["..."],
  "source_document_id": null,
  "source_page_numbers": [1, 2],
  "source_excerpt": "..."
}
```

- 题型校验：选择题必须有选项与答案；判断题答案为布尔；填空题答案为可接受答案数组或参考答案；主观题必须有参考答案；`primary_knowledge_point_id` 必须属于 `knowledge_point_ids`（若是则标记）。
- 创建时写 `question_versions` v1（`change_type='create'`）。
- `PUT` 接受相同字段的任意子集；若改变内容字段，写入新版本（`change_type='edit'`，`current_version_no+1`）；数组字段（知识点/标签）全量替换。不改变 `review_status`、`ai_task_id`、`source_*`（来源只能由服务/导入设置）。
- 删除：写 `deleted_at` 并将 `status='archived'`；不物理删除；已有答题历史不受影响。

### 4.3 标签（新增）

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/tags` | 列表（含使用计数可选） |
| POST | `/tags` | `{name}`；重名 409；201 |
| PUT | `/tags/{id}` | 改名 |
| DELETE | `/tags/{id}` | 删除标签及关联（不删除题目） |

### 4.4 导入导出格式

**XLSX 导入列（首行表头）：**

| 列 | 必填 | 说明 |
|---|---|---|
| 题型 | 是 | `single_choice` / `multiple_choice` / `true_false` / `fill_blank` / `short_answer` / `calculation` / `comprehensive` 或对应中文名 |
| 题干 | 是 | Markdown + LaTeX |
| 选项A/B/C/D/E/F | 根据题型 | 选择题必填对应项 |
| 正确答案 | 是 | 单选 `A`；多选 `A;B`；判断 `对/错` 或 `true/false`；填空 `答案1;答案2`；主观题为参考答案 |
| 解析 | 否 | |
| 难度 | 否 | `easy/medium/hard`，默认 medium |
| 分值 | 否 | 正数，默认 1 |
| 分类 | 否 | 分类名路径（`/` 分隔），不存在则报错该行 |
| 知识点 | 否 | 名称或路径，`;` 分隔；不存在则报错该行 |
| 标签 | 否 | `;` 分隔；不存在则创建 |
| 评分标准 | 否 | JSON 字符串数组 |
| 来源页码 | 否 | 逗号分隔整数 |

- JSON 导入为对象数组，字段与 `POST /questions` 相同（`bank_id` 由请求指定）；阶段三也接受顶层 `{questions: [...]}` 或 `{items: [...]}` 包装。XLSX 使用文档规定的列头；缺失分类/知识点是行错误，缺失标签自动创建。
- 导入任务：逐行校验，错误行不阻断其他行；任务结果/报告中包含 `imported`、`failed`、`errors:[{row, field, message}]`；默认全部导入题目为 `approved`（人工导入），`created_via='import'`。若导入含 AI 来源字段也不改变审核门禁。
- 导出列包含题目 ID、题库、分类、题型、题干、选项、答案、解析、难度、分值、评分标准、知识点（名称与 ID）、标签、来源资料标题/页码、审核状态、创建时间、版本号；JSON 导出结构类似并含完整字段。文件通过 API 受控下载。
- 同步/异步导出的筛选语义与 `GET /questions` 一致，并支持 `include_archived` 与 `status=archived`，用于导出已归档题目。

---

## 5. 练习接口

### 5.1 POST /practice/start

```json
{
  "mode": "random",
  "bank_id": null,
  "category_ids": [],
  "knowledge_point_ids": [],
  "types": [],
  "difficulties": [],
  "count": 20,
  "question_ids": [],
  "random_seed": null,
  "title": null
}
```

- `mode`：`sequential`/`random`/`knowledge`/`difficulty`/`type`/`wrong`/`favorite`/`custom`。
- `custom` 必须给 `question_ids`（去重、校验可用）；`knowledge` 必须给知识点；`difficulty`/`type` 需对应过滤；`wrong` 取未掌握错题；`favorite` 取收藏；其余至少可基于全库。
- 候选严格过滤：`review_status='approved' AND status='active' AND deleted_at IS NULL`；`count` 默认 20，范围 1–500；不足时 409（40901）并返回可用数量。
- 顺序：`sequential` 按题库、分类排序、创建时间、ID 稳定排序；`random` 服务端洗牌并把顺序存入会话。会话记录 `question_refs_json`（固定版本与分值）。
- 201：会话详情（见 5.3），题目不包含答案与解析。

### 5.2 会话操作

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/practice/sessions` | 过滤 `session_type`、`status`、`from`、`to`；分页 |
| GET | `/practice/sessions/{id}` | 会话详情/恢复查看（只读） |
| POST | `/practice/sessions/{id}/answer` | 保存草稿（自动保存进度） |
| POST | `/practice/sessions/{id}/submit` | 提交一题或全部草稿并触发判分 |
| POST | `/practice/sessions/{id}/pause` | 暂停（仅 practice/review）；累计活动时长 |
| POST | `/practice/sessions/{id}/resume` | 恢复；返回会话详情 |
| POST | `/practice/sessions/{id}/finish` | 结束会话（practice/review）；考试由考试接口结束 |

`POST /practice/sessions/{id}/answer`：

```json
{
  "question_id": "...",
  "answer_mode": "text",
  "answer_text": "答案文本",
  "answer_json": "A",
  "time_spent_ms": 12000
}
```

- 返回 `{answer_record_id, attempt_no, status: "draft"}`。
- 只允许可编辑草稿；若该题已有已提交尝试，practice/review 会创建新尝试（旧历史保留）；exam 已提交后 409。考试进行中可保存草稿。
- 答案格式按题型校验；`answer_mode='image'` 时文本/结构化答案可以为空，附件另行上传。

`POST /submit`：

```json
{"question_ids": ["..."]}
```

- 省略 `question_ids` 表示提交该会话所有草稿。
- 逐题：`draft → submitted`；规则可判的客观题立即产生 `confirmed` 评分；主观题/图片题按规则创建 AI 任务（异步）；无答案的题不出现在提交列表。
- 返回（200 或 202，含异步任务时 202）：

```json
{
  "results": [
    {"question_id": "...", "answer_record_id": "...", "status": "graded", "grading_status": "confirmed", "score": 5, "max_score": 5},
    {"question_id": "...", "answer_record_id": "...", "status": "submitted", "grading_status": "pending", "task_id": "..."}
  ]
}
```

- 考试会话调用 `/submit` 或 `/finish` 返回 409（必须走考试提交）。
- `finish`：请求 `{auto_submit?: false}`；存在未提交草稿且 `auto_submit=false` → 409；`auto_submit=true` 先走提交再结束。结束允许仍有待确认 AI 成绩；`summary` 分别记录已确认与待确认数量，不把待确认算入正确率。
- 会话详情中的题目项目：题干、选项、用户答案/草稿、提交状态、识别状态；**仅对已提交的 practice/review 题**附带解析、参考答案与当前评分；exam 在提交前绝不返回答案与解析。

### 5.3 会话详情结构（摘要）

```json
{
  "id": "...",
  "session_type": "practice",
  "mode": "random",
  "status": "in_progress",
  "title": "...",
  "bank_id": null,
  "exam_paper_id": null,
  "question_count": 20,
  "current_index": 0,
  "started_at": 1767000000000,
  "last_activity_at": 1767000000000,
  "paused_at": null,
  "finished_at": null,
  "active_duration_ms": 0,
  "summary": null,
  "questions": [
    {
      "index": 0,
      "question_id": "...",
      "question_version_id": "...",
      "score": 1.0,
      "type": "single_choice",
      "stem": "...",
      "options": [{"key": "A", "text": "..."}],
      "user": {"answer_record_id": null, "status": null, "answer_mode": "text", "answer_text": null, "answer_json": null, "recognition_status": "none", "attachments": []},
      "reveal": null
    }
  ]
}
```

- `reveal` 仅在 practice/review 已提交后出现：`{explanation, reference_answer, answer_json, grading: {id, status, raw_score, final_score, max_score, method, ...}}`；考试提交后由结果接口返回。

---

## 6. 作答、图片与阅卷接口

### 6.1 答案记录与图片

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/answers/{id}` | 答案记录详情：题目、答案、附件、识别、当前评分、调整历史 |
| POST | `/answers/{id}/attachments` | 上传图片（multipart `files` 多个，追加）；201 |
| PUT | `/answers/{id}/attachments/{attachment_id}` | 旋转/裁剪/压缩（原图保留） |
| DELETE | `/answers/{id}/attachments/{attachment_id}` | 逻辑删除图片（草稿才允许） |
| PUT | `/answers/{id}/attachments/reorder` | `{attachment_ids: [...]}` 排序 |
| GET | `/answers/{id}/attachments/{attachment_id}/file` | `?variant=original|processed`；二进制流 |
| POST | `/answers/{id}/recognize` | OCR/视觉识别；202 |
| POST | `/answers/{id}/recognition/confirm` | 保存/确认可编辑的识别文本 |
| POST | `/answers/{id}/grade` | 触发/重新判分；202/200 |

上传限制：仅图片类型（jpg/jpeg/png/webp/bmp/tiff）；大小 `security.image_max_file_mb`；文件魔数与扩展名一致；每题多张，按 `sort_order` 排序；原图保存永不覆盖。上传、改图、删除只允许在答案 `draft` 状态（考试提交后不可改）；已提交的答案不可再改，如需修改请重新作答（practice/review 创建新尝试；exam 不支持）。

旋转/裁剪/压缩请求：

```json
{"rotation_degrees": 90, "crop": {"x": 10, "y": 20, "w": 600, "h": 800}, "compress": {"max_side": 2048, "quality": 80}}
```

- 服务端用 Pillow 生成 `processed` 文件；`original` 始终保留；返回新尺寸与路径元数据。

识别请求：

```json
{"attachment_ids": ["..."], "method": "auto"}
```

- `method`：`auto`（本地 OCR 优先；OCR 不可用时若已绑定视觉模型则用视觉 AI，并记录实际方式）、`ocr`、`vision`。`vision` 要求 `image_recognition` 用途模型 `vision.supported=true`，否则 409（40905）并明确提示。
- 202：`{task_id}`；识别结果写入 `answer_records.recognized_text`（不直接覆盖用户确认的 `answer_text`）与各附件 `ocr_text`。任务失败保留旧文本并给出原因（OCR 识别错误可人工更正）。
- 确认：`POST /recognition/confirm` 请求：

```json
{"text": "用户编辑后的最终文本"}
```

- 设置 `answer_text`（图片答案的最终文本）与 `recognition_status='confirmed'`；识别文本只有在确认后才进入评分提示词/规则（未确认时 `answer_text` 由用户手填才算）。
- 识别与确认只在答案草稿阶段允许（提交后如需修改须重新作答）；识别可在草稿阶段重复执行；重新识别不会自动覆盖已确认文本，需用户再次确认。
- 客观题图片作答：`answer_json` 仍需用户确认/填写（可由前端根据识别文本预解析，失败则由用户选择）。主观题图片作答：评分可使用已确认文本与图片；若未识别也可直接走视觉判分。

`POST /answers/{id}/grade`：请求 `{force?: false}`。仅作答题已提交时允许；规则题立即判分；AI 题创建 `ai_task` + 后台任务；`force=true` 且当前结果 `pending_confirmation`/`rejected` 时重新判分（旧结果 `superseded`）；已 `confirmed` 返回 409（40904），只能人工改分。

### 6.2 阅卷接口

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/grades` | 过滤 `session_id`、`question_id`、`answer_record_id`、`status`、`method`、`from`、`to`；分页 |
| GET | `/grading/{id}` | 评分详情：原始分、满分、评分点、得分理由、失分原因、参考答案、改进建议、置信度、模型信息、调整历史、题目与作答 |
| POST | `/grading/{id}/confirm` | 确认评分；仅 `pending_confirmation` |
| POST | `/grading/{id}/adjust` | 人工改分：`{score, reason}` |
| POST | `/grading/{id}/reject` | 驳回：`{reason}`；仅 `pending_confirmation` |
| POST | `/grading/{id}/regrade` | 重新判分；仅 `pending_confirmation`/`rejected`；202 |
| POST | `/grading/batch-confirm` | `{ids: [...]}`；逐项确认，返回成功/失败列表（每项独立事务语义，失败项不影响成功项，响应明确列出） |

- `confirm`：`final_score=raw_score`、`status='confirmed'`、`confirmed_at`；校验 `raw_score <= max_score`。响应返回评分详情与联动结果摘要（错题、复习、会话/考试分数是否更新）。
- `adjust`：

```json
{"score": 4.5, "reason": "第三步方法正确但缺少单位"}
```

- 允许 `pending_confirmation`、`confirmed` 或 `rejected`；分数范围 `[0, max_score]`；`reason` 非空（否则 400）。`before_score` 取当前 `final_score`（已确认）或 `raw_score`（待确认/已驳回）。写入 `grading_adjustments`（前后分数 + 原因），更新 `final_score`，状态转为/保持 `confirmed`；首次成为确认时补写 `confirmed_at`。
- `reject`：仅 `pending_confirmation`；`status='rejected'`、`final_score=NULL`；不影响正式成绩；之后可 `regrade` 或直接 `adjust`。
- `regrade`：创建新的 `grading_results`（`attempt_no+1`），旧行 `is_current=0`，旧状态为 `pending_confirmation` 时置 `superseded`（`rejected` 保留原状态但非当前），返回 202 `{grading_result_id, task_id}`。规则题重新判分同步完成。
- 正式成绩/统计/错题/复习只在评分成为 `confirmed` 时更新；待确认评分不进入这些汇总。考试或会话分数由服务从当前已确认结果实时汇总/缓存更新。
- `GET /grades` 默认包含所有状态；默认按创建时间倒序；列表项含题目摘要与评分摘要。

---

## 7. 错题、复习与收藏接口

### 7.1 错题

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/wrong-questions` | 过滤 `knowledge_point_id`、`type`、`mastered`（默认 false）、排序 `sort`：`last_wrong_at`（默认）/`wrong_count`/`first_wrong_at`；分页 |
| PATCH | `/wrong-questions/{id}` | `{mastered?, user_note?}`（新增） |
| GET | `/wrong-questions/{id}/history` | 该题历史作答（含各次评分状态；新增） |

- 列表项：`id`、`question_id`、题目摘要、`wrong_count`、`first_wrong_at`、`last_wrong_at`、`wrong_reason`、`user_note`、`mastered`、`mastered_at`、知识点。
- 错题只在 `confirmed` 评分产生时写入/更新；测试或待确认分数不写入。多次错误累计次数；答对不自动移除；标记已掌握后默认从待练习列表中隐藏，再次答错会重新激活。

### 7.2 间隔复习

| 方法 | 路径 | 说明 |
|---|---|---|
| POST | `/review/start` | 创建复习会话（`practice_sessions.session_type='review'`） |
| GET | `/review/records` | 调度记录；过滤 `due_before`、`due_after`、`status`、`mastery_level`、`knowledge_point_id`、`question_id`、`due_only`；分页 |
| GET | `/review/summary` | 阶段五新增：今日待复习、已逾期、已暂停、已掌握真实计数、下一次到期时间与当前策略摘要 |
| PATCH | `/review/records/{id}` | 阶段五新增：`{status: "active"|"paused"|"mastered"}`；暂停/恢复调度或标记掌握 |
| GET | `/review/history` | 复习会话历史（含结果摘要）；过滤 `from`、`to`；分页 |

`POST /review/start`：

```json
{"mode": "due", "question_ids": [], "knowledge_point_ids": [], "limit": 20, "include_overdue": true}
```

- `mode='due'`：取 `status='active' AND due_at <= now`；`include_overdue=false` 时只取 `stats.timezone` 当日到期的记录；`mode='manual'` 需 `question_ids` 或 `knowledge_point_ids`。
- 不足数量时按实际可用的复习题创建；0 题返回 409（40901）并说明「当前没有到期题目」。返回会话详情（同练习会话），答题复用 `/practice/sessions/{id}/*`。
- 调度：每次 `confirmed` 评分按 `review.strategy` 质量分更新 `review_records`（练习/复习；考试由 `review.include_exams` 决定）；策略名称写入 `strategy`。`mastery_level`、`due_at` 由策略返回。
- 待复习定义为 `status='active' AND due_at <= now`；`paused` 与 `mastered` 不进入。提醒状态由 `status` + `due_at` 表达，页面显示待复习/已暂停/已掌握；全局提醒开关由设置控制（如有）不影响调度。
- 阶段五的 `review.include_exams` 是是否把考试评分纳入复习的唯一开关；`review.strategy.include_exams` 仅为兼容旧配置保留并被忽略。阶段五只注册 `sm2` 策略，`review.strategy.name` 为其他值会在设置校验时被拒绝。

### 7.3 收藏

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/favorites` | 列表（过滤 `tag_id`、`question_id` 可选）、题目摘要；分页 |
| POST | `/favorites` | `{question_id, note?}`；已收藏 409；201 |
| PATCH | `/favorites/{id}` | `{note?}`（新增） |
| DELETE | `/favorites/{id}` | 取消收藏 |

---

## 8. 考试接口

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/exams` | 试卷列表；过滤 `status`；分页 |
| POST | `/exams` | 创建试卷；201 |
| GET | `/exams/{id}` | 试卷详情（管理/编辑，含题目、答案与版本） |
| PUT | `/exams/{id}` | 修改；仅在没有考试记录时允许 |
| DELETE | `/exams/{id}` | 归档/软删除；已有记录保留 |
| POST | `/exams/{id}/start` | 开始一次考试；创建会话与记录 |
| POST | `/exams/{id}/submit` | 提交考试；触发判分 |
| GET | `/exams/{id}/result` | 查看最近或指定记录的结果 |
| GET | `/exams/{id}/records` | 考试记录列表（多次尝试）（新增） |

`POST /exams` 请求（二选一）：

```json
{
  "title": "期中模拟",
  "description": "",
  "bank_ids": ["..."],
  "publish": true,
  "duration_minutes": 60,
  "total_score": 100,
  "questions": [{"question_id": "...", "score": 5}]
}
```

或

```json
{
  "title": "随机组卷",
  "publish": true,
  "duration_minutes": 60,
  "total_score": 100,
  "groups": [
    {"count": 10, "score_each": 5, "types": ["single_choice"], "knowledge_point_ids": []},
    {"count": 5, "score_each": 10, "types": ["short_answer"]}
  ]
}
```

- 校验：`questions` 与 `groups` 只能给一个；`total_score` 必须等于各组 `count*score_each` 之和或题目分值之和；`question_count` 由服务计算；`duration_minutes` 1–1440；题目必须是 approved/active/未删除；随机选卷去重、不足时 409（40901）并报告各类可用数量；`groups` 中 `bank_ids`/`category_ids`/`knowledge_point_ids`/`types`/`difficulties` 可限定范围。
- 试卷题目固定 `question_version_id`；有 `exam_records` 后不允许 `PUT` 修改题目与分值。
- `POST /exams/{id}/start`：请求 `{shuffle_questions?: false}`；若试卷未发布或已归档 409；创建 `exam_record`（`in_progress`）与 `practice_session`（`session_type='exam'`、`mode='paper'`、`question_refs_json` 来自试卷）；返回：

```json
{
  "exam_record_id": "...",
  "session_id": "...",
  "started_at": 1767000000000,
  "deadline_at": 1767003600000,
  "duration_minutes": 60,
  "total_score": 100,
  "questions": [
    {"index": 0, "question_id": "...", "question_version_id": "...", "order_no": 1, "score": 5, "type": "single_choice", "stem": "...", "options": [{"key": "A", "text": "..."}]}
  ]
}
```

- 考试期间只允许保存草稿（`/practice/sessions/{id}/answer`）与上传图片/识别；不返回答案、解析与评分；提交前不可调用练习 `/submit`。
- `POST /exams/{id}/submit` 请求 `{exam_record_id?, reason?: "manual"}`：必须处于 `in_progress`；若未传 `exam_record_id` 且该卷只有一条进行中记录则使用之，否则 409 要求指定。到达或超过 `deadline_at` 的提交记为 `timeout`，服务端忽略迟到的答案变更，按已保存草稿交卷。提交后：会话 `finished`；未作答的题按空答案生成 0 分规则评分（不调用 AI）；已作答客观题规则判分；主观题/图片题入队 AI 判分；考试记录 `submitted`。返回含每题评分状态的摘要；有异步任务时 202。
- `GET /exams/{id}/result?exam_record_id=...`：若进行中 409；返回题目、用户答案、当前评分状态（待确认/已确认/已驳回）、`confirmed_score`、`raw_score`、`max_score`、`formal: true|false`（只有全部确认才 true）；不隐藏答案（考试已结束）。
- 当所有当前评分均 `confirmed` 时，`exam_records.status='confirmed'`、`confirmed_score` 确定、`confirmed_at` 写入；统计只取 `status='confirmed'` 的记录。
- 超时自动提交由服务端定时检查执行；`exam.auto_submit_on_timeout=false` 时超时后拒绝新答案，但可由用户手动提交（记录 timeout/manual 按服务端策略）。
- 无账号系统，允许同一试卷多次尝试（每次一条记录）；不阻止多设备同时开始同一试卷。

---

## 9. 统计接口

所有统计接口只使用 `is_current=1 AND status='confirmed'` 的评分结果；`pending_confirmation` 结果不得出现于任何统计字段。

### 9.1 GET /statistics/overview

- 查询：`from`、`to`（`YYYY-MM-DD`，可选，默认全部时间）、`bank_id`（可选）。
- 响应 `data`：

```json
{
  "total_practice_sessions": 42,
  "total_confirmed_answers": 380,
  "total_correct": 301,
  "accuracy": 0.792,
  "confirmed_score_sum": 1234.5,
  "max_score_sum": 1500.0,
  "score_rate": 0.823,
  "wrong_active_count": 25,
  "mastered_count": 12,
  "confirmed_exam_count": 3,
  "exam_score_rate": 0.81,
  "due_review_count": 8,
  "by_type": [
    {"type": "single_choice", "answer_count": 200, "correct_count": 180, "accuracy": 0.9, "score_rate": 0.9}
  ]
}
```

- 定义：
  - `total_practice_sessions`：`session_type='practice'` 且 `status='finished'` 的会话数（区间内按 `started_at`）。
  - `total_confirmed_answers`：已确认评分对应的作答题数（按 `answer_records.submitted_at` 日期）。
  - `total_correct`：按「正确」口径（见 0.8）统计；`accuracy = total_correct / total_confirmed_answers`。
  - `score_rate = confirmed_score_sum / max_score_sum`。
  - `confirmed_exam_count`、`exam_score_rate`：仅 `status='confirmed'` 的考试记录。
  - 待确认数量不属于统计；如需显示，前端调用 `/grades?status=pending_confirmation` 或 `/dashboard`。

### 9.2 GET /statistics/trends

- 查询：`from`、`to`（默认最近 30 天）、`granularity=day|week`（默认 day）、`bank_id`。
- 响应 `data`：

```json
{
  "daily": [
    {"date": "2026-12-01", "practice_sessions": 2, "review_sessions": 1, "exams": 0, "answer_count": 20, "correct_count": 18, "accuracy": 0.9, "score_rate": 0.92, "study_duration_ms": 3600000}
  ],
  "exam_scores": [
    {"exam_record_id": "...", "paper_title": "...", "date": "2026-12-01", "score": 81, "max_score": 100, "score_rate": 0.81}
  ]
}
```

- 数据来自 `learning_daily_stats` 缓存（可重建）；`exam_scores` 来自已确认考试记录。缺失日期补 0。只统计已确认成绩。
- 缓存刷新：评分确认/改分/驳回、会话结束、考试确认时重建受影响日期；`stats.timezone` 变更或恢复备份后全量重建。
- 阶段五实现：`learning_daily_stats` 是全局每日缓存，未传 `bank_id` 时趋势读取缓存；传 `bank_id` 时按该题库实时聚合；`stats.timezone` 变更会入队 `stats_rebuild` 后台任务全量重建。

### 9.3 GET /statistics/knowledge-points

- 查询：`bank_id`、`from`、`to`。
- 响应 `data.items`：`{knowledge_point_id, name, parent_id, answer_count, correct_count, accuracy, score_rate, mastery_level, wrong_count, last_activity_at}`。仅已确认成绩；掌握度来自 `review_records`（0–5）；没有记录的掌握度为 0/空，不造假。

### 9.4 GET /statistics/wrong-questions

- 查询：`bank_id`、`from`、`to`。
- 响应 `data`：`{total_active, mastered_count, by_type: [{type, count}], by_knowledge_point: [{knowledge_point_id, name, count}], top_questions: [{question_id, stem, wrong_count, last_wrong_at}]}`。基于错题本（只由已确认评分写入）。

---

## 10. 备份接口

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/backups` | 备份列表；分页 |
| GET | `/backups/{id}` | 备份详情（新增） |
| POST | `/backups` | 创建备份任务：`{include_uploads?: true, note?: ""}`；202 `{task_id, backup}` |
| POST | `/backups/{id}/restore` | 同步恢复：`{confirm: true, restore_uploads?: true}`；200 |
| DELETE | `/backups/{id}` | 删除备份文件并标记记录已删除（审计保留）；进行中的任务禁止 |

- 备份内容：SQLite 在线备份文件（保持一致快照）+ `uploads/`（可选）+ `manifest.json`（应用版本、schema 版本、创建时间、文件哈希、是否含 uploads）；**不包含** `data/keys/`、日志、备份目录本身。
- 恢复流程（服务端强制）：
  1. 要求 `confirm=true`；否则 400。
  2. 进入维护模式：拒绝新的写请求与标签页操作（503/50302）、阻止 Worker 领取新任务、等待运行中任务结束（超时则要求用户取消/等待并返回 409）。
  3. 校验 zip 与 manifest（路径穿越、哈希、数据库 `PRAGMA integrity_check`、schema 版本不高于当前版本）。
  4. 生成 `pre_restore` 安全备份（含当前数据库与 uploads）。
  5. 原子替换数据库文件（先写临时文件再替换）与 uploads；必要时执行 Alembic 升级。
  6. 重连数据库、清理缓存、重建统计缓存、记录 `last_restored_at`/`restore_count`、退出维护模式。
  7. 任一步失败：恢复 pre_restore 备份并返回 500/409，明确告知当前状态。
- 恢复为同步请求，可能耗时；前端需显示进度说明并禁止重复提交。恢复后前端应重新加载。
- 备份文件中的数据库包含 API Key 密文；主密钥不在备份内。跨机器恢复需迁移密钥文件或重新录入 Key，部署说明必须写清楚。

---

## 11. 新增与基线接口差异说明

基线清单（AGENT.md 第 9 章）的接口全部保留，语义按本文件细化。新增接口均为推进流程所需，不删减基线条目：

- 通用任务：`/tasks` 系列（文档/生成/阅卷/备份等异步操作统一查询、取消、重试）。
- AI：模型 CRUD、绑定管理、知识点提取、生成列表与日志、用量聚合。
- 资料：页面详情、页面图片、重新 OCR。
- 题库：题库/分类/知识点的编辑删除、知识点合并、题目恢复与版本恢复、标签管理、异步导出、批量导入报告。
- 作答：答案详情、附件改图/删除/排序、图片文件读取。
- 阅卷：驳回、重新判分、批量确认。
- 错题：标记掌握/备注、历史作答。
- 复习：历史列表。
- 考试：试卷详情/修改/归档、记录列表。
- 备份：详情。
- 系统：`/tasks`。

---

## 12. 已确认事项

| 编号 | 事项 | 确认结果 |
|---|---|---|
| D-GRADE-01 | 客观题规则判分自动确认（仅 AI 结果需确认） | 已采用 |
| D-STAT-01 | 统计「正确」口径：客观题满分正确；主观题得分率 ≥ 0.6 正确（可调）；同时单独展示得分率 | 已采用 |
| D-API-01 | 新增的扩展接口与后台任务接口 | 已采用 |
| D-API-02 | 恢复为同步管理操作并进入维护模式（非后台任务） | 已采用 |

---

## 13. 阶段四实现差异（2026-12-31）

阶段四实现以本文件第 5、6 节为准，落地时补充了以下只读查询/展示字段；不改变既有 31 张业务表或既有接口语义：

- 新增 `POST /practice/preview`，请求与 `POST /practice/start` 相同但不创建会话；响应为 `{mode, available, requested, missing, enabled, reason}`。用于练习中心显示真实可用题数和禁用原因；缺少模式必需筛选时返回 `enabled=false` 和中文原因，不返回假题。`available` 对 `custom` 表示请求题中可用数量，`missing` 为不可用数量。
- `POST /practice/sessions/{id}/submit` 在至少创建一个 AI 判分任务时返回 202，否则返回 200；`results` 项增加 `task_id`（规则题或未绑定 AI 用途时为 `null`）。提交时 AI 用途未绑定的主观/图片答案保持 `submitted`/待确认，不拒绝整个练习提交；后续可绑定模型后通过 `POST /answers/{id}/grade` 触发。
- `POST /practice/sessions/{id}/answer` 的 `answer_mode=image|mixed` 允许暂不填写结构化答案；仍按第 6.1 节校验文本答案。草稿可暂停后继续保存；结束会话前未提交草稿由 `finish` 的 `auto_submit` 或显式提交处理。
- `GET /answers/{id}` 返回嵌套结构 `{answer, question, attachments, current_grading, adjustments}`；`question` 不包含参考答案/解析，保持提交前答案门禁。`POST /recognition/confirm` 返回同一嵌套结构。
- `GET /grades` 在既有过滤项基础上接受 `question_type`（按题目当前类型过滤），列表项增加 `answer_mode`；仍需消费方同时关注 `question_type` 与版本快照的历史差异。未绑定 AI 用途的提交不会伪造评分结果。
- `GET /grading/{id}` 返回题目、作答、附件、评分、调整历史和 `linked`；阶段四 `linked.wrong_questions/review_records/statistics` 固定为 `deferred`，不写阶段五数据。评分确认、改分、驳回和重判的响应同样返回该摘要。
- `POST /grading/{id}/regrade` 只接受当前 `pending_confirmation`/`rejected` 结果；旧当前结果非当前后保留（待确认转 `superseded`，已驳回保留 `rejected`）。`confirmed` 结果只能改分，不能重判或驳回。
- 图片识别：`POST /answers/{id}/recognize` 的 `auto` 优先本地 OCR；只有 OCR 不可用且 `image_recognition` 模型 `vision.supported=true` 才走视觉 AI。OCR 不创建 `AiTask`，视觉识别创建 `image_recognition` AI 任务；识别结果不覆盖已确认的 `answer_text`，任务失败保留旧文本。
- 阶段四浏览器验证使用本地假 OpenAI-compatible 服务验证协议和工作流；真实外部模型仍需按正式配置复核。前端在本地 KaTeX 资源未加载时显示安全 LaTeX 源文本（不伪造公式）。
- 独立审查后的补充实现（2026-12-31）：
  - `POST /grading/{id}/regrade` 与 `POST /answers/{id}/grade`（`force=true` 对当前 `pending_confirmation`）在创建新任务时立即将旧当前行置为非当前（待确认转 `superseded`），并拒绝同一答案已有 pending/running 判分任务时再建任务；后台判分只接受最新判分任务，绝不覆盖当前 `confirmed` 结果。
  - `confirm`/`adjust`/`reject` 均要求目标是当前结果（`is_current=1`），历史/非当前结果返回 409；`GET /grades` 列表项增加 `is_current`，前端对历史结果隐藏操作。
  - 已结束会话的 `summary` 按当前最新作答与当前评分实时重算（包括提交后尚无评分结果/判分失败的待确认数）；确认、改分、驳回、重判和后台判分后刷新缓存。
  - OCR、视觉识别、AI 图片判分优先使用用户处理后的 `processed` 图片，缺失时回退原图；识别进行中拒绝第二个识别任务，后台识别只写当前识别任务结果。
  - 客观题图片作答在提交/规则判分前必须提供结构化 `answer_json`；`POST /answers/{id}/grade` 对无当前评分的客观题同步执行规则判分（200），AI 规则/用途仍只用于主观题或图片主观题。
- 前端答题页对已提交但无当前评分/判分失败的答案提供“触发 AI 判分”，调用 `POST /answers/{id}/grade` 并显示绑定/错误提示；未绑定的答案不再指向无结果的阅卷队列。

## 14. 阶段五实现差异（2026-12-31）

阶段五实现以本文件第 7–9 节为准，补充以下行为、字段和缺失接口；不新增表、不修改既有表结构：

- 错题：`GET /wrong-questions` 支持 `type`、`knowledge_point_id`、`mastered`（默认 false）、`sort=last_wrong_at|wrong_count|first_wrong_at`；`PATCH /wrong-questions/{id}` 支持 `mastered` 与 `user_note`；`GET /wrong-questions/{id}/history` 返回该题每个非草稿作答及其全部评分历史与当前评分。只在当前 confirmed 且 `final_score < max_score` 时写入；同一 `GradingResult` 幂等不重复计数。
- 收藏：`GET /favorites` 在 `tag_id` 之外增加 `question_id` 过滤；`POST/PATCH/DELETE` 同第 7.3 节。收藏创建和取消入口在题目详情/答题页，收藏页本身使用 `GET/PATCH/DELETE` 和练习启动。
- 复习：`POST /review/start` 支持 `due`/`manual`、`include_overdue` 与 `limit`；新增 `GET /review/summary` 返回真实计数、`next_due_at` 和策略摘要，`PATCH /review/records/{id}` 支持 `status=active|paused|mastered`。复习会话使用 `practice_sessions.session_type='review'`、`mode='due'|'manual'`，仍通过既有练习会话作答/提交/结束；`serialize_session` 对 practice/review 显示结果，对 exam 继续隐藏。`review.include_exams` 是考试纳入复习的唯一开关，`review.strategy.include_exams` 仅兼容保留并忽略；阶段五只注册 `sm2`，设置校验拒绝其他策略名（返回既有 422 设置校验结构）。
- 考试：`GET/POST/PUT/DELETE /exams`、`POST /exams/{id}/start`（201）、`POST /exams/{id}/submit`（有 AI 任务 202，否则 200）、`GET /exams/{id}/result`、`GET /exams/{id}/records`。`start` 返回冻结版本/分值的题目但不含答案；考试会话只保存草稿，练习提交/结束接口不接受 exam。提交为未作答题生成 0 分规则确认（不调用 AI），已作答客观题规则、主观/图片 AI；考试题分值用于规则分和 AI `max_score`。`exam_records.status` 仅在全部当前评分 confirmed 时变为 confirmed，否则 submitted；`result.formal` 同口径。`exam.auto_submit_on_timeout` 控制 Worker 定时扫描自动交卷，关闭时仍拒绝迟到保存并允许手动提交；迟到提交记录 `submit_reason='timeout'`。
- 统计：`/statistics/*` 只读取当前 confirmed 结果；`learning_daily_stats` 为全局每日缓存，无 `bank_id` 时趋势读取缓存，有 `bank_id` 时实时过滤聚合；`stats.timezone` 变更入队 `stats_rebuild` 全量重建，确认/改分/会话结束刷新受影响日期。正确口径按 D-STAT-01；知识点的掌握度取该知识点相关 `review_records.mastery_level` 平均值（无记录为空）。考试统计只取 `exam_records.status='confirmed'`。
- 评分联动：`linked` 现在返回真实 `{wrong_questions, review_records, statistics, exam_record}`，值为 null 或摘要；确认/改分的统计字段返回刷新日期，考试确认后返回正式分数；历史/驳回详情只读当前记录。规则自动确认和 AI 人工确认都经过 `learning_service`，同一 grading 的错题/复习联动幂等，统计和考试正式分始终重算。
- 独立审查修复后的约定（2026-12-31）：考试提交后刷新会话日期和考试确认日期的 `learning_daily_stats`；AI 结果落库/失败、驳回和重判/作废都会重算 `exam_records.raw_score`（包含当前最新原始分，含待确认），确认日期跨日时同时刷新两个日期。手动考试提交对“客观题图片作答但无结构化 `answer_json`”返回 400 且不结束考试；超时自动交卷允许按规则 0 分处理并记录 `timeout`。AI 评分提示与校验共用试卷题分作为满分。`GET /review/history` 的 `from`/`to` 使用 `YYYY-MM-DD`（默认统计时区当天），不再接受毫秒时间戳。随机组卷不足的 409 `data` 增加 `groups:[{group_index,available,requested}]` 全部分组明细；前端 `ApiError` 保留服务端 `data` 并显示逐组可用数。
- 前端：新增 `/wrong`、`/favorites`、`/review`、`/exams`、`/exams/:id`、`/exams/:id/attempt`、`/exams/:id/result`、`/statistics`；无 ECharts 本地资源，图表使用 `frontend/js/charts.js` 原生 SVG；系统设置页仍属阶段六，复习页不放置指向不存在 `/settings` 的链接。

## 15. 阶段六实现补充（2026-12-31）

- 设置页 `/settings` 使用既有 `GET/PUT /settings`，不新增设置键；前端按 category 分组，复杂值以 JSON 编辑，保存只提交变化项。
- 备份接口按 §10 落地：`GET /backups`、`GET /backups/{id}`、`POST /backups`、`GET /backups/{id}/download`、`DELETE /backups/{id}`、`POST /backups/{id}/restore`。备份记录复用 `backup_records`；`download` 为下载接口，`POST` 入队 `backup` 任务（202），`restore` 为同步管理操作。
- 备份 zip 固定包含 `database.sqlite3` 与 `manifest.json`（`format=1`），可选 `uploads/`；清单包含 app/schema 版本、创建时间、数据库和上传文件 SHA-256、是否包含上传文件；zip 自身 SHA-256 存回记录。明确排除 `keys/`、`logs/`、`backups/` 和 `.env`。
- 备份创建时记录 pending，Worker 执行时 running，成功写 size/sha/completed_at，失败写 error_message。单个记录最多尝试一次；自动备份由 Worker 约每 60 秒检查 `backup.auto_enabled`/间隔，存在 pending/running 时不重复创建；成功备份后按 `backup.retention_count` 清理旧备份。
- 恢复请求必须 `confirm=true`；校验失败返回 400，运行中任务未结束返回 409，进入维护后写请求返回 503/50302。恢复完整流程、pre_restore、迁移、统计重建、失败回滚见 `docs/api.md` §3。
- 维护标记文件 `data/maintenance.json` 跨 API/Worker 进程生效；启动时清理遗留标记。维护期间所有非 GET/HEAD/OPTIONS 请求被拒绝，Worker 不领取新任务。
- 备份页面 `/backups` 使用真实列表/下载/删除/恢复接口；恢复要求勾选确认和浏览器二次确认，完成后自动重新加载。
- 审查后补充：备份创建/自动调度/清理/删除使用 SQLite `BEGIN IMMEDIATE` 串行化；`pre_restore` 备份不参与保留数量清理；损坏/已缺失文件的删除幂等；崩溃遗留的 pending/running 备份记录由 Worker 对账为失败或成功；设置项响应增加 `default` 字段，设置页显示默认/已修改和 `/system/health` 健康摘要；维护锁为独占创建、owner 释放；恢复要求 DB 与 manifest 的 Alembic 版本非空且一致。

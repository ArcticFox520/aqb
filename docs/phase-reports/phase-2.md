# 阶段完成报告

**阶段名称：** 阶段二：资料管理与文档解析

**完成状态：** 实现、自动化测试和真实浏览器验证完成；等待用户验收（当前分支 `phase-2-documents`）。

**本阶段完成内容：**

- 实现资料上传：PDF、DOCX、PPTX、XLSX、图片；扩展名/大小/魔数校验、UUID 存储名、SHA-256、标题与标题回退、可选归属题库、软删除、自动解析任务。
- 实现真实文档解析：PDF 文本层提取与逐页渲染、扫描页 OCR、多页及页面子集；DOCX 段落/表格/分页符逻辑页；PPTX 幻灯片文本与表格；XLSX 工作表内容（保留公式文本）；图片 OCR。支持损坏、加密、无页面、页级失败和部分成功。
- 实现 OCR 依赖与诊断：默认使用 `tesserocr` 2.13.0 wheel 内置的 Tesseract 5.5.4 库，以及 `docfgp-languages` 1.0.1 提供的 `chi_sim`/`eng` tessdata_fast；系统健康检查显示 OCR 后端、版本、语言和缺失语言；保留 `ocr.tesseract_cmd` / `AQB_TESSERACT_CMD` 作为外部 Tesseract CLI 覆盖路径。
- 实现页面与任务状态机：逐页保存内容、提取方式、OCR 置信度、页面图、字符数与错误；任务取消、自动重试、手动重试、日志、进度与终态；文档状态包括 uploaded/queued/parsing/parsed/partially_parsed/failed/cancelled。
- 并发与重试保护：任务状态写入按 worker_id+attempt 防护；文档/页面写入同时检查文档 latest_task_id 与当前任务 attempt；渲染图片按 task-attempt 隔离；取消请求在最终页面提交前优先；旧任务不能覆盖新任务或软删除资料。通用 `/tasks/{id}/retry` 对资料任务同步更新最新任务。
- 实现资料 API：上传、列表/筛选/搜索/分页、详情、软删除、触发解析/强制重解析、指定页重新解析、触发 OCR、页面列表/单页/页面图（二进制）、任务日志按阶段一接口读取。
- 实现前端资料页面：动态路由 `/documents`、`/documents/:id`；拖拽/选择上传、本地限制提示、上传进度与错误显示；资料列表筛选、状态、分页、操作与自动轮询；解析详情、任务进度/日志、页列表缩略图、文本与页面图预览、强制 OCR、重新解析/重新 OCR、失败页提示；深浅主题与 500px 布局验证。
- 修复正常页面加载触发的限流问题：静态资源与页面图 GET 不再占用 API 限流额度；资料详情轮询调整为 2 秒，避免 120 次/分钟默认限额被前端自身耗尽。
- 更新测试与辅助：`doc_samples.py` 生成真实 PDF/扫描 PDF/DOCX/PPTX/XLSX/图片/加密/损坏样本；中文 PDF 使用 PyMuPDF `china-s` 字体；测试引擎 fixture 在 create_all 前导入全部模型。

**修改的文件：**

- 后端新增：`backend/app/document_parser/`（`ocr.py`、`types.py`、`validation.py`、`pdf.py`、`office.py`、`images.py`、`pipeline.py`）、`backend/app/services/document_service.py`、`backend/app/services/document_upload.py`、`backend/app/api/v1/documents.py`、`backend/app/workers/document_handlers.py`。
- 后端修改：`backend/app/api/v1/__init__.py`、`backend/app/core/settings_defs.py`、`backend/app/core/middleware.py`、`backend/app/services/system_service.py`、`backend/app/services/task_service.py`、`backend/app/workers/handlers.py`、`backend/app/worker.py`。
- 依赖：`requirements.txt`、`requirements.lock`（新增 `tesserocr==2.13.0`、`docfgp-languages==1.0.1`）。
- 测试新增/修改：`backend/tests/test_ocr_service.py`、`test_document_validation.py`、`test_document_parsers.py`、`test_document_worker.py`、`test_documents_api.py`、`test_document_e2e.py`、`test_document_frontend_static.py`、`doc_samples.py`、`conftest.py`、`test_security_middleware.py`。
- 前端新增/修改：`frontend/js/pages/documents.js`、`document-detail.js`、`document-ui.js`、`api.js`、`router.js`、`shell.js`、`app.js`、`frontend/css/documents.css`、`frontend/assets/favicon.svg`、`frontend/index.html`。
- 文档：`README.md`、`docs/00`、`docs/01`、`docs/02`、`docs/03`、`docs/04`、本报告、`docs/screenshots/phase-2-*.png`。

**数据库变更：**

- 无表结构变更；31 张业务表与阶段一一致，无新 Alembic 迁移。
- 默认设置由 24 个增至 25 个：新增 `ocr.text_threshold_chars`（默认 20，范围 0–10000），用于判定 PDF 页面是否需要 OCR。通过既有 seed 机制写入，不覆盖用户已有值。

**测试情况：**

- 完整测试命令：`.\.venv\Scripts\python.exe -m pytest backend/tests -q`
  - 当前结果：**154 passed in 14.52s**（2026-12-30）。
- 测试覆盖：OCR 引擎/语言数据/中文识别；上传校验、大小限制、路径安全、自动解析、软删除；PDF 文本/扫描/多页/加密/损坏；DOCX 分页/表格；PPTX；XLSX；图片 OCR；页级失败与部分成功；取消、重试、任务尝试防护、旧任务覆盖竞态；页面 API；真实样本端到端；前端静态资源；资料限流与页面图/静态资源豁免。
- 迁移回归（临时数据目录）：`alembic upgrade head`、`downgrade base`、`upgrade head`、`current`（`initial_schema (head)`）、`alembic check`（无新升级操作）均通过。
- 启动烟雾测试 `test_startup.py` 通过（真实启动 API + Worker，轮询健康检查）。
- 真实浏览器验证（Chrome 无头，需完整权限启动）：
  - 通过界面选择文件完成上传（隐藏文件输入 + 可点击拖拽区），上传成功信息与列表刷新；进入资料详情后自动轮询至“已解析”。
  - 中文文本 PDF、扫描 PDF OCR（识别出“人工智能 OCR 123”，置信度约 93%）、DOCX、PPTX、XLSX、图片均经真实端到端解析。
  - 页列表缩略图、文本与页面图预览、页选择、任务进度、任务日志入口、页级重新 OCR；
  - 深色/浅色主题，1440px 布局和 500px 视口（`scrollWidth == innerWidth`，无横向溢出）；浏览器控制台无错误（修正 favicon 404 后）。
  - 截图见本报告末尾。

**未解决问题：**

- 系统 Tesseract CLI 未在本机安装；默认 OCR 通过 `tesserocr` wheel 验证。外部 CLI 覆盖路径在代码和诊断中保留，但未在本机用系统 `tesseract.exe` 实测；部署时需确保语言包为 `chi_sim`/`eng`。
- 上传页的“归属题库”选择器待阶段三题库管理完成后接入；资料 API 已支持 `bank_id` 校验与保存。题目生成入口属于阶段三。
- 页面缩略图复用完整页面图（`loading=lazy`）；超大页数的资料会带来额外带宽/缩略图加载成本，后续可在需要时生成专用缩略图或进一步降低分页大小。
- Office 容器上传目前做魔数与大小校验，未额外限制 ZIP 解压后总大小/条目数；当前面向可信局域网，后续可补解压上限。 
- 阶段一已记录的 Minor 项（任务日志字段名、`/system/info` 绝对路径、前端首屏未读取服务端 `app.theme_default`、部分文档/历史标记等）仍未在本阶段处理。
- 根目录的 `AGENT.md`、`1.zip`、`2.zip` 是本阶段开始前已存在的用户文件，保持未跟踪、未修改。

**风险提示：**

- 无账号局域网模型下，任何可访问客户端都可上传资料、触发/取消解析、修改设置；部署仍需依赖 CIDR 白名单、可信局域网和防火墙。资料页面图与静态资源已从 API 限流中豁免，以避免前端自身耗尽 120 次/分钟默认额度；JSON/写请求仍受限。
- OCR 语言数据由第三方 `docfgp-languages` wheel 提供（Apache-2.0 的 tessdata_fast）；如果需要更多语言或更高精度，需要另行安装 tessdata 并通过设置/环境提供。
- 文档解析在 Worker 中执行，长时间大文档解析仍依赖租约/心跳和任务取消；解析期间不要修改或删除原始上传文件。
- SQLite 单机架构与单 API 进程假设不变；多 Worker 时依赖任务 attempt 防护，避免旧结果覆盖。

**下一阶段计划（阶段三，等待本阶段验收后开始）：**

1. 安装/配置 OpenAI-compatible 服务商与模型，密钥加密、脱敏、连通性测试。
2. 知识提取与题目生成任务，接入资料与页码来源。
3. 生成审核、人工编辑、题库管理、题目版本与来源快照。
4. 真实模型与真实资料验收；更新阶段三报告并等待用户验收。

**阶段二截图：**

![资料管理（深色）](../screenshots/phase2-documents-dark.png)

![资料解析详情（深色）](../screenshots/phase2-detail-dark.png)

![资料解析详情（浅色）](../screenshots/phase2-detail-light.png)

![扫描 PDF OCR 详情（深色）](../screenshots/phase2-ocr-dark.png)

![资料管理（浅色）](../screenshots/phase2-documents-light.png)

移动端 500px 布局截图：

- [资料管理 500px](../screenshots/phase2-documents-mobile.png)
- [资料详情 500px](../screenshots/phase2-detail-mobile.png)

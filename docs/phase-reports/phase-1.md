# 阶段完成报告

**阶段名称：** 阶段一：项目初始化与基础架构

**完成状态：** 功能完成，自动化测试通过；已通过用户验收并合并到 `main`（2026-12-30）。阶段二已将 OCR 依赖改为 `tesserocr` + `docfgp-languages`，详见阶段二报告。

**本阶段完成内容：**

- 初始化 Git 仓库与项目目录结构；建立 `.venv`，Python 3.14.11 下安装并锁定依赖（`requirements.txt`、`requirements-dev.txt`、`requirements.lock`）。新增 `tzdata` 以支持 Windows 上的 `zoneinfo` 时区校验。
- 建立 FastAPI 应用架构、配置加载（`AQB_*` 环境变量）、统一响应信封、业务错误码、全局异常处理、Request ID 与日志系统。
- 建立 SQLite 引擎、会话与 PRAGMA（`foreign_keys=ON`、WAL、`busy_timeout`、`synchronous=NORMAL`）。
- 建立 31 张业务表的 SQLAlchemy 模型（29 张冻结表 + 2 张经确认的后台任务表）与初始 Alembic 迁移 `initial_schema`；实现 24 个默认设置种子。
- 实现设置校验与持久化、系统健康/信息接口、仪表盘聚合接口。健康检查覆盖数据库、Worker 心跳、OCR、存储与迁移状态。
- 实现 SQLite 持久化任务队列与独立 Worker：任务排队、领取、租约/心跳、取消、自动重试、手动重试、状态与日志；提供 `/api/v1/tasks` 系列接口。
- 实现访问控制：CIDR 白名单、Origin/CORS 校验、按 IP 限流、请求体大小限制、安全响应头（CSP 等）、设置缓存与失效机制。
- 实现局域网启动器 `app.run`（迁移、Worker、Uvicorn）、`scripts/start.ps1` 与 `scripts/start.bat`；脚本先执行迁移再启动 API 与 Worker。
- 实现原生前端外壳：深色/浅色主题、主题记忆、Saira 字体（OFL 许可随附）、真实数据仪表盘、SPA 路由回退；未实现的页面不放死入口。
- 编写阶段一测试与文档：79 个自动化测试、阶段报告、README、环境变量示例与启动脚本。
- 经独立代码审查后修复：Worker 任务状态写入增加 owner/attempt 防护、pending 取消改为条件更新、默认设置并发写入改为 `ON CONFLICT DO NOTHING`、长任务期间心跳文件持续刷新；并补充对应回归测试与共享数据库引擎工厂（API/Worker/Alembic 共用）。

**修改的文件：**

- 后端：`backend/app/main.py`、`backend/app/core/`（配置、错误、响应、日志、中间件、网络、设置缓存）、`backend/app/db/`、`backend/app/models/`、`backend/app/api/`、`backend/app/services/`、`backend/app/workers/`、`backend/app/worker.py`、`backend/app/run.py`
- 迁移：`backend/alembic.ini`、`backend/migrations/env.py`、`backend/migrations/versions/0001_initial_schema.py`
- 测试：`backend/tests/`（15 个测试文件，79 个测试）
- 前端：`frontend/index.html`、`frontend/css/`、`frontend/js/`、`frontend/assets/fonts/`（Saira 与 OFL）
- 脚本与配置：`scripts/start.ps1`、`scripts/start.bat`、`.env.example`、`pytest.ini`、`requirements*.txt`、`requirements.lock`、README
- 文档：设计文档状态更新、`docs/phase-reports/phase-1.md`、`docs/screenshots/`

**数据库变更：**

- 新增/创建全部 31 张业务表，与 `docs/01-database-schema.md` 一致。
- 迁移版本：`initial_schema`（单一初始迁移），包含主键、外键、CHECK、唯一索引与部分唯一索引。
- 默认设置种子：24 个 key（安全、AI 用途绑定、OCR、复习策略、统计、备份、考试、主题、生成默认参数）。
- 本阶段未发生冻结 Schema 之外的额外结构变更。

**测试情况：**

- 完整测试命令：`.\.venv\Scripts\python.exe -m pytest backend/tests -q`
  - 结果：**79 passed in 18.06s**（2026-12-30）。
- 启动烟雾测试 `backend/tests/test_startup.py`：真实启动 API + Worker，轮询 `/api/v1/system/health` 直到 Worker 心跳正常，测试通过。
- 迁移回归（临时数据目录）：
  - `alembic upgrade head` → 成功
  - `alembic downgrade base` → 成功
  - `alembic upgrade head` → 成功
  - `alembic current` → `initial_schema (head)`
- 启动脚本冒烟：`scripts/start.ps1 --help` 与 `scripts/start.bat --help` 均先执行迁移再输出 `app.run` 帮助并返回 0（使用临时数据目录）。
- 独立审查修复后的回归测试覆盖：设置缓存失败 503 信封、Worker/Alembic 连接 PRAGMA、`busy_timeout` 锁等待、并发 seed、陈旧 Worker 完成、陈旧会话取消、长任务心跳文件。
- 浏览器验证（Chrome 无头，需完整权限启动）：
  - 仪表盘在深色、浅色主题下均可渲染并读取真实 API；截图见 `docs/screenshots/phase-1-dashboard-dark.png`、`docs/screenshots/phase-1-dashboard-light.png`。
  - 500px 视口布局检查：`document.documentElement.scrollWidth` 485 < 视口 500，未发现横向溢出；主题按钮在视口内。
  - 真实 390px 视口未通过无头 Chrome 验证（Chrome 无头最小布局宽度约 500px），留待阶段六移动端专项验证。
- 说明：仪表盘截图中的系统状态为“降级”，因为当前机器尚未安装 Tesseract；这是已记录的环境前置项，不是阶段一代码回归。

**未解决问题：**

- Tesseract OCR 尚未安装；阶段二开始前必须安装 5.x 并配置 `chi_sim`、`eng` 语言数据。
- 仅完成仪表盘页面；题库、资料、练习、阅卷、考试、统计等页面属于后续阶段，尚未开始。
- 真实 390px/360px 移动端视觉验收尚未完成（CSS 响应式已实现，见上）。
- 任务 `timeout_seconds` 当前仅持久化在任务记录中，Worker 尚未实现强制中断；阶段后续任务处理器需按自身超时策略执行（当前阶段暂无业务处理器）。
- FastAPI 默认 `/docs` 页面依赖外部 CDN 与内联脚本，会被当前 CSP 拦截；阶段六按计划提供本地离线 API 文档 UI（当前可使用 `/openapi.json`）。
- AI 服务商/模型尚未配置（阶段三实现）；当前不发送任何 AI 请求。

**独立审查后仍未处理的 Minor（已记录，留待后续）：**

- 任务领取成功日志尚未写入（计划中的 Worker 领取日志）；`/system/health` 仍自行读取设置缓存接口而不是 `SettingsCache`；启动器只打印一个访问地址；移动端尚未实现抽屉导航。
- 接口/文档细节：任务日志返回 `details` 而 API 文档写 `details_json`；`/system/info` 返回绝对数据路径而非脱敏路径；前端首屏未读取服务端 `app.theme_default`；`idx_bg_tasks_claim` 为升序索引而文档写 `priority DESC`；数据库文档仍保留部分“待确认”措辞。
- Windows 路径边界：目录名包含 `%HH`（如 `%41`）时 SQLite URL 需转义；自定义 `AQB_DATABASE_PATH` 的父目录尚不会自动创建。
- 测试/日志卫生：日志 handler 未在临时目录清理前关闭；测试导入 `app.main` 会在项目根 `data/logs` 写入日志；启动测试在非 Windows 上仍硬编码 `taskkill`。
- API 与 Worker 共用同一个 `RotatingFileHandler` 文件，不具备多进程轮转安全性。
- `start.ps1` 为了规避 PowerShell 的原生 stderr 处理而隐藏了 Alembic 错误输出，失败时只显示统一提示。
- 非 multipart 写请求的 `Content-Type: application/json` 约束尚未在中间件实现（Origin 校验已覆盖主要 CSRF 风险）。

**风险提示：**

- **无账号是规范约束**：同一局域网内可访问服务的设备共享全部数据，能确认评分、改分、删除与恢复备份，无法归属到具体操作人；部署说明已明确此风险，用户需仅在可信局域网运行。
- 无账号模型下，能访问服务的设备也可以修改系统设置（包括网络白名单、AI 地址、OCR 可执行文件路径）；请在部署时用 CIDR 白名单与防火墙限制可信设备，并谨慎开放 `ocr.tesseract_cmd` 的修改权限。
- Tesseract 未安装会阻断扫描 PDF/图片 OCR 验收，也使健康检查显示降级；视觉 AI 不能替代规范要求的 OCR 验收。
- Python 3.14 为当前唯一运行版本；依赖已锁定，后续升级依赖需重跑全套测试。SQLite 单机架构适合本机局域网规模，Worker 并发应保持合理。
- 任务队列的恢复依赖租约机制；Worker 进程异常退出后由其他 Worker 在租约过期后回收。单 Worker 部署下 Worker 未运行时任务不会自动执行。
- API Key 加密主密钥尚未实现（阶段三），部署时需确保 `data/` 与 `.env` 权限受控。
- 前端仅使用本地资源；以后新增第三方库必须自托管并保留许可证。
- 阶段一依赖当前沙箱环境完成安装；若部署机缺 Tesseract 或权限不同，需按部署说明处理。

**下一阶段计划：**

1. 安装 Tesseract 并配置 `chi_sim`、`eng`。
2. 实现资料上传、类型/内容/大小校验与原始文件保存。
3. 实现 PDF 文本提取与扫描页判定、PyMuPDF 页面渲染、OCR、DOCX/PPTX/XLSX/图片解析。
4. 实现逐页保存与部分成功状态、解析任务重试/取消/日志。
5. 实现资料 API 与前端资料管理/解析详情页面。
6. 用真实样本完成阶段二验收测试并提交阶段报告；等待用户验收后再进入阶段三。

**阶段一截图：**

![阶段一仪表盘（深色）](../screenshots/phase-1-dashboard-dark.png)

![阶段一仪表盘（浅色）](../screenshots/phase-1-dashboard-light.png)

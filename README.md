# AI 智能题库系统

局域网部署的本地 AI 智能题库。目标能力包括资料解析、AI 出题与人工审核、题库管理、练习、图片作答、AI 阅卷确认、错题与间隔复习、模拟考试、学习统计、备份恢复。

## 当前进度

- **阶段一（项目初始化与基础架构）已完成并合并到 `main`**；报告见 [`docs/phase-reports/phase-1.md`](docs/phase-reports/phase-1.md)。
- **阶段二（资料管理与文档解析）已完成、通过验收并合并到 `main`**；报告见 [`docs/phase-reports/phase-2.md`](docs/phase-reports/phase-2.md)。
- **阶段三（AI 接入与题库生成）已完成、通过用户验收并合并到 `main`（2026-12-30，合并提交 `e809495`）**。
- **阶段四（练习、图片作答与 AI 阅卷）已通过用户验收并合并到 `main`（2026-12-31，合并提交 `e66fe79`）**；**阶段五（错题、收藏、间隔复习、模拟考试与学习统计）已通过用户验收并合并到 `main`（2026-12-31，合并提交 `0563c3b`）**。阶段五计划见 [`docs/superpowers/plans/2026-12-31-phase5-review-exams-stats.md`](docs/superpowers/plans/2026-12-31-phase5-review-exams-stats.md)，阶段报告见 [`docs/phase-reports/phase-5.md`](docs/phase-reports/phase-5.md)。阶段六（完善、备份、测试与交付）正在 `phase-6-polish-backup-delivery` 分支实施，计划见 [`docs/superpowers/plans/2026-12-31-phase6-polish-backup-delivery.md`](docs/superpowers/plans/2026-12-31-phase6-polish-backup-delivery.md)，阶段报告见 [`docs/phase-reports/phase-6.md`](docs/phase-reports/phase-6.md)。阶段三实施计划见 [`docs/superpowers/plans/2026-12-30-phase3-ai-generation.md`](docs/superpowers/plans/2026-12-30-phase3-ai-generation.md)，阶段报告见 [`docs/phase-reports/phase-3.md`](docs/phase-reports/phase-3.md)；阶段四计划见 [`docs/superpowers/plans/2026-12-30-phase4-practice-grading.md`](docs/superpowers/plans/2026-12-30-phase4-practice-grading.md)，阶段报告见 [`docs/phase-reports/phase-4.md`](docs/phase-reports/phase-4.md)。
- 设计文档：[实施计划](docs/00-implementation-plan.md)、[数据库 Schema](docs/01-database-schema.md)、[API Schema](docs/02-api-schema.md)、[前端页面与组件](docs/03-frontend-pages-components.md)、[可行性与冲突分析](docs/04-feasibility-conflicts.md)。
- 交付文档：[部署与运行](docs/deployment.md)、[使用说明](docs/user-guide.md)、[故障排查](docs/troubleshooting.md)、[API 说明](docs/api.md)、[OpenAPI JSON](docs/openapi.json)。

阶段三已实现：OpenAI-compatible 服务商/模型配置与 Fernet 密钥保护、连通性/结构化输出/视觉能力探测、六类用途绑定、AI 用量与任务日志、知识点提取、AI 题目生成与人工审核（待审核门禁）、题库/分类/标签/知识点管理、题目 CRUD/版本/恢复/来源快照、JSON/XLSX 导入导出，以及 `/ai`、`/generate`、`/generations`、`/banks`、`/questions/:id` 前端页面。本环境的端到端验证使用本地假 OpenAI-compatible 服务；真实外部模型的协议、鉴权、限流和能力差异未在本环境验证，正式部署时仍需用真实配置复核。

阶段四已实现：八种练习模式、会话生命周期、题目版本快照、草稿自动保存与规则判分、多图答案上传/排序/旋转/裁剪/压缩、OCR 与视觉识别确认、文字/图片 AI 判分、阅卷确认/改分/驳回/重判/批量确认，以及 `/practice`、`/practice/sessions/:id`、`/answers/:answerId/images`、`/grading`、`/grading/:id` 前端页面。独立审查发现的确认门禁、历史结果、会话摘要、重判入口、图片处理使用、识别竞态和客观图片结构化答案问题已修复并回归。本环境验收 AI 仍使用本地假 OpenAI-compatible 服务；真实外部模型尚未验证。KaTeX 本地资源在当前检出中缺失，页面在未加载 KaTeX 时安全显示 LaTeX 源文本，不伪造公式。

阶段五已实现：确认评分后的错题自动收集与历史/掌握/备注、收藏夹、SM-2 间隔复习与考试纳入开关、手动和随机组卷的模拟考试、草稿/提交/结果/多次尝试/确认门禁/超时自动交卷、仅已确认成绩的学习统计与每日缓存重建，以及 `/wrong`、`/favorites`、`/review`、`/exams`、`/exams/:id`、`/exams/:id/attempt`、`/exams/:id/result`、`/statistics` 前端页面。阅卷详情显示真实阶段五联动；总览使用已确认学习概况。当前检出没有 ECharts 且无外网，统计图表使用本地原生 SVG（真实 API 数据、空态，不伪造）；系统设置页仍是阶段六页面。AI 验证仍使用本地假服务；真实外部模型、真实 ECharts 包和阶段六备份恢复未验证。

阶段六已实现（分支，已完成独立审查并修复 2 项 Critical/8 项 Important，等待用户验收）：`/settings` 白名单设置页（健康摘要、默认/已修改、安全设置二次确认）、真实备份创建/下载/删除/自动调度/保留、同步恢复与独占维护模式、`pre_restore` 安全备份与失败回滚、错误页重新加载和请求 ID 复制回退、`/backups` 页面与二次确认。新增 `docs/deployment.md`、`docs/user-guide.md`、`docs/troubleshooting.md`、`docs/api.md` 和 `docs/openapi.json`，并提交 `scripts/phase6-browser-smoke.mjs`。当前测试为 323 passed；浏览器已验证设置保存、备份、恢复、pre_restore 和 390px 移动端无横向溢出。真实外部 AI、目标局域网第二设备、真实 ECharts/KaTeX 资源仍需在目标环境复核；设置页替代了此前阶段五报告中的“设置页留阶段六”限制。

## 环境要求

- Python 3.14（当前验证版本 3.14.11）。
- Windows 或 Linux；启动脚本提供 PowerShell 与批处理两种。
- **OCR 引擎与语言数据**：默认安装 `tesserocr` 与 `docfgp-languages` 后即可使用内置 Tesseract 5.x 库和 `chi_sim`/`eng` 数据，无需单独安装系统 Tesseract。若部署机已有系统 Tesseract CLI（需包含 `chi_sim`、`eng` 语言包），可通过 `AQB_TESSERACT_CMD` 或系统设置 `ocr.tesseract_cmd` 指定。
- 无需 Node.js；前端为原生 ES Modules，资源全部本地托管。

## 首次安装

```powershell
# 在项目根目录
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt -r requirements-dev.txt
Copy-Item .env.example .env
```

依赖已锁定在 `requirements.txt` / `requirements-dev.txt`；完整解析记录在 `requirements.lock`。

## 启动

推荐使用启动脚本：脚本会先执行数据库迁移，再启动 API 与独立 Worker。

```powershell
.\scripts\start.ps1
# 或
.\scripts\start.bat
```

默认绑定 `AQB_HOST=auto` 自动探测的私有 IPv4；如需本机调试：

```powershell
.\scripts\start.ps1 --host 127.0.0.1 --port 8000
```

等价的手动方式：

```powershell
cd backend
$env:AQB_AUTO_MIGRATE = "true"
..\.venv\Scripts\python.exe -m app.run --host 127.0.0.1 --port 8000
```

打开终端输出的地址即可使用总览、资料、题库、AI 生成与审核、练习、阅卷、错题、复习、考试、统计、设置和备份页面。API 前缀为 `/api/v1`；OpenAPI JSON 在线地址为 `/openapi.json`，离线导出见 [`docs/openapi.json`](docs/openapi.json)，接口约定见 [`docs/api.md`](docs/api.md)。

停止使用 `Ctrl+C`；启动器会一并停止 Worker。

## 测试

```powershell
.\.venv\Scripts\python.exe -m pytest
```

当前自动化测试覆盖阶段一基础、阶段二资料解析、阶段三 AI/题库/生成、阶段四练习/图片/阅卷、阶段五错题/收藏/复习/考试/统计和阶段六设置/备份/恢复/维护：配置、统一响应/异常、数据库 PRAGMA 与 31 表模型、Alembic 迁移与种子、设置校验、系统/仪表盘/任务 API、访问控制/限流、上传校验、PDF/DOCX/PPTX/XLSX/图片解析、OCR、解析任务状态与取消/重试、文档 API、AI 服务商/密钥/能力/用量、知识点提取、AI 题目生成与审核门禁、题库/分类/标签/题目 CRUD/版本/导入导出、练习会话/作答/规则判分、图片附件处理/识别确认、AI 文字与图片判分、阅卷确认/改分/驳回/重判/批量、隐藏的确认竞态与历史结果防护、会话摘要实时汇总、处理后图片参与识别/判分、未绑定/失败答案的前端触发判分、错题幂等与历史、收藏、SM-2/策略/时区、考试组卷/尝试/确认/超时/满分/原始分/联动、仅已确认统计与每日缓存/跨日刷新、客观图片门禁、随机组卷分组诊断、备份清单/快照/上传文件排除/自动调度/保留、恢复校验/独占维护/安全备份/失败回滚、Schema 版本一致性、并发/故障注入、设置/备份页面静态与真实浏览器流程。当前全量测试为 323 passed。

### 浏览器冒烟（开发验证，可选）

`scripts/phase6-browser-smoke.mjs` 是已提交的真实 Chrome 冒烟脚本；运行前需要 Node、Chrome headless、已启动的 API/Worker 和一个隔离数据目录。脚本会修改保留数量、创建备份并执行恢复，不要指向生产数据：

```powershell
# 先按 docs/deployment.md 启动隔离应用，并让 Chrome 暴露 CDP 端口（例如 7777）
$env:AQB_BASE_URL = "http://127.0.0.1:8125"
$env:AQB_CDP_PORT = "7777"
$env:AQB_SCREENSHOT_DIR = "docs/screenshots"
node scripts/phase6-browser-smoke.mjs
```

脚本操作 UI 并断言：设置页加载无未保存项、设置保存、备份任务完成、恢复二次确认、pre_restore 可见、15 个路由在 390px 无横向溢出、控制台错误为 0。Node 仅用于这项可选的开发验证，不是运行时依赖。

## 目录

```text
backend/
  app/            API、服务、模型、document_parser（解析/OCR）、AI/阅卷等模块
  migrations/     Alembic 迁移（initial_schema）
  tests/          pytest 自动化测试
frontend/         原生 HTML/CSS/JS、Saira 字体（OFL）与本地静态资源
scripts/          局域网启动脚本
docs/             设计文档、阶段报告、后续阶段计划
data/             运行时数据（数据库、上传、备份、日志、密钥；已忽略）
```

阶段一已创建全部 31 张业务表（29 张冻结表 + 2 张经确认的后台任务表）、默认设置种子与任务队列骨架；阶段二复用既有表结构，没有新增数据库迁移，默认设置增加 `ocr.text_threshold_chars`（共 25 个）；阶段三复用既有 AI 设置与表结构，没有新增表、字段或迁移。

## 数据与密钥

- 运行时数据默认在项目根目录 `data/`：`database/app.db`、`uploads/`、`backups/`、`logs/`。
- API Key 加密主密钥设计在 `data/keys/master.key`（或 `AQB_ENCRYPTION_KEY`），独立于数据库；备份不包含主密钥。阶段三已实现。
- 数据库、上传、备份与密钥目录不通过静态文件服务公开。

## 安全说明（请阅读）

- 本系统按需求**不提供账号、登录或访问密码**。同一局域网内能够访问本服务的设备，可能拥有较高的数据操作权限（包括确认评分、改分、删除、恢复备份，以及修改系统设置——如网络白名单、AI 地址和 OCR 可执行文件路径）。请只在可信局域网中运行，并通过网段白名单和防火墙尽量缩小可访问范围。
- 服务默认绑定自动探测的私有 IPv4，并受 `security.allowed_cidrs` 白名单限制；`0.0.0.0` 必须显式配置。
- 已实现浏览器请求来源校验、按 IP 限流、请求体大小限制、安全响应头（CSP 等）、文件上传上限配置、路径隔离与 API 错误/日志脱敏基础。
- API 限流仍作用于 JSON/写请求；静态资源与资料页面图（GET）为页面正常渲染所需，不计入 API 限流额度。上传、AI 与其余 API 仍按 `security.rate_limit` 限流。
- 无账号意味着多个设备共享同一份学习和题库数据，操作无法归属到个人；这是当前需求的明确取舍。

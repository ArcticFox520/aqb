# AI 智能题库系统

局域网部署的本地 AI 智能题库。目标能力包括资料解析、AI 出题与人工审核、题库管理、练习、图片作答、AI 阅卷确认、错题与间隔复习、模拟考试、学习统计、备份恢复。

## 当前进度

- **阶段一（项目初始化与基础架构）已实现**，等待验收；报告见 [`docs/phase-reports/phase-1.md`](docs/phase-reports/phase-1.md)。
- 阶段二起（资料上传解析、AI 生成、练习与阅卷、考试统计、备份）尚未开始。
- 需求依据：`AGENT.md`（与本项目配套的需求冻结文档）。
- 设计文档：[实施计划](docs/00-implementation-plan.md)、[数据库 Schema](docs/01-database-schema.md)、[API Schema](docs/02-api-schema.md)、[前端页面与组件](docs/03-frontend-pages-components.md)、[可行性与冲突分析](docs/04-feasibility-conflicts.md)。

## 环境要求

- Python 3.14（当前验证版本 3.14.11）。
- Windows 或 Linux；启动脚本提供 PowerShell 与批处理两种。
- **Tesseract OCR 5.x + 语言数据 `chi_sim`、`eng`**：阶段二起用于扫描 PDF 与图片识别。当前环境尚未安装，阶段二开始前必须安装；可通过 `AQB_TESSERACT_CMD` 或系统设置 `ocr.tesseract_cmd` 指定路径。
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

打开终端输出的地址即可使用当前阶段的仪表盘。API 前缀为 `/api/v1`；`/api/v1/system/health`、`/api/v1/system/info`、`/api/v1/dashboard`、`/api/v1/settings`、`/api/v1/tasks` 已可用。OpenAPI JSON 位于 `/openapi.json`（阶段六会补齐本地离线 API 文档 UI）。

停止使用 `Ctrl+C`；启动器会一并停止 Worker。

## 测试

```powershell
.\.venv\Scripts\python.exe -m pytest
```

阶段一自动化测试覆盖配置、统一响应/异常、数据库 PRAGMA 与 31 表模型、Alembic 迁移与种子、设置校验、系统与仪表盘 API、任务队列/Worker、访问控制/限流、启动流程与前端静态资源。

## 目录

```text
backend/
  app/            API、服务、模型、AI/解析/阅卷等模块的预留位置
  migrations/     Alembic 迁移（initial_schema）
  tests/          pytest 自动化测试
frontend/         原生 HTML/CSS/JS、Saira 字体（OFL）与本地静态资源
scripts/          局域网启动脚本
docs/             设计文档、阶段报告、后续阶段计划
data/             运行时数据（数据库、上传、备份、日志、密钥；已忽略）
```

阶段一已创建全部 31 张业务表（29 张冻结表 + 2 张经确认的后台任务表）、默认设置种子与任务队列骨架。

## 数据与密钥

- 运行时数据默认在项目根目录 `data/`：`database/app.db`、`uploads/`、`backups/`、`logs/`。
- API Key 加密主密钥设计在 `data/keys/master.key`（或 `AQB_ENCRYPTION_KEY`），独立于数据库；备份不包含主密钥。阶段三接入 AI 时实现。
- 数据库、上传、备份与密钥目录不通过静态文件服务公开。

## 安全说明（请阅读）

- 本系统按需求**不提供账号、登录或访问密码**。同一局域网内能够访问本服务的设备，可能拥有较高的数据操作权限（包括确认评分、改分、删除、恢复备份，以及修改系统设置——如网络白名单、AI 地址和 OCR 可执行文件路径）。请只在可信局域网中运行，并通过网段白名单和防火墙尽量缩小可访问范围。
- 服务默认绑定自动探测的私有 IPv4，并受 `security.allowed_cidrs` 白名单限制；`0.0.0.0` 必须显式配置。
- 已实现浏览器请求来源校验、按 IP 限流、请求体大小限制、安全响应头（CSP 等）、文件上传上限配置、路径隔离与 API 错误/日志脱敏基础。
- 无账号意味着多个设备共享同一份学习和题库数据，操作无法归属到个人；这是当前需求的明确取舍。

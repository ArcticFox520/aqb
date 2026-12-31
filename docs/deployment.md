# 部署与运行说明

**适用版本：** 阶段六（完成备份/恢复、设置、离线资源与交付检查后）。阶段六分支尚未合并到 `main`，最终验收以阶段六报告为准。

## 1. 运行环境

- Python 3.14（当前验证版本 3.14.11），Windows 10/11 或 Linux。
- 依赖已锁定在 `requirements.txt` / `requirements-dev.txt`，完整解析记录见 `requirements.lock`。
- 默认使用 `tesserocr` 内置 Tesseract 5.x 与 `docfgp-languages` 的 `chi_sim`、`eng` 数据；不需要单独安装系统 Tesseract。
- 如需外部 Tesseract CLI，在 `.env` 设置 `AQB_TESSERACT_CMD`，或在设置页修改 `ocr.tesseract_cmd`。
- 运行时不需要 Node.js 或 npm；前端为原生 ES Modules，不引用 CDN。浏览器验证使用的本地 Chrome/V8 仅属于测试环境。

## 2. 安装

```powershell
# 项目根目录
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt -r requirements-dev.txt
Copy-Item .env.example .env
```

Linux 使用相同步骤，将 `.venv\Scripts\python.exe` 换成 `.venv/bin/python`。

## 3. 环境变量

关键变量见 `.env.example`：

- `AQB_HOST`：`auto`（探测私有 IPv4）、`0.0.0.0`（监听所有网卡）或具体网卡地址。首次本机调试可用 `127.0.0.1`。
- `AQB_PORT`：默认 8000。
- `AQB_DATA_DIR`：数据目录；默认项目下 `data/`。包含 `database/`、`uploads/`、`backups/`、`logs/`、`keys/`。
- `AQB_DATABASE_PATH`：可单独指定 SQLite 文件。
- `AQB_ENCRYPTION_KEY`：Fernet 主密钥；也可放在 `data/keys/master.key`。**不得放入备份、镜像、日志或版本库**。密钥丢失后 API Key 密文无法解密，需要重新录入。
- `AQB_AUTO_MIGRATE`：启动时自动执行 Alembic 迁移；启动脚本会强制先迁移。
- `AQB_TESSERACT_CMD`：可选外部 Tesseract CLI。
- `AQB_WORKER_CONCURRENCY`、`AQB_WORKER_POLL_INTERVAL_MS`、`AQB_WORKER_LEASE_SECONDS`：Worker 参数。

## 4. 启动与局域网访问

```powershell
.\scripts\start.ps1
# 本机调试
.\scripts\start.ps1 --host 127.0.0.1 --port 8000
```

手动方式：

```powershell
cd backend
$env:AQB_AUTO_MIGRATE = "true"
..\.venv\Scripts\python.exe -m app.run --host 127.0.0.1 --port 8000
```

- API 前缀 `/api/v1`，OpenAPI JSON 为 `/openapi.json`；离线导出见 `docs/openapi.json`。
- 检查 `GET /api/v1/system/health` 的 worker、storage、migrations 状态。
- 局域网其他设备访问：在 Windows 防火墙允许 Python 的目标端口入站，或在 Linux 防火墙放行；`security.allowed_cidrs` 默认仅允许私有网段。不要把服务暴露到公网。
- 无账号体系是既定边界：同一局域网内被允许的客户端共享同一个学习域，请只在可信局域网使用。
- 本仓库没有推送/发布流程；阶段六的提交留在分支，合并由验收后执行。

## 5. 初次配置

1. 打开 `/settings`，确认应用默认主题、OCR 语言、安全网段、统计时区和复习策略。
2. 在 `/ai` 配置 OpenAI-compatible 服务商、模型、用途绑定，并进行能力探测；API Key 由 Fernet 加密。
3. 在 `/backups` 确认 `backup.auto_enabled`、间隔和保留数量；默认关闭自动备份。
4. 首次使用前，从 `/backups` 手动创建一次备份并下载，确认压缩包可打开。

## 6. 备份与恢复

- 手动：`/backups` → “立即备份”，由后台 Worker 生成在线 SQLite 快照、`manifest.json` 和可选 `uploads/`，然后可下载。
- 自动：Worker 按 `backup.auto_enabled`/`backup.auto_interval_hours` 调度；有 pending/running 备份时不会重复创建。
- 保留：`backup.retention_count` 之外的旧备份会标记 deleted 并删除文件；`pre_restore` 是恢复前安全备份。
- 恢复：`/backups` 选择已完成的备份，勾选确认，再经过浏览器最终确认。恢复会：
  1. 校验压缩包、SHA-256、清单、数据库完整性、上传文件声明和 Schema；
  2. 进入维护模式，拒绝所有写入和 Worker 新任务；
  3. 等待运行中的任务结束；
  4. 保存 `pre_restore` 安全备份；
  5. 替换数据库（可选替换上传目录），执行 Alembic 迁移；
  6. 重建统计缓存，记录恢复次数和恢复时间；
  7. 任一步失败时回滚到 pre_restore，并清除维护标记。
- 备份包含 SQLite 数据库（其中有 API Key 密文），但**不包含主密钥、日志、旧备份和 `.env`**。跨机器恢复必须先迁移或重新建立主密钥。
- 恢复是同步管理操作，期间不要关闭服务；恢复完成后页面会重新加载。

## 7. 离线资源

- 前端不引用 CDN、外网字体或远程脚本；`frontend/index.html` 的 CSS/JS 均为本地资源。
- 当前检出没有 ECharts 发行包，统计图表使用 `frontend/js/charts.js` 的原生 SVG（真实 API 数据、空态，不伪造）。
- 当前检出没有 KaTeX 本地资源；答题页在未加载 KaTeX 时安全显示 LaTeX 源文本。
- 正式交付前如需 ECharts/KaTeX，应把完整本地发行包及许可证放入 `frontend/assets/vendor/`，不要改用 CDN。

## 8. 验收仍需在目标环境执行

本环境已验证本地文件、本地假 OpenAI-compatible 服务、真实 OCR 引擎和本机 Chrome。以下项目需要在目标局域网和真实凭据下复核：

- 真实外部 AI 服务商的协议、鉴权、限流和模型能力差异；
- 目标局域网第二台设备访问、防火墙/网段策略；
- 真实目标机器上的外部 Tesseract 路径与语言包；
- 断网条件下所有静态资源的浏览器验收；
- 真实数据规模下的备份耗时、磁盘空间和恢复时长。

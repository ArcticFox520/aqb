# 部署、使用与运维指南

## 1. 环境与安装

- Python 3.14（当前验证版本 3.14.11），Windows 10/11 或 Linux。
- 依赖锁定在 `requirements.txt` / `requirements-dev.txt`，完整解析记录在 `requirements.lock`。
- 默认使用 `tesserocr` 内置 Tesseract 5.x 和 `docfgp-languages` 的 `chi_sim`、`eng` 数据；如需外部 CLI，可设置 `AQB_TESSERACT_CMD` 或系统设置 `ocr.tesseract_cmd`。
- 运行时不依赖 Node.js；前后端均为本地资源，不使用 CDN。
- 需要 Node/Chrome 的只有可选的开发期浏览器冒烟脚本，见第 9 节。

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt -r requirements-dev.txt
Copy-Item .env.example .env
```

Linux 使用相同步骤，把 `.venv\Scripts\python.exe` 换成 `.venv/bin/python`。

## 2. 配置

`.env.example` 提供以下变量：

| 变量 | 作用 |
|---|---|
| `AQB_HOST` | `auto` 自动探测私有 IPv4，`0.0.0.0` 监听所有网卡，或具体网卡地址 |
| `AQB_PORT` | HTTP 端口，默认 8000 |
| `AQB_DATA_DIR` | 数据目录，默认项目下 `data/` |
| `AQB_DATABASE_PATH` | 可单独指定 SQLite 文件 |
| `AQB_ENCRYPTION_KEY` | Fernet 主密钥；也可放在 `data/keys/master.key` |
| `AQB_TESSERACT_CMD` | 可选的外部 Tesseract 可执行文件 |
| `AQB_AUTO_MIGRATE` | 启动时自动迁移；启动脚本会先显式迁移 |
| `AQB_WORKER_*` | Worker 并发、轮询和租约参数 |

主密钥不进入数据库、备份、日志或版本库；丢失后 API Key 密文无法解密，需要重新录入。

## 3. 启动与局域网访问

```powershell
.\scripts\start.ps1
# 本机调试
.\scripts\start.ps1 --host 127.0.0.1 --port 8000
```

等价手动方式：

```powershell
cd backend
$env:AQB_AUTO_MIGRATE = "true"
..\.venv\Scripts\python.exe -m app.run --host 127.0.0.1 --port 8000
```

- 打开终端输出的地址；API 前缀为 `/api/v1`，在线 OpenAPI 为 `/openapi.json`，离线版本为 [`docs/openapi.json`](openapi.json)。
- 局域网其他设备访问：允许目标端口的入站连接，并确认 `security.allowed_cidrs` 允许该网段。不要把服务暴露到公网。
- 无账号是既定边界：获准访问的客户端共享同一学习域，仅适用于可信局域网。
- 停止时按 `Ctrl+C`；启动脚本会一并结束 Worker。

## 4. 首次配置

1. 在 `/settings` 确认主题、OCR、安全网段、统计时区和复习策略；健康面板会显示 Worker、OCR、迁移和存储状态。
2. 在 `/ai` 配置 OpenAI-compatible 服务商、模型和用途绑定，并运行连通性/能力探测。
3. 在 `/backups` 确认自动备份、间隔和保留数量。
4. 在目标环境首次使用前创建并下载一次备份，确认压缩包可打开。

## 5. 功能与操作

| 区域 | 页面与能力 |
|---|---|
| 总览 | `/`：题库、资料、待处理队列和已确认学习概况 |
| 题库 | `/banks`、`/questions/:id`：题库、分类、知识点、标签、题目版本、审核、导入导出 |
| 资料 | `/documents`、`/documents/:id`：上传、解析、OCR、失败重试 |
| AI | `/generate`、`/generations`、`/ai`：知识点提取、AI 出题、审核门禁、服务商和用量 |
| 练习与阅卷 | `/practice`、`/practice/sessions/:id`、`/grading`：八种模式、草稿、提交、图片回答、确认/改分/驳回/重判 |
| 学习数据 | `/wrong`、`/favorites`、`/review`、`/exams`、`/statistics`：错题、收藏、SM-2 复习、模拟考试、仅已确认统计 |
| 系统 | `/settings`、`/backups`：白名单设置、健康摘要、备份和恢复 |

系统设置只接受后端白名单键；布尔、数字、文本和 JSON 对象/数组均可编辑，只提交变化项。复杂 JSON 格式错误时不能保存；修改 `security.*` 前会再次确认。

## 6. 备份与恢复

- 手动：`/backups` → “立即备份”。后台 Worker 生成在线 SQLite 快照、`manifest.json` 和可选 `uploads/`，完成后可下载。
- 自动：Worker 按 `backup.auto_enabled` / `backup.auto_interval_hours` 调度；有 pending/running 备份时不重复创建。创建、调度、清理、删除通过 SQLite 写锁串行化。
- 保留：`backup.retention_count` 控制手动/自动备份数量；`pre_restore` 安全备份不参与该清理。损坏或已缺失文件的删除是幂等的。
- 备份 zip 包含 `database.sqlite3`、`manifest.json` 和可选 `uploads/`；不包含主密钥、日志、旧备份或 `.env`。
- 恢复：选择已完成备份，勾选确认并经过浏览器最终确认。服务先校验 SHA、zip、清单、数据库完整性、Alembic Schema（清单与数据库版本必须一致）、上传文件哈希和声明，再独占进入维护模式。
- 维护期间所有非 GET/HEAD/OPTIONS 写入返回 503/50302，Worker 不领取新任务；服务等待运行中的任务结束。
- 恢复会先创建 `pre_restore` 安全备份，替换数据库/可选上传目录，执行 Alembic 迁移，重建统计缓存并更新恢复次数。替换后失败会回滚，维护标记由持有者释放。
- 若服务在恢复中异常退出，重启 API 会清理遗留维护标记；重启前先确认数据目录状态。恢复中的备份记录由 Worker 对账陈旧状态。
- 备份跨机器恢复需要同时迁移主密钥；备份内只有 API Key 密文。

## 7. 故障排查

| 现象 | 处理 |
|---|---|
| `No module named app` | 在 `backend/` 目录使用 `.venv` 的 Python 运行 `python -m app.run`，或使用启动脚本 |
| 局域网设备无法访问 | 检查 `AQB_HOST`、端口、Windows/Linux 防火墙和 `security.allowed_cidrs` |
| 健康状态 degraded | 查看 `/api/v1/system/health` 的 Worker 心跳、OCR、存储和迁移检查；确认 Worker 已启动 |
| 迁移失败 | 停止服务，在 `backend/` 执行 `python -m alembic -c alembic.ini upgrade head`，检查数据库权限和锁 |
| 备份一直等待 | 检查 Worker 心跳、`backups` 目录权限、磁盘空间；清理陈旧记录的 Worker 对账会处理终端任务 |
| 恢复 503 | 检查 50302 是否为维护模式；确认没有恢复在运行后重启 API。若响应含回滚错误，先看服务日志 |
| 恢复后 API Key 不可用 | 迁移 `data/keys/master.key` 或设置 `AQB_ENCRYPTION_KEY`；否则重新录入 Key |
| 备份文件不存在 | 先看备份状态；已完成但文件缺失会阻止下载。不要手工改备份目录 |
| OCR 失败 | 检查 `system/health` 的 OCR 诊断、`ocr.tesseract_cmd` 和 `ocr.languages` |
| 页面加载失败 | 使用页面上的“重新加载”；复制请求 ID，在 `data/logs/app.log` 搜索 `request_id=` |
| 公式只显示源文本 | 当前检出没有 KaTeX 本地资源；这是已记录限制，页面不引用 CDN |

请求 ID 同时出现在错误响应体和 `X-Request-ID`；日志按 5 MB、5 个备份轮转。维护期间 `Retry-After` 表示稍后重试，不要自动重放恢复请求。

## 8. 当前限制与目标环境验收

本环境已用本地假 OpenAI-compatible 服务、真实 OCR 和本机 Chrome 完成协议/浏览器验证。正式交付前仍需在目标环境复核：

- 真实外部 AI 的协议、鉴权、限流和模型能力差异；
- 目标局域网第二台设备、防火墙和网段策略；
- 目标机器上的 Tesseract 路径/语言包；
- 断网环境中的全部静态资源；
- 真实数据规模下的备份耗时、空间和恢复时长。

当前检出没有 ECharts 本地发行包，统计图使用原生 SVG；没有 KaTeX 本地资源时公式以源文本显示。两者均不伪造、不引用 CDN。

## 9. 开发验证

```powershell
# 后端全量测试
.\.venv\Scripts\python.exe -m pytest backend/tests -q

# 浏览器冒烟（需先启动 API/Worker 和带 CDP 端口的 Chrome）
$env:AQB_BASE_URL = "http://127.0.0.1:8125"
$env:AQB_CDP_PORT = "7777"
$env:AQB_SCREENSHOT_DIR = "docs/screenshots"
node scripts/phase6-browser-smoke.mjs
```

浏览器脚本会修改保留设置、创建备份并恢复，**只能指向隔离数据目录**。它覆盖设置页无未保存项、设置保存、备份任务完成、恢复二次确认、`pre_restore`、390px 视口 15 个导航路由无横向溢出和控制台 0 错误。

OpenAPI 离线导出：

```powershell
.\.venv\Scripts\python.exe scripts\export-openapi.py
```

脚本在临时数据目录构建应用，不启动服务器、不读写业务库，输出 `docs/openapi.json`。

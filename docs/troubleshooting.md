# 故障排查

## 启动与访问

| 现象 | 检查与处理 |
|---|---|
| `No module named app` | 在 `backend/` 目录用 `.venv` 的 Python 运行 `python -m app.run`，或使用 `scripts/start.*`。 |
| 服务启动但其他设备访问失败 | 检查 `AQB_HOST`（`auto` 或目标网卡）、监听地址和目标端口；允许 Windows/Linux 防火墙入站；检查 `security.allowed_cidrs`。 |
| 健康状态 degraded | 查看 `/api/v1/system/health` 的 worker heartbeat、OCR、storage、migrations 检查项；确认 Worker 已启动。 |
| 迁移失败 | 停止服务，在 `backend/` 执行 `python -m alembic -c alembic.ini upgrade head`；检查数据库文件权限和 SQLite 锁。 |
| 端口被占用 | 检查 LISTENING 进程，换 `AQB_PORT` 或用 `--port`；不要启动第二个 API 指向同一数据目录。 |
| 浏览器只显示源文本公式 | 当前检出没有 KaTeX 本地资源；这是已记录限制，不引用 CDN。 |

## AI 与 OCR

- 服务商连通性失败：检查 Base URL、API Key、网络和模型名；在 `/ai` 重新探测。
- AI 用途未绑定：在 `/ai` 绑定对应用途；未绑定的主观题提交不会伪造评分。
- OCR 失败：在 `/settings` 检查 `ocr.tesseract_cmd`、`ocr.languages` 与 `/api/v1/system/health` 的 OCR 诊断；默认应使用 `tesserocr` 内置引擎。
- 真实外部模型差异：本环境只用本地假 OpenAI-compatible 服务验证协议和工作流；真实模型仍需在目标环境验收。
- 图片识别/判分：优先使用用户处理后的图片；无当前评分时检查任务日志和绑定，不要重复创建识别任务。

## 备份与恢复

| 现象 | 处理 |
|---|---|
| 备份一直等待 | 看 health 的 worker heartbeat；Worker 未运行则启动它；检查 `backups` 目录是否可写和磁盘空间。 |
| 备份失败 | 备份详情有 `error_message`，任务日志有请求上下文；常见原因：数据目录权限、SQLite 被占用、磁盘不足。 |
| 提示“恢复维护中”或 503/50302 | 说明有恢复正在执行或遗留了 `maintenance.json`。**先确认没有恢复在运行**，再重启 API；启动时会清理遗留标记。 |
| 恢复 503 并提示已回滚 | 查看响应和日志中的错误；数据应已回到 pre_restore。可重试；不要手工改数据库。 |
| 恢复后 API Key 不可用 | 备份不含主密钥。检查是否迁移了 `data/keys/master.key` 或 `AQB_ENCRYPTION_KEY`；否则重新录入 Key。 |
| 备份文件被占用或版本不匹配 | 停止恢复期间不要删除备份；未来 Schema 的备份会被拒绝；使用当前应用能迁移的旧版本备份。 |
| 自动备份未触发 | 确认 `backup.auto_enabled=true`、Worker 运行、没有 pending/running 的备份；恢复后不会在原库保留“恢复完成后新建”的旧备份策略。 |
| 维护期间写请求失败 | 这是预期保护：写入请求返回 503 / 50302。等待恢复完成后重新加载页面。 |

## 任务与请求 ID

- 任何 API 错误响应都有 `request_id`，同时出现在 `X-Request-ID` 响应头；页面错误提示也显示它。
- 在 `data/logs/app.log` 搜索该 `request_id`，可定位服务端日志；日志按 5 MB、5 个备份轮转。
- 任务失败查看 `background_tasks.error_code` / `error_message` 和 `/api/v1/tasks/{id}/logs`；不要只根据前端提示猜测原因。
- 任务重试不会突破既有确认门禁、当前评分或历史版本保护。

## 前端与离线

- 页面 404 是路由不存在，不是 API 404；API 404 会返回统一 JSON 错误。
- 页面加载失败时点击“重新加载”；“复制请求 ID”用于反馈问题。
- 所有 CSS/JS/字体应来自 `/css`、`/js`、`/assets`。若浏览器请求外网，检查是否误引入了 CDN 或外部字体。
- 390px 移动端已做壳层横向导航和表单单列；若出现横向溢出，记录具体路由、窗口宽度和截图再修复。

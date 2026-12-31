# 阶段完成报告

**阶段名称：** 阶段六：完善、备份、测试与交付

**完成状态：** 设置页、备份/恢复、维护模式、错误提示、响应式审计和交付文档均已实现；自动化测试、迁移检查和真实浏览器验证已完成。**独立审查已完成，2 项 Critical 和 8 项 Important 已修复并回归；当前在 `phase-6-polish-backup-delivery` 分支等待用户验收，尚未合并到 `main`**。本环境仍以本地假 OpenAI-compatible 服务完成 AI 流程验证；真实外部模型、目标局域网第二台设备和目标机器的离线资源验收仍需在正式环境复核。

**本阶段完成内容：**

- **系统设置页**：`/settings` 按 category 分组渲染既有白名单设置项，支持布尔、数字、文本和 JSON 对象/数组；只保存发生变化的键，JSON 格式错误阻止保存并显示字段错误，保存失败显示后端校验错误与请求 ID。导航加入设置（14）。
- **备份**：`backup_service` 使用 SQLite 在线 `backup` API 生成一致快照；zip 包含 `database.sqlite3`、`manifest.json` 和可选 `uploads/`；清单含应用版本、Schema 版本、创建时间、数据库/上传文件 SHA-256 和是否包含上传文件；zip 自身 SHA 回写记录。备份后台任务、列表、详情、下载和删除（审计保留）、自动调度（Worker 约每 60 秒检查）、保留数量清理全部接入。
- **恢复**：同步 `POST /backups/{id}/restore`，必须 `confirm=true`；先校验 SHA、zip、manifest、数据库完整性、必要业务表、Schema 兼容和上传文件声明；进入维护模式，等待运行中的任务，自动创建 `pre_restore` 安全备份，替换数据库/可选上传目录，执行 Alembic 迁移，重建统计缓存并更新恢复次数/时间。替换后失败回滚到 `pre_restore` 并清理维护标记。
- **维护模式**：`data/maintenance.json` 跨 API/Worker 进程生效；非安全 HTTP 方法返回 503/50302，Worker 不领取新任务并释放连接；API 启动清理遗留标记。维护期间恢复请求也不会并发放行。
- **备份页面**：`/backups` 支持创建（含上传文件、备注）、状态轮询、下载、删除、恢复前勾选确认 + 浏览器二次确认、恢复成功后重载页面；显示保留策略、自动备份状态、当前占用和真实列表。导航加入备份（15）。
- **错误与日志**：全局 fallback 增加“重新加载”和“复制请求 ID”；503 维护响应带 `X-Request-ID`/请求 ID；日志轮转（5 MB × 5）由测试固定；任务失败错误码/日志沿用既有真实任务接口。
- **响应式/离线**：Chrome 在 1440px 和 390px 下审计全部 15 个导航路由，无横向溢出；设置/备份页面单列适配；前端 shell 不引用外网资源，统计继续使用本地原生 SVG。
- **交付文档**：新增 `docs/deployment.md`、`docs/user-guide.md`、`docs/troubleshooting.md`、`docs/api.md`、`docs/openapi.json` 与 `scripts/export-openapi.py`；更新 README、实施计划、数据库/API/前端文档。
- **测试**：新增 `test_backups.py`、`test_restore.py`、`test_phase6_frontend_static.py` 并扩充信封/日志测试；独立审查修复后全量 **323 passed**。覆盖备份清单/快照/上传文件/密钥与日志排除、自动备份与去重/并发、保留清理与 pre_restore 豁免、下载删除、损坏包/未来 Schema/DB 与 manifest 版本一致性、维护独占锁/写入与 Worker 领取阻断、恢复成功/回滚/pre_restore、上传替换失败回滚、确认门禁、设置/备份页面静态、错误 fallback、日志轮转和浏览器 smoke 脚本。
- **运行时修正**：浏览器验证发现设置页布尔项草稿返回裸布尔值导致加载即显示 5 项未保存；修复为 `{value: Boolean(raw)}` 后确认无未保存状态，测试仍通过。

**迁移与数据库：**

- 未新增表、未新增迁移；继续使用 31 张业务表 + `alembic_version`。备份记录和任务复用既有 `backup_records`/`background_tasks`，维护模式为数据目录运行时锁文件。
- 迁移复核已执行：临时目录 `alembic upgrade head`、`alembic check`、`alembic current` 通过，`initial_schema (head)`，共 32 张表（31 业务表 + `alembic_version`）。

**真实浏览器验证：**

- Chrome 159 headless，应用 `127.0.0.1:8125`，隔离数据目录 `.test-tmp/phase6-smoke/data`，真实 Worker，本机 `scripts/export-openapi.py` 离线导出。
- 最终浏览器 smoke（`scripts/phase6-browser-smoke.mjs`）：设置页加载无未保存项，修改 `backup.retention_count` 保存；`/backups` 创建含上传文件备份、显示完成和备注；恢复（勾选确认 + 浏览器最终确认）后显示恢复完成和 pre_restore 记录并重新加载；15 个路由在 390px 下无横向溢出；控制台错误 0。
- 浏览器冒烟脚本已提交，运行方式见 README；它需要已启动的 API/Worker、Chrome CDP 端口和隔离数据目录。

**已知限制与外部验收项：**

- 当前检出没有 ECharts 本地发行包，统计图使用原生 SVG；没有 KaTeX 本地资源时公式以源文本显示。两者不伪造、不引入 CDN。
- 真实外部 AI 服务商协议/鉴权/能力差异、真实 OCR 目标机路径、目标局域网第二台设备和断网环境仍需在目标环境复核。
- 恢复使用数据库文件替换；Windows 上 Worker 需要释放连接（已实现维护时 dispose 和 6 秒重试）。API 在恢复中崩溃后需重启 API 清理遗留维护标记，重启前先确认数据目录状态。
- 无账号体系（C-11）；同一局域网共享学习域。阶段六未引入用户管理。
- 备份不包含主密钥；跨机器恢复前必须迁移 `data/keys/master.key` 或 `AQB_ENCRYPTION_KEY`。
- 独立审查的 Minor 保留待后续处理：备份创建响应使用 `{task_id, backup}`（原规范表写 `{task_id, backup_id}`，将在文档中统一）；zip 异常/压缩炸弹/取消残留 zip 的进一步加固；备份页最多显示 100 条、缺少分页；部分文件行尾差异、计划勾选框和故障排查错字等文档清理。

**独立审查：**

- 审查范围 `5730936..5c7b873`，审查时全量 315 passed；审查结论 **No（需要修复）**，2 项 Critical、8 项 Important、4 项 Minor。
- 已修复的 Critical：
  1. 上传目录替换第二步失败时回滚标记未置位，可能丢失当前 uploads；现在旧 uploads 一旦移动即标记，回滚恢复旧目录或删除新目录，并加入上传替换故障注入测试。
  2. 维护模式仅是可覆盖的标记，并发恢复可互相清除标记，Worker claim 与恢复存在竞态；现在使用独占创建/owner token 的维护锁、仅 owner 可释放，Worker claim 回调在领取事务中复查，恢复在任务空闲后二次采样；新增独占/并发/Worker 阻断测试。
- 已修复的 Important：要求真实 Alembic 版本并校验 DB 与 manifest 一致（测试 fixture 写真实 `alembic_version`）；备份创建/自动调度/清理/删除改为 SQLite `BEGIN IMMEDIATE` 串行化，清理不再删除 pre_restore，损坏/缺失文件删除幂等，成功备份不因清理错误被标记失败；对账崩溃遗留的 pending/running 备份记录；设置页增加 `/system/health` 健康摘要、默认/已修改标识和安全设置二次确认；设置/备份页加载失败显示重试而非伪造空态；LAN HTTP 下请求 ID 复制使用 textarea/execCommand 回退并显示结果；补齐并发、故障注入、Schema 版本不一致、上传校验、pre_restore 保留、陈旧记录等回归测试，并提交可执行浏览器 smoke 脚本、重采未保存状态修正后的截图。
- 修复后全量 **323 passed**。未进行第二次 fresh review；审查中记录的 Minor 保留在下面的已知限制中。

**阶段六截图：**

![系统设置（深色）](../screenshots/phase6-settings-dark.png)

![系统设置（浅色）](../screenshots/phase6-settings-light.png)

![数据备份（深色）](../screenshots/phase6-backups-dark.png)

![数据备份（浅色）](../screenshots/phase6-backups-light.png)

![恢复二次确认（深色）](../screenshots/phase6-restore-confirm-dark.png)

![系统设置（390px）](../screenshots/phase6-settings-mobile.png)

![数据备份（390px）](../screenshots/phase6-backups-mobile.png)

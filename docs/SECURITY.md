# 安全说明

## 安全边界总览

- **本地优先**：默认只监听回环；桌面通过 Tauri Commands 访问 Rust，不启动 HTTP。LAN 访问必须显式开启并配置 Token，默认 fail-closed。
- **无账号体系**：没有多用户、RBAC、公网认证、TLS 终止或 API 审计账号；不要把服务器直接暴露到公网。
- **数据根单实例**：`data/.instance.lock` 防止桌面与服务器或两个服务器进程同时打开同一 SQLite；实例锁在 pending restore 与 Token 初始化之前获取。
- **写入门控**：`OperationGate` 保护 HTTP/Tauri 写操作、worker、备份、sweeper、worker reclaim 以及可能隐式写库的统计/导出下载 GET。备份/恢复使用 exclusive permit；恢复准备进入维护模式并返回 503 `maintenance`（恢复准备路由除外），Tauri 写命令返回 maintenance。纯读接口保持可用。
- **恢复安全**：恢复在 exclusive 静默窗口内创建 `pre_restore`、校验归档（路径/符号链接/未知或受保护区域/大小/条目/版本/数据库完整性与外键）、写 journal、staging；失败回滚，回滚失败保留 failed journal 阻断启动并提示恢复码；启动在实例锁内且打开 SQLite 前完成恢复。server 在恢复准备响应后自动优雅关闭，Tauri 窗口退出执行后台停止与 DB 关闭。
- **备份与密钥**：备份默认不包含 `secrets/master.key`，不包含 `secrets/`、日志、备份自身、导出/导入临时文件与索引；manifest 记录源 master.key 的 SHA-256 指纹（非密钥），用于恢复时判断是否需要重新录入 AI Key。备份归档**未加密**，请通过文件系统权限/受控介质保护。
- **AI Key**：API Key 使用 `secrets/master.key` 的 ChaCha20-Poly1305 加密存于数据库；HTTP/Tauri/Web 只返回 `has_api_key` 与末 4 位提示，不返回明文/密文/Authorization；日志/任务结果不包含 Key 或 prompt 全文。
- **日志脱敏**：服务器日志不记录数据根/数据库路径或密钥；安全日志只记录事件、peer、方法、路径、request_id、原因，不记录 Authorization/Token/请求体；导入导出行错误不泄露文件系统路径。

## LAN 访问控制

启用：`--lan`/`AQB_NEXT_LAN_ENABLED=true`，非回环绑定需 Token。Token 为每实例 256 位随机值：

- 文件管理：`<data-root>/secrets/lan.token`（文件 0600、目录 0700），启动时生成或加载；
- 环境/CLI 显式 Token：`AQB_NEXT_LAN_TOKEN`/`--lan-token`，固定且不可轮换（避免重启后旧环境值复活）；
- 文件管理 Token 可在本机通过 `POST /api/v1/security/lan/token/rotate` 轮换，旧值立即失效并写入新文件；查看/状态/轮换接口仅允许回环 peer 且本地管理路径额外要求回环 Host；
- Token 不出现在响应（查看接口仅在本机主动返回）、日志或错误中；安全日志不记录 Token。

请求校验顺序（`crates/aqb-api/src/security.rs`）：

1. 请求 ID；非回环且 LAN 未启用 → 403；非回环不在 CIDR → 403；非回环访问本地管理接口 → 403。
2. 回环请求校验 Host：仅允许 `localhost`、回环 IP 或显式 allowed-origin host；本地管理路径额外要求回环 Host，防止 DNS rebinding 读取 Token（伪造 `Host: attacker.example` + 匹配 Origin 被 403 且不泄露 Token）。
3. `Origin` 存在时必须在显式 allowlist 或与可信 Host 同源；不匹配 403；`OPTIONS` 预检返回 CORS 头。
4. 非回环 API 请求：匹配 Bearer Token（常量时间比较）；缺失/错误 401。公开静态资源（非 `/api` 的 GET/HEAD）可加载以支持 LAN 浏览器引导，但 API/下载/管理接口仍需 Token。
5. 每 peer 固定窗口限流（上传配额更严格）；429 带 `Retry-After`。
6. body 大小限制：附件/默认 64 MiB、文档上传 200 MiB；超限 413；恢复/上传/解压内部另有条目/大小上限。
7. 维护模式写拒绝；共享 gate 获取失败返回 503 `maintenance`；随后进入路由。

## 静态 Web 与浏览器边界

- 服务器可选托管 `web/` SPA，带 CSP（`default-src 'self'` 等）、`X-Content-Type-Options: nosniff`、`X-Frame-Options`、`Referrer-Policy`；敏感路径（`/secrets`、`/data` 等）直接 404。
- 前端不引用外部 CDN；字体/图标/CSS/JS 本地打包。浏览器仅在 localStorage 保存用户主动填写的 LAN Token。
- 没有 TLS：LAN 模式下 Token 以 HTTP 传输，仅适合受信任私网；如需公网/不可信网络请置于 TLS 反向代理/隧道并自行评估。

## 备份/恢复安全

- 归档/目录限制：拒绝绝对路径、`..`、符号链接、未知/受保护区域；校验数据库 SHA-256、大小、压缩条目上限；未来 schema 拒绝；旧 v1 manifest 兼容。
- 恢复不会替换/覆盖当前 `secrets/master.key`；不同/缺失指纹或旧归档含 AI 密文时返回 `ai_keys_require_reentry`。
- 恢复准备超时返回 409 且不创建 `pre_restore`，并清理临时维护状态；排队/运行中任务协作取消，超时上限默认 30 秒（`BackupService::with_restore_quiet_timeout` 可调）。
- 备份/恢复相关限制见 [BACKUP_RESTORE.md](BACKUP_RESTORE.md)（如 pending 导入取消文件清理依赖启动对账）。

## 操作建议

- 不要把 `--host 0.0.0.0` 与公网暴露、弱 Token 或空 Origin allowlist 组合使用；如使用显式 Token，按密钥管理流程定期更换并重启。
- 保护 `<data-root>/secrets/master.key`（0600）与备份归档；丢失 master.key 后既有 AI Key 密文不可解密，且备份不含该文件。
- 恢复/升级前创建备份并确认 `logs/restore.jsonl`、`pre_restore` 归档仍存在；不要手工编辑 journal。
- 仅在受控机器上运行文档解析/AI 服务；外部引擎缺失时不要假设 OCR 可用。

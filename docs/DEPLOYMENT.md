# 部署与便携发布

## 交付物与目标平台

| 平台 | 产物 | 构建方式 | 本机实测 |
| --- | --- | --- | --- |
| Linux x86_64 | `dist/aqb-next-linux-x86_64.tar.gz` + `dist/SHA256SUMS` | `release/build-linux-portable.sh` | 是（本仓库验证） |
| Windows x64 | `dist/aqb-next-windows-x64.zip` | CI workflow + `release/build-windows-portable.ps1`（Task 14） | 否，仅 CI/脚本，未在 Windows 实机运行 |
| macOS | 不提供 | — | 不纳入本轮 |

不制作 Linux/Windows 安装器（MSI/NSIS/Inno/deb/rpm），不签名，不自动更新。旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 不参与新构建，也不归档或删除。

## Linux 便携构建

前置：Rust 1.94+（本机 1.101 验证）、Node 24、pnpm 12.23.0、Tauri 2 Linux 依赖（webkit2gtk、GTK 等，按 Tauri 文档安装），可选 Poppler/Tesseract。

Linux 便携包**运行时**要求（不随包复制系统库）：glibc ≥ 2.34（Ubuntu 22.04+/Debian 12+ 一类环境；实测环境为本工作区容器 Linux）、WebKitGTK 4.1（`libwebkit2gtk-4.1-0`）、GTK 3（`libgtk-3-0`）、libsoup 3、JavaScriptCoreGTK 4.1、libayatana-appindicator3（桌面）；Poppler/Tesseract 为可选文档/OCR 依赖。纯服务器模式不需要 GTK/WebKit，只需 glibc 与基础运行库。

```bash
./release/build-linux-portable.sh
```

脚本执行：

1. `pnpm --dir apps/web build` 生成前端。
2. `cargo build --release -p aqb-server`。
3. `pnpm --dir apps/desktop exec tauri build --no-bundle`（内嵌前端，不生成安装包）。
4. 组装 `dist/aqb-next-linux-x86_64/` 并生成 `.tar.gz` 与 `SHA256SUMS`。

便携包顶层内容：

```text
aqb-next-linux-x86_64/
├── aqb-desktop             # Tauri 桌面（前端内嵌）
├── aqb-server              # Axum 服务器
├── web/                    # 服务器静态 SPA 资源
├── run-server.sh           # 启动服务器 + --web-dir web
├── run-desktop.sh          # 启动桌面
├── portable.flag           # 启用便携数据模式
├── licenses/               # 许可证/第三方清单
└── README.txt
```

校验与真实解包验证：

```bash
(cd dist && sha256sum -c SHA256SUMS)
./release/verify-portable.sh
```

`verify-portable.sh` 解包到临时目录，执行便携模式服务器核心 HTTP 流程、备份/恢复/自动关闭/重启验证、默认数据根隔离验证、Xvfb 桌面启动/截图/优雅退出，并检查 SQLite 完整性与外键。Linux 截图输出到 `docs/screenshots/phase7-desktop-portable.png` 与 `phase7-desktop-settings.png`。

## 数据根解析（桌面与服务器独立）

优先级（`crates/aqb-infrastructure/src/portable.rs`）：

1. 显式路径：服务器 `--data-dir`；测试/嵌入方显式参数。
2. 环境变量 `AQB_NEXT_DATA_DIR`（桌面与服务器均支持）。
3. 可执行文件同目录存在 `portable.flag`：
   - 桌面：`<exe_dir>/aqb-data/desktop`
   - 服务器：`<exe_dir>/aqb-data/server`
4. 平台默认：
   - 服务器：Linux `$XDG_DATA_HOME/aqb-next` 或 `~/.local/share/aqb-next`；Windows `%APPDATA%/aqb-next` 方向（以 `directories` 解析为准）。
   - 桌面：Tauri `app_data_dir()`（标识 `com.aqb.next`）。

桌面与服务器永远是**各自独立**的数据库与数据目录；同一数据根由 `data/.instance.lock` 单实例锁保护，第二进程启动会失败而不是并发打开 SQLite。

便携桌面的 WebView 运行状态也保存在便携目录：启动 Tauri 前通过运行时 `AppDirectoriesOverride` 将 `local_data`/`config`/`cache`/`log` 映射到 `aqb-data/desktop` 的 `webview/`、`config/`、`cache/`、`logs/` 子目录（Tauri 在 Windows/Linux 上用 `app_local_data_dir` 作为 WebView 数据目录；Linux 已实测无平台默认目录写入；Windows 使用同一代码路径但本机未实测）；数据库/设置等仍由便携数据根解析控制。不将广泛的 `data` 目录映射到含 `secrets/` 的便携根。如果显式设置了非空 `AQB_NEXT_DATA_DIR`，不执行此便携重定向。

便携包自带 `portable.flag`，因此默认运行在便携模式；删除该文件即改用平台默认数据根。删除便携文件夹会删除其中的 `aqb-data/`（请自行备份），不会删除平台默认数据；反之之前使用默认数据模式的数据不会因删除便携包而丢失。

升级：替换 `aqb-desktop`/`aqb-server`/`web/`，保留 `aqb-data/`；备份兼容旧版 v1 manifest，恢复前自动生成 `pre_restore` 备份。

## 服务器运行

```bash
./run-server.sh                         # 默认 127.0.0.1:8787，托管 ./web
./run-server.sh --lan --host 0.0.0.0    # LAN 模式，需 Token；便携模式生成 ./aqb-data/server/secrets/lan.token
./run-server.sh --data-dir /path/to/root --port 9000
```

常用参数/环境变量：

| 配置 | CLI | 环境变量 | 默认 |
| --- | --- | --- | --- |
| 绑定地址 | `--host` | `AQB_NEXT_HOST` | `127.0.0.1` |
| 端口 | `--port` | `AQB_NEXT_PORT` | `8787` |
| 数据根 | `--data-dir` | `AQB_NEXT_DATA_DIR` | 见上一节 |
| LAN | `--lan` | `AQB_NEXT_LAN_ENABLED` | `false` |
| LAN Token | `--lan-token` | `AQB_NEXT_LAN_TOKEN` | 文件 `secrets/lan.token` 自动生成 |
| 允许 Origin | `--allowed-origin` | `AQB_NEXT_ALLOWED_ORIGINS` | 空（仅同源） |
| LAN CIDR | `--lan-cidr` | `AQB_NEXT_LAN_CIDRS` | 回环+私网+fc00::/7 |
| 限流 | `--rate-limit` | `AQB_NEXT_RATE_LIMIT_PER_MINUTE` | `300` |
| 静态 Web | `--web-dir` | `AQB_NEXT_WEB_DIR` | 无（只提供 API） |

默认只允许回环；非回环必须显式启用 LAN 并提供 Token。环境/CLI 显式 Token 固定不可轮换；文件 Token 可在本机管理接口轮换。恢复准备成功后服务器会在响应后自动优雅关闭以完成重启式恢复。

## 桌面运行

Linux：

```bash
./run-desktop.sh
```

桌面不启动 localhost HTTP，直接经 Tauri Commands 调用共享 Application；数据根见上一节。窗口关闭时停止 worker/sweeper/backup scheduler 并关闭 SQLite。

开发/源码运行：

```bash
pnpm --dir apps/desktop dev          # 需要 Vite dev server
pnpm --dir apps/desktop exec tauri build --debug --no-bundle
```

注意：debug 二进制若被普通 `cargo test/clippy` 覆盖可能回到 devUrl 模式；需要内嵌前端时重新执行 `tauri build --debug --no-bundle`。发布包应使用 release 构建。

## LAN 部署与访问

1. 在服务器本机启动 `./run-server.sh --lan --host 0.0.0.0`。
2. 读取 `<data-root>/secrets/lan.token`（权限 0600）。
3. 浏览器打开 `http://<lan-ip>:8787/`（静态资源可公开加载），在“设置 → LAN 访问控制”保存 Token；之后的 `/api` 请求附带 Bearer Token。
4. 需要跨 Origin 时通过 `--allowed-origin http://host:port` 显式配置；支持 OPTIONS 预检与 `Access-Control-Allow-Origin`。
5. Token 轮换后旧 Token 立即失效；所有 LAN 客户端需保存新 Token。管理接口（状态/查看/轮换）仅本机可访问。

生产建议：只在内网/私网使用，配合防火墙/CIDR；不要直接暴露到公网；本版本没有 TLS、用户账号/RBAC 或配对码。

## 诊断与升级

- `GET /api/v1/health`：SQLite 与版本状态；`GET /api/v1/info`：应用名/版本。
- `GET /api/v1/openapi.json`：完整 API 契约。
- 数据库位于 `<data-root>/data/aqb.db`；恢复历史/安全日志在 `<data-root>/logs/`。
- 升级后首次启动自动执行嵌入迁移；先创建备份并保留 `secrets/master.key`（备份不包含它）。

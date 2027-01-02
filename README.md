<p align="center">
  <img src="docs/logo.png" width="96" height="96" alt="AQB Next logo" />
</p>

<h1 align="center">AQB Next</h1>

<p align="center">本地优先的 AI 题库与学习系统 · Rust + Axum + Tauri 2 + React</p>

## 项目介绍

AQB Next 是一个单机/私有局域网运行的题库与学习系统，桌面端与服务器共享同一套 Rust Application 和 SQLite 数据模型：

- **题库与资料**：题库、分类、知识点、标签、7 种题型、版本历史与来源；PDF/Office/图片解析、OCR 与 AI 知识点提取/出题/人工审核。
- **学习闭环**：八种练习模式、图片作答与识别、规则/AI 评分与人工确认、错题、收藏、SM-2 复习、组卷考试、统计与设置审计。
- **系统能力**：统一设置与白名单校验、设置审计、异步导入导出、任务队列与 SSE 事件流、备份/恢复（重启式状态机与失败回滚）、OpenAPI 与类型同步。
- **双入口**：Tauri 桌面通过 Commands 调用共享 Application；Axum 服务器提供 `/api/v1` 与静态 Web SPA，支持显式开启的 LAN Token/CIDR/Origin/限流。
- **本地优先**：数据、文件、备份与密钥都在本机；核心功能离线可用，AI 通过 OpenAI-compatible 服务接入。

## 功能截图

### 总览与设置

![总览](docs/screenshots/phase7-desktop-portable.png)

![设置与统一配置](docs/screenshots/phase7-desktop-settings.png)

![统一设置与审计](docs/screenshots/phase6-settings-unified.png)

![LAN 访问控制](docs/screenshots/phase6-settings-lan.png)

### 内容、资料与 AI

![资料管理](docs/screenshots/phase4-documents.png)

![AI 题目生成](docs/screenshots/phase4-generate.png)

![AI 服务商](docs/screenshots/phase5-ai-providers.png)

### 练习、阅卷与复习

![练习中心](docs/screenshots/phase5-practice.png)

![阅卷确认](docs/screenshots/phase5-grading.png)

![间隔复习](docs/screenshots/phase5-reviews.png)

### 考试与统计

![模拟考试](docs/screenshots/phase5-exams.png)

![学习统计](docs/screenshots/phase5-statistics.png)

### 任务与备份

![任务列表](docs/screenshots/phase6-jobs.png)

![备份管理](docs/screenshots/phase6-backups.png)

## 部署方式

### 环境要求

- Rust 1.94+（本机以 Rust 1.101 验证）、Node 24、pnpm 12.23.0
- Linux 桌面运行时：glibc ≥ 2.34、WebKitGTK 4.1、GTK3、libsoup3、JavaScriptCoreGTK 4.1
- 可选文档/OCR 引擎：Poppler（`poppler-utils`）与 Tesseract（含所需语言包）；DOCX/PPTX/XLSX 为 Rust 内置解析
- Windows 便携包需 WebView2 Runtime 与 VC++ Runtime（由 Windows CI/脚本构建，未在 Linux 本机实测）

### 从源码运行

```bash
pnpm install --frozen-lockfile

# Web 开发（Vite 代理 /api 到 http://127.0.0.1:8787）
pnpm --dir apps/web dev

# 桌面开发
pnpm --dir apps/desktop dev

# 服务器（构建前端后托管静态 Web）
pnpm --dir apps/web build
cargo run -p aqb-server -- --port 8787 --web-dir apps/web/dist
```

服务器默认仅监听 `127.0.0.1:8787`；桌面端只通过 Tauri Commands 调用本地 Application，不启动 localhost HTTP。LAN 模式需显式启用（`--lan` 或 `AQB_NEXT_LAN_ENABLED=true`）并配置/生成 Token。

### 便携版构建

Linux（本机实测，产出 `dist/aqb-next-linux-x86_64.tar.gz` 与 `SHA256SUMS`）：

```bash
./release/build-linux-portable.sh
./release/verify-portable.sh
```

Windows（在 Windows 或 CI 运行）：

```powershell
pnpm install --frozen-lockfile
./release/build-windows-portable.ps1
```

便携包内含 `aqb-desktop`/`AQB Next.exe`、`aqb-server`、`web/`、启动脚本、`portable.flag`、`docs/`、`licenses/`。默认数据根为包内 `aqb-data/{desktop,server}`；删除 `portable.flag` 或设置 `AQB_NEXT_DATA_DIR`/`--data-dir` 可切换；备份恢复、离线引擎、安全边界与故障排查见：

- [部署与便携运行](docs/DEPLOYMENT.md)
- [用户指南](docs/USER_GUIDE.md)
- [离线使用与原生引擎](docs/OFFLINE.md)
- [安全说明](docs/SECURITY.md)
- [备份与恢复](docs/BACKUP_RESTORE.md)
- [发布说明](docs/RELEASE.md)
- API 契约：[docs/openapi-next.json](docs/openapi-next.json)；运行时 `GET /api/v1/openapi.json`

# AQB Next

AQB Next 的 Rust + React 重构骨架。旧项目（`backend/`、`frontend/`、`desktop/`、`packaging/`）原样保留，继续作为 Phase 0 审计和业务参考；本文件只描述新骨架。

## Phase 1 已完成

- Cargo Workspace：`crates/aqb-{domain,application,infrastructure,api,ai,document,jobs,security,common}`。
- 共享 Application 契约：应用信息、健康状态、统一错误码。
- Axum 服务器：`GET /api/v1/health`、`GET /api/v1/info`、统一成功/错误封装、请求 ID、优雅关闭。
- Tauri 2 桌面壳：`app_info`、`health` Commands；桌面不启动 localhost HTTP。
- React 19 + TypeScript + Vite 8 + Tailwind CSS 4 + shadcn/ui Base Nova。
- Inset 浮动侧栏、移动端 Drawer、浅色/深色主题、真实健康/应用信息 Dashboard。
- 统一客户端接口：`HttpAqbClient` / `TauriAqbClient`。
- Web 端 ESLint、TypeScript、Vitest 与构建；Rust fmt/clippy/test。
- GitHub Actions 质量工作流（`.github/workflows/ci.yml`）。

Phase 1 的 Dashboard 与 Settings 是唯一可访问页面；其余目标模块在导航中明确标记为“未实现”，等待 Phase 2–6。没有业务数据库、迁移、OCR/AI、练习/阅卷/考试等实现。

## 目录

```text
apps/
  server/            Axum 服务器入口
  desktop/           Tauri 2 桌面入口
  web/               React 前端
crates/
  aqb-common/        跨层共享 DTO/错误码
  aqb-domain/        领域层（Phase 2 起）
  aqb-application/   应用用例与 Application
  aqb-infrastructure/配置/存储适配（当前仅配置）
  aqb-api/           Axum 路由与 DTO
  aqb-security/      绑定策略（当前仅回环校验）
  aqb-ai/            AI 适配（Phase 4）
  aqb-document/      文档解析（Phase 4）
  aqb-jobs/          持久化任务（Phase 2/4）
```

## 运行

### 服务器

```bash
cargo run -p aqb-server -- --port 8787
```

默认配置：

- `AQB_NEXT_HOST=127.0.0.1`
- `AQB_NEXT_PORT=8787`
- `AQB_NEXT_DATA_DIR` 默认是平台数据目录下的 `aqb-next/`（Phase 2 起实际使用）

第一阶段只允许回环绑定。显式指定非回环地址（例如 `--host 0.0.0.0`）会被拒绝；LAN 模式与 Token/配对将在 Phase 6 一起实现，不会在骨架阶段暴露局域网。

可验证：

```bash
curl -sS http://127.0.0.1:8787/api/v1/health
curl -sS http://127.0.0.1:8787/api/v1/info
```

### Web

```bash
pnpm install --frozen-lockfile
pnpm --dir apps/web dev
```

浏览器访问 `http://127.0.0.1:5173`。Vite 将 `/api` 代理到 `http://127.0.0.1:8787`。

### 桌面

```bash
pnpm --dir apps/desktop dev
```

桌面端通过 Tauri Commands 调用 Rust 共享 `Application`，不启动 localhost HTTP。生产构建：

```bash
pnpm --dir apps/desktop build
```

### 新实例数据隔离

- 新实例只读取 `AQB_NEXT_*` 配置，不读取旧项目的 `AQB_*`、旧 `.env` 或旧 `data/`。
- 当前 Phase 1 尚未打开 SQLite；Phase 2 的新数据库、上传、备份、密钥将放在独立数据目录。
- 不迁移旧数据库；旧数据目录不应被新实例打开。

## 验证

```bash
pnpm install --frozen-lockfile
pnpm lint
pnpm typecheck
pnpm test
pnpm build

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 当前安全边界

- 服务器默认监听回环，非回环被拒绝。
- 没有用户账号；Phase 6 前没有 LAN 访问令牌/配对。
- Tauri 桌面通过 Commands 访问 Rust，不依赖本机 HTTP。
- 新前端不引入 CDN；字体、图标、Base Nova 组件与 CSS 均随构建产物本地打包。

## 后续阶段

Phase 2：SQLite + SQLx、新 Schema、持久化任务、文件/密钥存储与备份基础。

Phase 3：题库、分类、知识点、题目、版本与审核。

Phase 4：文档解析/OCR、AI Provider、知识提取与题目生成。

Phase 5：练习、图片作答、阅卷、错题、复习、考试与统计。

Phase 6：双入口完整集成、OpenAPI/SSE、LAN Token/配对与统一客户端。

Phase 7：三平台打包、离线资源、安装/升级/备份恢复验证。

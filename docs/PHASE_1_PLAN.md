# AQB Phase 1 实施计划：工程骨架

> Inline execution plan. 目标：建立可编译、可启动、可测试的 Rust + React/Vite + Axum + Tauri 2 双入口骨架，不实现业务模块，不删除旧项目代码。

## Global Constraints

- 旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 不删除、不移动；Phase 1 不改写旧业务代码。
- 新代码放在 `crates/` 与 `apps/`；新前端在 `apps/web`，新桌面在 `apps/desktop`，新服务器在 `apps/server`。
- 默认监听 `127.0.0.1`；在 Phase 6 的 Token/配对实现之前，服务器拒绝非回环地址，防止骨架阶段暴露 LAN。
- Domain 不依赖 Axum/Tauri/SQLx；Handler/Command 不承载业务规则。
- 新实例不读取旧数据库、旧 `.env`、旧 `AQB_*` 配置或旧主密钥。
- 所有阶段结束命令必须真实执行；不能以“应该能过”替代验证。
- 不创建空业务模块来伪装实现；Phase 1 的端到端闭环是健康/信息接口在 Axum 与 Tauri 两种入口都通过共享 Application。
- 提交目标：在 `phase-1-scaffold` 分支上进行；不直接提交到 `main`。

## Task 1: Workspace, shared crates and Application contract

- 创建根 `Cargo.toml`、`rust-toolchain.toml`、`apps/server`、`apps/desktop` 占位成员及 `crates/aqb-{common,domain,application,infrastructure,api,ai,document,jobs,security}`。
- `aqb-common` 提供 `AppInfo`、`HealthReport`、`HealthStatus`、统一应用错误码类型；`aqb-application::Application` 提供 `new()`、`info()`、`health()`。
- `aqb-infrastructure::ServerConfig` 提供默认回环绑定、端口、独立数据目录、新配置命名空间 `AQB_NEXT_*`，拒绝非回环主机；`aqb-security::BindPolicy` 提供回环校验。
- 先写失败测试，再实现：
  - `cargo test -p aqb-application` 证明 `Application` 的 info/health 版本契约。
  - `cargo test -p aqb-security` 证明默认只允许回环。
  - `cargo test -p aqb-infrastructure` 证明默认配置、环境覆盖和非回环拒绝。
- 运行 `cargo fmt --all -- --check`、`cargo test -p aqb-common -p aqb-security -p aqb-infrastructure -p aqb-application`。
- 提交。

## Task 2: Axum API and server entrypoint

- 先写失败测试（`crates/aqb-api`）：
  - `GET /api/v1/health` 返回 `{code:0,message:"success",data:{status,version},request_id}`。
  - `GET /api/v1/info` 返回应用名称/版本。
  - 未知 API 路由返回 HTTP 404、`code:40401` 的统一错误封装。
  - 合法 `X-Request-ID` 被复用并同时出现在响应头与 body；缺失时生成 UUID。
- 实现 `ApiState`、统一成功/错误封装、请求 ID 中间件、健康/信息 Handler。
- 实现 `apps/server`：`clap` 参数、`AQB_NEXT_*` 配置、tracing 日志、`TcpListener` + `axum::serve`、优雅关闭；启动时只绑定回环。
- 先让 API 测试失败，再实现到绿；运行 `cargo test -p aqb-api -p aqb-server` 和 `cargo clippy`。
- 用已编译服务器实际启动并访问 `/api/v1/health`，记录结果；不存在非回环监听路径。
- 提交。

## Task 3: Tauri 2 desktop entrypoint

- 创建 `apps/desktop`（Cargo app + `src-tauri` + `package.json` + `tauri.conf.json` + capability）。
- 桌面只通过 Tauri Commands 调用共享 `Application`，不启动 localhost HTTP；`app_info`/`health` 命令返回与服务器一致的 DTO。
- 先写 `aqb-desktop` 命令适配层单元测试（调用共享 Application 的 info/health），再实现命令和 Tauri 注册。
- Tauri 前端产物路径指向 `apps/web/dist`；`beforeDevCommand`/`beforeBuildCommand` 调用 web 包。
- 生成最小图标并确认 `cargo check -p aqb-desktop` 通过。
- 若显示/系统库允许，在 Xvfb 下实际启动桌面二进制并确认进程保持运行；若平台限制，记录具体命令与错误，不能声称已启动。
- 提交。

## Task 4: React 19 + Vite + Base Nova + Inset shell

- 初始化 `apps/web`：React 19、TypeScript、Vite、Tailwind CSS 4、shadcn/ui Base Nova（`components.json` 的 `style: base-nova`）。
- 建立 Inset 布局、浮动侧栏、顶栏、主题系统、响应式移动 Drawer、本地资源约束。
- 统一客户端接口：`HttpAqbClient` 与 `TauriAqbClient` 实现同一 `AqbClient`；页面不直接 `fetch`/Tauri API。
- 先写失败测试：
  - HTTP 客户端成功解包 `{code:0,...}`；非 0/HTTP 错误抛出带 `code`/`request_id` 的错误。
  - Tauri 客户端把 `getHealth/getInfo` 映射到对应 invoke command。
  - 主题解析/切换的确定性（localStorage 与默认主题）。
- 实现 Dashboard/Settings 骨架只显示真实健康/应用信息；未实现模块在导航中标记为未实现，不伪装为可用功能。
- 运行 `pnpm lint`、`pnpm typecheck`、`pnpm test`、`pnpm build`。
- 独立启动 Vite 并用 HTTP 验证首页；提交。

## Task 5: CI, docs and Phase 1 verification

- 添加 GitHub Actions 质量工作流：Rust fmt/clippy/test + 前端 lint/typecheck/test/build；Linux job 安装 Tauri 系统依赖；先构建 web 再构建 Rust。
- 更新新项目运行文档，不覆盖旧项目 README 的历史内容；把新命令/默认回环/Phase 1 非目标写清楚。
- 执行完整验证：
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `pnpm install --frozen-lockfile`
  - `pnpm lint`
  - `pnpm typecheck`
  - `pnpm test`
  - `pnpm build`
  - `cargo test --workspace`
  - 启动 Axum 并请求健康接口
  - 验证 Vite 首页与构建产物
  - 根据环境验证 Tauri 启动/编译
- 写 `docs/PHASE_1_REPORT.md`，包含 AGENT_EXECUTION 第 18 节 10 项、实际命令结果、已知限制和 Phase 2 计划。
- 检查 git diff、TODO、未使用依赖、错误处理；提交。

---

## 验收

- React 独立运行。
- Tauri 可启动（或如实记录系统库/显示环境阻塞及已完成的编译验证）。
- Axum 可启动。
- 两种入口都通过共享 `Application` 创建应用上下文。
- 基础构建/测试通过。
- 旧项目文件保持原样；旧数据目录/new 数据目录不混用。

# AQB Phase 1 阶段报告

- 阶段名称：Phase 1 — 工程骨架
- 执行日期：2027-01-01
- 分支：`phase-1-scaffold`
- 阶段起点：`3d2b23d`（Phase 0 审计提交）
- 依据：`AGENT_EXECUTION.md` 第 14 节 Phase 1 / 第 18 节；[PHASE_1_PLAN.md](PHASE_1_PLAN.md)；[MIGRATION_PLAN.md](MIGRATION_PLAN.md)
- 当前状态：**Phase 1 实现与本地验证完成，等待用户确认；Phase 2 尚未开始**

---

## 1. 本阶段目标

按 `AGENT_EXECUTION.md:961-985` 建立可编译、可启动、可测试的新架构骨架，不实现业务模块、不删除旧项目：

1. 创建 Cargo Workspace 与全部基础 Crate。
2. 初始化 React 19 + TypeScript + Vite。
3. 初始化 shadcn/ui Base Nova 与 Tailwind CSS 4。
4. 建立 Inset Layout、主题系统、响应式布局。
5. 创建 Tauri 2 Desktop 与 Axum Server。
6. 实现统一 Application State。
7. 实现日志、配置、统一错误结构。
8. 保持旧代码、旧数据目录不被修改或混用。
9. 使 React、Tauri、Axum 均可启动，且桌面/服务器共用同一 Application。

本阶段不实现题库、资料、AI、练习、阅卷、考试、数据库 Migration 或任务队列业务。

---

## 2. 已完成任务

### 2.1 Rust Workspace 与基础 Crate

已创建：

- 根 `Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml`。
- `crates/aqb-common`：`AppInfo`、`HealthStatus`、`HealthReport`、`ErrorCode`、`AppError`；应用名与版本来自 workspace 包。
- `crates/aqb-application`：共享 `Application`，提供 `info()`、`health()`；不依赖 Axum/Tauri/SQLx。
- `crates/aqb-infrastructure`：`ServerConfig`，默认 `127.0.0.1:8787`、独立 `aqb-next` 数据目录、只读 `AQB_NEXT_*` 配置命名空间；拒绝非回环地址。
- `crates/aqb-security`：`BindPolicy` 默认仅允许 loopback；Phase 1 无 LAN 暴露入口。
- `crates/aqb-api`：Axum 路由、统一成功/错误 envelope、请求 ID 中间件、健康/信息 Handler。
- `crates/aqb-domain`、`aqb-ai`、`aqb-document`、`aqb-jobs`：按职责建立真实 crate 骨架；业务实现留待后续阶段，没有伪造业务 API。
- `apps/server`：Axum 服务器入口、CLI、tracing、默认回环绑定、优雅关闭。
- `apps/desktop/src-tauri`：Tauri 2 入口、`app_info`/`health` Commands、capability、图标与配置。

### 2.2 共享 Application 与双入口

- 服务器启动时创建 `Arc<Application>`，通过 `ApiState` 注入 Axum。
- Tauri 桌面通过 `DesktopState` 持有同一个 `Application` 类型，Commands 调用 `info_for`/`health_for`。
- 两个入口返回相同的 `AppInfo`/`HealthReport` DTO，使用 workspace 版本 `0.1.0`。
- 桌面不启动 localhost HTTP；浏览器模式通过 `/api/v1`，桌面模式通过 Tauri Commands。

### 2.3 Axum API

实现：

- `GET /api/v1/health`：`{code:0,message:"success",data:{status,version},request_id}`。
- `GET /api/v1/info`：应用名与版本。
- 未知路由：HTTP 404、`code:40401`、统一错误 envelope。
- 请求 ID：合法 UUID 复用到响应头和 body；缺失时生成 UUID。
- 统一错误结构与状态码映射基础。
- `cargo run -p aqb-server -- --port 8787` 可独立启动。

### 2.4 Tauri 2 桌面

- `tauri.conf.json` 标识 `com.aqb.next`，产品名 `AQB Next`，版本 `0.1.0`。
- `frontendDist` 指向 `apps/web/dist`。
- `beforeDevCommand` / `beforeBuildCommand` 调用 `apps/web` 的 pnpm 构建。
- `custom-protocol` feature 使构建产物加载内嵌前端，而不是依赖 devUrl；这是 Tauri 桌面可独立运行的必要配置。
- 生成 Windows/macOS/Linux 所需最小图标（由 `app-icon.svg` 生成）。
- 配置基础 CSP；未加入 opener 插件或任何本地 HTTP sidecar。
- 在 Xvfb + openbox + D-Bus 下以真实构建产物启动，窗口完成渲染并截屏（`docs/screenshots/phase1-desktop.png`，见第 6 节）。

### 2.5 React 前端

- `apps/web`：React 19、TypeScript、Vite 8、Tailwind CSS 4、shadcn/ui Base Nova。
- `components.json` 明确 `style: "base-nova"`、`iconLibrary: "lucide"`、`cssVariables: true`。
- 使用 `@fontsource-variable/geist` 本地打包字体；无 CDN/外链。
- 建立 Inset shell：浮动侧栏、独立主画布、顶栏、移动端 Sheet/Drawer 导航。
- 建立浅色/深色主题系统：`localStorage` 键 `aqb-next.theme`、`html.dark`、`data-theme`、`color-scheme`。
- 建立 `AqbClient` 统一接口：
  - `HttpAqbClient`：解包统一 API envelope，错误携带业务 code/request_id/status。
  - `TauriAqbClient`：映射 `health`/`app_info` Commands。
  - `createAqbClient()` 按 Tauri runtime 选择实现。
- 建立 Dashboard 与 Settings 骨架，只显示真实健康/应用信息和当前阶段边界。
- 18 个目标页面在导航中列出；未实现模块明确标记“未实现”，只可访问 Dashboard 和 Settings，避免伪装有功能。
- ESLint、TypeScript、Vitest、Vite build 均可用。

### 2.6 文档与 CI

- 新增 `NEXT_README.md`，说明新骨架命令、目录、安全边界、数据隔离与后续阶段；不覆盖旧 `README.md`。
- 新增 `.github/workflows/ci.yml`：Web lint/typecheck/test/build 在 Ubuntu 与 Windows 上矩阵执行；Rust job 安装 Tauri Linux 系统依赖、先构建前端，并执行 fmt/clippy/test 与 Tauri debug no-bundle 构建。
- 新增 `docs/PHASE_1_PLAN.md` 与 `docs/PHASE_1_REPORT.md`。
- 旧 `.github/workflows/build-windows-desktop.yml` 保留。

---

## 3. 新增文件

按目录列出（不逐项重复 Phase 1 每个 UI 组件）：

- 根：`Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml`、`package.json`、`pnpm-workspace.yaml`、`pnpm-lock.yaml`、`NEXT_README.md`
- Cargo crates：`crates/aqb-{common,application,infrastructure,api,security,domain,ai,document,jobs}`（各含 `Cargo.toml`、`src/lib.rs`；前五个含测试）
- 服务器：`apps/server/Cargo.toml`、`apps/server/src/main.rs`
- 桌面：`apps/desktop/package.json`、`apps/desktop/app-icon.svg`、`apps/desktop/src-tauri/{Cargo.toml,build.rs,tauri.conf.json,.gitignore}`、`capabilities/default.json`、`icons/*`、`src/{commands.rs,lib.rs,main.rs}`、`tests/commands_contract.rs`
- Web：`apps/web` 下的 Vite/TS/Tailwind/shadcn 配置、`index.html`、`src/app`、`src/components/{layout,ui}`、`src/features/{dashboard,settings,not-found}`、`src/lib/{api-contract,http-client,tauri-client,client,client-context,theme}.ts`、对应测试、`src/index.css`、`public/favicon.svg`
- CI：`.github/workflows/ci.yml`
- 文档：`docs/PHASE_1_PLAN.md`、`docs/PHASE_1_REPORT.md`
- 验证截图：`docs/screenshots/phase1-desktop.png`

所有新增文件都在新目录/新配置中；旧业务源码未新增/修改。

---

## 4. 修改文件

- `.gitignore`：增加 `/target/`、`node_modules/`、`apps/web/dist/`、`apps/web/.vite/`，避免构建产物进入版本控制。
- 未修改旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/`、旧 `README.md`、旧 `docs/architecture.md`、旧桌面 workflow 或旧依赖文件。
- 未删除、重命名、移动任何旧项目文件。

---

## 5. 核心架构变化

Phase 1 落地了以下架构骨架：

- Rust Modular Monolith 边界已建立：Domain/Application/Infrastructure/API 分层 crate。
- 服务器和桌面使用同一个 `Application` 类型与同一 `AppInfo`/`HealthReport` 契约。
- 桌面采用 Tauri Commands Direct 模型；桌面构建、启动均不依赖 localhost HTTP。
- 浏览器模式使用统一 `HttpAqbClient`；桌面模式使用 `TauriAqbClient`，页面通过 `useAqbClient()` 访问，不直接写 `fetch`/Tauri API。
- 默认服务器绑定为回环；非回环在 Phase 1 被显式拒绝，避免 Token/配对尚未实现时暴露 LAN。
- 新实例使用 `AQB_NEXT_*` 配置命名空间和独立 `aqb-next` 数据目录；不读取旧 `AQB_*`、旧 `.env`、旧数据目录。
- 旧代码保留原地，未与新代码混用；新前端位于 `apps/web`，新桌面位于 `apps/desktop`，新服务器位于 `apps/server`。
- 阶段没有数据库/SQLx；Phase 2 将从空库建立新 Schema，不迁移旧库。

---

## 6. 执行的测试与验证

### 6.1 Web

命令与结果：

| 命令 | 结果 |
|---|---|
| `pnpm install --frozen-lockfile` | 通过，lockfile up to date |
| `pnpm lint` | 通过（ESLint） |
| `pnpm typecheck` | 通过（`tsc -b`） |
| `pnpm test` | 通过：5 个测试文件 / 12 个测试 |
| `pnpm build` | 通过：Vite 8 生产构建，JS 413.34 kB（gzip 134.78 kB），CSS 47.07 kB（gzip 9.35 kB） |

前端测试覆盖：

- `HttpAqbClient` 成功解包、非零业务码/HTTP 错误、header request_id 回退。
- `TauriAqbClient` 对 `health`/`app_info` Command 的映射。
- 主题解析、存储、默认主题、DOM class/data-theme 切换。
- ThemeToggle 点击切换主题与持久化。
- Dashboard 使用真实客户端数据及健康请求失败状态。

### 6.2 Rust

| 命令 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过 |
| `cargo test --workspace` | 通过：20 个测试（workspace 全部 target） |

测试覆盖：

- `aqb-common`：AppInfo 版本、错误码数值、AppError 展示（3）。
- `aqb-application`：Application info/health 契约（1）。
- `aqb-security`：loopback IPv4/IPv6、LAN 拒绝、非法 host 拒绝（4）。
- `aqb-infrastructure`：默认回环/端口/数据目录、`AQB_NEXT_*` 隔离、非回环拒绝、非法端口（4）。
- `aqb-api`：health/info envelope、404/405 错误 envelope、传入 request ID 复用、UUID 生成（5）。
- `aqb-desktop`：Commands 适配层返回共享 Application DTO（1）。
- `aqb-server`：CLI 默认不覆盖安全配置、端口 0 拒绝（2）。

### 6.3 运行时验证

- `cargo build -p aqb-server` 通过。
- 实际启动 `./target/debug/aqb-server --port 8787`，通过 Vite proxy 请求 `GET /api/v1/health` 成功：
  - `{"code":0,"message":"success","data":{"status":"ok","version":"0.1.0"},"request_id":"..."}`
- 直接请求 `GET /api/v1/info` 成功，返回 `AQB Next` / `0.1.0`。
- 实际启动 Vite（`127.0.0.1:5173`），首页 title 为 `AQB Next`，`/api` 代理健康请求成功。
- `./target/debug/aqb-server --host 0.0.0.0 --port 18788` 返回非零退出码并拒绝绑定：
  `non-loopback binding is disabled until LAN access control exists: 0.0.0.0`。
- `pnpm --dir apps/desktop tauri build --debug --no-bundle` 通过。
- 在 Xvfb + openbox + D-Bus 下以 `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1` 启动 `./target/debug/aqb-desktop`；窗口标题为 `AQB Next`，嵌入前端渲染出 Inset 侧栏、主题切换、运行状态/应用信息/入口模式卡片和“当前完成范围”列表。验证时未启动 Vite/API 服务，证明桌面使用内嵌 `frontendDist` 与 Tauri Commands，而非 localhost HTTP；进程持续运行至 20 秒超时（exit 124），期间未退出/崩溃。截屏保存为 [phase1-desktop.png](screenshots/phase1-desktop.png)。
- `.github/workflows/ci.yml` 由 Prettier 3 检查格式通过（YAML 语法可被 Prettier 解析）。

### 6.4 未执行/环境限制

- **旧项目 pytest 未执行**：当前环境仍是 Python 3.11，缺少旧项目 Python 3.14 依赖；旧 305 个测试仍未获得动态基线。
- 未进行真实 LAN 访问、第二台设备或 Token/配对验证（Phase 6）。
- 未进行真实外部 AI、OCR、PDF/Office 解析（Phase 4）。
- 未进行数据库 Migration/Repository/CDRUD（Phase 2）。
- 未进行三平台安装包（Phase 7）。
- Tauri 启动验证为 headless Xvfb + openbox + D-Bus 截图验证；未做人工多轮交互、键盘操作或 Windows/macOS 实机验证。
- 未在浏览器中运行 UI 截图/视觉回归；前端测试为 jsdom/Testing Library + Vite 构建。

---

## 7. 测试结果汇总

| 检查 | 结果 |
|---|---|
| Rust fmt | 通过 |
| Rust clippy（workspace，-D warnings） | 通过 |
| Rust tests | 通过：20/20 |
| Web lint | 通过 |
| Web typecheck | 通过 |
| Web tests | 通过：12/12（5 文件） |
| Web build | 通过 |
| Axum 实际启动/健康 | 通过 |
| Vite 实际启动/代理 | 通过 |
| Tauri debug 构建 | 通过 |
| Tauri headless 启动 | 实际窗口渲染成功并截图；进程存活至超时；未崩溃 |
| 旧项目文件删除/改动 | 无（除 `.gitignore` 构建产物忽略项） |
| 旧数据库/旧配置读取 | 无；新实例使用 `AQB_NEXT_*` 与 `aqb-next` 数据目录 |

---

## 8. 未完成任务

- Phase 2–7 全部未开始（按阶段推进）。
- SQLite/SQLx、Migration、Repository、数据目录实际使用、Settings 持久化、密钥存储、备份基础、持久化任务均未实现。
- 业务内容/AI/文档/学习模块未实现；`aqb-domain`、`aqb-ai`、`aqb-document`、`aqb-jobs` 当前为带职责注释的 crate 骨架。
- 统一 OpenAPI 生成与前端类型生成未实现（Phase 6）。
- LAN Token/配对、Origin/CORS、限流、安全日志未实现（Phase 6）。
- 旧 Python 测试动态基线未补跑。
- 旧项目 `AGENT_EXECUTION.md` 仍为未跟踪文件，未修改、未删除。

---

## 9. 已知问题

1. **Tauri 启动验证是 headless 截图验证，不是人工多轮 GUI 交互验收**。已确认实际窗口创建、WebView 渲染 Inset Dashboard、嵌入前端资源加载和进程稳定；尚未做人工点击导航/主题切换、键盘操作或多分辨率交互，也未在 Windows/macOS 实机验证。
2. **Tauri debug 启动使用了 root/headless 环境变量** `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1`；这是测试环境需要，不应加入产品默认配置。正式发布仍需三平台实机验证。
3. **旧系统测试基线仍未知**：305 个 pytest 用例未在当前环境运行；Phase 1 的旧代码零改动不能替代对旧行为的动态验证。
4. **Phase 1 的 `aqb-domain` 等 crate 是骨架**：没有业务实现，不能把现有 Phase 1 当作完成题库/资料/AI/学习功能。
5. **Settings 页面目前只展示真实运行信息**；没有可编辑设置，也没有伪装已实现设置白名单。
6. **未开启 LAN**：非回环绑定被拒绝；这不是最终完整服务器形态，Phase 6 需要 Token/配对后再解锁。
7. **旧 README 仍是旧系统 README**：新骨架运行说明放在 `NEXT_README.md`；旧 README 不在 Phase 1 删除/覆盖，待后续版本迁移时统一。
8. **未运行完整浏览器端到端测试**：当前前端测试覆盖客户端/主题/Dashboard；移动 Drawer、响应式布局、真实 HTTP 页面交互尚需后续浏览器测试补充。Vite 首页与代理已实际验证。
9. **依赖策略**：Phase 1 只安装当前真正使用的前端依赖；Recharts、TanStack Table、React Hook Form/Zod、Sonner 等目标技术将在对应业务阶段引入，避免空依赖。
10. **`AGENT_EXECUTION.md` 未入库**：它保持 Phase 0 时的未跟踪状态，本阶段没有修改或删除。
11. **NotFound 页的 Base UI 语义属性**：`<Button render={<Link />}>` 未显式传 `nativeButton={false}`，当前只在 404 页面可能产生开发期提示；不影响 Dashboard/Settings 验收，后续 UI 细化时处理。
12. **健康状态的 degraded 展示**：`HealthStatus::Degraded` 已存在，但当前 Application 始终返回 `ok`；Dashboard 只区分“正常/请求失败”，待真实降级检查接入时同时补足 UI 与测试。
13. **ErrorCode 的 serde 形态**：当前 API 使用 `as_i32()`，`ErrorCode` 的 derive 序列化尚未形成契约；未来若直接作为 DTO 字段，需要显式数值序列化或移除 derive。
14. **客户端/命令契约测试覆盖**：Phase 1 覆盖了 HTTP/Tauri 客户端映射与共享 DTO；尚未覆盖 HTTP 200 但业务 code 非 0、网络失败分支、`createAqbClient` 运行时选择，以及真实 Tauri Command 注册的集成测试。
15. **§17 文档集未一次性建齐**：Phase 1 按批准计划只新增运行说明、计划与阶段报告；ARCHITECTURE/API_SPECIFICATION 等文档随对应实现阶段创建，避免留下与实际代码不一致的空壳文档。

---

## 10. 下一阶段计划

Phase 2：数据库和基础设施。建议顺序：

1. 先用产品确认 Phase 0 的开放决策（至少 D-01 统计 latest/all、D-02 改分重算错题/复习、D-03 作答/评分状态拆分）。
2. 设计新 Schema（不复用旧 SQLite；先确认 `question_versions`、`grading_records`、`review_events`、`job` 等约束）。
3. 实现 SQLite/SQLx 连接、WAL/外键/busy_timeout、Session/事务边界、Migration。
4. 实现 Repository、文件存储、数据目录、密钥存储、Settings 持久化与读取。
5. 实现持久化任务模型、租约/恢复基础、备份/恢复状态机基础。
6. 补充 Repository/Migration/并发/设置/备份测试；继续维持 Rust fmt/clippy/test 与 Web 质量门禁。
7. 旧 Python 测试若能在 Python 3.14 环境运行，补跑并记录为行为基线；不能时记录环境阻塞，不默认宣称通过。

Phase 2 开始前应再次确认上述产品决策和“Phase 1 暂不开放 LAN”的安全边界。

---

## Phase 1 验收对照

| 验收项 | 结果 |
|---|---|
| React 可独立运行 | 通过：Vite 实际启动，首页 HTTP 200，`pnpm test/build` 通过 |
| Tauri 可启动 | 通过（headless）：Tauri debug 构建并在 Xvfb + openbox + D-Bus 下实际渲染窗口，截图验证；未做人工多轮交互/Windows/macOS 实机验收 |
| Axum 可启动 | 通过：实际启动并返回 health/info |
| 两种入口都可创建 Application | 通过：server 与 Tauri Commands 共用 `aqb_application::Application` |
| 项目能通过基础构建和测试 | 通过：Rust 20 tests + clippy/fmt，Web 12 tests + lint/typecheck/build |
| 保留旧项目代码 | 通过：未删除/移动旧文件；仅修改根 `.gitignore` 以忽略新构建产物 |
| Domain 不依赖 Axum/Tauri/SQLx | 通过：`aqb-domain` 无依赖；Application 不依赖框架 |
| 默认回环、无 LAN 暴露 | 通过：默认 `127.0.0.1`，非回环启动被拒绝 |
| 不伪装未完成业务 | 通过：仅 Dashboard/Settings 真实页面；未实现模块明确标记；业务 crate 为骨架 |

**下一步需要用户确认后再进入 Phase 2。**

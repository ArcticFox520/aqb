# AQB Phase 3 阶段报告

- 阶段名称：Phase 3 — 题库核心（Question Bank Core）
- 执行日期：2027-01-01
- 分支：`phase-3-questions`（基于 Phase 2 最终提交 `5d31b0b`）
- 阶段起点：`5d31b0b`（`main`）
- 依据：`AGENT_EXECUTION.md` 第 13/14 节 Phase 3 与第 18 节；[PHASE_3_PLAN.md](PHASE_3_PLAN.md)；[MIGRATION_PLAN.md](MIGRATION_PLAN.md)；[DOMAIN_SPECIFICATION.md](DOMAIN_SPECIFICATION.md)
- 当前状态：**Phase 3 实现、全量门禁、真实 HTTP/桌面运行取证与独立分支审查完成（7 项 Important 全部修复并回归）；用户已确认并本地合并到 `main`（fast-forward `5d31b0b..16ba72d`，未 push）**
- 任务提交：Task 1 `d6843db`、Task 2 `f4212f5`、Task 3 `1aa866c`、Task 4 `21b14fd`、Task 5 `8d12a92`、Task 6 `cb36e92`、Task 7 `21b2f41`、Task 8 `784d69e`、Task 9 `8e07000`、Task 10 `9ae7719`、Task 11 `8ef2b06`、计划 `d8088e4`、Web 表单告警清理 `55bfc94`、独立审查修复 `3032247`，以及本次文档收尾提交

---

## 1. 本阶段目标

按 `AGENT_EXECUTION.md` Phase 3 与 [PHASE_3_PLAN.md](PHASE_3_PLAN.md)，在 Phase 1/2 的 Rust 业务核心、SQLite/SQLx 基础与双入口之上交付可真实使用的题库核心：

1. 题库、分类、知识点、标签的真实 CRUD；分类/知识点树防环、知识点合并。
2. 题目 CRUD、7 种题型业务校验、搜索/过滤/排序/分页、乐观并发冲突保护。
3. 题目版本历史与恢复；来源追踪与快照。
4. AI 题目审核门禁（领域/应用/数据库边界；生成流程 Phase 4 接入）。
5. JSON/XLSX 同步导入导出，兼容旧 XLSX 布局并提供 v2 无损格式。
6. Axum HTTP API、Tauri Commands 与 React 题库/分类/知识点/题目页面。
7. 全量 Rust/Web 门禁、真实 HTTP 与桌面运行取证、阶段报告和 README 更新。
8. 不修改旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/`；不读取/迁移旧数据。

本阶段不实现资料解析/OCR、AI Provider/生成/worker、异步导入导出任务、批量编辑、题目编辑页资料选择器、通用审核 API/UI、练习/阅卷/考试等后续阶段内容。

---

## 2. 已完成任务

### 2.1 Domain 规则（Task 1）

- 新增 `aqb-domain::content`：题库、分类、知识点、标签、题目、版本、校验模块；不依赖 SQLx/Axum/Tauri。
- 7 种题型校验：
  - `single_choice`/`multiple_choice`：选项 key/text 修剪后非空且 key 唯一，至少 2 项；非选择题禁止非空选项；单选答案是有效 key，多选答案是非空、无重复、均有效的 key 数组。
  - `true_false`：答案必须为 bool。
  - `fill_blank`：答案为非空字符串数组，或仅提供 `reference_answer`（非数组 `answer_json` 即使有参考答案也拒绝）。
  - `short_answer`/`calculation`/`comprehensive`：`reference_answer` 必填。
- `default_score > 0`；评分标准每项 `point` 非空且 `score >= 0`。
- 名称修剪/长度规则；标签 NOCASE 唯一语义；题目/题库等软删除与恢复规则。
- 版本快照自包含内容、关系 ID+名称、来源，`snapshot_version=1`；版本比较忽略关系名称与排序。
- 审核门禁：手动/导入题 `approved`；AI 题必须 `pending_review`；仅 pending 可 confirm/reject，reject 需原因；审核不生成版本；审核事件不修改历史版本。

### 2.2 Migration 4、触发器与 Repository（Task 2/3）

- 新增 `migrations/20270101000004_phase3_content.sql`（323 行）：
  - 为 `question_banks`、`categories`、`knowledge_points`、`questions`、`question_tags` 增加 `revision` 乐观并发列。
  - 新增 `question_review_events` 表；重建标签唯一约束为仅对未删除记录生效的 NOCASE 唯一索引，并增加相关索引。
  - 20 个触发器：版本/审核事件不可变（禁止 UPDATE/DELETE）；题库不可跨库迁移；AI 题插入/更新强制 pending；分类/知识点父节点有效性、防环、合并有效性；题目分类与知识点同库/active/未删除；题目标签引用有效。
  - 7 个新增索引支持分类树、知识点树、题目列表/分类过滤、审核事件。
- `aqb-infrastructure::content` SQLite 实现：
  - 所有多行写入使用事务；更新/删除/恢复通过 `WHERE revision = ?` 条件 UPDATE 实现乐观并发，冲突映射 409/40901。
  - 分类/知识点树防环由 DB 触发器与仓储校验共同保证。
  - 知识点合并事务：校验源/目标同库 active、非自身/后代；迁移题目关联并合并主知识点；源标记 `merged` 并记录 `merged_into_id`；同时递增源/目标 revision。
  - 题目版本 append-only；仅在有效内容/关系变化时生成版本；恢复版本总生成新版本（`change_type=restore`），恢复时沿 `merged_into_id` 解析已合并知识点；快照保存关系名称与排序。
  - 软删除题目会同时设置 `status=archived`；恢复重新校验引用；默认列表只返回 `approved + active + deleted_at IS NULL`。
  - 题目列表支持题库/分类子树/知识点/标签/题型/难度/审核/状态/来源/关键词/时间/排序/分页过滤；关键词使用转义 LIKE。
  - 审核事件写入独立表，不生成题目版本。
- Migration 测试覆盖空库迁移、升级、触发器边界、软删除/恢复、合并与版本约束。

### 2.3 ContentService 应用层（Task 4）

- 新增 `ContentService`（`aqb-application::content`）与 Repository/Codec 端口、DTO、`ContentError`，保持 HTTP/Tauri/SQLite 解耦。
- 用例覆盖题库/分类/知识点/标签/题目 CRUD、题目列表、版本列表/详情/恢复、题目恢复、知识点合并、导入导出。
- 业务错误映射：`Validation`（422/42200）、`NotFound`（404/40401）、`Conflict`（409/40901）、`Unavailable`（503/50301）、内部错误（500/50001）。
- 来源快照：可携带 `source_document_id`（由服务端生成资料快照）或无资料页码/摘录；Phase 3 编辑页只展示来源，不支持资料选择。
- 手动/导入题 approved；AI 题 pending；审核门禁在领域/仓储/DB 多层强制。

### 2.4 JSON/XLSX 导入导出（Task 5）

- 同步 JSON/XLSX 导入导出（无后台 job、进度或下载端点）：
  - JSON 导出 `format=aqb-questions`、`format_version=2`；导入解码后上限 10 MiB、最多 5000 行；导出最多 5000 行。
  - XLSX 导入支持旧 23 列布局（v1）与 v2；导出 v2 共 28 列：旧 23 列 + `选项JSON`、`参考答案`、`来源资料ID`、`来源摘录`、`格式版本`（值 2）。
  - 分类路径 `/`、标签 `;`；v1 `name(id)` 知识点若能解析到现有 active ID 则接受，否则报行错；旧题型/难度别名兼容。
  - 导入强制目标题库、`approved`、`created_via=import`、`change_type=import`；忽略输入 ID/版本/审核状态；逐行独立事务并返回 `imported/failed/errors[{row,message}]`；JSON 行号为 1-based item index，XLSX 为真实表行。
  - 未知非空难度/题型/格式版本报行错；0 题导出允许、0 行导入拒绝。
  - 请求体/解码/格式/行级错误均不泄露文件系统路径或密钥。

### 2.5 HTTP API（Task 6）

- 在 `/api/v1` 下新增：
  - `/question-banks`（GET/POST）、`/question-banks/{id}`（GET/PUT/DELETE）
  - `/categories`、`/categories/{id}`
  - `/knowledge-points`、`/knowledge-points/{id}`、`/knowledge-points/{source_id}/merge`
  - `/tags`、`/tags/{id}`
  - `/questions`（GET/POST）、`/questions/{id}`（GET/PUT/DELETE）、`/questions/{id}/restore`
  - `/questions/{id}/versions`、`/questions/{id}/versions/{version_no}`、`.../restore`
  - `/questions/import`（16 MiB body limit）、`/questions/export`
- JSON/Query/Path rejection 统一映射 400/40001；业务错误按统一 envelope 返回；所有成功响应保持 `{code:0,message:"success",data,request_id}`。
- Phase 3 不暴露审核 API；AI 题门禁通过领域/仓储/DB 触发器与默认列表/导出过滤生效。
- `apps/server` 启动时装配 `ContentService`；桌面端也装配同一服务。

### 2.6 Tauri Commands（Task 7）

- 新增 33 个内容命令：32 个异步 CRUD/查询/导入导出命令 + 1 个同步 `save_question_export`；统一 `CommandError { code, message }` 与业务错误映射。
- `save_question_export` 校验纯 basename、Base64 解码、写入下载目录，使用 `create_new` 不覆盖已有文件，重名使用 `-1/-2` 后缀，拒绝路径穿越。
- 桌面与服务器共享同一 `ContentService`；桌面不启动 localhost HTTP。
- 测试覆盖命令注册、CRUD 包装、错误映射、导出文件保存/路径安全。

### 2.7 Web 客户端、路由与 Mocks（Task 8）

- 扩展 `AqbClient`：题库/分类/知识点/标签/题目/版本/导入导出资源组，HTTP 与 Tauri 两套实现保持一致契约。
- 新增 `base64`、`tree`、`download`、`query-keys`、`contracts/content` 等前端基础设施；导入导出文件以 Base64 传输，Tauri 使用 `save_question_export`，HTTP 使用浏览器下载。
- 路由与导航接入 `/banks`、`/questions`、`/questions/new`、`/questions/:id`、`/questions/:id/edit`、`/categories`、`/knowledge-points`；其余模块仍标记“未实现”。
- 测试 helper 与 mock client 支持路由、查询、invalidation 与树结构。

### 2.8 题库/分类/知识点页面（Task 9）

- 题库页：列表、状态筛选、创建/编辑、删除确认；冲突与服务端错误显示。
- 分类页：题库选择、分类树、根/子分类创建、编辑/移动、删除；父节点选择排除自身/后代。
- 知识点页：题库选择、状态筛选、知识点树、创建/编辑/合并、来源展示、已合并/归档只读。
- 全部使用 TanStack Query invalidation、RHF+Zod、`QueryState` 和 Sonner toast；变更携带 `expected_revision`。

### 2.9 题目列表、导入导出与标签管理（Task 10）

- 题目列表：默认 `approved + active + deleted_at IS NULL`、分页 20；服务端筛选/排序/分页。
- 表格使用 TanStack Table v9 `useTable` + `tableFeatures({rowPaginationFeature,rowSortingFeature})`，手动分页/排序，服务端 `rowCount` 为真实总数。
- 筛选：关键词、题库、分类（子树）、标签、题型、难度、审核/状态（含显式全部）、包含已删除、排序字段/方向。
- 题目归档/恢复、编辑/详情入口；归档与恢复携带 `expected_revision`。
- 导入对话框：选择题库与 JSON/XLSX 文件，Base64 读取，显示逐行错误，导入成功才刷新题目列表。
- 导出：按当前筛选条件导出 JSON/XLSX，保存文件并显示文件名。
- 标签管理：列表、创建、重命名、软删除确认与刷新。

### 2.10 题目编辑器、详情与版本历史（Task 11）

- 编辑器：
  - 7 题型字段与答案 UI（单选下拉、多选复选框、判断、填空列表、主观题参考答案）。
  - 选项动态增删（Key/文本），至少 2 项；评分标准动态行。
  - 分类、知识点多选+主知识点、标签多选；创建选择题库，编辑题库固定；来源只读展示（无资料选择器）。
  - Zod 校验与服务端错误显示；409 冲突刷新题目并保留错误消息。
  - 提交携带 `expected_revision`；成功后跳转详情。
- 详情页：内容、选项、答案、参考答案/解析、评分标准、来源快照/无来源提示、审核/状态、标签/知识点、版本号；编辑、归档/删除、恢复（已删除）、版本历史（最新在前）、版本预览与恢复确认（携带当前 revision）；404/错误态。
- 版本恢复会生成新版本；已删除题隐藏版本恢复入口。
- 组件使用 RHF `useWatch`，无 React Compiler `watch` 告警。

### 2.11 验证、文档与审查（Task 12）

- 全量 Rust/Web 门禁通过；真实 HTTP 全流程取证通过；Tauri 桌面在 Xvfb + openbox + D-Bus 下渲染全部 Phase 3 页面并截图。
- 新增 [PHASE_3_REPORT.md](PHASE_3_REPORT.md) 与 7 张桌面截图；更新 [NEXT_README.md](../NEXT_README.md)。
- 独立整分支审查（`main..phase-3-questions`）完成：无 Critical，发现 7 项 Important，全部修复并加入回归测试（提交 `3032247`）：
  1. XLSX 导出对超过 Excel 32767 字符的单元格返回 Validation（422）并提示改用 JSON，不再返回 500；
  2. 仅含 `reference_answer` 的填空题可在 Web 编辑器中保持 `answer_json=null` 保存；
  3. 多选题删除/改 key 选项后不再留下不可清除的隐藏答案（保存时按当前有效 key 过滤）；
  4. 当前页因归档变空但 `total > 0` 时保留分页控件，避免用户被困在空尾页；
  5. 知识点更新/合并后同时失效题目查询缓存；
  6. 导入成功后同时失效标签查询缓存（服务端自动创建的标签立即可见）；
  7. 旧版 JSON 导出中的 `分类`、`knowledge_points`、`tags` 关系字段通过兼容别名保留，不再静默丢失分类/知识点/标签。
- 未修改任何 legacy 路径；`git diff --check` 通过；源代码无 TODO/FIXME。

---

## 3. 新增文件

- 文档/证据：
  - `docs/PHASE_3_PLAN.md`、`docs/PHASE_3_REPORT.md`
  - `docs/screenshots/phase3-{dashboard,banks,questions,categories,knowledge-points,question-detail,question-editor}.png`
- Migration：
  - `migrations/20270101000004_phase3_content.sql`
- Domain（8 个源码 + 1 个测试）：
  - `crates/aqb-domain/src/content/{mod,bank,category,knowledge_point,tag,question,version,validation}.rs`
  - `crates/aqb-domain/tests/question_rules.rs`
- Application（6 个源码 + 2 个测试）：
  - `crates/aqb-application/src/content/{mod,error,dto,repository,service,codec}.rs`
  - `crates/aqb-application/tests/{content_contract,content_errors}.rs`
- Infrastructure（7 个源码 + 4 个测试）：
  - `crates/aqb-infrastructure/src/content/{mod,repository,taxonomy,questions,io_json,io_xlsx,codec}.rs`
  - `crates/aqb-infrastructure/tests/{content_taxonomy,content_questions,content_service,content_io}.rs`（`database_foundation.rs` 为修改文件）
- API（3 个源码 + 1 个测试）：
  - `crates/aqb-api/src/content/{mod,taxonomy,questions}.rs`
  - `crates/aqb-api/tests/content_api.rs`
- Tauri：
  - `apps/desktop/src-tauri/src/commands_content.rs`
  - `apps/desktop/src-tauri/tests/content_commands.rs`
- Web 通用组件/基础设施：
  - `apps/web/src/components/{query-state.tsx,ui/{alert-dialog,checkbox,dialog,input,label,select,sonner,table,textarea}.tsx}`
  - `apps/web/src/lib/{base64,base64.test,download,query-keys,tree,tree.test,contracts/content}.ts`
  - `apps/web/src/test/{mock-client,render}.tsx`
- Web 页面/组件/测试：
  - 题库：`apps/web/src/features/question-banks/{question-banks-page,question-bank-form-dialog}.tsx`、`question-banks-page.test.tsx`
  - 分类：`apps/web/src/features/categories/{categories-page.tsx,categories-page.test.tsx}`
  - 知识点：`apps/web/src/features/knowledge-points/{knowledge-points-page.tsx,knowledge-points-page.test.tsx}`
  - 内容共享：`apps/web/src/features/content/{content-hooks.ts,tree-list.tsx,delete-confirm.tsx}`
  - 题目：`apps/web/src/features/questions/{questions-page,question-filters,question-table,question-import-dialog,tag-manager-dialog,question-editor-page,question-form,question-form-schema,question-type-fields,question-answer-fields,question-detail-page,question-version-history}.tsx`、`questions-page.test.tsx`、`tag-manager.test.tsx`、`question-editor-page.test.tsx`、`question-detail-page.test.tsx`
  - 路由测试：`apps/web/src/app/routes.test.tsx`

---

## 4. 修改文件

- 依赖/工作区：`Cargo.toml`、`Cargo.lock`、相关 crate 的 `Cargo.toml`、`apps/web/package.json`、`pnpm-lock.yaml`。
- Rust：
  - `crates/aqb-common/src/lib.rs`：新增 `CommandError` 等共享错误契约；`tests/contracts.rs` 扩展。
  - `crates/aqb-domain/src/lib.rs`：导出 content 模块。
  - `crates/aqb-application/src/{lib.rs,repositories.rs}`：装配 content、导出端口；`tests` 扩展。
  - `crates/aqb-infrastructure/src/lib.rs`：装配 content 仓储/codec；`tests/database_foundation.rs` 扩展 Migration 4 检查。
  - `crates/aqb-api/src/lib.rs`：挂载 content router。
  - `apps/server/src/main.rs`：创建并注入 ContentService。
  - `apps/desktop/src-tauri/src/lib.rs`：注册 33 个内容命令并装配 ContentService；`Cargo.toml` 与 `tests/commands_contract.rs` 扩展。
- Web：
  - `apps/web/src/app/App.tsx`：接入真实业务路由。
  - `apps/web/src/components/layout/{app-shell.tsx,nav-config.ts}`：阶段标识与导航状态。
  - `apps/web/src/features/dashboard/{dashboard-page.tsx,dashboard-page.test.tsx}`、`settings/{settings-page.tsx,settings-page.test.tsx}`、`not-found/not-found-page.tsx`：Phase 3 范围/导航/主题文案与可访问性调整。
  - `apps/web/src/lib/{api-contract.ts,http-client.ts,http-client.test.ts,tauri-client.ts,tauri-client.test.ts}`：扩展资源组与客户端测试。
- 文档：`NEXT_README.md`（更新为 Phase 3），以及本报告和截图。
- 未修改旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/`、旧 README、旧 `docs/architecture.md`、旧桌面 workflow；未删除/移动旧文件。
- `AGENT_EXECUTION.md` 保持原本未跟踪状态，未修改。

---

## 5. 核心架构变化

- **分层**：Domain（题型规则/状态机/快照）→ Application（`ContentService` + Repository/Codec 端口）→ Infrastructure（SQLite/JSON/XLSX）→ API/Tauri（薄适配）→ Web（统一 `AqbClient`）。内层不依赖 SQLx/Axum/Tauri。
- **写事务与并发**：所有题目/分类/知识点/标签等多行写入在 Infrastructure 单事务中完成；从 Phase 3 起写操作以 `revision` 乐观锁防止并发覆盖，客户端必须携带 `expected_revision`。
- **数据库不变量**：Migration 4 用 20 个触发器将版本/审核事件不可变、AI pending、树防环、知识点合并、跨题库引用、标签引用等不变量放到数据库边界；仓储测试在 SQLite 上验证，不能绕过。
- **版本**：题目版本 append-only；内容/关系变化才生成版本；恢复从旧快照重建并生成新版本；已合并知识点在恢复时解析到 active 目标；关系名称/排序变化不触发新版本。
- **审核门禁**：手动/导入题默认 approved，AI 题强制 pending；审核写 `question_review_events` 且不生成版本；Phase 3 只落领域/仓储/DB 门禁，API/UI 在 Phase 4 接入。
- **知识点合并**：源/目标同库 active；禁止自身/后代；迁移题目关系并合并主知识点；源保留 `merged_into_id` 供历史版本恢复解析。
- **来源**：题目保留来源资料 ID、页码、摘录与资料快照；快照可随版本保存；Phase 3 编辑页只读，无资料选择器。
- **导入导出**：同步 codec 在 Application 端口后由 Infrastructure 实现；JSON 与 XLSX v2 无损往返，同时兼容旧 XLSX 23 列与 v1 题型/难度别名；导入逐行独立事务并返回行级报告；同步上限（10 MiB/5000 行）避免阻塞服务器，异步 job 留给后续阶段。
- **双入口一致性**：HTTP 与 Tauri 共用同一 `ContentService`、同一错误映射与 DTO；Tauri 只额外提供文件保存命令，不改变业务语义。
- **Web 数据层**：TanStack Query 资源组 + query keys + invalidation；TanStack Table v9 手动分页/排序，服务端为唯一数据源；表单使用 RHF + Zod，冲突刷新题目并保留服务端消息。

关键决策（已记录于 plan 与执行 ledger）：

- 题目列表 `approved + active + deleted_at IS NULL` 为默认视图；`review_status=all`/`status=all` 是显式逃生口。
- 版本比较忽略关系名称与排序，但保留关系 ID/主知识点集合、内容与来源。
- 标签软删除保留历史版本快照；题目删除同时归档；恢复重新校验引用。
- 题目编辑页来源只读（Phase 3 不提供资料选择器）。
- 导入导出为同步实现；没有异步 job/进度/下载端点；批量编辑未实现。
- XLSX v2 列设计与旧 23 列兼容策略；分类 `/`、标签 `;`。
- 前端表格使用 TanStack Table v9（手动模式）；导入使用 FileReader + Base64；导出按当前服务端筛选条件执行。

---

## 6. 执行的测试与验证

### 6.1 Rust 门禁

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- `cargo test --workspace`：**107 个测试通过，0 失败，0 忽略**（41 个测试目标，空文档测试目标不计入通过数）。
- 覆盖包括：`question_rules`（7 题型/评分/默认分值/快照）、`content_taxonomy`（题库/分类/知识点/标签/合并/树）、`content_questions`（版本/并发/软删除/审核/查询）、`content_service`（用例/错误/冲突/恢复）、`content_io`（JSON/XLSX 导入导出）、`content_api`（HTTP 契约/错误映射/导入导出）、`content_commands`（Tauri 命令包装/错误/文件保存）、`database_foundation`（Migration 4 触发器/升级）等。
- 审查回归新增：`content_io` 中 XLSX 超长文本返回 Validation、旧 JSON 关系字段别名解码；`cargo test --workspace` 全量通过。
- 完整日志：`/tmp/phase3-rust-test-final.log`。

### 6.2 Web 门禁

```bash
pnpm install --frozen-lockfile
pnpm --dir apps/web lint
pnpm --dir apps/web typecheck
pnpm --dir apps/web test
pnpm --dir apps/web build
```

- 安装通过；有“`@tanstack/react-table` skills pending approval”非阻塞提示（需 `pnpm approve` 才能交互批准，不影响构建/测试）。
- lint：0 error（RHF `watch` 触发的 React Compiler warning 已通过 `useWatch` 清理）。
- typecheck：通过。
- test：**74 个测试通过，16 个测试文件**。
- 审查回归新增：多选删除/改 key 选项答案清理、参考-only 填空题编辑、空尾页分页、知识点更新/合并后题目缓存失效、导入后标签刷新。
- build：通过；Vite 报告主 chunk 约 709 kB（gzip 约 216 kB）超过 500 kB 警告。
- 日志：`/tmp/phase3-web-test-final.log`、`/tmp/phase3-web-build-final.log`。

### 6.3 真实 HTTP 运行取证

在隔离数据根 `/tmp/aqb-phase3-http-final` 下启动最终代码构建的 `target/debug/aqb-server`（`127.0.0.1:18787`，日志 `/tmp/aqb-phase3-http-final/server.log`），用 Python 脚本 `/tmp/phase3_http_smoke_final.py` 对真实 HTTP 服务执行完整流程，摘要 `/tmp/aqb-phase3-http-final/smoke-summary.json`（审查修复后重跑）：

- `/health`、`/info` 成功；题库创建/改名；分类根/子创建与临时分类 CRUD；知识点根/子、临时 CRUD、合并；标签创建与临时 CRUD。
- 创建单选题目（分类、知识点、标签、来源页码/摘录）；更新产生版本；知识点合并后题目关系迁移到目标；恢复版本 1 时源知识点解析到目标知识点；软删除/恢复；本题库删除被引用题库时返回 409/40901。
- SQL AI 门禁：成功插入 pending AI 题目；尝试插入 approved AI 题目被触发器拒绝（`ai questions must start pending_review`）；默认题目列表隐藏 pending，`review_status=all` 可见。
- JSON 导出默认过滤 pending；JSON 导入部分成功（`imported=1, failed=1`，`errors[0].row=2`，错误“选择题至少需要两个选项”）；XLSX 导出后在第三个题库导入 `imported=1, failed=0`。
- 数据库核对：**35 张表、4 条成功迁移、4 道题、5 个版本、0 条审核事件、1 道 AI pending、0 个外键违规**；版本恢复后题目 `current_version_no=3`、`revision=3`。

说明：Phase 3 未暴露审核 API，因此运行时没有调用确认/驳回审核；审核门禁由 SQL/触发器、领域/仓储测试覆盖。

### 6.4 Tauri 桌面运行取证

- 构建：审查修复后重新执行 `pnpm --dir apps/desktop tauri build --debug --no-bundle` 通过（`beforeBuildCommand` 重新执行 Web 构建，日志 `/tmp/phase3-tauri-build-final.log`）。
- 在 Linux Xvfb + openbox + dbus-run-session 下启动真实 `target/debug/aqb-desktop`，使用隔离 app-data 根 `/tmp/aqb-phase3-desktop-xdg`；桌面数据库为 `com.aqb.next/data/aqb.db`（与 HTTP 服务器 `aqb-next/data/aqb.db` 独立）。
- 桌面启动初始化完成 4 条迁移；为让页面展示真实数据，用 SQLite 将 HTTP 取证库中的题库/分类/知识点/标签/题目/版本/关系按外键与触发器顺序复制到桌面库（未修改桌面实现；Tauri CRUD 由 `content_commands` 测试覆盖）。审查修复后使用最终 Tauri 构建重新截取全部 7 张截图。
- 合成 XTest 点击导航并截取以下真实窗口截图（1440×920）：
  - [phase3-dashboard.png](screenshots/phase3-dashboard.png)：总览/Phase 3 交付范围（Tauri Desktop 入口）
  - [phase3-banks.png](screenshots/phase3-banks.png)：题库列表（3 个题库）
  - [phase3-questions.png](screenshots/phase3-questions.png)：题目列表/筛选/分页（3 道可见题，1 道 pending 被隐藏）
  - [phase3-categories.png](screenshots/phase3-categories.png)：分类树（Algebra → Matrix）
  - [phase3-knowledge-points.png](screenshots/phase3-knowledge-points.png)：知识点树（Target Point → Matrix，已合并源节点不显示）
  - [phase3-question-detail.png](screenshots/phase3-question-detail.png)：题目详情（内容、来源摘录、版本信息）
  - [phase3-question-editor.png](screenshots/phase3-question-editor.png)：新建题目编辑器（7 题型相关字段、选项、评分）
- 运行环境说明：该 headless 环境继承了 WSLg 的 `WAYLAND_DISPLAY`，验证时显式使用 `GDK_BACKEND=x11` 并移除 `WAYLAND_DISPLAY`，否则 GTK 会打开 Wayland 窗口而不在 Xvfb 中；相关环境变量仅用于测试，不是产品配置。桌面验证为渲染/导航/截图级，不是人工多轮 CRUD 或浏览器 E2E；页面写操作由 Web 测试（mock 客户端）与 Tauri 命令测试覆盖。

### 6.5 仓库卫生

- 旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 无 diff。
- `git diff --check` 通过。
- 新增/修改 Rust/TS/tsx/SQL 与计划文档中无 TODO/FIXME（排除 `node_modules`、`dist`、`target` 后扫描）。
- `AGENT_EXECUTION.md` 未修改。

---

## 7. 测试结果

| 检查项 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过 |
| `cargo test --workspace` | 通过：**107/107**（0 failed / 0 ignored） |
| `pnpm install --frozen-lockfile` | 通过（非阻塞 skills approval 提示） |
| Web lint | 通过：0 error / 0 warning |
| Web typecheck | 通过 |
| Web tests | 通过：**74/74，16 个测试文件** |
| Web build | 通过（chunk >500 kB 警告约 709 kB） |
| Tauri debug no-bundle 构建 | 通过 |
| 真实 HTTP 运行（health/info/CRUD/合并/版本/软删恢复/导入导出/AI 门禁） | 通过 |
| HTTP 数据库核对 | 35 表、4 迁移、4 题、5 版本、0 审核事件、1 AI pending、0 外键违规 |
| Tauri Xvfb 运行与页面截图 | 通过：7 张 Phase 3 页面截图 |
| 独立整分支审查 | 无 Critical；7 项 Important 全部修复并加入回归测试（`3032247`），修复后全量门禁通过 |
| Legacy 路径改动 / TODO / `git diff --check` | 无改动 / 无 TODO / 通过 |

真实运行与测试覆盖的边界已分别标注：HTTP 流程是真实服务端写入；桌面截图是真实 Tauri 渲染但内容来自复制的 HTTP 取证数据；页面交互细节由 mock 客户端测试与 Tauri 命令测试覆盖。

---

## 8. 未完成任务

明确延期/未暴露项：

1. **异步导入/导出 job**：进度、取消、下载端点、任务 worker 集成，Phase 4/6 接入同一 codec/service；目前为同步实现（10 MiB/5000 行上限）。
2. **批量编辑**：批量删除/移动/打标签未实现；导入是当前唯一批量创建方式。
3. **题目编辑页资料选择器**：来源只读展示；资料选择/资料管理在 Phase 4。
4. **通用审核 API/Tauri/Web UI**：Phase 3 只在领域/仓储/数据库实现 pending/confirm/reject 门禁与事件；审核列表、确认/驳回页面与 API 在 Phase 4 与 AI 生成流程一起接入。
5. **AI Provider/模型/生成任务/worker/人工审核工作流**：Phase 4。
6. **OpenAPI 文档更新**：`docs/openapi.json`/`docs/api.md` 仍为 Phase 2 范围，Phase 3 新端点尚未写入 OpenAPI/API 文档；后续统一 API 文档阶段补齐。
7. **备份恢复/任务页面/设置扩展**：仍为 Phase 2 的基础设施能力，未暴露业务页面/HTTP。
8. 资料解析/OCR、练习、阅卷、错题、复习、考试、统计等后续阶段内容不在本阶段范围。

---

## 9. 已知问题

1. **桌面验证限制**：仅在 Linux Xvfb + openbox + D-Bus headless 环境验证；未在 Windows/macOS 实机、人工键盘/多轮交互、多分辨率下验收。合成点击在该环境需要针对窗口装饰调整纵坐标；这是自动化测试环境细节，不是产品交互缺陷。
2. **桌面数据来源**：截图使用从 HTTP 取证库复制到桌面独立 DB 的真实业务数据；桌面页面通过 Tauri Commands 读取这些数据。Tauri 写命令由 `content_commands` 集成测试覆盖，但未做桌面 UI 人工全流程 CRUD 冒烟。
3. **无浏览器 E2E**：Web 页面测试基于 Vitest + Testing Library + mock `AqbClient`；没有 Playwright 等真实浏览器 E2E，真实 HTTP/桌面渲染证据分别覆盖服务端与桌面。
4. **Vite chunk 警告**：主 chunk 约 709 kB 超过 500 kB 提示，尚未做路由级代码分割；不影响功能构建。
5. **pnpm 非阻塞提示**：`@tanstack/react-table` 的 skills 包等待 approval（`pnpm approve`），安装锁文件有效，构建/测试不受影响。
6. **审核事件运行时为 0**：Phase 3 不暴露审核 API，HTTP 运行未调用审核；审核门禁/事件由领域、仓储、触发器测试覆盖。
7. **同步导入导出上限**：JSON 解码后 10 MiB、导入/导出最多 5000 行；文件读取与 Base64 处理在 WebView 主线程/内存中进行，超大文件需后续异步任务解决。
8. **OpenAPI 未同步**：见第 8 节第 6 项，属于文档集成遗留。
9. **测试环境 root/headless 变量**：桌面验证使用 `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1` 与 `GDK_BACKEND=x11`，仅用于测试环境，不应进入产品默认配置。
10. **XLSX 单元格长度限制**：Excel 单单元格上限 32767 字符，而领域允许题干/解析等最长 50000 字符；超长内容导出 XLSX 会返回校验错误（422）并提示改用 JSON，不会截断或生成损坏文件。JSON 导出不受该限制。
11. **旧版 JSON 仅含 ID 的关系字段**：兼容旧版导出的 `分类`/`knowledge_points`/`tags` 标签与路径字段；若某行只提供旧 `category_id`/`knowledge_point_ids`/`tag_ids` 而没有路径/名称，新导入按“忽略输入 ID”规则不会恢复这些关系。

---

## 10. 下一阶段计划

Phase 3 完成并经用户确认合并到 `main` 后进入 Phase 4（依据 `MIGRATION_PLAN.md` 与 `AGENT_EXECUTION.md`）：

1. 文档资料上传/解析/OCR（`aqb-document`）、文档与页管理。
2. AI Provider/模型配置、密钥存储接入、AI 出题任务与持久化 worker。
3. AI 生成题目进入 pending_review，接入 Phase 4 题审核 API/Tauri/Web 页面与审核事件列表；审核门禁复用 Phase 3 契约。
4. 题目编辑页来源资料选择器与来源快照完善。
5. 导入导出异步 job/进度/取消/下载端点（复用现有同步 codec/service）。
6. 更新 OpenAPI/API 文档与统一客户端；补充 E2E/多平台桌面验证。
7. 继续保留旧代码，不迁移旧数据库；备份恢复、设置扩展、LAN/Token 等按第 6 阶段计划推进。
8. 进入 Phase 4 前确认 AI Provider 范围、资料解析能力与后台任务模型决策。

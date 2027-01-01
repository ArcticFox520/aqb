# AQB Phase 5 阶段报告

- 阶段名称：Phase 5 — 学习业务（Learning）
- 执行日期：2027-01-02
- 分支：`phase-5-learning`（基于 `main` `46db820`）
- 阶段起点：`46db820`（`main`）
- 依据：`AGENT_EXECUTION.md` 第 5/8/9/10/11/12/13/14/18 节；[PHASE_5_DESIGN.md](PHASE_5_DESIGN.md)；[PHASE_5_PLAN.md](PHASE_5_PLAN.md)；[DOMAIN_SPECIFICATION.md](DOMAIN_SPECIFICATION.md)；[PHASE_4_REPORT.md](PHASE_4_REPORT.md)
- 当前状态：**Task 1–18 全部完成；真实引擎/假 AI HTTP 全流程、Tauri Xvfb 截图、全量门禁、独立整分支审查与修复均已完成；等待用户确认后合并（未 push/merge）**
- 任务提交：Task 1 `78a8327`、Task 2 `5fb9aa1`、Task 3 `06940ab`、Task 4 `8749de3`、Task 5 `420f853`、Task 6 `d6ccb1f`、Task 7 `13d6fb7`、Task 8 `2cb8672`、Task 9 `5a87fd7`、Task 10 `96390fc`、Task 11 `9939ad4`、Task 12 `a0a6146`、Task 13 `49b0bba`、Task 14 `658cebd`、Tasks 15–17 `f761e61`、统计图表 `90d825c`、审查修复提交与本次文档收尾提交

---

## 1. 本阶段目标

按批准的设计与计划，在既有多题型题库、版本/审核、资料解析/OCR、AI Provider/任务队列和双入口之上交付本地优先的学习闭环：

1. 练习：八种模式、预览与创建一致、固定题目版本/分值/顺序、随机种子、草稿/提交/暂停/恢复/结束/自动提交。
2. 作答与评分：客观题规则判分；主观题 AI 评分只产生待确认建议；人工确认/改分/驳回/重判/批量确认与不可变审计；AI 失败/超时/取消落 failed 记录。
3. 图片作答：上传校验、旋转/裁剪/压缩、内容读取、真实 Tesseract OCR 与视觉识别兜底、人工确认识别文本、图片评分。
4. 错题、收藏、SM-2 复习：当前确认评分派生、人工掌握/暂停不误清除、ReviewEvent 追加不可变、到期/手动会话。
5. 考试：手工/随机组卷、快照、多 attempt、交卷/超时 sweeper、确认前不泄露答案/解析/分数、确认后揭晓。
6. 统计与设置：仅 current+confirmed 口径、时区/DST、趋势/题型/知识点/错题分布、缓存重建、四项学习设置。
7. 契约与页面：HTTP API/Tauri Commands/Web 客户端/页面/导航；幂等与错误响应统一。
8. Task 18：真实引擎与假 AI 辅助服务的 HTTP 全流程、数据库与脱敏核对、Tauri 真实构建与 Xvfb 截图、全量门禁、仓库卫生、独立审查与报告。

本阶段不实现：SSE/OpenAPI、异步导入导出、备份恢复、完整设置审计、LAN Token/配对、跨平台打包（均属于 Phase 6/7，见 [PHASE_6_7_DESIGN.md](PHASE_6_7_DESIGN.md) 与 [PHASE_6_7_PLAN.md](PHASE_6_7_PLAN.md)）。

---

## 2. 已完成任务

### 2.1 Domain、Migration 6 与规则（Tasks 1–4）

- `aqb-domain::learning`：练习模式/状态、作答模式与校验、客观题判分（单选、多选部分分、判断、填空）、主观题正确性口径、SM-2 质量映射与调度、考试状态/超时/揭晓、统计切分规则。
- Migration `20270101000006_phase5_learning.sql`：答案附件/识别字段、评分记录 `current/superseded` 唯一索引與 job 唯一、评分调整/学习事件/错题/收藏/复习调度与事件/考试 attempt/统计日缓存与口径状态；ReviewEvent 与评分调整不可变触发器。
- 练习选择：八模式过滤、custom 缺失题诊断、shortage 语义、随机 seed 可重放；预览与创建使用同一选择算法。

### 2.2 练习、作答、图片与评分（Tasks 5–8）

- 练习会话：创建/列表/详情、保存答案、提交（自然幂等 + `Idempotency-Key`）、暂停/恢复/结束/自动提交；提交时生成不可变答案计划并保持固定快照；重复提交/幂等回放不重复评分/错题/复习。
- 答案图片：PNG/JPEG/WEBP 校验、大小/数量限制、UUID 落盘、SHA-256、原图/处理后内容读取、旋转/裁剪/压缩、删除、排序；图片识别 job 复用 `image_recognition`，优先 Tesseract OCR（`auto` 在无视觉绑定时可回退本地 OCR），视觉识别兜底，人工确认写入作答。
- 评分：规则评分即时 confirmed；AI 评分通过 `text_grading`/`image_grading` job 产生 `pending_confirmation`，成功/失败/超时/取消/重试耗尽/租约回收均只落一次终态并同步答案/评分；确认、改分（审计+事件）、驳回、重判（同路线：图片优先 vs 文本回退）、批量确认（逐项独立事务）；同一 job 唯一、当前评分唯一、晚到 job 栅栏拒绝。
- 错题/收藏/复习：确认评分与改分/驳回/考试纳入设置同步重算；错题已掌握不因答对消失、复发重置；收藏可见性/重复冲突/软隐藏；SM-2 事件追加、暂停恢复、人工掌握/重新学习、到期与手动会话、`review.include_exams` 只影响后续。

### 2.3 考试、统计与设置（Tasks 9–11）

- 考试：手工/随机分组组卷、候选不足诊断、创建幂等、快照冻结（题目后续编辑不影响历史题面）、多 attempt、交卷幂等、超时 sweeper（共享 bootstrap，可关闭自动交卷）；迟到手动交卷走 timeout 路径；确认前 attempt 汇总/会话详情/提交响应均裁剪分数、解析与答案；确认后揭晓。
- 统计：只取 current+confirmed 的每会话每题最新答案；趋势/题型/知识点/错题分布；时区与阈值、重建缓存；统计重建在单个 `BEGIN IMMEDIATE` 事务内完成并在写锁内复检，跨平台 IANA 时区使用内嵌 `chrono-tz`（不依赖 Linux zoneinfo 文件）。
- 设置：`GET/PUT /settings/learning`，四项学习设置、SM-2 策略、统计口径状态；阈值限定 `(0,1]`，时区必须为有效 IANA 名称。

### 2.4 HTTP/Tauri/Web（Tasks 12–17）

- `aqb-api`：完整 Phase 5 路由（练习/作答/附件/识别/评分/错题/收藏/复习/考试/统计/设置），统一 envelope/错误码/`request_id`/`Idempotency-Key`，错误响应携带 `data`；上传端点独立 body limit。
- Tauri：58 个学习命令薄适配 Application；所有 Phase 5 命令使用 `rename_all = "snake_case"` 与 Web 客户端参数一致；新增 IPC 参数/幂等契约测试。
- Web：学习契约/HTTP/Tauri/Mock/查询键；练习列表（八模式筛选、预览、seed 复用）、会话 runner（文本/结构化/图片草稿、上传即保存图片草稿、附件预览/排序/旋转/删除、识别确认、按操作生成幂等键）、阅卷列表/详情（确认/改分/驳回/重判/批量）、错题、收藏、复习、考试列表/详情/尝试、统计（Recharts 折线/柱状图）、学习设置卡片、Dashboard 学习概览、导航全部 ready；路由与交互测试。
- `recharts 3.11.3` 已安装并用于统计趋势/题型/知识点图表（此前“不可用”的 ruling 已作废）。

### 2.5 Task 18：真实环境验证、审查与收尾

- 隔离数据根 HTTP 全流程（`/tmp/phase5_http_smoke.py` + 假 OpenAI-compatible 服务）：覆盖八模式预览、混合练习提交/重复提交、主观 AI 评分成功/失败/超时/取消、改分/驳回/重判/批量、图片上传/处理/真实 Tesseract OCR/视觉识别/图片评分、错题/收藏/复习、手工与随机考试/超时 sweeper、统计/设置/重建、幂等/错误/未揭晓裁剪、数据库约束与脱敏扫描。
- 真实数据库核对：Migration 1–6 全部成功；`PRAGMA foreign_key_check` 0 违规；无重复 current 评分/最新答案；ReviewEvent 更新/删除被触发器阻止；评分调整与学习事件存在；AI 失败/取消有 failed 记录；所有 job 均终态；统计确认单位与 API 一致；DB 文本列无测试 Key/主密钥/数据根/data URL/prompt。
- Tauri debug no-bundle 构建通过；Xvfb + openbox + D-Bus（非 Wayland）隔离 app-data 启动，真实数据页面与 14 张最终截图（见 §6.5）。
- 独立 fresh subagent 审查 `main..phase-5-learning`：**3 Critical + 12 Important，全部修复并加入回归测试**（见 §6.6）；修复后全部门禁与真实运行重新通过。

---

## 3. 新增文件

- Domain/Application/Infrastructure：
  - `crates/aqb-domain/src/learning/{mod,model,answer,selection,review,exams,stats}.rs`
  - `crates/aqb-application/src/learning/{mod,dto,error,clock,time,images,jobs,repository,service}.rs`
  - `crates/aqb-infrastructure/src/learning/{mod,repository,images,ocr}.rs`
  - `migrations/20270101000006_phase5_learning.sql`
- API/Tauri：
  - `crates/aqb-api/src/learning.rs`、`crates/aqb-api/tests/phase5_api.rs`
  - `apps/desktop/src-tauri/src/commands_learning.rs`、`apps/desktop/src-tauri/tests/phase5_commands.rs`
- Web：
  - `apps/web/src/lib/contracts/{learning,exams,statistics,settings}.ts`、`apps/web/src/lib/phase5-client.test.ts`、`apps/web/src/lib/phase5-tauri-client.test.ts`
  - `apps/web/src/features/learning/{query-keys,shared,learning-settings-card,phase5-pages.test}.ts(x)`
  - `apps/web/src/features/{practice,grading,mistakes,favorites,reviews,exams,statistics}/` 页面与测试
  - `apps/web/src/app/phase5-routes.test.tsx`
- 集成测试：`crates/aqb-infrastructure/tests/phase5_{migration,practice,images,grading,review,exams,stats}.rs`
- 文档与证据：`docs/PHASE_5_DESIGN.md`、`docs/PHASE_5_PLAN.md`、本报告、`docs/screenshots/phase5-*.png`（14 张）
- 设计/计划（后续阶段）：`docs/PHASE_6_7_DESIGN.md`、`docs/PHASE_6_7_PLAN.md`

## 4. 修改文件

- `crates/aqb-application/src/lib.rs`、`crates/aqb-domain/src/lib.rs`、`crates/aqb-infrastructure/src/lib.rs`：注入/导出学习服务、仓储、处理与媒体适配。
- `crates/aqb-api/src/lib.rs`、`apps/server/src/main.rs`：注册学习路由与考试 sweeper；移除启动日志中的数据根/数据库路径。
- `apps/desktop/src-tauri/src/lib.rs`、`Cargo.toml`（workspace/依赖）、`crates/*/Cargo.toml`、`Cargo.lock`、`apps/web/package.json`、`pnpm-lock.yaml`：学习命令注册、`chrono`/`chrono-tz`、Recharts 等。
- `apps/web/src/app/App.tsx`、`apps/web/src/components/layout/nav-config.ts`、`apps/web/src/features/dashboard/dashboard-page.tsx`、`apps/web/src/features/settings/settings-page.tsx`、`apps/web/src/lib/api-contract.ts`、`apps/web/src/lib/contracts/exams.ts` 等：路由、导航、学习概览、设置、契约类型。
- 既有测试辅助/共享仓储/迁移测试因新增 Phase 5 契约做必要扩展（`crates/aqb-infrastructure/tests/ai_config.rs`、`content_api.rs` 相关调用、`database_foundation.rs` 等）。
- `NEXT_README.md`：Phase 5 完成状态、接口、数据目录与后续阶段说明。

## 5. 核心架构变化

- **学习聚合与事务边界**：正式动作在单一 `BEGIN IMMEDIATE` 事务内写主记录、追加不可变事件（`learning_events`/`review_events`/`grading_adjustments`）并同步派生（错题、复习、考试汇总、统计脏标记）；AI/OCR 仅通过持久化 job 写建议/识别文本，晚到 job 通过 `(job_id, worker_id, attempt)` 栅栏拒绝覆盖。
- **评分当前态**：每个答案最多一个 `is_current=1` 评分；改分写 adjustment + 追加事件后提升为 confirmed；驳回保留 raw、清 final；重判 supersede 旧记录并创建新 job；batch 逐项独立事务。
- **图片链路**：答案附件与评分记录解耦；`AnswerFileStore`/`AnswerImageProcessor`/`ImageOcr` 端口复用 Phase 4 文档引擎；OCR 置信度统一归一为 `[0,1]` 以匹配约束并保持跨引擎一致。
- **考试与揭晓边界**：`ExamAttemptSummary`/`PracticeSummary`/`SubmittedAnswerView` 在未确认前统一裁剪分数；`question.reveal` 仅在 attempt confirmed 时生成；迟到手动交卷与 sweeper 共用 timeout 提交计划。
- **统计口径**：仅 current+confirmed 且每会话每题取最新尝试；日缓存由单个 immediate 事务重建并在写锁内复检；IANA 时区改用内嵌 chrono-tz，Windows/macOS/Linux 行为一致。
- **Web 契约**：所有页面经 `AqbClient`（HTTP/Tauri）访问；Tauri 参数命名与 HTTP 一致；每次提交动作生成新幂等键，预览 seed 在创建时复用；图片草稿无需先输入占位文本即可上传并渲染预览。

## 6. 执行的测试与验证

### 6.1 引擎与假 AI 服务

- 真实 Tesseract 5.3.0（`chi_sim`/`eng`/`osd`）、Poppler 22.12.0（Phase 4 已安装）；答案图片 OCR 使用真实 Tesseract，中文/英文 fixture 识别含 `Linear Algebra 42`。
- 本地假 OpenAI-compatible 服务（`/tmp/phase5_fake_openai.py`，端口 18998）：支持 connectivity/structured_probe/vision_probe、text_grading、image_grading、image_recognition；`crash-model` 返回 500、`slow-model` 延迟 15s；记录每次请求类型与 Authorization 是否存在，不记录 Key/内容。
- 假 AI 请求统计：`connectivity=1`、`structured_probe=1`、`vision_probe=1`、`text_grading=13`、`image_recognition=1`、`image_grading=1`。

### 6.2 Rust 门禁

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
```

- 全部通过：**281 passed / 0 failed / 0 ignored**（65 个测试结果块）。
- 新增回归：OCR 置信度归一化、识别 auto 无视觉时走 OCR、图片/混合答案重判保持 image_grading、手动复习可选题未到期题、迟到交卷/关闭自动交卷、考试未确认分数裁剪（attempt/detail/list/submit）、阈值 `(0,1]`、跨平台 DST 时区、并发创建/保存/提交/识别/重判/考试开始与交卷/超时扫描/统计重建、Tauri snake_case 参数与幂等 IPC。
- 日志：`/tmp/phase5-final-cargo-test.log`、`/tmp/phase5-final-clippy.log`。

### 6.3 Web 门禁

```bash
pnpm install --frozen-lockfile
pnpm --dir apps/web lint
pnpm --dir apps/web typecheck
pnpm --dir apps/web test
pnpm --dir apps/web build
```

- 安装通过（`@tanstack/react-table skills` 待审批为非阻塞提示）。
- lint 0 error / 0 warning；typecheck 通过。
- test：**164 个测试 / 28 个测试文件**全部通过；build 通过（主 chunk 约 1,351 kB，>500 kB 为已知拆包优化项）。
- 日志：`/tmp/phase5-final-web-{lint,tsc,test,build}.log`。

### 6.4 真实 HTTP 与数据库核对

隔离数据根 `/tmp/aqb-phase5-http-final`、端口 18789、假 AI 端口 18998（脚本 `/tmp/phase5_http_smoke.py`，摘要 `/tmp/aqb-phase5-http-final/summary.json`）。

- 流程：health/info → Provider（Key 只返回 `has_api_key`/末 4 位）→ 3 个 Model + 2 个 Provider → 探测（含 vision）→ 五用途绑定 → 建题库/知识点/8 道多题型题（含主观/图片题）→ 八模式 preview（wrong/favorite 初始 0 后置后可用）→ 混合练习保存/提交/幂等创建与提交回放/重复提交 → 客观规则确认、主观 AI pending → 改分 4.0 确认与幂等 → 错题掌握/收藏增删改/重复冲突 → reject+regrade+confirm → batch-confirm 2 项 → crash 失败→重绑→重判确认 → 2s 超时失败 → 取消运行中 job → 图片双附件上传/真实 OCR/确认识别/旋转+裁剪+压缩/视觉识别/图片 AI 评分确认 → 复习 summary/list/events/暂停恢复掌握重开/强制到期/到期与手动会话 → 手工/随机考试、题面快照不变、多 attempt、未揭晓裁剪、提交/确认、超时 sweeper → 统计 overview/trends/knowledge-points/mistakes/rebuild → 设置更新读取 → 错误/404/422 → 数据库与脱敏扫描。
- 关键结果：客观题规则确认；主观 AI 仅 `pending_confirmation`；调整后 confirmed；复判 supersede 旧记录；失败/取消/超时均有 failed 记录且不覆盖新尝试；图片 OCR 文本含 `42`、视觉识别来源 `vision_ai`、图片评分 `pending_confirmation`→confirm；考试快照题面不变；超时 attempt `submit_reason=timeout`；统计 `answer_count` 与 DB 确认单位一致（14）；趋势 30 个日桶。
- 数据库核对：**6 条成功迁移、0 外键违规、0 重复 current/最新答案、0 重复当前评分**；ReviewEvent 更新/删除被触发器阻止；评分调整 1、学习事件 15、ReviewEvent 14、AI usage 18 行/2304 tokens；job 终态：cancelled 1、failed 2、succeeded 10。
- 脱敏扫描：281 个 API 响应、13 个 job 详情/日志、server 日志、fake AI 日志、数据库文本列均 **0 命中**（测试 API Key、`secrets/master.key`、数据根绝对路径、`data:image/`、prompt 标记）。
- 日志：`/tmp/phase5-http-smoke-final.log`、`/tmp/aqb-phase5-http-final/server.log`。

### 6.5 Tauri 构建与 Xvfb 截图

- `pnpm --dir apps/desktop tauri build --debug --no-bundle` 通过（日志 `/tmp/phase5-tauri-build-final.log`），产物加载内嵌 Web 资源。
- 使用隔离 `XDG_DATA_HOME=/tmp/aqb-phase5-desktop-xdg`，将最终 HTTP 取证数据根复制到桌面 `com.aqb.next`；Xvfb `1600x1000` + openbox + `dbus-run-session`，显式 `GDK_BACKEND=x11`、移除 `WAYLAND_DISPLAY`，窗口内容区 `1440x920`，合成点击导航并截图，共 14 张：
  - [总览](screenshots/phase5-dashboard.png)、[练习](screenshots/phase5-practice.png)、[练习会话（图片作答/OCR/评分）](screenshots/phase5-practice-session.png)
  - [阅卷](screenshots/phase5-grading.png)、[评分详情（AI 图片评分/调整）](screenshots/phase5-grading-detail.png)
  - [错题](screenshots/phase5-mistakes.png)、[收藏](screenshots/phase5-favorites.png)、[复习](screenshots/phase5-reviews.png)
  - [考试](screenshots/phase5-exams.png)、[考试详情](screenshots/phase5-exam-detail.png)、[考试尝试（已揭晓）](screenshots/phase5-exam-attempt.png)
  - [统计（Recharts）](screenshots/phase5-statistics.png)、[AI 服务商](screenshots/phase5-ai-providers.png)、[设置](screenshots/phase5-settings.png)
- 会话截图中可见真实图片预览、识别文本 `42`、两张附件与 AI 评分 `3`；评分详情显示图片评分方法、附件与调整表单；考试尝试显示已确认正式分与结果揭晓。说明：桌面取证为真实 Tauri 渲染/导航/截图级验证，页面写入由 Web 与 Tauri 命令/IPC 测试覆盖，未做人工多轮 UI CRUD。

### 6.6 独立审查与修复

fresh subagent 审查 `main..phase-5-learning`，结论：**3 Critical + 12 Important，全部修复并加入回归测试**；另确认运行取证发现的两项问题（OCR 置信度、server 路径日志）已修复。

Critical：
1. **Tauri Phase 5 命令缺少 snake_case 参数命名**：Desktop 的 `attachment_id` 无法反序列化、`idempotency_key` 被静默忽略。修复：全部 58 个学习命令加 `rename_all = "snake_case"`；新增真实 Tauri IPC 契约测试（附件参数、幂等创建重放）。
2. **OCR 置信度 0–100 与 DB `[0,1]` 约束冲突**：真实 Tesseract 识别写入失败。修复：`DocumentParserOcr` 归一化到 `[0,1]`，新增适配器回归测试。
3. **`method=auto` 在无视觉绑定时错误 409**：本地 OCR 可用也被拒绝。修复：仅 `method=vision` 因视觉不可用立即失败；auto 在 OCR 可用时继续。新增无视觉绑定的 auto OCR 测试。

Important：
4. 图片/混合答案重判要么报“图片评分尚未接入”要么错误走文本。修复：重判复用与提交一致的图片优先/文本回退路由；新增图片与混合答案重判回归。
5. 手动复习被错误限制为必须到期。修复：`due_before/due_after` 只在 `due` 模式生效；新增未到期手动会话测试。
6. 迟到手动交卷返回 409，自动交卷关闭时 attempt 永久卡住。修复：迟到交卷走 timeout 计划与 `submit_reason=timeout`；新增迟到提交及关闭自动交卷仍可提交测试。
7. 考试未确认前 `PracticeSummary`/列表/提交响应泄露部分正式分。修复：考试未 confirmed 时统一裁剪确认分数与 `SubmittedAnswerView.final_score`，详情/列表/提交一致；新增断言。
8. 练习/复习正式写事务使用 deferred BEGIN，并发下可能 500。修复：相关 7 个事务改为 `BEGIN IMMEDIATE`；新增并发创建/保存/提交/识别/重判/考试/超时扫描测试。
9. 统计重建非事务、并发读会碰撞。修复：重建在单事务内执行，`ensure_stats_current` 写锁内复检；新增并发读取+重建测试。
10. Web 练习会话复用同一提交幂等键导致后续提交回放旧响应。修复：每次提交动作生成新 key，成功后清空；新增两次提交 key 不同测试。
11. Web 练习创建缺少 knowledge/difficulty/type 必填筛选且丢弃预览 seed。修复：新增分类/知识点/题型/难度/seed 输入并纳入 selection，预览 seed 回填并在创建时复用；新增交互测试。
12. Web 图片作答无法先建空图片草稿、附件不渲染、无排序。修复：无答案上传时先保存 image 草稿；附件读取 processed 内容显示图片；增加上移/下移排序；新增上传与预览测试。
13. 主观题阈值接受 0.0 导致所有主观题算正确。修复：阈值限定 `(0,1]`；新增 0 值拒绝测试。
14. Windows 无系统 zoneinfo 导致统计静默 UTC。修复：改用内嵌 `chrono-tz` IANA 数据库；新增跨平台偏移/DST/边界测试。
15. 核心并发与契约测试缺口。修复：补齐并发创建/保存/提交/识别/重判/考试开始与交卷/超时扫描/统计重建、Tauri snake_case IPC、考试分数裁剪、图片重判、手动未到期、阈值 0 等回归测试；测试总数 270→281。

修复后重新执行：`cargo fmt --check`、全量 Clippy、Rust 全量测试 281、Web 164/28、Web build、真实 HTTP 全流程、Tauri 最终构建与截图。

### 6.7 仓库卫生

- legacy 路径（`backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/`、旧 `README.md`、`docs/openapi.json`）在 `main..phase-5-learning` 无 diff。
- `git diff --check` 通过；源代码（排除构建产物）无 TODO/FIXME；`AGENT_EXECUTION.md` 未修改。
- 临时 fixture、假 AI 服务与取证脚本仅在 `/tmp`，未提交；14 张桌面截图作为阶段证据提交。
- 未自动 push/merge。

---

## 7. 测试结果

| 检查项 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets --offline -- -D warnings` | 通过 |
| `cargo test --workspace --offline` | 通过：**281 passed / 0 failed / 0 ignored** |
| `pnpm install --frozen-lockfile` | 通过（非阻塞 skills approval 提示） |
| Web lint / typecheck | 通过 |
| Web tests | 通过：**164/164（28 文件）** |
| Web build | 通过（主 chunk 约 1,351 kB，>500 kB 警告） |
| Tauri debug no-bundle | 通过 |
| 真实 Tesseract OCR / 假 AI HTTP 全流程 | 通过：文本/图片评分、识别、失败/超时/取消、考试超时、统计等 |
| 数据库核对 | 6 迁移、0 外键/重复 current/最新、不可变触发器生效、脱敏 0 命中 |
| Tauri Xvfb 截图 | 通过：14 张 Phase 5 页面截图 |
| 独立整分支审查 | 3 Critical + 12 Important 全部修复并回归 |
| Legacy / TODO / `git diff --check` | 无改动 / 无 TODO / 通过 |

---

## 8. 未完成任务

按 Phase 5 范围明确延期（均已进入 Phase 6/7 设计计划，不属于本阶段验收）：

1. SSE/Last-Event-ID 实时任务推送；当前 Web 仍用轮询。
2. OpenAPI 生成与 TypeScript 类型校验；旧 `docs/openapi.json` 未覆盖 Phase 5。
3. 异步导入导出 job、导出下载端点与文件清理。
4. 备份列表/恢复/启动对账/自动备份/保留策略与设置审计。
5. LAN Token/配对、Origin/CORS、CIDR、限流、安全日志与维护模式/优雅关闭增强。
6. 统一设置白名单/审计/版本与完整设置页。
7. Windows/Linux 便携版打包、CI、离线资源与许可证；macOS 不纳入。
8. 真实外部 AI 凭据与联网验收（本阶段使用本地假 OpenAI-compatible 服务）。
9. 图片裁剪/压缩的 Web 表单控件（服务端/API 已支持；页面提供旋转/排序/删除与预览）。
10. 更复杂的桌面 UI 多轮人工 CRUD 冒烟（当前为 Tauri 渲染/导航/截图 + 命令/IPC/Web 测试）。

## 9. 已知问题

1. **OCR 精度依赖外部引擎与语言包**：真实 fixture 中英文/数字可读，中文行存在近似误识；OCR 置信度现统一为 0–1，极端不识别时附件标记 failed 需人工填写。
2. **Tauri 验证边界**：仅在 Linux headless Xvfb + openbox + D-Bus 下验证渲染/导航/截图；未做 Windows/macOS 实机 UI CRUD（Phase 7 范围）；桌面数据来自同轮 HTTP 取证数据根复制。
3. **Web 打包体积**：Recharts 等使主 chunk 约 1.35 MB，超过 500 kB 警告，可在 Phase 6/7 做路由级拆包。
4. **无外部 AI 真实验收**：假服务覆盖成功/失败/超时/取消与视觉/JSON/usage，但不代表特定云厂商的兼容性；超时/重试语义需真实 Provider 进一步验证。
5. **Tauri 参数命名约定**：本模块使用 snake_case；如未来新命令沿用 camelCase，需要与 Web 客户端保持一致并更新契约测试。
6. **Clippy 例外**：`aqb-infrastructure/src/learning/repository.rs` 对 `explicit_auto_deref` 添加了模块级 allow（sqlx `Transaction` 需要显式重借用为连接执行器，自动解引用会破坏 `Executor` trait 解析），代码中有注释说明。
7. **旧代码未归档**：旧 `backend/` 等保持原样，未删除/未修改；归档需用户明确确认（Phase 7/后续）。
8. **未 push/merge**：所有改动仅在本地 `phase-5-learning` 分支。

## 10. 下一阶段计划

按已批准的 [PHASE_6_7_DESIGN.md](PHASE_6_7_DESIGN.md) 与 [PHASE_6_7_PLAN.md](PHASE_6_7_PLAN.md) 继续：

- **Phase 6**：Migration 7（`job_events`/`settings_audit`/`export_files`）、数据根单实例锁与共享写门控、统一设置白名单/审计、备份恢复与启动对账/调度、SSE（append-only 事件 + Last-Event-ID + 快照兜底）、OpenAPI（`utoipa` + `openapi-typescript`，产物 `docs/openapi-next.json`/生成 TS 类型）、异步导入导出、LAN Bearer Token/CORS/CIDR/限流/安全日志、静态 Web 与优雅关闭/维护模式、Tauri 门控与页面接入；完成 Phase 6 报告。
- **Phase 7**：Windows/Linux 便携版（zip/tar.gz）构建脚本/CI、Linux 本机真实构建与启动验证、Windows CI 产物并明确标注本机未实测；离线资源与许可证说明；不制作安装器，macOS 不纳入；旧代码不归档；完成 Phase 7 报告与最终审查。
- 合并前等待用户明确确认；不自动 push/merge。

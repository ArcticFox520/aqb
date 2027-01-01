# AQB Phase 3 实施计划：题库核心

> **For agentic workers:** REQUIRED SUB-SKILL: Use `executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. If a task is delegated, use `subagent-driven-development`.

**Goal:** 交付可真实使用的题库核心：题库/分类/知识点/标签 CRUD、7 种题型与答案校验、题目版本历史与恢复、来源追踪、审核门禁、JSON/XLSX 导入导出，以及 React 题库/题目/分类/知识点页面。

**Architecture:** Domain 负责 7 题型规则、快照和审核状态机；Application 定义 Repository/Codec 端口与 `ContentService` 用例；Infrastructure 用 SQLite 事务实现数据访问与 JSON/XLSX codec；Axum 与 Tauri Commands 只做薄适配；React 页面经统一 `AqbClient` 访问同一 Application。所有多行写入在 Infrastructure 的单事务/条件 UPDATE 中完成；内层不依赖 SQLx/Axum/Tauri。

**Tech Stack:** Rust 1.94+ / SQLx 0.9 SQLite / Axum 0.8 / Tauri 2 / React 19 / TypeScript / Vite 8 / Tailwind 4 / Base Nova / TanStack Query / TanStack Table / React Hook Form / Zod / Sonner / calamine 0.41 / rust_xlsxwriter 0.109。

**Spec:** `AGENT_EXECUTION.md`（第 13/14/18 节及全局约束）、`docs/MIGRATION_PLAN.md` Phase 3、`docs/DOMAIN_SPECIFICATION.md`（第 2.1/3.1/3.2/4/5.10/6/10 节）、`docs/FEATURE_MATRIX.md` A-01..A-11 与 F-01。

> **执行状态（2027-01-01）**：Tasks 1–12 已完成，全量 Rust/Web 门禁（Rust 107/107、Web 74/74）、真实 HTTP/桌面运行取证与独立分支审查（7 项 Important 全部修复）已完成；实现与验证结果见 [PHASE_3_REPORT.md](PHASE_3_REPORT.md)。
>
> 任务提交：Task 1 `d6843db`、Task 2 `f4212f5`、Task 3 `1aa866c`、Task 4 `21b14fd`、Task 5 `8d12a92`、Task 6 `cb36e92`、Task 7 `21b2f41`、Task 8 `784d69e`、Task 9 `8e07000`、Task 10 `9ae7719`、Task 11 `8ef2b06`、计划 `d8088e4`、Web 表单告警清理 `55bfc94`、独立审查修复 `3032247`。

## Global Constraints

- 旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 不修改、不删除；旧数据/旧 `AQB_*`/旧 `.env`/旧主密钥不读取、不迁移。
- 新代码只在 `crates/` 与 `apps/`；Domain/Application 不依赖 SQLx、Axum、Tauri。
- SQLite 迁移只增不改；当前已有 `20270101000001`..`0003`，Phase 3 新增 `20270101000004_phase3_content.sql`。
- 用户可见的业务校验/冲突消息使用中文；成功 envelope 仍为 `{code:0,message:"success",data,request_id}`；错误使用统一 envelope 与稳定 `ErrorCode`。
- 不新增 LAN 暴露；服务器仍只允许回环；不引入认证/多用户（Phase 6）。
- 不把未完成模块伪装成已完成；没有 AI 生成/worker/练习页面。

## Phase 3 决策（实现前冻结）

1. **API 路径**：使用目标文档的 `/api/v1/question-banks`、`/api/v1/categories`、`/api/v1/knowledge-points`、`/api/v1/tags`、`/api/v1/questions`；不复制旧 `/api/v1/banks`。前端页面路径用 `/banks`、`/questions`、`/categories`、`/knowledge-points`。
2. **并发控制**：给 `question_banks`、`categories`、`knowledge_points`、`questions`、`question_tags` 增加 `revision`（默认 1）；所有更新/删除/恢复必须携带 `expected_revision`，条件 UPDATE 不匹配返回 409/`Conflict`，不静默覆盖。
3. **7 题型**：`single_choice`、`multiple_choice`、`true_false`、`fill_blank`、`short_answer`、`calculation`、`comprehensive`。选项 `key/text` 修剪后非空且 key 唯一；选择题至少 2 项；非选择题禁止非空选项；单选答案是选项 key；多选为非空、无重复、均有效的 key 数组；判断是 bool；填空为非空字符串数组或仅 `reference_answer`（非列表 answer_json 即使有 reference 也拒绝）；简答/计算/综合必须非空 `reference_answer`；`default_score > 0`；评分标准每项 `point` 非空、`score >= 0`。
4. **名称规则**：题库/分类/知识点/标签名称修剪后非空并限制长度；题库/分类/知识点按旧规则区分大小写唯一，标签保持 NOCASE 唯一。删除分类/题库/知识点/标签都是软删除；标签唯一索引改为仅对 `deleted_at IS NULL` 生效。
5. **审核门禁**：手动/导入题为 `approved`；AI 生成（Phase 4 调用）必须 `pending_review`；只有 `pending_review` 可 confirm/reject；reject 必须有非空原因（≤2000）；审核不生成题目版本；每次审核写 `question_review_events`。默认题目查询只显示 `approved + active + deleted_at IS NULL`；`review_status=all`/`status=all` 仅是显式逃生口。Phase 3 只实现 Domain/Application/Repository 门禁，不新增通用审核 HTTP/Tauri 入口（Phase 4 生成流程接入）。
6. **版本**：每次有效内容/关系变化生成新版本；无变化不生成；恢复版本总是生成新版本（`change_type=restore`）；版本行 append-only（DB 触发器禁止 UPDATE/DELETE）；快照自包含内容、关系 ID+名称、来源和 `snapshot_version=1`；版本比较忽略关系名称和排序，但保留关系 ID/主知识点集合与内容/来源。
7. **软删除/恢复**：题目 `DELETE` = `deleted_at` + `status=archived`；`POST .../restore` 恢复 active 并重新校验当前引用；题目详情/版本历史可读取软删除题，修改/删除/恢复版本要求未删除；题库/分类/知识点/标签无 restore 端点（保持旧行为）。
8. **知识点合并**：源/目标必须同题库且 active、未删除；禁止自身/后代成环；只迁移 active 未删除子节点；目标存在同名 active 子节点则 409；迁移题目关联并合并主知识点（任一来源为主则目标为主）；源置 `merged` + `merged_into_id`；版本快照不重写，恢复版本时沿 `merged_into_id` 解析到 active 目标。
9. **导入导出**：Phase 3 实现**同步** JSON/XLSX 导入导出（无后台 job/进度/下载端点；Phase 4/6 再把相同 codec/service 接到 worker）。JSON 上限 10 MiB 解码后 / 5000 行；导出上限 5000 行。导入强制目标题库、`approved`、`created_via=import`、`change_type=import`，忽略输入 ID/版本/审核状态；逐行独立事务，返回 `imported/failed/errors[{row,message}]`。XLSX 支持旧 23 列布局导入；导出写 **v2**：旧 23 列 + `选项JSON`、`参考答案`、`来源资料ID`、`来源摘录`、`格式版本`（值 2）。知识点列在 v2 写 `/` 路径，标签 `;` 分隔，分类 `/` 路径；v1 的 `name(id)` 若能解析到现有 active 知识点 ID 则接受，否则报错。旧 XLSX 的 A–F 选项限制保留，v2 用 `选项JSON` 保证无损往返。
10. **批量编辑**：旧系统没有题目批量删除/移动/打标签，Phase 3 不新增；导入是本阶段唯一的批量创建，报告为未实现范围。
11. **来源**：题目/知识点保留来源字段与快照；手动/导入可带 `source_document_id`（资料存在且未删除时由服务端生成 `{document_id,title,original_filename,page_numbers}` 快照）；也允许无资料的来源页码/摘录（快照为 NULL）；来源编辑不可变（版本恢复除外）；Phase 3 题目编辑页只展示来源，不提供资料选择器（Phase 4 接入）。
12. **列表语义**：题库/分类/知识点/标签列表不分页；题目分页（默认 20，1..=200）与版本历史列表不分页；题目过滤包含 bank/category 子树/KP/tag/type/difficulty/review/status/include_deleted/origin/ai/source/q/from/to/sort/order；q 使用转义 LIKE；`difficulty` 排序按 easy<medium<hard 语义；默认排序 `created_at desc, id`。
13. **XLSX 库**：`calamine = "0.41.0"` 读取，`rust_xlsxwriter = "0.109.0"` 写入；`base64` 用于 API/Tauri 文件传输。

## Review Focus

以下输入/失败模式最可能伤害真实用户，必须在对应任务测试中固定：

1. **过期 revision 的并发编辑/删除**：两个页面/两次点击基于同一 revision 修改，后写必须 409 且不能覆盖或删除先写结果。
2. **树/合并的环与跨题库引用**：分类移动到后代、知识点合并到自身后代、跨题库父节点/知识点/分类/来源资料，必须显式失败且事务回滚。
3. **版本历史与恢复**：仅关系顺序/名称变化不产生新版本；实际内容/关系变化产生新版本；恢复旧版本生成新版本且失效/已合并引用按决策 8/7 处理，历史版本行不可修改。
4. **AI 审核门禁**：AI 题初始 pending，默认列表/导出不可见；只有 pending 可审核；reject 必须有原因；审核写事件且不生成版本。
5. **导入导出的坏数据与兼容性**：空文件、超限、非法 JSON/XLSX、混合成功/失败行、强制属性、标签自动创建、分类/知识点路径、v1 表头、v2 `选项JSON`/参考答案往返、旧 `name(id)` 知识点引用必须处理明确且不泄露路径/密钥。

---

## Planned File Structure

```text
crates/aqb-domain/src/content/
  mod.rs bank.rs category.rs knowledge_point.rs tag.rs question.rs version.rs validation.rs
crates/aqb-domain/tests/question_rules.rs

crates/aqb-application/src/content/
  mod.rs error.rs dto.rs repository.rs service.rs codec.rs
crates/aqb-application/src/lib.rs (Application::with_content/content, mod content)

crates/aqb-infrastructure/src/content/
  mod.rs repository.rs taxonomy.rs questions.rs io_json.rs io_xlsx.rs codec.rs
crates/aqb-infrastructure/tests/content_taxonomy.rs
crates/aqb-infrastructure/tests/content_questions.rs
crates/aqb-infrastructure/tests/content_service.rs
crates/aqb-infrastructure/tests/content_io.rs
migrations/20270101000004_phase3_content.sql

crates/aqb-api/src/content/{mod.rs,taxonomy.rs,questions.rs}
crates/aqb-api/tests/content_api.rs
crates/aqb-common/src/lib.rs (CommandError)
apps/desktop/src-tauri/src/commands_content.rs
apps/desktop/src-tauri/tests/content_commands.rs

apps/web/src/lib/contracts/content.ts
apps/web/src/lib/api-contract.ts (AqbClient extensions)
apps/web/src/lib/http-client.ts
apps/web/src/lib/tauri-client.ts
apps/web/src/lib/base64.ts
apps/web/src/lib/query-keys.ts
apps/web/src/lib/tree.ts
apps/web/src/lib/download.ts
apps/web/src/test/mock-client.ts
apps/web/src/components/query-state.tsx
apps/web/src/components/data-table/ (if used)
apps/web/src/features/question-banks/
apps/web/src/features/questions/
apps/web/src/features/categories/
apps/web/src/features/knowledge-points/
apps/web/src/features/tags/
apps/web/src/components/ui/{input,label,textarea,select,checkbox,dialog,alert-dialog,table,sonner}.tsx
docs/PHASE_3_REPORT.md
docs/screenshots/phase3-*.png
```

---

### Task 1: Domain content model and 7-type validation

**Files:**
- Create: `crates/aqb-domain/src/content/{mod,bank,category,knowledge_point,tag,question,version,validation}.rs`
- Modify: `crates/aqb-domain/src/lib.rs`, `crates/aqb-domain/Cargo.toml` (add `serde.workspace = true`)
- Test: `crates/aqb-domain/tests/question_rules.rs`

**Interfaces:**
- Domain entities (all derive `Debug, Clone, PartialEq, Serialize, Deserialize`; enums also `Copy, Eq` where possible and `#[serde(rename_all = "snake_case")]`):
  - `QuestionBank { id, name, description, sort_order: i32, status: BankStatus, revision: i64, created_at, updated_at, deleted_at }`
  - `Category { id, bank_id, parent_id, name, description, sort_order, revision, created_at, updated_at, deleted_at }`
  - `KnowledgePoint { id, bank_id, parent_id, name, description, origin: KnowledgeOrigin, source_ai_job_id, source_document_id, source_page_numbers: Vec<i64>, source_snapshot: Option<Value>, source_excerpt, status: KnowledgeStatus, merged_into_id, sort_order, revision, created_at, updated_at, deleted_at }`
  - `QuestionTag { id, name, revision, created_at, updated_at, deleted_at }`
  - `QuestionOption { key, text }`, `ScoringPoint { point, score: f64, #[serde(default)] description: Option<String> }`, `NamedRef { id, name }`, `QuestionSourceSnapshot { document_id, title, original_filename, page_numbers: Vec<i64> }`, `QuestionSource { document_id: Option<String>, page_numbers: Vec<i64>, snapshot: Option<QuestionSourceSnapshot>, excerpt: Option<String> }`, `QuestionKnowledgePoint { id, name, is_primary: bool }`
  - `Question { id, bank_id, category_id, question_type, stem, options: Vec<QuestionOption>, answer_json: Option<Value>, reference_answer, explanation, difficulty, default_score: f64, scoring_rubric: Vec<ScoringPoint>, review_status: ReviewStatus, status: QuestionStatus, created_via: QuestionOrigin, ai_generated: bool, ai_generation_job_id, source: QuestionSource, knowledge_points: Vec<QuestionKnowledgePoint>, tags: Vec<NamedRef>, current_version_no: i64, revision: i64, reviewed_at, rejected_reason, created_at, updated_at, deleted_at }`
  - `QuestionDraft { question_type, stem, options, answer_json, reference_answer, explanation, difficulty, default_score, scoring_rubric, category_id, knowledge_point_ids: Vec<String>, primary_knowledge_point_id, tag_ids: Vec<String>, source: QuestionSource }` and `QuestionContent` (same fields after validation/normalization).
  - `QuestionVersionSnapshot { snapshot_version: i64, bank_id, category_id, question_type, stem, options, answer_json, reference_answer, explanation, difficulty, default_score, scoring_rubric, knowledge_points: Vec<QuestionKnowledgePoint>, tags: Vec<NamedRef>, source: QuestionSource }`
  - `QuestionVersion { id, question_id, version_no: i64, snapshot: QuestionVersionSnapshot, snapshot_version: i64, change_type: ChangeType, change_note, created_at }`
  - `QuestionReviewEvent { id, question_id, action: ReviewAction, from_status, to_status, reason, created_at }`
  - Enums and required methods: `BankStatus`, `KnowledgeOrigin`, `KnowledgeStatus`, `QuestionType`, `Difficulty`, `ReviewStatus`, `QuestionStatus`, `QuestionOrigin`, `ChangeType`, `ReviewAction`; each has `as_str()` and `parse(&str) -> Option<Self>`.
  - `ValidationError { message: String }` with `Display`/`Error`; `normalize_name(raw: &str, field: &str) -> Result<String, ValidationError>`; `QuestionContent::validate(draft: QuestionDraft) -> Result<QuestionContent, ValidationError>`; `QuestionVersionSnapshot::content_matches(&self, other: &Self) -> bool`; `QuestionOrigin::initial_review_status(self) -> ReviewStatus` (Manual/Import => Approved, Ai => PendingReview).
  - Bounds: names ≤200 chars (tag ≤100); stem ≤50_000; explanation/reference/excerpt ≤50_000; option key ≤16/text ≤2_000; scoring point ≤2_000/description ≤10_000; description ≤10_000. Over-limit or empty required text is `ValidationError`.
  - Multiple/single choice options/answer rules exactly as decisions 3; `QuestionContent::validate` trims names/option fields, removes empty optional strings, sorts/dedupes `knowledge_point_ids`/`tag_ids` and `source.page_numbers`; primary must be in KP list; non-choice `options` must be empty; no source snapshot validation here (application does).

**Steps:**
- [ ] Write failing tests in `question_rules.rs`: `question_types_enforce_answer_contracts` (positive + negative for all 7 types; assert `ValidationError`), `question_content_normalizes_and_bounds_fields` (trimming, score/rubric bounds, primary membership, page numbers sorted/deduped), `version_snapshots_ignore_relation_names_and_order_but_detect_content_changes`, `review_initial_status_and_transition_rules` (manual/import approved, AI pending; only pending confirm/reject; reject requires reason), `enum_string_conversions_roundtrip`.
- [ ] Run `cargo test -p aqb-domain --test question_rules`; expect compile failure because content module/types do not exist.
- [ ] Implement domain types/validation and export from `lib.rs`; add `serde` dependency.
- [ ] Run `cargo fmt --all -- --check`, `cargo clippy -p aqb-domain --all-targets -- -D warnings`, `cargo test -p aqb-domain`; expect pass.
- [ ] Commit `feat: add phase 3 content domain rules`.

---

### Task 2: Migration 4 and taxonomy repository

**Files:**
- Create: `migrations/20270101000004_phase3_content.sql`
- Modify: `crates/aqb-application/src/repositories.rs` (`RepositoryError::NotFound`), create `crates/aqb-application/src/content/{mod,error,dto,repository}.rs`
- Create: `crates/aqb-infrastructure/src/content/{mod,repository,taxonomy}.rs`
- Modify: `crates/aqb-infrastructure/src/lib.rs`
- Test: `crates/aqb-infrastructure/tests/content_taxonomy.rs`; extend `crates/aqb-infrastructure/tests/database_foundation.rs`

**Interfaces:**
- Migration 4 contents (additive, no table rebuild):
  - `ALTER TABLE` revision columns (`INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1)`) on `question_banks`, `categories`, `knowledge_points`, `questions`, `question_tags`.
  - `ALTER TABLE question_tags ADD COLUMN deleted_at INTEGER`; drop/recreate `uq_question_tags_name_nocase` as partial `WHERE deleted_at IS NULL`; add `idx_question_tags_deleted_at`.
  - `ALTER TABLE question_versions ADD COLUMN snapshot_version INTEGER NOT NULL DEFAULT 1 CHECK (snapshot_version >= 1)`.
  - New table `question_review_events (id TEXT PK, question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE CASCADE, action TEXT CHECK (action IN ('confirm','reject')), from_status TEXT NOT NULL, to_status TEXT NOT NULL, reason TEXT, created_at INTEGER NOT NULL, CHECK (from_status='pending_review'), CHECK ((action='confirm' AND to_status='approved') OR (action='reject' AND to_status='rejected')), CHECK (action<>'reject' OR (reason IS NOT NULL AND length(trim(reason))>0)))`; index `(question_id, created_at)`.
  - Triggers: append-only `question_versions` (UPDATE/DELETE abort), append-only `question_review_events` (UPDATE/DELETE abort); `questions` bank_id immutable on update; `questions` AI insert must be `pending_review` (`created_via='ai' OR ai_generated=1`); category/KP parent must be same-bank, non-deleted (KP active), self/descendant-cycle rejected (recursive CTE; insert+update triggers); KP `merged` requires non-null `merged_into_id` pointing to same-bank active non-deleted non-self target, non-merged has NULL; question `category_id` must be same-bank non-deleted; `question_knowledge_points` must target same-bank active non-deleted KP; `question_tag_relations` must target non-deleted tag.
  - Indexes: `idx_categories_tree(bank_id,parent_id,sort_order,id)`, `idx_knowledge_points_tree(bank_id,parent_id,sort_order,id)`, `idx_questions_bank_deleted_created(bank_id,deleted_at,created_at)`, `idx_questions_bank_category_deleted(bank_id,category_id,deleted_at)`.
- Application ports (Task 2 defines `TaxonomyRepository`; Task 3 adds `QuestionRepository`):
  ```rust
  #[async_trait]
  pub trait TaxonomyRepository: Send + Sync {
    async fn list_banks(&self, status: Option<BankStatus>) -> Result<Vec<QuestionBank>, RepositoryError>;
    async fn get_bank(&self, id: &str) -> Result<Option<QuestionBank>, RepositoryError>;
    async fn create_bank(&self, name: &str, description: Option<&str>, sort_order: i32, now_ms: i64) -> Result<QuestionBank, RepositoryError>;
    async fn update_bank(&self, id: &str, expected_revision: i64, name: &str, description: Option<&str>, sort_order: i32, status: BankStatus, now_ms: i64) -> Result<QuestionBank, RepositoryError>;
    async fn delete_bank(&self, id: &str, expected_revision: i64, now_ms: i64) -> Result<(), RepositoryError>;
    async fn list_categories(&self, filter: &CategoryFilter) -> Result<Vec<Category>, RepositoryError>;
    async fn get_category(&self, id: &str) -> Result<Option<Category>, RepositoryError>;
    async fn create_category(&self, bank_id: &str, parent_id: Option<&str>, name: &str, description: Option<&str>, sort_order: i32, now_ms: i64) -> Result<Category, RepositoryError>;
    async fn update_category(&self, id: &str, expected_revision: i64, name: &str, description: Option<&str>, sort_order: i32, parent_id: Option<&str>, now_ms: i64) -> Result<Category, RepositoryError>;
    async fn delete_category(&self, id: &str, expected_revision: i64, now_ms: i64) -> Result<(), RepositoryError>;
    async fn list_knowledge_points(&self, filter: &KnowledgePointFilter) -> Result<Vec<KnowledgePoint>, RepositoryError>;
    async fn get_knowledge_point(&self, id: &str) -> Result<Option<KnowledgePoint>, RepositoryError>;
    async fn create_knowledge_point(&self, bank_id: &str, parent_id: Option<&str>, name: &str, description: Option<&str>, sort_order: i32, now_ms: i64) -> Result<KnowledgePoint, RepositoryError>;
    async fn update_knowledge_point(&self, id: &str, expected_revision: i64, name: &str, description: Option<&str>, sort_order: i32, parent_id: Option<&str>, now_ms: i64) -> Result<KnowledgePoint, RepositoryError>;
    async fn delete_knowledge_point(&self, id: &str, expected_revision: i64, now_ms: i64) -> Result<(), RepositoryError>;
    async fn merge_knowledge_points(&self, source_id: &str, target_id: &str, source_expected_revision: i64, target_expected_revision: i64, now_ms: i64) -> Result<KnowledgePoint, RepositoryError>;
    async fn list_tags(&self) -> Result<Vec<QuestionTag>, RepositoryError>;
    async fn get_tag(&self, id: &str) -> Result<Option<QuestionTag>, RepositoryError>;
    async fn create_tag(&self, name: &str, now_ms: i64) -> Result<QuestionTag, RepositoryError>;
    async fn update_tag(&self, id: &str, expected_revision: i64, name: &str, now_ms: i64) -> Result<QuestionTag, RepositoryError>;
    async fn delete_tag(&self, id: &str, expected_revision: i64, now_ms: i64) -> Result<(), RepositoryError>;
  }
  ```
  `CategoryFilter { bank_id: Option<String>, parent_id: Option<String> }`; `KnowledgePointFilter { bank_id, parent_id, status: Option<KnowledgeStatus>, document_id: Option<String>, q: Option<String>, include_deleted: bool }`. `RepositoryError::NotFound(String)` added; `Conflict` for duplicate/delete-guard/revision conflicts; `InvalidData` for malformed DB.
  列表顺序固定为 `sort_order, name, id`（题库/分类/知识点）；标签按 `name COLLATE NOCASE, id`；所有 taxonomy 列表排除 `deleted_at IS NOT NULL`（`KnowledgePointFilter.include_deleted=true` 供内部版本恢复解析）。
- `SqliteContentRepository` in `aqb-infrastructure` implements taxonomy methods; `create_tag` used internally by service. `update_*` conditional `WHERE id=? AND revision=? AND deleted_at IS NULL`; zero rows after checking existence returns NotFound/Conflict.

**Steps:**
- [ ] Write migration tests first in `database_foundation.rs`: add `question_review_events` to `EXPECTED_TABLES`, extend upgrade test to expect `20270101000004`, assert columns/indexes, and add trigger probe tests (immutable version, AI pending insert, cross-bank question category/KP, category/KP cycle, KP merge consistency, tag soft-delete unique).
- [ ] Run `cargo test -p aqb-infrastructure --test database_foundation`; expect red (missing migration/expected table/version).
- [ ] Write `content_taxonomy.rs` tests: bank CRUD/duplicate/delete guards/revision conflict/status; category cycle/cross-bank/sibling uniqueness/delete guard; KP tree/merge/child conflict/primary/link migration/merged edit rejection; tag NOCASE/soft-delete/relation cleanup/revision. Use temp DB + `SqliteContentRepository`.
- [ ] Implement migration 4, `TaxonomyRepository` trait, `SqliteContentRepository` taxonomy SQL; extend `RepositoryError`; map unique/FK/check errors to Conflict/Validation appropriately. Add `content` module exports.
- [ ] Run `cargo fmt --all -- --check`, `cargo clippy -p aqb-application -p aqb-infrastructure --all-targets -- -D warnings`, `cargo test -p aqb-infrastructure --test database_foundation --test content_taxonomy`. Expect pass.
- [ ] Commit `feat: add phase 3 content migration and taxonomy repository`.

---

### Task 3: Question repository, versions and review events

**Files:**
- Modify: `crates/aqb-application/src/content/{dto,repository}.rs`, `mod.rs`
- Create: `crates/aqb-infrastructure/src/content/questions.rs`; modify `repository.rs`
- Test: `crates/aqb-infrastructure/tests/content_questions.rs`

**Interfaces:**
- Application DTOs used by repository/service:
  - `List<T> { items: Vec<T>, total: i64 }`, `Page<T> { items: Vec<T>, total: i64, page: i64, page_size: i64 }`.
  - `QuestionFilter { bank_id, category_id, include_subcategories: bool (default true), knowledge_point_id, tag_id, #[serde(rename="type")] question_type: Option<QuestionType>, difficulty, review_status: Option<ReviewFilter>, status: Option<QuestionStatusFilter>, include_deleted: bool, created_via: Option<QuestionOrigin>, ai_generated: Option<bool>, source_document_id, q, #[serde(rename="from")] from_ms, #[serde(rename="to")] to_ms, sort: QuestionSort, order: SortOrder, page: i64, page_size: i64 }`. `ReviewFilter { PendingReview, Approved, Rejected, All }`, `QuestionStatusFilter { Active, Archived, All }`, `QuestionSort { CreatedAt, UpdatedAt, Difficulty, DefaultScore }`, `SortOrder { Asc, Desc }`. Defaults: include_subcategories true, sort CreatedAt, order Desc, page 1, page_size 20.
  - `NewQuestionRecord { bank_id, content: QuestionContent, snapshot: QuestionVersionSnapshot, origin: QuestionOrigin, review_status: ReviewStatus, ai_generation_job_id: Option<String>, change_note: Option<String>, now_ms: i64 }`; `UpdateQuestionRecord { expected_revision: i64, content: QuestionContent, snapshot: QuestionVersionSnapshot, change_type: ChangeType, change_note: Option<String>, now_ms: i64 }`.
  - `QuestionRepository` methods: `list_questions(&QuestionFilter) -> Page<Question>`; `get_question(id) -> Option<Question>`; `create_question(&NewQuestionRecord) -> Question`; `update_question(id, &UpdateQuestionRecord) -> Question`; `delete_question(id, expected_revision, now_ms) -> ()`; `restore_question(id, expected_revision, now_ms) -> Question`; `list_versions(question_id) -> Vec<QuestionVersion>`; `get_version(question_id, version_no) -> Option<QuestionVersion>`; `review_question(id, expected_revision, action: ReviewAction, reason: Option<&str>, now_ms) -> Question`; `lookup_document_source(document_id) -> Option<QuestionSourceSnapshot>`. (All return `Result<_, RepositoryError>`.)
- Persistence semantics:
  - `get_question` returns deleted rows too; relation names resolved; relations ordered by id; `tags` by id. `list_questions` applies default review approved/status active unless `Some(All)`, excludes deleted unless `include_deleted`, category subtree via recursive CTE, LIKE escaping, semantic difficulty sort, page/page_size clamped 1..=200, stable tie-breaker `id`.
  - `create_question` inserts question + version 1 + relations in one transaction; `update_question` conditionally updates revision, increments `current_version_no`, inserts next version + replaces relations in one transaction; `review_question` conditional `review_status='pending_review'`, sets reviewed_at/rejected_reason, inserts review event; no version changes.
  - `lookup_document_source` returns document id/title/original_filename only if document exists and `deleted_at IS NULL`.
  - Snapshot JSON parsing validates `snapshot_version`; malformed -> `InvalidData`.

**Steps:**
- [ ] Write failing tests in `content_questions.rs`: `question_crud_creates_version_and_relations`, `updates_require_revision_and_append_versions_with_relations`, `soft_delete_restore_and_mutations_follow_status`, `list_filters_pagination_search_and_default_review`, `review_gate_writes_event_and_requires_pending`, `version_rows_and_document_source_lookup` (append-only trigger/lookup/snapshot version).
- [ ] Run `cargo test -p aqb-infrastructure --test content_questions`; expect red.
- [ ] Implement `QuestionRepository`, SQL in `questions.rs`, DTOs/filters, error mappings.
- [ ] Run fmt/clippy/tests; expect pass.
- [ ] Commit `feat: add question persistence versions and review events`.

---

### Task 4: ContentService application use cases

**Files:**
- Create: `crates/aqb-application/src/content/{service,error}.rs`; extend `dto.rs`, `mod.rs`
- Modify: `crates/aqb-application/src/lib.rs` (add `content: Option<Arc<ContentService>>`, `with_content`, `content()`), `Cargo.toml` (no new external deps beyond workspace)
- Test: `crates/aqb-infrastructure/tests/content_service.rs`

**Interfaces:**
- Request DTOs (all `Serialize, Deserialize`; defaults where noted):
  - `CreateBank { name, #[serde(default)] description, #[serde(default)] sort_order: i32 }`; `UpdateBank { expected_revision, name, description, sort_order, status }`.
  - `CreateCategory { bank_id, parent_id, name, description, sort_order }`; `UpdateCategory { expected_revision, name, description, sort_order, parent_id }`.
  - `CreateKnowledgePoint { bank_id, parent_id, name, description, sort_order }`; `UpdateKnowledgePoint { expected_revision, name, description, sort_order, parent_id }`; `MergeKnowledgePoints { target_id, source_expected_revision, target_expected_revision }`.
  - `CreateTag { name }`; `UpdateTag { expected_revision, name }`.
  - `CreateQuestion { bank_id, category_id, #[serde(rename="type")] question_type, stem, #[serde(default)] options, #[serde(default)] answer_json, #[serde(default)] reference_answer, #[serde(default)] explanation, #[serde(default="default_difficulty")] difficulty, #[serde(default="default_score")] default_score, #[serde(default)] scoring_rubric, #[serde(default)] knowledge_point_ids, #[serde(default)] primary_knowledge_point_id, #[serde(default)] tag_ids, #[serde(default)] source_document_id, #[serde(default)] source_page_numbers, #[serde(default)] source_excerpt }`; `UpdateQuestion { expected_revision, category_id, question_type, stem, options, answer_json, reference_answer, explanation, difficulty, default_score, scoring_rubric, knowledge_point_ids, primary_knowledge_point_id, tag_ids, #[serde(default)] change_note }`; `ReviewQuestion { expected_revision, action, reason }`; `RevisionRequest { expected_revision }`.
  - `default_difficulty() -> Difficulty::Medium`, `default_score() -> 1.0`. `QuestionType`/`Difficulty` serde names snake_case; `type` field aliases.
- `ContentService { taxonomy: Arc<dyn TaxonomyRepository>, questions: Arc<dyn QuestionRepository> }` with `new(taxonomy, questions)` (Task 5 adds codec argument). Methods:
  - `list_banks(status)`, `get_bank(id)`, `create_bank(CreateBank)`, `update_bank(id, UpdateBank)`, `delete_bank(id, expected_revision)`;
  - `list_categories(CategoryFilter)`, `get_category(id)`, `create_category`, `update_category(id, UpdateCategory)`, `delete_category(id, expected_revision)`;
  - `list_knowledge_points(KnowledgePointFilter)`, `get_knowledge_point(id)`, `create_knowledge_point`, `update_knowledge_point(id, UpdateKnowledgePoint)`, `delete_knowledge_point(id, expected_revision)`, `merge_knowledge_points(source_id, MergeKnowledgePoints)`;
  - `list_tags()`, `get_tag(id)`, `create_tag(CreateTag)`, `update_tag(id, UpdateTag)`, `delete_tag(id, expected_revision)`;
  - `list_questions(&QuestionFilter)`, `get_question(id)`, `create_question(CreateQuestion)`, `update_question(id, UpdateQuestion)`, `delete_question(id, expected_revision)`, `restore_question(id, expected_revision)`, `list_question_versions(question_id)`, `get_question_version(question_id, version_no)`, `restore_question_version(question_id, version_no, expected_revision)`, `review_question(id, ReviewQuestion)`, `create_ai_question(CreateQuestion, ai_generation_job_id: Option<String>)`.
  - All return `Result<_, ContentError>`; lists return `List<_>`/`Page<_>`; delete returns `()`.
- `ContentError { Validation(String), NotFound(String), Conflict(String), Unavailable, Repository(RepositoryError), Internal(String) }`; `From<RepositoryError>` maps NotFound/Conflict/InvalidData→Validation/Backend→Internal; `From<ContentError> for AppError` maps Validation→Validation(42200), NotFound→40401, Conflict→40901, Unavailable→50301, others→50001. `Application::content() -> Result<&ContentService, AppError>` returns Unavailable if not configured; `Application::with_content(Arc<ContentService>) -> Self`.
- Service behavior:
  - Normalize/validate names/texts; bank/category/KP/tag CRUD; repository conflicts pass through; delete guards from repo; tag soft delete; merge passes revisions; no extra source editing for KPs in Phase 3.
  - Question create: validate content, validate bank/category/KP/tag refs, resolve relation names, build version snapshot, force manual/approved/create; source document lookup if id present; create in repository. `create_ai_question` uses AI/pending/AiGenerate; imported creation helper used by Task 5.
  - Question update: current must exist and not deleted; expected revision match; source immutable; validate refs/content; build candidate snapshot; if `content_matches` current version snapshot -> return current without write; else `ChangeType::Edit`.
  - Restore version: current not deleted/revision match; load version; validate bank/category/KP/tag refs; map merged KP to active target; reject deleted/inactive/missing; copy/validate source snapshot without requiring document alive; build current-name snapshot; always call update with `ChangeType::Restore` (new version even if content equal).
  - Restore soft-deleted question: current deleted, revision match, revalidate current refs and content; restore via repository; no new version.
  - Review: only pending, revision match; reject reason trimmed non-empty ≤2000; confirm revalidates current content/refs; repository writes event; no version.
  - List filter: page>=1 clamp, page_size 1..=200, q ≤200; default review/status in repository.
- Service tests (`content_service.rs`, real SQLite): bank/category/KP/tag CRUD + validation/delete guards/revision conflict; all 7 types through service; update no-change no version; update change v2; version restore v3 and merged/deleted ref policies; soft delete/restore ref checks; AI pending/default list hide/confirm/reject event; source snapshot and immutable source; release error mappings. Use test names such as `service_enforces_revision_conflicts_and_taxonomy_guards`, `question_updates_create_versions_only_on_content_change`, `version_restore_maps_merged_kps_and_rejects_deleted_tags`, `ai_questions_stay_pending_until_reviewed`.

**Steps:**
- [ ] Write failing service tests first; run `cargo test -p aqb-infrastructure --test content_service`; expect red.
- [ ] Implement DTOs, ContentError, Application content field/accessor, ContentService use cases/snapshot resolution.
- [ ] Run fmt/clippy/tests; expect pass.
- [ ] Commit `feat: add content application service`.

---

### Task 5: Synchronous JSON/XLSX import/export

**Files:**
- Modify: `Cargo.toml`, `crates/aqb-application/Cargo.toml`, `crates/aqb-infrastructure/Cargo.toml` (add calamine/rust_xlsxwriter/base64 as needed)
- Create: `crates/aqb-application/src/content/codec.rs`
- Create: `crates/aqb-infrastructure/src/content/{codec,io_json,io_xlsx}.rs`
- Modify: `crates/aqb-application/src/content/{service,dto,mod}.rs`, `crates/aqb-infrastructure/src/content/{repository,questions}.rs`
- Test: `crates/aqb-infrastructure/tests/content_io.rs`, extend `content_service.rs`

**Interfaces:**
- `ExportFormat { Json, Xlsx }` (`#[serde(rename_all="snake_case")]`); `ImportQuestions { bank_id, filename, content_base64 }`; `ImportReport { imported: i64, failed: i64, errors: Vec<ImportRowError> }`; `ImportRowError { row: i64, message: String }`; `ExportQuestions { format, filter: QuestionFilter }`; `ExportFile { filename, mime_type, content_base64 }`.
- `ImportQuestion { category_path: Option<String>, #[serde(rename="type")] question_type, stem, #[serde(default)] options, #[serde(default)] answer_json, #[serde(default)] reference_answer, #[serde(default)] explanation, #[serde(default="default_difficulty")] difficulty, #[serde(default="default_score")] default_score, #[serde(default)] scoring_rubric, #[serde(default)] knowledge_point_paths: Vec<String>, #[serde(default)] tag_names: Vec<String>, #[serde(default)] source_document_id, #[serde(default)] source_page_numbers, #[serde(default)] source_excerpt }`.
- `ImportRow { row: i64, payload: Result<ImportQuestion, String> }`; `QuestionCodec` trait: `fn decode(&self, filename: &str, bytes: &[u8]) -> Result<Vec<ImportRow>, ContentError>; fn encode(&self, format: ExportFormat, rows: &[ExportQuestion]) -> Result<Vec<u8>, ContentError>`.
- `ExportQuestion { id, bank_id, bank_name, category_path: Option<String>, #[serde(rename="type")] question_type, stem, options, answer_json, reference_answer, explanation, difficulty, default_score, scoring_rubric, knowledge_point_paths: Vec<String>, tag_names: Vec<String>, source_document_id, source_page_numbers, source_excerpt, review_status, current_version_no, created_at }` (serde). JSON export wrapper: `{ "format": "aqb-questions", "format_version": 2, "questions": [ExportQuestion...] }`; JSON import accepts that, `{questions|items: [...]}`, or a bare array. JSON import ignores unknown fields.
- Service: `ContentService::new(taxonomy, questions, codec)`; add `import_questions(ImportQuestions) -> ImportReport`, `export_questions(ExportQuestions) -> ExportFile`; add `QuestionRepository::list_questions_for_export(&QuestionFilter) -> Vec<ExportQuestion>`; update Task 4 constructor/callers to pass the codec.
- Limits: decoded import bytes ≤10 * 1024 * 1024; import rows ≤5000; export rows ≤5000; export filename `questions-export-<now_ms>.json|xlsx`; MIME `application/json`/`application/vnd.openxmlformats-officedocument.spreadsheetml.sheet`. Empty file/0 rows/unsupported extension/over-limit/malformed container -> `ContentError::Validation`.
- XLSX v2 headers: legacy 23 (`题目ID,题库,分类,题型,题干,选项A..F,正确答案,解析,难度,分值,评分标准,知识点,标签,来源资料标题,来源页码,审核状态,创建时间,版本号`) plus `选项JSON,参考答案,来源资料ID,来源摘录,格式版本` (28 columns). v2 `格式版本=2`; legacy sheets lack it. Import type aliases as legacy (`single/single_choice/单选/单选题`, ..., difficulty `easy/简单`, `medium/中等`, `hard/困难`); true/false answers `对/错/true/false/1/0/yes/no`; multi choice delimiters `;`/`,`; fill blank `;`; options from A–F (or `选项JSON` if present); KPs `;` paths (`name(id)` accepted only if id resolves to active non-deleted KP and path empty); tags `;` names auto-created; category `/` path; rubric JSON; pages comma-separated positive ints; `格式版本` absent => legacy import semantics (参考答案 absent; subjective answer from 正确答案; fill blank answer from 正确答案). v2 import uses `参考答案` when present and `选项JSON` when present; `来源资料ID` and `来源摘录` for source.
- Import row processing: validate content/refs/category/KP/source before creating tags; tags auto-created only for otherwise valid rows; successful row creates question+version+relations in transaction; failed row error includes actual sheet row/JSON index; continue; response partial.

**Steps:**
- [ ] Write failing codec tests (`content_io.rs`): JSON parse/encode round-trip and invalid shapes; XLSX v2 encode/decode round-trip incl. arbitrary option keys/`选项JSON`/`参考答案`/source; legacy 23-column XLSX import (build workbook in test); header/type/difficulty aliases; invalid row capture.
- [ ] Write failing service tests in `content_service.rs`: `import_forces_bank_approved_import_and_preserves_row_errors`, `import_resolves_category_kp_paths_and_creates_tags`, `import_rejects_empty_unsupported_oversized_inputs`, `export_roundtrips_json_and_xlsx_and_enforces_row_limit`, and export default filter hides pending. Update Task 4 service constructor/callers to pass the codec.
- [ ] Run tests; expect red (missing traits/deps/codec).
- [ ] Implement workspace deps, codec trait/impls, export query, content service import/export and limits.
- [ ] Run fmt/clippy/tests; expect pass.
- [ ] Commit `feat: add question import and export`.

---

### Task 6: HTTP content API and server wiring

**Files:**
- Create: `crates/aqb-api/src/content/{mod,taxonomy,questions}.rs`
- Modify: `crates/aqb-api/src/lib.rs` (merge content router, expose shared response helpers), `crates/aqb-api/Cargo.toml` maybe `DefaultBodyLimit` already in axum
- Modify: `crates/aqb-common/src/lib.rs` (only if shared command error is needed; keep content errors in application)
- Modify: `apps/server/src/main.rs` (construct `SqliteContentRepository`, `SpreadsheetQuestionCodec`, `ContentService`, `Application::with_content`)
- Test: `crates/aqb-api/tests/content_api.rs`; update workspace test helpers

**Interfaces:**
- Route table under `/api/v1`:
  - `GET/POST /question-banks`, `GET/PUT/DELETE /question-banks/{id}`; delete query `?expected_revision=`.
  - `GET/POST /categories`, `GET/PUT/DELETE /categories/{id}`; query `bank_id`,`parent_id`.
  - `GET/POST /knowledge-points`, `GET/PUT/DELETE /knowledge-points/{id}`, `POST /knowledge-points/{source_id}/merge` body `MergeKnowledgePoints`; list query `bank_id,parent_id,status,document_id,q,include_deleted`.
  - `GET/POST /tags`, `GET/PUT/DELETE /tags/{id}`.
  - `GET/POST /questions`, `GET/PUT/DELETE /questions/{id}`; `POST /questions/{id}/restore` body `RevisionRequest`; `GET /questions/{id}/versions`; `GET /questions/{id}/versions/{version_no}`; `POST /questions/{id}/versions/{version_no}/restore` body `RevisionRequest`; `POST /questions/import` body `ImportQuestions` with body limit 16 MiB; `POST /questions/export` body `ExportQuestions`.
  - POST create returns 201; others 200; delete returns `{ "deleted": true }`; lists use `List<T>`/`Page<T>`; errors use existing envelope with request ID.
- Wiring: server uses `Application::with_storage(...).with_content(...)`; `ContentService::new(repo.clone(), repo.clone(), codec)` with `SqliteContentRepository` implementing both repository traits. `Application::content()` missing returns 503 envelope.
- Errors: `ContentError` -> `AppError` -> HTTP status/code; malformed query/JSON extractor -> 400/40001 envelope (use `Result<Query<_>, QueryRejection>`/`Result<Json<_>, JsonRejection>` and existing request ID). No new auth. Request IDs and 404/405 protections remain.

**Steps:**
- [ ] Write failing API tests in `content_api.rs` using temp SQLite + real ContentService + `router`: bank CRUD/duplicate/delete guard/revision 409; category cycle and KP merge; question CRUD/list defaults/version restore/soft delete restore; import/export JSON/XLSX through base64; malformed body envelope; 404/405 still envelope; default list hides pending (create via service AI method or SQL/helper).
- [ ] Run `cargo test -p aqb-api --test content_api`; expect red.
- [ ] Implement content routes/handlers, error helpers, server construction/wiring.
- [ ] Run fmt/clippy/tests; expect pass.
- [ ] Commit `feat: expose phase 3 content API`.

---

### Task 7: Tauri content commands, error contract and desktop wiring

**Files:**
- Modify: `crates/aqb-common/src/lib.rs` (add serializable `CommandError { code: i32, message: String }`, `From<AppError>`; test in `contracts.rs`)
- Create: `apps/desktop/src-tauri/src/commands_content.rs`
- Modify: `apps/desktop/src-tauri/src/{lib.rs,commands.rs}`, `Cargo.toml` (maybe no new deps; use `AppHandle` download_dir)
- Test: `apps/desktop/src-tauri/tests/content_commands.rs`, update `commands_contract.rs` as needed

**Interfaces:**
- Commands mirror Task 6 operations with names: `list_question_banks`, `get_question_bank`, `create_question_bank`, `update_question_bank`, `delete_question_bank`; `list_categories`, `get_category`, `create_category`, `update_category`, `delete_category`; `list_knowledge_points`, `get_knowledge_point`, `create_knowledge_point`, `update_knowledge_point`, `delete_knowledge_point`, `merge_knowledge_points`; `list_tags`, `get_tag`, `create_tag`, `update_tag`, `delete_tag`; `list_questions`, `get_question`, `create_question`, `update_question`, `delete_question`, `restore_question`, `list_question_versions`, `get_question_version`, `restore_question_version`, `import_questions`, `export_questions`. Argument shapes: `list_question_banks(status: Option<BankStatus>)`; `get_*`/`delete_*` take `(id, [expected_revision])`; create/update take `(request)` or `(id, request)`; category/KP/question list take `(filter)`; merge takes `(source_id, request: MergeKnowledgePoints)`; restore/restore-version take `(id, expected_revision)` / `(id, version_no, expected_revision)`; import/export take `(request)`.
- All content commands use `#[tauri::command(rename_all = "snake_case")]`, return `Result<T, CommandError>`; filters/requests use same application DTOs as API; delete commands take `id, expected_revision`; update takes `id, request`; import/export take request.
- Desktop setup constructs the same content service and sets `Application::with_content`; `DesktopState`/Application access. Keep health/info behavior. `Tauri` commands do not start HTTP.
- Add `save_question_export` command for desktop: args `filename: String`, `content_base64: String`; validate basename/no path separators/control chars, decode base64, write to `app.path().download_dir()` with no overwrite (append suffix if needed), return `{ "filename": saved_name }`; errors as `CommandError` with stable code. This is prerequisite for reliable desktop export; browser uses anchor download.
- Existing Tauri client error contract: frontend Task 8 normalizes `{code,message}` and strings into `AqbClientError`.

**Steps:**
- [ ] Write failing tests in `content_commands.rs` (helpers/commands with temp ContentService): bank/question create/list/delete rejections map to `CommandError` with 409/404/422 codes; import/export proxy; save export document sanitization/no-overwrite maybe through a pure filename helper test. Add `CommandError` conversion test in `aqb-common`.
- [ ] Run `cargo test -p aqb-desktop --test content_commands`; expect red.
- [ ] Implement CommandError, content commands, registration, desktop bootstrap wiring, save export command.
- [ ] Run fmt/clippy/tests; expect pass.
- [ ] Commit `feat: add tauri content commands`.

---

### Task 8: Web client contract, mocks, routes/nav and file utilities

**Files:**
- Modify: `apps/web/package.json` (add `@tanstack/react-table`, `react-hook-form`, `@hookform/resolvers`, `zod`, `sonner`; update lockfile)
- Create: `apps/web/src/lib/contracts/content.ts`, `apps/web/src/lib/base64.ts`, `apps/web/src/lib/query-keys.ts`, `apps/web/src/lib/tree.ts`, `apps/web/src/lib/download.ts`, `apps/web/src/test/mock-client.ts`, `apps/web/src/components/query-state.tsx`
- Modify: `apps/web/src/lib/{api-contract,http-client,tauri-client,client}.ts`, `apps/web/src/app/App.tsx`, `apps/web/src/components/layout/{nav-config.ts,app-shell.tsx}`, `apps/web/src/features/{dashboard,not-found,settings}/*`, existing tests
- Add shadcn Base Nova components: `components/ui/{input,label,textarea,select,checkbox,dialog,alert-dialog,table,sonner}.tsx` (run `pnpm --dir apps/web exec shadcn add ...` and inspect generated files; then adjust only if lint/typecheck requires)
- Tests: `http-client.test.ts`, `tauri-client.test.ts`, new `routes.test.tsx`, `base64.test.ts`, `tree.test.ts`, update dashboard/settings tests to shared mock.

**Interfaces:**
- `AqbClient` resource groups: `questionBanks` (`list`, `get`, `create`, `update`, `delete`), `categories`, `knowledgePoints` (incl. `merge`), `tags`, `questions` (`list`, `get`, `create`, `update`, `delete`, `restore`, `versions`, `version`, `restoreVersion`, `import`, `export`). Every method uses DTOs from `contracts/content.ts`; `expectedRevision` is passed for mutations as per API (`delete(id, expectedRevision)` query in HTTP; Tauri arg `expected_revision`). Import/export input/output match Rust (`bank_id`, `filename`, `content_base64`; `format`, `filter`; `ExportFile`).
- `HttpAqbClient` generalizes request to method, query object, JSON body; uses envelope validation; error includes code/status/requestId/data; function `request<T>(path,{method,query,body})`.
- `TauriAqbClient` maps each method to invoke command names with `{ request }` / `{ id }` / `{ id, expected_revision }` / `{ filter }` / `{ request }` as appropriate; catches rejections and throws `AqbClientError` (object `{code,message}` or string); no runtime branching in pages.
- `base64.ts`: `arrayBufferToBase64`, `base64ToUint8Array`, `base64ToBlob`; tests cover ASCII/binary and round-trip.
- `download.ts`: `saveExportFile(exportFile)` uses Tauri `save_question_export` (with `filename`/`content_base64`) when `isTauriRuntime()`, else creates Blob anchor download; filename is sanitized; no paths. `isTauriRuntime` only for platform file save, not data access.
- `tree.ts`: build flat `Category`/`KnowledgePoint` tree from parent IDs with orphan detection and stable ordering; cycle-safe; tests cover roots/children/orphans.
- `query-keys.ts`: keys for banks, categories, knowledge points, tags, questions, question, versions; helpers to invalidate by prefix.
- Navigation/routes: update `nav-config.ts` banks/questions/categories/knowledge-points to `ready` with `/banks`, `/questions`, `/categories`, `/knowledge-points`; change `findNavLabel` to longest prefix; add routes `/banks`, `/questions`, `/questions/new`, `/questions/:id`, `/questions/:id/edit`, `/categories`, `/knowledge-points`; add Toaster; update Phase labels/copy to Phase 3 and dashboard scope. Route/nav test asserts every ready item has a route and planned items stay non-clickable.
- `mock-client.ts`: shared `makeMockClient(overrides)` implementing all methods with resolved empty/default data; update existing page tests to use it.

**Steps:**
- [ ] Add dependencies/UI components; write failing tests for base64/tree/HTTP verbs/query/422/Tauri command mapping/errors/routes-nav; update existing tests to shared mock; run `pnpm --dir apps/web test`; expect red.
- [ ] Implement contracts/client/utilities/routes/nav/query state/Toaster; update stage copy.
- [ ] Run `pnpm --dir apps/web lint`, `typecheck`, `test`, `build`; expect pass.
- [ ] Commit `feat: extend web client and routes for phase 3`.

---

### Task 9: Web taxonomy pages (banks, categories, knowledge points)

**Files:**
- Create: `apps/web/src/features/question-banks/{question-banks-page.tsx,question-bank-form-dialog.tsx}`
- Create: `apps/web/src/features/categories/categories-page.tsx`
- Create: `apps/web/src/features/knowledge-points/knowledge-points-page.tsx`
- Create shared `apps/web/src/features/content/{content-hooks.ts,tree-list.tsx,delete-confirm.tsx}` (or equivalent focused files)
- Tests: `question-banks-page.test.tsx`, `categories-page.test.tsx`, `knowledge-points-page.test.tsx`

**Interfaces:**
- Pages use TanStack Query + `useAqbClient`; mutations invalidate relevant keys; Sonner toast on success/error; loading/error/empty states via `QueryState`; dialogs use RHF+Zod; all mutations send `expected_revision` and show server conflict message.
- Banks page: list with status filter, create/edit dialog (name, description, sort order, status), delete confirm (explains blocked when categories/questions exist). No restore.
- Categories page: bank select (required), tree list, create child/root, edit name/description/sort/parent, delete confirm; parent select excludes self/descendants; error/conflict display.
- Knowledge points page: bank select, status filter (default active), tree list, create child/root, edit/move (active only), delete, merge dialog (source preselect, target active same bank, exclude source/descendants; confirmation). Show merged nodes in history? Default active; status filter can show merged/archived (read-only). Source fields display if present.
- Tests: list/empty/error; create/edit sends full payload + expected revision; delete conflict shows server message; category/knowledge tree builds; merge dialog excludes invalid targets; read-only merged nodes.

**Steps:**
- [ ] Write failing page tests with mock client for banks/categories/KPs; run `pnpm --dir apps/web test`; expect red.
- [ ] Implement hooks/pages/dialogs/tree rendering/actions.
- [ ] Run lint/typecheck/test/build; expect pass.
- [ ] Commit `feat: add web taxonomy management pages`.

---

### Task 10: Web question list, filters, import/export and tag manager

**Files:**
- Create: `apps/web/src/features/questions/{questions-page.tsx,question-filters.tsx,question-table.tsx,tag-manager-dialog.tsx,question-import-dialog.tsx}` (names may split further)
- Create: `apps/web/src/features/tags/{tag-manager.tsx}` if needed
- Tests: `questions-page.test.tsx` (filters, pagination, actions, import/export), `tag-manager.test.tsx`

**Interfaces:**
- Questions page uses `client.questions.list(filter)`, default filter review approved/status active/include_deleted false/page 1/page_size 20; filter controls (q, bank, category with include_subcategories, tag, type, difficulty, review_status, status, include_deleted, sort/order); use TanStack Table in manual pagination/sorting mode so the server remains the source of truth; table shows stem/type/difficulty/review/status/tags/current_version/updated/actions; row links to detail/edit; delete confirm sends expected_revision and labels "归档"; deleted rows show restore action.
- Import dialog: bank select + file input (JSON/XLSX), reads file as base64 via `base64.ts`, calls `client.questions.import`, displays imported/failed and row errors; no success if file invalid; refresh list on imported>0.
- Export: format select (JSON/XLSX) + current filter; calls `client.questions.export`, then `saveExportFile`; shows toast/filename; export uses server-side filter defaults (review/status), not just visible rows.
- Tag manager: list/create/rename/delete tags with expected_revision; delete confirm notes tag soft delete/history; refresh tags query; used by filters/editor.
- Tests: mock client list and pagination, filter change requests query, delete/restore call payload, import report/errors, export call + download helper mock, tag CRUD.

**Steps:**
- [ ] Write failing tests; run web tests; expect red.
- [ ] Implement question list/filter/table/import/export/tag manager.
- [ ] Run lint/typecheck/test/build; expect pass.
- [ ] Commit `feat: add web question list and import export`.

---

### Task 11: Web question editor, detail and version history

**Files:**
- Create: `apps/web/src/features/questions/{question-editor-page.tsx,question-detail-page.tsx,question-form.tsx,question-type-fields.tsx,question-answer-fields.tsx,question-version-history.tsx}`
- Tests: `question-editor-page.test.tsx`, `question-detail-page.test.tsx`

**Interfaces:**
- Editor: `useForm` + zod schema; type select drives fields; options dynamic (key/text, ≥2 for choice); answer UI per type (single select, multi checkboxes, true/false select, fill blank list, subjective reference textarea); reference answer, explanation, difficulty, default score, rubric dynamic rows, category select, KPs multi-select + primary selector, tags multi-select; create selects bank; edit bank fixed and source read-only; send `expected_revision`; navigate to detail on success; server errors shown; conflict 409 refreshes question and shows message. No source document picker in Phase 3 (documented).
- Detail: fetch question/versions/taxonomy options; show content, options, answer, reference/explanation, rubric, source snapshot/missing document notice, review status, tags/KPs, version number; actions edit, archive/delete (expected revision), restore if deleted, version history list newest-first; version preview and restore button calls `restoreVersion` with expected_revision (confirm); invalidation; 404/error state.
- Tests: type switching clears/reveals fields and submission payload for at least single/multiple/true_false/fill_blank/subjective; validation blocks invalid choices/empty reference; edit sends expected_revision; detail version restore calls correct method and refreshes; deleted question restore button; source snapshot display.

**Steps:**
- [ ] Write failing tests; run web tests; expect red.
- [ ] Implement form/editor/detail/version history.
- [ ] Run lint/typecheck/test/build; expect pass.
- [ ] Commit `feat: add web question editor and history`.

---

### Task 12: Phase 3 docs, full verification and report

**Files:**
- Modify: `NEXT_README.md`
- Create: `docs/PHASE_3_REPORT.md`, `docs/screenshots/phase3-*.png` (real evidence)
- Possibly update `docs/PHASE_3_PLAN.md` scope record/ledger rulings

**Steps:**
- [ ] Run full Rust gate: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- [ ] Run full Web gate: `pnpm install --frozen-lockfile`, `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm build`.
- [ ] Runtime: start server with isolated `XDG_DATA_HOME`, exercise bank/category/KP/tag/question CRUD, version update/restore, AI gate via internal test or SQL, JSON/XLSX import/export through HTTP; verify health and DB. Start Tauri under Xvfb with an isolated app-data root, render the Phase 3 pages, and capture screenshots. If front browser E2E tooling is available, perform a real page CRUD smoke; otherwise record clearly what was done.
- [ ] Verify no legacy path changes; `git diff --check`; no TODO/FIXME.
- [ ] Write `docs/PHASE_3_REPORT.md` with the 10 sections required by AGENT §18, exact test counts, runtime evidence, deferred items (async jobs, batch edit, source picker, review API in Phase 4), limitations.
- [ ] Run independent whole-branch review, fix Critical/Important, rerun gates, commit.
- [ ] Update `NEXT_README.md` for Phase 3 and note Phase 4 next.
- [ ] Commit `docs: add phase 3 report and verification`.

# AQB Phase 0：新旧业务功能映射表

- 审计基线：`6cb5ec9`；旧系统应用版本 `0.1.0`；目标版本 `1.0`
- 配套文档：[CURRENT_PROJECT_AUDIT.md](CURRENT_PROJECT_AUDIT.md)、[DOMAIN_SPECIFICATION.md](DOMAIN_SPECIFICATION.md)、[MIGRATION_PLAN.md](MIGRATION_PLAN.md)
- 原则：旧功能不得静默删除；旧数据库/旧 API/旧前端兼容不属于 1.0 目标，但业务能力与关键规则必须在目标中落地
- 状态：
  - ✅ 已实现
  - 🟡 部分实现 / 有已知缺口
  - ❌ 未实现
  - ⚠️ 已声明但无有效实现（死路径）
- 目标技术的缩写：
  - `Dom` = `crates/aqb-domain`
  - `App` = `crates/aqb-application`
  - `Infra` = `crates/aqb-infrastructure`
  - `API` = `crates/aqb-api` / `apps/server`
  - `AI` = `crates/aqb-ai`
  - `Doc` = `crates/aqb-document`
  - `Jobs` = `crates/aqb-jobs`
  - `Sec` = `crates/aqb-security`
  - `Web` = React 前端（`apps/web`，Phase 1 暂定，见迁移计划）
  - `Desktop` = `apps/desktop` + Tauri 2

## 1. 题库与内容域

| ID | 旧能力 | 旧实现证据 | 旧状态与关键规则 | 新版本对应 | 阶段 | 验收要点 |
|---|---|---|---|---|---|---|
| A-01 | 题库 CRUD、归档、软删除 | `services/question_bank_service.py`；`api/v1/banks.py`；`models/question_bank.py:19-36` | ✅ 建/改/删/归档；未删除名称唯一；有分类或未删除题目时禁止删除；软删除 | `Dom::QuestionBank`、`App::question_banks`、`Infra` Repository；`GET/POST/PUT/DELETE /api/v1/question-banks`；`Web /banks` | Phase 3 | CRUD、重名、删除冲突、软删除可见性测试；旧数据库不迁移 |
| A-02 | 分类树 CRUD | `question_bank_service.py:163-323`；`status`/`parent_id` | ✅ 父分类同题库；防环；同级同名唯一；根/非根分别唯一；删除前禁止子分类或题目 | `Dom::Category`、`App::categories`；`/api/v1/categories`；`Web /categories` | Phase 3 | 树移动防环、同级重名、删除冲突、分类子树过滤 E2E |
| A-03 | 标签 CRUD、题目标签关系 | `question_bank_service.py:326-398`；`models/system.py:60-83` | ✅ 全局标签；NOCASE 唯一；题目多对多；删除硬删关系；无引用保护 | `Dom::QuestionTag`、`App::tags`；`/api/v1/tags`；题目详情/筛选中的标签 UI | Phase 3 | 大小写不敏感唯一、删除标签后的题目/版本一致策略需明确 |
| A-04 | 知识点树、知识点合并、AI 来源 | `knowledge_service.py`；`api/v1/knowledge.py`；`models/question_bank.py:156-222` | ✅ 父子树；同层同名唯一；合并迁移题目关联/子节点；来源资料/AI 任务/页码/摘录；合并元数据 | `Dom::KnowledgePoint`、`App::knowledge_points`；`/api/v1/knowledge-points`；`Web /knowledge-points` | Phase 3 | 合并防环/子节点冲突/主知识点保留；历史版本引用策略；树操作 UI |
| A-05 | 七种题型、题目 CRUD、答案结构校验 | `question_service.py:102-300,465-589`；`api/v1/questions.py`；`models/question_bank.py:71-131` | ✅ 单选/多选/判断/填空/简答/计算/综合；选项、答案、难度、正分值、评分标准、知识点/标签、来源校验 | `Dom::Question`/`QuestionType`、`App::questions`；`/api/v1/questions`；`Web /questions` + 编辑器 | Phase 3 | 每种题型正/反例；选项、填空、主观题规则；不得由前端单独承担校验 |
| A-06 | 题目版本、历史、版本恢复 | `question_service.py:300-321,445-461,527-590,610-707`；`models/question_bank.py:134-153` | ✅ 新建/编辑/导入/AI 生成/恢复生成版本；仅内容/关系变化才递增；旧版本不被服务更新；历史版本可查询/恢复 | `Dom::QuestionVersion`、`App::question_versions`；`/api/v1/questions/{id}/versions`；题目详情 UI | Phase 3 | 修改生成新版本、恢复也生成新版本、历史作答/考试不随题目修改；明确不可变策略与快照字段 |
| A-07 | 题目筛选、搜索、分页、排序 | `question_service.py:867-973`；`api/v1/questions.py:134-190` | ✅ 题库/分类子树/知识点/标签/题型/难度/审核状态/归档/AI 来源/时间/关键词；默认 approved+active；LIKE 搜索 | `App::questions::list`；`/api/v1/questions`；`Web /questions` | Phase 3 | 过滤组合、分页、默认审核过滤、LIKE 转义；可考虑 FTS 但需确认 |
| A-08 | 题目批量操作 | 仅有批量导入/导出、AI 批次审核；无批量删除/移动/打标签 | ❌ 旧系统未提供题目批量编辑；不能声称已有 | `App` 批量命令；`Web` 列表批量选择（如进入 1.0 范围）；需在 Phase 3 确认范围 | Phase 3 | 若产品需要，新增批量归档/标签/移动并加幂等/部分失败结果；若不做，需记录为非目标 |
| A-09 | 题目导入/导出（JSON/XLSX） | `question_io.py`；`api/v1/questions.py:206-292` | ✅ 同步导出、异步导入/导出；逐行部分成功；导入强制目标题库、approved、import；XLSX 23 列；XLSX 知识点导出格式与导入不兼容 | `App::question_io`、`Infra` 文件；`/api/v1/questions/import|export`；`Web` 导入/导出 + Jobs | Phase 3 | 模板、部分失败报告、大小限制、内容校验、取消/重试；决定是否兼容旧 XLSX 格式或提供 v2 模板 |
| A-10 | AI 题目审核门禁 | `workers/ai_handlers.py:699-728`；`api/v1/generation.py:232-314`；`question_service.py:877-930` | ✅ AI 生成初始 `pending_review`；只有本批次 pending 可 confirm/reject；通过前二次校验；手动/导入直接 approved；无通用送审/审核流水 | `Dom::ReviewStatus`、`App::Approval`；`/api/v1/ai/generations/{id}/review`；`Web` Generation review | Phase 3/4 | AI 题不得自动入正式题库；未通过不可进练习/考试；审核动作可追溯；明确手动/导入是否免审 |
| A-11 | 题目来源追踪（资料、页码、摘录、快照） | `question_service.py:196-213,300-321`；`models/question_bank.py:101-106` | ✅ 资料/页码/摘录/来源快照；AI 生成题带来源；版本快照含来源 | `Dom::QuestionSource`；`App` 生成/引用；`Doc` 资料引用；题目详情 UI | Phase 3/4 | 来源资料删除/修改后的展示策略；历史版本对来源的引用；禁止向 API 暴露本地路径 |

## 2. 资料、解析与 OCR

| ID | 旧能力 | 旧实现证据 | 旧状态与关键规则 | 新版本对应 | 阶段 | 验收要点 |
|---|---|---|---|---|---|---|
| B-01 | 资料上传、格式/大小校验、文件存储 | `services/document_upload.py`；`document_parser/validation.py`；`api/v1/documents.py:48-89` | ✅ PDF/DOCX/PPTX/XLSX/PNG/JPG/JPEG/WEBP/BMP/TIFF；扩展名+魔数；默认单文件 100MB、请求 200MB；UUID 落盘、SHA-256 | `App::documents`、`Infra` 文件存储；`POST /api/v1/documents`；`Web /documents` | Phase 4 | 大小/格式/路径穿越/文件名清理；上传失败清理；不向客户端暴露本地路径 |
| B-02 | PDF 文本解析、渲染、扫描页 OCR | `document_parser/pdf.py`；`workers/document_handlers.py:383-445` | ✅ 最多 2000 页；默认 150 DPI；最多 16000 边长/4000 万像素；文本密度阈值 20；强制 OCR；每页错误独立；保存页图 | `Doc::pdf`（可封装 MuPDF 等原生引擎）、`App` 文档任务；`Web /documents/:id` | Phase 4 | 可恢复/不可恢复错误、加密/损坏、页范围、超大页、扫描页 OCR、页图预览；记录原生依赖许可证/离线打包 |
| B-03 | DOCX 解析 | `document_parser/office.py:61-109` | 🟡 段落/表格文本；按分页符近似逻辑页；不抽内嵌图片、不 OCR | `Doc` DOCX 解析器 | Phase 4 | 文本/表格/分页近似；是否支持内嵌图片 OCR 需产品确认；若支持，补 OCR 资源与预览 |
| B-04 | PPTX 解析 | `document_parser/office.py:112-161` | 🟡 每页幻灯片文本/表格；忽略图片/备注；无 OCR | `Doc` PPTX 解析器 | Phase 4 | 文本/表格/组合形状；媒体策略；和 DOCX 一致的预览/OCR 决策 |
| B-05 | XLSX 解析 | `document_parser/office.py:164-204` | 🟡 每工作表一页；公式保留公式文本（不取缓存值）；无 OCR | `Doc` XLSX 解析器 | Phase 4 | 多工作表、空行、公式/日期/数值格式、页数上限；产品确认公式口径 |
| B-06 | 独立图片 OCR | `document_parser/images.py`；`ocr.py` | ✅ 一张图一页；必须 OCR；失败生成 failed 页；支持 max_image_side、语言设置 | `Doc` 图片解析/OCR；`POST /documents`；`Web` 资料/图片 | Phase 4 | 中文/英文识别、缺失语言/引擎诊断、失败保留页状态 |
| B-07 | Office 内嵌图片 OCR | 不存在；Office 解析仅文本 | ❌ 未实现 | 若 1.0 需要，`Doc` 抽取图片并调用 OCR；否则列为非目标并记录 | Phase 4 决策 | 不得误报为已有能力；需确认是否进入 1.0 范围 |
| B-08 | 资料页状态、详情、页图、重解析/OCR、取消、失败重试 | `document_service.py`；`document_handlers.py`；`api/v1/documents.py` | ✅ 文档/页状态机；active 任务冲突/force 取消；分页查询；单页重解析；OCR 失败保留旧页；latest_task 栅栏 | `Dom::Document`/`DocumentPage`、`Jobs`；`/api/v1/documents/{id}`；`Web /documents/:id` | Phase 4 | 状态/错误/重试/取消/并发任务；SSE 进度；页图、文本、错误可重建 |
| B-09 | 长文档分块与持久化索引 | `ai/prompts.py:15-46`；无 `document_chunks` 表 | 🟡 仅请求内按字符硬切；无持久化 chunk、无 FTS/向量索引；生成时可能截断 | `Dom::DocumentChunk`（新增，需设计）、`Doc`/`AI`；`Web` 资料详情 | Phase 4 | 设计 chunk 生命周期/版本/重建；token/字符预算；不改变来源页码语义；离线索引能力 |
| B-10 | AI 知识点提取 | `services/knowledge_service.py:342-397`；`workers/ai_handlers.py:111-346`；`api/v1/ai.py:280-322` | ✅ 资料至少解析一页；分块调用；严格 JSON/页码校验；upsert 根知识点；部分成功；来源记录 | `AI` + `Doc` + `App::knowledge_points`；`POST /api/v1/ai/knowledge-extractions` 或统一 Generation/Job；`Web` 资料/知识点 | Phase 4 | 绑定缺失、部分块失败、无文本、非法 JSON、页码越界、取消/重试；知识点来源可追溯 |
| B-11 | OCR 诊断与离线资源 | `ocr.py`；`system_service.py`；`docs/guide.md` | ✅ tesserocr/docfgp 或外部 CLI；健康/诊断显示语言/引擎；无跨平台离线安装包 | `Doc` OCR provider 抽象、`Sec`/`Infra` 资源定位；健康接口；发布包 | Phase 4/7 | Windows/macOS/Linux 各验证；记录 Tesseract/libtesseract/tessdata 版本、许可证、安装/打包；缺语言明确报错 |

## 3. AI 配置、生成与评分

| ID | 旧能力 | 旧实现证据 | 旧状态与关键规则 | 新版本对应 | 阶段 | 验收要点 |
|---|---|---|---|---|---|---|
| C-01 | AI Provider / Model CRUD | `services/ai_service.py:228-458`；`api/v1/ai.py` | ✅ 名称唯一（未删除）；超时/重试/模型参数；能力 JSON；API Key Fernet 加密，仅返回末 4 位提示；删除被绑定时冲突 | `Dom::AiProvider`/`AiModel`、`Sec` 密钥存储；`/api/v1/ai/providers`、`/api/v1/ai/models`；`Web /ai/providers` | Phase 4 | 密钥不出后端；字段校验；删除/更新保护；主密钥丢失错误码；禁止日志/响应泄露 |
| C-02 | 用途绑定与模型解析 | `ai_service.py:316-538`；`settings_defs.py:14-21` | ✅ 6 个用途；绑定存 settings；只允许启用模型/Provider；缺失绑定 40905；显式 model_id 可覆盖绑定 | `Dom::AiPurpose`、`App` 绑定；`/api/v1/ai/bindings`；`Web /ai/providers` | Phase 4 | 未知用途/禁用模型拒绝；40905 可操作提示；不要在后端之外保存 Key |
| C-03 | 连接与能力探测 | `ai_service.py:546-824`；`test_ai_client.py` | ✅ connectivity/structured_output/vision；可写回 capabilities；失败/partial 语义；只用假 OpenAI | `AI` 探针；`POST /api/v1/ai/providers/{id}/test`；UI | Phase 4 | 真实外部服务复核；能力状态结构与 UI 提示；视觉/JSON mode 硬门禁 |
| C-04 | OpenAI-compatible 客户端、重试、用量 | `ai/client.py`；`ai_usage_service.py`；`models/ai.py:148-186` | ✅ `/chat/completions` + `/models`；无流式/embedding/tools；429/5xx/网络/超时重试；无退避、忽略 Retry-After；每次尝试一条 usage | `AI` 客户端；`Dom::AiUsage`；Jobs/统计 API | Phase 4 | 超时/重试/错误分类/用量与成本；令牌和密钥脱敏；可选流式是否为 1.0 范围 |
| C-05 | AI 题目生成与自动审核落库 | `generation_service.py`；`workers/ai_handlers.py:490-765`；`api/v1/generation.py` | ✅ 文档/知识点来源；1–50 题；七题型；自动知识提取；严格题目校验；生成即 pending_review；不足量 partial；零题失败 | `Dom::Generation`、`AI`、`App::questions`、`Jobs`；`POST/GET /api/v1/ai/generations`；`Web /ai/generate`、Generation list/detail | Phase 4 | 不自动入正式题库；生成/审核状态可追溯；日志/用量；失败不伪造题目；无效 JSON/部分结果 |
| C-06 | AI 文本判分 | `ai_grading_service.py`；`workers/ai_handlers.py:862-1015`；`ai/grading_prompts.py` | ✅ 仅主观题；需要 text_grading 绑定；评分落 pending_confirmation；JSON 严格校验；满分取会话/试卷分值；失败不落占位分 | `Dom::Grading`、`AI`、`App::grading`；`/api/v1/grading/...`；`Web /grading` | Phase 5 | 非法响应、超满分、超时/重试、旧任务保护；AI 评分不自动正式；不得把答案/评分发送到前端 Key 状态 |
| C-07 | AI 图片判分 | `ai_grading_service.py:103-152`；`workers/ai_handlers.py` | ✅ 有图片则 image_grading；必须 vision=true；图片以 data URL 发送；同文本判分状态机 | `AI` 多模态、`App::grading`；`Web /grading` | Phase 5 | 需要视觉能力提示；图片顺序/处理图；隐私/大小限制；失败保留旧评分 |
| C-08 | 图片答案 OCR / 视觉识别与人工确认 | `recognition_service.py`；`workers/answer_handlers.py`；`api/v1/answers.py` | ✅ draft 阶段；auto 优先 OCR，否则 vision；结果不自动覆盖 answer_text；人工确认文本；失败保留旧文本 | `AI` + `Doc` OCR + `App::answers`；`/api/v1/answers/{id}/recognition`；`Web` 答题图片页 | Phase 5 | 识别/确认/重识别/失败/提交后锁定；视觉/OCR 绑定；识别文本与答案文本分离 |
| C-09 | `document_analysis` 通用资料分析 | 仅枚举：`settings_defs.py:14-21`、`models/ai.py:118-128`、`workers/queue.py:16-29`；无 handler | ⚠️ 声明但未实现，外部入队会 `handler_missing` | 建议：在 Phase 4 决策是否提供通用长文分析；若不做，记录为非目标并从目标用途/任务中显式移除 | Phase 4 决策 | 不得作为已有能力；若保留接口/枚举，必须有真实 handler、任务入口、测试与 UI/产品价值 |

## 4. 学习业务

| ID | 旧能力 | 旧实现证据 | 旧状态与关键规则 | 新版本对应 | 阶段 | 验收要点 |
|---|---|---|---|---|---|---|
| D-01 | 八种练习模式 | `practice_service.py:28-141`；`practice.js:7-16` | ✅ sequential/random/knowledge/difficulty/type/wrong/favorite/custom；候选 only approved+active+未删除；non-custom 不足 count→409；custom 忽略 count 且无 ID 数量上限 | `Dom::PracticeMode`、`App::practice`；`POST /api/v1/practice/sessions`；`Web /practice` | Phase 5 | 8 模式、过滤、候选不足、自定义、不可用题目；明确是否随机化 type/knowledge 等模式 |
| D-02 | 练习可用性预览 | `practice_service.py:265-363`；`POST /practice/preview` | ✅ 返回 available/requested/missing/enabled/reason；preview 与 start 校验不完全一致 | `App::practice::preview`；`Web /practice` | Phase 5 | preview 与 start 使用同一规则；避免 UI 可用但提交失败 |
| D-03 | 会话生命周期、暂停/恢复/结束、计时 | `practice_service.py:229-262,543-672`；`models/practice.py:19-56` | ✅ in_progress/paused/finished；cancelled 无写入路径；finish 草稿需 auto_submit；练习无倒计时；墙钟累计活跃时长 | `Dom::PracticeSession`、`App::practice`；`/api/v1/practice/sessions/{id}`；`Web /practice/sessions/:id` | Phase 5 | 暂停/恢复/结束/草稿门禁；活跃时长口径；取消是否作为 1.0 能力需决策 |
| D-04 | 作答结构、草稿、尝试历史 | `answer_service.py:79-202`；`models/practice.py:59-113` | ✅ 七题型答案校验；draft 覆盖、提交后新建 attempt；`is_latest` 部分唯一；旧尝试保留；无请求幂等 | `Dom::PracticeAnswer`/`AnswerAttempt`、`App::answers`；`/api/v1/practice/sessions/{id}/answers`；`Web` 答题页 | Phase 5 | 每题只能一个最新作答；重复保存不产生冗余尝试；历史尝试可追溯；草稿中间历史是否保留需决策 |
| D-05 | 练习提交、客观规则判分、幂等 | `answer_service.py:216-431`；`api/v1/practice.py:167-180` | ✅ 只提交 draft；客观题规则判分立即 confirmed；主观题创建 AI 任务；重复提交不重复记录；无绑定 40905 静默跳过 | `Dom::PracticeSubmission`/`RuleGrader`、`App::practice`、`Jobs`；`/api/v1/practice/sessions/{id}/submit` | Phase 5 | 重复提交幂等；单题失败不污染全局；无绑定/无任务提示；提交与任务创建原子性 |
| D-06 | 图片答案上传、处理、排序、识别入口 | `attachment_service.py`；`api/v1/answers.py:57-221` | ✅ draft-only；多图；JPG/PNG/WEBP/BMP/TIFF/TIF；旋转/裁剪/压缩；处理图优先；软删除不删文件；不限制附件总数 | `Dom::AnswerAttachment`、`Infra` 文件；`/api/v1/answers/{id}/attachments`；`Web /answers/:id/images` | Phase 5 | 文件类型/大小/数量/路径安全；处理图与原图；删除文件生命周期；草稿锁定 |
| D-07 | 人工阅卷：确认/改分/驳回/重判/批量 | `grading_service.py:194-334`；`api/v1/grading.py` | ✅ pending→confirmed/rejected/superseded；改分允许 pending/rejected/confirmed；写调整审计；confirmed 禁止重判；批量逐项事务 | `Dom::GradingReview`、`App::grading`；`/api/v1/grading/...`；`Web /grading` | Phase 5 | 状态机/审计/批量部分失败；改分后的派生更新；不得把未确认评分计为正式分 |
| D-08 | 正式评分口径 | `learning_service.py:116-156`；`statistics_service.py`；`exam_service.py:787-852` | ✅ 只认 `is_current=1 AND status=confirmed`；错题/复习/统计/考试共享该门禁；但改分不刷新错题/复习 | `Dom::GradingPolicy`、`App::grading`/`learning`；统一事件/事务 | Phase 5 | 单一权威判定函数；改分后错题/复习/统计/考试一致重算；幂等；并发 |
| D-09 | 错题本 | `wrong_service.py`；`api/v1/wrong.py` | ✅ 每题一条；仅当前确认且低于满分；同一评分去重；满分会跳过；答对不自动删除；可标记掌握；新错重新激活；无逐次错题事件 | `Dom::Mistake`、`App::mistakes`；`/api/v1/mistakes`；`Web /mistakes` | Phase 5 | 生成条件、重复计数、掌握/复发、历史追溯；改分后是否增减错题需决策 |
| D-10 | 收藏 | `favorite_service.py`；`api/v1/favorites.py` | ✅ 每题一条；只能收藏可见题目；备注；硬删除；题目后续不可见时列表不显示 | `Dom::Favorite`、`App::favorites`；`/api/v1/favorites`；`Web /favorites` | Phase 5 | 收藏可见性、重复收藏、题目删除后的行为 |
| D-11 | SM-2 间隔复习调度 | `review_strategy.py`；`review_service.py:133-209`；`settings_defs.py:68-90` | ✅ 默认间隔/难度/掌握阈值；比例→quality；同一 grading 幂等；考试是否纳入由顶层 `review.include_exams` 控制；嵌套同名字段无效 | `Dom::ReviewSchedule`、`DomainService::SpacedRepetition`、`App::reviews`；`/api/v1/reviews`；`Web /review` | Phase 5 | 公式测试、时区/日界、考试纳入、重复评分去重；明确是否使用本地日界而非固定毫秒 |
| D-12 | 复习历史/可追溯 | `review_service.py:254-285,434-479`；`review_records` | 🟡 仅当前状态 + last answer/grading；历史只能通过会话/作答/评分间接推断；`last_reviewed_at` 是评分确认时间 | `Dom::ReviewEvent`（建议新增不可变事件）+ `ReviewSchedule`；API 历史；`Web /review` | Phase 5 | 满足“复习记录可追溯”：每次调度记录质量、前后间隔/ease、原因、时间；不重复生成 |
| D-13 | 试卷创建、手动/随机组卷 | `exam_service.py:149-378`；`api/v1/exams.py` | ✅ draft/published/archived；manual/random；总分、时长、题目去重/正分；随机组候选不足报告；有考试记录后禁止修改；删除只归档 | `Dom::ExamPaper`、`App::exams`；`/api/v1/exams`；`Web /exams` | Phase 5 | 手动/随机组卷、总分校验、候选不足、归档/发布状态；组卷编辑范围需确认 |
| D-14 | 考试尝试、版本/分数快照、超时 | `exam_service.py:614-784,891-929`；`models/exam.py:68-99` | ✅ 每次开始新会话+ExamRecord；固定 QUESTION version/分值；deadline；截止后拒绝保存；超时自动交卷可配置；多并发 attempt；无取消 | `Dom::ExamAttempt`、`App::exams`、`Jobs`；`/api/v1/exams/{id}/attempts`；`Web /exams/:id/attempt` | Phase 5 | 历史考试不受题目修改影响；截止/自动交卷；重复提交拒绝；多 attempt 隔离；快照/并发处理 |
| D-15 | 考试结果、正式分、自动确认 | `exam_service.py:741-852,946-999` | ✅ submitted→confirmed；全部题目当前 confirmed 才 confirmed；raw 与 confirmed 分区分；正式由 status 判定；submitted 阶段结果已显示答案/AI 原始分 | `Dom::ExamAttempt`/`Result`、`App::exams`、`Web /exams/:id/result` | Phase 5 | 正式分只含 confirmed；未确认显示建议分/待确认；结果揭晓时机需产品确认；改分后重算 |
| D-16 | 学习统计与仪表盘 | `statistics_service.py`；`dashboard_service.py`；`api/v1/statistics.py` | 🟡 已确认口径正确；但统计含非 latest attempts、日期口径混用、缓存可陈旧、overview 实时/趋势缓存不一致、仪表盘口径不同 | `App::statistics`、`Dom::StudyRecord`；`/api/v1/statistics`、`/api/v1/dashboard`；`Web /`、`/statistics` | Phase 5 | 冻结统计口径；只确认分；日期/时区/题库过滤；缓存失效/重建；与摘要/考试一致 |
| D-17 | 错题/收藏/复习/考试/统计的副作用联动 | `learning_service.py:116-156` | 🟡 已确认评分统一扇出，但改分去重导致错题/复习不更新；无 outbox/一致事务 | `App` 的事件事务/outbox；`Dom` 规则；`Jobs` | Phase 5 | 一个评分确认/调整只产生一次正确派生；失败可重试；统计/错题/复习/考试最终一致 |

## 5. 系统、任务、安全、备份

| ID | 旧能力 | 旧实现证据 | 旧状态与关键规则 | 新版本对应 | 阶段 | 验收要点 |
|---|---|---|---|---|---|---|
| E-01 | 设置白名单、校验、即时生效 | `settings_defs.py`；`settings_service.py`；`api/v1/system.py` | ✅ 25 项；整批校验；未知键/类型/422；保存失效缓存；时区变化触发统计重建；无审计/乐观锁 | `Dom::AppSettings`、`App::settings`、`Infra` 持久化；`/api/v1/settings`；`Web /settings` | Phase 2/6 | 白名单/范围/原子保存；密钥不返回；重复设置清理；权限与审计；缓存一致性 |
| E-02 | 持久化后台任务 | `models/tasks.py`；`workers/queue.py`、`runner.py`、`task_service.py` | ✅ 12 声明/11 注册；lease/heartbeat/attempt/cancel/retry/log/恢复；SQLite 条件 UPDATE；无 SSE；`document_analysis` 死路径 | `Dom::Job`、`Jobs`、`Infra` SQLite；`/api/v1/jobs`；`Web /jobs` | Phase 2/4 | 重启恢复、租约、取消、重试、日志、并发、取消协作、超时；区分 CPU/IO/外部进程 |
| E-03 | 任务进度 SSE | 不存在；前端轮询 | ❌ 旧系统只有 REST 轮询 | `Jobs` 事件总线 + `POST /api/v1/jobs/{id}/events`（SSE）；`Web` Job 订阅 | Phase 6 | 断线重连、最终快照、重放/Last-Event-ID、多客户端；SSE 不替代持久化状态 |
| E-04 | 请求级幂等 | 无 `Idempotency-Key`；仅领域自然幂等 | ❌ 无通用机制 | `aqb-common` 幂等键存储/接口约定；生成/提交/备份/恢复/创建考试等 | Phase 2 | 重试不重复创建/不重复计分；冲突/重放语义；TTL 与清理 |
| E-05 | 备份创建、自动备份、保留 | `backup_service.py:179-450` | ✅ SQLite online backup + manifest + uploads；排除 key/log/backup/.env；自动备份 Worker 每 60s；pre_restore 不清理；retention 可配 | `Dom::BackupRecord`、`App::backups`、`Infra`；`/api/v1/backups`；`Web /backups` | Phase 2/6 | 一致性、manifest、hash、保留策略、自动调度、备份不含密钥；跨平台文件权限 |
| E-06 | 备份恢复、校验、回滚、维护锁 | `backup_service.py:617-941`；`maintenance.py` | ✅ confirm 必需；zip/manifest/SQLite/上传 hash/schema 校验；维护锁；等任务；pre_restore；替换/迁移/重建统计；失败回滚；无解压限额/崩溃续跑 | `App::backups`、`Infra` 恢复状态机、`Sec`；`/api/v1/backups/{id}/restore`；`Web /backups` | Phase 2/6 | 损坏/未来版本/缺表/错误 hash 拒绝；并发锁；失败回滚；崩溃恢复；解压安全；SSE/状态 |
| E-07 | 安全：默认回环、LAN 显式开启、Token/配对 | 旧：默认 LAN IP、无 Token/配对、CIDR+Origin+限流 | 🟡 默认绑定与目标相反；无认证；无安全日志；/system/info 暴露路径 | `Sec`、`aqb-api` 中间件、`App::settings`；默认 `127.0.0.1`；LAN 显式开关 + token/pairing | Phase 1/6 | 默认不暴露 LAN；LAN 启用需显式确认；token/pairing 拒绝未授权；Origin/CORS/限流/上传限制；安全日志；fail-closed |
| E-08 | 离线优先 | 本地资源、OCR 本地；外部 AI 唯一网络 | ✅ 核心本地；🟡 公式降级、无离线安装包、桌面仅 Windows | React/Tauri 本地资产；`Doc` OCR 资源；发布包；离线测试 | Phase 4/7 | 断网核心流程可运行；资源不依赖 CDN；OCR/模型/字体许可证与离线安装；AI 断网不阻塞核心 |
| E-09 | 异步导出/下载 | `question_handlers.py`；`tasks.py:86-108` | ✅ 导出任务写 exports；任务下载有目录保护；前端只用同步导出链接 | `App::question_io`、`Jobs`；`/api/v1/jobs/{id}/download`；`Web` 导出入口 | Phase 3/6 | 异步进度/取消/重试/下载权限；不暴露路径；文件名/内容安全 |
| E-10 | 健康/信息/维护状态 | `system_service.py`；`maintenance.py`；`/system/health`、`/system/info` | 🟡 health degraded 仍 200；info 暴露路径；维护读写分离 | `aqb-api` health/readiness、`App::system`；`Sec` 脱敏 | Phase 1/6 | 就绪/存活区分；不泄漏路径/密钥；维护状态可查询；恢复期间写入拒绝 |

## 6. 前端、桌面、发布与测试

| ID | 旧能力 | 旧实现证据 | 旧状态与关键规则 | 新版本对应 | 阶段 | 验收要点 |
|---|---|---|---|---|---|---|
| F-01 | 24 个页面/路由的 UI 能力 | `frontend/js/app.js:120-145`；24 个 `pages/*.js` | ✅ 全路由有真实实现；但缺独立题库导出/分类/知识点/任务等入口；移动端非 Drawer；无公式渲染 | React 页面；目标 18 个一级页面 + 详情路由；`Web` + 双数据客户端 | Phase 1/3/4/5 | 目标页面清单全部可访问；旧有流程不缩水；空态/错误/加载/分页；响应式 |
| F-02 | 统一 API 客户端 | `frontend/js/api.js` | ✅ 浏览器端统一封装；无 Tauri 客户端、无 base URL/超时/取消/缓存 | `HttpAqbClient` / `TauriAqbClient`；`Web` 数据访问层 | Phase 1 | 页面不直接 `fetch`/Tauri API；错误/请求 ID/上传进度/下载/超时统一；桌面不依赖 HTTP |
| F-03 | 主题、视觉、响应式、本地资源 | `theme-init.js`、`theme.js`、CSS、`shell.js` | 🟡 两套主题/localStorage；服务端默认主题未消费；无 Drawer；Saira/图标本地；公式源文本 | Base Nova/Inset/Responsive；`Web` 主题系统；资产 | Phase 1/7 | 浅/深主题、Inset、Drawer、移动表格、无横向溢出；本地字体/公式策略；可访问性 |
| F-04 | Windows 桌面壳 | `desktop/main.py`；PySide6/Qt WebEngine | 🟡 Windows-only 脚手架；本机 HTTP；无下载/新窗口处理；版本未锁 | Tauri 2 + Direct Commands；`Desktop` | Phase 1/6/7 | 桌面启动不启 localhost HTTP；单实例；数据目录；窗口/下载/外链/文件选择；崩溃恢复 |
| F-05 | 跨平台打包 | `desktop/build.ps1`、`packaging/AQB.iss`、CI | 🟡 仅 Windows；PyInstaller onedir + Inno；无签名/更新；版本 1.0 vs 0.1 | Tauri bundles（Windows/macOS/Linux）；升级/卸载保留数据 | Phase 7 | 三平台实际运行、安装/卸载、数据保留、备份恢复、签名/许可证/离线资源 |
| F-06 | 测试与 CI | `backend/tests` 54/305；`.github/workflows` 仅 Windows build | 🟡 测试存在但 CI 不跑；前端仅静态字符串断言；无真实 AI/多平台/浏览器 E2E | Rust/TS/Vitest/Playwright/Tauri 验证；CI 质量门禁 | Phase 1–7 | fmt/clippy/test、lint/typecheck/build、migration、API、E2E、多平台；当前基线补跑 |

## 7. 目标页面覆盖映射（`AGENT_EXECUTION.md:709-732`）

| 目标页面 | 旧实现 | 旧状态 | 新实现要求 | 阶段 |
|---|---|---|---|---|
| Dashboard | `/`（`dashboard.js`） | ✅ | 目标 `Web /`；实时/缓存策略统一；待办与健康 | Phase 1/5/6 |
| Question Banks | `/banks`（`banks.js`） | ✅ 部分 | 独立题库页；CRUD/归档/导入导出 | Phase 3 |
| Questions | 列表嵌在 `/banks`，详情 `/questions/:id` | 🟡 | 独立 `/questions` 页面 + 详情/编辑器；保留 7 题型/版本 | Phase 3 |
| Categories | 后端 CRUD 有，前端仅筛选 | 🟡 | 独立分类树管理页，完整 CRUD | Phase 3 |
| Knowledge Points | 后端 CRUD/合并有，前端仅筛选/展示 | 🟡 | 独立知识点树/合并页 | Phase 3 |
| Documents | `/documents`、`/documents/:id` | ✅ | 上传/解析/OCR/失败重试/页预览；SSE 进度 | Phase 4 |
| AI Generation | `/generate`、`/generations`、`/generations/:id` | ✅ | 生成、结果审核、批量通过/驳回、日志 | Phase 4 |
| AI Providers | `/ai` 页内区块 | 🟡 | 独立 `/ai/providers`（或明确合并页 + 路由别名）；Provider/Model/绑定/探测 | Phase 4 |
| Practice | `/practice`、session | ✅ | 8 模式、草稿、图片、评分 | Phase 5 |
| Grading | `/grading`、`/grading/:id` | ✅ | 确认/改分/驳回/重判/批量 + 联动 | Phase 5 |
| Mistakes | `/wrong` | ✅ | 目标 `/mistakes`；筛选/历史/练习/复习 | Phase 5 |
| Favorites | `/favorites` | ✅ | 目标 `/favorites`；标签/备注/练习 | Phase 5 |
| Spaced Review | `/review` | 🟡 | 目标 `/reviews`；SM-2、事件历史、时区 | Phase 5 |
| Exams | `/exams`、detail/attempt/result | ✅ | 试卷/尝试/快照/超时/正式分 | Phase 5 |
| Statistics | `/statistics` | 🟡 | 目标统计口径统一、缓存策略、图表 | Phase 5 |
| Jobs | 前端无入口 | ❌ | 独立 `/jobs`；列表/详情/日志/取消/重试/下载/SSE | Phase 1/6 |
| Settings | `/settings` | ✅ | 白名单/健康/安全设置；Token/配对 | Phase 1/6 |
| Backups | `/backups` | ✅ | 创建/下载/恢复/策略/恢复进度 | Phase 2/6 |

## 8. 不得静默删除/降级的旧能力

下列能力当前存在，Phase 1–7 若放弃必须记录明确决策/Issue，不能因为重写省略：

1. 题目版本历史与恢复。
2. AI 生成题必须人工审核后才能进入正式题库。
3. 图片答案上传/处理、OCR/视觉识别与人工确认。
4. 主观题 AI 评分 + 人工确认/改分/驳回/重判 + 调整审计。
5. 错题、收藏、SM-2 复习、考试正式成绩与历史快照。
6. 资料 PDF/DOCX/PPTX/XLSX/图片解析与 OCR。
7. 题目 JSON/XLSX 导入导出。
8. 自动/手动备份、pre_restore、恢复回滚。
9. 持久化任务（租约/心跳/取消/重试/日志）与重启恢复。
10. 单学习域下的无账号边界；但目标 LAN 必须新增 Token/配对，不等同“取消访问控制”。
11. 离线核心能力与本地资源约束（不得引入 CDN 替代）。

## 9. 需在进入 Phase 1 前确认的范围决策

| 编号 | 决策 | 旧行为 | 建议 |
|---|---|---|---|
| D-01 | 练习统计按“所有作答尝试”还是“仅每会话每题最新尝试” | 统计含所有 current confirmed attempts；摘要取最新 | 目标统一为“练习统计按 latest per session+question”，另提供“作答次数”指标；需产品确认 |
| D-02 | 人工改分后是否重算错题/复习 | 不重算（按 grading ID 去重） | 目标应重算；使用 append-only 评分事件/明确版本，避免重复计数 |
| D-03 | AI 待确认阶段作答状态 | answer.status=graded，驳回不回退 | 目标拆分“答题完成”和“评分状态”；不再用单状态混合语义 |
| D-04 | 手动/导入题是否免审 | 免审（直接 approved） | 保留旧规则或产品决定改成送审；若改，必须记录迁移/兼容策略 |
| D-05 | 考试结果何时揭晓答案/解析 | submitted 阶段即可见 | 产品确认“正式确认后才揭晓”或保留；目标 API 需按权限/状态裁剪 |
| D-06 | Office 内嵌图片 OCR、资料全文分析、公式渲染是否进入 1.0 | 未实现/源文本降级 | 列为 Phase 4 评估项；不能默认宣称支持 |
| D-07 | `document_analysis` 是否保留 | 死路径 | 如无用户价值则从目标接口/任务中明确移除；如保留则 Phase 4 实现并验收 |
| D-08 | 复习/错题是否绑定题目版本 | 否 | 目标必须定义；建议保存版本引用或明确“跟随当前题”并提示历史含义 |
| D-09 | 规范中“复习记录可追溯”的实现 | 仅当前记录 | 采用 `ReviewEvent` + `ReviewSchedule`；若不做，视为不满足目标验收 |
| D-10 | 旧项目最终归档方式 | 工作区中 | Phase 1 保留旧代码；新代码放独立目录；仅在 Phase 7/用户确认后归档旧代码；不删除数据目录 |

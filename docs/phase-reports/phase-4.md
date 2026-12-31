# 阶段完成报告

**阶段名称：** 阶段四：练习、图片作答与 AI 阅卷

**完成状态：** 实现、自动化测试、迁移检查、真实浏览器流程验证和独立审查已完成；**当前在 `phase-4-practice-grading` 分支等待用户验收，尚未合并到 `main`，阶段五未开始**。本环境的 AI 端到端验证使用本地假 OpenAI-compatible 服务，仅用于验证协议和工作流，不代表真实外部模型验收。

**本阶段完成内容：**

- 实现八种练习模式：顺序、随机、按知识点、按难度、按题型、错题、收藏、自定义；候选严格过滤 `approved`、`active`、未删除题目；不足时返回 409（40901）及可用数量；`POST /practice/preview` 提供真实可用数量和禁用原因。
- 实现练习会话生命周期：创建、列表、详情、草稿保存、提交、暂停/恢复、结束、恢复查看、活动时长累计和结果摘要。题目在创建时冻结版本与分值；提交前详情不返回答案/解析/评分。
- 实现作答记录：七种题型校验、草稿防抖保存、提交后锁定、重新作答新建 `attempt_no` 并保留旧历史；客观题规则判分自动确认（D-GRADE-01），填空按空位比例给分；主观题和图片题不产生假规则分。
- 实现多图答案附件：类型/魔数/大小校验，原图保存永不覆盖，追加、排序、旋转/裁剪/压缩、逻辑删除、受控原图/处理图读取；处理始终从原图重新生成，裁剪坐标按原图。
- 实现识别：OCR 与视觉识别、任务轮询、逐图识别文本、整体文本编辑确认；未确认识别文本不进入评分；识别失败保留旧文本；视觉识别必须绑定声明 `vision.supported=true` 的 `image_recognition` 模型。
- 实现 AI 文字/图片判分：提交时按用途创建 `text_grading`/`image_grading` AI 任务；严格校验 JSON 分数、评分点、理由与置信度，非法输出失败且不写假评分；结果必须 `pending_confirmation`，旧当前结果在确认新结果后才被替换。
- 实现阅卷：待确认队列/类型/状态/方式/会话筛选、详情、确认、人工改分（前后分与原因审计）、驳回（原因）、重新判分（旧结果非当前）、批量确认逐项独立结果；阶段四不写错题/复习/统计，接口返回 `linked` 延迟摘要。
- 实现前端：`/practice`、`/practice/sessions/:id`、`/answers/:answerId/images`、`/grading`、`/grading/:id`；支持真实接口、草稿自动保存、题号导航、图片处理/识别、AI 待确认入口、阅卷操作和深浅主题。
- 浏览器验证发现并修复：图片“裁剪/压缩”崩溃（按钮 `text` 属性误嵌套进 `on`）、练习中心异步预览后“开始练习”按钮仍禁用、阅卷列表三列布局、状态/模型标签显示。修复后浏览器无控制台错误。

**修改的文件：**

- 后端新增：`backend/app/services/answer_service.py`、`practice_service.py`、`attachment_service.py`、`recognition_service.py`、`ai_grading_service.py`、`grading_service.py`、`backend/app/api/v1/practice.py`、`answers.py`、`grading.py`、`backend/app/workers/answer_handlers.py`、`backend/app/ai/grading_prompts.py`。
- 后端修改：`backend/app/api/v1/__init__.py`、`backend/app/workers/handlers.py`、`ai_handlers.py`。
- 前端新增：`frontend/js/pages/practice.js`、`practice-session.js`、`answer-images.js`、`grading.js`、`grading-detail.js`、`frontend/js/answer-ui.js`、`frontend/css/practice.css`、`grading.css`。
- 前端修改：`frontend/js/app.js`、`shell.js`、`api.js`、`frontend/index.html`。
- 测试新增：`test_practice_api.py`、`test_practice_preview.py`、`test_answer_lifecycle.py`、`test_answer_images.py`、`test_recognition.py`、`test_ai_grading.py`、`test_grading_review.py`、`test_grading_guards.py`、`test_practice_frontend_static.py`、`test_grading_frontend_static.py`。
- 文档：`README.md`、`docs/00`、`docs/01`、`docs/02`、`docs/03`、本报告、`docs/screenshots/phase4-*.png`。

**数据库变更：**

- 无表结构变更；仍为 31 张业务表与 `alembic_version`，无新 Alembic 迁移。
- 复用既有 `practice_sessions`、`answer_records`、`answer_attachments`、`grading_results`、`grading_adjustments`、`ai_tasks` 等表；未新增默认设置。

**测试情况：**

- 完整测试命令：`.\.venv\Scripts\python.exe -m pytest backend/tests -q`
  - 当前结果：**256 passed in 46.58s**（2026-12-31，最终复跑）。
- 测试覆盖：八种模式/候选门禁/快照/会话生命周期；草稿/提交/重复提交/重做历史/规则判分；多图上传/魔数/处理/排序/删除/草稿门禁；OCR 与视觉识别、确认、失败保留旧文本；文字/图片 AI 判分 JSON 校验、未绑定 40905、无绑定提交、重判新旧当前结果；确认/改分/驳回/重判/批量；前端静态路由、真实 API、无 `innerHTML`、状态门禁和移动端布局；类型筛选与 `answer_mode` 展示。
- 迁移检查（临时数据目录）：`alembic upgrade head` 成功；`alembic check` 输出 `No new upgrade operations detected.`；`alembic current` 为 `initial_schema (head)`；表数为 32（31 张业务表 + `alembic_version`）。

**真实浏览器流程验证（2026-12-31）：**

- 环境：Chrome 159 headless（CDP），应用 `127.0.0.1:8123`，隔离数据目录；AI 使用本地假 OpenAI-compatible 服务，OCR 使用真实 tesserocr；测试数据在 `.test-tmp/phase4-smoke`，不属于提交。
- 通过 `/banks` 界面创建“阶段四冒烟题库”并新建 6 道题（1 道规则单选、3 道主观题、2 道图片题）；AI 服务商/模型/用途绑定通过 API 预置，仅用于协议验证。
- 通过 `/practice` 界面设置数量并开始练习；完成规则题 A 选项提交（自动确认 5/5）、3 道主观题提交（AI 待确认）。
- 图片题一：上传 2 张图片，真实执行裁剪/旋转/压缩（原图保留），OCR 后不确认，提交后保持 `recognized_text` 而 `answer_text` 为空；图片题二：上传图片，使用视觉 AI 识别并确认文本后提交。
- 假服务请求日志确认：图片题一的图片判分请求包含 2 张图片且“用户已确认文本答案：（无）”，不包含 OCR 文本；图片题二包含已确认文本。图片题一 `recognition_source=ocr` 且未确认；图片题二 `recognition_source=vision_ai` 且已确认。图片判分任务均为 `image_grading`，视觉识别为 `image_recognition`。
- 通过 `/grading` 与 `/grading/:id` 窗口完成：主观题一确认、主观题二改分 4.0→4.5（记录原因）、主观题三驳回后重新判分（旧 rejected 非当前、新 pending 当前）、图片题二批量确认成功；图片题一保持待确认。
- 结束练习后的真实摘要：已确认 4、待确认 2、已确认正确率 100%、已确认得分率 83%（16.5/20）；结果页逐题展示已确认正式分、待确认原始分、评分点/解析/参考答案和阅卷入口。
- 浏览器控制台错误数：0（最终修复后重新加载/重新截图验证）。10 张深浅主题截图见文末。
- 独立审查修复后的浏览器回归：历史/非当前评分详情只显示“历史评分”且没有改分/重判/驳回/确认按钮；移除 `text_grading` 绑定后提交的答案进入“待确认/尚无评分结果”并出现“触发 AI 判分”，重新绑定后通过该按钮成功触发并生成 AI 待确认结果；控制台错误数 0。新增截图 `phase4-grading-history-dark.png`、`phase4-nograde-trigger-dark.png`。

**独立审查（2026-12-31）：**

- Fresh reviewer 只读审查 `main..HEAD`，审查时全量测试 **249 passed**，结论 **Not ready to merge**：Critical 1、Important 6、Minor 7。审查发现并已修复：
  - **C-1（Critical）**：在途重判期间用户确认旧当前结果后，确认成绩会被后台新结果静默替换。修复：重判/强制重新判分在创建任务时立即将旧当前行置为非当前（待确认转 `superseded`）；同一答案已有 pending/running 判分任务时拒绝再创建；后台判分只接受最新判分任务，且绝不覆盖当前 `confirmed` 结果。
  - **I-1**：确认/改分/驳回未强制当前结果；历史 rejected 可被改分。修复：三个动作都要求 `is_current=1`，列表返回 `is_current`，前端对历史结果隐藏操作。
  - **I-2**：已结束会话摘要冻结且漏计无评分/判分失败答案。修复：结束会话摘要按当前数据实时重算，待确认数包含无当前评分/判分失败的最新答案；确认/改分/驳回/重判/后台判分后刷新 `summary_json`。
  - **I-3**：无评分/失败答案在前端无法触发判分，并错误指向阅卷队列。修复：答题页、结果页和图片页提供“触发 AI 判分”按钮调用 `POST /answers/{id}/grade`，显示真实绑定错误和 AI 配置链接；不再显示虚假的阅卷恢复提示。
  - **I-4**：OCR/视觉识别和 AI 图片判分使用原图而非用户处理图。修复：优先使用 `processed_relative_path`，缺失时回退原图；补充 OCR 与图片判分请求的回归测试。
  - **I-5**：过期识别任务可覆盖新识别文本。修复：识别进行中拒绝第二任务；后台识别只接受仍是当前 `recognition_task_id` 的任务，旧任务失败也不会改写当前识别状态。
  - **I-6**：客观题图片仅图片时绕过结构化答案进入 AI 判分；`/answers/{id}/grade` 未同步规则判分。修复：客观题图片提交必须具备结构化答案；`/grade` 对无当前评分的客观题同步规则判分；前端 `hasAnswer` 对客观题要求结构化答案，不再把附件当作完整答案。
- 修复后验证：**256 passed in 46.06s**；后端回归覆盖确认竞态、重复任务、非当前历史动作、摘要晚确认、无绑定/失败后触发判分、处理后图片参与 OCR/AI、识别竞态、客观图片结构化答案、规则 `/grade`、旧后台任务不能覆盖新任务；浏览器回归覆盖历史详情与无评分触发路径。按计划未做第二次整分支审查、未合并 `main`、未进入阶段五。

**未解决问题与已知限制：**

- **本环境未验证真实外部模型**：AI 识别/判分与阅卷流程使用本地假 OpenAI-compatible 服务；真实服务商的协议、鉴权、限流、视觉能力差异仍需在正式部署环境用真实配置复核。
- **KaTeX 本地资源缺失**：当前检出没有 `frontend/assets/vendor/katex/`，且无外网；`answer-ui.js` 在 `window.katex` 可用时渲染公式，否则安全显示 LaTeX 源文本，不伪造公式。公式视觉验收需补充本地 KaTeX 资源。
- 阶段四不实现错题/复习/考试/统计；`wrong`/`favorite` 模式只读取已有表，阶段四新数据不会写入这些表；`linked` 仅返回 `deferred`。
- 浏览器自动化由验证环境自带的 Node CDP 驱动，不是应用运行时依赖；项目仍为无构建步骤的原生 ES Modules。
- 阶段四的图片识别/判分失败按任务失败和旧文本保留处理；没有真实外部模型时，不能把假服务结果当作能力验收。

**遗留 Minor（修复轮未处理，按计划记录）：**

- M-1：AI 判分 JSON 的 `loss_reason`/`suggestions`/`reference_answer` 缺少数值/类型归一化（任务安全失败，但浪费一次尝试）。
- M-2：评分详情 AI `confidence` 为空时显示 `0%`，列表显示 `—`，需统一为 `—`。
- M-3：API 小差异：重复提交返回 200 空结果而非 409；`/grading/{id}/regrade` 返回 `task_id/ai_task_id/purpose` 而非 `grading_result_id/task_id`；识别确认接受空字符串；图片处理响应未返回处理图新尺寸。
- M-4：识别中答案被提交/删除可能导致 recognition 状态停留在 pending；子集识别会丢弃其他图片的整体识别文本（当前 UI 总是识别全部图片）。
- M-5：多文件上传后段校验失败时已写出的前段原图文件可能残留（数据库行会回滚）。
- M-7：部分边界仍主要依赖浏览器验证/静态检查而非自动行为测试（历史/非当前 UI、跨 worker 竞态、重复提交、图片类型/魔数拒绝等）。本轮已为 C-1/I-1–I-6 增加后端和浏览器回归。

**验收与后续：**

1. 用户验收阶段四（`phase-4-practice-grading` 分支）；确认后再决定是否合并到 `main`。
2. 正式环境配置真实 OpenAI-compatible 服务商与模型，绑定 `text_grading`、`image_grading`、`image_recognition`，重新验证真实识别/判分与阅卷。
3. 阶段五开始前补齐 KaTeX 本地资源（若公式渲染属于本阶段验收），并复核真实 OCR/视觉能力；阶段五（错题、复习、考试、统计）未开始。

**阶段四截图：**

![练习中心（深色）](../screenshots/phase4-practice-dark.png)

![练习结果摘要（深色）](../screenshots/phase4-session-dark.png)

![图片作答 / 识别（深色）](../screenshots/phase4-images-dark.png)

![AI 阅卷队列（深色）](../screenshots/phase4-grading-dark.png)

![AI 阅卷详情（深色）](../screenshots/phase4-grading-detail-dark.png)

浅色主题：

![练习中心（浅色）](../screenshots/phase4-practice-light.png)

![练习结果摘要（浅色）](../screenshots/phase4-session-light.png)

![图片作答 / 识别（浅色）](../screenshots/phase4-images-light.png)

![AI 阅卷队列（浅色）](../screenshots/phase4-grading-light.png)

![AI 阅卷详情（浅色）](../screenshots/phase4-grading-detail-light.png)

独立审查修复后的补充截图：

![历史/非当前评分详情（深色）](../screenshots/phase4-grading-history-dark.png)

![未绑定答案的触发判分入口（深色）](../screenshots/phase4-nograde-trigger-dark.png)

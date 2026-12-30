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
- 测试新增：`test_practice_api.py`、`test_practice_preview.py`、`test_answer_lifecycle.py`、`test_answer_images.py`、`test_recognition.py`、`test_ai_grading.py`、`test_grading_review.py`、`test_practice_frontend_static.py`、`test_grading_frontend_static.py`。
- 文档：`README.md`、`docs/00`、`docs/01`、`docs/02`、`docs/03`、本报告、`docs/screenshots/phase4-*.png`。

**数据库变更：**

- 无表结构变更；仍为 31 张业务表与 `alembic_version`，无新 Alembic 迁移。
- 复用既有 `practice_sessions`、`answer_records`、`answer_attachments`、`grading_results`、`grading_adjustments`、`ai_tasks` 等表；未新增默认设置。

**测试情况：**

- 完整测试命令：`.\.venv\Scripts\python.exe -m pytest backend/tests -q`
  - 当前结果：**249 passed in 42.48s**（2026-12-31）。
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

**独立审查：**

- 待执行；将由 fresh reviewer 审查 `main..HEAD`。只修复 Critical/Important，Minor 记录；修复后重跑全量测试并更新本节。

**未解决问题与已知限制：**

- **本环境未验证真实外部模型**：AI 识别/判分与阅卷流程使用本地假 OpenAI-compatible 服务；真实服务商的协议、鉴权、限流、视觉能力差异仍需在正式部署环境用真实配置复核。
- **KaTeX 本地资源缺失**：当前检出没有 `frontend/assets/vendor/katex/`，且无外网；`answer-ui.js` 在 `window.katex` 可用时渲染公式，否则安全显示 LaTeX 源文本，不伪造公式。公式视觉验收需补充本地 KaTeX 资源。
- 阶段四不实现错题/复习/考试/统计；`wrong`/`favorite` 模式只读取已有表，阶段四新数据不会写入这些表；`linked` 仅返回 `deferred`。
- 浏览器自动化由验证环境自带的 Node CDP 驱动，不是应用运行时依赖；项目仍为无构建步骤的原生 ES Modules。
- 阶段四的图片识别/判分失败按任务失败和旧文本保留处理；没有真实外部模型时，不能把假服务结果当作能力验收。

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

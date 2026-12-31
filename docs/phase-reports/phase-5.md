# 阶段完成报告

**阶段名称：** 阶段五：错题、收藏、间隔复习、模拟考试与学习统计

**完成状态：** 实现、自动化测试、迁移检查、真实浏览器流程验证和独立审查均已完成，独立审查的 6 项 Important 已修复并加入回归测试，**当前在 `phase-5-review-exams-stats` 分支等待用户验收，尚未合并到 `main`，阶段六未开始**。本环境考试与判分的 AI 端到端验证使用本地假 OpenAI-compatible 服务；真实外部模型仍需按正式配置复核。

**本阶段完成内容：**

- **错题自动收集**：只在 `GradingResult.is_current=1 AND status='confirmed'` 且 `final_score < max_score` 时写入；同一 grading 不重复累计；再次答错重新激活已掌握错题，答对不自动移除。提供按题型/知识点/掌握状态/排序的错题列表、备注/掌握 PATCH、历史作答与评分链查询；规则自动确认和 AI 手工确认都接入同一联动入口。
- **收藏夹**：新增收藏增删改查；从题目详情和答题页可收藏/取消；收藏页支持标签过滤、加载列表内搜索、备注、取消收藏和收藏题练习；收藏模式练习使用真实收藏表。
- **间隔复习**：实现可插拔策略接口与 SM-2 默认实现；参数来自 `review.strategy`，质量分按得分率映射；复习记录幂等更新；考试是否纳入由 `review.include_exams` 唯一切换；提供记录列表、暂停/恢复/掌握、真实计数与策略摘要、复习会话创建、复习历史和复习会话作答。
- **模拟考试**：支持手动选题与分组随机组卷、总分/时长/题目可用性校验；创建/编辑/归档、开始、草稿作答、覆盖保存、提交、多次尝试、结果与历史；未作答题生成 0 分规则评分且不调用 AI；主观/图片已作答进入 AI；考试题分值用于规则和 AI 满分；考试确认门禁、正式成绩、AI 判分最大分修正、超时自动交卷（`exam.auto_submit_on_timeout` 可关）与迟到保存拒绝。
- **学习统计**：`overview`、`trends`、`knowledge-points`、`wrong-questions` 四个接口只使用当前已确认结果；正确率按客观题满分/主观题 `stats.subjective_correct_ratio` 口径；`learning_daily_stats` 全局缓存与 `stats_rebuild` 后台重建，`stats.timezone` 变更入队全量重建；题库过滤实时聚合；正确率/得分率、知识点掌握和错题分布均来自真实记录。
- **评分联动**：`linked` 不再是 `deferred`，返回真实错题、复习、统计刷新日期和考试记录摘要；评分确认/改分/重判/驳回的详情与响应复用同一读模型，所有确认路径统一进入 `learning_service`；考试确认/改分后重算正式分，统计只读取确认考试。
- **前端**：新增 `/wrong`、`/favorites`、`/review`、`/exams`、`/exams/:id`、`/exams/:id/attempt`、`/exams/:id/result`、`/statistics` 页面；题目详情和答题页加入收藏；阅卷详情展示阶段五联动；总览加入仅已确认的学习概况；导航加入错题、收藏、复习、考试、统计。图表使用本地原生 SVG（当前检出没有 ECharts，无外网，不引入 CDN，不伪造数据）。
- **测试**：新增 `test_wrong_questions.py`、`test_favorites.py`、`test_review_api.py`、`test_statistics.py`、`test_exam_papers.py`、`test_exam_attempts.py`、`test_exam_confirmation.py`、`test_phase5_frontend_static.py`；独立审查修复后全量测试 **299 passed**。覆盖确认幂等、确认/改分/驳回/重判联动、过滤和摘要、SM-2 质量转换、跨时区日期、统计排除待确认/非当前、随机组卷不足与分组可用数、考试确认门禁、超时自动交卷开关、AI 使用试卷题分及提示满分、原始分含待确认、考试日缓存与跨日确认、客观图片提交门禁、`linked` 真实值等。

**迁移与数据库：**

- 未新增表、未修改既有模型字段；继续使用阶段一的 31 张业务表与 `alembic_version`。
- 临时数据目录执行 `alembic upgrade head` 成功，`alembic check` 无新操作，`alembic current` 为 `initial_schema (head)`；数据库共 32 张表（31 业务表 + `alembic_version`）。未新增设置键；仅给现有 `review.strategy.name` 增加只接受 `sm2` 的校验。

**真实浏览器验证：**

- Chrome 159 headless，应用 `127.0.0.1:8124`，隔离数据目录 `.test-tmp/phase5-smoke/data`，本地假 OpenAI-compatible 服务 `127.0.0.1:8765`，真实 Worker。
- 通过 API 预置假服务商、模型、用途绑定、题库、知识点和两道题，再通过界面完成：
  - 练习客观题错误提交，规则评分自动确认，错题本出现记录并查看历史；
  - 从题目详情收藏，收藏夹显示并支持取消收藏；
  - 手动开始复习会话，提交并结束，复习历史出现会话；
  - 在 `/exams` 手动创建 2 题试卷（总分 10），开始考试、保存草稿、提交，结果先显示“待确认 / 非正式”；在阅卷确认 AI 评分后，考试记录变为正式，结果页显示“全部当前评分已确认”；阅卷详情显示阶段五联动（错题/复习/统计/考试）；
  - 在 `/exams` 通过“随机分组”创建 1 题试卷，详情显示随机组卷；
  - `/statistics` 显示已确认统计和 5 个真实 SVG 图表；`/` 总览显示仅已确认的学习概况；错题/收藏/复习/考试/统计深色与浅色截图均采集。
- 浏览器控制台错误数：0。截图见文末。
- 超时自动交卷、超时手动提交、迟到保存拒绝和考试确认门禁由后端回归测试覆盖；浏览器验证了正常的待确认→确认→正式流程。
- 独立审查修复后，使用修复后的后端重新启动应用并重建测试数据统计缓存，重新采集错题/收藏/复习/示例卷/统计/总览的深浅色截图；控制台仍为 0 错误。

**已知限制与 Phase 6 事项：**

- 当前检出无 ECharts 本地发行包且无外网；统计图表使用 `frontend/js/charts.js` 原生 SVG。ECharts 的正式引入属于阶段六资源补齐项；不把 SVG 说成 ECharts。
- 系统设置页仍是阶段六页面；复习页展示策略摘要，不渲染指向不存在 `/settings` 的死链。`PUT /settings` 已支持调整。
- 真实外部 AI 模型、真实 OpenAI-compatible 服务差异仍未验证；本环境只验证协议和工作流。
- 无账号系统，统计与错题/复习/考试为全局学习域（C-11）。
- 阶段五只注册 `sm2` 策略。
- 一次全量测试曾因既有固定分钟窗口限流测试跨分钟边界失败（单测通过、立即重跑通过）；未在阶段五修改该限流行为，作为已知测试时序问题记录。
- 独立审查记录的 Minor 未进入修复范围，保留待后续处理：考试超时后答题页不主动轮询服务端自动交卷结果，旧答题 URL 仍可渲染；考试结果页图片作答数量读取路径不生效；复习历史列表未展示摘要中的确认正确率/待确认数；错题分布包含已掌握题；`ExamSubmitRequest.reason` 未限制为 `manual`；`learning_daily_stats` 每次都全量扫描学习数据，较大数据量下有性能改进空间；`GET /exams/{id}` 管理详情按规范暴露参考答案（无账号体系下的既定边界）。

**独立审查：**

- 审查范围 `e8a754c..e9d0b7a`（`main..phase-5-review-exams-stats`），审查前全量 **294 passed**；审查结论 **无 Critical，6 项 Important，总体“With fixes”**。
- 已修复的 Important：
  1. 考试提交/确认未刷新 `learning_daily_stats`：现在考试提交后刷新会话日期和考试确认日期，AI 确认/改分路径在刷新答案日期的同时刷新考试确认日期；纯客观考试提交和跨日确认均有回归测试。
  2. 待确认 AI 评分到达、驳回、重判时 `exam_records.raw_score` 未重算：AI 结果落库、失败标记、驳回和重判/作废路径均调用考试记录对账，原始分包含当前最新原始分（含待确认），并新增待确认→驳回→重判测试。
  3. 客观题图片作答在考试提交时静默 0 分：手动提交复用阶段四结构化答案门禁并返回待确认题目；超时自动提交允许规则 0 分并明确记录，测试覆盖两者。
  4. AI 评分提示仍使用题目默认分：现在把解析出的试卷题分传入评分提示，提示与校验共用同一满分；测试覆盖试卷分低于默认分且返回分介于两者之间的失败场景。
  5. `GET /review/history` 日期过滤契约不一致：改为 `from`/`to` 的 `YYYY-MM-DD`，默认统计时区当天，非法日期返回 400；新增测试。
  6. 随机组卷不足只返回首个分组且前端看不到明细：现在返回全部分组的 `available/requested`，`ApiError` 保留响应 `data`，试卷表单显示逐组可用数；新增测试和静态断言。
- 修复后全量测试 **299 passed**；另有 5 项新回归测试（考试日缓存、跨日确认、原始分流转、客观图片门禁、AI 提示满分及日期过滤/分组明细断言）。本节 Minor 列表即审查中记录、未进入修复范围的条目。

**阶段五截图：**

![错题本（深色）](../screenshots/phase5-wrong-dark.png)

![收藏夹（深色）](../screenshots/phase5-favorites-dark.png)

![间隔复习（深色）](../screenshots/phase5-review-dark.png)

![模拟考试列表（深色）](../screenshots/phase5-exams-dark.png)

![考试结果（待确认，深色）](../screenshots/phase5-exam-result-pending-dark.png)

![考试结果（正式，深色）](../screenshots/phase5-exam-result-formal-dark.png)

![学习统计（深色）](../screenshots/phase5-statistics-dark.png)

![阶段五联动（深色）](../screenshots/phase5-grading-linked-dark.png)

浅色主题：

![错题本（浅色）](../screenshots/phase5-wrong-light.png)

![收藏夹（浅色）](../screenshots/phase5-favorites-light.png)

![间隔复习（浅色）](../screenshots/phase5-review-light.png)

![模拟考试列表（浅色）](../screenshots/phase5-exams-light.png)

![考试结果（浅色）](../screenshots/phase5-exam-result-light.png)

![学习统计（浅色）](../screenshots/phase5-statistics-light.png)

![总览（浅色）](../screenshots/phase5-dashboard-light.png)

# 架构与数据设计

## 1. 总体结构

```text
浏览器（原生 HTML/CSS/ES Modules）
        │ JSON / multipart / 文件，/api/v1
        ▼
FastAPI（单进程 Uvicorn）
  ├─ 中间件：Request ID、CIDR、Origin/CORS、限流、安全头、请求体、维护模式
  ├─ api/v1（薄路由） → services（业务） → models/数据库
  ├─ 文件与静态前端（frontend/ 同源提供，data/ 不公开）
  └─ SQLite（WAL，短事务）
        ▲
独立 Worker（python -m app.worker）
  ├─ background_tasks 持久化队列：租约、心跳、取消、重试、日志
  └─ 处理器：文档解析/OCR、AI 生成/阅卷、导入导出、备份、统计重建
```

- 前后端只通过 API 通信；前端不承担判分、权限或数据库逻辑。
- 耗时任务统一入队，API 只返回 `task_id`；Worker 与 Web 进程分离。
- 无账号/登录：所有客户端共享同一数据域，仅用于可信局域网。

## 2. 后端模块

```text
backend/app/
├── main.py / run.py / worker.py   应用入口、启动器、Worker 入口
├── core/                         配置、日志、中间件、异常、响应、加密、时间
├── db/                           engine、会话、PRAGMA、种子设置
├── models/                       31 张业务表的 SQLAlchemy 模型
├── services/                     题库、资料、AI、练习、阅卷、复习、考试、统计、备份、任务
├── api/v1/                       薄路由
├── workers/                      队列、租约、注册表、任务处理器
├── ai/                           OpenAI-compatible 客户端、能力检测、提示词、JSON 校验
├── document_parser/              PDF/DOCX/PPTX/XLSX/图片解析与 OCR
└── migrations/                   Alembic：单一初始迁移 initial_schema
```

AI 通过 `app/ai/` 统一封装：能力按需检测；视觉要求 `vision.supported=true`；结构化输出未知时使用提示词加严格解析，不假设支持。AI 题目只能以 `pending_review` 写入，正式查询必须有 `review_status='approved'`、`status='active'` 且未删除。

## 3. 数据目录

```text
data/
├── database/app.db               SQLite + WAL
├── uploads/documents/            资料原文
├── uploads/pages/                页面渲染图
├── uploads/answers/              答案原图与处理图
├── uploads/exports/              导出文件
├── backups/                      备份 zip
├── logs/                         应用/Worker 日志
└── keys/master.key               主密钥，不入库、不备份、不进日志
```

`data/database`、`data/uploads`、`data/backups`、`data/keys` 不通过静态文件服务公开，只经 API 受控访问。

## 4. 数据模型

数据库固定为 31 张业务表与 1 张 `alembic_version`；迁移 `initial_schema` 是唯一版本。表按领域分组：

| 领域 | 表 |
|---|---|
| 题库基础 | `question_banks`、`categories`、`questions`、`question_versions`、`knowledge_points`、`question_knowledge_points` |
| 资料 | `documents`、`document_pages` |
| AI | `ai_providers`、`ai_models`、`ai_tasks`、`ai_task_logs`、`ai_usage_logs` |
| 练习/答题 | `practice_sessions`、`answer_records`、`answer_attachments`、`grading_results`、`grading_adjustments` |
| 学习数据 | `wrong_questions`、`review_records`、`favorites`、`learning_daily_stats` |
| 考试 | `exam_papers`、`exam_questions`、`exam_records` |
| 系统/任务 | `app_settings`、`backup_records`、`question_tags`、`question_tag_relations`、`background_tasks`、`background_task_logs` |

关键约定：

- 主键为 UUID 字符串；时间为 UTC 毫秒整数；JSON 存 TEXT；`foreign_keys=ON`、WAL、`busy_timeout=5000`、`synchronous=NORMAL`。
- 练习、复习、考试共用 `practice_sessions`；考试通过 `exam_records.session_id` 关联。
- 题目、版本、答题和评分历史不覆盖；题目内容修改生成新版本。
- 只有 `GradingResult.is_current=1 AND status='confirmed'` 进入正式成绩、错题、复习、统计和考试正式分。
- 学习统计是缓存，可从原始表全量重建；`learning_daily_stats` 不是权威数据源。
- AI 题目、来源、模型能力、复习策略、统计口径和 API Key 等业务规则见 `docs/api.md` 与 settings 定义。

详细字段以 `backend/app/models/` 和 `backend/migrations/` 为准；本文件只保留领域边界和不变量。

## 5. API 约定

- 前缀 `/api/v1`；成功响应 `{code:0,message:"success",data}`，失败响应 `{code,message,data,request_id}`；每个响应带 `X-Request-ID`。
- 错误码：40001 请求无效、40401 不存在、40901 状态冲突、42200 校验失败、50301 不可用、50302 维护中。
- 完整机器可读定义：`docs/openapi.json`（由 `scripts/export-openapi.py` 导出）；补充约定见 `docs/api.md`。
- 后台任务查询与日志在 `/tasks`；任务失败带错误码、错误信息和日志。
- 来源访问受 CIDR、Origin/CORS、限流控制；服务不暴露到公网。

## 6. 前端

- 原生 ES Modules、无构建工具；深色/浅色主题由 `localStorage['aqb.theme']` 和服务端默认主题控制。
- 左侧命令栏 + 顶部栏；≤820px 移动端导航横向滚动，页面内容和表格自适应。
- 页面路由：

| 路由 | 页面 |
|---|---|
| `/` | 总览 |
| `/banks`、`/questions/:id` | 题库、题目详情 |
| `/documents`、`/documents/:id` | 资料、解析详情 |
| `/generate`、`/generations`、`/generations/:id`、`/ai` | 生成、审核、AI 配置 |
| `/practice`、`/practice/sessions/:id`、`/answers/:answerId/images` | 练习、答题、图片回答 |
| `/grading`、`/grading/:id` | 阅卷 |
| `/wrong`、`/favorites`、`/review` | 错题、收藏、间隔复习 |
| `/exams`、`/exams/:id`、`/exams/:id/attempt`、`/exams/:id/result` | 模拟考试 |
| `/statistics`、`/settings`、`/backups` | 统计、设置、备份 |

- 图表使用本地原生 SVG，不伪造数据、不加载 ECharts；未加载 KaTeX 时安全显示 LaTeX 源文本。
- 页面加载失败时显示请求 ID、重试/重新加载；LAN HTTP 下复制请求 ID 使用 textarea/execCommand 回退。
- 视觉规则：单一 lime 强调色、直角/切角、Saira 字体、细线分区、禁用循环装饰动画；浅色与深色为两套完整主题。

## 7. 备份、恢复与维护

- 备份：SQLite 在线 `sqlite3.Connection.backup` 生成一致快照；zip 包含数据库、清单和可选 `uploads/`。清单含应用版本、Schema 版本、创建时间、文件哈希和上传声明。
- 自动备份由 Worker 每约 60 秒检查；创建/调度/清理/删除使用 SQLite `BEGIN IMMEDIATE` 串行化；`pre_restore` 不参与保留数量清理。
- 恢复：先验证压缩包、清单、数据库完整性和 Alembic 版本（清单与数据库必须一致）及上传哈希；独占维护锁后等待运行任务，创建 `pre_restore`，替换数据库/上传目录，执行迁移、重建统计并记录恢复次数。替换后失败回滚，维护锁仅由持有者释放。
- 维护锁是 `data/maintenance.json`，跨 API/Worker 进程生效；普通写入返回 503/50302，Worker 停止领取新任务。
- 备份不包含主密钥、日志、旧备份或 `.env`；跨机器恢复前需迁移主密钥。

## 8. 约束与交付边界

- **无账号体系**：不能按用户区分数据；属于单机/单学习域边界。
- **ECharts/KaTeX**：当前检出没有本地发行包；统计使用原生 SVG，公式降级显示源文本。若后续交付需要，应把完整本地发行包及许可证放入 `frontend/assets/vendor/`，不能改用 CDN。
- **真实外部 AI**：本环境只验证本地假 OpenAI-compatible 服务；正式环境需用真实凭据复核协议、鉴权、限流和能力。
- **目标局域网**：第二台设备、防火墙、目标机 OCR 和离线资源需要在交付环境复核。
- **数据目录权限**：生产环境限制目录权限；主密钥和数据库备份分别保管。恢复期间不要手工删除数据目录或备份文件。

# 项目实施计划

**项目：** AI 智能题库系统（局域网部署）
**文档版本：** V1.0（用户已确认按推荐方案执行）
**依据：** `AGENT.md` 全部章节；当前工作区 `D:\FOX\VScode\题库`。
**状态：** 阶段一、阶段二、阶段三、阶段四、阶段五已通过用户验收并合并到 `main`（阶段三合并提交 `e809495`，2026-12-30；阶段四合并提交 `e66fe79`，2026-12-31；阶段五合并提交 `0563c3b`，2026-12-31）；阶段六（完善、备份、测试与交付）已完成独立审查并修复 Critical/Important，当前在 `phase-6-polish-backup-delivery` 分支等待用户验收，计划见 [`docs/superpowers/plans/2026-12-31-phase6-polish-backup-delivery.md`](superpowers/plans/2026-12-31-phase6-polish-backup-delivery.md)，阶段报告见 [`docs/phase-reports/phase-6.md`](phase-reports/phase-6.md)。阶段五计划见 [`docs/superpowers/plans/2026-12-31-phase5-review-exams-stats.md`](superpowers/plans/2026-12-31-phase5-review-exams-stats.md)，报告见 [`docs/phase-reports/phase-5.md`](phase-reports/phase-5.md)。阶段三计划见 [`docs/superpowers/plans/2026-12-30-phase3-ai-generation.md`](superpowers/plans/2026-12-30-phase3-ai-generation.md)，阶段四计划见 [`docs/superpowers/plans/2026-12-30-phase4-practice-grading.md`](superpowers/plans/2026-12-30-phase4-practice-grading.md)。报告见 [`docs/phase-reports/phase-1.md`](phase-reports/phase-1.md)、[`docs/phase-reports/phase-2.md`](phase-reports/phase-2.md)、[`docs/phase-reports/phase-3.md`](phase-reports/phase-3.md)、[`docs/phase-reports/phase-4.md`](phase-reports/phase-4.md)。本文档其余部分保留为初始设计与六阶段计划。

---

## 1. 现状检查

| 检查项 | 结果 |
|---|---|
| 工作目录 | `D:\FOX\VScode\题库` |
| 已有项目代码 | 无（仅检查过程中生成的 `.dsh-acl-recovery/` 权限恢复记录与本设计文档） |
| Git 仓库 | 无（阶段一初始化） |
| Python | 3.14.11（当前仅此版本；pip 可用） |
| Node.js / npm | 未安装（前端不依赖构建工具，无需 Node） |
| Tesseract OCR | 阶段二通过 `tesserocr` wheel（内置 Tesseract 5.5.4）与 `docfgp-languages` 提供；系统 CLI 可选 |
| 已装关键 Python 包 | 仅检测到 `pymupdf`；项目依赖尚未安装 |

**结论：** 项目为空，可以从头开发；阶段二起 OCR 依赖由 Python 包提供，不再需要系统 Tesseract 安装。

---

## 2. 总体架构

```text
浏览器（原生 HTML/CSS/JS，ES Modules，无构建工具）
        │  JSON / multipart / 二进制，/api/v1
        ▼
FastAPI 应用（单进程 Uvicorn）
  ├─ 中间件：Request ID、CIDR、Origin/CORS、限流、安全头、请求体上限
  ├─ /api/v1 路由层（薄）→ services（业务）→ repositories（数据访问）
  ├─ 文件服务：资料原文、页面图、答案图片（受控读取，不暴露数据目录）
  └─ 静态前端：frontend/ 经同源提供服务
        │ SQLite（WAL，短事务）
        ├─ app.db
        ├─ data/uploads/...（原文件与派生图）
        ├─ data/backups/...
        ├─ data/logs/...
        └─ data/keys/（API Key 加密主密钥，独立保存）
        ▲
独立 Worker 进程（python -m app.worker）
  ├─ 轮询 SQLite 持久化队列 background_tasks
  ├─ 处理器注册表（解析、OCR、AI 提取/生成/阅卷、导入导出、备份、统计重建）
  ├─ 租约/心跳/取消/重试/日志
  └─ AI 适配器（HTTPX + tenacity）、文档解析器、评分器、备份服务
```

- **前后端职责分离**：前端只通过 API 通信；不含业务判分、权限或数据库逻辑。
- **数据库操作统一管理**：模型 + repository；事务边界在 service；API 层不直接写 SQL。
- **AI 请求统一封装**：`app/ai/` 负责协议、能力门禁、重试、JSON 解析/校验、用量日志；业务模块不直接发 HTTP。
- **后台任务**：所有耗时操作（解析、OCR、AI、导入导出、备份）入队；API 只入队并返回 task_id。
- **任务状态与日志**持久化；Worker 独立进程运行；Web 进程不执行耗时任务（测试可用同步执行器）。
- **无账号/登录/密码**；所有共享同一数据域；安全措施见第五章与部署说明草案。

### 2.1 后端模块规划

```text
backend/
├── app/
│   ├── main.py                 # create_app / 生命周期
│   ├── run.py                  # 启动器：探测局域网 IP、启动 API 与 Worker
│   ├── worker.py               # 独立 Worker 入口
│   ├── core/                   # 配置、日志、中间件、异常、响应、加密、时间、分页
│   ├── db/                     # engine/session/base/PRAGMA/种子设置
│   ├── models/                 # 31 张表的 SQLAlchemy 模型（按域分文件）
│   ├── schemas/                # Pydantic 请求/响应模型
│   ├── repositories/           # 数据访问
│   ├── services/               # 业务服务（题库、资料、AI、练习、阅卷、复习、考试、统计、备份、任务）
│   ├── api/v1/                 # 路由（薄）
│   ├── workers/                # 队列领取、租约、注册表、任务处理器
│   ├── ai/                     # OpenAI-compatible 客户端、能力检测、提示词、JSON 校验
│   ├── document_parser/        # PDF/DOCX/PPTX/XLSX/图片 + OCR
│   ├── grading/                # 客观题规则判分、主观题 AI 判分、评分点与审计
│   └── review/                 # 复习策略接口与 SM-2 实现
├── migrations/                 # Alembic 版本与 env.py
└── tests/                      # 单元/集成测试、fixtures
```

### 2.2 前端模块规划

```text
frontend/
├── index.html                  # 单入口 + import map
├── css/                        # tokens / themes / base / components / pages
├── js/
│   ├── app.js                  # 路由与启动
│   ├── api.js                  # 统一请求、错误映射、request_id、任务轮询
│   ├── store.js                # 轻量状态（会话、主题、任务）
│   ├── components/             # 通用组件（见前端清单）
│   ├── pages/                  # 各页面模块
│   └── utils/                  # 格式化、校验、安全渲染
└── assets/
    ├── vendor/                 # KaTeX、ECharts、markdown-it、DOMPurify（本地）
    ├── fonts/                  # Saira + OFL
    └── icons/                  # 自绘 SVG
```

### 2.3 数据目录

```text
data/
├── database/app.db             # SQLite（含 WAL 文件）
├── uploads/
│   ├── documents/              # 原始资料（UUID 文件名）
│   ├── pages/                  # 页面渲染图
│   ├── answers/                # 答案原图与处理图
│   └── exports/                # 导出文件
├── backups/                    # 备份 zip
├── logs/                       # 应用、Worker、错误日志
└── keys/                       # master.key（不入库、不备份、不进日志）
```

### 2.4 关键架构决策

| 编号 | 决策 | 说明 |
|---|---|---|
| A-01 | SQLite 持久化队列 + 独立 Worker | 不引入 Redis/Celery；租约、心跳、取消、重试、日志见数据库文档与阶段一计划 |
| A-02 | 29 张表 + 2 张任务表 | 待用户确认；详见数据库文档 D-DB-01 |
| A-03 | 统一会话 | 练习/复习/考试复用 `practice_sessions`；`exam_records.session_id` 关联 |
| A-04 | 多尝试答题与多尝试评分 | 历史不覆盖；正式成绩唯一口径 |
| A-05 | 模型能力按需检测，不默认支持 | 视觉所需必须 `supported=true`；结构化输出未知时走提示词+严格解析，不假设支持 |
| A-06 | 加密密钥独立 | Fernet；master key 在 `data/keys/master.key` 或环境变量；备份不含 |
| A-07 | 同源提供前端 | 不启 CORS 跨域；额外 Origin 走配置；静态只服务 `frontend/` |
| A-08 | 单 Uvicorn 进程 | 中间件限流为进程内计数；避免多进程共享问题；Worker 独立进程 |
| A-09 | 无构建工具前端 | 原生 ES Modules；依赖本地 vendored；不需要 Node |
| A-10 | 文档解析可降级 | 文本层优先、扫描页 OCR；OCR 不可用明确失败；部分成功允许 |
| A-11 | 恢复为同步维护模式 | 先安全备份、校验、原子替换、Migration、清理缓存；期间拒绝写请求 |
| A-12 | 所有 AI 题目先待审 | `review_status` 门禁在服务层与查询层双重保证 |
| A-13 | 正式成绩门禁 | `is_current=1 AND status='confirmed'`；统计缓存可重建 |
| A-14 | 日志与审计 | request_id、任务日志、AI 用量、改分审计、阶段报告；密钥不入日志 |

---

## 3. 技术依赖（阶段一安装并锁定）

| 用途 | 库 | 备注 |
|---|---|---|
| API | fastapi、uvicorn | 版本在阶段一安装后锁定到 requirements |
| ORM/迁移 | sqlalchemy、alembic | SQLite batch 模式 |
| 校验 | pydantic、pydantic-settings | |
| HTTP/AI | httpx、tenacity | 超时、重试、错误分类 |
| 文档 | pymupdf、python-docx、python-pptx、openpyxl | |
| 图片/OCR | pillow、pytesseract | 需外部 Tesseract 引擎与语言数据 |
| 上传 | python-multipart | |
| 加密 | cryptography | Fernet |
| 测试 | pytest、pytest-asyncio（如需要）、httpx | 测试使用临时数据库 |
| 其他 | 标准库 uuid、logging、zoneinfo | 统计日期时区 |

- 阶段一执行 `pip install` 到项目 venv，验证 Python 3.14 下所有依赖可用；若个别包无 3.14 轮子，优先选择兼容版本；无法兼容时向用户提出安装 Python 3.12/3.13 的方案（不擅自安装另一 Python）。
- 不强制使用 Node；前端依赖本地文件。

---

## 4. 六阶段任务拆分与依赖

> 每个阶段结束：运行对应测试 → 回归既有功能 → 更新文档 → 按 `AGENT.md` 第十五章输出阶段完成报告 → **等待用户验收后才进入下一阶段**。

### 阶段一：项目初始化与基础架构

**依赖：** 无（仅需用户确认设计与开始）。

**任务：**

1. 初始化仓库与目录、`.gitignore`、`requirements.txt`、`.env.example`、README 骨架。
2. 后端基础架构：配置、日志、app factory、生命周期。
3. 统一响应、全局异常、Request ID、422 校验错误包装。
4. SQLite/SQLAlchemy：PRAGMA、engine、session、模型基类；**完整 31 张表模型与初始 Alembic 迁移**（依据数据库 Schema 文档）。
5. 设置种子与设置服务；系统接口：health / info / dashboard / settings。
6. 后台任务机制：队列表、仓储、Worker 独立进程、租约/心跳/取消/重试/日志、任务 API；处理器注册表。
7. 局域网启动：自动探测局域网 IPv4 绑定、端口配置、CIDR 白名单、Origin/CORS、限流、安全头、上传大小配置中间件、启动脚本。
8. 前端架构：单入口、路由、API 客户端、AppShell、主题 token（默认深色/浅色切换 + 持久化）、真实数据的仪表盘、健康/信息展示。
9. 测试：配置、响应、异常、迁移、模型约束、设置校验、任务队列（领取/取消/重试/日志）、安全中间件、启动冒烟。
10. 文档：`README.md` 初稿、`docs/phase-reports/phase-1.md`、更新 API/Schema 差异。

**验收：** 服务正常启动，前后端通信，数据库可读写；`/system/health` 正常；迁移可升级/回退；主题切换并记忆；任务机制测试通过。

**阶段一详细 TDD 计划：** [`docs/superpowers/plans/2026-12-29-phase1-foundation.md`](superpowers/plans/2026-12-29-phase1-foundation.md)。

### 阶段二：资料管理与文档解析

**依赖：** 阶段一（数据库、任务队列、上传限制、前端外壳）。

**任务：**

1. 文件上传：类型/大小/魔数校验、UUID 存储、sha256、软删除、归属题库。
2. 解析器：PDF 文本提取与扫描页判定、PyMuPDF 页面渲染；DOCX、PPTX、XLSX；图片资料。
3. OCR：Tesseract 接入、语言配置、置信度、预处理（Pillow）、缺失引擎的明确错误。
4. 页面保存与状态管理：逐页状态、部分成功、失败原因、预览数据。
5. 解析任务：入队/取消/重试/日志/进度；重复触发保护；重新 OCR；自动解析开关。
6. 资料 API 与前端：资料管理页、解析详情页、上传/进度/预览、重新解析。
7. 测试：用库生成真实可解析的 PDF（文本/扫描）、DOCX、PPTX、XLSX、图片样本；损坏文件、加密 PDF、超大、类型不符；部分失败；任务重试/取消；OCR 存在/缺失两种环境。
8. 文档与阶段报告。

**阶段二详细 TDD 计划：** [`docs/superpowers/plans/2026-12-30-phase2-documents.md`](superpowers/plans/2026-12-30-phase2-documents.md)。

**验收：** 上传真实资料后可看到正确解析内容与任务状态；部分失败与重试可用；OCR 安装说明明确。

### 阶段三：AI 接入与题库生成

**依赖：** 阶段一（任务、设置、密钥加密）；阶段二（资料解析）。

**任务：**

1. OpenAI-compatible 客户端封装：base URL/Key/模型/超时/重试/最大输出/温度；错误分类；用量日志。
2. 服务商/模型 CRUD、密钥加密与脱敏、连通性/能力测试、用途绑定。
3. 模型能力门禁：视觉必需、结构化输出降级与严格解析、明确提示。
4. 知识点提取：分块、来源页码、去重、人工编辑/合并/删除。
5. 题目生成：参数/来源、校验、待审核写入、生成结果、审核通过/驳回、版本记录。
6. 题库管理：题库、分类、题目 CRUD、版本、标签、导入导出、软删除、标准 CRUD 接口。
7. 前端：AI 模型配置、题目生成、生成审核、题库管理、题目详情（按阶段实现，未实现的页面不放假入口）。
8. 测试：假 AI 服务测试协议/错误/异常 JSON/能力门禁/用量；真实模型验收（用户提供）；知识点与生成审核门禁；题库 CRUD/版本/导入导出；未审核题目不可被选入练习/考试。
9. 文档与阶段报告。

**验收：** 使用真实配置的 AI 模型，根据上传资料生成题目，经人工审核后进入正式题库。

### 阶段四：练习、图片作答与 AI 阅卷

**依赖：** 阶段一（任务）、阶段三（题目、AI 适配器、模型绑定）。

**任务：**

1. 练习会话：8 种模式、选题规则、进度保存、暂停/恢复、提交/结束、结果摘要。
2. 答题：各题型答案校验、草稿自动保存、重新作答多尝试、历史保留；考试会话接口预留（阶段五完整使用）。
3. 图片作答：多图上传/排序/删除/重传、旋转/裁剪/压缩、原图保存、受控读取。
4. 识别：本地 OCR 与视觉 AI、可编辑识别文本、确认后用于评分、失败保留旧文本。
5. 规则判分：客观题各题型、部分分（填空）、正式成绩自动确认（若采用 D-GRADE-01）。
6. AI 判分：文字与图片、评分点/理由/失分原因/参考答案/建议/置信度/模型信息、JSON 校验与失败重试。
7. 评分确认流程：确认/改分/驳回/重新判分/批量确认；改分审计；只有确认进入正式成绩；训练/随机/测试数据不伪造。
8. 前端：练习中心、答题页、图片面板、AI 阅卷确认页。
9. 测试：文字与图片作答、多图、OCR 错误与编辑、规则判分、AI 判分失败、确认门禁、改分审计、历史不覆盖、待确认不入正式成绩。
10. 文档与阶段报告。

**验收：** 完整测试文字与图片作答；AI 判分必须经用户确认才进入正式成绩。

### 阶段五：错题、复习、考试与统计

**依赖：** 阶段四（确认流程、正式成绩、反馈钩子）；阶段三（题库）。

**任务：**

1. 错题自动整理（仅在确认评分时写入/更新）、错题本 API/前端、历史、掌握标记、备注、按知识点/题型筛选。
2. 收藏夹 API/前端。
3. 间隔复习：策略接口 + SM-2 默认实现、参数从设置读取、调度记录、待复习/今日/历史、暂停/掌握、提醒状态。
4. 模拟考试：试卷创建（手动/随机分组）、总分与分值校验、开始/提交/结果、超时自动交卷、多尝试、考试确认门禁。
5. 统计：概览、趋势、题型、知识点掌握、错题分布、考试趋势；仅已确认数据；`learning_daily_stats` 缓存与重建。
6. 前端：错题本、收藏夹、间隔复习、考试列表/详情/答题/结果、学习统计（初始设计为 ECharts 本地；当前检出无 ECharts 本地包且无外网，实际实现为本地原生 SVG 真实数据图表，见阶段五报告）。
7. 确认/改分后的联动钩子接入错题、复习、统计、考试分数。
8. 测试：错题关联、复习到期、考试确认门禁、统计排除待确认、多次尝试历史、超时交卷、考试趋势。
9. 文档与阶段报告。

**验收：** 完整验证错题、复习、考试、统计之间的数据关联；待确认成绩不进入正式统计。

### 阶段六：完善、备份、测试与交付

**依赖：** 阶段一至五全部。

**任务：**

1. 完善所有 19 个页面、浅色/深色主题、移动端与不同屏宽；对照前端验收清单。
2. 数据备份：在线 SQLite 备份 + uploads + manifest；手动/自动策略；保留数量；下载；任务日志。
3. 数据恢复：维护模式、安全备份、校验、原子替换、迁移、重建缓存、错误回滚；严格二次确认。
4. 日志与错误提示完善：全局错误页、任务失败原因、request_id 展示、日志轮转。
5. 完整测试：13.1–13.5 全部场景；真实文件与真实 AI 模型验收；OCR 环境；局域网其他设备访问测试；断网前端资源检查。
6. 文档：部署说明（含 Tesseract 安装、Windows 防火墙、局域网 IP、初始配置、AI 配置、数据与密钥备份）、使用说明、故障排查、API 文档（OpenAPI 导出 + 说明）、数据库 Schema 文档（最终）、`.env.example`、局域网启动脚本。
7. 最终交付清单与阶段报告；按 AGENT.md 第十四章逐项核对。

**验收：** 在目标局域网独立运行，核心功能测试通过，数据能备份和恢复。

### 4.1 阶段依赖关系

```text
阶段一 ──► 阶段二 ──► 阶段三 ──► 阶段四 ──► 阶段五 ──► 阶段六
   │          │          │          │          │
   └─ 队列、DB、访问控制中间件、前端外壳 ─┴──────────┴──────────┘
```

- 阶段一的全量表结构与任务机制是全部阶段基础。
- 阶段三依赖阶段二的解析页面；阶段四依赖阶段三的题目与 AI 适配器；阶段五依赖阶段四的确认门禁。
- 不得跳过阶段或提前勾选未实现功能；每阶段必须通过验收门。

---

## 5. 安全与运维设计（与阶段一落地）

| 风险 | 措施 |
|---|---|
| 局域网任意设备可改数据 | 规范明确不设账号；默认私有网段白名单；部署说明明确风险；写请求 Origin 校验；限流；不暴露数据库/上传目录；启动日志提示当前可访问网段 |
| 路径穿越 | 文件只按 UUID 存储；服务端验证扩展名与内容；读取时用 ID 查路径并校验解析后仍在 data 目录 |
| 恶意上传 | 扩展名 + 魔数 + 解析库校验；大小/请求上限；损坏文件明确失败；不执行上传内容 |
| 跨站请求 | 无 Cookie 认证；写请求校验 Origin 与 JSON Content-Type；CORS 默认关闭；不提供宽松通配 |
| API Key 泄露 | Fernet 加密；主密钥独立文件/环境变量（权限受限）；API 仅返回末 4 位；日志/payload 不记录密钥；备份不含主密钥 |
| SSRF（AI base URL） | 用户可以配置 AI 地址（功能所需）；限制为 http/https，超时/重试上限；部署说明提示只填可信地址 |
| 提示词注入与异常输出 | AI 输出不直接执行；题目进入待审；JSON 严格解析与字段校验；长度上限；错误记录 |
| 限流 | 进程内按 IP 令牌桶；AI/上传更严格；单 Uvicorn 进程 |
| SQLite 并发 | WAL + busy_timeout；短事务；AI 调用不在事务内；Worker 与 API 分离 |
| 数据丢失 | 软删除、历史保留、备份、恢复前安全备份、WAL checkpoint 策略、备份校验 |
| 恢复期间破坏 | 维护锁；阻止新写与领取；等待/取消任务；原子替换；失败回滚 pre_restore |
| 密码学主密钥丢失 | 独立备份并写入部署说明；丢失后需重录 API Key |
| 中文 OCR 准确率 | 明确 Tesseract + chi_sim 安装；支持视觉 AI；识别文本必须人工确认 |
| 模型能力误判 | 明确 unknown 状态；视觉必须 true；结构化输出不假设；检测使用真实请求并记录 |

---

## 6. 测试策略

1. **单元测试：** 纯函数/服务（判分规则、JSON 解析、策略算法、校验、加密、CIDR、限流、导入导出解析、统计口径）。
2. **集成测试：** FastAPI + 临时 SQLite；Alembic 升级；任务队列（真实线程/进程可选）与处理器；API 契约（响应包装、错误码、分页、文件上传、软删除、门禁）。
3. **AI 测试：** 测试用本地假 OpenAI-compatible 服务（httpx MockTransport 或本地 ASGI 假服务），覆盖成功、错误地址、无效 Key、模型不存在、超时、异常 JSON、不支持视觉、结构化输出不支持；**真实验收**用用户提供的实际模型至少跑通一次连通、知识点提取、题目生成、主观题判分与图片识别。
4. **文档测试：** 程序生成/提供的真实样本 PDF（文本/扫描/公式/图片/多页）、DOCX、PPTX、XLSX、图片；损坏文件、错误类型、超大、加密；OCR 可用/不可用。
5. **业务验收：** 按 AGENT.md 13.5 八条逐条自动化或可复现验证，不以假数据宣称完成。
6. **前端验证：** 后端 API 自动化测试 + 页面静态/关键交互手测；如环境允许，阶段六增加浏览器自动化（Playwright）烟雾测试；当前无 Node，浏览器自动化需单独安装并先征得同意。
7. **回归：** 每阶段运行全部既有测试；阶段报告附命令与结果摘要。
8. **被测环境：** 使用项目 venv；数据目录临时化；测试不污染真实数据与上传目录。

---

## 7. 数据与文档交付

- 每阶段：`docs/phase-reports/phase-N.md`（按 AGENT.md 第十五章格式，含实际测试命令与结果）。
- 最终：`README.md`、`docs/DEPLOYMENT.md`、`docs/USER_GUIDE.md`、`docs/TROUBLESHOOTING.md`、`docs/API.md`（或 OpenAPI 导出）、本 Schema/API 文档更新为 V1.0 最终版、`docs/SCHEMA.md`（同步）、`.env.example`、`scripts/start.ps1`/`start.bat`。
- 代码提交：阶段一初始化 Git；每个任务/阶段小步提交（若用户不反对使用 Git）；提交信息说明功能与阶段。
- 不把未完成功能标记为已完成；不伪造测试或 AI 结果。

---

## 8. 执行方式

- 推荐方式：**Native（本会话内按阶段实现）**。理由：本项目阶段间接口耦合强（Schema → 任务 → AI → 评分 → 统计），每阶段还有用户验收门；由同一执行者保持上下文、在阶段门停下更合适。
- 备选：Subagent-driven（每个任务独立实现 + 独立审查），成本更高；若用户选择，则使用 `subagent-driven-development` 技能。
- 无论哪种方式，都必须在阶段结束时停下等待验收，不自动进入下一阶段。

---

## 9. 当前待用户确认

1. 数据库新增 2 张后台任务表（31 张）——见数据库文档 D-DB-01。
2. 客观题规则判分自动确认、AI 判分必须人工确认——见 D-GRADE-01。
3. 统计「正确」口径与得分率分开展示——见 D-STAT-01 / API 文档 0.8。
4. 扩展接口与同步恢复维护模式——见 API 文档待确认事项。
5. 执行方式（推荐 Native）。
6. 确认后是否立即开始阶段一。

> 用户明确确认并授权「开始开发」后，按阶段一详细计划的顺序实施。

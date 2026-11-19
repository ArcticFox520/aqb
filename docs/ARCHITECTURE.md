# 架构与数据模型

## 总览

```
浏览器 (HTML/CSS/JS SPA)
        │  HTTPS / JSON + Cookie
        ▼
┌──────────────────────────────────────────────────────────┐
│ qbank 单进程（C11）                                       │
│                                                          │
│  HTTP/1.1 server (pthread, 每连接一线程)                  │
│   ├─ 路由 / 静态资源 / 安全响应头 / 限流                    │
│   ├─ 认证中间件（会话 Cookie、CSRF、角色）                  │
│   └─ 业务处理器                                           │
│        ├─ auth / banks / practice / exams / wrongbook     │
│        ├─ aigen (文本生成、衍生题、预览入库)                │
│        ├─ appeals / stats / admin / backup                │
│        └─ ai client (OpenSSL TLS、SSRF 校验、OpenAI 协议)  │
│  后台线程：AI worker ×N、考试超时清扫、每周备份、会话清理     │
│                                                          │
│  SQLite（单文件，WAL，连接池 8，BEGIN IMMEDIATE 写事务）    │
└──────────────────────────────────────────────────────────┘
```

## 源码模块

| 文件 | 职责 |
|---|---|
| `src/main.c` | 环境变量配置、子命令（serve/backup/migrate/hash-password/version）、启动与关停 |
| `src/http.c` | 监听、请求解析、响应、路由、静态文件、限流、连接生命周期 |
| `src/util.c` | 字符串构建、JSON 转义、时间/随机数/base64/SHA-256、文件与 URL 工具 |
| `src/json.c` | 无依赖 JSON 解析/序列化（深度与大小限制） |
| `src/db.c` | 连接池、schema、迁移、预处理语句/事务封装 |
| `src/crypto.c` | 主密钥加载、AES-256-GCM、PBKDF2 密码哈希 |
| `src/auth.c` | 登录/退出/会话/改密/设置、CSRF、审计、会话清理线程 |
| `src/banks.c` | 题库与题目 CRUD、五题型校验、判分规则、级联清理 |
| `src/practice.c` | 练习会话、提交判分（含 AI 辅助）、错题状态机、错题本查询 |
| `src/exams.c` | 抽题快照、作答保存、交卷判分、超时清扫 |
| `src/ai.c` | HTTPS 客户端、SSRF 防护、OpenAI 兼容调用、AI 配置接口 |
| `src/aigen.c` | 文本/衍生任务、worker、预览编辑与确认入库 |
| `src/appeals.c` | 简答申诉与管理员处理 |
| `src/stats.c` | 用户统计与管理员概览 |
| `src/admin.c` | 用户管理、日志/任务/异常/审计、业务数据导出 |
| `src/backup.c` | SQLite 在线备份、保留策略、备份接口与调度线程 |
| `web/` | SPA：`js/api.js`、`js/ui.js`、`js/answers.js`、`js/app.js`、`js/pages/*` |

## 数据模型

数据库版本：`PRAGMA user_version = 1`。所有时间字段为 Unix 秒（INTEGER）。

### 用户与配置

| 表 | 关键字段 | 约束 |
|---|---|---|
| `users` | username, password_hash, role, status | username 唯一；role ∈ {admin,user}；status ∈ {active,disabled} |
| `sessions` | user_id, token_hash, csrf, expires_at | token 只存 SHA-256；删除用户级联 |
| `user_settings` | wrong_threshold(默认3), derived_enabled, theme | 1:1 用户 |
| `ai_configs` | user_id, scope(user/admin), base_url, model, api_key_enc, enabled | `UNIQUE(user_id, scope)`；密钥 AES-GCM 密文 |

有效 AI 配置：存在可用的用户配置则优先；否则使用管理员配置。管理员“强制覆盖”会删除该用户的 user 配置，使管理员配置立即生效；用户之后仍可再次覆盖。

### 题库与题目

| 表 | 关键字段 | 约束 |
|---|---|---|
| `banks` | user_id, name, kind(normal/derived) | 派生题库每用户一个（首次生成时创建） |
| `questions` | bank_id, user_id, type, stem, options(JSON), answer(JSON), explanation, knowledge_points(JSON), source_type, origin_question_id, grading_criteria, case_sensitive | type ∈ 5 种；`origin_question_id` 引用原题，`ON DELETE CASCADE` |

题目 JSON 结构：

- 选项：`[{"key":"A","text":"…"}]`（单选/多选）
- 答案：单选 `{"choice":"A"}`；多选 `{"choices":["A","C"]}`；判断 `{"value":true}`；
  填空 `{"blanks":[["答案","同义词"],["第二空"]],"case_sensitive":false}`；简答 `{"reference":"…"}`

### 练习、错题与考试

| 表 | 关键字段 | 约束 |
|---|---|---|
| `practice_sessions` | user_id, bank_id | — |
| `attempts` | user_id, question_id, bank_id, exam_id, answer, is_correct, graded_by, client_submission_id | `UNIQUE(user_id, client_submission_id)` 保证幂等 |
| `wrong_entries` | user_id, question_id, kind, wrong_count, streak_correct, mastered, active | `UNIQUE(user_id, question_id)` |
| `origin_derived_stats` | user_id, origin_id, correct_total, wrong_total, mastered | 主键 (user_id, origin_id) |
| `exams` | user_id, bank_id, question_count, duration_sec, started_at, ends_at, status, correct_count, total | 部分唯一索引：每用户最多一场 `in_progress` |
| `exam_items` | exam_id, question_id, position, snapshot(JSON), answer, is_correct, graded_by | 快照包含判分所需全部字段与题干 |

`exam_items` 不设 `question_id` 外键：考试开始后原题被删除，考试仍能以快照完成与展示。

### AI、申诉、审计与备份

| 表 | 说明 |
|---|---|
| `ai_tasks` | kind(text/derive)、status(pending/running/success/failed/cancelled)、progress/total、params(JSON)、result(JSON 预览)、error、confirmed、cancel_requested |
| `uploads` | 保存用户选择保留的源文件（`stored_path`），否则不落盘 |
| `ai_logs` | 用户、类型、模型、耗时、成功/失败、HTTP 状态、错误摘要（不含密钥） |
| `appeals` | attempt_id、理由、状态、处理结果、处理人 |
| `audit_logs` | 操作者、动作、对象、详情、IP、时间 |
| `backups` | 文件名、路径、大小、SHA-256、类型(auto/manual)、状态 |
| `events` | 系统异常（备份失败、任务异常等），管理后台可见 |

## 事务与并发

- 每个连接：`journal_mode=WAL`、`busy_timeout=5000`、`synchronous=NORMAL`、`foreign_keys=ON`。
- 连接池固定 8 个连接（互斥 + 条件变量），请求处理期间独占一个连接；AI worker 也各占一个。
- 写操作使用 `BEGIN IMMEDIATE`，把“写锁获取”提前到事务开始，避免读升级写时的死锁；失败统一回滚。
- 答题提交事务内完成：幂等检查 → 插入 attempt → 错题状态/掌握计数更新 → 练习会话活跃时间。
- 交卷事务内完成：逐题判分 → 写 attempt → 错题状态 → 考试状态与总分。
- SQLite 单写者模型：并发读可并行，写请求串行化；`tests/concurrency.py` 以 8 线程 × 60 次提交验证无 5xx、无重复记录（实测约 90–100 req/s 于开发机）。

## 判分规则实现

| 题型 | 规则 |
|---|---|
| 单选 | 选项 key 精确匹配（大小写不敏感）；未选/错选为错 |
| 多选 | 与正确集合完全相等（数量相同且双向包含） |
| 判断 | 布尔值相等 |
| 填空 | 每个空依次比较：标准化（去首尾空格、合并空白、中文标点→ASCII、全角→半角、可选小写）后相等；否则比较“去标点”形式；全部空匹配才算对 |
| 简答 | 强制 AI 评分；未配置 AI 返回 `ai_required`，AI 失败返回 `ai_failed` 且**不记录作答** |

填空规则失败时：用户有有效 AI 配置 → 调用 AI 判定（成功则记录，`graded_by=ai`）；无配置 → 直接判错；AI 调用失败 → 返回 `ai_failed`，不记录答题、不改错题状态，用户可重试。

## 错题与掌握状态机

设用户阈值为 N（默认 3）。

普通题：

```
答错: wrong_count+=1, streak=0, active=1
答对: streak+=1; 若 streak>=N: active=0, mastered=1
再次答错: active=1, mastered=0, streak=0
```

AI 衍生题（必须有 origin）：

```
答错: 衍生专属 wrong_entries(kind=derived).wrong_count+=1
      origin_derived_stats.wrong_total+=1
      若 wrong_total 为偶数: 原题 wrong_entries.wrong_count+=1, streak=0, active=1
答对: origin_derived_stats.correct_total+=1
      若 correct_total>=2N: origin_derived_stats.mastered=1
```

衍生题的正确/错误累计都按“用户 + 原题”合并，不因新批次清零；衍生题本身不进入普通错题本。

申诉改判为正确时：attempt.is_correct=1，并按一次答对调用同一状态机（普通题 streak+1；衍生题 correct_total+1）。

## AI 异步任务

```
POST /api/ai/generate/text | /api/ai/derive
        │  插入 ai_tasks(status=pending, params, total)
        ▼
worker: UPDATE ... SET status='running' WHERE id=? AND status='pending'
        │  逐段/逐题调用 AI，更新 progress
        ▼
    检查 cancel_requested
     ├─ 是 → status='cancelled'（丢弃结果）
     └─ 否 → status='success'（result=预览 JSON）
```

- 取消与完成竞态：只有 `status='running'` 时写入结果；确认入库要求 `status='success' AND confirmed=0`，并在同一事务中写题目和 `confirmed=1`，重复确认返回 409。
- 任务完成后从 `params` 中清空正文，避免长期保存大文本；未保留的上传文件不落盘。
- 预览项支持逐题编辑/删除；确认时对每道题再次执行完整校验，非法项跳过并返回 `skipped`。

## 安全设计

- 会话：32 字节随机 token，仅存 SHA-256；Cookie `HttpOnly; SameSite=Strict; Path=/`，可选 `Secure`；滑动续期。
- CSRF：每个会话独立 token，写操作必须携带 `X-CSRF-Token`，常量时间比较。
- 密码：PBKDF2-HMAC-SHA256，210000 次迭代，16 字节随机盐，格式 `pbkdf2$sha256$iters$salt$hash`。
- API Key：AES-256-GCM，随机 12 字节 nonce，AAD 固定，密文 `base64(nonce||ciphertext||tag)`；主密钥不落数据库。
- SSRF：URL 仅 `https`；端口白名单（默认 443/8443）；`getaddrinfo` 后逐个检查地址，拒绝私网/环回/链路本地/CGNAT/组播/文档网段/IPv4-mapped 私网；连接后 `getpeername` 复核；证书校验强制开启并校验证书主机名；限制响应 2 MB、超时 60 s；不跟随重定向。
- 上传：扩展名 + 内容双重校验，仅 UTF-8 文本，≤1 MB，随机文件名，目录隔离。
- 输出：统一 `Content-Type: application/json`、`X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、CSP（仅允许同源脚本/样式）。
- 查询全部使用参数化语句；表名/排序等动态 SQL 只拼接受控常量或整数。
- 限流（单 IP / 单用户滑动窗口）：登录 10/min/IP；提交 300/min/用户；AI 生成 20/min/IP；AI 测试 10/min/IP；备份 6/min/IP；创建考试 30/min/IP。
- 导出：不含密码哈希、API Key 明文、加密密钥；导出/备份/删除/密钥操作写审计。

## 前端

- 原生 ES5+ 语法、无构建步骤；`index.html` 按序加载模块。
- 路由：`location.hash`，`web/js/app.js` 统一鉴权与外壳。
- 渲染全部通过 DOM API 与 `textContent`，不将用户内容拼接进 `innerHTML`（唯一 `innerHTML` 用于内置静态 SVG 图标）。
- 设计令牌：`web/css/tokens.css`；组件与布局：`web/css/app.css`；亮色/暗色独立阴影与对比度。
- 答题控件集中于 `web/js/answers.js`，练习、考试与生成预览复用。

## 生命周期

- 启动：配置 → 数据目录 → DB 连接池/迁移 → 首次管理员 → 主密钥 → 路由 → 后台线程（AI worker、考试清扫、备份、清理）。
- 关停：SIGINT/SIGTERM 关闭监听，停止后台线程并关闭连接池。
- 数据保留：AI 任务 90 天、AI 日志 180 天、审计 365 天、异常事件 180 天；过期会话每小时清理。

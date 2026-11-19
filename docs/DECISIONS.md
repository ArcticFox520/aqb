# 技术选型与决策记录

## 已确认方向（用户决定）

- 前端纯 HTML/CSS/JavaScript，新拟物设计，响应式，亮色/暗色主题。
- 后端 C；允许成熟 C 库/HTTP 框架，核心业务用 C。
- 单 SQLite 文件、WAL、多用户。
- AI 走 OpenAI 兼容协议，用户可配置 Base URL / Key / 模型，服务端加密保存 Key。
- Docker Compose 部署；Linux AMD64/ARM64 musl 构建 + GitHub Actions。
- 不提供题库分享、班级/教师体系、平台统一 AI Key、自助找回密码、AI 内容人工审核工作流。

## HTTP 框架与依赖选择（2026-11，用户确认）

候选调研：

| 方案 | 许可 | musl 静态构建 | 维护/依赖 | 结论 |
|---|---|---|---|---|
| 自研 HTTP/1.1 服务器（pthread） | 本项目 MIT | 无额外依赖，直接静态链接 | 代码量小、可控、无第三方许可约束 | **采用**（用户选择） |
| CivetWeb | MIT | 支持，需 OpenSSL | 活跃，嵌入式成熟；需适配路由/中间件 | 备选 |
| Mongoose | GPLv2 / 商业双许可 | 支持 | 活跃；GPL 传染性对交付不利 | 排除 |
| GNU libmicrohttpd | LGPL-2.1 | 可行但 TLS 需 GnuTLS，静态链接复杂 | 稳定 | 未采用 |
| H2O | MIT | 较重（libuv/OpenSSL 等） | 偏 HTTP/2 网关，嵌入式场景过重 | 未采用 |

最终依赖清单：

| 依赖 | 版本 | 许可 | 用途 | 链接方式 |
|---|---|---|---|---|
| SQLite amalgamation (`vendor/`) | 3.38.2 | Public Domain | 数据库 | 源码静态编译 |
| OpenSSL | 3.x（本地 3.0.x；CI Alpine 3.3） | Apache-2.0 | TLS 客户端、AES-256-GCM、PBKDF2、随机数 | `-lssl -lcrypto`（musl 构建优先静态） |
| pthread / libc | 系统 | — | 线程、网络、文件 | 动态/静态由构建方式决定 |

> 说明：本项目未引入任何 HTTP 框架源码；自研服务器仅实现所需的 HTTP/1.1 子集（`Content-Length` 请求体、keep-alive 关闭、固定大小头）。

## 文档第 18 节待明确项的实施值

1. **HTTP 框架**：见上。
2. **SQLite 连接管理**：固定 8 连接池；`busy_timeout=5000ms`；写事务 `BEGIN IMMEDIATE`；`synchronous=NORMAL`；WAL。并发测试参数：8 线程 × 60 次提交（`tests/concurrency.py`），要求 0 个 5xx、0 重复记录，实测约 90–100 req/s。
3. **备份**：服务启动后每小时检查，距上次自动备份 ≥7 天则执行；保留最近 4 份自动备份；使用 `sqlite3_backup` 在线 API（WAL 一致）；不压缩、不加密，目录权限 0700，文件名含 UTC 时间戳与 SHA-256；失败写 `events` 并输出错误日志；管理员可手动备份/下载/删除。
4. **业务数据导出**：单一 JSON 文件（`Content-Disposition` 下载），包含 users(去密码哈希)、user_settings、ai_configs(去密钥密文)、banks、questions、attempts、wrong_entries、origin_derived_stats、exams、exam_items、appeals、ai_tasks(去正文/结果)、ai_logs、audit_logs、backups(元数据)。不含 API Key 明文、密文与主密钥。仅管理员可导出并写审计。
5. **AI 任务**：进度粒度为“已生成题目数 / 目标数”（文本按分片推进）；任务与结果保留 90 天；默认 2 个 worker（`QB_WORKERS`，上限 8）；每个用户不限制同时任务数，但前端禁用重复提交，重复请求会创建独立任务，互不影响。
6. **简答默认评分提示词**：系统提示“你是严谨的阅卷助手，按评分标准判断学生作答是否通过。只输出 JSON”；用户提示附带题目、参考答案、评分标准与学生作答；要求输出 `{"pass":bool,"reason":string,"reference_answer":string}`。题目级 `grading_criteria` 会随题目传入；未配置时使用上述默认指引。
7. **正确率口径**：分母为有效答题提交次数（`attempts` 行数），分子为 `is_correct=1`；AI 评分失败不写 attempt，故不计入；无提交时接口返回 `accuracy: null`，界面显示“暂无数据”而不是 0%。
8. **模拟考试上限**：题量 1–200，时长 1–300 分钟，前端输入同范围；后端再次校验并按可用题目数自动下调题量。
9. **题库可见性**：仅所有者与管理员；无公开分享入口。
10. **OpenAI 兼容范围**：`POST {base_url}/chat/completions`，请求仅使用 `model`、`messages`、`stream=false`；响应读取 `choices[0].message.content`（兼容 `choices[0].text`）；不发送 `temperature`/`top_p` 等未公开参数；不支持流式输出；HTTP 状态非 200 视为失败；响应 ≤2 MB；不跟随重定向。
11. **安全参数**：会话 7 天滑动；PBKDF2-SHA256 210000 次；登录 10/min/IP、提交 300/min/用户、AI 生成 20/min/IP、AI 测试 10/min/IP、备份 6/min/IP、建考试 30/min/IP；上传文件仅接受 ≤1 MB 的 TXT/MD；保留的上传文件长期保留至用户删除（不自动过期）；未保留的源文件不落盘。
12. **考试中的简答题**：交卷时同步调用 AI 评分；若 AI 失败或无配置，该项标记为“待评分”（`is_correct=NULL`），不计错题；结果页提供“重新评分”。

## 实施中的取舍与说明

- **AI 重定向**：为避免跨主机重定向绕过 SSRF 校验，客户端不跟随重定向，直接报错。多数 OpenAI 兼容服务不需要重定向。
- **填空中文/英文标点**：先做标点归一化比较，再做“剔除标点”兜底比较；这覆盖中英文标点差异，但可能把仅标点不同的答案判为一致（符合产品规则）。
- **衍生题错误折算**：每累计两次衍生错误折算一次原题错误，累计值按用户+原题持久化，不因批次清零。
- **编辑题目**：保存时在同一事务内删除该题及关联衍生题的 attempt、错题状态、衍生统计与申诉，并保留考试快照（快照只服务既有考试记录）。
- **删除用户**：依赖数据库外键级联，先清理保留的上传文件，再删除用户；禁止删除唯一管理员与自身。
- **静态资源**：由同一进程提供，HTML 使用 `no-cache` + CSP；其余资源 `max-age=3600`。
- **时区**：统计的“按天”使用服务端 `localtime`（容器内设置 `TZ`）。

## 风险与后续可改进项

- 自研 HTTP 服务器仅覆盖需求所需子集：不支持 HTTP/2、WebSocket、`Transfer-Encoding: chunked` 请求体、多部分上传（前端使用 JSON 提交文本）。
- 备份未压缩/未加密；如需异地容灾，应在宿主机层加密并复制。
- 未实现邮件通知、密码强度策略分级、管理员二次确认（TOTP）等增强能力。
- 大型题库（十万级题目）下统计查询需增加索引或物化汇总；当前面向中小规模自建部署。

# qbank · 多用户刷题与模拟考试系统

纯 HTML/CSS/JavaScript 前端 + C 语言后端 + 单文件 SQLite（WAL）。支持五种题型、顺序刷题、模拟考试、普通/AI 衍生错题本、AI 文本生成题库、AI 简答评分与申诉、统计分析与完整管理后台。

- 后端：C11，自研 HTTP/1.1 服务器（pthreads），SQLite amalgamation，OpenSSL 3（TLS / AES-GCM / PBKDF2）
- 前端：无框架 SPA，新拟物设计系统，亮色/暗色主题，PC/移动端适配
- 部署：Docker Compose；musl AMD64 / ARM64 构建；GitHub Actions 自动构建

## 快速开始

### Docker Compose（推荐）

```bash
cp .env.example .env
# 编辑 .env：至少设置 QB_ADMIN_PASSWORD；生产环境建议设置 QB_MASTER_KEY
docker compose up -d --build
```

打开 `http://127.0.0.1:8080`，使用 `.env` 中的管理员账号登录。首次启动时若用户表为空，会创建该管理员。

### 本地构建运行

```bash
make -j              # 生成 build/qbank
QB_DATA_DIR=./data QB_ADMIN_USER=admin QB_ADMIN_PASSWORD=admin12345 ./build/qbank serve
# 浏览器访问 http://127.0.0.1:8080
```

依赖：`gcc`/`clang`、`make`、OpenSSL 3 开发库、pthread。SQLite 已作为 amalgamation 放在 `vendor/`，无需额外安装。

### 测试

```bash
python3 tests/test_api.py       # 端到端 API / 业务规则 / 安全测试（含 mock AI）
node tests/web_smoke.js         # 前端页面 DOM 冒烟测试
python3 tests/concurrency.py    # SQLite WAL 并发写入测试
python3 tests/restore_drill.py  # 备份恢复演练
./scripts/test.sh               # 构建 + 全部测试
```

## 功能概览

| 模块 | 能力 |
|---|---|
| 认证与用户 | 管理员创建/禁用/启用/重置密码/删除用户；用户登录、退出、改密；会话 Cookie + CSRF |
| 题库与题目 | 题库/题目 CRUD，五种题型，知识点标签，来源标记（人工/AI 文本/AI 衍生） |
| 顺序刷题 | 服务端判分，填空规则匹配 + AI 辅助，简答 AI 评分，提交后展示答案解析 |
| 模拟考试 | 随机抽题、题目快照、倒计时、断点恢复、超时自动交卷、结果页 |
| 错题本 | 普通错题（N 次连续答对移出）、AI 衍生专属错题本（2N 次累计答对掌握、两次错误折算一次原题错误） |
| AI 能力 | 用户/管理员 AI 配置、API Key AES-256-GCM 加密、TXT/MD 生成预览入库、错题衍生、简答申诉 |
| 统计 | 提交次数、不同题目数、正确率、题型/知识点/题库/时间维度、普通与衍生错题分离、原题关联 |
| 管理后台 | 用户、题库、题目、AI 日志、生成任务、申诉、异常、审计、业务导出、数据库备份下载 |

## 配置

所有配置通过环境变量提供（见 `.env.example`）：

| 变量 | 默认 | 说明 |
|---|---|---|
| `QB_PORT` | `8080` | 监听端口 |
| `QB_DATA_DIR` | `data` | 数据目录（DB、备份、上传） |
| `QB_DB_PATH` | `<data>/qbank.db` | 数据库路径 |
| `QB_WEB_DIR` | `web` | 前端静态文件目录 |
| `QB_BACKUP_DIR` | `<data>/backups` | 备份目录 |
| `QB_UPLOAD_DIR` | `<data>/uploads` | 保留的上传文件目录 |
| `QB_ADMIN_USER` / `QB_ADMIN_PASSWORD` | `admin` / 空 | 首次启动创建管理员（仅用户表为空时） |
| `QB_MASTER_KEY` | — | API Key 加密主密钥（32 字节 base64 / 64 位 hex）；缺省自动生成 `<data>/master.key` |
| `QB_MASTER_KEY_FILE` | — | 主密钥文件路径（优先级低于 `QB_MASTER_KEY`） |
| `QB_COOKIE_SECURE` | `0` | HTTPS 部署时设为 `1` |
| `QB_SESSION_TTL_HOURS` | `168` | 会话有效期（滑动续期） |
| `QB_AI_TIMEOUT` | `60` | AI 请求超时秒数（5–300） |
| `QB_WORKERS` | `2` | AI 异步任务工作线程数 |
| `QB_BACKUP_KEEP` | `4` | 自动备份保留份数 |
| `QB_AI_PORTS` | `443,8443` | 允许的 AI 服务端口 |
| `QB_AI_ALLOW_PRIVATE` | `0` | **仅测试用**：放宽 AI SSRF 防护（禁止生产使用） |
| `QB_CA_FILE` | — | 额外信任的 CA 文件（测试/私有 CA） |

## 文档

- [架构与数据模型](docs/ARCHITECTURE.md)
- [技术选型与决策记录](docs/DECISIONS.md)
- [部署、升级、备份与恢复](docs/DEPLOY.md)
- [接口说明](docs/API.md)
- [安全设计与已知限制](docs/SECURITY.md)
- [用户使用说明](docs/USER-GUIDE.md)
- [测试报告](docs/TEST-REPORT.md)

## 目录结构

```
src/             C 后端（HTTP、DB、认证、业务、AI、备份）
include/qb.h     共享类型与接口
vendor/          SQLite amalgamation
web/             前端（index.html、css、js、页面模块）
tests/           端到端测试、mock AI、并发测试
scripts/         构建、开发、测试、恢复脚本
docker/          Dockerfile
.github/         GitHub Actions
docs/            设计与运维文档
```

## 安全要点

- API Key 仅以 AES-256-GCM 密文存储；加密密钥来自环境变量或独立密钥文件
- AI Base URL 仅允许公网 HTTPS，阻止内网/环回/链路本地/云元数据地址，并在连接后复核对端地址
- 服务端强制认证/授权/输入校验，管理员权限不依赖前端隐藏
- 会话 Cookie `HttpOnly` + `SameSite=Strict`，写操作需 `X-CSRF-Token`
- 上传仅接受 TXT/MD 且 ≤1 MB，按内容校验而非扩展名
- 登录、提交、AI 调用、备份等接口限流；敏感操作写审计日志

## 已知限制

- 不提供题库分享、班级/教师体系、平台统一 AI Key、自助找回密码、AI 生成内容人工审核。
- 自动备份每周一次、保留 4 份，未做压缩与备份文件加密；备份含业务数据，需自行保护存储与传输。
- 统计的“按天”分组使用服务端本地时区。
- 模拟考试中的简答题若 AI 评分失败会显示“待评分”，可在结果页手动重新评分；该题不参与错题累计，直到评分成功。
- 浏览器端未做离线缓存；AI 生成依赖外部服务的可用性与模型能力。

## License

MIT，详见 [LICENSE](LICENSE)。

# 测试报告

## 1. 环境

| 项 | 值 |
|---|---|
| 开发/测试主机 | Debian GNU/Linux 12 (bookworm), x86_64 |
| 编译器 | gcc 12.2.0；musl-gcc 12.2.0 |
| SQLite | vendor amalgamation 3.38.2（WAL） |
| OpenSSL | 系统 3.0.x（glibc）；musl 静态 3.0.16（本地构建） |
| Python | 3.11（仅测试脚本使用标准库） |
| 浏览器端 | 静态资源与接口经 curl 验证；无头浏览器自动化未纳入本环境 |

测试资产：

- `tests/test_api.py`：22 个端到端用例（启动私有服务实例 + mock OpenAI HTTPS 服务）
- `tests/web_smoke.js`：前端 DOM 冒烟测试（Node + 严格 DOM stub + mock API，启动真实应用外壳、渲染全部页面并模拟打开弹窗）
- `tests/mock_ai.py`：OpenAI 兼容 mock（生成、衍生、填空判分、简答评分、失败注入）
- `tests/concurrency.py`：SQLite WAL 并发提交测试
- `tests/restore_drill.py`：备份下载 → 全新实例恢复 → 读写校验

## 2. 执行结果（本机）

```
$ make -j4
$ python3 tests/test_api.py
Ran 22 tests in 5.4s
OK

$ node tests/web_smoke.js
page ok: banks ... page ok: admin
RESULT: PASS

$ python3 tests/concurrency.py 8 60
threads=8 per_thread=60 elapsed=7.11s throughput=67.5 req/s
attempts=480 expected=480 duplicates=0 wrong_duplicate_groups=0 journal=wal errors=0
RESULT: PASS

$ python3 tests/restore_drill.py
backup file: qbank-20261119-123501-manual.db size=184320 bytes
restored: login OK, bank/question OK, practice stats OK, post-restore write OK
RESULT: PASS

$ QB_BIN=build/qbank-linux-amd64-musl python3 tests/test_api.py
Ran 22 tests in 5.4s
OK

$ QB_BIN=build/qbank-linux-amd64-musl python3 tests/concurrency.py 8 50
attempts=400 expected=400 duplicates=0 wrong_duplicate_groups=0 journal=wal errors=0
RESULT: PASS
```

Sanitizer 构建（`-fsanitize=address,undefined`，`detect_leaks=0`）运行同一套 21 个用例：`OK`，无内存/未定义行为报告。

musl 产物：

```
$ ./scripts/build-musl.sh amd64
qbank 1.0.0
build/qbank-linux-amd64-musl: ELF 64-bit LSB executable, x86-64, statically linked
not a dynamic executable        # ldd
sha256sum → build/qbank-linux-amd64-musl.sha256
```

并发竞态补充验证（临时脚本）：

- 4 个线程同时交同一场考试 → 仅生成 5 条 attempt（题目数），无重复计分。
- 6 个线程用同一 `client_submission_id` 并发提交 → 仅 1 条 attempt，返回值一致。

## 3. 用例覆盖

| # | 用例 | 覆盖点 |
|---|---|---|
| 01 | 健康检查与鉴权 | `/api/health`；未登录 401 |
| 02 | 管理员创建用户 | 不开放注册；重复用户名 409；普通用户访问管理接口 403；默认设置 |
| 03 | 题库/题目 CRUD | 用户隔离；五种题型；字段校验（单选答案越界、多选空答案、填空空答案） |
| 04 | 判分规则 | 练习不泄露答案；单选；多选漏选/错选；判断；填空大小写/标点/同义词；未配置 AI 的简答 `ai_required` |
| 05 | 提交幂等 | 相同 client_submission_id 不重复记录；错题计数不重复累加 |
| 06 | 错题掌握 | 错题唯一；连续答对 3 次移出；再次答错重新进入；阈值修改 |
| 07 | AI 配置 | 拒绝 http、拒绝元数据地址；密钥掩码；数据库仅存密文；连接测试 |
| 07b | 管理员 AI 覆盖 | 管理员配置不覆盖用户配置；强制覆盖删除用户配置并生效；用户可再次覆盖；日志不含密钥 |
| 08 | 简答评分/申诉 | AI 通过/不通过；AI 失败不记录且返回 502；申诉通过改判 + 错题连续答对；重复处理 409 |
| 09 | 填空 AI 兜底 | 规则不匹配 → AI 判对（graded_by=ai） |
| 10 | 文本生成流程 | 异步任务；预览 3 题；逐题编辑/删除；确认入库 2 题；来源标记；重复确认 409 |
| 10b | 大批量生成 | 题目数量上限 500：500 道生成成功；501 返回 422 |
| 11 | 生成取消 | 取消任务/丢弃结果；不保留源文件时无 uploads 记录 |
| 12 | AI 衍生题 | 开关；按所选错题数生成；关联原题；衍生题不可二次衍生；专属错题本；两次错误折算原题一次；2N 次累计答对掌握；来源标记 |
| 13 | 模拟考试 | 题量自动调整；单场未完成限制；进行中隐藏答案解析；保存作答；提前交卷确认；未作答判错；重复交卷幂等；超时自动交卷 |
| 14 | 统计 | 提交数/不同题目数/正确率；无提交时 accuracy=null；题型/每日/衍生/原题关联 |
| 15 | 管理与数据 | 禁用后无法登录；启用恢复；AI 日志不含密钥；导出不含密码哈希/密钥；手动备份、下载（SQLite 头）、非管理员 403 |
| 16 | 安全 | CSRF 缺失 403；越权 404；路径穿越 404；上传类型 422；>1MB 413；非法题型 422 |
| 17 | 静态资源 | `/`、JS、CSS 200；SPA 路由回退 HTML |
| 18 | 编辑重置历史 | 编辑题目后 attempt 与错题状态清零，新题干生效 |
| 19 | 统计知识点维度 | `json_each` 聚合非空 |
| 20 | 登录限流 | 连续失败触发 429 |

## 4. 与需求验收条款对照

| 文档条款 | 结果 |
|---|---|
| 17.1 认证与权限 | 通过（用例 01/02/15/16） |
| 17.2 题目与判分 | 通过（03/04/05/08/09/18） |
| 17.3 错题与衍生题 | 通过（05/06/12/15） |
| 17.4 AI 生成 | 通过（07/10/11/16） |
| 17.5 模拟考试 | 通过（13，另含并发交卷验证） |
| 17.6 统计、管理与数据生命周期 | 通过（14/15/18/19） |
| 17.7 部署与安全 | 部分在本机验证：musl amd64 构建与运行、SQLite WAL 并发、SSRF/隔离/限流/密钥保护；Docker Compose 与 arm64 由 CI 定义，未在本机执行（环境无 Docker/ARM 硬件） |

## 5. 并发与性能

- 8 线程 × 60 次提交：480/480 成功，0 错误，0 重复，WAL 生效；吞吐约 67–95 req/s（开发机，含每次请求建连、JSON 解析、判分与事务写入）。
- 连接池上限 8；写事务使用 `BEGIN IMMEDIATE`；`busy_timeout=5000`。
- 未宣称无限并发：超过池大小的请求会等待可用连接，AI worker 也占用连接。

## 6. 已知测试缺口

- 前端未做真实浏览器 E2E（已在 Node + 严格 DOM stub + mock API 下启动真实应用外壳、渲染全部页面并通过 `tests/web_smoke.js`，另有 `node --check` 语法校验与静态资源验证）；真实浏览器中的视觉/交互回归需人工验收。
- Docker Compose 启动、镜像构建、ARM64 实际运行未在本机执行；`docker/Dockerfile`、`docker-compose.yml` 与 `.github/workflows/ci.yml` 已提供，CI 在 Alpine（amd64/arm64）中构建并运行完整测试后再上传产物。
- 未做长时间稳定性/压力测试（>1 小时）与外部真实 AI 服务兼容性矩阵测试；mock 覆盖了协议结构、失败与超时路径。
- 未做多浏览器兼容性测试（目标为现代 Chromium/Firefox/Safari）。

## 7. 复现

```bash
make -j
python3 tests/test_api.py
node tests/web_smoke.js
python3 tests/concurrency.py 8 60
python3 tests/restore_drill.py
OPENSSL_PREFIX=/path/to/musl/openssl ./scripts/build-musl.sh amd64
QB_BIN=build/qbank-linux-amd64-musl python3 tests/test_api.py
```

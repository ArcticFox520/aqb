# 部署、升级、备份与恢复

## 1. Docker Compose 部署

前置：Docker 24+ 与 Docker Compose v2。

```bash
git clone <repo> qbank && cd qbank
cp .env.example .env
# 必须修改：
#   QB_ADMIN_PASSWORD=强密码
# 建议设置（生产）：
#   QB_MASTER_KEY=$(openssl rand -base64 32)
#   QB_COOKIE_SECURE=1 （配合 HTTPS 反向代理）
docker compose up -d --build
docker compose ps
curl -fsS http://127.0.0.1:8080/api/health
```

首次启动日志（`docker compose logs -f qbank`）应包含：

- `database schema migrated to version 1`
- `initial administrator 'admin' created`（仅首次）
- 若未配置 `QB_MASTER_KEY`：`generated new master key at /data/master.key`

然后浏览器访问 `http://<host>:8080`，用 `.env` 中的管理员登录。管理员在“管理后台 → 用户”创建普通用户（系统不开放自助注册）。

### 数据持久化

- 命名卷 `qbank-data` 挂载到容器 `/data`：数据库 `qbank.db`、`master.key`、`backups/`、`uploads/`。
- `docker compose down` 不会删除卷；`docker compose down -v` 会删除全部业务数据，慎用。

### 反向代理（HTTPS 示例）

Nginx：

```nginx
server {
    listen 443 ssl http2;
    server_name quiz.example.com;
    ssl_certificate     /etc/letsencrypt/live/quiz.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/quiz.example.com/privkey.pem;
    client_max_body_size 2m;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
    }
}
```

> 服务默认不信任 `X-Forwarded-For`（限流与审计使用直连 IP）。如经反向代理，所有用户共享代理 IP，登录限流会按代理 IP 计数；可通过容器网络限制来源并适度调整限流参数。

设置 `QB_COOKIE_SECURE=1` 后会话 Cookie 仅通过 HTTPS 发送。

## 2. 本地构建与运行

```bash
make -j
QB_DATA_DIR=./data \
QB_ADMIN_USER=admin QB_ADMIN_PASSWORD=admin12345 \
./build/qbank serve
```

子命令：

| 命令 | 说明 |
|---|---|
| `qbank serve` | 启动 Web 服务（默认） |
| `qbank migrate` | 仅执行数据库迁移 |
| `qbank backup` | 立即生成一份手动备份（需先停止服务或允许并发） |
| `qbank hash-password <pw>` | 生成密码哈希（调试/运维用） |
| `qbank version` | 打印版本 |

## 3. musl 构建

```bash
# 本机（需 musl-gcc；若已准备 musl 版 OpenSSL，设置 OPENSSL_PREFIX）
OPENSSL_PREFIX=/opt/openssl-musl ./scripts/build-musl.sh amd64
# 或
CC=musl-gcc ./scripts/build-musl.sh arm64
```

产物：

- `build/qbank-linux-amd64-musl` / `build/qbank-linux-arm64-musl`
- 同名 `.sha256`

脚本优先静态链接，失败时回退为动态链接并打印依赖；建议在目标架构上运行：

```bash
./build/qbank-linux-amd64-musl version
file build/qbank-linux-amd64-musl         # 期望 "statically linked"
ldd  build/qbank-linux-amd64-musl         # 静态时输出 not a dynamic executable
```

GitHub Actions（`.github/workflows/ci.yml`）在 Alpine 容器中为 amd64/arm64 构建，并用产出的二进制跑完整 API 与并发测试后上传 artifacts。

## 4. 升级

1. 备份：管理后台“导出与备份 → 手动备份”，或 `docker compose exec qbank /usr/local/bin/qbank backup`（写入 `/data/backups`），再下载到宿主机。
2. 拉取新版本：`git pull`（或切换镜像 tag）。
3. `docker compose up -d --build`。
4. 检查 `docker compose ps` 健康状态与日志；登录验证。
5. 若升级跨数据库版本，启动时自动执行 `PRAGMA user_version` 迁移；迁移前请确保已有可恢复备份。

回滚：使用上一版本镜像重新 `up -d`，并按第 6 节恢复对应备份。

## 5. 备份策略

- 服务运行期间每 7 天自动备份一次（基于上次成功自动备份时间判断），保留最近 4 份自动备份；更早的自动备份文件与元数据自动删除。
- 手动备份：管理后台按钮或 `qbank backup`，不受保留策略限制（不会自动删除，需手动清理）。
- 备份格式：完整 SQLite 数据库文件（使用在线备份 API，包含 WAL 中已提交数据）。
- 备份文件包含业务数据与用户 AI 配置密文；**不包含** `master.key`。请将数据库备份与主密钥分开保管。
- 目录权限 0700；下载仅管理员可用，且记录审计。
- 失败可见性：`events` 表新增 error 记录 + 服务日志错误；管理后台“异常”页可查看。

## 6. 恢复

> 恢复会覆盖当前数据库，请先停止服务并再次确认备份文件。

Docker Compose：

```bash
docker compose stop qbank
docker run --rm -v qbank_qbank-data:/data -v "$PWD":/backup alpine \
  sh -c 'cp /backup/qbank-20260101-030000-auto.db /data/qbank.db && rm -f /data/qbank.db-wal /data/qbank.db-shm'
docker compose start qbank
docker compose logs --tail=50 qbank
```

本地：

```bash
# 建议先停服务
./scripts/restore.sh /path/to/qbank-...-auto.db ./data
```

恢复后验证：

1. `curl -fsS http://127.0.0.1:8080/api/health` 返回 ok。
2. 管理员登录，用户/题库/统计数量与备份时点一致。
3. 提交一次练习答案（应成功写入）并检查错题本变化。
4. 如使用主密钥文件，确认 `/data/master.key` 与备份来自同一实例；否则已保存的 AI Key 无法解密（需用户重新填写）。

演练建议：每季度在隔离环境执行一次“备份下载 → 新卷恢复 → 启动 → 校验”，并记录结果。

## 7. 日志与故障排查

```bash
docker compose logs -f --tail=200 qbank    # 应用日志（stdout/stderr）
docker stats qbank                          # CPU/内存
docker compose exec qbank wget -qO- http://127.0.0.1:8080/api/health
```

常见问题：

| 现象 | 排查 |
|---|---|
| 启动即退出，日志 `database open failed` | 数据卷权限；容器用户 uid 10001 是否可写 `/data` |
| `initial administrator` 未创建 | 用户表已有数据（仅首次生效）；用现有管理员登录 |
| 登录 429 | 触发登录限流（10/min/IP），等待一分钟或检查反向代理是否共享 IP |
| 登录 403 `account_disabled` | 账号被禁用，管理员启用 |
| AI 提示“证书校验失败” | 目标服务证书链不完整或自签名；更换合法证书，或临时配置 `QB_CA_FILE` 指向 CA |
| AI 提示“内网或不可达目标，已阻止访问” | Base URL 解析到私网/环回/链路本地地址；使用公网 HTTPS 地址 |
| AI 评分/生成失败 | 查看“管理后台 → AI 日志”的 HTTP 状态与错误摘要；确认 Key、模型名、额度 |
| 备份失败 | “管理后台 → 异常”与日志；确认 `/data/backups` 可写、磁盘空间足够 |
| 页面 404 或空白 | 确认 `QB_WEB_DIR` 指向 `web/`；检查浏览器控制台 CSP 报错 |
| 数据库被锁 `SQLITE_BUSY` | 长事务或外部工具占用；避免直接对生产库执行写操作 |

## 8. 运行参数建议

- 中小规模（≤50 并发用户）：默认 `QB_WORKERS=2`、连接池 8 足够。
- 大量 AI 生成需求：提高 `QB_WORKERS`（≤8），注意外部 API 限流与内存占用。
- 磁盘：SQLite + 备份 + 上传文件；建议为 `/data` 预留至少 5 GB，并监控自动备份数量。

## 9. 安全部署清单

- [ ] 修改默认管理员密码，必要时创建个人管理员并禁用默认账号
- [ ] 配置 `QB_MASTER_KEY` 并单独备份；容器外保存密钥文件
- [ ] 使用 HTTPS 反向代理并设置 `QB_COOKIE_SECURE=1`
- [ ] 限制 8080 端口仅内网/本机访问
- [ ] 定期下载并离线保存数据库备份
- [ ] 不在日志/工单中粘贴 API Key
- [ ] 定期检查“管理后台 → 异常/审计/AI 日志”

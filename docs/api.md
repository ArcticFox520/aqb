# API 使用说明

完整机器可读接口定义见 [`docs/openapi.json`](openapi.json)（由 `scripts/export-openapi.py` 从 FastAPI 导出）。本文只补充阅读 OpenAPI 时容易遗漏的约定和阶段六新增接口。

## 1. 基本约定

- 前缀：`/api/v1`。
- 成功响应：`{"code":0,"message":"success","data":...}`；失败响应：`{"code":<业务码>,"message":"...","data":...,"request_id":"..."}`。
- 每个响应都带 `X-Request-ID`；请求可传入 UUID `X-Request-ID` 复用。
- 无账号体系；来源由 `security.allowed_cidrs`、`security.origin_check`、CORS、限流等设置控制。不要把 API 暴露到公网。
- 只有当前确认评分进入错题、复习、统计和正式考试；`is_current=1 AND status='confirmed'`。
- 请求上传/下载使用受控 API；`data/database`、`data/uploads`、`data/backups`、`data/keys` 不直接经静态文件公开。
- 错误码示例：40001 请求无效、40401 不存在、40901 状态冲突、42200 校验失败、50301 不可用、50302 维护中。

## 2. 设置

- `GET /settings`：返回 `{items:[{key,value,category,description,updated_at}]}`。
- `PUT /settings`：body `{settings:{key:value,...}}`，只接受白名单键；未知键、类型或范围错误返回 422 和字段级 `data.errors`。
- 保存设置成功后立即生效；`stats.timezone` 变更会入队 `stats_rebuild`。

## 3. 备份与恢复

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/backups` | 列表（不含已删除），分页参数 `page`、`page_size` |
| GET | `/backups/{id}` | 详情（包括已删除审计记录） |
| POST | `/backups` | body `{include_uploads?:boolean,note?:string}`；返回 202 `{task_id,backup}` |
| GET | `/backups/{id}/download` | 下载已完成的 zip |
| DELETE | `/backups/{id}` | 删除文件并标记 deleted；pending/running 返回 409 |
| POST | `/backups/{id}/restore` | body `{confirm:true,restore_uploads?:boolean}`；同步恢复 |

备份任务由 Worker 执行，状态从 `pending → running → succeeded/failed`。备份过程：

1. 通过 SQLite `backup` API 获取在线一致快照（`database.sqlite3`）。
2. 生成 `manifest.json`：应用版本、Schema 版本、创建时间、数据库和上传文件 SHA-256、是否包含上传文件。
3. 可选加入 `uploads/` 全目录。
4. 排除 `keys/`、`logs/`、`backups/` 和 `.env`；zip 自身 SHA-256 和大小写回备份记录。

恢复：

- 必须 `confirm=true`，否则 400。
- 先校验文件 SHA-256、zip、manifest、数据库完整性、必要业务表、Schema 和上传文件声明；损坏、非本应用格式、未来 Schema 均拒绝。
- 进入维护模式后，所有非 GET/HEAD/OPTIONS 请求返回 503/50302；Worker 停止领取新任务并等待运行中任务结束（超时返回 409）。
- 自动创建 `pre_restore` 安全备份；替换数据库（以及可选上传目录），执行 `alembic upgrade head`，重建统计缓存，更新备份的 `last_restored_at`/`restore_count`。
- 替换后任一步失败都会回滚到 `pre_restore`；服务端日志和响应会说明错误。恢复成功后返回 `{restored:true,backup_id,pre_restore_backup_id}`。
- 恢复期间不要服务地删除数据目录或备份文件。若服务在恢复中崩溃，重启 API 会清理遗留维护标记；先确认数据目录状态。

## 4. 任务与错误

- `GET /tasks`、`GET /tasks/{id}`、`GET /tasks/{id}/logs` 可查询所有后台任务（包括 `backup`、`stats_rebuild`）。
- 任务失败返回 `error_code`/`error_message`，任务日志包含处理阶段和上下文；日志不记录 API Key 主密钥。
- 请求 ID 出现在错误响应和 `X-Request-ID`；用它在 `data/logs/app.log` 中定位问题。
- 恢复/维护期间的 503 错误带 `Retry-After`，客户端应稍后重试，不要自动重放恢复请求。

## 5. OpenAPI 导出

```powershell
.\.venv\Scripts\python.exe scripts\export-openapi.py
```

脚本在临时数据目录中构建应用（不启动服务器、不读写业务库），写出 `docs/openapi.json`。生成文件随代码提交，接口变更后重新运行并在评审中检查 diff。

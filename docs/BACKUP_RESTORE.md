# 备份与恢复

## 备份内容

`aqb-backup` ZIP（format `aqb-backup`，format_version 1）包含：

- `database.sqlite`：在 exclusive gate 下生成的一致 SQLite 快照；
- `manifest.json`：格式/版本、schema 版本、数据库大小/SHA-256、包含/排除区域、`backup_id`、`backup_type`、源 master.key SHA-256 指纹（可选，旧归档无此字段）；
- 文件区域：`uploads/`、`documents/`、`pages/`、`answers/`、`config/`（按选项包含）。

排除：`secrets/`（尤其 master.key）、`backups/`、`logs/`、`indexes/`、`exports/`、`imports/`。归档未加密。

创建前校验/限制：拒绝路径穿越/绝对路径、符号链接、未知或受保护区域、大小/条目超限；写入临时文件后原子发布并记录大小与 SHA-256。手动/自动/pre_restore 备份使用保留策略（`backup.retention_count` 1–100，默认 20；pre_restore 至少保留 3 且不计入常规保留）。

自动备份：`backup.auto_interval_hours`（0 关闭，最大 168），由后台 scheduler 每 60 秒检查；恢复维护期间跳过。

## 创建与下载

- Web：`/backups` 页面输入备注创建、列表、下载（附件 `.zip`）、删除、二次确认恢复。
- HTTP：`POST /api/v1/backups`、`GET /api/v1/backups`、`GET /api/v1/backups/{id}`、`GET /api/v1/backups/{id}/download`、`DELETE /api/v1/backups/{id}`。
- Tauri：`backup_list/create/get/delete/restore/restore_status/download` 命令；下载保存到下载目录并返回文件名，不暴露路径。
- 响应不返回数据根/相对路径；备份文件名形如 `aqb-backup-<ms>-<id>.zip`。

## 恢复流程（重启式）

1. 校验归档/清单/数据库版本与区域；确认目标备份存在且状态 succeeded。
2. 获取维护锁；进入维护模式（共享 maintenance 标志），请求取消运行中 job；在 exclusive gate 等待写操作/任务静默（默认上限 30 秒，超时返回 409，不创建 pre_restore，且恢复维护状态）。
3. 创建 `pre_restore` 备份，提取当前 `settings_audit` 行用于恢复后合并。
4. 解压到 `data/.restore-staging/<uuid>`，校验 staging SQLite 完整性/外键并迁移到当前 schema；写入 `data/.restore-journal.json`（phase `ready`，含目标/pre_restore id、staging、主密钥存在性/指纹、警告等），返回 `restart_required: true`。
5. **服务器**在响应后自动优雅关闭（停止接收、关闭 SSE、停止后台任务、关闭 SQLite）；**桌面**提示用户退出重启。
6. 下次启动在获取数据根实例锁之后、打开 SQLite 之前执行 `complete_pending_restore`：替换 `data/aqb.db`（清理 WAL/SHM）及包含区域文件，合并审计并追加 `restore` 审计事件，更新恢复计数/最后恢复时间，写入 `logs/restore.jsonl`（或不含密钥的历史摘要），清理 journal/staging。
7. 任一步失败：用 pre_restore 回滚并写 `failed`/`rolled_back` 状态；回滚也失败时保留 `failed` journal，后续启动重试回滚失败则阻断启动并提示恢复码与 pre_restore 路径；不自动启动业务，避免半恢复。

启动对账（无 journal 或恢复完成后）：清理中断的备份记录/临时文件、登记备份目录中有效孤儿归档、标记缺失导出文件、清理孤儿导出/导入文件、对 pending/running 导入 job 处理缺失输入（`import_file_missing`）并清理可重试耗尽输入。

## 跨安装与主密钥

- 备份不包含 `secrets/master.key`，恢复永不覆盖当前 master.key。
- 同安装/同 master.key：数据库内 AI Provider 密文继续可用，无警告。
- 目标已有 master.key 但指纹不同、目标缺失 master.key、或旧归档无指纹且包含 AI 密文：返回 `warnings: ["ai_keys_require_reentry"]`，恢复后在 AI 服务商页面重新录入 API Key；不会自动复制/替换主密钥。
- 备份/恢复前后请保留当前 `secrets/master.key` 与 `pre_restore` 归档。

## 失败恢复与排障

- 恢复准备后不要继续写入；服务器应已自动关闭，桌面请退出。重新启动后查看 `logs/restore.jsonl`、`GET /api/v1/backups/restore/status` 或 `data/.restore-journal.json`（不要手工修改）。
- 回滚失败会保留 failed journal 并阻止启动；按错误提示使用 pre_restore 归档与当前 master.key 人工恢复，必要时联系维护者；不要删除 journal 后直接启动。
- 恢复准备 409：可能是等待写操作/任务超时、已有 journal、维护锁占用或备份状态不满足；等待任务结束后重试。
- 维护模式下写请求 503 `maintenance`：等待重启完成/恢复流程，或修复超时原因后重试。

## 已知限制

- 归档未加密；备份包含的用户文档/图片可能敏感，请限制文件系统权限。
- 恢复是跨重启状态机；服务器自动退出，桌面需要用户重启；不能热替换运行中的 SQLite。
- pending 导入 job 取消后的输入文件即时清理未实现（启动对账清理）；重试耗尽/成功/永久失败/运行中取消会清理。
- 备份不包含主密钥、日志、导出/导入临时文件与索引；恢复不会恢复这些。

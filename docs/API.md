# 接口说明

所有接口返回 JSON：

```json
{"ok": true, "data": …}
{"ok": false, "error": {"code": "invalid_question", "message": "…"}}
```

约定：

- 认证：Cookie `qb_session`（登录后设置）。
- 写操作（POST/PUT/PATCH/DELETE）需请求头 `X-CSRF-Token`（登录响应/`/api/auth/me` 下发）。
- 时间戳为 Unix 秒。
- 分页参数：`page`（从 1 开始）、`page_size`。
- 常见状态码：400 参数/JSON 错误、401 未登录、403 无权限/CSRF、404 不存在、409 冲突（重复/状态不符）、413 过大、415 类型不支持、422 业务校验失败、429 限流、500 服务端错误、502 AI 调用失败。

## 认证

| 方法 | 路径 | 说明 |
|---|---|---|
| POST | `/api/auth/login` | `{username,password}`；成功设置 Cookie，返回 `{user, csrf_token}` |
| POST | `/api/auth/logout` | 退出并清除 Cookie |
| GET | `/api/auth/me` | 当前用户、设置、`csrf_token`、`ai_configured`、`active_exam` |
| POST | `/api/auth/password` | `{old_password,new_password}` |
| PATCH | `/api/me/settings` | `{wrong_threshold?, derived_enabled?, theme?}` |
| GET | `/api/health` | 健康检查（无需登录） |

登录示例：

```http
POST /api/auth/login
{"username":"alice","password":"secret123"}
→ 200 {"ok":true,"data":{"user":{"id":2,"username":"alice","role":"user","status":"active"},
        "csrf_token":"…"}}
```

## 题库与题目

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/banks` | 题库列表（管理员可见全部，含 owner） |
| POST | `/api/banks` | `{name,description}` |
| GET | `/api/banks/:id` | 题库详情 + 各题型数量 |
| PATCH | `/api/banks/:id` | `{name?,description?}` |
| DELETE | `/api/banks/:id` | 需 `{"confirm":true}`；级联删除题目/衍生题/记录/考试 |
| GET | `/api/banks/:id/questions` | `?type=&q=&page=&page_size=` |
| POST | `/api/banks/:id/questions` | 新建题目（结构见下） |
| GET | `/api/questions/:id` | 题目详情（含答案与解析） |
| PATCH | `/api/questions/:id` | 更新题目；同事务重置该题及衍生题历史 |
| DELETE | `/api/questions/:id` | 需 `{"confirm":true}`；级联删除衍生题与记录 |

题目请求体：

```json
{
  "type": "single",
  "stem": "题干",
  "options": [{"key":"A","text":"选项A"},{"key":"B","text":"选项B"}],
  "answer": {"choice": "A"},
  "explanation": "解析",
  "knowledge_points": ["知识点"],
  "grading_criteria": "简答题评分标准（可选）",
  "case_sensitive": false
}
```

答案结构：单选 `{"choice":"A"}`；多选 `{"choices":["A","C"]}`；判断 `{"value":true}`；
填空 `{"blanks":[["答案","同义词"],["第二空"]]}`；简答 `{"reference":"…"}`。

## 练习与错题本

| 方法 | 路径 | 说明 |
|---|---|---|
| POST | `/api/practice/sessions` | `{bank_id}` → `{id, question_count}` |
| GET | `/api/practice/sessions/:id/questions` | 练习题目（**不返回答案与解析**；含 `blank_count`） |
| POST | `/api/practice/submit` | `{session_id, question_id, answer, client_submission_id?}` |
| GET | `/api/wrongbook` | `?kind=normal\|derived&status=active\|mastered\|all&type=&bank_id=&page=&page_size=` |
| GET | `/api/wrongbook/:id` | 错题详情（含题目答案/解析、阈值、衍生统计） |
| GET | `/api/wrongbook/origins` | 原题衍生题累计与掌握状态 |

提交返回：

```json
{
  "attempt_id": 12, "correct": true, "graded_by": "rule",
  "correct_answer": {"choice":"A"}, "explanation": "…",
  "ai_reason": "（AI 参与时）", "ai_reference": "（简答题时）",
  "question_type": "single", "source_type": "manual"
}
```

`client_submission_id` 用于幂等：同一用户重复提交相同 ID 返回首次结果，不会重复计数。AI 评分失败返回 502（`ai_failed`），且不写入答题记录。

## 模拟考试

| 方法 | 路径 | 说明 |
|---|---|---|
| POST | `/api/exams` | `{bank_id, question_count, duration_minutes}` |
| GET | `/api/exams` | 最近 50 场考试 |
| GET | `/api/exams/:id` | 进行中：题目无答案；已交卷：完整结果 |
| PATCH | `/api/exams/:id/answers` | `{answers:[{item_id,answer}]}` |
| POST | `/api/exams/:id/submit` | 需 `{"confirm":true}`；到期自动交卷由服务端处理 |
| POST | `/api/exams/:id/items/:item/regrade` | 简答题重新 AI 评分 |

## AI

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/ai/config` | 有效配置（密钥掩码） |
| PUT | `/api/ai/config` | `{base_url, model, api_key?, enabled}`；Key 留空保留原值 |
| DELETE | `/api/ai/config` | 删除个人配置（回退管理员配置） |
| POST | `/api/ai/config/test` | 发起一次最小调用验证连通性 |
| POST | `/api/ai/generate/text` | `{filename, content, count(1-500), types[], bank_id?/bank_name?, keep_file}` |
| POST | `/api/ai/derive` | `{question_ids[], types[]}`（需用户开启衍生开关） |
| GET | `/api/ai/tasks` | 我的最近 20 个任务 |
| GET | `/api/ai/tasks/:id` | 任务状态/进度/预览项 |
| POST | `/api/ai/tasks/:id/cancel` | 取消（丢弃结果） |
| PATCH | `/api/ai/tasks/:id/items/:idx` | 编辑预览项（题干/选项/答案/解析/知识点） |
| DELETE | `/api/ai/tasks/:id/items/:idx` | 删除预览项 |
| POST | `/api/ai/tasks/:id/confirm` | 确认入库 → `{created, skipped, bank_id}` |

任务状态：`pending → running → success | failed | cancelled`。预览结构：

```json
{"id":9,"kind":"text","status":"success","progress":3,"total":3,"confirmed":false,
 "items":[{"type":"single","stem":"…","options":[…],"answer":{"choice":"A"},
           "explanation":"…","knowledge_points":[],"origin_question_id":0}]}
```

## 申诉

| 方法 | 路径 | 说明 |
|---|---|---|
| POST | `/api/appeals` | `{attempt_id, reason}`（仅简答题 AI 判错记录） |
| GET | `/api/appeals` | `?status=pending\|accepted\|rejected\|all` |
| GET | `/api/admin/appeals` | 管理员列表（含 pending_count） |
| POST | `/api/admin/appeals/:id/resolve` | `{accept, resolution}`；通过时改判并更新错题状态 |

## 统计

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/stats` | `?days=1..365&bank_id=`；返回 summary / by_type / by_knowledge / by_bank / daily / derived / origins / exams |
| GET | `/api/admin/overview` | 管理概览计数 |

`summary.accuracy` 为 `null`（无有效提交）或 0–1 的小数；分母是有效答题提交次数。

## 管理后台

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/admin/users` | `?q=&page=&page_size=` |
| POST | `/api/admin/users` | `{username,password,role}` |
| PATCH | `/api/admin/users/:id` | `{status?, password?}` |
| DELETE | `/api/admin/users/:id` | 需 `{"confirm":true}`；级联删除 |
| POST | `/api/admin/users/:id/ai-config` | `{base_url,model,api_key?,enabled,force}` |
| GET | `/api/admin/ai-logs` | `?user_id=&kind=&success=&page=` |
| GET | `/api/admin/ai-tasks` | 全部生成任务 |
| GET | `/api/admin/events` | 异常事件 |
| GET | `/api/admin/audit-logs` | 审计日志 |
| GET | `/api/admin/export` | 下载业务数据 JSON（不含密钥/密码哈希） |
| GET | `/api/admin/backups` | 备份列表与策略 |
| POST | `/api/admin/backups` | 手动备份 |
| GET | `/api/admin/backups/:id/download` | 下载备份文件 |
| DELETE | `/api/admin/backups/:id` | 需 `{"confirm":true}` |

## 静态资源

- `GET /`、`GET /css/*`、`GET /js/*` 等由同一进程提供；未知前端路由回退 `index.html`。
- HTML 响应带 CSP、`X-Frame-Options: DENY`、`X-Content-Type-Options: nosniff`。

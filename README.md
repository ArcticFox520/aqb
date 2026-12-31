# AI 智能题库系统

面向可信局域网的本地 AI 题库与学习系统。它把资料解析、AI 出题与人工审核、题库管理、练习、图片作答、AI 阅卷确认、错题与间隔复习、模拟考试、学习统计、备份恢复整合在一个本地运行的 Web 应用中。

系统使用 FastAPI + SQLite + 独立 Worker，前端为原生 HTML/CSS/ES Modules。数据、上传文件、备份和日志都保存在本机，不依赖外部账号或在线服务；AI 通过 OpenAI-compatible 接口接入，API Key 使用 Fernet 加密。设计以可信局域网、单学习域运行为边界，适合个人或小团队在自己的电脑或私有服务器上部署。

主要能力：

- 资料上传与 PDF/DOCX/PPTX/XLSX/图片解析，支持 OCR 和 AI 知识点提取、题目生成；所有 AI 题目先进入人工审核，再进入正式题库。
- 题库、分类、知识点、标签、题目版本、审核、导入导出；题目修改生成版本，历史可追溯。
- 八种练习模式、草稿保存、图片答案上传与识别确认、规则/AI 判分、人工确认/改分/驳回/重判。
- 确认评分后的错题收集、收藏、SM-2 间隔复习、手动/随机组卷模拟考试、超时交卷和正式成绩。
- 仅统计已确认成绩的学习趋势、知识点掌握、错题分布；统计图使用本地原生 SVG，不依赖外部图表库。
- 白名单系统设置、在线 SQLite 备份、自动/手动备份、保留策略、恢复前安全备份、维护模式和失败回滚。

## 功能截图

### 总览与题库

![总览](docs/screenshots/dashboard.png)

![资料管理](docs/screenshots/documents.png)

![题库管理](docs/screenshots/banks.png)

### AI 生成与审核

![AI 题目生成](docs/screenshots/generate.png)

### 练习与阅卷

![练习中心](docs/screenshots/practice.png)

![阅卷确认](docs/screenshots/grading.png)

### 错题、收藏与复习

![错题本](docs/screenshots/wrong.png)

![收藏夹](docs/screenshots/favorites.png)

![间隔复习](docs/screenshots/review.png)

### 考试与统计

![模拟考试](docs/screenshots/exams.png)

![学习统计](docs/screenshots/statistics.png)

### 系统设置与备份

![系统设置](docs/screenshots/settings.png)

![数据备份](docs/screenshots/backups.png)

## 部署方式

环境要求：Python 3.14、Windows 10/11 或 Linux。OCR 默认使用依赖中的 `tesserocr` 与 `docfgp-languages`；如需系统 Tesseract，可通过 `AQB_TESSERACT_CMD` 指定。

```powershell
# 项目根目录
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt -r requirements-dev.txt
Copy-Item .env.example .env

# 启动（自动迁移并启动 API 与独立 Worker）
.\scripts\start.ps1
```

Linux 使用相同的 Python 步骤，并把 `.venv\Scripts\python.exe` 换成 `.venv/bin/python`；也可从 `backend/` 手动启动：

```powershell
cd backend
$env:AQB_AUTO_MIGRATE = "true"
..\.venv\Scripts\python.exe -m app.run --host 127.0.0.1 --port 8000
```

默认 `AQB_HOST=auto` 会探测私有 IPv4；本机调试可用 `--host 127.0.0.1`。启动后打开终端输出的地址。局域网其他设备访问时，需放行对应端口并在 `/settings` 确认允许的网段；**不要把服务暴露到公网**。

`.env` 中的 `AQB_DATA_DIR` 控制数据库、上传文件、备份、日志和密钥目录。`data/keys/master.key`（或 `AQB_ENCRYPTION_KEY`）是主密钥，必须单独保管，不能与备份放在一起；备份不包含主密钥。

完整的安装、配置、使用、备份恢复和故障排查见 [部署、使用与运维指南](docs/guide.md)。

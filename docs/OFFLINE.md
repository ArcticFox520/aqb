# 离线使用与原生引擎

AQB Next 的核心学习能力（题库、分类、知识点、题目版本、练习、规则/IP 评分、错题、收藏、SM-2 复习、考试、统计、设置审计、导入导出、备份/恢复、LAN Token/静态 Web）都只访问本机文件与 SQLite，不需要外部网络。

需要网络或外部程序的能力是例外：

- AI 服务商/模型探测、题目生成、知识点提取、主观题/图片 AI 评分：需要用户配置可达的 OpenAI-compatible 服务；离线时可指向本地服务或暂不使用，相关 job 会记录失败/重试状态。
- PDF/图片解析与 OCR：由系统或便携 `engines/` 提供 Poppler/Tesseract；缺失时能力接口明确返回 `available:false`，不会伪装成功。DOCX/PPTX/XLSX 的 Office 解析由 Rust 内置实现，不需要 Poppler/Tesseract。

## Linux 系统依赖

便携包不复制系统库与引擎二进制。桌面运行需要 glibc ≥ 2.34 与 WebKitGTK 4.1/GTK3/libsoup3/JavaScriptCoreGTK 4.1（通常由发行版桌面环境提供）；纯服务器只需 glibc 与基础运行库。实测环境为当前 Linux 工作区，其他发行版（尤其较老 glibc）请在目标机器验证。

OCR/PDF 引擎 Debian/Ubuntu 示例：

```bash
sudo apt-get install poppler-utils tesseract-ocr tesseract-ocr-chi-sim tesseract-ocr-eng
```

验证：

```bash
pdfinfo -v
pdftotext -v
pdftoppm -v
tesseract --version
tesseract --list-langs
```

离线机器可提前下载对应 `.deb` 包（含依赖）并用 `dpkg -i`/本地 apt 源安装；具体包版本以发行版为准。设置页的“文档解析引擎”卡片和 `GET /api/v1/documents/capabilities` 会显示真实可用状态与诊断。

## 引擎路径解析

解析优先级从高到低（`crates/aqb-infrastructure/src/engines.rs`）：

1. 环境变量 `AQB_NEXT_TESSERACT_CMD`、`AQB_NEXT_POPPLER_DIR`、`AQB_NEXT_OCR_LANGUAGES`（trim 后非空才生效）。
2. 可执行文件同目录的 `engines/`（桌面为 `aqb-desktop` 所在目录，服务器为 `aqb-server` 所在目录）：
   - `engines/tesseract`（Windows 为 `engines/tesseract.exe`）
   - `engines/poppler/`
3. 系统 `PATH` 中的 `tesseract` 与默认 Poppler 命令名；默认 OCR 语言 `chi_sim+eng`。

Windows 说明：可将 Tesseract（含 `tessdata/`）放入 `engines/`，Poppler 解压到 `engines/poppler/`；受许可证、下载可用性与 CI 策略限制，CI 不保证随包提供这些二进制。若未提供，设置页/能力接口会显示缺失，需要用户自行安装或放置。

## 完全离线构建（开发者）

在一个事先准备好依赖缓存的环境：

```bash
# Cargo 依赖缓存与 pnpm store 已就绪时
CARGO_NET_OFFLINE=true cargo build --release -p aqb-server --offline
pnpm --dir apps/web build
CARGO_NET_OFFLINE=true pnpm --dir apps/desktop exec tauri build --no-bundle
```

前端不引用 CDN，字体/图标/CSS/JS 由 `apps/web/dist` 或服务器 `web/` 提供；桌面内嵌 `frontendDist`。真实 HTTP/portable 验证脚本仅访问 `127.0.0.1`/本机私网地址，无外部网络调用。

## 离线验收建议

1. 断开外网后启动桌面或 `run-server.sh`，访问 `/api/v1/health`。
2. 创建题库、导入题目、完成练习/阅卷/考试/统计与一次备份/恢复重启。
3. 打开设置页检查 Poppler/Tesseract 能力；如已安装，完成一次本地 PDF 文本/OCR。
4. 确认日志无网络错误；AI 相关功能仅在配置本地服务时使用。

## 已知限制

- OCR/PDF 质量取决于外部引擎与语言包版本；便携包不捆绑 Linux 系统库/引擎。
- Windows 引擎打包受许可证/CI 权限限制，不能宣称 Windows 离线 OCR 已实测。
- 备份归档不加密；离线保存备份时请自行保护归档与 `secrets/master.key`。

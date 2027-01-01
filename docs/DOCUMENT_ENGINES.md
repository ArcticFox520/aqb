# AQB Next 文档解析引擎说明

本文档描述 Phase 4 资料解析、OCR 与外部引擎依赖。Phase 4 的 Office（DOCX/PPTX/XLSX）解析在 Rust 内完成；PDF 文本/页面渲染与图片 OCR 调用外部 Poppler / Tesseract。

## 支持格式

| 格式 | 解析方式 | 说明 |
| --- | --- | --- |
| PDF | Poppler `pdftotext` 提取文本；文本不足或强制 OCR 时用 `pdftoppm` 渲染页面后调用 Tesseract | 逐页保存文本、页图、OCR 置信度与提取方式 |
| PNG / JPG / JPEG / WEBP / BMP / TIFF | 图片尺寸校验/缩放后调用 Tesseract | 至少需要 `tesseract` 与对应语言包 |
| DOCX | Rust OOXML 解析（`zip` + XML） | 段落、表格与分页符转换为页面文本 |
| PPTX | Rust OOXML 解析 | 按 `presentation.xml` 幻灯片顺序提取文本，每张幻灯片一页 |
| XLSX | Rust OOXML 解析（`calamine`） | 每个工作表一页，保留文本/数字/公式文本 |

当前不解析：

- Office 文档内嵌图片的 OCR 或公式对象结构化；
- PDF 公式/图表语义识别；
- Office 文档的字体子集或复杂版式重建；
- 旧格式 `.doc` / `.ppt` / `.xls`（向后兼容另列延期项）。

## 外部引擎与配置

外部命令通过环境变量配置，默认从 `PATH` 查找：

| 变量 | 默认值 | 作用 |
| --- | --- | --- |
| `AQB_NEXT_POPPLER_DIR` | 未设置（`PATH`） | Poppler 工具目录，查找 `pdfinfo`、`pdftotext`、`pdftoppm` |
| `AQB_NEXT_TESSERACT_CMD` | `tesseract` | Tesseract 可执行文件 |
| `AQB_NEXT_OCR_LANGUAGES` | `chi_sim+eng` | 默认 OCR 语言串 |
| `AQB_NEXT_CHUNK_MAX_CHARS` | `12000` | 分块字符上限（同时用于知识点提取/出题上下文） |

启动与运行时不要求预装引擎：引擎缺失时服务端/桌面仍可启动，资料与其他功能可用；`GET /api/v1/documents/capabilities`（以及设置页的只读“文档解析引擎”卡片）返回实际可用性、版本、诊断信息、语言列表与 limits，不返回本地绝对路径。

## 本次验证环境（Debian 12 bookworm）

安装来源：Debian 官方镜像 `mirrors.ustc.edu.cn/debian`（bookworm / bookworm-security）。验证日期：2027-01-01。

| 软件包 | 版本 | 架构 | 上游 / 许可证 |
| --- | --- | --- | --- |
| `poppler-utils` | `22.12.0-2+deb12u3` | amd64 | Poppler 22.12.0，GPL-2.0 或 GPL-3.0（Debian `copyright` 声明 core 为 GPL-2/3，contributions GPL-2+） |
| `libpoppler126` | `22.12.0-2+deb12u3` | amd64 | 同上（运行时库） |
| `tesseract-ocr` | `5.3.0-2` | amd64 | Tesseract OCR 5.3.0，Apache-2.0 |
| `libtesseract5` | `5.3.0-2` | amd64 | Apache-2.0（运行时库） |
| `tesseract-ocr-eng` | `1:4.1.0-2` | all | tessdata_fast 英语模型，Apache-2.0 |
| `tesseract-ocr-chi-sim` | `1:4.1.0-2` | all | tessdata_fast 简体中文模型，Apache-2.0 |
| `tesseract-ocr-osd` | `1:4.1.0-2` | all | tessdata_fast 方向检测，Apache-2.0 |

引擎实际输出：

```text
pdfinfo version 22.12.0
pdftoppm version 22.12.0
pdftotext version 22.12.0
tesseract 5.3.0
List of available languages (3): chi_sim, eng, osd
```

许可证原文位于 Debian 安装后的 `/usr/share/doc/<package>/copyright`。Tesseract 及语言模型为 Apache-2.0；Poppler 为 GPL-2.0 或 GPL-3.0。若分发桌面/服务器安装包，应随包附带对应许可证文本并满足 GPL 对 Poppler 的源码/许可要求。

## 离线安装

运行时不联网，但安装引擎需要对应平台的二进制与语言模型。Debian 12 离线安装方式：

1. 在可联网的同架构 Debian 12 主机下载运行所需包（含依赖）：

   ```bash
   mkdir -p /tmp/aqb-debs
   apt-get install --download-only -o Dir::Cache::archives=/tmp/aqb-debs \
     poppler-utils tesseract-ocr tesseract-ocr-eng \
     tesseract-ocr-chi-sim tesseract-ocr-osd
   ```

2. 将 `/tmp/aqb-debs` 与依赖包复制到离线主机。
3. 在离线主机安装：

   ```bash
   sudo dpkg -i /path/to/aqb-debs/*.deb
   # 如缺少少量依赖，从同一批 deb 补齐后再执行：
   sudo apt-get --no-download -f install
   ```

4. 验证：

   ```bash
   pdfinfo -v
   tesseract --version
   tesseract --list-langs
   ```

`poppler-utils` / `tesseract-ocr` 还依赖 `libpoppler126`、`libtesseract5`、`liblept5`、`libarchive13`、`libfftw3-double3`、`libimagequant0`、`liblqr-1-0`、`libltdl7` 等运行时库；`apt-get install --download-only` 会一并下载这些依赖。

目标机器若没有 Poppler/Tesseract，不需要伪造成功状态：能力接口与设置页明确返回不可用，解析任务失败时保留旧页/chunks 并返回可读错误。Office 解析不依赖 LibreOffice/soffice。

## 验证产物与可复现命令

本次使用真实 fixture 验证 PDF、PDF 扫描页 OCR、PNG OCR、DOCX、PPTX、XLSX：

- PDF：文本页 + 图片页，`pdfinfo` 显示 2 页；解析后第 1 页 `extraction_method=text`、第 2 页 `extraction_method=ocr`。
- PNG：单一图片页 OCR 得到 `Linear Algebra 42`；
- DOCX：2 页（分页符）、PPTX：2 张幻灯片、XLSX：2 个工作表；
- 端到端 HTTP 取证结果见 [PHASE_4_REPORT.md](PHASE_4_REPORT.md) 中“真实 HTTP 运行取证”小节。

复现基本命令：

```bash
cargo run -p aqb-server -- --data-dir /tmp/aqb-data --port 8787
curl -sS http://127.0.0.1:8787/api/v1/documents/capabilities
```

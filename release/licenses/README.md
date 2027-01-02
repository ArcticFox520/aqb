# AQB Next 便携包许可证清单（Linux/macOS/Windows 通用说明）

本仓库根目录当前**没有**单独的 `LICENSE` 文件；新实现代码（`crates/`、`apps/`）的版权与许可由项目所有者决定，本清单不改变项目代码的授权方式。旧项目目录（`backend/`、`frontend/`、`desktop/`、`packaging/`）保持原样，不进入新便携包。

## 随包分发

- **AQB Next 新实现代码**：仓库未声明独立开源许可，默认保留所有权利；如需对外分发请由项目所有者补充许可证。
- **Rust/JavaScript 依赖**：许可证文本与版本由 Cargo.lock / pnpm-lock.yaml 锁定；发布前应使用 `cargo metadata` 与 `pnpm licenses list` 生成完整清单并随包附带。本目录为人工核对摘要，Task 14 会补充固定版本清单与许可证文本。

## 系统依赖（Linux 不随包复制）

Linux 便携包只包含 AQB Next 可执行文件、内嵌 Web 前端与脚本；以下原生工具由系统包管理器安装（设计上不复制系统库以减小体积和避免许可证混用）：

- **Poppler**（`pdfinfo`、`pdftotext`、`pdftoppm`）：PDF 信息/文本/页图渲染。常见许可证为 GPL-2.0-or-later（具体以发行版包为准）。
- **Tesseract OCR** / **Leptonica**：图片与扫描页 OCR。常见许可证为 Apache-2.0（Tesseract）与 BSD-2-Clause（Leptonica）；语言数据包（`tesseract-ocr-chi-sim`、`tesseract-ocr-eng` 等）由各自数据包声明。
- **GTK/WebKitGTK**（桌面运行库）：Tauri Linux 程序运行依赖，通常为 LGPL/BSD 等；由发行版提供。
- 验证命令：`pdfinfo -v`、`pdftotext -v`、`pdftoppm -v`、`tesseract --version`。

## Windows 便携包（CI 生成）

Windows 包同样只包含 AQB Next 可执行文件与 `web/`。运行需要系统/用户安装 **WebView2 Runtime** 与 **Visual C++ Runtime**。OCR/PDF 引擎默认使用 `engines/` 目录下的用户/CI 提供文件或系统 `PATH`：

- `engines/tesseract.exe`（Tesseract，Apache-2.0）及 tessdata 语言数据；
- `engines/poppler/`（Poppler GPL-2.0-or-later 等，以具体二进制来源为准）。

如果 CI 未下载/打包这些引擎，文档与能力接口必须明确显示外部依赖缺失，不宣称离线 OCR 可用。许可证文本与准确版本在 Task 14 固定；本文件不构成法律意见。

# AQB Next 许可证清单

## 项目代码

本仓库根目录当前没有 `LICENSE` 文件；新实现代码（`crates/`、`apps/`）的版权与许可由项目所有者决定，本清单不改变项目代码的授权方式。旧项目目录（`backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/`）保持原样，不进入新便携包。正式对外发布前，请由项目所有者补充项目许可证或明确保留权利声明。

## 随包文件

- `README.md`（本文件）
- `Apache-2.0.txt`、`GPL-2.txt`、`GPL-3.txt`：本机通用许可证文本副本
- `tesseract-copyright.txt`、`poppler-copyright.txt`：本机 Debian 系统包的 copyright 信息，供核对上游版权/许可（Tesseract Apache-2.0；Poppler GPL-2/GPL-3，具体以实际分发二进制为准）
- `rust-dependencies.txt`、`web-dependencies.txt`：由 Cargo/pnpm 元数据生成的第三方依赖名称/版本/许可证清单（仅清单，不含全部许可证正文；正式对外发布前应先确定项目许可证并补齐第三方许可证文本）

Linux 便携包不复制系统引擎/库；Windows 便携包仅在用户/CI 通过 `-EnginesDir`/`AQB_WINDOWS_ENGINES_DIR` 提供时复制 `engines/`，默认不捆绑 Poppler/Tesseract。Rust/JS 依赖版本由 `Cargo.lock` / `pnpm-lock.yaml` 锁定；正式发布前应生成固定版本依赖许可证清单随包附带。本清单不构成法律意见。

## 运行时系统依赖

- **Poppler**（`pdfinfo`/`pdftotext`/`pdftoppm`）：PDF 渲染/文本；常见 GPL-2.0-or-later（具体以发行版包为准）。
- **Tesseract OCR / Leptonica**：OCR；常见 Apache-2.0 / BSD-2-Clause；语言数据包由各自数据包声明。
- **GTK / WebKitGTK**（Linux 桌面）：通常 LGPL/BSD 等，由发行版提供。
- **Windows**：WebView2 Runtime、Visual C++ Runtime（x64）；由 Microsoft 分发，需用户/系统安装，不随包复制。

验证：`pdfinfo -v`、`pdftotext -v`、`pdftoppm -v`、`tesseract --version`、`tesseract --list-langs`。

# 发布说明（Phase 7 / v1.0.0）

## 版本与产物

当前发布版本：**1.0.0**（workspace、桌面 `tauri.conf.json`、Web/desktop `package.json` 与 `AppInfo`/`/health`/`/info` 一致）。

| 产物 | 路径 | 生成方式 | 实测状态 |
| --- | --- | --- | --- |
| Linux 便携包 | `dist/aqb-next-linux-x86_64.tar.gz` | `release/build-linux-portable.sh` | 本机真实构建并运行验证 |
| Linux 校验和 | `dist/SHA256SUMS` | 构建脚本生成 | 已用 `sha256sum -c` 验证 |
| Windows 便携包 | `dist/aqb-next-windows-x64.zip` | `.github/workflows/release-portable.yml`（windows-latest） + `release/build-windows-portable.ps1` | **未在本 Linux 环境实测**；仅 CI/脚本路径 |
| Windows 校验和 | `dist/SHA256SUMS` | PowerShell 构建脚本生成 | CI 校验（本机无法运行） |

不提供安装器（无 MSI/NSIS/Inno/deb/rpm/AppImage）、不签名、不自动更新；不包含 macOS。旧 `backend/`、`frontend/`、`desktop/`、`packaging/`、`scripts/` 不参与构建、不被归档或删除。

## Linux 便携包布局

```text
aqb-next-linux-x86_64/
├── aqb-desktop                 # Tauri release，前端内嵌
├── aqb-server                  # Axum release 服务器
├── web/                        # 前端 SPA 静态资源
├── run-server.sh               # 启动服务器 + --web-dir web
├── run-desktop.sh              # 启动桌面
├── docs/                       # OFFLINE/DEPLOYMENT/USER_GUIDE/SECURITY/BACKUP_RESTORE/RELEASE
├── portable.flag               # 便携数据模式开关
├── licenses/                   # 许可证清单/文本与第三方清单
└── README.txt
```

构建命令：

```bash
./release/build-linux-portable.sh
./release/verify-portable.sh
```

构建脚本执行 `pnpm --dir apps/web build`、`cargo build --release -p aqb-server`、`pnpm --dir apps/desktop exec tauri build --no-bundle`，然后组装目录、生成 tar.gz 与 SHA256SUMS。Linux 实测包约 28 MB；实际 SHA-256 以 `dist/SHA256SUMS` 为准（`verify-portable.sh` 会先校验 checksum）。

`verify-portable.sh` 在临时目录解包并验证：便携服务器核心流程（题库→导入→练习/提交/评分→错题/复习/统计→备份→恢复→自动关闭→重启恢复）、默认数据根隔离（删除二进制/便携目录不影响系统默认数据）、桌面 Xvfb 启动与截图、窗口关闭优雅退出、SQLite 完整性与外键。截图输出：`docs/screenshots/phase7-desktop-portable.png`、`phase7-desktop-settings.png`。

## Windows 便携包布局与要求

```text
aqb-next-windows-x64/
├── AQB Next.exe                # Tauri release（由 aqb-desktop.exe 改名）
├── aqb-server.exe
├── run-desktop.cmd
├── run-server.cmd
├── web/
├── engines/                    # 可选；未提供时仅含 README.txt
├── docs/                       # 运维文档拷贝
├── licenses/
├── portable.flag
└── README.txt
```

构建（在 Windows 上）：

```powershell
pnpm install --frozen-lockfile
./release/build-windows-portable.ps1
```

参数/环境：

- `-SkipWebBuild`：复用已有 `apps/web/dist`（默认会重新构建 Web）。
- `-EnginesDir <path>` 或 `AQB_WINDOWS_ENGINES_DIR`：提供预下载/已校验的 `tesseract.exe`（可带 `tessdata/`）与 `poppler/`，脚本会校验目录结构并复制到 `engines/`。
- 未提供引擎时脚本继续生成包并在 `engines/README.txt` 与警告中明确说明外部依赖缺失；不会伪造离线 OCR。当前 CI 默认不自动下载第三方引擎（许可证/网络/固定版本来源需单独确认），可在后续通过受控 `EnginesDir` 缓存或人工准备。

运行要求（Windows）：**WebView2 Runtime** 与 **Visual C++ Runtime (x64)**；Tauri 桌面包不包含系统安装器。构建脚本在 `target/release` 使用 Rust/Tauri release 产物，输出 zip 与 `SHA256SUMS`；CI 会展开 zip 检查顶层文件并校验 SHA-256。

**Windows 实测边界**：本仓库开发/验证环境为 Linux；Windows 便携包只能由 CI（`windows-latest`）或 Windows 机器生成。本次没有 Windows 实机运行结果，因此不宣称 Windows GUI/OCR/安装验证通过。CI 配置见 `.github/workflows/release-portable.yml`。

## CI 工作流

`.github/workflows/release-portable.yml`：

- 触发：`workflow_dispatch`、推送 `v*` 标签。
- `linux` job（ubuntu-24.04）：安装 Tauri/Xvfb/openbox/xdotool/ImageMagick/dbus/Python requests/Poppler/Tesseract，构建 Linux 便携包并执行 `verify-portable.sh`，上传 tar.gz、SHA256SUMS 与两张桌面截图。
- `windows` job（windows-latest）：安装 Node/pnpm/Rust，运行 Windows 便携解析测试（`cargo test -p aqb-infrastructure --test phase7_portable --locked`）、`build-windows-portable.ps1`，展开 zip 检查文件并验证 SHA-256，上传 zip 与 SHA256SUMS。
- 不生成安装器、不签名、不发布到 GitHub Release（仅 artifact）。

## 数据与升级

- 数据根优先级：显式 `--data-dir` > `AQB_NEXT_DATA_DIR` > `portable.flag`（`<exe_dir>/aqb-data/{desktop,server}`）> 平台默认。
- 便携包自带 `portable.flag`；桌面与服务器在便携模式下使用各自独立的数据库与数据目录。桌面在便携模式下通过 Tauri `AppDirectoriesOverride` 将 local_data/config/cache/log 映射到 `aqb-data/desktop` 的 `webview/`、`config/`、`cache/`、`logs/` 子目录（Linux 已实测无平台默认目录写入，Windows 同一代码路径未实机验证）；不把广泛的 data 目录映射到含 secrets 的根。删除 `portable.flag` 改用系统用户数据目录；删除便携文件夹不会删除系统默认数据。
- 升级 = 替换可执行文件/`web/`/脚本，保留 `aqb-data/`（便携）或平台默认数据目录；迁移在启动时自动执行（Migration 1–7）。升级前创建备份并保留 `secrets/master.key`（备份不包含它）。
- 跨安装/不同主密钥恢复会提示 `ai_keys_require_reentry`；详见 `docs/BACKUP_RESTORE.md`。

## 原生引擎与离线

Linux 便携包不复制系统库/引擎；桌面运行依赖 WebKitGTK 4.1、GTK3、libsoup3、JavaScriptCoreGTK 4.1 等系统库与 glibc ≥ 2.34（实测环境 Linux；请用目标发行版验证）；文档/OCR 需要系统安装 `poppler-utils`、`tesseract-ocr` 与语言包（见 `docs/OFFLINE.md`）。Windows 默认不绑定引擎，可通过 `engines/` 约定或系统安装提供；引擎解析优先级：`AQB_NEXT_TESSERACT_CMD`/`AQB_NEXT_POPPLER_DIR`/`AQB_NEXT_OCR_LANGUAGES` > `<exe_dir>/engines/` > 系统默认。能力接口与设置页会如实报告缺失。

## 许可证

`release/licenses/` 包含：

- `README.md`：项目许可证状态（仓库根目录无独立 `LICENSE` 文件；新实现代码默认保留权利，分发前由项目所有者确认）与第三方清单；
- `Apache-2.0.txt`、`GPL-2.txt`、`GPL-3.txt`：通用许可证文本；
- `tesseract-copyright.txt`、`poppler-copyright.txt`：来自本机系统包的版权/许可证信息参考。

Rust/JS 依赖的完整版本（Cargo.lock / pnpm-lock.yaml）与许可证文本应在正式对外发布前由发布负责人用 `cargo metadata` / `pnpm licenses list` 做一次固定版本核对；本清单不构成法律意见。便携包不复制 Linux 系统引擎/库，Windows 引擎仅在用户/CI 提供时放入 `engines/`。

## 发布检查清单

1. `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`。
2. `pnpm --dir apps/web lint && typecheck && test`、`pnpm --dir apps/web run openapi:check`、`pnpm --dir apps/web build`。
3. `./release/build-linux-portable.sh` 后 `./release/verify-portable.sh`，确认 checksum、截图与 SQLite 检查。
4. Windows：在 Windows/CI 运行 `build-windows-portable.ps1` 并检查 zip/SHA/文件；记录未实机验证范围。
5. 更新 `docs/PHASE_7_REPORT.md`、`NEXT_README.md` 与已知限制；不自动 push/merge。

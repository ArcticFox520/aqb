# AQB Phase 7 阶段报告

- 阶段名称：Phase 7 — Windows/Linux 便携版、离线资源与发布收尾
- 执行日期：2027-01-02
- 分支：`phase-5-learning`（基于 `main` `46db820`）
- 阶段起点：Task 1 `91c6214` 完成 Phase 5 收尾；Phase 6 结束提交 `fa855df`；Task 13 起 `540d11d`
- 依据：`AGENT_EXECUTION.md`；[PHASE_6_7_DESIGN.md](PHASE_6_7_DESIGN.md)；[PHASE_6_7_PLAN.md](PHASE_6_7_PLAN.md)；[PHASE_6_REPORT.md](PHASE_6_REPORT.md)
- 当前状态：**Task 13–15 全部完成；Linux 便携包实际构建/验证通过；Windows 构建脚本/CI 完成但本机未实测；最终全量门禁与独立整分支审查完成；未 push/merge**
- 任务提交：Task 13 `540d11d`、Task 14 `e2c2faf`、Task 15 审查修复 `8ee78e9`、本次文档收尾提交

---

## 1. 本阶段目标

按批准的设计与计划完成 Phase 7：

1. 便携数据根：`portable.flag` 下 desktop/server 独立根、`AQB_NEXT_DATA_DIR`/`--data-dir` 覆盖、便携数据不写入系统默认目录；桌面 WebView 状态也留在便携目录。
2. 原生引擎解析：`AQB_NEXT_TESSERACT_CMD`/`AQB_NEXT_POPPLER_DIR`/`AQB_NEXT_OCR_LANGUAGES` 优先于 `<exe_dir>/engines/`，再到系统默认；缺失时如实诊断。
3. Linux 便携构建与实测：`release/build-linux-portable.sh`、`release/verify-portable.sh`；生成 `dist/aqb-next-linux-x86_64.tar.gz` 与 `SHA256SUMS`；解包运行桌面/服务器，验证核心流程、备份恢复重启、数据根隔离、截图与退出。
4. Windows 便携构建/CI：`release/build-windows-portable.ps1`、`.github/workflows/release-portable.yml`（windows-latest/ubuntu runner），不生成安装器，明确未在 Windows 实机验证。
5. 版本与元数据：workspace/desktop/web/tauri/OpenAPI 提升到 `1.0.0`，更新测试/mock；发布说明、部署/离线/用户/安全/备份文档与许可证清单。
6. Task 15：最终全量门禁、整分支 fresh reviewer 审查与修复、本报告、README/设计状态与截图收尾。

非目标（未做）：安装器（MSI/NSIS/Inno/deb/rpm/AppImage）、签名/公证、自动更新、macOS、旧目录归档、公网/多用户/RBAC、备份加密、真实外部 AI 凭据验收。

---

## 2. 已完成任务

### 2.1 Task 13：便携运行配置、Linux 构建与实测

- **数据根解析**（`crates/aqb-infrastructure/src/portable.rs`）：
  - 优先级：显式参数/`--data-dir` > 非空 `AQB_NEXT_DATA_DIR` > 可执行文件同目录 `portable.flag` 下 `<exe_dir>/aqb-data/{desktop,server}` > 平台默认。
  - `ServerConfig::default/from_source` 与桌面 `setup` 均接入；桌面与服务器始终独立数据库/数据目录；`data/.instance.lock` 仍保护单实例。
  - 便携桌面的 Tauri/WebKit/WebView2 状态通过运行时 `AppDirectoriesOverride` 写入 `aqb-data/desktop/{webview,config,cache,logs}`，不映射广泛的 `data` 目录到含 `secrets/` 的根；显式 `AQB_NEXT_DATA_DIR` 时不启用该便携覆盖。
- **引擎解析**（`crates/aqb-infrastructure/src/engines.rs`）：
  - `AQB_NEXT_TESSERACT_CMD`/`AQB_NEXT_POPPLER_DIR`/`AQB_NEXT_OCR_LANGUAGES`（非空生效） > `<exe_dir>/engines/tesseract(.exe)` 与 `engines/poppler/` > 系统默认。
  - `bootstrap` 使用解析结果；DOCX/PPTX/XLSX 仍为 Rust 内置解析，仅 PDF/图片 OCR 依赖 Poppler/Tesseract。
- **版本 1.0.0**：Cargo workspace、root/web/desktop `package.json`、`tauri.conf.json`、`AppInfo`/`/health`/`/info`、OpenAPI `info.version`、Web mock/test 断言统一更新。
- **Linux 构建**：`release/build-linux-portable.sh` 清理旧 stage、构建 Web + release server + Tauri release no-bundle、组装并打包；包含 `docs/`、`licenses/`、`web/`、启动脚本、`portable.flag`、`README.txt`；打包前拒绝 `aqb-data/`/`secrets/` 残留。
- **Linux 验证**：`release/verify-portable.sh` 解包到临时目录，校验 SHA256SUMS，运行 `release/portable_smoke.py`、桌面 Xvfb 启动/截图/优雅退出、SQLite 完整性与外键；检查平台 XDG 无 `com.aqb.next`、便携 `webview/` 存在、默认数据根隔离。结果见 §6。
- **文档**：新增 `docs/OFFLINE.md`、`DEPLOYMENT.md`、`USER_GUIDE.md`、`SECURITY.md`、`BACKUP_RESTORE.md`；更新 UI 阶段标签/仪表盘与版本显示；截图 `phase7-desktop-portable.png`、`phase7-desktop-settings.png`。

### 2.2 Task 14：Windows 便携脚本、CI、发布文档与许可证

- `release/build-windows-portable.ps1`：Windows 上构建 Web/server/desktop，组装 `AQB Next.exe`、`aqb-server.exe`、`web/`、`run-desktop.cmd`/`run-server.cmd`、`portable.flag`、`docs/`、`licenses/`、`README.txt`，生成 zip 与 `SHA256SUMS`；校验 `-Version` 与 workspace/tauri 版本一致；支持可选 `-EnginesDir`/`AQB_WINDOWS_ENGINES_DIR`（需含 `tesseract.exe` 与 `poppler/`），未提供时警告并写入 `engines/README.txt`，不宣称离线 OCR。
- `.github/workflows/release-portable.yml`：`workflow_dispatch` 与 `v*` 标签触发；`linux` job 构建并 `verify-portable.sh`、上传 tar.gz/checksum/截图；`windows` job 运行 `phase7_portable` 测试、构建 zip、展开检查条目与 SHA256 并上传 artifact。不生成安装器/不发布 Release。
- `docs/RELEASE.md`：产物、布局、构建/CI、数据根/升级、Linux 运行时依赖（glibc ≥ 2.34、WebKitGTK 4.1/GTK3/libsoup3/JavaScriptCoreGTK 4.1）、Windows WebView2/VC++、引擎边界、许可证与发布检查清单。
- `release/licenses/`：项目许可证状态说明（仓库无顶层 LICENSE）、Apache-2.0/GPL-2/GPL-3 文本、Tesseract/Poppler copyright、由 Cargo/pnpm 元数据生成的 `rust-dependencies.txt`/`web-dependencies.txt` 清单（共 561/440 条）。
- Task 15 同步更新 `NEXT_README.md`、`PHASE_6_7_DESIGN.md` 状态及 Phase 6 报告历史说明。

### 2.3 Task 15：最终验证、审查与收尾

- 全量门禁通过（§6）。Linux 便携包最终 SHA-256/大小见 §7。独立 fresh reviewer 审查整分支，所有修复已提交（`8ee78e9`）；最终复查未发现功能性阻断（报告补齐后签收）。
- 修复审查发现：便携桌面 WebView 数据外泄到平台目录（改用 Tauri 运行时 `AppDirectoriesOverride`；验证平台 XDG 无写入）、LAN Token 便携路径文档、构建 stage 未清理、AppDirectoryOverride 过宽（移除 `data` 映射）、Linux 运行时依赖/glibc 未文档化、Windows `-Version` 校验、Office 依赖描述、空 `AQB_NEXT_DATA_DIR`、许可证清单增强、README 阶段文案、包布局文档等。

---

## 3. 新增文件

- 便携运行：`crates/aqb-infrastructure/src/portable.rs`、`crates/aqb-infrastructure/src/engines.rs`、`crates/aqb-infrastructure/tests/phase7_portable.rs`。
- 构建/验证：`release/build-linux-portable.sh`、`release/verify-portable.sh`、`release/portable_smoke.py`、`release/run-server.sh`、`release/run-desktop.sh`、`release/build-windows-portable.ps1`、`release/run-server.cmd`、`release/run-desktop.cmd`。
- CI：`.github/workflows/release-portable.yml`。
- 文档：`docs/OFFLINE.md`、`docs/DEPLOYMENT.md`、`docs/USER_GUIDE.md`、`docs/SECURITY.md`、`docs/BACKUP_RESTORE.md`、`docs/RELEASE.md`、`docs/PHASE_7_REPORT.md`。
- 许可证：`release/licenses/README.md`、`Apache-2.0.txt`、`GPL-2.txt`、`GPL-3.txt`、`tesseract-copyright.txt`、`poppler-copyright.txt`、`rust-dependencies.txt`、`web-dependencies.txt`。
- 截图：`docs/screenshots/phase7-desktop-portable.png`、`phase7-desktop-settings.png`。

## 4. 修改文件

- `apps/desktop/src-tauri/src/lib.rs`：便携桌面根与 Tauri WebView/App 目录覆盖。
- `crates/aqb-infrastructure/src/{lib,bootstrap}.rs`：ServerConfig/便携数据根默认、引擎解析接线。
- `Cargo.toml`、`Cargo.lock`、`package.json`、`apps/web/package.json`、`apps/desktop/package.json`、`apps/desktop/src-tauri/tauri.conf.json`：版本 1.0.0。
- `docs/openapi-next.json`：版本 1.0.0（后续重新生成）。
- Web：`apps/web/src/{app,components/layout,features/dashboard,features/settings,lib,test}` 中版本断言、mock、路由测试与阶段标签/仪表盘文案。
- 文档/README：`NEXT_README.md`、`docs/PHASE_6_7_DESIGN.md`、`docs/PHASE_6_REPORT.md` 历史说明、`docs/{DEPLOYMENT,OFFLINE,RELEASE,USER_GUIDE}.md`、`.gitignore`（忽略根 `dist/`）。
- `release/{build-linux-portable.sh,build-windows-portable.ps1,verify-portable.sh}`：审查修复。

## 5. 核心架构变化

- **便携模式**：单一 `resolve_data_root` 纯函数统一显式/env/flag/default 优先级；桌面初始数据根与 Tauri WebView 目录覆盖分离，避免把含 `secrets/` 的宽目录映射给 WebView 权限范围。
- **引擎解析**：注入式环境查找 + 可执行目录约定，测试覆盖 env > bundled > default；不依赖网络/不伪造缺失引擎。
- **发布流水线**：Linux 原生脚本实际构建产出可复现 tar.gz/SHA256；Windows 脚本/CI 与 Linux 共享 1.0.0 版本、便携布局与文档，但 Windows 运行时明确未实测。
- **可验证隔离**：`verify-portable.py`/`sh` 同时验证便携服务器/桌面根、默认根不受便携删除影响、WebView 平台目录无泄漏、恢复重启与数据库完整性；最终归档拒绝本地 `aqb-data/secrets`。

## 6. 执行的测试与验证

### 6.1 全量门禁（最终）

```bash
cargo fmt --all -- --check
CARGO_NET_OFFLINE=true cargo clippy --workspace --all-targets --offline -- -D warnings
CARGO_NET_OFFLINE=true cargo test --workspace --offline
pnpm --dir apps/web lint
pnpm --dir apps/web typecheck
pnpm --dir apps/web test
pnpm --dir apps/web run openapi:check
pnpm --dir apps/web build
```

结果：Rust **362 passed / 0 failed / 0 ignored**（80 blocks）；Web **194 passed / 32 files**；其余全部通过。`cargo test --workspace` 在最终修复后重新运行通过。

### 6.2 Linux 便携构建

```bash
CARGO_NET_OFFLINE=true ./release/build-linux-portable.sh
```

最终产物：`dist/aqb-next-linux-x86_64.tar.gz`，大小 **29,016,475 bytes**（约 28 MiB），SHA-256 **`526dc0bbcd42a4907e0882e4546cd3ab2b9075c09f8779155f728fb6d346e18b`**；`dist/SHA256SUMS` 同步生成并经 `verify-portable.sh` 校验通过。归档检查无 `aqb-data/`、`secrets/`、`master.key`，`web/` 仅当前构建资源（无旧 hash 残留）；包含 `aqb-desktop`、`aqb-server`、`web/`、`run-*.sh`、`portable.flag`、`docs/`、`licenses/`、`README.txt`。

### 6.3 Linux 便携实测（`release/verify-portable.sh`）

在临时目录解包并执行，全部通过：

1. `sha256sum -c SHA256SUMS`。
2. 便携模式服务器核心流程：health/info 版本 1.0.0、题库创建、异步导入 2 题、练习创建/保存/提交（客观题规则评分）、错题、复习摘要、统计 overview、设置版本更新、备份创建。
3. 备份后修改设置/创建题库 → 恢复准备自动优雅退出 → 重启完成恢复；断言 `restore_phase=completed`、设置回溯 25、题库仅 Portable Bank、题目 2、统计 answer_count=2。
4. 便携根位于包内 `aqb-data/server/data/aqb.db`；平台 XDG 默认目录未生成服务器数据；SQLite `integrity_check=ok`、`foreign_key_check=[]`。
5. 默认模式（无 `portable.flag` 的二进制副本）使用 `XDG_DATA_HOME/aqb-next`；删除二进制/便携目录后默认数据库仍在。
6. 桌面便携模式：Xvfb + openbox + D-Bus 隔离 `XDG_DATA_HOME/CACHE/CONFIG`，窗口出现在便携包，截图 `docs/screenshots/phase7-desktop-portable.png`/`phase7-desktop-settings.png`；关闭窗口后进程退出；桌面 DB 位于包内 `aqb-data/desktop/data/aqb.db`，平台 XDG 下无 `com.aqb.next`；便携 `webview/` 存在；SQLite 完整性/外键通过。

### 6.4 Windows/脚本/CI 静态验证

- `bash -n` 校验所有 shell 脚本；`python3 -m py_compile release/portable_smoke.py` 通过；Python `yaml.safe_load` 解析 `.github/workflows/release-portable.yml` 并确认 linux/windows job 与关键命令；PowerShell 脚本做 here-string/关键条目/版本校验静态检查。
- **本机没有 `pwsh`（PowerShell）且不是 Windows**：`build-windows-portable.ps1` 未实际执行，Windows GUI/WebView/引擎/zip 未在本机实测；CI workflow 亦未在本会话实际运行。报告中不宣称 Windows 通过；CI 配置会在 `windows-latest` 构建 zip 并检查条目/SHA256。
- Linux workflow 对应命令与 `verify-portable.sh` 已在本机等价执行通过。

### 6.5 独立整分支审查

fresh reviewer 审查 `main..HEAD`（含未提交修复）并复跑门禁、`verify-portable.sh`、checksum、归档内容与旧目录未改检查：

- **Critical C1**：`docs/PHASE_7_REPORT.md` 缺失导致文档死链（本报告落盘并提交后消除）。
- **Preliminary/Review fixes**：
  - 便携桌面 WebView/WebKit 数据原本写入平台 `$XDG_DATA_HOME/com.aqb.next`；改用 Tauri 运行时 `AppDirectoriesOverride` 将 local_data/config/cache/log 限定到便携 root 子目录（`data` 不映射到含 secrets 的根），并强化 verify 断言；Linux 复测通过。
  - 包 README/DEPLOYMENT 的 LAN Token 路径由 `./secrets/lan.token` 修正为 `./aqb-data/server/secrets/lan.token`。
  - 构建脚本先 `rm -rf` 旧 stage，并在打包前拒绝 `aqb-data/`/`secrets/` 残留；归档验证干净。
  - 增补 Linux 运行时依赖/glibc ≥ 2.34 说明、Office 解析依赖纠正、空 `AQB_NEXT_DATA_DIR` 边界、Windows `-Version` 校验、README 阶段文案、包布局文档、许可证依赖清单。
  - `verify-portable.sh` 使用隔离的 XDG 检查且不再有无效断言；固定 `DISPLAY=:97`/`pkill` 与写入受控截图的运行注意点已记录于已知问题。
- 最终复查结论：代码与 Linux 产物层面无功能性阻断；报告落盘并提交修复即可签收；Windows 未实机验证边界已如实记录。旧 `backend/frontend/desktop/packaging/scripts`、旧 README/旧 docs 未被修改。

---

## 7. 测试结果

| 范围 | 命令/对象 | 结果 |
| --- | --- | --- |
| Rust 格式/lint | `cargo fmt --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings` | 通过 |
| Rust 全量测试 | `cargo test --workspace --offline` | **362 passed / 0 failed** |
| Web | lint / typecheck / test / build | 通过；**194 passed / 32 files** |
| OpenAPI/TS | `pnpm --dir apps/web run openapi:check` | 通过（版本 1.0.0） |
| Linux 便携构建 | `release/build-linux-portable.sh` | 通过；archive 29,016,475 bytes；SHA-256 `526dc0bbcd42a4907e0882e4546cd3ab2b9075c09f8779155f728fb6d346e18b` |
| Linux 便携验证 | `release/verify-portable.sh` | 通过（核心流程/恢复重启/默认根隔离/桌面 Xvfb/截图/优雅退出/SQLite） |
| Windows 脚本/CI | PowerShell 静态检查、YAML 解析、bash/python 检查 | 脚本语法/结构检查通过；**未在 Windows 实机运行，pwsh 本机不可用** |
| 独立审查 | fresh reviewer（`main..HEAD`） | 完成；Functional blockers 已修复；Windows 边界透明；报告补齐后签收 |

最终归档完整 SHA-256：`526dc0bbcd42a4907e0882e4546cd3ab2b9075c09f8779155f728fb6d346e18b`。

## 8. 未完成任务

计划内 Task 13–15 全部完成。未包含且有意的后续工作：

- Windows 真实机器/CI 运行验证（GUI/WebView2、便携数据重定向、可选引擎、OCR 实测）。
- 若对外公开发布：项目所有者确定项目许可证并生成完整第三方许可证正文/NOTICE；签署/公证、自动更新、安装器等明确非目标。
- 真实外部 AI 服务凭据验收（本地假服务/离线核心验证已完成）。

## 9. 已知问题

1. **Windows 未实测**：本机为 Linux，无 `pwsh`；Windows 构建脚本/CI 仅静态检查与工作流定义，未生成或运行 Windows 二进制/WebView2/引擎；CI 会构建并校验 zip 条目/SHA，但不启动 GUI。Windows 便携 WebView 数据重定向使用与 Linux 相同的 Tauri 覆盖代码路径，未实机验证。
2. **许可证**：仓库无顶层 LICENSE；项目代码默认保留权利，尚无完整第三方许可证正文/最终 NOTICE。`release/licenses/` 已提供 Apache/GPL 文本、Tesseract/Poppler copyright 与 Rust/Web 依赖清单（561/440 条）；对外分发前需由所有者补充项目许可证与完整依赖许可证文本。
3. **Linux 运行依赖**：便携包不复制系统库；桌面需要 glibc ≥ 2.34、WebKitGTK 4.1、GTK3、libsoup3、JavaScriptCoreGTK 4.1 等，旧发行版需目标机器验证；Poppler/Tesseract 为可选外部依赖，不随包提供。Windows 需 WebView2/VC++，引擎默认不捆绑（可选 `-EnginesDir`）。
4. **无安装器/签名/自动更新/macOS**：符合用户确认的范围；发布物是便携 tar.gz/zip。
5. **备份/恢复与安全限制延续 Phase 6**：归档未加密、恢复重启式（server 自动关闭/桌面需重启）、运行中任务协作取消、pending 导入取消清理依赖启动对账、LAN 静态 Token 无配对码/TLS；详见 `docs/SECURITY.md`、`docs/BACKUP_RESTORE.md` 与 `docs/PHASE_6_REPORT.md` 第 9 节。
6. **验证脚本产物**：`verify-portable.sh` 会写 `docs/screenshots/phase7-*.png`（设置页缓存时间使截图非逐字节确定），并假定 DISPLAY `:97` 空闲、使用 `pkill -x aqb-desktop` 清理；开发机并发运行桌面或占用 DISPLAY 时需先处理。CI/无头环境使用独立 Xvfb 更安全。
7. **Phase 6 历史截图**：`phase6-*.png` 保留 Phase 6 完成时版本/阶段标签（0.1.0、Phase 4 侧栏），已在 `PHASE_6_REPORT.md` 标注历史快照；Phase 7 最新截图见 `phase7-*.png`。

## 10. 下一阶段/维护计划

- 当前 Phase 0–7 计划全部完成；保持 `phase-5-learning` 分支不自动 push/merge，等待用户确认。
- 对外正式分发前：在 Windows 机器/CI 实际运行 `build-windows-portable.ps1` 与桌面/引擎验证；选择项目许可证并补齐第三方许可证正文/NOTICE；在目标 Linux 发行版（glibc/WebKit 版本）复跑 `build-linux-portable.sh`、`verify-portable.sh`。
- 后续改动遵循：先全量门禁 + OpenAPI diff + Linux portable verify；更新 `docs/PHASE_7_REPORT.md`/`NEXT_README.md` 与已知限制；保留 Windows 未实测边界声明，不自动归档旧代码/旧文档。

AQB Windows 桌面版（开发预览）

1. 解压 AQB-Portable-Windows-x64.zip 的全部内容。
2. 双击 AQB.exe。首次启动会创建 %LOCALAPPDATA%\AQB。
3. 关闭桌面窗口即可停止 API 和 Worker。

数据目录：%LOCALAPPDATA%\AQB\data
日志目录：%LOCALAPPDATA%\AQB\logs

本桌面版只监听 127.0.0.1，不向局域网开放。请妥善保管 data\keys\master.key。
升级程序前建议先在 AQB 的备份页面创建备份。

正式发布前必须在干净的 Windows 10/11 x64 环境验证 OCR、中文语言包、文档解析、
AI 任务、备份恢复和升级保留数据。

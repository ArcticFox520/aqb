@echo off
setlocal
set "ROOT=%~dp0.."
if not exist "%ROOT%\.venv\Scripts\python.exe" (
    echo 未找到 .venv，请先按 README 安装依赖。
    exit /b 1
)
cd /d "%ROOT%\backend"
"%ROOT%\.venv\Scripts\python.exe" -m app.run %*
exit /b %ERRORLEVEL%

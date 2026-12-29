@echo off
setlocal
set "ROOT=%~dp0.."
if not exist "%ROOT%\.venv\Scripts\python.exe" (
    echo .venv not found. See README for installation.
    exit /b 1
)
cd /d "%ROOT%\backend"
"%ROOT%\.venv\Scripts\python.exe" -m alembic -c alembic.ini upgrade head
if errorlevel 1 exit /b %ERRORLEVEL%
set "AQB_AUTO_MIGRATE=false"
"%ROOT%\.venv\Scripts\python.exe" -m app.run %*
exit /b %ERRORLEVEL%

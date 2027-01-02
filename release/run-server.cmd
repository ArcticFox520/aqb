@echo off
setlocal
set "DIR=%~dp0"
"%DIR%aqb-server.exe" --web-dir "%DIR%web" %*

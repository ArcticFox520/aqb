# AQB Windows Desktop

- PySide6 + Qt WebEngine displays the existing frontend in a native window.
- The existing FastAPI supervisor still owns migrations and the Worker lifecycle.
- The desktop launcher forces the server to bind only to 127.0.0.1.
- User data is kept under %LOCALAPPDATA%\AQB\data, outside the install directory.
- PyInstaller builds an onedir bundle. The portable ZIP includes AQB.exe and its runtime files; Inno Setup builds the installer.
- Frozen child-process roles are dispatched by desktop/main.py using --aqb-server and --aqb-worker.

Build on Windows 10/11 x64 with Python 3.14:
```powershell
.desktopuild.ps1
choco install innosetup --yes
ISCC.exe packagingAQB.iss
```

Outputs: dist/AQB-Portable-Windows-x64.zip and dist/AQB-Setup-Windows-x64.exe.

This is an initial packaging scaffold. Validate on a clean Windows machine before production release.

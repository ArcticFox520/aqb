; AQB Windows installer
#define MyAppName "AQB 智能题库"
#define MyAppVersion "1.0.0"
#define MyAppPublisher "ArcticFox520"
#define MyAppExeName "AQB.exe"

[Setup]
AppId={{B1C8C79E-1B20-4B49-9C5E-6B89B8F9A0D1}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\AQB
DefaultGroupName=AQB
OutputDir=..\dist
OutputBaseFilename=AQB-Setup-Windows-x64
ArchitecturesInstallIn64BitMode=x64
ArchitecturesAllowed=x64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
UninstallDisplayIcon={app}\{#MyAppExeName}

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "附加快捷方式："; Flags: unchecked

[Files]
Source: "..\dist\AQB\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\AQB 智能题库"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\AQB 智能题库"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "启动 AQB 智能题库"; Flags: postinstall nowait skipifsilent

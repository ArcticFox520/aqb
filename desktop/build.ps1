$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
if (-not (Get-Command python -ErrorAction SilentlyContinue)) { throw "未找到 Python 3.14 x64。" }
$PythonVersion = python -c "import sys; print(f'{sys.version_info.major}.{sys.version_info.minor}')"
if ($PythonVersion -ne "3.14") { throw "项目要求 Python 3.14，检测到 $PythonVersion。" }
python -m pip install --upgrade pip
python -m pip install -r requirements.txt -r requirements-desktop.txt
python -m PyInstaller desktop/aqb.spec --clean --noconfirm
$Dist = Join-Path $Root "dist"
$Portable = Join-Path $Dist "AQB-Portable"
if (Test-Path $Portable) { Remove-Item $Portable -Recurse -Force }
New-Item -ItemType Directory -Path $Portable | Out-Null
Copy-Item (Join-Path $Dist "AQB\*") $Portable -Recurse -Force
Copy-Item (Join-Path $Root "desktop\README-Windows.txt") (Join-Path $Portable "使用说明.txt")
$Zip = Join-Path $Dist "AQB-Portable-Windows-x64.zip"
if (Test-Path $Zip) { Remove-Item $Zip -Force }
Compress-Archive -Path (Join-Path $Portable "*") -DestinationPath $Zip -CompressionLevel Optimal
Write-Host "便携版：$Zip"
Write-Host "启动程序：$(Join-Path $Portable 'AQB.exe')"

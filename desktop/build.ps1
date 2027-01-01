$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
if (-not (Get-Command python -ErrorAction SilentlyContinue)) { throw "未找到 Python 3.14 x64。" }
$PythonVersion = python -c "import sys; print(f'{sys.version_info.major}.{sys.version_info.minor}')"
if ($PythonVersion -ne "3.14") { throw "项目要求 Python 3.14，检测到 $PythonVersion。" }
python -m pip install --upgrade pip
if ($LASTEXITCODE -ne 0) { throw "pip upgrade failed with exit code $LASTEXITCODE." }
python -m pip install -r requirements.txt -r requirements-desktop.txt
if ($LASTEXITCODE -ne 0) { throw "Dependency installation failed with exit code $LASTEXITCODE." }
python -m PyInstaller desktop/aqb.spec --clean --noconfirm
if ($LASTEXITCODE -ne 0) { throw "PyInstaller failed with exit code $LASTEXITCODE." }
$Dist = Join-Path $Root "dist"
$Bundle = Join-Path $Dist "AQB"
if (-not (Test-Path (Join-Path $Bundle "AQB.exe"))) {
    throw "PyInstaller reported success but dist/AQB/AQB.exe was not created."
}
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

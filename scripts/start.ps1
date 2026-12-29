$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$python = Join-Path $root '.venv\Scripts\python.exe'
if (-not (Test-Path -LiteralPath $python)) {
    Write-Error "未找到 .venv，请先按 README 安装依赖。"
    exit 1
}
Push-Location (Join-Path $root 'backend')
try {
    & $python -m app.run @args
    exit $LASTEXITCODE
}
finally {
    Pop-Location
}

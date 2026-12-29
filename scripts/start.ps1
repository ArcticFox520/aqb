$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
$python = Join-Path $root '.venv\Scripts\python.exe'
if (-not (Test-Path -LiteralPath $python)) {
    Write-Error "未找到 .venv，请先按 README 安装依赖。"
    exit 1
}
Push-Location (Join-Path $root 'backend')
try {
    & $python -m alembic -c alembic.ini upgrade head 2>$null
    if ($LASTEXITCODE -ne 0) {
        Write-Host "数据库迁移失败，请检查配置后重试。"
        exit $LASTEXITCODE
    }
    $env:AQB_AUTO_MIGRATE = 'false'
    & $python -m app.run @args
    exit $LASTEXITCODE
}
finally {
    Pop-Location
}

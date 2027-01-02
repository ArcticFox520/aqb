param(
    [string]$Version = "",
    [switch]$SkipWebBuild,
    [string]$EnginesDir = ""
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $Root

if ([System.Environment]::OSVersion.Platform -ne [System.PlatformID]::Win32NT) {
    throw "build-windows-portable.ps1 must run on Windows (use release/build-linux-portable.sh on Linux)."
}

$versionLine = Select-String -Path (Join-Path $Root "Cargo.toml") -Pattern '^version = "([^"]+)"' | Select-Object -First 1
if (-not $versionLine) { throw "Unable to read workspace version from Cargo.toml" }
$workspaceVersion = $versionLine.Matches[0].Groups[1].Value
if (-not $Version) { $Version = $workspaceVersion }
if ($Version -ne $workspaceVersion) {
    throw "Version parameter ($Version) does not match workspace version ($workspaceVersion)"
}
$tauriConfig = Get-Content (Join-Path $Root "apps\desktop\src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json
if ($tauriConfig.version -ne $workspaceVersion) {
    throw "tauri.conf.json version ($($tauriConfig.version)) does not match workspace version ($workspaceVersion)"
}

foreach ($command in @("cargo", "pnpm")) {
    if (-not (Get-Command $command -ErrorAction SilentlyContinue)) {
        throw "Required command not found in PATH: $command"
    }
}

Write-Host "[portable] building Web assets ($Version)"
if (-not $SkipWebBuild) {
    pnpm --dir apps/web build
    if ($LASTEXITCODE -ne 0) { throw "Web build failed with exit code $LASTEXITCODE" }
}

Write-Host "[portable] building server release"
cargo build --release -p aqb-server --locked
if ($LASTEXITCODE -ne 0) { throw "Server release build failed with exit code $LASTEXITCODE" }

Write-Host "[portable] building desktop release (no bundle)"
pnpm --dir apps/desktop exec tauri build --no-bundle
if ($LASTEXITCODE -ne 0) { throw "Desktop release build failed with exit code $LASTEXITCODE" }

$Dist = Join-Path $Root "dist"
$Name = "aqb-next-windows-x64"
$Stage = Join-Path $Dist $Name
$Archive = Join-Path $Dist "$Name.zip"
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
if (Test-Path $Stage) { Remove-Item $Stage -Recurse -Force }
if (Test-Path $Archive) { Remove-Item $Archive -Force }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null

$server = Join-Path $Root "target\release\aqb-server.exe"
$desktop = Join-Path $Root "target\release\aqb-desktop.exe"
if (-not (Test-Path $server)) { throw "Missing release server binary: $server" }
if (-not (Test-Path $desktop)) { throw "Missing release desktop binary: $desktop" }
Copy-Item $server (Join-Path $Stage "aqb-server.exe") -Force
Copy-Item $desktop (Join-Path $Stage "AQB Next.exe") -Force
Copy-Item (Join-Path $Root "release\run-server.cmd") (Join-Path $Stage "run-server.cmd") -Force
Copy-Item (Join-Path $Root "release\run-desktop.cmd") (Join-Path $Stage "run-desktop.cmd") -Force

$webDist = Join-Path $Root "apps\web\dist"
if (-not (Test-Path (Join-Path $webDist "index.html"))) {
    throw "Missing built Web assets under apps/web/dist"
}
Copy-Item $webDist (Join-Path $Stage "web") -Recurse -Force

New-Item -ItemType Directory -Force -Path (Join-Path $Stage "docs") | Out-Null
foreach ($document in @("OFFLINE.md", "DEPLOYMENT.md", "USER_GUIDE.md", "SECURITY.md", "BACKUP_RESTORE.md", "RELEASE.md")) {
    $source = Join-Path $Root "docs\$document"
    if (Test-Path $source) {
        Copy-Item $source (Join-Path $Stage "docs\$document") -Force
    }
}
$licenses = Join-Path $Root "release\licenses"
if (Test-Path $licenses) {
    Copy-Item $licenses (Join-Path $Stage "licenses") -Recurse -Force
}

# Optional pre-staged Windows engines: engines/tesseract.exe (+ tessdata) and engines/poppler/.
$enginesSource = $EnginesDir
if (-not $enginesSource) { $enginesSource = $env:AQB_WINDOWS_ENGINES_DIR }
$enginesTarget = Join-Path $Stage "engines"
New-Item -ItemType Directory -Force -Path $enginesTarget | Out-Null
if ($enginesSource -and (Test-Path $enginesSource)) {
    $tesseract = Join-Path $enginesSource "tesseract.exe"
    $poppler = Join-Path $enginesSource "poppler"
    if (-not (Test-Path $tesseract) -or -not (Test-Path $poppler)) {
        throw "EnginesDir must contain tesseract.exe and poppler/ (got: $enginesSource)"
    }
    Copy-Item $tesseract (Join-Path $enginesTarget "tesseract.exe") -Force
    $tessdata = Join-Path $enginesSource "tessdata"
    if (Test-Path $tessdata) {
        Copy-Item $tessdata (Join-Path $enginesTarget "tessdata") -Recurse -Force
    }
    Copy-Item $poppler (Join-Path $enginesTarget "poppler") -Recurse -Force
    Write-Host "[portable] bundled Windows engines from $enginesSource"
} else {
    Write-Warning "No Windows engines supplied (use -EnginesDir or AQB_WINDOWS_ENGINES_DIR). The package will rely on external tesseract/poppler or report them unavailable."
    @"
Windows engines were not bundled with this package.
Place tesseract.exe (+ tessdata\) at .\engines\tesseract.exe and Poppler at
.\engines\poppler\, or install them on PATH and set
AQB_NEXT_TESSERACT_CMD / AQB_NEXT_POPPLER_DIR.
See docs\OFFLINE.md. No offline OCR claim is made when engines are missing.
"@ | Set-Content -Encoding UTF8 (Join-Path $enginesTarget "README.txt")
}

New-Item -ItemType File -Force -Path (Join-Path $Stage "portable.flag") | Out-Null

@"
AQB Next $Version — Windows portable (x64)

Quick start:
  run-desktop.cmd          # Tauri desktop; data in .\aqb-data\desktop
  run-server.cmd           # HTTP server + .\web; data in .\aqb-data\server
  run-server.cmd --lan     # LAN mode; read .\aqb-data\server\secrets\lan.token

Requirements:
  - WebView2 Runtime (Evergreen) for the desktop WebView.
  - Microsoft Visual C++ Redistributable (x64) for native binaries.
  - OCR/PDF: Poppler and Tesseract are not bundled by default; install them
    on PATH or place engines\tesseract.exe and engines\poppler\ as described
    in docs\OFFLINE.md. The capability page reports missing engines honestly.

Portable mode is enabled by portable.flag. Remove it to use the platform user
data directory (Windows: %APPDATA%\aqb-next for server and
%APPDATA%\com.aqb.next for desktop). AQB_NEXT_DATA_DIR overrides both.

This package is a portable directory, not an installer. Windows artifacts are
built by CI and are not tested on the Linux development machine. macOS is not
included.
"@ | Set-Content -Encoding UTF8 (Join-Path $Stage "README.txt")

Write-Host "[portable] creating archive $Archive"
Compress-Archive -Path $Stage -DestinationPath $Archive -CompressionLevel Optimal -Force
$hash = (Get-FileHash -Algorithm SHA256 -Path $Archive).Hash.ToLowerInvariant()
"$hash  $Name.zip" | Set-Content -Encoding ASCII (Join-Path $Dist "SHA256SUMS")
Write-Host "[portable] archive: $Archive"
Write-Host "[portable] checksum: $hash  $Name.zip"
Get-Item $Archive | Format-List FullName, Length

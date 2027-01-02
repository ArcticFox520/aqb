#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
ARCH="$(uname -m)"
NAME="aqb-next-linux-${ARCH}"
DIST="$ROOT/dist"
STAGE="$DIST/$NAME"
ARCHIVE="$DIST/$NAME.tar.gz"

[ -n "$VERSION" ] || { echo "unable to read workspace version" >&2; exit 1; }

echo "[portable] building Web assets (${VERSION})"
pnpm --dir apps/web build

echo "[portable] building server release"
cargo build --release -p aqb-server

echo "[portable] building desktop release (no bundle)"
pnpm --dir apps/desktop exec tauri build --no-bundle

rm -rf "$STAGE"
mkdir -p "$STAGE/web" "$STAGE/licenses" "$STAGE/docs"
cp target/release/aqb-server "$STAGE/aqb-server"
cp target/release/aqb-desktop "$STAGE/aqb-desktop"
cp -R apps/web/dist/. "$STAGE/web/"
cp release/run-server.sh release/run-desktop.sh "$STAGE/"
cp release/licenses/* "$STAGE/licenses/" 2>/dev/null || true
for document in OFFLINE.md DEPLOYMENT.md USER_GUIDE.md SECURITY.md BACKUP_RESTORE.md RELEASE.md; do
  if [ -f "docs/$document" ]; then
    cp "docs/$document" "$STAGE/docs/$document"
  fi
done
touch "$STAGE/portable.flag"
chmod +x "$STAGE/aqb-server" "$STAGE/aqb-desktop" "$STAGE/run-server.sh" "$STAGE/run-desktop.sh"

cat > "$STAGE/README.txt" <<EOF
AQB Next ${VERSION} — Linux portable (${ARCH})

Quick start:
  ./run-desktop.sh          # Tauri desktop; data stays in ./aqb-data/desktop
  ./run-server.sh           # HTTP server + bundled web/; data in ./aqb-data/server
  ./run-server.sh --lan     # LAN mode: read ./aqb-data/server/secrets/lan.token

Portable mode is enabled by ./portable.flag. Remove that file to use the
platform user data directory (Linux: \$XDG_DATA_HOME/aqb-next for server,
\$XDG_DATA_HOME/com.aqb.next for desktop). AQB_NEXT_DATA_DIR overrides both,
and --data-dir overrides the server root.

Linux runtime requirements (not bundled): glibc >= 2.34, WebKitGTK 4.1, GTK3,
libsoup3 and JavaScriptCoreGTK 4.1 for the desktop (tested in this workspace
Linux); the server only needs glibc and basic runtime libraries. Other distros,
especially older glibc, must be validated on the target machine.

Native engines: install poppler-utils, tesseract-ocr and language packs, or
place bundled engines under ./engines/ (tesseract + poppler/) and override with
AQB_NEXT_TESSERACT_CMD / AQB_NEXT_POPPLER_DIR. DOCX/PPTX/XLSX use built-in Rust
parsers; only PDF/images need Poppler/Tesseract. Core study/backup features work
offline without network. Package docs are under ./docs/ (OFFLINE.md,
DEPLOYMENT.md, USER_GUIDE.md, SECURITY.md, BACKUP_RESTORE.md, RELEASE.md).

No installer is produced; this package is a portable directory. macOS is not
included. Windows portable packages are built by CI (not tested on Linux).
EOF

if [ -e "$STAGE/aqb-data" ] || [ -e "$STAGE/secrets" ]; then
  echo "refusing to package local data from $STAGE (remove aqb-data/secrets first)" >&2
  exit 1
fi
rm -f "$ARCHIVE" "$DIST/SHA256SUMS"
tar -C "$DIST" -czf "$ARCHIVE" "$NAME"
(
  cd "$DIST"
  sha256sum "$NAME.tar.gz" > SHA256SUMS
)

echo "[portable] archive: $ARCHIVE"
echo "[portable] checksum: $(cat "$DIST/SHA256SUMS")"
ls -lh "$ARCHIVE"

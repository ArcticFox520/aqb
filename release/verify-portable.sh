#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARBALL="${1:-$ROOT/dist/aqb-next-linux-x86_64.tar.gz}"
[ -f "$TARBALL" ] || { echo "missing portable archive: $TARBALL" >&2; exit 1; }

CHECKSUMS="$(dirname "$TARBALL")/SHA256SUMS"
if [ -f "$CHECKSUMS" ]; then
  (cd "$(dirname "$TARBALL")" && sha256sum -c SHA256SUMS)
fi

WORK="$(mktemp -d /tmp/aqb-portable-verify.XXXXXX)"
cleanup() {
  pkill -x aqb-desktop 2>/dev/null || true
  pkill -f "$WORK/.*/aqb-server" 2>/dev/null || true
  if [ "${KEEP_WORK:-0}" != "1" ]; then
    rm -rf "$WORK"
  fi
}
trap cleanup EXIT

tar -xzf "$TARBALL" -C "$WORK"
PKG="$(find "$WORK" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
[ -n "$PKG" ] || { echo "archive did not contain a top-level directory" >&2; exit 1; }
for expected in aqb-server aqb-desktop web/index.html portable.flag run-server.sh run-desktop.sh docs/OFFLINE.md docs/RELEASE.md licenses/README.md; do
  [ -e "$PKG/$expected" ] || { echo "missing package entry: $expected" >&2; exit 1; }
done
echo "[verify] package: $PKG"

python3 "$ROOT/release/portable_smoke.py" --pkg "$PKG" --work "$WORK"

# Desktop portable-mode launch, screenshot and graceful exit.
SCREENSHOT_DIR="$ROOT/docs/screenshots"
mkdir -p "$SCREENSHOT_DIR"
DISPLAY_NUM=":97"
XDG_DATA_HOME="$WORK/xdg-desktop"
XDG_CACHE_HOME="$WORK/xdg-desktop-cache"
XDG_CONFIG_HOME="$WORK/xdg-desktop-config"
export XDG_DATA_HOME XDG_CACHE_HOME XDG_CONFIG_HOME
pkill -x aqb-desktop 2>/dev/null || true
sleep 1
Xvfb "$DISPLAY_NUM" -screen 0 1600x1200x24 -nolisten tcp >"$WORK/xvfb.log" 2>&1 &
XVFB=$!
sleep 1
DISPLAY="$DISPLAY_NUM" openbox --sm-disable >"$WORK/openbox.log" 2>&1 &
OB=$!
sleep 1
(
  dbus-run-session -- bash -c "
    export DISPLAY=$DISPLAY_NUM
    export XDG_DATA_HOME=$XDG_DATA_HOME
    export XDG_CACHE_HOME=$XDG_CACHE_HOME
    export XDG_CONFIG_HOME=$XDG_CONFIG_HOME
    export GDK_BACKEND=x11
    unset WAYLAND_DISPLAY
    exec '$PKG/run-desktop.sh'
  "
) >"$WORK/desktop.log" 2>&1 &
sleep 10
WID="$(DISPLAY="$DISPLAY_NUM" xdotool search --onlyvisible --name 'AQB Next' | head -n 1 || true)"
if [ -z "$WID" ]; then
  cat "$WORK/desktop.log" >&2
  kill "$OB" "$XVFB" 2>/dev/null || true
  echo "desktop window did not appear" >&2
  exit 1
fi
DISPLAY="$DISPLAY_NUM" xdotool windowsize "$WID" 1440 1120
DISPLAY="$DISPLAY_NUM" xdotool windowmove "$WID" 0 0
sleep 2
DISPLAY="$DISPLAY_NUM" import -window "$WID" "$SCREENSHOT_DIR/phase7-desktop-portable.png"
DISPLAY="$DISPLAY_NUM" xdotool mousemove --window "$WID" 80 883
sleep 0.4
DISPLAY="$DISPLAY_NUM" xdotool click 1
sleep 2
DISPLAY="$DISPLAY_NUM" import -window "$WID" "$SCREENSHOT_DIR/phase7-desktop-settings.png"
DISPLAY="$DISPLAY_NUM" xdotool windowclose "$WID"
for _ in $(seq 1 100); do
  pgrep -x aqb-desktop >/dev/null || break
  sleep 0.2
done
if pgrep -x aqb-desktop >/dev/null; then
  echo "desktop did not exit cleanly" >&2
  exit 1
fi
kill "$OB" "$XVFB" 2>/dev/null || true
wait "$OB" 2>/dev/null || true
wait "$XVFB" 2>/dev/null || true

DESKTOP_DB="$PKG/aqb-data/desktop/data/aqb.db"
[ -f "$DESKTOP_DB" ] || { echo "portable desktop DB was not created" >&2; exit 1; }
for platform_dir in "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_CONFIG_HOME"; do
  if [ -e "$platform_dir/com.aqb.next" ]; then
    echo "portable desktop wrote WebView/app data under platform dir: $platform_dir/com.aqb.next" >&2
    exit 1
  fi
done
[ -d "$PKG/aqb-data/desktop/webview" ] || {
  echo "portable desktop WebView data directory was not created under aqb-data/desktop/webview" >&2
  exit 1
}
python3 - "$DESKTOP_DB" <<'PY'
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
assert con.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
assert con.execute("PRAGMA foreign_key_check").fetchall() == []
con.close()
PY
[ -s "$SCREENSHOT_DIR/phase7-desktop-portable.png" ]
[ -s "$SCREENSHOT_DIR/phase7-desktop-settings.png" ]
echo "[verify] desktop portable screenshot: $SCREENSHOT_DIR/phase7-desktop-portable.png"
echo "[verify] desktop settings screenshot: $SCREENSHOT_DIR/phase7-desktop-settings.png"
echo "[verify] portable verification complete"

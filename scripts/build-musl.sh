#!/usr/bin/env bash
# Build a musl-linked qbank binary for Linux amd64/arm64.
#
# Usage:
#   ./scripts/build-musl.sh [amd64|arm64]
#
# Environment:
#   CC               compiler (default: musl-gcc; in Alpine simply cc/gcc)
#   OPENSSL_PREFIX   prefix with musl-built OpenSSL (include/, lib/ or lib64/)
#   STATIC=0         build a dynamically linked musl binary (deps: libssl, libcrypto)
#
# The SQLite amalgamation is compiled from vendor/ so no sqlite dev package is
# required.
set -euo pipefail
cd "$(dirname "$0")/.."

TARGET="${1:-$(uname -m)}"
case "$TARGET" in
  x86_64|amd64)  OUT_ARCH=amd64 ;;
  aarch64|arm64) OUT_ARCH=arm64 ;;
  *) echo "unsupported architecture: $TARGET" >&2; exit 2 ;;
esac

CC="${CC:-musl-gcc}"
STATIC="${STATIC:-1}"
CFLAGS="-O2 -std=c11 -D_GNU_SOURCE -pthread -Iinclude -Ivendor"
LIBS="-lssl -lcrypto -pthread -lm -ldl"

if [ -n "${OPENSSL_PREFIX:-}" ]; then
  CFLAGS="$CFLAGS -I$OPENSSL_PREFIX/include"
  LIBS="-L$OPENSSL_PREFIX/lib -L$OPENSSL_PREFIX/lib64 $LIBS"
fi

mkdir -p build
OUT="build/qbank-linux-${OUT_ARCH}-musl"

if ! command -v "$CC" >/dev/null 2>&1; then
  echo "compiler not found: $CC" >&2
  exit 2
fi

build() {
  # shellcheck disable=SC2086
  "$CC" $CFLAGS $1 -o "$OUT" src/*.c vendor/sqlite3.c $LIBS
}

if [ "$STATIC" = "1" ]; then
  echo "building static musl binary for ${OUT_ARCH}..."
  if ! build "-static"; then
    echo "static link failed, retrying dynamically linked build" >&2
    build ""
  fi
else
  echo "building dynamically linked musl binary for ${OUT_ARCH}..."
  build ""
fi

"$OUT" version
{
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$OUT" > "$OUT.sha256"
  else
    shasum -a 256 "$OUT" > "$OUT.sha256"
  fi
} 2>/dev/null || true
echo "artifact: $OUT"
ls -la "$OUT"
if command -v file >/dev/null 2>&1; then file "$OUT" || true; fi
if command -v ldd >/dev/null 2>&1; then
  echo "--- dynamic dependencies ---"
  ldd "$OUT" || true
fi

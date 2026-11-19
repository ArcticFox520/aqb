#!/usr/bin/env bash
# Build and run qbank locally for development.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p data
export QB_PORT="${QB_PORT:-8080}"
export QB_DATA_DIR="${QB_DATA_DIR:-$PWD/data}"
export QB_WEB_DIR="${QB_WEB_DIR:-$PWD/web}"
export QB_ADMIN_USER="${QB_ADMIN_USER:-admin}"
export QB_ADMIN_PASSWORD="${QB_ADMIN_PASSWORD:-admin12345}"
export QB_COOKIE_SECURE="${QB_COOKIE_SECURE:-0}"
export QB_AI_TIMEOUT="${QB_AI_TIMEOUT:-60}"
make -j"$(nproc 2>/dev/null || echo 2)"
echo "development server: http://127.0.0.1:${QB_PORT}"
exec ./build/qbank serve

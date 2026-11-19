#!/usr/bin/env bash
# Build once and run the API + concurrency test suites.
set -euo pipefail
cd "$(dirname "$0")/.."
make -j"$(nproc 2>/dev/null || echo 2)"
python3 tests/test_api.py
node tests/web_smoke.js
python3 tests/concurrency.py "${1:-8}" "${2:-40}"
python3 tests/restore_drill.py

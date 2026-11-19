#!/usr/bin/env bash
# Run the complete automated test suite.
set -euo pipefail
cd "$(dirname "$0")/.."
make -j"$(nproc 2>/dev/null || echo 2)"
python3 tests/test_api.py
python3 tests/concurrency.py "${1:-8}" "${2:-40}"
python3 tests/restore_drill.py

#!/usr/bin/env bash
# Build once and run the API + concurrency test suites.
set -euo pipefail
cd "$(dirname "$0")/.."
make -j"$(nproc 2>/dev/null || echo 2)"
python3 tests/test_api.py
python3 tests/concurrency.py "${1:-8}" "${2:-40}"

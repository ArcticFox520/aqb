#!/usr/bin/env bash
# Restore a qbank SQLite backup.
#
# Usage: ./scripts/restore.sh <backup.db> [data_dir]
#
# The service must be stopped before restoring (docker compose stop qbank).
set -euo pipefail
cd "$(dirname "$0")/.."
BACKUP="${1:?usage: $0 <backup.db> [data_dir]}"
DATA_DIR="${2:-${QB_DATA_DIR:-$PWD/data}}"
DB="$DATA_DIR/qbank.db"

[ -f "$BACKUP" ] || { echo "backup not found: $BACKUP" >&2; exit 1; }
head -c 16 "$BACKUP" | grep -q "SQLite format 3" || { echo "not a SQLite database" >&2; exit 1; }
if command -v sqlite3 >/dev/null 2>&1; then
  echo "integrity check..."
  sqlite3 "$BACKUP" "PRAGMA integrity_check;" | head -1
fi
echo "This will replace $DB (current database will be kept as qbank.db.bak)."
read -r -p "Continue? [y/N] " answer
case "$answer" in y|Y) ;; *) echo "aborted"; exit 1 ;; esac
mkdir -p "$DATA_DIR"
if [ -f "$DB" ]; then cp -p "$DB" "$DB.bak"; fi
cp -p "$BACKUP" "$DB"
rm -f "$DB-wal" "$DB-shm"
echo "restored $DB from $BACKUP"
echo "start the service and verify: /api/health, login, a practice submission"

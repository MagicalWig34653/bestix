#!/usr/bin/env bash
# Backup of the external database: scripts/backup-db.sh TARGET_DIRECTORY
# The data key (Swarm secret) is not part of it: keep your copy of it apart from the backups.
set -euo pipefail
. "$(dirname "$0")/db-common.sh"
[ $# -eq 1 ] || { echo "Aufruf: scripts/backup-db.sh ZIEL_VERZEICHNIS" >&2; exit 64; }
db_setup
umask 077
mkdir -p "$1"
trap 'rm -f "$1/bestix.sql.gz.part"' EXIT
db_container mariadb-dump -h "$DB_HOST" -P "$DB_PORT" -u "$DB_USER" --single-transaction "$DB_NAME" | gzip > "$1/bestix.sql.gz.part"
mv "$1/bestix.sql.gz.part" "$1/bestix.sql.gz"
echo "Sicherung: $1/bestix.sql.gz"

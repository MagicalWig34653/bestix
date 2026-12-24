#!/usr/bin/env bash
# Restore into a new, empty database: scripts/restore-db.sh BACKUP_DIRECTORY NEW_DATABASE
# The database must exist and be empty; an existing installation is never overwritten.
set -euo pipefail
. "$(dirname "$0")/db-common.sh"
[ $# -eq 2 ] || { echo "Aufruf: scripts/restore-db.sh BACKUP_VERZEICHNIS NEUE_LEERE_DATENBANK" >&2; exit 64; }
[ -f "$1/bestix.sql.gz" ] || { echo "$1/bestix.sql.gz fehlt." >&2; exit 1; }
[[ "$2" =~ ^[A-Za-z0-9_]+$ ]] || { echo "Datenbankname nur aus Buchstaben, Ziffern und _." >&2; exit 64; }
db_setup
[ "$2" != "$DB_NAME" ] || { echo "Ziel ist die produktive Datenbank $2; bitte eine neue, leere Datenbank angeben." >&2; exit 1; }
tables="$(db_container mariadb -h "$DB_HOST" -P "$DB_PORT" -u "$DB_USER" -N -e "select count(*) from information_schema.tables where table_schema='$2'")"
[ "$tables" = 0 ] || { echo "Datenbank $2 ist nicht leer ($tables Tabellen); nichts geändert." >&2; exit 1; }
gunzip -c "$1/bestix.sql.gz" | db_container mariadb -h "$DB_HOST" -P "$DB_PORT" -u "$DB_USER" "$2"
echo "Wiederhergestellt in $2. Zum Umschalten: deploy/swarm/settings.sh --set DB_NAME=$2, dann anwenden."

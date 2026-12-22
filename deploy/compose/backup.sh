#!/usr/bin/env bash
# Backs up the database to backups/ (readable by you only). Prints the path of the file.
set -euo pipefail
# shellcheck source=deploy/compose/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
need_docker
need_env
umask 077
mkdir -p "$ROOT/backups"
file="$ROOT/backups/bestix-$(date -u +%Y%m%dT%H%M%SZ).sql.gz"
trap 'rm -f "$file.part"' EXIT
# shellcheck disable=SC2016 # expands inside the container
compose exec -T db sh -c 'MYSQL_PWD="$MARIADB_ROOT_PASSWORD" mariadb-dump -uroot --single-transaction bestix' | gzip > "$file.part"
mv "$file.part" "$file"
echo "$file"

#!/usr/bin/env bash
# Spielt eine Sicherung zurück. Der jetzige Inhalt der Datenbank wird dabei ersetzt.
#   deploy/compose/restore.sh DATEI.sql.gz [--yes]
set -euo pipefail
# shellcheck source=deploy/compose/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
file="${1:?Aufruf: restore.sh DATEI.sql.gz [--yes]}"
[ -r "$file" ] || fail "$file nicht lesbar"
gzip -t "$file" || fail "$file ist beschädigt"
need_docker
need_env
if [ "${2:-}" != --yes ]; then
  read -r -p "Die Datenbank wird durch $file ersetzt. Zum Bestätigen ERSETZEN eingeben: " answer
  [ "$answer" = ERSETZEN ] || fail "abgebrochen, nichts geändert"
fi
# shellcheck disable=SC2016 # expands inside the container
sql() { compose exec -T db sh -c 'MYSQL_PWD="$MARIADB_ROOT_PASSWORD" exec mariadb -uroot "$@"' sh "$@"; }
compose stop app
sql -e 'DROP DATABASE bestix; CREATE DATABASE bestix'
gunzip -c "$file" | sql bestix
compose start app
wait_ready
step "zurückgespielt: $file"

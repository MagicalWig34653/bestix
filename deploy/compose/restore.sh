#!/usr/bin/env bash
# Restores a backup. The current content of the database is replaced; it is backed up first.
#   deploy/compose/restore.sh DATEI.sql.gz [--yes] [--no-backup]
# --no-backup: only when the current database is so broken that it cannot be saved.
set -euo pipefail
# shellcheck source=deploy/compose/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
usage="Aufruf: restore.sh DATEI.sql.gz [--yes] [--no-backup]"
file="${1:?$usage}"
shift
yes=0 backup=1
for option in "$@"; do
  case "$option" in
    --yes) yes=1 ;;
    --no-backup) backup=0 ;;
    *) fail "unbekannte Option $option. $usage" ;;
  esac
done
[ -r "$file" ] || fail "$file nicht lesbar"
gzip -t "$file" || fail "$file ist beschädigt"
need_docker
need_env
if [ "$yes" = 0 ]; then
  read -r -p "Die Datenbank wird durch $file ersetzt. Zum Bestätigen ERSETZEN eingeben: " answer
  [ "$answer" = ERSETZEN ] || fail "abgebrochen, nichts geändert"
fi
# shellcheck disable=SC2016 # expands inside the container
sql() { compose exec -T db sh -c 'MYSQL_PWD="$MARIADB_ROOT_PASSWORD" exec mariadb -uroot "$@"' sh "$@"; }
if [ "$backup" = 1 ]; then
  step "Jetzigen Stand sichern"
  "$ROOT/deploy/compose/backup.sh" \
    || fail "Sicherung nicht möglich, nichts geändert. Ist die Datenbank kaputt: mit --no-backup wiederholen."
fi
compose stop app
sql -e 'DROP DATABASE bestix; CREATE DATABASE bestix'
gunzip -c "$file" | sql bestix
compose start app
wait_ready
step "zurückgespielt: $file"

# shellcheck shell=bash
# Shared by scripts/backup-db.sh and scripts/restore-db.sh. Source this file, do not execute it.
# Uses the MariaDB client tools of a throwaway container; the database is reached with the values of .env.
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENV_FILE="${ENV_FILE:-$ROOT/.env}"
DB_IMAGE="${DB_IMAGE:-mariadb:11}"
db_value() { sed -n "s/^$1=//p" "$ENV_FILE" | tail -n 1 | tr -d "\"'\r"; }
db_setup() {
  [ -f "$ENV_FILE" ] || { echo "Env-Datei $ENV_FILE fehlt (zuerst deploy/swarm/setup.sh ausführen)." >&2; exit 1; }
  DB_HOST="$(db_value DB_HOST)"; DB_PORT="$(db_value DB_PORT)"; DB_NAME="$(db_value DB_NAME)"; DB_USER="$(db_value DB_USER)"
  DB_PORT="${DB_PORT:-3306}"; DB_NAME="${DB_NAME:-bestix}"; DB_USER="${DB_USER:-bestix}"
  if [ -z "${MYSQL_PWD:-}" ]; then
    [ -t 0 ] || { echo "MYSQL_PWD setzen (Passwort des Datenbankbenutzers)." >&2; exit 1; }
    printf 'Passwort von %s@%s (Eingabe wird nicht angezeigt): ' "$DB_USER" "$DB_HOST" >&2
    IFS= read -rs MYSQL_PWD; echo >&2
  fi
  export MYSQL_PWD
}
db_container() { # client command and its arguments
  docker run --rm -i ${DB_NETWORK:+--network "$DB_NETWORK"} -e MYSQL_PWD "$DB_IMAGE" "$@"
}

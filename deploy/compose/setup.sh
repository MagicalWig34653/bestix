#!/usr/bin/env bash
# Erstinstallation auf einem Server: legt .env (nur für Sie lesbar) mit erzeugten Datenbank-Passwörtern an,
# startet Bestix und MariaDB und legt die erste Person mit Zugang an. Eine vorhandene .env wird nie überschrieben.
#
# Aufruf: deploy/compose/setup.sh [Optionen]
#   --public-url URL          öffentliche Adresse, z. B. https://tickets.example.test
#   --port PORT               lokaler Port für den TLS-Proxy (Standard 8080)
#   --admin-email ADRESSE --admin-name NAME   erste Person mit Zugang
#   --tag TAG                 bestimmter Stand (kurzer Commit; Standard: neuester)
#   --yes                     nicht nachfragen (Pflichtangaben als Optionen)
set -euo pipefail
# shellcheck source=deploy/compose/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

PUBLIC_URL="" PORT="8080" EMAIL="" NAME="" TAG="" YES=0
while [ $# -gt 0 ]; do
  case "$1" in
    --yes) YES=1; shift; continue ;;
    -h|--help) sed -n '2,/^set -euo/{/^#/p;}' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    --public-url|--port|--admin-email|--admin-name|--tag) [ $# -ge 2 ] || fail "Wert fehlt für $1" ;;
    *) fail "unbekannte Option $1 (--help)" ;;
  esac
  case "$1" in
    --public-url) PUBLIC_URL="$2" ;;
    --port) PORT="$2" ;;
    --admin-email) EMAIL="$2" ;;
    --admin-name) NAME="$2" ;;
    --tag) TAG="$2" ;;
  esac
  shift 2
done

need_docker
[ ! -e "$ENV_FILE" ] || fail "$ENV_FILE gibt es schon; nichts geändert. Neuen Stand holen: deploy/compose/update.sh"

ask() { # variable, question
  local answer
  [ -n "${!1}" ] && return 0
  { [ "$YES" = 0 ] && [ -t 0 ]; } || fail "Angabe fehlt: $2"
  read -r -p "$2: " answer
  [ -n "$answer" ] || fail "Angabe fehlt: $2"
  printf -v "$1" '%s' "$answer"
}
ask PUBLIC_URL "Öffentliche Adresse (z. B. https://tickets.example.test)"
ask EMAIL "E-Mail-Adresse der ersten Person mit Zugang"
ask NAME "Name dieser Person"
[[ $PUBLIC_URL == *://* ]] || PUBLIC_URL="https://$PUBLIC_URL"
[[ $PUBLIC_URL =~ ^https?://[A-Za-z0-9._:-]+/?$ ]] || fail "Adresse nicht erkannt: $PUBLIC_URL"
[[ $PORT =~ ^[0-9]+$ ]] || fail "Port muss eine Zahl sein"

random() { od -An -N24 -tx1 /dev/urandom | tr -d ' \n'; }
step "$ENV_FILE anlegen"
(umask 077; cp "$ROOT/.env.example" "$ENV_FILE")
chmod 600 "$ENV_FILE"
set_env BESTIX_PUBLIC_URL "${PUBLIC_URL%/}"
set_env BESTIX_PORT "$PORT"
set_env MARIADB_PASSWORD "$(random)"
set_env MARIADB_ROOT_PASSWORD "$(random)"

"$ROOT/deploy/compose/update.sh" ${TAG:+--tag "$TAG"}

step "Erste Person mit Zugang"
"$ROOT/deploy/compose/admin.sh" create --email "$EMAIL" --name "$NAME" --admin
echo
echo "Fertig. Richten Sie Ihren TLS-Proxy auf http://127.0.0.1:$PORT und öffnen Sie dann den Link oben."

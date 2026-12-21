#!/usr/bin/env bash
# Zugänge vom Server aus (auch wenn niemand mehr hineinkommt):
#   deploy/compose/admin.sh create --email ADRESSE --name NAME --admin   Person mit allen Rechten anlegen
#   deploy/compose/admin.sh link --email ADRESSE                         neuer Passwort-Link (hebt eine Sperre auf)
set -euo pipefail
# shellcheck source=deploy/compose/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
need_docker
need_env
compose exec -T app /usr/local/bin/bestix user "$@"

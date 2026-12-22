#!/usr/bin/env bash
# Accounts from the server (also when nobody can sign in any more):
#   deploy/compose/admin.sh create --email ADDRESS --name NAME --admin   add a person with all rights
#   deploy/compose/admin.sh link --email ADDRESS                         new password link (lifts a block)
set -euo pipefail
# shellcheck source=deploy/compose/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
need_docker
need_env
compose exec -T app /usr/local/bin/bestix user "$@"

#!/usr/bin/env bash
# Checks that service and database are running.
set -euo pipefail
# shellcheck source=deploy/compose/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
need_docker
need_env
compose ps
compose exec -T app /usr/local/bin/bestix healthcheck || fail "nicht gesund"
echo "gesund"

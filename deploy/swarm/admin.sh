#!/usr/bin/env bash
# Accounts from a Swarm node that runs the app (also when nobody can sign in any more):
#   deploy/swarm/admin.sh create --email ADDRESS --name NAME --admin   add a person with all rights
#   deploy/swarm/admin.sh link --email ADDRESS                         new password link (lifts a block)
# Stack: STACK, else BESTIX_STACK from .env, else bestix.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
STACK="${STACK:-$(sed -n 's/^BESTIX_STACK=//p' "$ROOT/.env" 2>/dev/null | tail -n 1)}"
STACK="${STACK:-bestix}"
container="$(docker ps -q --filter "label=com.docker.swarm.service.name=${STACK}_backend" --filter health=healthy | awk 'NR == 1')"
[ -n "$container" ] || { echo "Auf diesem Knoten läuft keine gesunde Instanz von ${STACK}_backend. Knoten finden: docker service ps ${STACK}_backend" >&2; exit 1; }
exec docker exec "$container" /usr/local/bin/bestix user "$@"

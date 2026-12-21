# shellcheck shell=bash
# Shared helpers of the compose scripts. Sourced, not executed.
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
ENV_FILE="${BESTIX_ENV_FILE:-$ROOT/.env}"
COMPOSE_FILE="$ROOT/deploy/compose/compose.yaml"

fail() { echo "Fehler: $*" >&2; exit 1; }
step() { echo "==> $*"; }

need_docker() {
  command -v docker >/dev/null || fail "Docker fehlt"
  docker compose version >/dev/null 2>&1 || fail "Docker Compose v2 fehlt"
}
need_env() { [ -r "$ENV_FILE" ] || fail "$ENV_FILE fehlt: erst deploy/compose/setup.sh ausführen"; }
compose() { docker compose --env-file "$ENV_FILE" -f "$COMPOSE_FILE" "$@"; }

env_value() { sed -n "s/^$1=//p" "$ENV_FILE" | tail -1; }
set_env() { # KEY VALUE, keeps mode and order
  local tmp; tmp="$(mktemp "$ENV_FILE.XXXXXX")"
  awk -v k="$1" -v v="$2" 'BEGIN{f=0} index($0,k"=")==1{print k"="v; f=1; next} {print} END{if(!f) print k"="v}' "$ENV_FILE" > "$tmp"
  chmod 600 "$tmp"; mv "$tmp" "$ENV_FILE"
}

image_name() { local i; i="${BESTIX_IMAGE:-$(env_value BESTIX_IMAGE)}"; echo "${i:-ghcr.io/magicalwig34653/bestix}"; }

wait_ready() {
  step "Warten, bis der Dienst gesund ist"
  for _ in $(seq 1 90); do
    compose exec -T app /usr/local/bin/bestix healthcheck >/dev/null 2>&1 && return 0
    sleep 2
  done
  compose logs --tail 30 app >&2 || true
  fail "der Dienst meldet sich nicht gesund (Meldungen oben)"
}

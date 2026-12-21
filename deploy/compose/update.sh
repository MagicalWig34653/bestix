#!/usr/bin/env bash
# Holt einen Stand und startet ihn. Vor jedem Wechsel wird die Datenbank gesichert.
#
# Aufruf: deploy/compose/update.sh [--tag TAG | --rollback]
#   ohne Option   neuester veröffentlichter Stand
#   --tag TAG     bestimmter Stand (kurzer Commit)
#   --rollback    zurück auf den vorherigen Stand (die Datenbank bleibt, wie sie ist)
set -euo pipefail
# shellcheck source=deploy/compose/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

TAG="" ROLLBACK=0
while [ $# -gt 0 ]; do
  case "$1" in
    --tag) [ $# -ge 2 ] || fail "Wert fehlt für --tag"; TAG="$2"; shift 2 ;;
    --rollback) ROLLBACK=1; shift ;;
    -h|--help) sed -n '2,/^set -euo/{/^#/p;}' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) fail "unbekannte Option $1 (--help)" ;;
  esac
done

need_docker
need_env
IMAGE="$(image_name)"
CURRENT="$(env_value BESTIX_IMAGE_TAG)"

if [ "$ROLLBACK" = 1 ]; then
  TAG="$(env_value BESTIX_PREVIOUS_TAG)"
  [ -n "$TAG" ] || fail "kein vorheriger Stand bekannt"
elif [ -z "$TAG" ]; then
  step "Neuesten Stand holen"
  docker pull -q "$IMAGE:latest" >/dev/null || fail "Abbild $IMAGE:latest nicht ladbar (Netz? Zugriff auf die Registry?)"
  TAG="$(docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$IMAGE:latest" | cut -c1-7)"
  [ -n "$TAG" ] || fail "das Abbild nennt keinen Stand; bitte --tag angeben"
fi

if ! docker image inspect "$IMAGE:$TAG" >/dev/null 2>&1; then
  step "Abbild $IMAGE:$TAG holen"
  docker pull -q "$IMAGE:$TAG" >/dev/null || fail "Abbild $IMAGE:$TAG nicht ladbar; nichts geändert"
fi

if [ -n "$CURRENT" ] && [ "$CURRENT" != "$TAG" ]; then
  step "Datenbank sichern"
  "$ROOT/deploy/compose/backup.sh"
fi

step "Starten: $IMAGE:$TAG"
BESTIX_IMAGE_TAG="$TAG" compose up -d
set_env BESTIX_IMAGE_TAG "$TAG"
if [ -n "$CURRENT" ] && [ "$CURRENT" != "$TAG" ]; then set_env BESTIX_PREVIOUS_TAG "$CURRENT"; fi
wait_ready
step "Bestix läuft (Stand $TAG)"

#!/usr/bin/env bash
# Shared helpers for deploy/swarm/update.sh and deploy/swarm/setup.sh. Source this file, do not execute it.
# Expects the caller to define: SCRIPT_DIR, say (log line) and die (log error and exit).

# Image repository from stack.yaml: ghcr.io/magicalwig34653/bestix.
stack_image_base() {
  # One process only: `sed | head` fails with SIGPIPE under pipefail.
  awk '$1 == "image:" && $2 ~ /^ghcr\.io\// { sub(/:.*/, "", $2); print $2; exit }' "$SCRIPT_DIR/stack.yaml"
}

ACCEPT='application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json'

registry_token() {
  curl -fsS "https://ghcr.io/token?service=ghcr.io&scope=repository:${REPO}:pull" | sed -n 's/.*"token"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p'
}
# Digest of a tag; fails with curl's message when the tag cannot be asked for.
digest_of() {
  curl -fsSI -H "Authorization: Bearer $TOKEN" -H "Accept: $ACCEPT" "https://ghcr.io/v2/${REPO}/manifests/$1" \
    | tr -d '\r' | awk 'tolower($1)=="docker-content-digest:" {print $2}'
}
# Config JSON of the image of a tag (with its labels; for a multi-arch index the first amd64/arm64 image); fails when it cannot be read.
image_config_of() {
  local index manifest config
  index="$(curl -fsS -H "Authorization: Bearer $TOKEN" -H "Accept: $ACCEPT" "https://ghcr.io/v2/${REPO}/manifests/$1")" || return 1
  manifest="$(printf '%s' "$index" | tr -d '\n ' | grep -o '"digest":"sha256:[0-9a-f]*","size":[0-9]*,"platform":{"architecture":"\(amd64\|arm64\)"' | head -1 | grep -o 'sha256:[0-9a-f]*' || true)"
  if [ -n "$manifest" ]; then
    index="$(curl -fsS -H "Authorization: Bearer $TOKEN" -H "Accept: $ACCEPT" "https://ghcr.io/v2/${REPO}/manifests/${manifest}")" || return 1
  fi
  config="$(printf '%s' "$index" | tr -d '\n ' | grep -o '"config":{[^}]*}' | grep -o 'sha256:[0-9a-f]*' | head -1 || true)"
  [ -n "$config" ] || return 1
  curl -fsSL -H "Authorization: Bearer $TOKEN" "https://ghcr.io/v2/${REPO}/blobs/${config}"
}
# Commit in an image config (label org.opencontainers.image.revision); empty when there is none.
revision_in_config() {
  printf '%s' "$1" | grep -o '"org.opencontainers.image.revision":"[0-9a-f]*"' | head -1 | sed 's/.*:"\([0-9a-f]*\)"/\1/' || true
}
# Commit the image of a tag was built from; empty when it cannot be read.
revision_of() {
  local config
  config="$(image_config_of "$1")" || return 1
  revision_in_config "$config"
}

# Sets TAG to the newest published state: the image workflow moves `latest` on every build of main and pushes the
# same manifest as sha-<commit>. Needs IMAGE_BASE/REPO and curl; prints progress through say, dies with the reason.
find_newest_sha_tag() {
  local candidate hint="Netz prüfen oder den Stand mit --tag angeben (z. B. --tag sha-1a2b3c4)."
  TAG=""
  say "Registry: ghcr.io, repository ${REPO}"
  TOKEN="$(registry_token)" || die "ghcr.io gibt keinen Zugriff auf ${REPO} (Grund in der Meldung darüber). ${hint}"
  [ -n "$TOKEN" ] || die "ghcr.io gibt keinen Zugriff auf ${REPO} (Paket nicht öffentlich?). ${hint}"
  LATEST_DIGEST="$(digest_of latest)" || die "Der neueste Stand (latest) ließ sich nicht abfragen (Grund in der Meldung darüber). ${hint}"
  [ -n "$LATEST_DIGEST" ] || die "ghcr.io nennt für latest keine Prüfsumme. ${hint}"
  REVISION="$(revision_of latest || true)"
  if [ -n "$REVISION" ]; then
    candidate="sha-${REVISION:0:7}"
    if [ "$(digest_of "$candidate" 2>/dev/null)" = "$LATEST_DIGEST" ]; then TAG="$candidate"; say "Neuester Stand: ${candidate}"; fi
  fi
  if [ -z "$TAG" ]; then
    say "Stand nicht direkt erkennbar, alle sha-Tags werden verglichen (das dauert) ..."
    TAGS="$(curl -fsS -H "Authorization: Bearer $TOKEN" "https://ghcr.io/v2/${REPO}/tags/list?n=1000" | grep -o '"sha-[0-9a-f]*"' | tr -d '"' || true)"
    for candidate in $TAGS; do
      if [ "$(digest_of "$candidate" 2>/dev/null)" = "$LATEST_DIGEST" ]; then TAG="$candidate"; say "Neuester Stand: ${candidate}"; break; fi
    done
  fi
  [ -n "$TAG" ] || die "Kein sha-Tag passt zu latest. ${hint}"
}

# sha-<commit> of the image the service's container on this node was built from; empty when no replica runs here.
running_backend_revision() {
  local id rev
  id="$(docker ps -q --filter "label=com.docker.swarm.service.name=$1" 2>/dev/null | head -n 1)" || return 0
  [ -n "$id" ] || return 0
  id="$(docker inspect --format '{{.Image}}' "$id" 2>/dev/null)" || return 0
  rev="$(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$id" 2>/dev/null)" || return 0
  if [[ "$rev" =~ ^[0-9a-f]{7,40}$ ]]; then printf 'sha-%s' "${rev:0:7}"; fi
}

# Tag of the image a service runs now (digest and repository cut off); empty when the service does not exist.
running_backend_tag() {
  local image
  image="$(docker service inspect --format '{{.Spec.TaskTemplate.ContainerSpec.Image}}' "$1" 2>/dev/null)" || return 0
  image="${image%%@*}"
  case "$image" in *:*) printf '%s' "${image##*:}" ;; esac
}

# Waits until the rolling update of a service finished (all replicas running); dies on rollback or timeout.
wait_for_rollout() {
  local BACKEND="$1" limit="${2:-600}" waited=0 last="" ustate replicas now
  while :; do
    ustate="$(docker service inspect "$BACKEND" --format '{{if .UpdateStatus}}{{.UpdateStatus.State}}{{end}}' 2>/dev/null || true)"
    replicas="$(docker service ls --filter "name=${BACKEND}" --format '{{.Name}} {{.Replicas}}' | awk -v n="$BACKEND" '$1 == n {print $2; exit}')"
    now="Ausrollen ${BACKEND}: ${replicas} Instanzen bereit"
    if [ "$now" != "$last" ]; then say "$now"; last="$now"; fi
    case "$ustate" in
      completed|"") case "$replicas" in */*) [ "${replicas%%/*}" = "${replicas##*/}" ] && [ "${replicas%%/*}" != 0 ] && { say "Ausrollen abgeschlossen: ${BACKEND}."; break; } ;; esac ;;
      paused|rollback_started|rollback_completed|rollback_paused)
        docker service inspect "$BACKEND" --format '{{.UpdateStatus.Message}}' >&2 || true
        docker service ps "$BACKEND" --no-trunc --format '{{.Name}} {{.CurrentState}} {{.Error}}' | head -n 6 >&2 || true
        die "Ausrollen gescheitert (${ustate}); Swarm stellt die vorige Version selbst wieder her" ;;
    esac
    [ "$waited" -lt "$limit" ] || die "Ausrollen nach ${limit} s noch nicht fertig (ansehen: docker service ps ${BACKEND})"
    sleep 3; waited=$((waited + 3))
  done
}


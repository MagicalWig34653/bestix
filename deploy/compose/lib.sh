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

# 32 random bytes as hex.
data_key() { od -An -N32 -tx1 /dev/urandom | tr -d ' \n'; }
# Older installations have no key yet; an existing one is never replaced.
ensure_data_key() {
  [ -z "$(env_value BESTIX_DATA_KEY)" ] || return 0
  set_env BESTIX_DATA_KEY "$(data_key)"
  echo "Neuer Datenschlüssel in $ENV_FILE angelegt. Bitte getrennt von den Sicherungen aufbewahren."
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

has_git() {
  local reason
  command -v git >/dev/null || return 1
  reason="$(git -C "$ROOT" rev-parse --git-dir 2>&1 >/dev/null)" && return 0
  # Git's own message names the way out, e.g. safe.directory for a folder owned by someone else.
  [ ! -e "$ROOT/.git" ] || printf 'Hinweis: Git kann %s nicht lesen, die Betriebsskripte werden nicht aktualisiert. Meldung von Git:\n%s\n' "$ROOT" "$reason" >&2
  return 1
}

# The server folder holds the operating files only: branch deploy without history. A plain clone brings every
# branch along; this shrinks it. Untracked files (.env, backups/) stay; local commits and local changes stop it
# instead of being overwritten. Returns 10 if the scripts changed. A developer checkout (any other branch) is
# left alone. Structure follows newsletter-rs (MIT, see NOTICE).
sync_scripts() {
  local ref=refs/remotes/origin/deploy spec=+refs/heads/deploy:refs/remotes/origin/deploy before known
  has_git || return 0
  [ "$(git -C "$ROOT" symbolic-ref -q --short HEAD)" = deploy ] || return 0
  [ -z "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ] ||
    fail "In $ROOT gibt es eigene Änderungen an den Betriebsdateien (git status). Nichts geändert.
  Änderungen zurücknehmen oder als Pull Request zurückgeben, dann erneut ausführen."
  before="$(git -C "$ROOT" rev-parse HEAD)"
  known="$(git -C "$ROOT" rev-parse -q --verify "$ref")" || known="$before"
  if ! git -C "$ROOT" merge-base --is-ancestor "$before" "$known"; then
    # A shallow fetch by hand cuts that connection: load the history of deploy alone (small) and look again.
    git -C "$ROOT" fetch -q --depth 2147483647 --no-tags origin "$spec" ||
      fail "Betriebsskripte nicht ladbar (Netz?). Nichts geändert."
    git -C "$ROOT" merge-base --is-ancestor "$before" "$ref" || {
      git -C "$ROOT" update-ref "$ref" "$known"
      fail "Der Branch deploy hat auf diesem Server eigene Commits (git log in $ROOT). Nichts geändert.
  Erst als Pull Request zurückgeben, dann erneut ausführen."
    }
  fi
  git -C "$ROOT" config --replace-all remote.origin.fetch "$spec" # a plain git pull stays small too
  git -C "$ROOT" fetch -q --depth 1 --no-tags origin "$spec" || fail "Betriebsskripte nicht ladbar (Netz?). Nichts geändert."
  git -C "$ROOT" reset -q --keep "$ref" || fail "Betriebsskripte nicht aktualisiert (git status in $ROOT)"
  shrink_clone || echo "Hinweis: Der Git-Ordner konnte nicht verkleinert werden." >&2
  [ "$(git -C "$ROOT" rev-parse HEAD)" = "$before" ] || return 10
}

# Removes what the remote still has: other branches, remote refs and tags, then the unreachable history.
shrink_clone() {
  local b
  while read -r b; do
    [ "$b" = deploy ] || [ -z "$(git -C "$ROOT" for-each-ref --contains "refs/heads/$b" refs/remotes refs/tags)" ] ||
      git -C "$ROOT" branch -qD "$b" || return 1
  done < <(git -C "$ROOT" for-each-ref --format='%(refname:short)' refs/heads)
  git -C "$ROOT" for-each-ref --format='delete %(refname)' refs/remotes refs/tags |
    { grep -vx 'delete refs/remotes/origin/deploy' || true; } | git -C "$ROOT" update-ref --no-deref --stdin || return 1
  # The remote's default-branch pointer and the old fetch result would keep naming what is gone.
  rm -f "$(git -C "$ROOT" rev-parse --absolute-git-dir)/FETCH_HEAD"
  git -C "$ROOT" reflog expire --expire=now HEAD refs/heads/deploy && git -C "$ROOT" gc -q --prune=now
}

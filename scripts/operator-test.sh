#!/usr/bin/env bash
# End to end run of an operator against the published images in throwaway Docker: setup.sh, update.sh, rollback,
# script self update, settings.sh and the nginx example. Needs docker, git, openssl, curl and network access.
# Nothing is pushed; "origin" is a local bare copy of the branch `deploy`.
#
# Usage: scripts/operator-test.sh   (KEEP=1 leaves the last installation running and prints its folder)
set -euo pipefail
SOURCE="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO="${BESTIX_TEST_REPO:-https://github.com/MagicalWig34653/bestix.git}"
IMAGE=ghcr.io/magicalwig34653/bestix
OLD_TAG=6b24540        # published image before the newest one used here
OLD_SCRIPTS=128d4c1    # commit of `deploy` with the scripts before the self update
WORK="$(mktemp -d)"
export COMPOSE_PROJECT_NAME="bestix-operator-$$"
unset BESTIX_ENV_FILE BESTIX_IMAGE BESTIX_IMAGE_TAG
PORT="${BESTIX_TEST_PORT:-$((20000 + $$ % 20000))}"
PROXY="$COMPOSE_PROJECT_NAME-proxy"
OP=""

say() { printf '\n### %s\n' "$*"; }
die() { echo "FAIL: $*" >&2; exit 1; }
check() { # description command...
  local what="$1"; shift
  "$@" || die "$what"
  echo "ok: $what"
}
down() {
  [ -z "$OP" ] || [ ! -f "$OP/.env" ] ||
    docker compose --env-file "$OP/.env" -f "$OP/deploy/compose/compose.yaml" down -v >/dev/null 2>&1 || true
}
cleanup() {
  status=$?
  docker rm -fv "$PROXY" >/dev/null 2>&1 || true
  if [ "${KEEP:-0}" = 1 ] && [ "$status" = 0 ]; then
    echo "kept: $OP (project $COMPOSE_PROJECT_NAME, port $PORT)"
  else
    down; rm -rf "$WORK"
  fi
}
trap cleanup EXIT

g() { git -C "$1" -c user.name=test -c user.email=test@example.test "${@:2}"; }
# Puts the operating files of this checkout on `deploy` of the local origin, like the workflow "Deploy branch".
publish() { # marker
  rm -rf "$WORK/publish"
  git clone -q --branch deploy "$WORK/origin.git" "$WORK/publish"
  find "$WORK/publish" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
  "$SOURCE/deploy/branch/export.sh" "$WORK/publish"
  echo "$1" >"$WORK/publish/docs/marker.txt"
  g "$WORK/publish" add -A
  g "$WORK/publish" commit -qm "deploy: $1"
  g "$WORK/publish" push -q origin HEAD:deploy
}
running() { # tag
  local out
  out="$(cd "$OP" && docker compose --env-file .env -f deploy/compose/compose.yaml exec -T app /usr/local/bin/bestix --version)"
  [[ $out == *"($1)"* ]] || { echo "running: $out" >&2; return 1; }
}
people() { # number of accounts in the database
  (cd "$OP" && docker compose --env-file .env -f deploy/compose/compose.yaml exec -T db \
    sh -c 'MYSQL_PWD="$MARIADB_ROOT_PASSWORD" mariadb -uroot -N -e "select count(*) from bestix.users"')
}
one_person() { [ "$(people)" = 1 ]; }
small_clone() { # only the branch deploy, one commit
  [ "$(git -C "$OP" rev-parse --is-shallow-repository)" = true ] &&
    [ "$(git -C "$OP" rev-list --all --count)" = 1 ] &&
    [ "$(git -C "$OP" for-each-ref --format='%(refname)' | grep -cv -e '^refs/heads/deploy$' -e '^refs/remotes/origin/deploy$')" = 0 ] &&
    [ "$(git -C "$OP" config remote.origin.fetch)" = +refs/heads/deploy:refs/remotes/origin/deploy ]
}
marker() { [ "$(cat "$OP/docs/marker.txt")" = "$1" ]; }
install() { # tag
  "$OP/deploy/compose/setup.sh" --yes --public-url "http://localhost:$PORT" --port "$PORT" \
    --admin-email admin@example.test --admin-name "Alex Beispiel" --tag "$1"
}
update() { "$OP/deploy/compose/update.sh" "$@"; }
# OLD_TAG predates the organizers migration and does not start on the newer database (docs/BETRIEB.md, "Rückweg vor
# die Veranstalter-Version"): roll back, then restore the backup taken before the update. Once OLD_TAG is a newer
# image, a plain `update --rollback` is enough again.
rollback_across_schema() {
  local saved=("$OP"/backups/*.sql.gz) # oldest first: the one from before the first update
  if update --rollback; then die "the old program started on the newer database"; fi
  "$OP/deploy/compose/restore.sh" "${saved[0]}" --yes
}

say "Origin: copy of the published repository, deploy at the previous scripts"
git clone -q --bare "$REPO" "$WORK/origin.git"
git -C "$WORK/origin.git" update-ref refs/heads/deploy "$OLD_SCRIPTS"
docker pull -q "$IMAGE:latest" >/dev/null
NEW_TAG="$(docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$IMAGE:latest" | cut -c1-7)"
[ "$NEW_TAG" != "$OLD_TAG" ] || die "latest is the old tag"
echo "old image $OLD_TAG, new image $NEW_TAG"

say "A. Existing installation: full clone and old scripts, as documented before"
OP="$WORK/existing"
git clone -q --branch deploy "file://$WORK/origin.git" "$OP"
install "$OLD_TAG"
check "old image runs" running "$OLD_TAG"
check "one account" one_person

say "B. New scripts arrive with the old command: git pull && update.sh"
publish first
git -C "$OP" pull -q
update
check "new image runs" running "$NEW_TAG"
check "clone is small and follows only deploy" small_clone

say "C. Rollback"
rollback_across_schema
check "old image runs again" running "$OLD_TAG"
check "data survived" one_person

say "D. update.sh fetches newer scripts itself and restarts"
publish second
out="$(update 2>&1)" || { echo "$out"; die "update.sh failed"; }
echo "$out"
check "new scripts applied" marker second
check "restart with the new scripts" grep -q 'neu gestartet' <<<"$out"
check "new image runs" running "$NEW_TAG"
check "clone stays small" small_clone
check "a second update changes nothing" update

say "E. Own changes on the server stop the update, nothing is overwritten"
publish third
echo '# local' >>"$OP/deploy/compose/compose.yaml"
if update; then die "update.sh overwrote a local change"; fi
check "local change kept" grep -q '^# local' "$OP/deploy/compose/compose.yaml"
g "$OP" commit -qam "local commit"
if update; then die "update.sh dropped a local commit"; fi
check "local commit kept" grep -q '^# local' "$OP/deploy/compose/compose.yaml"
g "$OP" reset -q --hard HEAD~1
update
check "scripts follow again" marker third

say "F. settings.sh and update.sh --redeploy"
settings() { "$OP/deploy/compose/settings.sh" "$@"; }
settings --set BESTIX_TRUSTED_PROXIES=192.0.2.10
backups=("$OP"/.env.bak.*)
check "previous .env kept" test -f "${backups[0]}"
check ".env stays private" test -z "$(find "$OP/.env" "${backups[0]}" -perm -044)"
if settings --set BESTIX_PORT=abc; then die "invalid port accepted"; fi
if settings --set MARIADB_PASSWORD=x; then die "password changed without the database"; fi
check "check passes" settings --check
for bad in "192.0.2.1 192.0.2.2" 192.0.2.300; do
  if settings --set "BESTIX_TRUSTED_PROXIES=$bad"; then die "invalid proxy list accepted: $bad"; fi
done
check "rejected proxy lists change nothing" grep -qx 'BESTIX_TRUSTED_PROXIES=192.0.2.10' "$OP/.env"
update --redeploy
proxies() {
  local id
  id="$(cd "$OP" && docker compose --env-file .env -f deploy/compose/compose.yaml ps -q app)"
  docker inspect -f '{{range .Config.Env}}{{println .}}{{end}}' "$id" | sed -n 's/^BESTIX_TRUSTED_PROXIES=//p'
}
check "new value is live" test "$(proxies)" = 192.0.2.10
check "settings.sh creates no git change" test -z "$(git -C "$OP" status --porcelain)"

say "G. nginx example as TLS proxy"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=tickets.example.test \
  -keyout "$WORK/privkey.pem" -out "$WORK/fullchain.pem" 2>/dev/null
sed "s/127\.0\.0\.1:8080/host.docker.internal:$PORT/" "$OP/deploy/proxy/nginx.conf.example" >"$WORK/proxy.conf"
# On Linux the service listens on loopback only, so the proxy shares the host network there.
if [ "$(uname)" = Linux ]; then
  sed -i "s/host\.docker\.internal/127.0.0.1/; s/listen 443 ssl/listen $((PORT + 1)) ssl/; s/listen 80;/listen $((PORT + 2));/" "$WORK/proxy.conf"
  net=(--network host); HTTPS=$((PORT + 1))
else
  net=(-p "127.0.0.1:$((PORT + 1)):443"); HTTPS=$((PORT + 1))
fi
docker create --name "$PROXY" "${net[@]}" nginx:1.29-alpine >/dev/null
docker cp "$WORK/proxy.conf" "$PROXY:/etc/nginx/conf.d/default.conf"
mkdir -p "$WORK/certs/tickets.example.test"
cp "$WORK/privkey.pem" "$WORK/fullchain.pem" "$WORK/certs/tickets.example.test/"
docker cp "$WORK/certs/tickets.example.test" "$PROXY:/etc/ssl/"
docker start "$PROXY" >/dev/null
web() { curl -sk -o /dev/null -w '%{http_code}' --resolve "tickets.example.test:$HTTPS:127.0.0.1" "$@"; }
sleep_until_up() { for _ in $(seq 1 20); do [ "$(web "https://tickets.example.test:$HTTPS/health")" = 200 ] && return 0; sleep 1; done; docker logs "$PROXY" >&2; return 1; }
check "service answers through the proxy" sleep_until_up
codes=""
for _ in $(seq 1 30); do
  codes+="$(web -X POST -H 'content-type: application/json' -d '{}' "https://tickets.example.test:$HTTPS/api/login") "
done
echo "$codes"
check "proxy brakes repeated logins" grep -q 429 <<<"$codes"
docker rm -fv "$PROXY" >/dev/null
down

say "H. New operator: shallow clone, setup.sh, update.sh, rollback"
OP="$WORK/new"
git clone -q --depth 1 --single-branch -b deploy "file://$WORK/origin.git" "$OP"
check "operating files without source" test ! -e "$OP/Cargo.toml"
install "$OLD_TAG"
check "old image runs" running "$OLD_TAG"
publish fourth
update
check "new scripts applied" marker fourth
check "new image runs" running "$NEW_TAG"
check "clone stays small" small_clone
rollback_across_schema
check "old image runs again" running "$OLD_TAG"
check "data survived" one_person

say "Operator run passed: $OLD_TAG -> $NEW_TAG -> $OLD_TAG"

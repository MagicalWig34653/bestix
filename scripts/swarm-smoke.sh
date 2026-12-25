#!/usr/bin/env bash
# End to end test of deploy/swarm on a throwaway Docker host (CI runner): single node Swarm, external MariaDB.
# A new installation with the defaults, then an installation of an older published image with update, rollback and
# update again, password rotation, backup and restore. It initialises a Swarm, so never run it on a machine that
# matters. Needs the image ghcr.io/magicalwig34653/bestix:local built from this tree; pulls the published ones.
set -euo pipefail
cd "$(dirname "$0")/.."
OLD_TAG=sha-2a52208   # published image from before the sign-in for assistants (and its migration)
[ "${CI:-}" = true ] || { echo "Nur in CI: dieses Skript richtet einen Docker Swarm ein." >&2; exit 64; }

host="$(hostname -I | awk '{print $1}')"
work="$(mktemp -d)"
env_file="$work/.env"
admin_pw="root-$RANDOM$RANDOM"
db_pw="p@ss w:rd/$RANDOM"   # characters that must survive the database URL
new_pw="zweit-$RANDOM$RANDOM"
fail() { echo "swarm-smoke: $*" >&2; docker service ls; docker service logs --tail 80 bestix_backend 2>&1 || true; exit 1; }

docker run -d --name smoke-db -p 3306:3306 -e MARIADB_ROOT_PASSWORD="$admin_pw" -e MARIADB_DATABASE=bestix \
  -e MARIADB_USER=bestix -e MARIADB_PASSWORD="$db_pw" mariadb:11 >/dev/null
sql() { docker exec -i -e MYSQL_PWD="$admin_pw" smoke-db mariadb -uroot "$@"; }
for _ in $(seq 1 60); do docker exec smoke-db healthcheck.sh --connect --innodb_initialized >/dev/null 2>&1 && break; sleep 2; done

cat > "$work/answers" <<EOF
DB_HOST=$host
DB_PASSWORD=$db_pw
BESTIX_PUBLIC_URL=http://localhost:8080
APP_REPLICAS=2
ADMIN_EMAIL=first@example.test
ADMIN_NAME=First Person
SWARM_ADVERTISE_ADDR=$host
EOF
setup() { deploy/swarm/setup.sh --env-file "$env_file" --answers-file "$work/answers" --non-interactive --swarm-init --yes "$@"; }
update() { # prints the output and leaves it in $out; "$@" are extra options of update.sh
  out="$(deploy/swarm/update.sh --env-file "$env_file" --yes "$@" 2>&1)" || { echo "$out"; fail "update.sh $* gescheitert"; }
  echo "$out"
  grep -qF 'GET http://localhost:8080/ready -> bereit' <<< "$out" || fail "update.sh $*: Bereitschaftsprüfung fehlt"
}
env_value() { sed -n "s/^$1=//p" "$env_file"; }
running() { local i; i="$(docker service inspect --format '{{.Spec.TaskTemplate.ContainerSpec.Image}}' bestix_backend)"; i="${i%%@*}"; echo "${i##*:}"; }
expect() { # running-tag previous-tag
  [ "$(running)" = "$1" ] && [ "$(env_value BESTIX_IMAGE_TAG)" = "$1" ] || fail "erwartet $1, es läuft $(running)"
  [ "$(env_value BESTIX_PREVIOUS_TAG)" = "$2" ] || fail "vorheriger Stand: '$(env_value BESTIX_PREVIOUS_TAG)' statt '$2'"
  [ "$(sql -N -e 'select count(*) from bestix.users')" = 1 ] || fail "die Person ist nach dem Wechsel auf $1 weg"
}
ready() { for _ in $(seq 1 60); do curl -fsS http://127.0.0.1:8080/ready >/dev/null 2>&1 && return 0; sleep 2; done; fail "nicht bereit"; }
# Assistants find out how to sign in under the configured public address.
oauth() {
  grep -qF '"issuer":"http://localhost:8080"' <<< "$(curl -fsS http://127.0.0.1:8080/.well-known/oauth-authorization-server)" \
    && grep -qF 'oauth-protected-resource/mcp' <<< "$(curl -sS -D - -o /dev/null -X POST -H 'content-type: application/json' -d '{}' http://127.0.0.1:8080/mcp)" \
    && grep -qF '"client_id"' <<< "$(curl -fsS -H 'content-type: application/json' -d '{"redirect_uris":["https://client.example.test/cb"]}' http://127.0.0.1:8080/oauth/register)"
}

echo "== Neuinstallation mit Standardwerten"
out="$(setup)" || { echo "$out"; fail "setup.sh gescheitert"; }
echo "$out"
grep -q '#/' <<< "$out" || fail "kein Link für die erste Person"
! grep -qF "$db_pw" "$env_file" || fail "Passwort steht in der Env-Datei"
[ "$(stat -c '%a' "$env_file")" = 600 ] || fail "Env-Datei nicht 600"
newest="$(env_value BESTIX_IMAGE_TAG)"
[[ "$newest" =~ ^sha-[0-9a-f]{7}$ ]] || fail "Neuinstallation ohne festen Stand: $newest"
ready
expect "$newest" ""
oauth || fail "Anmeldung für Assistenten fehlt nach der Neuinstallation"
# A second setup run keeps the data key and changes nothing that matters.
deploy/swarm/setup.sh --env-file "$env_file" --non-interactive --yes >/dev/null || fail "zweiter Lauf gescheitert"
deploy/swarm/settings.sh --env "$env_file" --check || fail "settings.sh --check meldet Fehler"

echo "== Entfernen, dann eine Installation mit dem älteren Stand ${OLD_TAG}"
docker stack rm bestix >/dev/null
for _ in $(seq 1 60); do
  [ -z "$(docker ps -aq --filter label=com.docker.stack.namespace=bestix)$(docker network ls -q --filter name=bestix_internal)" ] && break
  sleep 2
done
docker secret rm bestix_db_password bestix_data_key >/dev/null
sql -e 'DROP DATABASE bestix; CREATE DATABASE bestix'
rm -f "$env_file"*
out="$(setup --tag "$OLD_TAG")" || { echo "$out"; fail "setup.sh mit ${OLD_TAG} gescheitert"; }
ready
expect "$OLD_TAG" ""
! oauth || fail "${OLD_TAG} ist kein älterer Stand"

echo "== Update auf den Stand aus diesem Quelltext"
update --tag local
expect local "$OLD_TAG"
ready
oauth || fail "Anmeldung für Assistenten fehlt nach dem Update"

echo "== Zurück zum vorherigen Stand"
update --rollback
expect "$OLD_TAG" local
ready

echo "== Update ohne Angabe: neuester veröffentlichter Stand"
update
expect "$newest" "$OLD_TAG"
ready
oauth || fail "Anmeldung für Assistenten fehlt nach dem Update ohne Angabe"
deploy/swarm/settings.sh --env "$env_file" --check || fail "settings.sh --check meldet nach dem Update Fehler"
update --tag local

# Password rotation: database and secret, then one update.
sql -e "ALTER USER 'bestix'@'%' IDENTIFIED BY '$new_pw'"
printf '%s\n' "$new_pw" | deploy/swarm/settings.sh --env "$env_file" --secret DB_PASSWORD || fail "Secret nicht angelegt"
deploy/swarm/update.sh --env-file "$env_file" --tag local --force --yes || fail "update nach Passwortwechsel gescheitert"
curl -fsS http://127.0.0.1:8080/ready >/dev/null || fail "nach Passwortwechsel nicht bereit"

MYSQL_PWD="$new_pw" ENV_FILE="$env_file" scripts/backup-db.sh "$work/backup" || fail "Sicherung gescheitert"
sql -e "CREATE DATABASE bestix_restore; GRANT ALL ON bestix_restore.* TO 'bestix'@'%'"
MYSQL_PWD="$new_pw" ENV_FILE="$env_file" scripts/restore-db.sh "$work/backup" bestix_restore || fail "Wiederherstellung gescheitert"
[ "$(sql -N -e 'select count(*) from bestix_restore.users')" = 1 ] || fail "Person fehlt in der Wiederherstellung"
echo "swarm-smoke: alles in Ordnung"

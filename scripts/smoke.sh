#!/usr/bin/env bash
# Smoke test of an image: empty database, start, first person, password, sign-in, status.
# Usage: scripts/smoke.sh <platform> <image>
# Uses only its own containers and network (prefix bestix-smoke-) and removes them.
set -euo pipefail
platform="${1:?platform}" image="${2:?image}"
id="bestix-smoke-$$"
cleanup() {
  status=$?
  [ "$status" = 0 ] || docker logs "$id-app" 2>&1 | tail -30 >&2 || true
  docker rm -fv "$id-app" "$id-db" >/dev/null 2>&1 || true
  docker network rm "$id" >/dev/null 2>&1 || true
}
trap cleanup EXIT

docker network create "$id" >/dev/null
docker run -d --name "$id-db" --network "$id" --network-alias db \
  -e MARIADB_ROOT_PASSWORD=smoke -e MARIADB_DATABASE=bestix mariadb:11 >/dev/null
for _ in $(seq 1 90); do
  docker exec "$id-db" healthcheck.sh --connect --innodb_initialized >/dev/null 2>&1 && break
  sleep 1
done
docker run -d --platform "$platform" --name "$id-app" --network "$id" -p 127.0.0.1::8080 \
  -e DATABASE_URL=mysql://root:smoke@db:3306/bestix -e BESTIX_PUBLIC_URL=http://localhost \
  -e BESTIX_DATA_KEY="$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')" "$image" >/dev/null
url="http://127.0.0.1:$(docker port "$id-app" 8080 | head -1 | sed 's/.*://')"
for _ in $(seq 1 90); do curl -fs "$url/ready" >/dev/null 2>&1 && break; sleep 1; done
curl -fsS "$url/ready" >/dev/null
docker exec "$id-app" /usr/local/bin/bestix --version
docker exec "$id-app" /usr/local/bin/bestix healthcheck
curl -fsS "$url/" | grep -q 'id="app"'
curl -fsS "$url/api/meta" | grep -q '"app_name":"Bestix"'
[ "$(curl -s -o /dev/null -w '%{http_code}' "$url/api/me")" = 401 ]
link="$(docker exec "$id-app" /usr/local/bin/bestix user create --email admin@example.test --name Admin --admin | grep set-password)"
curl -fsS "$url/api/password-link/use" -H 'content-type: application/json' \
  -d "{\"token\":\"${link##*/}\",\"password\":\"smoke-password-1\"}" >/dev/null
jar="$(mktemp)"
curl -fsS -c "$jar" "$url/api/login" -H 'content-type: application/json' \
  -d '{"email":"admin@example.test","password":"smoke-password-1"}' >/dev/null
curl -fsS -b "$jar" "$url/api/status" | grep -q '"database":true'
rm -f "$jar"
echo "smoke $platform: ok"

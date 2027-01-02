#!/usr/bin/env bash
# All end-to-end tests: Rust (process against MariaDB) and browser (Playwright).
# Without TEST_DATABASE_URL an own MariaDB container (bestix-e2e-*) is started and removed again.
set -euo pipefail
cd "$(dirname "$0")/.."
PLAYWRIGHT_VERSION="${PLAYWRIGHT_VERSION:-1.65.1}"
work="$(mktemp -d)"
db="" app=""
cleanup() {
  [ -z "$app" ] || kill "$app" 2>/dev/null || true
  [ -z "$db" ] || docker rm -fv "$db" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

if [ -z "${TEST_DATABASE_URL:-}" ]; then
  db="bestix-e2e-$$"
  docker run -d --name "$db" -e MARIADB_ROOT_PASSWORD=testpw -p 127.0.0.1::3306 mariadb:11 >/dev/null
  for _ in $(seq 1 90); do
    docker exec "$db" healthcheck.sh --connect --innodb_initialized >/dev/null 2>&1 && break
    sleep 1
  done
  port="$(docker port "$db" 3306 | head -1 | sed 's/.*://')"
  export TEST_DATABASE_URL="mysql://root:testpw@127.0.0.1:$port"
fi

[ -f frontend/dist/index.html ] || (cd frontend && npm ci --no-audit --no-fund && npm run build)
EINVOICE_OUT="$PWD/test-results/einvoice"
export EINVOICE_OUT
rm -rf "$EINVOICE_OUT"
cargo test --features e2e --test e2e --test store
# The electronic invoices written by the tests, against the official rules.
scripts/einvoice-check.sh "$EINVOICE_OUT"
cargo build

# A fresh database for the browser run.
name="browser_$$"
cargo run --quiet --example create_database -- "$name"
# Below 32768: from there on Linux takes ports for outgoing connections, and one of them may be in use.
port="${E2E_PORT:-$((20000 + RANDOM % 12000))}"
BESTIX_DATA_KEY="$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')"
export BESTIX_DATA_KEY
# The mail server of the browser run is played by the test itself.
SMTP_PORT="${E2E_SMTP_PORT:-$((port + 1))}"
export SMTP_PORT BESTIX_SMTP_URL="smtp://127.0.0.1:$SMTP_PORT" BESTIX_MAIL_FROM=tickets@example.test
# The browser run may name the address a buyer comes from (order brake).
export BESTIX_TRUSTED_PROXIES=127.0.0.1
# Passkeys need a host name, not an address.
export DATABASE_URL="$TEST_DATABASE_URL/$name" BESTIX_LISTEN="127.0.0.1:$port" BESTIX_PUBLIC_URL="http://localhost:$port"
RUST_LOG=warn target/debug/bestix &
app=$!
for _ in $(seq 1 100); do curl -fs "$BESTIX_PUBLIC_URL/ready" >/dev/null 2>&1 && break; sleep 0.1; done

(cd "$work" && npm init -y >/dev/null && npm install --no-audit --no-fund "playwright@$PLAYWRIGHT_VERSION" >/dev/null)
(cd "$work" && npx playwright install chromium >/dev/null)
ADMIN_LINK="$(target/debug/bestix user create --email admin@example.test --name "Alex Beispiel" --admin | grep set-password)" \
  BASE_URL="$BESTIX_PUBLIC_URL" PLAYWRIGHT_DIR="$work" SHOTS="${SHOTS:-test-results/screenshots}" node e2e/browser.mjs

#!/usr/bin/env bash
# shellcheck disable=SC2086,SC2116 # echo joins the lines of the key list
# First installation of Bestix on a Docker Swarm manager: asks for the settings in a menu (whiptail), writes .env in the
# repository root (mode 0600, ignored by git), creates the Swarm secrets, migrates the external MariaDB, rolls out the
# stack, creates the first account and checks that the web interface answers. One server with its own database:
# deploy/compose/setup.sh.
#
# Usage: deploy/swarm/setup.sh [options]
#   --env-file FILE      env file to write and, when it exists, to read as defaults (default: .env)
#   --answers-file FILE  KEY=VALUE answers (names as in .env.example, plus the secret values DB_PASSWORD and DATA_KEY,
#                        and ADMIN_EMAIL, ADMIN_NAME, SWARM_ADVERTISE_ADDR, CHECK_NETWORK); parsed, never executed
#   --non-interactive    no menu; take the answers file, the existing env file and the defaults
#   --reconfigure        show the menu again although the env file already exists (its values are the defaults)
#   --stack NAME         stack name (default: bestix)
#   --tag TAG            image tag instead of the newest sha- tag
#   --swarm-init         non-interactive: run `docker swarm init` when no swarm is active
#   --skip-checks        skip the database connection check
#   --no-deploy          write env file and create secrets only
#   --dry-run            no docker calls; writes the env file to a temporary directory and shows the plan
#   --yes                do not ask for the final confirmation
# Secret values are never written to the env file. Only a newly generated data key is printed, once, to be kept.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
ENV_FILE=""; ANSWERS_FILE=""; NONINTERACTIVE=0; STACK_ARG=""; TAG_ARG=""; SWARM_INIT=0; SKIP_CHECKS=0; NO_DEPLOY=0; DRY=0; YES=0; RECONFIGURE=0
# shellcheck source=secrets.sh
. "$SCRIPT_DIR/secrets.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --env-file) need_value "$@"; ENV_FILE="$2"; shift 2 ;;
    --answers-file) need_value "$@"; ANSWERS_FILE="$2"; shift 2 ;;
    --non-interactive) NONINTERACTIVE=1; shift ;;
    --reconfigure) RECONFIGURE=1; shift ;;
    --stack) need_value "$@"; STACK_ARG="$2"; shift 2 ;;
    --tag) need_value "$@"; TAG_ARG="$2"; shift 2 ;;
    --swarm-init) SWARM_INIT=1; shift ;;
    --skip-checks) SKIP_CHECKS=1; shift ;;
    --no-deploy) NO_DEPLOY=1; shift ;;
    --dry-run) DRY=1; shift ;;
    --yes|-y) YES=1; shift ;;
    -h|--help) sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unbekannte Option: $1 (siehe --help)" >&2; exit 64 ;;
  esac
done
[ -n "$ENV_FILE" ] || ENV_FILE="$(env_default_file "$REPO_ROOT")"

say() { printf '%s\n' "$*"; }
die() { echo "Fehler: $*" >&2; exit 1; }
# shellcheck source=lib.sh
. "$SCRIPT_DIR/lib.sh"

# ---------------------------------------------------------------- answers: defaults < env file < answers file
KEYS="BESTIX_STACK BESTIX_IMAGE_TAG BESTIX_PORT APP_REPLICAS DB_HOST DB_PORT DB_NAME DB_USER BESTIX_PUBLIC_URL
BESTIX_TRUSTED_PROXIES DB_PASSWORD_SECRET DATA_KEY_SECRET"
for k in $KEYS; do printf -v "$k" '%s' ''; done
ADMIN_EMAIL=""; ADMIN_NAME=""; DB_PASSWORD=""; DATA_KEY=""; BESTIX_DATA_KEY=""; SWARM_ADVERTISE_ADDR=""; CHECK_NETWORK=""
read_kv() { # file allowed-names...
  local file="$1" line key val; shift
  local allowed=" $* "
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    case "$line" in ''|'#'*) continue ;; *=*) ;; *) continue ;; esac
    key="${line%%=*}"; val="${line#*=}"
    [[ "$allowed" == *" $key "* ]] || continue
    case "$val" in \"*\") val="${val:1:${#val}-2}" ;; \'*\') val="${val:1:${#val}-2}" ;; esac
    printf -v "$key" '%s' "$val"
  done < "$file"
}
# BESTIX_DATA_KEY: a .env of the Compose way keeps its key, so the stored data stays readable.
# shellcheck disable=SC2086
[ ! -f "$ENV_FILE" ] || read_kv "$ENV_FILE" $KEYS BESTIX_DATA_KEY
if [ -n "$ANSWERS_FILE" ]; then
  [ -f "$ANSWERS_FILE" ] || die "Antwortdatei nicht gefunden: $ANSWERS_FILE"
  # shellcheck disable=SC2086
  read_kv "$ANSWERS_FILE" $KEYS ADMIN_EMAIL ADMIN_NAME DB_PASSWORD DATA_KEY SWARM_ADVERTISE_ADDR CHECK_NETWORK
fi
DATA_KEY="${DATA_KEY:-$BESTIX_DATA_KEY}"
[ -z "$STACK_ARG" ] || BESTIX_STACK="$STACK_ARG"
[ -z "$TAG_ARG" ] || BESTIX_IMAGE_TAG="$TAG_ARG"
BESTIX_STACK="${BESTIX_STACK:-bestix}"; BESTIX_PORT="${BESTIX_PORT:-8080}"; DB_PORT="${DB_PORT:-3306}"
DB_NAME="${DB_NAME:-bestix}"; DB_USER="${DB_USER:-bestix}"; APP_REPLICAS="${APP_REPLICAS:-2}"
BESTIX_PUBLIC_URL="${BESTIX_PUBLIC_URL%/}"
[[ "$BESTIX_STACK" =~ ^[a-z][a-z0-9-]{0,30}$ ]] || die "Ungültiger Stack-Name: $BESTIX_STACK"
DB_PASSWORD_SECRET="${DB_PASSWORD_SECRET:-${BESTIX_STACK}_db_password}"
DATA_KEY_SECRET="${DATA_KEY_SECRET:-${BESTIX_STACK}_data_key}"

have_secret() { [ "$DRY" = 0 ] && docker secret inspect "$1" >/dev/null 2>&1; }

# Prints what is wrong with the current values (one line per problem); empty when everything can be installed.
problems() {
  local k
  for k in $KEYS; do
    case "${!k}" in *[\$\`\\\"\']*) echo "$k: ohne \$, \`, \\ und Anführungszeichen." ;; esac
  done
  [ -n "$DB_HOST" ] || echo "Datenbank: der Host fehlt."
  [[ "$DB_HOST" != *example.internal ]] || echo "Datenbank: der Host ist noch der Platzhalter."
  [[ "$DB_HOST$DB_NAME$DB_USER" != *[[:space:]]* ]] || echo "Datenbank: Host, Name und Benutzer ohne Leerzeichen."
  [[ "$DB_PORT" =~ ^[0-9]{1,5}$ ]] || echo "Datenbank: der Port muss eine Zahl sein."
  [[ "$BESTIX_PORT" =~ ^[0-9]{1,5}$ ]] || echo "Zugriff: der Port muss eine Zahl sein."
  [[ "$BESTIX_PUBLIC_URL" =~ ^https?://[A-Za-z0-9.-]+(:[0-9]{1,5})?$ ]] || echo "Zugriff: Adresse wie https://tickets.example.test (ohne Pfad)."
  [ -n "$DB_PASSWORD" ] || have_secret "$DB_PASSWORD_SECRET" || [ "$DRY" = 1 ] || echo "Datenbank: das Passwort fehlt."
  [ -z "$DATA_KEY" ] || [[ "$DATA_KEY" =~ ^[0-9A-Fa-f]{64}$ ]] || echo "Datenschlüssel: 64 Hexadezimalzeichen (leer: wird erzeugt)."
  if [ -n "$ADMIN_EMAIL$ADMIN_NAME" ]; then
    [[ "$ADMIN_EMAIL" =~ ^[^[:space:]@]+@[^[:space:]]+$ ]] || echo "Erste Person: die E-Mail-Adresse sieht nicht richtig aus."
    [[ "$ADMIN_NAME" =~ [^[:space:]] ]] && [ "${#ADMIN_NAME}" -le 100 ] || echo "Erste Person: Name mit höchstens 100 Zeichen."
  fi
}

# Signs in to the database once; prints the database's own message on failure. Nothing to do without a new password.
DB_CHECKED=""
db_check() {
  [ "$DRY" = 0 ] && [ "$SKIP_CHECKS" = 0 ] && [ -n "$DB_PASSWORD" ] || return 0
  local now="$DB_USER@$DB_HOST:$DB_PORT/$DB_NAME $DB_PASSWORD" out
  [ "$now" != "$DB_CHECKED" ] || return 0
  say "Datenbank-Anmeldung prüfen ($DB_USER@$DB_HOST:$DB_PORT/$DB_NAME) ..." >&2
  out="$(MYSQL_PWD="$DB_PASSWORD" docker run -q --rm ${CHECK_NETWORK:+--network "$CHECK_NETWORK"} -e MYSQL_PWD \
    mariadb:11 mariadb -h "$DB_HOST" -P "$DB_PORT" -u "$DB_USER" --skip-ssl "$DB_NAME" -N -e 'select 1' 2>&1)" \
    || { printf '%s\n' "$out" | tail -n 4; return 1; }
  DB_CHECKED="$now"
}

# ---------------------------------------------------------------- menu
wt() { "$UI" --backtitle "Bestix (Swarm): Einrichtung" "${BUTTONS[@]}" "$@" 3>&1 1>&2 2>&3; }
input() { # variable title text
  local v; v="$(wt --title "$2" --inputbox "$3" 12 74 "${!1}")" || return 1
  printf -v "$1" '%s' "$v"
}
password() { # variable title text; empty input keeps the old value
  local a b
  a="$(wt --title "$2" --passwordbox "$3" 12 74)" || return 1
  [ -n "$a" ] || return 0
  b="$(wt --title "$2" --passwordbox "Zur Sicherheit noch einmal:" 10 74)" || return 1
  if [ "$a" = "$b" ]; then printf -v "$1" '%s' "$a"; else wt --title "$2" --msgbox "Die Eingaben stimmen nicht überein. Nichts übernommen." 9 60 || true; fi
}
shown() { if [ -n "$1" ]; then printf '%s' "$1"; else printf '%s' "${2:-fehlt noch}"; fi; }
menu() {
  local choice="1" p
  command -v whiptail >/dev/null 2>&1 && UI=whiptail || { command -v dialog >/dev/null 2>&1 && UI=dialog; } \
    || die "whiptail (oder dialog) fehlt: apt install whiptail. Ohne Menü: --non-interactive --answers-file DATEI"
  local s=button; [ "$UI" = whiptail ] || s=label
  BUTTONS=("--ok-$s" OK "--cancel-$s" Zurück "--yes-$s" Ja "--no-$s" Nein)
  local cancel="--cancel-$s" errf
  errf="$(mktemp)"
  [ -t 0 ] || die "keine Terminal-Eingabe: --non-interactive mit --answers-file verwenden"
  while :; do
    choice="$(wt --title "Bestix einrichten" "$cancel" Abbrechen --default-item "$choice" --menu "Bereiche ausfüllen, dann Installieren." 18 76 5 \
      1 "Datenbank      $(shown "$DB_HOST")" \
      2 "Zugriff        $(shown "$BESTIX_PUBLIC_URL")" \
      3 "Erste Person   $(shown "$ADMIN_EMAIL" "keine neue")" \
      I "Installieren")" || die "abgebrochen; es wurde nichts geändert"
    case "$choice" in
      1) input DB_HOST "Datenbank" "Host der MariaDB (von allen Swarm-Knoten erreichbar):" || continue
         input DB_PORT "Datenbank" "Port:" || continue
         input DB_NAME "Datenbank" "Name der Datenbank (sie muss schon existieren):" || continue
         input DB_USER "Datenbank" "Benutzer:" || continue
         password DB_PASSWORD "Datenbank" "Passwort des Benutzers$(have_secret "$DB_PASSWORD_SECRET" && echo ' (leer lassen: vorhandenes behalten)'):" || continue ;;
      2) input BESTIX_PUBLIC_URL "Zugriff" "Öffentliche Adresse hinter dem TLS-Proxy, z. B. https://tickets.example.test:" || continue
         BESTIX_PUBLIC_URL="${BESTIX_PUBLIC_URL%/}"
         input BESTIX_PORT "Zugriff" "Port auf diesem Server, auf den der Proxy zeigt:" || continue ;;
      3) input ADMIN_EMAIL "Erste Person" "E-Mail-Adresse der ersten Person mit Zugang (leer: keine neue anlegen):" || continue
         [ -n "$ADMIN_EMAIL" ] || { ADMIN_NAME=""; continue; }
         input ADMIN_NAME "Erste Person" "Name dieser Person:" || continue ;;
      I) p="$(problems)"
         if [ -n "$p" ]; then wt --title "Noch nicht vollständig" --msgbox "$p" 16 76 || true; continue; fi
         if ! db_check >"$errf"; then
           wt --title "Datenbank nicht erreichbar" --msgbox "Die Anmeldung an der Datenbank ist fehlgeschlagen. Deine Eingaben bleiben erhalten; bitte unter Datenbank korrigieren.\n\n$(cat "$errf")" 18 76 || true
           choice=1; continue
         fi
         p="Jetzt installieren?\n\nStack: $BESTIX_STACK\nDatenbank: $DB_USER@$DB_HOST:$DB_PORT/$DB_NAME\nAdresse: $BESTIX_PUBLIC_URL (Port $BESTIX_PORT)"
         [ "$YES" = 1 ] || wt --title "Installieren" --yesno "$p" 16 70 || continue
         rm -f "$errf"
         return 0 ;;
    esac
  done
}

# ---------------------------------------------------------------- preflight
if [ "$DRY" = 0 ]; then
  command -v docker >/dev/null 2>&1 || die "docker fehlt"
  docker info >/dev/null 2>&1 || die "Docker-Daemon nicht erreichbar"
  case "$(docker info --format '{{.Swarm.LocalNodeState}}')" in
    active) [ "$(docker info --format '{{.Swarm.ControlAvailable}}')" = true ] || die "dieser Knoten ist ein Swarm-Worker; auf einem Manager ausführen" ;;
    inactive)
      if [ "$SWARM_INIT" = 0 ]; then
        if [ "$NONINTERACTIVE" = 1 ] || [ ! -t 0 ]; then die "kein aktiver Swarm; mit --swarm-init erlauben"; fi
        printf "Docker Swarm ist nicht aktiv. Jetzt 'docker swarm init' ausführen? [j/N] "; read -r a
        case "$a" in j|J|y|Y) ;; *) die "ohne Swarm kein Deploy" ;; esac
      fi
      docker swarm init ${SWARM_ADVERTISE_ADDR:+--advertise-addr "$SWARM_ADVERTISE_ADDR"} >/dev/null
      say "Swarm initialisiert." ;;
    *) die "unerwarteter Swarm-Status" ;;
  esac
fi

if [ "$NONINTERACTIVE" = 0 ] && [ "$RECONFIGURE" = 0 ] && [ -f "$ENV_FILE" ] && [ -z "$(problems)" ]; then
  say "Vorhandene $ENV_FILE wird verwendet (Werte ändern: deploy/swarm/settings.sh oder setup.sh --reconfigure)."
elif [ "$NONINTERACTIVE" = 0 ]; then
  menu
fi
p="$(problems)"; [ -z "$p" ] || die "$p"

# ---------------------------------------------------------------- image tag
IMAGE_BASE="$(stack_image_base)"; REPO="${IMAGE_BASE#ghcr.io/}"
if [ -z "$BESTIX_IMAGE_TAG" ]; then
  # A fixed state, never `latest`: only then is it known later what ran before an update.
  if [ "$DRY" = 1 ]; then BESTIX_IMAGE_TAG=latest
  else
    command -v curl >/dev/null 2>&1 || die "curl wird benötigt, um den neuesten Stand zu finden (oder --tag angeben)"
    find_newest_sha_tag; BESTIX_IMAGE_TAG="$TAG"
  fi
fi
[[ "$BESTIX_IMAGE_TAG" =~ ^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$ ]] || die "Ungültiger Image-Tag: $BESTIX_IMAGE_TAG"

# ---------------------------------------------------------------- database check
db_check || die "Anmeldung an der Datenbank fehlgeschlagen (Meldung oben). Nichts geändert; mit --skip-checks überspringbar."

# ---------------------------------------------------------------- env file
TARGET="$ENV_FILE"; [ "$DRY" = 0 ] || TARGET="$(mktemp -d)/.env"
write_env() {
  local tmp k line key
  tmp="$(umask 077; mktemp "${TARGET}.XXXXXX")"
  {
    echo "# Written by deploy/swarm/setup.sh. No secret values in this file; change values with deploy/swarm/settings.sh."
    for k in $KEYS; do
      [ -n "${!k}" ] || continue
      case "${!k}" in *[\$\`\\\"\']*) echo "Fehler: $k enthält nicht erlaubte Zeichen." >&2; return 1 ;; esac
      case "${!k}" in *[[:space:]]*) printf '%s="%s"\n' "$k" "${!k}" ;; *) printf '%s=%s\n' "$k" "${!k}" ;; esac
    done
    # Lines of an existing file that this script does not own are kept.
    if [ -f "$ENV_FILE" ]; then
      while IFS= read -r line || [ -n "$line" ]; do
        case "$line" in '# Written by deploy/swarm/setup.sh'*) continue ;; esac
        if [[ "$line" =~ ^([A-Z_][A-Z0-9_]*)= ]]; then
          key="${BASH_REMATCH[1]}"; [[ " $(echo $KEYS) " != *" $key "* ]] || continue
        fi
        printf '%s\n' "$line"
      done < "$ENV_FILE"
    fi
  } > "$tmp" || { rm -f "$tmp"; exit 1; }
  if [ -f "$TARGET" ] && ! cmp -s "$tmp" "$TARGET"; then cp -p "$TARGET" "${TARGET}.bak"; chmod 600 "${TARGET}.bak"; fi
  mv "$tmp" "$TARGET"; chmod 600 "$TARGET"
}
write_env
say "Env-Datei geschrieben: $TARGET (Modus 600)"
if [ "$DRY" = 1 ]; then
  say "Trockenlauf: würde die Swarm-Secrets anlegen, die Datenbank migrieren, Image-Tag $BESTIX_IMAGE_TAG ausrollen und Port $BESTIX_PORT prüfen."
  exit 0
fi

# ---------------------------------------------------------------- secrets
create_secret() { # name value
  [ -n "$2" ] || return 0
  if have_secret "$1"; then say "Secret $1 ist schon da und bleibt unverändert (ändern: settings.sh)."; return 0; fi
  printf '%s' "$2" | docker secret create "$1" - >/dev/null
  say "Secret $1 angelegt."
}
create_secret "$DB_PASSWORD_SECRET" "$DB_PASSWORD"
if ! have_secret "$DATA_KEY_SECRET" && [ -z "$DATA_KEY" ]; then
  DATA_KEY="$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')"
  say "Neuer Datenschlüssel. Er verschlüsselt die Käuferdaten; ohne ihn sind sie verloren, und aus dem Swarm lässt er sich nicht mehr auslesen."
  say "Jetzt getrennt von den Sicherungen aufbewahren (wird nicht noch einmal angezeigt):"
  printf '\n    %s\n\n' "$DATA_KEY"
fi
create_secret "$DATA_KEY_SECRET" "$DATA_KEY"
[ "$NO_DEPLOY" = 0 ] || { say "--no-deploy: Env-Datei und Secrets sind bereit."; [ -z "$ADMIN_EMAIL" ] || say "Die erste Person danach anlegen: deploy/swarm/admin.sh create --email ADRESSE --name NAME --admin"; exit 0; }

# ---------------------------------------------------------------- deploy
say "Datenbank migrieren und ausrollen ..."
(
  set -a
  # shellcheck disable=SC1090
  . "$ENV_FILE"
  set +a
  export STACK="$BESTIX_STACK"
  "$REPO_ROOT/scripts/swarm-deploy.sh"
)
wait_for_rollout "${BESTIX_STACK}_backend" 600

# ---------------------------------------------------------------- check
ok=0
for _ in $(seq 1 30); do
  curl -fsS -m 5 -o /dev/null "http://127.0.0.1:${BESTIX_PORT}/ready" 2>/dev/null && { ok=1; break; }
  sleep 2
done
[ "$ok" = 1 ] || die "Die Weboberfläche antwortet noch nicht auf Port $BESTIX_PORT: docker service ps ${BESTIX_STACK}_backend; docker service logs ${BESTIX_STACK}_backend"

# ---------------------------------------------------------------- first account
if [ -n "$ADMIN_EMAIL" ]; then
  STACK="$BESTIX_STACK" "$SCRIPT_DIR/admin.sh" create --email "$ADMIN_EMAIL" --name "$ADMIN_NAME" --admin \
    || say "Person nicht angelegt. Nachholen: deploy/swarm/admin.sh create --email ADRESSE --name NAME --admin"
fi
say "Nächste Schritte: TLS-Proxy auf Port $BESTIX_PORT zeigen lassen ($BESTIX_PUBLIC_URL); Sicherung einrichten (scripts/backup-db.sh); Updates mit deploy/swarm/update.sh."
say "Fertig: Bestix läuft auf Port $BESTIX_PORT."

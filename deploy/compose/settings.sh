#!/usr/bin/env bash
# Zeigt und ändert die Werte in .env, die der Server selbst braucht. Alles andere steht in der Oberfläche unter
# „Einstellungen“. Vor jedem Speichern bleibt die bisherige Datei als .env.bak.JJJJMMTT-HHMMSS.XXXXXX erhalten.
# Wirksam wird eine Änderung mit deploy/compose/update.sh --redeploy.
#
# Aufruf: deploy/compose/settings.sh [Optionen]
#   ohne Option        Werte zeigen
#   --set NAME=WERT    Wert setzen (mehrfach möglich)
#   --check            Werte prüfen
# Namen: BESTIX_PUBLIC_URL, BESTIX_PORT, BESTIX_TRUSTED_PROXIES (Proxy-Adressen, durch Komma getrennt; darf leer sein)
set -euo pipefail
# shellcheck source=deploy/compose/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

KEYS="BESTIX_PUBLIC_URL BESTIX_PORT BESTIX_TRUSTED_PROXIES"

# The same judgement as src/proxy.rs (tests/scripts.rs compares both): the service does not start on anything else.
ipv4() {
  local o='(25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9])'
  [[ $1 =~ ^$o(\.$o){3}$ ]]
}
ipv6() {
  local a=$1 h='[0-9A-Fa-f]{1,4}' list group count=0 IFS=:
  if [[ $a == *.* ]]; then # a dotted quad at the end stands for two groups
    { [[ $a == *:* ]] && ipv4 "${a##*:}"; } || return 1
    a="${a%:*}:0:0"
  fi
  if [[ $a != *::* ]]; then
    [[ $a =~ ^$h(:$h){7}$ ]]
    return
  fi
  list="($h(:$h)*)?"
  [[ $a =~ ^${list}::${list}$ ]] || return 1
  for group in $a; do [ -z "$group" ] || count=$((count + 1)); done
  [ "$count" -le 7 ]
}
proxies() { # comma separated addresses, may be empty
  local item rest="$1,"
  [[ $1 != *$'\n'* ]] || return 1
  while [ -n "$rest" ]; do
    item="${rest%%,*}" rest="${rest#*,}"
    item="${item#"${item%%[![:space:]]*}"}"
    item="${item%"${item##*[![:space:]]}"}"
    [ -z "$item" ] || ipv4 "$item" || ipv6 "$item" || return 1
  done
}

hint() { # KEY
  [ "$1" != BESTIX_TRUSTED_PROXIES ] || echo ". Erwartet: einzelne IP-Adressen, durch Komma getrennt"
}
valid() { # KEY VALUE
  case "$1" in
    BESTIX_PUBLIC_URL) [[ $2 =~ ^https?://[A-Za-z0-9._:-]+/?$ ]] ;;
    BESTIX_PORT) [[ $2 =~ ^[0-9]{1,5}$ ]] && [ "$2" -ge 1 ] && [ "$2" -le 65535 ] ;;
    BESTIX_TRUSTED_PROXIES) proxies "$2" ;;
    *) fail "unbekannter Name $1 (möglich: $KEYS)" ;;
  esac
}

CHECK=0 CHANGES=()
while [ $# -gt 0 ]; do
  case "$1" in
    --set) { [ $# -ge 2 ] && [[ $2 == *=* ]]; } || fail "--set braucht NAME=WERT"; CHANGES+=("$2"); shift 2 ;;
    --check) CHECK=1; shift ;;
    -h|--help) sed -n '2,/^set -euo/{/^#/p;}' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) fail "unbekannte Option $1 (--help)" ;;
  esac
done
need_env

# Everything is checked before anything is written.
for change in ${CHANGES[@]+"${CHANGES[@]}"}; do
  valid "${change%%=*}" "${change#*=}" || fail "Ungültiger Wert für ${change%%=*}: ${change#*=} (nichts geändert)$(hint "${change%%=*}")"
done
if [ "${#CHANGES[@]}" -gt 0 ]; then
  backup="$(mktemp "$ENV_FILE.bak.$(date +%Y%m%d-%H%M%S).XXXXXX")" # unique also within one second, mode 600
  cp "$ENV_FILE" "$backup"
  for change in "${CHANGES[@]}"; do
    value="${change#*=}"
    [ "${change%%=*}" != BESTIX_PUBLIC_URL ] || value="${value%/}"
    set_env "${change%%=*}" "$value"
  done
  echo "Gespeichert. Bisherige Werte: $backup"
  echo "Wirksam mit: deploy/compose/update.sh --redeploy"
fi

if [ "$CHECK" = 1 ]; then
  for key in $KEYS; do
    valid "$key" "$(env_value "$key")" || fail "Ungültiger Wert für $key in $ENV_FILE: $(env_value "$key")$(hint "$key")"
  done
  echo "Werte in Ordnung"
elif [ "${#CHANGES[@]}" = 0 ]; then
  for key in $KEYS; do echo "$key=$(env_value "$key")"; done
  echo "Ändern: deploy/compose/settings.sh --set NAME=WERT (--help)"
fi

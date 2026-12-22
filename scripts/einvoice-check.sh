#!/usr/bin/env bash
# Validates the electronic invoices of the tests with Mustang (schema and EN 16931 / XRechnung rules, PDF/A).
# Needs Java. Usage: scripts/einvoice-check.sh [Ordner mit den Dateien aus EINVOICE_OUT]
set -euo pipefail
cd "$(dirname "$0")/.."
folder="${1:-test-results/einvoice}"
version=2.27.0
sha1=c2c880c6dc509062366e8e461684dd8a6b24a14b
jar="${MUSTANG_JAR:-test-results/Mustang-CLI-$version.jar}"
if [ ! -f "$jar" ]; then
  mkdir -p "$(dirname "$jar")"
  curl -fsSL -o "$jar" "https://repo1.maven.org/maven2/org/mustangproject/Mustang-CLI/$version/Mustang-CLI-$version.jar"
fi
[ "$(shasum "$jar" | cut -d' ' -f1)" = "$sha1" ] || { echo "Prüfsumme von $jar stimmt nicht." >&2; exit 1; }
count=0 failed=0
for file in "$folder"/*.pdf "$folder"/*.xml; do
  [ -f "$file" ] || continue
  count=$((count + 1))
  report="$(java -Xmx1g -jar "$jar" --action validate --no-notices --source "$file" 2>/dev/null)" || true
  if grep -q '<summary status="valid"/>' <<<"$(tail -5 <<<"$report")"; then
    echo "gültig:   $(basename "$file")"
  else
    echo "UNGÜLTIG: $(basename "$file")"
    grep -E '<(error|exception)|status="' <<<"$report" | head -20
    failed=1
  fi
done
[ "$count" -gt 0 ] || { echo "Keine Rechnungen in $folder." >&2; exit 1; }
exit "$failed"

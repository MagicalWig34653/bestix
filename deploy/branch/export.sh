#!/usr/bin/env bash
# Writes the operating files (no source code) into a folder; the branch `deploy` holds exactly this.
set -euo pipefail
cd "$(dirname "$0")/../.."
target="${1:?target folder}"
mkdir -p "$target/deploy/compose" "$target/deploy/swarm" "$target/deploy/proxy" "$target/docs" "$target/scripts"
cp deploy/compose/*.sh deploy/compose/compose.yaml "$target/deploy/compose/"
cp deploy/swarm/*.sh deploy/swarm/stack.yaml deploy/swarm/*.tsv "$target/deploy/swarm/"
cp scripts/swarm-deploy.sh scripts/backup-db.sh scripts/restore-db.sh scripts/db-common.sh "$target/scripts/"
cp deploy/proxy/nginx.conf.example "$target/deploy/proxy/"
cp deploy/branch/README.md "$target/README.md"
cp docs/BETRIEB.md "$target/docs/"
cp .env.example LICENSE NOTICE "$target/"
printf '.env\n.env.*\n!.env.example\nbackups/\n' > "$target/.gitignore"

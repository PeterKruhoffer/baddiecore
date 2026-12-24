#!/usr/bin/env bash
# Runs the pilot's CMS on port 4100. Secrets live outside the repository.
set -euo pipefail
cd "$(dirname "$0")/../.."
source ~/.config/pilot-magazine/env
# An orb's project environment may hold BADDIE_* values meant for another installation.
for name in $(compgen -e | grep '^BADDIE_'); do unset "$name"; done
portal() { jq -r '.links[0].url' ".amp/portals/$1.json" | sed 's#/$##'; }
mkdir -p ~/.local/share/pilot-magazine/media

export DATABASE_URL="mysql://pilot:$PILOT_MYSQL_PASSWORD@127.0.0.1:3310/pilot"
export BADDIE_BIND=127.0.0.1:4100
export BADDIE_ORIGIN; BADDIE_ORIGIN=$(portal pilot-site)
export BADDIE_PREVIEW_URL; BADDIE_PREVIEW_URL=$(portal pilot-site)/cms-preview
export BADDIE_ADMIN_PASSWORD=$PILOT_ADMIN_PASSWORD
export BADDIE_CONTENT_API_KEY=$PILOT_CONTENT_KEY
export BADDIE_COMPONENT_API_KEY=$PILOT_COMPONENT_KEY
export BADDIE_WEBHOOK_URL=http://127.0.0.1:4200/api/cms-webhook
export BADDIE_WEBHOOK_SECRET=$PILOT_WEBHOOK_SECRET
export BADDIE_MEDIA_STORE=file://$HOME/.local/share/pilot-magazine/media
export BADDIE_LANG=da
exec target/release/baddiecore "$@"

#!/usr/bin/env bash
# Runs the magazine on port 4200: `start.sh dev` while building it, `start.sh start` after `npm run build`.
set -euo pipefail
cd "$(dirname "$0")"
source ~/.config/pilot-magazine/env
export CMS_INTERNAL_URL=http://127.0.0.1:4100
export CMS_URL=${PUBLIC_URL:-$(jq -r ".links[0].url" ../../.amp/portals/pilot-site.json)}; CMS_URL=${CMS_URL%/}
export BADDIE_CONTENT_API_KEY=$PILOT_CONTENT_KEY BADDIE_WEBHOOK_SECRET=$PILOT_WEBHOOK_SECRET
export NEXT_TELEMETRY_DISABLED=1
exec npm run "${1:-start}"

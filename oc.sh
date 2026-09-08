#!/usr/bin/env bash
# Launch opencode with one of this repo's provider profiles.
#   ./oc.sh copilot            # TUI on GitHub Copilot models
#   ./oc.sh local run "hi"     # any extra args go straight to opencode
#   ./oc.sh openrouter agent list
# Works by pointing OPENCODE_CONFIG at agents/opencode/profiles/<name>.jsonc,
# which opencode merges on top of ~/.config/opencode/opencode.json.
set -euo pipefail
profile="${1:-}"
case "$profile" in
    copilot|local|openrouter) ;;
    *) echo "usage: oc.sh {copilot|local|openrouter} [opencode args...]" >&2; exit 2 ;;
esac
shift
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export OPENCODE_CONFIG="$repo/agents/opencode/profiles/$profile.jsonc"
if [ "$profile" = local ] && [ -z "${SPARK_BASE_URL:-}" ]; then
    echo "warning: SPARK_BASE_URL is not set; the local profile needs SPARK_BASE_URL and SPARK_API_KEY" >&2
fi
exec opencode "$@"

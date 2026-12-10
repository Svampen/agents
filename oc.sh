#!/usr/bin/env bash
# Launch opencode with one of this repo's provider profiles.
#   ./oc.sh copilot            # TUI on GitHub Copilot models
#   ./oc.sh local run "hi"     # any extra args go straight to opencode
#   ./oc.sh 5090               # local Qwen on a local RTX 5090
#   ./oc.sh openrouter debug agents
# Requires OpenCode 2 (1.x has no --standalone).
# Works by pointing OPENCODE_CONFIG at agents/opencode/profiles/<name>.jsonc,
# which opencode merges on top of ~/.config/opencode/opencode.json.
# Passes --standalone (private server): OpenCode 2's shared background service
# owns configuration and ignores OPENCODE_CONFIG.
set -euo pipefail
profile="${1:-}"
case "$profile" in
    copilot|local|5090|openrouter) ;;
    *) echo "usage: oc.sh {copilot|local|5090|openrouter} [opencode args...]" >&2; exit 2 ;;
esac
shift
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export OPENCODE_CONFIG="$repo/agents/opencode/profiles/$profile.jsonc"
# Shared OpenCode environment (OPENCODE_ENABLE_EXA, NO_PROXY handling, ...).
. "$repo/env/opencode-env.sh"
if [ "$profile" = local ] && [ -z "${SPARK_BASE_URL:-}" ]; then
    echo "warning: SPARK_BASE_URL is not set; the local profile needs SPARK_BASE_URL and SPARK_API_KEY" >&2
fi
if [ "$profile" = 5090 ] && ! curl -sf -m 2 http://127.0.0.1:8080/health >/dev/null 2>&1; then
    # Unlike the hosted profiles this one needs a process running locally, and
    # without it the failure is an opaque connection error inside the TUI.
    echo "warning: no llama-server on 127.0.0.1:8080 - run start the server first" >&2
fi
exec opencode --standalone "$@"

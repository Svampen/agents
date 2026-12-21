#!/usr/bin/env bash
# Launch opencode with one of this repo's provider profiles.
#   ./oc.sh <profile> [opencode args...]
#   ./oc.sh copilot            # TUI on the copilot profile
#   ./oc.sh openrouter debug agents   # extra args go straight to opencode
# <profile> is any <profile>.jsonc in agents/opencode/profiles/ or in the
# machine-local, gitignored agents/opencode/profiles.local/.
# Requires OpenCode 2 (1.x has no --standalone).
# Works by pointing OPENCODE_CONFIG at the profile's .jsonc file,
# which opencode merges on top of ~/.config/opencode/opencode.json.
# Passes --standalone (private server): OpenCode 2's shared background service
# owns configuration and ignores OPENCODE_CONFIG.
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
profile_dirs=("$repo/agents/opencode/profiles" "$repo/agents/opencode/profiles.local")
profile="${1:-}"
config=""
if [ -n "$profile" ] && [[ "$profile" != */* ]] && [[ "$profile" != *\\* ]] && [[ "$profile" != *..* ]]; then
    for dir in "${profile_dirs[@]}"; do
        if [ -f "$dir/$profile.jsonc" ]; then config="$dir/$profile.jsonc"; break; fi
    done
fi
if [ -z "$config" ]; then
    if [ -n "$profile" ] && [[ "$profile" != */* ]] && [[ "$profile" != *\\* ]] && [[ "$profile" != *..* ]] && [ -f "$repo/agents/src/opencode/profiles.local/$profile.jsonc" ]; then
        echo "profile $profile is defined in agents/src/opencode/profiles.local but not generated yet; run: cargo run -p agentgen" >&2
        exit 2
    fi
    avail="$(for dir in "${profile_dirs[@]}"; do (cd "$dir" 2>/dev/null && for f in *.jsonc; do [ -e "$f" ] && printf '%s ' "${f%.jsonc}"; done) || true; done)"
    echo "usage: oc.sh <profile> [opencode args...]" >&2
    echo "available profiles: ${avail:-(none)}" >&2
    exit 2
fi
shift
export OPENCODE_CONFIG="$config"
# Shared OpenCode environment (OPENCODE_ENABLE_EXA, NO_PROXY handling, ...).
. "$repo/env/opencode-env.sh"
# Warn about env vars the profile references but the shell has not set.
for name in $(grep -o '{env:[A-Za-z_][A-Za-z0-9_]*}' "$OPENCODE_CONFIG" | sed 's/^{env://; s/}$//' | sort -u); do
    if [ -z "${!name:-}" ]; then
        echo "warning: $name is not set; profile $profile uses it" >&2
    fi
done
# Warn about local servers the profile points at; a missing one otherwise shows
# up as an opaque connection error inside the TUI.
for port in $(grep -oE '"baseURL"[[:space:]]*:[[:space:]]*"https?://(127\.0\.0\.1|localhost):[0-9]+' "$OPENCODE_CONFIG" | grep -oE '[0-9]+$' | sort -u); do
    if ! curl -sf -m 2 "http://127.0.0.1:$port/health" >/dev/null 2>&1; then
        echo "warning: no server answering on 127.0.0.1:$port; start it before using profile $profile" >&2
    fi
done
exec opencode --standalone "$@"

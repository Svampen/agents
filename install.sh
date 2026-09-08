#!/usr/bin/env bash
# Link ~/.claude/agents to this repo's agents/claude. Re-running is safe.
# An existing real directory is moved aside to agents.bak-<timestamp>.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
target="$repo/agents/claude"
link="$HOME/.claude/agents"

mkdir -p "$HOME/.claude"

if [ -L "$link" ]; then
    if [ "$(readlink "$link")" = "$target" ]; then
        echo "already linked: $link -> $target"
        exit 0
    fi
    echo "replacing link $link (was -> $(readlink "$link"))"
    rm "$link"
elif [ -d "$link" ]; then
    bak="$link.bak-$(date +%Y%m%d-%H%M%S)"
    echo "moving existing directory aside: $link -> $bak"
    mv "$link" "$bak"
fi

ln -s "$target" "$link"
echo "linked: $link -> $target"
echo "start with:  claude --agent orchestrator"

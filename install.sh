#!/usr/bin/env bash
# Link ~/.claude/agents to this repo's agents/claude, then build
# agent-guard into agents/claude/bin, where the agents' PreToolUse hooks
# call it as ~/.claude/agents/bin/agent-guard. Re-running is safe.
# An existing real directory is moved aside to agents.bak-<timestamp>.
# Also links ~/.config/opencode/agents -> agents/opencode/agents, same way, and
# links the single file ~/.config/opencode/plugins/question-guard.js ->
# plugins/opencode/question-guard.js (the plugins dir itself is left alone).
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
target="$repo/agents/claude"
link="$HOME/.claude/agents"

link_dir() { # link_dir <link> <target>
    local link="$1" target="$2" bak
    mkdir -p "$(dirname "$link")"
    if [ -L "$link" ] && [ "$(readlink "$link")" = "$target" ]; then
        echo "already linked: $link -> $target"
    else
        if [ -L "$link" ]; then
            echo "replacing link $link (was -> $(readlink "$link"))"
            rm "$link"
        elif [ -d "$link" ]; then
            bak="$link.bak-$(date +%Y%m%d-%H%M%S)"
            echo "moving existing directory aside: $link -> $bak"
            mv "$link" "$bak"
        fi
        ln -s "$target" "$link"
        echo "linked: $link -> $target"
    fi
}

link_dir "$link" "$target"
link_dir "$HOME/.config/opencode/agents" "$repo/agents/opencode/agents"

link_file() { # link_file <link> <target>: like link_dir, for one file in a shared dir
    local link="$1" target="$2" bak
    mkdir -p "$(dirname "$link")"
    if [ -L "$link" ] && [ "$(readlink "$link")" = "$target" ]; then
        echo "already linked: $link -> $target"
        return
    fi
    if [ -L "$link" ]; then
        echo "replacing link $link (was -> $(readlink "$link"))"
        rm "$link"
    elif [ -e "$link" ]; then
        bak="$link.bak-$(date +%Y%m%d-%H%M%S)"
        echo "moving existing file aside: $link -> $bak"
        mv "$link" "$bak"
    fi
    ln -s "$target" "$link"
    echo "linked: $link -> $target"
}
link_file "$HOME/.config/opencode/plugins/question-guard.js" "$repo/plugins/opencode/question-guard.js"

# agent-guard: without it the hooks fail to start and guard nothing.
if command -v cargo >/dev/null 2>&1; then
    cargo build --release -p agent-guard --manifest-path "$repo/Cargo.toml"
    mkdir -p "$target/bin"
    cp "$repo/target/release/agent-guard" "$target/bin/agent-guard"
    echo "installed: $target/bin/agent-guard"
else
    echo "WARNING: cargo not found: agent-guard NOT installed, so the agents' command guard is inactive" >&2
fi

# roster mod (Claude Code plugin): local marketplace in plugins/. Both
# commands are tolerated when already added/installed.
if command -v claude >/dev/null 2>&1; then
    for cmd in "marketplace add $repo/plugins" "install roster@agents-roster"; do
        # shellcheck disable=SC2086
        if out=$(claude plugin $cmd 2>&1); then
            echo "$out"
        else
            echo "note: claude plugin $cmd exited $?, continuing. Output:"
            echo "$out"
        fi
    done
else
    echo "note: claude not on PATH: roster mod NOT installed (run: claude plugin marketplace add <repo>/plugins; claude plugin install roster@agents-roster)"
fi
echo "start with:  claude --agent orchestrator"

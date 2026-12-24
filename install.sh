#!/usr/bin/env bash
# Link ~/.claude/agents to this repo's agents/claude, then build
# agent-guard and room-asks into agents/claude/bin: the agents' PreToolUse
# hooks call ~/.claude/agents/bin/agent-guard, and the tally agent runs
# ~/.claude/agents/bin/room-asks. Re-running is safe.
# An existing real directory is moved aside to agents.bak-<timestamp>.
# Also links ~/.config/opencode/agents -> agents/opencode/agents, same way, and
# removes a question-guard.js plugin link left by an earlier version (v5.30).
# Also links ~/.claude/skills/illustrate -> skills/illustrate. One link serves
# both Claude Code and OpenCode: OpenCode also reads ~/.claude/skills
# (opencode.ai/docs/skills, "Global compatibility").
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
target="$repo/agents/claude"
link="$HOME/.claude/agents"

link_dir() { # link_dir <link> <target> [bak]
    local link="$1" target="$2" bak="${3:-}"
    mkdir -p "$(dirname "$link")"
    if [ -L "$link" ] && [ "$(readlink "$link")" = "$target" ]; then
        echo "already linked: $link -> $target"
    else
        if [ -L "$link" ]; then
            echo "replacing link $link (was -> $(readlink "$link"))"
            rm "$link"
        elif [ -d "$link" ]; then
            [ -n "$bak" ] || bak="$link.bak-$(date +%Y%m%d-%H%M%S)"
            mkdir -p "$(dirname "$bak")"
            echo "moving existing directory aside: $link -> $bak"
            mv "$link" "$bak"
        fi
        ln -s "$target" "$link"
        echo "linked: $link -> $target"
    fi
}

link_dir "$link" "$target"
link_dir "$HOME/.config/opencode/agents" "$repo/agents/opencode/agents"
# A backup inside ~/.claude/skills would load as a duplicate skill, so it goes outside.
link_dir "$HOME/.claude/skills/illustrate" "$repo/skills/illustrate" "$HOME/.claude/skills.bak-$(date +%Y%m%d-%H%M%S)/illustrate"

old_plugin="$HOME/.config/opencode/plugins/question-guard.js"
if [ -L "$old_plugin" ] && [ "$(readlink "$old_plugin")" = "$repo/plugins/opencode/question-guard.js" ]; then
    rm "$old_plugin"
    echo "removed old question-guard plugin link: $old_plugin"
fi

# agent-guard: without it the hooks fail to start and guard nothing.
if command -v cargo >/dev/null 2>&1; then
    cargo build --release -p agent-guard --manifest-path "$repo/Cargo.toml"
    mkdir -p "$target/bin"
    cp "$repo/target/release/agent-guard" "$target/bin/agent-guard"
    echo "installed: $target/bin/agent-guard"

    # room-asks: built after the guard, so a failure here never leaves the guard missing.
    # It only warns: the plugin install below must still run.
    if cargo build --release -p room-asks --manifest-path "$repo/Cargo.toml" &&
        cp "$repo/target/release/room-asks" "$target/bin/room-asks"; then
        echo "installed: $target/bin/room-asks"
    else
        echo "WARNING: room-asks NOT installed, so the tally agent cannot collect the asks" >&2
    fi
else
    echo "WARNING: cargo not found: agent-guard NOT installed, so the agents' command guard is inactive" >&2
    echo "WARNING: cargo not found: room-asks NOT installed, so the tally agent cannot collect the asks" >&2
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

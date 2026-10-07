# OpenCode agents (GitHub Copilot profile)

A self-contained install of an OpenCode agent roster: an orchestrator that
delegates to explore, researcher, analyst, coder, operator, scribe and
reviewer subagents, all running on
GitHub Copilot models. It needs `opencode` on your PATH and nothing else
(no repo checkout, no Rust).

The `oc` launcher points opencode at the bundled profile through the
`OPENCODE_CONFIG` environment variable, which opencode merges on top of your
own `~/.config/opencode/opencode.json`. Your own config is never touched. The
launcher also sets `OPENCODE_ENABLE_EXA=1` (enables the websearch tool on
non-OpenCode providers) unless you already set it.

## Install

    unzip opencode-agents-copilot.zip
    cd opencode-agents
    ./install.sh

This copies the bundle to `${XDG_DATA_HOME:-$HOME/.local/share}/opencode-agents`
and symlinks `~/.local/bin/oc` to the launcher. An existing `~/.local/bin/oc`
that is not ours is moved to `oc.bak-<timestamp>`. If `~/.local/bin` is not on
your PATH the installer says so.

## First run

    oc

Then, once, type `/connect` and choose GitHub Copilot. Any arguments go
straight to opencode (`oc run "hi"`, `oc agent list`).

## Models

The profile uses these GitHub Copilot models: `claude-opus-5.5` (orchestrator),
`claude-sonnet-5.5` (coder, reviewer, analyst, researcher, operator) and
`claude-haiku-4.5` (explore, scribe, small model). If a model is missing from the picker, an organization admin may
need to enable it in the Copilot policy settings.

## Update

Download a newer zip and run its `./install.sh`; it replaces the previous
install of this bundle.

## Uninstall

    ./install.sh --uninstall

Removes the install directory and the `oc` symlink, nothing else. Any
`oc.bak-*` backup is left for you.

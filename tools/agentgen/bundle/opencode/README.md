# OpenCode agents (GitHub Copilot)

An OpenCode agent roster installed as global agent files: two primary agents
(orchestrator, director) that delegate to explore, researcher, analyst, coder,
operator, scribe and reviewer subagents, all on GitHub Copilot models. It needs
`opencode` on your PATH and nothing else.

## What it installs

    unzip opencode-agents-copilot.zip
    cd opencode-agents
    ./install.sh

- The nine agent files go into `~/.config/opencode/agents/` (or
  `$XDG_CONFIG_HOME/opencode/agents/` if you set it). They are merged into the
  directory, never replacing it. A manifest with checksums
  (`.opencode-agents-manifest`) records what was installed. A file of yours with
  the same name, or an installed file you edited, is copied to
  `<name>.md.bak-<timestamp>` before being overwritten.
- The `oc` launcher goes to `${XDG_DATA_HOME:-$HOME/.local/share}/opencode-agents/bin/oc`,
  and `~/.local/bin/oc` is symlinked to it. An existing `oc` there that is not
  ours is backed up. If `~/.local/bin` is not on your PATH the installer says so.
  `oc` sets `OPENCODE_ENABLE_EXA=1` (websearch on non-OpenCode providers) unless
  you already set it, then runs `opencode` with your arguments.

Your `~/.config/opencode/opencode.json` is never touched.

## First run

    oc

Then, once, type `/connect` and choose GitHub Copilot. Tab switches between the
two primary agents, orchestrator and director.

## Models

orchestrator and director: `github-copilot/claude-opus-5.5`. coder, reviewer,
analyst, researcher and operator: `claude-sonnet-5.5`. explore and scribe:
`claude-haiku-4.5`. If a model is missing from the picker, an organization
admin may need to enable it in the Copilot policy settings.

## In Skein

- Pick agent `director` for a main-branch room and `orchestrator` for worktree
  rooms.
- Skein's own agent API (the `skein_*` tools) is injected automatically.
- Add `OPENCODE_ENABLE_EXA=1` to Skein's extra environment settings so the
  researcher's websearch works.

## Scope

The roster is global: it applies to every opencode session on this machine.
Profile-level settings such as `small_model` and the default agent are not
included; set them in your own `opencode.json` if you want them.

## Update

Download a newer zip and run its `./install.sh`. Unedited files are replaced,
files no longer in the bundle are removed, edited files are backed up.

## Uninstall

    ./install.sh --uninstall

Removes the manifest-tracked agent files that are unmodified, the launcher and
the `oc` symlink. Files you edited, your own agents and all `.bak-*` backups are
left in place.

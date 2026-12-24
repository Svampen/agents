# OpenCode agents (GitHub Copilot)

An OpenCode agent roster installed as global agent files: three primary agents
(orchestrator, director, liaison) that delegate to explore, researcher, analyst, coder,
operator, scribe, reviewer and tally subagents, all on GitHub Copilot models. Installing it
and running the orchestrator and subagents needs `opencode` on your PATH and
nothing else.

[Skein](https://github.com/timeloop-vault/skein) is optional. It is a desktop IDE
(a prototype) that runs coding agents in rooms, each pinned to a folder and a
task. Only the director and liaison need it, because they work through its
tools; the orchestrator and the subagents work without it. The Skein notes below
apply only if you use it.

## What it installs

    unzip opencode-agents-copilot.zip
    cd opencode-agents
    ./install.sh

On Windows (tested on Windows PowerShell 5.1), from the unzipped folder:

    powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1

Flags: `-Uninstall`, `-NoGlobalConfig`. The agents install as below, into
`~\.config\opencode\agents` (`$env:XDG_CONFIG_HOME\opencode\agents` if set) with the same semantics
and backups as install.sh, but the manifest uses SHA256 where install.sh uses
`cksum`, so the two installers' manifests are not interchangeable: don't
alternate between install.sh (e.g. from Git Bash) and install.ps1 on one
machine, or every agent file is backed up. The launcher
`oc.ps1`/`oc.cmd` and `opencode-env.ps1` go to
`%LOCALAPPDATA%\opencode-agents\bin`. The installer never edits PATH,
environment variables or `$PROFILE`; it prints the commands to run instead.

- The installer refuses to run if `~/.config/opencode/agents` is a link (for
  example a repo checkout's symlink); the bundle is for machines without one.
- The agent files go into `~/.config/opencode/agents/` (or
  `$XDG_CONFIG_HOME/opencode/agents/` if you set it). They are merged into the
  directory, never replacing it. A manifest with checksums
  (`.opencode-agents-manifest`) records what was installed. A file of yours with
  the same name, or an installed file you edited, is copied to
  `<name>.md.bak-<timestamp>` before being overwritten.
- The `oc` launcher goes to `${XDG_DATA_HOME:-$HOME/.local/share}/opencode-agents/bin/oc`,
  and `~/.local/bin/oc` is symlinked to it. An existing `oc` there that is not
  ours is backed up. If `~/.local/bin` is not on your PATH the installer says so.
  `oc` sources `opencode-env.sh` (installed next to it), then runs `opencode`
  with your arguments. The snippet sets, only when unset,
  `OPENCODE_ENABLE_EXA=1` (websearch on non-OpenCode providers) and
  `OPENCODE_DISABLE_AUTOUPDATE=1`.
- The `illustrate` skill is installed to `${XDG_CONFIG_HOME:-$HOME/.config}/opencode/skills/illustrate/`,
  replacing only that folder (one not installed by this bundle is moved to
  `opencode/skills.bak-<timestamp>/illustrate`, outside the scanned skills folder).
  OpenCode also reads `~/.claude/skills`, so if `~/.claude/skills/illustrate`
  already exists the installer skips the copy and prints a note.

## Global config

`global.json` (in the bundle) holds settings every OpenCode session should
have: `share: "disabled"`, `autoupdate: false`, the Hindsight MCP server
(`{env:HINDSIGHT_MCP_URL}`, `{env:HINDSIGHT_API_KEY}`; set both in your shell)
and a `hindsight_*` deny for OpenCode's built-in agents (the roster agents carry
their own rules). The installer merges it into
`${XDG_CONFIG_HOME:-$HOME/.config}/opencode/opencode.json`:

- No `opencode.json`: `global.json` is written there.
- Existing `opencode.json`: needs `jq`; merged with **your values winning**
  (a `mcp.hindsight` or `share` you already set stays). A backup
  `opencode.json.bak.<UTC timestamp>` is made first, and nothing is written (no
  backup) if the file is already up to date, so re-running is safe. Without
  `jq` the installer tells you to merge by hand.
- `opencode.jsonc` present: left alone (comments make a safe merge impossible);
  the installer prints the `global.json` path to merge by hand.
- `./install.sh --no-global-config` (Windows: `-NoGlobalConfig`) skips all of this.

`install.ps1` merges the same way (backup, your values win, `mcp.hindsight`
only if absent, `opencode.jsonc` left alone) and needs no `jq`. An
`opencode.json` containing comments is refused and left untouched; merge it by
hand. The file is rewritten by PowerShell's JSON serializer, so formatting
changes but content is preserved (`<>&'` may appear as `\u003c`-style
escapes; same content).

A bundle built with `--copilot-only` also sets `enabled_providers` to
`["github-copilot"]`.

## Shell environment (recommended)

Source the snippet from your shell profile so Skein harnesses, which inherit
your login-shell environment, get the same settings as `oc`:

    echo '. "${XDG_DATA_HOME:-$HOME/.local/share}/opencode-agents/bin/opencode-env.sh"' >> ~/.zshrc   # or ~/.bashrc

It is idempotent and quiet. Behind a corporate HTTP proxy it also adds the
Copilot hosts to `NO_PROXY`/`no_proxy` while the VPN is off (Copilot streaming
hangs through the proxy without it) and leaves them alone while it is on. It
reads `OC_VPN_PROBE` (a command that exits 0 when the VPN is on, e.g.
`OC_VPN_PROBE='host intranet.example.com >/dev/null'`; default on macOS: the
default route goes via a `utun*` interface), `OC_NO_PROXY_EXTRA` (comma list of
your own domains to bypass) and `OC_NO_PROXY_TOGGLE=0` (disable). Set these
before the `. ...` line.

On Windows, Skein does not source `$PROFILE` and runs no login-shell probe;
harnesses inherit Skein's environment from launch (only PATH is re-read live).
Set the variables in Skein Settings > extra environment variables (literal
values, global for all harnesses) or as user environment variables, then
restart Skein. A static `NO_PROXY` cannot follow VPN state; see the agents
repo `docs/opencode-agents.md`, "Environment on Windows", for the recommended
approach.

## First run

    oc

Then, once, type `/connect` and choose GitHub Copilot. Tab switches between the
three primary agents, orchestrator, director and liaison.

## Models

orchestrator, director, liaison and tally: `github-copilot/claude-opus-5.5`. coder,
reviewer, analyst, researcher and operator: `claude-sonnet-5.5`. explore and scribe:
`claude-haiku-4.5`. If a model is missing from the picker, an organization
admin may need to enable it in the Copilot policy settings.

## Tally needs room-asks

`tally` compares what was asked for with the diff. It collects the asks with
`room-asks`, which it expects at `~/.claude/agents/bin/room-asks`
(`room-asks.exe` on Windows). This bundle ships no binaries: build it from the
agents repo (`cargo build --release -p room-asks`) and copy it there from
`target/release/`. Without it, tally says it could not collect the asks;
nothing else breaks.

## In Skein

- Pick agent `director` for a main-branch room and `orchestrator` for worktree
  rooms. Pick `liaison` in a room of its own as the single contact for all
  directors (it has no shell and cannot notify; it tells you in chat).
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

    ./install.sh --uninstall        # Windows: .\install.ps1 -Uninstall

Removes the manifest-tracked agent files that are unmodified, the launcher and
the `oc` symlink. The global `opencode.json` is not reverted (the keys may be
yours); restore `opencode.json.bak.<UTC timestamp>` if you want the old file.
Files you edited, your own agents and all `.bak-*` backups are
left in place.

# Claude Code agent roster

A self-contained bundle of a Claude Code agent roster: three main-session
agents and a set of subagents they delegate to, plus the hook binary
that enforces per-role command limits and the collector that tally runs.

- **orchestrator** — the default main-session agent for normal, terminal
  use. Talks to the user directly and delegates bulk reading,
  substantial implementation, git chores and review to subagents.
- **director** — a main-session agent for running inside a Skein
  main-branch room. Plans work across worktree rooms rather than
  editing files itself.
- **liaison** — a main-session agent for its own Skein room: the user's
  single contact for all directors. Reads Skein, passes requests to the
  owning director, has no shell or file tools and never creates or
  archives rooms itself.
- **explore, researcher, analyst, coder, operator, scribe, reviewer** —
  subagents the main agents delegate to: read-only research, live
  tests/benchmarks/deploys, risk and design judgment, implementation,
  git chores, and structured code review, each running in its own
  fresh context.
- **tally** — a read-only subagent (opus) that compares what was asked
  for with the diff and lists the differences, before you sign off.
- **room-asks** — a binary tally runs to collect, word for word, what was
  asked. If it is missing or fails, tally says it could not collect the
  asks.
- **agent-guard** — a hook binary each subagent's PreToolUse hook calls
  before a shell command runs. It blocks state-changing commands that
  are out of scope for that subagent's role (for example, a reviewer
  running a build or a scribe editing source).

## Install

    unzip claude-agents-<platform>.zip
    cd claude-agents
    ./install.sh

The installer merges `agents/` into `~/.claude/agents` rather than
replacing it: your own files there are left alone, unless they share a
name with one of ours, in which case the existing file is backed up to
`<name>.bak-<timestamp>` before being overwritten. A file this bundle
installed before is tracked by checksum, so if you've edited it since,
that edit is likewise backed up rather than silently overwritten.
Re-running is safe. If `~/.claude/agents` is a symlink, the installer
refuses and exits rather than writing through it. If an individual file
there (for example `coder.md`) is itself a symlink -- your own dotfile
setup pointing it elsewhere -- it's always treated as yours: the link
itself, never the file it points to, is moved aside to `.bak-<timestamp>`
before ours is written in as a regular file, and the same rule applies
when uninstalling or when a file this bundle used to ship is dropped
from it.

The `illustrate` skill is installed to `~/.claude/skills/illustrate/`, replacing
only that folder (a folder not installed by this bundle is moved to
`~/.claude/skills.bak-<timestamp>/illustrate`, outside the scanned skills folder).

## Start

    claude --agent orchestrator

Or, inside a Skein main-branch room:

    claude --agent director

And in a room of its own, for the one contact across all directors:

    claude --agent liaison

## Requirements

- [Skein](https://github.com/timeloop-vault/skein) is needed for the
  `director` and `liaison` agents and for the review tools (`get_comment`, `get_diff`,
  review status) the other agents use. Without it, those tools are
  simply unavailable; the rest of the roster still works.
- A memory MCP server (for example Hindsight) is optional. The prompts
  are written to carry on without one.

## Uninstall

    ./install.sh --uninstall

Removes only the files this bundle installed (tracked in
`~/.claude/agents/.claude-agents-manifest`) and that still match what it
wrote; a tracked file you've edited since install is renamed to
`<name>.bak-<timestamp>` instead of deleted. Anything else in
`~/.claude/agents` is left untouched; only `.bak-<timestamp>` backup
files found there afterward are listed, so you can restore them.

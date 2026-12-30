# agents

One person's agent definitions for [Claude Code](https://code.claude.com/docs)
and [OpenCode](https://opencode.ai), plus the tooling to measure whether they
pay off. It reflects that person's setup and preferences and is shared as a
reference, not as a product: expect to read it and adapt it.

## The idea

You talk to one capable agent, the **orchestrator**. It delegates the
expensive parts of the work to cheaper subagents that each run in a fresh
context. Every turn of an agentic session re-sends the whole context, so the
bill is dominated by cached input on the most expensive model; small contexts
on cheaper models for the heavy lifting is where the saving is.

| Role | Does |
|---|---|
| orchestrator | the agent you talk to; plans, decides, delegates |
| explore | bulk reading and searching |
| coder | substantial implementation |
| scribe | git chores |
| reviewer | fresh-eyes review of a change |
| tally | before the user's OK: how the diff differs from what was asked; no verdict ([picture](docs/explainers/tally.html)) |
| analyst | judgment calls and diagnosis |
| researcher | outside research |
| operator | running things |
| director | optional tier above the orchestrator for multi-room work in [Skein](#relationship-to-skein) |

```mermaid
flowchart TD
    D["director (optional)"] --> O
    U[you] --> O[orchestrator]
    O --> E[explore]
    O --> C[coder]
    O --> S[scribe]
    O --> R[reviewer]
    O --> T[tally]
    O --> A[analyst]
    O --> Re[researcher]
    O --> Op[operator]
```

Figure: the delegation shape. Non-normative; renders the role list in
`agents/src/roles`, which is authoritative.

## Relationship to Skein

[Skein](https://github.com/timeloop-vault/skein) is a separate project by the
same author: a desktop IDE that puts coding agents and the code side by side.
Work happens in rooms. Each room pins a folder and a task, and can run several
agent sessions (Claude Code, OpenCode and others) on the same worktree. Skein is
a prototype, not a production app, and its builds are unsigned.

- **director needs Skein.** It is written around its tools: the director opens
  and tracks rooms.
- **The orchestrator and the subagents can be used without it.** In a Skein room
  some of them also get its review tools, and the orchestrator its messaging and
  room tools.
- **`tools/harness-cost`, `tools/room-asks` and `tools/room-stops` need Skein's
  source to build, not the app.** They use the `skein-harness` crate from the Skein repo to read
  session stores; cargo fetches it.

## Layout

    agents/src/          single source: roles/ (one file per role), variants.toml,
                         opencode/ (permissions, profiles, global config)
    agents/claude/       GENERATED Claude Code agents; ~/.claude/agents links here
    agents/opencode/     GENERATED prompts/, agents/ and profiles/ (plus gitignored *.local/)
    tools/agentgen/      Rust CLI: agents/src -> the generated trees, plus install bundles
    tools/agent-guard/   Rust PreToolUse hook that blocks state-changing shell commands per role
    tools/harness-cost/  Rust CLI: usage reports and per-run post-mortems
    tools/room-asks/     Rust CLI: prints what a folder's sessions were asked, for tally
    tools/room-stops/    Rust CLI: how often the user had to act per room, counts only
    plugins/roster/      Claude Code plugin with in-process hooks (recall default, spawn checks)
    skills/illustrate/   agent skill for diagrams in docs
    docs/                claude-agents.md, opencode-agents.md, HISTORY.md
    install.ps1/.sh      link and build for Claude Code
    oc.ps1/.sh           launch OpenCode with a profile

Never edit the generated trees by hand.

## Prerequisites

- A Rust toolchain that supports edition 2024 (the workspace sets it), to
  build the tools. The bundle commands below avoid this for installs.
- Claude Code and/or OpenCode 2. `oc` passes `--standalone`, which OpenCode 1.x
  lacks.
- The roster plugin's hooks are a JS module that Claude Code loads in-process
  (`plugins/roster/hooks/hooks.json`); the repo does not call `node` for it.

## Install

### Claude Code

    ./install.sh        # macOS / Linux
    .\install.ps1       # Windows

The script links `~/.claude/agents` to `agents/claude` (an existing real
directory is moved aside), `~/.config/opencode/agents` to
`agents/opencode/agents`, and `~/.claude/skills/illustrate` to
`skills/illustrate`. It builds `agent-guard` with cargo into
`agents/claude/bin` (the agents' hooks call it; without it the command guard is
inactive), and, if `claude` is on PATH, adds the local `agents-roster`
marketplace from `plugins/` and installs `roster@agents-roster`. Re-running is
safe.

Then start the orchestrator:

    claude --agent orchestrator

Plain `orchestrator` takes the session's model. `orchestrator-fable` and
`orchestrator-opus` pin a model and effort (see `agents/src/variants.toml`).

### OpenCode

    ./oc.sh copilot          # macOS / Linux
    .\oc.ps1 openrouter      # Windows; extra args go to opencode

`oc` points `OPENCODE_CONFIG` at a profile in `agents/opencode/profiles/`,
merged over your global OpenCode config. Profiles `copilot` and `openrouter`
ship; for a self-hosted model, copy the example in
`agents/src/opencode/profiles.local/` (gitignored, machine-local). See
`docs/opencode-agents.md` for the profile format, provider setup (copilot needs
a one-time `/connect`; openrouter needs `OPENROUTER_API_KEY` or `/connect`) and
the config merge order.

A profile does not load in Skein rooms. To run the roster on a self-hosted model
there, define its provider in `~/.config/opencode/opencode.json`, run
`cargo run -p agentgen`, then `./install.sh --opencode-profile <name>` (or
`.\install.ps1 -OpenCodeProfile <name>`). See
[Local models in Skein rooms](docs/opencode-agents.md#local-models-in-skein-rooms).

### Without Rust

    cargo run -p agentgen -- bundle --guard <path-to-agent-guard> --room-asks <path> --platform <label>
    cargo run -p agentgen -- bundle-opencode

`bundle` zips a self-contained Claude Code install package into `dist/` (the
agents plus prebuilt `agent-guard` and `room-asks` binaries for that OS); `bundle-opencode` zips the
OpenCode Copilot bundle. Someone else can unzip and install without a clone or
a toolchain. See `docs/opencode-agents.md` (Bundle).

## Editing

Edit `agents/src/`, then regenerate and check:

    cargo run -p agentgen
    cargo run -p agentgen -- --check     # fails if any generated tree is stale

Commit sources and generated output together. Roster changes get an entry in
`docs/HISTORY.md` and bump `ROSTER_VERSION` in `plugins/roster/hooks/roster.mjs`
and the version in `plugins/roster/.claude-plugin/plugin.json`.

`just leaks` scans the full git history for secrets (needs `gitleaks` and `just`
installed); CI runs the same scan.

## Measuring

    cargo run -p harness-cost -- claude report               # this month, by model
    cargo run -p harness-cost -- claude report --days 7 --by agent
    cargo run -p harness-cost -- claude run                  # delegation tree of the last session
    cargo run -p harness-cost -- opencode report --days 7

Prices come from `tools/harness-cost/pricing.toml`. `docs/HISTORY.md` records
each roster version and what it measured. Run `harness-cost --help` for the
other options.

## Optional integrations

Both are optional. The role prompts only say how they degrade in some cases.

- **Hindsight** (a memory MCP server providing `recall` and `retain`). For
  OpenCode, `agents/src/opencode/global.json` reads `HINDSIGHT_MCP_URL` and
  `HINDSIGHT_API_KEY`. Without it, the orchestrator and director
  prompts say to carry on without the tools (the "Memory: Hindsight"
  sections of `agents/src/roles/orchestrator.md` and `director.md`), and
  `docs/opencode-agents.md` says the permission keys are
  inert and the prompts' Hindsight steps simply have no tool. Other roles never
  get Hindsight tools.
- **[Skein](https://github.com/timeloop-vault/skein)** (rooms, review pane,
  director). See [Relationship to Skein](#relationship-to-skein) for
  what needs it. The orchestrator says that with no director (a room the user
  started) the director reporting rules do not apply (the "Working for a
  director" section of `orchestrator.md`). The prompts do not state what the
  orchestrator does when the Skein tools themselves are absent, beyond that.
- **Other MCP servers.** The coder and orchestrator frontmatter grants some
  third-party MCP servers (pixellab, retrodiffusion, godot, miro, elevenlabs)
  that are the author's own tools. They are optional: an unconfigured MCP
  server simply has no tools (`docs/claude-agents.md` records that, as tested
  with two of them, such entries are silently ignored).

## License

MIT, see [LICENSE](LICENSE). Security notes are in [SECURITY.md](SECURITY.md).

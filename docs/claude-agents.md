# Claude Code agents

One `.md` per agent: YAML frontmatter, then the system prompt as the body.
Installed by junction/symlink to `~/.claude/agents/` (see `../install.*`).

`agents/claude/` is **generated** from the templates in
`agents/src/claude/` plus `variants.toml` by `cargo run -p agentgen`.
Edit the templates, not the output.

Verified against https://code.claude.com/docs/en/sub-agents on 2026-09-13.
Re-check before relying on a field not listed here.

## Running the orchestrator as the main session

    claude --agent orchestrator            # session model, from /model or settings
    claude --agent orchestrator-fable      # model: fable, effort: xhigh
    claude --agent orchestrator-opus       # model: opus,  effort: high

or set one as the default in `~/.claude/settings.json`:

    { "agent": "orchestrator" }

The flag overrides the setting. The main agent cannot be switched
mid-session; start a new session to change it.

What the docs say about main-session mode:

- The body "replaces the default Claude Code system prompt entirely,
  the same way `--system-prompt` does". CLAUDE.md files and memory
  still load. So the orchestrator body is written as a complete system
  prompt: tools, safety, communication, then delegation.
- Fields that **apply**: `model` (sets the session model; the `--model`
  flag still wins), `effort` (overrides the session effort), `tools`,
  `permissionMode`, `initialPrompt` (auto-submitted first turn),
  `memory`.
- Fields **ignored** in that mode: `description`, `background`,
  `maxTurns`, `skills`, `mcpServers`, `hooks`, `color`, `isolation`.
- The agent name shows as `@<name>` in the startup header, so you can
  confirm which variant is active.

## Frontmatter (per the docs)

| Field | Values | Notes |
|---|---|---|
| `name` | lowercase letters and hyphens | required; no `:` and no leading `-` |
| `description` | text | required; this is what Claude reads to decide when to delegate — lead with "Use proactively for…" |
| `tools` | `Read, Grep, Glob, Bash, PowerShell, Edit, Write, WebFetch, WebSearch, Skill, Agent`, `Agent(name, name)`, `mcp__<server>` or full MCP tool names | inherits everything if omitted; an allowlist hides every MCP tool not listed |
| `disallowedTools` | tool names, `mcp__<server>`, `mcp__<server>__*`, `mcp__*` | denied from the inherited pool |
| `model` | `sonnet`, `opus`, `haiku`, `fable`, `inherit`, or a full id like `claude-opus-5` | inherits the main conversation's model if omitted |
| `permissionMode` | `default`, `acceptEdits`, `auto`, `dontAsk`, `bypassPermissions`, `plan`, `manual` | inherits if omitted |
| `skills` | skill names | preloaded into the subagent's context |
| `mcpServers` | server names or inline definitions | |
| `memory` | `user`, `project`, `local` | persistent memory scope |
| `maxTurns` | integer | cap on agentic turns |
| `effort` | `low`, `medium`, `high`, `xhigh`, `max` | overrides the session level |
| `color` | `red`, `blue`, `green`, `yellow`, `purple`, `orange`, `pink`, `cyan` | task-list colour |
| `initialPrompt` | text | first turn when run as main session |
| `background`, `isolation: worktree`, `hooks`, `experimental` | see docs | not used here yet |

## Precedence and limits (per the docs)

- Managed settings > `--agents` CLI JSON > `.claude/agents/` (project) >
  `~/.claude/agents/` (user) > plugin `agents/`.
- Model resolution: per-invocation `model` > frontmatter `model` >
  `CLAUDE_CODE_SUBAGENT_MODEL` env > main conversation's model.
  `CLAUDE_CODE_SUBAGENT_MODEL_FORCE=1` makes the env var win over every
  definition — useful for a one-off "run everything on haiku" experiment.
- All subagent descriptions together should stay under 15,000 tokens.
- Subagents nest 3 deep by default; 20 run concurrently at most.
- Built-ins: `Explore` and `Plan` (read-only, inherit the main model),
  `general-purpose` (all tools). Our `explore` exists to pin a cheaper
  model and a tighter prompt; `CLAUDE_CODE_DISABLE_EXPLORE_PLAN_AGENTS=1`
  removes the built-in ones if they keep getting picked instead.

## Roster

| Agent | Model | Role |
|---|---|---|
| orchestrator | inherits (pick with `/model`) | the lead you talk to; delegates by default |
| orchestrator-fable | fable, effort xhigh | same body, stamped from `variants.toml` |
| orchestrator-opus | opus, effort high | same body, stamped from `variants.toml` |
| explore | haiku | fact-finding, one narrow question, read-only, short summary |
| analyst | sonnet | judgment: risk, security, design-conformance; read-only, may run tests |
| analyst-opus | opus | same body, stamped from `variants.toml`, for questions that warrant it |
| coder | sonnet | substantial or parallel implementation, runs build/tests |
| scribe | haiku | branches, commits, PRs; cannot edit source |
| reviewer | sonnet | read-only review of a diff, structured report |
| researcher | sonnet | facts outside the repo (docs, releases, models, upstream issues); read-only, sourced answer |
| operator | sonnet | live tests, benchmarks, downloads, deploys; scratchpad scripts, no tracked edits, restores state |

## MCP: Skein review

Plugin MCP tools are named `mcp__plugin_<plugin>_<server>__<tool>`
(docs: code.claude.com/docs/en/mcp), so Skein's `review` server is
`mcp__plugin_skein_review`. Tested 2026-09-13 with `claude -p
--plugin-dir`: the server-level entry in `tools` exposes all six tools
and calls succeed without `ToolSearch` in the list; a subagent gets the
tools its own `tools` lists even when the main agent's list lacks them;
outside Skein the entry resolves to nothing and the agent still starts.

| Agent | Skein tools |
|---|---|
| orchestrator (+ variants) | all, plus `Skill` for the skein-review skill |
| scribe | `review_status`, the gate before push/PR |
| coder | `get_comment`, `get_diff` |
| reviewer | `list_comments`, `get_diff` |

No agent sets `maxTurns`. Per the docs, omitting it means the subagent
runs to completion; when a cap is set and reached, the output comes
back marked partial and Claude can message the agent to continue
(2.1.246+). v1 capped explore at 40 and four of seven audits died
mid-search with no report; see `HISTORY.md` v3.

Why the split: every turn re-reads the whole accumulated context, so the
dominant cost is cached input on the most expensive model. Subagents run
in fresh, small contexts on cheaper models and hand back a summary. See
`HISTORY.md` for the measured effect.

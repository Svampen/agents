# Roster history

How the agent rosters evolved and what each version measured. Newest
first. Every entry answers: what changed, why, and what the numbers said.

Measured with `tools/harness-cost`. Claude Code numbers use Claude's own
`cost-state` totals where present (authoritative) and Anthropic API list
prices for per-model and per-agent breakdowns. On a subscription the
dollars are an *equivalent*, not a bill; the orchestrator-vs-subagent
share and the cache-read token counts are the numbers that matter.

---

## v1 — 2026-09-08 — initial Claude Code roster

**Roster:** orchestrator (main session, inherits model) · explore (haiku)
· coder (sonnet) · scribe (haiku) · reviewer (sonnet).

**Why this shape.** Ported from a proven OpenCode roster used at work
(orchestrator on Opus delegating to haiku explore/scribe and sonnet
coder), which measured 19–40 % savings versus all-Opus across real
feature work, with the primary agent's own share of cost as the number
to drive down. Ideas ported, text rewritten for Claude Code's tool names
and for the fact that Claude Code runs the orchestrator as the *main
session* (`claude --agent orchestrator`) rather than as a mode.

Design choices carried over deliberately:

- The primary is fully capable, not crippled. Delegation is an instinct
  set by prompt and by the subagents' "Use proactively for…"
  descriptions, not enforced by removing tools. (A hard-wall version
  broke multi-step skills and pushed routing onto the user.)
- File edits default to the coder even when small. The one exception is
  a live edit-run-observe loop.
- Briefs carry goal, `path:line` context, acceptance and return format;
  the scribe additionally needs the "why" and the exact staging list.
- Session-boundary nudge: at a natural boundary, recommend a fresh
  session only when the next work is independent.

New here: `reviewer` as a read-only fresh-eyes pass before "done".

**Baseline.** None yet. Fill in from `harness-cost claude run` after the
first week of real use:

| Run | Roster | Tokens | Claude-reported $ | API-equivalent $ | Primary share | If all on main model |
|-----|--------|-------:|------------------:|-----------------:|--------------:|---------------------:|
| _pending_ | v1 | | | | | |

**Watch for:** the built-in `Explore` agent being picked over ours (set
`CLAUDE_CODE_DISABLE_EXPLORE_PLAN_AGENTS=1` if so); the orchestrator
editing files itself outside a debug loop (visible as `Edit`/`Write`
tool calls in the main transcript rather than in a coder subagent).

# Roster history

How the agent rosters evolved and what each version measured. Newest
first. Every entry answers: what changed, why, and what the numbers said.

Measured with `tools/harness-cost`. Claude Code numbers use Claude's own
`cost-state` totals where present (authoritative) and Anthropic API list
prices for per-model and per-agent breakdowns. On a subscription the
dollars are an *equivalent*, not a bill; the orchestrator-vs-subagent
share and the cache-read token counts are the numbers that matter.

---

## OpenCode v1.1 — 2026-09-10 — a fourth profile: the RTX 5090

**What changed:** added `agents/opencode/profiles/5090.jsonc` — the same
five roles on the same Qwen3.8-27B, served by llama.cpp on this machine's
RTX 5090 instead of SGLang on the Spark. `oc 5090` alongside
`{copilot|local|openrouter}`.

**Why:** `local` pointed only at the Spark, and the Spark is the slower
machine for this model. Measured 2026-09-10, greedy, batch 1, same model
both sides:

| | Spark (`local`) | 5090 (`5090`) |
|---|---|---|
| code | 51.4 tok/s | **114.8** |
| reasoning | 54.8 | **120.4** |
| prose | 23.9 | **102.4** |

~2.2x on code, ~4.3x on prose. The prose gap is the interesting one: both
sides lean on speculative decoding, acceptance collapses on prose (~1.5–2.2
tokens/step against 3.3–5.6 on code), and only the 5090 has the bandwidth
to absorb that — so the Spark is worst exactly where an agent writes
explanations, plans and commit messages.

Qwen3.8-27B is dense, so it is bandwidth-bound, and the Spark's ~225–273
GB/s against the 5090's ~1.8 TB/s is the whole story. The Spark's 121 GB is
worth spending on models the 5090 cannot hold, not on this one.

**Two things the profile encodes deliberately:**

- `limit.context` is 131072, matching the server's `--ctx-size`. Claiming
  more makes opencode compact too late and overflow the real window.
- The endpoint is hardcoded loopback with no key, unlike `local`'s
  `{env:SPARK_*}`. `the server's start script` binds `--host 127.0.0.1`, so there is
  nothing machine-specific to configure and llama.cpp does not authenticate.

`oc 5090` warns when nothing is listening on :8080, because the model must
be loaded first (start the server) and the failure
without it is an opaque connection error inside the TUI. It has to be
stopped again (stop the server) before other work — it pins ~25 GB of VRAM.

**Not measured yet:** no `harness-cost` numbers for this profile. The
per-role saving that pays off on hosted providers (a cheap model for
explore and scribe) cannot apply when one model serves every role, so what
is left to measure is whether context isolation alone earns the delegation
overhead — and whether a 27B follows the orchestrator prompt well enough to
delegate sensibly at all.

---

## v2 — 2026-09-13 — orchestrator as a complete system prompt; fable/opus variants

**What changed.** The orchestrator body is now a full system prompt:
identity, tool conventions, how to do the work, safety, how to talk to
the user, and only then the delegation rules from v1 (unchanged in
substance). Two stamped variants, `orchestrator-fable` (fable, effort
xhigh) and `orchestrator-opus` (opus, effort high), come from the same
template via `agents/src/claude/variants.toml` and `cargo run -p
agentgen`; plain `orchestrator` keeps the session model.

**Why.** The sub-agents docs say an agent run as the main session
"replaces the default Claude Code system prompt entirely, the same way
`--system-prompt` does". v1 was written as rules layered on top of
defaults that are not there. Anything v1 got wrong about tool habits,
permissions or verbosity was this, not the delegation rules. The
variants exist because the same task can warrant a different model and
effort, and the docs confirm `model` and `effort` in frontmatter apply
in main-session mode (the `--model` flag still wins).

**Measuring the variant choice.** `harness-cost claude run --main-on
fable --main-on opus` prices a session's actual token mix on each model.
On the one Opus 5 session with a subagent so far, Fable 5.1 would have
cost about 30 % more and Sonnet 5 about 60 % less; cache reads are cheap
on Fable but its cache writes and output are double, so the answer
depends on the session's shape rather than on list price.

**Baseline.** Still pending; v1 never ran real work (only two smoke
sessions ran as orchestrator). The first real orchestrator sessions
will be measured against v2.

---

## OpenCode v1 — 2026-09-08 — same roster, three provider profiles

**Roster:** orchestrator (primary) · explore · coder · scribe · reviewer,
as `agent` blocks in one complete JSONC config per provider
(`agents/opencode/profiles/`), sharing the prompts in
`agents/opencode/prompts/`. `oc <profile>` runs opencode with
`OPENCODE_CONFIG` pointing at the profile.

| Profile | orchestrator | coder, reviewer | explore, scribe, small_model |
|---|---|---|---|
| copilot | github-copilot/claude-opus-5 | claude-sonnet-5 | claude-haiku-4.5 |
| openrouter | anthropic/claude-opus-5 | anthropic/claude-sonnet-5 | anthropic/claude-haiku-4.5 |
| local | spark/qwen3.8-27b | same | same |

**Why profiles, not agent markdown.** A markdown agent pins one model;
the roster has to move between a paid provider at work, a free local
model at home and OpenRouter. Complete per-provider configs cost some
duplicated permission blocks and buy a one-word switch.

**Lineage.** Prompts and permission blocks descend from the work roster
(v3.1 there, measured 19–40 % below all-Opus on real feature work). The
reviewer role is new.

**Verified 2026-09-08:** `opencode agent list` resolves all five agents
from the local and copilot profiles; `opencode run --agent orchestrator`
on the Spark answered with its subagent list, so `{file:}` prompts and
the `{env:}` provider wiring work.

**Baseline.** Pending; use `harness-cost opencode run --latest` after
real sessions. Note the local profile cannot buy a cheaper model, only
context isolation; whether that alone pays off is the first question to
answer there.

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

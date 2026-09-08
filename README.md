# agents

Personal agent rosters for [Claude Code](https://code.claude.com/docs) and
[OpenCode](https://opencode.ai), and a Rust tool that measures what they
cost.

The idea: one capable agent you talk to normally - the **orchestrator** -
that delegates the expensive parts to cheaper subagents running in their
own fresh contexts: bulk reading to **explore**, implementation to
**coder**, git chores to **scribe**, and a fresh-eyes pass to
**reviewer**. Every turn of an agentic session re-sends its whole
context, so the bill is dominated by cached input on the most expensive
model; small contexts on cheap models for the heavy lifting is where the
saving is. `docs/HISTORY.md` tracks each roster version and what it
measured.

## Install (Claude Code)

Links `~/.claude/agents` to `agents/claude` so edits here are live:

    # Windows (junction, no admin needed)
    .\install.ps1
    # macOS / Linux
    ./install.sh

Then either start the lead agent explicitly:

    claude --agent orchestrator

or make it the default in `~/.claude/settings.json`:

    { "agent": "orchestrator" }

Pick the orchestrator's model with `/model` as usual; the subagents pin
their own (see `docs/claude-agents.md`).

## Install (OpenCode)

Nothing to link. Each provider gets a complete profile under
`agents/opencode/profiles/`, and the launcher points `OPENCODE_CONFIG` at
it, merged on top of your global `~/.config/opencode/opencode.json`:

    ./oc.sh copilot                 # macOS/Linux: oc.sh {copilot|local|openrouter} [opencode args]
    .\oc.ps1 local                  # Windows
    .\oc.ps1 openrouter run "hi"    # extra args go to opencode

The local profile needs `SPARK_BASE_URL` and `SPARK_API_KEY` in the
environment; openrouter needs `OPENROUTER_API_KEY` or a one-time
`/connect`; copilot needs a one-time `/connect`. Same five roles, same
prompts, different models per profile (see `docs/opencode-agents.md`).

## Measure

    cargo run -p harness-cost -- claude report               # this month, by model
    cargo run -p harness-cost -- claude report --days 7 --by agent
    cargo run -p harness-cost -- claude run --latest         # delegation tree of the last session
    cargo run -p harness-cost -- claude run 5da7fd95 --counterfactual fable
    cargo run -p harness-cost -- opencode report --days 7 --by agent
    cargo run -p harness-cost -- opencode run --latest

Store reading comes from the `skein-harness` crate in the
[Skein](https://github.com/timeloop-vault/skein) repo; prices come from
`tools/harness-cost/pricing.toml` (Anthropic API list prices, with the
source URL and date in the file).

## Layout

    agents/claude/       Claude Code definitions (only agent files live here: it is what ~/.claude/agents links to)
    docs/claude-agents.md  the frontmatter contract per the docs, and the roster
    agents/opencode/     prompts/ shared by every profile, profiles/{copilot,local,openrouter}.jsonc
    docs/opencode-agents.md  the OpenCode facts (fields, merge order, providers) and the profile table
    tools/harness-cost/  the cost CLI
    docs/HISTORY.md      roster versions and measured results
    install.ps1, install.sh, oc.ps1, oc.sh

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

Links `~/.claude/agents` to `agents/claude` so edits here are live. It also links `~/.claude/skills/illustrate` to
`skills/illustrate` (OpenCode reads `~/.claude/skills` too):

    # Windows (junction, no admin needed)
    .\install.ps1
    # macOS / Linux
    ./install.sh

Then either start the lead agent explicitly:

    claude --agent orchestrator

or make it the default in `~/.claude/settings.json`:

    { "agent": "orchestrator" }

Plain `orchestrator` takes the session's model, so `/model` decides.
Two stamped variants pin their own model and effort for when you know
what the task needs:

    claude --agent orchestrator-fable    # fable, effort xhigh
    claude --agent orchestrator-opus     # opus, effort high

The subagents pin their own models (see `docs/claude-agents.md`).
`agents/claude/` is generated: edit the templates in `agents/src/claude/`
(or `variants.toml`) and run `cargo run -p agentgen`.

### Bundle (no clone, no Rust)

`cargo run -p agentgen -- bundle --guard <path-to-agent-guard> --platform
<label>` zips a self-contained install package into `dist/`: the
generated agents, a prebuilt `agent-guard` binary and an `install.sh` /
`README.md`, all under one `claude-agents/` folder. Build `agent-guard`
for the target OS first (`cargo build --release -p agent-guard`); bundle
does not cross-compile it. Anyone can then `unzip` the result and run
`./install.sh` without a Rust toolchain or a clone of this repo.

## Install (OpenCode)

Nothing to link. Each provider gets a complete profile under
`agents/opencode/profiles/`, and the launcher points `OPENCODE_CONFIG` at
it, merged on top of your global `~/.config/opencode/opencode.json`. `oc`
passes `--standalone` and so needs OpenCode 2, whose shared background
service otherwise ignores `OPENCODE_CONFIG`:

    ./oc.sh copilot                 # macOS/Linux: oc.sh {copilot|local|5090|openrouter} [opencode args]
    .\oc.ps1 local                  # Windows
    .\oc.ps1 5090                   # local Qwen on a local RTX 5090
    .\oc.ps1 openrouter run "hi"    # extra args go to opencode

The local profile needs `SPARK_BASE_URL` and `SPARK_API_KEY` in the
environment; openrouter needs `OPENROUTER_API_KEY` or a one-time
`/connect`; copilot needs a one-time `/connect`. Same five roles, same
prompts, different models per profile (see `docs/opencode-agents.md`).

`local` and `5090` are both Qwen3.8-27B — on the Spark and on this
machine's RTX 5090 respectively. The 5090 is ~2.2x faster on code and
~4.3x on prose, but needs its server running: start the server in the
`llm-server` repo, then stop the server to hand the VRAM back to other work. `oc`
warns when the endpoint is down rather than letting the TUI fail opaquely.

## Measure

    cargo run -p harness-cost -- claude report               # this month, by model
    cargo run -p harness-cost -- claude report --days 7 --by agent
    cargo run -p harness-cost -- claude report --days 7 --by ran-as    # orchestrator sessions vs plain
    cargo run -p harness-cost -- claude run                  # delegation tree of the last session
    cargo run -p harness-cost -- claude run --ran-as orchestrator      # latest orchestrator session
    cargo run -p harness-cost -- claude run 5da7fd95 --counterfactual fable
    cargo run -p harness-cost -- claude run --main-on fable --main-on opus   # which variant would have cost what
    cargo run -p harness-cost -- opencode report --days 7 --by agent
    cargo run -p harness-cost -- opencode run

Store reading comes from the `skein-harness` crate in the
[Skein](https://github.com/timeloop-vault/skein) repo; prices come from
`tools/harness-cost/pricing.toml` (Anthropic API list prices, with the
source URL and date in the file).

## Layout

    agents/claude/       Claude Code definitions (only agent files live here: it is what ~/.claude/agents links to)
    docs/claude-agents.md  the frontmatter contract per the docs, and the roster
    agents/opencode/     prompts/ shared by every profile, profiles/{copilot,local,5090,openrouter}.jsonc
    docs/opencode-agents.md  the OpenCode facts (fields, merge order, providers) and the profile table
    skills/illustrate/   agent skill (SKILL.md + template.html), linked to ~/.claude/skills by install.*; OpenCode reads it there too
    tools/harness-cost/  the cost CLI
    docs/HISTORY.md      roster versions and measured results
    install.ps1, install.sh, oc.ps1, oc.sh

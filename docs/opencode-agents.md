# OpenCode agents

Same roster as Claude Code (orchestrator, explore, researcher, analyst,
coder, operator, scribe, reviewer: 8 agents), expressed the OpenCode way and switchable between providers.

Verified against https://opencode.ai/docs/agents/, /docs/config/ and
/docs/providers/ on 2026-10-07. Re-check before relying on a field not
listed here.

## Why profiles instead of agent files

OpenCode loads global agent markdown from `~/.config/opencode/agents/`,
but a markdown agent pins one `model`, and the point here is to run the
same roster on three different providers: GitHub Copilot at work, the
local Qwen on the Spark, or OpenRouter. So:

- `agents/opencode/prompts/*.md` — the system prompts, one per role,
  shared by every profile.
- `agents/opencode/profiles/{copilot,local,openrouter}.jsonc` — one
  complete config per provider: the `agent` block with models,
  `prompt: "{file:../prompts/<role>.md}"`, tools and permissions;
  `default_agent`, `small_model`, the global `permission` block, and a
  `provider` section where the provider is not built in.
- `oc.ps1` / `oc.sh <profile> [args]` — sets `OPENCODE_CONFIG` to the
  profile and runs opencode.

Per the config docs, configuration files are merged, later ones
overriding earlier ones only for conflicting keys, in this order: remote
(`.well-known/opencode`) → global `~/.config/opencode/opencode.json` →
`OPENCODE_CONFIG` → project `opencode.json` → `.opencode/` directories →
`OPENCODE_CONFIG_CONTENT` → managed config files → macOS managed
preferences (highest, not user-overridable).
So a profile sits on top of your global file; anything not in the
profile (MCP servers, theme, other providers) still comes from global.

`{file:path}` is "relative to where the config file is located", hence
`../prompts/`. `{env:VAR}` substitutes environment variables; the local
profile uses it for the Spark URL and key so nothing secret is committed.

## Facts from the docs

- Agent fields: `description`, `mode` (`primary` | `subagent` | `all`,
  default `all`), `model` (`provider/model-id`), `temperature`, `top_p`,
  `prompt`, `tools` (map of tool → bool; deprecated since v1.1.1 in
  favour of `permission`, still supported), `permission` (read, edit,
  glob, grep, list, bash, task, webfetch, websearch, lsp, skill,
  external_directory, todowrite, question, doom_loop), `steps`,
  `disable`, `hidden`, `color`. `description` is required for subagents.
- Permissions: rules are matched in order and the last matching rule
  wins. `permission.task` is a pattern map over subagent names; the
  orchestrator's allows only our seven subagents. `subagent_depth`
  (default 1) caps how deep subagents may spawn subagents.
- `websearch` is only available on non-OpenCode providers when
  `OPENCODE_ENABLE_EXA=1` is set; `oc.sh` / `oc.ps1` export it.
- Plugins (https://opencode.ai/docs/plugins/) with a `tool.execute.before`
  hook can block a tool call. Not used yet.
- Built-in agents: primary `build` (default) and `plan`; subagents
  `general`, `explore`, `scout`; hidden `compaction`, `title`,
  `summary`. Our `explore` shadows the built-in one by name on purpose
  (cheaper model, tighter prompt).
- Switching: Tab cycles primary agents; `@name` invokes a subagent
  manually. `default_agent` picks the agent when none is specified.
- `small_model` is used for lightweight internal tasks such as title
  generation.
- Providers: `github-copilot` (auth via `/connect`), `openrouter` (auth
  via `/connect` or `OPENROUTER_API_KEY`; model ids are
  `openrouter/<vendor>/<model>`), and custom OpenAI-compatible servers
  via `"npm": "@ai-sdk/openai-compatible"` with `options.baseURL`,
  optional `options.apiKey`, and a `models` map carrying `name` and
  `limit.context` / `limit.output`.
- Formats: JSON and JSONC both accepted.
- OpenCode reads config at session start and does not hot-reload;
  restart it after editing a profile or prompt.

## Profiles

| Profile | orchestrator | coder / reviewer / analyst / researcher / operator | explore / scribe / small_model |
|---|---|---|---|
| copilot | github-copilot/claude-opus-5.5 | github-copilot/claude-sonnet-5.5 | github-copilot/claude-haiku-4.5 |
| openrouter | openrouter/anthropic/claude-opus-5 | openrouter/anthropic/claude-sonnet-5 | openrouter/anthropic/claude-haiku-4.5 |
| local | spark/qwen3.8-27b | spark/qwen3.8-27b | spark/qwen3.8-27b |
| 5090 | rtx5090/qwen3.8-27b | rtx5090/qwen3.8-27b | rtx5090/qwen3.8-27b |

The two local profiles run one model for every role; the roster still buys
context isolation (each subagent starts small) even when it cannot buy a
cheaper model. Measure it before assuming it helps there.

### `local` vs `5090`

Same model, same roster, different hardware. They differ in what they point
at and what has to be true first:

| | `local` (Spark) | `5090` |
|---|---|---|
| serving | SGLang + NVFP4 + DFlash2 | llama.cpp + Q4_K_M + MTP |
| endpoint | `{env:SPARK_BASE_URL}`, Bearer key | `http://127.0.0.1:8080/v1`, no auth |
| context limit | 194048 | **131072** |
| measured, code | 51.4 tok/s | **114.8 tok/s** |
| measured, prose | 23.9 tok/s | **102.4 tok/s** |
| precondition | Spark reachable, `SPARK_*` set | start the server on this machine |

The 5090's URL is loopback and fixed (`the server's start script` binds
`--host 127.0.0.1 --port 8080`), so there is nothing machine-specific to
configure and no key — llama.cpp does not authenticate. Driving it from
another machine would mean changing that bind address too, so it is
deliberately not an env var.

**Keep `limit.context` equal to the server's `--ctx-size`.** Claiming more
makes opencode compact too late and overflow the server's window instead of
summarising in time. The 5090 serves 131072; the Spark 194048.

The prose gap is far wider than the code gap because both rely on
speculative decoding and acceptance collapses on prose (~1.5–2.2 tokens per
step against 3.3–5.6 on code); only the 5090 has the bandwidth to absorb it.
Numbers measured 2026-09-10, greedy, batch 1; see the `llm-server` repo.

## Measuring

    cargo run -p harness-cost -- opencode report --days 7 --by agent
    cargo run -p harness-cost -- opencode run --latest

Dollar figures are opencode's own per-message estimate. Since
2026-06-01 GitHub Copilot bills all plans in token-based AI Credits
(https://docs.github.com/en/copilot/concepts/billing/usage-based-billing-for-individuals),
so delegation economics match the Claude side: a cheaper model for
bulk reading and a fresh small context per subagent both pay off. The
estimate still need not equal the invoice; compare shapes and token
counts across profiles.

## Bundle

    cargo run -p agentgen -- bundle-opencode [--out dir]

Writes `dist/opencode-agents-copilot.zip`: `profiles/copilot.jsonc`,
`prompts/*.md`, a `bin/oc` launcher, `install.sh` and a README. The
installer copies to `${XDG_DATA_HOME:-~/.local/share}/opencode-agents`
and symlinks `~/.local/bin/oc`; `install.sh --uninstall` removes both.
Needs only `opencode` on the target machine. Sources:
`tools/agentgen/src/main.rs` and `tools/agentgen/bundle/opencode/`.

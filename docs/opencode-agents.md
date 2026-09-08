# OpenCode agents

Same roster as Claude Code (orchestrator, explore, coder, scribe,
reviewer), expressed the OpenCode way and switchable between providers.

Verified against https://opencode.ai/docs/agents/, /docs/config/ and
/docs/providers/ on 2026-09-08. Re-check before relying on a field not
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
→ global `~/.config/opencode/opencode.json` → `OPENCODE_CONFIG` →
project `opencode.json` → `.opencode/` directories → `OPENCODE_CONFIG_CONTENT`.
So a profile sits on top of your global file; anything not in the
profile (MCP servers, theme, other providers) still comes from global.

`{file:path}` is "relative to where the config file is located", hence
`../prompts/`. `{env:VAR}` substitutes environment variables; the local
profile uses it for the Spark URL and key so nothing secret is committed.

## Facts from the docs

- Agent fields: `description`, `mode` (`primary` | `subagent` | `all`,
  default `all`), `model` (`provider/model-id`), `temperature`, `top_p`,
  `prompt`, `tools` (map of tool → bool), `permission` (read, edit,
  glob, grep, list, bash, task, webfetch, websearch, lsp, skill,
  external_directory, todowrite, question, doom_loop), `steps`,
  `disable`, `hidden`, `color`.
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

| Profile | orchestrator | coder / reviewer | explore / scribe / small_model |
|---|---|---|---|
| copilot | github-copilot/claude-opus-5 | github-copilot/claude-sonnet-5 | github-copilot/claude-haiku-4.5 |
| openrouter | openrouter/anthropic/claude-opus-5 | openrouter/anthropic/claude-sonnet-5 | openrouter/anthropic/claude-haiku-4.5 |
| local | spark/qwen3.8-27b | spark/qwen3.8-27b | spark/qwen3.8-27b |

The local profile runs one model for every role; the roster still buys
context isolation (each subagent starts small) even when it cannot buy a
cheaper model. Measure it before assuming it helps there.

## Measuring

    cargo run -p harness-cost -- opencode report --days 7 --by agent
    cargo run -p harness-cost -- opencode run --latest

Dollar figures are opencode's own per-message estimate. For Copilot that
is not what the invoice says (Copilot bills in credits with its own
price list); compare shapes and token counts across profiles, not cents.

# OpenCode agents

Same roster as Claude Code (director, orchestrator, explore, researcher,
analyst, coder, operator, scribe, reviewer: 9 roles, plus `analyst-opus`),
generated from the same sources and switchable between providers.

Verified against https://opencode.ai/docs/agents/, /docs/permissions/,
/docs/config/, /docs/mcp-servers/ and /docs/tools/ on 2026-10-08
(/docs/providers/ on 2026-10-07). Re-check before relying on a field not
listed here.

## Why profiles instead of agent files

OpenCode loads global agent markdown from `~/.config/opencode/agents/`,
but a markdown agent pins one `model`, and the point here is to run the
same roster on several providers: GitHub Copilot at work, the local Qwen
on the Spark or the 5090, or OpenRouter. So there is one complete
config per provider, and `oc.ps1` / `oc.sh <profile> [args]` sets
`OPENCODE_CONFIG` to it and runs opencode.

The profile must be one complete file because OpenCode has no include
mechanism for config. Per the config docs, configuration files are
merged, not replaced; later sources override earlier ones only for
conflicting keys, in this order: remote (`.well-known/opencode`) →
global `~/.config/opencode/opencode.json` → `OPENCODE_CONFIG` → project
`opencode.json` → `.opencode` directories → `OPENCODE_CONFIG_CONTENT` →
managed config files → macOS managed preferences (highest, not
user-overridable). So a profile sits on top of your global file;
anything not in the profile (MCP servers, theme, other providers) still
comes from global.

`{file:path}` is "relative to where the config file is located", hence
`../prompts/`. `{env:VAR}` substitutes environment variables; the local
profile uses it for the Spark URL and key so nothing secret is committed.

## How the roster is generated

`agents/opencode/` is **generated** by `cargo run -p agentgen`; edit the
sources, not the output.

| Source | Becomes |
|---|---|
| `agents/src/roles/<role>.md` (shared with Claude Code) | `agents/opencode/prompts/<agent>.md` (body rendered for OpenCode) and each agent's permission map |
| `agents/src/variants.toml` | variant agents; only those listing `opencode` in `harnesses` (today `analyst-opus`) |
| `agents/src/opencode/permissions.toml` | the named bash policies (`full`, `readonly`, `build`, `git`) and the global `external_directory` |
| `agents/src/opencode/profiles/<p>.jsonc` | the hand-set base of a profile: header comments, `$schema`, `default_agent`, `small_model`, `provider`, and `agent.<role>.model` only |
| all of the above | `agents/opencode/profiles/<p>.jsonc`, the complete generated profile run by `oc` |

Each role's tool ids map to permission keys. Every key a role does not
declare is emitted as an explicit `deny`, because OpenCode defaults most
permissions to allow while Claude's `tools` is an allowlist.

| Tool id | OpenCode permission key |
|---|---|
| `read`, `glob`, `grep` | `read`, `glob`, `grep` |
| `edit`, `write` | `edit` (docs: covers edit, write, apply_patch) |
| `webfetch`, `websearch` | `webfetch`, `websearch` |
| `lsp` | `lsp` |
| `skill` | `skill` |
| `ask` | `question` |
| `todo` | `todowrite` |
| `shell` policy | `bash`: the named policy's ordered pattern map; `deny` when the role has no shell |
| `subagents` | `task`: `{"*": "deny", <name>: "allow", ...}`; `deny` when empty |
| `skein = [x]` | `skein_<x>`: allow |
| `hindsight = [x]` | `hindsight_<x>`: allow |

`continue`, `stop`, `monitor` and `notify` have no OpenCode key and are
skipped. The global `permission` block of every profile carries the
full bash policy, `external_directory`, and `skein_*` and `hindsight_*`
set to `deny`; each agent then allows its own verbs.

Per the permissions docs: rules are matched in order and the last
matching rule wins, so a policy puts `"*"` first and specifics after.
Defaults when nothing is set: most permissions `allow`; `doom_loop` and
`external_directory` `ask`; `read` allowed but `.env` files denied
(`*.env`, `*.env.*`; `*.env.example` allowed).

`bundle-opencode` takes the generated `copilot.jsonc` and writes
`dist/opencode-agents-copilot.zip` of global agent files (see Bundle).
Skein overrides `OPENCODE_CONFIG` in rooms, so a profile never loads
there and the roster has to be global agent files. In an agent file the
agent's own permission keys replace the global ones wholesale (no
pattern merging); global keys the agent does not define
(`external_directory`, `skein_*`, `hindsight_*`) are carried along
first.

## Facts from the docs

- Agent fields: `description`, `mode` (`primary` | `subagent` | `all`,
  default `all`), `model` (`provider/model-id`), `temperature`, `top_p`,
  `prompt`, `tools` (map of tool → bool; deprecated since v1.1.1 in
  favour of `permission`, still supported), `permission`, `steps`
  (`maxSteps` deprecated), `disable`, `hidden`, `color`. `description`
  is required for subagents.
- Permission keys: `read`, `edit`, `glob`, `grep`, `list`, `bash`,
  `task`, `external_directory`, `todowrite`, `webfetch`, `websearch`,
  `lsp`, `skill`, `question`, `doom_loop`. `read`, `edit`, `glob`,
  `grep`, `list`, `bash`, `task`, `external_directory`, `lsp` and
  `skill` take a pattern map; the rest take only `allow|ask|deny`.
  Keys are wildcard-matched against the tool name, so MCP tools work
  too: `"mymcp_*": "deny"`, `"mymcp_search": "ask"`.
- `bash` patterns match parsed commands (`git status --porcelain`);
  `"grep *"` allows `grep file`, `"grep"` alone would not.
- `external_directory` triggers for any tool touching a path outside the
  directory OpenCode was started in; `~` / `$HOME` expand in patterns
  but do not make the path part of the workspace.
- MCP tools are registered as `<server>_<tool>` (server name as prefix).
- Markdown agents: files in `~/.config/opencode/agents/` (global) or
  `.opencode/agents/` (project); the file name sets the agent name.
  Frontmatter takes `description`, `mode`, `model`, `permission` and so
  on, with nested permission maps; the body is the prompt. Singular
  `agent/` directories are also accepted. `subagent_depth` (default 1)
  caps how deep subagents may spawn subagents.
- `lsp` is experimental: only available with
  `OPENCODE_EXPERIMENTAL_LSP_TOOL=true` (or `OPENCODE_EXPERIMENTAL=true`)
  and non-granular.
- `websearch` is only available on non-OpenCode providers when
  `OPENCODE_ENABLE_EXA=1` is set; `oc.sh` / `oc.ps1` export it (in Skein,
  use its extra environment setting).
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

| Profile | director / orchestrator | coder / reviewer / analyst / researcher / operator | explore / scribe / small_model |
|---|---|---|---|
| copilot | github-copilot/claude-opus-5.5 | github-copilot/claude-sonnet-5.5 | github-copilot/claude-haiku-4.5 |
| openrouter | openrouter/anthropic/claude-opus-5 | openrouter/anthropic/claude-sonnet-5 | openrouter/anthropic/claude-haiku-4.5 |
| local | spark/qwen3.8-27b | spark/qwen3.8-27b | spark/qwen3.8-27b |
| 5090 | rtx5090/qwen3.8-27b | rtx5090/qwen3.8-27b | rtx5090/qwen3.8-27b |

`analyst-opus` takes the orchestrator's model in each profile.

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

The `director` runs on the orchestrator's model in every profile.

## Skein

Skein's agent API reaches opencode as MCP tools named `skein_<verb>`
(server key `skein`, so the verb `skein_info` becomes
`skein_skein_info`).

- The profiles deny `"skein_*"` at the top level and allow per role,
  matching the Claude roster's grants. Only the orchestrator (and its
  variants) gets the nine design-pane verbs, as in the Claude roster;
  no other agent does.
- Inside a room Skein sets `OPENCODE_CONFIG` to its own file and ignores
  the user's value. A profile therefore never loads in a Skein room; the
  agents come from the global agent files the bundle installs (see
  Bundle). In Skein, add `OPENCODE_ENABLE_EXA=1` to Skein's extra
  environment setting so the researcher's websearch works.
- The `director` plans in a Skein main-branch room and opens worktree
  rooms with `create_room` using kind `opencode` and agent
  `orchestrator`. Orchestrator, coder, reviewer and scribe prompts carry
  the matching sections: review loop, harnesses, working for a director.
- Skein's `copilot` harness kind gets no MCP injection, so the
  director/Skein flow cannot run there until Skein supports it.
- Rosters stay 1:1 across harnesses, the director to orchestrator flow
  included, each written natively per harness.

## Hindsight

Roles that carry `hindsight = ["recall", "retain"]` (orchestrator,
director) get `hindsight_recall` / `hindsight_retain`, but only if the
user's **global** OpenCode config defines an MCP server named
`hindsight` (tools are named `<server>_<tool>`). Nothing in this repo
configures it: no URL, no key. Example for the global config, with the
secret referenced from the environment:

    "mcp": { "hindsight": { "type": "remote", "url": "{env:HINDSIGHT_MCP_URL}",
                            "headers": { "Authorization": "Bearer {env:HINDSIGHT_API_KEY}" } } }

Without that server the permission keys are inert and the prompts'
Hindsight steps simply have no tool.

## Remaining differences from the Claude roster (forced by the harness)

- No `TaskStop`, `SendMessage`, `Monitor`, `PushNotification`
  counterparts. A partial subagent cannot be continued or stopped: it is
  re-briefed with a new task.
- No PowerShell tool; shell is `bash` only.
- `todowrite` exists only in OpenCode (Claude's task tools are not
  granted anyway).
- `orchestrator-*` and `director-*` model variants are Claude-only: the
  profile chooses models in OpenCode. `analyst-opus` exists in both.
- Shell enforcement. Claude uses agent-guard, which parses commands and
  checks paths; OpenCode has ordered glob patterns in `bash`. The
  readonly/build/git policies mirror agent-guard as far as globs can
  (`"*": allow` then denies), and cannot mirror: path containment and
  the temp-dir exceptions, redirects (`>`), `cd` tracking, short-flag
  combinations (`rm -fr` vs `rm -rf`), and nested shells (`bash -c`,
  `eval`). It is a guard against accidents in both harnesses.
- Project instructions come from `AGENTS.md` in OpenCode, `CLAUDE.md` in
  Claude Code; the prompts name whichever the harness loads.
- `AskUserQuestion` is the `question` tool in OpenCode.
- Claude-only Hindsight passages, each reduced to a one-liner in the
  OpenCode render: the auto-memory index (Claude loads it automatically,
  so OpenCode says only that nothing loads project facts automatically
  and the recall is needed) and the `MAX_MCP_OUTPUT_TOKENS` limit (Claude
  rejects an oversized tool result; OpenCode says such a result floods
  your context).
- The OpenCode policies mirror agent-guard per decision, so they allow
  exactly what Claude's guard modes allow: scribe (`git`), coder and
  operator (`build`) and director and orchestrator (`full`) run unlisted
  commands without prompting. Operator and scribe have no `webfetch`;
  Claude does not grant it to them either.
- `external_directory` (ask outside the launch directory) is
  OpenCode-only.
- LSP is experimental in OpenCode (env flag, non-granular).
- `skein_info` renders as `skein_skein_info` (server `skein` + verb
  `skein_info`).
- The team table shows no model column in OpenCode; models live in the
  profile, not the prompt.

## Permission prompts

Causes found for unexpected approval prompts, and what the generator
change does about each:

| Cause | Change |
|---|---|
| `external_directory` is `ask` for any path outside the launch directory | unchanged (`ask` in `permissions.toml`) pending more data on which paths trigger it |
| old read-only agent maps had `"*": "ask"` for bash | read-only roles now mirror agent-guard: `"*": allow` plus denies |
| the bundle merged global `ask` patterns into build/git agents | agent keys replace global ones wholesale; each policy is complete per agent |
| stale global agent files in Skein rooms | nothing automatic: reinstall the bundle after regenerating (`bundle-opencode`, then `install.sh`) |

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

Writes `dist/opencode-agents-copilot.zip`: generated agent files
`agents/<name>.md` (frontmatter `description`, `mode`, `model`,
`permission`; body is the prompt), a `bin/oc` launcher, `install.sh` and a
README. The installer copies the agent files into
`~/.config/opencode/agents/` with a checksum manifest and backups, like
the Claude bundle, and symlinks `~/.local/bin/oc`; `install.sh
--uninstall` removes them. Global agent files are used because a profile
plus `OPENCODE_CONFIG` never loads in a Skein room. `oc` now only sets
`OPENCODE_ENABLE_EXA=1`. Top-level keys that cannot go into agent files
(`small_model`, `default_agent`, `$schema`) are dropped. The generator
takes each agent's permission map as generated (complete, so no global
patterns are merged into it). Needs only `opencode` on the target machine.
Sources: `tools/agentgen/src/main.rs` and `tools/agentgen/bundle/opencode/`.

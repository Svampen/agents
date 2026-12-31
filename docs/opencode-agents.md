# OpenCode agents

Same roster as Claude Code (director, orchestrator, explore, researcher,
analyst, coder, operator, scribe, reviewer, tally: 10 roles, plus
the variants `analyst-opus`, `orchestrator-opus` and `director-opus`),
generated from the same sources and switchable between providers.

Verified against https://opencode.ai/docs/agents/, /docs/permissions/,
/docs/config/, /docs/mcp-servers/ and /docs/tools/ on 2026-10-08
(/docs/mcp-servers/ and /docs/permissions/ re-checked 2026-11-30)
(/docs/providers/ on 2026-10-07). Re-check before relying on a field not
listed here.

## Why profiles instead of agent files

OpenCode loads global agent markdown from `~/.config/opencode/agents/`,
but a markdown agent pins one `model`, and the point here is to run the
same roster on several providers: GitHub Copilot at work, a self-hosted
Qwen (the author runs one on a DGX Spark and one on a local RTX 5090), or
OpenRouter. So there is one complete
config per provider, and `oc.ps1` / `oc.sh <profile> [args]` sets
`OPENCODE_CONFIG` to it and runs opencode (2.x: with `--standalone`, see
OpenCode 2).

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
`../prompts/`. `{env:VAR}` substitutes environment variables; a
self-hosted profile uses it for the server URL and key so nothing secret is
committed. `oc` checks the chosen profile: it warns for each `{env:VAR}`
reference that is unset and for a loopback `baseURL` nothing is listening
on, and it accepts any profile file in `agents/opencode/profiles` or in the
gitignored, machine-local `agents/opencode/profiles.local`.

## How the roster is generated

`agents/opencode/` is **generated** by `cargo run -p agentgen`; edit the
sources, not the output.

| Source | Becomes |
|---|---|
| `agents/src/roles/<role>.md` (shared with Claude Code) | `agents/opencode/prompts/<agent>.md` (body rendered for OpenCode) and each agent's permission map |
| `agents/src/variants.toml` | variant agents; only those listing `opencode` in `harnesses` (today `analyst-opus`, `orchestrator-opus`, `director-opus`); `effort` becomes `"variant"` on that agent |
| `agents/src/opencode/permissions.toml` | the named bash policies (`full`, `readonly`, `build`, `git`, `tally`) and the global `external_directory` |
| `agents/src/opencode/profiles/<p>.jsonc` | the hand-set base of a profile: header comments, `$schema`, `default_agent`, `small_model`, `provider`, and `agent.<role>.model` only (`variant` comes from `variants.toml` effort) |
| `agents/src/opencode/profiles.local/<p>.jsonc` (gitignored, machine-local; committed template `example.jsonc.example`) | the same kind of hand-set base, for a profile that stays on one machine; a name equal to a tracked profile is an error |
| all of the above | `agents/opencode/profiles/<p>.jsonc`, the complete generated profile run by `oc` |
| local bases | `agents/opencode/profiles.local/<p>.jsonc` (gitignored, next to `prompts/` so `{file:../prompts/..}` resolves); not committed, so regenerate after a fresh clone. `--check` covers it only when local sources or this directory exist |
| local bases | `agents/opencode/agents.local/<p>/*.md` (gitignored): a full set of global agent files, the same as the Copilot set except each agent's `model`. A removed or renamed base has its old set deleted on the next run, and `--check` flags it. No local bases: nothing is created or checked. Every `.md` file under `agents/opencode/agents.local` belongs to agentgen (hand edits are overwritten, extra or orphaned `.md` files are deleted), so to customise, edit the base or keep files elsewhere. See "Local models in Skein rooms" |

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
| `hindsight_team = [x]` | `hindsight-team_*`: deny, then `hindsight-team_<x>`: allow |
| `mcp = [server]` | `<server>_*`: allow (whole server; see "MCP servers from `mcp`") |

`continue`, `stop`, `monitor` and `notify` have no OpenCode key and are
skipped. The global `permission` block of every profile carries the
full bash policy, `external_directory`, and `skein_*`, `hindsight_*` and
`hindsight-team_*` set to `deny`; each agent then allows its own verbs.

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
(`external_directory`, `skein_*`, `hindsight_*`, `hindsight-team_*`) are carried along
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
  Characters outside `[A-Za-z0-9_-]` become `_`; hyphens are kept, so
  `my-server_*` matches that server's tools.
- MCP servers from `mcp` (verified 2026-11-30 against /docs/mcp-servers/
  and /docs/permissions/): the role field `mcp = ["pixellab",
  "retrodiffusion"]` lists whole servers by their config key. Before,
  unnamed MCP tools were allowed for every agent (there was no global
  deny). Now agentgen emits a global `"<server>_*": "deny"` for every
  server any role lists (after `hindsight_*` and `hindsight-team_*`) and a per-agent
  `"<server>_*": "allow"` for roles that list it. "Agent rules are
  appended after global rules" and the last match wins, so only the roles that
  list a server can use it (coder and orchestrator, + variants; `inet`
  orchestrator only). The servers themselves are
  configured per project, not by the roster. OpenCode has no equivalent of
  claude.ai connectors (servers are added with `opencode mcp add` or in
  config; /docs/mcp-servers/), so names starting `claude_ai_` (such as
  `claude_ai_Miro`) are skipped here, in both the per-agent allow and the
  global deny. The same goes for `claude-in-chrome` (Claude in Chrome
  exists only in Claude Code).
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
  hook can block a tool call. We had one, a `question` guard, and removed it
  in v5.30: on Opus 5.5 via github-copilot, text written in the same step as
  the tool call is often stored as a reasoning part, so the retry it demanded
  was blocked again and the model fell back to prose questions.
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
| local (author's, Spark) | spark/qwen3.8-27b | spark/qwen3.8-27b | spark/qwen3.8-27b |
| 5090 (author's, local GPU) | rtx5090/qwen3.8-27b | rtx5090/qwen3.8-27b | rtx5090/qwen3.8-27b |

`analyst-opus` and `tally` take the orchestrator's model in each profile. The `local`
and `5090` rows are the author's self-hosted profiles. They are not in the
repo: they live only in the author's gitignored `profiles.local` folder. See
"Self-hosted model profiles".

A self-hosted profile runs one model for every role; the roster still buys
context isolation (each subagent starts small) even when it cannot buy a
cheaper model. Measure it before assuming it helps there.

### Self-hosted model profiles

Self-hosted profiles are machine-specific and are not committed. Put them
in `agents/src/opencode/profiles.local/`: copy `example.jsonc.example` to
`<name>.jsonc`, run `cargo run -p agentgen`, then `oc <name>`. The generated
config lands in the gitignored `agents/opencode/profiles.local/`.
A profile does not load in Skein rooms; for those, see
[Local models in Skein rooms](#local-models-in-skein-rooms).

A profile for a self-hosted OpenAI-compatible server (llama.cpp, SGLang,
vLLM) is a copy of an existing profile with:

- a `provider` block (`npm: "@ai-sdk/openai-compatible"`) whose `baseURL`
  and `apiKey` come from `{env:VAR}` references, or, for a server on the
  same machine, a fixed loopback URL such as `http://127.0.0.1:8080/v1`
  with no auth. A LAN server would be `{env:LLM_BASE_URL}` set to
  `http://llm-host.example:8000/v1`.
- `models.<id>.limit` matching the server's context size.
- every agent's `model` (and `small_model`) pointing at that provider.

**Keep `limit.context` equal to the server's `--ctx-size`.** Claiming more
makes opencode compact too late and overflow the server's window instead of
summarising in time.

The author runs two such profiles (not in the repo, see above), same model
and roster, different hardware, and they make a useful example of what
differs:

| | `local` (DGX Spark over the LAN) | `5090` (local RTX 5090) |
|---|---|---|
| serving | SGLang + NVFP4 + DFlash2 | llama.cpp + Q4_K_M + MTP |
| endpoint | `{env:SPARK_BASE_URL}`, Bearer key | `http://127.0.0.1:8080/v1`, no auth |
| context limit | 194048 | **131072** |
| measured, code | 51.4 tok/s | **114.8 tok/s** |
| measured, prose | 23.9 tok/s | **102.4 tok/s** |
| precondition | server reachable, `SPARK_*` set | server started locally |

The loopback URL is fixed because the server binds `127.0.0.1:8080`, so
there is nothing machine-specific to configure and no key; llama.cpp does
not authenticate. Driving it from another machine would mean changing the
bind address too, so it is deliberately not an env var. The server must be
running before `oc` is used; `oc` warns when nothing listens on the
loopback `baseURL`, because the alternative is an opaque connection error
inside the TUI.

The prose gap is far wider than the code gap because both rely on
speculative decoding and acceptance collapses on prose (~1.5-2.2 tokens per
step against 3.3-5.6 on code); only the 5090 has the bandwidth to absorb it.
Numbers measured 2026-09-10, greedy, batch 1.

The `director` runs on the orchestrator's model in every profile.

## Config layers

OpenCode merges config sources in this order, later wins (verified
2026-10-11, https://opencode.ai/docs/config): global
`~/.config/opencode/opencode.json`, the `OPENCODE_CONFIG` file, project
`opencode.json`, `.opencode` directories.

| Source | `oc <profile>` | Skein room | Carries here |
|---|---|---|---|
| Global `opencode.json` | loaded | loaded | share, autoupdate, `mcp.hindsight`, `hindsight_*` deny, (copilot-only) `enabled_providers`; merged in by the bundle installer |
| Global agent files (`~/.config/opencode/agents/`) | loaded | loaded | the roster: prompts, per-agent permissions and each agent's `model` (Copilot, or a local set: see [Local models in Skein rooms](#local-models-in-skein-rooms)) |
| Profile via `OPENCODE_CONFIG` (OpenCode 2: only with `--standalone`, which `oc` passes) | loaded | never (Skein overrides the variable) | provider, `small_model`, per-agent models, agent permissions, share, autoupdate |
| Skein's `OPENCODE_CONFIG` file | not present | loaded | `mcp.skein` only |
| Project `opencode.json` | loaded | loaded | whatever the project sets; wins over the above |
| Shell env snippet (`env/opencode-env.sh`) | via shell, and `oc` sources it | via the login-shell overlay (macOS/Linux; Windows: see Environment on Windows) | `OPENCODE_ENABLE_EXA`, `OPENCODE_DISABLE_AUTOUPDATE`, `NO_PROXY` handling |

Hence the profiles repeat share and autoupdate (so `oc` is safe without
the global merge), while Hindsight lives only in the global layer.

2.x: the `OPENCODE_CONFIG` row applies only to a private server, so `oc`
runs `opencode --standalone` (see OpenCode 2).

## Skein

Skein's agent API reaches opencode as MCP tools named `skein_<verb>`
(server key `skein`, so the verb `skein_info` becomes
`skein_skein_info`).

- The profiles deny `"skein_*"` at the top level and allow per role,
  matching the Claude roster's grants. Only the orchestrator (and its
  variants) gets the nine design-pane verbs, as in the Claude roster;
  no other agent does.
- Inside a room Skein (v0.4.5, verified 2026-10-11) sets `OPENCODE_CONFIG`
  to a static bundled file and ignores the user's value. That file holds
  only `mcp.skein` (remote, `{env:SKEIN_REVIEW_URL}` plus bearer
  headers): no permission, agent, share or autoupdate keys. A profile
  therefore never loads in a Skein room; the agents come from the global
  agent files and the permission/share/autoupdate/Hindsight keys from the
  global `opencode.json`, both installed by the bundle (see Bundle and
  Config layers). A repo checkout can link the agent files instead, also
  for self-hosted models (see
  [Local models in Skein rooms](#local-models-in-skein-rooms)). Skein does not touch `HOME`, `XDG_*` or
  `OPENCODE_CONFIG_DIR`, and overlays the login-shell environment, so the
  env snippet reaches Skein harnesses when sourced from the shell
  profile; that is how `OPENCODE_ENABLE_EXA=1` gets to the researcher.
- The `director` plans in a Skein main-branch room and opens worktree
  rooms with `create_room` using kind `opencode` and agent
  `orchestrator`. Orchestrator, coder, reviewer and scribe prompts carry
  the matching sections: review loop, harnesses, working for a director.
- Skein's `copilot` harness kind gets no MCP injection, so the
  director/Skein flow cannot run there until Skein supports it.
- Rosters stay 1:1 across harnesses, the director to orchestrator flow
  included, each written natively per harness.

## Tally

`tally` and its collector `room-asks` work as on Claude Code; see
[Tally and room-asks](claude-agents.md#tally-and-room-asks) and
[tally.html](explainers/tally.html). Differences:

- `tally` has not yet been run live in OpenCode (as of 2026-12-24).
- `room-asks` reads OpenCode v2 sessions only, not v1.
- The prompt calls the same binary as on Claude Code, at
  `~/.claude/agents/bin/room-asks`.
- The shell allow-list is globs, not agent-guard (see "Remaining
  differences from the Claude roster").

## Hindsight

Roles that carry `hindsight = ["recall", "retain"]` (orchestrator,
director) get `hindsight_recall` / `hindsight_retain` (tools are named
`<server>_<tool>`). Every other agent is denied by the global
`hindsight_*` deny: the server exposes about 38 tools, including
`delete_bank` and `clear_memories`.

The MCP server is defined in the **global** config only
(`agents/src/opencode/global.json`, merged by the bundle installer; see
Bundle), never in a profile: a profile entry would override a working
global one with an empty URL when `HINDSIGHT_MCP_URL` is unset. URL and
key are env references, nothing is committed:

    "mcp": { "hindsight": { "type": "remote", "url": "{env:HINDSIGHT_MCP_URL}",
                            "headers": { "Authorization": "Bearer {env:HINDSIGHT_API_KEY}" } } }

Without the server the permission keys are inert and the prompts'
Hindsight steps simply have no tool. Retain is stored verbatim, so the
prompts exclude secrets, third parties' personal or customer data and
raw logs or command output.

### Team server (`hindsight-team`)

Roles with `hindsight_team = ["recall", "retain"]` (orchestrator,
director, and their variants) also get `hindsight-team_recall` /
`hindsight-team_retain` for a shared team bank on a separate instance.
Verified 2026-12-05 against /docs/permissions/ and /docs/mcp-servers/:
OpenCode keeps hyphens in MCP tool names (`<server>_<tool>`), so the
server name `hindsight-team` gives `hindsight-team_*`. Each agent gets
`"hindsight-team_*": "deny"` and then the two `allow` rules; since the
last matching rule wins, the per-agent deny keeps the server's other
tools (about 35, including `delete_bank`, `clear_memories`,
`update_memory`, `invalidate_memory`, `delete_document`, `update_bank`)
blocked even if a project config overrides the global deny. The
allow-list is deliberately narrow. Unlike `hindsight`, the server is
defined by no global or profile config here: each project configures it
(for example in its `opencode.json`), and without it the keys are inert.
In shared prompt text the tag `{{hindsight-team:<x>}}` renders as
`hindsight-team_<x>` (Claude: `mcp__hindsight-team__<x>`).

## Reasoning effort

Verified 2026-10-14.

- Agent entries accept `variant` ("Default model variant for this agent";
  opencode source `packages/core/src/v1/config/agent.ts`). It is not
  listed on https://opencode.ai/docs/agents.
- Unknown agent keys pass through as provider options (docs/agents
  "Additional", e.g. `reasoningEffort`).
- Built-in variants per https://opencode.ai/docs/models: Anthropic
  high/max, OpenAI none..xhigh.
- github-copilot builds variants from the Copilot `/models` capabilities
  (`packages/core/src/github-copilot/models.ts` `variants()`): GPT gets
  `reasoningEffort`; Claude on the Messages route with adaptive thinking
  gets `{thinking: adaptive, effort}`; otherwise `thinking.budgetTokens`
  (high = max/2, max = max-1).
- Roster choice: `variant: "high"` on `orchestrator-opus` and `director-opus`
  in the copilot and openrouter profiles, mirroring
  Claude orchestrator-opus/director-opus effort high. Not xhigh, because the
  variant list is per model.
- `variants.toml` is the single source: agentgen maps a variant's `effort`
  to `"variant": "<effort>"` on that agent in generated profiles and in
  `bundle-opencode` agent `.md` frontmatter. Src profiles carry only
  `model`; each has `orchestrator-opus`/`director-opus` entries (copilot/
  openrouter: opus model; self-hosted profiles: same Qwen as orchestrator). Plain
  orchestrator/director carry no variant, as in Claude where they follow
  the session. `-fable` stays Claude-only (Copilot fable availability unknown).
- Skein rooms override `OPENCODE_CONFIG`, so OpenCode there runs on the
  global agent files; on a linked repo `cargo run -p agentgen` is enough to
  deliver the change, while a bundle install needs the `bundle-opencode`
  bundle rebuilt and reinstalled.
- Unverified: whether `.md` frontmatter `variant` is honoured (verified only
  for `opencode.json` agent entries); whether Copilot's backend honours effort; whether
  OpenRouter exposes `high` for its opus model.

## Skills (verified 2026-11-07 from https://opencode.ai/docs/skills)

- Global skills are read from `~/.config/opencode/skills`, with
  compatibility paths `~/.claude/skills` and `~/.agents/skills`. The
  skill ID comes from the path. Skills load through the `skill` tool, and
  relative paths in a skill resolve against the `SKILL.md` directory.
- `bundle-opencode` installs `illustrate` into
  `~/.config/opencode/skills/illustrate`.

## OpenCode 2 (verified 2026-12-10)

OpenCode v2.5.1 on Windows, checked with `opencode debug config|agents
--standalone --print-logs`, `opencode models --standalone` and one
`opencode run` probe.

1. **OPENCODE_CONFIG: FAIL before this change, fixed.** 2.x honours
   `OPENCODE_CONFIG` only in a private server. With `--standalone` the
   resolved config lists `<profile>.jsonc` as a source and every agent
   gets the profile model (the author's `local` profile: `spark/qwen3.8-27b`, openrouter:
   `openrouter/anthropic/claude-opus-5`). Without it the client attaches
   to the shared per-user background service (`opencode serve --service`;
   `opencode service status` shows its URL), which ignores the client's
   env: no profile source, models from the `.md` files. From
   https://opencode.ai/docs/cli.md "Background service": "By default,
   OpenCode discovers or starts one shared background server for your
   user account. Every local OpenCode client connects to that server,
   which owns sessions, configuration, integrations, permissions, and
   tool execution." and "Use `--standalone` to run with a private
   server". Merge order holds: profile over global (profile `model` and
   title win; global-only `mcp.hindsight` and the global `rtx5090`
   provider survive). Fix: `oc.ps1` / `oc.sh` run `opencode --standalone`
   (roster v5.55), so `oc` requires OpenCode 2. Skein rooms are unaffected: Skein
   (`crates/skein-daemon`, `pty/sidecar.rs` `sidecar_env`, Skein repo)
   starts its own private `opencode serve` with `OPENCODE_CONFIG`
   (`opencode.v2.json`, `mcp.servers.skein`) and attaches the TUI with
   `--server <url>` (read from source, not run in a room). The config
   docs list no `OPENCODE_CONFIG`; the behaviour is from these runs.
2. **Skills: PASS (indirect).** No `~/.config/opencode/skills` or
   `~/.agents/skills` on the test machine; `~/.claude/skills/illustrate` is
   the `install.ps1` junction, and an `opencode run` listed `illustrate`
   among the available skills. 2.x has no skill-list command, so no
   source path was shown. https://opencode.ai/docs/skills still lists
   `~/.claude/skills` as a global compatibility path.
3. **Permissions: PASS.** V1 `permission` maps are normalised to an
   ordered `{action, resource, effect}` list (`bash` to `shell`, `task`
   to `subagent`, `~` expanded to the home path); built-in defaults come
   first, agent rules after, last match wins. Explore: shell denied, edit
   denied, reads under `?:/git/**` allowed, other paths under `~` outside
   the listed allows ask, as the file intends. Scribe: git
   status/add/commit/push allowed; `git push --force*`,
   `git reset --hard*` and edit denied; `git branch -d` is denied on
   Windows by the case-insensitive `git branch -D*` rule (see "Scribe
   `git branch -d` on Windows" below), confirmed by an
   `opencode run --agent scribe` probe in a scratch repo. `lsp` and
   `todowrite` are kept as ordinary rules with no warning; whether they
   have any effect in 2.x is unverified. https://opencode.ai/v2/permissions.md
   was not reachable, so the V2 semantics come from the resolved dump,
   not the docs.
4. **Providers: PASS.** The author's local/5090 self-hosted `provider` blocks become
   `providers.<id>` with `npm` mapped to
   `package: "aisdk:@ai-sdk/openai-compatible"` and `options` to
   `settings` (baseURL, apiKey); `models.<id>.limit` is unchanged (5090
   131072 context, spark 194048). `opencode models --standalone` lists
   `rtx5090/qwen3.8-27b` and `spark/qwen3.8-27b`. An unset
   `{env:SPARK_BASE_URL}` resolves to "" silently. copilot:
   `enabled_providers` becomes a `policies` list (`provider.use * deny`,
   `github-copilot allow`); `opencode models` under copilot was empty
   here (no Copilot login on the test machine, cause unconfirmed).
   `small_model` maps to `agents.title`.
5. **Startup warnings: PASS.** No V1-field warnings for the profiles, the
   global config or the 20 agent `.md` files. V1 keys are migrated in
   memory silently (`autoupdate: false` to `update: "disable"`,
   `mcp.<x>` to `mcp.servers.<x>`, `enabled` to `disabled`). The only
   WARN is `mcp pool ignored: server speaks an older protocol` for the
   hindsight server (protocol 2025-11-25); it still connects with 36
   tools.

- Open item: the generator still emits the V1 format (`agent`,
  `permission`, `provider`, `small_model`, `enabled_providers`), which
  OpenCode 2 accepts via migration. Migrating agentgen to V2
  (`agents`/`permissions`/`providers`) is out of scope. Per
  https://opencode.ai/docs/migrate-v1.md do not mix V1 and V2 keys within
  `agents`/`providers` or one agent file.

## MCP tool context (checked 2026-11-30)

OpenCode v2 (v2.4.3, 2026-11-29) puts MCP tools behind "Code Mode" by
default: per-server `codemode` (default true), tools reached through an
`execute` tool as `tools.<server>.<tool>(...)`
(https://opencode.ai/docs/mcp-servers). Denying `execute` or setting
`codemode: false` lists tools directly with full definitions in every
request (https://opencode.ai/docs/tools). In the v2 source
(`packages/core/src/tool.ts`, `Tool.snapshot`) a denied tool is left out
of both the direct list and the Code Mode catalog, so our global
`<server>_*` deny plus per-agent allow also cuts context. Our profiles
never set `codemode`, so no OpenCode output change in v5.45. Unmeasured:
the size of the Code Mode catalog for a large server. The v2 agents docs
call top-level `permission` and `tools` legacy; our generated config still
uses them (see the open item under OpenCode 2).

## Remaining differences from the Claude roster (forced by the harness)

- No `TaskStop`, `SendMessage`, `Monitor`, `PushNotification`
  counterparts. A partial subagent cannot be continued or stopped: it is
  re-briefed with a new task.
- No PowerShell tool; shell is `bash` only.
- No claude.ai connectors: `mcp` names starting `claude_ai_` are emitted
  for Claude only.
- No Claude in Chrome: the `mcp` name `claude-in-chrome` is emitted for
  Claude only.
- `todowrite` exists only in OpenCode (Claude's task tools are not
  granted anyway).
- `orchestrator-fable` and `director-fable` are Claude-only; the profile
  chooses models in OpenCode. The `-opus` variants and `analyst-opus` exist in both.
- Shell enforcement. Claude uses agent-guard, which parses commands and
  checks paths; OpenCode has ordered glob patterns in `bash`. The
  readonly/build/git/full policies mirror agent-guard as far as globs can
  (`"*": allow` then denies; deliberate divergences below), and cannot mirror: path containment and
  the temp-dir exceptions, redirects (`>`), `cd` tracking, short-flag
  combinations (`rm -fr` vs `rm -rf`), and nested shells (`bash -c`,
  `eval`), control keywords and variables, or the single-key read
  `git config <key>` (denied: a glob cannot tell it from a set). It is a
  guard against accidents in both harnesses.
- `tally` is the one allow-list (`"*": deny`, then allows, then denies),
  mirroring agent-guard's `tally` mode. A redirect on a simple command is
  part of the text OpenCode matches (read from the v1.18.35 and v2.5.1
  sources, 2026-12-24), so it denies `*>*`, `2>&1` and `/dev/null`
  included. In v1.18.35 a redirect on its own line or on a `{ }`/`( )`
  group is not matched at all. A glob also cannot see file operands of
  `head`/`tail`/`wc`/`grep`/`cut`, `git diff` on paths outside the repository,
  unquoted glob characters, or a quoted or split option (`--out"put"=x`); the collector is allowed
  only by bare name or as `~/.claude/agents/bin/room-asks`, since a
  wildcard path would also match another program's arguments. Brackets,
  braces, backticks, `$`, `<` and the listed unusual spaces, dashes and
  quotes are denied anywhere in a segment, so unlike agent-guard it also
  denies parentheses inside a quoted grep pattern.
- The coder preloads `illustrate` on Claude Code (`skills:`). OpenCode
  has no preload: it gets `permission.skill = {"*": deny, "illustrate":
  allow}` and loads the skill on demand with the `skill` tool.
- Project instructions come from `AGENTS.md` in OpenCode, `CLAUDE.md` in
  Claude Code; the prompts name whichever the harness loads.
- `AskUserQuestion` is the `question` tool in OpenCode.
- Claude-only Hindsight passages, each reduced to a one-liner in the
  OpenCode render: the auto-memory index (Claude loads it automatically,
  so OpenCode says only that nothing loads project facts automatically
  and the recall is needed) and the `MAX_MCP_OUTPUT_TOKENS` limit (Claude
  rejects an oversized tool result; OpenCode says such a result floods
  your context).
- The OpenCode policies mirror agent-guard per decision: scribe (`git`),
  coder and operator (`build`) and director and orchestrator (`full`)
  run unlisted commands without prompting. Deliberate divergences
  (2026-10-11), because a prompt costs more here than a block does there:
  `build` asks on recursive rm (agent-guard denies it), on `chmod -R`,
  chown and git push; `full` asks on recursive rm, `chmod -R`, chown,
  git push and `reset --hard`, and allows recursive rm in temp dirs and
  `./`; every policy denies bare `sh`/`bash`/`zsh` and `-s`; pkill and
  killall stay denied in `build` as in agent-guard. Operator and scribe
  have no `webfetch`; Claude does not grant it to them either.
- How rooms work, decide and log with a guided flag (roster v5.66, OpenCode
  v3.37): same as on Claude, see [How rooms
  work](claude-agents.md#how-rooms-work-decide-and-log-with-a-guided-flag-roster-v566).
  No permission change.
- Director archive-and-remove flow (roster v5.66, OpenCode v3.37): the
  same flow as on Claude applies, see [Director: archive and
  sweep](claude-agents.md#director-archive-and-sweep-roster-v566). No permission change
  was needed: the `full` policy allows `git worktree remove` and
  `git branch -d`, and worktree paths fall under the existing
  `external_directory` allows. The scribe's `git` policy still denies
  `git worktree remove` and `git branch -D`, by design.
- Scribe `git branch -d` on Windows (roster v5.54; verified 2026-12-10 from
  https://opencode.ai/docs/permissions/ and `wildcard.ts` / `policy.ts` in
  anomalyco/opencode): the docs say "Backslashes are normalized to slashes,
  and matching is case-insensitive on Windows", and the source ignores case
  for shell rules on win32 only (last matching rule wins). The `git` policy's
  `git branch -D*` deny therefore also denies `git branch -d` on Windows, and
  a glob cannot tell the two apart, so any allow for `-d` would allow `-D`
  there too. `permissions.toml` is left as is: OpenCode's scribe on Windows
  cannot delete a merged branch (the safe side); on Linux and macOS the deny
  matches `-D` only. agent-guard on Claude Code is case-sensitive and allows
  `-d`.
- `external_directory` (ask outside the launch directory, with the allow
  and deny list in Permission prompts) is OpenCode-only.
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
| `external_directory` is `ask` for any path outside the launch directory (audit 2026-10-11: 33 of 83 prompts, temp dir and Skein worktrees under `~/git`) | ordered map: `"*"` ask; allow `~/git/**`, temp dirs, `~/.config/opencode/**`, OpenCode's log dir; deny `~/.ssh`, `~/.gnupg`, `~/Library/Keychains`. Windows (verified 2026-10-11, opencode 1.18.35 source and a live run, see below): `~` expands to `C:\Users\NAME/git/**`, and matching turns `\` into `/` on both sides, so the `~` rules work. The real gap was git worktrees outside `~/git` (e.g. `<drive>:\git\<repo>-wt`), so `?:/git/**` is also allowed (`?` matches one char, so it cannot match POSIX paths) |
| OpenCode matches each segment of a compound command separately (observed in its log, not in the docs), so `curl * \| sh` rules never fired | removed; every policy denies a bare `sh`/`bash`/`zsh` and `-s` (stdin) instead |
| coder/operator asked or denied on `rm -r`, `chmod`, `pkill` | `build`: recursive rm asks (temp dirs and `./` allowed), `chmod -R`, chown, git push ask; pkill/killall stay denied, kill by PID allowed. `full`: plain rm/rmdir/chmod/kill/pkill allowed, recursive rm asks |
| old read-only agent maps had `"*": "ask"` for bash | read-only roles now mirror agent-guard: `"*": allow` plus denies |
| the bundle merged global `ask` patterns into build/git agents | agent keys replace global ones wholesale; each policy is complete per agent |
| stale global agent files in Skein rooms | nothing automatic. Linked repo: `cargo run -p agentgen`. Bundle install: reinstall the bundle after regenerating (`bundle-opencode`, then `install.sh` or `install.ps1`) |

`external_directory` on Windows, from sst/opencode v1.18.35 source:
`tool/external-directory.ts` L25-33 (the subject is the realpath'd
directory plus `\*`, only for paths outside the project);
`permission/index.ts` L178-194 (only a leading `~` or `$HOME` is
expanded; `%USERPROFILE%` is not) and `findLast` (the last matching rule
wins); `core/src/util/wildcard.ts` L3-13 (`\` becomes `/` on both sides,
`*` and `**` become `.*`, `?` is one character, case-insensitive on win32
only); `agent.ts` L108-125 (built-ins: `*` ask, only `%TEMP%\opencode\*`
allowed). Live run with `opencode run --print-logs --log-level DEBUG`
(`evaluated permission=external_directory` lines):

| Path | Before | After `?:/git/**` |
|---|---|---|
| temp file | allow (`~/AppData/Local/Temp/**`) | allow |
| sibling worktree `<drive>:\git\<repo>-wt\...` | ask (auto-rejected by `opencode run`) | allow |
| `~/.ssh/<file>` | deny | deny |
| `C:\Windows\win.ini` (control) | ask | ask |

The subject uses long names even when the file is reached through an 8.3
path.

## Measuring

    cargo run -p harness-cost -- opencode report --days 7 --by agent
    cargo run -p harness-cost -- opencode run

Dollar figures are opencode's own per-message estimate. Since
2026-06-01 GitHub Copilot bills all plans in token-based AI Credits
(https://docs.github.com/en/copilot/concepts/billing/usage-based-billing-for-individuals),
so delegation economics match the Claude side: a cheaper model for
bulk reading and a fresh small context per subagent both pay off. The
estimate still need not equal the invoice; compare shapes and token
counts across profiles.

## Install by symlink

`agentgen` also writes `agents/opencode/agents/*.md`, the same global agent files the bundle carries (copilot profile). `install.sh` / `install.ps1` link `~/.config/opencode/agents` to that directory (symlink / junction; an existing real directory is moved aside to `agents.bak-<timestamp>`), so regenerating updates OpenCode with no reinstall. The bundle below remains for other machines. Its installers refuse to run when `~/.config/opencode/agents` is a link (`install.sh` and `install.ps1` exit with an error), so the bundle is for machines without the repo link. On a linked machine, `cargo run -p agentgen` is enough.

### Local models in Skein rooms

Checked 2026-12-29. In a Skein room `OPENCODE_CONFIG` is Skein's, so an `oc`
profile never loads and the agents come only from the global agent files. The
default set pins Copilot models. To run the roster on your own model there,
link the set generated for your local profile.

**Do not skip step 2.** Agent files cannot define a provider, and the profile's
`provider` block does not load in rooms.

1. Create the base: copy `agents/src/opencode/profiles.local/example.jsonc.example`
   to `<name>.jsonc` in the same folder and edit it.
2. Define the provider globally, in `~/.config/opencode/opencode.json`, with
   the same provider id and model ids as the profile. The environment
   variables it references (such as `LLM_BASE_URL`, for example
   `http://llm-host.example:8000/v1`, and `LLM_API_KEY`) must also reach
   Skein (see "Skein" and "Environment on Windows"). See
   https://opencode.ai/docs/providers/. OpenCode 2 docs name the key
   `providers`; the older `provider` is migrated
   (https://opencode.ai/docs/migrate-v1/).
3. Generate: `cargo run -p agentgen`.
4. Install: `./install.sh --opencode-profile <name>`, or
   `.\install.ps1 -OpenCodeProfile <name>` on Windows. This links
   `~/.config/opencode/agents` to `agents/opencode/agents.local/<name>`. A
   missing or not yet generated set, or one whose base is gone, fails before
   anything changes. Restart OpenCode sessions.
5. After every update of the clone, run `cargo run -p agentgen` again. The
   local set is not in git, so a pull does not refresh it.
6. To switch back: `./install.sh --opencode-profile copilot` (or
   `-OpenCodeProfile copilot`). A run without the option keeps a local link
   and says so; it warns if the link's target is gone.

The `model` in a global agent file beats the `agent` / `agents` map in the
global `opencode.json`, because markdown loads after the JSON in the global
directory (source, v2.7.0:
https://github.com/anomalyco/opencode/blob/v2.7.0/packages/core/src/config.ts#L336-L340;
https://opencode.ai/docs/agents/ only says later values replace earlier ones).
So setting models there does not change the roster. Config loaded later
(`OPENCODE_CONFIG`, project config) still beats the agent file.

On a server with one request slot (llama.cpp `--parallel 1`, for example),
parallel subagents queue, so fan-out is no faster there.

## Bundle

    cargo run -p agentgen -- bundle-opencode [--out dir]

Writes `dist/opencode-agents-copilot.zip`: generated agent files
`agents/<name>.md` (frontmatter `description`, `mode`, `model`,
`permission`; body is the prompt), a `bin/oc` launcher, `install.sh`,
`install.ps1` (see Windows below) and a README. The installer copies the agent files into
`~/.config/opencode/agents/` with a checksum manifest and backups, like
the Claude bundle, and symlinks `~/.local/bin/oc`; `install.sh
--uninstall` removes them. Global agent files are used because a profile
plus `OPENCODE_CONFIG` never loads in a Skein room. `oc` only sources the env
snippet. Top-level keys that cannot go into agent files
(`small_model`, `default_agent`, `$schema`) are dropped. The generator
takes each agent's permission map as generated (complete, so no global
patterns are merged into it). Needs only `opencode` on the target machine.
Sources: `tools/agentgen/src/main.rs` and `tools/agentgen/bundle/opencode/`.

Besides the agent files the installer does three more things:

- **Global config merge** (default on; `--no-global-config` skips;
  `--copilot-only` also adds `enabled_providers: ["github-copilot"]`).
  It merges `agents/src/opencode/global.json` into
  `~/.config/opencode/opencode.json`: share `"disabled"`, autoupdate
  false, `mcp.hindsight` (`{env:HINDSIGHT_MCP_URL}`, bearer
  `{env:HINDSIGHT_API_KEY}`) and the `hindsight_*` deny. If the file is
  absent it is written. If present, `jq` merges and the user's existing
  values win; the old file is saved as `opencode.json.bak.<UTC
  timestamp>`, and nothing is written if it is already up to date. An
  `opencode.jsonc` is left untouched: merge by hand. Uninstall does not
  revert the merge.
- **Env snippet.** `env/opencode-env.sh` (`.ps1` on Windows) is sourced
  from the shell profile so both `oc` and Skein harnesses get it (Skein
  overlays the login-shell environment on macOS/Linux only; for Windows
  see Environment on Windows). It sets `OPENCODE_ENABLE_EXA`
  and `OPENCODE_DISABLE_AUTOUPDATE`, and a VPN-aware `NO_PROXY` /
  `no_proxy` driven by `OC_VPN_PROBE`, `OC_NO_PROXY_EXTRA` and
  `OC_NO_PROXY_TOGGLE` (see the file header). `OPENCODE_DISABLE_DEFAULT_PLUGINS`
  is deliberately not set: it would drop provider auth such as the
  Copilot login. Two caveats. The first source saves the original
  `NO_PROXY` in `OC_NO_PROXY_BASE` (`OC_NO_PROXY_BASE_LC` for `no_proxy` in
  the `.sh`), so editing `NO_PROXY` by hand later in the same shell is
  overwritten on the next source; unset `OC_NO_PROXY_BASE` to re-capture.
  And the macOS default probe treats any `utun*` default route as VPN,
  which misfires on Tailscale, WireGuard and similar; set `OC_VPN_PROBE`
  explicitly there.
- **Reinstall** after regenerating. On bundle-installed machines, the
  agent files are copied, not linked. (The repo install links them.)

### Windows

The zip also holds `install.ps1` (Windows PowerShell 5.1) with
`bin\oc.ps1`, `bin\oc.cmd` and `bin\opencode-env.ps1`. It has the same
semantics as `install.sh` (agent files with backups, and the
global config merge, done in PowerShell without `jq`; the user's values win, a
changed file is backed up, an up-to-date one is not rewritten), but its manifest
uses SHA256 where `install.sh` uses `cksum`, so the manifests are not
interchangeable: do not alternate between the two installers on one machine
(it would back up every agent file). `XDG_CONFIG_HOME` is honoured. The
rewritten `opencode.json` may show `\u003c`-style escapes for `<>&'` (same
content). Flags:
`-Uninstall` (keeps files you edited), `-NoGlobalConfig`, `-HomeDir` (a
scratch home, for testing). It refuses an `opencode.json` that contains
comments, and a target file without the installer's marker. The launcher
goes into `%LOCALAPPDATA%\opencode-agents\bin`. The installer never edits
`PATH`, the environment or `$PROFILE`; it prints the hints instead.
Tested on Windows PowerShell 5.1 against a scratch home: fresh install,
no-op rerun, user values win, comment refusal, edited-file backup,
uninstall keeps edited files, marker refusal, `opencode.json` of `{}`,
top-level array refused, non-object `permission` kept while the rest merges,
relative `-HomeDir`.

## Environment on Windows

Verified 2026-10-11 from Skein v0.4.5 (`app/src-tauri/src`). The macOS/Linux
login-shell overlay does not exist on Windows, so sourcing
`opencode-env.ps1` from `$PROFILE` does not reach a Skein harness.

- The harness inherits Skein's own process environment
  (`pty/env.rs:102-118`, `CommandBuilder::new`). The login-shell overlay
  is macOS/Linux only (`probe.rs:244-253` marks Windows NotApplicable).
  Only `PATH` is re-read live, from HKLM and HKCU (`env.rs:102-110`,
  `323-331`). No shell and no `$PROFILE` wraps the harness (`pty/mod.rs:273`).
- Skein's `extraEnv` (`spawn_settings.rs:86`; Settings, extra environment
  variables; stored in `settings.json` in Skein's app data directory) is
  global, applies on every platform, takes literal values (no expansion)
  and wins over the inherited environment. `PATH`, `TERM`, `COLORTERM`,
  `SHELL` and `SKEIN_*` are reserved and ignored (`env.rs:55-80`,
  `193-210`). `OPENCODE_CONFIG` is injected last.

Supported ways to set the variables the snippet sets:

1. **Skein `extraEnv`** for static values: `OPENCODE_ENABLE_EXA=1`,
   `OPENCODE_DISABLE_AUTOUPDATE=1`.
2. **User environment variables**, then restart Skein (inference: Skein
   reads its environment at start):

       [Environment]::SetEnvironmentVariable('OPENCODE_ENABLE_EXA', '1', 'User')
       setx OPENCODE_DISABLE_AUTOUPDATE 1

`NO_PROXY` is different: `opencode-env.ps1` computes it per launch from the
VPN state (`OC_VPN_PROBE` and friends), and a static `extraEnv` or user
variable cannot follow that state. Do not set a static `NO_PROXY` for
Skein. Either start Skein from a PowerShell where `opencode-env.ps1` was
dot-sourced (Skein inherits the process environment, `env.rs:102`, so the
harnesses get the value computed for that session; it goes stale if the
VPN state changes), or, only if safe on your network, set the union of the
hosts that should bypass the proxy in both states. Skein itself already
forces `NO_PROXY` for loopback.

No helper script sets these: writing persistent user environment is the
user's call, so the commands are shown instead.

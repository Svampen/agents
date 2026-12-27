# Claude Code agents

One `.md` per agent: YAML frontmatter, then the system prompt as the body.
Installed by junction/symlink to `~/.claude/agents/` (see `../install.*`).

`agents/claude/` is **generated** by `cargo run -p agentgen` from one
source shared with OpenCode: `agents/src/roles/<role>.md` (TOML
frontmatter plus a harness-neutral body) and `agents/src/variants.toml`.
Edit those, not the output. See "How the Claude files are generated"
below; the OpenCode side is in `opencode-agents.md`.

Verified against https://code.claude.com/docs/en/sub-agents on 2026-11-30.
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
  flag still wins), `effort` (overrides the session effort), `tools`
  (including the `Agent(name, name)` allowlist, which works only here),
  `permissionMode`, `initialPrompt` (auto-submitted first turn),
  `memory`, and, per the page's own notes (re-read 2026-10-08),
  `mcpServers` (inline servers connect at startup next to `.mcp.json`
  and settings servers) and `hooks` (they run alongside `settings.json`
  hooks). An earlier version of this file listed those two as ignored;
  the current page says they apply in both contexts.
- Fields **ignored** in that mode: `omitClaudeMd` (so CLAUDE.md loads
  even if set; v2.1.271+). The page no longer lists the rest
  (`description`, `background`, `maxTurns`, `skills`, `color`,
  `isolation`) either way, so treat them as unconfirmed.
- The agent name shows as `@<name>` in the startup header, so you can
  confirm which variant is active.

## Frontmatter (per the docs)

| Field | Values | Notes |
|---|---|---|
| `name` | lowercase letters and hyphens | required; at most 256 characters; no `:` (reserved for plugin-scoped ids like `my-plugin:reviewer`) and no leading `-`; a file violating this is skipped with a debug-log error |
| `description` | text | required; this is what Claude reads to decide when to delegate — lead with "Use proactively for…" |
| `tools` | `Read, Grep, Glob, Bash, PowerShell, Edit, Write, WebFetch, WebSearch, Skill, AskUserQuestion, SendMessage, TaskCreate, TaskUpdate, TaskList, TaskGet, TaskOutput, TaskStop, Monitor, PushNotification, LSP, Agent`, `Agent(name, name)`, `mcp__<server>` or full MCP tool names | inherits everything if omitted; an allowlist hides every MCP tool not listed |
| `disallowedTools` | tool names, `mcp__<server>`, `mcp__<server>__*`, `mcp__*` | denied from the inherited pool |
| `model` | `sonnet`, `opus`, `haiku`, `fable`, `inherit`, or a full id like `claude-opus-5` | inherits the main conversation's model if omitted |
| `permissionMode` | `default`, `acceptEdits`, `auto`, `dontAsk`, `bypassPermissions`, `plan`, `manual` | inherits if omitted |
| `skills` | skill names | preloaded into the subagent's context |
| `mcpServers` | server names or inline definitions | ignored for plugin subagents; applies in both subagent and main-session mode |
| `memory` | `user`, `project`, `local` | persistent memory scope |
| `maxTurns` | integer | cap on agentic turns |
| `omitClaudeMd` | `true` | launch the subagent without user/project/local CLAUDE.md (managed policy files still load); for subagents that take all context from the brief; ignored in `--agent` main-session mode; Claude Code 2.1.271+. Not used here: roster subagents rely on CLAUDE.md |
| `effort` | `low`, `medium`, `high`, `xhigh`, `max` | overrides the session level |
| `color` | `red`, `blue`, `green`, `yellow`, `purple`, `orange`, `pink`, `cyan` | task-list colour |
| `initialPrompt` | text | first turn when run as main session |
| `background`, `isolation: worktree`, `experimental` | see docs | not used here yet |
| `hooks` | `PreToolUse` etc. | used for agent-guard, see below |

### Invalid frontmatter

Per https://code.claude.com/docs/en/sub-agents (read 2026-12-24), Claude
Code skips a file whose YAML does not parse and writes the error to the
debug log (`--debug`); nothing is shown in the session. The page says
nothing about quoting `description`.

Tested on 2.1.357 (2026-12-24), it is more lenient than that. With an
unquoted `description` containing a colon plus space, an agent without
`hooks` still loads, but one with `hooks` is dropped: the debug log says
`Invalid hooks in agent '<name>'`, expected a record, received a string.
The same director file loads without a `hooks` line and is dropped with
one. `claude plugin validate <dir>/agents`, which the page recommends for
finding such files, passed the broken file, also with `--strict`. The
guard here is the agentgen test that parses every generated file as YAML.

To see which agents load, without logging in or spending tokens: copy the
files to `<dir>/agents` for an empty `<dir>`, run
`CLAUDE_CONFIG_DIR=<dir> claude -p hi --agent orchestrator-opus
--output-format stream-json --verbose` and read `agents` in the `init`
event.

Built-in tool names, per https://code.claude.com/docs/en/tools-reference
(verified 2026-09-15): `AskUserQuestion`, `SendMessage`, `TaskCreate`,
`TaskUpdate`, `TaskList`, `TaskGet`, `TaskStop`, `Monitor`,
`PushNotification`, `LSP` join the tools already named in the `tools` row
above. `TaskCreate`, `TaskGet`, `TaskUpdate` and `TaskList` are on by
default only for older models (Claude 3.x, Opus 4-4.7, Sonnet 4-4.6,
Haiku 4.5); newer models get them only via `CLAUDE_CODE_ENABLE_TODO_TOOLS=1`,
`--allowedTools` or the SDK options (re-verified 2026-09-27). Listing them in
agent `tools` frontmatter is not among those, and a director session found
them absent, so the roster no longer grants them (v5.6). `TaskStop` is not
gated this way. `Monitor` follows the same
permission rules as `Bash`.

Verified against https://code.claude.com/docs/en/sub-agents and
/tools-reference on 2026-09-26: a background subagent keeps only these
built-in tools regardless of what `tools` lists — `Read`, `Grep`, `Glob`,
`LSP`, `Bash`, `PowerShell`, `Edit`, `Write`, `NotebookEdit`, `WebFetch`,
`WebSearch`, `TodoWrite`, `Skill`, `ToolSearch`, `EnterWorktree`,
`ExitWorktree`, `Monitor`, `TaskStop`, `SendMessage`, `Artifact` (plus
`SubagentHandback`); every other built-in is removed silently even if
listed. A command that times out is moved to the background, not
stopped — one started by a foreground subagent stops at that subagent's
final response, but one started by the main conversation or by a
background subagent keeps running after it. `TaskStop` stops a
background task by ID (also teammates and named background agents) and
is not deprecated; `TaskOutput` is deprecated in favour of `Read` on the
output file.

## Skills (verified 2026-11-07 from https://code.claude.com/docs/en/skills and /sub-agents)

- Personal skills live at `~/.claude/skills/<name>/SKILL.md`; the skill
  directory may be a symlink. All frontmatter is optional; `name`
  defaults to the directory name. `description` plus `when_to_use` are
  truncated at 1,536 characters in the skill listing. Keep `SKILL.md`
  under 500 lines and put detail in supporting files linked by relative
  path.
- A subagent's `skills:` field is a YAML list. The full skill content is
  injected at startup, and `Skill` does not need to be in `tools`.

**The `illustrate` skill** lives at `skills/illustrate/`: top-level
because it is harness-neutral and hand-written, not generated (like
`plugins/`). `install.*` links it into `~/.claude/skills`. The coder
preloads it (`skills = "[illustrate]"` under `[claude]`); the reviewer,
orchestrator and director reference it in their prompts. The reference
style is a project's `docs/design/architecture.md` (Mermaid) and
`docs/journey/` (HTML/SVG scenes).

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

## How the Claude files are generated

Source: `agents/src/roles/<role>.md`, one per role (11), shared with
OpenCode, and `agents/src/variants.toml` for model/effort variants. A
role is TOML frontmatter (`+++`) plus a body written with tags
(`{{tool:read}}`, `{{skein:x}}`, `{{harness}}`, `{{agent}}` (the output agent's own name), `{{#claude}}...{{/claude}}`)
that render per harness; a harness-only tool in shared text is an error.
The frontmatter fields: `name`, `description`, `color`, `mode`,
`tools` (tool ids), `shell` (`none|readonly|build|git|full|tally`),
`subagents`, `skein`, `hindsight`, `hindsight_team`, `mcp`, plus `[claude]` (`model`) and
`[opencode]` extras.

The emitted Claude frontmatter has the keys `name`, `description`,
`tools`, `model`, `color`, `hooks`, in that order. `description` is
always written as a double-quoted string, because it is free text and a
colon plus space is invalid in an unquoted YAML value (see "Invalid
frontmatter" below); the other values are written as they are. The
`tools` line is
built in this order: the role's tool ids mapped to Claude names, with
the id `shell` standing for `Bash, PowerShell` at that position; then
`mcp__plugin_skein_api__<verb>` for each `skein` entry; then
`mcp__hindsight__<verb>` for each `hindsight` entry; then
`mcp__hindsight-team__<verb>` for each `hindsight_team` entry; then
`mcp__<server>__*` for each `mcp` entry; then
`Agent(a, b, ...)` from `subagents`. A role with shell policy
`readonly`, `build`, `git` or `tally` also gets the one-line `hooks` entry that
runs `agent-guard <policy>` (see Command guard); `full` and `none` get
none. Variants stamp `model`/`effort` from `variants.toml`;
`orchestrator-*` and `director-*` and `liaison-fable` are Claude-only,
`liaison-opus` and `analyst-opus` are in both rosters.

The `mcp` field (verified 2026-11-30) lists whole project MCP servers by
their exact `.mcp.json` key; the roster does not configure the servers.
Per the sub-agents docs an explicit `tools` allowlist hides every MCP
tool it does not name, so a whole server must be named `mcp__<server>__*`
(the docs' example says a bare `mcp__<server>` matches none of that
server's tools; always use the `__*` form). Hyphens in server
names are kept (`mcp__retro-diffusion__ping`). The docs say a subagent
usually fails to launch only when no entry resolves; they do not say what
happens when some do not. Empirically (Claude Code 2.1.332, `claude -p`,
haiku, scratch projects): a subagent with `mcp__pixellab__*,
mcp__retro-diffusion__*` plus normal tools launches fine when no such
servers exist (the entries are silently ignored); with a stub stdio server
keyed `retro-diffusion` (loaded with `--strict-mcp-config --mcp-config
.mcp.json`) the subagent saw and called `mcp__retro-diffusion__ping`.
Not tested: interactive approval of project `.mcp.json` servers (the
/mcp docs say interactive sessions prompt before using project-scoped
servers; `-p` loads them without asking) and a real pixellab server.
Only coder and orchestrator (+ variants) list `pixellab`,
`retrodiffusion`, `godot`, `miro`, `claude_ai_Miro` and `elevenlabs`:
generation spends paid credits, and the Godot and Miro servers can change a project or board.
Only orchestrator (+ variants) lists `inet` (the inet.se customer MCP server).
The roster key `retrodiffusion` matches Retro Diffusion's documented setup
(`claude mcp add --transport http retrodiffusion https://mcp.retrodiffusion.ai/mcp
--header "Authorization: Bearer <key>"`). Its plugin install (`/plugin install
pixel-art@retro-diffusion`) exposes tools under a `mcp__plugin_...` prefix,
which the roster does not cover; use the `claude mcp add` route.

Entries per server (verified 2026-11-30; `claude-in-chrome` 2026-12-04;
`inet` added 2026-12-06 and `elevenlabs` 2026-12-09, not verified against a live
server):

- `elevenlabs`: a project server keyed `elevenlabs` (ElevenLabs audio
  generation, spends paid credits); tools `mcp__elevenlabs__<tool>`; coder and
  orchestrator (+ variants) list it; added 2026-12-09.
- `inet`: a project server keyed `inet` (the inet.se customer MCP server);
  tools `mcp__inet__<tool>`; only orchestrator (+ variants) lists it; added
  2026-12-06.
- `godot`: a project server keyed `godot` (tools like
  `mcp__godot__get_project_info`).
- `miro`: a project `.mcp.json` server keyed `miro`. Miro's own docs
  suggest the key `miro-mcp` (endpoint `https://mcp.miro.com/`); a project
  using that key must rename it `miro`, or the roster must list
  `miro-mcp`. Miro installed as the Claude plugin
  `miro@claude-plugins-official` has tools `mcp__plugin_miro_<server>__*`,
  which `miro` does not cover.
- `claude_ai_Miro`: a claude.ai connector. Connectors exist only in Claude
  Code; their tools are `mcp__claude_ai_<server>__<tool>`, where
  `<server>` is the display name without "claude.ai ", with spaces and
  punctuation other than `-` turned into `_`
  (code.claude.com/docs/en/permissions, /mcp). agentgen treats any name
  starting `claude_ai_` as a connector: emitted for Claude, skipped for
  OpenCode. Live check (Claude Code 2.1.332): `claude mcp list` showed
  `claude.ai Miro: https://mcp.miro.com - Connected`; a subagent with
  `mcp__claude_ai_Miro__*` saw about 45 tools, such as
  `mcp__claude_ai_Miro__board_show` and
  `mcp__claude_ai_Miro__canvas_read_as_svg`. In `-p` mode the main session
  reported the connector "still connecting" on its first turn, so
  connectors can load late. Opt-outs exist (`disableClaudeAiConnectors`,
  `ENABLE_CLAUDEAI_MCP_SERVERS=false`). The Miro tool set includes write
  tools (`board_create`, `canvas_update_from_svg`, `comment_create`); the
  wildcard grants all of them, by decision.
- `claude-in-chrome`: the Claude in Chrome extension's MCP server
  (verified 2026-12-04). code.claude.com/docs/en/chrome names it
  `claude-in-chrome` ("Run `/mcp`, select `claude-in-chrome`, then select
  View tools"). It is turned on with `claude --chrome` or `/chrome` (which
  can make it the default); a project's env cannot turn it on. It is
  unavailable with API-key auth, Bedrock, Vertex, Foundry or ZDR. Tools
  follow the general `mcp__<server>__<tool>` rule (/permissions); the
  Chrome page does not spell the prefix out, but Claude Code's injected
  Chrome instructions in a live session name
  `mcp__claude-in-chrome__tabs_context_mcp` (observed 2026-12-04). Per
  /sub-agents an explicit `tools` allowlist hides the Chrome tools unless
  it names `mcp__claude-in-chrome__*`; without it, `/chrome` in an
  orchestrator session gave no browser tools. Tool search defers all MCP
  tools by default (/mcp) and the docs list no exemption for Chrome, so the `ToolSearch`
  entry (v5.45) covers it. Chrome is Claude-only: agentgen skips it in
  OpenCode output, like `claude_ai_*`. Only orchestrator (+ variants) lists
  it.

`cargo run -p agentgen -- --check` compares all generated trees (Claude
files, OpenCode prompts, OpenCode profiles) for stale and orphaned
files; `bundle` and `bundle-opencode` generate in memory, so they cannot
ship stale output.

## Roster

| Agent | Model | Role |
|---|---|---|
| orchestrator | inherits (pick with `/model`) | the lead you talk to; delegates by default; may open a harness in its own room on the user's yes; also gets the `pixellab`, `retrodiffusion`, `godot`, `miro`, `inet` and `elevenlabs` project MCP servers, the claude.ai Miro connector and Claude in Chrome (`claude-in-chrome`) |
| orchestrator-fable | fable, effort xhigh | same body, stamped from `variants.toml` |
| orchestrator-opus | opus, effort high | same body, stamped from `variants.toml` |
| director | inherits (pick with `/model`) | main session for a Skein main-branch room; plans with the user, opens worktree rooms via `create_room`, tracks them via Skein's room listing and mail, archives finished rooms via `close_room` on the user's yes, opens harnesses in rooms it created on the user's yes and closes ones it opened; no Edit/Write/LSP, writes no code itself |
| director-fable | fable, effort xhigh | same body, stamped from `variants.toml` |
| director-opus | opus, effort high | same body, stamped from `variants.toml` |
| liaison | inherits (pick with `/model`) | main session of its own Skein room; the user's single contact for all directors, a peer beside them; answers status from Skein's read verbs, passes requests to the owning repo's director, never creates or archives rooms or harnesses, never answers a director's question for the user; no shell, files, web or subagents; color pink (shared with researcher, the color set is exhausted) |
| liaison-fable | fable, effort xhigh | same body, stamped from `variants.toml` |
| liaison-opus | opus, effort high | same body, stamped from `variants.toml` |
| explore | haiku | fact-finding, one narrow question, read-only, short summary |
| analyst | sonnet | judgment: risk, security, design-conformance; read-only, may run tests |
| analyst-opus | opus | same body, stamped from `variants.toml`, for questions that warrant it |
| coder | sonnet | substantial or parallel implementation, runs build/tests; also gets the `pixellab`, `retrodiffusion`, `godot`, `miro` and `elevenlabs` project MCP servers and the claude.ai Miro connector |
| scribe | haiku | branches, commits, PRs; cannot edit source |
| reviewer | sonnet | read-only review of a diff, structured report |
| tally | opus | asked versus done: compares the collected asks with the diff before sign-off; shell only, read-only, no verdict; color cyan (shared with explore) |
| researcher | sonnet | facts outside the repo (docs, releases, models, upstream issues); read-only, sourced answer |
| operator | sonnet | live tests, benchmarks, downloads, deploys; scratchpad scripts, no tracked edits, restores state |

### Liaison and the relayed yes (roster v5.42)

The liaison is a trial for long-lived per-repo directors that talk to each
other with one user contact and no top layer. Its tools are
`AskUserQuestion`, `PushNotification` (Claude only), the Skein read verbs
plus `send_message`/`read_messages`, and Hindsight recall/retain: no
shell (so no agent-guard hook), no file tools, no web, no subagents.
Rooms keep one owner, the repo's director, so the liaison asks it instead
of creating anything. It finds directors by the `agent` field in
`list_harnesses` (`director` or `director-*`).

Directors push one line (`liaison: <blocked|review|landed|done|waiting> — <task label> — room <roomId>`) to
each known liaison when they tell the user about a room's `blocked`,
`review`, `landed` or `done`, or ask the user something. To keep the
cost down a director looks liaisons up with one `list_harnesses` call at
the start of work and after a compaction only; a liaison that starts
later announces itself with one `liaison: online` line. A per-turn
`list_harnesses` would stay in the director's long-lived context (the
result covers every room on the machine); one hello per liaison session
costs each director a single turn.

A yes relayed by a liaison counts as the user's yes for exactly three
director actions: opening rooms, archiving rooms, opening a harness. The
director first checks that the message's sending room has a harness with
a `liaison`/`liaison-*` agent in `list_harnesses`, and acts only on items
it proposed itself (`liaison: proposal — <open rooms|archive rooms|open harness>`) that the
relayed yes (`liaison: relayed yes — ...`) lists, replying
`liaison: done — ...` or `liaison: refused — <reason>`. A proposal is
used once.
Merge, push, pull request, sign-off and everything else still need the
user's yes in the room concerned; "continuing in a fresh harness" is not
covered. The fast-forward of main that belongs to an open-rooms proposal
is covered when the proposal named it.

Known risk: the check rests on the agent name Skein reports. Anything
able to start a harness with a `liaison-*` agent name on the machine
could relay a yes for those three actions. Accepted for a single-user
trial, which is why the exception is that narrow. Unmeasured so far.
Picture: [liaison.html](explainers/liaison.html).

### Room modes: guided and autonomous (roster v5.63)

Picture: [room-modes.html](explainers/room-modes.html). Role text:
"Autonomous rooms" in `director.md` and `orchestrator.md`.

The brief names the mode; no mode named means guided. The director proposes it
with a one-line reason and the user can switch it before go.

| | Guided (default) | Autonomous |
|---|---|---|
| For | any work, also when the design is open | settled design only |
| Before go | proposal | proposal plus ready check: machines, logins, tools, test slots, design, limits |
| Small points | asked in the decision pass before `review` | decided by the room and logged |
| Stops for | open points and the Safety list | security boundary, scope or settled design, credentials, irreversible or other Safety-list actions, a limit |
| Sign-off | approves the commit; landing needs a further yes | approves and lands that exact commit |
| Archiving | asked after landing | standing yes given with the go |

The landing yes is the user's own sign-off, given after the room said in its
own pane that signing off lands that commit. A director's message cannot give
it: `landing: your turn — <task>`, its answer to the room's
`landing: ready — <task>`, only sets the order, so main does not move under a
signed commit. Skein does not wake a room on sign-off, so the user also presses
"Nudge: land" in the review pane or writes to the room. A new commit makes the
sign-off stale, and then nothing lands. The standing yes for archiving comes
only from the user in the director's room, never through a liaison.

### Director: archive and sweep (roster v5.53)

When the director archives a finished room (it reported `done`, or
`landed` with no remaining work), its question offers three options:
(1) archive, remove the room's worktree and delete its merged branch
(recommended); (2) archive only; (3) keep open. One yes may cover a batch
of rooms. For an autonomous room that landed, the standing yes given with the
go replaces the question (option 1): the same checks run, plus
`git merge-base --is-ancestor <branch> main` before `close_room`, and a failed
check before archiving brings the question back.

Before asking, the director runs read-only checks in its own room:
`git worktree list --porcelain` once (a room qualifies for removal only if
its cwd is a linked worktree of this repo, not the main worktree, on the
room's branch, and that branch is not the one the director's room has
checked out; a room sharing the folder does not qualify), and
`git -C <cwd> status --porcelain` per qualifying room (must print nothing).
A room that does not qualify, or is dirty, is named in the question with the
reason and offered archive only or keep open. In a batch, option 1 applies
to the rooms that passed; under option 1 the others are archived too, with
their worktree and branch kept. Option 2 archives every room and removes
nothing.

On option 1, per room, in order, stopping that room at the first failure:

1. `get_room`: state, and sign-off approved and not stale (before asking).
2. `close_room`: archives the room; Skein stops the room's harness.
3. `find_rooms_for_path` on the room's cwd: every listed room must be
   `safe_to_remove` true.
4. `git -C <cwd> status --porcelain` again: must print nothing (the room
   may have been finishing its turn when asked).
5. `git worktree remove <cwd>`; never `--force`, never `git worktree prune`.
6. `git branch -d <branch>`; never `-D`. If git refuses (for instance after
   a squash-merged PR), the branch is kept and reported; the worktree
   removal stands.

Any refusal or failed check, including a lingering Windows file lock, stops
that room's remaining steps, is reported to the user, and is never retried
or forced. A room left archived with its worktree is picked up by a later
`worktree-sweep`. Other rooms in the batch continue. A liaison's relayed yes
covers archiving only. The director then runs the checks above and asks the
user in its own room whether to remove the worktree and branch; on a yes
there it runs steps 3 to 6, fast-forwarding main first if it moved. Removal
never happens on a relayed yes.

```mermaid
flowchart TD
    A["Room reports done, or landed with no work left"] --> B["get_room: sign-off approved, not stale"]
    B --> P["Checks: linked worktree on room branch, clean tree"]
    P -->|"guided, or a check failed"| C{"Ask: which option?"}
    P -->|"autonomous with standing yes, branch on main"| E
    C -->|"3 keep open"| Z1["End"]
    C -->|"2 archive only, or room not qualifying or dirty"| D["close_room"]
    D --> Z2["End"]
    C -->|"1 archive, remove, delete branch"| E{"close_room accepted?"}
    E -->|"yes"| F{"find_rooms_for_path: all safe_to_remove?"}
    F -->|"yes"| G{"Tree still clean?"}
    G -->|"yes"| H["git worktree remove"]
    H --> I{"git branch -d accepted?"}
    I -->|"yes"| Z3["Done"]
    I -->|"no"| K["Branch kept, reported"]
    B -->|"not approved"| S["Stop for this room, report, no retry"]
    E -->|"refused"| S
    F -->|"no"| S
    G -->|"no"| S
    H -->|"refused"| S
    R["Relayed yes from liaison"] -.-> D
    D -.->|"after relayed yes"| Q["Ask in director room: remove?"]
    Q -.->|"yes, then step 3"| F
```

Picture of the flow above; renders this section, which is authoritative.
The relayed yes (dashed edge) reaches only archive only; removal then needs
the user's yes in the director's own room.

Verified from Skein's source (as read in Skein's source on 2026-12-09):
archiving only flags the room archived; the worktree, branch and record
stay. Skein issues the kill for the room's harness processes before
`close_room` returns but does not wait for the exit, so on Windows a file
lock can linger briefly (hence stop and report, no retry).
`find_rooms_for_path` gives `safe_to_remove` true for an archived room and
false for an open one. Reopening an archived room whose folder is gone
does not restore the worktree: the room reopens with a "Folder missing"
card and starts no agent, and the card offers to recreate the worktree
only while the branch still exists (which base a recreate uses is not
determined). So after option 1, Reopen restores the room record but not a
working folder.

Permissions: no change. The director's shell mode is `full` (no
agent-guard hook), and the scribe's `git` guard still denies
`git worktree remove` and `git branch -D`, by design; the director runs
these removals itself.

## Tally and room-asks

Picture: [tally.html](explainers/tally.html).

**What it is.** Just before sign-off, `tally` tells the user in short,
basic English how the diff differs from what was asked: missing or partly
done, done but not asked for, and can't tell from the diff. It gives no
verdict, light, score or suggested action, never blocks sign-off and fixes
nothing. The orchestrator shows its reply to the user unedited. Reviewer
asks whether the code is right; tally asks whether it is what was asked
for. Role text: `agents/src/roles/tally.md`, and "Tally before sign-off" in
`orchestrator.md`.

**Flow.**

1. Once the work is committed, the orchestrator launches tally with
   pointers only: worktree path, base, HEAD and the issue reference if
   there is one. So the agent being checked neither picks nor rewords the
   asks.
2. Tally runs `~/.claude/agents/bin/room-asks --dir "<worktree>"`, reading
   every page (`--page <n>`), and reads the issue itself with `gh`, `glab`
   or `tea`.
3. Tally reads the diff, and only the diff.
4. The orchestrator puts the reply in its message word for word. The user
   decides; a fix starts only when the user asks.

**room-asks** (`tools/room-asks`) reads the session stores only through
Skein's `skein-harness` crate (the input reader added in
timeloop-vault/skein#1128). It prints to stdout and writes no files: the
director's messages, the user's messages and slash commands with
arguments or an image, the user's answers with their questions, and review
comments, in time order. A prompt a program sent (`promptSource` `sdk`, for
example `claude -p`) is labelled "The user, sent through a program". Exit codes: 0 ok, 1 error, 2 nothing found, 3 several sessions
and no way to tell which (rerun with `--session <id>`). A `WARNING:` line
says when something could not be read, or when other or older sessions are
involved.

**What it can and cannot see.**

- Sessions started in that folder, Claude Code and OpenCode v2 main
  sessions; not subagent sessions.
- In a linked worktree (or a removed folder) all of the folder's sessions;
  in a main checkout only the running Claude Code session, else exit 3.
- Director messages and review comments only as far as a session read them
  with the Skein tools. There is a director only in a linked worktree or a
  removed folder, when the folder's earliest session is among those used
  and starts with Skein's mail nudge; it is the sender of the earliest mail.
  With a director, mail from other rooms is left out and counted. With no
  director recognised, all mail is left out and a `WARNING:` line on every
  page gives the count and says it may include the director's.
- Not images, and not what was said in another room and never sent to this
  one. For Claude Code the number of images is shown. For OpenCode the
  reader gets no attachments: a message without text says it may have been
  an image, and an image sent with text leaves no trace.
- Not OpenCode v1 sessions; a warning says how many of the folder's were
  not read.
- Skein's automatic nudges and harness-made rows are left out.

**Known limits.**

- A diff cannot show test results, behaviour on another machine or what was
  already there. Those points belong under "Can't tell".
- Tally can misread an ask or a diff. It is a second pair of eyes, not
  proof.
- That the reply is shown unedited rests on the orchestrator's prompt;
  nothing enforces it.
- The `tally` shell allow-list (see Command guard) is a guard against
  accidents, not a sandbox.

**Why one agent and no verdict.** In earlier experiments with a prototype,
the single light was always red and the single suggested action was
`comment` in 68 of 72 runs. The per-point list and the unasked list were
useful. Points a diff cannot show gave false alarms, and README or test
wording taken as behaviour gave a false `met`. Hence one agent, three
groups and no verdict.

## MCP tool search (verified 2026-11-30 from https://code.claude.com/docs/en/mcp)

Tool search is on by default and defers MCP tools: only names load at
start, definitions are fetched through `ToolSearch` on demand. Per the
docs ("Configure tool search"), "If you deny `ToolSearch` or leave it out
of `--tools`, MCP tools load upfront instead". `ENABLE_TOOL_SEARCH`:
unset or `true` = deferred, `auto` = defer only past a threshold of 10%
of context, `false` = upfront. A per-server `alwaysLoad: true` exempts
that server. So since v5.45 agentgen lists `ToolSearch` in `tools` for
every role with a skein, hindsight or `mcp` entry. Measured (2.1.332,
haiku, 151-tool stub server): orchestrator first request 177,129 tokens
without ToolSearch, 34,380 with; coder subagent 176,492 vs 16,296. See
HISTORY v5.45.

## MCP: Skein api

Plugin MCP tools are named `mcp__plugin_<plugin>_<server>__<tool>`
(docs: code.claude.com/docs/en/mcp), so Skein's `api` server is
`mcp__plugin_skein_api`. Tested 2026-09-13 with `claude -p
--plugin-dir`: the server-level entry in `tools` exposes all six tools
and calls succeed without `ToolSearch` in the list, but then the tools
load upfront (see "MCP tool search" above); a subagent gets the
tools its own `tools` lists even when the main agent's list lacks them;
outside Skein the entry resolves to nothing and the agent still starts.

As of Skein v0.3.0 (2026-09-25) the server is `api` (renamed from
`review`), and it adds `send_message`, `read_messages` and
`create_room` to the original six verbs. The orchestrator's `tools`
now lists the mail verbs (`send_message`, `read_messages`) alongside
the original six explicitly, rather than the server-prefix entry, so
it does not inherit `create_room`: opening a room is the director's
job (roster v5.0), not the orchestrator's.

Skein v0.3.1 (2026-09-25) added one read-only tool, `find_rooms_for_path`
(args: `path`), which lists every room, across all projects, whose
folder is, contains, or sits under that path, each carrying
`safe_to_remove` and `match`. Granted to the orchestrator and director
only: it is what the `worktree-sweep` skill needs, and that skill runs
in the main session, not in subagents (roster v5.3).

Roster v5.6 (2026-09-27) added four more read-only verbs:
`list_rooms` (optionally `created_by: "me"`), `get_room`,
`list_harnesses` and `message_history` - used to rebuild a picture of
rooms and reread a thread after context is compacted, without
replaying mail. `director` gets all four: `list_rooms {created_by:
"me"}` rebuilds its room table from each room's own last_status,
`get_room` verifies a room's sign-off before relaying a
review/landed claim, and `message_history` rereads a thread without
marking it read. `orchestrator` originally got `message_history` only,
to reread its director thread after compaction (since v5.12 it also gets
the room-reading verbs, see below). Both agents' `tools` drop
`TaskCreate`, `TaskUpdate`, `TaskList` and `TaskGet` (keeping
`TaskStop`): Claude Code v2.1.233 turned those four off by default on
newer models, a frontmatter listing does not enable them, and they are
not re-injected after compaction, which made them a poor room registry.

Skein v0.3.7 added `open_harness` (`room`, optional `kind`, `agent`,
`prompt`) and `close_harness` (`harness`): allowed only for the caller's
own room or rooms it created, at most 8 harnesses per room, and a caller
cannot close itself or a room's last harness. Refusals carry a code:
`disabled`, `rate_limited`, `not_creator`, `self`, `not_in_scope`,
`archived`, `last_harness`, `permission_open`, `unsaved_files`,
`repo_mismatch`, `room_full`. Roster v5.12 gives both agents the pair.
A harness is a full agent process and costs like a session, so
`open_harness` goes only behind an AskUserQuestion (kind, agent, why)
and an explicit yes. `close_harness` needs no confirmation (the
director's follow-up, matching the orchestrator). Each closes only
harnesses it opened itself. The orchestrator's scope is its own room
and it also gets `list_rooms`, `get_room` and `list_harnesses`; it
still does not get `create_room` or `close_room`. Subagents remain the
default; a harness is for a second-model review or a long job that
should not block.

Skein v0.4.5 exposes 27 MCP verbs; the roster referenced 18, and roster
v5.21 adds the other nine, the design-pane verbs: `list_design_harnesses`,
`get_design_state`, `open_design_entry`, `set_design_device`,
`show_element`, `invoke_element`, `show_changes`, `get_design_screenshot`
and `show_design_pane`. They act only on design harnesses in the caller's
own room. All but `list_design_harnesses` and `get_design_state` are
gated by Skein's `allowAgentHarnessControl` setting (including the
read-only `get_design_screenshot`), and the ones that change the pane are
rate-limited per room (a refusal reads `rate_limited`). `show_element`, `invoke_element` and `show_changes` take an
opt-in `reveal`; `show_design_pane` may switch the active room and tab
and take focus; `get_design_screenshot` refuses with `not_visible` when
the pane is not painted. Granted to the orchestrator (and variants)
only, which calls `show_design_pane` or passes `reveal` only when the
user asks. The director gets none (user decision). The reviewer does not
get `get_design_screenshot`: the sub-agents docs say subagents inherit
MCP tools, but the OpenCode docs are silent on subagents reaching MCP
tools and neither harness documents image results in subagents.

| Agent | Skein tools |
|---|---|
| orchestrator (+ variants) | `list_comments`, `get_comment`, `get_diff`, `reply`, `mark_addressed`, `review_status`, `send_message`, `read_messages`, `message_history`, `find_rooms_for_path`, `list_rooms`, `get_room`, `list_harnesses`, `skein_info`, `open_harness` and `close_harness` (both own room only), the nine design-pane verbs (`list_design_harnesses`, `get_design_state`, `open_design_entry`, `set_design_device`, `show_element`, `invoke_element`, `show_changes`, `get_design_screenshot`, `show_design_pane`; `show_design_pane` and `reveal` only on user request), plus `Skill` for the skein-review skill |
| director (+ variants) | `create_room`, `close_room`, `open_harness` and `close_harness` (both rooms it created), `list_rooms`, `get_room`, `list_harnesses`, `skein_info`, `send_message`, `read_messages`, `message_history`, `review_status`, `find_rooms_for_path` |
| liaison (+ variants) | `list_rooms`, `get_room`, `list_harnesses`, `find_rooms_for_path`, `message_history`, `read_messages`, `send_message`, `skein_info`; no `create_room`, `close_room`, `open_harness`, `close_harness` or `review_status` |
| scribe | `review_status`, the gate before push/PR |
| coder | `get_comment`, `get_diff` |
| reviewer | `list_comments`, `get_diff` |

## MCP: Hindsight

Hindsight is a self-hosted agent memory server, configured as a
user-scope MCP server named `hindsight`. Its endpoint is scoped to one
bank ("global"), shaped `/mcp/<bank>/` with no bank id in any tool
call, so its tools are `mcp__hindsight__recall` and
`mcp__hindsight__retain`. Verified against
hindsight.vectorize.io/developer/mcp-server on 2026-09-14: the server
exposes 36 tools total (recall, reflect, retain, sync_retain, plus
mental-model/directive/memory/document/operation/bank/knowledge-base
admin tools, 9 of them destructive); retain runs a server-side LLM
extraction and is async, a few seconds before a fact is recallable;
recall is a search with a 4096-token default budget. Verified against
hindsight.vectorize.io/developer/mcp-server and
hindsight.vectorize.io/developer/api/recall on 2026-09-15: `retain`
accepts `tags` (a list of strings); `recall` accepts `tags`,
`tags_match` and `tag_groups`, with `tags_match` modes `any` (default;
at least one matching tag, plus untagged memories), `all` (every tag,
plus untagged), `any_strict` / `all_strict` (same but untagged
excluded), and `exact` (tag set equals the filter); the MCP bank is
resolved from the URL path `/mcp/<bank>/`, then an `X-Bank-Id` header,
then the `HINDSIGHT_MCP_BANK_ID` env var.

Measured against the user's live Hindsight bank on 2026-09-20, same
query each time: `tags_match: "any"` with no `max_tokens` returned
64,293 characters, which Claude Code rejected ("exceeds maximum allowed
tokens") and saved to a file instead, so the orchestrator got no
memory; adding `budget: "low"` to that same call returned 63,053
characters and was still rejected - `budget` does not cap the payload;
adding `max_tokens: 1200` instead returned 26 facts and loaded
normally; `tags_match: "any_strict"` with `max_tokens: 1200` returned 8
facts, all genuinely tagged `project:agents`. Cause: the missing
`max_tokens`, not the tag mode - the documented 4096-token recall
default did not apply when `max_tokens` was omitted, so an uncapped
`any` recall against a bank this size returns tens of thousands of
characters regardless of how the tag filter is set.

Surveyed read-only against the user's live bank on 2026-09-20: bank
"global" holds 1,732 memories across 260 documents; 1,105 memories are
tagged, spanning 22 distinct tags (largest: `project:example-a` 253,
`project:example-b` 170, `project:example-c` 148, `project:skein`
144); 627 memories are untagged. `project:agents` itself has only 8
tagged memories, plus 19 further untagged memories about this repo.
Of the 627 untagged memories, 272 have `document_id: null`; 9 of the 19
untagged agents-related memories are among them.

Verified from the live OpenAPI spec at the user's server and
hindsight.vectorize.io/developer/ on 2026-09-20: tags live on documents,
not memories - `UpdateMemoryRequest` has no `tags` field. Tagging is
`PATCH /v1/default/banks/{bank_id}/documents/{document_id}` with
`UpdateDocumentRequest{tags}`, which replaces the document's tags,
propagates them to the document's memory units, and invalidates any
derived observations. A memory whose `document_id` is `null` therefore
cannot be tagged in place at all - which is why 272 of the bank's 627
untagged memories, and 9 of the 19 untagged agents-related ones, are
stuck untagged regardless of intent.

Verified against code.claude.com/docs/en/env-vars and
code.claude.com/docs/en/mcp on 2026-09-20: Claude Code enforces
`MAX_MCP_OUTPUT_TOKENS`, default 25000, per MCP tool result; a result
that exceeds it is written to a file and replaced in the conversation
with the file path. The fix adopted (roster v4.2) is prompt-side
sizing only: explicit `max_tokens` on every recall, `tags_match: "any"`
kept for start-of-work recall, and tags used purely to exclude other
projects' tagged facts - never as a precondition for a fact being
found.

### Team bank (`hindsight-team`)

Roles with `hindsight_team = ["recall", "retain"]` (orchestrator,
director, liaison, and their variants) also get
`mcp__hindsight-team__recall` and `mcp__hindsight-team__retain`, for a
second Hindsight server that a team shares on a separate instance. The
server is named `hindsight-team` and is configured per project (for
example in the project's `.mcp.json`), never globally; this repo defines
no such server. The tools are listed by exact name, never as a
`mcp__hindsight-team__*` wildcard, and like other MCP entries they
trigger ToolSearch. The list is deliberately narrow: the Hindsight 1.3.1
server exposes about 35 other tools, including destructive ones
(`delete_bank`, `clear_memories`, `update_memory`, `invalidate_memory`,
`delete_document`, `update_bank`), and tool names were confirmed from the
1.3.1 source (no `bank_id` argument; the bank comes from the server URL).
The prompt's "Team bank" paragraph says the project's instructions own
the team-memory rules, nothing personal, cross-project, secret or raw-log
goes there (other people read it), every recall passes `max_tokens`, and
an absent server is skipped silently. The roster mod's recall default
`max_tokens` (1500) also applies to `mcp__hindsight-team__recall`.

| Agent | Hindsight tools |
|---|---|
| orchestrator (+ variants) | `recall`, `retain`; team: `recall`, `retain` |
| director (+ variants) | `recall`, `retain`; team: `recall`, `retain` |
| liaison (+ variants) | `recall`, `retain`; team: `recall`, `retain` |
| explore | none |
| analyst (+ opus) | none |
| coder | none |
| scribe | none |
| reviewer | none |
| researcher | none |
| operator | none |

- Only the orchestrator carries the tools; subagents start blank each
  run, so the orchestrator recalls what a brief needs and writes the
  fact into the brief rather than handing a subagent its own memory.
- `reflect` is excluded: it is server-side LLM synthesis the
  orchestrator can already do itself over recalled facts, at the cost
  of another model call.
- Every admin/browse/delete tool is excluded: the user administers the
  bank themselves; an agent with write access to mental models or
  knowledge bases is more surface than the orchestrator's job needs.
- The global bank is for facts outside any one repo (the user, their
  projects, machines, servers, cross-project conventions, lasting
  events); project-local "how to work here" notes stay in Claude Code
  auto-memory, which the orchestrator already has by default.
- Retain triggers a server-side LLM extraction and is only eventually
  consistent, so the prompt tells the orchestrator to write one
  self-contained fact per call and not recall right after retaining.

## Mods: the roster plugin

Verified 2026-10-04 against code.claude.com/docs/en/plugins/mods/overview,
/create, /reference, /events, /api, /test and
code.claude.com/docs/en/plugin-marketplaces (Claude Code 2.1.288; mods
need 2.1.287+).

- A mod is a plugin whose `hooks/hooks.json` has a `modules` key pointing
  at an in-process JS/TS hooks module.
- Mods are not sandboxed and run in every session where the plugin is
  enabled; there is no per-agent scoping.
- They fail open: a hook that throws or exceeds the 10 s timeout is
  skipped.
- They run before non-managed settings `PreToolUse` hooks such as
  agent-guard.
- Disabled under `--bare`, `--safe-mode`, `disableAllHooks` and untrusted
  workspaces.
- Local marketplace: a directory with `.claude-plugin/marketplace.json`
  (`name`, `owner`, `plugins[]` with `name` equal to the plugin's
  `plugin.json` name and a `source` like `./roster`, relative to the
  marketplace root, no `..`). `plugins/` here is that marketplace
  (`agents-roster`); `install.*` runs `claude plugin marketplace add` and
  `claude plugin install roster@agents-roster` (user scope). Edits to a
  relative-path source are read at the next session start or
  `/reload-plugins`.
- Dev: `claude --plugin-dir plugins/roster` hot-reloads. Check with
  `claude plugin validate plugins/roster --strict` and
  `claude plugin test plugins/roster`.
- Spawn checks: coder briefs with 3+ numbered task steps (lists under
  Context/Return/Report/Constraints-style headings don't count); scribe
  commit briefs (commit intent, not mere push/PR) need a path-like file
  name and no un-negated "stage all". The review gate means "reviewer
  launched", not "reviewer finished" (subagents run in the background); a
  review or a scribe commit resets it until the next coder spawn.
  marketplace.json takes `description` at top level.

**Decision:** agent-guard stays the hard guard, because mods fail open and
run before settings hooks. The roster mod only adds advisory checks and
escape-hatch denials (see HISTORY, v5.16).

## Command guard: agent-guard

Every agent with a shell tool has a frontmatter `PreToolUse` hook that
runs `~/.claude/agents/bin/agent-guard <role>` before each Bash and
PowerShell command. The binary is built from `tools/agent-guard` by
`install.ps1` / `install.sh` into `agents/claude/bin/` (gitignored).

| Role arg | Agents | Blocks |
|---|---|---|
| `readonly` | reviewer, analyst (+opus), researcher | any write outside temp/scratchpad: rm/mv/cp/mkdir/redirects and PowerShell equivalents, every git write subcommand |
| `git` | scribe | deletes, `git init`, `clean`, `reset --hard`, `stash`, force push, forced branch deletes (`-D`, `-df`, `--delete --force`; `branch -d` is allowed), discarding checkouts |
| `build` | coder, operator | the unrecoverable only: anything touching `.git`, `rm -rf .`/`~`/`/`, `git init` over an existing repo, `clean -x/-d`, `reset --hard`, force push |
| `tally` | tally | everything but an allow-list: `room-asks` (any path), `git diff`/`rev-parse`/`merge-base`, `gh`/`glab issue view`, `tea issue <number>`, `head`/`tail`/`wc`/`grep` without a file operand, `cd`; one plain command per call (pipes, `&&`, `;`): no brackets, braces, backticks, `<`, `$` (but PowerShell `>$null`), line breaks, tabs or unusual characters; no unquoted `*`, `?` or `[`; no `--help`/`-h` on git; no file redirects |

Why these mechanics (docs, code.claude.com/docs/en/hooks and
/sub-agents, and tests 2026-09-14):

- Frontmatter `hooks` run only while that agent is active, both as a
  subagent and as a `--agent` main session, and from `~/.claude/agents`
  without a trust prompt. The one-line JSON form (`hooks: {...}`) is
  valid YAML, accepted by Claude Code, and survives agentgen's flat
  parser.
- **Block with JSON, never exit 2.** The hook prints
  `permissionDecision: "deny"` and exits 0. Exit code 2 did not block
  when the hook ran under `"shell": "powershell"` (the exit code was
  lost), and Claude Code falls back to PowerShell for hooks on Windows
  without Git Bash. JSON deny blocked under Git Bash, PowerShell, as a
  main session and as a subagent.
- **Unquoted `~/…/agent-guard`, no extension.** It starts under `sh -c`
  (macOS), Git Bash and PowerShell. A quoted `"$HOME/…"` path is only a
  string in PowerShell, and a bare `node script.js` depends on PATH:
  over SSH on macOS, `/opt/homebrew/bin` was not on a plain `sh` PATH, so
  the hook failed to start (exit 127). A home directory containing a
  space would break the unquoted tilde.
- Both tools send the command as `tool_input.command`; `agent_type` is
  present; `scratchpad_dir` was absent in `-p` runs, so the guard also
  treats `TEMP`/`TMP`/`TMPDIR`//tmp as scratch.
- **Fails open.** If the binary is missing or crashes, commands run
  unguarded; the install scripts warn when cargo is unavailable. It is
  a guard against accidents, not an adversary: quoting tricks can get
  past it.
- The OS sandbox would be the stronger tool but does not run on native
  Windows.

No agent sets `maxTurns`. Per the docs, omitting it means the subagent
runs to completion; when a cap is set and reached, the output comes
back marked partial and Claude can message the agent to continue
(2.1.246+). v1 capped explore at 40 and four of seven audits died
mid-search with no report; see `HISTORY.md` v3.

Why the split: every turn re-reads the whole accumulated context, so the
dominant cost is cached input on the most expensive model. Subagents run
in fresh, small contexts on cheaper models and hand back a summary. See
`HISTORY.md` for the measured effect.

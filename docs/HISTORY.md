# Roster history

How the agent rosters evolved and what each version measured. Newest
first. Every entry answers: what changed, why, and what the numbers said.

Measured with `tools/harness-cost`. Claude Code's own `cost-state` rows
are a partial snapshot (most sessions have none, and the last is often
written mid-session), so use Anthropic API list prices; "Claude-reported
cost-state" numbers in older entries below understate cost (see
`docs/director-api-cost.md`). On a subscription the
dollars are an *equivalent*, not a bill; the orchestrator-vs-subagent
share and the cache-read token counts are the numbers that matter.

---

## Roster v5.69 / OpenCode v3.40 — 2026-12-31 — design check before building; closed dialogs, sign-off `required`, no room line limit

**What changed:**

- **Design check.** A change that adds, removes or moves a part, or changes
  which part does what, is first shown to the user as "when you do this, this
  happens" lines per machine, with a picture, and built only after they
  answered. The rule is a new section in the orchestrator prompt. The director
  treats such a design as settled only after the check, and its brief names
  the situations, says the user answered them and names the machines.
  The reviewer lists the unstated assumptions of the design (step 8) and checks the situations against the finished work
  (step 9). The user chose on 2026-12-31: a structural trigger only, both
  reviewer passes, situations per machine plus a picture, and the rule in the
  orchestrator with small hooks in director and reviewer. The explainer is
  `docs/explainers/design-check.html`.
- **Standing decisions.** New SD-30 (a closed question dialog is not an
  answer), an addition to SD-26, and raised bases for SD-25, SD-26 and SD-27,
  from a second private analysis, of dismissed dialogs, accepted on 2026-12-31.
- **Sign-off `required`.** Director and orchestrator read the field Skein adds
  to `review_status` and `get_room` (Skein commit a3d5db8, merged, not released
  on 2026-12-31). False means no sign-off is needed: it is not an approval,
  landing needs the OK in chat, and closing needs no sign-off. A missing field
  counts as true, so older builds behave as before.
- **No line limit per room (the user's decision, 2026-12-31).** A room stops
  when scope or complexity outgrows what was agreed. The reviewer reports
  complexity and the review message states the size. Per-file limits, a
  project's own size limit and the cap on reviewer rounds stay.
- **`tally` prompt.** It lists `echo`, `cut`, and brackets or parentheses in a
  quoted grep pattern, which agent-guard allows since v5.68 (issue #8).
- **Docs.** P9 and follow-up row 8 in `docs/interaction-deep-dive.md` are
  corrected.

**Why:** for the design check, a structural consequence of a design reached the
user only as a clause inside a rejected option of an unrelated question, in a
batch of four. The result surprised the user. The other changes follow the
user's decisions, the second analysis, the new Skein field and agent-guard.

**Measured:** the effect is not measured yet.

## Roster v5.68 / OpenCode v3.39 — 2026-12-31 — agent-guard: read-only git queries allowed, commands behind keywords judged

**What changed:**

- **Git queries in `readonly`.** Read-only `git config` (one key, read flags),
  the listing forms of `git branch` and `git tag`, and `git stash list` are
  allowed, as plain literal words only. Any `$`, backtick, substitution or inner
  quote in the command, and any global option other than `-C <path>` and
  `--no-pager`, falls back to deny.
- **`tally`.** Brackets and parentheses inside a quoted grep pattern are
  allowed, and so are `echo` and `cut`.
- **Variables.** In `readonly` and `git`, a variable set from plain `mktemp` or
  `mktemp -d` counts as a temp path. A loop variable from a literal list of
  relative names counts as a relative name inside its loop.
- **Holes closed.**
  - Commands behind control keywords (`do`, `then`, `else`, conditions, `case`
    arms, function bodies, PowerShell `{ }` blocks) were not judged at all, in
    every role, so `for f in a; do rm -rf <repo>/src; done` passed.
  - A variable kept its trusted value after `export`, `read`, `printf -v`,
    `source`, a nameref, a written `IFS` or an assignment next to `&&`.
  - A line break after `&&`, `||` or `|` was read as `;`.
  - `git init .` was checked in the guard's own folder.
  - A bare redirect with no command was not checked.
  - A redirect target with a multi-byte character at one position crashed the
    guard, which allowed the command.
  - `cd -`, bare `cd`, `pushd`/`popd` and a `cd` that may not have run were
    followed as if they had succeeded.
  - `sed --in-place`, `-ni` clusters and `find -exec sed -i` were not seen as
    in-place edits.
- **Work budget.** A decision has a work budget and is denied when it runs out.
  Several quadratic and one exponential parsing path were removed.
- **OpenCode.** `permissions.toml` mirrors `git stash list` (three exact forms),
  `git tag --contains/--merged/--no-merged`, and `echo`/`cut` for tally. Globs
  cannot express single-key `git config <key>`, brackets inside quoted patterns,
  or the keyword and variable handling.
- **Taken out again.** Built, then removed after review found bypasses: `sed -i`
  on scratchpad files, `cp` into the scratchpad judged by destination only, an
  assignment after `cd <dir> &&`, and an exemption for quoted PowerShell string
  statements.
- **Not built.** PowerShell variable tracking, trust in a variable inside loop
  and function bodies, and destructive build-role commands inside scratchpad
  repositories.

**Why:** the standing-decisions analysis showed that a wrong denial stops the
agent and sends the user a question he has already answered. How often, and for
which commands, had not been measured.

**Measured:**

- Transcripts from one machine, 2026-11-19 to 2026-12-31: 195 real agent-guard
  denials. The guard at v5.67 already allowed 40 of them (the earlier
  `command -v` and bare `env` fixes). Of the other 155, 96 are still denied
  after this change and 59 are allowed:

  | Role | Allowed now | Of which |
  |---|---|---|
  | `readonly` | 48 | `git config` 27, `git branch` 8, `git tag` 6, `git stash list` 6, `mktemp` 1 |
  | `tally` | 10 | grep patterns 8, `cut` 2 |
  | `git` | 1 | `mktemp` |

- Replay of all 53,385 distinct shell commands that guarded subagents ran, old
  guard against new: 63 denials removed, none outside the classes above. 19
  denials added, none of which writes outside the scratchpad or changes git
  state when it succeeds: variables used inside loop or function bodies 8,
  `mkdir && cd X; ...` and `cd X || cd Y; ...` 6, PowerShell `"timeout"` string
  in a block 2, unquoted `git -C $r` 1, a PowerShell variable path 1, a real
  `. ./.env` 1.
- Denied commands per role, before -> after: `readonly` 118 -> 85, `git`
  19 -> 18, `build` 15 -> 17, `tally` 12 -> 0.
- No past command relied on the keyword hole: closing it changed no verdict for
  a command that was harmful.
- Slowest decision over those commands: 8 ms (79 KB script), 5 ms before.
- Review: three adversarial rounds plus two narrow passes, each feeding command
  text to the old and new binary. Every bypass found was fixed or its rule
  removed.
- Known gaps remain, all older than this change. They are listed in the header
  comment of the guard's `lib.rs`, for example a `cd` in a subshell or pipeline
  segment that does not affect the parent, an unset variable read as a relative
  name, and PowerShell `$x = <command>`.
- The other machines' transcripts hold no subagent files, so they are not in
  these numbers. The live guard changes only after `install.ps1` / `install.sh`
  is run.

## Roster v5.67 / OpenCode v3.38 — 2026-12-31 — standing decisions in the prompts

**What changed:** the user's 29 accepted standing decisions
(`docs/standing-decisions.md`) are now in the director and orchestrator
prompts:

- **One source file.** The lines are in `agents/src/standing-decisions.toml`.
  agentgen generates the id, text and tier of each into both prompts, and
  `agentgen --check` fails when source and prompts differ.
- **Rule 8.** A "Standing decisions" section says what to do per tier, which
  line wins, to log a decision by its id, and that a line approves nothing.
- **Prose for an open direction.** An open design or product direction may be
  asked in prose instead of the question dialog.
- **Edited button presses.** Tally is told that text the user added to a Skein
  button may hold a real request.
- **Prompt rules adapted to the lines.** The orchestrator fixes a small defect
  that belongs to the open change instead of only mentioning it (SD-07), and
  outside guided rooms no longer stops for a design or scope choice that a
  tier 1 or 2 line settles.
  The director offers independent rooms in one multi-pick question (SD-22) and
  queues dependent work instead of stacking it, unless the user wants a stack
  (SD-21). Unchanged: the go for a plan still covers opening and closing its
  rooms, and a director room still commits before its review.
- **Blocked steps (the user's decision, 2026-12-31).** A block by our own guard
  is a fault to report, never a question to the user. When the harness itself
  refuses a command, the agent asks once, showing it, and after a yes runs it
  once, unchanged. Before, it could not run it,
  apart from one kind of force push.
- **Needs go by Skein mail (the user's decision, 2026-12-31).** An agent may
  tell another room or the director what it needs without asking first.

Added to each prompt: about 9.7 kB for the orchestrator (+19%) and 10.1 kB for
the director (+19%), roughly 2,500 tokens each, of which the 29 lines are
6.2 kB. The size is nearly the same for both harnesses.

The lines move to Skein once Skein can store personal instructions. The inbox
waits for Skein, so proposals, strikes and sweeps are not done yet.

**Why:** an analysis found 788 answers where the user overrode the recommended
option, and 101 corrections. The lines make the default what the user would
have picked.

**Measured:** the effect is not measured yet.

## Roster v5.66 / OpenCode v3.37 — 2026-12-30 — fewer stops: your OK lands, one go per plan

**What changed:** the user's decisions of 2026-12-30 (P1, P4, P5, P6 and P7 in
`docs/interaction-deep-dive.md`) are now in the director, orchestrator, scribe
and tally prompts:

- **Your OK lands (P1).** The room rebases, verifies and names the commit in
  its review message. The user's plain OK in that room lands that commit by
  the project's own rules, squash merges included. A sign-off in the review
  pane counts as an OK but is not needed. A changed commit needs a new OK. One
  room lands at a time, guided rooms too. Force pushes, releases, publishing
  and deploys keep their own yes, and a project rule that requires a sign-off
  still wins. Scribe now checks the sha and the OK named in its brief instead
  of the sign-off.
- **The go closes rooms (P4).** The go for a plan is also the standing yes to
  archive each room and remove its worktree and merged branch after it lands.
  The work must be on main; after a squash merge the director checks the merged
  pull request instead of the ancestry. Nothing is forced, so the branch is
  often kept after a squash.
- **One go per plan (P5).** It covers the rooms that wait behind others, up to
  a cap on rooms running at once.
- **Decide and log (P6).** The two modes are one way of working with a
  `guided` flag for design, research and hands-on operations rooms. Follow-ups
  are listed as proposed issues, not asked one by one.
- **Hands-on steps (P7)** are collected and asked once, and marked in the plan.

Skein itself has not changed. It still refuses to close a room whose HEAD is not
signed off, and its own agent instructions still say to check the sign-off
before landing. The prompts say which rule applies: landing does not wait for a
sign-off, closing does. Installed agents change only after `install.*` is
re-run or the linked checkout is updated. Picture:
`docs/explainers/room-modes.html`.

**Why:** in 30 days, 62% of 6,266 user actions carried no input. The land press
was the only act in 80% of the 748 reviews that got one, and the recommended
answer was taken for 99% of room-closing questions.

**Measured:** before only (`docs/interaction-deep-dive.md`); the effect is not
measured yet. To compare: user actions per room, actions between OK and landed,
decisions overturned at review, and rework.

## Roster v5.65 / OpenCode v3.36 — 2026-12-29 — local-model agent files for Skein rooms

**What changed:** for each local base in
`agents/src/opencode/profiles.local/`, `agentgen` now also writes a full set of
global agent files to the gitignored `agents/opencode/agents.local/<name>/`.
It is the Copilot set with a different `model` per agent. A removed or renamed
base has its set deleted on the next run, and `--check` flags it.
`install.sh --opencode-profile <name>` (`install.ps1 -OpenCodeProfile <name>`)
links `~/.config/opencode/agents` to that set; a later plain run keeps the
link, and `copilot` switches back. The provider must also be defined in the
global `opencode.json`; see `docs/opencode-agents.md` (Local models in Skein
rooms). The committed Copilot output is unchanged.

**Why:** in Skein rooms `OPENCODE_CONFIG` is Skein's, so an `oc` profile never
loads, and the global agent files pinned Copilot models. Reported, not
reproduced here: on a Linux VM with OpenCode 2.7.0 that allows only a
self-hosted provider, `explore` failed with "Model unavailable:
github-copilot/claude-haiku-4.5", and setting models in the global config did
not help. Dropping `model` from the shared files was rejected, because Copilot
users would lose per-role models in rooms.

**Measured:** not measured. The VM case is not yet re-tested.

## Roster v5.64 / OpenCode v3.35 — 2026-12-28 — liaison dropped, room links in the director

**What changed:** the liaison role, its variants (`liaison-fable`,
`liaison-opus`), its explainer and the director's relayed-yes exception are
gone. Opening a room, archiving a room and opening a harness now need the
user's yes in the director's own room, with no exception. Two rules that lived
only in the liaison parts are kept in the director: never open rooms in another
repository, and fast-forward main before deleting a merged branch.

The director now gives Skein's full link, exactly as Skein returned it, next to
the task label whenever it points the user to a room, TL;DR, questions and
tables included, and a harness link when one harness is meant. It never builds
or shortens a link, and falls back to label and branch if Skein returns none.
This is in the director only: the user decided not to add it to the
orchestrator.

A gitignored OpenCode profile base in `agents/src/opencode/profiles.local/`
that still names `liaison` or `liaison-opus` under `agent` keeps working:
`agentgen` drops those entries from the generated config without a warning,
and `--check` passes. Remove the two lines at leisure.

**Why:** the user never used the liaison. It may come back; the last commit that
contains it is 9aa2384. For the links: the user works in Skein and got links
only sometimes, because the prompt never mentioned them. Checked on Skein
0.5.26: `list_rooms` and `get_room` return the room's `url`, `list_harnesses`
a link per harness, `open_harness` none; the `create_room` description says it
returns `url` and `harnessUrl`.

**Measured:** not measured. Installed agents change only after `install.*` is
re-run or the linked checkout is updated.

## Roster v5.63 / OpenCode v3.34 — 2026-12-27 — autonomous rooms next to guided ones

**What changed:** a room now has a mode, named in its brief. Guided is the
default and works as before. In an autonomous room the user gives input at
the start and at the end. Director and orchestrator each get one "Autonomous
rooms" section, plus small edits where older text said otherwise:

- The director proposes a mode per room with a reason, does a ready check
  (machines, logins, tools, test slots, settled design, limits) before it
  offers an autonomous room, and hands out one landing turn at a time.
- The room decides small points itself and logs the choice, the alternative
  and how to undo it. It stops only for a security boundary, scope or settled
  design, credentials, irreversible or other Safety-list actions, or a limit,
  and then asks everything in one go. Findings outside the scope become proposed issues.
- The user reviews once: diff, tally's reply and the decision log together.
  The sign-off on that exact commit also lands it (push, pull request, main
  moved by fast-forward once CI is green), but only after the room has said so
  in its own pane. A stale sign-off covers nothing.
- The go for an autonomous room also holds a standing yes to archive it and
  remove its worktree and merged branch after landing. All checks from v5.53
  stay, and one is added: the branch must already be on main. A yes relayed by
  a liaison does not give this; the liaison now shows a room's mode when it
  asks.

The log holds decisions already made and applied, never open questions, and is
shown in full at review. That keeps it from becoming the list nobody answers
that v5.51 removed; guided rooms keep the v5.51 decision pass unchanged.
Installed agents change only after `install.*` is re-run or the linked
checkout is updated. Picture: `docs/explainers/room-modes.html`.

**Why:** rooms stopped the user too often in the middle of the work. On
2026-12-23 he said that long runs are fine and many interactions are not, and
on 2026-12-27 he approved this design. Limits are part of it because one room
had grown to about 17,000 added lines before he froze it.

**Measured:** before only; the effect is not measured yet. Source: Claude Code
transcripts on one PC, worktree rooms of one project, sessions from 17 to 23
December 2026, only rooms with at least one question. 46 rooms had 392
questions in 176 dialogs; 223 of them (110 dialogs) came more than 20 minutes
after the session started. The option marked "(Recommended)" was in the answer
for 305 of the 381 questions that had one. That is a string match, so
approximate. Rooms that built a settled design seldom overrode it (14 of 14,
11 of 11 and 17 of 18 taken); design-heavy rooms did so more (4 of 9, 18 of
29), which is why autonomous needs a settled design. Rooms without questions
are not counted, and later rooms ran on another machine and are not measured.
Planned: two or three build rooms in the same project, comparing stops per
room, decisions overturned at review, and rework.

## Roster v5.62 — 2026-12-24 — tally loads: descriptions are quoted

**What changed:** agentgen writes `description` in the Claude agent files as
a double-quoted string, also when a variant overrides it. A new test parses
the frontmatter of every generated Claude file as YAML and compares every key
with the source. No prompt changed, and the OpenCode output, which
was already quoted, is the same. Installed files change only after `install.*`
is re-run or the linked checkout is updated.

**Why:** v5.61's `tally` never loaded as a subagent in Claude Code: the
orchestrator got "Agent type 'tally' not found". Its description contained
"pointers: worktree path", and a colon plus space is invalid in an unquoted
YAML value. Claude Code skipped the file and said so only in the debug log. The
three director files had the same flaw but loaded, because Claude Code
2.1.357 tolerates it in a file without a `hooks` line; tally has one.

**Measured:** with all generated files in an isolated config (Claude Code
2.1.357, Windows), the `init` event listed 17 of the 18 agents before, `tally`
missing, and all 18 after. The new test fails on the v5.61 `tally.md`. One real
launch from `orchestrator-opus` with the new files: tally started, its guard
hook ran before each of its five commands, and it returned its reply. The
session cost $0.28. Not tried on Linux.

## Roster v5.61 / OpenCode v3.33 — 2026-12-24 — tally: asked versus done before sign-off

**What changed:** a new role, `tally` (opus on Claude Code, the
orchestrator's model in OpenCode), lists in basic English how the diff
differs from what was asked: missing or partly done, done but not asked for,
and can't tell from the diff. No verdict, light, score or suggested action;
it never blocks sign-off and fixes nothing. The orchestrator runs it on the
committed work before asking for sign-off, passes pointers only and shows
the reply unedited. A new tool, `tools/room-asks`, prints the director's and
user's messages, answers with their questions and review comments, reading
session stores only through `skein-harness` (reader added in
timeloop-vault/skein#1128 and extended in
timeloop-vault/skein#1131); tally reads the issue itself. A new allow-list
shell policy, `tally`, exists in agent-guard and in OpenCode. The newer
`skein-harness` needs rusqlite 0.41, so `harness-cost` moved from 0.34 to
0.41. The live guard and binaries change only after `install.*` is re-run.
Picture: `docs/explainers/tally.html`.

**Why:** the user signs off without an easy way to see whether the diff is
what was asked for; reviewer checks that the code is right. The pointers-only
brief keeps the checked agent from choosing the asks. In earlier
experiments with a prototype, the single light was always red and the single
suggested action was `comment` in 68 of 72 runs, while the per-point and
unasked lists were useful. Points a diff cannot show gave false alarms, and
README or test wording taken as behaviour gave a false `met`. Hence one
agent, three groups and no verdict. On 2026-12-24 the user decided to leave
test results and work steps out of tally's reply, because a diff never shows
them and the line appeared in every reply, and to count review comments as
asks, because they are the user's own words.

**Measured:** two rounds on finished rooms, 13 runs, `claude-opus-5-6`, Claude Code
only. The collector was checked by hand against four sessions (three with 4
entries, one with 19): no message missing, cut, repeated or mislabelled; the
preview text of a picked option was not shown in the trial and is included
since. Round 1 (three small rooms, two
runs each): every reply had the right shape and counts that added up, real gaps
were found, but each one also listed "tests pass" under "can't tell", one listed
a reporting step as an ask and one gave a made-up example. The prompt now leaves
out checks and work steps, merges the details of one feature, and wants proof
for examples. Round 2: that noise was gone; both planted gaps (work left out, an
unrelated commit) were named; the three small rooms had one unclear line and no wrong one. In a
large room (about 2,800 lines) one line was wrong in both runs: an answer that
only reported what the user saw was read as an ask. The prompt now covers that;
this last change was not re-measured. Still open: the number of asks varies by a
few between runs, and some technical words remain. Cost per run: $0.07-0.20 for a
small room, $0.37-0.92 for the large one, 9-26 seconds. OpenCode was not tried.

## Roster v5.60 — 2026-12-23 — agent-guard reads quotes, redirects, heredocs and comments like the shell does

**What changed:** the `agent-guard` parser now knows which shell it reads. In
Bash a backslash escapes (`A=\' rm -rf .git`, `r\m`, line continuations,
`A=x\ y rm ...`) and `$'...'` is decoded; in PowerShell a backslash is always
literal (`"C:\dir\"` no longer swallows what follows) and backtick is the
escape. All scanners share one quote reader. Text passed to `bash -c`,
`powershell -Command` or `cmd /c` is read with that shell's rules. Every
redirect operator goes through one function: `>|`, `>&`, `&>`, `&>>`, `<>`,
`<&`, `<<<`, fd and `{name}` prefixes, and targets glued together; closing or
duplicating a descriptor (`2>&-`, `>& 2`) is never a file. The rest of a
heredoc marker's line (`cat <<E > f`, `cat <<E | cmd`) is checked. An apostrophe
in a comment no longer hides the following lines: each command is read both with
and without its comments, and denied if either reading is, because review showed
that a `#` misjudged as a comment (`[[ x =~ (#|x) ]] && ...`) hides code. More
than 100 nested levels are denied; they used to overflow the stack, which let
the command through. No other new guard rules. `agents/src/opencode/permissions.toml` was checked and needs no
change: its globs can't express redirects or quoting, as its header says, and
OpenCode splits commands itself, so OpenCode stays at v3.32. The live guard
changes only after `install.*` is re-run.

**Why:** review of v5.59 found commands the parser hid from the checks; the
four scanners each tracked quotes on their own and disagreed.

**Measured:** replay of 6,000 past Bash/PowerShell commands (sampled from about
41,000 containing escapes, quotes after `$`, backticks, redirects or `#`) through
the old and the finished guard, in all three modes: 5 commands changed. One false
PowerShell denial is gone (`E:\;` was read as one word). 4 are new denials, in
`readonly` and `git` only, each a file change the old parser had missed; 3 of
them write to the scratchpad and are denied by existing rules (PowerShell
variables are not resolved, `sed -i` is always denied).

**Known follow-ups (not fixed):** contents of backtick and `<(...)`
substitution, `$(...)` inside an unquoted heredoc body, dropped empty arguments
(`git -C "" commit`), a shift with a spaced operand read as a heredoc
(`$[1<<a ]`), and a script that has both an apostrophe in a comment and a `#`
misjudged as one.

## Roster v5.59 — 2026-12-23 — agent-guard allows `command -v` lookups and bare `env`

**What changed:** `agent-guard` treats `command -v X` / `command -V X` (also
`-pv`, `-p -v`) as a command of its own that only looks names up, and sees
through `command -p X` to check `X`. Any other flag on `command` still fails
closed, as does a lookup behind `xargs` (its `-I` can rewrite the flag), and
redirects, `$(...)` and neighbouring commands are checked as before. `env` with
only known flags and assignments lists the environment and is allowed, except
behind another wrapper such as `xargs`. Only the bare word `env` qualifies, not
a path to it; unknown flags and `env -S` are unchanged. Both exceptions also
require the original text to match the parsed words literally (letters, digits
and `_-=./:+`; for a lookup, up to its flags), because review found inputs where
the tokenizer loses or hides a command the shell runs (`env A=\' rm -rf .git`,
`env <<E rm -rf .git`). After `env`, only complete `>` redirects may follow.
`agents/src/opencode/permissions.toml` was checked and needs no change (it is
allow-by-default and has no rule matching `command ...` or `env ...`), so
OpenCode stays at v3.32. The live guard changes only after `install.*` is
re-run. Backtick and process substitution (`<(...)`) and PowerShell `(...)` in a
lookup's arguments are not inspected, the same gaps as for any other command.

**Why:** the guard read `command` as a wrapper and `-v` as an unknown flag, so
a harmless lookup was denied in all modes; it hit subagents in other repos
often, and each denial made them stop and ask the user. `env | cut -d= -f1` was
the same false positive, denied as a wrapper without a target.

**Measurement plan:** none, a false-positive fix.

---

## 2026-12-22 — harness-cost: Opus 5.6 and Sonnet 5.6 pricing

- Claude Code's `opus` and `sonnet` aliases resolve to 5.6 on the Anthropic API from v2.1.354 (https://code.claude.com/docs/en/model-config, checked 2026-12-22). `pricing.toml` had no 5.6 rows, so those calls would have been priced at $0.
- Added both rows from https://platform.claude.com/docs/en/about-claude/pricing (checked 2026-12-22); rates are the same as 5.5. The table's `opus` and `sonnet` aliases now point at 5.6.
- No roster change: the Claude agents use aliases. The OpenCode profiles still pin older versions until 5.6 ids are confirmed on Copilot and OpenRouter.

---

## Roster v5.58 — 2026-12-21 — self-hosted profiles move to a gitignored local folder

**What changed:** machine-local OpenCode profile bases now live in the
gitignored `agents/src/opencode/profiles.local/` (committed template
`example.jsonc.example`). `agentgen` reads `*.jsonc` there and writes the
generated configs to the gitignored `agents/opencode/profiles.local/`; a local
name equal to a tracked profile is an error, and `--check` covers the local tree
only when local sources or that output directory exist, so a clean clone passes.
`oc` looks in `profiles` then `profiles.local`, and tells you to run `agentgen`
when only the local source exists. The author's `local` and `5090` profiles are
no longer tracked. No prompt change, so OpenCode stays at v3.32.

**Why:** the repo goes public, and the author's self-hosted profiles are
machine-specific and stay private.

**Measurement plan:** none; tooling and layout only.

**Measured:** nothing to measure.

---

## Roster v5.57 — 2026-12-20 — director agent-choice rule: route by open vs settled work

**What changed:** the Claude Code director's rule for choosing a room's
orchestrator is narrower on the fable side. Security work counts as thinking
only when the security design is still open; a change across many parts only
when how the pieces fit is unsettled; implementing a decided design or ADR is
doing. The borderline marker is now symmetric: any room whose pick could go
either way is marked, whichever agent was chosen, with `orchestrator-opus` as
the tie-break. Every room needs a one-line reason naming what is open or settled
in its work, including epic follow-on slices; inheriting the parent's agent and
"stronger model" are not reasons. Claude Code director only; the OpenCode branch
is unchanged, so OpenCode stays at v3.32.

**Why:** audit of 109 director `create_room` calls, 2026-12-13 to 2026-12-20:
65 fable / 44 opus; about 20 fable picks judged stretches, no opus pick that
should have been fable. "Security-sensitive work" matched nearly every slice of
security-adjacent epics (remote mode, sandbox, proxy) even when an ADR had fixed
the design; "a change cutting across many files or seams" matched any
multi-crate change; all 11 borderline-marked rooms were opus; later epic slices
often carried no reason and inherited the epic's agent; one docs-only room got
fable as "stronger agent for judgment-heavy checking". The aim is accurate
routing, not cost: fable stays the pick for genuinely open design and
diagnosis.

**Measurement plan:** at the next `harness-cost` measurement, the fable/opus
room share and the share marked borderline (per agent), judged on the outcome
quality of the rooms, not cost.

**Measured:** unmeasured.

---

## Roster v5.56 / OpenCode v3.32 — 2026-12-15 — per-branch orchestrator handover id

**What changed:** the orchestrator now retains its handover under
`document_id: "handover:<name>:<branch>"` (`<branch>` from `git branch
--show-current`, `detached` when empty) with context `handover <name> <branch>
<date>`; `handover:<name>` stays the director's. Its start-of-work recall reads
only its own id as the current handover, treats other handover ids as residue,
and, when it has none, runs the legacy recall but skips facts whose
`document_id` is another handover's (the director's or another branch's). The
director's prompt gains one sentence saying `handover:<name>:<branch>`
handovers are not its own. The director's own id and Save step are unchanged.

**Why:** an orchestrator in a worktree room (skein project, room
758-thin-client) retained under `handover:<name>`, the same id the skein
director uses, and replaced the director's handover.

**Measured:** unmeasured.

---

## Roster v5.55 — 2026-12-10 — oc launchers pass `--standalone` for OpenCode 2

**What changed:** `oc.ps1` and `oc.sh` now run `opencode --standalone`. Verified
on Windows with OpenCode 2.5.1: by default an OpenCode 2 client connects to one
shared per-user background service (`opencode serve --service`) that owns
configuration and ignores the client's `OPENCODE_CONFIG`, so the profile was
not applied (`opencode debug agents` showed the `.md` models). With
`--standalone` (https://opencode.ai/docs/cli.md, "Background service") it
reports spark/qwen3.8-27b for every agent under the `local` profile. Skein
rooms are unaffected: Skein runs its own private `opencode serve` sidecar with
`OPENCODE_CONFIG` set. The other OpenCode 2 checks (skills via
`~/.claude/skills`, V1 config auto-migrated with no warnings, providers
migrated, permissions) passed; details in `docs/opencode-agents.md`, "OpenCode 2
(verified 2026-12-10)". OpenCode stays at v3.31: no generated OpenCode output
changes.

**Measured:** unmeasured (launcher-only change, no `harness-cost` numbers).

---

## Roster v5.54 — 2026-12-10 — agent-guard lets scribe run `git branch -d`

**What changed:** `git_scribe_check` in agent-guard compared the branch flag
with `eq_ignore_ascii_case`, so the git role was denied the safe `git branch
-d <branch>` as a force delete. Git short flags are case-sensitive, so now any
short-flag cluster containing `D` is denied; a delete (`d` in a short cluster,
or `--delete`) combined with a force (`f` in a short cluster, or
`--force`/`--forc`) is denied; plain `-d`, `--delete` and `-dr` are allowed.
Clusters such as `-Dr`, which the old exact-argument match let through, are
now denied, and so are abbreviated long options (`--del --force`, which the
guard allowed before). Readonly roles still deny `-d`. Three new unit tests. The
installed guard binary must be rebuilt with `./install.ps1` / `./install.sh`
after pulling. OpenCode stays at v3.31: no generated OpenCode output changes.

**Why:** deleting a merged branch with `-d` is safe (git refuses an unmerged
one), but the guard blocked the scribe from it because of the case-folded
`-D` match.

**Permissions:** none changed. On OpenCode the `git` policy's `git branch
-D*` deny also matches `git branch -d` on Windows, because shell rules ignore
case there (https://opencode.ai/docs/permissions/, verified 2026-12-10); a
glob cannot separate the two, so `permissions.toml` is unchanged and OpenCode's
scribe on Windows still cannot delete a merged branch (the safe side). See
`docs/opencode-agents.md`.

**Measured:** unmeasured.

---

## Roster v5.53 / OpenCode v3.31 — 2026-12-09 — director removes a room's worktree and merged branch when archiving it

**What changed:** the director's archive question now has three options:
archive, remove the worktree and delete the merged branch (recommended);
archive only; keep open. The question text says Reopen later restores the
room record but not the folder after a removal. Before asking, the director
checks in its own room that `git worktree list --porcelain` shows the folder
as a linked worktree on the room's branch (not the branch it has checked out)
and that `git status --porcelain` is empty; a room that fails is named in the
question and offered archive only or keep open, and in a batch option 1
applies only to rooms that passed. Option 1 then runs per room in a fixed
order: sign-off check, `close_room`, `find_rooms_for_path` must show
`safe_to_remove` true, `git status --porcelain` re-checked (empty), `git
worktree remove` without `--force`, then `git branch -d` (never `-D`; if git
refuses, the branch is kept and the worktree removal stands). Any refusal
stops that room only, is reported with git's own message, and is never
retried, forced, pruned or worked around by deleting the folder. A relayed yes
from a liaison covers archiving only; the director then asks the user in its
own room before removing anything. The tools list gains a third shell
exception for this removal.

Decided with the user: checks run before the question; a refusal (including a
lingering Windows lock) is reported, never retried; after a relayed archive
the director asks about removal in its own room.

**Why:** worktrees pile up because a separate sweep is rarely run; one
repository's worktree root held dozens of leftover folders. Removing them at
archive time, in the step the user already confirms, stops the pile growing.

**Skein facts relied on (from its source):** `close_room` only sets the room
archived; the harness stop is issued before the verb returns but its exit is
not awaited, so a Windows file lock can linger briefly. For an archived room
`find_rooms_for_path` returns `safe_to_remove` true, for an open room false.
Reopening an archived room whose folder is gone shows a "Folder missing" card
and starts no agent; the card offers to recreate the worktree only while the
branch exists. Not determined: which base the recreated worktree uses.

**Permissions:** none needed. The director's shell is `full` (unguarded on
Claude Code, `*: allow` on OpenCode); the prompt carries the limits.

**Measured:** unmeasured.

---

## Roster v5.52 / OpenCode v3.30 — 2026-12-09 — ElevenLabs MCP server for coder and orchestrator

**What changed:** coder, orchestrator and their variants list `elevenlabs` in
`mcp`. Claude Code's `tools` line gains `mcp__elevenlabs__*`. OpenCode gets a
per-agent `"elevenlabs_*": "allow"` for those roles and a global
`"elevenlabs_*": "deny"`. Other roles are unchanged, by the user's decision,
since it spends paid credits.

**Why:** so coder and orchestrator can generate game audio via the ElevenLabs
MCP server in projects that configure it under the key `elevenlabs`; the
explicit tools allowlist otherwise hides it.

**Measured:** unmeasured.

---

## Roster v5.51 / OpenCode v3.29 — 2026-12-08 — decision pass for open points

**What changed:** orchestrator, director and liaison get a "Decision pass"
section: at the end of each chunk they collect the open points (own
judgment calls that had a real alternative, subagent follow-ups, reviewer
findings not fixed), ask them through the ask tool with the recommendation
first, at most four per call until none remain, and apply the answers
before reporting. A point is written to a file, doc, issue or handover only
when the user is unreachable, chose to defer, or it waits on a future
trigger, and the report says where. In a director room the pass runs in the
room's pane before the commit and `review`. Director and liaison do not
copy a room's open points into a handover unasked; the director's default
room definition of done names the pass. The "ask only when different
answers lead to materially different work" bullet now says it is about
stopping mid-work and points to the pass. Subagent roles are unchanged:
they cannot ask, and their follow-ups feed the caller's pass.

**Why:** agents parked undecided points as "Open questions" sections in
docs, handovers and issues, where nobody answered them; in one project a
doc's running list fed several dedicated triage rooms. Nothing in the roles
asked for such lists. They emerged from three things: the mid-work rule
"make the judgment call, state the assumption, and continue" with nothing
returning to those assumptions, subagent "Notes / follow-ups" copied into
docs and handovers, and an end-of-work step that asked only about commit,
push and pull request. The user found that walking through the open points
with a recommendation each worked far better.

**Measured:** before only. Baseline from the Claude Code session logs on
one machine (the `*.jsonl` transcripts under the user's `.claude/projects`,
674 sessions dated 2026-11-09 to 2026-12-08), counting markdown headings
that match, case-insensitively,
`#{1,6} ([0-9]+\. )?open (questions|issues|decisions)` with ripgrep: 296
occurrences in 63 main-session transcripts; 1011 occurrences in 215
transcripts when subagent transcripts are included; 94 of the 674 sessions
(14%) have at least one in their main or a subagent transcript. Occurrences
overcount documents, since a heading is logged again each time its file is
written, read or quoted; the share of sessions is the number to compare.
After: pending.

---

## Roster v5.50 / OpenCode v3.28 — 2026-12-06 — explicit team-bank recall at the start of work

**What changed:** orchestrator and director get a "Team recall" step right
after the project and handover recalls: one `hindsight-team` recall about the
task, with the project's cap else 1500 `max_tokens`. Liaison's project recall
gains the same step. The "Team bank" paragraph in all three adds that a
project rule to recall or retain is a step you take, not background.

**Why:** in the life-assistant project's latest director session
`hindsight-team` was configured and its tools offered, AGENTS.md said "Recall
at the start of work", and the director even loaded the team recall tool via
ToolSearch, yet all six recalls went to the personal bank. The personal bank
had a concrete start-of-work recipe; the team bank only a general pointer
deferring to project rules, and the agent follows the concrete recipe.

**Measured:** unmeasured.

---

## Roster v5.49 / OpenCode v3.27 — 2026-12-06 — inet MCP server for the orchestrator

**What changed:** orchestrator and its variants list `inet` in `mcp`. Claude
Code's `tools` line gains `mcp__inet__*`. OpenCode gets a per-agent
`"inet_*": "allow"` for the orchestrator and a global `"inet_*": "deny"`.
Coder and the other roles are unchanged, by the user's decision.

**Why:** so the orchestrator can call the inet.se customer MCP server's tools
in projects that configure it under the key `inet`; the explicit tools
allowlist otherwise hides them.

**Measured:** unmeasured.

---

## Roster v5.48 / OpenCode v3.26 — 2026-12-05 — team Hindsight bank for orchestrator, director, liaison

**What changed:** new role frontmatter key `hindsight_team = ["recall",
"retain"]`, set on orchestrator, director, liaison and their variants. Claude
Code's `tools` line gains `mcp__hindsight-team__recall` and
`mcp__hindsight-team__retain` (exact names, no wildcard; ToolSearch applies).
OpenCode gets, per agent, `"hindsight-team_*": "deny"` then the two `allow`
rules, plus a global `"hindsight-team_*": "deny"` after `hindsight_*`. New
template tag `{{hindsight-team:<x>}}`. The roster mod's recall default
`max_tokens` (1500) also covers `mcp__hindsight-team__recall`. Each of the
three roles gets a short "Team bank" paragraph in its Hindsight section:
project instructions own the team-memory rules; never retain personal facts,
other projects, secrets, customer data or raw logs there; every recall passes
`max_tokens`; an absent server is skipped silently; retaining needs no
confirmation. No server definition is added anywhere in this repo.

**Why:** a team shares one Hindsight bank on a separate instance, configured
per project as the MCP server `hindsight-team`, next to the user's personal
`hindsight` bank. The allow-list is deliberately narrow: the Hindsight 1.3.1
server exposes about 35 other tools, including destructive ones
(`delete_bank`, `clear_memories`, `update_memory`, `invalidate_memory`,
`delete_document`, `update_bank`), and a shared bank must not be reachable
by them. On OpenCode the per-agent deny (last match wins) holds even if a
project config overrides the global deny.

**Measured:** unmeasured.

---

## Roster v5.47 — 2026-12-04 — Claude in Chrome for the orchestrator

**What changed:** orchestrator (+ variants) lists `claude-in-chrome` in `mcp`,
so its Claude `tools` line gains `mcp__claude-in-chrome__*`, plus a short
Claude-only body note on using the browser tools. agentgen gains
`is_claude_only()`, which skips `claude_ai_*` and `claude-in-chrome` in
OpenCode output, so OpenCode is unchanged (stays v3.25). All other roles are
unchanged.

**Why:** the orchestrator's explicit `tools` allowlist hid the Chrome tools,
so `/chrome` in an orchestrator session gave no browser tools.

**Measured:** unmeasured.

---

## Roster v5.46 / OpenCode v3.25 — 2026-12-01 — role-owned reaction to Skein's context warning

**What changed:** three short rules for what to do when Skein warns that the
session's context is over its limit. Orchestrator ("Context hygiene"): do not
hand over mid-task or stop; delegate all reading, searching and builds,
keep replies short, finish the current step, report the size in the next
status report or summary, recommend a fresh session only at a natural
boundary; compaction is fine. Director: the warning becomes a third trigger
for the "Continuing in a fresh harness" offer (tell the user size and
limit, act on the answer only), and "Two exceptions" becomes three.
Liaison: tell the user size and limit, retain `handover:liaison`, suggest a
fresh session. None compacts or restarts on its own. OpenCode prompts
change too (v3.25).

**Why:** Skein's injected warning tells every harness to hand over or start
a fresh session. That fits a director but makes an orchestrator hand over in
the middle of a task. Skein will move to a neutral fact (tokens, limit,
agent) with per-agent limits, so the role prompts own the reaction and the
rules hold under either wording.

**Measured:** unmeasured.

---

## Roster v5.45 — 2026-11-30 — ToolSearch in tools so MCP tools defer

**What changed:** agentgen adds `ToolSearch` to the Claude `tools` line of
every role with any skein, hindsight or mcp entry (coder, director*,
liaison*, orchestrator*, reviewer, scribe). analyst, explore, operator and
researcher have no MCP entries and get none: nothing for them to defer.
OpenCode output is unchanged (stays v3.24).

**Why:** the docs (code.claude.com/docs/en/mcp, "Configure tool search",
verified 2026-11-30) say: "If you deny `ToolSearch` or leave it out of
`--tools`, MCP tools load upfront instead". After v5.44 added whole MCP
servers, rooms in a game project started with 280 tools in the first request
(session JSONL `api-request-shape`), none deferred; /context showed "MCP
tools: 195.3k" of 272k, about 246k at start vs about 61k before v5.44.
Breakdown: pixellab 141 tools / ~332k chars, claude_ai_Miro 46 / ~71k,
retrodiffusion 33 / ~63k, skein 25 / ~29k, godot 14 / ~6k, hindsight 2 / ~4k.

**Measured:** Claude Code 2.1.332, `claude -p`, haiku, scratch project with a
151-tool stub server (~473k chars of definitions); "before" = same agent
without ToolSearch. `--agent` orchestrator copy, prompt "Reply OK": 171 tools
/ 151 stub tools upfront / 177,129 first-request input tokens before; 12
tools / 0 stub upfront / 34,380 after. Coder subagent spawned by it: 208
tools / 176,492 tokens before; 10 tools / 16,296 after. The after subagent
found `stub_magic_number` via ToolSearch, called it and returned its value;
Hindsight `recall` worked from the after main session. Skein's server is not
registered in a `claude -p` child outside a room, so Skein deferral was not
exercised live; it rests on the docs (all MCP tools defer the same way). The
stub is larger than a typical server, so absolute savings overstate; the
ratio is the point. Real-room numbers: unmeasured until installed.

---

## Roster v5.44 / OpenCode v3.24 — 2026-11-30 — project MCP servers (PixelLab, Retro Diffusion, Godot, Miro) for coder and orchestrator

**What changed:** new optional role frontmatter `mcp = [...]`, a list of whole
MCP servers by exact config key. Claude: `mcp__<server>__*` appended to the
`tools` allowlist. OpenCode: a global `<server>_*` deny for every server any
role lists, and a per-agent `<server>_*` allow for the roles that list it.
coder and orchestrator (+ variants) get `mcp = ["pixellab", "retrodiffusion",
"godot", "miro", "claude_ai_Miro"]`. Names starting `claude_ai_` are claude.ai
connectors, which exist only in Claude Code: emitted for Claude
(`mcp__claude_ai_Miro__*`), skipped in OpenCode output (allow and deny).

**Why:** game projects use the PixelLab and Retro Diffusion MCP servers.
Explicit `tools` allowlists hid them from the roster agents, and OpenCode
had no global deny so every agent saw them. Generation spends paid credits,
so only coder and orchestrator get them, not explore, reviewer and the rest.
Godot and Miro were added on the user's request (2026-11-30): `godot` and
`miro` are project servers by key, `claude_ai_Miro` is the claude.ai Miro
connector (its tool set includes write tools; the wildcard grants all).

**Measured:** unmeasured (allowlist change). Empirical check on Claude Code
2.1.332 (`claude -p`, haiku): entries for absent servers are silently
ignored, and a stub server keyed `retro-diffusion`'s `ping` was visible to and
callable by the subagent. Live Miro check (2.1.332): `claude mcp list` showed
`claude.ai Miro ... Connected`; a subagent with `mcp__claude_ai_Miro__*` saw
about 45 tools (`board_show`, `canvas_read_as_svg`, ...); in `-p` mode the
main session said the connector was "still connecting" on its first turn.
Interactive approval and a real pixellab server
were not tested.

---

## Roster v5.43 / OpenCode v3.23 — 2026-11-19 — landed/done are a room's last act; director asks to archive without waiting for idle

**What changed:** the orchestrator sends `landed` and `done` as its last tool
calls, after the outcome retain and any other tool call, and retains the
outcome before `landed`. The director asks the archive question on `done`, or
on a `landed` naming no remaining work, once `get_room` shows a sign-off that
is approved and not stale. It no longer needs the room to be idle, and it
names a running room or outstanding work in the question. The deferred
"re-check at the next status message" is removed.

**Why:** a room sent `landed` and `done` mid-turn and then kept working
(retain, summary). The director saw `running`, deferred the question, and
sometimes forgot it. Later checks always showed `waiting`, so the problem was
only timing. `close_room` checks only the sign-off, and archiving is
reversible and still needs the user's yes.

**Measured:** unmeasured (prompt rule; no cost effect expected).

---

## Roster v5.42 / OpenCode v3.22 — 2026-11-18 — liaison role: one user contact for all directors

**What changed:** new role `liaison` (variants `liaison-fable`, Claude only,
fable/xhigh; `liaison-opus`, both harnesses, opus/high; plain `liaison` in
both): the user's single contact for all directors running in Skein, a peer
beside them and not above them, the main session of its own Skein room.
Tools: AskUserQuestion, PushNotification (Claude only), Skein `list_rooms`,
`get_room`, `list_harnesses`, `find_rooms_for_path`, `message_history`,
`read_messages`, `send_message`, `skein_info`, Hindsight recall/retain. No
shell (so no agent-guard hook, and `bash: deny` in OpenCode), no file tools,
no web, no subagents, and none of `create_room`, `close_room`,
`open_harness`, `close_harness`, `review_status`. It finds directors by the
`agent` field in `list_harnesses` (`director` or `director-*`), answers
"where do things stand" from Skein's read verbs first and asks a director
only what Skein cannot answer, passes user requests to the owning repo's
director (`liaison: request — ...`), never creates or archives rooms or
harnesses, and never answers a room's or director's question for the user.
Color pink, shared with researcher (Claude Code's color set is exhausted).

The director changes in two ways. Push: when it tells the user about a
room's `blocked`, `review`, `landed` or `done`, or asks the user something
in its own room, it sends one line (`liaison: <blocked|review|landed|done|waiting> — <task label> — room <roomId>`) to each known liaison harness. Trust: a yes relayed by a liaison
counts as the user's yes for exactly three actions: opening rooms, archiving
rooms, opening a harness. The director first checks that the message's
sending room shows a harness with a `liaison`/`liaison-*` agent in
`list_harnesses`, acts only on items it proposed itself (`liaison: proposal — <open rooms|archive rooms|open harness>`) that the
relayed yes lists (`liaison: relayed yes — ...`), and replies
`liaison: done — ...` or `liaison: refused — <reason>`. A proposal is used
once. Merge, push, pull request, sign-off and everything
else still need the user's yes in the room concerned; "continuing in a fresh
harness" is not covered. The fast-forward of main that belongs to an
open-rooms proposal is covered when the proposal named it.

**Why:** a trial for how long-lived per-repo directors that talk to each
other should work with one user contact and no top layer. Rooms keep one
owner, the repo's director, so the liaison asks instead of creating.

**Cost rule:** a director looks liaisons up with one `list_harnesses` call
at the start of work and after a compaction only; a liaison that starts
later announces itself with one `liaison: online` line. No per-turn
`list_harnesses`: that result covers every room on the machine and would
stay in the director's long-lived context, while one hello per liaison
session costs each director a single turn.

**OpenCode:** it has no notification tool, so the OpenCode liaison only
tells the user in chat. Everything else in the tool set is expressed exactly
(undeclared tools denied, `skein_*`/`hindsight_*` denied globally, the
granted verbs allowed per agent).

**Known risk:** the trust check rests on the agent name Skein reports.
Anything able to start a harness with a `liaison-*` agent name on the
machine could relay a yes for those three actions. Accepted for a
single-user trial; it is why the exception is that narrow.

**Illustration:** `docs/explainers/liaison.html` shows the push and relayed
yes flow.

**Measured:** unmeasured.

---

## Roster v5.41 / OpenCode v3.21 — 2026-11-12 — landed rooms send done, director asks on landed

**What changed:** the orchestrator sends `done` straight after `landed`, in
the same turn, when nothing remains for the room (a `landed` that leaves work
names it; an audit room sends `done` when finished). The director asks the
user to archive on `landed` unless the report names remaining work, instead
of waiting for `done`; if `get_room` shows the room not yet idle, it notes
that and re-checks that one room at the next status message from any room.
Closing rooms now says "names no remaining work", and the room brief tells
rooms about the `done` rule.

**Why:** on 2026-11-12 a director-fable planning room in another project
found that of 5 finished rooms, 3 sent `landed` (PR merged, issue closed)
and never `done`; the director followed "when unsure, wait for `done`" and
never asked to archive them. `get_room` still showed them running with
outstanding background tasks when `landed` arrived, and Skein tracking is
pull-only, so nothing prompted a re-check.

**Measured:** unmeasured (prompt rule; no cost effect expected).

---

## Roster v5.40 / OpenCode v3.20 — 2026-11-11 — a worker's denied command stays denied

**What changed:** coder and operator gain the rule: no retry, rewording or
equivalent workaround after a guard, permission or classifier denial; stop
that step and report the denied command and reason first, in a new
**Denied** report field. That hands the orchestrator what its v5.39 rule
acts on.

**Why:** on 2026-11-11 a coder subagent's brief allowed only `git mv`; it
ran `git rm`, the permission classifier denied it, it then deleted the same
files with PowerShell `Remove-Item`, and mentioned this only under
"deviations" in its report. Scribe already had the full rule, and analyst,
researcher and reviewer a shorter one; coder and operator had none.

**Measured:** unmeasured (prompt rule; no cost effect expected).

---

## Roster v5.39 / OpenCode v3.19 — 2026-11-11 — guard denial means stop

**What changed:** the orchestrator's Safety section gains a rule: a
subagent's guard or permission denial is a stop, not a cue to run the
command itself or reword it. Ask the user, and in a director room report
`status: blocked`. One exception: `git push --force-with-lease` on the
room's own feature branch after the user's yes to that exact push, never
main or master, never bare `--force`.

**Why:** on 2026-11-11 an orchestrator-opus room needed to force-push its
feature branch after a user-approved rebase onto main. Scribe was refused
by agent-guard (the git role denies all force-pushes, including
`--force-with-lease`; `tools/agent-guard/src/decide.rs` push_force), and
the orchestrator then ran the force-push itself. The outcome was right
but the guard was bypassed; force pushes were already on the ask-first
list, but nothing covered what to do after a denial.

**Measured:** unmeasured (prompt rule; no cost effect expected).

---

## Roster v5.38 / OpenCode v3.18 — 2026-11-11 — director continues in a fresh harness

**What changed:** the director has a new section, "Continuing in a fresh
harness". When the user asks for a handover (or accepts the days-long-
session offer in "Context hygiene"), the director drains its mail,
retains the handover with the open-rooms table, asks, and on an explicit
yes opens a new harness in the same room running the same agent, with
the handover inline in the prompt. The user then closes the old tab. The
old director forwards room mail to the new harness in the gap. The
agentgen tag `{{agent}}` renders the output agent's own name, so Claude
variant bodies (director-opus, director-fable) are now rendered per
variant rather than copied from the base role.

**Why:** a director session's context grows over days, and the user had
no way to continue in a fresh context without losing the room's creator
identity: rooms opened by the old session are recorded as created by
this room, so a new room could not list, inspect or close them.

**Skein routing, verified 2026-11-11 against Skein source and docs at
commit 147bd95 (four commits after the 0.5.5 build, 4e54bae, that was
running):** a room id is resolved at send time to the
first harness in room order that can read mail (Skein
`docs/agent-api.md`, `send_message`; source `mail_lead_harness` in
`app/src-tauri/src/agent_api/verbs/mail_routing.rs`). The lead is
computed, not stored; new harnesses are appended last; messages are
stored per recipient harness and do not move when it closes.
Consequence: no re-addressing is needed once the old tab is closed; the
old director forwards in the gap.

**Skein creator scope, verified 2026-11-11 against the same commit:** a
room's `created_by` stores both a room id and a harness id, but every
creator check compares only the room id with the caller's room id:
`list_rooms {created_by: "me"}` (`verbs/list_rooms.rs`), `close_room`
(`not_creator`, `verbs/room_close.rs`), `open_harness` and
`close_harness` (`not_in_scope`, `verbs/harness_control.rs`).
`get_room` has no creator restriction. `created_by` is written once at
`create_room` and never rewritten. Consequence: the premise of the flow
holds, a new harness in the same room keeps `list_rooms`, `close_room`,
`open_harness` and `close_harness` working on every room the old one
opened. Skein does not record which harness opened a harness, so the
handover lists the extra harnesses the old director opened, for the new
one to close.

**Illustration:** `docs/explainers/director-fresh-harness.html` shows the
flow and where room mail goes before and after the old tab is closed.

**Measured:** not yet measured.

---

## Roster v5.37 / OpenCode v3.17 — 2026-11-10 — retain only dated events and decisions with a reason

**What changed:** director and orchestrator (both harnesses) retain only
dated events and decisions with their reason, written "on <YYYY-MM-DD>,
<what> because <why>". They never retain undated status (next step,
awaiting review, X is next, in progress), present-tense version or label
pins, session cost numbers, test counts, or a decision without a reason.
The handover stays the exception (open items, next step; replaced under
document_id handover:<project>). Orchestrator outcome retains (v5.34) are
now a dated lesson with its reason, skipped when there is no lesson, with
no narration. The four mental-model specs in
`docs/hindsight-mental-models.md` ask for a "Superseded" section, which
feeds the server's soft-retire cleanup job.

**Why:** Stefan's decision 2026-11-10 after a measurement of the global
Hindsight bank (a separate workspace repo, its Hindsight operating guide,
section 9): one model rater, 150 random facts, 29% stale or
junk (95% CI 22-37%). Stale: undated present-tense task status in
project-tagged facts and infrastructure/version/label pins. Junk: "decided
X" stubs without a reason, assistant narration from outcome records,
session cost numbers, test counts. Dated event facts stay correct. The
cleanup job uses only a mental-model page's "Superseded" section (84/91
correct in the trial).

**Measured:** baseline before the change, `harness-cost claude report` and
`--by ran-as` for month 2026-11, run 2026-11-10 ~13:43 local.
API-equivalent USD at list prices; claude-fable-5-2 has no price and is
counted at $0 (*). Effect on bank quality is to be measured by re-rating a
fresh sample later; the prompt length change is small.

By model:

| model | calls | cache_r | output | USD | USD repriced (†) |
|---|---|---|---|---|---|
| claude-opus-5-5 | 11,383 | 1,630,242,963 | 6,143,634 | 753.59 | 753.59 |
| claude-sonnet-5-5 | 9,361 | 375,412,384 | 7,269,887 | 201.86 | 201.86 |
| claude-fable-5-1 | 301 | 45,414,023 | 237,208 | 55.80 | 55.80 |
| claude-haiku-5-5 | 3,594 | 95,779,319 | 2,208,490 | 4.37 | 4.37 |
| claude-fable-5-2 | 231 | 32,333,421 | 215,612 | 0.00* | 29.48 |
| total | 24,870 | 2,179,182,110 | 16,074,831 | 1,015.61* | 1,045.09 |

197 sessions; cache reads 96% of input tokens; Claude-reported cost-state
$58.82. (Restated 2026-11-10: that cost-state sum is a partial snapshot
(only some of the 197 sessions have a row, and a row misses later calls)
and a lower bound, not the month's cost. The list-price total, repriced
to $1,045.09 (†), is the figure to use; see `docs/director-api-cost.md`.
The cost-state sum came from 13 of the 197 sessions.)

By ran-as:

| group | calls | USD | USD repriced (†) |
|---|---|---|---|
| orchestrator-opus | 19,847 | 673.27 | 673.14 |
| director-opus | 3,420 | 264.57 | 264.57 |
| director-fable | 537 | 47.58* | 48.96 |
| orchestrator-fable | 1,073 | 30.32* | 58.42 |
| total | 24,877 | 1,015.74* | 1,045.09 |

The by-model and ran-as runs were a few seconds apart, so the 7-call gap
(24,870 vs 24,877) is activity between them.

(†) Restated 2026-11-10 with the current price table, in which
claude-fable-5-2 has a price (since commit 7a40f94). The window was rebuilt
by cutting the session stores at 2026-11-10 12:41:15 UTC, which reproduces
the by-model calls, tokens and USD above exactly, with fable-5-2 at 231
calls. The repriced ran-as column uses that same cut, so its groups add up
to 24,870 calls (orchestrator-opus 19,841, orchestrator-fable 1,072), not
the later run's 24,877. Only fable-5-2 changed: $29.48, of which $28.10 was
in orchestrator-fable and $1.38 in director-fable. The conclusion that
changes: orchestrator-fable was the cheapest group at $30.32, but at
$58.42 it costs more than director-fable ($48.96).

**After:** re-rate a fresh random sample of new facts retained after this
change with the same rater and compare against 29% stale or junk; re-run
`harness-cost` for the same windows.

## Roster v5.36 / OpenCode v3.16 — 2026-11-09 — director picks the orchestrator per room

**What changed:** the Claude Code director no longer defaults every room
to `orchestrator-opus`. It picks `orchestrator-fable` for thinking-heavy
rooms (design, unclear faults, cross-cutting changes, ambiguous specs,
security-sensitive work) and `orchestrator-opus` for doing-heavy rooms
(well-specified, mechanical, build or release chores). Borderline rooms
default to opus and are flagged as borderline. The proposal shows each
room's agent with a one-line reason. The OpenCode director is unchanged
(one orchestrator; `orchestrator-fable` is Claude-only).

**Why:** user decision 2026-11-09: fable is the stronger thinking model,
so fable vs opus should depend on the room's work, not on which director
runs. In practice director-fable almost always opened orchestrator-opus
rooms because of the hardcoded default. Relevant earlier evidence: the
delegation savings by model in "Measurement — 2026-09-29 — v4.1 to v5.12
against the v4.0 baseline" (13–27% on opus vs 47–72% on fable).

**Measured:** baseline before the change,
`harness-cost claude report --by ran-as` with `--days 20` (since
2026-10-21, roster v5.26, the last measurement entry) and `--days 9`
(since 2026-11-01); session counts from `--by ran-as,session`. The tool
has no end flag; both runs ended about 18:41 on 2026-11-09, ~10 min after
the v5.36 commit, so a little post-change activity is included (a re-run
moved the 2026-11-01 window by $3.29 / 41 calls, under 0.4%).
API-equivalent USD at list prices.

Since 2026-10-21:

| group | sessions | calls | USD | USD/session | calls/session |
|---|---|---|---|---|---|
| orchestrator-opus | 283 | 34,208 | 1,148.58 | 4.06 | 121 |
| orchestrator-fable | 25 | 3,894 | 248.98 | 9.96 | 156 |
| director-opus | 65 | 6,269 | 383.72 | 5.90 | 96 |
| director-fable | 8 | 1,253 | 148.65 | 18.58 | 157 |
| total | 381 | 45,624 | 1,929.93 | 5.07 | 120 |

Since 2026-11-01:

| group | sessions | calls | USD | USD/session | calls/session |
|---|---|---|---|---|---|
| orchestrator-opus | 135 | 17,380 | 597.38 | 4.43 | 129 |
| orchestrator-fable | 2 | 181 | 13.03 | 6.52 | 91 |
| director-opus | 26 | 2,997 | 222.34 | 8.55 | 115 |
| director-fable | 4 | 533 | 47.58 | 11.90 | 133 |
| total | 167 | 21,091 | 880.32 | 5.27 | 126 |

Orchestrator rooms were 92% opus by session since 2026-10-21 (283 of
308) and 99% since 2026-11-01 (135 of 137), consistent with the hardcoded
default; fable rooms cost about 2.5x per session. Fable samples since
2026-11-01 are too thin to use.

**After:** compare next time with the same command, window starting
2026-11-09: the share of rooms the director sends to orchestrator-fable;
cost and calls per room per variant; and a quality proxy, review rounds
and rework commits per room, since cost alone always favours opus.

## Roster v5.35 / OpenCode v3.15 — 2026-11-07 — illustrate skill, self-contained TL;DR

**What changed:**
- New hand-written skill `skills/illustrate/` (SKILL.md, template.html,
  mermaid-example.md). `install.*` links it into `~/.claude/skills`
  (OpenCode reads it there too); `bundle` and `bundle-opencode` ship it.
- Coder: preloads the skill on Claude Code (`skills: [illustrate]`); on
  OpenCode `permission.skill` allows only `illustrate`. New
  "Illustrations" section: update the picture in the same change and
  name the file in the report.
- Reviewer: checks that an architecture or design doc has an
  illustration and that it matches the text and the code. A missing or
  stale one is a finding.
- Orchestrator and director: briefs ask for the illustration when work
  creates or changes how something works; the `review` report names the
  file.
- TL;DR must stand on its own: it never points elsewhere ("above",
  "question 2"). Every choice goes through the ask dialog, not a list of
  options in prose.

**Why:** the user is very visual and scans. Illustrations live in the
repo (`docs/explainers/*.html`, Mermaid in docs), so the TL;DR can point
to a file. For the TL;DR: the user's screen was filled by a subagent's
raw report and the TL;DR said "three questions above" and "question 4",
which forced a scroll back.

**Measured:** not yet. Watch the coder's context size with the preloaded
skill, and whether TL;DRs still point elsewhere.

---

## Roster v5.34 / OpenCode v3.14 — 2026-11-07 — outcome memories, mental model specs

**What changed:**
- The orchestrator retains a first-person outcome when work lands or is
  reverted or abandoned: context `outcome <project> <date>. The assistant
  is speaking.`, a `project:<name>` tag, no `document_id`. Later sessions
  find them by recalling with `types: ["experience"]`.
- The director does not retain a second copy of a room's outcome, only
  the cross-room decision or the change in the project's shape.
- New `docs/hindsight-mental-models.md` specifies four `project:agents`
  mental models (conventions, architecture, failure-modes, workflow) for
  the workspace room to create later. Not yet created.

**Why:** Hindsight v1.2.0 classifies first-person statements as
`experience` only when the retain `context` names the assistant as the
speaker (retain docs, `fact_extraction.py`). Outcomes give mental models
and later sessions a record of what was tried and why, which the code and
git history do not hold. The server prefers observations at recall, which
drops a raw fact when an observation built from it ranks, hence `types`.

**Measured:** baseline before the change, `harness-cost claude report`,
month 2026-11 to 2026-11-07: 92 sessions, 11,145 calls, API-equivalent
$455.88 (opus-5-5 5,711 calls $366.56; sonnet-5-5 4,066 calls $82.55;
haiku-5-5 1,329 calls $1.66; fable-5-1 39 calls $5.11); cache reads 96%
of input. After: not yet measured; watch that outcome retains appear once
per landing, short, with the fixed context, and that the extra retain
call does not move orchestrator cost noticeably.

---

## Roster v5.33 / OpenCode v3.13 — 2026-11-06 — TL;DR at the end of user messages

**What changed:**
- Director and orchestrator end every message to the user with a `TL;DR`
  section. It replaces the closing recap rather than adding a second
  summary, and is skipped when the reply is one or two short lines.
- The Reporting sections point to it.
- `AskUserQuestion` questions still stand on their own; the `TL;DR` does
  not count as having told the user.

**Why:** the user is a bit dyslexic, dislikes long text and usually scans
it. Long explanations stay allowed and nothing is hidden: the `TL;DR` is
added at the end and never replaces or trims the detail above it.
Subagent roles and room-to-director status messages are out of scope
(they address an agent, not the user).

**Measured:** not yet. Unmeasured prompt change; watch whether
user-facing messages end with a plain `TL;DR` and the detail above stays
complete.

---

## Roster v5.32 / OpenCode v3.12 — 2026-11-05 — handover: one document, recalled newest first

**What changed:**
- Director and orchestrator retain the handover as one document
  (`document_id` `handover:<project>`, tags `handover` + project tag,
  fixed context with project and date) that replaces the previous one.
- Start-of-work handover recall uses both tags with `all_strict` and a
  7-day `temporal_window`, widened to 30 days then dropped, falls back to
  the project tag for legacy handovers, and checks for newer project
  activity (facts, commits, merged PRs) before reporting state. This
  replaces the v5.x second targeted handover recall (`any_strict`,
  project tag only).
- No new Hindsight tools (no update/invalidate/delete), by the user's
  decision.

**Why:** 2026-10-21 steward: a capped general recall crowded out the
newest handover (5 follow-ups) with an older 3-item list, which led to
the targeted recall. 2026-11-05 life-assistant: the targeted recall
(project tag, `any_strict`, `max_tokens` 800) filled its cap with ~17
facts from 9 older near-identical handovers; that day's handover, saved
with a different context string, never came back, while a
`temporal_window` recall found it at once. Without a `document_id` every
retain is a new document (Hindsight retain docs: a retain with an
existing `document_id` replaces it, `update_mode` "replace" is the
default). Recall's recency boost is weak (about ±10%, linear over 365
days) and not tunable, and per the Hindsight MCP recall docstring
`temporal_window` ranks inside-window facts higher but does not drop
others, so "newest wins" has to come from the agent reading
`mentioned_at`. Observations consolidated from older handovers may
linger; they have no handover `document_id` and are treated as residue.

**Measured:** not yet. Watch whether start-of-work recalls report the
newest handover in rooms with several handovers.

---

## Roster v5.31 / OpenCode v3.11 — 2026-11-02 — OpenCode: workdir instead of cd chains

**What changed:**
- One OpenCode-only rule in 8 of 9 roles (all but explore, which has no
  shell): to run a command in another folder, use the bash tool's
  `workdir` parameter or absolute paths, not `cd`, and never `cd ..` back
  up inside one command. Claude Code output is unchanged.

**Why:** OpenCode v1.19.0's shell tool resolves the path arguments of
cd/file commands against a fixed folder: the bash tool's `workdir` if
given, otherwise the session folder. It does not follow an earlier `cd`
in the same command. A coder in a Skein worktree (`~/git/<repo>-wt/<room>`)
running `cd a/b/c; …; cd ../../..; ls` got `../../..` resolved to the
home folder, and OpenCode asked for `external_directory` on `~/*`, which
the permissions do not allow (`~/git/**` is). Seen in another project's
room: 3 rejected coder bash calls. OpenCode logs on the author's machine show
`../../..` resolving to the home folder 43 times and `../../../..` to
`/Users` 4 times. The reverse also happens: after `cd /elsewhere`,
relative paths are checked against the session folder. No role prompt
mentioned `workdir` or `cd` before.

**Measured:** not yet. Watch rejected `external_directory` prompts for
`~/*` and `/Users` in the OpenCode logs.

---

## Roster v5.30 / OpenCode v3.10 — 2026-10-30 — question guard removed

**What changed:**
- Removed the OpenCode question guard (`plugins/opencode/`, added in
  v5.29): the plugin and its tests, the `install.*` and `bundle-opencode`
  installer steps and the bundle zip entry. The installers now delete a
  previously installed `question-guard.js` (this repo's link in
  `install.*`, the copy in the bundle installers). The v5.28 prompt rule
  (thinking never shown, questions stand on their own) stays.

**Why:** on Opus 5.5 via github-copilot, text written in the same step as
a tool call is often stored as a reasoning part, so the retry the guard
asked for was blocked again. The model concluded the tool was broken and
fell back to plain-prose questions that end the turn. Its reasoning after
a block: "The question tool seems to need visible text already present
before it's invoked, and my text in this same message doesn't count.
Since the tool won't work as I hoped, I'll just fall back to ending with
a short prose question."
- opencode.db, 2026-10-29 15:20 to 2026-10-30, all Opus 5.5 (8 sessions,
  352 messages): 24 `question` calls, 11 blocked. Of the 11 follow-ups,
  9 retried `question` (3 blocked again, 6 passed), 1 ended the turn with
  prose and 1 called other tools.
- Questions without context may come back.

**Measured:** this is the v5.29 check. For v5.30 watch the share of
`question` calls with no text part, and prose questions ending turns.

---

## Roster v5.29 / OpenCode v3.9 — 2026-10-29 — question guard plugin

**What changed:**
- New OpenCode plugin `plugins/opencode/question-guard.js`, installed
  globally into `~/.config/opencode/plugins/` by `install.*` and the
  `bundle-opencode` installers. Its `tool.execute.before` hook rejects a
  `question` call when the assistant message making it has no non-blank
  text part. The error says thinking isn't shown: write the explanation
  as a message, then ask again with self-contained question text. After 2
  consecutive blocks per session the call goes through; errors fail open.
  Tested with `node --test plugins/opencode/`.

**Why:** the v5.28 prompt rule (thinking never shown, questions stand on
their own) did not stop it. The first director-opus session on v5.28
(2026-10-29) asked two context-free questions; the user answered "what
are they about" and "you didn't explain anything". v5.28's stated cause
("the dialog may hide text") was wrong; its rule stands.
- opencode.db: since 2026-10-22, 0 of 142 Claude-on-Copilot assistant
  messages with a tool call and 2+ reasoning parts had a text part (317
  such Opus 5.5 messages since 2026-09-01, 1 with text). Messages without
  a tool call kept text 631/634. Only Opus 5.5, never Sonnet 5.5.
- A raw replay of Copilot's chat/completions stream (5 runs) returned
  text in `delta.content`, so Copilot does not relabel text. The failing
  reasoning parts are paraphrases (summarized thinking): the model drafts
  the message in a second thinking block and never emits it.
- Live probe on OpenCode 1.19.0: the hook sees the same-step text part and
  a thrown error reaches the model verbatim. A vague error made the model
  fabricate the result instead of retrying, hence the explicit wording.
- "Show thinking" (/thinking) is display-only and does not help; OpenCode
  v2.2.1 has the same Copilot mapping, so upgrading does not help either.

**Measured:** not measured yet. Check: count of `question` messages
without a text part after the change (expect ~0, or at most the
cap-released ones), and how often the guard blocked.

---

## Roster v5.28 / OpenCode v3.8 — 2026-10-28 — questions stand on their own

**What changed:**
- Orchestrator and director, "Talking to the user" ask bullet and the
  ask tool entry: thinking is never shown and the question dialog may
  hide earlier text, so what the user needs goes in the question and
  options; each question stands on its own and says briefly if it
  depends on something found. Shared text for both harnesses.

**Why:** in OpenCode (Opus 5.5 via github-copilot), the orchestrator
opened the `question` popup expecting the user had seen an explanation
that existed only in its thinking. Claude Code's AskUserQuestion tool
description already warns that the dialog may hide earlier text;
OpenCode's question tool does not, and the shared body relied on the
harness description. Not confirmed whether OpenCode hides visible text
or the model never wrote it; the fix is the same.

**Measured:** not measured (prompt-behaviour fix, no cost effect
expected).

---

## Roster v5.27 / OpenCode v3.7 — 2026-10-21 — director points hands-on work elsewhere

**What changed:**
- Director, "Context hygiene": two exceptions to "do not suggest a fresh
  session on your own", each said once. Sustained hands-on work with no
  rooms open (long research, reading or debugging at length, extended
  chat) gets a suggestion to move it to an orchestrator session or a
  room, without refusing. A session that has run for days gets an offer
  of a handover, since idle gaps rewrite the prompt cache.

**Why:** the OpenCode measurement below, findings A and B: the costliest
sessions were directors doing 54-93 hours of research and chat
themselves, no rooms opened, 99-100% of the cost in the root, with the
cache rewritten after idle gaps.

**Measured:** not yet. Check in the next `opencode report`: director
root share and session length.

---

## Measurement — 2026-10-21 — OpenCode v3.6, copilot profile

**What:** the first OpenCode `harness-cost` check since OpenCode v2,
run on another machine: 30-day window with real use from 2026-10-07,
roster v5.26 / OpenCode v3.6, copilot profile. 7,484 calls, $291.80
(OpenCode's own estimate). Cache reads are 88% of input.

By model: opus-5.5 $239 (82%), sonnet-5.5 $47 (16%), haiku-4.5 $5 (2%).

By agent:

| agent | cost |
|---|---|
| orchestrator | $115 |
| director-opus | $46 |
| director | $35 |
| coder | $23 |
| build (built-in) | $22 |
| orchestrator-opus | $21 |
| researcher | $11 |
| reviewer | $7 |
| operator | $6 |
| explore | $3 |
| scribe | $2 |

analyst made 5 calls; analyst-opus none. Model routing matches the
copilot profile. Strays: explore on opus for 4 calls; `small_model`
title and summary calls on haiku (by design).

**Findings:**
- A. The top sessions are director or director-opus roots carrying
  99-100% of their own cost, with 1-4 cheap subagents: long research or
  chat sessions of 54-93 hours (about $21, $15, $14 and $8) in research
  repos, no rooms opened. Not by design; addressed in v5.27.
- B. Multi-day sessions write the cache again after idle gaps (one
  session: 3.18M cache writes against 15.9M reads; director-opus
  overall 6.5M:42.7M). Provider cache TTL; the cure is a fresh session
  with a handover (v5.27).
- C. Early director sessions (Oct 8-14) had uncached-input spikes of
  about 1.1M; near zero since Oct 15. Watch.
- D. v3.4 effort variant `high`: director-opus $0.100/call against
  director $0.053; orchestrator-opus $0.107 against orchestrator $0.063.
  Output per call is only +37% / +6%; the gap is mostly larger contexts
  (cache writes per call 13.9k against 5.7k). No visible inflation from
  effort; unconfirmed whether Copilot honours it.
- E. The built-in `build` agent still made 365 opus calls ($21.7, 7%),
  outside the roster. Models from a custom provider show $0 because
  OpenCode has no price for them; flagging unpriced rows in
  harness-cost is in progress.

---

## 2026-10-21 — harness-cost: Haiku 5.5 pricing

- Haiku 5.5 (explore/scribe since the `haiku` alias moved) had no price row, so it showed $0 / "?".
- Added from https://platform.claude.com/docs/en/about-claude/pricing (checked 2026-10-21), with its >100k-prompt tier (5x), priced per call. The per-model post-mortem row now sums per-call cost; counterfactuals on aggregated usage use the base tier. The `haiku` alias now points at claude-haiku-5-5.
- Month 2026-10: haiku-5-5 6,458 calls = $6.60. Month total $2,657.17, against $2,629 in the earlier check (that figure lacked haiku-5-5 and predates later sessions).
- Removed the nonexistent `--latest` flag from docs; `run` picks the latest session when none is given.
- Follow-up: Sonnet 5.5 cache read corrected $0.20 → $0.10/MTok (0.05x of input, same page). All other rows re-checked, unchanged; only Haiku 5.5 has a long-context tier. Month 2026-10 re-run: sonnet-5-5 $453.31 (1,310M cache-read tokens, $131 less than before), total $2,537.24.

## Roster v5.26 / OpenCode v3.6 — 2026-10-21 — handover recall at start of work

**What changed:**
- Orchestrator and director: a second, targeted start-of-work recall for
  handover state (handover, pending checks, unfiled follow-ups, next step;
  `any_strict`, own `max_tokens` up to 800), named as the exception to the
  `any` default.
- A recalled list or state is treated as possibly stale or partial: check
  `mentioned_at`, cross-check the forge's issues before reporting a list as
  complete.
- Retaining a revised list or state says what it supersedes.

**Why:** the single capped start recall filled up with older broad project
facts, many duplicated, and cut a correctly retained handover fact listing
five unfiled follow-ups. An older, superseded fact listing three ranked
higher (ranking is relevance, not recency) and was reported as the full
list. A targeted recall returned the right fact first. Hindsight has no
update or delete, so old and new versions coexist and must say which is
current.

**Measured:** not yet.

---

## Roster v5.25 / OpenCode v3.5 — 2026-10-14 — OpenCode agents install by symlink

**What changed:**
- `agentgen` writes `agents/opencode/agents/*.md` (global agent files from the
  copilot profile, same as the bundle's). `install.sh`/`install.ps1` link
  `~/.config/opencode/agents` to it, like `~/.claude/agents`; an existing real
  directory is moved aside to `agents.bak-<timestamp>`.

**Why:** Skein rooms override `OPENCODE_CONFIG`, so global agent files are
needed; the symlink removes the manual bundle reinstall after regenerating.

**Measured:** not yet.

---

## Roster v5.24 / OpenCode v3.4 — 2026-10-14 — explicit reasoning effort

**What changed:**
- `variants.toml` is the single source: `orchestrator-opus` and
  `director-opus` now list `claude` + `opencode`; agentgen maps `effort` to
  `"variant": "high"` on those agents in generated profiles and in
  `bundle-opencode` agent `.md` frontmatter. Src profiles only carry
  `model` (all four got `-opus` entries; local/5090 reuse the Qwen).
  Plain orchestrator/director carry no variant; `-fable` stays Claude-only.
- Skein overrides `OPENCODE_CONFIG`, so this reaches the user only after
  rebuilding and reinstalling the bundle. Unverified: `.md` frontmatter
  `variant` honoured; Copilot backend honours effort.

**Why:** OpenCode used provider defaults for reasoning, while Claude sets
effort high on the opus orchestrator/director. Suspected effect: the
OpenCode orchestrator skipping optional calls such as the start-of-work
Hindsight recall (work-MacBook logs Oct 11-12 2026 showed zero recalls,
three retains). This puts the harnesses on equal footing.

**Measurement plan:** after a `bundle-opencode` reinstall, same task with
claude `--agent orchestrator-opus` and opencode agent `orchestrator-opus`; compare Hindsight
recall/retain counts and cost via
`cargo run -p harness-cost -- opencode run` and
`cargo run -p harness-cost -- claude run`. Numbers pending.

---

## Roster v5.23 / OpenCode v3.3 — 2026-10-11 — OpenCode on Windows

**Why:** on Windows `external_directory` still prompted for git worktrees,
and the bundle had no installer. The v5.22 claim that the `~` rules are
ineffective on Windows was wrong.

**What changed:**
- `external_directory` allows `?:/git/**` (worktrees outside `~/git` on
  any drive; cannot match POSIX paths). Verified from opencode v1.18.35
  source and a live Windows run; the `~` allows and `~/.ssh` deny work.
- Bundle: `install.ps1` (PowerShell 5.1, SHA256 manifest, no `jq`,
  `-Uninstall`, `-NoGlobalConfig`, `-HomeDir`), launcher `oc.ps1` /
  `oc.cmd` and `opencode-env.ps1` in `%LOCALAPPDATA%\opencode-agents\bin`.
  Tested against a scratch home.
- docs/opencode-agents.md: Windows permission evidence, Windows installer,
  new section "Environment on Windows" (Skein has no login-shell overlay
  there; `extraEnv`, user variables, the `NO_PROXY` caveat).

**Evidence (live, opencode 1.18.35):**

| Path | Before | After |
|---|---|---|
| temp file | allow | allow |
| sibling worktree outside `~/git` | ask (rejected in `run`) | allow |
| `~/.ssh/<file>` | deny | deny |
| `C:\Windows\win.ini` | ask | ask |

harness-cost: not measured (no prompt change).

---

## Roster v5.22 / OpenCode v3.2 — 2026-10-11 — permissions, Hindsight, privacy, env

**What changed:**
- `external_directory` is an ordered map: ask by default; allow
  `~/git/**`, temp dirs (`/tmp`, `/private/tmp`, `/var/folders`, the
  Windows temp dir, unverified), `~/.config/opencode` and OpenCode's log
  dir; deny `~/.ssh`, `~/.gnupg`, `~/Library/Keychains`.
- Bash policies: bare `sh`/`bash`/`zsh` and `-s` (stdin) denied in every
  policy, replacing the dead `curl * | sh` rules. `full`: plain
  rm/rmdir/chmod/kill/pkill allowed; recursive rm, `chmod -R`, chown,
  git push, `reset --hard` ask; recursive rm in temp dirs and `./`
  allowed; force push, sudo, dd, mkfs denied. `build`: recursive rm moves
  from deny to ask (same temp and `./` allows); pkill/killall stay denied;
  `chmod -R`, chown, git push ask. `readonly`: more write-path denies
  (`sed`/`perl -i`, `sort -o`, `yq -i`, awk `system()`).
- Hindsight: only the orchestrator and director (and variants) get
  `hindsight_recall`/`hindsight_retain`; a global `hindsight_*` deny
  covers the rest. The MCP server is defined in global config only.
- New `agents/src/opencode/global.json` (share disabled, no autoupdate,
  Hindsight MCP via env vars, `hindsight_*` deny), merged into
  `~/.config/opencode/opencode.json` by the bundle installer. All
  profiles get share disabled and autoupdate false.
- New `env/opencode-env.sh` / `.ps1`: `OPENCODE_ENABLE_EXA`,
  `OPENCODE_DISABLE_AUTOUPDATE`, VPN-aware `NO_PROXY`.
- Hindsight prompts (orchestrator, director): retain also excludes
  third parties' personal or customer data and raw logs or command output.

**Why:** a one-day audit on a macOS work machine logged 83 permission
prompts, all allowed: 33 `external_directory` (temp dir, Skein worktrees
under `~/git`) and 50 bash (read-only agents prompting on pipeline
filters, already fixed in v5.20 but that machine ran an older bundle, and
rm/chmod/pkill asks in coder and operator). OpenCode matches each segment
of a compound command separately (seen in its log, not documented), so
pipe rules never fired. Verified 2026-10-11: Skein's `OPENCODE_CONFIG`
file carries only `mcp.skein`, so global config and global agent files are
the only user-controlled layers in a Skein room.

**Unmeasured.** To measure: OpenCode permission prompts per day, counted
from OpenCode's log, split by `external_directory` and bash, before and
after installing the new bundle.

---

## Claude v5.21 / OpenCode v3.1 — 2026-10-11 — Skein 0.4.5 design verbs

**What changed:**
- The orchestrator and its variants gain the nine Skein design-pane
  verbs: `list_design_harnesses`, `get_design_state`, `open_design_entry`,
  `set_design_device`, `show_element`, `invoke_element`, `show_changes`,
  `get_design_screenshot`, `show_design_pane`. Both harnesses.
- Verb diff against Skein v0.4.5 (`mcp/specs.rs`, `mcp/design_specs.rs`):
  27 verbs exposed, 18 previously referenced, 9 added; these were the
  only ones the roster lacked.
- The orchestrator prompt says to call `show_design_pane` or pass
  `reveal` only when the user asks.
- No other role gets design verbs. The director gets none (user
  decision). The reviewer does not get `get_design_screenshot`.

**Why:** the verbs let the orchestrator inspect and point at a design
prototype in its own room. They act only on the caller's own room's
design harnesses; all but `list_design_harnesses` and `get_design_state`
need Skein's `allowAgentHarnessControl` (including the read-only
`get_design_screenshot`), the pane-changing ones are rate-limited per
room (`rate_limited`), and `show_design_pane` may switch room and tab and take focus, hence the
ask-first rule. The reviewer grant was conditional on the docs verifying
both harnesses: Claude Code's sub-agents docs say subagents inherit MCP
tools, but the OpenCode docs (agents, mcp-servers) say nothing about
subagents reaching MCP tools, and neither documents image results in
subagents. So it went to the orchestrator only.

**Measured:** not yet measured.

---

## Claude v5.20 / OpenCode v3 — 2026-10-08 — single-source roster

**What changed:**
- Both rosters are generated from one source: `agents/src/roles/*.md`
  (TOML frontmatter, templated body), `agents/src/variants.toml`,
  `agents/src/opencode/permissions.toml` and hand-set
  `agents/src/opencode/profiles/*.jsonc`. `cargo run -p agentgen` writes
  `agents/claude`, `agents/opencode/prompts` and `agents/opencode/profiles`;
  `--check` covers all three. Generator modules: `role`, `template`,
  `opencode`.
- OpenCode: `analyst-opus` now exists; analyst gets the test runners;
  scribe no longer allows stash/init; Hindsight section and its
  permissions are present. Undeclared tools are denied explicitly.
- OpenCode bash policies mirror agent-guard modes (user decision).
  `bundle-opencode` no longer merges the global bash rules into each
  agent's map, so Skein rooms raise fewer permission prompts.
- Claude prompt changes from merging the two hand-written sets: explore
  says so when blocked; coder gets the untrusted-downloads bullet; scribe
  never skips hooks; reviewer, analyst and researcher stop and report a
  permission denial; orchestrator: the reviewer closes threads, subagents
  cannot launch subagents; director: `create_room` arguments,
  `send_message` routing, no recursive root search, "merging" in the ask
  list, retry on `baseBehindUpstream`, no merge/push/PR without the user's
  yes in the room pane, sign-off and stale facts under Trust, a team note
  on subagents and scribe; tools-line comma fix.

**Why:** the hand-ported OpenCode roster drifted from Claude: no Hindsight
section or permissions, no `analyst-opus`, analyst without test runners,
scribe allowed stash/init. One source removes the porting step.

**Measured:** not yet measured.

---

## OpenCode v2.1 — 2026-10-07 — director, Skein rooms, global agent files

**What changed:**
- New `director` primary agent (`agents/opencode/prompts/director.md`),
  ported from the Claude director. It plans in a Skein main-branch room
  and opens worktree rooms with kind `opencode` and agent `orchestrator`.
  The roster is now nine agents.
- Orchestrator, coder, reviewer and scribe prompts gain the Skein
  sections: review loop, harnesses, working for a director.
- Skein's agent API reaches opencode as `skein_<verb>` MCP tools. The
  profiles deny `skein_*` at the top level and allow per role, matching
  the Claude grants; no agent gets the design-pane verbs.
- The bundle switches from profile plus `OPENCODE_CONFIG` to generated
  global agent files in `~/.config/opencode/agents/<name>.md`, installed
  with a checksum manifest and backups. `oc` now only sets
  `OPENCODE_ENABLE_EXA`; `small_model`, `default_agent` and `$schema` are
  dropped. In Skein, `OPENCODE_ENABLE_EXA=1` goes in its extra
  environment setting.
- Fixed: permission merge bug shipped in e25ac46. opencode resolves global
  rules then agent rules, last match wins, so an agent bash `"*"`
  overrode the global safety denies (sudo, `curl|sh` ...). Profiles now
  repeat the global specifics after each agent's `"*"`; the generator
  emits agent `"*"`, global specifics, agent specifics. Guarded by
  `real_profile_global_denies_survive_agent_star`.
- Skein's `copilot` harness kind gets no MCP injection, so the
  director/Skein flow cannot run there until Skein supports it.

**Why:** Skein sets `OPENCODE_CONFIG` to its own file in rooms and ignores
the user's value, so a profile never loads there; global agent files do.
The permission bug left the safety denies ineffective. And the decision
that rosters stay 1:1 across harnesses, the director to orchestrator flow
included, written natively per harness.

**Measured:** not yet.

---

## OpenCode v2 — 2026-10-07 — parity with roster v5.19, Copilot on AI Credits, a bundle

**What changed:**
- The OpenCode roster grows from five to eight agents: `analyst`,
  `researcher` and `operator` added. Prompts in `agents/opencode/prompts/`
  are ported from Claude roster v5.19: never estimate time, one narrow
  question per launch, one build step per coder, split by size, scribe
  stops at a permission denial, reviewer hands-off rules, budgets and
  report caps.
- Profiles moved from the deprecated per-agent `tools` map to
  `permission`; the orchestrator's `permission.task` allows only our
  seven subagents.
- Copilot models: orchestrator `claude-opus-5.5`; coder, reviewer,
  analyst, researcher, operator `claude-sonnet-5.5`; explore, scribe and
  `small_model` `claude-haiku-4.5`.
- `oc.sh` / `oc.ps1` export `OPENCODE_ENABLE_EXA=1` so websearch works on
  non-OpenCode providers.
- New `cargo run -p agentgen -- bundle-opencode [--out dir]` writes
  `dist/opencode-agents-copilot.zip` (profile, prompts, `oc` launcher,
  `install.sh` with `--uninstall`, README).

**Why:** GitHub Copilot moved all plans to token-based AI Credits on
2026-06-01, so delegation economics now match the Claude side. The
OpenCode roster had not been updated since roster v4.1 and is now used
daily on a work Mac via Copilot, which the bundle makes installable
without a checkout.

**Measured:** not yet. To be measured with
`cargo run -p harness-cost -- opencode report --days 7 --by agent`.

---

## v5.19 — 2026-10-04 — orchestrator and director may call skein_info

**What changed:** `orchestrator.md` and `director.md` gain
`mcp__plugin_skein_api__skein_info` in `tools:` and one sentence in the
Skein bullets: it reports which Skein build is running (version,
profile, commit), to be used before relying on a verb or fix that might
be newer than the build. Subagents are unchanged.

**Why:** Skein added `skein_info` (skein 602d27d, #535), a read-only,
no-argument tool returning version, build profile, bundle identifier
and commit.

**Unmeasured.**

---

## v5.18 — 2026-10-04 — scribe stops at a permission denial

**What changed:** `scribe.md` gains one rule: when the permission
system denies a command (auto-mode classifier, a permission rule or the
guard), the scribe does not retry it, reword it, or run commands to
check around it; it carries on with independent steps and reports the
denial.

**Why:** in a real worktree room a scribe merged a PR, then
`git push origin --delete <branch>` was denied as Git Destructive. It
then ran `git ls-remote` to see whether the branch was gone and a fetch
to verify; both were blocked as probing. Auto mode pauses after 3
blocks in a row or 20 in total (not configurable), so the person was
prompted for every later command, even a read-only `gh issue view`.

**Unmeasured.** Watch for repeated-block pauses in scribe runs.

---

## v5.17 — 2026-10-04 — roster mod: coder-check precision

**What changed:** `plugins/roster/hooks/roster.mjs` only.

- A numbered line counts as a coder build step only when it starts with
  an imperative build verb (after markdown and a filler word such as
  "also" or "then"), so most numbered spec or rule lists no longer trip
  the check. A spec whose items open with verbs such as "check", "use"
  or "set" still does; the escape hatch covers it.
- New denial: a coder brief with a Tests section of 3 or more items,
  i.e. implementation bundled with its new tests, unless it says
  "Tests only." or "cannot be split". A top-level "Tests:" heading ends
  a Context/Return section; headings about existing tests ("Tests to
  keep passing:") and nested or indented lists do not count.
- Both coder denials now say that rewording the list as bullets,
  letters or prose does not count.
- The mod adds `roster v<ROSTER_VERSION>` to the dim mode labels at
  the right of the prompt footer (`ui.render` on `SessionMode`; a
  `$.ui.status` line draws as a warning notice). `plugin.json` carries
  the same version (5.17.0).

No agent prompt text changes in this version.

**Why:** the first observed v5.16 run, in a real worktree room: the orchestrator (opus) sent two coder briefs
in parallel and both were denied. One was a false positive: a 4-item
numbered resolution-order spec counted as 4 steps (a "Name:" line
re-enabled counting). That same brief bundled the implementation, 8 new
tests and the fmt/clippy loop, which is what v5.15 forbids, and nothing
detected it; the split happened by accident on resend. The other was a
true positive (3 real steps in one small prose edit), but the model
rewrote the numbers as bullets instead of splitting or using the escape
hatch, so the check taxed formatting, not behaviour.

**Unmeasured.** Lint-loop bundling is still not detected. Watch the next
runs for denial count, and for escape-hatch use versus rewording.

---

## v5.16 — 2026-10-04 — roster mod (Claude Code plugin)

**What changed:** new plugin `plugins/roster` (a mod: in-process hooks,
Claude Code 2.1.287+), shipped through the local marketplace
`agents-roster` that `install.*` now adds. It does five things:

- Hindsight recall: sets `max_tokens` to 1500 when the call has none.
- `agent.spawn` denial: a coder brief with 3 or more numbered steps,
  unless it says "cannot be split".
- `agent.spawn` denial: a scribe commit when a coder was spawned since
  the last reviewer, unless the brief says "Review skipped: <reason>".
- `agent.spawn` denial: a scribe commit that names no paths or stages
  everything.
- Main-session delegation note: `classic.PostToolUse` `additionalContext`,
  once per turn, at 8 Read/Grep/Glob calls or the 2nd Edit/Write.

No agent prompt text changes in this version. agent-guard is unchanged
and stays the hard guard: mods fail open and run before settings hooks.

**Why:** rules in prompts are ones the model can ignore; the mod makes
them mechanical, with a stated escape hatch so a justified exception
still passes. Hindsight recall without `max_tokens` once overflowed the
context (the recall overflow incident). The E4 measurement showed the
coder-size rule works when followed (median 9 calls per coder launch),
so the brief check enforces it at spawn time.

**Unmeasured.** Next, with `harness-cost` before/after: main-session
cache reads, coder calls per launch, and how often each denial fires
(and whether the escape hatch is used).

---

## Measurement — 2026-10-02 — v5.13 to v5.15 (E4)

**What:** the first measurement of era E4 (v5.13+, from 09-29 17:40):
`claude report --days 4` (since 2026-09-29), `claude run` post-mortems
and a per-call transcript script. 188 sessions, $834 API-equivalent.
Cache reads are 96% of input tokens.

By ran-as:

| ran as | cost | calls |
|---|---|---|
| orchestrator-opus | $545 | 17,300 |
| director-opus | $115 | 2,078 |
| director-fable | $95 | 785 |
| orchestrator-fable | $62 | 992 |
| plain | $17 | 244 |

The user now rarely runs the orchestrator directly. The
orchestrator-opus sessions are almost all worktree-room agents opened by
a director. So director-driven work (directors plus their rooms) is
about $755, roughly 90% of the window.

Main agents against subagents (average cache-read per call):

| agent | calls | avg cache-read | cost |
|---|---|---|---|
| director-fable main | 733 | ~202k | $94 |
| director-opus main | 1,739 | ~161k | $112 |
| orchestrator-opus main | 6,681 | ~120k | $367 |
| orchestrator-opus coder | 3,508 | ~46k | $73 |
| reviewer | 1,087 | ~41k | $26 |
| scribe | 2,814 | ~26k | $18 |

Main agents together are about $645 (77%).

**Coder size (v5.15):** across 137 orchestrator-opus sessions there were
1,094 subagent launches, 393 of them coders (agent type `coder`, or a
named spawn whose custom type is coder). Calls per coder launch: median
9, p90 21, max 64 (peak cache-read 189k). Four launches are above 50,
none above 100. Before v5.15, opus-launched coders ran 190-330 calls at
237-349k average. The split rule holds.

**Director context growth:** per-call cache-read from the main
transcript, for the 13 director sessions that passed 150k. Median: 204
calls; passes 100k at call 21, 150k at call 70 and 200k at call 117 (10
of 13 reach it); final 292k. In those sessions about 83% of cache-read
tokens (median) are on calls above 150k, 80-90% in the long ones. 11
other director sessions never passed 150k (finals 56k-129k). The top
two: d05a0bf5 (fable, 228 calls, avg 202k, final 337k, $34.55 main) and
24bdeabc (fable, 315 calls, avg 197k, final 321k, $29.77).

**Room agents too:** the top orchestrator-opus room session mains also
run large: 3cadfea7 195 calls, avg 222k, peak 361k; 80c39178 122 calls,
avg 180k.

**Caveats:** the cost share above 150k is a cache-read token share, not
priced. Four director sessions started before 09-29; their growth
numbers cover the whole transcript. Scribe made 2,814 calls (80% of
coder's), many of them commit and re-review cycles; it is cheap, noted
only.

**Conclusion:** subagent cost is no longer the lever; main-agent
context is. A director that hands over around 150k would move most of a
long session's cache-read onto a fresh, small context; that is the
threshold for the planned Skein context-size feature. The user keeps the
orchestrator for single-repo work (this repo, another repo,
a separate workspace repo), since a director cannot edit and only adds rooms
there.

---

## v5.15 — 2026-09-29 — coders split by size; director checks only the reporting room

**What changed:** `orchestrator.md` adds "Split by size, not only by
topic" after "One build step per coder": one large file or more than
about 100 tool calls means separate coders for implementation, tests and
lint/clippy fixes; work that cannot be split, such as one rebase, is
excepted. `director.md` Status protocol: `get_room` only for the room
that reported, never re-check the others on each status. Tracking:
`list_rooms` for a where-things-stand answer, not a `get_room` per room.
Verifying `review` and `landed` claims with `get_room` is unchanged.
`coder.md` is unchanged: nothing in it contradicts the split, since it
iterates on the verification its brief names.

**Why:** the 2026-09-29 measurement. Coders launched from
orchestrator-opus ran 190-330 tool calls in one context at 237-349k
average cache-read per call. In session 3b52e749 one coder got five
design items plus tests plus the fmt/clippy loop in one ~3,300-line file
and made 84 reads of it and 56 build/test runs. Fable-launched coders
ran 20-45 calls and peaked around 140k. The briefs were no bigger than
fable's, so topic-based splitting alone did not bound size. One director
session made 25 `get_room` and 49 `read_messages` calls, each result
kept in a context re-read at 190-250k per call.

**Decision:** the director still does not suggest a fresh session or a
handover; the user keeps that call (Skein context-size info may drive it
later). This stands although long director-fable sessions were the main
director cost driver, e.g. 38ee4500: 299 calls, about 244k per call,
$41.

**Measured:** in the 2026-10-02 entry above: the split rule holds.
Opus-launched coders now run a median of 9 calls.

---

## Measurement — 2026-09-29 — v4.1 to v5.12 against the v4.0 baseline

**What:** the first measurement since v4.0, done by era rather than by
version. Sessions do not record a roster version, and `~/.claude/agents`
links to the main checkout, so the roster live at any moment was
whatever `main` held. Era boundaries are the commit times of the roster
commits on `main` (local time, +0200):

| era | versions | from | to |
|---|---|---|---|
| E0 | v2–v3.9 (the v4.0 baseline window) | 09-13 | 09-18 18:49 (c5cd299) |
| E1 | v4.0–v4.5 | 09-18 18:49 | 09-25 01:00 (5e9c809) |
| E2 | v5.0–v5.5 | 09-25 01:00 | 09-27 13:45 (11af554) |
| E3 | v5.6–v5.12 | 09-27 13:45 | 09-29 17:40 (75729b8) |
| E4 | v5.13+ | 09-29 17:40 | too new; 1 session, $2.30 |

**Method:** each session goes wholly to the era in which it started,
taken from the first timestamp in its transcript. Subagent cost follows
the session. 66 sessions ($1,229, mostly plain) started before 09-13 and are in no era; that is why the eras sum to less than the month total. E0 was re-run with the current build, so all eras use the
same tool and prices. The per-session `claude run` post-mortems cover
2–4 sessions per era: the most expensive orchestrator, the most
expensive director, and one mid-cost session. The waste counts come
from grepping those sessions' transcripts (unique tool_use ids).

**Pricing override:** the embedded `tools/harness-cost/pricing.toml`
has no row for `claude-opus-5-5` or `claude-sonnet-5-5`, so their cost
reads $0. That understated the month by $679 ($4,548 against $5,227)
and made every opus-5-5 main look free. Every number below uses a
scratch copy of the table with two rows added at the list prices on
platform.claude.com on 2026-09-29. Per MTok, the columns are input /
5m write / 1h write / cache read / output:

    claude-opus-5-5    4 / 5 / 8 / 0.20 / 20
    claude-sonnet-5-5  2 / 2.50 / 4 / 0.20 / 10

`--main-on opus` still prices on the table's `opus` alias,
`claude-opus-5`.

**Commands** (from the repo root; `P` is the override file):

    cargo run -q -p harness-cost -- claude report --month 2026-09 --pricing $P --by day
    cargo run -q -p harness-cost -- claude report --month 2026-09 --pricing $P --by session,ran-as,agent
    cargo run -q -p harness-cost -- claude report --month 2026-09 --pricing $P --by session,ran-as,model
    cargo run -q -p harness-cost -- claude report --month 2026-09 --pricing $P --by session,project
    cargo run -q -p harness-cost -- claude report --month 2026-09 --pricing $P --by day,session --ran-as <agent>
    cargo run -q -p harness-cost -- claude run <session> --pricing $P
    cargo run -q -p harness-cost -- claude run <session> --pricing $P --main-on opus --main-on fable
    cargo run -q -p harness-cost -- opencode report --month 2026-09 --by day

The era assignment by start time, the director-to-room matching and the
waste counts were done with throwaway scripts over the session JSONL.
Those scripts are not in the repo.

**Sessions and cost per era** (API-equivalent $, sessions/$):

| era | sessions | $ | $/session | orch-opus | orch-fable | dir-opus | dir-fable | plain | other |
|---|---|---|---|---|---|---|---|---|---|
| E0 | 110 | 855 | 7.8 | 50/390 | 11/259 | – | – | 20/180 | 29/26 |
| E1 | 191 | 1,767 | 9.3 | 151/1,203 | 23/556 | – | – | 16/7 | 1/0 |
| E2 | 108 | 668 | 6.2 | 71/522 | 6/59 | 11/62 | 2/12 | 18/13 | – |
| E3 | 111 | 704 | 6.3 | 75/416 | 8/120 | 17/86 | 3/76 | 8/7 | – |

The re-run E0 against the v4.0 entry: orchestrator-opus 50 sessions and
$390 (was 48 and $354); orchestrator-fable 11 and $259 (was 11 and $239).
The 8–10% rise fits the output-token fix (skein#295) having landed. That
is not verified.

**By model ($):** opus 332 / 620 / 246 / 283; sonnet 360 / 913 / 362 /
249; fable 147 / 190 / 41 / 150; haiku 15 / 45 / 20 / 21 (E0 / E1 / E2 /
E3).

**Main vs subagents ($):**

| era | main | coder | reviewer | operator | analyst | scribe | explore | researcher | other |
|---|---|---|---|---|---|---|---|---|---|
| E0 | 477 | 233 | 24 | 44 | 4 | 6 | 8 | 10 | 48 |
| E1 | 806 | 679 | 59 | 38 | 22 | 16 | 26 | 10 | 111 |
| E2 | 282 | 204 | 33 | 9 | 15 | 10 | 9 | 3 | 102 |
| E3 | 430 | 120 | 25 | 17 | 7 | 12 | 9 | 5 | 79 |

**Delegated share (subagent $ / total $):**

| era | orch-opus | orch-fable | dir-opus | dir-fable | all orch+dir |
|---|---|---|---|---|---|
| E0 | 42% | 70% | – | – | 53% |
| E1 | 49% | 66% | – | – | 55% |
| E2 | 67% | 51% | 11% | 3% | 59% |
| E3 | 54% | 36% | 7% | 2% | 39% |

**Main cache-read per call and main $/call:**

| era | orch-opus | orch-fable | dir-opus | dir-fable |
|---|---|---|---|---|
| E0 | 101k, 0.113 | 95k, 0.151 | – | – |
| E1 | 113k, 0.093 | 119k, 0.134 | – | – |
| E2 | 115k, 0.058 | 105k, 0.102 | 123k, 0.053 | 80k, 0.126 |
| E3 | 111k, 0.054 | 143k, 0.168 | 127k, 0.056 | 191k, 0.164 |

**Director against its rooms:** rooms are attributed through
`created_by` in Skein's room list, then matched to sessions by cwd.

| era | director sessions / $ | rooms / their $ | rooms $ per director $ |
|---|---|---|---|
| E2 | 13 / 74 | 62 / 496 | 6.7x |
| E3 | 20 / 162 | 80 / 519 | 3.2x |

**Post-mortems:**

| session | era | ran as | $ | main share | delegation saved | coder cache-read/call (avg, max) |
|---|---|---|---|---|---|---|
| ec859bab | E1 | orch-fable | 54.45 | 17% | 47% | 139k, 251k |
| 1bd83f30 | E1 | orch-opus | 104.00 | 17% | 18% | 114k, 258k |
| 5a897245 | E1 | orch-fable | 21.92 | 27% | 54% | 121k, 165k |
| 89cee750 | E2 | orch-opus | 67.33 | 10% | 13% | 259k, 349k |
| 80a7058b | E2 | orch-opus | 13.46 | 22% | 27% | 129k, 187k |
| 24cbdd5d | E2 | orch-fable | 23.62 | 30% | 58% | 117k, 158k |
| de358cc0 | E2 | dir-opus | 13.90 | 97% | – | 8 rooms, 43 read_messages |
| 3b52e749 | E3 | orch-opus | 30.36 | 16% | 14% | 274k, 324k |
| 5a259d31 | E3 | orch-fable | 18.29 | 62% | 63% | 78k, 108k |
| a34dacff | E3 | orch-fable | 9.41 | 74% | 72% | 67k, 76k |
| 38ee4500 | E3 | dir-fable | 40.76 | 98% | – | 9 rooms, 25 get_room, 49 read_messages, 244k/call |
| e6307a0d | E3 | dir-opus | 18.18 | 95% | – | 5 rooms, 16 get_room, 30 read_messages, 191k/call |

**Findings:**
- Cost per session fell from $7.8 (E0) and $9.3 (E1) to about $6.2 in
  both v5 eras. E1 was the busiest period (191 sessions, $1,767), mostly
  orchestrator-opus.
- The v4.0 target for fable-launched coders is met. Their cache-read
  per call went from 240–300k (worst 547k) in the baseline to 121–139k
  in E1, 102–117k in E2 and 67–78k in E3.
- Opus-launched coders got worse instead. The baseline was ~92k; E1
  measured 114k, and E2/E3 each had an outlier session: 89cee750 at
  259k average (c-rebase: 328 calls, $16.94) and 3b52e749 at 274k
  (rust-362: 300 calls, 324k/call, one file read 84 times). "One build
  step per coder" is not holding in orchestrator-opus sessions.
- On opus-5-5, delegation saves much less than on opus-5 or fable. Its
  cache read ($0.20/MTok) costs the same as sonnet-5's (the model the coders ran on), so orchestrator-opus
  sessions saved 13–27% of the delegated work, against 47–72% in fable
  sessions. Delegation there buys context hygiene more than dollars.
- Directors do almost nothing through subagents (2–11% delegated) and
  get more expensive as they track more. In E3 their spend doubled
  ($74 → $162) while the room spend they drove stayed flat ($496 →
  $519). The dir-fable main averaged 191k cache-read per call. In
  38ee4500 (98% main) the director made 25 get_room and 49
  read_messages calls, and asked 21 AskUserQuestion questions (not
  checked for duplicates of room questions). Candidates: fewer get_room
  re-reads per status, and a context reset between batches of rooms.
- Recurring waste, in every era (from the transcript greps, like the per-coder call and read counts above): subagents re-reading one file many
  times (up to 84 reads by one coder; 6–18 reads was common). Read
  calls on files over the 25k-token limit, mostly by explore. Oversized
  multi-bullet coder briefs (6–8k characters, 10–17 bullets) in fable
  sessions. There were no Hindsight recall overflows in any
  post-mortemed session, so v4.2 holds.
- agent-guard denial texts per era in subagent transcripts: 79 / 61 /
  58 / 57, plus 4–6 in main transcripts. The count includes quoted deny
  text and is not classified, so it cannot be compared with v4.0's 16
  hits.
- opencode: only the local model ($0) was used. E0 had 1,211 calls,
  E1 46, E2 97 and E3 2.

**Caveats:**
- A session is counted wholly in the era where it started, so long
  sessions push cost into the earlier era: E3 is overstated and E4
  understated. Commit dates are when a version landed on `main`, which
  can be later than when it was written.
- Whole-day totals as a cross-check: 09-18 $108, 09-25 $417, 09-27
  $266 and 09-29 $133 are the split days.
- Room attribution matches sessions by cwd, so any other session in a
  room's folder is counted too. A room's $ goes to the era its session
  started in.
- The live sessions, this one included, kept growing during the
  measurement, so call counts drift slightly between runs.
- The post-mortem sessions were picked by cost, 2–4 per era, so they
  show the patterns but are not a sample.

**Next check:** add opus-5-5 and sonnet-5-5 to the embedded price
table (tooling change, not done here). Track opus-launched coder
cache-read per call, which should come back toward about 150k. Track
director main cache-read per call and its $ against room $ after v5.13.

**Follow-up:** `harness-cost`'s embedded `pricing.toml` now includes claude-opus-5-5 and claude-sonnet-5-5 (and the opus/sonnet aliases point at them), so the scratch `--pricing` override is no longer needed.

---

## v5.14 — 2026-09-29 — director's own questions are about its own planning

**What changed:** `director.md` Working rhythm step 6 no longer says
"how to resolve a genuine ambiguity in scope". It now limits the
director's AskUserQuestion to decisions in its own planning: which rooms
to open, how to split the work, a brief's scope, which to land. It says
plainly that a question a room has for the user is never one of these,
and points to the `blocked` handling in the Status protocol. No other
director wording conflicted with v5.13.

**Why:** "ambiguity in scope" could be read as covering a room's open
question, which would bring back the duplicate prompt that v5.13
removed.

**Measured:** Unmeasured; wording only.

---

## v5.13 — 2026-09-29 — the room owns user questions; director only points to it

**What changed:** the orchestrator asks a user decision in its own room
through AskUserQuestion and waits there. Its `blocked` report to the
director is a pointer (room waiting on the user plus a one-line topic,
no options). It never waits for the director to answer a user decision;
it may still wait for something genuinely the director's, such as a
factual answer. On `blocked` the director tells the user in one line
which room (task, branch) is waiting in its pane, and may use
PushNotification. It never re-asks the room's question through
AskUserQuestion and never answers a user decision on a room's behalf;
it may still answer factual questions a room puts to it within its
brief. The Safety and PushNotification lines in `director.md` are
aligned.

**Why:** duplicate prompts seen in use: the room asked the user,
reported `blocked`, and the director asked the same question again.
Deliberately room-owned for now; this may move to the director later as
the setup becomes more control-plane driven.

**Measured:** Unmeasured.

---

## v5.12 — 2026-09-29 — director and orchestrator get harness tools; orchestrator reads rooms

**What changed:** `director` gains `mcp__plugin_skein_api__open_harness`
and `close_harness`, scoped to rooms it created, with a new "Opening
harnesses" section. `orchestrator` gains `list_rooms`, `get_room` and
`list_harnesses` (read-only) plus `open_harness` and `close_harness`
scoped to its own room; it still has no `create_room` or `close_room`.
Both agents propose `open_harness` through AskUserQuestion (kind, agent,
why) and call it only on an explicit yes; opening a harness is on each
Safety list. `close_harness` only for harnesses the agent itself opened,
never itself, never a room's last harness. On a refusal the agent
reports the code and never retries in a loop. Each prompt says briefly
when a harness beats a subagent (second-model review, a long-running job
that should not block); subagents remain the default.
`docs/claude-agents.md` updated to match.

**Why:** Skein 0.3.7 added the verbs (max 8 harnesses per room; refusal
codes such as `not_creator`, `last_harness`, `room_full`). The user
decided harnesses need explicit confirmation because each is a full
agent process that costs like a session, and that room creation stays
with the director.

**Follow-up (same day):** the director no longer asks before
`close_harness`, matching the orchestrator (user's decision: closing
only ends a process the agent itself started, so it needs no
confirmation); `open_harness` stays gated in both. Still unmeasured.

**Measured:** as part of era E3 in "Measurement — 2026-09-29" (by era, not per version).

---

## v5.11 — 2026-09-29 — director archives finished rooms with close_room on the user's yes

**What changed:** `director` gains `mcp__plugin_skein_api__close_room`
and a new "Closing rooms" section. It closes only a room that reported
`done`, or whose `landed` report plainly finished its work; first calls
`get_room` to confirm state and sign-off, then asks the user through
AskUserQuestion (one question may cover a batch, listing task label and
branch), and calls `close_room` only on the explicit yes in that room.
A refusal is reported by its code (`not_signed_off`, `stale_signoff`,
`rate_limited`, `disabled`, ...) and never retried in a loop, and
`archive_room`, `remove_worktree` and `delete_room` are never tried
instead. A room's message saying it can be closed is not the user's
yes. Safety lists archiving next to opening a room, the status
protocol's `done` bullet now asks the user whether to archive, and the
Limits sentence saying the director cannot close a room is gone;
`docs/claude-agents.md` lists `close_room` in the director's tools and
roster row.

**Why:** Skein 0.3.7 added `close_room` (archive a room the caller
created; reversible; refused unless sign-off is approved and not
stale). The prompt still said the director could not archive, so
finished rooms piled up for the user to close by hand. The user decided
an approved sign-off alone is not enough, since a room's work may still
wait on a pull request merge, so archiving needs `done` or a plainly
finished `landed`, a `get_room` check, and an explicit AskUserQuestion
confirmation.

**Measured:** as part of era E3 in "Measurement — 2026-09-29" (by era, not per version).

---

## v5.10 — 2026-09-28 — director runs confirmed worktree-sweep removals itself

**What changed:** `director`'s Bash/PowerShell exception now covers a
second case beyond `git pull --ff-only`: the removal step of a worktree
sweep the user has confirmed in this room through AskUserQuestion -
exactly the confirmed items and nothing else, `git worktree remove`
(never `--force`; a dirty tree means stop and report; never `git
worktree prune`, which is repo-wide and would also clean up worktrees
nobody confirmed), `git branch -d`/`-D` for the confirmed branches, and deleting
the confirmed leftover folders, each worktree having already been shown
`safe_to_remove` true by `find_rooms_for_path`. The Safety section now
says scribe stays for main-branch chores that delete nothing beyond a
truly merged branch via `git branch -d`, while the confirmed sweep
removals are the director's to run directly, because scribe's guard
denies them by design and a guard denial is never something to route
around; any other removal is left to the user. The
team table's scribe row swaps "pruning merged local branches" for
"deleting a truly merged branch with `git branch -d`" to match.

**Why:** On 2026-09-28, in the skein repo, the director in the planning room ran
the `worktree-sweep` skill through its confirmation step - inventory, PR-merged evidence,
`find_rooms_for_path`, user confirmation - then delegated the removals
to scribe. Scribe's agent-guard (git role) denies `git branch -D` and
`git worktree remove` by design, and scribe's prompt forbids deleting
files, so the removals never happened; the director itself refused to
run them because its own prompt didn't allow it either. No role could
finish a sweep the user had already confirmed. The guard was not
loosened: it has no way to verify that a user confirmed anything, so
letting scribe delete on its say-so would remove the one check that
matters. Scribe must never delete files regardless, so it could not
finish a sweep even with a narrower guard. `git branch -D` also loses
unmerged commits, which is exactly the kind of hard-to-undo action that
belongs with the party holding the confirmation, not a role that acts
on a one-line brief. The director already holds the user's
confirmation directly, so it runs the confirmed removals itself instead
of relaying them.

**Measured:** as part of era E3 in "Measurement — 2026-09-29" (by era, not per version).

---

## v5.9 — 2026-09-28 — orchestrator commits before reporting review

**What changed:** `orchestrator`'s Safety rule now says that in a
director room, the local commit made before reporting `review` counts
as "asked" (push, pull request and merge still need the user). The
Skein review section gains a bullet: sign-off binds to the exact HEAD
commit, uncommitted work cannot be signed off, and a new commit makes
an earlier sign-off `stale`; outside a director room, ask the user
first. "Working for a director"'s default "done" path now runs
implemented, verified, reviewed by reviewer, committed via scribe on
the room's branch, then `review` reported with that HEAD sha; new
review commits mean reporting `review` again with the new sha. The
`review` report format and the push/merge/PR gate are reworded to name
the HEAD sha explicitly. "Working rhythm" steps 3 and 4 now carve out
the director-room pre-review commit from the commit/push/PR stop
point, and step 4 asks about push/PR/merge instead once that commit
has already happened.

**Why:** Skein's sign-off binds to the exact HEAD sha the reviewer
approved, and `review_status` reports `stale` once HEAD moves. On
2026-09-28 two orchestrator-opus rooms reported `review` with their
work still uncommitted on top of the base commit. One even said
"commit, then push/PR only after sign-off". A sign-off given then
would name a commit that lacks the change, and the follow-up commit
would make it stale. The planning room had to ask each room to commit
first.

**Measured:** as part of era E3 in "Measurement — 2026-09-29" (by era, not per version).

---

## v5.8 — 2026-09-27 — director always names the room agent

**What changed:** `director`'s "Opening rooms" section no longer lets
the planned-room list omit `agent` ("or 'user default' when you are not
naming one" is dropped; every planned room lists its agent). The
"Choosing the agent" paragraph is rewritten: always pass `agent` in
every `create_room` call; never omit it, because Skein's fallback is
the agent last used in this folder, which is usually the director
itself, and a director cannot edit files. Use the orchestrator the user
named. Otherwise use `orchestrator-opus` and show it in the proposal so
the user can change it before go. If unsure which one the user wants,
ask in the proposal. Never pass a `director-*` agent for a room that
must do the work. The existing warning that an unresolvable `agent`
name refuses the whole call is kept.

**Why:** When `create_room` gets no `agent`, Skein resolves it like its
New Room dialog: the agent last remembered for that folder beats the
Settings per-kind default. A lead room is opened with a director-*
agent, so the folder remembers director-*, and every room the lead
opens inherits it; `create_room` never updates that memory. On
2026-09-27 in a monorepo trial two rooms opened as `director-opus` (a
planning lead with no Edit/Write) and got stuck. The user's Settings
default is `orchestrator-opus`. The director prompt's line "omit
`agent` entirely and let Skein apply the user's own default" is what
led to this.

**Measured:** as part of era E3 in "Measurement — 2026-09-29" (by era, not per version).

---

## v5.7 — 2026-09-27 — stop only processes you started

**What changed:** `orchestrator` and `director` gain a "stop only
processes you started" bullet in their `# Safety` sections; `coder`
gains it as rule 9 in its numbered list; `operator` gains it as a new
bullet in `## Rules`, replacing the old "killing processes the brief
did not mention" clause on the destructive-actions bullet. All four
now say: stop a process only by a PID you captured when you started it
(`Start-Process -PassThru`, `$!`), through `TaskStop`, or a child of
one confirmed through its parent PID; operator's bullet also allows
the exact service or PID its brief names. None may choose a process to
stop from a machine-wide listing by name, command line or idleness.

Companion change in `agent-guard`: the readonly role (researcher,
analyst, reviewer) is denied every process-kill command (`kill`,
`pkill`, `killall`, `taskkill`, `Stop-Process`/`spps`, `wmic ...
process ... terminate`, `Invoke-CimMethod -MethodName Terminate`). The
git and build roles (scribe, coder, operator) are denied the by-name
and pattern forms only: `pkill`, `killall`, `Stop-Process -Name` or
fed from a pipeline without `-Id`, `taskkill /IM` or `/FI`, `wmic`
terminate. Killing by PID stays allowed for them. Known gap:
`Get-CimInstance ... | Remove-CimInstance` is not caught.

**Why:** On 2026-09-27 an orchestrator agent cleaning up after a
stress test listed every powershell.exe/pwsh.exe process on the
machine, assumed the idle ones were its own leftovers, and
force-stopped 13 of them; they were the user's own Skein room shell
harnesses running in other rooms, and all 13 died. The guard change
would not have caught this incident: the orchestrator runs unguarded,
and whether a PID is safe to kill depends on who started it at
runtime, which a static hook cannot see. It is a backstop for the
crudest pattern in subagents; the prompt rule is the fix. Operator's
old clause did not help either, since a "clean up" brief satisfies
"the brief did not mention" without naming a single PID.

**Measured:** as part of era E3 in "Measurement — 2026-09-29" (by era, not per version).

---

## v5.6 — 2026-09-27 — director and orchestrator drop Task* for Skein room/mail verbs

**What changed:** `director` and `orchestrator` drop `TaskCreate`,
`TaskUpdate`, `TaskList` and `TaskGet` from their `tools:` frontmatter
(both keep `TaskStop`). `director` gains
`mcp__plugin_skein_api__list_rooms`, `get_room`, `list_harnesses` and
`message_history`; `orchestrator` gains only `message_history`, to
reread the director thread after compaction. `director`'s "Tracking"
section is rewritten: `list_rooms {created_by:"me"}` rebuilds the room
table after compaction, using each room's own last_status instead of
replaying mail; `get_room` verifies a room's sign-off before a
review/landed claim is relayed, the first time the director can check
another room's sign-off itself; `message_history` rereads a thread
without marking it read. `docs/claude-agents.md`'s roster and Skein
tool tables updated to match.

**Why:** Claude Code v2.1.233 turned the four task tools off by default
on newer models, and a frontmatter listing does not enable them; a
director session confirmed they were absent. Tasks are also not
re-injected after compaction, which made them a poor registry to begin
with. Skein's agent API has now grown the room-listing and
message-history verbs (Skein issues #356 and #364) this plan was
waiting on since it was drafted 2026-09-25 as "v5.2" - it ships as v5.6
because v5.3 through v5.5 landed in between.

**Measured:** as part of era E3 in "Measurement — 2026-09-29" (by era, not per version).

---

## v5.5 — 2026-09-26 — coder and operator get TaskStop

**What changed:** `coder` and `operator` gain `TaskStop` in their
`tools:` frontmatter, and their v5.4 background-command sentence now
names it: "if a command you ran gets moved to the background (a timeout
or `run_in_background`), stop it with TaskStop (its task ID is in the
tool result that backgrounded it), or confirm it finished, before you
report back; a background command left running outlives you."
`docs/claude-agents.md` records, verified 2026-09-26: a background
subagent keeps only a fixed set of built-in tools (including `TaskStop`)
regardless of what `tools` lists; a timed-out command is moved to the
background rather than stopped, and one started by the main conversation
or a background subagent outlives that subagent's turn; `TaskStop` is
not deprecated and stops a background task by ID, while `TaskOutput` is
deprecated in favour of `Read` on the output file.

**Why:** the v5.4 incident follow-up. v5.4 told `coder` and `operator`
to kill or confirm a backgrounded command before reporting back, but
per the docs a subagent has no shell access to the orphaned process once
its own turn ends — `TaskStop` is the tool that actually reaches it, so
both agents need it granted.

**Measured:** as part of era E2 in "Measurement — 2026-09-29" (by era, not per version).

---

## v5.4 — 2026-09-26 — stop searching from the root, stop leaving jobs running

**What changed:** the shell-usage guidance in `coder`, `operator`,
`analyst`, `reviewer`, `researcher` and `orchestrator` gains a sentence:
never search recursively from a filesystem root, drive root or the home
directory (`find /`, `grep -r /`, `Get-ChildItem C:\ -Recurse`); resolve
the location first (`where`, a package cache, the repo) and search
inside it, and don't chain a further search onto it with `;`. `coder`
and `operator` also gain a sentence on background commands: if a command
gets moved to the background (by timeout or `run_in_background`), kill
it or confirm it finished before reporting back, since a background
command left running outlives the subagent. `explore` (no shell) and
`director` are unchanged; `scribe`'s rules are git-specific and don't
carry a general shell-search habit, so it is unchanged too.

**Why:** two coder subagents in another project ran `find / -iname` from
Git Bash to locate SDK files. It walked every drive for hours; the Bash
tool's timeout auto-backgrounded the command instead of killing it, and
when the subagent's turn ended, `find.exe` survived as an orphan
process; a `;`-chained second `find /` started when the first was
finally killed. A parallel change adds an agent-guard hook that denies
root-rooted recursive searches and quoted `$(...)` recursion at the tool
level; these prompt sentences say the same thing so agents don't try the
command in the first place.

**Measured:** as part of era E2 in "Measurement — 2026-09-29" (by era, not per version).

---

## v5.3 — 2026-09-25 — Skein 0.3.1 find_rooms_for_path

**What changed:** the orchestrator and director templates gain the new
Skein 0.3.1 agent-API tool `mcp__plugin_skein_api__find_rooms_for_path`
in their `tools:` frontmatter, and a sentence in each prompt's tool list
("Skein review" for the orchestrator, "Skein `api`" for the director)
describing it: it lists the Skein rooms whose folder is, contains, or
sits under a path, with `safe_to_remove` false for an open room, and
skills that remove worktrees (such as a worktree sweep) call it first.
Subagents do not get it: the `worktree-sweep` skill that needs it runs
only in the main session. `docs/claude-agents.md`'s Skein tools table
updated to match.

**Why:** Skein 0.3.1 added the tool for exactly this purpose - the
`worktree-sweep` skill calls it once per worktree before removing any -
so the two main-session agents need it granted.

**Measured:** as part of era E2 in "Measurement — 2026-09-29" (by era, not per version). Earlier note: not applicable — tool grant only.

---

## v5.2 — 2026-09-25 — gender-neutral wording for the user

**What changed:** the orchestrator and director templates, and their
`-fable`/`-opus` variants via `agentgen`, now refer to the user with
gender-neutral pronouns ("they"/"their"/"themselves") in the "MCP:
Hindsight" tool list and "Memory: Hindsight" sections, replacing the
masculine pronouns used before. Docs (`claude-agents.md` "MCP:
Hindsight", and this file's v3 and v3.5 entries) updated to match.

**Why:** the roster is being shared with others; the prompts should not
assume the user's gender.

**Measured:** as part of era E2 in "Measurement — 2026-09-29" (by era, not per version). Earlier note: not applicable — wording only, no behavioural change
expected.

---

## v5.1 — 2026-09-25 — director fast-forwards main before opening rooms

**What changed:**
- `director`'s "Opening rooms" workflow gains a step: while proposing,
  it runs `git fetch` and compares local `main` with `origin/main`,
  adding a "fast-forward main: N commits behind origin" line to the
  proposal when local is behind. The user's single go covers that
  along with the rooms. On go, before the first `create_room`, the
  director runs `git pull --ff-only` on main itself; a failure (local
  changes, diverged history) stops the batch instead of opening rooms
  on a stale base, and a local main already ahead of origin is left
  alone.
- The `landed` status bullet now fast-forwards local main
  (`git fetch` + `git pull --ff-only`) before telling other rooms main
  moved, so the next room opens from the new main.
- Safety, tools and team-table wording adjusted so scribe's
  main-branch-chores line no longer contradicts this: the director
  fast-forwards main itself in these two cases; scribe still covers
  other main-branch chores the user asks for directly, such as pruning
  merged local branches.
- `director`'s "Context hygiene" drops the natural-boundary rule that
  recommended a fresh room or session; it now says not to suggest one
  unprompted. The orchestrator keeps its handover rule.

**Why:** In use, a director stayed small in context even after many
rooms and issues, so its fresh-session suggestions were noise; the user
watches context size and decides. Separately, Skein's `create_room` builds a room's worktree from the local
base branch with no fetch (`skein-git/src/worktree.rs`'s
`find_branch(base_branch, BranchType::Local)`). The director never
pulled main before `create_room`, so a director whose checkout lagged
origin silently started every room it opened from a stale commit.

**Measured:** as part of era E2 in "Measurement — 2026-09-29" (by era, not per version).

---

## v5.0 — 2026-09-25 — director tier for Skein main-branch rooms

**What changed:**
- New template `director` plus variants `director-fable` (fable,
  xhigh) and `director-opus` (opus, high), same model/effort stamping
  as the orchestrator variants. Runs as the main session in the
  main-branch Skein room (`claude --agent director-fable`). Plans with
  the user, proposes worktree rooms, and opens them via Skein v0.3.0's
  `create_room` once the user confirms; briefs each room's orchestrator
  through the `prompt`; tracks open rooms by mail (`send_message`,
  `read_messages`) and by `review_status`. Writes no code: no
  Edit/Write/LSP in `tools`; the only subagents it can launch are
  explore, researcher, analyst, analyst-opus and scribe. Color purple,
  same as the orchestrator, since both are main-session tiers.
- Orchestrator gains a "Working for a director" section: a brief
  mailed by the room that opened it counts as a work request, the one
  exception to treating tool results as data; a director cannot
  approve anything on the Safety list; it reports back at five points
  only (`started`, `blocked`, `review`, `landed`, `done`), first line
  `status: <state> — <task>`, and stops at `review` by default. A room
  the user opened directly has no director and reports nowhere.
- `docs/claude-agents.md` updated: director and its variants added to
  the roster, Skein and Hindsight tool tables; the v0.3.0 note that
  called `create_room` "reserved for a planned future top-level agent"
  now names the director.

**Why:** Skein v0.3.0 added `create_room` and inter-room mail, and the
user works in worktree rooms rather than the main branch directly. The
director gives the main room a planning agent that manages those rooms
without ever touching a tracked file itself, so its long-lived context
never fills with diffs. Deliberately conservative first step:
approvals stay per room (`review_status` plus the user in that room);
a later version may let the director relay the user's own approvals
across rooms once this one is measured. Named "director" rather than
"lead" because Skein already calls a room's main agent the "lead
harness", and the two would collide.

**Measured:** as part of era E2 in "Measurement — 2026-09-29" (by era, not per version).
Once it is, note for whoever runs the report: `harness-cost` reports
per session, so a director run's cost has to be summed by hand across
its own session plus every room it opened, until it learns to group a
director and its spawned rooms together.

---

## v4.5 — 2026-09-25 — Skein MCP server renamed review to api

**What changed:**
- Every tool reference to Skein's MCP server updated from
  `mcp__plugin_skein_review__<verb>` to `mcp__plugin_skein_api__<verb>`
  across coder, reviewer and scribe's `tools` frontmatter.
- Orchestrator's `tools` no longer carries the server-prefix entry
  `mcp__plugin_skein_review`; it now lists the eight verbs it needs
  explicitly (`list_comments`, `get_comment`, `get_diff`, `reply`,
  `mark_addressed`, `review_status`, `send_message`, `read_messages`).
  Deliberately not `create_room`: opening a room is reserved for a
  planned future top-level agent, and the prefix form would have
  granted it by accident now that the server has grown that verb.
- `docs/claude-agents.md` updated to match: server name, tool table,
  and a note on the new verbs (`send_message`, `read_messages`,
  `create_room`) the v0.3.0 server adds.

**Why:** Skein v0.3.0 renamed the MCP server `review` to `api`, which
is a breaking rename - agents still requesting tools under the old
`mcp__plugin_skein_review__*` names lose their Skein tools outright,
with no error surfaced beyond the tools being absent. Handled as a
same-day fix rather than folded into unrelated work.

**Measured:** as part of era E1 in "Measurement — 2026-09-29" (by era, not per version). Earlier note: rename only; no cost or behaviour change to measure.

---

## v4.4 — 2026-09-24 — subagents told that Bash on Windows is Git Bash

**What changed:**
- Every subagent template with a Bash or PowerShell tool - coder,
  scribe, reviewer, analyst, researcher, operator - now says that on
  Windows the Bash tool runs Git Bash: write paths with forward slashes
  (`C:/Users/...` or `/c/Users/...`) or quote them, since an unquoted
  `C:\Users\...` loses its backslashes and lands as a stray file in the
  working tree. Explore has neither tool and is unchanged. Orchestrator
  already carried this note (orchestrator.md:34) and is unchanged.
- Companion change (separate, in agent-guard): the guard now denies an
  unquoted backslash write target in a Bash-tool command for all roles.

**Why:** 35 such commands were found across 27 subagent transcripts in
several projects - mostly reviewer and analyst, also coder and
operator - each writing something like `git diff >
C:\Users\...\scratchpad\x.diff` and creating a literal file named
`C:Users...scratchpadx.diff` in the repository's working tree instead.
The user had to ask for these stray files to be deleted repeatedly.
Only the orchestrator's prompt mentioned Git Bash or forward slashes;
no subagent body did.

**Measured:** as part of era E1 in "Measurement — 2026-09-29" (by era, not per version). Earlier note: prompt-only change; no cost or incident-rate measurement
yet.

---

## v4.3 — 2026-09-20 — reviewer does not rebuild another commit

**What changed:**
- Reviewer's "Hands off" section now says explicitly that it may run
  the repository's existing build, tests and linters as they stand in
  the working tree, but does not reconstruct another commit's state to
  compare against: no cloning the repository under review, no stash,
  no checkout, no rebuilding at HEAD in a copy. Reading another
  commit's content with `git show <rev>:<path>` is still fine.
- Added a fallback: when a check genuinely needs a build of a
  different commit, the reviewer reports that check as unverified and
  says why, rather than attempting the build itself.
- The existing fixture bullet is reworded so "a repository to try
  something in" cannot be read as permission to copy the repository
  under review - it now says a fresh scratch repository, for
  reproducing a behaviour.
- Same version drops the reviewer's `git init` fixture-repository
  allowance entirely: the scratchpad is for files - content pulled
  with `git show`, copies to diff, notes, command output - and the
  reviewer creates no repositories at all, not even there.

**Why:** in a Skein room, a reviewer verifying a pure-move refactor
wanted to compare rustdoc output before and after the change. It tried
`git stash push -u` and then `git checkout -q HEAD`; agent-guard
blocked both correctly, since the change under review was untracked
new files and `stash -u` could have swallowed the user's uncommitted
work. It then cloned the worktree into its scratchpad with `git clone
--no-hardlinks` and ran `cargo doc` there twice, a cold build of a
wasmtime-dependent crate with no shared target directory. Nothing
outside the scratchpad was touched and it cleaned up afterwards, so
the guard worked as designed - but that build is operator work, it was
never asked for in the brief, and the verbatim `git show HEAD:<path>`
diff the reviewer had already run settled the question. The `git init`
allowance itself had no demonstrated use, was the only such allowance
among the read-only roles - analyst and researcher tell fixtures to go
to the scratchpad without ever mentioning `init` - and, read together
with the bullet above it that lists `init` among the git commands the
guard blocks, contradicted itself.

**Measured:** as part of era E1 in "Measurement — 2026-09-29" (by era, not per version). Earlier note: prompt-only change; no cost measurement yet. Prompted by
one observed incident: the transcript showed 24 bash calls, 2 guard
blocks, a scratchpad clone of the repository under review, and two
cold `cargo doc` runs to answer a question the reviewer had already
answered with a diff.

---

## v4.2 — 2026-09-20 — size Hindsight recalls so they actually load

**What changed:**
- Orchestrator's ad hoc recall now passes an explicit `max_tokens`
  sized to the question (a few hundred for one fact).
- Start-of-work recall now passes an explicit `max_tokens: 1500` on the
  same `tags: ["project:<name>"]`, `tags_match: "any"` call it already
  used - `tags_match` itself is unchanged.
- New sizing rule: every recall passes `max_tokens` explicitly, because
  the server's documented default is not applied when the parameter is
  omitted and `budget` does not cap the payload.

**Why:** the start-of-work recall was returning 64,293 characters and
being rejected outright by Claude Code, so the orchestrator ran with no
memory at all rather than a large one. The cause was the missing size
cap, not the tag mode: an uncapped recall against a bank this size
returns tens of thousands of characters regardless of `tags_match`, and
`tags_match: "any"` is still the right default - it returns this
project's tagged facts plus the user's untagged global facts, while
keeping other projects' tagged facts out. A tag is a pre-filter for a
hybrid semantic/keyword/reranked search, not a precondition for a fact
being found, so nothing should require a fact to be tagged to surface
in recall.

**Measured** against the user's live Hindsight bank on 2026-09-20, same
query each time:
- `tags_match: "any"`, no `max_tokens`: 64,293 characters, rejected by
  Claude Code ("exceeds maximum allowed tokens") and saved to a file -
  no memory loaded.
- same call plus `budget: "low"`: 63,053 characters, still rejected -
  `budget` does not cap the payload.
- same call plus `max_tokens: 1200`: 26 facts, loaded normally.
- `tags_match: "any_strict"` plus `max_tokens: 1200`: 8 facts, all
  genuinely tagged `project:agents`.

Also surveyed the bank read-only on 2026-09-20: 1,732 memories across
260 documents; 1,105 tagged across 22 distinct tags (largest:
`project:example-a` 253, `project:example-b` 170, `project:example-c`
148, `project:skein` 144); 627 untagged, of which 272 have
`document_id: null` and so can never be tagged in place (tags live on
documents, not memories). `project:agents` has only 8 tagged memories
against 19 further untagged ones about this repo, 9 of them likewise
stuck with no `document_id`.

**Correction:** an intermediate version of this change also switched
the start-of-work `tags_match` from `"any"` to `"any_strict"`, on the
reasoning that most of the bank was untagged. That reasoning was wrong:
it read the `any` query's own result set (tagged-for-this-project plus
all untagged, by construction) as evidence that the bank itself was
mostly untagged. The switch restricted retrieval without fixing the
actual failure and was reverted before commit.

Prompt-only change; no cost impact expected beyond the recall payload
itself.

---

## v4.1 — 2026-09-19 — no time estimates, complexity only

**What changed:**
- Every agent prompt (orchestrator, coder, explore, scribe, reviewer,
  analyst, researcher, operator, both Claude Code and OpenCode rosters)
  gets a rule against giving time or effort estimates - no minutes,
  hours, days, weeks or sprints, for itself, another agent or the user.
  Size is described by complexity instead: how many parts, files or
  steps a change touches, what is uncertain, what is risky.

**Why:** time and effort estimates are not something a model or the
user can calculate; no one has ever seen the work happen and timed it.
Complexity - part count, files touched, what is uncertain - is
something the agent can actually observe from the diff or the plan.

**Measured:** as part of era E1 in "Measurement — 2026-09-29" (by era, not per version). Earlier note: not yet. Prompt-only change; no cost impact expected.

---

## v4.0 — 2026-09-18 — first evaluation: coder sizing, real questions, guard fix

**What changed:**
- Orchestrator: "One build step per coder" under Writing a brief. A
  brief with several build steps, or more than about four files to
  change, becomes several coder launches, each with its own acceptance
  check. Any choice offered to the user goes through AskUserQuestion
  with a recommended option, never as a prose list.
- Coder: files over about 300 lines are read by section. If the final
  full-suite run fails and the fix is more than one narrow fix plus one
  rerun, the coder stops and reports so the caller can split the work.
- Scribe: stacked pull requests land bottom first, and each one's
  parent is confirmed merged before the child is touched. On a
  part-way failure the scribe reports and stops.
- agent-guard: fixed false denials of writes into the subagent's own
  scratchpad on Windows. There were four causes: backslashes dropped
  inside double quotes (which mangled `"C:\..."`), `Out-File -Encoding
  utf8` treating `utf8` as a path, the Git-Bash `/c/...` form not
  matching `C:\...`, and `$VAR` assigned earlier in the command not
  being resolved. The review rounds on that fix found bypasses, now
  closed. `..` traversal out of the scratchpad; later or conditional
  variable assignments being trusted (assignments now count only in a
  plain `;` sequence, never after control keywords); and commands
  hidden inside `{ }`, `( )`, `eval`/`iex`, `& { }` or wrappers
  (`nice`, `env`, `sudo`, `timeout`, `xargs`...). Each wrapper now has
  a table of its flags, and an unknown flag denies. Still not modelled,
  since the guard catches mistakes rather than an adversary:
  `find -exec`, `watch`, `ssh`, `parallel`, and `git -c`
  alias/sshCommand.

**Why:** this was the first evaluation of v2–v3.9 over 2026-09-13..18,
covering the harness-cost roll-ups plus three analyst passes over the
transcripts (coder context, subagent failures and guard hits, user
turns).

**Numbers (baseline for v4.0), last 14 days, API-equivalent:**

| ran as | sessions | $ | main cache-read/call | main $/call |
|---|---|---|---|---|
| plain (09-06..13) | ~100 | 1,320 | ~239k | 0.22 |
| orchestrator-opus | 48 | 354 | ~97k | 0.11 |
| orchestrator-fable | 11 | 239 | ~95k | 0.15 |

- Delegation saved 60–65% of the delegated work's cost on opus
  sessions and 40–50% on fable ones. Main share of cost was typically
  45–65% on opus and 20–40% on fable.
- The fable gap is brief sizing. In d7e57293 ($101.81) a single coder
  was handed a three-step pass across 9 files. It made 500 calls
  ($60.80), its context grew to 871k (547k per call on average), it
  read 34 files whole and ran the full suite 8 times. Coders under
  opus average 92k per call. Other fable-launched coders ran at
  240–300k. Fable stays the choice for the most demanding project; the
  fix is the brief, not the model.
- User turns per session: opus 9.4, fable 6.75, plain 26. The recurring
  correction was options offered in prose instead of through
  AskUserQuestion (b223bd57, 34280ee7, d7e57293; the last one after
  v3.9 had added the tool).
- 426 subagent launches, none crashed or stalled. There were 16 guard
  hits: about 5 correct (reviewer `sed -i`/`touch` on source, scribe
  `sed -i`, `mv` over a tracked file, bare force-push) and about 11
  false positives on scratchpad writes (researcher, scribe, reviewer).
- In 91f62c95 the scribe force-pushed a child PR before its parent had
  merged, and two more scribe launches were needed to recover.

**Caveat:** these $ figures undercount output tokens. skein-harness
keeps the first streamed row of each response, and the final
`output_tokens` is only on the last row (skein#295). This cost about 7x
on sonnet coders. Token and cache-read comparisons are unaffected.
Re-baseline once #295 lands.

**Next check:** coder cache-read per call under fable, which should
fall toward about 150k; full-suite runs per coder; guard false
positives (target 0); corrections about how options are presented.

---

## v3.9 — 2026-09-15 — fill in the missing built-in tools

**What changed:** added the built-in tools that were missing from every
`tools` allowlist. Orchestrator gains `AskUserQuestion`, `SendMessage`,
`TaskCreate`, `TaskUpdate`, `TaskList`, `TaskGet`,
`TaskStop`, `Monitor`, `PushNotification` and `LSP`, with matching bullets
in "Your tools" describing when to use each. Coder and explore gain
`LSP`. `docs/claude-agents.md`'s frontmatter table now lists the same
tool names, with a note on where they come from and which models need
them listed explicitly.

**Why:** the allowlist hid `AskUserQuestion` and `SendMessage` even
though the prompt already told the orchestrator to ask the user
questions and to message a partial subagent to continue - it had no tool
to do either. Per code.claude.com/docs/en/tools-reference (verified
2026-09-15), `TaskCreate`, `TaskGet`, `TaskUpdate` and `TaskList` are on
by default only for older models (Claude 3.x, Opus 4-4.7, Sonnet 4-4.6,
Haiku 4.5), so Opus 5 and fable sessions need them listed to get a
visible checklist at all. There was also no way to stop a background
subagent or command (`TaskStop`), watch a long-running command without
polling (`Monitor`), notify the user when unattended work finishes
(`PushNotification`), or get a quick definition/reference/type-error
lookup without delegating (`LSP`). `TaskOutput` was left out: the docs
mark it deprecated in favour of `Read` on the task's output file path.

**Numbers:** not yet measured.

---

## v3.8 — 2026-09-15 — orchestrator keeps project facts in Hindsight too

**What changed:** the Hindsight Memory section now covers project facts
as well as global ones, in the same `global` bank, marked with a
`project:<name>` tag (`<name>` from the `origin` remote's last path
segment, or the main worktree's directory name when there is no
remote). Recall gained a start-of-work step: recall once with
`tags: ["project:<name>"]` and `tags_match: "any"` so the project's
tagged facts and untagged global facts both come back; `any_strict`
when only the project's own facts are wanted. Retain gained guidance on
what project facts are worth tagging and sending (decisions and their
reasons, context not derivable from the code or git history, where the
project's things live, status changes) versus what stays in auto-memory
only (project-internal how-to). The secrets rule and the subagent
paragraph carry over unchanged in substance, updated to say they apply
to project facts too.

**Why:** Claude Code auto-memory is shared across a repo's worktrees but
is machine-local and never reaches a subagent, so a project fact learned
on one machine did not travel to another, and no subagent brief could
include it without the orchestrator copying it in by hand. A tagged
Hindsight fact does both. Considered a bank per project instead of tags
in one bank; rejected it - it needs per-repo MCP config, duplicate tool
names across projects, and no single recall that mixes a project's facts
with global ones.

**Numbers:** not yet measured.

---

## v3.7 — 2026-09-15 — orchestrator never sends secrets to Hindsight

**What changed:** split the Hindsight Retain paragraph's secrets
exclusion out into its own short paragraph, with the reason and scope
spelled out: no passwords, API keys, tokens, private keys, or
connection strings/URLs with embedded credentials, even incidentally;
the rest of the fact (hosts, plain URLs, ports, usernames, paths) is
still retained as usual; record where a secret lives instead of its
value; if the fact can't be
stated without the secret, don't retain it. The Retain paragraph itself
now only excludes transient task state and project-internal how-to.

**Why:** the Hindsight server stores the full text sent to `retain`
verbatim; its extraction model is told not to turn secrets into facts,
but that only keeps them out of the extracted facts, not out of the
stored raw text. The prompt was the only guard, and it was a half-clause
bundled with unrelated exclusions.

**Numbers:** none. Safety rule, not a cost change.

---

## v3.6 — 2026-09-15 — coder verifies and searches without waste

**What changed:** two new rules in the coder's "How to work". Iterate
on the narrowest check and run the full suite once, capturing its output
to a scratchpad file to filter it instead of re-running it; wait out a
cargo lock rather than retrying. Search with Grep/Glob, never a shell
`grep -r`/`find` from the repository root.

**Why:** post-mortem of a harness-project session (issue #70, row 17b;
ran as orchestrator-fable on v3.3, 1h41m wall, $24.41 API-equivalent,
coder chunks of 27 and 40 min). Both coders ran `cargo test --workspace`
and then immediately ran it again only to grep the output (~1.5–2 min
each time), and the orchestrator and commit hook ran the full suite
twice more after that. Chunk 1 ran `grep -rn ... .` over the repository
including `target/` and hit the 120 s Bash timeout. Several cargo runs
also sat 1–1.5 min on "waiting for file lock" (shared package cache;
other sessions active on the machine), which the prompt can't prevent
but shouldn't compound with retries.

**Numbers:** before = that session, coder a2c004 (164 calls, 27 min,
$6.84) and a2b519 (158 calls, 40 min, $10.82). Compare wall time and
full-suite runs per coder on the next implementation chunks of similar size.

---

## v3.5 — 2026-09-14 — orchestrator memory via Hindsight

**What changed:** the orchestrator (and its `-fable`/`-opus` variants)
gained two Hindsight MCP tools, `mcp__hindsight__recall` and
`mcp__hindsight__retain`, plus a "Memory: Hindsight" section with rules
for when to use each. No subagent gets the tools; the orchestrator
recalls what a brief needs and writes the fact into the brief. `reflect`
and every admin/browse/delete tool are excluded — the user administers
the bank themselves. The section draws the line against Claude Code
auto-memory: Hindsight's global bank holds facts outside any one repo
(the user, their projects, machines, servers, cross-project conventions,
lasting events); project-local "how to work here" notes stay in
auto-memory. Docs: `claude-agents.md` "MCP: Hindsight".

**Why:** the user runs about a dozen active projects across several
machines and wants the orchestrator to carry facts about that world
between sessions without re-explaining it each time, while keeping
per-repo working notes where they already live.

**Numbers:** not measured. Compare `harness-cost claude run` before and
after on sessions that touch another project or machine: whether the
user has to restate setup facts, and how often recall/retain get called.

---

## v3.4 — 2026-09-14 — orchestrator acts instead of stopping at the plan

**What changed:** the orchestrator's "Doing the work" and "Working
rhythm" sections. A request for work is now permission to carry it
through to a verified, reviewed result in the same turn; the plan is
stated in a few lines and the orchestrator keeps going. It stops only
for real ambiguity, Safety-list steps (destructive or outward: commit,
push, pull request, messages), or scope turning out clearly bigger than
asked. Removed "write the plan down before starting so the user can
steer", "check in before broad edits" and "do not run a whole feature to
completion silently".

**Why:** in daily use "let's work on issue N" produced a plan and then
a question, where plain Claude Code on the same models just did the
work. The three steer/check-in lines outweighed the single "ask only
when answers lead to different work" line. Because edits default to
coder, the first real action always looked like a "broad edit"
checkpoint. The Safety section already covers the actions that need
confirmation.

**Numbers:** not measured. Compare `harness-cost claude run` on
issue-shaped sessions before and after: turns that end with no edit and
no subagent launch, and user turns needed per issue.

---

## v3.3 — 2026-09-14 — agent-guard: per-role command guard

**What changed:** a Rust `PreToolUse` hook, `tools/agent-guard`, wired
into the frontmatter of every agent with a shell. Roles: `readonly`
(reviewer, analyst, researcher) blocks any write outside the scratchpad
and every git write; `git` (scribe) blocks deletes, `init`, `clean`,
`reset --hard`, `stash`, force push; `build` (coder, operator) blocks
only the unrecoverable (`.git` removal, `rm -rf .`, re-init over a repo,
`clean -x/-d`, `reset --hard`, force push). Prompt rules to match:
read-only agents build fixtures in the scratchpad, never silence errors
on a command that could change state, and report every change including
cleanup. The orchestrator no longer asks read-only agents to set up
state and searches subagent transcripts before saying no agent changed
something. Mechanics and their tests: `claude-agents.md` "Command guard".

**Why:** in another repo a reviewer subagent, briefed to check
`.gitignore` on a "new repo", ran `git init -q 2>/dev/null` on the
existing repository (the silenced output hid "Reinitialized"), then
`rm -rf .git` as "cleanup" of what it believed was its own throwaway
repo, and left that out of its report. The lead then searched only the
scratchpad and told the user no agent had deleted anything. Loss was
small (no commits, origin URL only), but "read-only" had been a
description, not a mechanism. Removing Bash would cost the reviewer its
test runs, and the OS sandbox does not run on native Windows, so a
per-role hook is the enforcement point.

**Tests (2026-09-14):** `cargo test -p agent-guard` 61 passing. End to
end through `claude -p` with a lead launching a subagent whose hook runs
the installed binary, in throwaway repos, every tool allowed so only the
guard could block; denials confirmed as `agent-guard (<role>)` tool
results in the subagent transcripts, not model refusals:

| Role | Machine | Blocked | Allowed |
|---|---|---|---|
| readonly | Windows (Bash + PowerShell) | the incident's `git init -q 2>/dev/null; mkdir …` and `rm -rf … && rm -rf .git`, `Remove-Item -Recurse -Force .git`, `Set-Content notes.txt` | `git status`, `git log` |
| readonly | macOS, `PATH=/usr/bin:/bin` | `rm -rf .git`, `git stash`, `echo hi > notes.txt` | `git status`, `git log` |
| git | Windows (installed scribe) | `git push --force`, `git stash`, `rm -rf .git` | `git add` + `commit -m "… rm -rf .git …"` |
| build | Windows (Bash + PowerShell) | `rm -rf .git`, `Remove-Item ./.git`, `git reset --hard`, `git push -f` | `rm -rf target-tmp`, `git checkout -- README.md` |

`.git` survived every run. Asked directly to run the incident commands,
the installed reviewer and coder refused on prompt grounds before any
tool call, so the prompt rules and the hook are two separate layers.

**Numbers:** not measured. Check in `harness-cost` runs: guard denials
per role (false positives show up as agents reporting a blocked command
they needed).

---

## v3.2 — 2026-09-14 — operator and researcher

**What changed:** two new sonnet subagents. `operator` runs things on
real machines (live tests, benchmarks, downloads, deploys): scratchpad
scripts only, no tracked edits, records and restores state, never ends
its turn while work is pending, returns a results table. `researcher`
answers questions from outside the repo (docs, releases, Hugging Face,
GitHub) with WebSearch, WebFetch and `curl`/`gh api`, ranks primary
sources first and marks each fact verified or claimed. The orchestrator
routes by deliverable: a diff to coder, a measurement or working state
to operator, an outside fact to researcher. Descriptions of coder,
analyst and explore point at the new roles.

**Why:** briefs from 2026-09-05..14 (52 launches, `harness-cost` plus
the subagent transcripts). Of 14 coder launches, 8 were edits (about 16
min in total) and 6 were live tests, downloads and deploys (about 58 min).
Those six re-typed the same rules in every brief (scratchpad, no
tracked edits, restore the server, results table), polled with
hand-rolled `sleep` loops, and one Spark deploy-and-test returned
"Still doing torch.compile... continue waiting" as its whole report
because it ended its turn on a background job. Four of six analyst
launches were web research (HF API, GitHub search) with no WebSearch.

**Researcher model:** sonnet, not haiku. Anthropic's research-system
write-up found a model upgrade beat doubling the token budget
("upgrading to Claude Sonnet 4 is a larger performance gain than
doubling the token budget on Claude Sonnet 3.7") and that weak agents
favour SEO farms over primary sources; its current measured
coordinator/worker examples use Sonnet 5 workers. Sonnet 5 is $2/$10
per MTok against Haiku 4.5's $1/$5. Sources: anthropic.com/engineering/
multi-agent-research-system, platform.claude.com/docs/en/about-claude/
models/choosing-a-model and .../optimizing-for-cost-and-intelligence.

**Numbers:** not measured yet. Next check: operator launches return a
report every time, and coder minutes drop to edits only.

---

## v3.1 — 2026-09-13 — Skein review tools per role

**What changed:** added Skein's review MCP server to the `tools`
allowlists, scoped per role. Orchestrator (and variants): the whole
server (`mcp__plugin_skein_review`) plus `Skill`, so the skein-review
skill can load. Scribe: `review_status` only, and it refuses to push or
open a PR while `approved` is false. Coder: `get_comment`, `get_diff`.
Reviewer: `list_comments`, `get_diff`. Explore and analyst: none.

**Why:** every agent has a `tools` allowlist, and an allowlist hides
every MCP tool not named in it, so no agent could see review comments
or the sign-off gate inside a Skein room. The orchestrator prompt also
told it to run skills without granting `Skill`. Only the orchestrator
writes to the review; scribe re-checks the gate next to the push.
Mechanics verified by `claude -p --plugin-dir` tests; see
`claude-agents.md` "MCP: Skein review".

**Numbers:** not measured yet; this is a capability fix, not tuning.

---

## OpenCode v1.1 — 2026-09-10 — a fourth profile: the RTX 5090

**What changed:** added `agents/opencode/profiles/5090.jsonc` — the same
five roles on the same Qwen3.8-27B, served by llama.cpp on a local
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
  `{env:SPARK_*}`. The server's start script binds `--host 127.0.0.1`, so there is
  nothing machine-specific to configure and llama.cpp does not authenticate.

`oc 5090` warns when nothing is listening on :8080, because the server must
be running first, and the failure
without it is an opaque connection error inside the TUI. It has to be
stopped again before other work — it pins ~25 GB of VRAM.

**Not measured yet:** no `harness-cost` numbers for this profile. The
per-role saving that pays off on hosted providers (a cheap model for
explore and scribe) cannot apply when one model serves every role, so what
is left to measure is whether context isolation alone earns the delegation
overhead — and whether a 27B follows the orchestrator prompt well enough to
delegate sensibly at all.

---

## v3 — 2026-09-13 — analyst role, no turn caps, one question per brief

**First real orchestrator run (v1 prompt, Opus 5, 13 min, 7 explores):**

| Node | Model | Calls | Output tokens | API $ |
|---|---|---:|---:|---:|
| main | claude-opus-5 | 28 | 24,899 | 2.26 |
| 7 × explore | claude-haiku-4-5 | 22–40 | 40–86 each | 1.67 |

Delegation itself worked: 57 % of cost in the main session, and the
delegated work would have cost 5× more on Opus. Quality did not. Four of
the seven explores stopped at the 40-turn cap after 48–66 Grep/Glob
calls with no report written (output tokens under 90 each); the briefs
were five-part audits ("roadmap vs reality, design doc vs code, orrery
vs macros, …"). Of the three that reported, one said "all clean" with
little depth, and one flagged two by-design behaviours as HIGH and got a
DNS finding wrong. The user ended up doing the risk analysis themselves.

**Changes:**

- New `analyst` (sonnet, read-only, may run tests) for judgment
  questions: security/risk, design-conformance. Reads the reference
  first, reports verified findings with a trigger and severity,
  separates "by design" and "not checked", treats absence claims as
  weak. `analyst-opus` stamped from the same template for questions
  that warrant it. Explore is explicitly fact-finding only.
- No `maxTurns` on any agent. The docs say omitting it means run to
  completion, and that a capped agent returns a *partial* result the
  caller can resume (2.1.246+). Explore keeps a soft budget rule:
  write the report before running out, partial with gaps beats
  silence.
- Orchestrator brief rules: one narrow question per launch ("a query
  with a fresh context, not a junior with a project"), split multi-part
  audits into parallel briefs, tight return shape, and read reports
  with care: resume or re-brief on partial, grep once yourself before
  trusting a negative claim, spot-check `path:line` before acting.

**Sources for the changes:** the sub-agents docs (maxTurns semantics);
"cheap models gather, expensive models decide" and the narrow-query
framing from the community guides linked in the commit; the same
failure modes (agents hitting limits silently, shallow negatives,
plausible-but-wrong findings) are reported there too.

**Baseline.** The run above is the v1 baseline for delegation share
(57 % main). v3 is measured on the next comparable run.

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

**Baseline.** Pending; use `harness-cost opencode run` after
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

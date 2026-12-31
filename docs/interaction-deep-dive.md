# Where the user has to act, and how to stop less

Measured 2026-12-29; the user's decisions added 2026-12-30. Question: how often do rooms stop for the user, why,
and which of those stops bring nothing? Input for changes to the roster and
the room app (Skein).

Picture of one room's stops, today and proposed:
[explainers/room-stops.html](explainers/room-stops.html).

## Summary

In 30 days the user acted 6,266 times in 1,088 Claude Code main sessions.
62% of those actions carried no input: a button press, a bare "go", or a
dialog answered with the recommended option and no note. In 77% of question
dialogs every answer was the recommended option.

The top causes, largest first:

- Design and scope questions: 22% of actions. These more often carry real
  input than the next two groups.
- Opening and closing rooms: 21%.
- Signing off and landing work: 21%.

The proposed workflow:

1. One go for a plan. It covers the plan's rooms and their clean-up.
2. Rooms with a settled design decide small points and log them.
3. The user is asked only what only the user can decide or do.
4. One OK per room, given in the room, lands the named commit.
5. A landed room can be closed without a sign-off (needs a Skein change).
6. Later, and as a pilot only: some rooms land on green.

Three tiers say what to ask (P9): almost never disagreed with, or decided in
advance, no question; sometimes, and it can be undone, decide and log; often,
or no undo and no standing decision, ask before. The other follow-ups mostly
remove ceremony. P9 is meant to make the defaults match the user's choices.

## Data and exclusions

| Source | Window | Content |
|---|---|---|
| Claude Code main-session transcripts | 2026-11-30 to 2026-12-29 (the store then deleted transcripts after 30 days) | workstation 1,068 sessions; remote Linux box 203 (from 2026-12-21, when it came into use); laptop 6; total 1,277 |
| The room app's database, workstation | 2026-06-28 to 2026-12-29 | 1,964 non-test rooms: rooms, phase changes, tool calls, prompts, sign-offs, review comments |
| The room app's database, remote Linux box | from 2026-12-21 | 146 rooms |
| Typed-prompt history files (not swept) | back to October 2025 | used only for a monthly count |

Not read:

- Subagent transcripts (about 10,100 files). The main session holds every
  point where the user acted.
- Credential tables.
- OpenCode's own session stores (110 sessions on the workstation since
  September, 23 on the remote Linux box, an unopened database on the
  laptop). OpenCode rooms do appear in the room app's database (16 question
  dialogs there in total), so the long baseline includes them.

Excluded from the 1,277 sessions:

| Excluded | Sessions |
|---|---:|
| In test or scratch folders | 125 |
| Started by a program (SDK entry point) | 44 |
| Tiny (under 10 assistant turns) | 17 |
| Only scripted test prompts | 3 |

Kept: 1,088 sessions = 219 director sessions, 864 orchestrator task rooms,
3 liaison and 2 plain. 862 of the 864 task rooms were opened by a director.

The per-session table and the scripts are kept privately, outside any
repository.

Copies of the transcripts and database tables are kept privately too. On 2026-12-30 the user said Claude Code's transcript retention had been raised to 365 days, so the 30-day limit no longer bounds future baselines (machines not checked by this analysis).

## What was measured and how it was checked

**Human action.** One thing the user did in a session: answered a question
dialog (one action per dialog, however many questions), typed a message,
pressed a fixed button (the land button sends a fixed text), declined a
dialog, interrupted, or rejected a tool call. Mail from other rooms,
automatic nudges, hook output, system reminders, tool results, subagent
reports and task notifications are not human actions. Shell commands the
user ran directly with `!` are not counted. Sign-off clicks in the review
pane are not in the transcript and are not in the action count; the land
press that follows is.

**Carried input.** "No" means the action brought nothing the agent did not
already have: a button press, a bare "go", or a dialog in which every answer
was the option the agent marked as recommended, with no note. "Yes" means it
brought a decision, a correction, a new task, information or an action only
the user can give. "Unclear" otherwise. "Avoidable" in this report means
carried input = no.

**Checks.**

- Independent reader: on 40 workstation sessions (10 director, 30 task
  rooms, 13 projects) an existing Rust reader of the same store agreed on 48
  of 48 typed prompts (buttons aside), 136 of 136 answered dialogs and 206 of
  206 questions.
- Hand-read of raw files: 9 sessions from the remote Linux box and 1 from the
  laptop, 28 of 28 dialogs right, 1 doubtful class in 23 typed prompts.
- Known gaps: `!` commands are not counted (3 in that sample). A declined
  dialog is counted as a decline plus an interrupt.
- So 50 sessions were checked across three machines and both roles. The error
  rate is about 0 to 4% for typed prompts and 0 of 164 for dialogs.

**Labels, which are judgments.**

- Question topics are keyword rules. The first version was right for only 40
  of 100 hand-read questions and was replaced. The tuned rules agree with the
  same 100 in 89. They were tuned and tested on the same items, so this is
  optimistic.
- The 1,432 free-text messages were each read and labelled (kind, cause,
  avoidable) by one of six readers working to one written rule set. Readers
  called roughly 30 to 45 items per 240 hard to judge. Treat the labels as
  approximate.
- "Was the question needed" comes from one reader's hand-read of 100 dialogs
  (60 task room, 40 director), first question of each.
- Session type by purpose: what the room was for, as a percent split, read
  from the brief, status lines, typed messages and questions by nine readers.
  Against 36 independent hand judgments the primary purpose matched in 33 and
  was within first or second in 35.
- Session type by activity: share of the agent's active time by the tool
  running (active time = time a tool call or subagent was open, or the agent
  was writing). This failed as a room label (14 of 36 matched a hand
  judgment, 8 partly), because the closing ritual of every room (review,
  tally, commit, CI wait) outweighs short work. It is reported only as where
  agent time goes.

## Findings

### Session types

20% of sessions were director sessions (219), 80% task rooms and others
(869).

Task rooms by purpose (869 rooms, each room's percent split summed):

| Purpose | Share | Rooms with it as primary purpose |
|---|---:|---:|
| Implementation | 45.6% | 401 |
| Bug fix | 18.4% | 159 |
| Design or analysis | 14.5% | 123 |
| Operations (running, deploying, hands-on tests) | 11.7% | 100 |
| Research | 6.5% | 56 |
| Landing or release as the task | 3.0% | 27 |
| Chat | 0.3% | 3 |

Agent active time by activity (kept sessions, 500.6 hours):

| Activity | Share |
|---|---:|
| Operations | 24.6% |
| Building | 24.3% |
| Waiting on a background command | 15.0% |
| Landing | 9.5% |
| Design and own text | 7.5% |
| Verification and review | 5.9% |
| Bug-fix building | 5.5% |
| Shell (other) | 3.0% |
| Investigation | 2.2% |
| Coordination | 1.9% |
| Research | 0.7% |

Time:

| | Agent active | Question dialog open | Idle at the end of a turn before the user's next action |
|---|---:|---:|---:|
| Task rooms | 482 hours | 283 hours | 408 hours |
| Director sessions | 17 hours | 166 hours | not reported |

### Human actions

6,266 actions in 1,088 sessions over 30 days.

| Class | Actions |
|---|---:|
| Question dialogs | 3,523 (56%) |
| Free-text messages | 1,432 (23%) |
| Land button | 907 (14%) |
| Bare go or yes | 128 |
| Session start-again | 70 |
| Session stop | 50 |
| Declined dialog | 44 |
| Slash command | 35 |
| Interrupt | 33 |
| "What's next" | 24 |
| Status check | 9 |
| Other | 11 |

| Carried input | All | Director | Task rooms |
|---|---:|---:|---:|
| No | 3,855 (62%) | 1,418 | 2,421 |
| Yes | 2,342 (37%) | 1,034 | 1,286 |
| Unclear | 69 (1%) | 30 | 39 |

All includes 5 liaison and plain sessions.

| Actions per session | Median | 90th percentile | Mean |
|---|---:|---:|---:|
| Task rooms | 3 | 9 | 4.3 |
| Director | 9 | 22 | 11.3 |

| Actions in the task room | Task rooms |
|---|---:|
| None | 1 |
| One or two | 333 |
| Three to five | 321 |
| Six to ten | 159 |
| Eleven to twenty | 42 |
| Over twenty | 8 |

In 429 of 864 task rooms (50%) no action carried input. In 127 the only
action was the land button. The 429 counts rooms with at least one action;
one room had none.

### Causes

The groups rest on keyword rules (question topics) and reader labels (free
text). Treat the split as approximate.

| Cause group | No input | Carried input | Unclear | Total | Share of all |
|---|---:|---:|---:|---:|---:|
| Design and scope questions | 845 | 547 | 3 | 1,395 | 22% |
| Opening and closing rooms | 1,155 | 151 | 0 | 1,306 | 21% |
| Sign-off and landing | 1,186 | 103 | 3 | 1,292 | 21% |
| The user's own initiative (new task, question, idea) | 16 | 564 | 32 | 612 | 10% |
| Only the user can do it (hands-on test, login, device, account) | 144 | 420 | 7 | 571 | 9% |
| Go for an outward step, release | 289 | 86 | 2 | 377 | 6% |
| Agent or tool failure the user had to catch or unblock | 8 | 280 | 13 | 301 | 5% |
| File an issue or defer | 191 | 44 | 0 | 235 | 4% |
| Session steering (start again, stop, what's next) | 9 | 144 | 0 | 153 | 2% |
| Unclear | | | | 24 | |

By role:

- Director: 50% of actions are room opening and closing (1,247 of 2,482),
  then own initiative 412, design 224, session steering 142, failures 130.
- Task rooms: 33% sign-off and landing (1,230 of 3,746), 31% design and scope
  (1,167), 12% only the user can do (465), 7% outward go (256), 5% file or
  defer (198), 5% own initiative (188), 5% failures (169).

### Questions

3,523 dialogs with 6,143 questions. In 2,703 dialogs (77%) every answer was
the recommended option (director 1,329 of 1,574 = 84%; task rooms 1,360 of
1,932 = 70%).

| Topic | Questions | Recommended taken without a note, of those that had one |
|---|---:|---:|
| Design and scope | 2,778 | 2,232 of 2,620 (85%) |
| Closing a room | 951 | 937 of 945 (99%) |
| Opening a room | 673 | 578 of 664 (87%) |
| File or defer | 501 | 453 of 494 (92%) |
| Landing | 462 | 397 of 457 (87%) |
| Access and manual steps | 405 | 298 of 382 (78%) |
| Release | 314 | 245 of 295 (83%) |
| Sign-off | 59 | 46 of 56 |

**Was the question needed?** One reader's hand-read of 100 dialogs: 68 not
needed, 23 needed, 9 unclear (director 34 of 40 not needed; task rooms 34 of
60). 48 of the 100 were both not needed and reversible (about 33 if removing
a worktree counts as irreversible).

| Kind of question | Not needed |
|---|---|
| Director closing a room | 20 of 20 |
| Director's go for a room | 8 of 11 |
| Yes before an outward step | 11 of 13 |
| File or defer | 8 of 9 |
| End-of-work decision pass | 6 of 10 |
| Mid-work design | 7 not needed, 8 needed, 4 unclear |
| Access | 3 not needed, 6 needed |

**Long baseline** (workstation, the room app's database):

- 6,200 dialogs with 10,160 questions in 1,299 of 1,964 rooms. The
  recommended option was taken in 7,926 of 9,221 (86%), between 83% and 89%
  every month.
- Dialogs per month: September 758, October 1,574, November 1,171, December
  2,692. These sum to 6,195; 5 more dialogs fall before September, giving
  6,200.
- A dialog stays open a median of 106 seconds, one in ten over 13 minutes;
  939 hours of open dialogs in total.
- Real tool-permission prompts are rare: 98% of the app's "permission" phase
  entries are open question dialogs.

**Earlier baseline** in the history file (one project, one machine, 17 to 23
December):

| Figure | Reproduced now | Recorded then |
|---|---:|---:|
| Rooms with a question | 46 | 46 |
| Dialogs | 173 | 176 |
| Questions | 385 | 392 |
| Recommended taken | 305 of 374 | 305 of 381 |
| "More than 20 minutes in" | 250 | 223 |

The last row differs, probably because of a different start point (a guess).
That baseline covered one project. All task rooms in the window give 711
rooms with a dialog, 1,929 dialogs and 3,835 questions.

### Review and landing

From transcripts:

| Figure | Value |
|---|---|
| Task rooms that reported ready for review | 812 |
| A land-button press followed the report | 748 |
| Of those, the press was the only human action between report and landing | 597 (80%) |
| Of those, a free-text message came between | 88 (12%) |
| Time from review report to land press | median 4.1 minutes, 90th percentile 39 minutes |
| Rooms that reported review more than once (each new commit makes the earlier sign-off stale) | 232 of 812 (29%) |
| Rooms where the user had to act again after the land press before the room landed | 139 (17%) |
| Rooms that landed | 802 |

From the long baseline (workstation, 1,868 sign-offs since September; the
table keeps only the latest sign-off per room):

- 28 sign-offs (1.5%) have any trace of review in the review pane before them
  (5 with a file marked viewed, 25 with a thread or comment by the user). On
  the remote Linux box 0 of 139.
- A sign-off is followed by the land button in 88% (1,649), at a median of
  4.4 seconds, 92% within 30 seconds. In 1,641 of 1,649 nothing else was
  typed between.
- Median time from the room going quiet to the sign-off: about 4 minutes; 57%
  under 5 minutes.
- Rooms needing more than one land press: about 80% in September to November,
  69 of 604 in December (cause not found).

The user said the review pane is not used as intended, and that they rely on
the closing summary and the asked-versus-done comparison (tally). The data
agrees.

### Free-text messages

1,432 messages.

| Kind | Messages |
|---|---:|
| Question to the agent | 405 |
| Manual step done | 209 |
| New task | 198 |
| Info | 124 |
| Scope change | 113 |
| Answer | 110 |
| Correction | 101 |
| Approval | 96 |
| Session steering | 67 |
| Other | 9 |

| Cause | Messages |
|---|---:|
| Own initiative | 570 (40%) |
| Only the user can do it | 351 (25%) |
| Agent error | 157 (11%) |
| Design choice | 131 (9%) |
| Go for an outward step | 73 (5%) |
| Tool or environment failure | 66 (5%) |
| Sign-off flow | 48 (3%) |
| Unclear brief | 14 |
| Unclear | 22 |

Avoidable: yes 107 (7%), no 1,258, unclear 67.

### By room purpose

This table covers the 864 task rooms plus 5 other sessions; the 3 chat rooms
are not shown. Its column of rooms where no action carried input therefore
sums to 430, against 429 of 864.

| Purpose | Rooms | Actions per room: mean / median / 90th percentile | Share of actions with no input | Rooms where no action carried input |
|---|---:|---:|---:|---:|
| Implementation | 401 | 4.0 / 3 / 7 | 69% | 209 (52%) |
| Bug fix | 159 | 3.4 / 3 / 6 | 77% | 97 (61%) |
| Design or analysis | 123 | 4.2 / 3 / 9 | 70% | 70 (57%) |
| Research | 56 | 5.6 / 5 / 10 | 54% | 15 (27%) |
| Operations | 100 | 6.8 / 5 / 15 | 45% | 29 (29%) |
| Landing or release | 27 | 4.6 / 3 / 9 | 67% | 10 (37%) |

In operations rooms 199 of 683 actions are things only the user can do.
Implementation rooms have 581 sign-off and landing actions and 513 design and
scope actions.

### Trend and the autonomous mode

Autonomous room mode shipped 2026-12-27. Of 142 director-opened task rooms
started from that day, 3 briefs mention autonomous mode (all three also
mention guided), 55 say guided and 84 name no mode. The mode was two days
old. Actions per task room were 4.1 before 24 December (695 rooms) and 5.6
from 27 December (142 rooms), on a different mix of rooms. No effect of that
version can be shown, in either direction.

Typed prompts per month on the workstation (history file): about 100 to 2,300
a month until August 2026, then 3,692 / 4,109 / 3,036 / 5,088 in September to
December, when room-based work started.

### Where the stops come from

**Code.** Only closing a room needs a sign-off on the current HEAD (room
app). The command guard blocks force pushes and git writes by read-only
roles. Nothing in the room app blocks a commit, push or merge, and a sign-off
does not wake the room.

**Prompt text in this roster.** Ask before push, pull request and merge.
Orchestrator and scribe do not land unless the sign-off shows approved
(`agents/src/roles/orchestrator.md` and `scribe.md`). The director waits for a
go before opening rooms; one go covers a whole batch. It asks before
archiving; one yes may cover a batch. "Archive only" can be undone; removing
the worktree and branch cannot (`director.md`). The decision pass. Stop for
the user after reporting review.

**Guided landing today, what the user does:** signs off in the pane; presses
the land button, because the sign-off does not wake the room; sometimes says
yes to push or merge; does it again after a rebase or review fix. Autonomous
mode already folds the yes into the sign-off but keeps the wake-up press.

**Project rules** (9 repositories read): 5 require a pull request; 3
squash-merge (a new commit, so the signed-off commit is not what lands); 3
require the user's sign-off to land; none requires a hands-on test to land.
Project-specific stops that are real boundaries: publishing a release,
submitting to an asset depot, spend caps on generated art, deploys to a live
server.

**Harness permissions.** In transcripts, 30 tool calls were denied by a
permission rule and 20 by the auto-mode classifier in 30 days, against 3,523
dialogs. Not a material cause. (486 subagent launches were refused by the
roster's own advisory plugin; that stops the agent, not the user.)

## Proposed workflow

These are proposals, with the user's choice recorded. Rows 1 to 3 of the
follow-up rooms are in roster v5.66. Skein has not changed.

### The principle

The user acts at three kinds of point:

1. A go for a plan.
2. What only the user can decide or do: a real design or scope choice, a
   correction, a hands-on step, an outward step with no undo.
3. One OK per room at the end.

Everything else is decided by the agent, logged, and shown at the end.

Which points are which can be sorted into three tiers. No question: the user
almost never disagrees, or has given a standing decision in advance. Decide and
log: the user sometimes disagrees and it can be undone. Ask before: the user
disagrees often, or there is no undo and no standing decision. P9 describes them
and how to fill them from past overrides.

The diagram shows one room, guided today, from the director's plan
to "landed and closed". Hexagons marked USER are the points where the user
must act. The numbers match the steps below it.

```mermaid
flowchart TB
    subgraph today["Today"]
        direction TB
        t1["(1) Director proposes a batch of rooms"] --> t2{{"(2) USER: one go for the batch"}}
        t2 --> t3["(3) Room works"]
        t3 --> t4{{"(4) USER: questions and hands-on steps"}}
        t4 --> t5["(5) Room reports ready for review"]
        t5 --> t6{{"(6) USER: sign off in the pane"}}
        t6 --> t7{{"(7) USER: press the land button"}}
        t7 --> t8{{"(8) USER: sometimes yes to push or merge"}}
        t8 -->|"new commit"| t5
        t8 --> t9["(9) Landed"]
        t9 --> t10{{"(10) USER: how to archive"}}
        t10 --> t11["(11) Closed"]
    end
    subgraph proposed["Proposed"]
        direction TB
        p1["(1) Director proposes the plan"] --> p2{{"(2) USER: one go for the plan"}}
        p2 --> p3["(3) Rooms open; they decide and log"]
        p3 --> p4{{"(4) USER: only real choices and hands-on steps"}}
        p4 --> p5["(5) Room rebases, verifies, reports a named commit"]
        p5 --> p6{{"(6) USER: OK in the room"}}
        p6 --> p7["(7) Room lands that commit"]
        p5 -.->|"P3 pilot only"| p7
        p7 -->|"commit changed"| p5
        p7 --> p8["(8) Landed"]
        p8 --> p9["(9) Director archives and cleans up"]
        p8 -.->|"until P2"| p10{{"USER: sign off so it can close"}}
        p10 -.-> p9
        p9 -.->|"a check fails"| p11{{"USER: asked"}}
        p9 --> p12["(10) Closed"]
        p11 -.-> p12
    end
    today ~~~ proposed
```

Renders "Proposed workflow" and "Where the stops come from"; non-normative,
the text is authoritative.

Today:

1. The director proposes a batch of rooms.
2. The user gives one go for the batch.
3. The rooms work.
4. The room asks design, scope and follow-up questions, and for hands-on
   steps.
5. The room reports ready for review.
6. The user signs off in the pane.
7. The user presses the land button.
8. Sometimes the user says yes to push or merge. A new commit goes back to
   step 5.
9. The change is landed.
10. The user says how to archive. One yes may cover a batch.
11. The room is closed.

Proposed:

1. The director proposes the plan, including rooms that wait behind others.
2. The user gives one go for the plan (P5). It covers archiving too (P4).
3. Rooms open as their dependencies land. They decide small points and log
   them (P6).
4. The user gets only real design or scope choices (P6) and the hands-on
   steps, asked once (P7).
5. The room rebases, verifies and reports review, naming the commit (P1).
6. The user says OK in the room (P1).
7. The room lands that commit (P1). If the commit changes, it reports again.
   A pilot may later skip step 6 (P3).
8. The change is landed. Until Skein changes (P2), the user still signs off so
   the room can be closed.
9. The director archives the room and cleans up (P4). A failed check still
   asks.
10. The room is closed.

### P1. Chat OK lands

**Decided 2026-12-30:** the user's plain OK in the room lands the work. It is
given on the closing summary and the asked-versus-done comparison (tally), for
a named commit.

- **Measured cause:** 907 land presses. The land press was the only act in 80%
  of the 748 reviews that got one. Landing questions take the recommendation
  87% of the time. 29% of rooms report review more than once. 28 of 1,868
  sign-offs show in-pane review.
- **Change:**
  - The OK is the yes to land that commit by the project's own rules. A
    sign-off in the review pane is no longer needed to land. A sign-off still
    counts as an OK if the user gives one.
  - The room rebases and verifies before it reports review, so a later rebase
    is less likely. If main moves after the OK and a rebase changes the
    commit, the OK no longer covers it and the room reports again.
  - One room lands at a time, on the director's landing turn (today only for
    autonomous rooms; this extends it to guided rooms).
  - Squash merges: the OK on the reviewed commit covers landing it the way the
    project's rules say, including a squash merge of that exact head through a
    pull request. No second question. The room still stops if the head changed
    after the OK. This replaces today's autonomous-mode rule that asks whenever
    landing would create a new commit.
  - The OK does not cover a force push, a release or publish step, or anything
    else on the safety list beyond the push, pull request and merge that
    landing by the project's rules takes.
  - In the three projects whose own rules require a sign-off to land, it stays
    needed until those rules change (follow-up 6).
- **Where:** this repository (orchestrator, scribe, director). Skein's own
  agent instructions (its server instructions, the skein-review skill and the
  review_status guidance) also tell agents to check the sign-off before a
  merge, push or pull request, so that text needs the same change, in the Skein
  repository.
- **Risk:** an OK typed in passing lands the commit, and no code check is
  behind it. The sign-off was the only code-backed proof that a human accepted
  that exact commit. So the room must name the commit sha in its review
  message and land only that sha.
- **Undo:** revert the roster change; revert the commit.
- **Measure:** human actions after the review report per room; rooms reporting
  review twice; actions between OK and landed.

### P2. Landed counts for closing

**Decided 2026-12-30:** this replaces the earlier idea that a sign-off should
wake the room. Landing no longer waits for a sign-off.

- **Measured cause:** the same sign-off numbers as P1.
- **Change:** today Skein refuses to close a room unless its current HEAD is
  signed off. A room may also be closed when its branch has commits of its own
  (its head differs from the commit the room started at) and that head is
  contained in the main branch. After a squash merge the head is not in main,
  so in the three squash-merge projects these rooms still need a sign-off to be
  closed unless the check compares against the merged pull request. Sign-off stays for rooms the user wants to
  review in the pane, and stays the gate for rooms that did not land (audits,
  abandoned work).
- **Where:** the Skein repository.
- **Risk:** a room with nothing reviewed in the pane can be closed. Its work
  is already on main by the user's OK.
- **Undo:** revert the Skein change.
- **Measure:** landed rooms closed without a sign-off.

Until Skein changes, the user still signs off a landed room so that it can be
closed. Landing does not wait for it.

### P3. Land on green (pilot later)

**Decided 2026-12-30:** pilot later. A second stage, only after P1 has been
measured: a pilot on bug-fix rooms in one project that lands by fast-forward.
Not adopted broadly.

- **Measured cause:** in 50% of task rooms nothing the user did carried input;
  61% of bug-fix rooms. 1.5% of sign-offs show in-pane review.
- **Change:** in the pilot, the brief names a level.

| Level | What happens |
|---|---|
| Land on green | The room lands on its own when the reviewer is clean, the asked-versus-done comparison shows no difference, the acceptance command and CI pass, the diff is inside the limit, nothing else on the safety list is involved and the project lands by fast-forward. The user reads the closing summary and the comparison afterwards. |
| OK lands (default) | This is P1. |
| Review first | Today's flow, for security boundaries, releases, migrations, large diffs and projects whose rules require sign-off before a merge. |

- **Where:** this repository and each project's repository.
- **Risk:** an unwanted change reaches main before the user sees it.
- **Undo:** revert the commit; drop the level from briefs.
- **Measure:** reverts and corrections after landing. Today's comparison is a
  proxy: a free-text message came between review and land press in 88 of the
  748 reviews that got one (12%), and not every message is a correction.

### P4. Standing yes to close

**Decided 2026-12-30:** the full standing yes. The go that opens a room also
covers archiving it, removing its worktree and deleting its merged branch,
once it has landed and reported done.

- **Measured cause:** 951 questions about closing a room. The recommended
  answer was taken 99% of the time (937 of 945). Half of the director's
  sampled questions.
- **Change:** today one yes may already cover a batch of rooms, and autonomous
  rooms already have a standing yes. The standing yes now covers guided rooms
  too, with all existing checks:
  - the room reported done, or landed with no remaining work;
  - a linked worktree of this repository, on the room's branch, and not the
    branch the director's own room has checked out;
  - a clean tree (checked before asking, and again after archiving);
  - the room lookup says the folder is safe to remove (run after archiving,
    before the worktree is removed);
  - safe delete only (no forced worktree removal or branch delete);
  - the code gate in Skein (today a sign-off on the current HEAD; after P2,
    landed counts);
  - today on the autonomous path only: the branch is contained in main (`git
    merge-base --is-ancestor`), and the room has no outstanding subagents or
    background tasks. Under the standing yes these two apply to every room.

  A failed check still asks or stops.
- **Squash merges:** the ancestor check fails after a squash. In the three
  squash-merge projects asking does not get past Skein's gate: those rooms need
  a sign-off until the check handles a merged pull request (follow-up rooms 2
  and 4).
- **Where:** this repository (director).
- **Risk:** `git worktree remove` also deletes ignored files, which the checks
  do not see.
- **Undo:** the room record can be reopened, but the folder and the branch are
  gone. The merged work is on main.
- **Measure:** room-closing questions per closed room; failed pre-checks.

### P5. The go covers the plan

**Decided 2026-12-30:** the go on a plan also covers the rooms that wait behind
dependencies.

- **Measured cause:** today's director rule already takes one go for a whole
  batch of rooms. There were still 673 room-opening questions in 30 days
  (recommendation taken 87%). The likely reason is that follow-on rooms are
  proposed again in each round (a guess, not measured). Director median 9
  actions per session.
- **Change:** the director opens waiting rooms as earlier rooms land, within a
  cap on rooms running at once and without adding scope. "Plan and go" and
  "yes to open a room" are one stop today as well. What goes is the repeated go
  for rooms already in an agreed plan.
- **Where:** this repository (director).
- **Risk:** the cost of a room the user would have stopped.
- **Undo:** close the room; revert.
- **Measure:** opening questions per room opened; rooms closed without
  landing.

### P6. Decide and log by default

**Decided 2026-12-30:** decide-and-log by default for rooms with a settled
design.

- **Measured cause:** design and scope questions take the recommendation 85%
  of the time; file-or-defer 92%. Of 142 director-opened task rooms from
  2026-12-27, 3 briefs mention autonomous mode.
- **Change:**
  - Implementation and bug-fix rooms are 64% of task rooms. Most of them have a
    settled design (a judgment), and run decide-and-log.
  - Design, research and hands-on operations rooms stay guided. For research
    and operations the table by purpose shows that answers carry more input.
    For design rooms it does not (70% no input), so keeping them guided is a
    judgment: their deliverable is the decision itself.
  - In guided rooms the end-of-work pass asks only points with no confident
    default or no undo. The rest go in the decision log shown at review.
  - Follow-ups are listed as proposed issues, never asked one by one.
- **Where:** this repository.
- **Risk:** small wrong decisions found at review.
- **Undo:** each log entry says how; revert.
- **Measure:** questions per room by purpose; decisions overturned at review.

### P7. Batch what only the user can do

No separate decision; proposed as before.

- **Measured cause:** 571 actions (9%), 74% of them real input; 199 in
  operations rooms. These stay.
- **Change:** a room collects its hands-on steps and asks once, after
  finishing everything that does not depend on them. The director marks such
  rooms in the plan so the user can be present.
- **Where:** this repository (orchestrator, director).
- **Risk:** a step asked late holds up the room.
- **Undo:** revert the roster change.
- **Measure:** waiting hours in operations rooms. The effect is a guess.

### P8. Keep measuring

No separate decision; proposed as before.

- **Reason:** without a repeatable count, a roster change has no before and
  after.
- **Change:** a small repeatable tool that prints actions per room, the
  no-input share and the cause groups from the same stores.
- **Where:** this repository (tooling).
- **Risk:** labels that are judgments today become rules in the tool, and may
  drift from a hand-read.
- **Undo:** delete the tool.
- **Measure:** its counts against the figures here.

### P9. Standing decisions from past overrides

No separate decision; added at the user's request on 2026-12-30.

- **Reason:** the other follow-ups do not make the agent's default match
  what the user would have chosen, and they do not find the cases where the
  user disagrees. The user said that most of what is asked gets agreement. The
  problem is finding what does not, or deciding things before they arise.
- **What the data shows:** disagreement is not random.
  - By question topic, the recommended option was taken 99% of the time for
    closing a room, 92% for file or defer, 87% for landing and for opening a
    room, 85% for design and scope, and 78% for access and manual steps.
  - By room purpose, 77% of actions in bug-fix rooms carried no input, against
    54% in research rooms and 45% in operations rooms.
  - In the hand-read of 100 dialogs (one reader's judgment), the answers that
    carried something were of three kinds: something only the user can see or
    do; product or scope direction, often wanting more than the recommended
    minimum or rejecting the framing; and now and then a better technical
    route.

Three tiers follow from that. This is a design rule, not a measurement.

| Tier | When | What the agent does |
|---|---|---|
| 1 | The user almost never disagrees, or has given a standing decision in advance | No question |
| 2 | The user sometimes disagrees, and a wrong default can be undone | Decide and log; the user reads the log afterwards |
| 3 | The user disagrees often, or there is no undo and no standing decision from the user | Ask before. This should be a short list |

Closing a room is the example of a step with no undo that is still tier 1,
because the user gave a standing yes for it (P4).

- **Raw material:** in the 1,088 kept sessions the user picked a listed option
  other than the recommended one 398 times, wrote an own answer to a question
  390 times, and sent 101 free-text corrections. Each is a stated preference
  that today stays in a transcript. **They have not been analysed.**
- **Change:** read those overrides, privately since they contain project
  detail. Group them into a short list of standing decisions per project and
  across projects, each with the cases it came from. The user accepts, edits or
  drops each line. Accepted cross-project lines are generated by agentgen from
  `agents/src/standing-decisions.toml` into the director and orchestrator
  prompts, and move to Skein once Skein can store personal instructions (see
  [standing decisions](standing-decisions.md#decisions)), so that the agent's
  recommended option becomes the user's option.
- **Where:** a private analysis first, then this repository (follow-up 8).
  Depends on nothing.
- **Risk:** a preference read too broadly from a few cases becomes a wrong
  default. Each line names its cases and stays the user's to accept.
- **Undo:** delete the line.
- **Measure:** the share of answers that take the recommended option, per
  topic, before and after; and decisions overturned at review.
- **Keeping it current (a suggestion, added at the user's request on
  2026-12-30):** the list should not stay a one-time look back. Whenever the
  user picks an option other than the recommended one, writes an answer of
  their own, or corrects the agent, the room proposes one standing-decision
  line in its closing message, next to the decision log. The user accepts,
  edits or drops it there, and an accepted cross-project line reaches the
  prompts, as above. It is written separately, not into the commit
  the user is saying OK to, so the OK on that commit still holds.
  This adds a line to read at the end of a room and no question during the
  work. Risk: the list grows, or two lines contradict each other; each line
  names the case it came from, and the follow-up room should say how lines are
  merged and retired. Not measured; no room proposes such lines today.

P9 is not counted in the size-of-effect arithmetic below.

### What goes

- The land-button press and the sign-off click, as steps needed to land (P1).
  In the three projects whose own rules require a sign-off to land, it stays
  needed until those rules change (follow-up 6).
- The separate yes to push and merge, squash merges included (P1).
- The archive question, when the checks pass (P4).
- The repeated go for rooms already in an agreed plan (P5).
- File-or-defer questions and decision-pass questions with a clear default
  (P6).

A sign-off is still needed to close a room until Skein changes (P2). With P1
and P6 the guided and autonomous modes nearly meet, so the two-mode text could
later shrink to one mode with a "guided" flag.

### What stays, and why

| Stays | Why |
|---|---|
| The go for a plan | Cost and direction |
| Real design or scope choices in implementation and bug-fix rooms | The answer changes what gets built |
| Design, scope and product decisions in research and operations rooms | Answers carry more input |
| The same in design rooms | A judgment: the deliverable is the decision itself |
| The final OK per room, outside a P3 pilot | The only human look at the result |
| Security boundaries, credentials, force pushes, releases and publishing, depot submits, spend caps, live deploys | No undo, or visible outside |
| A code gate on closing a room (widened by P2) | It is checked by code, not by prompt text |
| The stale rule: an OK or a sign-off covers one commit | Nobody has accepted a later commit |

### Size of the effect

This is arithmetic on the 30-day data, not a forecast. The first row is an
upper bound for those groups.

| Actions with no input | Count | Share of 6,266 |
|---|---:|---:|
| Sign-off and landing, room opening and closing, file or defer (upper bound) | 2,532 | 40% |
| Design and scope (P6 addresses a part) | 845 | 13% |

## Proposed follow-up rooms

| # | Room | Repository | Scope | Depends on |
|---|---|---|---|---|
| 1 | Roster, landing | this repository | P1 in orchestrator, scribe and director rules: chat OK lands, the OK names a sha, rebase before review, landing turn in guided rooms, squash wording; remove the rule that refuses to land without an approved sign-off. Skein's own agent instructions need the matching change (row 4). History entry and version bump. | Nothing to start; takes full effect only with row 4's instruction change, since until then agents read two rules that disagree |
| 2 | Roster, director | this repository | P4 standing yes to close, P5 go covers the plan, and marking hands-on rooms in the plan (P7); make the director's close check work after a squash. History entry and version bump. | Independent of 1 |
| 3 | Roster, decide and log by default | this repository | P6, collecting hands-on steps into one ask (P7), and shrinking the two modes to one with a "guided" flag. History entry and version bump. | After 1 |
| 4 | Landed counts for closing | the Skein repository | P2, and make Skein's close gate work after a squash. For P1: change the sign-off check text in Skein's own agent instructions (server instructions, skein-review skill, review_status guidance). Also worth raising there: keep sign-off history instead of only the latest row, and name the question-dialog phase something other than "permission". | None stated |
| 5 | Tooling | this repository | The measuring tool (P8), in Rust; the session reader it builds on lives in the Skein repository. It landed as `tools/room-stops` (commit 2b0edbe). Small separate fix in the asks reader (`tools/room-asks`), now done (commit e4cac28): tally could read land-button presses as things the user asked for (seen in 27 presses of a 40-session sample). The cause was that Skein lets the user edit the button's text, while the filter compared the whole text with the default. | None stated |
| 6 | Project rules | each project's repository | For projects that squash-merge, state that the OK covers the squash of the reviewed head. Remove their own "sign-off before merge" lines where the user wants chat OK to apply. Say which rooms may later use "land on green". | After 1 |
| 7 | Pilot of P3 | this repository and each project's repository | Bug-fix rooms in one fast-forward project, including the roster text for the level. | After 1 and 6, and after P1 has been measured |
| 8 | Standing decisions (P9) | a private analysis, then this repository | Read the past overrides, group them into standing decisions with their cases, and have the user accept, edit or drop each line. Accepted cross-project lines are generated by agentgen from `agents/src/standing-decisions.toml` into the director and orchestrator prompts, and move to Skein once it can store personal instructions. Also design how new overrides become proposed lines in a room's closing message, so the list stays current. | Nothing |
| 9 | Workcell design note | the Workcell repository | A design note or issue with these suggestions: how an agent step signals "needs input"; the decision record as a run artefact shown in the pull request; the pull request description as the review surface; the coordinator's standing go; recording the proposed default and the outcome at each gate. | Nothing; follow-up 8 feeds its tier 1 content |

## What carries over to Workcell

**Source and status.** A read of Workcell's public docs on 2026-12-30 (README,
architecture, roadmap, reference workflow, decision records), not of its code.
Workcell is early: its docs call it an early design with a first
implementation, and most of its human interaction is designed, not built. So
this section is design input, not a finding about Workcell.

**Workcell as its docs describe it:**

- A self-contained unit that takes one task and works through it with a
  workflow defined up front in YAML, inside one container, started over a REST
  API. One run per cell is the design; today one server can run many runs.
- Steps are agent steps or command steps today. The design also has HTTP steps
  (not built; they would open the pull request) and human gates. The only state is an append-only
  event log.
- A tool permission that would ask is a deny today, so an unattended run never
  waits on a permission prompt.
- Stopping for human input (an input-required state answered on the same task)
  is designed and not built.
- The reference workflow has a plan approval gate, on by default, and a human
  decision when a loop reaches its cap. Both are design only.
- Pushing a branch is built. Opening the draft pull request is design, not
  built. In the design the cell never merges one; a human does, and review
  happens on the pull request.
- Open questions in its docs include: how an agent step signals "needs input"
  versus "done"; what a cell does at a loop cap; and what agents that coordinate
  several cells may decide alone.

### Does not carry over

- **The ceremony itself.** Sign-off, the land button, and opening and closing
  rooms are 41% of the measured actions (2,598 of 6,266). They belong to rooms
  and to this roster. A cell has no room to close and no pane to sign off in;
  in the design, the container ends with the run. Follow-ups 1, 2, 4 and 6 are for the time
  until then.
- **Chat OK.** Chat is secondary in a cell. The one OK per task becomes merging
  the pull request.
- **The measuring method.** This analysis read what the user typed and
  answered. In Workcell no human answer channel is built yet, so there are no
  user actions to read back.

### Carries over

These are suggestions.

- **The three tiers (P9).** A workflow defined up front is the natural place
  for them: tier 1 becomes workflow inputs and configuration fixed before the
  run; tier 2 becomes a decision record the run writes and the pull request
  shows; tier 3 becomes a gate step. Because an ask is a deny and no input
  channel is built yet, Workcell needs the user's decisions before the run even
  more than rooms do. The standing-decision lists of follow-up 8 are that
  content.
- **Where gates earn their place.** Among the actions that carried input were
  design and scope direction (547 of 1,395 actions), things
  only the user can do (420 of 571) and failures the user had to catch or
  unblock (280 of 301); new tasks and questions of the user's own were 564 more
  (of 612). That supports the two gates the reference workflow
  already has: plan approval, and a human decision when a loop runs out. It
  also suggests plan approval could be off by default for bug-fix tasks, where
  77% of the user's actions carried nothing (a suggestion; tasks are not
  rooms).
- **"Needs input" or "done".** In 77% of dialogs here every answer was the
  recommended one. An agent step should signal "needs input" only for tier 3,
  and otherwise decide, record the decision and finish.
- **What the user reads at the end.** The user did not review in the pane (28
  of 1,868 sign-offs show it), and reads the closing summary and the
  asked-versus-done comparison. For Workcell the pull request is the review
  surface, so the workflow should put those two and the decision record in the
  pull request description. Workcell's reference workflow already designs an
  asked-versus-done check posted to the pull request (posting is not built).
- **The coordinator.** Room opening and closing is half of the director's stops
  (1,247 of 2,482). The same would come back with an agent that starts cells
  and asks before each. The rule decided here (P5) offers an answer to
  Workcell's open question: one go covers a plan, and the coordinator starts
  cells for it inside a cap, without new scope.
- **Work that needs the user.** Things only the user can do are 9% of actions,
  and 199 of 683 actions in operations rooms: hands-on tests, logins, devices.
  A cell cannot do those today; a person's hands-on test or login still needs
  the person. Such tasks should be split so the unattended
  part runs in a cell and the hands-on part is asked once.
- **One number worth logging.** The most useful single measure here was how
  often the answer equalled the option the agent proposed. Workcell's approval
  payload is still an open question. If each human gate records the proposed
  default and whether the answer equalled it, the same measure exists there
  without logging the text of the answer.

## Limits

- One person's sessions. 30 days of transcripts in a holiday month with
  heavy use. The remote Linux box has nine days.
- Labels (free text, purpose, needed or not) are readers' judgments on written
  rules, not measurements.
- Sign-off history is not kept, so repeated sign-offs are seen only through
  repeated review reports and land presses.
- What the user read outside the review pane (the diff in an editor, the
  forge) leaves no trace. "No in-pane review" is not "no review".
- Topic rules are keyword rules tuned on 100 items.
- Roster versions are dated by session start; a room may have run an older
  installed version.
- Activity shares depend on mapping tools to activities. One known rule bug
  counts a shell command that starts with a git call as investigation.

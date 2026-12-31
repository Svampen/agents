# Standing decisions

These lines come from a private analysis of 788 answers where the user
overrode the agent's recommended option, and 101 free-text corrections. The
user accepted each line on 2026-12-30 and 2026-12-31. A line tells an agent
what to recommend or do, so that its default is what the user would have
chosen.

The first part is the list. The second part is how the list is kept current.

## The list

Each line has a tier. The tiers are defined in
[P9 of the interaction deep dive](interaction-deep-dive.md#p9-standing-decisions-from-past-overrides).

| Tier | What the agent does |
|---|---|
| 1 | Follow the line without asking first |
| 2 | Decide and log |
| 3 | Still ask, with the line's option as the recommended one |

Swept through: no sweep yet. After a sweep this holds the `mentioned_at` time
stamp (date and time, UTC) of the newest inbox entry the sweep processed.

### How much to do

| Id | Line | Tier | Basis |
|---|---|---|---|
| SD-01 | When the options differ in how much of the same job gets done (all items, both variants, every case, one more field or test), recommend the full set, also when it costs clearly more. | 2 | 28 for, 3 against, 9 projects |
| SD-02 | If something is unproven on its real target and an agent can reach a machine, simulator or live service that would prove it, recommend running it now, on the platforms and modes the change touches. Not docs-only, not a stand-in, not later. This wins over skipping a check. | 2 | 26 for, 1 against, 7 projects |
| SD-03 | Offer skipping a check or process step as a real option only when it needs the user's own hands or a disruption for a low stake, and record it as not run. Do not recommend skipping a check an agent can run itself. | 3 | 15 for, 7 against, 6 projects |
| SD-04 | Recommend the properly designed or standard solution (an existing library, a known pattern, a secure flow) over a workaround or a home-made variant, even when it means a contract, library or architecture change. | 2 | 20 for, 4 against, 9 projects |
| SD-05 | Recommend the simplest design. Leave out speculative features, extra stages or rules and cosmetic touch-ups until real use shows the need. A small extra that completes the current job is still taken. | 2 | 21 for, 3 against, 8 projects |
| SD-06 | Flaky or hollow tests get fixed, and the user's quality checks go into hooks and CI instead of being remembered. | 1 | 8 for, 0 against, 3 projects |

### Found items, scope and cleanup

| Id | Line | Tier | Basis |
|---|---|---|---|
| SD-07 | When a concrete defect, gap or stale text turns up and the fix is small and belongs to the open change, recommend fixing it now, even at the cost of another review or sign-off. | 2 | 24 for, 9 against, 10 projects |
| SD-08 | When something real is not fixed now (a leftover, a known limit, a deferred half, a follow-up, a new idea of the user's), recommend filing an issue or roadmap item, not a note in a document or nothing. | 2 | 45 for, 6 against, 7 projects |
| SD-09 | A separate concern, a bigger idea or the next batch gets its own issue and its own room. Do not widen the current room for it. | 2 | 16 for, 2 against, 6 projects |
| SD-10 | Once work has landed or a room is done, recommend removing its leftovers (worktrees, branches, temporary and test folders, builds, running dev processes), except a setup that is costly to rebuild and has a named further use. | 3 | 13 for, 1 against, 5 projects |
| SD-11 | When an issue or item is decided, finished or has nothing actionable left, recommend closing it instead of keeping it open or blocked. A real remainder becomes a new, smaller item. | 2 | 11 for, 0 against, 3 projects |
| SD-12 | Leave a contested policy or a far-off design question open until the work that needs it. Do not settle it early in research. | 2 | 6 for, 0 against, 3 projects |

### Who does the step

| Id | Line | Tier | Basis |
|---|---|---|---|
| SD-13 | If the agent, another room or a reachable machine can do a step (ssh, a browser, a VM, another of the user's machines, a secret store, starting an app or a build), the agent does it instead of asking the user to do it by hand. Where only the user can give a secret or a judgement, it prepares everything else. | 2 | 40 for, 3 against, 7 projects |
| SD-14 | When a guard, a permission check or a sign-off gate blocks a step, do not work around it and do not hand the user the chore by default: ask for one explicit yes to do exactly that step. If the user would rather run it themselves, give the user the exact command. | 3 | 15 for, 0 against, 7 projects |
| SD-15 | A need that belongs to another room or project (a machine, host, toolchain, runner or shared service) goes to that room or to the director. The agent sends it itself instead of asking the user to relay or solve it. | 1 | 25 for, 1 against, 9 projects |
| SD-16 | Before asking the user, claiming a status or proposing work, read the current record yourself: sign-off state, issue text, what is actually on screen, how the user is really running it. | 1 | 18 for, 0 against, 8 projects |
| SD-17 | Before designing or choosing conventions, lint and hooks, agent definitions, providers, config or integrations, look at how the user's other repositories already do it and start from that. | 1 | 16 for, 0 against, 9 projects |
| SD-18 | If research, a trial, a test or real use can settle a choice, run a test sized to the question before asking the user, or hold the choice until the evidence exists. Do not run an experiment the user has not asked for when the current state is acceptable. | 2 | 16 for, 3 against, 8 projects |
| SD-19 | Whatever is handed to the user (commands, steps, links, paths, builds, pages) must work as given on the machine the user is on: complete copy-paste commands, tested, openable. | 1 | 16 for, 0 against, 5 projects |

### Timing and order of work

| Id | Line | Tier | Basis |
|---|---|---|---|
| SD-20 | Opening rooms or starting the next phase is the user's timing call. Ask, offer later as an option, and on later keep the approved plan and open nothing. | 3 | 44 for, 0 against, 12 projects |
| SD-21 | If new work builds on, or edits the same files as, work that has not landed, queue it until that lands. The user usually also wants the latest main merged in before landing, even at the cost of another sign-off. | 2 | 10 for, 2 against, 5 projects |
| SD-22 | Propose independent, unblocked tracks as parallel rooms in one multi-pick question, not as a queue. | 2 | 13 for, 2 against, 5 projects |
| SD-23 | Do not take or stop what the user is using (the user's screen, sound, window focus, GPU, model server, running services) without telling the user and waiting. Agent windows run off the user's screen. When asked, the user often allows the interruption. | 1 | 17 for, 1 against, 6 projects |
| SD-24 | Do not post, file, push, submit or commit content that the user has not seen or that is still open. A decision record for something the user already decided may be accepted in the same commit. | 3 | 10 for, 0 against, 6 projects |

### Asking and reporting

| Id | Line | Tier | Basis |
|---|---|---|---|
| SD-25 | When the user has to judge something by look, feel or content (a UI, art, a list to triage), put it where the user can open it, as a path inside the repository or a page with images, before asking. A description in words is not enough. | 1 | 15 for, 0 against, 5 projects |
| SD-26 | Write each question so that it stands alone: terms defined, what it changes for the user, and what it needs first. | 1 | 22 for, 0 against, 8 projects |
| SD-27 | When the direction of a design or product question is still open, lay out your own view and reasons in prose and ask what the user thinks, instead of forcing a choice between options. | 1 | 7 for, 0 against, 4 projects |
| SD-28 | Before asking or reporting, check what the user has already answered, approved or postponed, and state it exactly. Do not ask it again and do not claim an approval the user did not give. | 1 | 8 for, 0 against, 7 projects |
| SD-29 | When proposing a cap, a limit or a model, offer generous headroom, and the stronger model for design or subtle work. New money (billing, a new paid service) is still asked, after looking for a free route. | 2 | 7 for, 0 against, 5 projects |

### How to read the basis

- "Against" counts only cases where the user overrode a recommendation. It
  cannot show how often the user agreed with the opposite recommendation.
- The counts are cases, and some cases come from one session.
- A reviewer subagent checked every placement against the raw case.
- There are 889 cases. Of these, 547 support the 31 lines that were put to the
  user: the 29 here and 2 that the user accepted for specific projects only.
  Another 67 were specific to one project.
- The last 275 were left out: 66 where the user only supplied a fact, 59
  one-off picks, 48 general preferences with too few cases, 39 strained fits
  rejected at review, 27 that only held for their moment, 21 with no signal,
  10 questions back and 5 plain agent mistakes.
- The "Asking and reporting" lines are about how to ask. The roster's rule that
  every choice offered to the user goes through the question dialog needs to
  allow prose for an open design direction. This is a follow-up and is not done
  here.

### Strikes

None yet.

### Retired

None yet.

## Keeping it current

### Decisions

The user made these on 2026-12-31.

- Cross-project lines live in the roster prompts of this repository: one
  source file under `agents/src` that agentgen generates into the orchestrator
  and director prompts, for both harnesses. Until a room wires this up, the
  list in this document is the source.
- A room hands an accepted line to a private inbox in the user's Hindsight
  bank. A sweep room merges the inbox into the lists.
- Two strikes: the first override against a line is only recorded. At the
  second, the user is asked to narrow or retire the line.
- Where per-project lines live is **not decided**. The user parked it on
  2026-12-31. A "Standing decisions" section in a project's own instruction
  file would impose one person's preferences on a shared repository. The user
  is considering a Skein feature that appends a personal per-project
  instruction file to the project instructions. Until this is settled,
  per-project lines stay in the inbox (and the ones from the first analysis in
  the private analysis), and the sweep leaves them there. Until a home exists,
  an accepted per-project line has no effect on any agent. It only waits in the
  inbox, where the sweep can see that the same line was accepted in a second
  project.

### What changes from P9

- P9 said that accepted lines go into the project's rules or the room brief,
  and that each line names its cases. Here the cross-project lines go into the
  roster prompts, and a line shows only counts, because the cases hold private
  project detail and stay in the private analysis.
- P9's "Keeping it current" paragraph was a suggestion. This section replaces
  it.

### The loop

```mermaid
flowchart TD
    A["(1) Trigger in a room"] -- "not covered by a line" --> B["(2) Proposal in the closing message"]
    B --> C["(3) User accepts, edits or drops"]
    C -- "accepted" --> D[("(4) Inbox")]
    D --> E["(5) Sweep room"]
    E --> F["(6) List"]
    F --> G["(7) Agents read the list"]
    A -- "against a line" --> S["(8) Strike"]
    S --> D
    E -- "second strike" --> H["(9) User narrows or retires the line"]
    H --> F
```

*Figure: an override becomes a proposed line, an accepted line reaches the
list through the inbox and a sweep, and an override against a line becomes a
strike.*

1. The user overrides or corrects the agent, or dismisses a dialog (rule 1).
2. The agent proposes at most one line, if no existing line covers it (rule 2).
3. The user accepts, edits or drops it (rule 3).
4. The room saves the accepted line in the inbox (rule 4).
5. A sweep room reads the new entries (rule 5).
6. The sweep writes the change to the list (rules 5 and 7).
7. Agents use the lines (rule 8).
8. An override against a line is saved in the inbox as a strike (rule 6).
9. At the second strike, the user narrows or retires the line (rule 6).

Renders: "Keeping it current" in this document. Non-normative: the text is
authoritative.

### Rules

#### 1. Triggers

In any room or director session, these are triggers:

- the user picks an option other than the recommended one;
- the user writes an own answer;
- the user corrects the agent in free text;
- the user dismisses a question dialog.

The orchestrator notes each trigger in its decision log (the file outside the
repository that roster v5.66 defines for the orchestrator), marked as an
override. A director has no log file: it keeps the triggers of the current
chunk and names them in its end-of-chunk summary.

#### 2. Proposal

The agent proposes **at most one** line. Where it goes:

- in a room, in the review message, after the decision log;
- in the room's final report when there is no review message (for example an
  audit, or a room with no director);
- for a director, in its end-of-chunk summary.

The agent checks the proposal only against the active list it has in its
prompt. It picks the trigger that is most likely to happen again. It proposes
nothing when:

- the override only held for its moment: it depended on something that had
  just happened. The test is "would this hold next time in a different
  situation";
- the user only supplied a fact;
- an existing line already covers it. The agent names that line instead.

An override **against** an existing line is a strike and gets no proposal of its
own. The agent says so and records the strike (rule 6). It does not block the
one proposal for a different trigger in the same room.

A proposal has:

- the line: one or two sentences, a rule an agent applies when it chooses its
  recommended option, with the condition that decides it;
- a proposed tier;
- the scope: `project`, unless the user says the line is for all projects;
- one sentence that says what triggered it, without quoting the user.

#### 3. Acceptance

The proposal is text to read, not a question, so it adds no stop. The user
accepts or edits it in words in a reply, for example together with the OK that
lands the commit. A bare OK or silence does not accept it. Nothing counts as
accepted unless the user said so. The line never goes into the commit the user
is saying OK to.

A room never waits for an answer on a proposed line. If the user accepts or
edits it in any later reply while the room is open, the room saves it then. A
proposal the user has not answered when the room closes is dropped.

#### 4. Inbox

When the user accepts, the room saves one Hindsight entry per accepted line. If
that is before it reports `landed`, it saves first. For each entry:

- no `document_id`, so each entry gets its own id and no room can overwrite
  another's. This was checked on 2026-12-31 against existing entries: the exact
  saved text comes back when recall is called with `include_chunks`;
- tags `standing-decision` and `inbox` only. There is no project tag, so that
  ordinary project recalls do not return unswept lines as facts. The project is
  named in the text;
- context `standing decision <name> <YYYY-MM-DD>`;
- this text shape: `On <date>, in project <name>, the user accepted this
  standing decision (tier <n>, scope <project | cross-project>): <line>.
  Trigger: <override | own answer | correction | dismissed dialog>.`

A strike uses the tags `standing-decision` and `strike` only, and this shape:
`On <date>, in project <name>, the user decided against <SD id>: <one sentence,
what was chosen instead>.` It is saved without asking (rule 6). Beyond the date
and the project name, it names only the SD id and that one sentence.

Entries cannot be deleted. So no secret goes in them, and no detail beyond the
project name and the line. The sweep tracks what it has processed by time stamp
(rule 5).

#### 5. Sweep

At the start of work, the director of this repository recalls the inbox and
compares it with the list's "swept through" time stamp. The recall requires the tag
`standing-decision` together with `inbox` for lines or `strike` for strikes,
uses `include_chunks` and sets an explicit `max_tokens`. To see a second
strike, it counts the strikes in unswept entries together with the strike dates
recorded in the list.

The director proposes one sweep room when:

- five or more accepted lines are unswept, or
- any line has a second strike, or
- the user asks.

The sweep room does this, in order:

1. Reads the entries whose `mentioned_at` is later than the "swept through"
   time stamp.
2. Handles each new line:
   - a line that matches a retired line is shown to the user with the retire
     date and reason, and is added again only if the user says so;
   - a duplicate of an existing line raises that line's basis and adds nothing;
   - the same line accepted in a second project is proposed to the user as a
     cross-project line; a line the user marked for all projects is proposed
     the same way. To find a second project, the sweep also looks at the older
     per-project lines that are still in the inbox;
   - a line that conflicts with an existing one is shown next to it, and the
     user narrows one, replaces one, or keeps both with their scopes;
   - otherwise it stays a per-project line.
3. Applies strikes (rule 6).
4. Keeps the list inside its cap (rule 7).
5. Before a line goes into the list, rewords it so that it names no project and
   holds no private detail; the basis is a count only. The same holds for the
   reason of a retired line. Then writes the change to
   the source file, regenerates, adds the HISTORY entry and the version bump
   that every roster change needs, and shows the user the changed lines. The
   normal landing flow applies.
6. Sets "swept through" to the `mentioned_at` of the newest entry it processed.
   Recall is a ranked search with a token limit, so the sweep first recalls
   again with a larger `max_tokens` until no new entry comes back. It moves the
   time stamp only then.

**Where the records live.** The source file holds, per line, the id, the text,
the tier, the basis, the date it was last accepted or edited, and the dates of
its strikes. It also holds the "Retired" section and the "swept through" time
stamp. Only id, text and tier are generated into the prompts. Until the source
file exists, this document holds them. All 29 lines count as accepted on
2026-12-31 with no strikes.

#### 6. Strikes

A strike is an override against an accepted line. The room saves it without
asking, because it records what the user did and decides nothing. The sweep
records it on that line with its date. One strike changes nothing. At the second strike since the line
was last accepted or edited, the sweep asks the user to narrow the line (add
the condition that separates the cases) or retire it. An edited line starts
again at zero strikes. If the user keeps the line as it is, that counts as
accepting it again, and it also starts at zero strikes.

Only listed lines (with an SD id) take strikes, at most one strike per line per
room. Choosing another option on a tier 3 question whose recommended option came
from a line is a strike.

#### 7. Merging, caps and retiring

- New lines start as per-project.
- A line becomes cross-project only when the user says yes to that at a sweep.
  The sweep proposes it when the line was accepted in a second project or was
  marked for all projects.
- The cross-project list holds at most 40 lines. At the cap, the sweep must
  merge two lines or retire one before it adds one. The user picks.
- A retired line moves to the "Retired" section with the date and the reason,
  so that it is not proposed again.

#### 8. How agents use a line

| Tier | The agent |
|---|---|
| 1 | Follows the line without asking first |
| 2 | Decides that way and logs it with the line's id |
| 3 | Asks, with the line's option as the recommended one |

When two lines pull apart, the more specific one wins, and a per-project line
wins over a cross-project one. Per-project lines take part in this only once
they have a home. If that does not settle it, ask. A user's instruction in the
room always wins over a line, and counts as a trigger.

A line never approves anything. It only sets what the agent recommends or does
by default. The Safety list, guards, permission checks, sign-off and the user's
OK apply as before, and tier 2 never covers a step on the Safety list.

#### 9. Tier changes

Tiers change only at a sweep, and the user changes them.

## Risks

- **The list grows.** The cap and the merge rule limit it (rule 7).
- **A line read too broadly becomes a wrong default.** The basis is shown, two
  strikes bring the line back to the user, and steps without undo are tier 3.
- **The inbox depends on Hindsight being reachable.** If it is not, the room
  prints the accepted line in its closing message and says that it was not
  saved. The user can ask a later room to save it.
- **A line takes effect only after a sweep.**

## Measure

- The share of answers that take the recommended option, per topic, before and
  after.
- The no-input share per room, with `tools/room-stops`.
- Strikes per line.

## What a later room has to build

1. The source file for the lines with the records named in rule 5, and its
   generation into the orchestrator and director prompts.
2. Rule 8 in both prompts: how a line is used per tier, the precedence, logging
   by id, and that a line approves nothing.
3. Rule 1: marking overrides in the orchestrator's decision log and in the
   director's chunk summary.
4. Rules 2 to 4: the proposal, acceptance and inbox steps.
5. Rule 6: saving strikes.
6. Rule 5: the director's sweep trigger and the sweep room's steps, with a test
   that the recall returns every inbox entry, since recall is a search with a
   token limit.
7. The prose exception to the dialog rule for open design directions.
8. A home for per-project lines. This is still open.

## Not analysed

Dismissed question dialogs are recorded in the sessions, but they were not part
of the 788 answers and 101 corrections. From now on they are a trigger. They are
also a candidate for the next measurement.

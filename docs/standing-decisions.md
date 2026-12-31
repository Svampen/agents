# Standing decisions

Most of these lines come from a first private analysis of 788 answers where the
user overrode the agent's recommended option, and 101 free-text corrections. A
second private analysis, of dismissed question dialogs, was accepted by the
user on 2026-12-31. It added one line (SD-30) and an addition to SD-26, and it
raised the bases of SD-25, SD-26 and SD-27. The user accepted each line on
2026-12-30 and 2026-12-31. A line tells an agent what to recommend or do, so
that its default is what the user would have chosen.

The first part says where the list is. The second part is how the list is kept
current.

## The list

Each line has a tier. The tiers are defined in
[P9 of the interaction deep dive](interaction-deep-dive.md#p9-standing-decisions-from-past-overrides).

| Tier | What the agent does |
|---|---|
| 1 | Follow the line without asking first |
| 2 | Decide and log |
| 3 | Still ask, with the line's option as the recommended one |

The lines are in
[agents/src/standing-decisions.toml](../agents/src/standing-decisions.toml).
That file is the only copy. It also holds the basis and strikes of each line,
the retired lines and the "swept through" time stamp (rule 5). agentgen
generates the lines into the director and orchestrator prompts.

### How to read the basis

- "Against" counts only cases where the user overrode a recommendation. It
  cannot show how often the user agreed with the opposite recommendation.
- The counts are cases, and some cases come from one session.
- In the first analysis, a reviewer subagent checked every placement against the
  raw case.
- The first analysis has 889 cases. Of these, 547 support the 31 lines that were
  put to the user: 29 that went into the list and 2 that the user accepted for
  specific projects only.
  Another 67 were specific to one project.
- The last 275 were left out: 66 where the user only supplied a fact, 59
  one-off picks, 48 general preferences with too few cases, 39 strained fits
  rejected at review, 27 that only held for their moment, 21 with no signal,
  10 questions back and 5 plain agent mistakes.
- The "Asking and reporting" lines are about how to ask. The roster's rule that
  choices offered to the user go through the question dialog allows prose for an
  open design or product direction.

## Keeping it current

### Decisions

The user made these on 2026-12-31.

- The lines live in the roster prompts now. They move to Skein once Skein can
  store personal instructions. The inbox waits for Skein. So triggers,
  proposals, acceptance, inbox, strikes and sweeps are designed below but not
  built, and agents do not do them yet.
- Cross-project lines live in the roster prompts of this repository: one
  source file, `agents/src/standing-decisions.toml`, that agentgen generates
  into the orchestrator and director prompts, for both harnesses.
- In the designed loop, a room hands an accepted line to a private inbox in the
  user's Hindsight bank. A sweep room merges the inbox into the lists.
- Two strikes: the first override against a line is only recorded. At the
  second, the user is asked to narrow or retire the line.
- Where per-project lines live is **not decided**. The user parked it on
  2026-12-31. A "Standing decisions" section in a project's own instruction
  file would impose one person's preferences on a shared repository. The user
  is considering a Skein feature that appends a personal per-project
  instruction file to the project instructions. Until this is settled, the
  per-project lines from the first analysis stay in the private analysis. Once
  the inbox exists, new ones stay there and the sweep leaves them. Until a home
  exists, an accepted per-project line has no effect on any agent. It only
  waits, and in the inbox the sweep can see that the same line was accepted in a
  second project.

### What changes from P9

- As first written, P9 put accepted lines into the project's rules or the room
  brief, and had each line name its cases. Here the cross-project lines go into the
  roster prompts, and a line shows only counts, because the cases hold private
  project detail and stay in the private analysis.
- P9's "Keeping it current" paragraph was a suggestion. This section replaces
  it.

### The loop

Only the first part of this exists today: the lines go from the source file
into the prompts, and agents use them. The rest is designed and waits for
Skein. Agents do not do it yet.

```mermaid
flowchart TD
    subgraph now["Exists today"]
        F["(1) Source file"] --> G["(2) agentgen"]
        G --> P["(3) Director and orchestrator prompts"]
        P --> A["(4) Agents use the lines"]
    end
    subgraph later["Designed, waiting for Skein"]
        T["(5) Trigger in a room"] -- "not covered by a line" --> B["(6) Proposal in the closing message"]
        B --> C["(7) User accepts, edits or drops"]
        C -- "accepted" --> D[("(8) Inbox")]
        D --> E["(9) Sweep room"]
        T -- "against a line" --> S["(10) Strike"]
        S --> D
        E -- "second strike" --> H["(11) User narrows or retires the line"]
    end
    A -.-> T
    E -. "changes" .-> F
    H -. "changes" .-> F
```

*Figure: today the lines go from the source file into the prompts that agents
read; the loop that would add, strike and retire lines waits for Skein.*

1. The source file holds the lines and their records (rule 5).
2. agentgen takes the id, text and tier of each line.
3. It writes them into the director and orchestrator prompts.
4. Agents use the lines (rule 8).
5. The user overrides or corrects the agent, or dismisses a dialog (rule 1).
6. The agent proposes at most one line, if no existing line covers it (rule 2).
7. The user accepts, edits or drops it (rule 3).
8. The room saves the accepted line in the inbox (rule 4).
9. A sweep room reads the new entries and writes the change to the source file
   (rules 5 and 7).
10. An override against a line is saved in the inbox as a strike (rule 6).
11. At the second strike, the user narrows or retires the line (rule 6).

Renders: "Keeping it current" in this document and
`agents/src/standing-decisions.toml`. Non-normative: the text is
authoritative.

### Rules

Rule 8 is in the prompts. Rules 1 to 7 and 9 belong to the loop that waits for
Skein, so agents do not follow them yet.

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

**Where the records live.** The source file,
`agents/src/standing-decisions.toml`, holds, per line, the id, the text,
the tier, the basis, the date it was last accepted or edited, and the dates of
its strikes. It also holds the "Retired" section and the "swept through" time
stamp (date and time, UTC, of the newest inbox entry a sweep has processed;
there is none before the first sweep). Only id, text and tier are generated into
the prompts. All 30 lines count as accepted on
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

An answer the user already gave counts for tier 3: the go for a plan covers
opening its rooms (SD-20) and closing them (SD-10), and the commits a director
room makes before its review do not wait on SD-24.

The user decided on 2026-12-31 how two lines meet the safety rules. SD-14: a
block by this roster's own guard (or, in OpenCode, its deny rules)
never becomes a question; it is a fault in the guard, its message or the brief,
and gets reported. Only when the harness itself refuses a command does the
agent ask, and after a yes it runs that command once, unchanged. SD-15: an agent
may state a need by Skein mail to another room or the director without asking.

A line never approves anything. It only sets what the agent recommends or does
by default. The Safety list, guards, permission checks, sign-off and the user's
OK apply as before, and tier 2 never covers a step on the Safety list.

#### 9. Tier changes

Tiers change only at a sweep, and the user changes them.

## Risks

- **Nothing records overrides yet.** Until the loop is built, no line is added
  and no strike is counted, so a wrong line stays until the user asks to change
  it.
- **The list grows.** Once sweeps run, the cap and the merge rule limit it
  (rule 7).
- **A line read too broadly becomes a wrong default.** The basis is recorded and
  steps without undo are tier 3. Once strikes are saved, two strikes bring the
  line back to the user.
- **The inbox, once built, depends on Hindsight being reachable.** If it is not,
  the room prints the accepted line in its closing message and says that it was not
  saved. The user can ask a later room to save it.
- **In the designed loop, a line takes effect only after a sweep.**

## Measure

- The share of answers that take the recommended option, per topic, before and
  after.
- The no-input share per room, with `tools/room-stops`.
- Strikes per line, once strikes are saved.

## What a later room has to build

1. Built. The source file for the lines with the records named in rule 5, and
   its generation into the orchestrator and director prompts.
2. Built. Rule 8 in both prompts: how a line is used per tier, the precedence,
   logging by id, and that a line approves nothing.
3. Waits for Skein. Rule 1: marking overrides in the orchestrator's decision log
   and in the director's chunk summary.
4. Waits for Skein. Rules 2 to 4: the proposal, acceptance and inbox steps.
5. Waits for Skein. Rule 6: saving strikes.
6. Waits for Skein. Rule 5: the director's sweep trigger and the sweep room's
   steps, with a test that the recall returns every inbox entry, since recall is
   a search with a token limit.
7. Built. The prose exception to the dialog rule for open design directions.
8. Still open. A home for per-project lines.

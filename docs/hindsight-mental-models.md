# Hindsight mental models for project:agents

Specs for four mental models on the global Hindsight bank, scoped to this
repo's facts.

Status: proposed, NOT created. Server-side only (Stefan, 2026-11-10): the
server builds the models and no roster agent reads them for now. They serve
as a stale-fact review layer. The workspace room (which owns the
Hindsight server) creates them after Stefan's go, and only once its evals
show the server model refreshes them reliably (qwen3.5-9b refreshed
unreliably in a 2026-10-18 trial).

Verified against Hindsight v1.2.0 docs (github.com/vectorize-io/hindsight,
tag v1.2.0, `hindsight-docs/docs/developer/api/mental-models.mdx`,
`retain.md`, `recall.mdx`), 2026-11-07; re-verified 2026-11-10 for
`trigger.budget`.

## API facts

- Create body fields: `name` (required), `source_query` (required), `id`
  (optional, lowercase alphanumeric with hyphens), `tags`, `max_tokens`
  (top level, not inside `trigger`), `trigger`.
- `trigger` fields used here: `tags_match`, `refresh_cron`, `budget`.
- `trigger.budget`: `low` halves the server's `reflect_max_iterations`, `mid`
  keeps it, `high` doubles it. `null` means `mid` for a refresh, unlike an
  ad-hoc reflect, which defaults to `low`.
- A tagged model with no `tags_match` refreshes with `all_strict`.
- `refresh_cron` is a UTC 5-field cron. It is mutually exclusive with
  `refresh_after_consolidation`. A cron refresh runs only if memories in
  scope changed since the last one.
- Every refresh is a full reflect run (an LLM loop on the server).
- A failed refresh pauses all automatic refreshes until a manual refresh
  succeeds.
- Note for anyone reviewing pages by hand (no agent reads them):
  `get_mental_model` is a plain DB read but defaults to detail "full"
  (22-100 KB). Pass detail "content".
- The list endpoint returns pages without bodies in practice (see lessons),
  so fetch each model by id.

## The four models

Common to all: `tags` `["project:agents"]`, `trigger.tags_match`
`"any_strict"`, `max_tokens` 2000, `trigger.budget` `"mid"` (explicit, though
it equals the default, to record intent). Refresh is weekly on Sunday.

| Name | id | refresh_cron (UTC) |
| --- | --- | --- |
| agents: conventions | agents-conventions | `0 3 * * 0` |
| agents: architecture | agents-architecture | `15 3 * * 0` |
| agents: failure modes | agents-failure-modes | `30 3 * * 0` |
| agents: workflow | agents-workflow | `45 3 * * 0` |

### conventions

```json
{
  "id": "agents-conventions",
  "name": "agents: conventions",
  "source_query": "What conventions, rules and preferences govern work in the agents repo (writing role prompts, generating with agentgen, version bumps, HISTORY entries, commits, landing), and what are the reasons behind them? Also add a \"Superseded\" section listing facts that newer facts or the repo have replaced, naming both the old fact and what replaced it.",
  "tags": ["project:agents"],
  "max_tokens": 2000,
  "trigger": { "tags_match": "any_strict", "refresh_cron": "0 3 * * 0", "budget": "mid" }
}
```

### architecture

```json
{
  "id": "agents-architecture",
  "name": "agents: architecture",
  "source_query": "How is the agents repo built: roles and variants, generation for Claude Code and OpenCode, the roster plugin, agent-guard, harness-cost, and how Skein rooms, directors and Hindsight fit in? Also add a \"Superseded\" section listing facts that newer facts or the repo have replaced, naming both the old fact and what replaced it.",
  "tags": ["project:agents"],
  "max_tokens": 2000,
  "trigger": { "tags_match": "any_strict", "refresh_cron": "15 3 * * 0", "budget": "mid" }
}
```

### failure-modes

```json
{
  "id": "agents-failure-modes",
  "name": "agents: failure modes",
  "source_query": "What has gone wrong in the agents repo or with the roster agents: reverted or failed attempts, recurring agent mistakes, surprising harness or tool behaviour, and what fixed or avoided each one? Also add a \"Superseded\" section listing facts that newer facts or the repo have replaced, naming both the old fact and what replaced it.",
  "tags": ["project:agents"],
  "max_tokens": 2000,
  "trigger": { "tags_match": "any_strict", "refresh_cron": "30 3 * * 0", "budget": "mid" }
}
```

### workflow

```json
{
  "id": "agents-workflow",
  "name": "agents: workflow",
  "source_query": "How does work flow through the agents roster, from director to room, delegation to subagents, review in Skein, commit, sign-off and landing, and what has been learned about making it cheaper or more reliable? Also add a \"Superseded\" section listing facts that newer facts or the repo have replaced, naming both the old fact and what replaced it.",
  "tags": ["project:agents"],
  "max_tokens": 2000,
  "trigger": { "tags_match": "any_strict", "refresh_cron": "45 3 * * 0", "budget": "mid" }
}
```

## Decisions

- One global bank with project tags, not a bank per repo. Cross-project
  facts (machines, preferences) stay findable from every project, and the
  tag keeps one project's facts out of another's recalls.
- `tags_match` is `"any_strict"`, not `"any"`. `"any"` mixes every untagged
  global fact into the model's sources.
- `refresh_cron` runs weekly, staggered 15 minutes apart, not
  `refresh_after_consolidation`. Pages on these topics change slowly, and
  each refresh is a full reflect run.
  Consolidation-triggered refresh would run reflect after every
  consolidation, and staggering keeps the four runs from competing on the
  server.
- The orchestrator writes outcome memories when work lands or is reverted,
  and only as a dated lesson with its reason ("on <date>, approach A failed
  because B; C worked"). It skips the memory when there is no lesson, and
  writes no step narration, cost or test counts. First person, context
  "outcome <project> <date>. The assistant is speaking.", project tag, no
  `document_id`. These feed the failure-modes and workflow models. Scribe
  stays git-only with no Hindsight tools.
- Each page ends with a "Superseded" section. It is the only part of a page
  the server-side soft-retire cleanup job uses (a person approves each
  retire; 84/91 correct in the 2026-11 trial). "Current" or "open" lists on
  a page are not trusted, because undated status in the bank goes stale.
  Docs only: the models stay server-side and agents do not read them.
- coder and explore get memory only through the brief. They have no
  Hindsight tools.
- Reflect and directives are deferred until the workspace room's evals.
- Server-only, no agent read path. Reading pages at the start of work adds
  recurring context cost in long-lived director/orchestrator sessions, and
  Stefan doubts working agents should spend effort on memory. The pages are
  a stale-fact review layer for humans and upkeep.
- Upkeep (soft-invalidating bad facts, directives, manual refreshes)
  belongs to a server-side scheduled job, not to working agents.
- Deterministic hooks that trigger reflect are not used. The OpenCode roster
  cannot match them, and rosters are 1:1 across harnesses.

## Lessons from another deployment

Reported by another Hindsight setup (one bank, 21 models, 5 agents,
Hindsight 1.1.0), not verified by us.

- The server builds every model from its own `refresh_cron`. A separate
  scheduled upkeep bot (every 12 h) soft-invalidates bad facts with a dated
  reason, adds directives and refreshes models. Working agents never do
  upkeep.
- Slow topic pages refresh weekly or monthly on budget low/mid; daily
  planning pages on budget high.
- A low budget gave a stub on the wrong topic; mid fixed it.
- Pages built during a provider outage were wrong and needed a directive
  to correct.
- A reasoning model under a token cap silently truncated pages (fixed in
  1.1.0); they moved to a non-reasoning model.
- The list endpoint returns empty bodies; fetch each model by id.
- Pages ran up to ~16k characters.

## Open items

- An agent read path is reconsidered only if the pages prove useful in
  review.
- Reflect triggers.
- The workspace room's eval result, which gates creation.
- Measure the v5.34 outcome retains with harness-cost (Stefan chose
  keep-and-measure).

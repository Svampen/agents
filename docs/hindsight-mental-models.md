# Hindsight mental models for project:agents

Specs for four mental models on the global Hindsight bank, scoped to this
repo's facts.

Status: proposed, NOT created. The workspace-repo room (which owns the
Hindsight server) creates them after Stefan's go, and only once its evals
show the server model refreshes them reliably (qwen3.5-9b refreshed
unreliably in a 2026-10-18 trial).

Verified against Hindsight v1.2.0 docs (github.com/vectorize-io/hindsight,
tag v1.2.0, `hindsight-docs/docs/developer/api/mental-models.mdx`,
`retain.md`, `recall.mdx`), 2026-11-07.

## API facts

- Create body fields: `name` (required), `source_query` (required), `id`
  (optional, lowercase alphanumeric with hyphens), `tags`, `max_tokens`
  (top level, not inside `trigger`), `trigger`.
- `trigger` fields used here: `tags_match`, `refresh_cron`.
- A tagged model with no `tags_match` refreshes with `all_strict`.
- `refresh_cron` is a UTC 5-field cron. It is mutually exclusive with
  `refresh_after_consolidation`. A cron refresh runs only if memories in
  scope changed since the last one.
- Every refresh is a full reflect run (an LLM loop on the server).
- A failed refresh pauses all automatic refreshes until a manual refresh
  succeeds.
- Reading a model (`get_mental_model`) is a plain DB read but defaults to
  detail "full" (22-100 KB). Callers must pass detail "content".

## The four models

Common to all: `tags` `["project:agents"]`, `trigger.tags_match`
`"any_strict"`, `max_tokens` 2000.

| Name | id | refresh_cron (UTC) |
| --- | --- | --- |
| agents: conventions | agents-conventions | `0 3 * * *` |
| agents: architecture | agents-architecture | `15 3 * * *` |
| agents: failure modes | agents-failure-modes | `30 3 * * *` |
| agents: workflow | agents-workflow | `45 3 * * *` |

### conventions

```json
{
  "id": "agents-conventions",
  "name": "agents: conventions",
  "source_query": "What conventions, rules and preferences govern work in the agents repo (writing role prompts, generating with agentgen, version bumps, HISTORY entries, commits, landing), and what are the reasons behind them?",
  "tags": ["project:agents"],
  "max_tokens": 2000,
  "trigger": { "tags_match": "any_strict", "refresh_cron": "0 3 * * *" }
}
```

### architecture

```json
{
  "id": "agents-architecture",
  "name": "agents: architecture",
  "source_query": "How is the agents repo built: roles and variants, generation for Claude Code and OpenCode, the roster plugin, agent-guard, harness-cost, and how Skein rooms, directors and Hindsight fit in?",
  "tags": ["project:agents"],
  "max_tokens": 2000,
  "trigger": { "tags_match": "any_strict", "refresh_cron": "15 3 * * *" }
}
```

### failure-modes

```json
{
  "id": "agents-failure-modes",
  "name": "agents: failure modes",
  "source_query": "What has gone wrong in the agents repo or with the roster agents: reverted or failed attempts, recurring agent mistakes, surprising harness or tool behaviour, and what fixed or avoided each one?",
  "tags": ["project:agents"],
  "max_tokens": 2000,
  "trigger": { "tags_match": "any_strict", "refresh_cron": "30 3 * * *" }
}
```

### workflow

```json
{
  "id": "agents-workflow",
  "name": "agents: workflow",
  "source_query": "How does work flow through the agents roster, from director to room, delegation to subagents, review in Skein, commit, sign-off and landing, and what has been learned about making it cheaper or more reliable?",
  "tags": ["project:agents"],
  "max_tokens": 2000,
  "trigger": { "tags_match": "any_strict", "refresh_cron": "45 3 * * *" }
}
```

## Decisions

- One global bank with project tags, not a bank per repo. Cross-project
  facts (machines, preferences) stay findable from every project, and the
  tag keeps one project's facts out of another's recalls.
- `tags_match` is `"any_strict"`, not `"any"`. `"any"` mixes every untagged
  global fact into the model's sources.
- `refresh_cron` runs nightly, staggered 15 minutes apart, not
  `refresh_after_consolidation`. Each refresh is a full reflect run.
  Consolidation-triggered refresh would run reflect after every
  consolidation, and staggering keeps the four runs from competing on the
  server.
- The orchestrator writes outcome memories when work lands or is reverted:
  first person, context "outcome <project> <date>. The assistant is
  speaking.", project tag, no `document_id`. These feed the failure-modes
  and workflow models. Scribe stays git-only with no Hindsight tools.
- coder and explore get memory only through the brief. They have no
  Hindsight tools.
- Reflect and directives are deferred until workspace-repo's evals.
- Deterministic hooks that trigger reflect are not used. The OpenCode roster
  cannot match them, and rosters are 1:1 across harnesses.

## Open items

- Expose `get_mental_model` / `list_mental_models` in the roles' tool
  allowlist. Today agents see only recall and retain, because of this
  repo's allowlist; the server exposes all its MCP tools.
- A director/orchestrator read step at the start of work, reading with
  detail "content".
- Reflect triggers.
- The workspace-repo eval result, which gates creation.

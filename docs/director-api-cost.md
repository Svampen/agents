# Director cost at API list prices

Measured 2026-11-10. Question: what has the director cost so far if it had
run on the Anthropic API at list prices? Input for a planned API-based
director that runs outside Claude Code.

## How it was measured

    cargo run -p harness-cost -- claude report --all --ran-as director-opus  --by month,agent
    cargo run -p harness-cost -- claude report --all --ran-as director-fable --by month,agent
    cargo run -p harness-cost -- claude report --all --ran-as director-opus  --by month,model
    cargo run -p harness-cost -- claude report --all --ran-as director-fable --by month,model

Prices are `tools/harness-cost/pricing.toml` (list prices checked
2026-11-10, including Fable 5.2). `--ran-as` selects sessions whose main
agent was that director variant; the numbers include the subagents those
sessions launched. Room orchestrators (`orchestrator-opus`,
`orchestrator-fable`) run in their own sessions and are **not** included.

Director sessions start on 2026-10-08. November covers 1-10 only.

## Per month

| Month | Variant | Director model | Subagents | Total |
|---|---|---:|---:|---:|
| 2026-10 (from 10-08) | director-opus | $317.17 | $8.28 | $325.45 |
| 2026-10 (from 10-08) | director-fable | $196.03 | $1.17 | $197.20 |
| 2026-11 (1-10) | director-opus | $267.06 | $5.29 | $272.35 |
| 2026-11 (1-10) | director-fable | $42.62 | $9.14 | $51.76 |
| **All** | director-opus | $584.23 | $13.56 | $597.79 |
| **All** | director-fable | $238.65 | $10.31 | $248.95 |

Sessions over the whole window: 112 director-opus, 14 director-fable.

The director model in the Opus variant is Opus 5.5 throughout. The Fable
variant ran on Fable 5.1 until it switched to Fable 5.2 in November
(Fable 5.1 $38.45 over 198 calls, Fable 5.2 $4.18 over 12 calls of
November's director-model cost, from the `--by month,model` run).

Run rate: both variants together cost $324.11 over November 1-10, about
**$970 per 30 days**. October (24 days) ran at about $650 per 30 days.

Over the whole window subagents are 2% (Opus) and 4% (Fable) of the
total. The exception is director-fable in November: $9.14 of $51.76, about
18%, because the director itself made few calls that month while it
launched many analyst subagents.

## What drives the cost

Director-model calls only (the `main` rows):

| Month | Variant | Calls | Avg cached context read per call | Avg cache write per call | Share: cache reads / cache writes / output |
|---|---|---:|---:|---:|---|
| 2026-10 | director-opus | 5,746 | 117k | 2.9k | 42% / 43% / 15% |
| 2026-11 | director-opus | 3,182 | 196k | 4.4k | 47% / 42% / 11% |
| 2026-10 | director-fable | 1,352 | 191k | 3.8k | 33% / 52% / 15% |
| 2026-11 | director-fable | 210 | 140k | 7.1k | 17% / 68% / 15% |

Uncached input is under 0.2% of cost in every row.

- **Cache reads are 97% of input tokens.** Every turn re-reads the whole
  conversation. The context a director carries is the main lever: cost per
  call scales with it, and November's Opus sessions read 196k per call
  against 117k in October.
- **Cache writes cost as much as cache reads.** Claude Code writes its
  cache with the 1-hour TTL (the totals only reconcile at the 1h write
  rate, 2x base input). Each call writes the new turn plus whatever fell
  out of cache. An API-based director that uses the 5-minute TTL pays
  1.25x instead of 2x base input on writes, but loses the cache after
  five idle minutes; a director that waits on rooms for long stretches
  would then re-write its whole context on the next turn.
- **Cache-read discount differs by model.** Fable 5.1/5.2 read cache at
  0.025x base input, Opus 5.5 at 0.05x. At list prices Fable 5.2 is
  2x Opus 5.5 per token on input, writes and output, but only the same
  $0.20/MTok on cache reads, so the read-heavy share narrows the gap.
- **Output is 11-15%.** Shorter messages help only at the margin.
- **Fable 5.2 is 20% cheaper than Fable 5.1** on every column, so the
  October Fable figures overstate what the same work costs today.

## Claude Code's own figure is much lower

Claude Code's cost-state rows (whole sessions) report $134.19 for the
director-opus sessions and $84.23 for director-fable, against $597.79 and
$248.95 at list prices. This was not investigated; do not use the
Claude-reported figure as an API estimate without finding out why it
differs.

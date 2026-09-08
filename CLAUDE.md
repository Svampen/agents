# CLAUDE.md

Personal agent definitions for Claude Code and OpenCode, plus the tooling
to measure whether they pay off. The premise: one capable agent you talk
to normally (the orchestrator) that delegates bulk reading, substantial
implementation, git chores and review to cheaper subagents running in
their own fresh contexts.

This file is about working *in this repo*. The delegation rules the
orchestrator follows live in `agents/claude/orchestrator.md`.

## Layout

    agents/
      claude/            # Claude Code agent definitions (installed to ~/.claude/agents)
        orchestrator.md  #   main-session agent: `claude --agent orchestrator`
        explore.md       #   haiku, read-only research
        coder.md         #   sonnet, implementation + build/test
        scribe.md        #   haiku, git/PR chores, no source edits
        reviewer.md      #   sonnet, read-only review with a structured report
      opencode/          # (next) OpenCode roster, one profile per provider
    tools/harness-cost/  # Rust CLI: period usage reports + per-run post-mortems
                         #   for Claude Code and opencode, built on skein-harness
    docs/claude-agents.md  # the frontmatter contract as the docs state it, and the roster
    docs/HISTORY.md      # roster versions with measured results, newest first
    install.ps1 / .sh    # junction/symlink ~/.claude/agents -> agents/claude

## Rules

- **Claude Code facts come from the docs, not memory.** Frontmatter
  fields, flags, model aliases, settings keys, file locations: check
  https://code.claude.com/docs/en/sub-agents (and siblings) before
  stating or using them. `docs/claude-agents.md` records what the
  docs said and when it was checked; update the date when you re-verify.
- **Per-harness folders, no shared format.** Claude Code and OpenCode
  frontmatter differ and their tool names differ. Port ideas between the
  rosters, never the text.
- **Every roster change gets a HISTORY entry** with the reason and,
  once measured, the numbers from `harness-cost`. Prompt tuning without
  a before/after is guesswork.
- **Nothing private.** No API keys, no work-project names, no absolute
  paths from a specific machine in committed files. OpenCode config with
  inline keys is gitignored; use `{env:VAR}` references.
- **Rust, not Python, for tooling.** `tools/harness-cost` depends on the
  `skein-harness` crate from the Skein repo for all store reading; parser
  fixes go there, not here.

## Working here

    cargo run -p harness-cost -- claude report            # this month, by model
    cargo run -p harness-cost -- claude run --latest      # last session's delegation tree
    cargo run -p harness-cost -- opencode report --days 7
    cargo test -p harness-cost

The Gitea remote is the only remote; push to `main` after the checks pass.

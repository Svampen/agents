# Security

## What the guards are

- `tools/agent-guard` is a PreToolUse hook that blocks state-changing shell
  commands per agent role. It is advisory defence in depth, not a sandbox: it
  matches command text, and a determined or unlucky command can get past it.
- The hooks in `plugins/roster` (spawn checks, recall defaults) are advisory
  too. They nudge agents toward the roster's rules and do not enforce a
  security boundary.

Do not rely on either to contain an untrusted agent or prompt. Run agents with
the permissions and isolation you would want if the guards were absent.

## Reporting a problem

Open a GitHub issue on this repository. For anything sensitive, use GitHub's
private vulnerability reporting (the "Security" tab of the repository, then
"Report a vulnerability") instead of a public issue.

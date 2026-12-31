//! agent-guard — a Claude Code `PreToolUse` hook that denies
//! state-changing `Bash`/`PowerShell` commands per subagent role.
//!
//! Claude Code runs `agent-guard <role>` with the tool call as JSON on
//! stdin and reads a JSON deny decision (or nothing, to allow) from
//! stdout. All the parsing logic is pure and unit-tested in `shell`,
//! `paths` and `decide`; `run` only wires JSON in and out.
//!
//! A hook that runs too long lets the command through, so one decision has
//! a work budget (`decide::BUDGET`) and denies a command that exceeds it.
//!
//! Known gaps (documented rather than fixed, per the brief):
//! - Backtick command substitution (`` `cmd` ``) is not recursed into
//!   as such: in Bash text an unquoted backtick is simply dropped (and
//!   ends the word it is glued to), so what follows is read as part of
//!   the surrounding command (`` `rm x` `` as a command is seen, the `rm`
//!   in ``echo `rm x` `` is not), and one inside double quotes is left as
//!   data. An unbalanced quote inside a backtick substitution can hide
//!   what follows. In PowerShell it is the escape character.
//! - `$(...)` inside the body of a heredoc with an unquoted delimiter is
//!   not inspected, although the shell runs it.
//! - The contents of `<(...)` and `>(...)` are not inspected.
//! - Commands are checked both with comments skipped and with them read as
//!   ordinary text, so text in a comment can still cause a denial.
//! - Empty quoted words are dropped, which shifts what follows them
//!   (`git -C "" commit`).
//! - Quoting is read per dialect (`shell::Dialect`), but a backslash in
//!   front of a path character is still kept in words that start with a
//!   drive prefix or `$`, so the path checks see the components that
//!   Bash would in fact run together.
//! - `sed -i`/`perl -i` are denied for `readonly` and `git` unconditionally,
//!   even if every file argument happens to be a temp path — the script
//!   argument itself isn't distinguished from a path argument.
//! - Git global option parsing is best-effort: unrecognised `--flag`
//!   options are assumed to take no separate value.
//! - There is no `if`/`for`/`while`/`case` grammar. The command behind a
//!   keyword, `!`, `case` pattern or function header is judged as if it
//!   stood alone (`shell::grouping::after_keywords`), as is the inside of a
//!   PowerShell `{ }` block; where it was cut at a `)`, the whole text is
//!   judged too. A `cd` behind a keyword, after `&&`/`||` or before `||`
//!   adds a directory to check, it does not replace one, except
//!   along the `&&` chain after a plain `cd` (no `( )` in the command). For `readonly` and `git`, `cd -`, a bare `cd`,
//!   `pushd`, `popd` and a `cd` to an unresolvable argument leave the
//!   directory unknown (never temp); PowerShell's `Set-Location` and the
//!   like are not followed. Still not judged: a `case` pattern holding an
//!   unmatched `(`, a command after `param(...)` or `$x =` in PowerShell,
//!   one in a `for`/`foreach`/`switch` header and a PowerShell `( )` that
//!   is not an `if`/`while` condition. Rather than guess
//!   whether an assignment inside one of these ran, `decide::walk`
//!   stops trusting locally-assigned shell variables entirely from the
//!   first control keyword it sees in a script, falling back to the
//!   real process env (see `SimpleCommand::is_control_keyword`).
//! - For `readonly` and `git`, a variable is unknown (never temp) if the
//!   unquoted text (all of it beside `eval`, `source` and the like) mentions
//!   its name other than as a read, or once beside a trusted assignment (see
//!   `paths::distrust`). Names built at run time or split by quotes are not seen.
//!   `source`/`.` as a command and a nameref make every variable unknown; a `for` name
//!   over literal relative words is a relative file name (no `..` after it)
//!   if it is used only between its header and the next `done`. A command
//!   that names HOME other than as `$HOME` leaves `~` unknown.
//!   `NAME=$(mktemp [-d])` counts as temp unless `PATH` or `TMPDIR` is named
//!   other than as a read. A name
//!   assigned in Bash text is matched case-sensitively. A command that
//!   writes `IFS` makes every variable unknown; a prefix `IFS=` on `read`,
//!   `mapfile` or `readarray` does not count.
//! - A quoted string statement in a PowerShell block is judged as a command
//!   by its name, which denies a harmless `"timeout"` string.
//! - For `readonly` and `build`, a redirect with no command is judged.
//! - A `git config`/`branch`/`tag`/`stash list` query is recognised from
//!   literal words only (no expansion, `%` or empty quoted word, `-C` paths
//!   written with `/`), with no global option but `-C` and `--no-pager`.
//! - A `NAME=value` shell-variable assignment is only trusted for
//!   later commands when it's connected to them purely by `;`/newline
//!   (see `SimpleCommand::is_safe_assignment_position`); an assignment
//!   adjacent to `&&`/`||`/`|`/`&` on *either* side is never recorded,
//!   even in cases (e.g. `SCRATCH=x && cmd`) where a real shell would
//!   actually apply it — denying a few more commands than strictly
//!   necessary in exchange for not having to model exit-status
//!   propagation and subshell scoping.
//! - `{ ... }`/`( ... )` grouping is recognised only at the very start
//!   and end of a simple command's words (see `shell::grouping::strip_grouping_tokens`);
//!   a `;`/newline inside one still splits it into separate simple
//!   commands rather than being parsed as a unit. Every command that
//!   had a grouping token stripped is marked `grouped`, which — like a
//!   control keyword — permanently ends trust in locally-assigned
//!   variables for the rest of the script (`SimpleCommand::breaks_local_trust`),
//!   since neither this parser's model of "definitely runs" nor a
//!   subshell's variable scoping are tracked.
//! - Wrapper-argument skipping (`env`, `xargs`, `nice`, `timeout`,
//!   `sudo`, `stdbuf`, `time`) uses a per-wrapper table of its
//!   value-taking vs. no-value flags (`shell::wrappers::wrapper_flags`), in both
//!   glued (`-n10`, `--signal=KILL`) and separate-word (`-n 10`,
//!   `--signal KILL`) forms. A flag matching neither of a wrapper's
//!   sets is *not* guessed at — `skip_wrapper_args` fails closed
//!   (denies) rather than risk skipping past, or landing on, the wrong
//!   word. `env -S`/`--split-string` is the one flag that changes what
//!   the wrapper means rather than just being skipped: it's recursed
//!   into like `eval` (`env_uses_split_string`/`env_split_string_value`).
//! - `eval`/`Invoke-Expression`/`iex` are recursed into (their
//!   arguments joined and parsed as a new command, like `bash -c`),
//!   but only when they are the command word directly — `eval` reached
//!   through another wrapper this parser doesn't recognise would not be.
//! - `Start-Process` is always denied for `readonly`; this hook has no
//!   way to prove a given target/argument list is read-only, so it
//!   never tries to.
//! - Process-kill denial (`decide::kill::kill_deny_readonly`/
//!   `decide::kill::kill_by_name_or_pattern_deny`) checks `Invoke-CimMethod
//!   -MethodName Terminate`/`Delete` on its own arguments, since that's
//!   dangerous regardless of what was piped into it, but does not chase
//!   a `Get-CimInstance`/`Get-WmiObject ... | Remove-CimInstance`
//!   pipeline: telling a process-killing `Remove-CimInstance` apart from
//!   one removing an unrelated CIM instance would mean tracking the CIM
//!   class named by an earlier pipeline stage, which this hook's
//!   per-simple-command model doesn't do.
//! - `decide::root_search::recursive_root_search_deny`'s `grep`/`egrep`/`rg` check
//!   assumes the first non-flag argument is the search pattern and any
//!   argument after it is a path; a pattern supplied via `-e`/`--regexp`/
//!   `-f`/`--file` instead is not modelled specially (it happens to work
//!   out for `-e`/`--regexp`, whose value takes the pattern's usual
//!   position, but not in general). Only `-Recurse`'s abbreviations are
//!   recognised for PowerShell's `Get-ChildItem`/`gci`/`ls`/`dir` — an
//!   abbreviated or colon-form (`-Path:C:\`) `-Path`/`-LiteralPath` is
//!   not.

mod decide;
mod paths;
mod shell;

use std::collections::HashMap;

pub use decide::decide;

#[derive(serde::Deserialize)]
struct HookInput {
    tool_name: Option<String>,
    tool_input: Option<ToolInput>,
    cwd: Option<String>,
    scratchpad_dir: Option<String>,
}

#[derive(serde::Deserialize)]
struct ToolInput {
    command: Option<String>,
}

/// Parse the hook's stdin JSON, decide, and return the stdout JSON to
/// print (empty string to allow / print nothing). Never panics: bad
/// JSON or a missing command allow.
pub fn run(input: &str, role: &str, env: &HashMap<String, String>) -> String {
    let Ok(parsed) = serde_json::from_str::<HookInput>(input) else {
        return String::new();
    };
    let tool_name = parsed.tool_name.clone().unwrap_or_default();
    let Some(command) = parsed.tool_input.and_then(|t| t.command) else {
        return String::new();
    };
    let cwd = parsed.cwd.unwrap_or_default();
    match decide(
        role,
        &command,
        &cwd,
        parsed.scratchpad_dir.as_deref(),
        env,
        &tool_name,
    ) {
        Some(reason) => deny_json(&reason),
        None => String::new(),
    }
}

fn deny_json(reason: &str) -> String {
    serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> HashMap<String, String> {
        HashMap::new()
    }

    #[test]
    fn deny_shape() {
        let input =
            r#"{"tool_name":"Bash","tool_input":{"command":"rm -rf .git"},"cwd":"/home/u/repo"}"#;
        let out = run(input, "readonly", &env());
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        assert_eq!(v["hookSpecificOutput"]["permissionDecision"], "deny");
        assert!(
            v["hookSpecificOutput"]["permissionDecisionReason"]
                .as_str()
                .unwrap()
                .starts_with("agent-guard (readonly):")
        );
    }

    #[test]
    fn allow_is_empty() {
        let input =
            r#"{"tool_name":"Bash","tool_input":{"command":"cargo test"},"cwd":"/home/u/repo"}"#;
        assert_eq!(run(input, "readonly", &env()), "");
    }

    #[test]
    fn bad_json_is_empty() {
        assert_eq!(run("not json", "readonly", &env()), "");
    }

    #[test]
    fn unknown_role_is_empty() {
        let input =
            r#"{"tool_name":"Bash","tool_input":{"command":"rm -rf .git"},"cwd":"/home/u/repo"}"#;
        assert_eq!(run(input, "researcher", &env()), "");
    }

    #[test]
    fn powershell_tool_uses_same_command_field() {
        let input = r#"{"tool_name":"PowerShell","tool_input":{"command":"Remove-Item -Recurse -Force .git","description":"clean"},"cwd":"C:/repo"}"#;
        let out = run(input, "readonly", &env());
        assert!(!out.is_empty());
    }

    #[test]
    fn bash_tool_denies_unquoted_backslash_redirect() {
        // Git Bash drops the backslashes in an unquoted Windows path;
        // the file it actually creates is never the one named here.
        let input = r#"{"tool_name":"Bash","tool_input":{"command":"git diff HEAD -- x.json > C:\\Users\\u\\scratch\\x.diff"},"cwd":"C:/repo"}"#;
        let out = run(input, "git", &env());
        assert!(!out.is_empty());
    }

    #[test]
    fn powershell_tool_allows_same_unquoted_backslash_redirect() {
        // Same word, but PowerShell keeps a bare `\` as-is, so this
        // hook's unquoted-backslash check must only fire for Bash.
        let input = r#"{"tool_name":"PowerShell","tool_input":{"command":"git diff HEAD -- x.json > C:\\Users\\u\\scratch\\x.diff"},"cwd":"C:/repo"}"#;
        let out = run(input, "git", &env());
        assert_eq!(out, "");
    }

    #[test]
    fn recursive_root_search_deny_has_no_role_suffix() {
        // Unlike other checks, the root-search deny is neither
        // destructive nor a commit/state change and already carries its
        // own complete advice, so it must not get a role suffix or a
        // doubled terminal period.
        let role_suffixes = [
            "This role does not change the working tree or git state",
            "This role handles commits and pushes directly for the caller",
            "This could destroy work that version control can't recover",
        ];
        for role in ["readonly", "git", "build"] {
            let input = r#"{"tool_name":"Bash","tool_input":{"command":"find / -iname x"},"cwd":"/home/u/repo"}"#;
            let out = run(input, role, &env());
            let v: serde_json::Value = serde_json::from_str(&out).unwrap();
            let reason = v["hookSpecificOutput"]["permissionDecisionReason"]
                .as_str()
                .unwrap();
            assert!(
                reason.starts_with(&format!("agent-guard ({role}): Recursive search")),
                "role {role}: {reason}"
            );
            assert!(reason.ends_with("search there."), "role {role}: {reason}");
            assert!(!reason.ends_with("search there.."), "role {role}: {reason}");
            for suffix in role_suffixes {
                assert!(
                    !reason.contains(suffix),
                    "role {role} reason unexpectedly contains {suffix:?}: {reason}"
                );
            }
        }
    }

    #[test]
    fn other_denies_still_have_role_suffix() {
        let input =
            r#"{"tool_name":"Bash","tool_input":{"command":"rm -rf .git"},"cwd":"/home/u/repo"}"#;
        let out = run(input, "readonly", &env());
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let reason = v["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap();
        assert!(
            reason.contains("This role does not change the working tree or git state"),
            "{reason}"
        );
    }
}

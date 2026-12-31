//! Process-kill rules.

use super::git::rest_contains_ci;
use crate::shell::{self, SimpleCommand};

/// Advice shared by every kill-command deny, regardless of role: unlike
/// `reason_readonly`/`reason_git`/`reason_build`, which describe what
/// the role may not do, this is the same actionable instruction for
/// every role, so it skips the per-role suffix the way
/// `recursive_root_search_deny`'s message does.
const KILL_REASON: &str = "Stop only processes this agent itself started, by the PID it captured \
     (or TaskStop, for a command that was moved to the background) — never by name, by pattern, \
     or from a machine-wide process listing.";

fn kill_deny(role: &str) -> Option<String> {
    Some(format!("agent-guard ({role}): {KILL_REASON}"))
}

/// Case-insensitive PowerShell abbreviated-parameter-name match: does
/// `arg` look like `-<prefix>` where `<prefix>` is a non-empty prefix
/// of one of `names` (PowerShell resolves any unambiguous prefix of a
/// parameter name, e.g. `-n`/`-Na`/`-Name` all bind `Stop-Process`'s
/// `-Name`, which is itself aliased to `-ProcessName`)? Mirrors
/// `ls_dir_has_recurse_flag`'s `-Recurse` matching for the same reason.
fn ps_param_is(arg: &str, names: &[&str]) -> bool {
    arg.starts_with('-') && {
        let rest = arg[1..].to_lowercase();
        !rest.is_empty() && names.iter().any(|n| n.starts_with(rest.as_str()))
    }
}

/// Does `args` bind `-MethodName` (by word, not by abbreviation — this
/// hook only checks the common two-word form) to `Terminate`/`Delete`?
/// Used for `Invoke-CimMethod`, which is dangerous purely from its own
/// arguments regardless of what CIM instance was piped into it.
fn invoke_cim_terminate_deny(args: &[String]) -> bool {
    args.iter().enumerate().any(|(i, a)| {
        ps_param_is(a, &["methodname"])
            && matches!(
                args.get(i + 1).map(|v| v.as_str()),
                Some(v) if v.eq_ignore_ascii_case("terminate") || v.eq_ignore_ascii_case("delete")
            )
    })
}

/// Does `args` look like `wmic process ... terminate`/`... delete` —
/// a query-and-kill in one command, always by name or WQL filter
/// rather than a PID this hook could single out as safe?
fn wmic_process_kill(args: &[String]) -> bool {
    rest_contains_ci(args, "process")
        && (rest_contains_ci(args, "terminate") || rest_contains_ci(args, "delete"))
}

/// Every process-kill command and alias this hook knows of. `readonly`
/// denies all of these outright — this role never needs to stop a
/// process at all, so there's no by-PID exception the way `git`/`build`
/// get (see `kill_by_name_or_pattern_deny`). `kill` covers both Bash's
/// own command and PowerShell's alias for `Stop-Process`; `spps` is
/// `Stop-Process`'s own alias.
const KILL_CMDS_ALL: &[&str] = &[
    "kill",
    "pkill",
    "killall",
    "taskkill",
    "stop-process",
    "spps",
];

pub(super) fn kill_deny_readonly(word: &str, args: &[String]) -> Option<String> {
    if KILL_CMDS_ALL.contains(&word) {
        return kill_deny("readonly");
    }
    if word == "wmic" && wmic_process_kill(args) {
        return kill_deny("readonly");
    }
    if word == "invoke-cimmethod" && invoke_cim_terminate_deny(args) {
        return kill_deny("readonly");
    }
    None
}

/// `git`/`build` may kill a process they started by its own PID (Bash
/// `kill 123`/`kill -9 123`/`kill $pid`, PowerShell `Stop-Process -Id
/// 123`, `taskkill /PID 123`) — only the always-by-name/pattern forms
/// are denied:
/// - `pkill`/`killall`, which have no by-PID mode at all;
/// - `Stop-Process`/`spps` given `-Name`/`-ProcessName`, or receiving
///   pipeline input without `-Id`/`-InputObject` (e.g. `Get-Process
///   pwsh | Stop-Process`) — the incident this guards against;
/// - `taskkill /IM`/`-im` or `/FI`/`-fi` (case-insensitive);
/// - `wmic process ... terminate`/`... delete`.
pub(super) fn kill_by_name_or_pattern_deny(
    sc: &SimpleCommand,
    word: &str,
    args: &[String],
    role: &str,
) -> Option<String> {
    match word {
        "pkill" | "killall" => return kill_deny(role),
        "stop-process" | "spps" => {
            if args
                .iter()
                .any(|a| ps_param_is(a, &["name", "processname"]))
            {
                return kill_deny(role);
            }
            let has_direct_target = args
                .iter()
                .any(|a| ps_param_is(a, &["id"]) || ps_param_is(a, &["inputobject"]));
            if sc.sep_before == shell::Sep::Pipe && !has_direct_target {
                return kill_deny(role);
            }
        }
        "taskkill" => {
            let by_name_or_filter = args.iter().any(|a| {
                a.eq_ignore_ascii_case("/im")
                    || a.eq_ignore_ascii_case("-im")
                    || a.eq_ignore_ascii_case("/fi")
                    || a.eq_ignore_ascii_case("-fi")
            });
            if by_name_or_filter {
                return kill_deny(role);
            }
        }
        "wmic" if wmic_process_kill(args) => return kill_deny(role),
        _ => {}
    }
    None
}

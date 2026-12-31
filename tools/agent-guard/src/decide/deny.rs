//! Deny checks and reason texts used by more than one role.

use super::targets::path_args;
use crate::shell::SimpleCommand;

/// What Git Bash actually names the file once every backslash that
/// fell outside quoting is dropped: Bash treats a bare `\` as an
/// escape character and removes it, keeping only the character that
/// followed — e.g. `C:\Users\u\arch.diff` becomes `C:Usersuarch.diff`.
fn drop_unquoted_backslashes(word: &str) -> String {
    word.chars().filter(|&c| c != '\\').collect()
}

/// Deny a redirect target, `tee` argument, or path argument of an
/// already-tracked file-changing command (`file_changing_cmds`) that is
/// an unquoted word containing a `\` — only when `tool_name` is
/// `"Bash"`. Git Bash silently drops such a backslash rather than
/// keeping it as a literal Windows path separator, so the file the
/// shell actually touches is never the one the word names (it lands,
/// mangled, in the working directory). PowerShell keeps a bare
/// backslash as-is, so this never applies to the PowerShell tool.
pub(super) fn unquoted_backslash_deny(
    sc: &SimpleCommand,
    word: &str,
    args: &[String],
    file_changing_cmds: &[&str],
    tool_name: &str,
    reason: fn(&str) -> String,
) -> Option<String> {
    if tool_name != "Bash" {
        return None;
    }
    let redirects = sc.redirect_spelled.iter();
    for (target, &backslash) in redirects.zip(&sc.redirect_unquoted_backslash) {
        if backslash {
            return Some(reason(&unquoted_backslash_what(target)));
        }
    }
    if file_changing_cmds.contains(&word) {
        let flags = sc.args_unquoted_backslash();
        for (idx, _) in path_args(word, args) {
            if flags.get(idx).copied().unwrap_or(false) {
                return Some(reason(&unquoted_backslash_what(&sc.args_spelled()[idx])));
            }
        }
    }
    None
}

fn unquoted_backslash_what(word: &str) -> String {
    let produced = drop_unquoted_backslashes(word);
    format!(
        "Git Bash drops unquoted backslashes, so `{word}` means `{produced}` relative to \
         the working directory, not the Windows path. Use forward slashes (C:/Users/... or \
         /c/Users/...) or quote the path"
    )
}

/// `sc.command_word()` came back empty because `sc` is nothing but
/// wrapper words (`sudo`, `xargs env`, `eval` with no argument, ...) with no
/// target this parser could find — deny rather than silently allow an
/// unidentifiable wrapped command. Returns `None` (allow) for the
/// unrelated case of a genuinely empty/assignment-only command.
pub(super) fn wrapper_deny(sc: &SimpleCommand, reason: fn(&str) -> String) -> Option<String> {
    if sc.wrapper_without_target() {
        Some(reason(&format!(
            "`{}` wraps a command this hook can't identify",
            sc.raw
        )))
    } else {
        None
    }
}

pub(super) fn reason_readonly(what: &str) -> String {
    format!(
        "agent-guard (readonly): {what}. This role does not change the working tree or git state. \
         Build fixtures in the scratchpad instead, or report it as a question."
    )
}

pub(super) fn reason_git(what: &str) -> String {
    format!(
        "agent-guard (git): {what}. This role handles commits and pushes directly for the caller — \
         report it to the caller instead of running it yourself."
    )
}

pub(super) fn reason_build(what: &str) -> String {
    format!(
        "agent-guard (build): {what}. This could destroy work that version control can't recover — \
         ask the caller before running it."
    )
}

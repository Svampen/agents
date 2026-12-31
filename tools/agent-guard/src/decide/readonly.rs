//! The `readonly` role.

use super::deny::{reason_readonly, unquoted_backslash_deny, wrapper_deny};
use super::git::{git_readonly_check, parse_git};
use super::kill::kill_deny_readonly;
use super::root_search::recursive_root_search_deny;
use super::targets::{all_temp, edits_in_place, is_redirect_ok};
use super::walk;
use std::collections::HashMap;

use crate::shell::{Dialect, SimpleCommand};

pub(super) const READONLY_STATE_CMDS: &[&str] = &[
    "rm",
    "rmdir",
    "unlink",
    "mv",
    "cp",
    "touch",
    "mkdir",
    "truncate",
    "tee",
    "ln",
    "chmod",
    "dd",
    "del",
    "erase",
    "rd",
    "move",
    "copy",
    "ren",
    "remove-item",
    "ri",
    "move-item",
    "mi",
    "copy-item",
    "cpi",
    "rename-item",
    "new-item",
    "ni",
    "md",
    "set-content",
    "sc",
    "add-content",
    "ac",
    "clear-content",
    "out-file",
    "set-itemproperty",
];

pub(super) fn decide_readonly(
    command: &str,
    cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    tool_name: &str,
) -> Option<String> {
    let check =
        |sc: &SimpleCommand, cur_cwd: &str, env: &HashMap<String, String>| -> Option<String> {
            let outside = || {
                let mut targets = sc.redirect_targets.iter();
                targets
                    .any(|t| !is_redirect_ok(t, cur_cwd, scratchpad, env))
                    .then(|| {
                        reason_readonly(&format!(
                            "`{}` redirects output outside the scratchpad",
                            sc.raw
                        ))
                    })
            };
            // A redirect alone still creates or empties its file.
            let Some(word) = sc.command_word() else {
                return unquoted_backslash_deny(sc, "", &[], &[], tool_name, reason_readonly)
                    .or_else(outside)
                    .or_else(|| wrapper_deny(sc, reason_readonly));
            };
            let args = sc.args();

            if let Some(r) = unquoted_backslash_deny(
                sc,
                &word,
                args,
                READONLY_STATE_CMDS,
                tool_name,
                reason_readonly,
            ) {
                return Some(r);
            }
            if let Some(r) =
                recursive_root_search_deny(&word, args, cur_cwd, env, tool_name, "readonly")
            {
                return Some(r);
            }
            if edits_in_place(&word, args) {
                return Some(reason_readonly(&format!(
                    "`{}` edits a file in place",
                    sc.raw
                )));
            }
            if word == "start-process" {
                // Launches a new process; this hook can't prove the
                // target and its arguments are read-only, so it never
                // treats any invocation as "clearly read-only" — the safe
                // direction, matching the rest of this module.
                return Some(reason_readonly(&format!(
                    "`{}` starts a new process",
                    sc.raw
                )));
            }
            if let Some(r) = kill_deny_readonly(&word, args) {
                return Some(r);
            }
            if READONLY_STATE_CMDS.contains(&word.as_str())
                && !all_temp(&word, args, cur_cwd, scratchpad, env)
            {
                return Some(reason_readonly(&format!(
                    "`{}` changes files outside the scratchpad",
                    sc.raw
                )));
            }
            if word == "git"
                && let Some(g) = parse_git(args)
                && let Some(r) =
                    git_readonly_check(&g, cur_cwd, scratchpad, env, &sc.raw, tool_name)
            {
                return Some(r);
            }
            outside()
        };
    walk(
        command,
        Dialect::from_tool_name(tool_name),
        cwd,
        env,
        &check,
        reason_readonly,
        true,
    )
}

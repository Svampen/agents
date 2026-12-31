//! The `build` role.

use super::deny::{reason_build, unquoted_backslash_deny, wrapper_deny};
use super::git::{git_build_check, parse_git};
use super::kill::kill_by_name_or_pattern_deny;
use super::root_search::recursive_root_search_deny;
use super::targets::{has_recursive_flag, is_whole_tree_target, path_args, touches_git_dir};
use super::walk;
use std::collections::HashMap;

use crate::shell::{Dialect, SimpleCommand};

pub(super) fn decide_build(
    command: &str,
    cwd: &str,
    _scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    tool_name: &str,
) -> Option<String> {
    let delete_move_cmds = [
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
    ];
    let check = |sc: &SimpleCommand,
                 cur_cwd: &str,
                 env: &HashMap<String, String>|
     -> Option<String> {
        let into_git = || {
            let mut targets = sc.redirect_targets.iter();
            targets
                .any(|t| touches_git_dir(t, cur_cwd, env))
                .then(|| reason_build(&format!("`{}` redirects into `.git`", sc.raw)))
        };
        let Some(word) = sc.command_word() else {
            return into_git().or_else(|| wrapper_deny(sc, reason_build));
        };
        let args = sc.args();

        if let Some(r) =
            unquoted_backslash_deny(sc, &word, args, &delete_move_cmds, tool_name, reason_build)
        {
            return Some(r);
        }
        if let Some(r) = recursive_root_search_deny(&word, args, cur_cwd, env, tool_name, "build") {
            return Some(r);
        }
        if let Some(r) = kill_by_name_or_pattern_deny(sc, &word, args, "build") {
            return Some(r);
        }
        if delete_move_cmds.contains(&word.as_str()) {
            for (_, p) in path_args(&word, args) {
                if touches_git_dir(p, cur_cwd, env) {
                    return Some(reason_build(&format!("`{}` touches `.git`", sc.raw)));
                }
            }
            if has_recursive_flag(args) {
                for (_, p) in path_args(&word, args) {
                    if is_whole_tree_target(p, cur_cwd, env) {
                        return Some(reason_build(&format!(
                            "`{}` recursively deletes the whole working tree",
                            sc.raw
                        )));
                    }
                }
            }
        }
        if let Some(r) = into_git() {
            return Some(r);
        }
        if word == "git"
            && let Some(g) = parse_git(args)
            && let Some(r) = git_build_check(&g, cur_cwd, &sc.raw)
        {
            return Some(r);
        }
        None
    };
    walk(
        command,
        Dialect::from_tool_name(tool_name),
        cwd,
        env,
        &check,
        reason_build,
        false,
    )
}

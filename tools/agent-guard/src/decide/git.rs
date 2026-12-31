//! Parsing a `git` command line, and the rules of the `git` and `build` roles for it.

use super::deny::{
    reason_build, reason_git, reason_readonly, unquoted_backslash_deny, wrapper_deny,
};
use super::git_query::git_query;
use super::kill::kill_by_name_or_pattern_deny;
use super::readonly::READONLY_STATE_CMDS;
use super::root_search::recursive_root_search_deny;
use super::targets::{all_temp, edits_in_place};
use super::walk;
use std::collections::HashMap;

use crate::paths;
use crate::shell::{Dialect, SimpleCommand};

pub(super) struct GitInvocation {
    global_dir: Option<String>,
    pub(super) subcommand: String,
    pub(super) rest: Vec<String>,
}

pub(super) fn parse_git(args: &[String]) -> Option<GitInvocation> {
    let mut i = 0usize;
    let mut global_dir = None;
    while i < args.len() && args[i].starts_with('-') {
        let a = args[i].as_str();
        match a {
            "-C" => {
                global_dir = args.get(i + 1).cloned();
                i += 2;
            }
            "-c" => i += 2,
            "--git-dir" | "--work-tree" | "--namespace" | "--exec-path" | "--config-env" => i += 2,
            _ if a.starts_with("--") && a.contains('=') => i += 1,
            _ if a.starts_with("--") => i += 1,
            _ => i += 1,
        }
    }
    let subcommand = args.get(i)?.to_lowercase();
    let rest = args.get(i + 1..).unwrap_or_default().to_vec();
    Some(GitInvocation {
        global_dir,
        subcommand,
        rest,
    })
}

pub(super) fn rest_contains_ci(rest: &[String], needle: &str) -> bool {
    rest.iter().any(|a| a.eq_ignore_ascii_case(needle))
}

fn push_force(rest: &[String]) -> bool {
    rest.iter().any(|a| {
        a.eq_ignore_ascii_case("-f")
            || a.eq_ignore_ascii_case("--force")
            || a.eq_ignore_ascii_case("--force-with-lease")
            || a.eq_ignore_ascii_case("--force-if-includes")
            || a.starts_with('+')
    })
}

pub(super) fn git_readonly_check(
    g: &GitInvocation,
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    raw: &str,
    tool_name: &str,
) -> Option<String> {
    let dir_check = |explicit: Option<&str>| -> Option<String> {
        let dir = explicit.or(g.global_dir.as_deref()).unwrap_or(cur_cwd);
        if paths::is_temp_path(dir, cur_cwd, scratchpad, env) {
            None
        } else {
            Some(reason_readonly(&format!(
                "`{raw}` changes git state outside the scratchpad"
            )))
        }
    };
    match g.subcommand.as_str() {
        "init" => {
            let explicit = g.rest.iter().find(|a| !a.starts_with('-'));
            return dir_check(explicit.map(|s| s.as_str()));
        }
        "clone" => {
            let explicit = g
                .rest
                .iter()
                .rev()
                .find(|a| !a.starts_with('-') && !a.contains("://") && !a.ends_with(".git"));
            return dir_check(explicit.map(|s| s.as_str()));
        }
        sub @ ("config" | "branch" | "tag" | "stash")
            if git_query(raw, sub, tool_name == "PowerShell") =>
        {
            return None;
        }
        "worktree" => {
            if !matches!(
                g.rest.first().map(|s| s.to_lowercase()).as_deref(),
                Some("add") | Some("remove") | Some("move") | Some("prune")
            ) {
                return None;
            }
        }
        "remote" => {
            if !matches!(
                g.rest.first().map(|s| s.to_lowercase()).as_deref(),
                Some("add") | Some("remove") | Some("rm") | Some("rename") | Some("set-url")
            ) {
                return None;
            }
        }
        "notes" => {
            if !matches!(
                g.rest.first().map(|s| s.to_lowercase()).as_deref(),
                Some("add") | Some("remove")
            ) {
                return None;
            }
        }
        "submodule" => {
            if !matches!(
                g.rest.first().map(|s| s.to_lowercase()).as_deref(),
                Some("update") | Some("add") | Some("deinit")
            ) {
                return None;
            }
        }
        "config" | "branch" | "tag" | "add" | "commit" | "stash" | "checkout" | "switch"
        | "restore" | "reset" | "clean" | "rebase" | "merge" | "pull" | "push" | "cherry-pick"
        | "revert" | "am" | "apply" | "rm" | "mv" | "update-ref" | "gc" | "prune"
        | "filter-branch" => {}
        _ => return None,
    }
    Some(reason_readonly(&format!("`{raw}` changes git state")))
}

pub(super) fn decide_git(
    command: &str,
    cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    tool_name: &str,
) -> Option<String> {
    let excluded = [
        "mkdir",
        "touch",
        "cp",
        "new-item",
        "ni",
        "md",
        "copy-item",
        "cpi",
    ];
    let check =
        |sc: &SimpleCommand, cur_cwd: &str, env: &HashMap<String, String>| -> Option<String> {
            let Some(word) = sc.command_word() else {
                return wrapper_deny(sc, reason_git);
            };
            let args = sc.args();

            // Unlike the scratchpad-boundary check below, this ignores
            // `excluded`: even a command the git role may freely run
            // outside the scratchpad (`mkdir`, `cp`, ...) still shouldn't
            // silently land in a mangled path when its argument was meant
            // to be a Windows path.
            if let Some(r) =
                unquoted_backslash_deny(sc, &word, args, READONLY_STATE_CMDS, tool_name, reason_git)
            {
                return Some(r);
            }
            if let Some(r) = recursive_root_search_deny(&word, args, cur_cwd, env, tool_name, "git")
            {
                return Some(r);
            }
            if edits_in_place(&word, args) {
                return Some(reason_git(&format!("`{}` edits a file in place", sc.raw)));
            }
            if let Some(r) = kill_by_name_or_pattern_deny(sc, &word, args, "git") {
                return Some(r);
            }
            if READONLY_STATE_CMDS.contains(&word.as_str())
                && !excluded.contains(&word.as_str())
                && !all_temp(&word, args, cur_cwd, scratchpad, env)
            {
                return Some(reason_git(&format!(
                    "`{}` changes files outside the scratchpad",
                    sc.raw
                )));
            }
            if word == "git"
                && let Some(g) = parse_git(args)
                && let Some(r) = git_scribe_check(&g, cur_cwd, scratchpad, env, &sc.raw)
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
        reason_git,
        true,
    )
}

fn git_scribe_check(
    g: &GitInvocation,
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    raw: &str,
) -> Option<String> {
    let deny = |what: &str| Some(reason_git(&format!("`{raw}` {what}")));
    match g.subcommand.as_str() {
        "init" => {
            let explicit = g.rest.iter().find(|a| !a.starts_with('-'));
            // A relative `<dir>` is relative to `-C`, itself to the cwd.
            let base = paths::resolve(g.global_dir.as_deref().unwrap_or("."), cur_cwd, env);
            let dir = explicit.map_or(".", |s| s.as_str());
            if !paths::is_temp_path(dir, &base, scratchpad, env) {
                return deny("initialises a repo outside the scratchpad");
            }
        }
        "clean" if !(rest_contains_ci(&g.rest, "-n") || rest_contains_ci(&g.rest, "--dry-run")) => {
            return deny("discards untracked files");
        }
        "reset"
            if (rest_contains_ci(&g.rest, "--hard")
                || rest_contains_ci(&g.rest, "--merge")
                || rest_contains_ci(&g.rest, "--keep")) =>
        {
            return deny("discards working tree changes");
        }
        "push" if push_force(&g.rest) => {
            return deny("force-pushes");
        }
        "branch" => {
            // git's short flags are case-sensitive: `-d` is a safe delete,
            // `-D` is `--delete --force`. Long options are matched
            // case-insensitively and by prefix because git accepts abbreviations.
            let shorts: Vec<&str> = g
                .rest
                .iter()
                .map(|a| a.as_str())
                .filter(|a| a.starts_with('-') && !a.starts_with("--") && a.len() > 1)
                .collect();
            let has_delete = shorts.iter().any(|a| a.contains('d'))
                || g.rest.iter().any(|a| {
                    let l = a.to_ascii_lowercase();
                    l.len() >= "--d".len() && "--delete".starts_with(&l)
                });
            let has_force = shorts.iter().any(|a| a.contains('f'))
                || g.rest.iter().any(|a| {
                    let l = a.to_ascii_lowercase();
                    l.len() >= "--forc".len() && "--force".starts_with(&l)
                });
            if shorts.iter().any(|a| a.contains('D')) || (has_delete && has_force) {
                return deny("force-deletes a branch");
            }
        }
        "stash" => return deny("stashes working tree changes"),
        "checkout" => {
            let has_dashdash = g.rest.iter().any(|a| a == "--");
            let whole_tree = g.rest.len() == 1 && g.rest[0] == ".";
            if has_dashdash || whole_tree {
                return deny("discards working tree changes");
            }
        }
        "restore" if !rest_contains_ci(&g.rest, "--staged") => {
            return deny("discards working tree changes");
        }
        "update-ref" if rest_contains_ci(&g.rest, "-d") => {
            return deny("deletes a ref");
        }
        "worktree" => {
            if matches!(
                g.rest.first().map(|s| s.to_lowercase()).as_deref(),
                Some("remove")
            ) {
                return deny("removes a worktree");
            }
        }
        "filter-branch" => return deny("rewrites history"),
        _ => {}
    }
    None
}

pub(super) fn git_build_check(g: &GitInvocation, cur_cwd: &str, raw: &str) -> Option<String> {
    let deny = |what: &str| Some(reason_build(&format!("`{raw}` {what}")));
    match g.subcommand.as_str() {
        "init" => {
            let explicit = g.rest.iter().find(|a| !a.starts_with('-'));
            // Not the guard's own cwd: join onto the command's, then `-C`.
            let dir = std::path::Path::new(cur_cwd)
                .join(g.global_dir.as_deref().unwrap_or(""))
                .join(explicit.map_or("", |s| s.as_str()));
            let already_repo = dir.join(".git").exists();
            if already_repo {
                return deny("would re-initialise an existing repo");
            }
        }
        "clean" => {
            let dry_run = rest_contains_ci(&g.rest, "-n")
                || rest_contains_ci(&g.rest, "--dry-run")
                || short_flags_contain(&g.rest, &['n']);
            let destructive = short_flags_contain(&g.rest, &['x', 'd'])
                || rest_contains_ci(&g.rest, "-x")
                || rest_contains_ci(&g.rest, "-d");
            if destructive && !dry_run {
                return deny("removes untracked and ignored files");
            }
        }
        "reset" if rest_contains_ci(&g.rest, "--hard") => {
            return deny("discards working tree changes");
        }
        "push" if push_force(&g.rest) => {
            return deny("force-pushes");
        }
        "checkout" => {
            let mut rest = g.rest.clone();
            if rest.first().map(|s| s.as_str()) == Some("--") {
                rest.remove(0);
            }
            if rest == ["."] {
                return deny("discards the whole working tree");
            }
        }
        "restore"
            if g.rest
                .iter()
                .filter(|a| !a.starts_with('-'))
                .collect::<Vec<_>>()
                == vec![&".".to_string()] =>
        {
            return deny("discards the whole working tree");
        }
        _ => {}
    }
    let _ = cur_cwd;
    None
}

fn short_flags_contain(args: &[String], flags: &[char]) -> bool {
    args.iter().any(|a| {
        a.starts_with('-') && !a.starts_with("--") && a[1..].chars().any(|c| flags.contains(&c))
    })
}

//! Per-role rules: which shell commands are state-changing enough to
//! deny outright. `decide` is the single pure entry point; everything
//! else is private plumbing built on `shell::parse` and `paths`.

use std::collections::HashMap;

use crate::paths;
use crate::shell::{self, SimpleCommand};

/// Decide whether `command` should be denied for `role`. `None` means
/// allow (including for unrecognised roles — the caller allows by
/// default on those too).
pub fn decide(
    role: &str,
    command: &str,
    cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
) -> Option<String> {
    match role {
        "readonly" => decide_readonly(command, cwd, scratchpad, env),
        "git" => decide_git(command, cwd, scratchpad, env),
        "build" => decide_build(command, cwd, scratchpad, env),
        _ => None,
    }
}

/// Walk every simple command in `command` (and recursively, everything
/// pulled from `$(...)`/`-c` arguments), tracking `cd` for relative
/// paths within the same top-level command, calling `check` on each.
fn walk(
    command: &str,
    cwd: &str,
    env: &HashMap<String, String>,
    check: &dyn Fn(&SimpleCommand, &str) -> Option<String>,
) -> Option<String> {
    let parsed = shell::parse(command);
    let mut cur_cwd = cwd.to_string();
    for sc in &parsed.simple_commands {
        if let Some(reason) = check(sc, &cur_cwd) {
            return Some(reason);
        }
        if sc.command_word().as_deref() == Some("cd")
            && let Some(dir) = sc.args().first()
            && !dir.starts_with('-')
        {
            cur_cwd = paths::resolve(dir, &cur_cwd, env);
        }
    }
    for r in &parsed.recurse {
        if let Some(reason) = walk(r, cwd, env, check) {
            return Some(reason);
        }
    }
    None
}

fn path_args(args: &[String]) -> Vec<&String> {
    args.iter().filter(|a| !a.starts_with('-')).collect()
}

fn all_temp(
    args: &[String],
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
) -> bool {
    let pargs = path_args(args);
    if pargs.is_empty() {
        return false;
    }
    pargs
        .iter()
        .all(|p| paths::is_temp_path(p, cur_cwd, scratchpad, env))
}

fn is_redirect_ok(
    target: &str,
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
) -> bool {
    let t = target.trim();
    if t.eq_ignore_ascii_case("/dev/null")
        || t.eq_ignore_ascii_case("nul")
        || t.eq_ignore_ascii_case("$null")
        || t == "&1"
        || t == "&2"
    {
        return true;
    }
    paths::is_temp_path(t, cur_cwd, scratchpad, env)
}

/// Does a normalised path have a `.git` path component anywhere?
fn touches_git_dir(path: &str, cur_cwd: &str, env: &HashMap<String, String>) -> bool {
    let resolved = paths::resolve(path, cur_cwd, env);
    resolved
        .split('/')
        .any(|part| part.eq_ignore_ascii_case(".git"))
}

fn has_recursive_flag(args: &[String]) -> bool {
    args.iter().any(|a| {
        if a.eq_ignore_ascii_case("--recursive") || a.eq_ignore_ascii_case("-recurse") {
            return true;
        }
        if a.starts_with('-') && !a.starts_with("--") {
            return a[1..].chars().any(|c| c == 'r' || c == 'R');
        }
        false
    })
}

fn is_whole_tree_target(path: &str, cur_cwd: &str, env: &HashMap<String, String>) -> bool {
    let p = path.trim();
    if matches!(p, "." | ".." | "*" | "/" | "~" | "$HOME" | "${HOME}") {
        return true;
    }
    let norm = p.replace('\\', "/").to_lowercase();
    if norm.len() <= 3 && norm.ends_with(':') || norm.len() <= 3 && norm.ends_with(":/") {
        // C: or C:/
        if norm.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            return true;
        }
    }
    if norm.len() == 2 && norm.starts_with('/') && norm.as_bytes()[1].is_ascii_alphabetic() {
        // /c (git-bash drive shorthand)
        return true;
    }
    let home = paths::resolve(p, cur_cwd, env);
    for var in ["HOME", "USERPROFILE"] {
        if let Some(v) = env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(var))
            .map(|(_, v)| v)
            && home == paths::resolve(v, cur_cwd, env)
        {
            return true;
        }
    }
    false
}

struct GitInvocation {
    global_dir: Option<String>,
    subcommand: String,
    rest: Vec<String>,
}

fn parse_git(args: &[String]) -> Option<GitInvocation> {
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
            "--git-dir" | "--work-tree" | "--namespace" | "--exec-path" => i += 2,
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

fn rest_contains_ci(rest: &[String], needle: &str) -> bool {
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

const READONLY_STATE_CMDS: &[&str] = &[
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

fn decide_readonly(
    command: &str,
    cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
) -> Option<String> {
    let check = |sc: &SimpleCommand, cur_cwd: &str| -> Option<String> {
        let word = sc.command_word()?;
        let args = sc.args();

        if (word == "sed" || word == "perl")
            && args
                .iter()
                .any(|a| a == "-i" || (a.starts_with("-i") && !a.starts_with("--")))
        {
            return Some(reason_readonly(&format!(
                "`{}` edits a file in place",
                sc.raw
            )));
        }
        if READONLY_STATE_CMDS.contains(&word.as_str()) && !all_temp(args, cur_cwd, scratchpad, env)
        {
            return Some(reason_readonly(&format!(
                "`{}` changes files outside the scratchpad",
                sc.raw
            )));
        }
        if word == "git"
            && let Some(g) = parse_git(args)
            && let Some(r) = git_readonly_check(&g, cur_cwd, scratchpad, env, &sc.raw)
        {
            return Some(r);
        }
        for target in &sc.redirect_targets {
            if !is_redirect_ok(target, cur_cwd, scratchpad, env) {
                return Some(reason_readonly(&format!(
                    "`{}` redirects output outside the scratchpad",
                    sc.raw
                )));
            }
        }
        None
    };
    walk(command, cwd, env, &check)
}

fn git_readonly_check(
    g: &GitInvocation,
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    raw: &str,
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
        "tag" => {
            let allowed = g.rest.is_empty() || g.rest == ["-l"] || g.rest == ["--list"];
            if allowed {
                return None;
            }
        }
        "branch" => {
            let allowed_flags = ["-a", "-r", "--list", "-l", "--show-current", "-v", "-vv"];
            if g.rest.is_empty() || g.rest.iter().all(|t| allowed_flags.contains(&t.as_str())) {
                return None;
            }
            if matches!(
                g.rest.first().map(|s| s.as_str()),
                Some("--contains") | Some("--merged")
            ) {
                return None;
            }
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
        "config" => {
            if g.rest
                .iter()
                .any(|a| a == "--list" || a == "-l" || a.starts_with("--get"))
            {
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
        "add" | "commit" | "stash" | "checkout" | "switch" | "restore" | "reset" | "clean"
        | "rebase" | "merge" | "pull" | "push" | "cherry-pick" | "revert" | "am" | "apply"
        | "rm" | "mv" | "update-ref" | "gc" | "prune" | "filter-branch" => {}
        _ => return None,
    }
    Some(reason_readonly(&format!("`{raw}` changes git state")))
}

fn decide_git(
    command: &str,
    cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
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
    let check = |sc: &SimpleCommand, cur_cwd: &str| -> Option<String> {
        let word = sc.command_word()?;
        let args = sc.args();

        if (word == "sed" || word == "perl")
            && args
                .iter()
                .any(|a| a == "-i" || (a.starts_with("-i") && !a.starts_with("--")))
        {
            return Some(reason_git(&format!("`{}` edits a file in place", sc.raw)));
        }
        if READONLY_STATE_CMDS.contains(&word.as_str())
            && !excluded.contains(&word.as_str())
            && !all_temp(args, cur_cwd, scratchpad, env)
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
    walk(command, cwd, env, &check)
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
            let dir = explicit
                .map(|s| s.as_str())
                .or(g.global_dir.as_deref())
                .unwrap_or(cur_cwd);
            if !paths::is_temp_path(dir, cur_cwd, scratchpad, env) {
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
            let has_delete_force = rest_contains_ci(&g.rest, "--delete")
                && (rest_contains_ci(&g.rest, "--force") || rest_contains_ci(&g.rest, "-f"));
            if rest_contains_ci(&g.rest, "-D")
                || rest_contains_ci(&g.rest, "-df")
                || rest_contains_ci(&g.rest, "-fd")
                || has_delete_force
            {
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

fn decide_build(
    command: &str,
    cwd: &str,
    _scratchpad: Option<&str>,
    env: &HashMap<String, String>,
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
    let check = |sc: &SimpleCommand, cur_cwd: &str| -> Option<String> {
        let word = sc.command_word()?;
        let args = sc.args();

        if delete_move_cmds.contains(&word.as_str()) {
            for p in path_args(args) {
                if touches_git_dir(p, cur_cwd, env) {
                    return Some(reason_build(&format!("`{}` touches `.git`", sc.raw)));
                }
            }
            if has_recursive_flag(args) {
                for p in path_args(args) {
                    if is_whole_tree_target(p, cur_cwd, env) {
                        return Some(reason_build(&format!(
                            "`{}` recursively deletes the whole working tree",
                            sc.raw
                        )));
                    }
                }
            }
        }
        for target in &sc.redirect_targets {
            if touches_git_dir(target, cur_cwd, env) {
                return Some(reason_build(&format!("`{}` redirects into `.git`", sc.raw)));
            }
        }
        if word == "git"
            && let Some(g) = parse_git(args)
            && let Some(r) = git_build_check(&g, cur_cwd, &sc.raw)
        {
            return Some(r);
        }
        None
    };
    walk(command, cwd, env, &check)
}

fn git_build_check(g: &GitInvocation, cur_cwd: &str, raw: &str) -> Option<String> {
    let deny = |what: &str| Some(reason_build(&format!("`{raw}` {what}")));
    match g.subcommand.as_str() {
        "init" => {
            let explicit = g.rest.iter().find(|a| !a.starts_with('-'));
            let dir = explicit
                .map(|s| s.as_str())
                .or(g.global_dir.as_deref())
                .unwrap_or(cur_cwd);
            let already_repo = std::path::Path::new(dir).join(".git").exists();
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

fn reason_readonly(what: &str) -> String {
    format!(
        "agent-guard (readonly): {what}. This role does not change the working tree or git state. \
         Build fixtures in the scratchpad instead, or report it as a question."
    )
}

fn reason_git(what: &str) -> String {
    format!(
        "agent-guard (git): {what}. This role handles commits and pushes directly for the caller — \
         report it to the caller instead of running it yourself."
    )
}

fn reason_build(what: &str) -> String {
    format!(
        "agent-guard (build): {what}. This could destroy work that version control can't recover — \
         ask the caller before running it."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    const CWD: &str = "/home/u/repo";
    const WCWD: &str = "C:\\repo";

    fn ro(cmd: &str) -> Option<String> {
        decide("readonly", cmd, CWD, None, &env(&[]))
    }
    fn ro_env(cmd: &str, e: &HashMap<String, String>) -> Option<String> {
        decide("readonly", cmd, CWD, None, e)
    }
    fn ro_scratch(cmd: &str, scratch: &str) -> Option<String> {
        decide("readonly", cmd, CWD, Some(scratch), &env(&[]))
    }
    fn git_role(cmd: &str) -> Option<String> {
        decide("git", cmd, CWD, None, &env(&[]))
    }
    fn build(cmd: &str, cwd: &str) -> Option<String> {
        decide("build", cmd, cwd, None, &env(&[]))
    }

    // --- readonly: deny ---
    #[test]
    fn readonly_denies_git_init_then_rm_rf_git() {
        assert!(ro("git init -q 2>/dev/null; mkdir -p experiments/2026-01-01-test/outputs && touch experiments/2026-01-01-test/outputs/x.png && git check-ignore -v experiments/2026-01-01-test/outputs/x.png").is_some());
    }
    #[test]
    fn readonly_denies_rm_rf_dot_git() {
        assert!(ro("rm -rf experiments/2026-01-01-test research/test.md && rm -rf .git && git status --short").is_some());
    }
    #[test]
    fn readonly_denies_remove_item_dot_git_windows() {
        assert!(
            decide(
                "readonly",
                "Remove-Item -Recurse -Force .git",
                WCWD,
                None,
                &env(&[])
            )
            .is_some()
        );
    }
    #[test]
    fn readonly_denies_git_stash() {
        assert!(ro("git stash").is_some());
    }
    #[test]
    fn readonly_denies_echo_redirect() {
        assert!(ro("echo hi > notes.txt").is_some());
    }
    #[test]
    fn readonly_denies_sed_inplace() {
        assert!(ro("sed -i 's/a/b/' README.md").is_some());
    }
    #[test]
    fn readonly_denies_bash_c_rm() {
        assert!(ro(r#"bash -c "rm -rf build""#).is_some());
    }
    #[test]
    fn readonly_denies_git_dash_c_checkout() {
        assert!(ro("git -C . checkout main").is_some());
    }

    // --- readonly: allow ---
    #[test]
    fn readonly_allows_cargo_test() {
        assert_eq!(ro("cargo test -p harness-cost 2>&1 | tail -50"), None);
    }
    #[test]
    fn readonly_allows_git_status_ignored() {
        assert_eq!(ro("git status --ignored"), None);
    }
    #[test]
    fn readonly_allows_git_check_ignore() {
        assert_eq!(ro("git check-ignore -v target/x"), None);
    }
    #[test]
    fn readonly_allows_git_diff() {
        assert_eq!(ro("git diff main...HEAD --stat"), None);
    }
    #[test]
    fn readonly_allows_git_log() {
        assert_eq!(ro("git log --oneline -5"), None);
    }
    #[test]
    fn readonly_allows_git_branch_a() {
        assert_eq!(ro("git branch -a"), None);
    }
    #[test]
    fn readonly_allows_redirect_devnull() {
        assert_eq!(ro("npx vitest run > /dev/null"), None);
    }
    #[test]
    fn readonly_allows_cd_then_tsc() {
        assert_eq!(ro("cd app && npx tsc --noEmit"), None);
    }
    #[test]
    fn readonly_allows_git_init_in_tmpdir() {
        let e = env(&[("TMPDIR", "/tmp")]);
        assert_eq!(
            ro_env("mkdir -p $TMPDIR/probe && git init $TMPDIR/probe", &e),
            None
        );
    }
    #[test]
    fn readonly_allows_rm_in_scratchpad() {
        assert_eq!(ro_scratch("rm -rf /scratch/x", "/scratch"), None);
    }
    #[test]
    fn readonly_allows_curl_pipe_head() {
        assert_eq!(
            ro("curl -s https://huggingface.co/api/models?search=a | head -c 3000"),
            None
        );
    }
    #[test]
    fn readonly_allows_gh_api() {
        assert_eq!(ro("gh api repos/a/b/pulls/1 -q '.title'"), None);
    }
    #[test]
    fn readonly_allows_grep() {
        assert_eq!(ro(r#"grep -rn "rm -rf" docs/"#), None);
    }

    // --- git role ---
    #[test]
    fn git_allows_add_commit_heredoc() {
        let cmd = "git add a.rs b.rs && git commit -m \"$(cat <<'EOF'\nfix: stop rm -rf .git\n\nbody\nEOF\n)\"";
        assert_eq!(git_role(cmd), None);
    }
    #[test]
    fn git_allows_push_u() {
        assert_eq!(git_role("git push -u origin feat/x"), None);
    }
    #[test]
    fn git_allows_gh_pr_create_heredoc() {
        let cmd = "gh pr create --body-file - <<'EOF'\n...rm -rf...\nEOF";
        assert_eq!(git_role(cmd), None);
    }
    #[test]
    fn git_allows_checkout_new_branch() {
        assert_eq!(git_role("git checkout -b feat/x"), None);
    }
    #[test]
    fn git_denies_push_force() {
        assert!(git_role("git push --force").is_some());
    }
    #[test]
    fn git_denies_push_plus_refspec() {
        assert!(git_role("git push origin +main").is_some());
    }
    #[test]
    fn git_denies_reset_hard() {
        assert!(git_role("git reset --hard HEAD~1").is_some());
    }
    #[test]
    fn git_denies_stash() {
        assert!(git_role("git stash").is_some());
    }
    #[test]
    fn git_denies_rm_rf_git() {
        assert!(git_role("rm -rf .git").is_some());
    }
    #[test]
    fn git_denies_clean_fdx() {
        assert!(git_role("git clean -fdx").is_some());
    }

    // --- build role ---
    #[test]
    fn build_allows_rm_target_debug() {
        assert_eq!(build("rm -rf target/debug", CWD), None);
    }
    #[test]
    fn build_allows_cargo_build_release() {
        assert_eq!(build("cargo build --release", CWD), None);
    }
    #[test]
    fn build_allows_checkout_dash_dash_file() {
        assert_eq!(build("git checkout -- src/main.rs", CWD), None);
    }
    #[test]
    fn build_allows_git_init_fresh_dir() {
        let tmp = std::env::temp_dir().join(format!("agent-guard-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let dir = tmp.to_string_lossy().to_string();
        assert_eq!(
            build(&format!("mkdir -p {dir} && git init {dir}"), CWD),
            None
        );
        std::fs::remove_dir_all(&tmp).ok();
    }
    #[test]
    fn build_allows_remove_item_recurse_target_windows() {
        assert_eq!(
            decide(
                "build",
                r"Remove-Item -Recurse -Force .\target",
                WCWD,
                None,
                &env(&[])
            ),
            None
        );
    }
    #[test]
    fn build_denies_rm_rf_git() {
        assert!(build("rm -rf .git", CWD).is_some());
    }
    #[test]
    fn build_denies_rm_rf_git_hooks() {
        assert!(build("rm -rf ./.git/hooks", CWD).is_some());
    }
    #[test]
    fn build_denies_remove_item_recurse_git() {
        assert!(decide("build", "Remove-Item -Recurse .git", WCWD, None, &env(&[])).is_some());
    }
    #[test]
    fn build_denies_rm_rf_dot() {
        assert!(build("rm -rf .", CWD).is_some());
    }
    #[test]
    fn build_denies_clean_fdx() {
        assert!(build("git clean -fdx", CWD).is_some());
    }
    #[test]
    fn build_denies_reset_hard() {
        assert!(build("git reset --hard", CWD).is_some());
    }
    #[test]
    fn build_denies_push_force() {
        assert!(build("git push -f", CWD).is_some());
    }
    #[test]
    fn build_denies_git_init_existing_repo() {
        let tmp =
            std::env::temp_dir().join(format!("agent-guard-test-existing-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join(".git")).unwrap();
        let dir = tmp.to_string_lossy().to_string();
        assert!(build(&format!("git init {dir}"), CWD).is_some());
        std::fs::remove_dir_all(&tmp).ok();
    }
}

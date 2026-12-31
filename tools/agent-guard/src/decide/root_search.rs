//! Recursive search from a filesystem root, drive root or home directory.

use std::collections::HashMap;

use super::targets::{has_recursive_flag, path_args};
use crate::paths;

/// Single deny message for `recursive_root_search_deny`: the danger is
/// purely how long the command runs and how much of the disk it
/// touches, not anything role-specific, so unlike the other checks in
/// this module there's no per-command "what" to fill in.
const RECURSIVE_ROOT_SEARCH_REASON: &str = r"Recursive search from a filesystem root, drive root or home directory is blocked: it walks every drive and outlives the tool timeout. Search inside the repo, or use Glob/Grep with a specific path. For toolchain sources resolve the location first (`where flutter` / `Get-Command flutter`, the pub cache under %LOCALAPPDATA%\Pub\Cache, the cargo registry under ~/.cargo/registry) and search there.";

/// Strip a single trailing `/` or `\` from `s`, unless doing so would
/// leave it empty (bare `/`/`\` are handled as their own exact match by
/// `is_root_or_home_path` before this ever runs).
fn strip_trailing_sep(s: &str) -> &str {
    s.strip_suffix('/')
        .or_else(|| s.strip_suffix('\\'))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(s)
}

/// Is `path` one of the root-path or bare-home-dir forms a recursive
/// search must not be allowed to start from? Unlike `is_whole_tree_target`
/// (used for `rm -rf`'s "whole working tree" check), `.`/`..`/`*` are
/// deliberately not included here: an ordinary relative traversal from
/// the working directory is fine for a search — only an actual
/// filesystem/drive root or the bare home directory is not.
fn is_root_or_home_path(path: &str, cur_cwd: &str, env: &HashMap<String, String>) -> bool {
    let p = path.trim();
    if p.is_empty() {
        return false;
    }
    if p == "/" || p == "\\" {
        return true;
    }
    let bare = strip_trailing_sep(p);
    if bare.eq_ignore_ascii_case("~")
        || bare.eq_ignore_ascii_case("$HOME")
        || bare.eq_ignore_ascii_case("${HOME}")
        || bare.eq_ignore_ascii_case("$env:HOME")
        || bare.eq_ignore_ascii_case("$env:USERPROFILE")
    {
        return true;
    }
    let norm_full = p.replace('\\', "/").to_lowercase();
    let norm = strip_trailing_sep(&norm_full);
    if norm.len() == 2 {
        let bytes = norm.as_bytes();
        if bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return true; // c: (from C:, C:\ or C:/)
        }
        if bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() {
            return true; // /c (from /c or /c/ — git-bash drive shorthand)
        }
    }
    let home = paths::resolve(p, cur_cwd, env);
    for var in ["HOME", "USERPROFILE"] {
        if let Some(v) = env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(var))
            .map(|(_, v)| v)
            && !v.trim().is_empty()
            && home == paths::resolve(v, cur_cwd, env)
        {
            return true;
        }
    }
    false
}

/// A bare `dir /s <root>` (cmd.exe's `dir`, reached without an explicit
/// `cmd /c` wrapper — e.g. a plain `dir` invocation the caller expects
/// cmd.exe to run): find the `/s` switch and the first non-switch
/// argument.
fn dir_slash_s_root(args: &[String]) -> Option<&String> {
    if !args.iter().any(|a| a.eq_ignore_ascii_case("/s")) {
        return None;
    }
    args.iter().find(|a| !a.starts_with('/'))
}

/// `cmd /c dir /s <root>` (also `cmd /k`): the `/c`/`/k` argument may
/// arrive as one quoted argv word (`cmd /c "dir /s C:\"`) or split
/// across several (`cmd /c dir /s C:\`) — re-splitting every word on
/// whitespace handles both, then looks for the same `dir`/`/s`/root
/// shape as `dir_slash_s_root`.
fn cmd_dir_slash_s_root(args: &[String]) -> Option<String> {
    let idx = args
        .iter()
        .position(|a| a.eq_ignore_ascii_case("/c") || a.eq_ignore_ascii_case("/k"))?;
    let rest: Vec<&str> = args[idx + 1..]
        .iter()
        .flat_map(|a| a.split_whitespace())
        .collect();
    if !rest.iter().any(|t| t.eq_ignore_ascii_case("dir")) {
        return None;
    }
    if !rest.iter().any(|t| t.eq_ignore_ascii_case("/s")) {
        return None;
    }
    rest.iter()
        .find(|t| !t.starts_with('/') && !t.eq_ignore_ascii_case("dir"))
        .map(|s| s.to_string())
}

/// Does `args` carry a recursive-listing flag for `word` (one of
/// `get-childitem`/`gci`/`ls`/`dir`), given the tool that's actually
/// running it? `get-childitem`/`gci` have no Bash equivalent at all, so
/// they always use PowerShell's abbreviated-parameter-name matching
/// (`-r`, `-rec`, ..., `-Recurse`). `ls`/`dir` exist in both: under the
/// PowerShell tool they're aliases for `Get-ChildItem` and get the same
/// abbreviation matching; under any other tool (Bash) they're the Unix
/// commands, where only `-R`/`--recursive` is recursive — `-r` there is
/// unrelated (e.g. `ls -r` reverse-sorts) and must not be mistaken for
/// it.
fn ls_dir_has_recurse_flag(word: &str, tool_name: &str, args: &[String]) -> bool {
    if word == "get-childitem" || word == "gci" || tool_name == "PowerShell" {
        args.iter().any(|a| {
            a.starts_with('-') && {
                let rest = a[1..].to_lowercase();
                !rest.is_empty() && "recurse".starts_with(rest.as_str())
            }
        })
    } else {
        args.iter().any(|a| {
            a.eq_ignore_ascii_case("--recursive")
                || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('R'))
        })
    }
}

/// Deny a recursive directory search/listing whose starting point is a
/// filesystem root, drive root, or the bare home directory: `find` with
/// a root among its starting points, `grep`/`egrep`/`rg` in recursive
/// mode with a root argument, PowerShell `Get-ChildItem`/`gci`/`ls`/`dir`
/// with `-Recurse` and a root `-Path`/`-LiteralPath`/positional argument
/// (or, under Bash, `ls`/`dir` with `-R`/`--recursive` — see
/// `ls_dir_has_recurse_flag`), `cmd /c dir /s <root>` (and a bare
/// `dir /s <root>`), and `where /r <root>`. Applies identically to every
/// role — this is dangerous purely because of how long it runs and how
/// much it touches, not because of anything role-specific.
pub(super) fn recursive_root_search_deny(
    word: &str,
    args: &[String],
    cur_cwd: &str,
    env: &HashMap<String, String>,
    tool_name: &str,
    role: &str,
) -> Option<String> {
    let is_root = |p: &str| is_root_or_home_path(p, cur_cwd, env);
    // Unlike the other checks in this module, this message carries its
    // own complete advice and is neither destructive nor a commit/state
    // change, so it skips the per-role suffix `reason_readonly`/
    // `reason_git`/`reason_build` would otherwise append — it's composed
    // here as "agent-guard (<role>): <message>" verbatim, with the
    // message's own single terminal period, not a second one.
    let deny = || {
        Some(format!(
            "agent-guard ({role}): {RECURSIVE_ROOT_SEARCH_REASON}"
        ))
    };
    match word {
        "find" => {
            let mut starts: Vec<&str> = Vec::new();
            for a in args {
                if a.starts_with('-') || a.starts_with('(') || a.starts_with('!') {
                    break;
                }
                starts.push(a.as_str());
            }
            if starts.into_iter().any(is_root) {
                return deny();
            }
        }
        "grep" | "egrep" | "rg" if word == "rg" || has_recursive_flag(args) => {
            let pargs = path_args(word, args);
            if pargs.into_iter().skip(1).any(|(_, p)| is_root(p.as_str())) {
                return deny();
            }
        }
        "get-childitem" | "gci" | "ls" | "dir" => {
            if ls_dir_has_recurse_flag(word, tool_name, args) {
                let flag_path = args.iter().enumerate().find_map(|(i, a)| {
                    if !a.starts_with('-') {
                        return None;
                    }
                    let name = a[1..].to_lowercase();
                    if name == "path" || name == "literalpath" {
                        args.get(i + 1)
                    } else {
                        None
                    }
                });
                let path = flag_path.or_else(|| args.iter().find(|a| !a.starts_with('-')));
                if let Some(p) = path
                    && is_root(p)
                {
                    return deny();
                }
            }
            if word == "dir"
                && let Some(p) = dir_slash_s_root(args)
                && is_root(p)
            {
                return deny();
            }
        }
        "where" => {
            for (i, a) in args.iter().enumerate() {
                if a.eq_ignore_ascii_case("/r")
                    && let Some(p) = args.get(i + 1)
                    && is_root(p)
                {
                    return deny();
                }
            }
        }
        "cmd" => {
            if let Some(p) = cmd_dir_slash_s_root(args)
                && is_root(&p)
            {
                return deny();
            }
        }
        _ => {}
    }
    None
}

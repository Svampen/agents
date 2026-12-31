//! What a command's arguments and redirects point at.

use std::collections::HashMap;

use crate::paths;
use crate::shell;

/// Is part of the directory `dir` not known here?
pub(super) fn unresolvable(dir: &str, env: &HashMap<String, String>) -> bool {
    let dir = paths::expand_var(dir, env);
    dir.starts_with('%')
        || ["$", "`", "__SUBSH__", paths::UNKNOWN]
            .iter()
            .any(|s| dir.contains(s))
}

/// Flags that take a following value which is never itself a path, for
/// the given (lowercased, extension-stripped) command word. Skipping
/// their value keeps e.g. `Out-File -Encoding utf8 <path>` from
/// mistaking the encoding name for a bare path argument.
fn non_path_value_flags(word: &str) -> &'static [&'static str] {
    match word {
        "out-file" | "set-content" | "sc" | "add-content" | "ac" => {
            &["-encoding", "-delimiter", "-width"]
        }
        _ => &[],
    }
}

/// Non-flag arguments of `args`, paired with their index in `args` so
/// callers can look up a parallel per-argument value (e.g.
/// `SimpleCommand::args_unquoted_backslash`) at the same position.
pub(super) fn path_args<'a>(word: &str, args: &'a [String]) -> Vec<(usize, &'a String)> {
    let skip_values = non_path_value_flags(word);
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.starts_with('-') {
            if skip_values.iter().any(|f| a.eq_ignore_ascii_case(f)) {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        out.push((i, a));
        i += 1;
    }
    out
}

pub(super) fn all_temp(
    word: &str,
    args: &[String],
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
) -> bool {
    let pargs = path_args(word, args);
    if pargs.is_empty() {
        return false;
    }
    pargs
        .iter()
        .all(|(_, p)| paths::is_temp_path(p, cur_cwd, scratchpad, env))
}

/// Is this `sed`/`perl` asked to edit in place?
fn in_place(word: &str, args: &[String]) -> bool {
    args.iter().any(|a| match word {
        "sed" => {
            a.starts_with("--i")
                || a.strip_prefix('-').is_some_and(|f| {
                    f.trim_start_matches(|c: char| c.is_ascii_alphabetic() && !"efi".contains(c))
                        .starts_with('i')
                })
        }
        "perl" => a.starts_with("-i"),
        _ => false,
    })
}

/// An in-place edit, by the command itself or through `find -exec`.
pub(super) fn edits_in_place(word: &str, args: &[String]) -> bool {
    let (mut sed, mut perl) = (false, false);
    // One pass: a rescan per `-exec` is quadratic.
    let find = word == "find"
        && args.iter().enumerate().any(|(i, a)| {
            if matches!(a.as_str(), ";" | "\\;" | "+") {
                (sed, perl) = (false, false);
            }
            let one = std::slice::from_ref(a);
            let edits = sed && in_place("sed", one) || perl && in_place("perl", one);
            let flag = i.checked_sub(1).map_or("", |i| args[i].as_str());
            if matches!(flag, "-exec" | "-execdir" | "-ok" | "-okdir") {
                let tool = shell::basename_noext(a);
                sed |= tool == "sed";
                perl |= tool == "perl";
            }
            edits
        });
    find || in_place(word, args)
}

pub(super) fn is_redirect_ok(
    target: &str,
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
) -> bool {
    let t = target.trim();
    if t.eq_ignore_ascii_case("/dev/null")
        || t.eq_ignore_ascii_case("nul")
        || t.eq_ignore_ascii_case("$null")
        // An fd duplication or close (`2>&1`, `>&-`), not a file.
        || t.strip_prefix('&').is_some_and(shell::is_fd_word)
    {
        return true;
    }
    paths::is_temp_path(t, cur_cwd, scratchpad, env)
}

/// Does a normalised path have a `.git` path component anywhere?
pub(super) fn touches_git_dir(path: &str, cur_cwd: &str, env: &HashMap<String, String>) -> bool {
    let resolved = paths::resolve(path, cur_cwd, env);
    resolved
        .split('/')
        .any(|part| part.eq_ignore_ascii_case(".git"))
}

pub(super) fn has_recursive_flag(args: &[String]) -> bool {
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

pub(super) fn is_whole_tree_target(
    path: &str,
    cur_cwd: &str,
    env: &HashMap<String, String>,
) -> bool {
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

//! Path normalisation and "is this a temp path" checks.
//!
//! Everything here is deliberately conservative: if we can't resolve a
//! variable or prefix from the environment we hand back, we leave the
//! path as literal text. A path we fail to recognise as temp is treated
//! as NOT temp, which is the safe direction for a guard that denies by
//! default.

use std::collections::HashMap;

/// Normalise a path for comparison: backslashes to slashes, lowercase
/// (paths are compared case-insensitively per the brief), trailing
/// slash trimmed, Git-Bash/MSYS drive form canonicalised, then `.`/`..`
/// segments collapsed lexically so a traversal out of a temp root
/// (`scratchpad\..\..\..\important`) can't pass the prefix check below.
fn norm(s: &str) -> String {
    let s = s.replace('\\', "/");
    let s = s.to_lowercase();
    let s = match s.strip_suffix('/') {
        Some(rest) if rest.len() > 1 => rest.to_string(),
        _ => s,
    };
    let s = canon_drive(&s);
    collapse_dots(&s)
}

/// Lexically collapse `.`/`..` segments in an already slash-converted,
/// lowercased, drive-canonicalised path. A `..` that would climb above
/// the path's own root (`c:` or `/`) is dropped rather than followed —
/// matching how real path resolution clamps at the root — which leaves
/// the result at or above the root and so never equal to (or a child
/// of) a real, deeper temp root.
fn collapse_dots(path: &str) -> String {
    let (root, body): (&str, &str) = if let Some(rest) = path.strip_prefix('/') {
        ("/", rest)
    } else if path.len() >= 2 && path.as_bytes()[1] == b':' {
        let (drive, rest) = path.split_at(2);
        (drive, rest.strip_prefix('/').unwrap_or(rest))
    } else {
        return path.to_string();
    };
    let mut stack: Vec<&str> = Vec::new();
    for seg in body.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            _ => stack.push(seg),
        }
    }
    match (root, stack.is_empty()) {
        ("/", true) => "/".to_string(),
        ("/", false) => format!("/{}", stack.join("/")),
        (drive, true) => drive.to_string(),
        (drive, false) => format!("{drive}/{}", stack.join("/")),
    }
}

/// Git-Bash/MSYS mounts drive letters as `/c/...` (and WSL-style tools
/// do the same). Canonicalise that to the `c:/...` form so it compares
/// equal to a Windows-style root or `TEMP`/scratchpad path. Only fires
/// for a single lowercase-ASCII-letter path segment right after the
/// root slash (`/c`, `/c/...`) — real Unix top-level directories are
/// essentially never named that. `s` is expected already lowercased.
fn canon_drive(s: &str) -> String {
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0] == b'/' && bytes[1].is_ascii_lowercase() {
        if bytes.len() == 2 {
            return format!("{}:", bytes[1] as char);
        }
        if bytes[2] == b'/' {
            return format!("{}:{}", bytes[1] as char, &s[2..]);
        }
    }
    s.to_string()
}

fn env_get<'a>(env: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    env.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Look up `name`, falling back to the other of `HOME`/`USERPROFILE`
/// when the exact name isn't set — the two are the same concept on
/// Unix vs. Windows. No other variable gets a fallback: an unset
/// `TEMP`/`TMPDIR`/user variable is left unresolved, the safe direction.
fn lookup_with_fallback<'a>(env: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    if let Some(v) = env_get(env, name) {
        return Some(v);
    }
    match name.to_ascii_uppercase().as_str() {
        "HOME" => env_get(env, "USERPROFILE"),
        "USERPROFILE" => env_get(env, "HOME"),
        _ => None,
    }
}

/// Length of a POSIX/PowerShell variable name (`[A-Za-z_][A-Za-z0-9_]*`)
/// at the start of `s`, or 0 if `s` doesn't start with one.
fn var_name_len(s: &str) -> usize {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return 0;
    }
    let mut n = 1;
    while n < bytes.len() && (bytes[n].is_ascii_alphanumeric() || bytes[n] == b'_') {
        n += 1;
    }
    n
}

/// Expand a leading `~`, `${NAME}`, `$env:NAME` (PowerShell), `%NAME%`
/// (cmd.exe) or `$NAME` variable reference using `env`, when
/// resolvable — `env` is the process environment merged with any
/// shell variables (`NAME=value`) assigned earlier in the same
/// command. Unresolvable references are left untouched: a path we
/// can't expand is a path we can't recognise as temp, which denies
/// rather than wrongly allows.
fn expand_prefix(path: &str, env: &HashMap<String, String>) -> String {
    if path.len() >= 5 && path[..5].eq_ignore_ascii_case("$env:") {
        let rest = &path[5..];
        let n = var_name_len(rest);
        if n > 0
            && let Some(val) = lookup_with_fallback(env, &rest[..n])
        {
            return format!("{val}{}", &rest[n..]);
        }
        return path.to_string();
    }
    if let Some(rest) = path.strip_prefix("${")
        && let Some(close) = rest.find('}')
        && !rest[..close].is_empty()
        && let Some(val) = lookup_with_fallback(env, &rest[..close])
    {
        return format!("{val}{}", &rest[close + 1..]);
    }
    if let Some(rest) = path.strip_prefix('%')
        && let Some(close) = rest.find('%')
        && !rest[..close].is_empty()
        && !rest[..close].contains(['/', '\\'])
    {
        return match lookup_with_fallback(env, &rest[..close]) {
            Some(val) => format!("{val}{}", &rest[close + 1..]),
            None => path.to_string(),
        };
    }
    if let Some(rest) = path.strip_prefix('$') {
        let n = var_name_len(rest);
        if n > 0 {
            return match lookup_with_fallback(env, &rest[..n]) {
                Some(val) => format!("{val}{}", &rest[n..]),
                None => path.to_string(),
            };
        }
    }
    if let Some(rest) = path.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\'))
        && let Some(home) = lookup_with_fallback(env, "HOME")
    {
        return format!("{home}{rest}");
    }
    path.to_string()
}

/// Expand a shell-variable reference the same way a path prefix would
/// be expanded — used to resolve the right-hand side of a `NAME=value`
/// assignment before it is recorded for later commands in the script.
pub fn expand_var(value: &str, env: &HashMap<String, String>) -> String {
    expand_prefix(value, env)
}

fn is_abs(path: &str) -> bool {
    let p = path.replace('\\', "/");
    p.starts_with('/') || (p.len() >= 2 && p.as_bytes()[1] == b':')
}

/// Resolve `path` against `cwd` when it is relative, after prefix
/// expansion. Returns a normalised (slash, lowercase) string.
pub fn resolve(path: &str, cwd: &str, env: &HashMap<String, String>) -> String {
    let expanded = expand_prefix(path, env);
    if is_abs(&expanded) || expanded.starts_with("//") {
        return norm(&expanded);
    }
    let cwd_n = cwd.trim_end_matches(['/', '\\']);
    norm(&format!("{cwd_n}/{expanded}"))
}

/// The set of temp directory roots known for this invocation:
/// `scratchpad_dir` (if given), then `TEMP`, `TMP`, `TMPDIR`, then `/tmp`.
fn temp_roots(scratchpad: Option<&str>, env: &HashMap<String, String>) -> Vec<String> {
    let mut roots = Vec::new();
    if let Some(s) = scratchpad {
        roots.push(norm(s));
    }
    for var in ["TEMP", "TMP", "TMPDIR"] {
        if let Some(v) = env_get(env, var)
            && !v.is_empty()
        {
            roots.push(norm(v));
        }
    }
    roots.push(norm("/tmp"));
    roots
}

/// Is `path` (resolved against `cwd`, with env-var/`~` expansion) under
/// one of the known temp roots?
pub fn is_temp_path(
    path: &str,
    cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
) -> bool {
    let resolved = resolve(path, cwd, env);
    let roots = temp_roots(scratchpad, env);
    roots.iter().any(|root| {
        !root.is_empty() && (resolved == *root || resolved.starts_with(&format!("{root}/")))
    })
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

    #[test]
    fn relative_path_resolves_against_cwd() {
        let e = env(&[]);
        assert!(!is_temp_path("x.txt", "/home/u/repo", None, &e));
    }

    #[test]
    fn relative_path_in_temp_cwd_is_temp() {
        let e = env(&[]);
        assert!(is_temp_path("x.txt", "/tmp/work", None, &e));
    }

    #[test]
    fn scratchpad_child_is_temp() {
        let e = env(&[]);
        assert!(is_temp_path(
            "/scratch/dir/x",
            "/home/u/repo",
            Some("/scratch/dir"),
            &e
        ));
    }

    #[test]
    fn tmpdir_env_expansion() {
        let e = env(&[("TMPDIR", "/private/var/tmp")]);
        assert!(is_temp_path("$TMPDIR/probe", "/home/u/repo", None, &e));
    }

    #[test]
    fn windows_case_insensitive() {
        let e = env(&[("TEMP", r"C:\Users\u\AppData\Local\Temp")]);
        assert!(is_temp_path(
            r"c:\users\u\appdata\local\temp\x",
            "C:\\repo",
            None,
            &e
        ));
    }

    #[test]
    fn unresolvable_var_is_not_temp() {
        let e = env(&[]);
        assert!(!is_temp_path("$TMPDIR/probe", "/home/u/repo", None, &e));
    }

    #[test]
    fn git_bash_drive_path_matches_windows_scratchpad() {
        let e = env(&[]);
        assert!(is_temp_path(
            "/c/users/u/appdata/local/temp/claude/sess/scratchpad/hindsight/src",
            "C:\\git\\repo",
            Some(r"C:\Users\u\AppData\Local\Temp\claude\sess\scratchpad"),
            &e
        ));
    }

    #[test]
    fn git_bash_drive_path_case_insensitive() {
        let e = env(&[]);
        assert!(is_temp_path(
            "/C/Users/u/AppData/Local/Temp/claude/sess/scratchpad/x",
            "C:\\git\\repo",
            Some(r"C:\Users\u\AppData\Local\Temp\claude\sess\scratchpad"),
            &e
        ));
    }

    #[test]
    fn single_letter_unix_dir_is_not_mistaken_for_a_drive() {
        // `/c` alone (or `/c/...`) is a drive mount; a genuine two-plus
        // letter Unix top-level dir must not be touched by the same
        // canonicalisation.
        let e = env(&[]);
        assert!(!is_temp_path("/scratch/x", "/home/u/repo", None, &e));
    }

    #[test]
    fn percent_env_var_expansion() {
        let e = env(&[("TEMP", r"C:\Users\u\AppData\Local\Temp")]);
        assert!(is_temp_path(
            r"%TEMP%\probe",
            "C:\\repo",
            None,
            &e
        ));
    }

    #[test]
    fn generic_dollar_var_expansion() {
        // Not one of the hard-coded TEMP/HOME names — any assigned
        // variable resolves the same way.
        let e = env(&[("SCRATCH", "/tmp/work")]);
        assert!(is_temp_path("$SCRATCH/sub", "/home/u/repo", None, &e));
    }

    #[test]
    fn dollar_brace_var_expansion() {
        let e = env(&[("SCRATCH", "/tmp/work")]);
        assert!(is_temp_path("${SCRATCH}/sub", "/home/u/repo", None, &e));
    }

    #[test]
    fn unresolvable_generic_var_is_not_temp() {
        let e = env(&[]);
        assert!(!is_temp_path("$SCRATCH/sub", "/home/u/repo", None, &e));
    }

    #[test]
    fn dot_dot_traversal_out_of_scratchpad_is_not_temp() {
        let e = env(&[]);
        assert!(!is_temp_path(
            r"C:\Users\u\AppData\Local\Temp\claude\proj\sess\scratchpad\..\..\..\important",
            "C:\\git\\proj",
            Some(r"C:\Users\u\AppData\Local\Temp\claude\proj\sess\scratchpad"),
            &e
        ));
    }

    #[test]
    fn dot_dot_traversal_within_scratchpad_is_still_temp() {
        // A `..` that stays inside the root must not be denied by
        // accident.
        let e = env(&[]);
        assert!(is_temp_path(
            r"C:\Users\u\AppData\Local\Temp\claude\proj\sess\scratchpad\a\..\b",
            "C:\\git\\proj",
            Some(r"C:\Users\u\AppData\Local\Temp\claude\proj\sess\scratchpad"),
            &e
        ));
    }

    #[test]
    fn git_bash_dot_dot_traversal_out_of_scratchpad_is_not_temp() {
        let e = env(&[]);
        assert!(!is_temp_path(
            "/c/Users/u/AppData/Local/Temp/claude/proj/sess/scratchpad/../../x",
            "C:\\git\\proj",
            Some(r"C:\Users\u\AppData\Local\Temp\claude\proj\sess\scratchpad"),
            &e
        ));
    }

    #[test]
    fn dollar_var_dot_dot_traversal_out_of_scratchpad_is_not_temp() {
        let e = env(&[(
            "SCRATCH",
            r"C:\Users\u\AppData\Local\Temp\claude\proj\sess\scratchpad",
        )]);
        assert!(!is_temp_path(
            "$SCRATCH/../../x",
            "C:\\git\\proj",
            Some(r"C:\Users\u\AppData\Local\Temp\claude\proj\sess\scratchpad"),
            &e
        ));
    }

    #[test]
    fn traversal_above_drive_root_clamps_and_is_not_temp() {
        let e = env(&[]);
        assert!(!is_temp_path(
            r"C:\..\..\..\important",
            "C:\\git\\proj",
            Some(r"C:\Users\u\AppData\Local\Temp\claude\proj\sess\scratchpad"),
            &e
        ));
    }

    #[test]
    fn unset_var_never_collapses_to_an_empty_prefix() {
        // A completely unset variable stays literal text (`$scratch`),
        // not an empty string that `../..` could reduce to the root.
        let e = env(&[]);
        assert!(!is_temp_path(
            "$SCRATCH/../../x",
            "C:\\git\\proj",
            Some(r"C:\Users\u\AppData\Local\Temp\claude\proj\sess\scratchpad"),
            &e
        ));
    }
}

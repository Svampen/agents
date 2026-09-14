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
/// slash trimmed.
fn norm(s: &str) -> String {
    let s = s.replace('\\', "/");
    let s = s.to_lowercase();
    match s.strip_suffix('/') {
        Some(rest) if rest.len() > 1 => rest.to_string(),
        _ => s,
    }
}

fn env_get<'a>(env: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    env.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Expand a leading `~`, `$HOME`, `${HOME}`, `$env:USERPROFILE`,
/// `$env:TEMP`, `$TEMP`, `$TMPDIR` prefix using `env`, when resolvable.
/// Unresolvable prefixes are left untouched.
fn expand_prefix(path: &str, env: &HashMap<String, String>) -> String {
    struct Prefix<'a> {
        text: &'a str,
        var: &'a str,
    }
    // Longest / most specific first.
    let prefixes = [
        Prefix {
            text: "${HOME}",
            var: "HOME",
        },
        Prefix {
            text: "$env:USERPROFILE",
            var: "USERPROFILE",
        },
        Prefix {
            text: "$env:TEMP",
            var: "TEMP",
        },
        Prefix {
            text: "$env:TMPDIR",
            var: "TMPDIR",
        },
        Prefix {
            text: "$TMPDIR",
            var: "TMPDIR",
        },
        Prefix {
            text: "$TEMP",
            var: "TEMP",
        },
        Prefix {
            text: "$HOME",
            var: "HOME",
        },
    ];
    for p in prefixes {
        if path.len() >= p.text.len() && path[..p.text.len()].eq_ignore_ascii_case(p.text) {
            let var = env_get(env, p.var)
                .or_else(|| env_get(env, "USERPROFILE"))
                .or_else(|| env_get(env, "HOME"));
            if let Some(val) = var {
                return format!("{val}{}", &path[p.text.len()..]);
            }
            return path.to_string();
        }
    }
    if let Some(rest) = path.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\'))
        && let Some(home) = env_get(env, "HOME").or_else(|| env_get(env, "USERPROFILE"))
    {
        return format!("{home}{rest}");
    }
    path.to_string()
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
}

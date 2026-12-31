//! Path normalisation and "is this a temp path" checks.
//!
//! Everything here is deliberately conservative: if we can't resolve a
//! variable or prefix from the environment we hand back, we leave the
//! path as literal text. A path we fail to recognise as temp is treated
//! as NOT temp, which is the safe direction for a guard that denies by
//! default.

use std::collections::{HashMap, HashSet};

use crate::shell;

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
    env.get(name)
        .or_else(|| match env.get(&index_key(name)) {
            Some(key) => env.get(key),
            // Scan only a map that `index` never saw.
            None if env.contains_key("=") => None,
            None => env
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v),
        })
        .map(String::as_str)
}

fn index_key(name: &str) -> String {
    format!("={}", name.to_ascii_uppercase())
}

/// Add an `=NAME` entry per variable, so `env_get` needn't scan the map.
pub fn index(env: &mut HashMap<String, String>) {
    if !env.contains_key("=") {
        let names: Vec<String> = env.keys().cloned().collect();
        env.extend(names.into_iter().map(|n| (index_key(&n), n)));
        env.insert("=".to_string(), String::new());
    }
}

/// What to put back, to leave a scope.
pub type Undo = Vec<(String, Option<String>)>;

fn set(env: &mut HashMap<String, String>, undo: &mut Undo, key: String, value: Option<String>) {
    let old = match value {
        Some(value) => env.insert(key.clone(), value),
        None => env.remove(&key),
    };
    undo.push((key, old));
}

pub fn revert(env: &mut HashMap<String, String>, undo: &mut Undo) {
    while let Some((key, old)) = undo.pop() {
        match old {
            Some(old) => env.insert(key, old),
            None => env.remove(&key),
        };
    }
}

/// What a variable that `command` may change expands to: never temp.
pub const UNKNOWN: &str = "/__unknown__";

/// The value of `NAME=$(mktemp)`: a temp path nobody can type.
pub const MKTEMP: &str = "/\0mktemp";

/// The value of a `for` variable over a literal list: some relative name.
const LOOP: &str = "\0loop";

/// The longest name looked for behind a flag (see `distrust`).
const MAX_GLUED: usize = 64;

/// Marker (see `distrust`): every `mktemp` in the command is a plain one.
pub const PLAIN_MKTEMP: &str = "!$mktemp";

fn only_plain_mktemp(command: &str) -> bool {
    let rest = command
        .replace("$(mktemp)", " ")
        .replace("$(mktemp -d)", " ");
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    // Only read: either could send `mktemp` or its result elsewhere.
    let bare = command.replace(['\'', '"', '\\'], "");
    let bare = bare.replace("${", "$");
    let set = ["TMPDIR", "PATH"].iter().any(|var| {
        bare.match_indices(var).any(|(i, _)| {
            let (before, after) = (&bare[..i], &bare[i + var.len()..]);
            !before.ends_with(is_name) && !after.starts_with(is_name) && !before.ends_with('$')
        })
    });
    !command.contains("__SUBSH__") && !set && !rest.split(|c| !is_name(c)).any(|w| w == "mktemp")
}

/// `env` plus a marker for every name the raw `command` text could
/// change, judged without parsing it: any occurrence of the name that is
/// not a read. `?NAME` (Bash, case-sensitive) holds the number of such
/// occurrences; `!NAME` marks a name after `env:` (case-insensitive).
/// `ps` is the PowerShell tool, where only the `env:` form counts.
pub fn distrust(command: &str, ps: bool, env: &HashMap<String, String>) -> HashMap<String, String> {
    let mut env = env.clone();
    index(&mut env);
    // The temp roots stay the process's own, whatever the command assigns.
    for var in ["TEMP", "TMP", "TMPDIR"] {
        let own = env_get(&env, var).unwrap_or_default().to_string();
        env.insert(format!("^{var}"), own);
    }
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    // `env:` forms are judged on the whole text, the others (Bash) on its
    // unquoted part, unless quoted text can write in this shell.
    let unquoted = shell::unquoted_text(command, 0);
    let code = shell::without_heredocs(command);
    let code = code.as_deref().unwrap_or(command);
    let bare = bare_words(code);
    let runs = |text: &String| may_run_quoted(text, &bare);
    let writers = !ps && unquoted.as_ref().is_none_or(runs);
    // Arithmetic and backticks can assign, but not source into this shell.
    let arithmetic = ["$((", "$[", "`"].iter().any(|s| command.contains(s));
    let syntax = unquoted.as_deref().filter(|_| !writers && !arithmetic);
    let syntax = syntax.unwrap_or(command);
    let words = |text| {
        let mut start = 0;
        str::split_inclusive(text, |c| !is_name(c)).map(move |part| {
            let name = part.trim_end_matches(|c| !is_name(c));
            let (before, after) = (&text[..start], &text[start + name.len()..]);
            start += part.len();
            (name, before, after)
        })
    };
    let raw = words(command).map(|w| (true, w));
    for (env_form, (name, before, after)) in raw.chain(words(syntax).map(|w| (false, w))) {
        if name.is_empty() {
            continue;
        }
        // Compared in place: a copy of all of `before` per word is quadratic.
        let head = before.trim_end_matches(['\\', '/']).as_bytes();
        let ends = |tail: &str| {
            let start = head.len().checked_sub(tail.len());
            start.is_some_and(|i| head[i..].eq_ignore_ascii_case(tail.as_bytes()))
        };
        if ends("env:") != env_form {
            continue;
        }
        let read = if env_form {
            let next = after.trim_start_matches('}').trim_start();
            (ends("$env:") || ends("${env:"))
                && !["=", "+=", "-=", "*=", "/="]
                    .iter()
                    .any(|op| next.starts_with(op))
        } else {
            ps || before.ends_with('$')
                || before.ends_with("${")
                || (before.ends_with('%') && after.starts_with('%'))
                || (name == "IFS" && prefixes_read(before, after))
        };
        if read {
            continue;
        }
        if env_form {
            env.insert(format!("!{}", name.to_ascii_uppercase()), String::new());
        }
        if !ps {
            let count = env.entry(format!("?{name}")).or_default();
            *count = (count.parse().unwrap_or(0) + 1).to_string();
        }
    }
    if ps
        && command
            .to_ascii_lowercase()
            .contains("setenvironmentvariable")
    {
        env.insert("!*".to_string(), String::new());
    }
    if !ps && only_plain_mktemp(command) {
        env.insert(PLAIN_MKTEMP.to_string(), String::new());
    }
    // A sourced file can set anything, and so can a nameref.
    let sourced = if ps {
        sources(command)
    } else {
        let read = unquoted.as_deref().filter(|_| !writers);
        sources(read.unwrap_or(command)) || sources(&bare.join(" "))
    };
    if sourced || (!ps && nameref(&bare)) {
        env.insert("!*".to_string(), String::new());
    }
    // `-vS`, `-aS`: a name glued to a writer's flag, in its own command.
    let mut flags = Vec::new();
    if writers && bare.iter().any(|w| w.starts_with('-')) {
        for skip_comments in [true, false] {
            let parsed = shell::parse_reading(command, shell::Dialect::Posix, skip_comments);
            for sc in parsed.simple_commands {
                // Split again, to see into `eval '...'`.
                let words = sc.words.iter().flat_map(|w| w.split_whitespace());
                let words: Vec<String> = words.map(|w| w.replace(['\'', '"', '\\'], "")).collect();
                if words.iter().any(|w| w == "printf" || is_writer(w)) {
                    flags.extend(words.into_iter().filter(|w| w.starts_with('-')));
                }
            }
        }
    }
    for word in &flags {
        let tail = word.rsplit(|c| !is_name(c)).next().unwrap_or_default();
        // Its suffixes are quadratic, and no real name is this long.
        if tail.len() > MAX_GLUED {
            env.insert("!*".to_string(), String::new());
            continue;
        }
        for i in 1..tail.len() {
            let count = env.entry(format!("?{}", &tail[i..])).or_default();
            *count = (count.parse().unwrap_or(0) + 1).to_string();
        }
    }
    // A new `IFS` changes what any expansion splits into.
    if env.contains_key("?IFS") {
        env.insert("!*".to_string(), String::new());
    }
    if env.contains_key("?HOME") {
        env.insert("!~".to_string(), String::new());
    }
    let loops = if ps { Vec::new() } else { loop_names(syntax) };
    // `s/a/b/` and `-s` can't write `s`. Counted once for all loop names.
    let mut harmless: HashMap<&str, usize> = HashMap::new();
    if !loops.is_empty() {
        for (name, before, after) in words(syntax) {
            if !before.ends_with(['$', '{']) && (after.starts_with('/') || before.ends_with(" -")) {
                *harmless.entry(name).or_default() += 1;
            }
        }
    }
    // Read once for all loop names; `syntax` must show as many headers.
    let (in_code, in_syntax) = (loop_uses(code), loop_uses(syntax).0);
    for name in loops {
        let marker = format!("?{name}");
        let only_for = (harmless.get(name).unwrap_or(&0) + 1).to_string();
        // Not a name with a value of its own, which `$NAME` has before the loop.
        if env.get(&marker) == Some(&only_for)
            && !in_code.1.contains(name)
            && in_code.0.get(name) == in_syntax.get(name)
            && env_get(&env, name).is_none()
            && !["HOME", "USERPROFILE"].contains(&name)
        {
            env.remove(&marker);
            env.insert(name.to_string(), LOOP.to_string());
        }
    }
    env
}

/// The `for name in` headers of `text` counted by name, and the names used
/// other than between a header and the next `done`: there they are empty or
/// unset.
fn loop_uses(text: &str) -> (HashMap<&str, usize>, HashSet<&str>) {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let header = |before: &str| {
        let before = before.trim_end().strip_suffix("for");
        before.is_some_and(|b| {
            let b = b.trim_end_matches([' ', '\t']);
            b.is_empty() || b.ends_with([';', '\n']) || b.ends_with("do") || b.ends_with("then")
        })
    };
    let (mut headers, mut outside) = (HashMap::new(), HashSet::new());
    let (mut start, mut inside) = (0, HashSet::new());
    for part in text.split_inclusive(|c| !is_name(c)) {
        let word = part.trim_end_matches(|c| !is_name(c));
        let (before, after) = (&text[..start], &text[start + word.len()..]);
        start += part.len();
        // Trimming `before` again for each blank would be quadratic.
        if word.is_empty() {
            continue;
        }
        // `s/a/b/` and `-s` are no use of `s`.
        let harmless =
            !before.ends_with(['$', '{']) && (after.starts_with('/') || before.ends_with(" -"));
        if word == "done" {
            inside.clear();
        } else if header(before) {
            inside.insert(word);
            *headers.entry(word).or_default() += 1;
        } else if !inside.contains(word) && !harmless {
            outside.insert(word);
        }
    }
    (headers, outside)
}

/// The words of `code` (heredoc bodies gone), each without the quotes and
/// backslashes it holds in pairs (`'eval'`, `\read`), separators as `;`.
fn bare_words(code: &str) -> Vec<String> {
    let code = code.replace("\\\n", " ");
    let parts = code.split([';', '|', '&', '(', ')', '{', '}', '\n']);
    let mut words = Vec::new();
    for part in parts {
        words.extend(part.split_whitespace().map(|w| {
            let paired = ['\'', '"'].iter().all(|q| w.matches(*q).count() % 2 == 0);
            match paired {
                true => w.replace(['\'', '"', '\\'], ""),
                false => w.to_string(),
            }
        }));
        words.push(";".to_string());
    }
    words
}

/// Is `IFS<after>`, behind `before`, a prefix of `read` or `mapfile`, which
/// sets it for that command alone? Only plain values are known.
fn prefixes_read(before: &str, after: &str) -> bool {
    let blank = [' ', '\t'];
    let head = before.trim_end_matches(blank).trim_end_matches("while");
    let head = head.trim_end_matches(blank);
    // An escaped separator or line break is none.
    let mut ends = head.chars().rev();
    let starts = ends.next().is_none_or(|c| "\n;&|({".contains(c)) && ends.next() != Some('\\');
    let values = [
        "", ":", ",", "/", "''", "':'", "','", "' '", r"$'\n'", r"$'\t'",
    ];
    starts
        && after.strip_prefix('=').is_some_and(|value| {
            values.iter().any(|v| {
                let rest = value.strip_prefix(*v).filter(|r| r.starts_with(blank));
                // On this line: past a break or separator, `IFS` stays set.
                let ends = [' ', '\t', '\n', '\r', ';', '&', '|'];
                let command = rest.and_then(|r| r.trim_start_matches(blank).split(ends).next());
                matches!(command, Some("read" | "mapfile" | "readarray"))
            })
        })
}

/// `declare -n`, `typeset -n` or `local -n`: another name writes a variable.
fn nameref(words: &[String]) -> bool {
    words.iter().enumerate().any(|(i, w)| {
        ["declare", "typeset", "local"].contains(&w.as_str())
            && words[i + 1..]
                .iter()
                .take_while(|f| f.starts_with(['-', '+']))
                .any(|f| f.starts_with('-') && f.contains('n'))
    })
}

/// Is `source` or `.` a command word in `text`?
fn sources(text: &str) -> bool {
    const BEFORE: &str = "if then elif else while until do time ! command builtin eval";
    let text = text.replace("\\\n", " ");
    let text = text.replace(">&", ">").replace(">|", ">");
    text.split([';', '|', '&', '(', ')', '{', '\n'])
        .any(|part| {
            let mut target = false;
            let first = part
                .split_whitespace()
                .map(|w| w.trim_start_matches(['\'', '"']))
                .find(|w| {
                    // Flags, assignments and redirects are no command's name.
                    let taken = std::mem::replace(&mut target, w.ends_with(['<', '>']));
                    !(taken || w.starts_with('-') || w.contains(['=', '<', '>']))
                        && !BEFORE.split(' ').any(|k| k == *w)
                });
            matches!(first, Some("." | "source"))
        })
}

/// The `NAME`s of each `for NAME in <words>; do` whose words are all literal
/// relative names, none of them climbing or the directory itself.
fn loop_names(text: &str) -> Vec<&str> {
    let plain = |w: &&str| {
        !w.starts_with(['/', '-'])
            && w.as_bytes().get(1) != Some(&b':')
            && !w.contains("..")
            && !w.contains("__SUBSH__")
            && w.split('/').any(|c| !c.is_empty() && c != ".")
            && w.chars()
                .all(|c| c.is_alphanumeric() || "_-./+,=:@%".contains(c))
    };
    let parts: Vec<&str> = text
        .split([';', '\n'])
        .filter(|p| !p.trim().is_empty())
        .collect();
    parts
        .windows(2)
        .filter_map(|pair| {
            let (head, next): (&str, &str) = (pair[0], pair[1]);
            let mut words = head
                .split_whitespace()
                .skip_while(|w| ["do", "then", "else"].contains(w));
            let (Some("for"), Some(name), Some("in")) = (words.next(), words.next(), words.next())
            else {
                return None;
            };
            let body = next.split_whitespace().next() == Some("do");
            (body && words.all(|w| plain(&w))).then_some(name)
        })
        .collect()
}

/// A builtin that can write a variable it is given the name of.
fn is_writer(word: &str) -> bool {
    const WRITERS: &str = "eval source export declare typeset local readonly read unset let \
                           mapfile readarray getopts trap wait";
    WRITERS.split_whitespace().any(|x| x == word)
}

/// Could quoted or heredoc text write a variable of this shell, or a builtin
/// write one by a quoted or glued name? `text` is the unquoted part of the
/// command, `bare` its `bare_words`.
fn may_run_quoted(text: &str, bare: &[String]) -> bool {
    let mut words: Vec<&str> = text
        .split([' ', '\t', '\n', ';', '|', '&', '(', ')', '{', '}'])
        .collect();
    let shell = words.iter().position(|w| {
        matches!(
            shell::basename_noext(w).as_str(),
            "bash" | "sh" | "zsh" | "dash" | "ksh"
        )
    });
    let shell_c = shell.is_some_and(|i| {
        words[i + 1..]
            .iter()
            .any(|f| f.starts_with('-') && f.contains('c'))
    });
    words.extend(bare.iter().map(String::as_str));
    shell_c
        || sources(text)
        || words.iter().any(|w| is_writer(w))
        || (words.contains(&"printf") && words.iter().any(|w| w.starts_with("-v")))
}

/// Take `value` for `name` from a trusted assignment, unless the command
/// text holds another occurrence that could change it (see `distrust`).
/// `fold` (PowerShell text) lets any case of the name find the value.
pub fn assign(
    env: &mut HashMap<String, String>,
    undo: &mut Undo,
    name: String,
    value: String,
    fold: bool,
) {
    let marker = format!("?{name}");
    if env.get(&marker).is_some_and(|count| count == "1") {
        set(env, undo, marker, None);
    }
    if fold {
        set(env, undo, index_key(&name), Some(name.clone()));
    }
    set(env, undo, name, Some(value));
}

/// Look up `name`, falling back to the other of `HOME`/`USERPROFILE`
/// when the exact name isn't set — the two are the same concept on
/// Unix vs. Windows. No other variable gets a fallback: an unset
/// `TEMP`/`TMPDIR`/user variable is left unresolved, the safe direction.
fn lookup_with_fallback<'a>(env: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    let changed = env.contains_key(&format!("?{name}"))
        || env.contains_key(&format!("!{}", name.to_ascii_uppercase()))
        || env.contains_key("!*");
    if changed {
        return Some(UNKNOWN);
    }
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
    // `get`: byte 5 may be inside a character, and a panic would allow.
    if path
        .get(..5)
        .is_some_and(|p| p.eq_ignore_ascii_case("$env:"))
    {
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
        // Not to be followed through an assignment in the command.
        let home = if env.contains_key("!~") {
            UNKNOWN
        } else {
            home
        };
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
    // Not collapsed: `..` must not climb out of an unknown directory.
    if cwd.starts_with(UNKNOWN) {
        return format!("{cwd}/{expanded}");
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
        let own = env.get(&format!("^{var}")).map(String::as_str);
        if let Some(v) = own.or_else(|| env_get(env, var))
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
    // Below a `mktemp` result only plain names count: no `..`, and nothing
    // the shell could still turn into it.
    if let Some(rest) = expand_prefix(path, env).strip_prefix(MKTEMP) {
        return (rest.is_empty() || rest.starts_with('/'))
            && !rest.contains("..")
            && rest
                .chars()
                .all(|c| c.is_alphanumeric() || "/._-".contains(c));
    }
    let climbs = |p: &str| p.starts_with(LOOP) && p.contains("..");
    if climbs(&expand_prefix(path, env)) {
        return false;
    }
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
        assert!(is_temp_path(r"%TEMP%\probe", "C:\\repo", None, &e));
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

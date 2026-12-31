//! Is a `git config`/`branch`/`tag`/`stash list` only a query?

use super::git::parse_git;
use crate::shell;

/// Is `raw` a `git config`/`branch`/`tag`/`stash list` that only reads?
/// Judged on the text itself, since the parsed words lose empty arguments
/// and don't show what the shell expands: only literal, non-empty words are
/// a query.
pub(super) fn git_query(raw: &str, subcommand: &str, ps: bool) -> bool {
    let raw = raw
        .trim_start_matches(['(', '{', ' ', '\t'])
        .trim_end_matches([')', '}', ' ', '\t']);
    // `__SUBSH__` stands for a `$(...)`.
    // `%NAME%` is expanded behind PowerShell's `--%`.
    if ["$", "`", "%", "@(", "@{", "__SUBSH__"]
        .iter()
        .any(|s| raw.contains(s))
    {
        return false;
    }
    let Some(mut words) = plain_words(raw, ps) else {
        return false;
    };
    let keywords = ["if", "then", "elif", "else", "while", "until", "do"];
    let skip = words.iter().take_while(|w| keywords.contains(&w.as_str()));
    words.drain(..skip.count());
    let [git, args @ ..] = words.as_slice() else {
        return false;
    };
    let Some(g) = parse_git(args) else {
        return false;
    };
    if shell::basename_noext(git) != "git" || g.subcommand != subcommand {
        return false;
    }
    let mut globals = args[..args.len() - g.rest.len() - 1].iter();
    while let Some(global) = globals.next() {
        match global.as_str() {
            "-C" => _ = globals.next(),
            "--no-pager" => {}
            _ => return false,
        }
    }
    match subcommand {
        "config" => config_query(&g.rest),
        "branch" => ref_query(&g.rest, true),
        "tag" => ref_query(&g.rest, false),
        _ => stash_list_query(&g.rest),
    }
}

/// The words of one simple command, redirects left out (`is_redirect_ok`
/// judges those). `None` if a word is an empty quoted one or holds more
/// than plain characters, or the shell could make other words of the text.
fn plain_words(raw: &str, ps: bool) -> Option<Vec<String>> {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_./:=*?@^~+,-".contains(c);
    let mut words = Vec::new();
    let (mut cur, mut quoted, mut target) = (String::new(), false, false);
    let mut chars = raw.chars().chain([' ']).peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                quoted = true;
                // PowerShell drops an empty argument, shifting the rest.
                if chars.peek() == Some(&c) {
                    return None;
                }
                loop {
                    match chars.next()? {
                        q if q == c => break,
                        q if plain(q) => cur.push(q),
                        _ => return None,
                    }
                }
                // A doubled quote is a quote character to PowerShell.
                if ps && chars.peek() == Some(&c) {
                    return None;
                }
            }
            ' ' | '\t' | '>' => {
                if c == '>' && !quoted && cur.chars().all(|d| d.is_ascii_digit()) {
                    cur.clear();
                }
                if quoted || !cur.is_empty() {
                    let word = std::mem::take(&mut cur);
                    if !std::mem::take(&mut target) {
                        words.push(word);
                    }
                    quoted = false;
                }
                if c == '>' {
                    while chars.next_if(|n| matches!(n, '>' | '&' | '|')).is_some() {}
                    target = true;
                }
            }
            '&' if chars.peek() == Some(&'>') => {}
            '<' => return None,
            _ if target => cur.push(c),
            // Unquoted `*?@,` may become other words.
            _ if plain(c) && !"*?@,".contains(c) => cur.push(c),
            _ => return None,
        }
    }
    Some(words)
}

/// `git config` reading one key or listing. Git ends the flags at the
/// key, so a later `--list` would be the value being set.
fn config_query(rest: &[String]) -> bool {
    const FLAGS: &[&str] = &[
        "--get",
        "--get-all",
        "--get-regexp",
        "--get-urlmatch",
        "-l",
        "--list",
        "--show-origin",
        "--show-scope",
        "--name-only",
        "-z",
        "--null",
        "--global",
        "--local",
        "--system",
        "--worktree",
        "--includes",
        "--bool",
        "--int",
        "--bool-or-int",
        "--path",
    ];
    let known = |w: &String| FLAGS.contains(&w.as_str()) || w.starts_with("--type=");
    let mut before = Vec::new();
    let mut i = 0;
    while let Some(w) = rest.get(i) {
        if ["-f", "--file", "--blob", "--default"].contains(&w.as_str()) {
            i += 2;
        } else if known(w) {
            i += 1;
        } else {
            break;
        }
        before.push(w.as_str());
    }
    let after = rest.get(i..).unwrap_or_default();
    if before.contains(&"--default") && !before.contains(&"--get") {
        return false;
    }
    let gets = |flags: &[&str]| before.iter().any(|f| flags.contains(f));
    // Takes a section or key, then the URL to match it against.
    if gets(&["--get-urlmatch"]) {
        return matches!(after, [key, url] if !key.starts_with('-') && !url.starts_with('-'));
    }
    match after {
        [] => gets(&["-l", "--list"]),
        [sub, tail @ ..] if sub == "list" => tail.iter().all(known),
        [sub, tail @ ..] if sub == "get" => {
            let keys: Vec<_> = tail.iter().filter(|w| !known(w)).collect();
            matches!(keys[..], [k] if !k.starts_with('-'))
        }
        // A key has a dot; `edit` and other new subcommands have none.
        [key] => {
            !key.starts_with('-')
                && (key.contains('.') || before.iter().any(|f| f.starts_with("--get")))
        }
        // The second is then a pattern for the values, not a new one.
        [key, _] => !key.starts_with('-') && gets(&["--get", "--get-all", "--get-regexp"]),
        _ => false,
    }
}

/// `git branch` (`branch`) or `git tag` only listing: known flags, and
/// other words only as a flag's value or as patterns after `-l`/`--list`.
fn ref_query(rest: &[String], branch: bool) -> bool {
    const FILTERS: &[&str] = &[
        "--contains",
        "--no-contains",
        "--merged",
        "--no-merged",
        "--points-at",
    ];
    const PLAIN: &[&str] = &[
        "-l",
        "--list",
        "--column",
        "--no-column",
        "--color",
        "--no-color",
        "-i",
        "--ignore-case",
        "--omit-empty",
    ];
    const BRANCH: &[&str] = &["--all", "--remotes", "--verbose", "--show-current"];
    let (mut list, mut pattern) = (false, false);
    let mut words = rest.iter().peekable();
    while let Some(word) = words.next() {
        let w = word.as_str();
        let (name, value) = w.split_once('=').map_or((w, None), |(n, v)| (n, Some(v)));
        if FILTERS.contains(&name) {
            if value.is_none() {
                words.next_if(|v| !v.starts_with('-'));
            }
        } else if matches!(name, "--sort" | "--format") {
            if value.is_none() {
                words.next();
            }
        } else if PLAIN.contains(&w) {
            list |= w == "-l" || w == "--list";
        } else if let Some(letters) = w.strip_prefix('-') {
            let known = if branch {
                BRANCH.contains(&w)
                    || (!letters.is_empty() && letters.chars().all(|c| "arvli".contains(c)))
            } else {
                letters
                    .strip_prefix('n')
                    .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
            };
            if !known {
                return false;
            }
            list |= branch && !w.starts_with("--") && w.contains('l');
        } else {
            pattern = true;
        }
    }
    list || !pattern
}

/// `git stash list` with display flags only; others, such as
/// `--output=<file>`, can write.
fn stash_list_query(rest: &[String]) -> bool {
    let [list, flags @ ..] = rest else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let mut count_next = false;
    let known = flags.iter().all(|f| {
        if std::mem::take(&mut count_next) {
            return digits(f);
        }
        count_next = f == "-n";
        count_next
            || matches!(f.as_str(), "--oneline" | "--stat")
            || ["--format=", "--pretty=", "--date="]
                .iter()
                .any(|p| f.starts_with(p))
            || f.strip_prefix('-').is_some_and(digits)
    });
    list == "list" && known && !count_next
}

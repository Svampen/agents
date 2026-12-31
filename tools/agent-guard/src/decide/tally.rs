//! The `tally` role: an allow-list.

use super::walk;
use std::collections::HashMap;

use crate::shell::{self, Dialect, SimpleCommand};

/// `tally` is an allow-list. It needs one plain command per call, joined
/// at most by pipes, `&&` and `;`, so the raw text is checked first (see
/// `tally_unreadable`); then every simple command must be one of those in
/// `tally_allows`.
///
/// Known gaps: any file named `room-asks` passes, wherever it is; git
/// still runs whatever diff drivers the repository's own config names.
pub(super) fn decide_tally(
    command: &str,
    cwd: &str,
    env: &HashMap<String, String>,
    tool_name: &str,
) -> Option<String> {
    let dialect = Dialect::from_tool_name(tool_name);
    if let Some(what) = tally_unreadable(command, dialect) {
        return Some(reason_tally(what));
    }
    let check = |sc: &SimpleCommand, _: &str, _: &HashMap<String, String>| -> Option<String> {
        if !sc
            .redirect_targets
            .iter()
            .all(|t| tally_discards(t, dialect))
        {
            return Some(reason_tally(&format!("`{}` redirects to a file", sc.raw)));
        }
        // Windows PowerShell 5.1 does not escape these when it starts a
        // program, so one argument can arrive as several.
        let splits = dialect == Dialect::PowerShell
            && sc
                .words
                .iter()
                .any(|w| w.contains('"') || (w.ends_with('\\') && w.contains(char::is_whitespace)));
        // The shell would turn it into file names, which can read as options.
        if sc.words_unquoted_glob.contains(&true) {
            return Some(reason_tally(&format!(
                "`{}` has an unquoted `*`, `?` or `[`",
                sc.raw
            )));
        }
        // No words: a redirect on its own, checked above.
        // An empty value is dropped from `words`, so a file could pose as it.
        let empty_value = sc.words.first().is_some_and(|w| w == "cut")
            && (sc.raw.contains("\"\"") || sc.raw.contains("''"));
        let allowed = sc.words.is_empty()
            // Index 0: no wrapper, call operator or `NAME=value` in front.
            || (!splits
                && !sc.keyword
                && !empty_value
                && sc.command_index() == Some(0)
                && tally_allows(&sc.words[0], &sc.words[1..], dialect));
        (!allowed).then(|| reason_tally(&format!("`{}` is not allowed", sc.raw)))
    };
    walk(command, dialect, cwd, env, &check, reason_tally, false)
}

/// Text that can define, substitute or hide a command, or that a shell
/// splits differently from `shell::parse`. Refused wherever it stands,
/// quoted or not, except `(` and `)` inside quotes.
fn tally_unreadable(command: &str, dialect: Dialect) -> Option<&'static str> {
    let ps = dialect == Dialect::PowerShell;
    if command.contains(['{', '}', '`', '<']) || has_unquoted_paren(command, ps) {
        return Some("brackets, backticks and `<` can't be checked");
    }
    // Ordinary letters and digits of any language are fine, also as a
    // letter followed by a combining accent (macOS paths).
    let odd = |c: char| {
        if c.is_ascii() {
            c.is_ascii_control()
        } else {
            !(c.is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(&c))
                // Letters that show as blank.
                || matches!(c, '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}')
        }
    };
    if command.contains(odd) {
        return Some(
            "line breaks, tabs, unusual spaces, typographic punctuation and symbols can't be checked",
        );
    }
    // The only `$`: PowerShell's `>$null`.
    let null_redirect = |i: usize| {
        let after = &command[i + 1..];
        ps && command[..i].trim_end_matches(' ').ends_with('>')
            && after
                .get(..4)
                .is_some_and(|w| w.eq_ignore_ascii_case("null"))
            && (after.len() == 4 || after[4..].starts_with([' ', ';', '|', '&']))
    };
    if command.match_indices('$').any(|(i, _)| !null_redirect(i)) {
        return Some("`$` can't be checked");
    }
    // The parser drops these quotes, so `> '&1'` would pass for `>&1`.
    if ["'&", "\"&", "\\&"].iter().any(|s| command.contains(s)) {
        return Some("a quoted or escaped `&` can't be checked");
    }
    // Splatting, the stop-parsing token and a doubled, literal quote.
    if ps && ["@", "--%", "\"\""].iter().any(|s| command.contains(s)) {
        return Some("`@`, `--%` and doubled quotes can't be checked in PowerShell");
    }
    None
}

/// Is there a `(` or `)` outside quotes, or a quote left open?
fn has_unquoted_paren(command: &str, ps: bool) -> bool {
    let mut quote = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            // Bash: `\"` does not end a string, nor start one.
            Some('"') | None if c == '\\' && !ps => {
                if matches!(chars.next(), Some('(' | ')')) && quote.is_none() {
                    return true;
                }
            }
            Some(_) => {}
            None if c == '\'' || c == '"' => quote = Some(c),
            None if c == '(' || c == ')' => return true,
            None => {}
        }
    }
    quote.is_some()
}

/// Does a redirect to `target` write no file in this shell? `nul` and
/// `$null` are ordinary file names to Bash outside Windows.
fn tally_discards(target: &str, dialect: Dialect) -> bool {
    // An fd duplication or close (`2>&1`, `>&-`).
    target.strip_prefix('&').is_some_and(shell::is_fd_word)
        || if dialect == Dialect::PowerShell {
            target.eq_ignore_ascii_case("nul") || target.eq_ignore_ascii_case("$null")
        } else {
            target == "/dev/null"
        }
}

/// May `tally` run the command word `name` with `args`?
fn tally_allows(name: &str, args: &[String], dialect: Dialect) -> bool {
    // Anything else (`*`, `?`, `[`, ...) may make the shell run another program.
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || " _-./\\:~".contains(c))
    {
        return false;
    }
    // The collector, at any path. All others only by bare name, so that
    // `./git` is not git.
    if matches!(
        name.rsplit(['/', '\\']).next(),
        Some("room-asks" | "room-asks.exe")
    ) {
        return true;
    }
    if name == "cd" || name == "echo" {
        return true;
    }
    // PowerShell passes `a,--flag` to a program as two arguments.
    let ps = dialect == Dialect::PowerShell;
    let hides_flag = ps
        && args
            .iter()
            .any(|a| a.split(',').skip(1).any(|part| part.starts_with('-')));
    match name.strip_suffix(".exe").unwrap_or(name) {
        // No comma at all for git: `a,/x` would hide a path as well.
        "git" => !(ps && args.iter().any(|a| a.contains(','))) && tally_git(args),
        "gh" | "glab" => {
            !hides_flag
                && matches!(args, [a, b, ..] if a == "issue" && b == "view")
                && !args.iter().any(|a| {
                    a == "--web"
                        || a.starts_with("--web=")
                        // `-w`, also in a cluster such as `-cw`.
                        || (a.starts_with('-') && !a.starts_with("--") && a.contains('w'))
                })
        }
        "tea" => {
            !hides_flag
                && matches!(args, [a, n, ..] if (a == "issues" || a == "issue")
                    && !n.is_empty()
                    && n.chars().all(|c| c.is_ascii_digit()))
        }
        "head" | "tail" => tally_head_tail(args),
        "wc" => args
            .iter()
            .all(|a| a.starts_with('-') && !a.starts_with("--f")),
        "grep" => tally_grep(args),
        "cut" => tally_cut(args),
        _ => false,
    }
}

/// `git diff`, `rev-parse` or `merge-base`, with no global option but the
/// pager ones: the others change the config or the folder.
fn tally_git(args: &[String]) -> bool {
    // Help can open a viewer or a browser.
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return false;
    }
    let mut rest = args.iter().skip_while(|a| *a == "--no-pager" || *a == "-P");
    match rest.next().map(String::as_str) {
        Some("rev-parse" | "merge-base") => true,
        Some("diff") => tally_git_diff(rest),
        _ => false,
    }
}

/// Deny `git diff` arguments that write a file, run a program or read
/// outside the repository. `--` does not end the option check, since it
/// can be the value of an option such as `-G`.
fn tally_git_diff<'a>(args: impl Iterator<Item = &'a String>) -> bool {
    const DENIED: [&str; 4] = ["--output", "--ext-diff", "--textconv", "--no-index"];
    for a in args {
        // `-O<file>` reads any file as the order file.
        if a.starts_with("-O") {
            return false;
        }
        if a.starts_with("--") && a != "--" {
            // git takes any unambiguous start of a long option. `--text`
            // is an option of its own.
            let flag = a.split('=').next().unwrap_or(a);
            if flag != "--text" && DENIED.iter().any(|d| d.starts_with(flag)) {
                return false;
            }
        } else if !a.starts_with('-') {
            // A path outside the repository makes git act as `--no-index`.
            let outside = a.starts_with(['/', '\\', '~'])
                || a.chars().nth(1) == Some(':')
                    && a.starts_with(|c: char| c.is_ascii_alphabetic())
                || a.split(['/', '\\']).any(|part| part == "..");
            if outside {
                return false;
            }
        }
    }
    true
}

/// `head`/`tail` reading their input only: every word is a flag or the
/// count that follows one.
fn tally_head_tail(args: &[String]) -> bool {
    let mut count_next = false;
    args.iter().all(|a| {
        if std::mem::take(&mut count_next) {
            return a
                .chars()
                .all(|c| c.is_ascii_digit() || "+-kKmMbB".contains(c));
        }
        count_next = matches!(a.as_str(), "-n" | "-c" | "--lines" | "--bytes");
        a.starts_with('-')
    })
}

/// `grep` reading its input only: a pattern and known flags. `-f`, `-r`,
/// `-d` and any flag not listed here are denied.
fn tally_grep(args: &[String]) -> bool {
    const FLAGS: &str = "abcEFGhHiIlLnoPqsTUvwxzZ";
    const LONG: &[&str] = &[
        "--count",
        "--extended-regexp",
        "--fixed-strings",
        "--ignore-case",
        "--invert-match",
        "--line-number",
        "--only-matching",
        "--quiet",
        "--word-regexp",
        "--line-regexp",
        "--line-buffered",
    ];
    const LONG_VALUE: &[&str] = &[
        "--regexp=",
        "--max-count=",
        "--after-context=",
        "--before-context=",
        "--context=",
        "--color=",
        "--colour=",
    ];
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let (mut pattern_flag, mut operands) = (false, 0);
    let mut args = args.iter();
    while let Some(a) = args.next() {
        let a = a.as_str();
        if a == "--" {
            operands += args.by_ref().count();
        } else if a.starts_with("--") {
            pattern_flag |= a.starts_with("--regexp=");
            let known =
                LONG.contains(&a) || a == "--color" || LONG_VALUE.iter().any(|f| a.starts_with(f));
            if !known {
                return false;
            }
        } else if let Some(cluster) = a.strip_prefix('-').filter(|c| !c.is_empty()) {
            if matches!(a, "-m" | "-A" | "-B" | "-C") {
                args.next();
            } else if let Some(pattern) = cluster.strip_prefix('e') {
                pattern_flag = true;
                if pattern.is_empty() {
                    args.next();
                }
            } else if let Some(flags) = cluster.strip_suffix('e')
                && flags.chars().all(|c| FLAGS.contains(c))
            {
                pattern_flag = true;
                args.next();
            } else if !(cluster.starts_with(['m', 'A', 'B', 'C']) && digits(&cluster[1..])
                || cluster
                    .chars()
                    .all(|c| FLAGS.contains(c) || c.is_ascii_digit()))
            {
                return false;
            }
        } else {
            operands += 1;
        }
    }
    operands <= usize::from(!pattern_flag)
}

/// `cut` reading its input only: known flags and their values.
fn tally_cut(args: &[String]) -> bool {
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--complement" => {}
            "-b" | "-c" | "-d" | "-f" => {
                args.next();
            }
            a if ["-b", "-c", "-d", "-f"].iter().any(|f| a.starts_with(f)) => {}
            _ => return false,
        }
    }
    true
}

fn reason_tally(what: &str) -> String {
    format!(
        "agent-guard (tally): {what}. Allowed: room-asks, git diff/rev-parse/merge-base, \
         gh/glab issue view, tea issue <number>, head/tail/wc/grep/cut on piped input, echo and cd; \
         one plain command per call, no file redirects."
    )
}

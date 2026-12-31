//! Keywords, parens, braces and script blocks around a command.

use super::Dialect;
use super::quoting::quoted_span;

/// The command in `seg` behind any leading keywords, `!`, `case` pattern
/// or function header, else `seg`. `case` is the number of open `case`s
/// and whether a pattern may come next. Also: was it cut at a `)`? That is
/// a guess, so the caller then judges all of `seg` too.
pub(super) fn after_keywords<'a>(
    seg: &'a str,
    case: &mut (usize, bool),
    dialect: Dialect,
) -> (&'a str, bool) {
    const BEFORE: &[&str] = &[
        "if", "then", "elif", "else", "elseif", "while", "until", "do", "coproc",
    ];
    let is = |w: &str| BEFORE.iter().any(|k| w.eq_ignore_ascii_case(k));
    let end = |s: &str| s.find([' ', '\t', '{', '(', '!']).unwrap_or(s.len());
    let (mut cut, mut rest, mut coproc) = (seg, seg, false);
    let (mut paren, mut at_paren) = (None, false);
    // `seg` as characters and where each starts, made once.
    let mut chars: Option<(Vec<char>, Vec<usize>)> = None;
    let mut paren_from = |from: usize| {
        let (chars, at) = chars.get_or_insert_with(|| {
            let (at, chars): (Vec<_>, Vec<_>) = seg.char_indices().unzip();
            (chars, at)
        });
        let i = at.partition_point(|&i| i < from);
        unquoted_paren(chars, i, dialect).map(|i| at[i])
    };
    loop {
        rest = rest.trim_start_matches([' ', '\t', '{', '(']);
        // Each found once per segment, not once per keyword.
        if case.1 {
            let from = seg.len() - rest.len();
            if paren.is_none_or(|p: Option<usize>| p.is_some_and(|p| p < from)) {
                paren = Some(paren_from(from));
            }
            if let Some(Some(p)) = paren
                && seg[p..].starts_with(')')
            {
                case.1 = false;
                let after = seg[p..].trim_start_matches([')', ' ', '\t']);
                (cut, rest, at_paren) = (after, after, true);
                continue;
            }
        }
        let (word, tail) = rest.split_at(end(rest));
        let next = tail.trim_start();
        let name = !word.is_empty() && !word.contains(['=', '$', '\'', '"']);
        if let Some(after) = rest.strip_prefix('!') {
            (cut, rest) = (after, after);
        } else if (is(word) && !next.is_empty())
            || (coproc && next.starts_with('{'))
            || (word == "time" && (next.starts_with(['{', '(', '!']) || is(&next[..end(next)])))
        {
            coproc = word == "coproc";
            (cut, rest) = (tail, tail);
        } else if word == "case"
            && let Some((_, after)) = next.split_once(" in")
        {
            *case = (case.0 + 1, true);
            rest = after.trim_start();
        } else if word == "for"
            && let Some(after) = next[end(next)..].trim_start().strip_prefix("do ")
        {
            (cut, rest) = (after, after);
        } else if word == "function" {
            let after = &next[end(next)..];
            let after = after.trim_start().strip_prefix("()").unwrap_or(after);
            (cut, rest) = (after, after);
        } else if name
            && let Some(after) = next.strip_prefix('(')
            && let Some(after) = after.trim_start().strip_prefix(')')
        {
            (cut, rest) = (after, after);
        } else {
            if word == "esac" {
                case.0 = case.0.saturating_sub(1);
                case.1 = false;
            }
            // `for ((..;..;..)) do X`: the last part of the header.
            if let Some(p) = paren_from(seg.len() - cut.len()).map(|p| p + cut.len() - seg.len())
                && let Some(after) = cut[p..].strip_prefix("))")
                && let Some(after) = after.trim_start().strip_prefix("do")
                && after.starts_with([' ', '\t', '\n', '{'])
            {
                return (after, true);
            }
            return (cut, at_paren);
        }
    }
}

/// Where the first `(` or `)` outside quotes and escapes is in `chars`,
/// read from `i` on.
fn unquoted_paren(chars: &[char], mut i: usize, dialect: Dialect) -> Option<usize> {
    while i < chars.len() {
        match quoted_span(chars, i, dialect) {
            Some(span) => i = span.end,
            None if matches!(chars[i], '(' | ')') => return Some(i),
            None => i += 1,
        }
    }
    None
}

/// The inside of each outermost unquoted `{ }` and `if`/`while`/`until`
/// `( )` in PowerShell text. Nested ones are found when that is parsed.
pub(super) fn script_blocks(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    let (mut depth, mut start, mut open, mut close) = (0usize, 0, '{', '}');
    while i < chars.len() {
        if let Some(span) = quoted_span(&chars, i, Dialect::PowerShell) {
            i = span.end;
            continue;
        }
        let c = chars[i];
        let condition = || {
            let back = chars[..i].iter().rev().skip_while(|c| c.is_whitespace());
            let back = back.take(5).collect::<String>().to_lowercase();
            ["fi", "elihw", "litnu"].iter().any(|k| back.starts_with(k))
        };
        if depth == 0 && (c == '{' || (c == '(' && condition())) {
            (depth, start, open) = (1, i + 1, c);
            close = if c == '{' { '}' } else { ')' };
        } else if depth > 0 && c == open {
            depth += 1;
        } else if depth > 0 && c == close {
            depth -= 1;
            if depth == 0 {
                out.push(chars[start..i].iter().collect());
            }
        }
        i += 1;
    }
    if depth > 0 {
        out.push(chars[start..].iter().collect());
    }
    out
}

/// Strip a leading `{`/`(` and trailing `}`/`)` grouping token from
/// `words`, glued to the first/last word or standing alone — e.g.
/// `{rm`/`rm}`/`{`/`}` and the `(`/`)` equivalents. Loops so nested or
/// doubled grouping (`{(rm ...)}`) is fully unwrapped. Returns whether
/// anything was stripped, so the caller can mark the command as having
/// come from an untracked group (see `SimpleCommand::grouped`).
///
/// `leading_quoted`/`trailing_quoted` are parallel to `words` (see
/// `tokenize_simple`'s `words_leading_quoted`/`words_trailing_quoted`):
/// a word whose first/last character actually came from inside quotes
/// or a backslash/backtick escape (`'$(rm -rf /)'`, `"a)"`) is real
/// data, not a grouping token, even though quote resolution has already
/// made it indistinguishable in `words[..]` itself — a leading/trailing
/// strip is only ever performed while the corresponding flag is `false`.
pub(super) fn strip_grouping_tokens<T>(
    words: &mut Vec<String>,
    flags: &mut Vec<T>,
    leading_quoted: &mut Vec<bool>,
    trailing_quoted: &mut Vec<bool>,
) -> bool {
    let mut stripped = false;
    // PowerShell's call operator (`&`) or dot-sourcing (`.`) applied
    // directly to a script block — `& { ... }` / `. { ... }` — names
    // the block, not a background job (`&`, which `split_simple`
    // already keeps out of this word list — see its own `&` handling)
    // or a literal `.` command; strip the operator explicitly so the
    // block's own leading `{`/`(` is then stripped by the loop below.
    if words.len() >= 2
        && (words[0] == "&" || words[0] == ".")
        && (words[1].starts_with('{') || words[1].starts_with('('))
        && !leading_quoted.get(1).copied().unwrap_or(false)
    {
        words.remove(0);
        flags.remove(0);
        leading_quoted.remove(0);
        trailing_quoted.remove(0);
        stripped = true;
    }
    let mut n = 0;
    while let Some(first) = words.get(n) {
        if leading_quoted.get(n).copied().unwrap_or(false) {
            break;
        }
        // A placeholder (`xargs -I {}`) is never the first word, so a
        // leading `{}`/`()` is an empty group: strip it, or the command
        // after it would pass as its arguments.
        let rest = first.trim_start_matches(['{', '(']);
        let opened = &first[..first.len() - rest.len()];
        let empty = rest.is_empty()
            || (rest == "}" && opened.ends_with('{'))
            || (rest == ")" && opened.ends_with('('))
            || first == "{}"
            || first == "()";
        stripped |= empty || !opened.is_empty();
        if empty {
            n += 1;
            continue;
        }
        if !opened.is_empty() {
            words[n] = rest.to_string();
        }
        break;
    }
    words.drain(..n);
    flags.drain(..n);
    leading_quoted.drain(..n);
    trailing_quoted.drain(..n);
    while let Some(last) = words.last() {
        if trailing_quoted.last().copied().unwrap_or(false) {
            break;
        }
        if last == "{}" || last == "()" {
            break;
        }
        if last == "}" || last == ")" {
            words.pop();
            flags.pop();
            leading_quoted.pop();
            trailing_quoted.pop();
            stripped = true;
            continue;
        }
        if let Some(shorter) = last.strip_suffix('}').or_else(|| last.strip_suffix(')')) {
            // All of them at once, but an empty group stays.
            let trimmed = last.trim_end_matches(['}', ')']);
            let rest = match trimmed {
                "{" if last.starts_with("{}") => &last[..2],
                "(" if last.starts_with("()") => &last[..2],
                "{" | "(" => shorter,
                _ => trimmed,
            };
            stripped = true;
            let idx = words.len() - 1;
            if rest.is_empty() {
                words.pop();
                flags.pop();
                leading_quoted.pop();
                trailing_quoted.pop();
            } else {
                words[idx] = rest.to_string();
            }
            continue;
        }
        break;
    }
    stripped
}

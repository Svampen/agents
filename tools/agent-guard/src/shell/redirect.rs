//! Redirect operators and fd words.

use super::Dialect;
use super::wrappers::is_inert;

/// A redirect operator, without any fd prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Redirect {
    /// `>`, `>>`, `>|`, `&>`, `&>>` and `<>`: the word is a file that
    /// gets written or created.
    Write,
    /// `>&`: an fd duplication or close if the word is one (see
    /// `is_fd_word`), else a write to the file of that name.
    Dup,
    /// `<`, `<<`, `<<-`, `<<<` and `<&`: the word is only read.
    Input,
}

/// The redirect operator starting at `chars[i]`, which must be outside
/// any quoting, and its length. Every scanner that cares about redirects
/// goes through here, so they cannot disagree about where one ends.
pub(super) fn redirect_op(chars: &[char], i: usize) -> Option<(usize, Redirect)> {
    let at = |k: usize| chars.get(i + k).copied();
    match (chars[i], at(1)) {
        ('&', Some('>')) => {
            let len = if at(2) == Some('>') { 3 } else { 2 };
            Some((len, Redirect::Write))
        }
        ('>', Some('>' | '|')) | ('<', Some('>')) => Some((2, Redirect::Write)),
        ('>', Some('&')) => Some((2, Redirect::Dup)),
        ('>', _) => Some((1, Redirect::Write)),
        ('<', Some('<')) => {
            let len = if matches!(at(2), Some('<' | '-')) {
                3
            } else {
                2
            };
            Some((len, Redirect::Input))
        }
        ('<', Some('&')) => Some((2, Redirect::Input)),
        ('<', _) => Some((1, Redirect::Input)),
        _ => None,
    }
}

/// Is `word`, after `>&`, an fd to duplicate or close (`1`, `-`, `3-`)
/// rather than a file name?
pub(crate) fn is_fd_word(word: &str) -> bool {
    let digits = word.strip_suffix('-').unwrap_or(word);
    !word.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// The end of an unquoted fd word (see `is_fd_word`) at `chars[i]`, when
/// nothing more is glued to it. The `)` closing a group is not part of
/// it, so that `(cmd 2>&1)` names no file.
pub(super) fn fd_word_end(chars: &[char], i: usize, dialect: Dialect) -> Option<usize> {
    let mut j = i;
    while chars.get(j).is_some_and(char::is_ascii_digit) {
        j += 1;
    }
    if chars.get(j) == Some(&'-') {
        j += 1;
    }
    let ends = match chars.get(j) {
        None | Some(' ' | '\t' | '<' | '>' | ')') => true,
        Some('}') => dialect != Dialect::Posix,
        Some('`') => dialect == Dialect::Posix,
        Some('&') => chars.get(j + 1) == Some(&'>'),
        _ => false,
    };
    (j > i && ends).then_some(j)
}

/// Is `word`, which runs up to the redirect operator at `chars[i]`, part
/// of that redirect: an fd number, PowerShell's `*`, or Bash's `{name}`
/// (only when written literally)?
pub(super) fn is_fd_prefix(chars: &[char], i: usize, word: &str, dialect: Dialect) -> bool {
    if word == "*" || (!word.is_empty() && word.chars().all(|c| c.is_ascii_digit())) {
        return true;
    }
    let Some(name) = word.strip_prefix('{').and_then(|w| w.strip_suffix('}')) else {
        return false;
    };
    let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_[]".contains(c));
    let literal = i.checked_sub(word.chars().count()).is_some_and(|start| {
        chars[start..i].iter().copied().eq(word.chars())
            && (start == 0 || matches!(chars[start - 1], ' ' | '\t' | '('))
    });
    dialect == Dialect::Posix && is_name && literal
}

/// Is `s` nothing but complete, plain output redirects (`>f`, `2>> f`,
/// `&>f`, `2>&1`)? Anything else, including one without a target
/// (`env >`) or an input redirect, is not.
pub(super) fn only_plain_redirects(s: &str) -> bool {
    const BLANK: [char; 2] = [' ', '\t'];
    let mut rest = s.trim_start_matches(BLANK);
    while !rest.is_empty() {
        let op = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        // `&>` takes no fd number.
        if !(op.starts_with('>') || (op == rest && op.starts_with("&>"))) {
            return false;
        }
        let chars: Vec<char> = op.chars().take(3).collect();
        let Some((len, _)) = redirect_op(&chars, 0) else {
            return false;
        };
        // The operator is ASCII, so its length is also a byte offset.
        let after = op[len..].trim_start_matches(BLANK);
        let (target, tail) = after.split_at(after.find(BLANK).unwrap_or(after.len()));
        let placeholder = target.contains("__SUBSH__") || target.contains("__HERESTR__");
        if target.is_empty() || placeholder || !target.chars().all(is_inert) {
            return false;
        }
        rest = tail.trim_start_matches(BLANK);
    }
    true
}

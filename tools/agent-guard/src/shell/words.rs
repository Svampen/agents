//! Splitting text into substitutions, simple commands and words.

use super::quoting::{double_quote_escape, quoted_span};
use super::redirect::{Redirect, fd_word_end, is_fd_prefix, is_fd_word, redirect_op};
use super::{Dialect, Sep};

/// Replace `$( ... )` with a placeholder word, returning the inner text
/// for recursive checking — whether or not it appears inside a
/// double-quoted word: real shells still perform command substitution
/// there (the `$(...)` opens its own fresh quoting context, so e.g. a
/// nested `"..."` immediately inside it is not part of the same quoted
/// string as the surrounding one — the scan below reads it on its own).
/// Only single quotes, `$'...'` and an escaped `$` make `$(...)`
/// literal data. Backtick command substitution is NOT recursed into
/// (known gap — see lib.rs). `s` must already be free of comments and
/// heredoc bodies, whose parens and quotes would otherwise count.
pub(super) fn extract_subshells(s: &str, dialect: Dialect) -> (String, Vec<String>) {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut recurse = Vec::new();
    let mut i = 0usize;
    let mut in_double = false;
    while i < chars.len() {
        let c = chars[i];
        // Outside double quotes, take quoted text and escapes whole.
        // `"` (and `$"`) is walked instead: `$(...)` still runs inside.
        let opens_double = c == '"' || (c == '$' && chars.get(i + 1) == Some(&'"'));
        if !in_double
            && !opens_double
            && let Some(span) = quoted_span(&chars, i, dialect)
        {
            out.extend(&chars[i..span.end]);
            i = span.end;
            continue;
        }
        if c == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            let mut depth = 1i32;
            let mut j = i + 2;
            let start = j;
            while j < chars.len() && depth > 0 {
                if let Some(span) = quoted_span(&chars, j, dialect) {
                    j = span.end;
                    continue;
                }
                match chars[j] {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            let end = j.saturating_sub(1).max(start);
            let inner: String = chars[start..end.min(chars.len())].iter().collect();
            recurse.push(inner);
            out.push_str("__SUBSH__");
            i = j;
            continue;
        }
        if in_double && let Some(len) = double_quote_escape(&chars, i, dialect) {
            out.extend(&chars[i..i + len]);
            i += len;
            continue;
        }
        if c == '"' {
            in_double = !in_double;
        }
        out.push(c);
        i += 1;
    }
    (out, recurse)
}

/// Split on top-level `;`, `&&`, `||`, `|`, `&` and newlines, pairing
/// each part with the separator that follows it (`Sep::End` for the
/// last). Redirect operators are kept whole, so the `|` of `>|` and the
/// `&` of `>&` or `&>` don't split.
pub(super) fn split_simple(s: &str, dialect: Dialect) -> Vec<(String, Sep)> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if let Some(span) = quoted_span(&chars, i, dialect) {
            cur.extend(&chars[i..span.end]);
            i = span.end;
            continue;
        }
        if let Some((len, _)) = redirect_op(&chars, i) {
            cur.extend(&chars[i..i + len]);
            i += len;
            continue;
        }
        match c {
            '\n' | ';' => {
                out.push((std::mem::take(&mut cur), Sep::Sequence));
                i += 1;
            }
            '&' if i + 1 < chars.len() && chars[i + 1] == '&' => {
                out.push((std::mem::take(&mut cur), Sep::And));
                i += 2;
            }
            '|' if i + 1 < chars.len() && chars[i + 1] == '|' => {
                out.push((std::mem::take(&mut cur), Sep::Conditional));
                i += 2;
            }
            '|' => {
                out.push((std::mem::take(&mut cur), Sep::Pipe));
                i += 1;
            }
            '&' => {
                // PowerShell's call operator directly applied to a
                // script block (`& { ... }` / `& ( ... )`) — nothing
                // accumulated yet in this segment, and the next
                // non-space character opens a block — is not the
                // background operator; leave it as a literal character
                // so it stays in the same simple command as the block,
                // and `strip_grouping_tokens` makes the call explicit.
                let opens_block = chars[i + 1..]
                    .iter()
                    .find(|ch| **ch != ' ' && **ch != '\t')
                    .is_some_and(|ch| *ch == '{' || *ch == '(');
                if cur.trim().is_empty() && opens_block {
                    cur.push(c);
                } else {
                    out.push((std::mem::take(&mut cur), Sep::Background));
                }
                i += 1;
            }
            _ => {
                cur.push(c);
                i += 1;
            }
        }
    }
    out.push((cur, Sep::End));
    out
}

/// Is `\` immediately followed by `next` a backslash in front of an
/// ordinary path character (ASCII alphanumeric, `.`, `_` or `-`)? Bash
/// drops it, which is what mangles an unquoted Windows path (and what
/// lets `r\m` run `rm`). `\ `, `\;`, `\$`, `\"`, `\\` and the like are
/// deliberate escapes and are not flagged.
fn is_droppable_path_backslash(next: Option<char>) -> bool {
    matches!(next, Some(c) if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

/// Is `word` a drive letter and colon, or does it start with one?
fn starts_with_drive(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.next() == Some(':')
}

/// Does a word, or its value after `=`, begin like a Windows path (`C:`)
/// or a variable (`$X`)? Such a word keeps its droppable backslashes, so
/// the path checks still see its components.
fn keeps_backslashes(word: &str) -> bool {
    let value = word.split_once('=').map_or(word, |(_, v)| v);
    [word, value]
        .iter()
        .any(|w| w.starts_with('$') || starts_with_drive(w))
}

/// A word being tokenized.
#[derive(Default)]
struct WordBuf {
    /// The word as the command will receive it.
    text: String,
    /// Like `text`, but with every unquoted path backslash still there,
    /// for messages.
    spelled: String,
    /// See `SimpleCommand::words_unquoted_backslash`.
    backslash: bool,
    /// See `SimpleCommand::words_unquoted_glob`.
    glob: bool,
    /// Did the first/last character come from inside quotes or an escape?
    leading_quoted: bool,
    trailing_quoted: bool,
}

impl WordBuf {
    fn push(&mut self, s: &str, quoted: bool) {
        if s.is_empty() {
            return;
        }
        if self.text.is_empty() {
            self.leading_quoted = quoted;
        }
        self.trailing_quoted = quoted;
        self.text.push_str(s);
        self.spelled.push_str(s);
    }

    /// Consume the quoted string, escape or plain character at
    /// `chars[*i]`.
    fn read(&mut self, chars: &[char], i: &mut usize, dialect: Dialect) {
        let c = chars[*i];
        let droppable = dialect == Dialect::Posix
            && c == '\\'
            && is_droppable_path_backslash(chars.get(*i + 1).copied());
        // `C:\ ` and a lone `\ ` are read as a path ending in `\`, not
        // as an escaped blank, so that a search from `C:\` or `\` is
        // still recognised.
        let bare_root = dialect == Dialect::Posix
            && c == '\\'
            && matches!(chars.get(*i + 1), Some(' ' | '\t'))
            && (self.text.is_empty() || (self.text.len() == 2 && starts_with_drive(&self.text)));
        if bare_root {
            self.push("\\", false);
            *i += 1;
        } else if droppable {
            let next = chars[*i + 1];
            self.backslash = true;
            if keeps_backslashes(&self.text) {
                self.push(&format!("\\{next}"), false);
            } else {
                self.push(&next.to_string(), false);
                self.spelled.insert(self.spelled.len() - 1, '\\');
            }
            *i += 2;
        } else if let Some(span) = quoted_span(chars, *i, dialect) {
            self.push(&span.text, true);
            *i = span.end;
        } else {
            self.glob |= matches!(c, '*' | '?' | '[');
            self.push(c.encode_utf8(&mut [0; 4]), false);
            *i += 1;
        }
    }
}

/// The word starting at `chars[*i]`, e.g. a redirect target. Like the
/// shell, it ends at a blank or at the next redirect operator.
fn read_word(chars: &[char], i: &mut usize, dialect: Dialect) -> WordBuf {
    let mut word = WordBuf::default();
    while *i < chars.len() && !matches!(chars[*i], ' ' | '\t') && redirect_op(chars, *i).is_none() {
        word.read(chars, i, dialect);
    }
    word
}

/// One simple command's words and redirect targets.
#[derive(Default)]
pub(super) struct Tokens {
    pub(super) words: Vec<String>,
    /// Per word: `words_unquoted_backslash`, the spelling and
    /// `words_unquoted_glob`.
    pub(super) words_backslash: Vec<(bool, String, bool)>,
    pub(super) words_leading_quoted: Vec<bool>,
    pub(super) words_trailing_quoted: Vec<bool>,
    pub(super) redirects: Vec<String>,
    pub(super) redirects_backslash: Vec<bool>,
    pub(super) redirects_spelled: Vec<String>,
}

impl Tokens {
    fn end_word(&mut self, cur: &mut WordBuf) {
        let word = std::mem::take(cur);
        if !word.text.is_empty() {
            self.words.push(word.text);
            self.words_backslash
                .push((word.backslash, word.spelled, word.glob));
            self.words_leading_quoted.push(word.leading_quoted);
            self.words_trailing_quoted.push(word.trailing_quoted);
        }
    }

    /// An fd duplication or close, recorded as `&N`.
    fn duplicate(&mut self, fd: &str) {
        self.redirects.push(format!("&{fd}"));
        self.redirects_backslash.push(false);
        self.redirects_spelled.push(format!("&{fd}"));
    }

    fn redirect(&mut self, mut target: WordBuf) {
        // A file whose quoted name starts with `&` must not look like a
        // duplication.
        if target.text.trim_start().starts_with('&') {
            target.text.insert_str(0, "./");
        }
        if !target.text.is_empty() {
            self.redirects.push(target.text);
            self.redirects_backslash.push(target.backslash);
            self.redirects_spelled.push(target.spelled);
        }
    }
}

/// Tokenize one simple command's text into words, pulling redirects (see
/// `redirect_op`) out. The files they write become targets, as do fd
/// duplications (`&1`); input redirection is consumed and discarded (it
/// is not a state-changing concern here).
pub(super) fn tokenize_simple(s: &str, dialect: Dialect) -> Tokens {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Tokens::default();
    // `leading_quoted`/`trailing_quoted` matter to
    // `strip_grouping_tokens`: the final `)` of `'$(rm -rf /)'` or `"a)"`
    // is quoted data, not a real trailing group.
    let mut cur = WordBuf::default();
    let mut i = 0usize;
    let skip_blanks = |i: &mut usize| {
        while *i < chars.len() && (chars[*i] == ' ' || chars[*i] == '\t') {
            *i += 1;
        }
    };

    while i < chars.len() {
        let c = chars[i];
        if c == ' ' || c == '\t' {
            out.end_word(&mut cur);
            i += 1;
            continue;
        }
        if let Some((len, op)) = redirect_op(&chars, i) {
            if c != '&' && is_fd_prefix(&chars, i, &cur.text, dialect) {
                cur = WordBuf::default();
            } else {
                out.end_word(&mut cur);
            }
            i += len;
            skip_blanks(&mut i);
            if op == Redirect::Dup
                && let Some(end) = fd_word_end(&chars, i, dialect)
            {
                out.duplicate(&chars[i..end].iter().collect::<String>());
                i = end;
                continue;
            }
            let target = read_word(&chars, &mut i, dialect);
            match op {
                Redirect::Input => {}
                Redirect::Dup if is_fd_word(&target.text) => out.duplicate(&target.text),
                Redirect::Dup | Redirect::Write => out.redirect(target),
            }
            continue;
        }
        // A Bash backtick starts or ends a command of its own, so it ends
        // the word it is glued to: ``rm`:` -rf`` must still show `rm`.
        // Not after `=`, where the next word would pose as the command.
        if c == '`' && dialect == Dialect::Posix && !cur.text.contains('=') {
            out.end_word(&mut cur);
            i += 1;
            continue;
        }
        cur.read(&chars, &mut i, dialect);
    }
    out.end_word(&mut cur);
    out
}

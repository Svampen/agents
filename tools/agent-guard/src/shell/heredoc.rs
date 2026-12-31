//! Heredocs and comments: the first scan, which drops what is not a command.

use std::collections::HashMap;

use super::quoting::{closing_backtick, double_quote_escape, quoted_span};
use super::words::extract_subshells;
use super::{Dialect, MAX_DEPTH};

/// Parse the heredoc operator (`<<` or `<<-`) at `chars[i]` and its
/// delimiter word, which may follow blanks and be wholly or partly
/// quoted (`<<\EOF`, `<<E'O'F`). Returns the index after the word, the
/// word with quoting removed, and whether it was `<<-`. Unquoted, the
/// word may hold only letters, digits, `_`, `-` and `.`, and only a
/// blank, a newline or an operator may follow it: anything else (`<<&1`,
/// `<<$(a)`, `$[1<<a]`) is not taken for a heredoc (fail closed).
///
/// A here-string (`<<<WORD`) and the shift operator inside `((...))`
/// arithmetic must not be passed in.
fn heredoc_marker(chars: &[char], i: usize) -> Option<(usize, String, bool)> {
    let mut j = i + 2;
    let dash = chars.get(j) == Some(&'-');
    if dash {
        j += 1;
    }
    while matches!(chars.get(j), Some(' ' | '\t')) {
        j += 1;
    }
    let mut word = String::new();
    while let Some(&c) = chars.get(j) {
        let quoting = matches!(c, '\'' | '"' | '\\')
            || (c == '$' && matches!(chars.get(j + 1), Some('\'' | '"')));
        if quoting && let Some(span) = quoted_span(chars, j, Dialect::Posix) {
            word.push_str(&span.text);
            j = span.end;
        } else if c.is_alphanumeric() || "_-.".contains(c) {
            word.push(c);
            j += 1;
        } else {
            break;
        }
    }
    let ended = chars.get(j).is_none_or(|&c| " \t\n;|&<>)".contains(c));
    (ended && !word.is_empty()).then_some((j, word, dash))
}

/// Where each line starts and ends, by its text: as it stands (`false`) and
/// without leading tabs (`true`, for `<<-`).
type Lines = HashMap<(bool, String), Vec<(usize, usize)>>;

/// Indexed once: a scan per heredoc without a terminator is quadratic.
fn line_index(chars: &[char]) -> Lines {
    let (mut lines, mut pos) = (Lines::new(), 0);
    for line in chars.split(|&c| c == '\n') {
        let at = (pos, (pos + line.len() + 1).min(chars.len()));
        let line: String = line.iter().collect();
        let untabbed = line.trim_start_matches('\t').to_string();
        lines.entry((true, untabbed)).or_default().push(at);
        lines.entry((false, line)).or_default().push(at);
        pos = at.1;
    }
    lines
}

/// Update `*depth` (count of unmatched unquoted `(` seen so far in the
/// current scan) and `arith_stack` for one `(`/`)` character, tracking
/// whether the scan is currently inside a `((...))`/`$((...))`
/// arithmetic construct — where `<<` is the left-shift operator, never
/// a heredoc. `arith_stack` holds a depth threshold per nested
/// arithmetic construct entered; the construct is exited once `*depth`
/// drops back below that threshold (i.e. its closing `)` and the
/// matching outer `)` have both been consumed). `next` is the character
/// right after `c`, needed only to recognise the second `(` of a
/// doubled `((` when both are visible in this same scan (see
/// `extract_subshells`'s inner loop for the one case where only the
/// second `(` is visible, handled separately by seeding `arith_stack`
/// before scanning starts).
fn track_arith_paren(c: char, next: Option<char>, depth: &mut i32, arith_stack: &mut Vec<i32>) {
    match c {
        '(' => {
            *depth += 1;
            if next == Some('(') {
                arith_stack.push(*depth);
            }
        }
        ')' => {
            *depth -= 1;
            if let Some(&top) = arith_stack.last()
                && *depth < top
            {
                arith_stack.pop();
            }
        }
        _ => {}
    }
}

/// A heredoc whose body starts after the next newline.
struct Heredoc {
    /// Where its operator and word are in the output.
    marker: std::ops::Range<usize>,
    word: String,
    dash: bool,
}

/// The first scan over a command; see `strip_comments_and_heredocs`.
struct Cleaner<'a> {
    chars: &'a [char],
    dialect: Dialect,
    out: String,
    pending: Vec<Heredoc>,
    /// Are comments dropped, or read as ordinary text?
    skip_comments: bool,
    /// How many substitutions the text being scanned is inside.
    depth: usize,
    /// Did that reach `MAX_DEPTH`? The scan then stopped early.
    too_deep: bool,
    /// Was a search for `#>` in vain? A later one would be too.
    no_block_end: bool,
    /// Likewise for `\n'@` and `\n"@`.
    no_here_end: [bool; 2],
    /// See `line_index`.
    lines: Option<Lines>,
}

impl Cleaner<'_> {
    fn copy(&mut self, from: usize, to: usize) {
        let chars = self.chars;
        self.out.extend(&chars[from..to.min(chars.len())]);
    }

    /// Scan unquoted text from `chars[i]`: to the end, or (`in_subst`)
    /// up to the `)` closing the `$(` just before it. Returns where it
    /// stopped.
    fn code(&mut self, mut i: usize, in_subst: bool) -> usize {
        let chars = self.chars;
        let dialect = self.dialect;
        let posix = dialect == Dialect::Posix;
        // Would a `#` here be the first character of a word?
        let mut word_start = true;
        // Open `${`s; blanks and `#` in there are part of the word.
        let mut braces = 0usize;
        // Per open `(`: is it part of a word (`$(`, `<(`), and `braces`
        // outside it.
        let mut parens: Vec<(bool, usize)> = Vec::new();
        let mut depth = 0i32;
        // A `$((` inside double quotes shows only its second `(` here.
        let mut arith_stack: Vec<i32> = if in_subst && chars.get(i) == Some(&'(') {
            vec![1]
        } else {
            Vec::new()
        };
        while i < chars.len() {
            let c = chars[i];
            let next = chars.get(i + 1).copied();
            if posix
                && c == '`'
                && let Some(close) = closing_backtick(chars, i)
            {
                self.backticks(i, close);
                i = close + 1;
                word_start = false;
                continue;
            }
            if c == '"' {
                i = self.double_quoted(i);
                word_start = false;
                continue;
            }
            if posix && c == '$' && next == Some('"') {
                self.out.push(c);
                i += 1;
                continue;
            }
            if !posix
                && c == '@'
                && let Some(quote @ ('\'' | '"')) = next
                && !self.no_here_end[usize::from(quote == '"')]
            {
                let end = [quote, '@'];
                let ends = |&j: &usize| chars[j] == '\n' && chars[j + 1..].starts_with(&end);
                if let Some(end) = (i + 2..chars.len()).find(ends) {
                    self.out.push_str("__HERESTR__");
                    i = end + 3;
                    word_start = false;
                    continue;
                }
                // Searched once per quote: once per `@'` is quadratic.
                self.no_here_end[usize::from(quote == '"')] = true;
            }
            if let Some(span) = quoted_span(chars, i, dialect) {
                // A line continuation leaves the word state as it was.
                if !(matches!(c, '\\' | '`') && matches!(next, Some('\n' | '\r'))) {
                    word_start = false;
                }
                self.copy(i, span.end);
                i = span.end;
                continue;
            }
            if word_start && braces == 0 && self.skip_comments && dialect != Dialect::Cmd {
                if c == '#' {
                    while i < chars.len() && chars[i] != '\n' && (posix || chars[i] != '\r') {
                        i += 1;
                    }
                    continue;
                }
                if !posix && c == '<' && next == Some('#') && !self.no_block_end {
                    if let Some(end) =
                        (i + 2..chars.len()).find(|&j| chars[j..].starts_with(&['#', '>']))
                    {
                        self.out.push(' ');
                        i = end + 2;
                        continue;
                    }
                    self.no_block_end = true;
                }
            }
            if c == '<' && next == Some('<') {
                word_start = false;
                // `<<<` (here-string) or longer: take the whole run, so
                // that its tail isn't read as a heredoc.
                if chars.get(i + 2) == Some(&'<') {
                    while chars.get(i) == Some(&'<') {
                        self.out.push('<');
                        i += 1;
                    }
                    continue;
                }
                if arith_stack.is_empty()
                    && let Some((end, word, dash)) = heredoc_marker(chars, i)
                {
                    let start = self.out.len();
                    self.copy(i, end);
                    let marker = start..self.out.len();
                    self.pending.push(Heredoc { marker, word, dash });
                    i = end;
                    continue;
                }
                self.out.push(c);
                i += 1;
                continue;
            }
            if c == '\n' && !self.pending.is_empty() {
                self.out.push(c);
                i = self.skip_bodies(i + 1);
                word_start = true;
                continue;
            }
            if c == '$' && next == Some('{') {
                braces += 1;
                self.copy(i, i + 2);
                i += 2;
                word_start = false;
                continue;
            }
            word_start = matches!(c, ' ' | '\t' | '\n' | ';' | '|' | '&');
            match c {
                '}' => braces = braces.saturating_sub(1),
                '(' => {
                    let in_word = i > 0 && "$<>@?*+!=".contains(chars[i - 1]);
                    if braces == 0 || in_word {
                        parens.push((in_word, braces));
                        braces = 0;
                        word_start = true;
                        track_arith_paren(c, next, &mut depth, &mut arith_stack);
                    }
                }
                ')' if braces == 0 => {
                    if in_subst && parens.is_empty() {
                        return i;
                    }
                    let (in_word, outer) = parens.pop().unwrap_or_default();
                    braces = outer;
                    word_start = !in_word;
                    track_arith_paren(c, next, &mut depth, &mut arith_stack);
                }
                _ => {}
            }
            self.out.push(c);
            i += 1;
        }
        i
    }

    /// Copy the double-quoted string opening at `chars[i]`, scanning the
    /// substitutions in it as code. Returns the index after it.
    fn double_quoted(&mut self, i: usize) -> usize {
        let chars = self.chars;
        let posix = self.dialect == Dialect::Posix;
        self.out.push('"');
        let mut j = i + 1;
        while j < chars.len() {
            let c = chars[j];
            let next = chars.get(j + 1).copied();
            if let Some(len) = double_quote_escape(chars, j, self.dialect) {
                self.copy(j, j + len);
                j += len;
            } else if posix && c == '$' && next == Some('$') {
                self.copy(j, j + 2);
                j += 2;
            } else if c == '$' && next == Some('(') {
                if self.depth == MAX_DEPTH {
                    self.too_deep = true;
                    return chars.len();
                }
                self.copy(j, j + 2);
                self.depth += 1;
                j = self.code(j + 2, true);
                self.depth -= 1;
                if j < chars.len() {
                    self.out.push(')');
                    j += 1;
                }
            } else if posix
                && c == '`'
                && let Some(close) = closing_backtick(chars, j)
            {
                self.backticks(j, close);
                j = close + 1;
            } else {
                self.out.push(c);
                j += 1;
                if c == '"' {
                    break;
                }
            }
        }
        j
    }

    /// Copy a backtick substitution, scanned as a script of its own, so
    /// that a comment in it ends at the closing backtick.
    fn backticks(&mut self, open: usize, close: usize) {
        if self.depth == MAX_DEPTH {
            self.too_deep = true;
            return;
        }
        let chars = self.chars;
        let mut inner = Cleaner {
            chars: &chars[open + 1..close],
            out: String::new(),
            pending: Vec::new(),
            depth: self.depth + 1,
            no_block_end: false,
            no_here_end: [false; 2],
            lines: None,
            ..*self
        };
        inner.code(0, false);
        self.too_deep |= inner.too_deep;
        self.out.push('`');
        self.out.push_str(&inner.out);
        self.out.push('`');
    }

    /// Skip the bodies of the pending heredocs, in order, starting at
    /// `chars[pos]`. One without a terminator is not a heredoc: it and
    /// those after it are left as they are (fail closed). The operator
    /// and word of the others are replaced, so that reading the output
    /// again, as for a `$(...)`, finds no heredoc there.
    fn skip_bodies(&mut self, mut pos: usize) -> usize {
        let mut found = Vec::new();
        for doc in std::mem::take(&mut self.pending) {
            let chars = self.chars;
            let lines = self.lines.get_or_insert_with(|| line_index(chars));
            // The index after the first line from `pos` that ends the body.
            let end = lines.get(&(doc.dash, doc.word)).and_then(|at| {
                let first = at.partition_point(|&(start, _)| start < pos);
                at.get(first).map(|&(_, end)| end)
            });
            let Some(end) = end else {
                break;
            };
            pos = end;
            found.push(doc.marker);
        }
        for marker in found.into_iter().rev() {
            self.out.replace_range(marker, "<__HEREDOC__");
        }
        pos
    }
}

/// Drop everything that is not a command, so that no later scanner sees
/// it: with `skip_comments`, comments (`#`, and PowerShell's `<# ... #>`;
/// none in `cmd /c` text); always, heredoc bodies and terminators, and
/// PowerShell here-strings (`@'...'@`, `@"..."@`). The rest of a heredoc
/// marker's line is ordinary command text and is kept; the marker itself
/// becomes the input redirect `<__HEREDOC__`. `None` if substitutions
/// nest deeper than `MAX_DEPTH`.
pub(super) fn strip_comments_and_heredocs(
    chars: &[char],
    dialect: Dialect,
    skip_comments: bool,
) -> Option<String> {
    let mut cleaner = Cleaner {
        chars,
        dialect,
        out: String::new(),
        pending: Vec::new(),
        skip_comments,
        depth: 0,
        too_deep: false,
        no_block_end: false,
        no_here_end: [false; 2],
        lines: None,
    };
    cleaner.code(0, false);
    (!cleaner.too_deep).then_some(cleaner.out)
}

/// Bash text without its comments and heredoc bodies, quotes kept.
pub(crate) fn without_heredocs(command: &str) -> Option<String> {
    let chars: Vec<char> = command.chars().collect();
    strip_comments_and_heredocs(&chars, Dialect::Posix, true)
}

/// The Bash text the shell reads as syntax: quoted strings emptied, heredoc
/// bodies and comments gone, `$(...)` bodies appended and read the same
/// way. `None` if nested too deep.
pub(crate) fn unquoted_text(command: &str, depth: usize) -> Option<String> {
    if depth > MAX_DEPTH {
        return None;
    }
    let chars: Vec<char> = command.chars().collect();
    let cleaned = strip_comments_and_heredocs(&chars, Dialect::Posix, true)?;
    let (text, inner) = extract_subshells(&cleaned, Dialect::Posix);
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < chars.len() {
        match quoted_span(&chars, i, Dialect::Posix) {
            Some(span) if matches!(chars[i], '\'' | '"' | '$') => {
                out.push_str("\"\"");
                i = span.end;
            }
            span => {
                let end = span.map_or(i + 1, |s| s.end);
                out.extend(&chars[i..end]);
                i = end;
            }
        }
    }
    for body in inner {
        out.push('\n');
        out.push_str(&unquoted_text(&body, depth + 1)?);
    }
    Some(out)
}

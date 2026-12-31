//! Quoted strings and escapes, per dialect.

use super::Dialect;

/// A quoted string or escape found by `quoted_span`.
pub(super) struct Span {
    /// Index of the first character after it.
    pub(super) end: usize,
    /// What it contributes to the word it is part of.
    pub(super) text: String,
}

/// How many characters the escape starting at `chars[i]`, *inside* a
/// double-quoted string, takes up; `None` if `chars[i]` is just data
/// there. POSIX gives `\` that meaning only before `$`, `` ` ``, `"`,
/// `\` and newline (so `"C:\Users"` keeps its backslashes); PowerShell
/// uses `` ` `` and never `\`.
pub(super) fn double_quote_escape(chars: &[char], i: usize, dialect: Dialect) -> Option<usize> {
    let next = *chars.get(i + 1)?;
    match dialect {
        Dialect::Posix => {
            (chars[i] == '\\' && matches!(next, '$' | '`' | '"' | '\\' | '\n')).then_some(2)
        }
        Dialect::PowerShell | Dialect::Cmd => {
            let crlf = next == '\r' && chars.get(i + 2) == Some(&'\n');
            (chars[i] == '`').then_some(if crlf { 3 } else { 2 })
        }
    }
}

/// The quoted string or escape starting at `chars[i]`, which must be
/// outside any quotes; `None` if there is none. Every scanner in this
/// module goes through here, so they cannot disagree about where quoted
/// text ends. An unterminated string runs to the end of the text.
///
/// Two Posix cases are not quoting but must be consumed here: `$$` (so
/// that the `'` after it isn't taken for the start of `$'...'`) and a
/// backtick, which contributes nothing, leaving what follows to be read
/// as the command it is.
pub(super) fn quoted_span(chars: &[char], i: usize, dialect: Dialect) -> Option<Span> {
    let posix = dialect == Dialect::Posix;
    let next = chars.get(i + 1).copied();
    let span = |end: usize, text: String| Some(Span { end, text });
    match chars[i] {
        '\'' => {
            let close = (i + 1..chars.len()).find(|&j| chars[j] == '\'');
            let end = close.unwrap_or(chars.len());
            span(
                close.map_or(end, |j| j + 1),
                chars[i + 1..end].iter().collect(),
            )
        }
        '"' => {
            let mut text = String::new();
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '"' {
                if let Some(len) = double_quote_escape(chars, j, dialect) {
                    // An escaped newline is a line continuation.
                    if !matches!(chars[j + 1], '\n' | '\r') {
                        text.push(chars[j + 1]);
                    }
                    j += len;
                } else {
                    text.push(chars[j]);
                    j += 1;
                }
            }
            span((j + 1).min(chars.len()), text)
        }
        '$' if posix && next == Some('\'') => {
            // As in Bash, find the end first (any `\x` pair is skipped),
            // then decode what lies between.
            let mut j = i + 2;
            while j < chars.len() && chars[j] != '\'' {
                j += if chars[j] == '\\' { 2 } else { 1 };
            }
            let end = j.min(chars.len());
            span(
                (end + 1).min(chars.len()),
                decode_ansi_c(&chars[i + 2..end]),
            )
        }
        '$' if posix && next == Some('"') => {
            let inner = quoted_span(chars, i + 1, dialect)?;
            span(inner.end, inner.text)
        }
        '$' if posix && next == Some('$') => span(i + 2, "$$".to_string()),
        '\\' if posix => match next {
            Some('\n') => span(i + 2, String::new()),
            // Kept, so that `\$TMP` and `\~` are not later expanded.
            Some(c @ ('$' | '~')) => span(i + 2, format!("\\{c}")),
            Some(c) => span(i + 2, c.to_string()),
            None => span(i + 1, "\\".to_string()),
        },
        '`' if posix => span(i + 1, String::new()),
        '`' => match next {
            Some('\n') => span(i + 2, String::new()),
            Some('\r') if chars.get(i + 2) == Some(&'\n') => span(i + 3, String::new()),
            Some(c) => span(i + 2, c.to_string()),
            None => span(i + 1, String::new()),
        },
        _ => None,
    }
}

/// Decode the inside of a `$'...'` string. As in Bash, a NUL ends the
/// value and an unrecognised escape is kept as written.
fn decode_ansi_c(body: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    // Up to `max` digits of `radix` from `body[*i..]`, as a number.
    let number = |i: &mut usize, radix: u32, max: usize| {
        let mut value = None;
        for _ in 0..max {
            let Some(d) = body.get(*i).and_then(|c| c.to_digit(radix)) else {
                break;
            };
            value = Some(value.unwrap_or(0u32).wrapping_mul(radix) + d);
            *i += 1;
        }
        value
    };
    while i < body.len() {
        let c = body[i];
        i += 1;
        if c != '\\' || i >= body.len() {
            out.push(c);
            continue;
        }
        let e = body[i];
        i += 1;
        let decoded = match e {
            'a' => Some('\x07'),
            'b' => Some('\x08'),
            'e' | 'E' => Some('\x1b'),
            'f' => Some('\x0c'),
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            'v' => Some('\x0b'),
            '\\' | '\'' | '"' | '?' => Some(e),
            '0'..='7' => {
                i -= 1;
                number(&mut i, 8, 3).and_then(|v| char::from_u32(v & 0xff))
            }
            'x' => number(&mut i, 16, 2).and_then(char::from_u32),
            'u' => number(&mut i, 16, 4).and_then(char::from_u32),
            'U' => number(&mut i, 16, 8).and_then(char::from_u32),
            'c' => body.get(i).map(|&x| {
                i += 1;
                if x == '?' {
                    '\x7f'
                } else {
                    char::from(x.to_ascii_uppercase() as u8 & 0x1f)
                }
            }),
            _ => None,
        };
        match decoded {
            Some('\0') => break,
            Some(d) => out.push(d),
            None => {
                out.push('\\');
                out.push(e);
            }
        }
    }
    out
}

/// The index of the backtick closing the one at `chars[i]`. As in Bash,
/// quotes and comments in between don't protect it; only `\` does.
pub(super) fn closing_backtick(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while j < chars.len() {
        match chars[j] {
            '`' => return Some(j),
            '\\' => j += 2,
            _ => j += 1,
        }
    }
    None
}

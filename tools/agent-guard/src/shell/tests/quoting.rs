//! Quoting and escapes, per dialect.

use super::*;

// --- Quoting and escapes, per dialect ---

fn span(text: &str, dialect: Dialect) -> Option<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    quoted_span(&chars, 0, dialect).map(|s| (s.end, s.text))
}

#[test]
fn backslash_escapes_only_in_posix() {
    assert_eq!(span(r"\'x", Dialect::Posix), Some((2, "'".into())));
    assert_eq!(span(r"\'x", Dialect::PowerShell), None);
    assert_eq!(span(r#""a\" x"#, Dialect::Posix), Some((6, "a\" x".into())));
    assert_eq!(
        span(r#""a\" x"#, Dialect::PowerShell),
        Some((4, r"a\".into()))
    );
}

#[test]
fn backtick_escapes_only_in_powershell() {
    assert_eq!(
        span(r#""a`"; b" c"#, Dialect::PowerShell),
        Some((8, "a\"; b".into()))
    );
    assert_eq!(span("`'x", Dialect::Posix), Some((1, String::new())));
    assert_eq!(span("`'x", Dialect::PowerShell), Some((2, "'".into())));
}

#[test]
fn ansi_c_strings_are_decoded() {
    let posix = |s| span(s, Dialect::Posix);
    assert_eq!(posix(r"$'\'' x"), Some((5, "'".into())));
    assert_eq!(
        posix(r"$'\x72\155\u0020\U41\cA\q'").map(|s| s.1),
        Some("rm A\x01\\q".into())
    );
    assert_eq!(posix(r"$'rm\0x'").map(|s| s.1), Some("rm".into()));
    assert_eq!(posix(r#"$"a b""#), Some((6, "a b".into())));
    assert_eq!(posix(r"$$'\'"), Some((2, "$$".into())));
    assert_eq!(span(r"$'x'", Dialect::PowerShell), None);
}

#[test]
fn posix_escapes_are_resolved_into_words() {
    let p = parse(r"A=x\ y r\m a\;b C:\x\y", Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 1);
    assert_eq!(
        p.simple_commands[0].words,
        ["A=x y", "rm", "a;b", r"C:\x\y"]
    );
    assert_eq!(p.simple_commands[0].words_spelled[1], r"r\m");
}

#[test]
fn line_continuation_does_not_split() {
    let p = parse("git log \\\n --oneline", Dialect::Posix);
    assert_eq!(p.simple_commands[0].words, ["git", "log", "--oneline"]);
    let p = parse("git `\r\n push", Dialect::PowerShell);
    assert_eq!(p.simple_commands[0].words, ["git", "push"]);
}

#[test]
fn backticks_bound_quotes_and_words() {
    for cmd in ["`rm -rf .git`", "env rm`:` -rf`:` .git"] {
        let p = parse(cmd, Dialect::Posix);
        assert!(
            p.simple_commands
                .iter()
                .any(|c| c.command_word().as_deref() == Some("rm")),
            "{cmd}"
        );
    }
}

#[test]
fn recursed_text_carries_its_own_dialect() {
    for (cmd, parent, child) in [
        ("bash -c x", Dialect::PowerShell, Dialect::Posix),
        ("pwsh -Command x", Dialect::Posix, Dialect::PowerShell),
        ("cmd /c x", Dialect::Posix, Dialect::Cmd),
        ("iex x", Dialect::Posix, Dialect::PowerShell),
        ("eval x", Dialect::Posix, Dialect::Posix),
        ("echo $(x)", Dialect::PowerShell, Dialect::PowerShell),
    ] {
        let p = parse(cmd, parent);
        assert_eq!(p.simple_commands[0].recurse_dialects, [child], "{cmd}");
    }
}

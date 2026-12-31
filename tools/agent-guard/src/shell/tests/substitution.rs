//! `$(...)` recursion, and the basic parsing tests that follow it.

use super::*;

// --- `$(...)`'s paren-depth scan must not count parens inside an
// embedded heredoc body — the real shell still runs whatever
// follows the heredoc terminator, inside the same substitution. ---

#[test]
fn double_quoted_subshell_heredoc_body_paren_does_not_end_scan_early() {
    let cmd = "x=\"$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf /outside)\"";
    let p = parse(cmd, Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 1);
    assert!(
        p.simple_commands[0]
            .recurse
            .iter()
            .any(|r| r.contains("rm -rf /outside")),
        "recurse = {:?}",
        p.simple_commands[0].recurse
    );
}

#[test]
fn unquoted_subshell_heredoc_body_paren_does_not_end_scan_early() {
    let cmd = "x=$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf /outside)";
    let p = parse(cmd, Dialect::Posix);
    assert!(
        p.simple_commands[0]
            .recurse
            .iter()
            .any(|r| r.contains("rm -rf /outside")),
        "recurse = {:?}",
        p.simple_commands[0].recurse
    );
}

#[test]
fn heredoc_dash_variant_inside_subshell_skips_body_parens() {
    // `<<-'EOF'` allows the terminator line to be indented; the
    // body itself can still be indented too.
    let cmd = "x=$(cat <<-'EOF'\n\tthanks :)\n\tEOF\nrm -rf /outside)";
    let p = parse(cmd, Dialect::Posix);
    assert!(
        p.simple_commands[0]
            .recurse
            .iter()
            .any(|r| r.contains("rm -rf /outside")),
        "recurse = {:?}",
        p.simple_commands[0].recurse
    );
}

#[test]
fn unquoted_delimiter_heredoc_inside_subshell_skips_body_parens() {
    // `<<EOF` — no quotes around the delimiter word at all.
    let cmd = "x=$(cat <<EOF\nthanks :)\nEOF\nrm -rf /outside)";
    let p = parse(cmd, Dialect::Posix);
    assert!(
        p.simple_commands[0]
            .recurse
            .iter()
            .any(|r| r.contains("rm -rf /outside")),
        "recurse = {:?}",
        p.simple_commands[0].recurse
    );
}

#[test]
fn heredoc_body_stray_parens_and_dangerous_words_stay_out_of_the_command_word() {
    // The reverse direction: a heredoc body containing `1)`, `:)`, a
    // stray `(`, and text like `find /`/`rm -rf` is message data —
    // it must never itself surface as a parsed command word once
    // recursed into (that happens in `strip_comments_and_heredocs` on the
    // recursed text, unaffected by this fix, but this confirms the
    // depth fix doesn't drop the closing `)` for the *well-formed*
    // case either).
    let cmd = "git commit -m \"$(cat <<'EOF'\n1) item, :), a stray ( and text like find / or rm -rf\nEOF\n)\"";
    let p = parse(cmd, Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 1);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
    assert_eq!(p.simple_commands[0].args(), &["commit", "-m", "__SUBSH__"]);
}

#[test]
fn bash_dash_c_recurses() {
    let p = parse(r#"bash -c "rm -rf build""#, Dialect::Posix);
    assert_eq!(
        p.simple_commands[0].recurse,
        vec!["rm -rf build".to_string()]
    );
}

#[test]
fn env_and_sudo_are_skipped_for_command_word() {
    let p = parse("FOO=bar sudo rm -rf x", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
}

#[test]
fn double_quoted_windows_path_keeps_backslashes() {
    let p = parse(
        r#"tee "C:\Users\u\AppData\Local\Temp\claude\sess\scratchpad\out.txt""#,
        Dialect::Posix,
    );
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("tee"));
    assert_eq!(
        p.simple_commands[0].args(),
        &[r"C:\Users\u\AppData\Local\Temp\claude\sess\scratchpad\out.txt"]
    );
}

#[test]
fn double_quoted_redirect_target_keeps_backslashes() {
    let p = parse(
        r#"git diff > "C:\Users\u\scratchpad\out.diff""#,
        Dialect::Posix,
    );
    assert_eq!(
        p.simple_commands[0].redirect_targets,
        vec![r"C:\Users\u\scratchpad\out.diff".to_string()]
    );
}

#[test]
fn double_quote_escapes_only_the_posix_set() {
    // `\$`, `` \` ``, `\"`, `\\` are real escapes; anything else
    // keeps the backslash.
    let p = parse(r#"echo "a\$b\`c\"d\\e\nf""#, Dialect::Posix);
    assert_eq!(p.simple_commands[0].args(), &[r#"a$b`c"d\e\nf"#]);
}

#[test]
fn pure_assignment_is_tracked_not_a_command() {
    let p = parse("SCRATCH=/tmp/work", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word(), None);
    assert_eq!(
        p.simple_commands[0].pure_assignments(),
        vec![("SCRATCH".to_string(), "/tmp/work".to_string())]
    );
}

#[test]
fn scoped_assignment_before_a_command_is_not_a_pure_assignment() {
    let p = parse("FOO=bar rm -rf x", Dialect::Posix);
    assert_eq!(p.simple_commands[0].pure_assignments(), Vec::new());
}

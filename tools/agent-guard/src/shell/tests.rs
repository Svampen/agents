//! Tests for the shell tokenizer; general parsing here, the rest by concern.

use super::*;

#[test]
fn quoted_rm_is_data_not_a_command() {
    let p = parse(
        r#"git commit -m "remove rm -rf .git from docs""#,
        Dialect::Posix,
    );
    assert_eq!(p.simple_commands.len(), 1);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
    assert_eq!(
        p.simple_commands[0].args(),
        &["commit", "-m", "remove rm -rf .git from docs"]
    );
}

#[test]
fn splits_on_operators_but_not_fd_dup() {
    let p = parse("git status --short 2>&1 && echo done", Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 2);
    assert_eq!(
        p.simple_commands[0].redirect_targets,
        vec!["&1".to_string()]
    );
    assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("echo"));
}

#[test]
fn heredoc_body_is_not_parsed_as_commands() {
    let p = parse(
        "git commit -m \"$(cat <<'EOF'\nfix: stop rm -rf .git\n\nbody\nEOF\n)\"",
        Dialect::Posix,
    );
    // The whole thing collapses to one `git commit -m ...` simple command;
    // no `rm` command word should ever appear.
    assert!(
        p.simple_commands
            .iter()
            .all(|c| c.command_word().as_deref() != Some("rm"))
    );
    assert!(
        p.simple_commands
            .iter()
            .flat_map(|c| &c.recurse)
            .all(|r| !r.contains("rm -rf") || r.contains("cat"))
    );
}

#[test]
fn subshell_recurses() {
    let p = parse("echo $(rm -rf /)", Dialect::Posix);
    assert_eq!(p.simple_commands[0].recurse, vec!["rm -rf /".to_string()]);
}

#[test]
fn double_quoted_subshell_recurses() {
    // `$(...)` inside a double-quoted word is still command
    // substitution in real shells; it must be recursed into just
    // like the unquoted form, including a nested `"..."` immediately
    // inside it (its own fresh quoting context).
    let p = parse(
        r#"grep -n foo "$(find / -iname "x.dart" 2>/dev/null | head -1)""#,
        Dialect::Posix,
    );
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("grep"));
    assert_eq!(
        p.simple_commands[0].recurse,
        vec![r#"find / -iname "x.dart" 2>/dev/null | head -1"#.to_string()]
    );
    // The outer double-quoted word collapses to the placeholder,
    // not a run-on mess from the nested quotes leaking out.
    assert_eq!(p.simple_commands[0].args(), &["-n", "foo", "__SUBSH__"]);
}

#[test]
fn single_quoted_subshell_is_still_literal_data() {
    // Not `strip_grouping_tokens`'s trailing-`)`-stripping behaviour
    // (now fixed separately — see the `quoted_grouping_tokens` tests
    // below — and this word doesn't even end in `)` here anyway):
    // just that single-quoted `$(...)` is never recursed into.
    let p = parse(r#"echo '$(rm -rf /) x'"#, Dialect::Posix);
    assert!(p.simple_commands[0].recurse.is_empty());
    assert_eq!(p.simple_commands[0].args(), &["$(rm -rf /) x"]);
}

#[test]
fn escaped_dollar_before_paren_in_double_quotes_is_not_recursed() {
    // `\$(` inside double quotes is the POSIX escape for a literal
    // `$`, not command substitution.
    let p = parse(r#"echo "\$(rm -rf /)""#, Dialect::Posix);
    assert!(p.simple_commands[0].recurse.is_empty());
}

mod grouping;
mod heredoc;
mod operators;
mod quoting;
mod substitution;
mod wrappers;

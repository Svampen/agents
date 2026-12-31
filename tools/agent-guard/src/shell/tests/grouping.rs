//! Grouping tokens, quoted or not.

use super::*;

// --- Grouping (`{ }`/`( )`) ---

#[test]
fn brace_group_spaced_strips_to_inner_command() {
    let p = parse("{ rm -rf /outside; }", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
    assert!(p.simple_commands[0].grouped);
}

#[test]
fn brace_group_glued_leading_strips_to_inner_command() {
    let p = parse("{rm -rf /outside; }", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    assert!(p.simple_commands[0].grouped);
}

#[test]
fn paren_group_glued_both_sides_strips_to_inner_command() {
    let p = parse("(rm -rf /outside)", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
    assert!(p.simple_commands[0].grouped);
}

#[test]
fn paren_group_spaced_strips_to_inner_command() {
    let p = parse("( rm -rf /outside )", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
    assert!(p.simple_commands[0].grouped);
}

#[test]
fn ungrouped_command_is_not_marked_grouped() {
    let p = parse("rm -rf /outside", Dialect::Posix);
    assert!(!p.simple_commands[0].grouped);
}

// --- Quoted grouping tokens (`strip_grouping_tokens` must not strip
// a `{`/`(`/`}`/`)` that only looks like a grouping token because
// quote resolution already ran) ---

#[test]
fn single_quoted_trailing_paren_not_stripped_as_grouping() {
    let p = parse(r#"echo '$(rm -rf /)'"#, Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("echo"));
    assert_eq!(p.simple_commands[0].args(), &["$(rm -rf /)"]);
    assert!(!p.simple_commands[0].grouped);
    assert!(p.simple_commands[0].recurse.is_empty());
}

#[test]
fn double_quoted_trailing_paren_not_stripped_as_grouping() {
    let p = parse(r#"echo "a)""#, Dialect::Posix);
    assert_eq!(p.simple_commands[0].args(), &["a)"]);
    assert!(!p.simple_commands[0].grouped);
}

#[test]
fn unquoted_trailing_paren_is_still_stripped_as_grouping() {
    // Existing behaviour for a *real* unquoted group must survive.
    let p = parse("(rm -rf /outside)", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    assert!(p.simple_commands[0].grouped);
}

#[test]
fn scribe_commit_heredoc_with_paren_and_smiley_still_allowed_shape() {
    // The exact shape scribe uses for multi-line commit messages;
    // must still collapse to one `git commit -m ...` command with no
    // `rm` command word ever surfacing, unaffected by either fix.
    let cmd = "git commit -m \"$(cat <<'EOF'\nmsg with 1) and :)\nEOF\n)\"";
    let p = parse(cmd, Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 1);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
    assert!(
        p.simple_commands
            .iter()
            .all(|c| c.command_word().as_deref() != Some("rm"))
    );
}

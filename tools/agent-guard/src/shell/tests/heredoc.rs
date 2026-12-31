//! What is and is not a heredoc.

use super::*;

// --- `<<` inside arithmetic is a shift operator, not a heredoc ---

#[test]
fn dollar_double_paren_shift_is_not_a_heredoc() {
    let p = parse("echo $((2<<3)); rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 2);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("echo"));
    assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
}

#[test]
fn assignment_double_paren_shift_is_not_a_heredoc() {
    let p = parse("x=$((2<<3)); rm -rf .git", Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 2);
    assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
}

#[test]
fn bare_double_paren_shift_is_not_a_heredoc() {
    // No `$` at all — a standalone `((...))` arithmetic command.
    let p = parse("((2<<3)); rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 2);
    assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
}

// --- `<<<` (here-string) is never a heredoc ---

#[test]
fn herestring_is_not_a_heredoc() {
    let p = parse(r#"cat <<<"hi"; rm -rf .git"#, Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 2);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("cat"));
    assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
}

// --- Fail closed: an unterminated heredoc marker is not treated as
// a heredoc at all, so later commands are still parsed rather than
// silently swallowed. ---

#[test]
fn unterminated_heredoc_marker_does_not_swallow_the_rest() {
    let p = parse("cat <<EOF\nrm -rf /outside", Dialect::Posix);
    assert!(
        p.simple_commands
            .iter()
            .any(|c| c.command_word().as_deref() == Some("rm")),
        "simple_commands = {:?}",
        p.simple_commands
    );
}

// --- A real heredoc (well-formed, terminator present) is unaffected
// by either fix. ---

#[test]
fn well_formed_heredoc_still_works() {
    let p = parse("cat <<EOF\nrm -rf /outside\nEOF\necho done", Dialect::Posix);
    assert!(
        p.simple_commands
            .iter()
            .all(|c| c.command_word().as_deref() != Some("rm"))
    );
    assert!(
        p.simple_commands
            .iter()
            .any(|c| c.command_word().as_deref() == Some("echo"))
    );
}

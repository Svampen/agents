//! Heredocs, here-strings and shifts that must not hide a command.

use super::*;

// --- Review fix #1: a stray `)` inside a heredoc body embedded in
// a `$(...)` must not end the paren-depth scan early — the real
// shell still runs whatever follows the heredoc terminator, inside
// the same substitution. ---

#[test]
fn readonly_denies_heredoc_body_paren_does_not_hide_trailing_command() {
    let cmd = "x=\"$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf /outside)\"";
    assert!(ro(cmd).is_some());
}
#[test]
fn git_denies_heredoc_body_paren_does_not_hide_trailing_command() {
    let cmd = "x=\"$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf /outside)\"";
    assert!(git_role(cmd).is_some());
}
#[test]
fn build_denies_heredoc_body_paren_does_not_hide_trailing_command() {
    // Build's own policy legitimately allows `rm -rf` of an
    // arbitrary outside-repo path (see `build_allows_rm_target_debug`
    // below) — that's unrelated, existing, intentional behaviour,
    // not something this fix changes. Use a `.git`-touching payload
    // instead, which build's own policy already denies once it's
    // actually parsed as its own command.
    let cmd = "x=\"$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf .git)\"";
    assert!(build(cmd, CWD).is_some());
}

#[test]
fn git_allows_commit_message_heredoc_with_parens_colons_and_dangerous_looking_text() {
    // The reverse direction: heredoc body text (containing `1)`,
    // `:)`, a stray `(`, and words like `find /`/`rm -rf`) is
    // message data, not commands — must stay allowed.
    let cmd = "git commit -m \"$(cat <<'EOF'\n1) item, :), a stray ( and text like find / or rm -rf\nEOF\n)\"";
    assert_eq!(git_role(cmd), None);
}

// --- Fix: `<<` is a shift operator, not a heredoc start, inside
// `((...))`/`$((...))` arithmetic; and `<<<` (here-string) is never
// a heredoc either. Both used to be misread as an unterminated
// heredoc, swallowing everything after them (up to a terminator
// line that never came) rather than being parsed at all. ---

#[test]
fn readonly_denies_arithmetic_shift_hidden_rm() {
    assert!(ro("echo $((2<<3)); rm -rf /outside").is_some());
}
#[test]
fn git_denies_arithmetic_shift_hidden_rm() {
    assert!(git_role("echo $((2<<3)); rm -rf /outside").is_some());
}
#[test]
fn build_denies_assignment_arithmetic_shift_hidden_rm_rf_git() {
    assert!(build("x=$((2<<3)); rm -rf .git", CWD).is_some());
}
#[test]
fn build_denies_herestring_hidden_rm_rf_git() {
    assert!(build(r#"cat <<<"hi"; rm -rf .git"#, CWD).is_some());
}
#[test]
fn git_allows_real_heredoc_commit_message() {
    // A well-formed heredoc (terminator present) is unaffected.
    let cmd = "git commit -m \"$(cat <<'EOF'\nfix: a real heredoc\nEOF\n)\"";
    assert_eq!(git_role(cmd), None);
}
#[test]
fn git_allows_scribe_commit_heredoc_with_paren_and_smiley() {
    // The exact shape scribe uses for multi-line commit messages.
    let cmd = "git commit -m \"$(cat <<'EOF'\nmsg with 1) and :)\nEOF\n)\"";
    assert_eq!(git_role(cmd), None);
}

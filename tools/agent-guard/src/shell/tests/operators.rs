//! The `&` operators and escaped characters.

use super::*;

// --- `& { ... }` / `. { ... }` script-block call operator ---

#[test]
fn ampersand_brace_block_is_one_command_not_a_background_split() {
    let p = parse("& { rm -rf /outside }", Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 1);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    assert!(p.simple_commands[0].grouped);
}

#[test]
fn dot_brace_block_finds_inner_command() {
    let p = parse(". { rm -rf /outside }", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    assert!(p.simple_commands[0].grouped);
}

#[test]
fn ampersand_still_backgrounds_a_plain_command() {
    // Only a *leading* `&` directly opening a block is special;
    // an ordinary trailing background `&` is unaffected.
    let p = parse("sleep 5 &", Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 1);
    assert_eq!(p.simple_commands[0].sep_after, Sep::Background);
}

#[test]
fn ampersand_before_another_command_still_backgrounds() {
    // `&` not immediately followed by `>` is still the background
    // operator, splitting into two simple commands.
    let p = parse("cmd & other", Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 2);
    assert_eq!(p.simple_commands[0].sep_after, Sep::Background);
    assert_eq!(
        p.simple_commands[1].command_word().as_deref(),
        Some("other")
    );
}

// --- `&>`/`&>>` (redirect stdout+stderr) is not the background
// operator ---

#[test]
fn ampersand_greater_than_is_a_redirect_not_background() {
    let p = parse("git diff > out.diff 2>&1 &> both.log", Dialect::Posix);
    // Still just the one simple command; `&>` didn't split it.
    assert_eq!(p.simple_commands.len(), 1);
    assert_eq!(p.simple_commands[0].sep_after, Sep::End);
    assert!(
        p.simple_commands[0]
            .redirect_targets
            .contains(&"both.log".to_string())
    );
}

#[test]
fn ampersand_double_greater_than_is_a_redirect_not_background() {
    let p = parse("git diff &>> both.log", Dialect::Posix);
    assert_eq!(p.simple_commands.len(), 1);
    assert_eq!(
        p.simple_commands[0].redirect_targets,
        vec!["both.log".to_string()]
    );
}

#[test]
fn ampersand_greater_than_target_gets_command_word_and_backslash_flag() {
    let p = parse(
        r"git diff HEAD -- x.json &> C:\Users\u\scratch\x.diff",
        Dialect::Posix,
    );
    assert_eq!(p.simple_commands.len(), 1);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
    assert_eq!(
        p.simple_commands[0].redirect_targets,
        vec![r"C:\Users\u\scratch\x.diff".to_string()]
    );
    assert_eq!(p.simple_commands[0].redirect_unquoted_backslash, vec![true]);
}

// --- Escaped ordinary characters vs. legitimate POSIX escapes ---

#[test]
fn backslash_before_space_is_not_flagged() {
    // `\ ` is a legitimate escaped-space argument, not a Windows
    // path separator Git Bash would drop.
    let p = parse(r"rm my\ file.txt", Dialect::Posix);
    assert!(
        !p.simple_commands[0]
            .words_unquoted_backslash
            .contains(&true)
    );
}

#[test]
fn backslash_before_ordinary_char_is_flagged() {
    let p = parse(r"git diff > C:\Users\x", Dialect::Posix);
    assert_eq!(p.simple_commands[0].redirect_unquoted_backslash, vec![true]);
}

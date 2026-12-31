//! `eval`, wrapper words and flags, `command -v` and `env`.

use super::*;

// --- `eval`/`Invoke-Expression` recurse into their joined args ---

#[test]
fn eval_quoted_arg_recurses() {
    let p = parse(r#"eval "rm -rf /outside""#, Dialect::Posix);
    assert_eq!(
        p.simple_commands[0].recurse,
        vec!["rm -rf /outside".to_string()]
    );
}

#[test]
fn eval_unquoted_args_join_and_recurse() {
    let p = parse("eval rm -rf /outside", Dialect::Posix);
    assert_eq!(
        p.simple_commands[0].recurse,
        vec!["rm -rf /outside".to_string()]
    );
}

#[test]
fn invoke_expression_alias_iex_recurses() {
    let p = parse(r#"iex "rm -rf /outside""#, Dialect::Posix);
    assert_eq!(
        p.simple_commands[0].recurse,
        vec!["rm -rf /outside".to_string()]
    );
}

// --- Wrapper words ---

#[test]
fn xargs_skips_flags_to_find_command() {
    let p = parse("xargs -n1 -I{} rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
}

#[test]
fn timeout_skips_duration_to_find_command() {
    let p = parse("timeout 5 rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
}

#[test]
fn env_skips_i_flag_and_assignments_to_find_command() {
    let p = parse("env -i FOO=bar rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
}

#[test]
fn nice_and_stdbuf_and_builtin_find_inner_command() {
    assert_eq!(
        parse("nice rm -rf /outside", Dialect::Posix).simple_commands[0]
            .command_word()
            .as_deref(),
        Some("rm")
    );
    assert_eq!(
        parse("stdbuf -oL rm -rf /outside", Dialect::Posix).simple_commands[0]
            .command_word()
            .as_deref(),
        Some("rm")
    );
    assert_eq!(
        parse("builtin rm -rf /outside", Dialect::Posix).simple_commands[0]
            .command_word()
            .as_deref(),
        Some("rm")
    );
}

#[test]
fn bare_wrapper_with_no_target_is_reported() {
    let p = parse("sudo", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word(), None);
    assert!(p.simple_commands[0].wrapper_without_target());
}

#[test]
fn env_with_no_target_is_its_own_command_word() {
    let p = parse("env -i FOO=bar", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("env"));
    assert!(!p.simple_commands[0].wrapper_without_target());
}

#[test]
fn plain_assignment_is_not_a_wrapper_without_target() {
    // A bare `SCRATCH=x` has no command word either, but it's not
    // a wrapper that failed to find its target.
    let p = parse("SCRATCH=x", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word(), None);
    assert!(!p.simple_commands[0].wrapper_without_target());
}

// --- Value-taking wrapper flags (separate word and glued forms) ---

#[test]
fn nice_value_flag_separate_word_skips_flag_and_value() {
    let p = parse("nice -n 10 rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
}

#[test]
fn nice_value_flag_glued_skips_one_word() {
    let p = parse("nice -n10 rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
}

#[test]
fn env_unset_value_flag_finds_command() {
    let p = parse("env -u NAME rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
}

#[test]
fn timeout_signal_value_flag_then_duration_finds_command() {
    let p = parse("timeout -s KILL 5 rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
}

#[test]
fn timeout_signal_glued_long_flag_then_duration_finds_command() {
    let p = parse("timeout --signal=KILL 5 rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
}

#[test]
fn sudo_user_value_flag_finds_command() {
    let p = parse("sudo -u root rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
}

#[test]
fn xargs_capital_i_value_flag_finds_command_and_keeps_placeholder() {
    let p = parse("xargs -I {} rm -rf {}", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    // The trailing `{}` placeholder must survive intact, not be
    // mistaken for a dangling group delimiter.
    assert_eq!(p.simple_commands[0].args(), &["-rf", "{}"]);
}

// --- Fail closed on an unrecognised wrapper flag ---

#[test]
fn nice_unrecognised_flag_fails_closed() {
    let p = parse("nice --bogus-flag rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word(), None);
    assert!(p.simple_commands[0].wrapper_without_target());
}

#[test]
fn sudo_bare_dash_s_denies_no_target() {
    let p = parse("sudo -s", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word(), None);
    assert!(p.simple_commands[0].wrapper_without_target());
}

#[test]
fn sudo_bare_dash_i_denies_no_target() {
    let p = parse("sudo -i", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word(), None);
    assert!(p.simple_commands[0].wrapper_without_target());
}

// --- `command -v`/`-V` lookups and `command -p` ---

#[test]
fn command_lookup_is_its_own_command_word() {
    let p = parse("command -v rm npm", Dialect::Posix);
    assert_eq!(
        p.simple_commands[0].command_word().as_deref(),
        Some("command")
    );
    assert_eq!(p.simple_commands[0].args(), &["-v", "rm", "npm"]);
    assert!(!p.simple_commands[0].wrapper_without_target());
}

#[test]
fn command_lookup_combined_flag_forms() {
    for cmd in [
        "command -V rm",
        "command -pv rm",
        "command -vp rm",
        "command -p -v rm",
    ] {
        let p = parse(cmd, Dialect::Posix);
        assert_eq!(
            p.simple_commands[0].command_word().as_deref(),
            Some("command"),
            "{cmd}"
        );
    }
}

#[test]
fn command_dash_p_finds_inner_command() {
    let p = parse("command -p rm -rf /outside", Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
}

#[test]
fn command_unrecognised_flag_fails_closed() {
    for cmd in [
        "command -x rm",
        "command -vx rm",
        "command -P rm",
        "command -px rm",
        "command -- rm",
        "command - rm",
        "command -v -- rm",
        "command -p",
        "command",
        "./command -v rm",
        "command.sh -v rm",
        "xargs -I v command -v rm",
    ] {
        let p = parse(cmd, Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word(), None, "{cmd}");
        assert!(p.simple_commands[0].wrapper_without_target(), "{cmd}");
    }
}

#[test]
fn env_unsafe_forms_are_not_listings() {
    for cmd in [
        "env -u",
        "env -U X",
        r#"env "-iSrm x""#,
        "env -u $X",
        "xargs env",
        ". env",
        "./env",
    ] {
        let p = parse(cmd, Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word(), None, "{cmd}");
        assert!(p.simple_commands[0].wrapper_without_target(), "{cmd}");
    }
}

// --- `env -S` recurses like `eval` ---

#[test]
fn env_split_string_recurses() {
    let p = parse(r#"env -S "rm -rf /outside""#, Dialect::Posix);
    assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("env"));
    assert_eq!(
        p.simple_commands[0].recurse,
        vec!["rm -rf /outside".to_string()]
    );
}

#[test]
fn env_split_string_long_flag_glued_recurses() {
    let p = parse(r#"env --split-string="rm -rf /outside""#, Dialect::Posix);
    assert_eq!(
        p.simple_commands[0].recurse,
        vec!["rm -rf /outside".to_string()]
    );
}

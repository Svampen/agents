//! Grouping, wrapper words and quoted grouping tokens.

use super::*;

// --- Grouping/wrapper bypass: the real command must still be
// found and checked through `{ }`/`( )`/`eval`/other wrappers. ---

#[test]
fn readonly_denies_brace_group_spaced() {
    assert!(ro("{ rm -rf /outside; }").is_some());
}

#[test]
fn readonly_denies_brace_group_glued_leading() {
    assert!(ro("{rm -rf /outside; }").is_some());
}

#[test]
fn readonly_denies_leading_empty_group_as_command_word() {
    assert!(ro("{} rm -rf /outside").is_some());
    assert!(ro("() rm -rf /outside").is_some());
}

#[test]
fn readonly_denies_paren_group_glued() {
    assert!(ro("(rm -rf /outside)").is_some());
}

#[test]
fn readonly_denies_paren_group_spaced() {
    assert!(ro("( rm -rf /outside )").is_some());
}

#[test]
fn readonly_denies_eval_quoted() {
    assert!(ro(r#"eval "rm -rf /outside""#).is_some());
}

#[test]
fn readonly_denies_eval_unquoted() {
    assert!(ro("eval rm -rf /outside").is_some());
}

#[test]
fn git_denies_brace_group_push_force() {
    assert!(git_role("{ git push --force; }").is_some());
}

#[test]
fn git_denies_paren_group_reset_hard() {
    assert!(git_role("(git reset --hard)").is_some());
}

#[test]
fn build_denies_eval_rm_rf_git() {
    assert!(build(r#"eval "rm -rf .git""#, CWD).is_some());
}

#[test]
fn readonly_denies_bare_sudo_with_no_target() {
    // A wrapper this hook can't see through the target of must
    // deny, not silently allow.
    assert!(ro("sudo").is_some());
}

#[test]
fn readonly_allows_env_with_no_target() {
    assert_eq!(ro("env -i FOO=bar"), None);
}

#[test]
fn readonly_allows_bare_assignment_still() {
    // Not a wrapper-without-target — a plain assignment alone is
    // legitimately a no-op command.
    assert_eq!(ro("SCRATCH=x"), None);
}

#[test]
fn readonly_denies_start_process() {
    assert!(ro("Start-Process notepad.exe").is_some());
}

#[test]
fn readonly_denies_xargs_wrapped_destructive_command() {
    assert!(ro("echo /outside | xargs -I{} rm -rf {}").is_some());
}

#[test]
fn readonly_denies_timeout_wrapped_destructive_command() {
    assert!(ro("timeout 5 rm -rf /outside").is_some());
}

#[test]
fn readonly_denies_assignment_inside_brace_group_not_trusted() {
    let cmd = format!("{{ SCRATCH={}; }}\nmkdir -p \"$SCRATCH/x\"", WSCRATCH);
    assert!(ro_win(&cmd).is_some());
}

// --- Existing allow shapes must still pass through wrappers ---

#[test]
fn readonly_allows_grouped_readonly_command() {
    assert_eq!(ro("(cargo test -p harness-cost)"), None);
}

#[test]
fn readonly_allows_eval_of_readonly_command() {
    assert_eq!(ro(r#"eval "git status --short""#), None);
}

// --- Wrapper flag-value bypasses: the value word must not be
// mistaken for the wrapped command (review follow-up). ---

#[test]
fn readonly_denies_nice_dash_n_value_wrapped_rm() {
    assert!(ro("nice -n 10 rm -rf /outside").is_some());
}

#[test]
fn readonly_denies_env_dash_u_value_wrapped_rm() {
    assert!(ro("env -u NAME rm -rf /outside").is_some());
}

#[test]
fn readonly_denies_timeout_dash_s_value_wrapped_rm() {
    assert!(ro("timeout -s KILL 5 rm -rf /outside").is_some());
}

#[test]
fn readonly_denies_sudo_dash_u_value_wrapped_rm() {
    assert!(ro("sudo -u root rm -rf /outside").is_some());
}

#[test]
fn readonly_denies_xargs_capital_i_value_wrapped_rm() {
    assert!(ro("xargs -I {} rm -rf {}").is_some());
}

#[test]
fn git_denies_nice_wrapped_push_force() {
    assert!(git_role("nice -n 10 git push --force").is_some());
}

#[test]
fn build_denies_env_wrapped_rm_rf_git() {
    assert!(build("env -u NAME rm -rf .git", CWD).is_some());
}

// --- Fail closed on an unrecognised wrapper flag / bare shell-opener ---

#[test]
fn readonly_denies_nice_unrecognised_flag() {
    assert!(ro("nice --bogus-flag rm -rf /outside").is_some());
}

#[test]
fn readonly_denies_bare_sudo_dash_s() {
    assert!(ro("sudo -s").is_some());
}

#[test]
fn readonly_denies_bare_sudo_dash_i() {
    assert!(ro("sudo -i").is_some());
}

// --- `env -S` recurses like `eval` ---

#[test]
fn readonly_denies_env_split_string_rm() {
    assert!(ro(r#"env -S "rm -rf /outside""#).is_some());
}

#[test]
fn readonly_allows_env_split_string_readonly_command() {
    assert_eq!(ro(r#"env -S "git status --short""#), None);
}

// --- `& { ... }` / `. { ... }` explicit script-block handling ---

#[test]
fn readonly_denies_ampersand_brace_block() {
    assert!(ro("& { rm -rf /outside }").is_some());
}

#[test]
fn readonly_denies_dot_brace_block() {
    assert!(ro(". { rm -rf /outside }").is_some());
}

#[test]
fn readonly_allows_plain_background_command_still() {
    // The `&` script-block fix must not touch an ordinary
    // background job.
    assert_eq!(ro("cargo test -p harness-cost &"), None);
}

// --- Glued value forms still find the command ---

#[test]
fn readonly_denies_nice_glued_value_wrapped_rm() {
    assert!(ro("nice -n10 rm -rf /outside").is_some());
}

#[test]
fn readonly_denies_timeout_glued_long_signal_wrapped_rm() {
    assert!(ro("timeout --signal=KILL 5 rm -rf /outside").is_some());
}

// --- Fix: `strip_grouping_tokens` must not strip a trailing `)`/
// leading `(` that came from inside quotes rather than being a real
// unquoted grouping token. ---

#[test]
fn readonly_allows_echo_of_single_quoted_subshell_text() {
    // `'$(rm -rf /)'` is a literal string argument to `echo`, not a
    // grouped `rm` command — the trailing `)` is quoted data.
    assert_eq!(ro("echo '$(rm -rf /)'"), None);
}
#[test]
fn readonly_allows_echo_of_double_quoted_word_ending_in_paren() {
    assert_eq!(ro(r#"echo "a)""#), None);
}

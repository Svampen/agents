//! Recursive search rooted at a filesystem root, drive root or home.

use super::*;

// --- Recursive search rooted at a filesystem/drive root or home
// dir (incident: orphaned hours-long `find /` / `grep -r` from a
// Windows coder subagent) — blocked for every role. ---

fn ps(cmd: &str) -> Option<String> {
    decide("readonly", cmd, WCWD, None, &env(&[]), "PowerShell")
}

const INCIDENT_FIND: &str =
    r#"find / -iname "ios-screens.jsx" 2>/dev/null; find / -iname "m3-screens.jsx" 2>/dev/null"#;
const INCIDENT_GREP: &str = r#"grep -n foo "$(find / -iname "event_channel.dart" 2>/dev/null | grep flutter/lib | head -1)""#;

#[test]
fn readonly_denies_incident_find_root_chain() {
    assert!(ro(INCIDENT_FIND).is_some());
}
#[test]
fn git_denies_incident_find_root_chain() {
    assert!(git_role(INCIDENT_FIND).is_some());
}
#[test]
fn build_denies_incident_find_root_chain() {
    assert!(build(INCIDENT_FIND, CWD).is_some());
}

#[test]
fn readonly_denies_incident_grep_nested_find_root() {
    assert!(ro(INCIDENT_GREP).is_some());
}
#[test]
fn git_denies_incident_grep_nested_find_root() {
    assert!(git_role(INCIDENT_GREP).is_some());
}
#[test]
fn build_denies_incident_grep_nested_find_root() {
    assert!(build(INCIDENT_GREP, CWD).is_some());
}

#[test]
fn readonly_denies_second_chained_find_when_first_is_safe() {
    // The walk must not stop scanning after the first (safe) `find`.
    assert!(ro("find . -iname foo; find / -iname bar").is_some());
}

#[test]
fn readonly_denies_double_quoted_subshell_find_root() {
    // Depends on the `$(...)`-inside-double-quotes recursion fix.
    assert!(ro(r#"echo "$(find / -iname foo)""#).is_some());
}

// --- Each root/home form, via `find` ---

#[test]
fn readonly_denies_find_slash() {
    assert!(ro("find / -iname x").is_some());
}
#[test]
fn readonly_denies_find_slash_c() {
    assert!(ro("find /c -iname x").is_some());
}
#[test]
fn readonly_denies_find_slash_c_slash() {
    assert!(ro("find /c/ -iname x").is_some());
}
#[test]
fn readonly_denies_find_drive_colon() {
    assert!(ro("find C: -iname x").is_some());
}
#[test]
fn readonly_denies_find_drive_colon_backslash() {
    assert!(ro(r"find C:\ -iname x").is_some());
}
#[test]
fn readonly_denies_find_drive_colon_slash() {
    assert!(ro("find C:/ -iname x").is_some());
}
#[test]
fn readonly_denies_find_backslash_root() {
    assert!(ro(r"find \ -iname x").is_some());
}
#[test]
fn readonly_denies_find_tilde() {
    assert!(ro("find ~ -iname x").is_some());
}
#[test]
fn readonly_denies_find_tilde_slash() {
    assert!(ro("find ~/ -iname x").is_some());
}
#[test]
fn readonly_denies_find_dollar_home() {
    assert!(ro("find $HOME -iname x").is_some());
}
#[test]
fn readonly_denies_find_dollar_brace_home() {
    assert!(ro("find ${HOME} -iname x").is_some());
}
#[test]
fn readonly_denies_find_env_userprofile() {
    assert!(
        decide(
            "readonly",
            r"find $env:USERPROFILE -iname x",
            CWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn readonly_denies_find_env_home() {
    assert!(
        decide(
            "readonly",
            r"find $env:HOME -iname x",
            CWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn readonly_denies_find_literal_home_env_value() {
    let e = env(&[("HOME", "/home/u")]);
    assert!(ro_env("find /home/u -iname x", &e).is_some());
}
#[test]
fn readonly_allows_find_home_subdirectory() {
    let e = env(&[("HOME", "/home/u")]);
    assert_eq!(ro_env("find /home/u/project -iname foo", &e), None);
}

// --- Allowed: no path (cwd), `.`, and ordinary subdirectories ---

#[test]
fn readonly_allows_find_no_path() {
    assert_eq!(ro("find -iname foo"), None);
}
#[test]
fn readonly_allows_find_dot() {
    assert_eq!(ro("find . -iname foo"), None);
}
#[test]
fn readonly_allows_find_subdirectory() {
    assert_eq!(ro("find /c/tools/flutter -iname foo"), None);
}

// --- grep/egrep/rg recursive ---

#[test]
fn readonly_denies_grep_recursive_root() {
    assert!(ro("grep -rn foo /").is_some());
}
#[test]
fn readonly_denies_egrep_recursive_root() {
    assert!(ro("egrep -r foo /").is_some());
}
#[test]
fn readonly_denies_rg_root_even_without_recursive_flag() {
    // rg is always recursive.
    assert!(ro("rg foo /").is_some());
}
#[test]
fn readonly_allows_grep_recursive_subdirectory() {
    assert_eq!(ro("grep -rn foo docs/"), None);
}
#[test]
fn readonly_allows_grep_root_argument_without_recursive_flag() {
    assert_eq!(ro("grep foo /"), None);
}
#[test]
fn readonly_allows_rg_no_path() {
    assert_eq!(ro("rg foo"), None);
}

// --- PowerShell Get-ChildItem/gci/ls/dir -Recurse ---

#[test]
fn readonly_denies_get_childitem_recurse_drive_root() {
    assert!(ps(r"Get-ChildItem -Recurse -Path C:\").is_some());
}
#[test]
fn readonly_denies_gci_abbreviated_recurse_flag() {
    assert!(ps(r"gci -r C:\").is_some());
}
#[test]
fn readonly_denies_ls_recurse_home() {
    assert!(ps("ls -Recurse ~").is_some());
}
#[test]
fn readonly_denies_dir_recurse_backslash_root() {
    assert!(ps(r"dir -Recurse \").is_some());
}
#[test]
fn readonly_allows_get_childitem_recurse_without_path_cwd() {
    assert_eq!(ps("Get-ChildItem -Recurse"), None);
}
#[test]
fn readonly_allows_get_childitem_recurse_subdirectory() {
    assert_eq!(ps(r"Get-ChildItem -Recurse -Path .\src"), None);
}
#[test]
fn build_denies_get_childitem_recurse_drive_root() {
    assert!(
        decide(
            "build",
            r"Get-ChildItem -Recurse -Path C:\",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn git_denies_get_childitem_recurse_drive_root() {
    assert!(
        decide(
            "git",
            r"Get-ChildItem -Recurse -Path C:\",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}

// --- cmd /c dir /s <root>, and bare dir /s <root> ---

#[test]
fn readonly_denies_cmd_dir_slash_s_root_quoted() {
    assert!(ro(r#"cmd /c "dir /s C:\""#).is_some());
}
#[test]
fn readonly_denies_bare_dir_slash_s_root() {
    assert!(ps(r"dir /s C:\").is_some());
}
#[test]
fn readonly_allows_cmd_dir_slash_s_subdirectory() {
    assert_eq!(ro(r#"cmd /c "dir /s C:\repo""#), None);
}

// --- where /r <root> ---

#[test]
fn readonly_denies_where_slash_r_root() {
    assert!(ro(r"where /r C: flutter").is_some());
}
#[test]
fn readonly_allows_where_slash_r_subdirectory() {
    assert_eq!(ro(r"where /r C:\tools flutter"), None);
}

// --- find/grep/build all deny, cross-role sanity ---

#[test]
fn git_denies_find_root() {
    assert!(git_role("find / -iname foo").is_some());
}
#[test]
fn build_denies_find_root() {
    assert!(build("find / -iname foo", CWD).is_some());
}

// --- Review fix #2: `ls`/`dir -r` under Bash is not PowerShell's
// `-Recurse` abbreviation — only `-R`/`--recursive` is recursive
// there; `Get-ChildItem`/`gci` have no Bash meaning so they always
// use the PowerShell abbreviation matching. ---

#[test]
fn readonly_allows_bash_ls_dash_r_reverse_sort_home() {
    assert_eq!(ro("ls -r ~"), None);
}
#[test]
fn readonly_denies_bash_ls_dash_capital_r_root() {
    assert!(ro("ls -R /").is_some());
}
#[test]
fn readonly_denies_bash_ls_combined_flags_with_capital_r_home() {
    assert!(ro("ls -lR ~").is_some());
}
#[test]
fn readonly_denies_bash_ls_long_recursive_flag_root() {
    assert!(ro("ls --recursive /").is_some());
}
#[test]
fn readonly_allows_bash_dir_dash_r_root() {
    // Same reasoning applies to `dir` under Bash.
    assert_eq!(ro("dir -r /"), None);
}
#[test]
fn readonly_denies_powershell_ls_abbreviated_recurse_root() {
    // Under the PowerShell tool, `ls` is the `Get-ChildItem` alias,
    // so the abbreviation matching still applies.
    assert!(ps("ls -r /").is_some());
}

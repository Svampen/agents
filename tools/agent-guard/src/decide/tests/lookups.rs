//! `command -v` lookups and `env` listings.

use super::*;

// --- `command -v`/`-V` lookups are allowed; `command -p X` is
// checked as `X`; anything else about `command` fails closed. ---

fn all_modes(cmd: &str) -> [(&'static str, Option<String>); 3] {
    [
        ("readonly", ro(cmd)),
        ("git", git_role(cmd)),
        ("build", build(cmd, CWD)),
    ]
}

#[test]
fn all_modes_allow_command_lookups() {
    for cmd in [
        "command -v node",
        "command -V node",
        "command -v node npm cargo",
        "command -v rm",
        "command -pv rm",
        "command -p -v rm",
        "command -v node >/dev/null 2>&1",
        "command -v node && node --version",
        "command -p git status",
        "(command -v node && node --version)",
        r#"command -v "$TOOL""#,
    ] {
        for (mode, out) in all_modes(cmd) {
            assert_eq!(out, None, "{mode}: {cmd}");
        }
    }
}

#[test]
fn all_modes_deny_command_wrapped_or_chained_destruction() {
    for cmd in [
        "command -p rm -rf .git",
        "command rm -rf .git",
        "command -v node; rm -rf .git",
        "command -v node && rm -rf .git",
        "command -v node || rm -rf .git",
        "command -v $(rm -rf .git)",
        r#"command -v "$(rm -rf .git)""#,
        "command -x rm",
        "command -vx rm",
        "command -P rm",
        "command -px rm",
        "command",
        "command -p",
        "./command -v rm",
        "command </dev/null`:` rm -v .git/config",
        "command >/dev/null`:` rm -v .git/config",
        "command *>/dev/null -v x",
        r#"command "7">/dev/null -v x"#,
        r"command A=\' -v x",
        "echo p | xargs -I v command -v rm -rf .git",
    ] {
        for (mode, out) in all_modes(cmd) {
            assert!(out.is_some(), "{mode}: {cmd}");
        }
    }
}

#[test]
fn command_lookup_redirects_are_still_checked() {
    let cmd = "command -v node > .git/config";
    assert!(ro(cmd).is_some());
    assert!(build(cmd, CWD).is_some());
    assert!(ro("command -v node > out.txt").is_some());
}

// --- An `env` that only lists the environment is allowed; `env`
// wrapping a command is checked as that command. ---

#[test]
fn all_modes_allow_env_listings() {
    for cmd in [
        "env",
        "env | cut -d= -f1",
        "env -u GIT_DIR",
        "env -u GIT_DIR git status; env | cut -d= -f1",
        "env -i FOO=bar",
        "env FOO=1",
        "env -uGIT_DIR",
        "env --unset=GIT_DIR",
        "FOO=1 env",
        "env 2>/dev/null",
        "env >/dev/null 2>&1",
        "env > /dev/null 2>> /dev/null",
        "env &>/dev/null",
        "x=$(env | cut -d= -f1)",
        "env -u GIT_DIR git rev-parse HEAD",
        "env FOO=1 git status",
    ] {
        for (mode, out) in all_modes(cmd) {
            assert_eq!(out, None, "{mode}: {cmd}");
        }
    }
}

#[test]
fn all_modes_deny_unsafe_env_and_bare_wrappers() {
    for cmd in [
        "env -u X rm -rf .git",
        "env FOO=1 rm -rf .git",
        "env; rm -rf .git",
        "env && rm -rf .git",
        "echo rm | xargs env",
        "echo rm | xargs env -u X",
        "echo rm | xargs env FOO=1",
        "echo rm | xargs -n1 env",
        "env --bogus",
        "env -U X",
        "env -u",
        r#"env "-iSrm -rf .git""#,
        r#"env -S "rm -rf .git""#,
        "env -u $X",
        "env <<E rm -rf .git\nE",
        "env -u X <<E rm -rf .git\nE",
        "env </dev/null`:` rm`:` -rf`:` .git",
        "env >/dev/null`:` rm`:` -rf`:` .git",
        "env A=' rm -rf .git '\n'@",
        "env *>/dev/null",
        r#"env "7">/dev/null"#,
        "env -u '' rm",
        "env >| x rm -rf .git",
        "env 2>|/dev/null rm -rf .git",
        "env >' rm -rf .git '\n'@",
        "env >$(echo x #(\n) rm -rf .git",
        "env </dev/null",
        r"env A=\' rm -rf .git",
        r#"env A=\" rm -rf .git"#,
        r"env -i A=\' rm -rf .git",
        r"env -u \' rm -rf .git",
        "env A=`:` rm`:` -rf`:` .git",
        "env -u {A,rm,-rf,.git}",
        "env -u A,rm,-rf,.git",
        "env -u *",
        "env -u ?",
        "env -u [a-z]*",
        "env -u $(echo A)",
        "env FOO=$X",
        "env FOO=$(rm -rf .git)",
        ". env",
        "./env",
        "nice",
        "sudo",
        "xargs",
        "nice env",
    ] {
        for (mode, out) in all_modes(cmd) {
            assert!(out.is_some(), "{mode}: {cmd}");
        }
    }
}

#[test]
fn env_listing_redirects_are_still_checked() {
    let cmd = "env > .git/config";
    assert!(ro(cmd).is_some());
    assert!(build(cmd, CWD).is_some());
    assert!(ro("env > out.txt").is_some());
}

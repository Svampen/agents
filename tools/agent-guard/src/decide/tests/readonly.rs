//! What `readonly` denies and allows.

use super::*;

// --- readonly: deny ---
#[test]
fn readonly_denies_git_init_then_rm_rf_git() {
    assert!(ro("git init -q 2>/dev/null; mkdir -p experiments/2026-01-01-test/outputs && touch experiments/2026-01-01-test/outputs/x.png && git check-ignore -v experiments/2026-01-01-test/outputs/x.png").is_some());
}
#[test]
fn readonly_denies_rm_rf_dot_git() {
    assert!(ro("rm -rf experiments/2026-01-01-test research/test.md && rm -rf .git && git status --short").is_some());
}
#[test]
fn readonly_denies_remove_item_dot_git_windows() {
    assert!(
        decide(
            "readonly",
            "Remove-Item -Recurse -Force .git",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn readonly_denies_git_stash() {
    assert!(ro("git stash").is_some());
}
#[test]
fn readonly_denies_echo_redirect() {
    assert!(ro("echo hi > notes.txt").is_some());
}
#[test]
fn readonly_denies_sed_inplace() {
    assert!(ro("sed -i 's/a/b/' README.md").is_some());
}
#[test]
fn readonly_denies_bash_c_rm() {
    assert!(ro(r#"bash -c "rm -rf build""#).is_some());
}
#[test]
fn readonly_denies_git_dash_c_checkout() {
    assert!(ro("git -C . checkout main").is_some());
}

#[test]
fn in_place_edits_and_copies_into_temp_are_denied() {
    for cmd in [
        "cd /tmp/sp && sed -i 's/a/b/' w.py",
        "sed --in-place=.bak s/a/b/ /tmp/sp/a",
        "sed -ni p /tmp/sp/a",
        "find . -name '*.rs' -exec sed -i 's/a/b/' {} +",
    ] {
        assert!(git_role(cmd).is_some(), "{cmd}");
        assert!(ro(cmd).is_some(), "{cmd}");
    }
    assert!(ro("cp /home/u/repo/a.rs /tmp/sp/a.rs").is_some());
    assert_eq!(ro(r"find . -exec sed -n p {} \; -iname x"), None);
}

// --- readonly: allow ---
#[test]
fn readonly_allows_cargo_test() {
    assert_eq!(ro("cargo test -p harness-cost 2>&1 | tail -50"), None);
}
#[test]
fn readonly_allows_git_status_ignored() {
    assert_eq!(ro("git status --ignored"), None);
}
#[test]
fn readonly_allows_git_check_ignore() {
    assert_eq!(ro("git check-ignore -v target/x"), None);
}
#[test]
fn readonly_allows_git_diff() {
    assert_eq!(ro("git diff main...HEAD --stat"), None);
}
#[test]
fn readonly_allows_git_log() {
    assert_eq!(ro("git log --oneline -5"), None);
}
#[test]
fn readonly_allows_git_branch_a() {
    assert_eq!(ro("git branch -a"), None);
}
#[test]
fn readonly_allows_redirect_devnull() {
    assert_eq!(ro("npx vitest run > /dev/null"), None);
}
#[test]
fn readonly_allows_cd_then_tsc() {
    assert_eq!(ro("cd app && npx tsc --noEmit"), None);
}
#[test]
fn readonly_allows_git_init_in_tmpdir() {
    let e = env(&[("TMPDIR", "/tmp")]);
    assert_eq!(
        ro_env("mkdir -p $TMPDIR/probe && git init $TMPDIR/probe", &e),
        None
    );
}
#[test]
fn readonly_allows_rm_in_scratchpad() {
    assert_eq!(ro_scratch("rm -rf /scratch/x", "/scratch"), None);
}
#[test]
fn readonly_allows_curl_pipe_head() {
    assert_eq!(
        ro("curl -s https://huggingface.co/api/models?search=a | head -c 3000"),
        None
    );
}
#[test]
fn readonly_allows_gh_api() {
    assert_eq!(ro("gh api repos/a/b/pulls/1 -q '.title'"), None);
}
#[test]
fn readonly_allows_grep() {
    assert_eq!(ro(r#"grep -rn "rm -rf" docs/"#), None);
}

#[test]
fn readonly_allows_git_queries() {
    for c in [
        "git config core.autocrlf",
        "git config --show-origin core.autocrlf",
        "git -C sub config core.autocrlf",
        "git config --get user.name",
        "git config --list",
        "git config get user.name",
        "git branch -avv",
        "git branch -r --list '*feat*'",
        "git branch -a --contains abc1234",
        "git branch --show-current",
        "git tag -l v1.2.3",
        "git tag --list 'v0.1.*'",
        "git tag --contains abc1234",
        "git tag --sort=-v:refname",
        "git stash list",
        "git stash list >/dev/null",
        "git config core.autocrlf 2>&1",
        "x=$(git config core.autocrlf)",
        "git config --file x --list",
    ] {
        assert_eq!(ro(c), None, "{c}");
    }
}

#[test]
fn readonly_denies_git_writes_beside_queries() {
    for c in [
        "git config core.autocrlf false",
        "git config core.autocrlf --list",
        "git config core.autocrlf \"\"",
        "git config {core.autocrlf,false}",
        "git config $(echo a.b c)",
        "git config edit",
        "git config --unset core.autocrlf",
        "git config --uns core.autocrlf",
        "git config -e",
        "git config --global user.name x",
        r#"git tag --contains "$(git rev-parse HEAD)""#,
        "git config set a.b c",
        "git branch newbranch",
        "git branch -D old",
        "git branch -avD old",
        "git branch --del --force old",
        "git branch -m a b",
        "git branch -a newbranch",
        "git branch --contains abc newbranch",
        "git branch -f main abc",
        "git branch $X",
        "git tag v1",
        "git tag -d v1",
        "git tag -a v1 -m x",
        "git tag --contains abc v9",
        "git stash",
        "git stash pop",
        "git stash drop",
        "git stash list --output=x",
        "git stash show -p",
        "git stash list; git stash drop",
        "git stash list > out.txt",
    ] {
        assert!(ro(c).is_some(), "{c}");
    }
}

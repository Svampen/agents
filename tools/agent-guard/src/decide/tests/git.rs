//! The `git` role.

use super::*;

// --- git role ---
#[test]
fn git_allows_add_commit_heredoc() {
    let cmd = "git add a.rs b.rs && git commit -m \"$(cat <<'EOF'\nfix: stop rm -rf .git\n\nbody\nEOF\n)\"";
    assert_eq!(git_role(cmd), None);
}
#[test]
fn git_allows_push_u() {
    assert_eq!(git_role("git push -u origin feat/x"), None);
}
#[test]
fn git_allows_gh_pr_create_heredoc() {
    let cmd = "gh pr create --body-file - <<'EOF'\n...rm -rf...\nEOF";
    assert_eq!(git_role(cmd), None);
}
#[test]
fn git_allows_checkout_new_branch() {
    assert_eq!(git_role("git checkout -b feat/x"), None);
}
#[test]
fn git_allows_branch_safe_delete() {
    for c in [
        "git branch -d feature",
        "git branch --delete feature",
        "git branch --del feature",
        "git branch -d -r origin/feature",
        "git branch -dr origin/feature",
        "git -C some/dir branch -d feature",
    ] {
        assert_eq!(git_role(c), None, "{c}");
    }
}
#[test]
fn git_denies_branch_force_delete() {
    for c in [
        "git branch -D feature",
        "git branch -df feature",
        "git branch -fd feature",
        "git branch -d -f feature",
        "git branch -f -d feature",
        "git branch -d feature -f",
        "git branch -d --force feature",
        "git branch --delete --force feature",
        "git branch --force --delete feature",
        "git branch --delete -f feature",
        "git branch -Dr origin/feature",
        "git branch -rD origin/feature",
        "git branch -drf origin/feature",
        "git branch --DELETE --FORCE feature",
        "git branch --delete --forc feature",
        "git branch --del --force feature",
        "git branch --dele -f feature",
        "git branch --d --forc feature",
        "git branch --DEL --force feature",
        "git branch \"-D\" feature",
    ] {
        assert!(git_role(c).is_some(), "{c}");
    }
}
#[test]
fn readonly_denies_branch_safe_delete() {
    assert!(ro("git branch -d feature").is_some());
}
#[test]
fn git_denies_push_force() {
    assert!(git_role("git push --force").is_some());
}
#[test]
fn git_denies_push_plus_refspec() {
    assert!(git_role("git push origin +main").is_some());
}
#[test]
fn git_denies_reset_hard() {
    assert!(git_role("git reset --hard HEAD~1").is_some());
}
#[test]
fn git_denies_stash() {
    assert!(git_role("git stash").is_some());
}
#[test]
fn git_denies_rm_rf_git() {
    assert!(git_role("rm -rf .git").is_some());
}
#[test]
fn git_denies_clean_fdx() {
    assert!(git_role("git clean -fdx").is_some());
}

//! The `build` role.

use super::*;

// --- build role ---
#[test]
fn build_allows_rm_target_debug() {
    assert_eq!(build("rm -rf target/debug", CWD), None);
}
#[test]
fn build_allows_cargo_build_release() {
    assert_eq!(build("cargo build --release", CWD), None);
}
#[test]
fn build_allows_checkout_dash_dash_file() {
    assert_eq!(build("git checkout -- src/main.rs", CWD), None);
}
#[test]
fn build_allows_git_init_fresh_dir() {
    let tmp = std::env::temp_dir().join(format!("agent-guard-test-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let dir = tmp.to_string_lossy().to_string();
    // Quoted, as a real caller must on Windows: an unquoted backslash
    // path here would now correctly trip the unquoted-backslash check.
    assert_eq!(
        build(&format!("mkdir -p \"{dir}\" && git init \"{dir}\""), CWD),
        None
    );
    std::fs::remove_dir_all(&tmp).ok();
}
#[test]
fn build_allows_remove_item_recurse_target_windows() {
    assert_eq!(
        decide(
            "build",
            r"Remove-Item -Recurse -Force .\target",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        ),
        None
    );
}
#[test]
fn build_denies_rm_rf_git() {
    assert!(build("rm -rf .git", CWD).is_some());
}
#[test]
fn build_denies_rm_rf_git_hooks() {
    assert!(build("rm -rf ./.git/hooks", CWD).is_some());
}
#[test]
fn build_denies_remove_item_recurse_git() {
    assert!(
        decide(
            "build",
            "Remove-Item -Recurse .git",
            WCWD,
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}
#[test]
fn build_denies_rm_rf_dot() {
    assert!(build("rm -rf .", CWD).is_some());
}
#[test]
fn build_denies_clean_fdx() {
    assert!(build("git clean -fdx", CWD).is_some());
}
#[test]
fn build_denies_reset_hard() {
    assert!(build("git reset --hard", CWD).is_some());
}
#[test]
fn build_denies_push_force() {
    assert!(build("git push -f", CWD).is_some());
}
#[test]
fn build_denies_git_init_existing_repo() {
    let tmp =
        std::env::temp_dir().join(format!("agent-guard-test-existing-{}", std::process::id()));
    std::fs::create_dir_all(tmp.join(".git")).unwrap();
    let dir = tmp.to_string_lossy().to_string();
    assert!(build(&format!("git init {dir}"), CWD).is_some());
    std::fs::remove_dir_all(&tmp).ok();
}

//! Choosing sessions: worktrees, linked folders, broken or missing stores.

use super::opencode::add_row;
use super::*;

#[test]
fn choosing_sessions_reports_those_left_out() {
    let home = Home::new();
    for (id, start) in [("a", 0), ("b", 10), ("c", 20)] {
        home.session_in(DIR, id, start, &[prompt(id)]);
    }
    let (out, _) = home.try_page(DIR, &["a", "c"], 1, None).unwrap();
    assert!(out.starts_with(
        "WARNING: only these 2 sessions are shown; 1 other sessions of this folder were left out."
    ));
    assert!(!out.contains("Complete as far"));
}

#[test]
fn several_sessions_of_a_worktree_in_start_order_with_a_warning() {
    let home = Home::new();
    home.session_in(DIR, "aaa-late", 100, &[prompt("second ask")]);
    home.session_in(DIR, "zzz-early", 0, &[prompt("first ask")]);

    let out = home.out();
    assert_eq!(texts(&out), ["first ask", "second ask"]);
    assert!(out.starts_with("WARNING: 2 sessions were found;"));
    assert!(out.contains("Sessions: Claude Code zzz-early, Claude Code aaa-late\n"));

    let (one, code) = home.try_page(DIR, &["aaa-late"], 1, None).unwrap();
    assert_eq!(code, 0);
    assert_eq!(texts(&one), ["second ask"]);
}

#[test]
fn a_colliding_project_folder_of_another_cwd_is_left_out() {
    let home = Home::new();
    let other = DIR.replace("/w/proj", "/w-proj");
    assert_eq!(encode_cwd(&native(&other)), encode_cwd(&native(DIR)));
    home.session(&[prompt("ours")]);
    home.session_in(&other, "s2", 0, &[prompt("theirs")]);

    let out = home.out();
    assert_eq!(texts(&out), ["ours"]);
    assert!(!out.contains("s2"));
}

#[test]
fn a_main_checkout_needs_the_current_session_or_a_choice() {
    let home = Home::new();
    let repo = home.0.join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    let dir = dirs::normalize(repo.to_str().unwrap(), cfg!(windows));
    home.session_in(&dir, "s1", 0, &[prompt("old work")]);
    home.session_in(&dir, "s2", 50, &[prompt("new work")]);

    for current in [None, Some("elsewhere")] {
        let (out, code) = home.try_page(&dir, &[], 1, current).unwrap();
        assert_eq!(code, EXIT_CHOOSE);
        assert!(out.contains("Claude Code | s1 |") && out.contains("Claude Code | s2 |"));
        assert!(!out.contains("work"), "{out}");
    }
    let (out, code) = home.try_page(&dir, &[], 1, Some("s2")).unwrap();
    assert_eq!(code, 0);
    assert_eq!(texts(&out), ["new work"]);
    assert!(out.starts_with("WARNING: only this session is shown; 1 other sessions"));
}

#[test]
fn a_compacted_session_and_a_broken_line() {
    let home = Home::new();
    home.session(&[
        prompt("before"),
        json!({"type": "system", "subtype": "compact_boundary"}),
        json!({"type": "user", "isCompactSummary": true,
            "message": {"content": "summary text"}}),
        prompt("after"),
    ]);
    let out = home.out();
    let found = headers(&out);
    assert_eq!(found.len(), 3);
    assert!(found[1].contains("] | (conversation compacted here;"));
    assert!(found[2].starts_with("=== 2 of 2 ["));
    assert!(out.contains("Entries: 2\n"));
    assert!(!out.contains("summary text"));

    let path = skein_harness::claude::projects_dir(&home.0)
        .join(encode_cwd(&native(DIR)))
        .join("s1.jsonl");
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str("{\"type\": \"user\", \"half-written-secret");
    fs::write(path, text).unwrap();
    let out = home.out();
    assert!(out.starts_with("WARNING: 1 lines or rows of the session files could not be read.\n"));
    assert!(!out.contains("half-written-secret"));
}

#[test]
fn nothing_found_missing_folder_and_unknown_session() {
    let home = Home::new();
    let (out, code) = home.try_page(DIR, &[], 1, None).unwrap();
    assert_eq!(code, EXIT_NOTHING);
    assert_eq!(out, format!("No sessions found for {DIR}.\n"));

    home.session(&[prompt("zebra words")]);
    let (out, code) = home.try_page(&format!("{DIR}-gone"), &[], 1, None).unwrap();
    assert_eq!(code, EXIT_NOTHING, "{out}");

    let error = home
        .try_page(DIR, &["s1", "nope"], 1, None)
        .unwrap_err()
        .to_string();
    assert_eq!(error, "no session \"nope\" in this folder");
}

/// A folder reached through a link: a symlink, or a junction on Windows,
/// which needs no privilege.
#[test]
fn sessions_of_a_linked_folders_target_are_found() {
    let home = Home::new();
    let target = home.0.join("target");
    fs::create_dir_all(&target).unwrap();
    let link = home.0.join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&link, &target])
            .output()
            .unwrap()
            .status
            .success()
    );
    // As the harnesses record it: links followed.
    let real = fs::canonicalize(&target).unwrap();
    let real = real.to_str().unwrap().trim_start_matches(r"\\?\");
    let real = dirs::normalize(real, cfg!(windows));
    home.session_in(&real, "s1", 0, &[prompt("claude ask")]);
    let conn = home.opencode();
    conn.execute(
        "INSERT INTO session_v2 VALUES ('ses_a', NULL, ?1, 'build', ?2, ?2, NULL)",
        params![real, T0 + 60_000],
    )
    .unwrap();
    add_row(
        &conn,
        "ses_a",
        1,
        "user",
        &json!({"text": "opencode ask"}).to_string(),
    );

    let link = dirs::normalize(link.to_str().unwrap(), cfg!(windows));
    let (out, code) = home.try_page(&link, &["s1", "ses_a"], 1, None).unwrap();
    assert_eq!(code, 0, "{out}");
    assert_eq!(texts(&out), ["claude ask", "opencode ask"]);
}

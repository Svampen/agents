//! Director mail, nudges and reviewer comments.

use super::opencode::add_session;
use super::*;

#[test]
fn director_mail_once_and_other_rooms_counted() {
    let home = Home::new();
    let first = mail("m1", "dir", "build the parser", 0);
    let mut outbound = mail("m4", "me", "outbound reply", 3);
    outbound["direction"] = json!("outbound");
    let mut rows = vec![prompt(NUDGE)];
    rows.extend(tool(
        "a",
        MAIL_TOOL,
        &messages(std::slice::from_ref(&first)),
    ));
    rows.push(prompt(
        "You have 2 new messages in Skein from Lead, Peer. Call read_messages.",
    ));
    rows.extend(tool(
        "b",
        HISTORY_TOOL,
        &messages(&[first, mail("m2", "peer", "peer chatter", 5), outbound]),
    ));
    home.session(&rows);

    let out = home.out();
    assert_eq!(
        entries(&out),
        [(
            "The director (room name-dir)".to_owned(),
            "build the parser".to_owned()
        )]
    );
    assert!(out.contains("Messages from other rooms, left out: 1\n"));
    assert!(out.starts_with("Complete as far as the session files show.\n"));
    assert!(!out.contains("WARNING"), "{out}");
    for hidden in ["peer chatter", "outbound reply", "Call read_messages"] {
        assert!(!out.contains(hidden), "{hidden}");
    }
}

#[test]
fn mail_has_no_director_without_the_first_session_of_a_worktree() {
    let home = Home::new();
    let mut rows = vec![prompt(NUDGE)];
    rows.extend(tool(
        "a",
        MAIL_TOOL,
        &messages(&[mail("m1", "dir", "peer says", 9)]),
    ));
    let repo = home.0.join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    let main_checkout = dirs::normalize(repo.to_str().unwrap(), cfg!(windows));
    home.session_in(&main_checkout, "s1", 0, &rows);
    home.session_in(DIR, "early", 0, &[prompt("first ask")]);
    home.session_in(DIR, "later", 100, &rows);

    // A main checkout, and a later session picked or among all of them.
    for (dir, chosen) in [
        (main_checkout.as_str(), &[][..]),
        (DIR, &["later"]),
        (DIR, &[]),
    ] {
        let (out, code) = home.try_page(dir, chosen, 1, None).unwrap();
        assert_eq!(code, 0);
        assert!(!out.contains("peer says"), "{out}");
        assert!(!out.contains("The director ("), "{out}");
        assert!(out.contains(&left_out_warning(1)), "{out}");
    }
}

#[test]
fn a_room_the_user_started_has_no_director() {
    let home = Home::new();
    let long = "word\n".repeat(6000);
    let mut rows = vec![prompt(&long), prompt(NUDGE)];
    rows.extend(tool(
        "a",
        MAIL_TOOL,
        &messages(&[
            mail("m1", "dir", "later mail", 9),
            mail("m2", "peer", "more mail", 10),
        ]),
    ));
    home.session(&rows);

    let pages = home.pages();
    assert!(pages.len() > 1);
    for page in pages {
        assert!(page.starts_with(&left_out_warning(2)), "{page}");
        assert!(!page.contains("Complete as far"));
        assert!(!page.contains("later mail") && !page.contains("more mail"));
    }
}

#[test]
fn unreadable_mail_warns_on_every_page() {
    let saved = "<persisted-output>\nsecret-mail saved to a file\n</persisted-output>";
    for broken in [saved, "{\"messages\": [{\"id\": \"secret-mail"] {
        let home = Home::new();
        let mut rows = vec![prompt(&"word\n".repeat(3000))];
        rows.extend(tool("a", MAIL_TOOL, broken));
        home.session(&rows);

        let pages = home.pages();
        assert!(pages.len() > 1);
        for page in pages {
            assert!(page.starts_with("WARNING: a director message could not be read in full.\n"));
            assert!(!page.contains("secret-mail"));
            assert!(!page.contains("Complete as far"));
        }
    }
}

#[test]
fn only_whole_nudges_are_dropped() {
    let home = Home::new();
    let quoting = format!("{NUDGE} And then fix the build.");
    let button = "Read the open review comments in Skein (list_comments) and address them.";
    home.session(&[prompt(NUDGE), prompt(button), prompt(&quoting)]);

    assert_eq!(texts(&home.out()), [quoting]);
}

#[test]
fn reviewer_comments_once_without_replies() {
    let home = Home::new();
    let threads = json!({"threads": [{"thread_id": "t1", "file": "src/a.rs",
    "line_start": 3, "line_end": 5, "comments": [
        {"author": "reviewer", "body": "rename this", "created_ms": T0 + 1000},
        {"author": "claude", "body": "agent reply", "created_ms": T0 + 2000},
        {"author": "reviewer", "body": "still wrong", "created_ms": T0 + 3000},
    ]}]})
    .to_string();
    let mut rows = tool("a", COMMENT_TOOL, &threads).to_vec();
    rows.extend(tool("b", "mcp__plugin_skein_api__get_comment", &threads));
    home.session(&rows);

    let out = home.out();
    assert_eq!(
        texts(&out),
        [
            "On src/a.rs, lines 3-5\nrename this",
            "On src/a.rs, lines 3-5\nstill wrong",
        ]
    );
    assert!(!out.contains("agent reply"));
}

#[test]
fn anything_the_user_did_before_the_nudge_means_no_director() {
    let command = |args: &str| {
        json!({"type": "user", "message": {"content": format!(
            "<command-name>/clear</command-name>\n<command-args>{args}</command-args>"
        )}})
    };
    let queued = json!({"type": "attachment", "attachment": {
        "type": "queued_command", "prompt": "do this", "commandMode": "prompt",
        "origin": {"kind": "human"}, "source_uuid": "q",
    }});
    let image = json!({"type": "user", "origin": {"kind": "human"},
        "message": {"content": [{"type": "image"}]}});
    let question = call(
        "q",
        "AskUserQuestion",
        json!({"questions": [{"question": "Which?"}]}),
    );
    let mut answer = result("q", "answered", false);
    answer["toolUseResult"] =
        json!({"questions": [{"question": "Which?"}], "answers": {"Which?": "A"}});

    for before in [
        vec![command("")],
        vec![command("now")],
        vec![queued],
        vec![image],
        vec![question, answer],
    ] {
        let home = Home::new();
        let mut rows = before.clone();
        rows.push(prompt(NUDGE));
        rows.extend(tool(
            "a",
            MAIL_TOOL,
            &messages(&[mail("m1", "dir", "peer says", 9)]),
        ));
        home.session(&rows);

        let out = home.out();
        assert!(!out.contains("peer says"), "{before:?}\n{out}");
        assert!(out.contains(&left_out_warning(1)), "{out}");
    }
}

#[test]
fn an_unreadable_session_means_no_director() {
    let mut rows = vec![prompt(NUDGE)];
    rows.extend(tool(
        "a",
        MAIL_TOOL,
        &messages(&[mail("m1", "dir", "peer says", 9)]),
    ));

    // A Claude Code transcript with nothing readable in it.
    let claude = Home::new();
    claude.session(&rows);
    assert!(claude.out().contains("peer says"));
    claude.lines(DIR, "broken", &["{not json".to_owned()]);

    // An OpenCode session whose messages cannot be queried.
    let opencode = Home::new();
    opencode.session(&rows);
    let conn = opencode.opencode();
    add_session(&conn, "ses_bad", None);
    conn.execute_batch("ALTER TABLE session_message RENAME COLUMN data TO other;")
        .unwrap();

    for home in [claude, opencode] {
        let out = home.out();
        assert!(out.contains("could not be read."), "{out}");
        assert!(!out.contains("peer says"), "{out}");
    }
}

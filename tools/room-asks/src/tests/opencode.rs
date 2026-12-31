//! OpenCode stores: their rows and what is read from them.

use super::*;

#[test]
fn opencode_empty_text_and_unread_v1_sessions() {
    let home = Home::new();
    let conn = home.opencode();
    conn.execute_batch(
        "CREATE TABLE session (id text PRIMARY KEY, parent_id text, project_id text, \
         directory text, title text, agent text, model text, cost real, tokens_input integer, \
         tokens_output integer, tokens_reasoning integer, tokens_cache_read integer, \
         tokens_cache_write integer, time_created integer, time_updated integer, \
         time_archived integer);",
    )
    .unwrap();
    let v1 = |id: &str, parent: Option<&str>, dir: &str| {
        conn.execute(
            "INSERT INTO session VALUES (?1, ?2, 'p', ?3, 't', 'build', NULL, 0, 0, 0, 0, 0, 0, \
             ?4, ?4, NULL)",
            params![id, parent, dir, T0 - 1000],
        )
        .unwrap();
    };
    add_session(&conn, "ses_both", None);
    add_row(
        &conn,
        "ses_both",
        1,
        "user",
        &json!({"text": NUDGE}).to_string(),
    );
    let inbox = messages(&[mail("m1", "dir", "maybe a peer", 2)]);
    let step = json!({"content": [{"type": "tool", "id": "c", "name": "skein_api_read_messages",
        "state": {"status": "completed", "content": [{"type": "text", "text": inbox}]}}]});
    add_row(&conn, "ses_both", 2, "assistant", &step.to_string());
    add_row(
        &conn,
        "ses_both",
        3,
        "user",
        &json!({"text": ""}).to_string(),
    );
    v1("ses_both", None, DIR);

    let out = home.out();
    assert_eq!(
        texts(&out),
        ["maybe a peer", "(no text; it may have been an image)"]
    );
    assert!(!out.contains("WARNING"), "{out}");

    v1("ses_old", None, &native(DIR));
    v1("ses_old_child", Some("ses_old"), DIR);
    v1("ses_elsewhere", None, &format!("{DIR}-other"));
    let out = home.out();
    assert!(out.starts_with("WARNING: 1 older OpenCode (v1) sessions could not be read.\n"));
    // The unread session is older, so this is not known to be the first.
    assert_eq!(texts(&out), ["(no text; it may have been an image)"]);

    // Listed in v2 but with no messages there: its text is only in v1.
    add_session(&conn, "ses_empty", None);
    v1("ses_empty", None, DIR);
    let out = home.out();
    assert!(out.starts_with("WARNING: 2 older OpenCode (v1) sessions could not be read.\n"));
}

pub(super) fn add_session(conn: &Connection, id: &str, parent: Option<&str>) {
    conn.execute(
        "INSERT INTO session_v2 VALUES (?1, ?2, ?3, 'build', ?4, ?4, NULL)",
        params![id, parent, DIR, T0],
    )
    .unwrap();
}

pub(super) fn add_row(conn: &Connection, session: &str, seq: i64, kind: &str, data: &str) {
    conn.execute(
        "INSERT INTO session_message VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            format!("{session}-{seq}"),
            session,
            kind,
            seq,
            T0 + seq * 1000,
            data
        ],
    )
    .unwrap();
}

#[test]
fn opencode_text_answers_mail_compaction_and_an_invalid_row() {
    let home = Home::new();
    let conn = home.opencode();
    add_session(&conn, "ses_main", None);
    add_session(&conn, "ses_child", Some("ses_main"));
    let user = |text: &str| json!({"text": text}).to_string();
    let step = |name: &str, state: Value| {
        json!({"content": [
            {"type": "text", "text": "assistant-words"},
            {"type": "tool", "id": "c", "name": name, "state": state},
        ]})
        .to_string()
    };
    let done =
        |text: &str| json!({"status": "completed", "content": [{"type": "text", "text": text}]});
    let long = "ü🦀".repeat(300);

    add_row(&conn, "ses_main", 1, "user", &user(NUDGE));
    let inbox = messages(&[mail("m1", "dir", "from the director", 2)]);
    add_row(
        &conn,
        "ses_main",
        2,
        "assistant",
        &step("skein_api_read_messages", done(&inbox)),
    );
    add_row(&conn, "ses_main", 3, "user", &user(&long));
    let question = json!({"status": "completed",
        "input": {"questions": [{"question": "Which way?",
            "options": [{"label": "left"}, {"label": "unpicked"}]}]},
        "metadata": {"answers": [["left"]]}});
    add_row(
        &conn,
        "ses_main",
        4,
        "assistant",
        &step("question", question),
    );
    let declined = json!({"status": "error",
        "input": {"questions": [{"question": "Again?"}]},
        "error": {"message": "dismissed"}});
    add_row(
        &conn,
        "ses_main",
        5,
        "assistant",
        &step("question", declined),
    );
    add_row(&conn, "ses_main", 6, "compaction", "{}");
    add_row(
        &conn,
        "ses_main",
        7,
        "assistant",
        &step("bash", done("bash-words")),
    );
    add_row(&conn, "ses_main", 8, "synthetic", &user("synthetic-words"));
    add_row(&conn, "ses_main", 9, "user", "{broken-secret");
    add_row(&conn, "ses_child", 1, "user", &user("child-words"));
    drop(conn);

    let out = home.out();
    assert!(out.starts_with("WARNING: 1 lines or rows of the session files could not be read.\n"));
    assert!(out.contains("Sessions: OpenCode ses_main\n"));
    let found = entries(&out);
    assert_eq!(
        found
            .iter()
            .map(|(who, _)| who.as_str())
            .collect::<Vec<_>>()[..4],
        [
            "The director (room name-dir)",
            "The user",
            "The user, answering a question",
            "The user, answering a question",
        ]
    );
    assert_eq!(found[0].1, "from the director");
    assert_eq!(found[1].1, long);
    assert_eq!(found[2].1, "Question: Which way?\nAnswer: left");
    assert_eq!(
        found[3].1,
        "Question: Again?\nNot answered. Result:\ndismissed"
    );
    assert!(headers(&out)[4].contains("conversation compacted here"));
    assert_eq!(found.len(), 5);
    for hidden in ["-words", "-secret", "unpicked"] {
        assert!(!out.contains(hidden), "{hidden}");
    }
}

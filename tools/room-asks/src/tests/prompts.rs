//! What the user typed, ran, answered or pressed, and what is never printed.

use super::*;

#[test]
fn queued_prompts_commands_and_images() {
    let home = Home::new();
    let command = |args: &str| {
        prompt(&format!(
            "<command-name>/land</command-name>\n<command-message>land</command-message>\n\
             <command-args>{args}</command-args>"
        ))
    };
    home.session(&[
        json!({"type": "attachment", "attachment": {"type": "queued_command",
            "commandMode": "prompt", "origin": {"kind": "human"}, "source_uuid": "q",
            "prompt": "typed while busy"}}),
        command("only the parser"),
        command(""),
        json!({"type": "user", "message": {"content": [{"type": "image"}]}}),
    ]);

    let out = home.out();
    assert_eq!(
        entries(&out),
        [
            ("The user".to_owned(), "typed while busy".to_owned()),
            (
                "The user, with /land".to_owned(),
                "only the parser".to_owned()
            ),
            ("The user".to_owned(), "(1 image, not shown)".to_owned()),
        ]
    );
}

#[test]
fn question_answers_declined_and_unanswered() {
    let home = Home::new();
    let ask =
        |id: &str, questions: &Value| call(id, "AskUserQuestion", json!({"questions": questions}));
    let questions = json!([
        {"question": "Which colour?", "options": [{"label": "teal"}, {"label": "maroon"}]},
        {"question": "Which size?", "options": [{"label": "huge"}]},
    ]);
    let mut answered = result("a", "User has answered", false);
    answered["toolUseResult"] = json!({"questions": questions,
        "answers": {"Which colour?": "teal"},
        "annotations": {"Which colour?": {"notes": "a dark one"}}});
    home.session(&[
        ask("a", &questions),
        answered,
        ask(
            "b",
            &json!([{"question": "Ship it?", "options": [{"label": "maybe-later"}]}]),
        ),
        result("b", "The user declined to answer.", true),
        ask("c", &json!([{"question": "Never shown?"}])),
        result("c", "<tool_use_error>bad input</tool_use_error>", true),
    ]);

    let out = home.out();
    assert_eq!(
        texts(&out),
        [
            "Question: Which colour?\nAnswer: teal\nNotes: a dark one\n\
             Question: Which size?\nAnswer: (not answered)",
            "Question: Ship it?\nNot answered. Result:\nThe user declined to answer.",
        ]
    );
    for unchosen in ["maroon", "huge", "maybe-later", "Never shown"] {
        assert!(!out.contains(unchosen), "{unchosen}");
    }
}

#[test]
fn a_typed_prompt_starting_with_a_tag_is_printed_and_harness_rows_are_not() {
    let home = Home::new();
    // As the harness records a prompt it names no origin for.
    let bare = |text: &str| json!({"type": "user", "message": {"content": text}});
    let pasted = "<div>a</div> fix this <br>";
    let quoted = "<system-reminder>quoted</system-reminder> why this <br>";
    let peer = "<agent-message from=\"x\">peer-words</agent-message>";
    home.session(&[
        bare(pasted),
        prompt(quoted),
        bare("<bash-stdout>shell-words</bash-stdout><bash-stderr></bash-stderr>"),
        bare("<system-reminder>\nharness-words\n</system-reminder>"),
        bare(peer),
        bare(&format!("Another Claude session sent a message:\n{peer}")),
    ]);

    let out = home.out();
    assert_eq!(texts(&out), [pasted, quoted]);
    assert!(!out.contains("-words"), "{out}");
}

#[test]
fn the_preview_of_a_picked_option_is_printed_whole_under_its_answer() {
    let home = Home::new();
    let questions = json!([
        {"question": "Which layout?", "options": [{"label": "rows"}]},
        {"question": "Which size?", "options": [{"label": "huge"}]},
    ]);
    let preview = format!("+---+\n|   |\n+---+\n{}", "é🦀".repeat(300));
    let mut answered = result("a", "User has answered", false);
    answered["toolUseResult"] = json!({"questions": questions,
        "answers": {"Which layout?": "rows", "Which size?": "huge"},
        "annotations": {"Which layout?": {"preview": preview, "notes": "this one"}}});
    home.session(&[
        call("a", "AskUserQuestion", json!({"questions": questions})),
        answered,
    ]);

    assert_eq!(
        texts(&home.out()),
        [format!(
            "Question: Which layout?\nAnswer: rows\nPreview of the picked option:\n\
             {preview}\nNotes: this one\nQuestion: Which size?\nAnswer: huge"
        )]
    );
}

#[test]
fn a_prompt_sent_by_a_program_is_labelled() {
    let home = Home::new();
    let mut sent = prompt("relayed words");
    sent["promptSource"] = json!("sdk");
    home.session(&[sent]);

    assert_eq!(
        entries(&home.out()),
        [(
            "The user, sent through a program".to_owned(),
            "relayed words".to_owned()
        )]
    );
}

#[test]
fn a_command_with_only_an_image_is_kept() {
    let home = Home::new();
    let command = "<command-name>/land</command-name>\n<command-args></command-args>";
    home.session(&[json!({"type": "user", "message": {"content": [
        {"type": "text", "text": command}, {"type": "image"},
    ]}})]);

    assert_eq!(
        entries(&home.out()),
        [(
            "The user, with /land".to_owned(),
            "(1 image, not shown)".to_owned()
        )]
    );
}

const LAND: &str = "The review is signed off. Land this branch per this repo's conventions.";

#[test]
fn an_edited_button_press_is_counted_not_listed() {
    let home = Home::new();
    let added = "Also tell the lead when it is in.";
    let mut pressed = prompt(&format!("{LAND} {added}"));
    pressed["uuid"] = json!("u1");
    // A forked session repeats the row, uuid and all.
    home.session(&[
        pressed.clone(),
        pressed,
        prompt(&format!("{LAND}\n\n{added}")),
    ]);

    let out = home.out();
    assert!(out.contains("Entries: 0\n"), "{out}");
    assert!(out.contains(&format!(
        "Presses of an edited Skein button, left out: 2\n\
         Text the user added to the button: {added}\n"
    )));
    assert_eq!(out.matches(added).count(), 1);
    assert!(!out.contains("WARNING"), "{out}");
}

#[test]
fn an_unedited_button_press_has_no_header_line() {
    let home = Home::new();
    home.session(&[prompt(LAND)]);

    let out = home.out();
    assert!(out.contains("Entries: 0\n"));
    assert!(!out.contains("edited Skein button"), "{out}");
}

#[test]
fn more_than_a_short_added_line_stays_an_entry() {
    let home = Home::new();
    let lines = format!("{LAND} Also tell the lead.\nThen fix the build.");
    let long = format!("{LAND} {}", "é".repeat(201));
    let quoting = format!("Why does it say \"{LAND}\" before the tests ran?");
    let pictured = json!({"type": "user", "origin": {"kind": "human"}, "message": {"content": [
        {"type": "text", "text": format!("{LAND} See this.")}, {"type": "image"},
    ]}});
    home.session(&[prompt(&lines), prompt(&long), prompt(&quoting), pictured]);

    let out = home.out();
    let with_image = format!("{LAND} See this.\n(1 image, not shown)");
    assert_eq!(texts(&out), [lines, long, quoting, with_image]);
    assert!(!out.contains("edited Skein button"), "{out}");
}

#[test]
fn assistant_text_other_tools_and_subagents_are_never_printed() {
    let home = Home::new();
    let mut side = prompt("sidechain-words");
    side["isSidechain"] = json!(true);
    let mut meta = prompt("meta-words");
    meta["isMeta"] = json!(true);
    let mut rows = vec![prompt("ask"), assistant_text("assistant-words"), side, meta];
    rows.extend(tool("a", "Bash", "bash-words"));
    rows.extend(tool(
        "b",
        "mcp__other__read_messages",
        &messages(&[mail("m1", "dir", "foreign-words", 0)]),
    ));
    home.session(&rows);
    let sub = skein_harness::claude::projects_dir(&home.0)
        .join(encode_cwd(&native(DIR)))
        .join("s1")
        .join("subagents");
    fs::create_dir_all(&sub).unwrap();
    fs::write(
        sub.join("agent-x.jsonl"),
        prompt("subagent-words").to_string(),
    )
    .unwrap();

    let out = home.out();
    assert_eq!(texts(&out), ["ask"]);
    assert!(!out.contains("-words"), "{out}");
}

//! Synthetic transcripts in a temporary home, read and printed by [`run`].

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::*;
use crate::classify::{Cause, Input, Kind, prompt as classify_prompt, topic};
use crate::read::{Excluded, Found, is_test_folder};

/// 2026-01-02T12:00:00Z: the same day in any time zone near enough.
const DAY: &str = "2026-01-02";
const BUTTON: &str = "The review is signed off. Land this branch per this repo's conventions.";
const NUDGE: &str = "You have 1 new message in Skein from Lead. Call read_messages.";
const SECRET: &str = "purple elephant wording";
const FOLDER: &str = "zebra-folder";

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Home {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("room-stops-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(skein_harness::claude::projects_dir(&path)).unwrap();
        Self(path)
    }

    /// A transcript of `agent` in `cwd`: ten assistant rows, then `rows`.
    fn session(&self, id: &str, agent: &str, cwd: &str, rows: &[Value]) {
        let mut all = vec![json!({"type": "agent-setting", "agentSetting": agent})];
        all.extend((0..10).map(|i| assistant(&format!("{id}-a{i}"), json!([]))));
        all.extend(rows.iter().cloned());
        self.raw(id, cwd, &all);
    }

    fn raw(&self, id: &str, cwd: &str, rows: &[Value]) {
        let project = skein_harness::claude::projects_dir(&self.0).join("p");
        fs::create_dir_all(&project).unwrap();
        let lines: Vec<String> = rows
            .iter()
            .map(|row| {
                let mut row = row.clone();
                row["cwd"] = json!(cwd);
                if row.get("timestamp").is_none() {
                    row["timestamp"] = json!(format!("{DAY}T12:00:00Z"));
                }
                row.to_string()
            })
            .collect();
        fs::write(project.join(format!("{id}.jsonl")), lines.join("\n") + "\n").unwrap();
    }

    fn found(&self) -> Found {
        read::read(&self.0, 0, i64::MAX).unwrap()
    }

    fn out(&self, rooms: bool, since: &str, until: Option<&str>) -> String {
        run(&Cli {
            days: None,
            since: Some(since.parse().unwrap()),
            until: until.map(|u| u.parse().unwrap()),
            rooms,
            home: Some(self.0.clone()),
        })
        .unwrap()
    }
}

fn user(uuid: &str, content: Value) -> Value {
    json!({"type": "user", "uuid": uuid, "origin": {"kind": "human"},
           "message": {"content": content}})
}

fn assistant(uuid: &str, content: Value) -> Value {
    json!({"type": "assistant", "uuid": uuid, "message": {"content": content}})
}

fn result(uuid: &str, id: &str, text: &str) -> Value {
    json!({"type": "user", "uuid": uuid, "toolUseResult": text, "message": {"content":
           [{"type": "tool_result", "tool_use_id": id, "content": text, "is_error": true}]}})
}

fn tool_use(id: &str, name: &str, input: Value) -> Value {
    assistant(
        &format!("use-{id}"),
        json!([{"type": "tool_use", "id": id, "name": name, "input": input}]),
    )
}

fn question(text: &str, multi: bool, labels: &[&str]) -> Value {
    let options: Vec<Value> = labels.iter().map(|l| json!({"label": l})).collect();
    json!({"question": text, "header": "Pick", "multiSelect": multi, "options": options})
}

/// The two rows of an answered dialog: `answers` are (question, answer, note).
fn dialog(id: &str, questions: &[Value], answers: &[(&str, &str, &str)]) -> [Value; 2] {
    let mut picked = json!({});
    let mut annotations = json!({});
    for (question, answer, note) in answers {
        picked[*question] = json!(answer);
        if !note.is_empty() {
            annotations[*question] = json!({"notes": note});
        }
    }
    let answer = json!({"type": "user", "uuid": format!("ans-{id}"),
        "toolUseResult": {"questions": questions, "answers": picked, "annotations": annotations},
        "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]}});
    let asked = tool_use(id, "AskUserQuestion", json!({"questions": questions}));
    [asked, answer]
}

#[test]
fn prompt_classes() {
    use Input::{No, Unclassified, Yes};
    let class = |text: &str| classify_prompt(text, None, 0).map(|c| (c.kind, c.input));
    let button_edited = format!("{BUTTON} And tell the lead.");
    let button_long = format!("{BUTTON}\nRename the flag.\nAdd a test.");
    for (text, kind, input) in [
        (BUTTON, Kind::Button, No),
        (&button_edited, Kind::Button, No),
        (
            "Let's continue from our last session",
            Kind::StartAgain,
            Yes,
        ),
        ("where were we", Kind::StartAgain, Yes),
        ("Let’s stop here", Kind::Stop, Yes),
        ("stop for today", Kind::Stop, Yes),
        ("What’s next?", Kind::Next, Yes),
        ("Any update?", Kind::Status, No),
        ("status", Kind::Status, No),
        ("add a progress bar", Kind::FreeText, Unclassified),
        ("stop formatting the file", Kind::FreeText, Unclassified),
        ("progress bar too?", Kind::FreeText, Unclassified),
        ("both", Kind::FreeText, Unclassified),
        ("the second", Kind::FreeText, Unclassified),
        (&button_long, Kind::Button, Unclassified),
        ("Yes, go ahead.", Kind::BareGo, No),
        ("sign-off, merge it", Kind::BareGo, No),
        ("go?", Kind::FreeText, Unclassified),
        ("yes but rename the flag", Kind::FreeText, Unclassified),
        (
            "status of the thing we spoke of earlier today",
            Kind::FreeText,
            Unclassified,
        ),
    ] {
        assert_eq!(class(text), Some((kind, input)), "{text}");
    }
    assert_eq!(classify_prompt("", None, 1).unwrap().kind, Kind::Image);
    for text in ["yes", "status", BUTTON] {
        let class = classify_prompt(text, None, 1).unwrap();
        assert_eq!(class.input, Unclassified, "{text}");
    }
    assert_eq!(class(NUDGE), None);
    let context = "Your context is at 9 tokens, over the limit of 5 set in Skein for Lead.";
    assert_eq!(class(context), None);
    assert_eq!(class("<agent-message from=\"a\">hi</agent-message>"), None);
    assert_eq!(classify_prompt("go", Some("peer"), 0), None);
}

#[test]
fn actions_from_a_transcript() {
    let home = Home::new();
    let rejected = "The user doesn't want to proceed with this tool use.";
    home.session(
        "s1",
        "orchestrator",
        "/w/a",
        &[
            user("u1", json!("go")),
            user("u2", json!(NUDGE)),
            user("u3", json!("<command-name>/clear</command-name>")),
            user("u4", json!([{"type": "image"}])),
            json!({"type": "user", "uuid": "u5",
                   "message": {"content": "[Request interrupted by user for tool use]"}}),
            tool_use("q", "AskUserQuestion", json!({"questions": []})),
            result("u6", "q", rejected),
            result("u7", "q", "<tool_use_error>bad input</tool_use_error>"),
            tool_use("b", "Bash", json!({})),
            result("u8", "b", rejected),
            result("u9", "b", &format!("test failed: {rejected}")),
            json!({"type": "attachment", "uuid": "u10", "attachment": {"type": "queued_command",
                   "commandMode": "prompt", "origin": {"kind": "human"}, "prompt": "and more"}}),
        ],
    );
    let found = home.found();
    let mut kinds: Vec<_> = found.sessions[0]
        .actions
        .iter()
        .map(|a| a.class.kind.label())
        .collect();
    kinds.sort_unstable();
    let expected = [
        Kind::BareGo,
        Kind::Command,
        Kind::Declined,
        Kind::FreeText,
        Kind::Image,
        Kind::Interrupt,
        Kind::Rejected,
    ];
    let mut expected = expected.map(Kind::label);
    expected.sort_unstable();
    assert_eq!(kinds, expected);
}

#[test]
fn recommended_answers() {
    let single = question("One?", false, &["A (Recommended)", "B"]);
    let comma = "Keep, then tidy (recommended)";
    let multi = question("Many?", true, &[comma, "D (recommended)", "E"]);
    let both = format!("D (recommended), {comma}");
    let more = format!("{both}, E");
    let cases: [(&Value, &str, &str, Input); 9] = [
        (&single, "A (Recommended)", "", Input::No),
        (&single, "B", "", Input::Yes),
        (&single, "A (Recommended)", "but later", Input::Yes),
        (&single, "something of my own", "", Input::Yes),
        (&single, "A (Recommended), B", "", Input::Yes),
        (&multi, &both, "", Input::No),
        (&multi, comma, "", Input::Yes),
        (&multi, &more, "", Input::Yes),
        (&multi, "E", "", Input::Yes),
    ];
    for (i, (asked, answer, note, input)) in cases.into_iter().enumerate() {
        let home = Home::new();
        let text = asked["question"].as_str().unwrap();
        let rows = dialog("d", std::slice::from_ref(asked), &[(text, answer, note)]);
        home.session("s1", "orchestrator", "/w/a", &rows);
        let actions = &home.found().sessions[0].actions;
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].class.input, input, "case {i}");
        assert_eq!(
            actions[0].dialog.unwrap().all_recommended,
            input == Input::No
        );
    }
}

#[test]
fn dialog_without_options_and_dialog_with_one_other_answer() {
    let home = Home::new();
    let questions = [
        question("Merge it?", false, &["Yes (recommended)"]),
        question("Name?", false, &["x (recommended)", "y"]),
    ];
    let [asked, answer] = dialog(
        "d",
        &questions,
        &[("Merge it?", "Yes (recommended)", ""), ("Name?", "y", "")],
    );
    let [_, unseen] = dialog(
        "e",
        &questions[..1],
        &[("Merge it?", "Yes (recommended)", "")],
    );
    home.session("s1", "orchestrator", "/w/a", &[asked, answer, unseen]);
    let actions = &home.found().sessions[0].actions;
    assert_eq!(actions[0].class.input, Input::Yes);
    assert_eq!(actions[0].class.cause, Cause::Landing);
    assert_eq!(actions[0].dialog.unwrap().questions, 2);
    assert_eq!(actions[1].class.input, Input::Unclassified);
}

#[test]
fn topics() {
    for (question, labels, cause) in [
        ("Archive it?", vec![], Cause::Rooms),
        ("Remove the old worktree now?", vec![], Cause::Rooms),
        ("Remove it. The worktree stays?", vec![], Cause::Design),
        ("Shall I open a new room for this?", vec![], Cause::Rooms),
        ("Open two review rooms?", vec![], Cause::Rooms),
        (
            "Is the open question about the room size?",
            vec![],
            Cause::Design,
        ),
        ("Which?", vec!["file an issue"], Cause::Defer),
        ("Cut v1.2.3 now?", vec![], Cause::Outward),
        ("Add a tag?", vec![], Cause::Outward),
        ("Use tagged enums?", vec![], Cause::Design),
        ("Open the PR?", vec![], Cause::Landing),
        ("Which prefix?", vec![], Cause::Design),
        ("Put it in the backlog?", vec![], Cause::Defer),
        ("Which?", vec!["backlog"], Cause::Design),
        ("Can you log in first?", vec![], Cause::UserOnly),
        ("May I now install it?", vec![], Cause::UserOnly),
        ("Which shape for the parser?", vec!["enum"], Cause::Design),
    ] {
        assert_eq!(topic(question, None, &labels), cause, "{question}");
    }
    assert_eq!(topic("Which?", Some("Follow-up"), &[]), Cause::Defer);
}

#[test]
fn exclusions() {
    for path in [
        "/w/Scratchpad/x",
        "C:\\Users\\u\\AppData\\Local\\Temp\\x",
        "/tmp/a",
        "/w/e2e-run",
        "/w/build-tmp",
        "/w/.claude-tmp/x",
        "/tmp/proj-wt/room",
    ] {
        assert!(is_test_folder(path), "{path}");
    }
    assert!(!is_test_folder("/w/proj-wt/probe-the-parser"));
    assert!(!is_test_folder("/w/template"));

    let home = Home::new();
    home.session("kept", "orchestrator", "/w/proj-wt/sandbox-rules", &[]);
    home.session("test", "orchestrator", "/w/scratch", &[]);
    let sdk = json!({"type": "system", "entrypoint": "sdk-cli"});
    home.session(
        "program",
        "orchestrator",
        "/w/a",
        std::slice::from_ref(&sdk),
    );
    let cli = json!({"type": "system", "entrypoint": "cli"});
    home.session("mixed", "director-x", "/w/a", &[sdk, cli]);
    home.raw("tiny", "/w/a", &[assistant("t", json!([]))]);
    home.raw(
        "untimed",
        "/w/a",
        &[json!({"type": "mode", "timestamp": null})],
    );
    let found = home.found();
    assert_eq!(found.untimed, 1);
    let mut reasons: Vec<_> = found.sessions.iter().map(|s| s.excluded()).collect();
    reasons.sort_by_key(|r| format!("{r:?}"));
    assert_eq!(
        reasons,
        [
            None,
            None,
            Some(Excluded::Program),
            Some(Excluded::TestFolder),
            Some(Excluded::Tiny),
        ]
    );
}

#[test]
fn a_fork_counts_its_copied_actions_once() {
    let home = Home::new();
    let mut later = user("u2", json!("go"));
    later["timestamp"] = json!(format!("{DAY}T12:30:00Z"));
    let copied = user("u1", json!("go"));
    // The fork's id sorts first, and so does a copy in a test folder.
    home.session("s1", "orchestrator", "/w/a", &[copied.clone(), later]);
    home.session("s2", "orchestrator", "/w/a", std::slice::from_ref(&copied));
    home.session("s0", "orchestrator", "/w/scratch", &[copied]);
    let counts: Vec<usize> = home
        .found()
        .sessions
        .iter()
        .filter(|s| s.excluded().is_none())
        .map(|s| s.actions.len())
        .collect();
    assert_eq!(counts, [1, 1]);
}

#[test]
fn period_bounds() {
    let zone = TimeZone::UTC;
    let now: Zoned = "2026-03-10T15:00:00+00:00[UTC]".parse().unwrap();
    let at = |day: &str| {
        let day: Date = day.parse().unwrap();
        day.to_zoned(zone.clone())
            .unwrap()
            .timestamp()
            .as_millisecond()
    };
    let cli = |args: &[&str]| Cli::try_parse_from([&["room-stops"], args].concat()).unwrap();
    let (lo, hi, _) = period(&cli(&[]), &now).unwrap();
    assert_eq!((lo, hi), (at("2026-02-09"), i64::MAX));
    let range = cli(&["--since", "2026-01-02", "--until", "2026-01-03"]);
    let (lo, hi, _) = period(&range, &now).unwrap();
    assert_eq!((lo, hi), (at("2026-01-02"), at("2026-01-04")));
    assert!(period(&cli(&["--days", "0"]), &now).is_err());
    assert!(Cli::try_parse_from(["room-stops", "--until", "2026-01-01"]).is_err());

    let home = Home::new();
    home.session("s1", "orchestrator", "/w/a", &[]);
    assert!(
        home.out(false, DAY, Some(DAY))
            .contains("Sessions counted: 1\n")
    );
    for out in [
        home.out(false, "2026-01-03", None),
        home.out(false, "2025-12-01", Some("2026-01-01")),
    ] {
        assert!(out.contains("No sessions to report"), "{out}");
    }
}

#[test]
fn report_holds_no_text_and_names_folders_only_with_rooms() {
    let home = Home::new();
    let cwd = format!("/w/proj-wt/{FOLDER}");
    let rows = dialog(
        "d",
        &[question(SECRET, false, &[SECRET])],
        &[(SECRET, SECRET, SECRET)],
    );
    let mut all = vec![user("u1", json!(SECRET)), user("u2", json!(BUTTON))];
    all.extend(rows);
    home.session("s1", "orchestrator", &cwd, &all);
    home.session("s2", "orchestrator", &cwd, &[user("u3", json!("go"))]);
    let plain = home.out(false, DAY, None);
    let rooms = home.out(true, DAY, None);
    for hidden in [SECRET, FOLDER, "proj-wt", "Land this branch"] {
        assert!(!plain.contains(hidden), "{plain}");
    }
    assert!(!plain.contains(home.0.to_str().unwrap()));
    assert!(rooms.contains(FOLDER) && !rooms.contains(SECRET), "{rooms}");
    assert!(
        plain.contains("no action carried input: at least 1 of 2"),
        "{plain}"
    );
    assert!(plain.contains("recommended option: 0 (0%)"), "{plain}");
}

#[test]
fn percentiles_and_a_missing_store() {
    assert_eq!(render::percentile(&[1, 2, 3, 4], 50), "2");
    assert_eq!(render::percentile(&[1, 2, 3, 4], 90), "4");
    assert_eq!(render::percentile(&[], 50), "-");
    let home = Home::new();
    assert!(read::read(&home.0.join("nowhere"), 0, i64::MAX).is_err());
}

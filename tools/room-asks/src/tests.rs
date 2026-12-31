//! End to end: synthetic session stores in a temporary home, read and printed
//! by [`run`].

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use rusqlite::{Connection, params};
use serde_json::{Value, json};
use skein_harness::claude::encode_cwd;
use skein_harness::opencode::db_path;

use super::*;
mod mail;
mod opencode;
mod pages;
mod prompts;
mod sessions;

/// A folder that does not exist, so all its sessions are used.
const DIR: &str = if cfg!(windows) {
    "C:/w/proj"
} else {
    "/w/proj"
};
/// 2026-01-02T10:00:00Z.
const T0: i64 = 1_767_348_000_000;
const NUDGE: &str = "You have 1 new message in Skein from Lead. Call read_messages.";
const MAIL_TOOL: &str = "mcp__plugin_skein_api__read_messages";
const HISTORY_TOOL: &str = "mcp__plugin_skein_api__message_history";
const COMMENT_TOOL: &str = "mcp__plugin_skein_api__list_comments";

fn native(dir: &str) -> String {
    if cfg!(windows) {
        dir.replace('/', "\\")
    } else {
        dir.to_owned()
    }
}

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
        let path = std::env::temp_dir().join(format!("room-asks-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Writes the lines of one transcript into the project folder of `dir`.
    fn lines(&self, dir: &str, id: &str, lines: &[String]) {
        let project = skein_harness::claude::projects_dir(&self.0).join(encode_cwd(&native(dir)));
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join(format!("{id}.jsonl")), lines.join("\n") + "\n").unwrap();
    }

    /// Rows get `dir` as cwd and, unless they have one, a time a second apart.
    fn session_in(&self, dir: &str, id: &str, start_s: usize, rows: &[Value]) {
        let lines: Vec<String> = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let mut row = row.clone();
                row["cwd"] = json!(native(dir));
                let s = start_s + i;
                if row.get("timestamp").is_none() {
                    row["timestamp"] = json!(format!("2026-01-02T10:{:02}:{:02}Z", s / 60, s % 60));
                }
                row.to_string()
            })
            .collect();
        self.lines(dir, id, &lines);
    }

    fn session(&self, rows: &[Value]) {
        self.session_in(DIR, "s1", 0, rows);
    }

    fn opencode(&self) -> Connection {
        let path = db_path(&self.0);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS session_v2 (id text PRIMARY KEY, parent_id text, \
             directory text, agent text, time_created integer, time_updated integer, \
             time_archived integer);
             CREATE TABLE IF NOT EXISTS session_message (id text PRIMARY KEY, session_id text, \
             type text, seq integer, time_created integer, data text);",
        )
        .unwrap();
        conn
    }

    fn try_page(
        &self,
        dir: &str,
        sessions: &[&str],
        page: usize,
        current: Option<&str>,
    ) -> Result<(String, u8)> {
        let cli = Cli {
            dir: Some(dir.to_owned()),
            sessions: sessions.iter().map(|s| (*s).to_owned()).collect(),
            page,
            home: Some(self.0.clone()),
        };
        run(&cli, current)
    }

    /// The first page of [`DIR`], which must succeed.
    fn out(&self) -> String {
        let (out, code) = self.try_page(DIR, &[], 1, None).unwrap();
        assert_eq!(code, 0, "{out}");
        out
    }

    /// Every page of [`DIR`].
    fn pages(&self) -> Vec<String> {
        let mut pages = vec![self.out()];
        while pages.last().unwrap().contains("continue with --page") {
            let (page, code) = self.try_page(DIR, &[], pages.len() + 1, None).unwrap();
            assert_eq!(code, 0);
            pages.push(page);
        }
        pages
    }
}

fn prompt(text: &str) -> Value {
    json!({"type": "user", "origin": {"kind": "human"}, "message": {"content": text}})
}

fn assistant_text(text: &str) -> Value {
    json!({"type": "assistant", "message": {"content": [{"type": "text", "text": text}]}})
}

fn call(id: &str, name: &str, input: Value) -> Value {
    json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "id": id, "name": name, "input": input},
    ]}})
}

fn result(id: &str, text: &str, is_error: bool) -> Value {
    json!({"type": "user", "toolUseResult": "x", "message": {"content": [
        {"type": "tool_result", "tool_use_id": id, "content": text, "is_error": is_error},
    ]}})
}

fn tool(id: &str, name: &str, text: &str) -> [Value; 2] {
    [call(id, name, json!({})), result(id, text, false)]
}

fn mail(id: &str, room: &str, body: &str, at_s: i64) -> Value {
    json!({"id": id, "fromRoomId": room, "fromRoomName": format!("name-{room}"),
        "body": body, "createdMs": T0 + at_s * 1000, "direction": "inbound"})
}

fn messages(mail: &[Value]) -> String {
    json!({"messages": mail}).to_string()
}

fn left_out_warning(count: usize) -> String {
    format!(
        "WARNING: messages from rooms left out because no director could be recognised: \
         {count}; they may include the director's.\n"
    )
}

/// The entry header lines of one page, told apart by the page's own mark.
fn headers(page: &str) -> Vec<&str> {
    let mark = mark_of(page);
    page.lines()
        .filter(|l| {
            l.strip_prefix("=== ")
                .and_then(|r| r.split_once(&format!("[{mark}]")))
                .is_some_and(|(n, _)| n.is_empty() || n.trim_end().contains(" of "))
        })
        .collect()
}

fn mark_of(page: &str) -> &str {
    let rule = page.lines().find(|l| l.starts_with("Only a line")).unwrap();
    rule.split(['[', ']']).nth(1).unwrap()
}

/// What follows the page header, without the page line.
fn body(page: &str) -> String {
    let (_, rest) = page.split_once("\n\n").unwrap();
    let rest = rest.strip_suffix('\n').unwrap();
    let (body, footer) = rest.rsplit_once('\n').unwrap();
    assert!(footer.starts_with("page "), "{footer}");
    if footer.contains("goes on there") {
        body.to_owned()
    } else {
        format!("{body}\n")
    }
}

/// The text of each entry of a one-page output, without its blank line.
fn entries(page: &str) -> Vec<(String, String)> {
    let headers = headers(page);
    let body = body(page);
    let mut rest = body.as_str();
    let mut out: Vec<(String, String)> = Vec::new();
    for (i, header) in headers.iter().enumerate() {
        rest = rest.split_once(&format!("{header}\n")).unwrap().1;
        let text = match headers.get(i + 1) {
            Some(next) => rest.split_once(next).unwrap().0,
            None => rest,
        };
        let who = header.split(" | ").nth(1).unwrap().to_owned();
        out.push((who, text.trim_end_matches('\n').to_owned()));
    }
    out
}

fn texts(page: &str) -> Vec<String> {
    entries(page).into_iter().map(|(_, t)| t).collect()
}

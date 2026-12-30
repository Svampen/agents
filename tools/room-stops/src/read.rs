//! Reads main transcripts through `skein-harness` and keeps, per session, only
//! what the report counts. No message text leaves this module.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde_json::Value;
use skein_harness::claude::prompt::user_prompt_text;
use skein_harness::claude::{self, InputKind, Row, SessionFile};

use crate::classify::{self, Class, Dialog};

/// Sessions with fewer assistant rows are left out.
const MIN_ASSISTANT_ROWS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Task,
    Director,
    Other,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Task => "task room",
            Self::Director => "director",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Excluded {
    TestFolder,
    Program,
    Tiny,
}

#[derive(Debug, Clone)]
pub struct Action {
    /// The row's uuid, which a forked session repeats.
    uuid: Option<String>,
    pub class: Class,
    pub dialog: Option<Dialog>,
}

#[derive(Debug)]
pub struct Session {
    id: String,
    pub start_ms: i64,
    end_ms: i64,
    pub agent: Option<String>,
    /// The first `cwd` of the transcript.
    pub cwd: String,
    assistant_rows: usize,
    sdk_entry: bool,
    other_entry: bool,
    pub actions: Vec<Action>,
}

impl Session {
    pub fn role(&self) -> Role {
        match self.agent.as_deref() {
            Some(a) if a.starts_with("director") => Role::Director,
            Some(a) if a.starts_with("orchestrator") => Role::Task,
            _ => Role::Other,
        }
    }

    pub fn excluded(&self) -> Option<Excluded> {
        if is_test_folder(&self.cwd) {
            Some(Excluded::TestFolder)
        } else if self.sdk_entry && !self.other_entry {
            Some(Excluded::Program)
        } else if self.assistant_rows < MIN_ASSISTANT_ROWS {
            Some(Excluded::Tiny)
        } else {
            None
        }
    }
}

pub fn is_test_folder(cwd: &str) -> bool {
    for segment in cwd.split(['/', '\\']) {
        let s = segment.to_lowercase();
        let marked = [
            "scratchpad",
            "scratch",
            "sandbox",
            "e2e",
            "fixture",
            "probe",
            "claude-tmp",
        ];
        if marked.iter().any(|m| s.contains(m))
            || s == "tmp"
            || s == "temp"
            || s.starts_with("tmp-")
            || s.starts_with("temp-")
            || s.ends_with("-tmp")
        {
            return true;
        }
        // What follows a worktree folder is a room's name, not a place.
        if s.ends_with("-wt") {
            break;
        }
    }
    false
}

#[derive(Debug, Default)]
pub struct Found {
    /// The sessions that started in the period, in start order.
    pub sessions: Vec<Session>,
    pub unreadable: usize,
    pub unparsed_lines: usize,
    /// Transcripts in which no row has a time.
    pub untimed: usize,
}

/// The sessions of `home` that started in `[lo, hi)`, each action counted in
/// the first session that holds it and is not left out.
pub fn read(home: &Path, lo: i64, hi: i64) -> Result<Found> {
    let projects = claude::projects_dir(home);
    let entries = fs::read_dir(&projects).context("cannot read the Claude Code session store")?;
    let mut found = Found::default();
    // `list_sessions` skips what it cannot read, so look first.
    for entry in entries {
        let unread = match entry {
            Ok(e) => e.path().is_dir() && fs::read_dir(e.path()).is_err(),
            Err(_) => true,
        };
        found.unreadable += usize::from(unread);
    }
    let cutoff = UNIX_EPOCH + Duration::from_millis(u64::try_from(lo).unwrap_or(0));
    let files: Vec<SessionFile> = claude::list_sessions(home)
        .into_iter()
        .filter(|f| {
            // A transcript is append-only: an old one holds nothing newer.
            fs::metadata(&f.path)
                .and_then(|m| m.modified())
                .map_or(true, |modified| modified >= cutoff)
        })
        .collect();

    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let parsed: Vec<io::Result<(Option<Session>, usize)>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                        done.push(session(file));
                    }
                    done
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("a reader thread panicked"))
            .collect()
    });

    let mut sessions = Vec::new();
    for result in parsed {
        match result {
            Ok((session, unparsed)) => {
                found.unparsed_lines += unparsed;
                found.untimed += usize::from(session.is_none());
                sessions.extend(session);
            }
            Err(_) => found.unreadable += 1,
        }
    }
    // A fork copies the start time too; the one that ended first is taken to be
    // the original.
    sessions.sort_by(|a, b| (a.start_ms, a.end_ms, &a.id).cmp(&(b.start_ms, b.end_ms, &b.id)));
    let mut seen = HashSet::new();
    for session in sessions.iter_mut().filter(|s| s.excluded().is_none()) {
        session
            .actions
            .retain(|a| a.uuid.as_ref().is_none_or(|id| seen.insert(id.clone())));
    }
    sessions.retain(|s| s.start_ms >= lo && s.start_ms < hi);
    found.sessions = sessions;
    Ok(found)
}

/// One transcript and its number of unparsed lines. No session when no row has
/// a time.
fn session(file: &SessionFile) -> io::Result<(Option<Session>, usize)> {
    let inputs = claude::inputs(&file.path)?;
    let mut start_ms = None;
    let mut session = Session {
        id: file.session_id.clone(),
        start_ms: 0,
        end_ms: 0,
        agent: None,
        cwd: String::new(),
        assistant_rows: 0,
        sdk_entry: false,
        other_entry: false,
        actions: Vec::new(),
    };
    // The questions of each dialog, by tool use id.
    let mut asked: HashMap<String, Vec<Value>> = HashMap::new();
    for line in BufReader::new(fs::File::open(&file.path)?).split(b'\n') {
        let Ok(row) = serde_json::from_slice::<Value>(&line?) else {
            continue; // counted by `inputs`
        };
        if let Some(ms) = claude::timestamp_ms(&row) {
            start_ms.get_or_insert(ms);
            session.end_ms = session.end_ms.max(ms);
        }
        if session.cwd.is_empty()
            && let Some(cwd) = row.get("cwd").and_then(Value::as_str)
        {
            session.cwd = cwd.to_owned();
        }
        match row.get("entrypoint").and_then(Value::as_str) {
            Some("sdk-ts" | "sdk-cli") => session.sdk_entry = true,
            Some(_) => session.other_entry = true,
            None => {}
        }
        match claude::row_from_value(&row) {
            Some(Row::Assistant(a)) => {
                session.assistant_rows += usize::from(!a.is_sidechain);
                remember_questions(&row, &mut asked);
            }
            Some(Row::AgentSetting(name)) if !name.is_empty() => {
                session.agent.get_or_insert(name);
            }
            Some(Row::User(user))
                if user_prompt_text(&row).is_some_and(|t| {
                    matches!(
                        t.trim(),
                        "[Request interrupted by user]"
                            | "[Request interrupted by user for tool use]"
                    )
                }) =>
            {
                session.actions.push(Action {
                    uuid: user.uuid,
                    class: classify::INTERRUPT,
                    dialog: None,
                });
            }
            _ => {}
        }
    }

    for item in inputs.items {
        let (class, dialog) = match item.kind {
            InputKind::Prompt {
                text,
                origin_kind,
                images,
                ..
            } => (
                classify::prompt(&text, origin_kind.as_deref(), images),
                None,
            ),
            InputKind::QueuedPrompt { text, images, .. } => {
                (classify::prompt(&text, None, images), None)
            }
            InputKind::Command { .. } => {
                let class = Class::new(
                    classify::Kind::Command,
                    classify::Cause::Own,
                    classify::Input::Yes,
                );
                (Some(class), None)
            }
            InputKind::QuestionAnswer {
                tool_use_id,
                questions,
                response,
            } => {
                let asked = tool_use_id.and_then(|id| asked.get(&id));
                let (class, dialog) =
                    classify::dialog(&questions, response.as_deref(), asked.map(Vec::as_slice));
                (Some(class), Some(dialog))
            }
            InputKind::ToolResult {
                name,
                text,
                is_error,
                ..
            } => (
                classify::tool_result(name.as_deref(), &text, is_error),
                None,
            ),
            InputKind::Compaction => (None, None),
        };
        if let Some(class) = class {
            session.actions.push(Action {
                uuid: item.uuid,
                class,
                dialog,
            });
        }
    }
    let session = start_ms.map(|start_ms| Session {
        start_ms,
        ..session
    });
    Ok((session, inputs.unparsed_lines))
}

fn remember_questions(row: &Value, asked: &mut HashMap<String, Vec<Value>>) {
    let blocks = row.pointer("/message/content").and_then(Value::as_array);
    for block in blocks.into_iter().flatten() {
        let is = |key: &str, value: &str| block.get(key).and_then(Value::as_str) == Some(value);
        if is("type", "tool_use")
            && is("name", "AskUserQuestion")
            && let Some(id) = block.get("id").and_then(Value::as_str)
            && let Some(questions) = block.pointer("/input/questions").and_then(Value::as_array)
        {
            asked.insert(id.to_owned(), questions.clone());
        }
    }
}

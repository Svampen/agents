//! Finds and reads the sessions of one folder through `skein-harness`.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use skein_harness::claude::{self, InputItem, Row, SessionFile};
use skein_harness::opencode;
use skein_harness::opencode::v2::sessions::root_sessions_for_directory;
use skein_harness::opencode::v2::store::{StoredMessage, session_messages_checked};

use crate::dirs;

/// Longest project folder name Claude Code writes without a hash suffix.
const MAX_ENCODED_LEN: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Harness {
    Claude,
    OpenCode,
}

impl Harness {
    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::OpenCode => "OpenCode",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Content {
    Claude(Vec<InputItem>),
    OpenCode(Vec<StoredMessage>),
}

/// One main session of the folder.
#[derive(Debug, Clone)]
pub struct Session {
    pub harness: Harness,
    pub id: String,
    pub agent: Option<String>,
    pub start_ms: Option<i64>,
    /// Unparsed lines or invalid rows.
    pub unreadable_rows: usize,
    pub content: Content,
}

#[derive(Debug, Default)]
pub struct Found {
    /// In start order.
    pub sessions: Vec<Session>,
    pub warnings: Vec<String>,
    /// When the oldest session that is known but cannot be read was created.
    pub unread_since_ms: Option<i64>,
    /// A session or a store could not be read, and its age is not known.
    pub unread: bool,
}

/// A missing store is normal; one that cannot be read is a warning.
pub fn read(home: &Path, dir: &str) -> Found {
    let mut found = Found::default();
    let spellings = spellings(dir);
    read_claude(home, &spellings, &mut found);
    read_opencode(home, &spellings, &mut found);
    found
        .sessions
        .sort_by(|a, b| (a.start_ms, &a.id).cmp(&(b.start_ms, &b.id)));
    found
}

/// `dir` and, when it differs, how the disk spells it: with links followed
/// and, on Windows, in the stored case. Both name the same folder.
fn spellings(dir: &str) -> Vec<String> {
    let mut spellings = vec![dir.to_owned()];
    if let Ok(real) = fs::canonicalize(dir)
        && let Some(real) = real.to_str()
    {
        let real = if !cfg!(windows) {
            real.to_owned()
        } else if let Some(share) = real.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{share}")
        } else {
            real.trim_start_matches(r"\\?\").to_owned()
        };
        let real = dirs::normalize(&real, cfg!(windows));
        if real != dir {
            spellings.push(real);
        }
    }
    spellings
}

/// Whether `path` names the folder under one of its spellings.
fn is_folder(path: &str, spellings: &[String]) -> bool {
    spellings.iter().any(|s| dirs::same(path, s, cfg!(windows)))
}

/// Whether a project folder under `~/.claude/projects` can hold `dir`.
pub fn project_matches(name: &str, dir: &str, windows: bool) -> bool {
    // Claude Code records the native separator, which only the hash of a long
    // name can tell apart.
    let native = if windows {
        dir.replace('/', "\\")
    } else {
        dir.to_owned()
    };
    let encoded = claude::encode_cwd(&native);
    let fold = |s: &str| {
        if windows {
            s.to_ascii_lowercase()
        } else {
            s.to_owned()
        }
    };
    match encoded.get(..=MAX_ENCODED_LEN) {
        // A long name: match the unhashed part, the cwd check decides.
        Some(prefix) if encoded.len() > MAX_ENCODED_LEN => fold(name).starts_with(&fold(prefix)),
        _ => fold(name) == fold(&encoded),
    }
}

fn unreadable(found: &mut Found, what: &str) {
    found.unread = true;
    let warning = format!("{what} could not be read.");
    if !found.warnings.contains(&warning) {
        found.warnings.push(warning);
    }
}

fn read_claude(home: &Path, spellings: &[String], found: &mut Found) {
    let holds = |name: &str| {
        spellings
            .iter()
            .any(|dir| project_matches(name, dir, cfg!(windows)))
    };
    let projects = claude::projects_dir(home);
    match fs::read_dir(&projects) {
        Ok(entries) => {
            // `list_sessions` skips what it cannot read, so look first.
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if holds(&name) && entry.path().is_dir() && fs::read_dir(entry.path()).is_err() {
                    unreadable(found, "a Claude Code project folder");
                }
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => return,
        Err(_) => return unreadable(found, "the Claude Code session store"),
    }
    let files = claude::list_sessions(home).into_iter().filter(|s| {
        s.project_dir
            .file_name()
            .is_some_and(|n| holds(&n.to_string_lossy()))
    });
    for file in files {
        read_claude_session(&file, spellings, found);
    }
}

fn read_claude_session(file: &SessionFile, spellings: &[String], found: &mut Found) {
    let Ok(inputs) = claude::inputs(&file.path) else {
        return unreadable(found, "a Claude Code session file");
    };
    if inputs.items.is_empty() {
        if !inputs.is_complete() {
            unreadable(found, "a Claude Code session file");
        }
        return;
    }
    // The folder name is lossy; the row's own cwd is not.
    let cwd = inputs.items.iter().find_map(|i| i.cwd.as_deref());
    if cwd.is_some_and(|cwd| !is_folder(cwd, spellings)) {
        return;
    }
    let agent = claude::rows(&file.path).ok().and_then(|mut rows| {
        rows.find_map(|row| match row {
            Row::AgentSetting(name) if !name.is_empty() => Some(name),
            _ => None,
        })
    });
    found.sessions.push(Session {
        harness: Harness::Claude,
        id: file.session_id.clone(),
        agent,
        start_ms: inputs.items.iter().find_map(|i| i.timestamp_ms),
        unreadable_rows: inputs.unparsed_lines,
        content: Content::Claude(inputs.items),
    });
}

fn read_opencode(home: &Path, spellings: &[String], found: &mut Found) {
    let path = opencode::db_path(home);
    match path.try_exists() {
        Ok(true) => {}
        Ok(false) => return,
        Err(_) => return unreadable(found, "the OpenCode database"),
    }
    let Ok(conn) = opencode::open_read_only(&path) else {
        return unreadable(found, "the OpenCode database");
    };
    // The crate matches the stored string exactly, so try every spelling.
    let mut in_v2 = HashSet::new();
    for spelling in spellings {
        let Ok(sessions) = root_sessions_for_directory(&conn, spelling) else {
            return unreadable(found, "the OpenCode database");
        };
        for session in sessions {
            let Ok(read) = session_messages_checked(&conn, &session.id) else {
                unreadable(found, "an OpenCode session");
                continue;
            };
            if read.messages.is_empty() {
                continue; // not in in_v2: v1 may still hold its messages
            }
            in_v2.insert(session.id.clone());
            found.sessions.push(Session {
                harness: Harness::OpenCode,
                id: session.id,
                agent: session.agent,
                start_ms: Some(session.time_created),
                unreadable_rows: read.invalid_ids.len(),
                content: Content::OpenCode(read.messages),
            });
        }
    }
    // All of them: the stored spelling of the folder may differ.
    warn_v1(
        opencode::root_sessions(&conn, None),
        spellings,
        &in_v2,
        found,
    );
}

/// OpenCode v1 sessions of the folder that v2 does not also hold are not
/// read, only counted.
fn warn_v1(
    v1: opencode::Result<Vec<opencode::Session>>,
    spellings: &[String],
    in_v2: &HashSet<String>,
    found: &mut Found,
) {
    let sessions = match v1 {
        Ok(sessions) => sessions,
        // A database without the v1 table has nothing to miss.
        Err(e) if e.to_string().contains("no such table: session") => return,
        Err(_) => return unreadable(found, "the older OpenCode (v1) sessions"),
    };
    let missed: Vec<i64> = sessions
        .iter()
        .filter(|s| !in_v2.contains(&s.id) && is_folder(&s.directory, spellings))
        .map(|s| s.time_created)
        .collect();
    if !missed.is_empty() {
        found.warnings.push(format!(
            "{} older OpenCode (v1) sessions could not be read.",
            missed.len()
        ));
        found.unread_since_ms = missed.into_iter().min();
    }
}

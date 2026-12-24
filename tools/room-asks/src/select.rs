//! Which of a folder's sessions to show.

use anyhow::{Result, bail};

use crate::store::{Harness, Session};

#[derive(Debug)]
pub enum Selection {
    Use(Vec<Session>),
    /// Several sessions and no way to tell which: the caller must pick.
    Choose(Vec<Session>),
}

/// `wanted` are the `--session` ids, `all` is set when the folder's sessions
/// all belong to the same work, `current` is the running Claude Code session.
pub fn choose(
    mut sessions: Vec<Session>,
    wanted: &[String],
    all: bool,
    current: Option<&str>,
) -> Result<Selection> {
    if !wanted.is_empty() {
        for id in wanted {
            if !sessions.iter().any(|s| s.id == *id) {
                bail!("no session {id:?} in this folder");
            }
        }
        sessions.retain(|s| wanted.contains(&s.id));
    } else if !all && sessions.len() > 1 {
        let is_current =
            |s: &Session| s.harness == Harness::Claude && Some(s.id.as_str()) == current;
        if !sessions.iter().any(is_current) {
            return Ok(Selection::Choose(sessions));
        }
        sessions.retain(is_current);
    }
    Ok(Selection::Use(sessions))
}

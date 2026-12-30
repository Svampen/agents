//! `room-asks` prints, word for word, what the sessions of one folder were
//! asked to do. All store reading goes through `skein-harness`; this crate
//! only selects, filters and lays out what it returns. It writes no files,
//! and no message text ever goes into an error.

mod collect;
mod dirs;
mod render;
mod select;
mod skein;
mod store;
#[cfg(test)]
mod tests;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;
use jiff::tz::TimeZone;

use crate::select::Selection;
use room_asks::nudge;

const EXIT_ERROR: u8 = 1;
const EXIT_NOTHING: u8 = 2;
const EXIT_CHOOSE: u8 = 3;

#[derive(Parser)]
#[command(name = "room-asks", version, about)]
struct Cli {
    /// Folder the sessions were started in [default: the current folder]
    #[arg(long)]
    dir: Option<String>,
    /// Use only this session (repeatable)
    #[arg(long = "session", value_name = "ID")]
    sessions: Vec<String>,
    /// Page to print
    #[arg(long, default_value_t = 1)]
    page: usize,
    /// Home folder holding the session stores [default: yours]
    #[arg(long)]
    home: Option<PathBuf>,
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            // Clap would exit 2, which here means "nothing found".
            let _ = error.print();
            return ExitCode::from(if error.use_stderr() { EXIT_ERROR } else { 0 });
        }
    };
    let current = std::env::var("CLAUDE_CODE_SESSION_ID").ok();
    match run(&cli, current.as_deref()) {
        Ok((output, code)) => {
            // A closed pipe is the reader's choice, not a failure.
            let _ = std::io::stdout().write_all(output.as_bytes());
            ExitCode::from(code)
        }
        Err(error) => {
            eprintln!("room-asks: {error:#}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

/// The text for stdout and the exit code. `current` is the running Claude Code
/// session.
fn run(cli: &Cli, current: Option<&str>) -> Result<(String, u8)> {
    let home = match &cli.home {
        Some(home) => home.clone(),
        None => skein_harness::home_dir().context("no home folder; pass --home")?,
    };
    let cwd = std::env::current_dir().context("no current folder")?;
    let dir = dirs::resolve(cli.dir.as_deref(), &cwd, cfg!(windows))?;

    let found = store::read(&home, &dir);
    let mut warnings = found.warnings;
    let linked = dirs::folder_kind(&dir).uses_all_sessions();
    let total = found.sessions.len();
    // An older session that could not be read may be the folder's first.
    let earliest = found
        .sessions
        .first()
        .filter(|_| !found.unread)
        .filter(|s| {
            found
                .unread_since_ms
                .is_none_or(|t| s.start_ms.is_some_and(|start| start <= t))
        })
        .map(|s| (s.harness, s.id.clone()));
    let selection = select::choose(found.sessions, &cli.sessions, linked, current)?;
    let zone = TimeZone::system();

    let sessions = match selection {
        Selection::Use(sessions) => sessions,
        Selection::Choose(candidates) => {
            let out = render::candidates(&dir, &candidates, &warnings, &zone);
            return Ok((out, EXIT_CHOOSE));
        }
    };
    if sessions.is_empty() {
        let code = if warnings.is_empty() {
            EXIT_NOTHING
        } else {
            EXIT_ERROR
        };
        return Ok((render::nothing(&dir, &warnings), code));
    }

    let from_start = linked
        && sessions.iter().any(|s| {
            earliest
                .as_ref()
                .is_some_and(|(h, id)| s.harness == *h && s.id == *id)
        });
    let report = collect::assemble(&sessions, from_start);
    warnings.extend(report.warnings.iter().cloned());
    let left_out = total - sessions.len();
    if left_out > 0 {
        let shown = match sessions.len() {
            1 => "this session is".to_owned(),
            n => format!("these {n} sessions are"),
        };
        warnings.push(format!(
            "only {shown} shown; {left_out} other sessions of this folder were left out."
        ));
    } else if sessions.len() > 1 {
        warnings.push(format!(
            "{} sessions were found; an older one may belong to earlier work.",
            sessions.len()
        ));
    }

    let mark = render::mark(&report.entries, &zone);
    let header = render::header(&dir, &sessions, &report, &warnings, &mark);
    let blocks = render::blocks(&report.entries, &zone, &mark);
    let pages = render::paginate(&header, &blocks);
    let Some(page) = cli.page.checked_sub(1).and_then(|i| pages.get(i)) else {
        bail!("page {} is out of range (1 to {})", cli.page, pages.len());
    };
    Ok((page.clone(), 0))
}

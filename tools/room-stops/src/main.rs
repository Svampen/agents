//! `room-stops` prints how often the user had to act per room, and how much of
//! that carried no new input, for a period. All store reading goes through
//! `skein-harness`. It writes no files.

mod classify;
mod read;
mod render;
#[cfg(test)]
mod tests;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, Zoned};

const DEFAULT_DAYS: u32 = 30;

#[derive(Parser)]
#[command(name = "room-stops", version, about)]
struct Cli {
    /// Sessions started in the last N calendar days [default: 30]
    #[arg(long, conflicts_with = "since")]
    days: Option<u32>,
    /// Sessions started on or after this local day (YYYY-MM-DD)
    #[arg(long)]
    since: Option<Date>,
    /// Last local day of the period, included (with --since)
    #[arg(long, requires = "since")]
    until: Option<Date>,
    /// Add a table of sessions. It prints folder names
    #[arg(long)]
    rooms: bool,
    /// Home folder holding the session store [default: yours]
    #[arg(long)]
    home: Option<PathBuf>,
}

fn main() -> ExitCode {
    match run(&Cli::parse()) {
        Ok(output) => {
            // A closed pipe is the reader's choice, not a failure.
            let _ = std::io::stdout().write_all(output.as_bytes());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("room-stops: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: &Cli) -> Result<String> {
    let home = match &cli.home {
        Some(home) => home.clone(),
        None => skein_harness::home_dir().context("no home folder; pass --home")?,
    };
    let (lo, hi, label) = period(cli, &Zoned::now())?;
    let found = read::read(&home, lo, hi)?;
    Ok(render::report(&label, &found, cli.rooms))
}

/// `[lo, hi)` in epoch milliseconds, in the zone of `now`, and its label.
fn period(cli: &Cli, now: &Zoned) -> Result<(i64, i64, String)> {
    let zone: &TimeZone = now.time_zone();
    let start_of =
        |day: Date| -> Result<i64> { Ok(day.to_zoned(zone.clone())?.timestamp().as_millisecond()) };
    if let Some(since) = cli.since {
        let (hi, label) = match cli.until {
            Some(until) if until < since => bail!("--until is before --since"),
            Some(until) => (start_of(until.tomorrow()?)?, format!("{since} to {until}")),
            None => (i64::MAX, format!("since {since}")),
        };
        return Ok((start_of(since)?, hi, label));
    }
    let days = cli.days.unwrap_or(DEFAULT_DAYS);
    if days == 0 {
        bail!("--days must be at least 1");
    }
    let first = now
        .date()
        .checked_sub(Span::new().try_days(i64::from(days) - 1)?)?;
    let label = format!("last {days} day(s), since {first}");
    Ok((start_of(first)?, i64::MAX, label))
}

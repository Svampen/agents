//! The plain text report. Without `--rooms` it holds counts only: no message
//! text and no name of a project, folder, room or session.

use std::fmt::Write;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::classify::{Cause, Input, Kind};
use crate::read::{Action, Excluded, Found, Role, Session};

const INPUTS: [(Input, &str); 3] = [
    (Input::No, "no input"),
    (Input::Yes, "input"),
    (Input::Unclassified, "unclassified"),
];

const NOTES: &str = "\
Notes
- Free text is not classified (the study labelled it by reading), so the
  no-input share is a lower bound.
- Question topics are keyword rules that agreed with 89 of 100 hand-read
  questions on the set they were tuned on. Design and scope is what no keyword
  matched.
- Every bare go counts as a go for an outward step, whatever it answered.
- A review button with one short added line counts as no input.
- A room is one main session.
- Sign-off clicks in the review pane and `!` commands are not counted.
- Claude Code only.
";

pub fn report(period: &str, found: &Found, rooms: bool) -> String {
    let mut out = String::new();
    let mut kept = Vec::new();
    let mut excluded = Vec::new();
    for session in &found.sessions {
        match session.excluded() {
            Some(reason) => excluded.push(reason),
            None => kept.push(session),
        }
    }
    let _ = writeln!(out, "Period: {period}");
    let _ = writeln!(out, "Sessions counted: {}", thousands(kept.len()));
    for (reason, label) in [
        (Excluded::TestFolder, "test or scratch folder"),
        (Excluded::Program, "started by a program"),
        (Excluded::Tiny, "tiny (under 10 assistant rows)"),
    ] {
        let n = excluded.iter().filter(|r| **r == reason).count();
        let _ = writeln!(out, "Excluded, {label}: {}", thousands(n));
    }
    if found.unreadable > 0 {
        let _ = writeln!(out, "Unreadable files or folders: {}", found.unreadable);
    }
    if found.untimed > 0 {
        let _ = writeln!(
            out,
            "Files without any time, not counted: {}",
            found.untimed
        );
    }
    if found.unparsed_lines > 0 {
        let _ = writeln!(out, "Unparsed lines: {}", found.unparsed_lines);
    }
    if kept.is_empty() {
        let _ = writeln!(out, "\nNo sessions to report in this period.");
        return out;
    }

    let of_role =
        |role| -> Vec<&Session> { kept.iter().filter(|s| s.role() == role).copied().collect() };
    let (task, director, other) = (
        of_role(Role::Task),
        of_role(Role::Director),
        of_role(Role::Other),
    );
    let actions: Vec<&Action> = kept.iter().flat_map(|s| &s.actions).collect();

    let mut rows = Vec::new();
    for (label, group) in [
        ("task rooms", &task),
        ("directors", &director),
        ("other", &other),
        ("all", &kept),
    ] {
        let mut counts: Vec<usize> = group.iter().map(|s| s.actions.len()).collect();
        counts.sort_unstable();
        let total: usize = counts.iter().sum();
        let mean = if counts.is_empty() {
            "-".to_owned()
        } else {
            format!("{:.1}", total as f64 / counts.len() as f64)
        };
        rows.push(vec![
            label.to_owned(),
            thousands(counts.len()),
            thousands(total),
            percentile(&counts, 50),
            percentile(&counts, 90),
            mean,
        ]);
    }
    let head = ["", "rooms", "actions", "median", "p90", "mean"];
    table(&mut out, "Actions per room", &head, &rows);

    let groups: [Vec<&Action>; 3] = [
        actions.clone(),
        director.iter().flat_map(|s| &s.actions).collect(),
        task.iter().flat_map(|s| &s.actions).collect(),
    ];
    let rows: Vec<Vec<String>> = INPUTS
        .iter()
        .map(|&(input, label)| {
            let mut row = vec![label.to_owned()];
            for group in &groups {
                let n = group.iter().filter(|a| a.class.input == input).count();
                row.push(thousands(n));
                row.push(share(n, group.len()));
            }
            row
        })
        .collect();
    let head = ["", "all", "%", "directors", "%", "task rooms", "%"];
    table(&mut out, "Carried input", &head, &rows);
    let silent = task
        .iter()
        .filter(|s| !s.actions.is_empty())
        .filter(|s| s.actions.iter().all(|a| a.class.input == Input::No))
        .count();
    let _ = writeln!(
        out,
        "Task rooms where no action carried input: at least {} of {}",
        thousands(silent),
        thousands(task.len())
    );

    let mut causes: Vec<(Cause, [usize; 3], usize)> = Cause::ALL
        .iter()
        .map(|&cause| {
            let of: Vec<_> = actions.iter().filter(|a| a.class.cause == cause).collect();
            let by = INPUTS.map(|(i, _)| of.iter().filter(|a| a.class.input == i).count());
            (cause, by, of.len())
        })
        .collect();
    causes.sort_by_key(|&(cause, _, n)| (cause == Cause::Unclassified, std::cmp::Reverse(n)));
    let rows: Vec<Vec<String>> = causes
        .iter()
        .map(|&(cause, by, n)| {
            let mut row = vec![cause.label().to_owned()];
            row.extend(by.map(thousands));
            row.push(thousands(n));
            row.push(share(n, actions.len()));
            row
        })
        .collect();
    let head = ["", "no input", "input", "unclassified", "total", "share"];
    table(&mut out, "Cause groups", &head, &rows);

    let mut kinds: Vec<(Kind, usize)> = Kind::ALL
        .iter()
        .map(|&k| (k, actions.iter().filter(|a| a.class.kind == k).count()))
        .collect();
    kinds.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
    let rows: Vec<Vec<String>> = kinds
        .iter()
        .map(|&(k, n)| vec![k.label().to_owned(), thousands(n), share(n, actions.len())])
        .collect();
    table(&mut out, "Kinds of action", &["", "count", "share"], &rows);

    let dialogs: Vec<_> = actions.iter().filter_map(|a| a.dialog).collect();
    let taken = dialogs.iter().filter(|d| d.all_recommended).count();
    let _ = writeln!(out, "\nQuestion dialogs");
    let _ = writeln!(out, "Dialogs: {}", thousands(dialogs.len()));
    let questions = dialogs.iter().map(|d| d.questions).sum();
    let _ = writeln!(out, "Questions: {}", thousands(questions));
    let _ = writeln!(
        out,
        "Dialogs where every answer was the recommended option: {} ({})",
        thousands(taken),
        share(taken, dialogs.len())
    );
    let _ = write!(out, "\n{NOTES}");

    if rooms {
        session_table(&mut out, kept);
    }
    out
}

/// One row per session, busiest first.
fn session_table(out: &mut String, mut sessions: Vec<&Session>) {
    sessions.sort_by_key(|s| (std::cmp::Reverse(s.actions.len()), s.start_ms));
    let zone = TimeZone::system();
    let rows: Vec<Vec<String>> =
        sessions
            .iter()
            .map(|s| {
                let start = Timestamp::from_millisecond(s.start_ms).map_or_else(
                    |_| "?".to_owned(),
                    |t| {
                        t.to_zoned(zone.clone())
                            .strftime("%Y-%m-%d %H:%M")
                            .to_string()
                    },
                );
                let folder = s.cwd.rsplit(['/', '\\']).find(|p| !p.is_empty());
                let mut row = vec![
                    start,
                    s.role().label().to_owned(),
                    // A folder name is data: keep it to one line.
                    folder.unwrap_or("?").replace(char::is_control, "?"),
                    thousands(s.actions.len()),
                ];
                row.extend(INPUTS.map(|(i, _)| {
                    thousands(s.actions.iter().filter(|a| a.class.input == i).count())
                }));
                row
            })
            .collect();
    let head = [
        "start",
        "role",
        "folder",
        "actions",
        "no input",
        "input",
        "unclassified",
    ];
    table(out, "Sessions", &head, &rows);
}

/// Nearest rank over sorted counts.
pub fn percentile(sorted: &[usize], p: usize) -> String {
    let rank = (p * sorted.len()).div_ceil(100);
    rank.checked_sub(1)
        .and_then(|i| sorted.get(i))
        .map_or_else(|| "-".to_owned(), |n| thousands(*n))
}

fn share(n: usize, of: usize) -> String {
    if of == 0 {
        "-".to_owned()
    } else {
        format!("{:.0}%", 100.0 * n as f64 / of as f64)
    }
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Columns of numbers align right; text columns (the first, and any named
/// `role` or `folder`) align left.
fn table(out: &mut String, title: &str, head: &[&str], rows: &[Vec<String>]) {
    let widths: Vec<usize> = (0..head.len())
        .map(|i| {
            let cells = rows.iter().map(|r| r[i].chars().count());
            cells.chain([head[i].len()]).max().unwrap_or(0)
        })
        .collect();
    let _ = writeln!(out, "\n{title}");
    let head_row: Vec<String> = head.iter().map(|h| (*h).to_owned()).collect();
    for row in std::iter::once(&head_row).chain(rows) {
        let mut line = String::new();
        for (i, cell) in row.iter().enumerate() {
            let width = widths[i];
            let gap = if i > 0 { "  " } else { "" };
            let _ = if i == 0 || matches!(head[i], "role" | "folder") {
                write!(line, "{gap}{cell:<width$}")
            } else {
                write!(line, "{gap}{cell:>width$}")
            };
        }
        let _ = writeln!(out, "{}", line.trim_end());
    }
}

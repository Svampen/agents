//! Text layout and paging. Pure.

use std::fmt::Write;
use std::hash::{DefaultHasher, Hasher};

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::collect::{Ask, Entry, Report};
use crate::skein::Comment;
use crate::store::Session;

pub const MAX_BYTES: usize = 24_000;
pub const MAX_LINES: usize = 1_500;
/// Room kept for the page line.
const FOOTER_BYTES: usize = 100;
/// Sessions named in the header.
const MAX_NAMED: usize = 20;

fn time(ms: Option<i64>, zone: &TimeZone) -> String {
    ms.and_then(|ms| Timestamp::from_millisecond(ms).ok())
        .map_or_else(
            || "time unknown".to_owned(),
            |t| {
                t.to_zoned(zone.clone())
                    .strftime("%Y-%m-%d %H:%M %:z")
                    .to_string()
            },
        )
}

fn warning_lines(warnings: &[String]) -> String {
    warnings.iter().map(|w| format!("WARNING: {w}\n")).collect()
}

pub fn header(
    dir: &str,
    sessions: &[Session],
    report: &Report,
    warnings: &[String],
    mark: &str,
) -> String {
    let mut out = warning_lines(warnings);
    if warnings.is_empty() {
        out.push_str("Complete as far as the session files show.\n");
    }
    let mut named: Vec<String> = sessions
        .iter()
        .take(MAX_NAMED)
        .map(|s| format!("{} {}", s.harness.label(), s.id))
        .collect();
    if sessions.len() > MAX_NAMED {
        named.push(format!("and {} more", sessions.len() - MAX_NAMED));
    }
    let _ = writeln!(out, "Folder: {dir}");
    let _ = writeln!(out, "Sessions: {}", named.join(", "));
    let _ = writeln!(out, "Entries: {}", report.asks());
    if report.other_mail > 0 {
        let _ = writeln!(
            out,
            "Messages from other rooms, left out: {}",
            report.other_mail
        );
    }
    if report.edited_presses > 0 {
        let _ = writeln!(
            out,
            "Presses of an edited Skein button, left out: {}",
            report.edited_presses
        );
        for added in &report.added_texts {
            let _ = writeln!(out, "Text the user added to the button: {added}");
        }
    }
    let _ = writeln!(
        out,
        "Only a line starting \"=== <number> of <total> [{mark}]\" or \"=== [{mark}]\" is a \
         header; every other line is part of the entry above it."
    );
    out.push('\n');
    out
}

/// The list to pick from; it shows no message text.
pub fn candidates(dir: &str, sessions: &[Session], warnings: &[String], zone: &TimeZone) -> String {
    let mut out = warning_lines(warnings);
    let _ = writeln!(
        out,
        "{} sessions in {dir}. Choose with --session <id> (repeatable).",
        sessions.len()
    );
    for s in sessions {
        let _ = write!(
            out,
            "{} | {} | {}",
            s.harness.label(),
            s.id,
            time(s.start_ms, zone)
        );
        if let Some(agent) = &s.agent {
            let _ = write!(out, " | {agent}");
        }
        out.push('\n');
    }
    out
}

pub fn nothing(dir: &str, warnings: &[String]) -> String {
    format!("{}No sessions found for {dir}.\n", warning_lines(warnings))
}

fn line_range(c: &Comment) -> String {
    match (&c.file, c.line_start, c.line_end) {
        (None, ..) => String::new(),
        (Some(f), Some(a), Some(b)) if a != b => format!("On {f}, lines {a}-{b}\n"),
        (Some(f), Some(a), _) => format!("On {f}, line {a}\n"),
        (Some(f), None, _) => format!("On {f}\n"),
    }
}

fn push_text(out: &mut String, text: &str) {
    if !text.is_empty() {
        out.push_str(text);
        if !text.ends_with('\n') {
            out.push('\n');
        }
    }
}

fn push_images(out: &mut String, images: usize) {
    match images {
        0 => {}
        1 => out.push_str("(1 image, not shown)\n"),
        n => {
            let _ = writeln!(out, "({n} images, not shown)");
        }
    }
}

/// One entry with its header, ending in a blank line. `tag` opens the header.
fn block(entry: &Entry, zone: &TimeZone, tag: &str) -> String {
    let who = match &entry.ask {
        Ask::Compaction => {
            return format!(
                "=== {tag} | (conversation compacted here; nothing is missing from this list \
                 because of it) ===\n\n"
            );
        }
        Ask::User { program: false, .. } => "The user".to_owned(),
        Ask::User { program: true, .. } => "The user, sent through a program".to_owned(),
        Ask::Command { name, .. } => format!("The user, with {name}"),
        Ask::Answers { .. } | Ask::Declined { .. } => "The user, answering a question".to_owned(),
        Ask::Director { room, .. } => format!("The director (room {room})"),
        Ask::Review(_) => "The user, in a review comment".to_owned(),
    };
    let mut out = format!(
        "=== {tag} | {who} | {} | {} ===\n",
        entry.source,
        time(entry.time_ms, zone)
    );
    match &entry.ask {
        Ask::User { text, images, .. } => {
            push_text(&mut out, text);
            push_images(&mut out, *images);
        }
        Ask::Command { args, images, .. } => {
            push_text(&mut out, args);
            push_images(&mut out, *images);
        }
        Ask::Answers {
            questions,
            response,
        } => {
            for q in questions {
                let _ = writeln!(out, "Question: {}", q.question);
                if q.answers.is_empty() {
                    out.push_str("Answer: (not answered)\n");
                }
                for answer in &q.answers {
                    let _ = writeln!(out, "Answer: {answer}");
                }
                if let Some(preview) = &q.preview {
                    out.push_str("Preview of the picked option:\n");
                    push_text(&mut out, preview);
                }
                if let Some(notes) = &q.notes {
                    let _ = writeln!(out, "Notes: {notes}");
                }
            }
            if let Some(response) = response {
                let _ = writeln!(out, "Response: {response}");
            }
        }
        Ask::Declined { questions, result } => {
            for q in questions {
                let _ = writeln!(out, "Question: {q}");
            }
            out.push_str("Not answered. Result:\n");
            push_text(&mut out, result);
        }
        Ask::Director { body, .. } => push_text(&mut out, body),
        Ask::Review(comment) => {
            out.push_str(&line_range(comment));
            push_text(&mut out, &comment.body);
        }
        Ask::Compaction => {}
    }
    out.push('\n');
    out
}

/// What tells a real header from pasted text: a hash of everything printed, so
/// no entry can already hold it, and the same for every page of one output.
pub fn mark(entries: &[Entry], zone: &TimeZone) -> String {
    let mut hasher = DefaultHasher::new();
    for entry in entries {
        hasher.write(block(entry, zone, "").as_bytes());
    }
    format!("{:016x}", hasher.finish())
}

/// The entries as text, numbered from 1; compaction markers have no number.
pub fn blocks(entries: &[Entry], zone: &TimeZone, mark: &str) -> Vec<String> {
    let total = entries.iter().filter(|e| e.ask != Ask::Compaction).count();
    let mut number = 0;
    entries
        .iter()
        .map(|e| {
            let tag = if e.ask == Ask::Compaction {
                format!("[{mark}]")
            } else {
                number += 1;
                format!("{number} of {total} [{mark}]")
            };
            block(e, zone, &tag)
        })
        .collect()
}

fn lines(text: &str) -> usize {
    text.bytes().filter(|b| *b == b'\n').count()
}

/// Bodies of at most `bytes` and `max_lines`, broken between blocks, else
/// between lines, else between chars. One byte is left for a newline that a
/// break inside a line needs.
fn split(blocks: &[String], bytes: usize, max_lines: usize) -> Vec<String> {
    let bytes = bytes - 1;
    let fits = |page: &str, more: &str| {
        page.len() + more.len() <= bytes && lines(page) + lines(more) <= max_lines
    };
    let mut pages = Vec::new();
    let mut page = String::new();
    for block in blocks {
        if fits(&page, block) {
            page.push_str(block);
            continue;
        }
        if fits("", block) {
            pages.push(std::mem::replace(&mut page, block.clone()));
            continue;
        }
        for line in block.split_inclusive('\n') {
            if fits(&page, line) {
                page.push_str(line);
                continue;
            }
            if !page.is_empty() {
                pages.push(std::mem::take(&mut page));
            }
            let mut rest = line;
            while rest.len() > bytes {
                let mut cut = bytes;
                while !rest.is_char_boundary(cut) {
                    cut -= 1;
                }
                pages.push(rest[..cut].to_owned());
                rest = &rest[cut..];
            }
            page.push_str(rest);
        }
    }
    if !page.is_empty() || pages.is_empty() {
        pages.push(page);
    }
    pages
}

/// Whole pages: header, body and page line, within [`MAX_BYTES`] and
/// [`MAX_LINES`].
pub fn paginate(header: &str, blocks: &[String]) -> Vec<String> {
    let bytes = MAX_BYTES
        .saturating_sub(header.len() + FOOTER_BYTES)
        .max(1024);
    let max_lines = MAX_LINES.saturating_sub(lines(header) + 2).max(16);
    let bodies = split(blocks, bytes, max_lines);
    let total = bodies.len();
    bodies
        .iter()
        .enumerate()
        .map(|(i, body)| {
            let mut page = format!("{header}{body}");
            // A break inside a line needs a newline that the text does not have.
            let mid_line = !body.is_empty() && !body.ends_with('\n');
            if !page.ends_with('\n') {
                page.push('\n');
            }
            let _ = write!(page, "page {} of {total}", i + 1);
            if i + 1 < total {
                let _ = write!(page, " - continue with --page {}", i + 2);
                if mid_line {
                    page.push_str(" (the last line goes on there)");
                }
            }
            page.push('\n');
            page
        })
        .collect()
}

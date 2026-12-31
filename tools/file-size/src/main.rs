//! Fails when a Rust file is over [`LIMIT`] lines, unless it is listed in
//! `tools/file-size/exceptions.txt` and has not grown past its recorded count.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const LIMIT: usize = 1000;
const EXCEPTIONS: &str = "tools/file-size/exceptions.txt";

#[derive(Debug, Default, PartialEq)]
struct Verdict {
    /// Each one fails the check.
    problems: Vec<String>,
    /// Printed, but the check still passes.
    notes: Vec<String>,
}

/// An entry line, `<path> <line count> #<issue>`.
fn parse_entry(line: &str) -> Option<(&str, usize)> {
    let mut fields = line.split_whitespace();
    let (path, count, issue) = (fields.next()?, fields.next()?, fields.next()?);
    let issue = issue.strip_prefix('#')?;
    if fields.next().is_some() || issue.parse::<u64>().is_err() {
        return None;
    }
    Some((path, count.parse().ok()?))
}

/// `sizes` is every Rust file on disk with its line count; `exceptions` is the
/// text of the exceptions list.
fn judge(sizes: &BTreeMap<String, usize>, exceptions: &str) -> Verdict {
    let mut verdict = Verdict::default();
    let mut listed = BTreeSet::new();
    for (index, line) in exceptions.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = format!("{EXCEPTIONS}:{}", index + 1);
        let Some((path, recorded)) = parse_entry(line) else {
            verdict.problems.push(format!(
                "{at}: malformed entry `{line}`, expected `<path> <line count> #<issue>`"
            ));
            continue;
        };
        if !listed.insert(path) {
            verdict
                .problems
                .push(format!("{at}: duplicate entry for {path}"));
            continue;
        }
        match sizes.get(path) {
            None => verdict
                .problems
                .push(format!("{at}: {path} is gone, delete the entry")),
            Some(&lines) if lines <= LIMIT => verdict.problems.push(format!(
                "{at}: {path} is {lines} lines, within the limit of {LIMIT}, delete the entry"
            )),
            Some(&lines) if lines > recorded => verdict.problems.push(format!(
                "{path}: {lines} lines, grew past the {recorded} recorded in {EXCEPTIONS}"
            )),
            Some(&lines) if lines < recorded => verdict.notes.push(format!(
                "{path}: shrank to {lines} lines, lower the {recorded} recorded in {EXCEPTIONS}"
            )),
            Some(_) => {}
        }
    }
    for (path, &lines) in sizes {
        if lines > LIMIT && !listed.contains(path.as_str()) {
            verdict.problems.push(format!(
                "{path}: {lines} lines, over the limit of {LIMIT}, split it by concern"
            ));
        }
    }
    verdict
}

/// Lines in a file; a last line without a newline counts.
fn line_count(bytes: &[u8]) -> usize {
    let newlines = bytes.iter().filter(|&&b| b == b'\n').count();
    newlines + usize::from(bytes.last().is_some_and(|&b| b != b'\n'))
}

fn repo_root() -> Result<PathBuf, String> {
    // CARGO_MANIFEST_DIR is tools/file-size; the repo root is two up.
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or_else(|| "no repo root".to_string())
}

/// Line counts of the tracked and unignored Rust files that exist on disk.
fn rust_file_sizes(root: &Path) -> Result<BTreeMap<String, usize>, String> {
    let output = Command::new("git")
        .args(["ls-files", "-z", "--cached", "--others"])
        .args(["--exclude-standard", "--", "*.rs"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("run git ls-files: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git ls-files failed: {}", stderr.trim()));
    }
    let listing = String::from_utf8(output.stdout).map_err(|e| format!("git ls-files: {e}"))?;
    let mut paths = listing.split_terminator('\0').peekable();
    if paths.peek().is_none() {
        return Err("git ls-files listed no Rust files".to_string());
    }
    let mut sizes = BTreeMap::new();
    for path in paths {
        match fs::read(root.join(path)) {
            Ok(bytes) => {
                sizes.insert(path.to_string(), line_count(&bytes));
            }
            // Deleted in the working tree but still in the index.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("read {path}: {e}")),
        }
    }
    Ok(sizes)
}

fn run() -> Result<bool, String> {
    let root = repo_root()?;
    let sizes = rust_file_sizes(&root)?;
    let exceptions =
        fs::read_to_string(root.join(EXCEPTIONS)).map_err(|e| format!("read {EXCEPTIONS}: {e}"))?;
    let verdict = judge(&sizes, &exceptions);
    for note in &verdict.notes {
        println!("note: {note}");
    }
    for problem in &verdict.problems {
        eprintln!("{problem}");
    }
    let ok = verdict.problems.is_empty();
    if ok {
        println!(
            "file-size: {} Rust files within {LIMIT} lines or their recorded exception",
            sizes.len()
        );
    }
    Ok(ok)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("file-size: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn judged(files: &[(&str, usize)], exceptions: &str) -> Verdict {
        let sizes = files.iter().map(|&(p, n)| (p.to_string(), n)).collect();
        judge(&sizes, exceptions)
    }

    fn only_problem(verdict: Verdict) -> String {
        assert_eq!(verdict.problems.len(), 1, "{verdict:?}");
        verdict.problems[0].clone()
    }

    #[test]
    fn limit_passes_and_one_over_fails() {
        assert_eq!(judged(&[("a.rs", 1000)], ""), Verdict::default());
        let problem = only_problem(judged(&[("a.rs", 1001)], ""));
        assert!(problem.starts_with("a.rs: 1001 lines, over the limit"));
    }

    #[test]
    fn listed_file_at_its_recorded_count_passes() {
        let verdict = judged(&[("a.rs", 1200)], "# header\n\na.rs 1200 #2\n");
        assert_eq!(verdict, Verdict::default());
    }

    #[test]
    fn listed_file_that_grew_fails() {
        let problem = only_problem(judged(&[("a.rs", 1201)], "a.rs 1200 #2"));
        assert!(problem.contains("grew past the 1200"), "{problem}");
    }

    #[test]
    fn listed_file_that_shrank_passes_with_a_note() {
        let verdict = judged(&[("a.rs", 1100)], "a.rs 1200 #2");
        assert!(verdict.problems.is_empty(), "{verdict:?}");
        assert_eq!(verdict.notes.len(), 1);
        assert!(verdict.notes[0].contains("lower the 1200"));
    }

    #[test]
    fn entry_for_a_file_within_the_limit_is_stale() {
        let problem = only_problem(judged(&[("a.rs", 1000)], "a.rs 1200 #2"));
        assert!(problem.ends_with("delete the entry"), "{problem}");
    }

    #[test]
    fn entry_for_a_missing_file_is_stale() {
        let problem = only_problem(judged(&[], "a.rs 1200 #2"));
        assert!(problem.ends_with("a.rs is gone, delete the entry"));
    }

    #[test]
    fn malformed_entries_fail() {
        for line in [
            "a.rs",
            "a.rs 1200",
            "a.rs many #2",
            "a.rs 1200 2",
            "a.rs 1200 #x",
            "a.rs 1200 #2 more",
        ] {
            let problem = only_problem(judged(&[], line));
            assert!(problem.contains(":1: malformed entry"), "{problem}");
        }
    }

    #[test]
    fn duplicate_entry_fails() {
        let verdict = judged(&[("a.rs", 1200)], "a.rs 1200 #2\na.rs 1200 #2");
        let problem = only_problem(verdict);
        assert!(problem.contains(":2: duplicate entry for a.rs"));
    }

    #[test]
    fn counts_a_last_line_without_a_newline() {
        assert_eq!(line_count(b""), 0);
        assert_eq!(line_count(b"a\nb\n"), 2);
        assert_eq!(line_count(b"a\nb"), 2);
    }
}

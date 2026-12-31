//! Tests for `decide`: shared helpers here, the cases by concern.

use super::*;

fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

const CWD: &str = "/home/u/repo";
const WCWD: &str = "C:\\repo";

fn ro(cmd: &str) -> Option<String> {
    decide("readonly", cmd, CWD, None, &env(&[]), "Bash")
}
fn ro_env(cmd: &str, e: &HashMap<String, String>) -> Option<String> {
    decide("readonly", cmd, CWD, None, e, "Bash")
}
fn ro_scratch(cmd: &str, scratch: &str) -> Option<String> {
    decide("readonly", cmd, CWD, Some(scratch), &env(&[]), "Bash")
}
fn git_role(cmd: &str) -> Option<String> {
    decide("git", cmd, CWD, None, &env(&[]), "Bash")
}
fn build(cmd: &str, cwd: &str) -> Option<String> {
    decide("build", cmd, cwd, None, &env(&[]), "Bash")
}

fn tally(cmd: &str) -> Option<String> {
    decide("tally", cmd, CWD, Some("/scratch"), &env(&[]), "Bash")
}
const WSCRATCH: &str = r"C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad";
const WCWD2: &str = r"C:\git\proj";

fn ro_win(cmd: &str) -> Option<String> {
    decide("readonly", cmd, WCWD2, Some(WSCRATCH), &env(&[]), "Bash")
}
fn git_win(cmd: &str) -> Option<String> {
    decide("git", cmd, WCWD2, Some(WSCRATCH), &env(&[]), "Bash")
}
mod build;
mod git;
mod heredoc;
mod hostile;
mod kill;
mod lookups;
mod quoting;
mod readonly;
mod root_search;
mod scratchpad;
mod tally;
mod variables;
mod wrappers;

fn assert_verdicts(tool: &str, cases: &[(&str, &str)]) {
    for &(cmd, expected) in cases {
        let got: String = ["readonly", "git", "build"]
            .iter()
            .map(
                |role| match decide(role, cmd, "C:/repo", None, &env(&[]), tool) {
                    Some(_) => 'D',
                    None => 'A',
                },
            )
            .collect();
        assert_eq!(got, expected, "{tool}: {cmd:?}");
    }
}

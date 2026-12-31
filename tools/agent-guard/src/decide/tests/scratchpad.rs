//! Windows scratchpad paths, backslashes and `..` traversal.

use super::*;

// --- Windows scratchpad false positives, from real denied
// transcripts (paths anonymised to a fake user `u` / session
// `sess123`, no real username). See tools/agent-guard's brief for
// the originals. ---

#[test]
fn readonly_allows_mkdir_scratchpad_via_git_bash_drive_path() {
    // researcher: literal scratchpad path, but in Git-Bash's
    // `/c/...` form instead of `C:\...` — used to be denied even
    // though it's the exact scratchpad directory.
    let cmd =
        r#"mkdir -p "/c/Users/u/AppData/Local/Temp/claude/proj/sess123/scratchpad/hindsight/src""#;
    assert_eq!(ro_win(cmd), None);
}

#[test]
fn readonly_allows_mkdir_scratchpad_via_shell_variable() {
    // researcher: `SCRATCH=...` assigned one line earlier, then
    // used as `"$SCRATCH/..."` — needs both the variable resolved
    // and the Git-Bash drive form recognised.
    let cmd = "SCRATCH=\"/c/Users/u/AppData/Local/Temp/claude/proj/sess123/scratchpad\"\n\
                   mkdir -p \"$SCRATCH/hindsight/src\"";
    assert_eq!(ro_win(cmd), None);
}

#[test]
fn readonly_denies_mkdir_outside_scratchpad_sibling_dir() {
    // Same session's *first* attempt: a path next to (not inside)
    // the scratchpad. This is a real miss, not a false positive —
    // it must stay denied.
    let cmd = r#"mkdir -p "/c/Users/u/AppData/Local/Temp/claude/hindsight""#;
    assert!(ro_win(cmd).is_some());
}

#[test]
fn git_allows_out_file_encoding_after_literal_scratchpad_path() {
    // scribe: `Out-File '<literal path>' -Encoding utf8` — the
    // bare `utf8` value used to be treated as a second path
    // argument and failed the scratchpad check.
    let cmd = r"$body | Out-File 'C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\pr_body.txt' -Encoding utf8";
    assert_eq!(git_win(cmd), None);
}

#[test]
fn git_allows_out_file_encoding_before_literal_scratchpad_path() {
    // scribe: same bug, flag before a double-quoted path — also
    // needs the double-quote backslash fix to keep the path intact.
    let cmd = r#"Out-File -Encoding utf8 "C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\commit_msg.txt""#;
    assert_eq!(git_win(cmd), None);
}

#[test]
fn git_allows_tee_into_double_quoted_scratchpad_path() {
    // scribe: double-quoted literal Windows scratchpad path — used
    // to have its backslashes eaten by the tokenizer, turning it
    // into one run-on word that didn't match the scratchpad root.
    let cmd = r#"gh pr create --fill | tee "C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\pr_create_output.txt""#;
    assert_eq!(git_win(cmd), None);
}

#[test]
fn readonly_allows_git_diff_redirect_double_quoted_scratchpad_path() {
    // reviewer: same backslash-eating bug, on a redirect target.
    let cmd = r#"git diff HEAD -- src/x.json > "C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\x.diff""#;
    assert_eq!(ro_win(cmd), None);
}

#[test]
fn readonly_allows_git_diff_redirect_git_bash_scratchpad_path() {
    // reviewer: unquoted redirect target in Git-Bash `/c/...` form.
    let cmd = "git diff -- a.md b.md > /c/Users/u/AppData/Local/Temp/claude/proj/sess123/scratchpad/diff.txt";
    assert_eq!(ro_win(cmd), None);
}

// --- Unquoted Windows backslash paths (Git Bash drops the
// backslashes, so the file actually created is never the scratchpad
// path the word names) — only for the Bash tool. ---

#[test]
fn readonly_denies_unquoted_backslash_redirect_target() {
    let cmd = r"git diff HEAD -- src/x.json > C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\x.diff";
    assert!(ro_win(cmd).is_some());
}

#[test]
fn git_denies_unquoted_backslash_redirect_target() {
    let cmd = r"git diff HEAD -- src/x.json > C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\x.diff";
    assert!(git_win(cmd).is_some());
}

#[test]
fn build_denies_unquoted_backslash_redirect_target() {
    let cmd = format!("git diff HEAD -- src/x.json > {}\\x.diff", WSCRATCH);
    assert!(decide("build", &cmd, WCWD2, Some(WSCRATCH), &env(&[]), "Bash").is_some());
}

#[test]
fn git_denies_unquoted_backslash_tee_target() {
    let cmd = format!(
        "gh pr create --fill | tee {}\\pr_create_output.txt",
        WSCRATCH
    );
    assert!(git_win(&cmd).is_some());
}

#[test]
fn git_allows_unquoted_backslash_redirect_target_when_tool_is_powershell() {
    // Same word, but PowerShell keeps a bare `\` as-is — this
    // check must only fire for the Bash tool.
    let cmd = r"git diff HEAD -- src/x.json > C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\x.diff";
    assert_eq!(
        decide("git", cmd, WCWD2, Some(WSCRATCH), &env(&[]), "PowerShell"),
        None
    );
}

#[test]
fn git_allows_double_quoted_backslash_redirect_target_still() {
    // Double-quoted: Git Bash keeps the backslashes, so this must
    // stay allowed — regression check alongside the unquoted deny.
    let cmd = r#"gh pr create --fill | tee "C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\pr_create_output.txt""#;
    assert_eq!(git_win(cmd), None);
}

#[test]
fn readonly_allows_forward_slash_redirect_target_still() {
    let cmd = "git diff -- a.md b.md > /c/Users/u/AppData/Local/Temp/claude/proj/sess123/scratchpad/diff.txt";
    assert_eq!(ro_win(cmd), None);
}

#[test]
fn readonly_allows_single_quoted_backslash_redirect_target_still() {
    // Single-quoted: Git Bash keeps every character literal,
    // including the backslashes.
    let cmd = r"gh pr create --fill | tee 'C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\pr_create_output.txt'";
    assert_eq!(git_win(cmd), None);
}

// --- `&>`/`&>>` must be checked like `>`, not skipped as an empty
// "command" behind the background operator (review finding #1) ---

#[test]
fn readonly_denies_ampersand_greater_than_unquoted_backslash() {
    let cmd = r"git diff HEAD -- x.json &> C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\x.diff";
    assert!(ro_win(cmd).is_some());
}

#[test]
fn git_denies_ampersand_double_greater_than_unquoted_backslash() {
    let cmd = r"git diff HEAD -- x.json &>> C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\x.diff";
    assert!(git_win(cmd).is_some());
}

#[test]
fn build_denies_ampersand_greater_than_unquoted_backslash() {
    let cmd = format!("git diff HEAD -- x.json &> {}\\x.diff", WSCRATCH);
    assert!(decide("build", &cmd, WCWD2, Some(WSCRATCH), &env(&[]), "Bash").is_some());
}

#[test]
fn readonly_allows_ampersand_greater_than_quoted_scratchpad_path() {
    let cmd = r#"git diff HEAD -- x.json &> "C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\x.diff""#;
    assert_eq!(ro_win(cmd), None);
}

#[test]
fn readonly_allows_plain_backgrounded_command_still() {
    // `cmd & other` — an ordinary background separator, not `&>` —
    // must still split into two commands and background the first.
    assert_eq!(ro("sleep 5 & echo done"), None);
}

// --- Escaped ordinary characters vs. legitimate POSIX escapes
// (review finding #2): only a `\` Git Bash would actually drop from
// a path is flagged, not every unquoted `\`. ---

#[test]
fn build_allows_escaped_space_in_filename() {
    assert_eq!(build(r"rm my\ file.txt", CWD), None);
}

#[test]
fn build_allows_escaped_space_in_move_args() {
    assert_eq!(build(r"mv a\ b c", CWD), None);
}

#[test]
fn readonly_denies_unquoted_backslash_redirect_still_after_escape_fix() {
    let cmd = r"echo hi > C:\Users\x";
    assert!(ro(cmd).is_some());
}

// --- git role's scratchpad-exclusion list must not also excuse the
// unquoted-backslash check (review finding #3) ---

#[test]
fn git_denies_unquoted_backslash_mkdir_even_though_mkdir_is_excluded() {
    // `mkdir` is excluded from git role's scratchpad-boundary check
    // (it may create dirs anywhere), but an unquoted backslash
    // argument is the same mangled-path problem regardless.
    let cmd = r"mkdir C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\out";
    assert!(git_win(cmd).is_some());
}

// --- Left denied on purpose ---

#[test]
fn git_denies_out_file_nested_powershell_subexpression() {
    // `$($env:TEMP)` is a PowerShell subexpression, not the plain
    // `$env:TEMP` prefix this hook expands; it is correctly left
    // unresolved (and so denied) rather than guessed at.
    let cmd = r#"Out-File -Encoding utf8 "$($env:TEMP)\commit_msg.txt""#;
    assert!(git_win(cmd).is_some());
}

#[test]
fn readonly_denies_sed_inplace_on_source_file() {
    // reviewer: a real correct block from the same corpus — must
    // stay denied.
    assert!(ro(r#"sed -i 's/old/new/' src/main.rs"#).is_some());
}

// --- `..` traversal out of the scratchpad (review bypass #1) ---

#[test]
fn readonly_denies_dot_dot_traversal_out_of_scratchpad() {
    let cmd = r#"Remove-Item -Recurse -Force "C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\..\..\..\important""#;
    assert!(ro_win(cmd).is_some());
}

#[test]
fn readonly_denies_git_bash_dot_dot_traversal_out_of_scratchpad() {
    let cmd = r#"mkdir -p "/c/Users/u/AppData/Local/Temp/claude/proj/sess123/scratchpad/../../x""#;
    assert!(ro_win(cmd).is_some());
}

#[test]
fn readonly_denies_shell_variable_dot_dot_traversal_out_of_scratchpad() {
    let cmd = "SCRATCH=\"/c/Users/u/AppData/Local/Temp/claude/proj/sess123/scratchpad\"\n\
                   mkdir -p \"$SCRATCH/../../x\"";
    assert!(ro_win(cmd).is_some());
}

#[test]
fn readonly_allows_dot_dot_that_stays_inside_scratchpad() {
    // A `..` that never leaves the root must not be denied by
    // accident — only escaping it is the problem.
    let cmd = r#"Remove-Item -Recurse -Force "C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad\a\..\b""#;
    assert_eq!(ro_win(cmd), None);
}

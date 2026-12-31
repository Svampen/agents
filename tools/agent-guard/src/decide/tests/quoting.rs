//! Quoting, escapes, redirects, heredocs and comments, per tool.

use super::*;

// --- Quoting, escapes and redirects, per tool. Each case lists the
// expected verdict for readonly, git and build: `D` deny, `A` allow.
// `git` has no `.git` redirect rule, hence `DAD`. ---

#[test]
fn bash_escapes_do_not_hide_commands() {
    assert_verdicts(
        "Bash",
        &[
            (r"A=\' rm -rf .git", "DDD"),
            (r#"echo \"; rm -rf .git; echo \""#, "DDD"),
            (r"echo it\'s; rm -rf .git", "DDD"),
            (r"A=x\ y rm -rf .git", "DDD"),
            (r"r\m -rf .git", "DDD"),
            (r"\rm -rf .git", "DDD"),
            (r"rm -rf .g\it", "DDD"),
            (r"rm -rf .\/.git", "DDD"),
            ("A=1 \\\nrm -rf .git", "DDD"),
            ("r\\\nm -rf .git", "DDD"),
            (r"echo '\'; rm -rf .git", "DDD"),
            (r#"echo "\\"; rm -rf .git"#, "DDD"),
            (r"echo $(echo \'); rm -rf .git", "DDD"),
            (r"echo $(echo \)); rm -rf .git", "DDD"),
            (r"echo \>& rm -rf .git", "DDD"),
        ],
    );
}

#[test]
fn stray_backticks_do_not_hide_commands() {
    assert_verdicts(
        "Bash",
        &[
            ("echo a # `\necho \"`\"; rm -rf .git", "DDD"),
            ("ls # see `x\ngrep '`' f; rm -rf .git", "DDD"),
            ("cat <<\\EOF\na ` b\nEOF\ngrep \"`\" f; rm -rf .git", "DDD"),
            (r#"echo ${x#`}; echo "`"; rm -rf .git"#, "DDD"),
            (r#"echo "$(echo '"')" '`'; echo "`"; rm -rf .git"#, "DDD"),
        ],
    );
}

#[test]
fn escaped_dollar_and_tilde_are_not_expanded() {
    let e = env(&[("TMP", "/tmp")]);
    assert!(ro_env(r"rm -rf \$TMP/x", &e).is_some());
    assert!(decide("git", r"rm -rf \$TMP/x", CWD, None, &e, "Bash").is_some());
    assert!(ro_env(r"echo x > \$TMP/x", &e).is_some());
}

#[test]
fn bash_ansi_c_quoting_does_not_hide_commands() {
    assert_verdicts(
        "Bash",
        &[
            (r"A=$'\'' rm -rf .git", "DDD"),
            (r"echo $'\''; rm -rf .git; echo $'\''", "DDD"),
            (r"$'rm' -rf .git", "DDD"),
            (r"$'\x72m' -rf .git", "DDD"),
            (r#"$"rm" -rf .git"#, "DDD"),
        ],
    );
}

#[test]
fn powershell_backslash_is_literal_and_backtick_escapes() {
    assert_verdicts(
        "PowerShell",
        &[
            (
                r#"echo "C:\dir\"; Remove-Item -Recurse -Force .git; echo "x""#,
                "DDD",
            ),
            (r#"echo "C:\dir\"; rm -r .git"#, "DDD"),
            (
                "echo `\"; Remove-Item -Recurse -Force .git; echo `\"",
                "DDD",
            ),
            (r"echo C:\; rm -r .git", "DDD"),
            ("echo \"a`\"; rm -r .git\"", "AAA"),
        ],
    );
}

#[test]
fn every_redirect_target_is_checked() {
    assert_verdicts(
        "Bash",
        &[
            ("echo a >| .git/config", "DAD"),
            ("echo a >|.git/config", "DAD"),
            ("echo a 1>| .git/config", "DAD"),
            ("echo a >& .git/config", "DAD"),
            ("echo a >&.git/config", "DAD"),
            ("echo a &> .git/config", "DAD"),
            ("echo a &>> .git/config", "DAD"),
            ("echo a <> .git/config", "DAD"),
            ("echo a >/dev/null>.git/config", "DAD"),
            ("echo a >/dev/null&>.git/config", "DAD"),
            ("echo a 2>&1>.git/config", "DAD"),
            ("echo a >& x", "DAA"),
            ("echo a >&x", "DAA"),
            ("echo a >&1x", "DAA"),
            ("echo a > '&1'", "DAA"),
        ],
    );
    assert_verdicts(
        "PowerShell",
        &[
            ("echo a > .git/config", "DAD"),
            ("echo a >> .git/config", "DAD"),
            ("echo a *> .git/config", "DAD"),
            ("echo a 2>&1>.git/config", "DAD"),
        ],
    );
}

#[test]
fn redirects_do_not_hide_the_command() {
    assert_verdicts(
        "Bash",
        &[
            (">| x rm -rf .git", "DDD"),
            ("env >& x rm -rf .git", "DDD"),
            (">& x rm -rf .git", "DDD"),
            ("&> x rm -rf .git", "DDD"),
            ("<> x rm -rf .git", "DDD"),
            ("< x rm -rf .git", "DDD"),
            ("<& 0 rm -rf .git", "DDD"),
            (">& 2 rm -rf .git", "DDD"),
            ("<<< x rm -rf .git", "DDD"),
            ("{fd}> /dev/null rm -rf .git", "DDD"),
            ("{a[0]}>/dev/null rm -rf .git", "DDD"),
            ("2> /dev/null rm -rf .git", "DDD"),
            ("rm>/dev/null -rf .git", "DDD"),
        ],
    );
}

#[test]
fn harmless_redirects_and_quoting_stay_allowed() {
    assert_verdicts(
        "Bash",
        &[
            ("cargo test 2>&1", "AAA"),
            ("cargo test 2>&1 | tail -5", "AAA"),
            ("(cargo test 2>&1)", "AAA"),
            ("ls >/dev/null 2>&1", "AAA"),
            ("ls &>/dev/null", "AAA"),
            ("ls >&2", "AAA"),
            ("ls >& 2", "AAA"),
            ("ls 3>&1", "AAA"),
            ("ls 2>&-", "AAA"),
            ("ls {fd}>&-", "AAA"),
            ("ls >& /dev/null", "AAA"),
            ("ls >| /dev/null", "AAA"),
            ("env 2>&1 | sort", "AAA"),
            ("env >| /dev/null", "AAA"),
            (r#"grep -n "a\"b" f"#, "AAA"),
            (r"grep it\'s f", "AAA"),
            (r#"echo \"rm -rf .git\""#, "AAA"),
            (r#"grep "it's" f; ls"#, "AAA"),
            (r"echo $'a\'b; rm -rf .git'", "AAA"),
            (r"find . -name \*.rs -exec grep x {} \;", "AAA"),
            (r"grep 'a\|b' f", "AAA"),
            (r"grep a\|b f", "AAA"),
            (r"cat a\ b", "AAA"),
            (r#"cat <<< "rm -rf .git""#, "AAA"),
            ("cat < in.txt", "AAA"),
            ("git log \\\n --oneline", "AAA"),
            (r#"ls "C:\Users\u\x""#, "AAA"),
            (r"ls C:\Users\u\x", "AAA"),
        ],
    );
    assert_verdicts(
        "PowerShell",
        &[
            (r"Get-Content C:\Users\u\x", "AAA"),
            (r#"Get-Content "C:\dir\""#, "AAA"),
            ("ls *>$null", "AAA"),
            ("ls *>&1", "AAA"),
            ("ls 2>&1", "AAA"),
            ("& { ls 2>&1}", "AAA"),
        ],
    );
}

#[test]
fn heredoc_marker_line_is_still_commands() {
    assert_verdicts(
        "Bash",
        &[
            ("cat <<E > .git/config\na\nE", "DAD"),
            ("cat <<E | rm -rf .git\na\nE", "DDD"),
            ("cat <<'E' > src/x.rs\na\nE", "DAA"),
            ("cat <<A <<B; rm -rf .git\n1\nA\n2\nB", "DDD"),
            ("cat << E\nit's\nE\nrm -rf .git", "DDD"),
            ("echo $(cat <<E | rm -rf .git\n)\nE\n)", "DDD"),
            ("echo \"$(cat <<E | rm -rf .git\n)\nE\n)\"", "DDD"),
            ("cat <<\\E\nit's\nE\nrm -rf .git", "DDD"),
            ("cat <<E'O'F\nit's\nEOF\nrm -rf .git", "DDD"),
            ("cat <<a-b.c\nit's\na-b.c\nrm -rf .git", "DDD"),
            ("cat <<-E\n\tit's\n\tE\nrm -rf .git", "DDD"),
            ("cat <<E \"a\nb\"; rm -rf .git\nx\nE", "DDD"),
            ("cat <<E # it's\nit's\nE\nrm -rf .git", "DDD"),
            ("echo $(cat <<E\na\nE\nrm -rf .git\nE\n)", "DDD"),
            ("cat <<'E'\nrm -rf .git\nE", "AAA"),
            ("cat << 'E'\nrm -rf .git\nE", "AAA"),
            ("cat <<E > /dev/null\nit's\nE", "AAA"),
        ],
    );
}

#[test]
fn comments_hide_nothing_and_run_nothing() {
    assert_verdicts(
        "Bash",
        &[
            ("ls # it's\nrm -rf .git", "DDD"),
            ("echo `ls # x`; rm -rf .git", "DDD"),
            ("echo `#`; rm -rf .git", "DDD"),
            ("echo \"`ls # \"`\"; rm -rf .git", "DDD"),
            ("echo \"`echo \" # \"`\"; rm -rf .git", "DDD"),
            ("echo \"$(echo \" # \")\"; rm -rf .git", "DDD"),
            ("echo \"$(ls # )\"\n)\"; rm -rf .git", "DDD"),
            ("echo $(ls # )\nrm -rf .git)", "DDD"),
            ("echo $(x)#; rm -rf .git", "DDD"),
            ("echo ${x:- #}; rm -rf .git", "DDD"),
            ("echo ${x:-( #}; rm -rf .git", "DDD"),
            ("echo a\\ #; rm -rf .git", "DDD"),
            ("echo ''#; rm -rf .git", "DDD"),
            ("echo $((16#ff)); rm -rf .git", "DDD"),
            (
                r#"echo "$(case a in a) echo " # ";; esac)"; rm -rf .git"#,
                "DDD",
            ),
            (r#"cmd /c "echo # & rd /s /q .git""#, "DDD"),
            ("ls # rm -rf .git; it's > x", "AAA"),
            ("echo a#b", "AAA"),
            ("echo $#", "AAA"),
            ("grep '#' f", "AAA"),
            ("# note\nls", "AAA"),
        ],
    );
    assert_verdicts(
        "PowerShell",
        &[
            ("ls # it's\nRemove-Item -Recurse -Force .git", "DDD"),
            ("<# it's #> Remove-Item -Recurse -Force .git", "DDD"),
            ("<# x\nRemove-Item -Recurse -Force .git", "DDD"),
        ],
    );
}

#[test]
fn commit_message_heredocs_stay_allowed() {
    for cmd in [
        "git commit -m \"$(cat <<'EOF'\nfix: it's (done) # 1\nEOF\n)\"",
        "git commit -F - <<'EOF'\nfix: it's\nEOF",
    ] {
        assert!(git_role(cmd).is_none(), "{cmd}");
        assert!(build(cmd, CWD).is_none(), "{cmd}");
    }
}

#[test]
fn comment_and_heredoc_readings_cannot_loosen() {
    assert_verdicts(
        "Bash",
        &[
            ("[[ x =~ (#|x) ]] && rm -rf .git", "DDD"),
            ("[[ x == @(#|x) ]]; rm -rf .git", "DDD"),
            ("[[ x =~ a|#b ]]; rm -rf .git", "DDD"),
            ("echo \\\r#; rm -rf .git", "DDD"),
            ("echo $[1<<a]\nrm -rf .git\na]", "DDD"),
            ("a[1<<2]=3\nrm -rf .git\n2]=3", "DDD"),
            ("cat <<$(a)\nx\n$(a)\nrm -rf .git\n$", "DDD"),
        ],
    );
    let p = "Remove-Item -Recurse -Force .git";
    for cmd in [
        format!("echo \u{201c}a #b\u{201d}; {p}"),
        format!("echo \u{2018}a #b\u{2019}; {p}"),
        format!("echo \u{201c}a <# b\u{201d}; {p} #>"),
        format!("x --% #| {p}"),
    ] {
        assert_verdicts("PowerShell", &[(cmd.as_str(), "DDD")]);
    }
}

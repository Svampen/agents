//! The `tally` allow-list.

use super::*;

#[test]
fn tally_allows_quoted_brackets_echo_and_cut() {
    for c in [
        r#"git diff aaa...bbb | grep -niE "^[+ ].*(foo|bar)""#,
        r#"git diff aaa...bbb | grep -niE "^\+.*(foo|bar)""#,
        r#"git diff aaa...bbb -- docs/x.md | grep -E "k=(0\.|n/a)|foo" | head -n 60"#,
        r#"git diff -U3000 aaa...bbb -- docs/x.md | grep -n -i -E "foo|bar baz" | cut -c1-260"#,
        "git diff | cut -d ' ' -f1 --complement | cut -c1-300 | head -n 110",
        "git diff aaa...bbb -- a; echo ---; git diff --name-status aaa...bbb",
    ] {
        assert_eq!(tally(c), None, "{c}");
    }
}

#[test]
fn tally_denies_around_quoted_brackets_echo_and_cut() {
    for c in [
        r#"git diff a...b | grep -E "$(rm -rf x)""#,
        r#"git diff a...b | grep -E "`rm -rf x`""#,
        "grep -E (a|b) file",
        r#"git diff \"(x)\""#,
        r#"git diff a...b | grep "x" > out.txt"#,
        "echo x > f",
        "echo $(rm x)",
        "cut -c1-5 somefile",
        r#"git diff | cut -d "" somefile"#,
        r#"git diff a...b | grep -E "a" < file"#,
        "git diff a...b | tee out",
    ] {
        assert!(tally(c).is_some(), "{c}");
    }
    let ps = |c: &str| decide("tally", c, WCWD, None, &env(&[]), "PowerShell");
    assert_eq!(ps(r#"git diff | grep -E "(a|b)""#), None);
    for c in ["git diff | grep -E (a|b)", "echo [x] (Remove-Item x)"] {
        assert!(ps(c).is_some(), "{c}");
    }
}

// --- tally: an allow-list ---

#[test]
fn tally_allows_the_listed_commands() {
    for c in [
        "room-asks",
        r#"room-asks.exe --dir "C:/w/x""#,
        r#"~/.claude/agents/bin/room-asks --dir "C:/w/x" --page 2"#,
        r#""/home/u/my dir/room-asks" --dir "C:/Users/Åsa/x""#,
        "git diff -- 'A\u{30a}sa/a.rs'",
        "git rev-parse --sq-quote x",
        "git rev-parse --parseopt",
        // The same commands to the shell, however they are quoted.
        r#""git" diff"#,
        r#"g""it diff"#,
        r#""cd" /w/x; git diff"#,
        "git diff |& head",
        "git diff & git diff",
        "/home/u/.claude/agents/bin/room-asks --dir /w/x 2>&1",
        "git diff",
        "git diff --stat main...HEAD",
        "git --no-pager diff main...HEAD -- src/a.rs",
        "git -P diff --text --no-ext-diff --no-textconv a1b2..HEAD -- '*.rs'",
        "git rev-parse --short HEAD",
        "git merge-base main HEAD",
        "gh issue view 12 --comments",
        "gh issue view 12 -R a/b --json title,body",
        "glab issue view 12",
        "tea issues 12 --comments",
        "tea issue 12",
        "cd /w/x && git diff 2>/dev/null",
        "git diff main...HEAD | head -n 50",
        "git diff | tail -20 | wc -l",
        "git diff | grep -n -A 3 'fn main'",
        "git diff | grep -ie foo -e 'bar'",
        "git diff | grep 'a.*b'",
        r#"git diff | grep "^[+-]""#,
        r"git diff | grep a\*",
        "git diff -G 'x?' -- 'src/[id].rs'",
        "git diff >/dev/null 2>&1",
        "room-asks | head -c 3000",
    ] {
        assert_eq!(tally(c), None, "{c}");
    }
}

#[test]
fn tally_denies_everything_else() {
    for c in [
        "gh issue comment 1 -b x",
        "gh issue close 1",
        "gh api -X POST repos/a/b/issues",
        "gh issue view 1 --web",
        "gh issue view 1 -w",
        "gh issue view 1 -cw",
        "glab issue view 1 --web",
        "tea issues create",
        "tea issues close 1",
        "cat file",
        "ls",
        "git log",
        "git commit -m x",
        "git diff --output=x",
        "git diff --output x",
        "git diff --outp=x",
        "git diff --o=x",
        "git diff -G -- --output=x",
        "git diff --ext-diff",
        "git diff --ext",
        "git diff --textconv",
        "git diff --textc",
        "git diff --no-index a b",
        "git diff --no-ind a b",
        "git diff /etc/passwd /dev/null",
        "git diff ../other/a b",
        "git -c diff.external=x diff",
        "git -C /x diff",
        "git --git-dir=/x diff",
        "git --work-tree /x diff",
        "git --exec-path=/x diff",
        "git --config-env=a=B diff",
        "./git diff",
        "GIT_EXTERNAL_DIFF=x git diff",
        "env GIT_EXTERNAL_DIFF=x git diff",
        "X=1",
        "sudo git diff",
        "xargs git diff",
        "command git diff",
        "git diff > f",
        "git diff > /tmp/f",
        "git diff >> /scratch/f",
        "git diff 2>err",
        "> f",
        "{ git diff; } > f",
        "(git diff) > f",
        "room-asks > f",
        "git diff | tee f",
        "git diff $(touch x)",
        "git diff \"$(touch x)\"",
        "git diff `touch x`",
        "git diff <(touch x)",
        "room-asks <<EOF\n$(touch x)\nEOF",
        "git diff \\\nhead --output=x",
        "git diff x${IFS}--output=y",
        "git diff --{output=x,stat}",
        "git diff --outp* HEAD",
        "git diff -[-]output=x",
        "git diff -G -- *",
        "git diff -- *.rs",
        "git diff HEAD?",
        "git diff | grep *",
        "git diff | grep -e [a]",
        "git diff | head -n*",
        "git diff | wc -?",
        r#"git diff | grep 'a'*"#,
        "git rev-parse *",
        "git merge-base main *",
        "gh issue view *",
        "cd /w/*; git diff",
        "room-asks --dir *",
        "git diff --help",
        "git diff -h",
        "git --no-pager diff --help",
        "git rev-parse --help",
        "git rev-parse -h",
        "git merge-base --help",
        "git merge-base -h main",
        "rm${IFS}-rf${IFS}./room-asks",
        "{rm,x/room-asks}",
        "rm ./room-asks",
        r#"bash -c "touch x""#,
        "eval touch x",
        "git diff; touch x",
        "git diff && rm -rf .git",
        "head file",
        "head -n 5 file",
        "tail -f log",
        "wc -l file",
        "wc --files0-from=x",
        "grep x file",
        "grep -r x",
        "grep -f pats",
        "grep -e x file",
        "grep -- -e file",
        "find / -name x",
    ] {
        let reason = tally(c);
        assert!(reason.is_some(), "{c}");
    }
}

#[test]
fn tally_denies_more_than_one_plain_command() {
    for c in [
        "cd () { touch x; }; cd",
        "room-asks () { touch x; }; room-asks",
        "function cd { touch x; }; cd",
        "function cd () ( touch x ); cd",
        "function cd if true; then touch x; fi; cd",
        "function cd [[ -n x ]]; cd",
        "[[ -n x ]] && touch x",
        "git diff & touch x",
        "git diff |& touch x",
        "! touch x",
        "! git diff",
        "coproc touch x",
        "coproc git diff",
        "time git diff",
        "exec touch x",
        ". ./room-asks",
        "source ./room-asks",
        "alias git=touch; git diff",
        "~+/git diff",
        "git diff ~+/x",
        "/usr/bin/tou?h x/room-asks",
        "/usr/bin/tou* x/room-asks",
        "/usr/bin/[t]ouch x/room-asks",
        r#""tou""ch" x/room-asks"#,
        r"to\uch x/room-asks",
        "%1",
        "git diff -O/etc/passwd",
        "git diff -O order",
        "git diff > nul",
        "git diff > NUL",
        "git diff > $null",
        "git diff > '$null'",
        "git diff > /DEV/NULL",
        "git diff > '/dev/null '",
        "git diff > '&1'",
        r#"git diff > "&1""#,
        r"git diff > \&1",
        "git diff >& f",
        "git diff &> f",
        "git diff >| f",
        "head < /etc/passwd",
        "$HOME/.claude/agents/bin/room-asks",
        "git diff $X",
        "git diff $'--output=x'",
        "git diff\ttouch",
        "git diff\ntouch x",
        "git diff\rtouch x",
        "git diff a\u{a0}--output=x",
        "git diff a\u{3000}x",
        "git diff a\u{200b}x",
        "git diff a\u{feff}x",
        "git diff a\u{3164}x",
        "git diff \u{2014}output=x",
        "git diff \u{201c}x\u{201d}",
    ] {
        assert!(tally(c).is_some(), "{c:?}");
    }
}

#[test]
fn tally_powershell() {
    let ps = |c: &str| decide("tally", c, WCWD, None, &env(&[]), "PowerShell");
    for c in [
        r#"& "C:\Users\u\.claude\agents\bin\room-asks.exe" --dir "C:\w""#,
        "git diff main...HEAD 2>$null",
        "git diff >$NULL; git rev-parse HEAD",
        "git diff > nul 2>&1",
        r#"cd "C:/Users/Åsa/x"; git diff"#,
    ] {
        assert_eq!(ps(c), None, "{c}");
    }
    for c in [
        "git diff | Out-File x",
        "Remove-Item x",
        "git diff > x",
        "git diff (Remove-Item x)",
        "git diff @{a=Remove-Item x}",
        "git diff a,--output=x",
        "git diff \u{2018}a' ; Remove-Item x ; 'b\u{2019}",
        "$env:GIT_EXTERNAL_DIFF='x'; git diff",
        "git diff a\rRemove-Item x",
        "git diff a\nRemove-Item x",
        "git diff a\u{a0}--output=x",
        "git diff a\u{2003}--output=x",
        "git diff a\u{85}--output=x",
        "git diff \u{2013}-output=x",
        "git diff > '$null'",
        "git diff > $null.txt",
        "git diff > $nullx",
        "git diff $null",
        "git diff > /dev/null",
        r#"git diff '" --output=x "'"#,
        r#"git diff "a"" --output=x ""b""#,
        r#"git diff 'a b\' 'c --output=x'"#,
        "git diff --% --output=x",
        "git diff @args",
        "git diff a,/etc/passwd",
        "git diff a, --output=x",
        "& cd () { Remove-Item x }",
        ". ./room-asks",
        "& Remove-Item x",
        "git diff | % Delete",
        "git diff | ? Length",
        "git diff & Remove-Item x",
        "git diff && Remove-Item x",
        r"& .\git diff",
        "& 'C:/x/room-?sks'",
    ] {
        assert!(ps(c).is_some(), "{c:?}");
    }
}

#[test]
fn tally_denial_says_what_is_allowed() {
    let reason = tally("cat file").unwrap();
    assert!(reason.starts_with("agent-guard (tally): `cat file` is not allowed."));
    assert!(reason.contains("Allowed: room-asks") && !reason.contains('\n'));
}

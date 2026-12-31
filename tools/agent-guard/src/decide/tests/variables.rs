//! Variables the command may have changed, and assignment ordering.

use super::*;

// --- variables the command may have changed ---
#[test]
fn changed_variables_are_not_trusted() {
    let e = env(&[("TEMP", "/tmp")]);
    let mut cmds: Vec<String> = [
        "cd /x && export T=1; export TEMP=/home/u/repo;",
        "true && TEMP=/home/u/repo;",
        "for i in 1; do TEMP=/home/u/repo; done;",
        "{ TEMP=/home/u/repo; };",
        "read TEMP;",
        "unset TEMP;",
        "printf -v TEMP /home/u/repo;",
        "TEMP+=/../home;",
    ]
    .map(|c| format!("{c} rm -rf $TEMP/src"))
    .into();
    cmds.push("S=/tmp/a; true && S=/home/u/repo; rm -rf $S/src".into());
    cmds.push("s=/tmp/a; S=/home/u/repo; rm -rf $S/src".into());
    cmds.push("cd /tmp && export D=/home/u; rm -rf $D/src".into());
    for role in ["readonly", "git"] {
        let allowed: Vec<_> = cmds
            .iter()
            .filter(|c| decide(role, c, CWD, None, &e, "Bash").is_none())
            .collect();
        assert!(allowed.is_empty(), "{role}: {allowed:#?}");
    }
    let ps = "$env:Temp = 'C:/repo'; Remove-Item -Recurse $env:TEMP/src";
    assert!(decide("readonly", ps, WCWD, None, &e, "PowerShell").is_some());
    for c in [
        "rm -rf $TEMP/x",
        "S=/tmp/a; mkdir -p $S/x",
        "echo TEMPLATE > $TEMP/x",
    ] {
        assert_eq!(ro_env(c, &e), None, "{c}");
    }
}

#[test]
fn mktemp_results_are_temp() {
    let real =
        r#"MSG="$(mktemp)"; printf '%s' "text" > "$MSG"; git commit -F "$MSG"; rm -f "$MSG""#;
    assert_eq!(git_role(real), None);
    // `readonly` may not commit; the rest of the shape passes.
    assert_eq!(ro(&real.replace("git commit -F", "cat")), None);
    let dir = r#"D="$(mktemp -d)"; echo x > "$D/a"; rm -rf "$D""#;
    assert_eq!((ro(dir), git_role(dir)), (None, None));
    for c in [
        "M=$(mktemp -p /home/u/repo); rm -f $M",
        "M=$(mktemp /home/u/repo/xXXXX); rm -f $M",
        "mktemp(){ echo /home/u/repo/f; }; M=$(mktemp); rm -f $M",
        "TMPDIR=/home/u/repo; M=$(mktemp); echo x > $M; rm -f $M",
        "M=$(mktemp); M=/home/u/repo/f; rm -f $M",
        "true && M=$(mktemp); rm -f $M",
        "M=$(mktemp); rm -rf $M/../repo",
        "D=$(mktemp -d); rm -rf $D/.?/repo",
        "M=`mktemp`; rm -f $M",
        "M=__SUBSH__; rm -f $M; echo $(mktemp)",
        "true &&\nM=$(mktemp); rm -f $M",
    ] {
        assert!(ro(c).is_some() && git_role(c).is_some(), "{c}");
    }
}

#[test]
fn assignment_after_cd_is_not_trusted() {
    for c in [
        "cd /home/u/repo && S=/tmp/claude/s/1/scratchpad; mkdir -p $S/fr && git show HEAD:a.sh > $S/fr/head.sh",
        r#"cd a && cd b && S=/tmp/x; echo hi > "$S/f""#,
        "cd /home/u/repo && S=/tmp/x && mkdir -p $S/a && echo y | tee -a $S/a/f",
        "cd r &&\nS=/tmp/x; mkdir -p $S/a",
        "cd /home/u/repo && S=/tmp/sp; mkdir -p $S/a",
        "cd /home/u/repo && S=/tmp/sp; printf x > $S/a",
        "cd /home/u/repo && S=/tmp/x; rm -rf $S/a",
        "cd /home/u/repo && S=/tmp/x; rm -f $S/f",
        "cd /home/u/repo && S=/tmp/x; sed -i s/a/b/ $S/f",
        "cd /home/u/repo && S=/tmp/x; mv $S/a /home/u/repo/b",
        "cd /home/u/repo && S=/tmp/x; touch $S/f",
        "true && S=/tmp/x; mkdir -p $S/a",
        "cd r || S=/tmp/x; mkdir $S/a",
        "cd r && S=/home/u/repo/x; mkdir -p $S/a",
        "S=/home/u/repo; cd r && S=/tmp/x; mkdir -p $S/a",
        "cd r && S=/tmp/x; cd $S && rm -rf *",
        "cd r &&\nS=/tmp/x; rm -rf $S/a",
        "false ||\nS=/tmp/x; mkdir $S/a",
    ] {
        assert!(ro(c).is_some(), "{c}");
    }
}

#[test]
fn git_init_dot_is_judged_like_git_init() {
    let tmp = std::env::temp_dir().join(format!("agent-guard-test-dot-{}", std::process::id()));
    std::fs::create_dir_all(tmp.join("old/.git")).unwrap();
    std::fs::create_dir_all(tmp.join("new")).unwrap();
    for (sub, denied) in [("old", true), ("new", false)] {
        let dir = tmp.join(sub).to_string_lossy().to_string();
        for c in [
            "git init",
            "git init -q .",
            "env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE git init -q .",
        ] {
            assert_eq!(build(c, &dir).is_some(), denied, "{sub}: {c}");
        }
    }
    std::fs::remove_dir_all(&tmp).ok();
    assert!(git_role("cd /tmp && git -C /home/u/repo init .").is_some());
}

#[test]
fn commands_behind_keywords_are_judged() {
    let e = env(&[]);
    let denied = |role, c: &str, tool| decide(role, c, CWD, None, &e, tool).is_some();
    #[rustfmt::skip]
        let bash = "for a in b; do X; done#if X; then :; fi#if a; then :; elif X; then :; else X; fi#\
            while X; do :; done#until X; do :; done#! X#time { X; }#coproc X#coproc N { X; }#\
            select a in b; do X; done#case $a in b) X ;; esac#case $a in\nb) :\n;;\n(c|d) X;;\nesac#\
            f() { X; }; f#function f { X; }#for f do X; done#if ! { X; }; then :; fi#do if a; then X; fi; done#\
            do env X#then sudo X#do command X#if a; then cd /home/u/repo; X; fi";
    #[rustfmt::skip]
        let ps = "if ($true) { X }#if ($a) { ls } else { X }#foreach ($a in 1) { X }#1..2 | % { X }#\
            1..2 | ForEach-Object { X }#while ($a) { X }#do { X } while ($a)#if (X) { ls }#\
            try { ls } catch { X } finally { ls }#try { ls } finally { X }#switch (1) { 1 { X } }";
    for (tool, shapes) in [("Bash", bash), ("PowerShell", ps)] {
        for shape in shapes.split('#') {
            for (role, x) in [
                ("readonly", "rm -rf .git"),
                ("build", "rm -rf .git"),
                ("git", "git push --force"),
                ("readonly", "git commit -m x"),
            ] {
                let c = shape.trim().replace('X', x);
                assert!(denied(role, &c, tool), "{role}: {c}");
            }
        }
    }
    assert!(denied(
        "readonly",
        "if a; then > /home/u/repo/f; fi",
        "Bash"
    ));
    for c in [
        "for f in a b; do cat $f; done",
        "if git diff --quiet; then echo same; fi",
        "while read -r l; do echo \"$l\"; done < in.txt",
        "for f in a b; do grep -n x \"$f\" | head -3; done",
        "case $x in a) echo a ;; esac",
        "f() { git status; }; f",
        "! git stash list",
    ] {
        assert_eq!(ro(c), None, "{c}");
    }
    assert!(tally("if ls; then ls; fi").is_some() && tally("! ls").is_some());
}

// --- Env-ordering bypasses (review bypass #2) ---

#[test]
fn readonly_denies_recursed_home_expanded_before_later_reassignment() {
    // `bash -c "..."` runs with the shell state as of *this*
    // command's position: `$HOME` inside it must resolve to the
    // real env's HOME, not the value `HOME` is reassigned to one
    // command later. HOME here is a real, non-scratchpad dir, so
    // this must stay denied regardless of the later reassignment.
    let mut e = env(&[]);
    e.insert("HOME".to_string(), r"C:\Users\u".to_string());
    let cmd = format!("bash -c \"rm -rf $HOME/Documents\"; HOME={}", WSCRATCH);
    assert!(decide("readonly", &cmd, WCWD2, Some(WSCRATCH), &e, "Bash").is_some());
}

#[test]
fn readonly_denies_assignment_gated_by_conditional_and() {
    // `false && SCRATCH=...` — the assignment only runs if `false`
    // succeeds, which it never does. It must not be trusted for
    // the unconditional command after the `;`.
    let cmd = format!("false && SCRATCH={}\nmkdir -p \"$SCRATCH/x\"", WSCRATCH);
    assert!(ro_win(&cmd).is_some());
}

#[test]
fn readonly_denies_assignment_immediately_followed_by_conditional() {
    // Conservative choice: even though a plain assignment on the
    // left of `&&` always "succeeds" in real shells (so `rm` here
    // would in fact see `$SCRATCH`), this parser doesn't model
    // exit-status propagation, so an assignment adjacent to `&&`
    // on either side is never trusted — denying a few real
    // scratchpad writes rather than risk trusting an assignment
    // that didn't run.
    let cmd = format!("SCRATCH={} && mkdir -p \"$SCRATCH/x\"", WSCRATCH);
    assert!(ro_win(&cmd).is_some());
}

#[test]
fn readonly_denies_assignment_as_pipeline_stage() {
    // Each pipeline stage runs in its own subshell in most shells;
    // an assignment there never reaches the other stages.
    let cmd = format!("SCRATCH={} | cat\nmkdir -p \"$SCRATCH/x\"", WSCRATCH);
    assert!(ro_win(&cmd).is_some());
}

#[test]
fn readonly_denies_assignment_inside_if_block() {
    // This parser has no `if`/`fi` grammar at all; once a control
    // keyword is seen, local assignments stop being trusted for
    // the rest of the script.
    let cmd = format!(
        "if true; then SCRATCH={}; fi\nmkdir -p \"$SCRATCH/x\"",
        WSCRATCH
    );
    assert!(ro_win(&cmd).is_some());
}

#[test]
fn readonly_denies_assignment_inside_while_loop_on_its_own_line() {
    // Same as above, but with the assignment as its own
    // newline-separated command inside `do ... done` — the kind of
    // shape that would otherwise look exactly like a top-level
    // `NAME=value` sequence to a parser with no loop grammar.
    let cmd = format!(
        "while true\ndo\nSCRATCH={}\nbreak\ndone\nmkdir -p \"$SCRATCH/x\"",
        WSCRATCH
    );
    assert!(ro_win(&cmd).is_some());
}

#[test]
fn readonly_allows_plain_sequence_assignment_still_works() {
    // Regression: the real false-positive this whole mechanism
    // exists for — a plain `;`/newline-separated assignment before
    // its use — must keep working.
    assert_eq!(
        ro_win(&format!("SCRATCH={}\nmkdir -p \"$SCRATCH/x\"", WSCRATCH)),
        None
    );
}

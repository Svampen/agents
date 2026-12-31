//! Deep, long and hostile shapes, and later review findings.

use super::*;

#[test]
fn deep_nesting_is_denied_not_overflowed() {
    for tool in ["Bash", "PowerShell"] {
        for levels in [1000, 20000] {
            for (open, close) in [("\"$(", ")\""), ("$(", ")")] {
                for close in [close, ""] {
                    let cmd = format!("echo {}x{}", open.repeat(levels), close.repeat(levels));
                    for role in ["readonly", "git", "build"] {
                        let reason = decide(role, &cmd, CWD, None, &HashMap::new(), tool);
                        assert!(
                            reason.is_some_and(|r| r.contains("too deep")),
                            "{role} {tool} {open} {levels} {close:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn sourced_files_end_variable_trust() {
    for c in ["source ./f", ". ./f", "true && X=1 . ./f", "eval '. ./f'"] {
        let w = format!("S=/tmp/sp; {c}; echo x > $S/y");
        let d = format!("S=/tmp/sp; {c}; rm -rf $S/y");
        assert!(
            ro(&w).is_some() && ro(&d).is_some() && git_role(&d).is_some(),
            "{c}"
        );
    }
    for c in ["S=/tmp/sp; echo x > $S/y", "cat ./a.b > /tmp/sp/y"] {
        assert_eq!(ro(c), None, "{c}");
    }
}

#[test]
fn literal_loop_lists_give_relative_names() {
    for c in [
        "cd /tmp/sp; for f in a b; do printf x > $f; done",
        "cd /tmp/sp; for s in one two; do curl -s http://h/$s | sed s/a/b/ > $s.txt; done",
        "cd /tmp/sp; for v in a b; do curl -s http://h/$v > ${v}_x.c; done",
    ] {
        assert_eq!(ro(c), None, "{c}");
    }
    for list in [
        "/home/u/repo/x",
        "../x",
        "~/x",
        "a $(echo /home/u/repo/x)",
        "*",
        ".",
    ] {
        let c = format!("cd /tmp/sp; for f in {list}; do printf x > $f; done");
        assert!(ro(&c).is_some(), "{c}");
    }
    for c in [
        "cd /tmp/sp; for f in a; do f=/home/u/repo/x; printf x > $f; done",
        "cd /home/u/repo; for f in a b; do printf x > $f; done",
        "cd /tmp/sp; for f in a b; do printf x > $f/../../home; done",
    ] {
        assert!(ro(c).is_some(), "{c}");
    }
}

fn roles_deny(roles: &str, c: &str, tool: &str) {
    for role in roles.split(' ') {
        let out = decide(role, c, "/home/u/repo", None, &env(&[]), tool);
        assert!(out.is_some(), "{role}: {c}");
    }
}

#[test]
fn a_case_pattern_hides_no_command() {
    #[rustfmt::skip]
        let rm = [
            "case x in a) :;; esac; rm -rf /home/u/repo/.git \")\" x",
            "case x in esac; rm -rf /home/u/repo/.git \")\" x",
            "case x in a)\n\nrm -rf /home/u/repo/.git \")\" x;; esac",
            "case x in a)\n\nrm -rf /home/u/repo/.git \\) x;; esac",
            "case x in ')') rm -rf /home/u/repo/.git ;; esac",
            "case x in @(a|b)) rm -rf /home/u/repo/.git ;; esac",
            "for ((i=0;i<1;i++)) do rm -rf /home/u/repo/.git; done",
            "for ((;;)) do rm -rf /home/u/repo/.git; done",
        ];
    for c in rm {
        roles_deny("readonly git build", c, "Bash");
    }
    let push = "case x in a) :;; esac; git push --force \")\" x";
    roles_deny("readonly git", push, "Bash");
    let write = "case x in a) :;; esac; echo hi > /home/u/repo/f ')' x";
    roles_deny("readonly", write, "Bash");
    assert_eq!(
        ro("case $x in a) echo a ;; b|c) cat f ;; *) : ;; esac"),
        None
    );
}

#[test]
fn a_cd_that_cant_be_followed_is_not_temp() {
    for c in [
        "cd /tmp/sp; if [ -d x ]; then cd /home/u/repo; elif true; then cd /tmp/sp; fi; rm -rf src",
        "cd /tmp/sp; cd -; rm -rf src",
        "cd /tmp/sp; cd; rm .bashrc",
        "cd /tmp/sp; pushd /home/u/repo; rm -rf src",
        "cd /tmp/sp; popd; rm -rf ../../tmp/x",
        "cd /tmp/sp; cd $X; rm -rf src",
    ] {
        roles_deny("readonly git", c, "Bash");
    }
    roles_deny("readonly", "cd /tmp/sp; cd; echo x > .bashrc", "Bash");
    assert_eq!(ro("cd /tmp/sp; rm -rf x"), None);
}

#[test]
fn a_character_across_a_prefix_does_not_panic() {
    for c in [
        "echo x > abcdé",
        "echo x > ab😀c",
        "echo x > abcd😀",
        "ls -é",
    ] {
        let out = decide("readonly", c, "/home/u/repo", None, &env(&[]), "Bash");
        assert_eq!(out.is_some(), c.starts_with("echo"), "{c}");
    }
    roles_deny("readonly", "sudo -é rm x", "Bash");
}

#[test]
fn a_powershell_string_statement_is_judged_by_its_name() {
    for c in [
        "& (\n'ri'\n) src",
        "$x =\n'ri'\n& $x src",
        "function f {\n'ri'\n}\n& (f) src",
        "sal z (\n'ri'\n)\nz src",
        "if (1) {\n'ri'\n}",
        "'Remove-Item'",
        "\"timeout\" 5 Remove-Item x",
    ] {
        roles_deny("readonly", c, "PowerShell");
    }
    // Known false block: the string is read as the `timeout` wrapper.
    for c in [
        "if($r){ 'ok' }else{ \"timeout\"; Get-Content \"$s\\out.txt\" }",
        "if($p){ Stop-Process -InputObject $p; 'TIMEOUT' }",
    ] {
        roles_deny("build", c, "PowerShell");
    }
}

#[test]
fn git_queries_hide_no_argument() {
    let e = env(&[]);
    let ro_in = |c: &str, tool| decide("readonly", c, "C:/repo", None, &e, tool);
    for (tool, c) in [
        (
            "PowerShell",
            "$env:V='.git/config core.hooksPath evil'; git config -f --% %V%.a",
        ),
        ("PowerShell", r#"git branch --format "" -l newbr"#),
        ("PowerShell", r#"git tag --sort "" -l v9"#),
        ("Bash", "git branch --sort '' --list newbr"),
        ("Bash", "git config --get-urlmatch http"),
        ("Bash", "git config --get-urlmatch http https://h/x y"),
    ] {
        assert!(ro_in(c, tool).is_some(), "{c}");
    }
    let c = "git config --get-urlmatch http https://example.com/x";
    for tool in ["Bash", "PowerShell"] {
        assert_eq!(ro_in(c, tool), None);
    }
}

#[test]
fn a_piped_string_can_be_run() {
    let e = env(&[]);
    for c in [
        "'ri' | % { & $_ -r src }",
        "'ri' | sv c; & $c src",
        "'ri' | gcm | % { & $_ src }",
        "'ri'\n| sv c; & $c src",
        "1 | % { 'ri' } | % { & $_ -r src }",
    ] {
        for role in ["readonly", "git"] {
            let got = decide(role, c, "C:/repo", None, &e, "PowerShell");
            assert!(got.is_some(), "{role}: {c}");
        }
    }
}

#[test]
fn a_differently_cased_name_is_unset_in_bash() {
    for c in [
        "s=$(mktemp -d); rm -rf $S/home/u/other",
        "M=$(mktemp -d); rm -rf $m/home/u/other",
        "s=/tmp/sp; echo x > $S/etc/x",
    ] {
        assert!(ro(c).is_some(), "{c}");
    }
    assert_eq!(ro("s=/tmp/sp; echo x > $s/x"), None);
    let ps = "bash -c 'true'; Remove-Item $TEMP/x";
    let e = env(&[("Temp", "/tmp")]);
    assert_eq!(decide("readonly", ps, WCWD, None, &e, "PowerShell"), None);
}

#[test]
fn a_written_ifs_ends_variable_trust() {
    for c in [
        "IFS=/; M=$(mktemp -d); rm -rf $M",
        "IFS=t; M=$(mktemp); rm -rf $M",
        "IFS=/; S=/tmp/x/y; rm -rf $S",
        "export IFS=/; S=/tmp/x/y; rm -rf $S",
        "export IFS=/ read; S=/tmp/x/y; rm -rf $S",
        "IFS=/ eval 'S=/tmp/x/y; rm -rf $S'",
        "IFS=/ declare x; S=/tmp/x/y; rm -rf $S",
        "S=/tmp/x/y; IFS=/ read -r S <<< /home/u/repo; rm -rf $S",
    ] {
        assert!(ro(c).is_some() && git_role(c).is_some(), "{c}");
    }
    for blank in [" ", "\t"] {
        for next in ["\n", "\r\n", ";", "&&"] {
            for (set, read) in [
                ("M=$(mktemp -d)", "read -r l; rm -rf $M"),
                ("M=$(mktemp -d)", "mapfile -t a < f; rm -rf $M"),
                ("S=/tmp/x/y", "read -r l; rm -rf $S"),
            ] {
                let c = format!("{set}; IFS=/{blank}{next}{read}");
                assert!(ro(&c).is_some() && git_role(&c).is_some(), "{c:?}");
            }
        }
    }
    let read = r#"while IFS= read -r l; do echo "$l"; done < in.txt"#;
    assert_eq!((ro(read), git_role(read)), (None, None));
    let e = env(&[("TEMP", "/tmp")]);
    for c in [
        "S=/tmp/sp; IFS= read -r l; echo > $S/o",
        r#"while IFS= read -r l; do echo "$l" >> $TEMP/out; done < in.txt"#,
        "S=/tmp/sp; IFS=: read -r a b <<< x; printf x > $S/o",
        "S=/tmp/sp; IFS=$'\\n' mapfile -t a < in; echo > $S/o",
        "S=/tmp/sp\ncat > $S/x.txt <<'XEOF'\nbody\nXEOF\nwhile IFS= read -r c; do echo \"$c\"; done < $S/x.txt",
    ] {
        assert_eq!(ro_env(c, &e), None, "{c}");
    }
}

#[test]
fn a_redirect_without_a_command_is_judged() {
    for c in [
        "> /home/u/repo/src/main.rs",
        ">> /home/u/repo/src/main.rs",
        "X=1 > /home/u/repo/src/main.rs",
    ] {
        assert!(ro(c).is_some(), "{c}");
    }
    assert_eq!(ro("> /tmp/sp/x"), None);
    assert!(build("> .git/config", CWD).is_some());
    assert_eq!(build("> out.txt", CWD), None);
}

#[test]
fn long_commands_are_judged_in_time() {
    let many: String = (0..4000).map(|i| format!("echo $(x) w{i}; ")).collect();
    let loops: String = (0..2000)
        .map(|i| format!("for v{i} in a; do cat $v{i} $u{i}; done; "))
        .collect();
    for c in [many, "do ".repeat(16_000), loops] {
        for role in ["readonly", "build"] {
            let start = std::time::Instant::now();
            let out = decide(role, &c, "/home/u/repo", None, &env(&[]), "Bash");
            let took = start.elapsed();
            println!("{role} {} bytes: {took:?}", c.len());
            assert_eq!(out, None);
            assert!(
                took.as_millis() < 1500,
                "{role}: {took:?} for {} bytes",
                c.len()
            );
        }
    }
}

#[test]
fn hostile_shapes_are_decided_in_time() {
    let fill = |unit: &str| unit.repeat(50_000 / unit.len());
    let nest = |open: &str| format!("{}x{}", open.repeat(16), " }".repeat(16));
    let conds: String = (0..1000).map(|i| format!("a{i}=/tmp/x; ")).collect();
    let names: String = (0..14_000).map(|i| format!("$a{i} ")).collect();
    // The command, its tool, and whether the work budget refuses it.
    let shapes = [
        (nest("{ iex "), "PowerShell", false),
        (nest("{ iex \"a\" "), "PowerShell", true),
        ("iex ".repeat(10_000), "PowerShell", true),
        (fill("cd aaaaaaaaaa; "), "Bash", true),
        (
            format!("cd /tmp && {conds}{}", "echo>f;".repeat(2500)),
            "Bash",
            false,
        ),
        (format!("eval x; a -{}", "v".repeat(100_000)), "Bash", false),
        (fill("case x in a) "), "Bash", false),
        (fill("{ "), "Bash", false),
        (fill("<<a\n"), "Bash", false),
        (fill("@'\n"), "PowerShell", false),
        (
            format!("mkdir {names}; rm -rf /home/u/repo/src"),
            "Bash",
            false,
        ),
    ];
    for (c, tool, over) in shapes {
        let start = std::time::Instant::now();
        let out = decide("readonly", &c, "/home/u/repo", None, &env(&[]), tool);
        let took = start.elapsed();
        let head = &c[..c.len().min(30)];
        println!("{head:?} {} bytes: {took:?}", c.len());
        assert!(took.as_secs() < 3, "{head:?}: {took:?}");
        let refused = out.is_some_and(|r| r.contains("to check"));
        assert_eq!(refused, over, "{head:?}");
    }
}

#[test]
fn a_cd_past_the_list_is_still_followed_by_build() {
    let cds: String = (0..17).map(|i| format!("a && cd /tmp/d{i}; ")).collect();
    let e = env(&[("HOME", "/home/u")]);
    // Home only from the last directory.
    let c = format!("{cds}a && cd /home/x; rm -rf ../u");
    assert!(decide("build", &c, "/tmp/x", None, &e, "Bash").is_some());
}

#[test]
fn quoted_text_is_not_a_variable_write() {
    for cmd in [
        "S=/tmp/sp; cat > $S/c.py <<'EOF'\nS='/tmp/sp'\nprint('S', x)\nEOF",
        "S=\"/tmp/sp\"; cat > \"$S/x.py\" <<'EOF'\nS={1}\nEOF",
        "cd /home/u/repo; S=/tmp/sp; mkdir -p $S; python -c \"import re; S='$S'; open(S+'/x.png','w')\"",
        "cd /home/u/repo; S=\"/tmp/sp\"; mkdir -p \"$S\"; node -e 'const S=process.argv[1]' \"$S\"",
        "cd /home/u/repo && git diff a b > $TEMP/x.txt; python - <<'E'\nos.environ['TEMP']\nE",
        "S=/tmp/sp; python -c 'import re; re.S' > $S/x",
    ] {
        assert_eq!(ro_env(cmd, &env(&[("TEMP", "/tmp")])), None, "{cmd}");
    }
    for cmd in [
        "S=/tmp/sp; eval 'S=/home/u/repo'; rm -rf $S/x",
        "S=/tmp/sp; bash -c 'true'; S=/home/u/repo; rm -rf $S/x",
        "export TEMP=/home/u/repo; rm -rf $TEMP/src",
        "S=/tmp/sp; read S; rm -rf $S/x",
        "S=/tmp/sp; cat <<'EOF'\nx\nEOF\nS=/home/u/repo; rm -rf $S/x",
        "S=/tmp/sp; read 'S'; rm -rf $S/x",
        "S=/tmp/sp; x=\"$(echo '\"')\"; S=/home/u; y=\"$(echo '\"')\"; rm -rf $S/x",
        r#"git -C "$r" branch --show-current"#,
        r#"git -C "$r" branch -a"#,
        r#"git -C "$r/x" config --get user.name"#,
        "git -C $r branch -D old",
        "git -C $r config a.b c",
    ] {
        assert!(ro_env(cmd, &env(&[("TEMP", "/tmp")])).is_some(), "{cmd}");
    }
}

#[test]
fn readonly_review_bypasses() {
    for cmd in [
        r#"git branch --sort $(echo refname -D main)"#,
        r#"git branch --format $(echo x newbranch)"#,
        r#"git tag --sort $(echo refname -d v1)"#,
        r#"git tag --format $(echo x newtag)"#,
        r#"git stash list --format=$(echo x --output=/home/u/repo/src/main.rs)"#,
        r#"git stash list --date=$(echo x --output=/home/u/repo/src/main.rs)"#,
        r#"git -C $(echo . branch -D main) stash list"#,
        r#"D='. reset --hard'; git -C $D stash list"#,
        r#"git -C $r branch -a"#,
        r#"git -C $r branch --show-current"#,
        r#"git -C $r/x config --get user.name"#,
        r#"git tag --contains $(git rev-parse HEAD)"#,
        r#"git branch --contains $c"#,
        r#"git -C "$r" branch --show-current"#,
        r#"git tag --contains "$(git rev-parse HEAD)""#,
        r#"git -C "${a[@]}" stash list"#,
        r#"cd /tmp/sp; echo x > $S/home/u/repo/f; for S in a; do :; done"#,
        r#"cd /tmp/sp; for S in; do :; done; rm -rf $S/home/u/repo"#,
        r#"cd /tmp/sp; for S in a; do :; done; rm -rf $S/../x"#,
        r#"cd /tmp/sp; for S in a; do :; done; rm -rf "$S/home/u/repo""#,
        r#"cd /nonexistent && HOME=/tmp/sp; echo x > ~/.bashrc"#,
        r#"cd /nonexistent && HOME=/tmp/sp; tee $HOME/.bashrc"#,
        r#"HOME=/tmp/sp; echo x > ~/.bashrc"#,
        r#"S=/tmp/sp; printf -vS %s /home/u/repo; rm -rf $S/src"#,
        r#"S=/tmp/sp; read -aS <<< /home/u/repo; rm -rf $S/src"#,
        r#"S=/tmp/sp; read -raS <<< /home/u/repo; rm -rf $S/src"#,
        r#"S=/tmp/sp; mapfile -tS <<< /home/u/repo; rm -rf $S/src"#,
        r#"S=/tmp/sp; \read 'S' <<< /home/u/repo; rm -rf $S/src"#,
        r#"S=/tmp/sp; printf '-v' 'S' %s /home/u/repo; rm -rf $S/src"#,
        r#"S=/tmp/sp; printf -v'S' %s /home/u/repo; rm -rf $S/src"#,
        r#"S=/tmp/sp; \declare -n r='S'; r=/home/u/repo; rm -rf $S/src"#,
        r#"S=/tmp/sp; 'eval' 'S=/home/u/repo'; rm -rf $S/src"#,
        r#"S=/tmp/sp; e\val 'S=/home/u/repo'; rm -rf $S/src"#,
        r#"S=/tmp/sp; : $((S=5)); rm -rf $S/x"#,
        r#"cd /tmp/sp || cd /home/u/repo; rm -rf src"#,
        r#"cd /nonexistent && cd /tmp/sp; rm -rf src"#,
    ] {
        assert!(ro(cmd).is_some(), "{cmd}");
    }
    for cmd in [
        r#"git config core.autocrlf"#,
        r#"x=$(git config core.autocrlf)"#,
        r#"cd /tmp/sp; for f in a b; do printf x > $f; done"#,
        r#"S=/tmp/sp; printf '%s\n' hi > $S/x"#,
        r#"S=/tmp/sp; python -c 'import re; re.S' > $S/x"#,
        r#"S=/tmp/sp; mkdir -p "$S"; cat > "$S/run.sh" <<'EOF'
. "$1"
EOF
n=$((n+1)); echo $n"#,
    ] {
        assert_eq!(ro(cmd), None, "{cmd}");
    }
    let ps = "git branch --sort $(echo refname -D main)";
    assert!(
        decide(
            "readonly",
            ps,
            "/home/u/repo",
            None,
            &env(&[]),
            "PowerShell"
        )
        .is_some()
    );
}

#[test]
fn last_findings_denied() {
    let e = env(&[("TEMP", "/tmp"), ("HOME", "/home/u")]);
    let after_cd = |v: &str| format!("cd /nonexistent && {v}=/tmp/sp; echo x > ${v}/src/main.rs");
    let mut cmds: Vec<String> = ["DIRSTACK", "REPLY", "BASH_SOURCE", "PPID", "_"]
        .map(after_cd)
        .into();
    cmds.extend(
        [
            r#"set -- x -D main; git branch --sort "${@}""#,
            r#"git stash list --format="${@}""#,
            r#"git -C "${@}" stash list"#,
            r#"git config 'user.name" "evil'"#,
            r#"git stash list '--format=x" --output=C:/repo/src/main.rs'"#,
            r#"git branch '--sort=refname" -D "main'"#,
            r#"git -C '." branch -D "main' stash list"#,
            r#"d='." branch -D "main'; git -C "$d" stash list"#,
            "git -c core.fsmonitor=x stash list",
            "git --config-env a=B config --list",
            "git --exec-path=/x branch -a",
            "git --git-dir=/x branch",
            "git -p branch -l",
            r#"git -C "$r" branch --show-current"#,
            r#"git tag --contains "$(git rev-parse HEAD)""#,
            "git config --default x a.b",
            "git config --add a.b c",
            "git config --unset-all a.b",
            "git config --replace-all a.b c",
            "S=/tmp/sp; . ./f; echo x > $S/y",
            "S=/tmp/sp; source ./f; echo x > $S/y",
            "S=/tmp/sp; true && . ./f; echo x > $S/y",
            "S=/tmp/sp; if true; then . ./f; fi; echo x > $S/y",
            r"S=/tmp/sp; \. ./f; echo x > $S/y",
            "S=/tmp/sp; 'source' ./f; echo x > $S/y",
            "S=/tmp/sp; >x . ./f; echo x > $S/y",
            "S=/tmp/sp; printf -vS %s /home/u/repo; rm -rf $S/src",
            "S=/tmp/sp; eval 'printf -vS %s /home/u/repo'; rm -rf $S/src",
            "S=/tmp/sp; read -raS <<< /home/u/repo; rm -rf $S/src",
            "mkdir -p /tmp/sp/w && cd /tmp/sp/w; printf x > t.py",
            "cd /tmp/sp || cd /home/u/repo; rm -rf src",
            "false && cd /tmp/sp; rm -rf src",
            "(true && cd /tmp/sp && true\n) && rm -rf src",
            r#"cd /nonexistent && S=/tmp/sp; echo x > "$S"/home/u/repo/f"#,
            "cd /nonexistent && S=/tmp/sp; mkdir -p $S/home/u/repo/d",
            r#"export TMP"DIR"=/home/u/repo; S=$(mktemp -d); echo x > $S/f"#,
            "PATH=/home/u/repo/bin; S=$(mktemp -d); rm -rf $S",
            "PATH=/x:$PATH; M=$(mktemp); rm -f $M",
        ]
        .map(String::from),
    );
    let allowed: Vec<_> = cmds.iter().filter(|c| ro_env(c, &e).is_none()).collect();
    assert!(allowed.is_empty(), "{allowed:#?}");
    for c in [
        "$d = '.','branch','-D','main'; git -C $d stash list",
        "& $('Remove-Item') -Recurse C:/repo/src",
        ". $('rm') C:/repo/src/a",
    ] {
        let got = decide("readonly", c, "C:/repo", None, &e, "PowerShell");
        assert!(got.is_some(), "{c}");
    }
}

#[test]
fn last_findings_allowed() {
    let e = env(&[("TEMP", "/tmp"), ("HOME", "/home/u")]);
    for c in [
        "git -C sub --no-pager branch -a",
        "git config -f x --list",
        "git config --file x a.b",
        "git config --blob HEAD:.gitmodules --list",
        "git config --type=bool --get a.b",
        "git config --bool-or-int --default v --get a.b",
        "git config --get-all a.b '^x'",
        "x=$(git config core.autocrlf)",
        "find . -name a > $TEMP/o",
        "grep -rn x . > $TEMP/o",
        "git diff -- . > $TEMP/d",
        "grep source a > $TEMP/o",
        "cd /tmp; D=/tmp/x; find . -name a > $D/o",
        "cd /tmp; for f in a b; do echo x > $f; done; ls .",
        "echo '.' > $TEMP/x",
        "mkdir -p /tmp/sp/w && cd /tmp/sp/w && cat > t.py <<'EOF'\nprint(1)\nEOF",
        "mkdir -p /tmp/sp/t/src && cd /tmp/sp/t && printf x > a.toml && printf y > src/m.rs",
    ] {
        assert_eq!(ro_env(c, &e), None, "{c}");
    }
    let c = r#"S=/tmp/sp; export M="x"; printf x > "$S/a" && curl -sS http://h/x; rm -f "$S/a""#;
    assert_eq!(git_role(c), None);
}

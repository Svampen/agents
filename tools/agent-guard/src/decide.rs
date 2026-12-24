//! Per-role rules: which shell commands are state-changing enough to
//! deny outright. `decide` is the single pure entry point; everything
//! else is private plumbing built on `shell::parse` and `paths`.

use std::collections::HashMap;

use crate::paths;
use crate::shell::{self, Dialect, SimpleCommand};

/// Decide whether `command` should be denied for `role`. `None` means
/// allow (including for unrecognised roles — the caller allows by
/// default on those too). `tool_name` is the hook's `tool_name`
/// (`"Bash"` or `"PowerShell"`); it picks the quoting rules the command
/// is read with (`shell::Dialect`) and gates the unquoted-backslash
/// check (see `unquoted_backslash_deny`), which is meaningless outside
/// Git Bash.
pub fn decide(
    role: &str,
    command: &str,
    cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    tool_name: &str,
) -> Option<String> {
    match role {
        "readonly" => decide_readonly(command, cwd, scratchpad, env, tool_name),
        "git" => decide_git(command, cwd, scratchpad, env, tool_name),
        "build" => decide_build(command, cwd, scratchpad, env, tool_name),
        "tally" => decide_tally(command, cwd, env, tool_name),
        _ => None,
    }
}

/// A per-simple-command check: given the command, the working
/// directory at that point, and the environment at that point (process
/// env plus any shell-variable assignments seen so far), return a deny
/// reason or `None` to allow.
type Check<'a> = dyn Fn(&SimpleCommand, &str, &HashMap<String, String>) -> Option<String> + 'a;

/// Check `command` with its comments skipped and again with them read as
/// ordinary text (see `shell::parse_reading`), denying if either does.
/// `deny` words the refusal of a command nested too deeply to check.
fn walk(
    command: &str,
    dialect: Dialect,
    cwd: &str,
    env: &HashMap<String, String>,
    check: &Check,
    deny: fn(&str) -> String,
) -> Option<String> {
    [true, false].into_iter().find_map(|skip_comments| {
        let reading = Reading {
            skip_comments,
            check,
            deny,
        };
        reading.walk(command, dialect, cwd, env, 0)
    })
}

/// What stays the same all through one reading of a command.
struct Reading<'a> {
    skip_comments: bool,
    check: &'a Check<'a>,
    deny: fn(&str) -> String,
}

/// Walk every simple command in `command` (and recursively, each
/// command's own `$(...)`/`-c` bodies, right after that command),
/// tracking `cd` for relative paths and calling `check` on each with
/// the environment as of that point: the caller's `env` plus any
/// `NAME=value` shell-variable assignment seen so far that is provably
/// safe to trust (see `SimpleCommand::is_safe_assignment_position`).
///
/// Once a command we can't model at all shows up — an `if`/`for`/
/// `while`/`case` keyword, or a command that came out of an explicit
/// `{ }`/`( )` group, neither of whose scope/conditional execution
/// this parser tracks (see `SimpleCommand::breaks_local_trust`) —
/// every command from there on is checked against the caller's real
/// `env` with no local assignments applied, rather than guessing
/// whether an assignment inside that untracked construct actually ran.
impl Reading<'_> {
    fn walk(
        &self,
        command: &str,
        dialect: Dialect,
        cwd: &str,
        env: &HashMap<String, String>,
        depth: usize,
    ) -> Option<String> {
        let parsed = shell::parse_reading(command, dialect, self.skip_comments);
        if parsed.too_deep || depth > shell::MAX_DEPTH {
            return Some((self.deny)(&format!(
                "the command nests substitutions or sub-commands more than {} deep, \
             too deep to check",
                shell::MAX_DEPTH
            )));
        }
        let mut cur_cwd = cwd.to_string();
        let mut local_env: HashMap<String, String> = env.clone();
        let mut trust_local = true;
        for sc in &parsed.simple_commands {
            if sc.breaks_local_trust() {
                trust_local = false;
            }
            if let Some(reason) =
                (self.check)(sc, &cur_cwd, if trust_local { &local_env } else { env })
            {
                return Some(reason);
            }
            for (r, &r_dialect) in sc.recurse.iter().zip(&sc.recurse_dialects) {
                let recurse_env = if trust_local { &local_env } else { env };
                if let Some(reason) = self.walk(r, r_dialect, &cur_cwd, recurse_env, depth + 1) {
                    return Some(reason);
                }
            }
            if trust_local && sc.is_safe_assignment_position() {
                for (name, value) in sc.pure_assignments() {
                    let resolved = paths::expand_var(&value, &local_env);
                    local_env.insert(name, resolved);
                }
            }
            if sc.command_word().as_deref() == Some("cd")
                && let Some(dir) = sc.args().first()
                && !dir.starts_with('-')
            {
                let dir = dir.clone();
                let resolve_env = if trust_local { &local_env } else { env };
                cur_cwd = paths::resolve(&dir, &cur_cwd, resolve_env);
            }
        }
        None
    }
}

/// Flags that take a following value which is never itself a path, for
/// the given (lowercased, extension-stripped) command word. Skipping
/// their value keeps e.g. `Out-File -Encoding utf8 <path>` from
/// mistaking the encoding name for a bare path argument.
fn non_path_value_flags(word: &str) -> &'static [&'static str] {
    match word {
        "out-file" | "set-content" | "sc" | "add-content" | "ac" => {
            &["-encoding", "-delimiter", "-width"]
        }
        _ => &[],
    }
}

/// Non-flag arguments of `args`, paired with their index in `args` so
/// callers can look up a parallel per-argument value (e.g.
/// `SimpleCommand::args_unquoted_backslash`) at the same position.
fn path_args<'a>(word: &str, args: &'a [String]) -> Vec<(usize, &'a String)> {
    let skip_values = non_path_value_flags(word);
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.starts_with('-') {
            if skip_values.iter().any(|f| a.eq_ignore_ascii_case(f)) {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        out.push((i, a));
        i += 1;
    }
    out
}

fn all_temp(
    word: &str,
    args: &[String],
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
) -> bool {
    let pargs = path_args(word, args);
    if pargs.is_empty() {
        return false;
    }
    pargs
        .iter()
        .all(|(_, p)| paths::is_temp_path(p, cur_cwd, scratchpad, env))
}

fn is_redirect_ok(
    target: &str,
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
) -> bool {
    let t = target.trim();
    if t.eq_ignore_ascii_case("/dev/null")
        || t.eq_ignore_ascii_case("nul")
        || t.eq_ignore_ascii_case("$null")
        // An fd duplication or close (`2>&1`, `>&-`), not a file.
        || t.strip_prefix('&').is_some_and(shell::is_fd_word)
    {
        return true;
    }
    paths::is_temp_path(t, cur_cwd, scratchpad, env)
}

/// Does a normalised path have a `.git` path component anywhere?
fn touches_git_dir(path: &str, cur_cwd: &str, env: &HashMap<String, String>) -> bool {
    let resolved = paths::resolve(path, cur_cwd, env);
    resolved
        .split('/')
        .any(|part| part.eq_ignore_ascii_case(".git"))
}

fn has_recursive_flag(args: &[String]) -> bool {
    args.iter().any(|a| {
        if a.eq_ignore_ascii_case("--recursive") || a.eq_ignore_ascii_case("-recurse") {
            return true;
        }
        if a.starts_with('-') && !a.starts_with("--") {
            return a[1..].chars().any(|c| c == 'r' || c == 'R');
        }
        false
    })
}

fn is_whole_tree_target(path: &str, cur_cwd: &str, env: &HashMap<String, String>) -> bool {
    let p = path.trim();
    if matches!(p, "." | ".." | "*" | "/" | "~" | "$HOME" | "${HOME}") {
        return true;
    }
    let norm = p.replace('\\', "/").to_lowercase();
    if norm.len() <= 3 && norm.ends_with(':') || norm.len() <= 3 && norm.ends_with(":/") {
        // C: or C:/
        if norm.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            return true;
        }
    }
    if norm.len() == 2 && norm.starts_with('/') && norm.as_bytes()[1].is_ascii_alphabetic() {
        // /c (git-bash drive shorthand)
        return true;
    }
    let home = paths::resolve(p, cur_cwd, env);
    for var in ["HOME", "USERPROFILE"] {
        if let Some(v) = env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(var))
            .map(|(_, v)| v)
            && home == paths::resolve(v, cur_cwd, env)
        {
            return true;
        }
    }
    false
}

/// Single deny message for `recursive_root_search_deny`: the danger is
/// purely how long the command runs and how much of the disk it
/// touches, not anything role-specific, so unlike the other checks in
/// this module there's no per-command "what" to fill in.
const RECURSIVE_ROOT_SEARCH_REASON: &str = r"Recursive search from a filesystem root, drive root or home directory is blocked: it walks every drive and outlives the tool timeout. Search inside the repo, or use Glob/Grep with a specific path. For toolchain sources resolve the location first (`where flutter` / `Get-Command flutter`, the pub cache under %LOCALAPPDATA%\Pub\Cache, the cargo registry under ~/.cargo/registry) and search there.";

/// Strip a single trailing `/` or `\` from `s`, unless doing so would
/// leave it empty (bare `/`/`\` are handled as their own exact match by
/// `is_root_or_home_path` before this ever runs).
fn strip_trailing_sep(s: &str) -> &str {
    s.strip_suffix('/')
        .or_else(|| s.strip_suffix('\\'))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(s)
}

/// Is `path` one of the root-path or bare-home-dir forms a recursive
/// search must not be allowed to start from? Unlike `is_whole_tree_target`
/// (used for `rm -rf`'s "whole working tree" check), `.`/`..`/`*` are
/// deliberately not included here: an ordinary relative traversal from
/// the working directory is fine for a search — only an actual
/// filesystem/drive root or the bare home directory is not.
fn is_root_or_home_path(path: &str, cur_cwd: &str, env: &HashMap<String, String>) -> bool {
    let p = path.trim();
    if p.is_empty() {
        return false;
    }
    if p == "/" || p == "\\" {
        return true;
    }
    let bare = strip_trailing_sep(p);
    if bare.eq_ignore_ascii_case("~")
        || bare.eq_ignore_ascii_case("$HOME")
        || bare.eq_ignore_ascii_case("${HOME}")
        || bare.eq_ignore_ascii_case("$env:HOME")
        || bare.eq_ignore_ascii_case("$env:USERPROFILE")
    {
        return true;
    }
    let norm_full = p.replace('\\', "/").to_lowercase();
    let norm = strip_trailing_sep(&norm_full);
    if norm.len() == 2 {
        let bytes = norm.as_bytes();
        if bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return true; // c: (from C:, C:\ or C:/)
        }
        if bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() {
            return true; // /c (from /c or /c/ — git-bash drive shorthand)
        }
    }
    let home = paths::resolve(p, cur_cwd, env);
    for var in ["HOME", "USERPROFILE"] {
        if let Some(v) = env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(var))
            .map(|(_, v)| v)
            && !v.trim().is_empty()
            && home == paths::resolve(v, cur_cwd, env)
        {
            return true;
        }
    }
    false
}

/// A bare `dir /s <root>` (cmd.exe's `dir`, reached without an explicit
/// `cmd /c` wrapper — e.g. a plain `dir` invocation the caller expects
/// cmd.exe to run): find the `/s` switch and the first non-switch
/// argument.
fn dir_slash_s_root(args: &[String]) -> Option<&String> {
    if !args.iter().any(|a| a.eq_ignore_ascii_case("/s")) {
        return None;
    }
    args.iter().find(|a| !a.starts_with('/'))
}

/// `cmd /c dir /s <root>` (also `cmd /k`): the `/c`/`/k` argument may
/// arrive as one quoted argv word (`cmd /c "dir /s C:\"`) or split
/// across several (`cmd /c dir /s C:\`) — re-splitting every word on
/// whitespace handles both, then looks for the same `dir`/`/s`/root
/// shape as `dir_slash_s_root`.
fn cmd_dir_slash_s_root(args: &[String]) -> Option<String> {
    let idx = args
        .iter()
        .position(|a| a.eq_ignore_ascii_case("/c") || a.eq_ignore_ascii_case("/k"))?;
    let rest: Vec<&str> = args[idx + 1..]
        .iter()
        .flat_map(|a| a.split_whitespace())
        .collect();
    if !rest.iter().any(|t| t.eq_ignore_ascii_case("dir")) {
        return None;
    }
    if !rest.iter().any(|t| t.eq_ignore_ascii_case("/s")) {
        return None;
    }
    rest.iter()
        .find(|t| !t.starts_with('/') && !t.eq_ignore_ascii_case("dir"))
        .map(|s| s.to_string())
}

/// Does `args` carry a recursive-listing flag for `word` (one of
/// `get-childitem`/`gci`/`ls`/`dir`), given the tool that's actually
/// running it? `get-childitem`/`gci` have no Bash equivalent at all, so
/// they always use PowerShell's abbreviated-parameter-name matching
/// (`-r`, `-rec`, ..., `-Recurse`). `ls`/`dir` exist in both: under the
/// PowerShell tool they're aliases for `Get-ChildItem` and get the same
/// abbreviation matching; under any other tool (Bash) they're the Unix
/// commands, where only `-R`/`--recursive` is recursive — `-r` there is
/// unrelated (e.g. `ls -r` reverse-sorts) and must not be mistaken for
/// it.
fn ls_dir_has_recurse_flag(word: &str, tool_name: &str, args: &[String]) -> bool {
    if word == "get-childitem" || word == "gci" || tool_name == "PowerShell" {
        args.iter().any(|a| {
            a.starts_with('-') && {
                let rest = a[1..].to_lowercase();
                !rest.is_empty() && "recurse".starts_with(rest.as_str())
            }
        })
    } else {
        args.iter().any(|a| {
            a.eq_ignore_ascii_case("--recursive")
                || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('R'))
        })
    }
}

/// Deny a recursive directory search/listing whose starting point is a
/// filesystem root, drive root, or the bare home directory: `find` with
/// a root among its starting points, `grep`/`egrep`/`rg` in recursive
/// mode with a root argument, PowerShell `Get-ChildItem`/`gci`/`ls`/`dir`
/// with `-Recurse` and a root `-Path`/`-LiteralPath`/positional argument
/// (or, under Bash, `ls`/`dir` with `-R`/`--recursive` — see
/// `ls_dir_has_recurse_flag`), `cmd /c dir /s <root>` (and a bare
/// `dir /s <root>`), and `where /r <root>`. Applies identically to every
/// role — this is dangerous purely because of how long it runs and how
/// much it touches, not because of anything role-specific.
fn recursive_root_search_deny(
    word: &str,
    args: &[String],
    cur_cwd: &str,
    env: &HashMap<String, String>,
    tool_name: &str,
    role: &str,
) -> Option<String> {
    let is_root = |p: &str| is_root_or_home_path(p, cur_cwd, env);
    // Unlike the other checks in this module, this message carries its
    // own complete advice and is neither destructive nor a commit/state
    // change, so it skips the per-role suffix `reason_readonly`/
    // `reason_git`/`reason_build` would otherwise append — it's composed
    // here as "agent-guard (<role>): <message>" verbatim, with the
    // message's own single terminal period, not a second one.
    let deny = || {
        Some(format!(
            "agent-guard ({role}): {RECURSIVE_ROOT_SEARCH_REASON}"
        ))
    };
    match word {
        "find" => {
            let mut starts: Vec<&str> = Vec::new();
            for a in args {
                if a.starts_with('-') || a.starts_with('(') || a.starts_with('!') {
                    break;
                }
                starts.push(a.as_str());
            }
            if starts.into_iter().any(is_root) {
                return deny();
            }
        }
        "grep" | "egrep" | "rg" if word == "rg" || has_recursive_flag(args) => {
            let pargs = path_args(word, args);
            if pargs.into_iter().skip(1).any(|(_, p)| is_root(p.as_str())) {
                return deny();
            }
        }
        "get-childitem" | "gci" | "ls" | "dir" => {
            if ls_dir_has_recurse_flag(word, tool_name, args) {
                let flag_path = args.iter().enumerate().find_map(|(i, a)| {
                    if !a.starts_with('-') {
                        return None;
                    }
                    let name = a[1..].to_lowercase();
                    if name == "path" || name == "literalpath" {
                        args.get(i + 1)
                    } else {
                        None
                    }
                });
                let path = flag_path.or_else(|| args.iter().find(|a| !a.starts_with('-')));
                if let Some(p) = path
                    && is_root(p)
                {
                    return deny();
                }
            }
            if word == "dir"
                && let Some(p) = dir_slash_s_root(args)
                && is_root(p)
            {
                return deny();
            }
        }
        "where" => {
            for (i, a) in args.iter().enumerate() {
                if a.eq_ignore_ascii_case("/r")
                    && let Some(p) = args.get(i + 1)
                    && is_root(p)
                {
                    return deny();
                }
            }
        }
        "cmd" => {
            if let Some(p) = cmd_dir_slash_s_root(args)
                && is_root(&p)
            {
                return deny();
            }
        }
        _ => {}
    }
    None
}

struct GitInvocation {
    global_dir: Option<String>,
    subcommand: String,
    rest: Vec<String>,
}

fn parse_git(args: &[String]) -> Option<GitInvocation> {
    let mut i = 0usize;
    let mut global_dir = None;
    while i < args.len() && args[i].starts_with('-') {
        let a = args[i].as_str();
        match a {
            "-C" => {
                global_dir = args.get(i + 1).cloned();
                i += 2;
            }
            "-c" => i += 2,
            "--git-dir" | "--work-tree" | "--namespace" | "--exec-path" => i += 2,
            _ if a.starts_with("--") && a.contains('=') => i += 1,
            _ if a.starts_with("--") => i += 1,
            _ => i += 1,
        }
    }
    let subcommand = args.get(i)?.to_lowercase();
    let rest = args.get(i + 1..).unwrap_or_default().to_vec();
    Some(GitInvocation {
        global_dir,
        subcommand,
        rest,
    })
}

fn rest_contains_ci(rest: &[String], needle: &str) -> bool {
    rest.iter().any(|a| a.eq_ignore_ascii_case(needle))
}

fn push_force(rest: &[String]) -> bool {
    rest.iter().any(|a| {
        a.eq_ignore_ascii_case("-f")
            || a.eq_ignore_ascii_case("--force")
            || a.eq_ignore_ascii_case("--force-with-lease")
            || a.eq_ignore_ascii_case("--force-if-includes")
            || a.starts_with('+')
    })
}

const READONLY_STATE_CMDS: &[&str] = &[
    "rm",
    "rmdir",
    "unlink",
    "mv",
    "cp",
    "touch",
    "mkdir",
    "truncate",
    "tee",
    "ln",
    "chmod",
    "dd",
    "del",
    "erase",
    "rd",
    "move",
    "copy",
    "ren",
    "remove-item",
    "ri",
    "move-item",
    "mi",
    "copy-item",
    "cpi",
    "rename-item",
    "new-item",
    "ni",
    "md",
    "set-content",
    "sc",
    "add-content",
    "ac",
    "clear-content",
    "out-file",
    "set-itemproperty",
];

/// Advice shared by every kill-command deny, regardless of role: unlike
/// `reason_readonly`/`reason_git`/`reason_build`, which describe what
/// the role may not do, this is the same actionable instruction for
/// every role, so it skips the per-role suffix the way
/// `recursive_root_search_deny`'s message does.
const KILL_REASON: &str = "Stop only processes this agent itself started, by the PID it captured \
     (or TaskStop, for a command that was moved to the background) — never by name, by pattern, \
     or from a machine-wide process listing.";

fn kill_deny(role: &str) -> Option<String> {
    Some(format!("agent-guard ({role}): {KILL_REASON}"))
}

/// Case-insensitive PowerShell abbreviated-parameter-name match: does
/// `arg` look like `-<prefix>` where `<prefix>` is a non-empty prefix
/// of one of `names` (PowerShell resolves any unambiguous prefix of a
/// parameter name, e.g. `-n`/`-Na`/`-Name` all bind `Stop-Process`'s
/// `-Name`, which is itself aliased to `-ProcessName`)? Mirrors
/// `ls_dir_has_recurse_flag`'s `-Recurse` matching for the same reason.
fn ps_param_is(arg: &str, names: &[&str]) -> bool {
    arg.starts_with('-') && {
        let rest = arg[1..].to_lowercase();
        !rest.is_empty() && names.iter().any(|n| n.starts_with(rest.as_str()))
    }
}

/// Does `args` bind `-MethodName` (by word, not by abbreviation — this
/// hook only checks the common two-word form) to `Terminate`/`Delete`?
/// Used for `Invoke-CimMethod`, which is dangerous purely from its own
/// arguments regardless of what CIM instance was piped into it.
fn invoke_cim_terminate_deny(args: &[String]) -> bool {
    args.iter().enumerate().any(|(i, a)| {
        ps_param_is(a, &["methodname"])
            && matches!(
                args.get(i + 1).map(|v| v.as_str()),
                Some(v) if v.eq_ignore_ascii_case("terminate") || v.eq_ignore_ascii_case("delete")
            )
    })
}

/// Does `args` look like `wmic process ... terminate`/`... delete` —
/// a query-and-kill in one command, always by name or WQL filter
/// rather than a PID this hook could single out as safe?
fn wmic_process_kill(args: &[String]) -> bool {
    rest_contains_ci(args, "process")
        && (rest_contains_ci(args, "terminate") || rest_contains_ci(args, "delete"))
}

/// Every process-kill command and alias this hook knows of. `readonly`
/// denies all of these outright — this role never needs to stop a
/// process at all, so there's no by-PID exception the way `git`/`build`
/// get (see `kill_by_name_or_pattern_deny`). `kill` covers both Bash's
/// own command and PowerShell's alias for `Stop-Process`; `spps` is
/// `Stop-Process`'s own alias.
const KILL_CMDS_ALL: &[&str] = &[
    "kill",
    "pkill",
    "killall",
    "taskkill",
    "stop-process",
    "spps",
];

fn kill_deny_readonly(word: &str, args: &[String]) -> Option<String> {
    if KILL_CMDS_ALL.contains(&word) {
        return kill_deny("readonly");
    }
    if word == "wmic" && wmic_process_kill(args) {
        return kill_deny("readonly");
    }
    if word == "invoke-cimmethod" && invoke_cim_terminate_deny(args) {
        return kill_deny("readonly");
    }
    None
}

/// `git`/`build` may kill a process they started by its own PID (Bash
/// `kill 123`/`kill -9 123`/`kill $pid`, PowerShell `Stop-Process -Id
/// 123`, `taskkill /PID 123`) — only the always-by-name/pattern forms
/// are denied:
/// - `pkill`/`killall`, which have no by-PID mode at all;
/// - `Stop-Process`/`spps` given `-Name`/`-ProcessName`, or receiving
///   pipeline input without `-Id`/`-InputObject` (e.g. `Get-Process
///   pwsh | Stop-Process`) — the incident this guards against;
/// - `taskkill /IM`/`-im` or `/FI`/`-fi` (case-insensitive);
/// - `wmic process ... terminate`/`... delete`.
fn kill_by_name_or_pattern_deny(
    sc: &SimpleCommand,
    word: &str,
    args: &[String],
    role: &str,
) -> Option<String> {
    match word {
        "pkill" | "killall" => return kill_deny(role),
        "stop-process" | "spps" => {
            if args
                .iter()
                .any(|a| ps_param_is(a, &["name", "processname"]))
            {
                return kill_deny(role);
            }
            let has_direct_target = args
                .iter()
                .any(|a| ps_param_is(a, &["id"]) || ps_param_is(a, &["inputobject"]));
            if sc.sep_before == shell::Sep::Pipe && !has_direct_target {
                return kill_deny(role);
            }
        }
        "taskkill" => {
            let by_name_or_filter = args.iter().any(|a| {
                a.eq_ignore_ascii_case("/im")
                    || a.eq_ignore_ascii_case("-im")
                    || a.eq_ignore_ascii_case("/fi")
                    || a.eq_ignore_ascii_case("-fi")
            });
            if by_name_or_filter {
                return kill_deny(role);
            }
        }
        "wmic" if wmic_process_kill(args) => return kill_deny(role),
        _ => {}
    }
    None
}

fn decide_readonly(
    command: &str,
    cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    tool_name: &str,
) -> Option<String> {
    let check =
        |sc: &SimpleCommand, cur_cwd: &str, env: &HashMap<String, String>| -> Option<String> {
            let Some(word) = sc.command_word() else {
                return wrapper_deny(sc, reason_readonly);
            };
            let args = sc.args();

            if let Some(r) = unquoted_backslash_deny(
                sc,
                &word,
                args,
                READONLY_STATE_CMDS,
                tool_name,
                reason_readonly,
            ) {
                return Some(r);
            }
            if let Some(r) =
                recursive_root_search_deny(&word, args, cur_cwd, env, tool_name, "readonly")
            {
                return Some(r);
            }
            if (word == "sed" || word == "perl")
                && args
                    .iter()
                    .any(|a| a == "-i" || (a.starts_with("-i") && !a.starts_with("--")))
            {
                return Some(reason_readonly(&format!(
                    "`{}` edits a file in place",
                    sc.raw
                )));
            }
            if word == "start-process" {
                // Launches a new process; this hook can't prove the
                // target and its arguments are read-only, so it never
                // treats any invocation as "clearly read-only" — the safe
                // direction, matching the rest of this module.
                return Some(reason_readonly(&format!(
                    "`{}` starts a new process",
                    sc.raw
                )));
            }
            if let Some(r) = kill_deny_readonly(&word, args) {
                return Some(r);
            }
            if READONLY_STATE_CMDS.contains(&word.as_str())
                && !all_temp(&word, args, cur_cwd, scratchpad, env)
            {
                return Some(reason_readonly(&format!(
                    "`{}` changes files outside the scratchpad",
                    sc.raw
                )));
            }
            if word == "git"
                && let Some(g) = parse_git(args)
                && let Some(r) = git_readonly_check(&g, cur_cwd, scratchpad, env, &sc.raw)
            {
                return Some(r);
            }
            for target in &sc.redirect_targets {
                if !is_redirect_ok(target, cur_cwd, scratchpad, env) {
                    return Some(reason_readonly(&format!(
                        "`{}` redirects output outside the scratchpad",
                        sc.raw
                    )));
                }
            }
            None
        };
    walk(
        command,
        Dialect::from_tool_name(tool_name),
        cwd,
        env,
        &check,
        reason_readonly,
    )
}

fn git_readonly_check(
    g: &GitInvocation,
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    raw: &str,
) -> Option<String> {
    let dir_check = |explicit: Option<&str>| -> Option<String> {
        let dir = explicit.or(g.global_dir.as_deref()).unwrap_or(cur_cwd);
        if paths::is_temp_path(dir, cur_cwd, scratchpad, env) {
            None
        } else {
            Some(reason_readonly(&format!(
                "`{raw}` changes git state outside the scratchpad"
            )))
        }
    };
    match g.subcommand.as_str() {
        "init" => {
            let explicit = g.rest.iter().find(|a| !a.starts_with('-'));
            return dir_check(explicit.map(|s| s.as_str()));
        }
        "clone" => {
            let explicit = g
                .rest
                .iter()
                .rev()
                .find(|a| !a.starts_with('-') && !a.contains("://") && !a.ends_with(".git"));
            return dir_check(explicit.map(|s| s.as_str()));
        }
        "tag" => {
            let allowed = g.rest.is_empty() || g.rest == ["-l"] || g.rest == ["--list"];
            if allowed {
                return None;
            }
        }
        "branch" => {
            let allowed_flags = ["-a", "-r", "--list", "-l", "--show-current", "-v", "-vv"];
            if g.rest.is_empty() || g.rest.iter().all(|t| allowed_flags.contains(&t.as_str())) {
                return None;
            }
            if matches!(
                g.rest.first().map(|s| s.as_str()),
                Some("--contains") | Some("--merged")
            ) {
                return None;
            }
        }
        "worktree" => {
            if !matches!(
                g.rest.first().map(|s| s.to_lowercase()).as_deref(),
                Some("add") | Some("remove") | Some("move") | Some("prune")
            ) {
                return None;
            }
        }
        "remote" => {
            if !matches!(
                g.rest.first().map(|s| s.to_lowercase()).as_deref(),
                Some("add") | Some("remove") | Some("rm") | Some("rename") | Some("set-url")
            ) {
                return None;
            }
        }
        "config" => {
            if g.rest
                .iter()
                .any(|a| a == "--list" || a == "-l" || a.starts_with("--get"))
            {
                return None;
            }
        }
        "notes" => {
            if !matches!(
                g.rest.first().map(|s| s.to_lowercase()).as_deref(),
                Some("add") | Some("remove")
            ) {
                return None;
            }
        }
        "submodule" => {
            if !matches!(
                g.rest.first().map(|s| s.to_lowercase()).as_deref(),
                Some("update") | Some("add") | Some("deinit")
            ) {
                return None;
            }
        }
        "add" | "commit" | "stash" | "checkout" | "switch" | "restore" | "reset" | "clean"
        | "rebase" | "merge" | "pull" | "push" | "cherry-pick" | "revert" | "am" | "apply"
        | "rm" | "mv" | "update-ref" | "gc" | "prune" | "filter-branch" => {}
        _ => return None,
    }
    Some(reason_readonly(&format!("`{raw}` changes git state")))
}

fn decide_git(
    command: &str,
    cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    tool_name: &str,
) -> Option<String> {
    let excluded = [
        "mkdir",
        "touch",
        "cp",
        "new-item",
        "ni",
        "md",
        "copy-item",
        "cpi",
    ];
    let check =
        |sc: &SimpleCommand, cur_cwd: &str, env: &HashMap<String, String>| -> Option<String> {
            let Some(word) = sc.command_word() else {
                return wrapper_deny(sc, reason_git);
            };
            let args = sc.args();

            // Unlike the scratchpad-boundary check below, this ignores
            // `excluded`: even a command the git role may freely run
            // outside the scratchpad (`mkdir`, `cp`, ...) still shouldn't
            // silently land in a mangled path when its argument was meant
            // to be a Windows path.
            if let Some(r) =
                unquoted_backslash_deny(sc, &word, args, READONLY_STATE_CMDS, tool_name, reason_git)
            {
                return Some(r);
            }
            if let Some(r) = recursive_root_search_deny(&word, args, cur_cwd, env, tool_name, "git")
            {
                return Some(r);
            }
            if (word == "sed" || word == "perl")
                && args
                    .iter()
                    .any(|a| a == "-i" || (a.starts_with("-i") && !a.starts_with("--")))
            {
                return Some(reason_git(&format!("`{}` edits a file in place", sc.raw)));
            }
            if let Some(r) = kill_by_name_or_pattern_deny(sc, &word, args, "git") {
                return Some(r);
            }
            if READONLY_STATE_CMDS.contains(&word.as_str())
                && !excluded.contains(&word.as_str())
                && !all_temp(&word, args, cur_cwd, scratchpad, env)
            {
                return Some(reason_git(&format!(
                    "`{}` changes files outside the scratchpad",
                    sc.raw
                )));
            }
            if word == "git"
                && let Some(g) = parse_git(args)
                && let Some(r) = git_scribe_check(&g, cur_cwd, scratchpad, env, &sc.raw)
            {
                return Some(r);
            }
            None
        };
    walk(
        command,
        Dialect::from_tool_name(tool_name),
        cwd,
        env,
        &check,
        reason_git,
    )
}

fn git_scribe_check(
    g: &GitInvocation,
    cur_cwd: &str,
    scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    raw: &str,
) -> Option<String> {
    let deny = |what: &str| Some(reason_git(&format!("`{raw}` {what}")));
    match g.subcommand.as_str() {
        "init" => {
            let explicit = g.rest.iter().find(|a| !a.starts_with('-'));
            let dir = explicit
                .map(|s| s.as_str())
                .or(g.global_dir.as_deref())
                .unwrap_or(cur_cwd);
            if !paths::is_temp_path(dir, cur_cwd, scratchpad, env) {
                return deny("initialises a repo outside the scratchpad");
            }
        }
        "clean" if !(rest_contains_ci(&g.rest, "-n") || rest_contains_ci(&g.rest, "--dry-run")) => {
            return deny("discards untracked files");
        }
        "reset"
            if (rest_contains_ci(&g.rest, "--hard")
                || rest_contains_ci(&g.rest, "--merge")
                || rest_contains_ci(&g.rest, "--keep")) =>
        {
            return deny("discards working tree changes");
        }
        "push" if push_force(&g.rest) => {
            return deny("force-pushes");
        }
        "branch" => {
            // git's short flags are case-sensitive: `-d` is a safe delete,
            // `-D` is `--delete --force`. Long options are matched
            // case-insensitively and by prefix because git accepts abbreviations.
            let shorts: Vec<&str> = g
                .rest
                .iter()
                .map(|a| a.as_str())
                .filter(|a| a.starts_with('-') && !a.starts_with("--") && a.len() > 1)
                .collect();
            let has_delete = shorts.iter().any(|a| a.contains('d'))
                || g.rest.iter().any(|a| {
                    let l = a.to_ascii_lowercase();
                    l.len() >= "--d".len() && "--delete".starts_with(&l)
                });
            let has_force = shorts.iter().any(|a| a.contains('f'))
                || g.rest.iter().any(|a| {
                    let l = a.to_ascii_lowercase();
                    l.len() >= "--forc".len() && "--force".starts_with(&l)
                });
            if shorts.iter().any(|a| a.contains('D')) || (has_delete && has_force) {
                return deny("force-deletes a branch");
            }
        }
        "stash" => return deny("stashes working tree changes"),
        "checkout" => {
            let has_dashdash = g.rest.iter().any(|a| a == "--");
            let whole_tree = g.rest.len() == 1 && g.rest[0] == ".";
            if has_dashdash || whole_tree {
                return deny("discards working tree changes");
            }
        }
        "restore" if !rest_contains_ci(&g.rest, "--staged") => {
            return deny("discards working tree changes");
        }
        "update-ref" if rest_contains_ci(&g.rest, "-d") => {
            return deny("deletes a ref");
        }
        "worktree" => {
            if matches!(
                g.rest.first().map(|s| s.to_lowercase()).as_deref(),
                Some("remove")
            ) {
                return deny("removes a worktree");
            }
        }
        "filter-branch" => return deny("rewrites history"),
        _ => {}
    }
    None
}

fn decide_build(
    command: &str,
    cwd: &str,
    _scratchpad: Option<&str>,
    env: &HashMap<String, String>,
    tool_name: &str,
) -> Option<String> {
    let delete_move_cmds = [
        "rm",
        "rmdir",
        "unlink",
        "mv",
        "cp",
        "touch",
        "mkdir",
        "truncate",
        "tee",
        "ln",
        "chmod",
        "dd",
        "del",
        "erase",
        "rd",
        "move",
        "copy",
        "ren",
        "remove-item",
        "ri",
        "move-item",
        "mi",
        "copy-item",
        "cpi",
        "rename-item",
    ];
    let check = |sc: &SimpleCommand,
                 cur_cwd: &str,
                 env: &HashMap<String, String>|
     -> Option<String> {
        let Some(word) = sc.command_word() else {
            return wrapper_deny(sc, reason_build);
        };
        let args = sc.args();

        if let Some(r) =
            unquoted_backslash_deny(sc, &word, args, &delete_move_cmds, tool_name, reason_build)
        {
            return Some(r);
        }
        if let Some(r) = recursive_root_search_deny(&word, args, cur_cwd, env, tool_name, "build") {
            return Some(r);
        }
        if let Some(r) = kill_by_name_or_pattern_deny(sc, &word, args, "build") {
            return Some(r);
        }
        if delete_move_cmds.contains(&word.as_str()) {
            for (_, p) in path_args(&word, args) {
                if touches_git_dir(p, cur_cwd, env) {
                    return Some(reason_build(&format!("`{}` touches `.git`", sc.raw)));
                }
            }
            if has_recursive_flag(args) {
                for (_, p) in path_args(&word, args) {
                    if is_whole_tree_target(p, cur_cwd, env) {
                        return Some(reason_build(&format!(
                            "`{}` recursively deletes the whole working tree",
                            sc.raw
                        )));
                    }
                }
            }
        }
        for target in &sc.redirect_targets {
            if touches_git_dir(target, cur_cwd, env) {
                return Some(reason_build(&format!("`{}` redirects into `.git`", sc.raw)));
            }
        }
        if word == "git"
            && let Some(g) = parse_git(args)
            && let Some(r) = git_build_check(&g, cur_cwd, &sc.raw)
        {
            return Some(r);
        }
        None
    };
    walk(
        command,
        Dialect::from_tool_name(tool_name),
        cwd,
        env,
        &check,
        reason_build,
    )
}

fn git_build_check(g: &GitInvocation, cur_cwd: &str, raw: &str) -> Option<String> {
    let deny = |what: &str| Some(reason_build(&format!("`{raw}` {what}")));
    match g.subcommand.as_str() {
        "init" => {
            let explicit = g.rest.iter().find(|a| !a.starts_with('-'));
            let dir = explicit
                .map(|s| s.as_str())
                .or(g.global_dir.as_deref())
                .unwrap_or(cur_cwd);
            let already_repo = std::path::Path::new(dir).join(".git").exists();
            if already_repo {
                return deny("would re-initialise an existing repo");
            }
        }
        "clean" => {
            let dry_run = rest_contains_ci(&g.rest, "-n")
                || rest_contains_ci(&g.rest, "--dry-run")
                || short_flags_contain(&g.rest, &['n']);
            let destructive = short_flags_contain(&g.rest, &['x', 'd'])
                || rest_contains_ci(&g.rest, "-x")
                || rest_contains_ci(&g.rest, "-d");
            if destructive && !dry_run {
                return deny("removes untracked and ignored files");
            }
        }
        "reset" if rest_contains_ci(&g.rest, "--hard") => {
            return deny("discards working tree changes");
        }
        "push" if push_force(&g.rest) => {
            return deny("force-pushes");
        }
        "checkout" => {
            let mut rest = g.rest.clone();
            if rest.first().map(|s| s.as_str()) == Some("--") {
                rest.remove(0);
            }
            if rest == ["."] {
                return deny("discards the whole working tree");
            }
        }
        "restore"
            if g.rest
                .iter()
                .filter(|a| !a.starts_with('-'))
                .collect::<Vec<_>>()
                == vec![&".".to_string()] =>
        {
            return deny("discards the whole working tree");
        }
        _ => {}
    }
    let _ = cur_cwd;
    None
}

/// What Git Bash actually names the file once every backslash that
/// fell outside quoting is dropped: Bash treats a bare `\` as an
/// escape character and removes it, keeping only the character that
/// followed — e.g. `C:\Users\u\arch.diff` becomes `C:Usersuarch.diff`.
fn drop_unquoted_backslashes(word: &str) -> String {
    word.chars().filter(|&c| c != '\\').collect()
}

/// Deny a redirect target, `tee` argument, or path argument of an
/// already-tracked file-changing command (`file_changing_cmds`) that is
/// an unquoted word containing a `\` — only when `tool_name` is
/// `"Bash"`. Git Bash silently drops such a backslash rather than
/// keeping it as a literal Windows path separator, so the file the
/// shell actually touches is never the one the word names (it lands,
/// mangled, in the working directory). PowerShell keeps a bare
/// backslash as-is, so this never applies to the PowerShell tool.
fn unquoted_backslash_deny(
    sc: &SimpleCommand,
    word: &str,
    args: &[String],
    file_changing_cmds: &[&str],
    tool_name: &str,
    reason: fn(&str) -> String,
) -> Option<String> {
    if tool_name != "Bash" {
        return None;
    }
    let redirects = sc.redirect_spelled.iter();
    for (target, &backslash) in redirects.zip(&sc.redirect_unquoted_backslash) {
        if backslash {
            return Some(reason(&unquoted_backslash_what(target)));
        }
    }
    if file_changing_cmds.contains(&word) {
        let flags = sc.args_unquoted_backslash();
        for (idx, _) in path_args(word, args) {
            if flags.get(idx).copied().unwrap_or(false) {
                return Some(reason(&unquoted_backslash_what(&sc.args_spelled()[idx])));
            }
        }
    }
    None
}

fn unquoted_backslash_what(word: &str) -> String {
    let produced = drop_unquoted_backslashes(word);
    format!(
        "Git Bash drops unquoted backslashes, so `{word}` means `{produced}` relative to \
         the working directory, not the Windows path. Use forward slashes (C:/Users/... or \
         /c/Users/...) or quote the path"
    )
}

fn short_flags_contain(args: &[String], flags: &[char]) -> bool {
    args.iter().any(|a| {
        a.starts_with('-') && !a.starts_with("--") && a[1..].chars().any(|c| flags.contains(&c))
    })
}

/// `sc.command_word()` came back empty because `sc` is nothing but
/// wrapper words (`sudo`, `xargs env`, `eval` with no argument, ...) with no
/// target this parser could find — deny rather than silently allow an
/// unidentifiable wrapped command. Returns `None` (allow) for the
/// unrelated case of a genuinely empty/assignment-only command.
fn wrapper_deny(sc: &SimpleCommand, reason: fn(&str) -> String) -> Option<String> {
    if sc.wrapper_without_target() {
        Some(reason(&format!(
            "`{}` wraps a command this hook can't identify",
            sc.raw
        )))
    } else {
        None
    }
}

/// `tally` is an allow-list. It needs one plain command per call, joined
/// at most by pipes, `&&` and `;`, so the raw text is checked first (see
/// `tally_unreadable`); then every simple command must be one of those in
/// `tally_allows`.
///
/// Known gaps: any file named `room-asks` passes, wherever it is; git
/// still runs whatever diff drivers the repository's own config names.
fn decide_tally(
    command: &str,
    cwd: &str,
    env: &HashMap<String, String>,
    tool_name: &str,
) -> Option<String> {
    let dialect = Dialect::from_tool_name(tool_name);
    if let Some(what) = tally_unreadable(command, dialect) {
        return Some(reason_tally(what));
    }
    let check = |sc: &SimpleCommand, _: &str, _: &HashMap<String, String>| -> Option<String> {
        if !sc
            .redirect_targets
            .iter()
            .all(|t| tally_discards(t, dialect))
        {
            return Some(reason_tally(&format!("`{}` redirects to a file", sc.raw)));
        }
        // Windows PowerShell 5.1 does not escape these when it starts a
        // program, so one argument can arrive as several.
        let splits = dialect == Dialect::PowerShell
            && sc
                .words
                .iter()
                .any(|w| w.contains('"') || (w.ends_with('\\') && w.contains(char::is_whitespace)));
        // The shell would turn it into file names, which can read as options.
        if sc.words_unquoted_glob.contains(&true) {
            return Some(reason_tally(&format!(
                "`{}` has an unquoted `*`, `?` or `[`",
                sc.raw
            )));
        }
        // No words: a redirect on its own, checked above.
        let allowed = sc.words.is_empty()
            // Index 0: no wrapper, call operator or `NAME=value` in front.
            || (!splits
                && sc.command_index() == Some(0)
                && tally_allows(&sc.words[0], &sc.words[1..], dialect));
        (!allowed).then(|| reason_tally(&format!("`{}` is not allowed", sc.raw)))
    };
    walk(command, dialect, cwd, env, &check, reason_tally)
}

/// Text that can define, substitute or hide a command, or that a shell
/// splits differently from `shell::parse`. Refused wherever it stands,
/// quoted or not.
fn tally_unreadable(command: &str, dialect: Dialect) -> Option<&'static str> {
    let ps = dialect == Dialect::PowerShell;
    if command.contains(['(', ')', '{', '}', '`', '<']) {
        return Some("brackets, backticks and `<` can't be checked");
    }
    // Ordinary letters and digits of any language are fine, also as a
    // letter followed by a combining accent (macOS paths).
    let odd = |c: char| {
        if c.is_ascii() {
            c.is_ascii_control()
        } else {
            !(c.is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(&c))
                // Letters that show as blank.
                || matches!(c, '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}')
        }
    };
    if command.contains(odd) {
        return Some(
            "line breaks, tabs, unusual spaces, typographic punctuation and symbols can't be checked",
        );
    }
    // The only `$`: PowerShell's `>$null`.
    let null_redirect = |i: usize| {
        let after = &command[i + 1..];
        ps && command[..i].trim_end_matches(' ').ends_with('>')
            && after
                .get(..4)
                .is_some_and(|w| w.eq_ignore_ascii_case("null"))
            && (after.len() == 4 || after[4..].starts_with([' ', ';', '|', '&']))
    };
    if command.match_indices('$').any(|(i, _)| !null_redirect(i)) {
        return Some("`$` can't be checked");
    }
    // The parser drops these quotes, so `> '&1'` would pass for `>&1`.
    if ["'&", "\"&", "\\&"].iter().any(|s| command.contains(s)) {
        return Some("a quoted or escaped `&` can't be checked");
    }
    // Splatting, the stop-parsing token and a doubled, literal quote.
    if ps && ["@", "--%", "\"\""].iter().any(|s| command.contains(s)) {
        return Some("`@`, `--%` and doubled quotes can't be checked in PowerShell");
    }
    None
}

/// Does a redirect to `target` write no file in this shell? `nul` and
/// `$null` are ordinary file names to Bash outside Windows.
fn tally_discards(target: &str, dialect: Dialect) -> bool {
    // An fd duplication or close (`2>&1`, `>&-`).
    target.strip_prefix('&').is_some_and(shell::is_fd_word)
        || if dialect == Dialect::PowerShell {
            target.eq_ignore_ascii_case("nul") || target.eq_ignore_ascii_case("$null")
        } else {
            target == "/dev/null"
        }
}

/// May `tally` run the command word `name` with `args`?
fn tally_allows(name: &str, args: &[String], dialect: Dialect) -> bool {
    // Anything else (`*`, `?`, `[`, ...) may make the shell run another program.
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || " _-./\\:~".contains(c))
    {
        return false;
    }
    // The collector, at any path. All others only by bare name, so that
    // `./git` is not git.
    if matches!(
        name.rsplit(['/', '\\']).next(),
        Some("room-asks" | "room-asks.exe")
    ) {
        return true;
    }
    if name == "cd" {
        return true;
    }
    // PowerShell passes `a,--flag` to a program as two arguments.
    let ps = dialect == Dialect::PowerShell;
    let hides_flag = ps
        && args
            .iter()
            .any(|a| a.split(',').skip(1).any(|part| part.starts_with('-')));
    match name.strip_suffix(".exe").unwrap_or(name) {
        // No comma at all for git: `a,/x` would hide a path as well.
        "git" => !(ps && args.iter().any(|a| a.contains(','))) && tally_git(args),
        "gh" | "glab" => {
            !hides_flag
                && matches!(args, [a, b, ..] if a == "issue" && b == "view")
                && !args.iter().any(|a| {
                    a == "--web"
                        || a.starts_with("--web=")
                        // `-w`, also in a cluster such as `-cw`.
                        || (a.starts_with('-') && !a.starts_with("--") && a.contains('w'))
                })
        }
        "tea" => {
            !hides_flag
                && matches!(args, [a, n, ..] if (a == "issues" || a == "issue")
                    && !n.is_empty()
                    && n.chars().all(|c| c.is_ascii_digit()))
        }
        "head" | "tail" => tally_head_tail(args),
        "wc" => args
            .iter()
            .all(|a| a.starts_with('-') && !a.starts_with("--f")),
        "grep" => tally_grep(args),
        _ => false,
    }
}

/// `git diff`, `rev-parse` or `merge-base`, with no global option but the
/// pager ones: the others change the config or the folder.
fn tally_git(args: &[String]) -> bool {
    // Help can open a viewer or a browser.
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return false;
    }
    let mut rest = args.iter().skip_while(|a| *a == "--no-pager" || *a == "-P");
    match rest.next().map(String::as_str) {
        Some("rev-parse" | "merge-base") => true,
        Some("diff") => tally_git_diff(rest),
        _ => false,
    }
}

/// Deny `git diff` arguments that write a file, run a program or read
/// outside the repository. `--` does not end the option check, since it
/// can be the value of an option such as `-G`.
fn tally_git_diff<'a>(args: impl Iterator<Item = &'a String>) -> bool {
    const DENIED: [&str; 4] = ["--output", "--ext-diff", "--textconv", "--no-index"];
    for a in args {
        // `-O<file>` reads any file as the order file.
        if a.starts_with("-O") {
            return false;
        }
        if a.starts_with("--") && a != "--" {
            // git takes any unambiguous start of a long option. `--text`
            // is an option of its own.
            let flag = a.split('=').next().unwrap_or(a);
            if flag != "--text" && DENIED.iter().any(|d| d.starts_with(flag)) {
                return false;
            }
        } else if !a.starts_with('-') {
            // A path outside the repository makes git act as `--no-index`.
            let outside = a.starts_with(['/', '\\', '~'])
                || a.chars().nth(1) == Some(':')
                    && a.starts_with(|c: char| c.is_ascii_alphabetic())
                || a.split(['/', '\\']).any(|part| part == "..");
            if outside {
                return false;
            }
        }
    }
    true
}

/// `head`/`tail` reading their input only: every word is a flag or the
/// count that follows one.
fn tally_head_tail(args: &[String]) -> bool {
    let mut count_next = false;
    args.iter().all(|a| {
        if std::mem::take(&mut count_next) {
            return a
                .chars()
                .all(|c| c.is_ascii_digit() || "+-kKmMbB".contains(c));
        }
        count_next = matches!(a.as_str(), "-n" | "-c" | "--lines" | "--bytes");
        a.starts_with('-')
    })
}

/// `grep` reading its input only: a pattern and known flags. `-f`, `-r`,
/// `-d` and any flag not listed here are denied.
fn tally_grep(args: &[String]) -> bool {
    const FLAGS: &str = "abcEFGhHiIlLnoPqsTUvwxzZ";
    const LONG: &[&str] = &[
        "--count",
        "--extended-regexp",
        "--fixed-strings",
        "--ignore-case",
        "--invert-match",
        "--line-number",
        "--only-matching",
        "--quiet",
        "--word-regexp",
        "--line-regexp",
        "--line-buffered",
    ];
    const LONG_VALUE: &[&str] = &[
        "--regexp=",
        "--max-count=",
        "--after-context=",
        "--before-context=",
        "--context=",
        "--color=",
        "--colour=",
    ];
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let (mut pattern_flag, mut operands) = (false, 0);
    let mut args = args.iter();
    while let Some(a) = args.next() {
        let a = a.as_str();
        if a == "--" {
            operands += args.by_ref().count();
        } else if a.starts_with("--") {
            pattern_flag |= a.starts_with("--regexp=");
            let known =
                LONG.contains(&a) || a == "--color" || LONG_VALUE.iter().any(|f| a.starts_with(f));
            if !known {
                return false;
            }
        } else if let Some(cluster) = a.strip_prefix('-').filter(|c| !c.is_empty()) {
            if matches!(a, "-m" | "-A" | "-B" | "-C") {
                args.next();
            } else if let Some(pattern) = cluster.strip_prefix('e') {
                pattern_flag = true;
                if pattern.is_empty() {
                    args.next();
                }
            } else if let Some(flags) = cluster.strip_suffix('e')
                && flags.chars().all(|c| FLAGS.contains(c))
            {
                pattern_flag = true;
                args.next();
            } else if !(cluster.starts_with(['m', 'A', 'B', 'C']) && digits(&cluster[1..])
                || cluster
                    .chars()
                    .all(|c| FLAGS.contains(c) || c.is_ascii_digit()))
            {
                return false;
            }
        } else {
            operands += 1;
        }
    }
    operands <= usize::from(!pattern_flag)
}

fn reason_tally(what: &str) -> String {
    format!(
        "agent-guard (tally): {what}. Allowed: room-asks, git diff/rev-parse/merge-base, \
         gh/glab issue view, tea issue <number>, head/tail/wc/grep on piped input and cd; \
         one plain command per call, no file redirects."
    )
}

fn reason_readonly(what: &str) -> String {
    format!(
        "agent-guard (readonly): {what}. This role does not change the working tree or git state. \
         Build fixtures in the scratchpad instead, or report it as a question."
    )
}

fn reason_git(what: &str) -> String {
    format!(
        "agent-guard (git): {what}. This role handles commits and pushes directly for the caller — \
         report it to the caller instead of running it yourself."
    )
}

fn reason_build(what: &str) -> String {
    format!(
        "agent-guard (build): {what}. This could destroy work that version control can't recover — \
         ask the caller before running it."
    )
}

#[cfg(test)]
mod tests {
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

    // --- readonly: deny ---
    #[test]
    fn readonly_denies_git_init_then_rm_rf_git() {
        assert!(ro("git init -q 2>/dev/null; mkdir -p experiments/2026-01-01-test/outputs && touch experiments/2026-01-01-test/outputs/x.png && git check-ignore -v experiments/2026-01-01-test/outputs/x.png").is_some());
    }
    #[test]
    fn readonly_denies_rm_rf_dot_git() {
        assert!(ro("rm -rf experiments/2026-01-01-test research/test.md && rm -rf .git && git status --short").is_some());
    }
    #[test]
    fn readonly_denies_remove_item_dot_git_windows() {
        assert!(
            decide(
                "readonly",
                "Remove-Item -Recurse -Force .git",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn readonly_denies_git_stash() {
        assert!(ro("git stash").is_some());
    }
    #[test]
    fn readonly_denies_echo_redirect() {
        assert!(ro("echo hi > notes.txt").is_some());
    }
    #[test]
    fn readonly_denies_sed_inplace() {
        assert!(ro("sed -i 's/a/b/' README.md").is_some());
    }
    #[test]
    fn readonly_denies_bash_c_rm() {
        assert!(ro(r#"bash -c "rm -rf build""#).is_some());
    }
    #[test]
    fn readonly_denies_git_dash_c_checkout() {
        assert!(ro("git -C . checkout main").is_some());
    }

    // --- readonly: allow ---
    #[test]
    fn readonly_allows_cargo_test() {
        assert_eq!(ro("cargo test -p harness-cost 2>&1 | tail -50"), None);
    }
    #[test]
    fn readonly_allows_git_status_ignored() {
        assert_eq!(ro("git status --ignored"), None);
    }
    #[test]
    fn readonly_allows_git_check_ignore() {
        assert_eq!(ro("git check-ignore -v target/x"), None);
    }
    #[test]
    fn readonly_allows_git_diff() {
        assert_eq!(ro("git diff main...HEAD --stat"), None);
    }
    #[test]
    fn readonly_allows_git_log() {
        assert_eq!(ro("git log --oneline -5"), None);
    }
    #[test]
    fn readonly_allows_git_branch_a() {
        assert_eq!(ro("git branch -a"), None);
    }
    #[test]
    fn readonly_allows_redirect_devnull() {
        assert_eq!(ro("npx vitest run > /dev/null"), None);
    }
    #[test]
    fn readonly_allows_cd_then_tsc() {
        assert_eq!(ro("cd app && npx tsc --noEmit"), None);
    }
    #[test]
    fn readonly_allows_git_init_in_tmpdir() {
        let e = env(&[("TMPDIR", "/tmp")]);
        assert_eq!(
            ro_env("mkdir -p $TMPDIR/probe && git init $TMPDIR/probe", &e),
            None
        );
    }
    #[test]
    fn readonly_allows_rm_in_scratchpad() {
        assert_eq!(ro_scratch("rm -rf /scratch/x", "/scratch"), None);
    }
    #[test]
    fn readonly_allows_curl_pipe_head() {
        assert_eq!(
            ro("curl -s https://huggingface.co/api/models?search=a | head -c 3000"),
            None
        );
    }
    #[test]
    fn readonly_allows_gh_api() {
        assert_eq!(ro("gh api repos/a/b/pulls/1 -q '.title'"), None);
    }
    #[test]
    fn readonly_allows_grep() {
        assert_eq!(ro(r#"grep -rn "rm -rf" docs/"#), None);
    }

    // --- tally: an allow-list ---
    fn tally(cmd: &str) -> Option<String> {
        decide("tally", cmd, CWD, Some("/scratch"), &env(&[]), "Bash")
    }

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
            "echo hi",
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

    // --- git role ---
    #[test]
    fn git_allows_add_commit_heredoc() {
        let cmd = "git add a.rs b.rs && git commit -m \"$(cat <<'EOF'\nfix: stop rm -rf .git\n\nbody\nEOF\n)\"";
        assert_eq!(git_role(cmd), None);
    }
    #[test]
    fn git_allows_push_u() {
        assert_eq!(git_role("git push -u origin feat/x"), None);
    }
    #[test]
    fn git_allows_gh_pr_create_heredoc() {
        let cmd = "gh pr create --body-file - <<'EOF'\n...rm -rf...\nEOF";
        assert_eq!(git_role(cmd), None);
    }
    #[test]
    fn git_allows_checkout_new_branch() {
        assert_eq!(git_role("git checkout -b feat/x"), None);
    }
    #[test]
    fn git_allows_branch_safe_delete() {
        for c in [
            "git branch -d feature",
            "git branch --delete feature",
            "git branch --del feature",
            "git branch -d -r origin/feature",
            "git branch -dr origin/feature",
            "git -C some/dir branch -d feature",
        ] {
            assert_eq!(git_role(c), None, "{c}");
        }
    }
    #[test]
    fn git_denies_branch_force_delete() {
        for c in [
            "git branch -D feature",
            "git branch -df feature",
            "git branch -fd feature",
            "git branch -d -f feature",
            "git branch -f -d feature",
            "git branch -d feature -f",
            "git branch -d --force feature",
            "git branch --delete --force feature",
            "git branch --force --delete feature",
            "git branch --delete -f feature",
            "git branch -Dr origin/feature",
            "git branch -rD origin/feature",
            "git branch -drf origin/feature",
            "git branch --DELETE --FORCE feature",
            "git branch --delete --forc feature",
            "git branch --del --force feature",
            "git branch --dele -f feature",
            "git branch --d --forc feature",
            "git branch --DEL --force feature",
            "git branch \"-D\" feature",
        ] {
            assert!(git_role(c).is_some(), "{c}");
        }
    }
    #[test]
    fn readonly_denies_branch_safe_delete() {
        assert!(ro("git branch -d feature").is_some());
    }
    #[test]
    fn git_denies_push_force() {
        assert!(git_role("git push --force").is_some());
    }
    #[test]
    fn git_denies_push_plus_refspec() {
        assert!(git_role("git push origin +main").is_some());
    }
    #[test]
    fn git_denies_reset_hard() {
        assert!(git_role("git reset --hard HEAD~1").is_some());
    }
    #[test]
    fn git_denies_stash() {
        assert!(git_role("git stash").is_some());
    }
    #[test]
    fn git_denies_rm_rf_git() {
        assert!(git_role("rm -rf .git").is_some());
    }
    #[test]
    fn git_denies_clean_fdx() {
        assert!(git_role("git clean -fdx").is_some());
    }

    // --- build role ---
    #[test]
    fn build_allows_rm_target_debug() {
        assert_eq!(build("rm -rf target/debug", CWD), None);
    }
    #[test]
    fn build_allows_cargo_build_release() {
        assert_eq!(build("cargo build --release", CWD), None);
    }
    #[test]
    fn build_allows_checkout_dash_dash_file() {
        assert_eq!(build("git checkout -- src/main.rs", CWD), None);
    }
    #[test]
    fn build_allows_git_init_fresh_dir() {
        let tmp = std::env::temp_dir().join(format!("agent-guard-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let dir = tmp.to_string_lossy().to_string();
        // Quoted, as a real caller must on Windows: an unquoted backslash
        // path here would now correctly trip the unquoted-backslash check.
        assert_eq!(
            build(&format!("mkdir -p \"{dir}\" && git init \"{dir}\""), CWD),
            None
        );
        std::fs::remove_dir_all(&tmp).ok();
    }
    #[test]
    fn build_allows_remove_item_recurse_target_windows() {
        assert_eq!(
            decide(
                "build",
                r"Remove-Item -Recurse -Force .\target",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            ),
            None
        );
    }
    #[test]
    fn build_denies_rm_rf_git() {
        assert!(build("rm -rf .git", CWD).is_some());
    }
    #[test]
    fn build_denies_rm_rf_git_hooks() {
        assert!(build("rm -rf ./.git/hooks", CWD).is_some());
    }
    #[test]
    fn build_denies_remove_item_recurse_git() {
        assert!(
            decide(
                "build",
                "Remove-Item -Recurse .git",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn build_denies_rm_rf_dot() {
        assert!(build("rm -rf .", CWD).is_some());
    }
    #[test]
    fn build_denies_clean_fdx() {
        assert!(build("git clean -fdx", CWD).is_some());
    }
    #[test]
    fn build_denies_reset_hard() {
        assert!(build("git reset --hard", CWD).is_some());
    }
    #[test]
    fn build_denies_push_force() {
        assert!(build("git push -f", CWD).is_some());
    }
    #[test]
    fn build_denies_git_init_existing_repo() {
        let tmp =
            std::env::temp_dir().join(format!("agent-guard-test-existing-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join(".git")).unwrap();
        let dir = tmp.to_string_lossy().to_string();
        assert!(build(&format!("git init {dir}"), CWD).is_some());
        std::fs::remove_dir_all(&tmp).ok();
    }

    // --- Process-kill commands: `readonly` denies every one outright;
    // `git`/`build` allow killing a process by the PID the agent itself
    // captured, but not by name, by pattern, or from a pipeline that
    // never named a PID/InputObject on the killing stage itself. ---
    #[test]
    fn readonly_denies_kill_by_pid() {
        assert!(ro("kill 123").is_some());
    }
    #[test]
    fn readonly_denies_kill_signal_pid() {
        assert!(ro("kill -9 123").is_some());
    }
    #[test]
    fn readonly_denies_pkill() {
        assert!(ro("pkill -f node").is_some());
    }
    #[test]
    fn readonly_denies_killall() {
        assert!(ro("killall node").is_some());
    }
    #[test]
    fn readonly_denies_taskkill_by_pid() {
        // Denied for readonly even though the PID-only form is fine for
        // git/build: this role should never stop any process.
        assert!(ro("taskkill /PID 123 /F").is_some());
    }
    #[test]
    fn readonly_denies_stop_process_by_id() {
        assert!(
            decide(
                "readonly",
                "Stop-Process -Id 123",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn readonly_denies_stop_process_by_id_list() {
        assert!(
            decide(
                "readonly",
                "Stop-Process -Id 1,2,3 -Force",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn readonly_denies_stop_process_alias_spps() {
        assert!(
            decide(
                "readonly",
                "spps -Name notepad",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn readonly_denies_kill_as_powershell_alias() {
        assert!(decide("readonly", "kill 123", WCWD, None, &env(&[]), "PowerShell").is_some());
    }
    #[test]
    fn readonly_denies_wmic_process_delete() {
        assert!(ro(r#"wmic process where "name='pwsh.exe'" delete"#).is_some());
    }
    #[test]
    fn readonly_denies_wmic_process_call_terminate() {
        assert!(ro(r#"wmic process where "processid=123" call terminate"#).is_some());
    }
    #[test]
    fn readonly_denies_invoke_cimmethod_terminate() {
        assert!(
            decide(
                "readonly",
                "Get-CimInstance Win32_Process -Filter \"Name='pwsh.exe'\" | Invoke-CimMethod -MethodName Terminate",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn readonly_denies_pkill_wrapped_in_bash_c() {
        assert!(ro(r#"bash -c "pkill -f node""#).is_some());
    }

    #[test]
    fn git_allows_kill_by_pid() {
        assert_eq!(git_role("kill 123"), None);
    }
    #[test]
    fn git_allows_stop_process_by_id() {
        assert_eq!(
            decide(
                "git",
                "Stop-Process -Id 123 -Force",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            ),
            None
        );
    }
    #[test]
    fn git_allows_taskkill_by_pid() {
        assert_eq!(git_role("taskkill /PID 123 /T /F"), None);
    }
    #[test]
    fn git_denies_stop_process_by_name() {
        assert!(
            decide(
                "git",
                "Stop-Process -Name pwsh",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn git_denies_stop_process_pipeline_without_id() {
        assert!(
            decide(
                "git",
                "Get-Process pwsh | Stop-Process",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn git_denies_taskkill_im() {
        assert!(git_role("taskkill /IM notepad.exe /F").is_some());
    }
    #[test]
    fn git_denies_taskkill_fi_filter() {
        assert!(git_role(r#"taskkill /FI "IMAGENAME eq notepad.exe""#).is_some());
    }
    #[test]
    fn git_denies_pkill() {
        assert!(git_role("pkill -f node").is_some());
    }
    #[test]
    fn git_denies_killall() {
        assert!(git_role("killall node").is_some());
    }
    #[test]
    fn git_denies_wmic_process_terminate() {
        assert!(git_role(r#"wmic process where "processid=123" call terminate"#).is_some());
    }

    #[test]
    fn build_allows_kill_by_pid() {
        assert_eq!(build("kill 123", CWD), None);
    }
    #[test]
    fn build_allows_kill_by_pid_variable() {
        assert_eq!(build("kill $pid", CWD), None);
    }
    #[test]
    fn build_allows_stop_process_by_id_list() {
        assert_eq!(
            decide(
                "build",
                "Stop-Process -Id 1,2,3 -Force",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            ),
            None
        );
    }
    #[test]
    fn build_allows_stop_process_sequenced_after_capturing_pid() {
        // Not a pipeline, and no -Name/-ProcessName: the by-PID exception
        // still applies when the PID was captured in an earlier command.
        assert_eq!(
            decide(
                "build",
                "$p = Get-Process -Id 123; Stop-Process -InputObject $p",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            ),
            None
        );
    }
    #[test]
    fn build_denies_incident_shape_get_process_where_stop_process() {
        assert!(
            decide(
                "build",
                "Get-Process powershell,pwsh | Where-Object {$_.CPU -gt 0} | Stop-Process -Force",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn build_denies_stop_process_by_processname_alias() {
        assert!(
            decide(
                "build",
                "Stop-Process -ProcessName pwsh",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn build_denies_taskkill_im_lowercase_dash() {
        assert!(build("taskkill -im notepad.exe -f", CWD).is_some());
    }
    #[test]
    fn build_denies_taskkill_fi_filter() {
        assert!(build(r#"taskkill /FI "IMAGENAME eq notepad.exe""#, CWD).is_some());
    }
    #[test]
    fn build_denies_pkill_wrapped_in_timeout() {
        assert!(build("timeout 5 pkill -f node", CWD).is_some());
    }
    #[test]
    fn build_denies_killall() {
        assert!(build("killall node", CWD).is_some());
    }
    #[test]
    fn build_denies_wmic_process_delete() {
        assert!(build(r#"wmic process where "name='pwsh.exe'" delete"#, CWD).is_some());
    }

    // --- Windows scratchpad false positives, from real denied
    // transcripts (paths anonymised to a fake user `u` / session
    // `sess123`, no real username). See tools/agent-guard's brief for
    // the originals. ---

    const WSCRATCH: &str = r"C:\Users\u\AppData\Local\Temp\claude\proj\sess123\scratchpad";
    const WCWD2: &str = r"C:\git\proj";

    fn ro_win(cmd: &str) -> Option<String> {
        decide("readonly", cmd, WCWD2, Some(WSCRATCH), &env(&[]), "Bash")
    }
    fn git_win(cmd: &str) -> Option<String> {
        decide("git", cmd, WCWD2, Some(WSCRATCH), &env(&[]), "Bash")
    }

    #[test]
    fn readonly_allows_mkdir_scratchpad_via_git_bash_drive_path() {
        // researcher: literal scratchpad path, but in Git-Bash's
        // `/c/...` form instead of `C:\...` — used to be denied even
        // though it's the exact scratchpad directory.
        let cmd = r#"mkdir -p "/c/Users/u/AppData/Local/Temp/claude/proj/sess123/scratchpad/hindsight/src""#;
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
        let cmd =
            r#"mkdir -p "/c/Users/u/AppData/Local/Temp/claude/proj/sess123/scratchpad/../../x""#;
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

    // --- Grouping/wrapper bypass: the real command must still be
    // found and checked through `{ }`/`( )`/`eval`/other wrappers. ---

    #[test]
    fn readonly_denies_brace_group_spaced() {
        assert!(ro("{ rm -rf /outside; }").is_some());
    }

    #[test]
    fn readonly_denies_brace_group_glued_leading() {
        assert!(ro("{rm -rf /outside; }").is_some());
    }

    #[test]
    fn readonly_denies_leading_empty_group_as_command_word() {
        assert!(ro("{} rm -rf /outside").is_some());
        assert!(ro("() rm -rf /outside").is_some());
    }

    #[test]
    fn readonly_denies_paren_group_glued() {
        assert!(ro("(rm -rf /outside)").is_some());
    }

    #[test]
    fn readonly_denies_paren_group_spaced() {
        assert!(ro("( rm -rf /outside )").is_some());
    }

    #[test]
    fn readonly_denies_eval_quoted() {
        assert!(ro(r#"eval "rm -rf /outside""#).is_some());
    }

    #[test]
    fn readonly_denies_eval_unquoted() {
        assert!(ro("eval rm -rf /outside").is_some());
    }

    #[test]
    fn git_denies_brace_group_push_force() {
        assert!(git_role("{ git push --force; }").is_some());
    }

    #[test]
    fn git_denies_paren_group_reset_hard() {
        assert!(git_role("(git reset --hard)").is_some());
    }

    #[test]
    fn build_denies_eval_rm_rf_git() {
        assert!(build(r#"eval "rm -rf .git""#, CWD).is_some());
    }

    #[test]
    fn readonly_denies_bare_sudo_with_no_target() {
        // A wrapper this hook can't see through the target of must
        // deny, not silently allow.
        assert!(ro("sudo").is_some());
    }

    #[test]
    fn readonly_allows_env_with_no_target() {
        assert_eq!(ro("env -i FOO=bar"), None);
    }

    #[test]
    fn readonly_allows_bare_assignment_still() {
        // Not a wrapper-without-target — a plain assignment alone is
        // legitimately a no-op command.
        assert_eq!(ro("SCRATCH=x"), None);
    }

    #[test]
    fn readonly_denies_start_process() {
        assert!(ro("Start-Process notepad.exe").is_some());
    }

    #[test]
    fn readonly_denies_xargs_wrapped_destructive_command() {
        assert!(ro("echo /outside | xargs -I{} rm -rf {}").is_some());
    }

    #[test]
    fn readonly_denies_timeout_wrapped_destructive_command() {
        assert!(ro("timeout 5 rm -rf /outside").is_some());
    }

    #[test]
    fn readonly_denies_assignment_inside_brace_group_not_trusted() {
        let cmd = format!("{{ SCRATCH={}; }}\nmkdir -p \"$SCRATCH/x\"", WSCRATCH);
        assert!(ro_win(&cmd).is_some());
    }

    // --- Existing allow shapes must still pass through wrappers ---

    #[test]
    fn readonly_allows_grouped_readonly_command() {
        assert_eq!(ro("(cargo test -p harness-cost)"), None);
    }

    #[test]
    fn readonly_allows_eval_of_readonly_command() {
        assert_eq!(ro(r#"eval "git status --short""#), None);
    }

    // --- Wrapper flag-value bypasses: the value word must not be
    // mistaken for the wrapped command (review follow-up). ---

    #[test]
    fn readonly_denies_nice_dash_n_value_wrapped_rm() {
        assert!(ro("nice -n 10 rm -rf /outside").is_some());
    }

    #[test]
    fn readonly_denies_env_dash_u_value_wrapped_rm() {
        assert!(ro("env -u NAME rm -rf /outside").is_some());
    }

    #[test]
    fn readonly_denies_timeout_dash_s_value_wrapped_rm() {
        assert!(ro("timeout -s KILL 5 rm -rf /outside").is_some());
    }

    #[test]
    fn readonly_denies_sudo_dash_u_value_wrapped_rm() {
        assert!(ro("sudo -u root rm -rf /outside").is_some());
    }

    #[test]
    fn readonly_denies_xargs_capital_i_value_wrapped_rm() {
        assert!(ro("xargs -I {} rm -rf {}").is_some());
    }

    #[test]
    fn git_denies_nice_wrapped_push_force() {
        assert!(git_role("nice -n 10 git push --force").is_some());
    }

    #[test]
    fn build_denies_env_wrapped_rm_rf_git() {
        assert!(build("env -u NAME rm -rf .git", CWD).is_some());
    }

    // --- Fail closed on an unrecognised wrapper flag / bare shell-opener ---

    #[test]
    fn readonly_denies_nice_unrecognised_flag() {
        assert!(ro("nice --bogus-flag rm -rf /outside").is_some());
    }

    #[test]
    fn readonly_denies_bare_sudo_dash_s() {
        assert!(ro("sudo -s").is_some());
    }

    #[test]
    fn readonly_denies_bare_sudo_dash_i() {
        assert!(ro("sudo -i").is_some());
    }

    // --- `env -S` recurses like `eval` ---

    #[test]
    fn readonly_denies_env_split_string_rm() {
        assert!(ro(r#"env -S "rm -rf /outside""#).is_some());
    }

    #[test]
    fn readonly_allows_env_split_string_readonly_command() {
        assert_eq!(ro(r#"env -S "git status --short""#), None);
    }

    // --- `& { ... }` / `. { ... }` explicit script-block handling ---

    #[test]
    fn readonly_denies_ampersand_brace_block() {
        assert!(ro("& { rm -rf /outside }").is_some());
    }

    #[test]
    fn readonly_denies_dot_brace_block() {
        assert!(ro(". { rm -rf /outside }").is_some());
    }

    #[test]
    fn readonly_allows_plain_background_command_still() {
        // The `&` script-block fix must not touch an ordinary
        // background job.
        assert_eq!(ro("cargo test -p harness-cost &"), None);
    }

    // --- Glued value forms still find the command ---

    #[test]
    fn readonly_denies_nice_glued_value_wrapped_rm() {
        assert!(ro("nice -n10 rm -rf /outside").is_some());
    }

    #[test]
    fn readonly_denies_timeout_glued_long_signal_wrapped_rm() {
        assert!(ro("timeout --signal=KILL 5 rm -rf /outside").is_some());
    }

    // --- Recursive search rooted at a filesystem/drive root or home
    // dir (incident: orphaned hours-long `find /` / `grep -r` from a
    // Windows coder subagent) — blocked for every role. ---

    fn ps(cmd: &str) -> Option<String> {
        decide("readonly", cmd, WCWD, None, &env(&[]), "PowerShell")
    }

    const INCIDENT_FIND: &str = r#"find / -iname "ios-screens.jsx" 2>/dev/null; find / -iname "m3-screens.jsx" 2>/dev/null"#;
    const INCIDENT_GREP: &str = r#"grep -n foo "$(find / -iname "event_channel.dart" 2>/dev/null | grep flutter/lib | head -1)""#;

    #[test]
    fn readonly_denies_incident_find_root_chain() {
        assert!(ro(INCIDENT_FIND).is_some());
    }
    #[test]
    fn git_denies_incident_find_root_chain() {
        assert!(git_role(INCIDENT_FIND).is_some());
    }
    #[test]
    fn build_denies_incident_find_root_chain() {
        assert!(build(INCIDENT_FIND, CWD).is_some());
    }

    #[test]
    fn readonly_denies_incident_grep_nested_find_root() {
        assert!(ro(INCIDENT_GREP).is_some());
    }
    #[test]
    fn git_denies_incident_grep_nested_find_root() {
        assert!(git_role(INCIDENT_GREP).is_some());
    }
    #[test]
    fn build_denies_incident_grep_nested_find_root() {
        assert!(build(INCIDENT_GREP, CWD).is_some());
    }

    #[test]
    fn readonly_denies_second_chained_find_when_first_is_safe() {
        // The walk must not stop scanning after the first (safe) `find`.
        assert!(ro("find . -iname foo; find / -iname bar").is_some());
    }

    #[test]
    fn readonly_denies_double_quoted_subshell_find_root() {
        // Depends on the `$(...)`-inside-double-quotes recursion fix.
        assert!(ro(r#"echo "$(find / -iname foo)""#).is_some());
    }

    // --- Each root/home form, via `find` ---

    #[test]
    fn readonly_denies_find_slash() {
        assert!(ro("find / -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_slash_c() {
        assert!(ro("find /c -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_slash_c_slash() {
        assert!(ro("find /c/ -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_drive_colon() {
        assert!(ro("find C: -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_drive_colon_backslash() {
        assert!(ro(r"find C:\ -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_drive_colon_slash() {
        assert!(ro("find C:/ -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_backslash_root() {
        assert!(ro(r"find \ -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_tilde() {
        assert!(ro("find ~ -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_tilde_slash() {
        assert!(ro("find ~/ -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_dollar_home() {
        assert!(ro("find $HOME -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_dollar_brace_home() {
        assert!(ro("find ${HOME} -iname x").is_some());
    }
    #[test]
    fn readonly_denies_find_env_userprofile() {
        assert!(
            decide(
                "readonly",
                r"find $env:USERPROFILE -iname x",
                CWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn readonly_denies_find_env_home() {
        assert!(
            decide(
                "readonly",
                r"find $env:HOME -iname x",
                CWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn readonly_denies_find_literal_home_env_value() {
        let e = env(&[("HOME", "/home/u")]);
        assert!(ro_env("find /home/u -iname x", &e).is_some());
    }
    #[test]
    fn readonly_allows_find_home_subdirectory() {
        let e = env(&[("HOME", "/home/u")]);
        assert_eq!(ro_env("find /home/u/project -iname foo", &e), None);
    }

    // --- Allowed: no path (cwd), `.`, and ordinary subdirectories ---

    #[test]
    fn readonly_allows_find_no_path() {
        assert_eq!(ro("find -iname foo"), None);
    }
    #[test]
    fn readonly_allows_find_dot() {
        assert_eq!(ro("find . -iname foo"), None);
    }
    #[test]
    fn readonly_allows_find_subdirectory() {
        assert_eq!(ro("find /c/tools/flutter -iname foo"), None);
    }

    // --- grep/egrep/rg recursive ---

    #[test]
    fn readonly_denies_grep_recursive_root() {
        assert!(ro("grep -rn foo /").is_some());
    }
    #[test]
    fn readonly_denies_egrep_recursive_root() {
        assert!(ro("egrep -r foo /").is_some());
    }
    #[test]
    fn readonly_denies_rg_root_even_without_recursive_flag() {
        // rg is always recursive.
        assert!(ro("rg foo /").is_some());
    }
    #[test]
    fn readonly_allows_grep_recursive_subdirectory() {
        assert_eq!(ro("grep -rn foo docs/"), None);
    }
    #[test]
    fn readonly_allows_grep_root_argument_without_recursive_flag() {
        assert_eq!(ro("grep foo /"), None);
    }
    #[test]
    fn readonly_allows_rg_no_path() {
        assert_eq!(ro("rg foo"), None);
    }

    // --- PowerShell Get-ChildItem/gci/ls/dir -Recurse ---

    #[test]
    fn readonly_denies_get_childitem_recurse_drive_root() {
        assert!(ps(r"Get-ChildItem -Recurse -Path C:\").is_some());
    }
    #[test]
    fn readonly_denies_gci_abbreviated_recurse_flag() {
        assert!(ps(r"gci -r C:\").is_some());
    }
    #[test]
    fn readonly_denies_ls_recurse_home() {
        assert!(ps("ls -Recurse ~").is_some());
    }
    #[test]
    fn readonly_denies_dir_recurse_backslash_root() {
        assert!(ps(r"dir -Recurse \").is_some());
    }
    #[test]
    fn readonly_allows_get_childitem_recurse_without_path_cwd() {
        assert_eq!(ps("Get-ChildItem -Recurse"), None);
    }
    #[test]
    fn readonly_allows_get_childitem_recurse_subdirectory() {
        assert_eq!(ps(r"Get-ChildItem -Recurse -Path .\src"), None);
    }
    #[test]
    fn build_denies_get_childitem_recurse_drive_root() {
        assert!(
            decide(
                "build",
                r"Get-ChildItem -Recurse -Path C:\",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }
    #[test]
    fn git_denies_get_childitem_recurse_drive_root() {
        assert!(
            decide(
                "git",
                r"Get-ChildItem -Recurse -Path C:\",
                WCWD,
                None,
                &env(&[]),
                "PowerShell"
            )
            .is_some()
        );
    }

    // --- cmd /c dir /s <root>, and bare dir /s <root> ---

    #[test]
    fn readonly_denies_cmd_dir_slash_s_root_quoted() {
        assert!(ro(r#"cmd /c "dir /s C:\""#).is_some());
    }
    #[test]
    fn readonly_denies_bare_dir_slash_s_root() {
        assert!(ps(r"dir /s C:\").is_some());
    }
    #[test]
    fn readonly_allows_cmd_dir_slash_s_subdirectory() {
        assert_eq!(ro(r#"cmd /c "dir /s C:\repo""#), None);
    }

    // --- where /r <root> ---

    #[test]
    fn readonly_denies_where_slash_r_root() {
        assert!(ro(r"where /r C: flutter").is_some());
    }
    #[test]
    fn readonly_allows_where_slash_r_subdirectory() {
        assert_eq!(ro(r"where /r C:\tools flutter"), None);
    }

    // --- find/grep/build all deny, cross-role sanity ---

    #[test]
    fn git_denies_find_root() {
        assert!(git_role("find / -iname foo").is_some());
    }
    #[test]
    fn build_denies_find_root() {
        assert!(build("find / -iname foo", CWD).is_some());
    }

    // --- Review fix #1: a stray `)` inside a heredoc body embedded in
    // a `$(...)` must not end the paren-depth scan early — the real
    // shell still runs whatever follows the heredoc terminator, inside
    // the same substitution. ---

    #[test]
    fn readonly_denies_heredoc_body_paren_does_not_hide_trailing_command() {
        let cmd = "x=\"$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf /outside)\"";
        assert!(ro(cmd).is_some());
    }
    #[test]
    fn git_denies_heredoc_body_paren_does_not_hide_trailing_command() {
        let cmd = "x=\"$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf /outside)\"";
        assert!(git_role(cmd).is_some());
    }
    #[test]
    fn build_denies_heredoc_body_paren_does_not_hide_trailing_command() {
        // Build's own policy legitimately allows `rm -rf` of an
        // arbitrary outside-repo path (see `build_allows_rm_target_debug`
        // below) — that's unrelated, existing, intentional behaviour,
        // not something this fix changes. Use a `.git`-touching payload
        // instead, which build's own policy already denies once it's
        // actually parsed as its own command.
        let cmd = "x=\"$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf .git)\"";
        assert!(build(cmd, CWD).is_some());
    }

    #[test]
    fn git_allows_commit_message_heredoc_with_parens_colons_and_dangerous_looking_text() {
        // The reverse direction: heredoc body text (containing `1)`,
        // `:)`, a stray `(`, and words like `find /`/`rm -rf`) is
        // message data, not commands — must stay allowed.
        let cmd = "git commit -m \"$(cat <<'EOF'\n1) item, :), a stray ( and text like find / or rm -rf\nEOF\n)\"";
        assert_eq!(git_role(cmd), None);
    }

    // --- Review fix #2: `ls`/`dir -r` under Bash is not PowerShell's
    // `-Recurse` abbreviation — only `-R`/`--recursive` is recursive
    // there; `Get-ChildItem`/`gci` have no Bash meaning so they always
    // use the PowerShell abbreviation matching. ---

    #[test]
    fn readonly_allows_bash_ls_dash_r_reverse_sort_home() {
        assert_eq!(ro("ls -r ~"), None);
    }
    #[test]
    fn readonly_denies_bash_ls_dash_capital_r_root() {
        assert!(ro("ls -R /").is_some());
    }
    #[test]
    fn readonly_denies_bash_ls_combined_flags_with_capital_r_home() {
        assert!(ro("ls -lR ~").is_some());
    }
    #[test]
    fn readonly_denies_bash_ls_long_recursive_flag_root() {
        assert!(ro("ls --recursive /").is_some());
    }
    #[test]
    fn readonly_allows_bash_dir_dash_r_root() {
        // Same reasoning applies to `dir` under Bash.
        assert_eq!(ro("dir -r /"), None);
    }
    #[test]
    fn readonly_denies_powershell_ls_abbreviated_recurse_root() {
        // Under the PowerShell tool, `ls` is the `Get-ChildItem` alias,
        // so the abbreviation matching still applies.
        assert!(ps("ls -r /").is_some());
    }

    // --- Fix: `<<` is a shift operator, not a heredoc start, inside
    // `((...))`/`$((...))` arithmetic; and `<<<` (here-string) is never
    // a heredoc either. Both used to be misread as an unterminated
    // heredoc, swallowing everything after them (up to a terminator
    // line that never came) rather than being parsed at all. ---

    #[test]
    fn readonly_denies_arithmetic_shift_hidden_rm() {
        assert!(ro("echo $((2<<3)); rm -rf /outside").is_some());
    }
    #[test]
    fn git_denies_arithmetic_shift_hidden_rm() {
        assert!(git_role("echo $((2<<3)); rm -rf /outside").is_some());
    }
    #[test]
    fn build_denies_assignment_arithmetic_shift_hidden_rm_rf_git() {
        assert!(build("x=$((2<<3)); rm -rf .git", CWD).is_some());
    }
    #[test]
    fn build_denies_herestring_hidden_rm_rf_git() {
        assert!(build(r#"cat <<<"hi"; rm -rf .git"#, CWD).is_some());
    }
    #[test]
    fn git_allows_real_heredoc_commit_message() {
        // A well-formed heredoc (terminator present) is unaffected.
        let cmd = "git commit -m \"$(cat <<'EOF'\nfix: a real heredoc\nEOF\n)\"";
        assert_eq!(git_role(cmd), None);
    }
    #[test]
    fn git_allows_scribe_commit_heredoc_with_paren_and_smiley() {
        // The exact shape scribe uses for multi-line commit messages.
        let cmd = "git commit -m \"$(cat <<'EOF'\nmsg with 1) and :)\nEOF\n)\"";
        assert_eq!(git_role(cmd), None);
    }

    // --- Fix: `strip_grouping_tokens` must not strip a trailing `)`/
    // leading `(` that came from inside quotes rather than being a real
    // unquoted grouping token. ---

    #[test]
    fn readonly_allows_echo_of_single_quoted_subshell_text() {
        // `'$(rm -rf /)'` is a literal string argument to `echo`, not a
        // grouped `rm` command — the trailing `)` is quoted data.
        assert_eq!(ro("echo '$(rm -rf /)'"), None);
    }
    #[test]
    fn readonly_allows_echo_of_double_quoted_word_ending_in_paren() {
        assert_eq!(ro(r#"echo "a)""#), None);
    }

    // --- `command -v`/`-V` lookups are allowed; `command -p X` is
    // checked as `X`; anything else about `command` fails closed. ---

    fn all_modes(cmd: &str) -> [(&'static str, Option<String>); 3] {
        [
            ("readonly", ro(cmd)),
            ("git", git_role(cmd)),
            ("build", build(cmd, CWD)),
        ]
    }

    #[test]
    fn all_modes_allow_command_lookups() {
        for cmd in [
            "command -v node",
            "command -V node",
            "command -v node npm cargo",
            "command -v rm",
            "command -pv rm",
            "command -p -v rm",
            "command -v node >/dev/null 2>&1",
            "command -v node && node --version",
            "command -p git status",
            "(command -v node && node --version)",
            r#"command -v "$TOOL""#,
        ] {
            for (mode, out) in all_modes(cmd) {
                assert_eq!(out, None, "{mode}: {cmd}");
            }
        }
    }

    #[test]
    fn all_modes_deny_command_wrapped_or_chained_destruction() {
        for cmd in [
            "command -p rm -rf .git",
            "command rm -rf .git",
            "command -v node; rm -rf .git",
            "command -v node && rm -rf .git",
            "command -v node || rm -rf .git",
            "command -v $(rm -rf .git)",
            r#"command -v "$(rm -rf .git)""#,
            "command -x rm",
            "command -vx rm",
            "command -P rm",
            "command -px rm",
            "command",
            "command -p",
            "./command -v rm",
            "command </dev/null`:` rm -v .git/config",
            "command >/dev/null`:` rm -v .git/config",
            "command *>/dev/null -v x",
            r#"command "7">/dev/null -v x"#,
            r"command A=\' -v x",
            "echo p | xargs -I v command -v rm -rf .git",
        ] {
            for (mode, out) in all_modes(cmd) {
                assert!(out.is_some(), "{mode}: {cmd}");
            }
        }
    }

    #[test]
    fn command_lookup_redirects_are_still_checked() {
        let cmd = "command -v node > .git/config";
        assert!(ro(cmd).is_some());
        assert!(build(cmd, CWD).is_some());
        assert!(ro("command -v node > out.txt").is_some());
    }

    // --- An `env` that only lists the environment is allowed; `env`
    // wrapping a command is checked as that command. ---

    #[test]
    fn all_modes_allow_env_listings() {
        for cmd in [
            "env",
            "env | cut -d= -f1",
            "env -u GIT_DIR",
            "env -u GIT_DIR git status; env | cut -d= -f1",
            "env -i FOO=bar",
            "env FOO=1",
            "env -uGIT_DIR",
            "env --unset=GIT_DIR",
            "FOO=1 env",
            "env 2>/dev/null",
            "env >/dev/null 2>&1",
            "env > /dev/null 2>> /dev/null",
            "env &>/dev/null",
            "x=$(env | cut -d= -f1)",
            "env -u GIT_DIR git rev-parse HEAD",
            "env FOO=1 git status",
        ] {
            for (mode, out) in all_modes(cmd) {
                assert_eq!(out, None, "{mode}: {cmd}");
            }
        }
    }

    #[test]
    fn all_modes_deny_unsafe_env_and_bare_wrappers() {
        for cmd in [
            "env -u X rm -rf .git",
            "env FOO=1 rm -rf .git",
            "env; rm -rf .git",
            "env && rm -rf .git",
            "echo rm | xargs env",
            "echo rm | xargs env -u X",
            "echo rm | xargs env FOO=1",
            "echo rm | xargs -n1 env",
            "env --bogus",
            "env -U X",
            "env -u",
            r#"env "-iSrm -rf .git""#,
            r#"env -S "rm -rf .git""#,
            "env -u $X",
            "env <<E rm -rf .git\nE",
            "env -u X <<E rm -rf .git\nE",
            "env </dev/null`:` rm`:` -rf`:` .git",
            "env >/dev/null`:` rm`:` -rf`:` .git",
            "env A=' rm -rf .git '\n'@",
            "env *>/dev/null",
            r#"env "7">/dev/null"#,
            "env -u '' rm",
            "env >| x rm -rf .git",
            "env 2>|/dev/null rm -rf .git",
            "env >' rm -rf .git '\n'@",
            "env >$(echo x #(\n) rm -rf .git",
            "env </dev/null",
            r"env A=\' rm -rf .git",
            r#"env A=\" rm -rf .git"#,
            r"env -i A=\' rm -rf .git",
            r"env -u \' rm -rf .git",
            "env A=`:` rm`:` -rf`:` .git",
            "env -u {A,rm,-rf,.git}",
            "env -u A,rm,-rf,.git",
            "env -u *",
            "env -u ?",
            "env -u [a-z]*",
            "env -u $(echo A)",
            "env FOO=$X",
            "env FOO=$(rm -rf .git)",
            ". env",
            "./env",
            "nice",
            "sudo",
            "xargs",
            "nice env",
        ] {
            for (mode, out) in all_modes(cmd) {
                assert!(out.is_some(), "{mode}: {cmd}");
            }
        }
    }

    #[test]
    fn env_listing_redirects_are_still_checked() {
        let cmd = "env > .git/config";
        assert!(ro(cmd).is_some());
        assert!(build(cmd, CWD).is_some());
        assert!(ro("env > out.txt").is_some());
    }

    // --- Quoting, escapes and redirects, per tool. Each case lists the
    // expected verdict for readonly, git and build: `D` deny, `A` allow.
    // `git` has no `.git` redirect rule, hence `DAD`. ---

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
}

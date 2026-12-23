//! Minimal shell/PowerShell tokenizer: enough to split a command line
//! into simple commands, find each one's command word and arguments,
//! collect redirection targets, and pull out text that needs its own
//! recursive check ($(...) contents, `bash -c "..."` style arguments).
//!
//! This is deliberately not a full shell grammar. Known gaps are
//! documented on the functions where they apply and summarised in
//! main.rs's module doc comment.

/// What connects one simple command to the next. Only `Sequence`
/// guarantees the next command runs regardless of the previous one's
/// outcome — that's what a shell-variable assignment needs to safely
/// apply to later commands (see `SimpleCommand::is_safe_assignment_position`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sep {
    /// The very first command in this (sub-)script: nothing gates it.
    Start,
    /// `;` or a newline — the next command always runs.
    Sequence,
    /// `&&` or `||` — the next command's execution depends on this
    /// one's exit status.
    Conditional,
    /// `|` — part of the same pipeline; most shells run each stage in
    /// its own subshell, so assignments don't reach the other stages.
    Pipe,
    /// `&` — backgrounded; runs in a subshell, same reasoning as `Pipe`.
    Background,
    /// No separator follows: end of the (sub-)script.
    End,
}

/// One command between `;`/`&&`/`||`/`|`/`&`/newline separators.
#[derive(Debug, Clone)]
pub struct SimpleCommand {
    /// All words (env assignments, wrapper programs, command, args),
    /// in order, with quotes resolved, redirections removed, and a
    /// leading/trailing `{`/`(`/`}`/`)` grouping token stripped (see
    /// `strip_grouping_tokens`).
    pub words: Vec<String>,
    /// Parallel to `words`: was the corresponding word's text built from
    /// at least one `\` that appeared *outside* any quoting (single-,
    /// double-quoted or backtick-escaped)? Git Bash drops such a
    /// backslash entirely rather than keeping it as a literal path
    /// separator, so a word this hook otherwise reads as an intact
    /// Windows path (e.g. `C:\Users\u\...`) is not what Bash would
    /// actually pass to the command — see `decide`'s unquoted-backslash
    /// check, which only applies when `tool_name` is `"Bash"`.
    pub words_unquoted_backslash: Vec<bool>,
    /// Targets of `>`/`>>` (and fd-prefixed/`*>` variants) redirects.
    pub redirect_targets: Vec<String>,
    /// Parallel to `redirect_targets`; same meaning as
    /// `words_unquoted_backslash`.
    pub redirect_unquoted_backslash: Vec<bool>,
    /// The original text of this simple command, for messages.
    pub raw: String,
    /// Text pulled from this command's own `$(...)`/backtick-less
    /// subshells and `-c`/`-Command`/`/c`/`eval`/`Invoke-Expression`
    /// argument, to be parsed and checked the same way as the
    /// top-level command — with the shell state as of *this*
    /// command's position, not the whole script's.
    pub recurse: Vec<String>,
    /// What precedes this command (`Start` for the first one).
    pub sep_before: Sep,
    /// What follows this command (`End` for the last one).
    pub sep_after: Sep,
    /// Did this command have a `{`/`(`/`}`/`)` grouping token stripped
    /// from it? An explicit `{ ... }`/`( ... )` group isn't tracked as
    /// its own scope by this parser, so — like a control keyword — a
    /// caller should stop trusting locally-assigned variables from
    /// here on rather than assume a group always runs or that an
    /// assignment inside one leaks to the surrounding shell.
    pub grouped: bool,
}

impl Default for SimpleCommand {
    fn default() -> Self {
        SimpleCommand {
            words: Vec::new(),
            words_unquoted_backslash: Vec::new(),
            redirect_targets: Vec::new(),
            redirect_unquoted_backslash: Vec::new(),
            raw: String::new(),
            recurse: Vec::new(),
            sep_before: Sep::Start,
            sep_after: Sep::End,
            grouped: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ParsedCommand {
    pub simple_commands: Vec<SimpleCommand>,
}

/// Shell/PowerShell block-structure keywords. A command that starts
/// with one of these means this parser's flat operator-based model
/// can't prove whether a later assignment actually ran (`if`/`for`/
/// `while`/`case` bodies aren't tracked at all) — callers should stop
/// trusting locally-assigned variables from this point on rather than
/// guess.
const CONTROL_KEYWORDS: &[&str] = &[
    "if", "then", "elif", "else", "fi", "for", "while", "until", "do", "done", "case", "esac",
    "select", "function", "foreach", "switch", "elseif",
];

pub fn basename_noext(word: &str) -> String {
    let base = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let lower = base.to_lowercase();
    for ext in [".exe", ".ps1", ".cmd", ".bat", ".sh"] {
        if let Some(stripped) = lower.strip_suffix(ext) {
            return stripped.to_string();
        }
    }
    lower
}

fn is_env_assignment(w: &str) -> bool {
    let Some(eq) = w.find('=') else { return false };
    let name = &w[..eq];
    if name.is_empty() {
        return false;
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap();
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Programs that just hand off to another command word, which
/// `locate_command` sees through to find the real one.
fn is_wrapper_word(base: &str) -> bool {
    matches!(
        base,
        "sudo"
            | "command"
            | "env"
            | "time"
            | "nohup"
            | "xargs"
            | "exec"
            | "builtin"
            | "nice"
            | "timeout"
            | "stdbuf"
    )
}

/// A wrapper's own flags: which take a separate value word (skipped
/// along with the flag) and which don't (only the flag is skipped). A
/// `-flag` matching neither set is not guessed at — `skip_wrapper_args`
/// fails closed rather than risk walking past, or landing on, the
/// wrong word.
struct WrapperFlags {
    value: &'static [&'static str],
    no_value: &'static [&'static str],
}

const NO_FLAGS: WrapperFlags = WrapperFlags {
    value: &[],
    no_value: &[],
};
const NICE_FLAGS: WrapperFlags = WrapperFlags {
    value: &["-n", "--adjustment"],
    no_value: &[],
};
// `-S`/`--split-string` is handled separately (see `env_uses_split_string`):
// it changes what `env` even means, rather than just being skipped over.
const ENV_FLAGS: WrapperFlags = WrapperFlags {
    value: &["-u", "--unset", "-C", "--chdir"],
    no_value: &["-i", "--ignore-environment"],
};
const TIMEOUT_FLAGS: WrapperFlags = WrapperFlags {
    value: &["-s", "--signal", "-k", "--kill-after"],
    no_value: &[],
};
// `-s`/`--shell` and `-i`/`--login` open an interactive/login shell
// with no further command; classifying them as no-value means a bare
// `sudo -s`/`sudo -i` correctly runs out of words and denies via
// `wrapper_without_target`, without needing special-case handling here.
const SUDO_FLAGS: WrapperFlags = WrapperFlags {
    value: &[
        "-u",
        "--user",
        "-g",
        "--group",
        "-p",
        "--prompt",
        "-C",
        "--close-from",
        "-D",
        "--chdir",
        "-r",
        "--role",
        "-t",
        "--type",
        "-U",
        "--other-user",
        "-T",
        "--command-timeout",
    ],
    no_value: &["-h", "--help", "-s", "--shell", "-i", "--login"],
};
const XARGS_FLAGS: WrapperFlags = WrapperFlags {
    value: &[
        "-I",
        "-i",
        "-n",
        "-L",
        "-l",
        "-P",
        "-d",
        "-E",
        "-e",
        "-a",
        "-s",
        "--max-args",
        "--max-lines",
        "--max-procs",
        "--delimiter",
        "--eof-string",
        "--arg-file",
        "--max-chars",
        "--replace",
    ],
    no_value: &[
        "-0",
        "--null",
        "-r",
        "--no-run-if-empty",
        "-t",
        "--verbose",
        "-x",
        "--exit",
    ],
};
const STDBUF_FLAGS: WrapperFlags = WrapperFlags {
    value: &["-i", "--input", "-o", "--output", "-e", "--error"],
    no_value: &[],
};
const TIME_FLAGS: WrapperFlags = WrapperFlags {
    value: &["-f", "--format", "-o", "--output"],
    no_value: &["-p", "--portability", "-v", "--verbose", "-q", "--quiet"],
};

fn wrapper_flags(base: &str) -> WrapperFlags {
    match base {
        "nice" => NICE_FLAGS,
        "env" => ENV_FLAGS,
        "timeout" => TIMEOUT_FLAGS,
        "sudo" => SUDO_FLAGS,
        "xargs" => XARGS_FLAGS,
        "stdbuf" => STDBUF_FLAGS,
        "time" => TIME_FLAGS,
        _ => NO_FLAGS,
    }
}

/// The flag-name portion of a `-flag`/`--flag=value`/`-xvalue` word,
/// for matching against a `WrapperFlags` table. Every short flag this
/// parser recognises is exactly one letter, so anything past the
/// second character of a short flag is a glued value.
fn flag_name(word: &str) -> &str {
    if word.starts_with("--") {
        word.split('=').next().unwrap_or(word)
    } else if word.len() > 2 {
        &word[..2]
    } else {
        word
    }
}

/// Does `word` already carry its value glued on (`-n10`,
/// `--signal=KILL`) rather than needing a separate following word?
fn flag_has_glued_value(word: &str) -> bool {
    if word.starts_with("--") {
        word.contains('=')
    } else {
        word.len() > 2
    }
}

/// Does `rest` (an `env` invocation's words, after "env" itself)
/// contain a `-S`/`--split-string` flag? `env -S '...'` splits and
/// runs the value as a new command line, like `eval` — so `env` must
/// be treated as the command word itself (see `locate_command`)
/// rather than skipped through, and `shell_recurse_arg` extracts the
/// value to recurse into.
fn env_uses_split_string(rest: &[String]) -> bool {
    rest.iter().any(|w| {
        let name = flag_name(w);
        name.eq_ignore_ascii_case("-S") || name.eq_ignore_ascii_case("--split-string")
    })
}

/// Characters that mean only themselves in every shell this hook sees.
fn is_inert(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_-=./:+".contains(c)
}

/// If `raw` (a simple command's original text) literally starts with
/// `words`, separated by blanks and made of inert characters only,
/// return what follows them.
///
/// `words` alone can't prove that a command runs nothing: the tokenizer
/// drops redirects, empty words and the rest of a heredoc's line, and
/// misreads some escapes, so a word a real shell would run may be
/// missing (`env <<E rm -rf .git`) or hidden inside another one
/// (`env A=\' rm -rf .git`). Matching the text itself rules all of that
/// out for the matched part.
fn strip_literal_words<'a>(raw: &'a str, words: &[String]) -> Option<&'a str> {
    const BLANK: [char; 2] = [' ', '\t'];
    // `strip_grouping_tokens` has already removed these from `words`.
    let mut rest = raw.trim_start_matches(['(', '{', ' ', '\t']);
    for word in words {
        let placeholder = word.contains("__SUBSH__") || word.contains("__HERESTR__");
        if placeholder || !word.chars().all(is_inert) {
            return None;
        }
        rest = rest.strip_prefix(word.as_str())?;
        if !rest.is_empty() && !rest.starts_with(BLANK) {
            return None;
        }
        rest = rest.trim_start_matches(BLANK);
    }
    Some(rest)
}

/// Is `s` nothing but complete, plain output redirects (`>f`, `2>> f`,
/// `&>f`, `2>&1`)? One without a target (`env >`) is not: the parser
/// cuts `env >| x rm` at the `|`, so what follows would be lost.
fn only_plain_redirects(s: &str) -> bool {
    const BLANK: [char; 2] = [' ', '\t'];
    let mut rest = s.trim_start_matches(BLANK);
    while !rest.is_empty() {
        let op = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let op = op.strip_prefix('&').unwrap_or(op);
        let Some(after) = op.strip_prefix(">>").or_else(|| op.strip_prefix('>')) else {
            return false;
        };
        let after = after.trim_start_matches(BLANK);
        let (target, tail) = after.split_at(after.find(BLANK).unwrap_or(after.len()));
        let name = target.strip_prefix('&').unwrap_or(target);
        let placeholder = name.contains("__SUBSH__") || name.contains("__HERESTR__");
        if name.is_empty() || placeholder || !name.chars().all(is_inert) {
            return false;
        }
        rest = tail.trim_start_matches(BLANK);
    }
    true
}

/// Does the `env` at `words[i]` have only flags followed by assignments
/// after it, so that it runs nothing and just lists the environment?
/// Apart from the words, `raw` may hold only plain `>` redirects.
///
/// Deliberately not `skip_wrapper_args`/`ENV_FLAGS`: that matching
/// ignores case and accepts glued text, so `env -iSreboot` (a cluster
/// hiding `-S`) would look like a listing.
fn env_only_lists(words: &[String], i: usize, raw: &str) -> bool {
    if !strip_literal_words(raw, words).is_some_and(only_plain_redirects) {
        return false;
    }
    let mut rest = words[i + 1..].iter().peekable();
    while let Some(flag) = rest.next_if(|w| w.starts_with('-')) {
        match flag.as_str() {
            "-i" | "--ignore-environment" => {}
            "-u" | "--unset" | "-C" | "--chdir" => {
                if rest.next().is_none() {
                    return false;
                }
            }
            f if f.len() > 2 && (f.starts_with("-u") || f.starts_with("-C")) => {}
            f if f.starts_with("--unset=") || f.starts_with("--chdir=") => {}
            _ => return false,
        }
    }
    rest.all(|w| is_env_assignment(w))
}

/// Is the `command` at `words[i]` a `command -v`/`-V` lookup? Every
/// leading flag must be made of `p`, `v` and `V` only (case-sensitive),
/// with a `v` or `V` in at least one. A lookup only prints how its
/// arguments would resolve and runs none of them, so those may be
/// anything; everything up to the flags must be literal in `raw`, or
/// the flag could belong to a command the tokenizer lost.
fn command_is_lookup(words: &[String], i: usize, raw: &str) -> bool {
    let flags: Vec<&str> = words[i + 1..]
        .iter()
        .map_while(|w| w.strip_prefix('-'))
        .collect();
    let known = |f: &&str| !f.is_empty() && f.chars().all(|c| matches!(c, 'p' | 'v' | 'V'));
    flags.iter().all(known)
        && flags.iter().any(|f| f.contains(['v', 'V']))
        && strip_literal_words(raw, &words[..=i + flags.len()]).is_some()
}

/// The value of `env`'s `-S`/`--split-string` flag, in whichever of
/// its glued (`-Scmd`, `--split-string=cmd`) or separate-word
/// (`-S cmd`, `--split-string cmd`) forms it was given.
fn env_split_string_value(rest: &[String]) -> Option<String> {
    for (i, w) in rest.iter().enumerate() {
        if let Some(eq) = w
            .strip_prefix("--split-string")
            .and_then(|r| r.strip_prefix('='))
        {
            return Some(eq.to_string());
        }
        if w.eq_ignore_ascii_case("--split-string") {
            return rest.get(i + 1).cloned();
        }
        if let Some(val) = w.strip_prefix("-S")
            && !val.is_empty()
        {
            return Some(val.to_string());
        }
        if w == "-S" {
            return rest.get(i + 1).cloned();
        }
    }
    None
}

/// Advance past a wrapper's own flags (and, for `timeout`, its
/// duration argument) so the word that follows is the wrapped command,
/// not one of the wrapper's own arguments. A flag not in that
/// wrapper's `WrapperFlags` table fails closed (`Err`): skipping an
/// unrecognised flag could walk straight past the word this hook needs
/// to check, and treating it as the command would be just as wrong, so
/// neither is guessed at.
fn skip_wrapper_args(base: &str, words: &[String], mut i: usize) -> Result<usize, ()> {
    // `command` gets no `WrapperFlags` table: that matching ignores case
    // and accepts glued text (`-P`, `-px`), which must fail closed here.
    if base == "command" {
        while i < words.len() && words[i] == "-p" {
            i += 1;
        }
        return if words.get(i).is_some_and(|w| w.starts_with('-')) {
            Err(())
        } else {
            Ok(i)
        };
    }
    let flags = wrapper_flags(base);
    while i < words.len() && words[i].starts_with('-') {
        let name = flag_name(&words[i]);
        if flags.no_value.iter().any(|f| name.eq_ignore_ascii_case(f)) {
            i += 1;
        } else if flags.value.iter().any(|f| name.eq_ignore_ascii_case(f)) {
            i += if flag_has_glued_value(&words[i]) {
                1
            } else {
                2
            };
        } else {
            return Err(());
        }
    }
    if base == "timeout" && i < words.len() {
        i += 1; // the duration, e.g. `timeout 5 <command>`
    }
    Ok(i)
}

/// `locate_command` skips wrapper words and env assignments to find
/// the real command's index. Returns that index (`Ok`) or, when it ran
/// out of words while still expecting one *because* it had started
/// skipping through a wrapper/call operator (or hit a wrapper flag it
/// doesn't recognise), `Err(())` — as opposed to simply no command
/// being present at all (a bare assignment, or an empty command),
/// which is `Ok`-less but not an error: callers tell the two apart
/// with `command_index`/`wrapper_without_target`. `env -S`, an `env`
/// that only lists the environment and a `command -v`/`-V` lookup are
/// not skipped: there the wrapper is itself the command.
fn locate_command(words: &[String], raw: &str) -> Result<Option<usize>, ()> {
    let mut i = 0;
    let mut saw_wrapper = false;
    while i < words.len() && is_env_assignment(&words[i]) {
        i += 1;
    }
    loop {
        if i >= words.len() {
            return if saw_wrapper { Err(()) } else { Ok(None) };
        }
        if words[i] == "&" || words[i] == "." {
            saw_wrapper = true;
            i += 1;
            continue;
        }
        let base = basename_noext(&words[i]);
        if base == "env" && env_uses_split_string(&words[i + 1..]) {
            return Ok(Some(i));
        }
        // Not behind another wrapper or call operator: `xargs env` gets
        // its command from stdin, and `. env` sources a file.
        if words[i] == "env" && !saw_wrapper && env_only_lists(words, i, raw) {
            return Ok(Some(i));
        }
        // Exact word, not `base`: `./command` is somebody's script. Not
        // behind `xargs`, whose `-I v` could rewrite the `-v` itself.
        if words[i] == "command"
            && command_is_lookup(words, i, raw)
            && !words[..i].iter().any(|w| basename_noext(w) == "xargs")
        {
            return Ok(Some(i));
        }
        if is_wrapper_word(&base) {
            saw_wrapper = true;
            i = skip_wrapper_args(&base, words, i + 1)?;
            while i < words.len() && is_env_assignment(&words[i]) {
                i += 1;
            }
            continue;
        }
        return Ok(Some(i));
    }
}

impl SimpleCommand {
    /// Index into `words` of the actual command, after leading env
    /// assignments and wrapper programs (`sudo`, `env`, `time`, `nohup`,
    /// `xargs`, `exec`, `command`, `builtin`, `nice`, `timeout`,
    /// `stdbuf`) and PowerShell's `&`/`.` call operators. For a
    /// `command -v`/`-V` lookup this is `command` itself, with the
    /// looked-up names as its arguments; likewise `env` itself when it
    /// only lists the environment.
    pub fn command_index(&self) -> Option<usize> {
        locate_command(&self.words, &self.raw).unwrap_or(None)
    }

    /// True when this command consists *only* of wrapper words/call
    /// operators (and possibly env assignments) with nothing left over
    /// for them to wrap — e.g. a bare `sudo` or `xargs env` with no
    /// command after it. Callers should deny rather than silently allow this:
    /// an empty `command_word()` here isn't "no command", it's a
    /// wrapper whose target this parser couldn't identify.
    pub fn wrapper_without_target(&self) -> bool {
        locate_command(&self.words, &self.raw).is_err()
    }

    pub fn command_word(&self) -> Option<String> {
        self.command_index().map(|i| basename_noext(&self.words[i]))
    }

    pub fn args(&self) -> &[String] {
        match self.command_index() {
            Some(i) => &self.words[i + 1..],
            None => &[],
        }
    }

    /// Parallel to `args()`: for each argument, was it built from an
    /// unquoted `\`? See `words_unquoted_backslash`.
    pub fn args_unquoted_backslash(&self) -> &[bool] {
        match self.command_index() {
            Some(i) => &self.words_unquoted_backslash[i + 1..],
            None => &[],
        }
    }

    /// `NAME=value` words when this simple command is *only*
    /// assignments (no command follows) — e.g. `SCRATCH=/tmp/x`, which
    /// sets a shell variable for later commands in the same script, as
    /// opposed to `NAME=value cmd` which scopes it to `cmd` alone and
    /// is not tracked here.
    pub fn pure_assignments(&self) -> Vec<(String, String)> {
        if self.command_index().is_some() || self.words.is_empty() {
            return Vec::new();
        }
        self.words
            .iter()
            .filter_map(|w| {
                let eq = w.find('=')?;
                is_env_assignment(w).then(|| (w[..eq].to_string(), w[eq + 1..].to_string()))
            })
            .collect()
    }

    /// Does this command start with a shell/PowerShell block keyword
    /// (`if`, `for`, `do`, ...)? Its own first word is checked
    /// directly, not `command_word()` — a keyword is never preceded by
    /// an env assignment or wrapper in valid syntax, and checking the
    /// raw word avoids treating some unrelated command named e.g. `do`
    /// after a wrapper as a keyword.
    pub fn is_control_keyword(&self) -> bool {
        self.words
            .first()
            .is_some_and(|w| CONTROL_KEYWORDS.iter().any(|k| w.eq_ignore_ascii_case(k)))
    }

    /// Is this command connected to its neighbours only by plain
    /// sequencing (`;`/newline, or the very start/end of the script)?
    /// Only in that position does an assignment on this command
    /// reliably apply to later commands: gated behind `&&`/`||` it
    /// might not run at all, and inside a pipeline or backgrounded
    /// (`|`/`&`) it runs in a subshell whose variables never reach the
    /// parent shell.
    pub fn is_safe_assignment_position(&self) -> bool {
        matches!(self.sep_before, Sep::Start | Sep::Sequence)
            && matches!(self.sep_after, Sep::Sequence | Sep::End)
    }

    /// Does reaching this command mean a caller should stop trusting
    /// locally-assigned shell variables for the rest of the script? A
    /// control keyword (see `is_control_keyword`) or an explicit
    /// `{ }`/`( )` group (see `grouped`) are both constructs this
    /// parser doesn't track the scope or conditional execution of.
    pub fn breaks_local_trust(&self) -> bool {
        self.is_control_keyword() || self.grouped
    }
}

/// Text arguments of `bash -c`, `sh -c`, `powershell -Command`,
/// `pwsh -c`, `cmd /c|/k`, `eval` and `Invoke-Expression`/`iex`
/// invocations, to be checked recursively.
pub fn shell_recurse_arg(cmd: &SimpleCommand) -> Option<String> {
    let idx = cmd.command_index()?;
    let base = basename_noext(&cmd.words[idx]);
    let rest = &cmd.words[idx + 1..];
    // `eval`/`Invoke-Expression` run the concatenation of all their
    // arguments as a new command, unlike `-c`, which takes exactly one.
    if matches!(base.as_str(), "eval" | "invoke-expression" | "iex") {
        return if rest.is_empty() {
            None
        } else {
            Some(rest.join(" "))
        };
    }
    // `env -S '...'` (see `locate_command`/`env_uses_split_string`).
    if base == "env" {
        return env_split_string_value(rest);
    }
    let flags: &[&str] = match base.as_str() {
        "bash" | "sh" | "zsh" | "ksh" => &["-c"],
        "powershell" | "pwsh" => &["-c", "-command"],
        "cmd" => &["/c", "/k"],
        _ => return None,
    };
    for (i, w) in rest.iter().enumerate() {
        if flags.iter().any(|f| w.eq_ignore_ascii_case(f)) {
            return rest.get(i + 1).cloned();
        }
    }
    None
}

/// Strip a leading `{`/`(` and trailing `}`/`)` grouping token from
/// `words`, glued to the first/last word or standing alone — e.g.
/// `{rm`/`rm}`/`{`/`}` and the `(`/`)` equivalents. Loops so nested or
/// doubled grouping (`{(rm ...)}`) is fully unwrapped. Returns whether
/// anything was stripped, so the caller can mark the command as having
/// come from an untracked group (see `SimpleCommand::grouped`).
///
/// `leading_quoted`/`trailing_quoted` are parallel to `words` (see
/// `tokenize_simple`'s `words_leading_quoted`/`words_trailing_quoted`):
/// a word whose first/last character actually came from inside quotes
/// or a backslash/backtick escape (`'$(rm -rf /)'`, `"a)"`) is real
/// data, not a grouping token, even though quote resolution has already
/// made it indistinguishable in `words[..]` itself — a leading/trailing
/// strip is only ever performed while the corresponding flag is `false`.
fn strip_grouping_tokens(
    words: &mut Vec<String>,
    flags: &mut Vec<bool>,
    leading_quoted: &mut Vec<bool>,
    trailing_quoted: &mut Vec<bool>,
) -> bool {
    let mut stripped = false;
    // PowerShell's call operator (`&`) or dot-sourcing (`.`) applied
    // directly to a script block — `& { ... }` / `. { ... }` — names
    // the block, not a background job (`&`, which `split_simple`
    // already keeps out of this word list — see its own `&` handling)
    // or a literal `.` command; strip the operator explicitly so the
    // block's own leading `{`/`(` is then stripped by the loop below.
    if words.len() >= 2
        && (words[0] == "&" || words[0] == ".")
        && (words[1].starts_with('{') || words[1].starts_with('('))
        && !leading_quoted.get(1).copied().unwrap_or(false)
    {
        words.remove(0);
        flags.remove(0);
        leading_quoted.remove(0);
        trailing_quoted.remove(0);
        stripped = true;
    }
    while let Some(first) = words.first() {
        if leading_quoted.first().copied().unwrap_or(false) {
            break;
        }
        // A placeholder (`xargs -I {}`) is never the first word, so a
        // leading `{}`/`()` is an empty group: strip it, or the command
        // after it would pass as its arguments.
        if first == "{" || first == "(" || first == "{}" || first == "()" {
            words.remove(0);
            flags.remove(0);
            leading_quoted.remove(0);
            trailing_quoted.remove(0);
            stripped = true;
            continue;
        }
        if let Some(rest) = first.strip_prefix('{').or_else(|| first.strip_prefix('(')) {
            stripped = true;
            if rest.is_empty() {
                words.remove(0);
                flags.remove(0);
                leading_quoted.remove(0);
                trailing_quoted.remove(0);
            } else {
                words[0] = rest.to_string();
            }
            continue;
        }
        break;
    }
    while let Some(last) = words.last() {
        if trailing_quoted.last().copied().unwrap_or(false) {
            break;
        }
        if last == "{}" || last == "()" {
            break;
        }
        if last == "}" || last == ")" {
            words.pop();
            flags.pop();
            leading_quoted.pop();
            trailing_quoted.pop();
            stripped = true;
            continue;
        }
        if let Some(rest) = last.strip_suffix('}').or_else(|| last.strip_suffix(')')) {
            stripped = true;
            let idx = words.len() - 1;
            if rest.is_empty() {
                words.pop();
                flags.pop();
                leading_quoted.pop();
                trailing_quoted.pop();
            } else {
                words[idx] = rest.to_string();
            }
            continue;
        }
        break;
    }
    stripped
}

/// Parse a heredoc operator (`<<WORD`, `<<-WORD`, `<<'WORD'`,
/// `<<"WORD"`) starting at `chars[i]` (`chars[i] == '<' && chars[i + 1]
/// == '<'`). Returns `(marker_end, body_end)`: `marker_end` is the index
/// right after the operator token and its delimiter word; `body_end` is
/// the index right after the body and its terminator line — the
/// delimiter's own line (anything between the word and the next
/// newline) is skipped over too, same as the body, matching real
/// heredoc syntax. `None` means either `chars[i..]` isn't actually
/// followed by a delimiter word (e.g. `<<&1`) or no line matching that
/// delimiter is ever found before the text ends: in both cases this
/// isn't treated as a heredoc after all (fail closed — a heredoc whose
/// body can't be bounded must not swallow the rest of the script into
/// an unterminated "body").
///
/// Callers are responsible for keeping `<<` from being misread as a
/// heredoc when it isn't one syntactically: a here-string (`<<<WORD`)
/// and `<<`/`<<<` appearing inside `((...))`/`$((...))` arithmetic (a
/// shift operator there, e.g. `2<<3`) must never reach this function as
/// a heredoc candidate in the first place.
///
/// Shared by `strip_heredocs` (which keeps the operator token in its
/// output but drops the body) and `extract_subshells`'s `$(...)`-depth
/// scan, which must not count parens/quotes inside a heredoc body a
/// `$(...)` embeds (e.g. `$(cat <<'EOF'\nthanks :)\nEOF\nrm -rf /)` —
/// without this, the `)` in the body text closes the scan's paren count
/// early and drops everything the real shell would still run inside the
/// substitution after the heredoc).
fn parse_heredoc(chars: &[char], i: usize) -> Option<(usize, bool, usize)> {
    let mut j = i + 2;
    let dash = j < chars.len() && chars[j] == '-';
    if dash {
        j += 1;
    }
    let quote = if j < chars.len() && (chars[j] == '\'' || chars[j] == '"') {
        let q = chars[j];
        j += 1;
        Some(q)
    } else {
        None
    };
    let word_start = j;
    while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
        j += 1;
    }
    let word: String = chars[word_start..j].iter().collect();
    if word.is_empty() {
        return None;
    }
    if let Some(q) = quote
        && j < chars.len()
        && chars[j] == q
    {
        j += 1;
    }
    let marker_end = j;
    let mut k = j;
    while k < chars.len() && chars[k] != '\n' {
        k += 1;
    }
    // Whether the marker's own line actually reaches a newline in the
    // source — false only when the document ends right at the marker
    // with no trailing newline at all. `strip_heredocs` needs to know
    // this to re-insert the separator its output drops (everything
    // between the marker and this newline, e.g. a trailing redirect on
    // the same line as `<<EOF`, is data this hook doesn't model and is
    // discarded either way — see its own doc comment).
    let needs_newline = k < chars.len();
    if needs_newline {
        k += 1;
    }
    let mut pos = k;
    let mut terminator_end = None;
    loop {
        let mut le = pos;
        while le < chars.len() && chars[le] != '\n' {
            le += 1;
        }
        let line: String = chars[pos..le].iter().collect();
        let candidate = if dash {
            line.trim_start()
        } else {
            line.as_str()
        };
        if candidate == word {
            terminator_end = Some(if le < chars.len() { le + 1 } else { le });
            break;
        }
        if le >= chars.len() {
            break;
        }
        pos = le + 1;
    }
    Some((marker_end, needs_newline, terminator_end?))
}

/// Update `*depth` (count of unmatched unquoted `(` seen so far in the
/// current scan) and `arith_stack` for one `(`/`)` character, tracking
/// whether the scan is currently inside a `((...))`/`$((...))`
/// arithmetic construct — where `<<` is the left-shift operator, never
/// a heredoc. `arith_stack` holds a depth threshold per nested
/// arithmetic construct entered; the construct is exited once `*depth`
/// drops back below that threshold (i.e. its closing `)` and the
/// matching outer `)` have both been consumed). `next` is the character
/// right after `c`, needed only to recognise the second `(` of a
/// doubled `((` when both are visible in this same scan (see
/// `extract_subshells`'s inner loop for the one case where only the
/// second `(` is visible, handled separately by seeding `arith_stack`
/// before scanning starts).
fn track_arith_paren(c: char, next: Option<char>, depth: &mut i32, arith_stack: &mut Vec<i32>) {
    match c {
        '(' => {
            *depth += 1;
            if next == Some('(') {
                arith_stack.push(*depth);
            }
        }
        ')' => {
            *depth -= 1;
            if let Some(&top) = arith_stack.last()
                && *depth < top
            {
                arith_stack.pop();
            }
        }
        _ => {}
    }
}

/// Strip heredoc bodies (`<<WORD`, `<<-WORD`, `<<'WORD'`, `<<"WORD"`)
/// and PowerShell here-strings (`@'...'@`, `@"..."@`); their contents
/// are data, not commands. The introducing token is left in place so
/// later tokenization sees `<<EOF` (harmless) but never the body text.
///
/// A bash here-string operator (`<<<WORD`) and any `<<`/`<<<` found
/// while scanning inside `((...))`/`$((...))` arithmetic (`2<<3` is a
/// left shift, not a heredoc) are left untouched — see
/// `track_arith_paren`.
fn strip_heredocs(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut paren_depth = 0i32;
    let mut arith_stack: Vec<i32> = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if in_single {
            out.push(c);
            if c == '\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if c == '\'' {
            in_single = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '"' {
            in_double = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '@' && i + 1 < chars.len() && (chars[i + 1] == '\'' || chars[i + 1] == '"') {
            let close: [char; 2] = if chars[i + 1] == '\'' {
                ['\'', '@']
            } else {
                ['"', '@']
            };
            let mut j = i + 2;
            let mut end = None;
            while j < chars.len() {
                if chars[j] == '\n' {
                    let k = j + 1;
                    if k + 1 < chars.len() && chars[k] == close[0] && chars[k + 1] == close[1] {
                        end = Some(k + 2);
                        break;
                    }
                }
                j += 1;
            }
            if let Some(end) = end {
                out.push_str("__HERESTR__");
                i = end;
                continue;
            }
            out.push(c);
            i += 1;
            continue;
        }
        if c == '<' && i + 1 < chars.len() && chars[i + 1] == '<' {
            // `<<<` (here-string) or a longer run of `<` — never a
            // heredoc; consume the whole run at once so the second/third
            // `<` isn't re-examined as a fresh heredoc candidate one
            // character later (which would misparse e.g. `<<<"hi"` as
            // `<<"hi"`).
            if i + 2 < chars.len() && chars[i + 2] == '<' {
                let mut k = i;
                while k < chars.len() && chars[k] == '<' {
                    out.push(chars[k]);
                    k += 1;
                }
                i = k;
                continue;
            }
            if !arith_stack.is_empty() {
                out.push(c);
                i += 1;
                continue;
            }
            match parse_heredoc(&chars, i) {
                Some((marker_end, needs_newline, body_end)) => {
                    out.extend(&chars[i..marker_end]);
                    if needs_newline {
                        out.push('\n');
                    }
                    i = body_end;
                    continue;
                }
                None => {
                    out.push(c);
                    i += 1;
                    continue;
                }
            }
        }
        if c == '(' || c == ')' {
            track_arith_paren(
                c,
                chars.get(i + 1).copied(),
                &mut paren_depth,
                &mut arith_stack,
            );
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Replace `$( ... )` with a placeholder word, returning the inner text
/// for recursive checking — whether or not it appears inside a
/// double-quoted word: real shells still perform command substitution
/// there (the `$(...)` opens its own fresh quoting context, so e.g. a
/// nested `"..."` immediately inside it is not part of the same quoted
/// string as the surrounding one — the extraction below already tracks
/// that via its own `inner_single`/`inner_double`). Only single quotes
/// make `$(...)` literal data. Backtick command substitution is NOT
/// recursed into (known gap — see main.rs); a lone backtick is instead
/// treated as an escape character, matching PowerShell.
fn extract_subshells(s: &str) -> (String, Vec<String>) {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut recurse = Vec::new();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    while i < chars.len() {
        let c = chars[i];
        if in_single {
            out.push(c);
            if c == '\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        if c == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            let mut depth = 1i32;
            let mut j = i + 2;
            let start = j;
            let mut inner_single = false;
            let mut inner_double = false;
            // `arith_stack` tracks `((...))`/`$((...))` arithmetic the
            // same way `strip_heredocs` does (see `track_arith_paren`),
            // so `<<` inside it (e.g. `$((2<<3))`) isn't misread as a
            // heredoc below. The outer `$(` above already consumed the
            // substitution's own opening paren, so when this
            // substitution is itself arithmetic (`$((`), only the
            // *second* `(` of that doubled pair is still visible as
            // `chars[start]` — seed the threshold for it directly
            // rather than relying on `track_arith_paren`'s two-visible-
            // parens check, which a nested `$((...))` further inside
            // this substitution's body still hits normally.
            let mut arith_stack: Vec<i32> = if chars.get(start) == Some(&'(') {
                vec![depth + 1]
            } else {
                Vec::new()
            };
            while j < chars.len() && depth > 0 {
                let cc = chars[j];
                if inner_single {
                    if cc == '\'' {
                        inner_single = false;
                    }
                    j += 1;
                    continue;
                }
                if inner_double {
                    if cc == '\\' && j + 1 < chars.len() {
                        j += 2;
                        continue;
                    }
                    if cc == '"' {
                        inner_double = false;
                    }
                    j += 1;
                    continue;
                }
                match cc {
                    '\'' => {
                        inner_single = true;
                        j += 1;
                    }
                    '"' => {
                        inner_double = true;
                        j += 1;
                    }
                    '<' if j + 1 < chars.len() && chars[j + 1] == '<' => {
                        // Here-string (`<<<`) or a longer run of `<` —
                        // never a heredoc; consume the whole run (see
                        // `strip_heredocs`'s identical handling for why
                        // one character at a time isn't enough).
                        if j + 2 < chars.len() && chars[j + 2] == '<' {
                            let mut k = j;
                            while k < chars.len() && chars[k] == '<' {
                                k += 1;
                            }
                            j = k;
                        } else if !arith_stack.is_empty() {
                            // `2<<3` inside `((...))`/`$((...))` — a
                            // shift operator, not a heredoc.
                            j += 1;
                        } else {
                            // A heredoc body embedded in this `$(...)` is
                            // data: its parens/quotes must not affect the
                            // depth count, and per real shell syntax its
                            // terminator line may be immediately followed
                            // by more of this same substitution (see
                            // `parse_heredoc`'s doc comment for why this
                            // matters).
                            match parse_heredoc(&chars, j) {
                                Some((_, _, body_end)) => j = body_end,
                                None => j += 1,
                            }
                        }
                    }
                    '(' | ')' => {
                        track_arith_paren(
                            cc,
                            chars.get(j + 1).copied(),
                            &mut depth,
                            &mut arith_stack,
                        );
                        j += 1;
                    }
                    _ => j += 1,
                }
            }
            let end = j.saturating_sub(1).max(start);
            let inner: String = chars[start..end.min(chars.len())].iter().collect();
            recurse.push(inner);
            out.push_str("__SUBSH__");
            i = j;
            continue;
        }
        if in_double {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if c == '\'' {
            in_single = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '"' {
            in_double = true;
            out.push(c);
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    (out, recurse)
}

/// Split on top-level `;`, `&&`, `||`, `|`, `&` and newlines, pairing
/// each part with the separator that follows it (`Sep::End` for the
/// last). A bare `&` right after `>` (as in `2>&1`) is kept — it is a
/// redirect duplication target, not the background operator.
fn split_simple(s: &str) -> Vec<(String, Sep)> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if in_single {
            cur.push(c);
            if c == '\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            cur.push(c);
            if c == '\\' && i + 1 < chars.len() {
                cur.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        match c {
            '\'' => {
                in_single = true;
                cur.push(c);
                i += 1;
            }
            '"' => {
                in_double = true;
                cur.push(c);
                i += 1;
            }
            '\\' => {
                cur.push(c);
                if i + 1 < chars.len() {
                    cur.push(chars[i + 1]);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            '`' => {
                cur.push(c);
                if i + 1 < chars.len() {
                    cur.push(chars[i + 1]);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            '\n' | ';' => {
                out.push((std::mem::take(&mut cur), Sep::Sequence));
                i += 1;
            }
            '&' if i + 1 < chars.len() && chars[i + 1] == '&' => {
                out.push((std::mem::take(&mut cur), Sep::Conditional));
                i += 2;
            }
            '|' if i + 1 < chars.len() && chars[i + 1] == '|' => {
                out.push((std::mem::take(&mut cur), Sep::Conditional));
                i += 2;
            }
            '|' => {
                out.push((std::mem::take(&mut cur), Sep::Pipe));
                i += 1;
            }
            '&' => {
                // PowerShell's call operator directly applied to a
                // script block (`& { ... }` / `& ( ... )`) — nothing
                // accumulated yet in this segment, and the next
                // non-space character opens a block — is not the
                // background operator; leave it as a literal character
                // so it stays in the same simple command as the block,
                // and `strip_grouping_tokens` makes the call explicit.
                //
                // `&>`/`&>>` (redirect stdout+stderr) also isn't the
                // background operator: `cur.ends_with('>')` already
                // covers the fd-dup form (`2>&1`, where `&` follows a
                // `>` already in `cur`); this covers the form where
                // `&` comes first, immediately followed by `>` — left
                // as literal text so `tokenize_simple` parses the whole
                // `&>`/`&>>` operator and its target as one redirect
                // instead of `command_word()` coming back empty for a
                // bare `> target` "command" with no redirect check ever
                // reached.
                let opens_block = chars[i + 1..]
                    .iter()
                    .find(|ch| **ch != ' ' && **ch != '\t')
                    .is_some_and(|ch| *ch == '{' || *ch == '(');
                let starts_redirect = i + 1 < chars.len() && chars[i + 1] == '>';
                if cur.ends_with('>') || (cur.trim().is_empty() && opens_block) || starts_redirect {
                    cur.push(c);
                } else {
                    out.push((std::mem::take(&mut cur), Sep::Background));
                }
                i += 1;
            }
            _ => {
                cur.push(c);
                i += 1;
            }
        }
    }
    out.push((cur, Sep::End));
    out
}

/// Is `\` immediately followed by `next` a backslash Git Bash would
/// silently drop, leaving the following character as a literal (the
/// behaviour that mangles an unquoted Windows path)? Only true for an
/// ordinary path character — ASCII alphanumeric, `.`, `_` or `-`.
/// `\ `, `\;`, `\$`, `\"`, `\'`, `\(`, `\\` and the like are legitimate
/// POSIX escapes (an escaped space inside an argument, a literal `$`,
/// ...) and must not be flagged, even though this parser doesn't merge
/// them back into one word (see the module doc's noted gap on escaped
/// arguments).
fn is_droppable_path_backslash(next: Option<char>) -> bool {
    matches!(next, Some(c) if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

/// Tokenize one simple command's text into words, pulling `>`/`>>`
/// (with optional fd-number/`*` prefix) redirects out as targets.
/// `<`/`<<` are consumed the same way but their targets are discarded
/// (input redirection is not a state-changing concern here).
#[allow(clippy::type_complexity)]
fn tokenize_simple(
    s: &str,
) -> (
    Vec<String>,
    Vec<bool>,
    Vec<bool>,
    Vec<bool>,
    Vec<String>,
    Vec<bool>,
) {
    let chars: Vec<char> = s.chars().collect();
    let mut words = Vec::new();
    let mut words_backslash = Vec::new();
    // Parallel to `words`: did the word's first/last character actually
    // come from inside a quote or a backslash/backtick escape, rather
    // than being a bare character in the raw text? `strip_grouping_tokens`
    // must not strip a `{`/`(`/`}`/`)` that only *looks* like a grouping
    // token because quote resolution already happened — e.g. the final
    // `)` of `'$(rm -rf /)'` or `"a)"` is quoted data, not a real
    // trailing group.
    let mut words_leading_quoted = Vec::new();
    let mut words_trailing_quoted = Vec::new();
    let mut redirects = Vec::new();
    let mut redirects_backslash = Vec::new();
    let mut cur = String::new();
    let mut cur_backslash = false;
    let mut cur_leading_quoted = false;
    let mut cur_trailing_quoted = false;
    let mut cur_has_any = false;
    let mut i = 0usize;

    fn read_quoted_or_escaped(chars: &[char], i: &mut usize, out: &mut String) -> bool {
        let c = chars[*i];
        match c {
            '\'' => {
                *i += 1;
                while *i < chars.len() && chars[*i] != '\'' {
                    out.push(chars[*i]);
                    *i += 1;
                }
                if *i < chars.len() {
                    *i += 1;
                }
                true
            }
            '"' => {
                *i += 1;
                while *i < chars.len() && chars[*i] != '"' {
                    // POSIX double-quote escaping only gives `\` special
                    // meaning before `$`, `` ` ``, `"` or `\` itself;
                    // before anything else (notably a Windows path
                    // separator, as in `"C:\Users\..."`) the backslash
                    // is literal and must survive along with the next
                    // character — dropping it here used to mangle every
                    // double-quoted Windows path into one run-on word.
                    if chars[*i] == '\\'
                        && *i + 1 < chars.len()
                        && matches!(chars[*i + 1], '$' | '`' | '"' | '\\')
                    {
                        out.push(chars[*i + 1]);
                        *i += 2;
                        continue;
                    }
                    out.push(chars[*i]);
                    *i += 1;
                }
                if *i < chars.len() {
                    *i += 1;
                }
                true
            }
            // Backtick is PowerShell's escape character; treated the
            // same way POSIX shells treat backslash. A bare backslash
            // outside quotes is left as a literal character on purpose
            // — it is far more often a Windows path separator
            // (`.\target`) than a POSIX escape in the commands this
            // hook sees, and no required case needs escape semantics.
            '`' => {
                *i += 1;
                if *i < chars.len() {
                    out.push(chars[*i]);
                    *i += 1;
                }
                true
            }
            _ => false,
        }
    }

    // Returns the word text alongside whether it contains at least one
    // `\` that fell outside `read_quoted_or_escaped`'s quoted spans —
    // i.e. one Git Bash would drop rather than keep as a literal
    // character (see `words_unquoted_backslash`).
    fn read_word(chars: &[char], i: &mut usize) -> (String, bool) {
        let mut out = String::new();
        let mut unquoted_backslash = false;
        if *i < chars.len() && chars[*i] == '&' {
            out.push('&');
            *i += 1;
            while *i < chars.len() && chars[*i].is_ascii_digit() {
                out.push(chars[*i]);
                *i += 1;
            }
            if out.len() > 1 {
                return (out, false);
            }
        }
        while *i < chars.len() {
            let c = chars[*i];
            if c == ' ' || c == '\t' {
                break;
            }
            if read_quoted_or_escaped(chars, i, &mut out) {
                continue;
            }
            if c == '\\' && is_droppable_path_backslash(chars.get(*i + 1).copied()) {
                unquoted_backslash = true;
            }
            out.push(c);
            *i += 1;
        }
        (out, unquoted_backslash)
    }

    // Flush `cur`/`cur_backslash` and the quoted-boundary trackers to
    // `words`/`words_backslash`/`words_leading_quoted`/`words_trailing_quoted`
    // together, then reset the trackers for the next word.
    macro_rules! flush_cur {
        () => {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
                words_backslash.push(std::mem::take(&mut cur_backslash));
                words_leading_quoted.push(cur_leading_quoted);
                words_trailing_quoted.push(cur_trailing_quoted);
            }
            cur_leading_quoted = false;
            cur_trailing_quoted = false;
            cur_has_any = false;
        };
    }

    while i < chars.len() {
        let c = chars[i];
        if c == ' ' || c == '\t' {
            flush_cur!();
            i += 1;
            continue;
        }
        // `&>`/`&>>` — redirect both stdout and stderr to one target.
        // `split_simple` leaves this `&` as literal text (rather than
        // treating it as the background operator) specifically so it
        // reaches here as part of the current simple command.
        if c == '&' && i + 1 < chars.len() && chars[i + 1] == '>' {
            flush_cur!();
            i += 2; // `&` and the first `>`
            if i < chars.len() && chars[i] == '>' {
                i += 1; // `&>>`
            }
            while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                i += 1;
            }
            let (target, target_backslash) = if i < chars.len() {
                read_word(&chars, &mut i)
            } else {
                (String::new(), false)
            };
            if !target.is_empty() {
                redirects.push(target);
                redirects_backslash.push(target_backslash);
            }
            continue;
        }
        if c == '>' || c == '<' {
            let prefix =
                if !cur.is_empty() && (cur.chars().all(|ch| ch.is_ascii_digit()) || cur == "*") {
                    cur_leading_quoted = false;
                    cur_trailing_quoted = false;
                    cur_has_any = false;
                    std::mem::take(&mut cur)
                } else {
                    flush_cur!();
                    String::new()
                };
            let mut op = String::new();
            op.push(c);
            i += 1;
            if i < chars.len() && chars[i] == c {
                op.push(c);
                i += 1;
            }
            while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                i += 1;
            }
            let (target, target_backslash) = if i < chars.len() {
                read_word(&chars, &mut i)
            } else {
                (String::new(), false)
            };
            if op.starts_with('>') && !target.is_empty() {
                redirects.push(target);
                redirects_backslash.push(target_backslash);
            }
            let _ = prefix; // fd number/`*` recorded in op but not needed further
            continue;
        }
        {
            let before_len = cur.len();
            if read_quoted_or_escaped(&chars, &mut i, &mut cur) {
                if cur.len() > before_len {
                    if !cur_has_any {
                        cur_leading_quoted = true;
                        cur_has_any = true;
                    }
                    cur_trailing_quoted = true;
                }
                continue;
            }
        }
        if c == '\\' && is_droppable_path_backslash(chars.get(i + 1).copied()) {
            cur_backslash = true;
        }
        cur.push(c);
        if !cur_has_any {
            cur_leading_quoted = false;
            cur_has_any = true;
        }
        cur_trailing_quoted = false;
        i += 1;
    }
    if !cur.is_empty() {
        words.push(cur);
        words_backslash.push(cur_backslash);
        words_leading_quoted.push(cur_leading_quoted);
        words_trailing_quoted.push(cur_trailing_quoted);
    }
    (
        words,
        words_backslash,
        words_leading_quoted,
        words_trailing_quoted,
        redirects,
        redirects_backslash,
    )
}

pub fn parse(raw: &str) -> ParsedCommand {
    let stripped = strip_heredocs(raw);
    let (sub_stripped, subshell_recurse) = extract_subshells(&stripped);
    let parts = split_simple(&sub_stripped);
    let mut simple_commands = Vec::new();
    let mut subshell_idx = 0usize;
    let mut sep_before = Sep::Start;
    for (part, sep_after) in parts {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            sep_before = sep_after;
            continue;
        }
        let (
            mut words,
            mut words_unquoted_backslash,
            mut words_leading_quoted,
            mut words_trailing_quoted,
            redirect_targets,
            redirect_unquoted_backslash,
        ) = tokenize_simple(trimmed);
        let grouped = strip_grouping_tokens(
            &mut words,
            &mut words_unquoted_backslash,
            &mut words_leading_quoted,
            &mut words_trailing_quoted,
        );
        if words.is_empty() && redirect_targets.is_empty() {
            sep_before = sep_after;
            continue;
        }
        let mut sc = SimpleCommand {
            words,
            words_unquoted_backslash,
            redirect_targets,
            redirect_unquoted_backslash,
            raw: trimmed.to_string(),
            recurse: Vec::new(),
            sep_before,
            sep_after,
            grouped,
        };
        if let Some(arg) = shell_recurse_arg(&sc) {
            sc.recurse.push(arg);
        }
        // `$(...)` placeholders were substituted left-to-right in text
        // order before splitting, so this command's share of
        // `subshell_recurse` is exactly as many entries, taken in
        // order, as it has placeholders in its own text.
        for _ in 0..trimmed.matches("__SUBSH__").count() {
            if let Some(inner) = subshell_recurse.get(subshell_idx) {
                sc.recurse.push(inner.clone());
            }
            subshell_idx += 1;
        }
        simple_commands.push(sc);
        sep_before = sep_after;
    }
    ParsedCommand { simple_commands }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_rm_is_data_not_a_command() {
        let p = parse(r#"git commit -m "remove rm -rf .git from docs""#);
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
        assert_eq!(
            p.simple_commands[0].args(),
            &["commit", "-m", "remove rm -rf .git from docs"]
        );
    }

    #[test]
    fn splits_on_operators_but_not_fd_dup() {
        let p = parse("git status --short 2>&1 && echo done");
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(
            p.simple_commands[0].redirect_targets,
            vec!["&1".to_string()]
        );
        assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("echo"));
    }

    #[test]
    fn heredoc_body_is_not_parsed_as_commands() {
        let p = parse("git commit -m \"$(cat <<'EOF'\nfix: stop rm -rf .git\n\nbody\nEOF\n)\"");
        // The whole thing collapses to one `git commit -m ...` simple command;
        // no `rm` command word should ever appear.
        assert!(
            p.simple_commands
                .iter()
                .all(|c| c.command_word().as_deref() != Some("rm"))
        );
        assert!(
            p.simple_commands
                .iter()
                .flat_map(|c| &c.recurse)
                .all(|r| !r.contains("rm -rf") || r.contains("cat"))
        );
    }

    #[test]
    fn subshell_recurses() {
        let p = parse("echo $(rm -rf /)");
        assert_eq!(p.simple_commands[0].recurse, vec!["rm -rf /".to_string()]);
    }

    #[test]
    fn double_quoted_subshell_recurses() {
        // `$(...)` inside a double-quoted word is still command
        // substitution in real shells; it must be recursed into just
        // like the unquoted form, including a nested `"..."` immediately
        // inside it (its own fresh quoting context).
        let p = parse(r#"grep -n foo "$(find / -iname "x.dart" 2>/dev/null | head -1)""#);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("grep"));
        assert_eq!(
            p.simple_commands[0].recurse,
            vec![r#"find / -iname "x.dart" 2>/dev/null | head -1"#.to_string()]
        );
        // The outer double-quoted word collapses to the placeholder,
        // not a run-on mess from the nested quotes leaking out.
        assert_eq!(p.simple_commands[0].args(), &["-n", "foo", "__SUBSH__"]);
    }

    #[test]
    fn single_quoted_subshell_is_still_literal_data() {
        // Not `strip_grouping_tokens`'s trailing-`)`-stripping behaviour
        // (now fixed separately — see the `quoted_grouping_tokens` tests
        // below — and this word doesn't even end in `)` here anyway):
        // just that single-quoted `$(...)` is never recursed into.
        let p = parse(r#"echo '$(rm -rf /) x'"#);
        assert!(p.simple_commands[0].recurse.is_empty());
        assert_eq!(p.simple_commands[0].args(), &["$(rm -rf /) x"]);
    }

    #[test]
    fn escaped_dollar_before_paren_in_double_quotes_is_not_recursed() {
        // `\$(` inside double quotes is the POSIX escape for a literal
        // `$`, not command substitution.
        let p = parse(r#"echo "\$(rm -rf /)""#);
        assert!(p.simple_commands[0].recurse.is_empty());
    }

    // --- `$(...)`'s paren-depth scan must not count parens inside an
    // embedded heredoc body — the real shell still runs whatever
    // follows the heredoc terminator, inside the same substitution. ---

    #[test]
    fn double_quoted_subshell_heredoc_body_paren_does_not_end_scan_early() {
        let cmd = "x=\"$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf /outside)\"";
        let p = parse(cmd);
        assert_eq!(p.simple_commands.len(), 1);
        assert!(
            p.simple_commands[0]
                .recurse
                .iter()
                .any(|r| r.contains("rm -rf /outside")),
            "recurse = {:?}",
            p.simple_commands[0].recurse
        );
    }

    #[test]
    fn unquoted_subshell_heredoc_body_paren_does_not_end_scan_early() {
        let cmd = "x=$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf /outside)";
        let p = parse(cmd);
        assert!(
            p.simple_commands[0]
                .recurse
                .iter()
                .any(|r| r.contains("rm -rf /outside")),
            "recurse = {:?}",
            p.simple_commands[0].recurse
        );
    }

    #[test]
    fn heredoc_dash_variant_inside_subshell_skips_body_parens() {
        // `<<-'EOF'` allows the terminator line to be indented; the
        // body itself can still be indented too.
        let cmd = "x=$(cat <<-'EOF'\n\tthanks :)\n\tEOF\nrm -rf /outside)";
        let p = parse(cmd);
        assert!(
            p.simple_commands[0]
                .recurse
                .iter()
                .any(|r| r.contains("rm -rf /outside")),
            "recurse = {:?}",
            p.simple_commands[0].recurse
        );
    }

    #[test]
    fn unquoted_delimiter_heredoc_inside_subshell_skips_body_parens() {
        // `<<EOF` — no quotes around the delimiter word at all.
        let cmd = "x=$(cat <<EOF\nthanks :)\nEOF\nrm -rf /outside)";
        let p = parse(cmd);
        assert!(
            p.simple_commands[0]
                .recurse
                .iter()
                .any(|r| r.contains("rm -rf /outside")),
            "recurse = {:?}",
            p.simple_commands[0].recurse
        );
    }

    #[test]
    fn heredoc_body_stray_parens_and_dangerous_words_stay_out_of_the_command_word() {
        // The reverse direction: a heredoc body containing `1)`, `:)`, a
        // stray `(`, and text like `find /`/`rm -rf` is message data —
        // it must never itself surface as a parsed command word once
        // recursed into (that happens in `strip_heredocs` on the
        // recursed text, unaffected by this fix, but this confirms the
        // depth fix doesn't drop the closing `)` for the *well-formed*
        // case either).
        let cmd = "git commit -m \"$(cat <<'EOF'\n1) item, :), a stray ( and text like find / or rm -rf\nEOF\n)\"";
        let p = parse(cmd);
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
        assert_eq!(p.simple_commands[0].args(), &["commit", "-m", "__SUBSH__"]);
    }

    #[test]
    fn bash_dash_c_recurses() {
        let p = parse(r#"bash -c "rm -rf build""#);
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf build".to_string()]
        );
    }

    #[test]
    fn env_and_sudo_are_skipped_for_command_word() {
        let p = parse("FOO=bar sudo rm -rf x");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn double_quoted_windows_path_keeps_backslashes() {
        let p = parse(r#"tee "C:\Users\u\AppData\Local\Temp\claude\sess\scratchpad\out.txt""#);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("tee"));
        assert_eq!(
            p.simple_commands[0].args(),
            &[r"C:\Users\u\AppData\Local\Temp\claude\sess\scratchpad\out.txt"]
        );
    }

    #[test]
    fn double_quoted_redirect_target_keeps_backslashes() {
        let p = parse(r#"git diff > "C:\Users\u\scratchpad\out.diff""#);
        assert_eq!(
            p.simple_commands[0].redirect_targets,
            vec![r"C:\Users\u\scratchpad\out.diff".to_string()]
        );
    }

    #[test]
    fn double_quote_escapes_only_the_posix_set() {
        // `\$`, `` \` ``, `\"`, `\\` are real escapes; anything else
        // keeps the backslash.
        let p = parse(r#"echo "a\$b\`c\"d\\e\nf""#);
        assert_eq!(p.simple_commands[0].args(), &[r#"a$b`c"d\e\nf"#]);
    }

    #[test]
    fn pure_assignment_is_tracked_not_a_command() {
        let p = parse("SCRATCH=/tmp/work");
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert_eq!(
            p.simple_commands[0].pure_assignments(),
            vec![("SCRATCH".to_string(), "/tmp/work".to_string())]
        );
    }

    #[test]
    fn scoped_assignment_before_a_command_is_not_a_pure_assignment() {
        let p = parse("FOO=bar rm -rf x");
        assert_eq!(p.simple_commands[0].pure_assignments(), Vec::new());
    }

    // --- Grouping (`{ }`/`( )`) ---

    #[test]
    fn brace_group_spaced_strips_to_inner_command() {
        let p = parse("{ rm -rf /outside; }");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn brace_group_glued_leading_strips_to_inner_command() {
        let p = parse("{rm -rf /outside; }");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn paren_group_glued_both_sides_strips_to_inner_command() {
        let p = parse("(rm -rf /outside)");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn paren_group_spaced_strips_to_inner_command() {
        let p = parse("( rm -rf /outside )");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn ungrouped_command_is_not_marked_grouped() {
        let p = parse("rm -rf /outside");
        assert!(!p.simple_commands[0].grouped);
    }

    // --- `eval`/`Invoke-Expression` recurse into their joined args ---

    #[test]
    fn eval_quoted_arg_recurses() {
        let p = parse(r#"eval "rm -rf /outside""#);
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf /outside".to_string()]
        );
    }

    #[test]
    fn eval_unquoted_args_join_and_recurse() {
        let p = parse("eval rm -rf /outside");
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf /outside".to_string()]
        );
    }

    #[test]
    fn invoke_expression_alias_iex_recurses() {
        let p = parse(r#"iex "rm -rf /outside""#);
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf /outside".to_string()]
        );
    }

    // --- Wrapper words ---

    #[test]
    fn xargs_skips_flags_to_find_command() {
        let p = parse("xargs -n1 -I{} rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn timeout_skips_duration_to_find_command() {
        let p = parse("timeout 5 rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn env_skips_i_flag_and_assignments_to_find_command() {
        let p = parse("env -i FOO=bar rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn nice_and_stdbuf_and_builtin_find_inner_command() {
        assert_eq!(
            parse("nice rm -rf /outside").simple_commands[0]
                .command_word()
                .as_deref(),
            Some("rm")
        );
        assert_eq!(
            parse("stdbuf -oL rm -rf /outside").simple_commands[0]
                .command_word()
                .as_deref(),
            Some("rm")
        );
        assert_eq!(
            parse("builtin rm -rf /outside").simple_commands[0]
                .command_word()
                .as_deref(),
            Some("rm")
        );
    }

    #[test]
    fn bare_wrapper_with_no_target_is_reported() {
        let p = parse("sudo");
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert!(p.simple_commands[0].wrapper_without_target());
    }

    #[test]
    fn env_with_no_target_is_its_own_command_word() {
        let p = parse("env -i FOO=bar");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("env"));
        assert!(!p.simple_commands[0].wrapper_without_target());
    }

    #[test]
    fn plain_assignment_is_not_a_wrapper_without_target() {
        // A bare `SCRATCH=x` has no command word either, but it's not
        // a wrapper that failed to find its target.
        let p = parse("SCRATCH=x");
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert!(!p.simple_commands[0].wrapper_without_target());
    }

    // --- Value-taking wrapper flags (separate word and glued forms) ---

    #[test]
    fn nice_value_flag_separate_word_skips_flag_and_value() {
        let p = parse("nice -n 10 rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
    }

    #[test]
    fn nice_value_flag_glued_skips_one_word() {
        let p = parse("nice -n10 rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn env_unset_value_flag_finds_command() {
        let p = parse("env -u NAME rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn timeout_signal_value_flag_then_duration_finds_command() {
        let p = parse("timeout -s KILL 5 rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn timeout_signal_glued_long_flag_then_duration_finds_command() {
        let p = parse("timeout --signal=KILL 5 rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn sudo_user_value_flag_finds_command() {
        let p = parse("sudo -u root rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn xargs_capital_i_value_flag_finds_command_and_keeps_placeholder() {
        let p = parse("xargs -I {} rm -rf {}");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        // The trailing `{}` placeholder must survive intact, not be
        // mistaken for a dangling group delimiter.
        assert_eq!(p.simple_commands[0].args(), &["-rf", "{}"]);
    }

    // --- Fail closed on an unrecognised wrapper flag ---

    #[test]
    fn nice_unrecognised_flag_fails_closed() {
        let p = parse("nice --bogus-flag rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert!(p.simple_commands[0].wrapper_without_target());
    }

    #[test]
    fn sudo_bare_dash_s_denies_no_target() {
        let p = parse("sudo -s");
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert!(p.simple_commands[0].wrapper_without_target());
    }

    #[test]
    fn sudo_bare_dash_i_denies_no_target() {
        let p = parse("sudo -i");
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert!(p.simple_commands[0].wrapper_without_target());
    }

    // --- `command -v`/`-V` lookups and `command -p` ---

    #[test]
    fn command_lookup_is_its_own_command_word() {
        let p = parse("command -v rm npm");
        assert_eq!(
            p.simple_commands[0].command_word().as_deref(),
            Some("command")
        );
        assert_eq!(p.simple_commands[0].args(), &["-v", "rm", "npm"]);
        assert!(!p.simple_commands[0].wrapper_without_target());
    }

    #[test]
    fn command_lookup_combined_flag_forms() {
        for cmd in [
            "command -V rm",
            "command -pv rm",
            "command -vp rm",
            "command -p -v rm",
        ] {
            let p = parse(cmd);
            assert_eq!(
                p.simple_commands[0].command_word().as_deref(),
                Some("command"),
                "{cmd}"
            );
        }
    }

    #[test]
    fn command_dash_p_finds_inner_command() {
        let p = parse("command -p rm -rf /outside");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
    }

    #[test]
    fn command_unrecognised_flag_fails_closed() {
        for cmd in [
            "command -x rm",
            "command -vx rm",
            "command -P rm",
            "command -px rm",
            "command -- rm",
            "command - rm",
            "command -v -- rm",
            "command -p",
            "command",
            "./command -v rm",
            "command.sh -v rm",
            "xargs -I v command -v rm",
        ] {
            let p = parse(cmd);
            assert_eq!(p.simple_commands[0].command_word(), None, "{cmd}");
            assert!(p.simple_commands[0].wrapper_without_target(), "{cmd}");
        }
    }

    #[test]
    fn env_unsafe_forms_are_not_listings() {
        for cmd in [
            "env -u",
            "env -U X",
            r#"env "-iSrm x""#,
            "env -u $X",
            "xargs env",
            ". env",
            "./env",
        ] {
            let p = parse(cmd);
            assert_eq!(p.simple_commands[0].command_word(), None, "{cmd}");
            assert!(p.simple_commands[0].wrapper_without_target(), "{cmd}");
        }
    }

    // --- `env -S` recurses like `eval` ---

    #[test]
    fn env_split_string_recurses() {
        let p = parse(r#"env -S "rm -rf /outside""#);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("env"));
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf /outside".to_string()]
        );
    }

    #[test]
    fn env_split_string_long_flag_glued_recurses() {
        let p = parse(r#"env --split-string="rm -rf /outside""#);
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf /outside".to_string()]
        );
    }

    // --- `& { ... }` / `. { ... }` script-block call operator ---

    #[test]
    fn ampersand_brace_block_is_one_command_not_a_background_split() {
        let p = parse("& { rm -rf /outside }");
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn dot_brace_block_finds_inner_command() {
        let p = parse(". { rm -rf /outside }");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn ampersand_still_backgrounds_a_plain_command() {
        // Only a *leading* `&` directly opening a block is special;
        // an ordinary trailing background `&` is unaffected.
        let p = parse("sleep 5 &");
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].sep_after, Sep::Background);
    }

    #[test]
    fn ampersand_before_another_command_still_backgrounds() {
        // `&` not immediately followed by `>` is still the background
        // operator, splitting into two simple commands.
        let p = parse("cmd & other");
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(p.simple_commands[0].sep_after, Sep::Background);
        assert_eq!(
            p.simple_commands[1].command_word().as_deref(),
            Some("other")
        );
    }

    // --- `&>`/`&>>` (redirect stdout+stderr) is not the background
    // operator ---

    #[test]
    fn ampersand_greater_than_is_a_redirect_not_background() {
        let p = parse("git diff > out.diff 2>&1 &> both.log");
        // Still just the one simple command; `&>` didn't split it.
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].sep_after, Sep::End);
        assert!(
            p.simple_commands[0]
                .redirect_targets
                .contains(&"both.log".to_string())
        );
    }

    #[test]
    fn ampersand_double_greater_than_is_a_redirect_not_background() {
        let p = parse("git diff &>> both.log");
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(
            p.simple_commands[0].redirect_targets,
            vec!["both.log".to_string()]
        );
    }

    #[test]
    fn ampersand_greater_than_target_gets_command_word_and_backslash_flag() {
        let p = parse(r"git diff HEAD -- x.json &> C:\Users\u\scratch\x.diff");
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
        assert_eq!(
            p.simple_commands[0].redirect_targets,
            vec![r"C:\Users\u\scratch\x.diff".to_string()]
        );
        assert_eq!(p.simple_commands[0].redirect_unquoted_backslash, vec![true]);
    }

    // --- Escaped ordinary characters vs. legitimate POSIX escapes ---

    #[test]
    fn backslash_before_space_is_not_flagged() {
        // `\ ` is a legitimate escaped-space argument, not a Windows
        // path separator Git Bash would drop.
        let p = parse(r"rm my\ file.txt");
        assert!(
            !p.simple_commands[0]
                .words_unquoted_backslash
                .contains(&true)
        );
    }

    #[test]
    fn backslash_before_ordinary_char_is_flagged() {
        let p = parse(r"git diff > C:\Users\x");
        assert_eq!(p.simple_commands[0].redirect_unquoted_backslash, vec![true]);
    }

    // --- `<<` inside arithmetic is a shift operator, not a heredoc ---

    #[test]
    fn dollar_double_paren_shift_is_not_a_heredoc() {
        let p = parse("echo $((2<<3)); rm -rf /outside");
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("echo"));
        assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn assignment_double_paren_shift_is_not_a_heredoc() {
        let p = parse("x=$((2<<3)); rm -rf .git");
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn bare_double_paren_shift_is_not_a_heredoc() {
        // No `$` at all — a standalone `((...))` arithmetic command.
        let p = parse("((2<<3)); rm -rf /outside");
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
    }

    // --- `<<<` (here-string) is never a heredoc ---

    #[test]
    fn herestring_is_not_a_heredoc() {
        let p = parse(r#"cat <<<"hi"; rm -rf .git"#);
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("cat"));
        assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
    }

    // --- Fail closed: an unterminated heredoc marker is not treated as
    // a heredoc at all, so later commands are still parsed rather than
    // silently swallowed. ---

    #[test]
    fn unterminated_heredoc_marker_does_not_swallow_the_rest() {
        let p = parse("cat <<EOF\nrm -rf /outside");
        assert!(
            p.simple_commands
                .iter()
                .any(|c| c.command_word().as_deref() == Some("rm")),
            "simple_commands = {:?}",
            p.simple_commands
        );
    }

    // --- A real heredoc (well-formed, terminator present) is unaffected
    // by either fix. ---

    #[test]
    fn well_formed_heredoc_still_works() {
        let p = parse("cat <<EOF\nrm -rf /outside\nEOF\necho done");
        assert!(
            p.simple_commands
                .iter()
                .all(|c| c.command_word().as_deref() != Some("rm"))
        );
        assert!(
            p.simple_commands
                .iter()
                .any(|c| c.command_word().as_deref() == Some("echo"))
        );
    }

    // --- Quoted grouping tokens (`strip_grouping_tokens` must not strip
    // a `{`/`(`/`}`/`)` that only looks like a grouping token because
    // quote resolution already ran) ---

    #[test]
    fn single_quoted_trailing_paren_not_stripped_as_grouping() {
        let p = parse(r#"echo '$(rm -rf /)'"#);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("echo"));
        assert_eq!(p.simple_commands[0].args(), &["$(rm -rf /)"]);
        assert!(!p.simple_commands[0].grouped);
        assert!(p.simple_commands[0].recurse.is_empty());
    }

    #[test]
    fn double_quoted_trailing_paren_not_stripped_as_grouping() {
        let p = parse(r#"echo "a)""#);
        assert_eq!(p.simple_commands[0].args(), &["a)"]);
        assert!(!p.simple_commands[0].grouped);
    }

    #[test]
    fn unquoted_trailing_paren_is_still_stripped_as_grouping() {
        // Existing behaviour for a *real* unquoted group must survive.
        let p = parse("(rm -rf /outside)");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn scribe_commit_heredoc_with_paren_and_smiley_still_allowed_shape() {
        // The exact shape scribe uses for multi-line commit messages;
        // must still collapse to one `git commit -m ...` command with no
        // `rm` command word ever surfacing, unaffected by either fix.
        let cmd = "git commit -m \"$(cat <<'EOF'\nmsg with 1) and :)\nEOF\n)\"";
        let p = parse(cmd);
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
        assert!(
            p.simple_commands
                .iter()
                .all(|c| c.command_word().as_deref() != Some("rm"))
        );
    }
}

//! Minimal shell/PowerShell tokenizer: enough to split a command line
//! into simple commands, find each one's command word and arguments,
//! collect redirection targets, and pull out text that needs its own
//! recursive check ($(...) contents, `bash -c "..."` style arguments).
//!
//! This is deliberately not a full shell grammar. Known gaps are
//! documented on the functions where they apply and summarised in
//! main.rs's module doc comment.

use std::collections::HashMap;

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
    /// `&&` — the next command runs only if this one succeeds.
    And,
    /// `||` — the next command's execution depends on this one's exit
    /// status.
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
    /// Parallel to `words`: in the Posix dialect, was the corresponding
    /// word's text built from at least one `\` outside any quoting in
    /// front of an ordinary path character? Git Bash drops such a
    /// backslash rather than keeping it as a literal path separator, so
    /// a Windows path (e.g. `C:\Users\u\...`) is not what Bash would
    /// actually pass to the command. `words` has it dropped too, except
    /// in words starting with a drive prefix or `$` — see `decide`'s unquoted-backslash
    /// check, which only applies when `tool_name` is `"Bash"`.
    pub words_unquoted_backslash: Vec<bool>,
    /// Parallel to `words`: the word with those backslashes kept, for
    /// messages.
    pub words_spelled: Vec<String>,
    /// Parallel to `words`: does the word hold a glob character (`*`, `?`,
    /// `[`) outside any quoting or escape, which the shell may expand?
    pub words_unquoted_glob: Vec<bool>,
    /// Targets of `>`/`>>` (and fd-prefixed/`*>` variants) redirects.
    pub redirect_targets: Vec<String>,
    /// Parallel to `redirect_targets`; same meaning as
    /// `words_unquoted_backslash`.
    pub redirect_unquoted_backslash: Vec<bool>,
    /// Parallel to `redirect_targets`; same meaning as `words_spelled`.
    pub redirect_spelled: Vec<String>,
    /// The original text of this simple command, for messages.
    pub raw: String,
    /// Text pulled from this command's own `$(...)`/backtick-less
    /// subshells and `-c`/`-Command`/`/c`/`eval`/`Invoke-Expression`
    /// argument, to be parsed and checked the same way as the
    /// top-level command — with the shell state as of *this*
    /// command's position, not the whole script's.
    pub recurse: Vec<String>,
    /// Parallel to `recurse`: how to read each entry.
    pub recurse_dialects: Vec<Dialect>,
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
    /// Was it found behind a keyword, `!`, `case` pattern or function
    /// header (see `after_keywords`)? The fields above leave those out.
    pub keyword: bool,
}

impl Default for SimpleCommand {
    fn default() -> Self {
        SimpleCommand {
            words: Vec::new(),
            words_unquoted_backslash: Vec::new(),
            words_spelled: Vec::new(),
            words_unquoted_glob: Vec::new(),
            redirect_targets: Vec::new(),
            redirect_unquoted_backslash: Vec::new(),
            redirect_spelled: Vec::new(),
            raw: String::new(),
            recurse: Vec::new(),
            recurse_dialects: Vec::new(),
            sep_before: Sep::Start,
            sep_after: Sep::End,
            grouped: false,
            keyword: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ParsedCommand {
    pub simple_commands: Vec<SimpleCommand>,
    /// Substitutions nest deeper than `MAX_DEPTH`; nothing was parsed.
    pub too_deep: bool,
}

/// How deep substitutions and other recursed command text may nest. A
/// limit is needed because overflowing the stack would let the command
/// through.
pub const MAX_DEPTH: usize = 100;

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
        word.get(..2).unwrap_or(word)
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
/// drops redirects and empty words, and misreads some escapes, so a word a real shell would run may be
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

/// A redirect operator, without any fd prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Redirect {
    /// `>`, `>>`, `>|`, `&>`, `&>>` and `<>`: the word is a file that
    /// gets written or created.
    Write,
    /// `>&`: an fd duplication or close if the word is one (see
    /// `is_fd_word`), else a write to the file of that name.
    Dup,
    /// `<`, `<<`, `<<-`, `<<<` and `<&`: the word is only read.
    Input,
}

/// The redirect operator starting at `chars[i]`, which must be outside
/// any quoting, and its length. Every scanner that cares about redirects
/// goes through here, so they cannot disagree about where one ends.
fn redirect_op(chars: &[char], i: usize) -> Option<(usize, Redirect)> {
    let at = |k: usize| chars.get(i + k).copied();
    match (chars[i], at(1)) {
        ('&', Some('>')) => {
            let len = if at(2) == Some('>') { 3 } else { 2 };
            Some((len, Redirect::Write))
        }
        ('>', Some('>' | '|')) | ('<', Some('>')) => Some((2, Redirect::Write)),
        ('>', Some('&')) => Some((2, Redirect::Dup)),
        ('>', _) => Some((1, Redirect::Write)),
        ('<', Some('<')) => {
            let len = if matches!(at(2), Some('<' | '-')) {
                3
            } else {
                2
            };
            Some((len, Redirect::Input))
        }
        ('<', Some('&')) => Some((2, Redirect::Input)),
        ('<', _) => Some((1, Redirect::Input)),
        _ => None,
    }
}

/// Is `word`, after `>&`, an fd to duplicate or close (`1`, `-`, `3-`)
/// rather than a file name?
pub fn is_fd_word(word: &str) -> bool {
    let digits = word.strip_suffix('-').unwrap_or(word);
    !word.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// The end of an unquoted fd word (see `is_fd_word`) at `chars[i]`, when
/// nothing more is glued to it. The `)` closing a group is not part of
/// it, so that `(cmd 2>&1)` names no file.
fn fd_word_end(chars: &[char], i: usize, dialect: Dialect) -> Option<usize> {
    let mut j = i;
    while chars.get(j).is_some_and(char::is_ascii_digit) {
        j += 1;
    }
    if chars.get(j) == Some(&'-') {
        j += 1;
    }
    let ends = match chars.get(j) {
        None | Some(' ' | '\t' | '<' | '>' | ')') => true,
        Some('}') => dialect != Dialect::Posix,
        Some('`') => dialect == Dialect::Posix,
        Some('&') => chars.get(j + 1) == Some(&'>'),
        _ => false,
    };
    (j > i && ends).then_some(j)
}

/// Is `word`, which runs up to the redirect operator at `chars[i]`, part
/// of that redirect: an fd number, PowerShell's `*`, or Bash's `{name}`
/// (only when written literally)?
fn is_fd_prefix(chars: &[char], i: usize, word: &str, dialect: Dialect) -> bool {
    if word == "*" || (!word.is_empty() && word.chars().all(|c| c.is_ascii_digit())) {
        return true;
    }
    let Some(name) = word.strip_prefix('{').and_then(|w| w.strip_suffix('}')) else {
        return false;
    };
    let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_[]".contains(c));
    let literal = i.checked_sub(word.chars().count()).is_some_and(|start| {
        chars[start..i].iter().copied().eq(word.chars())
            && (start == 0 || matches!(chars[start - 1], ' ' | '\t' | '('))
    });
    dialect == Dialect::Posix && is_name && literal
}

/// Is `s` nothing but complete, plain output redirects (`>f`, `2>> f`,
/// `&>f`, `2>&1`)? Anything else, including one without a target
/// (`env >`) or an input redirect, is not.
fn only_plain_redirects(s: &str) -> bool {
    const BLANK: [char; 2] = [' ', '\t'];
    let mut rest = s.trim_start_matches(BLANK);
    while !rest.is_empty() {
        let op = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        // `&>` takes no fd number.
        if !(op.starts_with('>') || (op == rest && op.starts_with("&>"))) {
            return false;
        }
        let chars: Vec<char> = op.chars().take(3).collect();
        let Some((len, _)) = redirect_op(&chars, 0) else {
            return false;
        };
        // The operator is ASCII, so its length is also a byte offset.
        let after = op[len..].trim_start_matches(BLANK);
        let (target, tail) = after.split_at(after.find(BLANK).unwrap_or(after.len()));
        let placeholder = target.contains("__SUBSH__") || target.contains("__HERESTR__");
        if target.is_empty() || placeholder || !target.chars().all(is_inert) {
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
            let assignments = i;
            while i < words.len() && is_env_assignment(&words[i]) {
                i += 1;
            }
            // What looks like a flag here can't be told from a command.
            if i > assignments && words.get(i).is_some_and(|w| w.starts_with('-')) {
                return Err(());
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

    /// Parallel to `args()`; see `words_spelled`.
    pub fn args_spelled(&self) -> &[String] {
        match self.command_index() {
            Some(i) => &self.words_spelled[i + 1..],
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

    /// `cd <one word>` and nothing else.
    pub fn is_plain_cd(&self) -> bool {
        matches!(&self.words[..], [cd, dir] if cd == "cd" && !dir.starts_with('-'))
            && self.redirect_targets.is_empty()
            && self.recurse.is_empty()
            && !self.grouped
            && !self.keyword
    }

    /// Is this exactly `name=$(mktemp)` or `name=$(mktemp -d)`, the
    /// substitution optionally in double quotes?
    pub fn is_mktemp_assignment(&self, name: &str) -> bool {
        matches!(&self.recurse[..], [r] if r == "mktemp" || r == "mktemp -d")
            && (self.raw == format!("{name}=__SUBSH__")
                || self.raw == format!("{name}=\"__SUBSH__\""))
    }

    /// Does reaching this command mean a caller should stop trusting
    /// locally-assigned shell variables for the rest of the script? A
    /// control keyword (see `is_control_keyword`) or an explicit
    /// `{ }`/`( )` group (see `grouped`) are both constructs this
    /// parser doesn't track the scope or conditional execution of.
    pub fn breaks_local_trust(&self) -> bool {
        self.is_control_keyword() || self.grouped || self.keyword
    }
}

/// Text arguments of `bash -c`, `sh -c`, `powershell -Command`,
/// `pwsh -c`, `cmd /c|/k`, `eval` and `Invoke-Expression`/`iex`
/// invocations, to be checked recursively, each with the dialect it will
/// be read in: that of the shell it is handed to, or `parent` for `eval`
/// and `env -S`.
pub fn shell_recurse_arg(cmd: &SimpleCommand, parent: Dialect) -> Option<(String, Dialect)> {
    let idx = cmd.command_index()?;
    let base = basename_noext(&cmd.words[idx]);
    let rest = &cmd.words[idx + 1..];
    // `eval`/`Invoke-Expression` run the concatenation of all their
    // arguments as a new command, unlike `-c`, which takes exactly one.
    if matches!(base.as_str(), "eval" | "invoke-expression" | "iex") {
        let dialect = if base == "eval" {
            parent
        } else {
            Dialect::PowerShell
        };
        return (!rest.is_empty()).then(|| (rest.join(" "), dialect));
    }
    // `env -S '...'` (see `locate_command`/`env_uses_split_string`).
    if base == "env" {
        return env_split_string_value(rest).map(|v| (v, parent));
    }
    let (flags, dialect): (&[&str], _) = match base.as_str() {
        "bash" | "sh" | "zsh" | "ksh" => (&["-c"], Dialect::Posix),
        "powershell" | "pwsh" => (&["-c", "-command"], Dialect::PowerShell),
        "cmd" => (&["/c", "/k"], Dialect::Cmd),
        _ => return None,
    };
    for (i, w) in rest.iter().enumerate() {
        if flags.iter().any(|f| w.eq_ignore_ascii_case(f)) {
            return rest.get(i + 1).map(|v| (v.clone(), dialect));
        }
    }
    None
}

/// The command in `seg` behind any leading keywords, `!`, `case` pattern
/// or function header, else `seg`. `case` is the number of open `case`s
/// and whether a pattern may come next. Also: was it cut at a `)`? That is
/// a guess, so the caller then judges all of `seg` too.
fn after_keywords<'a>(seg: &'a str, case: &mut (usize, bool), dialect: Dialect) -> (&'a str, bool) {
    const BEFORE: &[&str] = &[
        "if", "then", "elif", "else", "elseif", "while", "until", "do", "coproc",
    ];
    let is = |w: &str| BEFORE.iter().any(|k| w.eq_ignore_ascii_case(k));
    let end = |s: &str| s.find([' ', '\t', '{', '(', '!']).unwrap_or(s.len());
    let (mut cut, mut rest, mut coproc) = (seg, seg, false);
    let (mut paren, mut at_paren) = (None, false);
    // `seg` as characters and where each starts, made once.
    let mut chars: Option<(Vec<char>, Vec<usize>)> = None;
    let mut paren_from = |from: usize| {
        let (chars, at) = chars.get_or_insert_with(|| {
            let (at, chars): (Vec<_>, Vec<_>) = seg.char_indices().unzip();
            (chars, at)
        });
        let i = at.partition_point(|&i| i < from);
        unquoted_paren(chars, i, dialect).map(|i| at[i])
    };
    loop {
        rest = rest.trim_start_matches([' ', '\t', '{', '(']);
        // Each found once per segment, not once per keyword.
        if case.1 {
            let from = seg.len() - rest.len();
            if paren.is_none_or(|p: Option<usize>| p.is_some_and(|p| p < from)) {
                paren = Some(paren_from(from));
            }
            if let Some(Some(p)) = paren
                && seg[p..].starts_with(')')
            {
                case.1 = false;
                let after = seg[p..].trim_start_matches([')', ' ', '\t']);
                (cut, rest, at_paren) = (after, after, true);
                continue;
            }
        }
        let (word, tail) = rest.split_at(end(rest));
        let next = tail.trim_start();
        let name = !word.is_empty() && !word.contains(['=', '$', '\'', '"']);
        if let Some(after) = rest.strip_prefix('!') {
            (cut, rest) = (after, after);
        } else if (is(word) && !next.is_empty())
            || (coproc && next.starts_with('{'))
            || (word == "time" && (next.starts_with(['{', '(', '!']) || is(&next[..end(next)])))
        {
            coproc = word == "coproc";
            (cut, rest) = (tail, tail);
        } else if word == "case"
            && let Some((_, after)) = next.split_once(" in")
        {
            *case = (case.0 + 1, true);
            rest = after.trim_start();
        } else if word == "for"
            && let Some(after) = next[end(next)..].trim_start().strip_prefix("do ")
        {
            (cut, rest) = (after, after);
        } else if word == "function" {
            let after = &next[end(next)..];
            let after = after.trim_start().strip_prefix("()").unwrap_or(after);
            (cut, rest) = (after, after);
        } else if name
            && let Some(after) = next.strip_prefix('(')
            && let Some(after) = after.trim_start().strip_prefix(')')
        {
            (cut, rest) = (after, after);
        } else {
            if word == "esac" {
                case.0 = case.0.saturating_sub(1);
                case.1 = false;
            }
            // `for ((..;..;..)) do X`: the last part of the header.
            if let Some(p) = paren_from(seg.len() - cut.len()).map(|p| p + cut.len() - seg.len())
                && let Some(after) = cut[p..].strip_prefix("))")
                && let Some(after) = after.trim_start().strip_prefix("do")
                && after.starts_with([' ', '\t', '\n', '{'])
            {
                return (after, true);
            }
            return (cut, at_paren);
        }
    }
}

/// Where the first `(` or `)` outside quotes and escapes is in `chars`,
/// read from `i` on.
fn unquoted_paren(chars: &[char], mut i: usize, dialect: Dialect) -> Option<usize> {
    while i < chars.len() {
        match quoted_span(chars, i, dialect) {
            Some(span) => i = span.end,
            None if matches!(chars[i], '(' | ')') => return Some(i),
            None => i += 1,
        }
    }
    None
}

/// The inside of each outermost unquoted `{ }` and `if`/`while`/`until`
/// `( )` in PowerShell text. Nested ones are found when that is parsed.
fn script_blocks(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    let (mut depth, mut start, mut open, mut close) = (0usize, 0, '{', '}');
    while i < chars.len() {
        if let Some(span) = quoted_span(&chars, i, Dialect::PowerShell) {
            i = span.end;
            continue;
        }
        let c = chars[i];
        let condition = || {
            let back = chars[..i].iter().rev().skip_while(|c| c.is_whitespace());
            let back = back.take(5).collect::<String>().to_lowercase();
            ["fi", "elihw", "litnu"].iter().any(|k| back.starts_with(k))
        };
        if depth == 0 && (c == '{' || (c == '(' && condition())) {
            (depth, start, open) = (1, i + 1, c);
            close = if c == '{' { '}' } else { ')' };
        } else if depth > 0 && c == open {
            depth += 1;
        } else if depth > 0 && c == close {
            depth -= 1;
            if depth == 0 {
                out.push(chars[start..i].iter().collect());
            }
        }
        i += 1;
    }
    if depth > 0 {
        out.push(chars[start..].iter().collect());
    }
    out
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
fn strip_grouping_tokens<T>(
    words: &mut Vec<String>,
    flags: &mut Vec<T>,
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
    let mut n = 0;
    while let Some(first) = words.get(n) {
        if leading_quoted.get(n).copied().unwrap_or(false) {
            break;
        }
        // A placeholder (`xargs -I {}`) is never the first word, so a
        // leading `{}`/`()` is an empty group: strip it, or the command
        // after it would pass as its arguments.
        let rest = first.trim_start_matches(['{', '(']);
        let opened = &first[..first.len() - rest.len()];
        let empty = rest.is_empty()
            || (rest == "}" && opened.ends_with('{'))
            || (rest == ")" && opened.ends_with('('))
            || first == "{}"
            || first == "()";
        stripped |= empty || !opened.is_empty();
        if empty {
            n += 1;
            continue;
        }
        if !opened.is_empty() {
            words[n] = rest.to_string();
        }
        break;
    }
    words.drain(..n);
    flags.drain(..n);
    leading_quoted.drain(..n);
    trailing_quoted.drain(..n);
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
        if let Some(shorter) = last.strip_suffix('}').or_else(|| last.strip_suffix(')')) {
            // All of them at once, but an empty group stays.
            let trimmed = last.trim_end_matches(['}', ')']);
            let rest = match trimmed {
                "{" if last.starts_with("{}") => &last[..2],
                "(" if last.starts_with("()") => &last[..2],
                "{" | "(" => shorter,
                _ => trimmed,
            };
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

/// Parse the heredoc operator (`<<` or `<<-`) at `chars[i]` and its
/// delimiter word, which may follow blanks and be wholly or partly
/// quoted (`<<\EOF`, `<<E'O'F`). Returns the index after the word, the
/// word with quoting removed, and whether it was `<<-`. Unquoted, the
/// word may hold only letters, digits, `_`, `-` and `.`, and only a
/// blank, a newline or an operator may follow it: anything else (`<<&1`,
/// `<<$(a)`, `$[1<<a]`) is not taken for a heredoc (fail closed).
///
/// A here-string (`<<<WORD`) and the shift operator inside `((...))`
/// arithmetic must not be passed in.
fn heredoc_marker(chars: &[char], i: usize) -> Option<(usize, String, bool)> {
    let mut j = i + 2;
    let dash = chars.get(j) == Some(&'-');
    if dash {
        j += 1;
    }
    while matches!(chars.get(j), Some(' ' | '\t')) {
        j += 1;
    }
    let mut word = String::new();
    while let Some(&c) = chars.get(j) {
        let quoting = matches!(c, '\'' | '"' | '\\')
            || (c == '$' && matches!(chars.get(j + 1), Some('\'' | '"')));
        if quoting && let Some(span) = quoted_span(chars, j, Dialect::Posix) {
            word.push_str(&span.text);
            j = span.end;
        } else if c.is_alphanumeric() || "_-.".contains(c) {
            word.push(c);
            j += 1;
        } else {
            break;
        }
    }
    let ended = chars.get(j).is_none_or(|&c| " \t\n;|&<>)".contains(c));
    (ended && !word.is_empty()).then_some((j, word, dash))
}

/// Where each line starts and ends, by its text: as it stands (`false`) and
/// without leading tabs (`true`, for `<<-`).
type Lines = HashMap<(bool, String), Vec<(usize, usize)>>;

/// Indexed once: a scan per heredoc without a terminator is quadratic.
fn line_index(chars: &[char]) -> Lines {
    let (mut lines, mut pos) = (Lines::new(), 0);
    for line in chars.split(|&c| c == '\n') {
        let at = (pos, (pos + line.len() + 1).min(chars.len()));
        let line: String = line.iter().collect();
        let untabbed = line.trim_start_matches('\t').to_string();
        lines.entry((true, untabbed)).or_default().push(at);
        lines.entry((false, line)).or_default().push(at);
        pos = at.1;
    }
    lines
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

/// Whose quoting and escaping rules a piece of command text follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// Bash and its relatives: `\` escapes, `` ` `` substitutes.
    Posix,
    /// PowerShell: `\` is always literal, `` ` `` escapes.
    PowerShell,
    /// `cmd /c` text: read like PowerShell, except that `#` starts no
    /// comment.
    Cmd,
}

impl Dialect {
    pub fn from_tool_name(tool_name: &str) -> Self {
        if tool_name == "PowerShell" {
            Dialect::PowerShell
        } else {
            Dialect::Posix
        }
    }
}

/// A quoted string or escape found by `quoted_span`.
struct Span {
    /// Index of the first character after it.
    end: usize,
    /// What it contributes to the word it is part of.
    text: String,
}

/// How many characters the escape starting at `chars[i]`, *inside* a
/// double-quoted string, takes up; `None` if `chars[i]` is just data
/// there. POSIX gives `\` that meaning only before `$`, `` ` ``, `"`,
/// `\` and newline (so `"C:\Users"` keeps its backslashes); PowerShell
/// uses `` ` `` and never `\`.
fn double_quote_escape(chars: &[char], i: usize, dialect: Dialect) -> Option<usize> {
    let next = *chars.get(i + 1)?;
    match dialect {
        Dialect::Posix => {
            (chars[i] == '\\' && matches!(next, '$' | '`' | '"' | '\\' | '\n')).then_some(2)
        }
        Dialect::PowerShell | Dialect::Cmd => {
            let crlf = next == '\r' && chars.get(i + 2) == Some(&'\n');
            (chars[i] == '`').then_some(if crlf { 3 } else { 2 })
        }
    }
}

/// The quoted string or escape starting at `chars[i]`, which must be
/// outside any quotes; `None` if there is none. Every scanner in this
/// module goes through here, so they cannot disagree about where quoted
/// text ends. An unterminated string runs to the end of the text.
///
/// Two Posix cases are not quoting but must be consumed here: `$$` (so
/// that the `'` after it isn't taken for the start of `$'...'`) and a
/// backtick, which contributes nothing, leaving what follows to be read
/// as the command it is.
fn quoted_span(chars: &[char], i: usize, dialect: Dialect) -> Option<Span> {
    let posix = dialect == Dialect::Posix;
    let next = chars.get(i + 1).copied();
    let span = |end: usize, text: String| Some(Span { end, text });
    match chars[i] {
        '\'' => {
            let close = (i + 1..chars.len()).find(|&j| chars[j] == '\'');
            let end = close.unwrap_or(chars.len());
            span(
                close.map_or(end, |j| j + 1),
                chars[i + 1..end].iter().collect(),
            )
        }
        '"' => {
            let mut text = String::new();
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '"' {
                if let Some(len) = double_quote_escape(chars, j, dialect) {
                    // An escaped newline is a line continuation.
                    if !matches!(chars[j + 1], '\n' | '\r') {
                        text.push(chars[j + 1]);
                    }
                    j += len;
                } else {
                    text.push(chars[j]);
                    j += 1;
                }
            }
            span((j + 1).min(chars.len()), text)
        }
        '$' if posix && next == Some('\'') => {
            // As in Bash, find the end first (any `\x` pair is skipped),
            // then decode what lies between.
            let mut j = i + 2;
            while j < chars.len() && chars[j] != '\'' {
                j += if chars[j] == '\\' { 2 } else { 1 };
            }
            let end = j.min(chars.len());
            span(
                (end + 1).min(chars.len()),
                decode_ansi_c(&chars[i + 2..end]),
            )
        }
        '$' if posix && next == Some('"') => {
            let inner = quoted_span(chars, i + 1, dialect)?;
            span(inner.end, inner.text)
        }
        '$' if posix && next == Some('$') => span(i + 2, "$$".to_string()),
        '\\' if posix => match next {
            Some('\n') => span(i + 2, String::new()),
            // Kept, so that `\$TMP` and `\~` are not later expanded.
            Some(c @ ('$' | '~')) => span(i + 2, format!("\\{c}")),
            Some(c) => span(i + 2, c.to_string()),
            None => span(i + 1, "\\".to_string()),
        },
        '`' if posix => span(i + 1, String::new()),
        '`' => match next {
            Some('\n') => span(i + 2, String::new()),
            Some('\r') if chars.get(i + 2) == Some(&'\n') => span(i + 3, String::new()),
            Some(c) => span(i + 2, c.to_string()),
            None => span(i + 1, String::new()),
        },
        _ => None,
    }
}

/// Decode the inside of a `$'...'` string. As in Bash, a NUL ends the
/// value and an unrecognised escape is kept as written.
fn decode_ansi_c(body: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    // Up to `max` digits of `radix` from `body[*i..]`, as a number.
    let number = |i: &mut usize, radix: u32, max: usize| {
        let mut value = None;
        for _ in 0..max {
            let Some(d) = body.get(*i).and_then(|c| c.to_digit(radix)) else {
                break;
            };
            value = Some(value.unwrap_or(0u32).wrapping_mul(radix) + d);
            *i += 1;
        }
        value
    };
    while i < body.len() {
        let c = body[i];
        i += 1;
        if c != '\\' || i >= body.len() {
            out.push(c);
            continue;
        }
        let e = body[i];
        i += 1;
        let decoded = match e {
            'a' => Some('\x07'),
            'b' => Some('\x08'),
            'e' | 'E' => Some('\x1b'),
            'f' => Some('\x0c'),
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            'v' => Some('\x0b'),
            '\\' | '\'' | '"' | '?' => Some(e),
            '0'..='7' => {
                i -= 1;
                number(&mut i, 8, 3).and_then(|v| char::from_u32(v & 0xff))
            }
            'x' => number(&mut i, 16, 2).and_then(char::from_u32),
            'u' => number(&mut i, 16, 4).and_then(char::from_u32),
            'U' => number(&mut i, 16, 8).and_then(char::from_u32),
            'c' => body.get(i).map(|&x| {
                i += 1;
                if x == '?' {
                    '\x7f'
                } else {
                    char::from(x.to_ascii_uppercase() as u8 & 0x1f)
                }
            }),
            _ => None,
        };
        match decoded {
            Some('\0') => break,
            Some(d) => out.push(d),
            None => {
                out.push('\\');
                out.push(e);
            }
        }
    }
    out
}

/// The index of the backtick closing the one at `chars[i]`. As in Bash,
/// quotes and comments in between don't protect it; only `\` does.
fn closing_backtick(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while j < chars.len() {
        match chars[j] {
            '`' => return Some(j),
            '\\' => j += 2,
            _ => j += 1,
        }
    }
    None
}

/// A heredoc whose body starts after the next newline.
struct Heredoc {
    /// Where its operator and word are in the output.
    marker: std::ops::Range<usize>,
    word: String,
    dash: bool,
}

/// The first scan over a command; see `strip_comments_and_heredocs`.
struct Cleaner<'a> {
    chars: &'a [char],
    dialect: Dialect,
    out: String,
    pending: Vec<Heredoc>,
    /// Are comments dropped, or read as ordinary text?
    skip_comments: bool,
    /// How many substitutions the text being scanned is inside.
    depth: usize,
    /// Did that reach `MAX_DEPTH`? The scan then stopped early.
    too_deep: bool,
    /// Was a search for `#>` in vain? A later one would be too.
    no_block_end: bool,
    /// Likewise for `\n'@` and `\n"@`.
    no_here_end: [bool; 2],
    /// See `line_index`.
    lines: Option<Lines>,
}

impl Cleaner<'_> {
    fn copy(&mut self, from: usize, to: usize) {
        let chars = self.chars;
        self.out.extend(&chars[from..to.min(chars.len())]);
    }

    /// Scan unquoted text from `chars[i]`: to the end, or (`in_subst`)
    /// up to the `)` closing the `$(` just before it. Returns where it
    /// stopped.
    fn code(&mut self, mut i: usize, in_subst: bool) -> usize {
        let chars = self.chars;
        let dialect = self.dialect;
        let posix = dialect == Dialect::Posix;
        // Would a `#` here be the first character of a word?
        let mut word_start = true;
        // Open `${`s; blanks and `#` in there are part of the word.
        let mut braces = 0usize;
        // Per open `(`: is it part of a word (`$(`, `<(`), and `braces`
        // outside it.
        let mut parens: Vec<(bool, usize)> = Vec::new();
        let mut depth = 0i32;
        // A `$((` inside double quotes shows only its second `(` here.
        let mut arith_stack: Vec<i32> = if in_subst && chars.get(i) == Some(&'(') {
            vec![1]
        } else {
            Vec::new()
        };
        while i < chars.len() {
            let c = chars[i];
            let next = chars.get(i + 1).copied();
            if posix
                && c == '`'
                && let Some(close) = closing_backtick(chars, i)
            {
                self.backticks(i, close);
                i = close + 1;
                word_start = false;
                continue;
            }
            if c == '"' {
                i = self.double_quoted(i);
                word_start = false;
                continue;
            }
            if posix && c == '$' && next == Some('"') {
                self.out.push(c);
                i += 1;
                continue;
            }
            if !posix
                && c == '@'
                && let Some(quote @ ('\'' | '"')) = next
                && !self.no_here_end[usize::from(quote == '"')]
            {
                let end = [quote, '@'];
                let ends = |&j: &usize| chars[j] == '\n' && chars[j + 1..].starts_with(&end);
                if let Some(end) = (i + 2..chars.len()).find(ends) {
                    self.out.push_str("__HERESTR__");
                    i = end + 3;
                    word_start = false;
                    continue;
                }
                // Searched once per quote: once per `@'` is quadratic.
                self.no_here_end[usize::from(quote == '"')] = true;
            }
            if let Some(span) = quoted_span(chars, i, dialect) {
                // A line continuation leaves the word state as it was.
                if !(matches!(c, '\\' | '`') && matches!(next, Some('\n' | '\r'))) {
                    word_start = false;
                }
                self.copy(i, span.end);
                i = span.end;
                continue;
            }
            if word_start && braces == 0 && self.skip_comments && dialect != Dialect::Cmd {
                if c == '#' {
                    while i < chars.len() && chars[i] != '\n' && (posix || chars[i] != '\r') {
                        i += 1;
                    }
                    continue;
                }
                if !posix && c == '<' && next == Some('#') && !self.no_block_end {
                    if let Some(end) =
                        (i + 2..chars.len()).find(|&j| chars[j..].starts_with(&['#', '>']))
                    {
                        self.out.push(' ');
                        i = end + 2;
                        continue;
                    }
                    self.no_block_end = true;
                }
            }
            if c == '<' && next == Some('<') {
                word_start = false;
                // `<<<` (here-string) or longer: take the whole run, so
                // that its tail isn't read as a heredoc.
                if chars.get(i + 2) == Some(&'<') {
                    while chars.get(i) == Some(&'<') {
                        self.out.push('<');
                        i += 1;
                    }
                    continue;
                }
                if arith_stack.is_empty()
                    && let Some((end, word, dash)) = heredoc_marker(chars, i)
                {
                    let start = self.out.len();
                    self.copy(i, end);
                    let marker = start..self.out.len();
                    self.pending.push(Heredoc { marker, word, dash });
                    i = end;
                    continue;
                }
                self.out.push(c);
                i += 1;
                continue;
            }
            if c == '\n' && !self.pending.is_empty() {
                self.out.push(c);
                i = self.skip_bodies(i + 1);
                word_start = true;
                continue;
            }
            if c == '$' && next == Some('{') {
                braces += 1;
                self.copy(i, i + 2);
                i += 2;
                word_start = false;
                continue;
            }
            word_start = matches!(c, ' ' | '\t' | '\n' | ';' | '|' | '&');
            match c {
                '}' => braces = braces.saturating_sub(1),
                '(' => {
                    let in_word = i > 0 && "$<>@?*+!=".contains(chars[i - 1]);
                    if braces == 0 || in_word {
                        parens.push((in_word, braces));
                        braces = 0;
                        word_start = true;
                        track_arith_paren(c, next, &mut depth, &mut arith_stack);
                    }
                }
                ')' if braces == 0 => {
                    if in_subst && parens.is_empty() {
                        return i;
                    }
                    let (in_word, outer) = parens.pop().unwrap_or_default();
                    braces = outer;
                    word_start = !in_word;
                    track_arith_paren(c, next, &mut depth, &mut arith_stack);
                }
                _ => {}
            }
            self.out.push(c);
            i += 1;
        }
        i
    }

    /// Copy the double-quoted string opening at `chars[i]`, scanning the
    /// substitutions in it as code. Returns the index after it.
    fn double_quoted(&mut self, i: usize) -> usize {
        let chars = self.chars;
        let posix = self.dialect == Dialect::Posix;
        self.out.push('"');
        let mut j = i + 1;
        while j < chars.len() {
            let c = chars[j];
            let next = chars.get(j + 1).copied();
            if let Some(len) = double_quote_escape(chars, j, self.dialect) {
                self.copy(j, j + len);
                j += len;
            } else if posix && c == '$' && next == Some('$') {
                self.copy(j, j + 2);
                j += 2;
            } else if c == '$' && next == Some('(') {
                if self.depth == MAX_DEPTH {
                    self.too_deep = true;
                    return chars.len();
                }
                self.copy(j, j + 2);
                self.depth += 1;
                j = self.code(j + 2, true);
                self.depth -= 1;
                if j < chars.len() {
                    self.out.push(')');
                    j += 1;
                }
            } else if posix
                && c == '`'
                && let Some(close) = closing_backtick(chars, j)
            {
                self.backticks(j, close);
                j = close + 1;
            } else {
                self.out.push(c);
                j += 1;
                if c == '"' {
                    break;
                }
            }
        }
        j
    }

    /// Copy a backtick substitution, scanned as a script of its own, so
    /// that a comment in it ends at the closing backtick.
    fn backticks(&mut self, open: usize, close: usize) {
        if self.depth == MAX_DEPTH {
            self.too_deep = true;
            return;
        }
        let chars = self.chars;
        let mut inner = Cleaner {
            chars: &chars[open + 1..close],
            out: String::new(),
            pending: Vec::new(),
            depth: self.depth + 1,
            no_block_end: false,
            no_here_end: [false; 2],
            lines: None,
            ..*self
        };
        inner.code(0, false);
        self.too_deep |= inner.too_deep;
        self.out.push('`');
        self.out.push_str(&inner.out);
        self.out.push('`');
    }

    /// Skip the bodies of the pending heredocs, in order, starting at
    /// `chars[pos]`. One without a terminator is not a heredoc: it and
    /// those after it are left as they are (fail closed). The operator
    /// and word of the others are replaced, so that reading the output
    /// again, as for a `$(...)`, finds no heredoc there.
    fn skip_bodies(&mut self, mut pos: usize) -> usize {
        let mut found = Vec::new();
        for doc in std::mem::take(&mut self.pending) {
            let chars = self.chars;
            let lines = self.lines.get_or_insert_with(|| line_index(chars));
            // The index after the first line from `pos` that ends the body.
            let end = lines.get(&(doc.dash, doc.word)).and_then(|at| {
                let first = at.partition_point(|&(start, _)| start < pos);
                at.get(first).map(|&(_, end)| end)
            });
            let Some(end) = end else {
                break;
            };
            pos = end;
            found.push(doc.marker);
        }
        for marker in found.into_iter().rev() {
            self.out.replace_range(marker, "<__HEREDOC__");
        }
        pos
    }
}

/// Drop everything that is not a command, so that no later scanner sees
/// it: with `skip_comments`, comments (`#`, and PowerShell's `<# ... #>`;
/// none in `cmd /c` text); always, heredoc bodies and terminators, and
/// PowerShell here-strings (`@'...'@`, `@"..."@`). The rest of a heredoc
/// marker's line is ordinary command text and is kept; the marker itself
/// becomes the input redirect `<__HEREDOC__`. `None` if substitutions
/// nest deeper than `MAX_DEPTH`.
fn strip_comments_and_heredocs(
    chars: &[char],
    dialect: Dialect,
    skip_comments: bool,
) -> Option<String> {
    let mut cleaner = Cleaner {
        chars,
        dialect,
        out: String::new(),
        pending: Vec::new(),
        skip_comments,
        depth: 0,
        too_deep: false,
        no_block_end: false,
        no_here_end: [false; 2],
        lines: None,
    };
    cleaner.code(0, false);
    (!cleaner.too_deep).then_some(cleaner.out)
}

/// Bash text without its comments and heredoc bodies, quotes kept.
pub fn without_heredocs(command: &str) -> Option<String> {
    let chars: Vec<char> = command.chars().collect();
    strip_comments_and_heredocs(&chars, Dialect::Posix, true)
}

/// The Bash text the shell reads as syntax: quoted strings emptied, heredoc
/// bodies and comments gone, `$(...)` bodies appended and read the same
/// way. `None` if nested too deep.
pub fn unquoted_text(command: &str, depth: usize) -> Option<String> {
    if depth > MAX_DEPTH {
        return None;
    }
    let chars: Vec<char> = command.chars().collect();
    let cleaned = strip_comments_and_heredocs(&chars, Dialect::Posix, true)?;
    let (text, inner) = extract_subshells(&cleaned, Dialect::Posix);
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < chars.len() {
        match quoted_span(&chars, i, Dialect::Posix) {
            Some(span) if matches!(chars[i], '\'' | '"' | '$') => {
                out.push_str("\"\"");
                i = span.end;
            }
            span => {
                let end = span.map_or(i + 1, |s| s.end);
                out.extend(&chars[i..end]);
                i = end;
            }
        }
    }
    for body in inner {
        out.push('\n');
        out.push_str(&unquoted_text(&body, depth + 1)?);
    }
    Some(out)
}

/// Replace `$( ... )` with a placeholder word, returning the inner text
/// for recursive checking — whether or not it appears inside a
/// double-quoted word: real shells still perform command substitution
/// there (the `$(...)` opens its own fresh quoting context, so e.g. a
/// nested `"..."` immediately inside it is not part of the same quoted
/// string as the surrounding one — the scan below reads it on its own).
/// Only single quotes, `$'...'` and an escaped `$` make `$(...)`
/// literal data. Backtick command substitution is NOT recursed into
/// (known gap — see lib.rs). `s` must already be free of comments and
/// heredoc bodies, whose parens and quotes would otherwise count.
fn extract_subshells(s: &str, dialect: Dialect) -> (String, Vec<String>) {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut recurse = Vec::new();
    let mut i = 0usize;
    let mut in_double = false;
    while i < chars.len() {
        let c = chars[i];
        // Outside double quotes, take quoted text and escapes whole.
        // `"` (and `$"`) is walked instead: `$(...)` still runs inside.
        let opens_double = c == '"' || (c == '$' && chars.get(i + 1) == Some(&'"'));
        if !in_double
            && !opens_double
            && let Some(span) = quoted_span(&chars, i, dialect)
        {
            out.extend(&chars[i..span.end]);
            i = span.end;
            continue;
        }
        if c == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            let mut depth = 1i32;
            let mut j = i + 2;
            let start = j;
            while j < chars.len() && depth > 0 {
                if let Some(span) = quoted_span(&chars, j, dialect) {
                    j = span.end;
                    continue;
                }
                match chars[j] {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            let end = j.saturating_sub(1).max(start);
            let inner: String = chars[start..end.min(chars.len())].iter().collect();
            recurse.push(inner);
            out.push_str("__SUBSH__");
            i = j;
            continue;
        }
        if in_double && let Some(len) = double_quote_escape(&chars, i, dialect) {
            out.extend(&chars[i..i + len]);
            i += len;
            continue;
        }
        if c == '"' {
            in_double = !in_double;
        }
        out.push(c);
        i += 1;
    }
    (out, recurse)
}

/// Split on top-level `;`, `&&`, `||`, `|`, `&` and newlines, pairing
/// each part with the separator that follows it (`Sep::End` for the
/// last). Redirect operators are kept whole, so the `|` of `>|` and the
/// `&` of `>&` or `&>` don't split.
fn split_simple(s: &str, dialect: Dialect) -> Vec<(String, Sep)> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if let Some(span) = quoted_span(&chars, i, dialect) {
            cur.extend(&chars[i..span.end]);
            i = span.end;
            continue;
        }
        if let Some((len, _)) = redirect_op(&chars, i) {
            cur.extend(&chars[i..i + len]);
            i += len;
            continue;
        }
        match c {
            '\n' | ';' => {
                out.push((std::mem::take(&mut cur), Sep::Sequence));
                i += 1;
            }
            '&' if i + 1 < chars.len() && chars[i + 1] == '&' => {
                out.push((std::mem::take(&mut cur), Sep::And));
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
                let opens_block = chars[i + 1..]
                    .iter()
                    .find(|ch| **ch != ' ' && **ch != '\t')
                    .is_some_and(|ch| *ch == '{' || *ch == '(');
                if cur.trim().is_empty() && opens_block {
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

/// Is `\` immediately followed by `next` a backslash in front of an
/// ordinary path character (ASCII alphanumeric, `.`, `_` or `-`)? Bash
/// drops it, which is what mangles an unquoted Windows path (and what
/// lets `r\m` run `rm`). `\ `, `\;`, `\$`, `\"`, `\\` and the like are
/// deliberate escapes and are not flagged.
fn is_droppable_path_backslash(next: Option<char>) -> bool {
    matches!(next, Some(c) if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

/// Is `word` a drive letter and colon, or does it start with one?
fn starts_with_drive(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.next() == Some(':')
}

/// Does a word, or its value after `=`, begin like a Windows path (`C:`)
/// or a variable (`$X`)? Such a word keeps its droppable backslashes, so
/// the path checks still see its components.
fn keeps_backslashes(word: &str) -> bool {
    let value = word.split_once('=').map_or(word, |(_, v)| v);
    [word, value]
        .iter()
        .any(|w| w.starts_with('$') || starts_with_drive(w))
}

/// A word being tokenized.
#[derive(Default)]
struct WordBuf {
    /// The word as the command will receive it.
    text: String,
    /// Like `text`, but with every unquoted path backslash still there,
    /// for messages.
    spelled: String,
    /// See `SimpleCommand::words_unquoted_backslash`.
    backslash: bool,
    /// See `SimpleCommand::words_unquoted_glob`.
    glob: bool,
    /// Did the first/last character come from inside quotes or an escape?
    leading_quoted: bool,
    trailing_quoted: bool,
}

impl WordBuf {
    fn push(&mut self, s: &str, quoted: bool) {
        if s.is_empty() {
            return;
        }
        if self.text.is_empty() {
            self.leading_quoted = quoted;
        }
        self.trailing_quoted = quoted;
        self.text.push_str(s);
        self.spelled.push_str(s);
    }

    /// Consume the quoted string, escape or plain character at
    /// `chars[*i]`.
    fn read(&mut self, chars: &[char], i: &mut usize, dialect: Dialect) {
        let c = chars[*i];
        let droppable = dialect == Dialect::Posix
            && c == '\\'
            && is_droppable_path_backslash(chars.get(*i + 1).copied());
        // `C:\ ` and a lone `\ ` are read as a path ending in `\`, not
        // as an escaped blank, so that a search from `C:\` or `\` is
        // still recognised.
        let bare_root = dialect == Dialect::Posix
            && c == '\\'
            && matches!(chars.get(*i + 1), Some(' ' | '\t'))
            && (self.text.is_empty() || (self.text.len() == 2 && starts_with_drive(&self.text)));
        if bare_root {
            self.push("\\", false);
            *i += 1;
        } else if droppable {
            let next = chars[*i + 1];
            self.backslash = true;
            if keeps_backslashes(&self.text) {
                self.push(&format!("\\{next}"), false);
            } else {
                self.push(&next.to_string(), false);
                self.spelled.insert(self.spelled.len() - 1, '\\');
            }
            *i += 2;
        } else if let Some(span) = quoted_span(chars, *i, dialect) {
            self.push(&span.text, true);
            *i = span.end;
        } else {
            self.glob |= matches!(c, '*' | '?' | '[');
            self.push(c.encode_utf8(&mut [0; 4]), false);
            *i += 1;
        }
    }
}

/// The word starting at `chars[*i]`, e.g. a redirect target. Like the
/// shell, it ends at a blank or at the next redirect operator.
fn read_word(chars: &[char], i: &mut usize, dialect: Dialect) -> WordBuf {
    let mut word = WordBuf::default();
    while *i < chars.len() && !matches!(chars[*i], ' ' | '\t') && redirect_op(chars, *i).is_none() {
        word.read(chars, i, dialect);
    }
    word
}

/// One simple command's words and redirect targets.
#[derive(Default)]
struct Tokens {
    words: Vec<String>,
    /// Per word: `words_unquoted_backslash`, the spelling and
    /// `words_unquoted_glob`.
    words_backslash: Vec<(bool, String, bool)>,
    words_leading_quoted: Vec<bool>,
    words_trailing_quoted: Vec<bool>,
    redirects: Vec<String>,
    redirects_backslash: Vec<bool>,
    redirects_spelled: Vec<String>,
}

impl Tokens {
    fn end_word(&mut self, cur: &mut WordBuf) {
        let word = std::mem::take(cur);
        if !word.text.is_empty() {
            self.words.push(word.text);
            self.words_backslash
                .push((word.backslash, word.spelled, word.glob));
            self.words_leading_quoted.push(word.leading_quoted);
            self.words_trailing_quoted.push(word.trailing_quoted);
        }
    }

    /// An fd duplication or close, recorded as `&N`.
    fn duplicate(&mut self, fd: &str) {
        self.redirects.push(format!("&{fd}"));
        self.redirects_backslash.push(false);
        self.redirects_spelled.push(format!("&{fd}"));
    }

    fn redirect(&mut self, mut target: WordBuf) {
        // A file whose quoted name starts with `&` must not look like a
        // duplication.
        if target.text.trim_start().starts_with('&') {
            target.text.insert_str(0, "./");
        }
        if !target.text.is_empty() {
            self.redirects.push(target.text);
            self.redirects_backslash.push(target.backslash);
            self.redirects_spelled.push(target.spelled);
        }
    }
}

/// Tokenize one simple command's text into words, pulling redirects (see
/// `redirect_op`) out. The files they write become targets, as do fd
/// duplications (`&1`); input redirection is consumed and discarded (it
/// is not a state-changing concern here).
fn tokenize_simple(s: &str, dialect: Dialect) -> Tokens {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Tokens::default();
    // `leading_quoted`/`trailing_quoted` matter to
    // `strip_grouping_tokens`: the final `)` of `'$(rm -rf /)'` or `"a)"`
    // is quoted data, not a real trailing group.
    let mut cur = WordBuf::default();
    let mut i = 0usize;
    let skip_blanks = |i: &mut usize| {
        while *i < chars.len() && (chars[*i] == ' ' || chars[*i] == '\t') {
            *i += 1;
        }
    };

    while i < chars.len() {
        let c = chars[i];
        if c == ' ' || c == '\t' {
            out.end_word(&mut cur);
            i += 1;
            continue;
        }
        if let Some((len, op)) = redirect_op(&chars, i) {
            if c != '&' && is_fd_prefix(&chars, i, &cur.text, dialect) {
                cur = WordBuf::default();
            } else {
                out.end_word(&mut cur);
            }
            i += len;
            skip_blanks(&mut i);
            if op == Redirect::Dup
                && let Some(end) = fd_word_end(&chars, i, dialect)
            {
                out.duplicate(&chars[i..end].iter().collect::<String>());
                i = end;
                continue;
            }
            let target = read_word(&chars, &mut i, dialect);
            match op {
                Redirect::Input => {}
                Redirect::Dup if is_fd_word(&target.text) => out.duplicate(&target.text),
                Redirect::Dup | Redirect::Write => out.redirect(target),
            }
            continue;
        }
        // A Bash backtick starts or ends a command of its own, so it ends
        // the word it is glued to: ``rm`:` -rf`` must still show `rm`.
        // Not after `=`, where the next word would pose as the command.
        if c == '`' && dialect == Dialect::Posix && !cur.text.contains('=') {
            out.end_word(&mut cur);
            i += 1;
            continue;
        }
        cur.read(&chars, &mut i, dialect);
    }
    out.end_word(&mut cur);
    out
}

/// `parse_reading` with comments skipped.
#[cfg(test)]
fn parse(raw: &str, dialect: Dialect) -> ParsedCommand {
    parse_reading(raw, dialect, true)
}

/// Parse `raw`, reading comments as comments (`skip_comments`) or as
/// ordinary text. Neither reading is right for every command, so
/// `decide` checks both.
pub fn parse_reading(raw: &str, dialect: Dialect, skip_comments: bool) -> ParsedCommand {
    let chars: Vec<char> = raw.chars().collect();
    let Some(stripped) = strip_comments_and_heredocs(&chars, dialect, skip_comments) else {
        return ParsedCommand {
            too_deep: true,
            ..ParsedCommand::default()
        };
    };
    let (sub_stripped, subshell_recurse) = extract_subshells(&stripped, dialect);
    let parts = split_simple(&sub_stripped, dialect);
    let mut simple_commands = Vec::new();
    let mut subshell_idx = 0usize;
    let mut sep_before = Sep::Start;
    let mut case = (0usize, false);
    for (part, sep_after) in parts {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            // `;;` ends a `case` arm, so a pattern may follow.
            case.1 |= case.0 > 0;
            // A line break after `&&`, `||` or `|` continues that list.
            // PowerShell 7 also lets a line start with the `|`.
            if dialect == Dialect::PowerShell
                && sep_after == Sep::Pipe
                && let Some(last) = simple_commands.last_mut()
            {
                let last: &mut SimpleCommand = last;
                last.sep_after = Sep::Pipe;
            }
            let continues = sep_after == Sep::Sequence
                && matches!(sep_before, Sep::And | Sep::Conditional | Sep::Pipe);
            if !continues {
                sep_before = sep_after;
            }
            continue;
        }
        let read = |text: &str| {
            let mut tokens = tokenize_simple(text, dialect);
            let grouped = strip_grouping_tokens(
                &mut tokens.words,
                &mut tokens.words_backslash,
                &mut tokens.words_leading_quoted,
                &mut tokens.words_trailing_quoted,
            );
            (tokens, grouped)
        };
        let (mut raw, at_paren) = after_keywords(trimmed, &mut case, dialect);
        raw = raw.trim();
        let (mut tokens, mut grouped) = read(raw);
        // Nothing to run behind them: judge the whole text, redirects and all.
        if raw != trimmed && matches!(locate_command(&tokens.words, raw), Ok(None)) {
            raw = trimmed;
            (tokens, grouped) = read(raw);
        }
        if tokens.words.is_empty() && tokens.redirects.is_empty() {
            sep_before = sep_after;
            continue;
        }
        let command = |tokens: Tokens, grouped, raw: &str, keyword| {
            let mut words_unquoted_backslash = Vec::new();
            let mut words_spelled = Vec::new();
            let mut words_unquoted_glob = Vec::new();
            for (backslash, spelled, glob) in tokens.words_backslash {
                words_unquoted_backslash.push(backslash);
                words_spelled.push(spelled);
                words_unquoted_glob.push(glob);
            }
            SimpleCommand {
                words: tokens.words,
                words_unquoted_backslash,
                words_spelled,
                words_unquoted_glob,
                redirect_targets: tokens.redirects,
                redirect_unquoted_backslash: tokens.redirects_backslash,
                redirect_spelled: tokens.redirects_spelled,
                raw: raw.to_string(),
                recurse: Vec::new(),
                recurse_dialects: Vec::new(),
                sep_before,
                sep_after,
                grouped,
                keyword,
            }
        };
        if at_paren && raw != trimmed {
            let (whole, grouped) = read(trimmed);
            simple_commands.push(command(whole, grouped, trimmed, true));
        }
        let mut sc = command(tokens, grouped, raw, raw != trimmed);
        if let Some((arg, arg_dialect)) = shell_recurse_arg(&sc, dialect) {
            sc.recurse.push(arg);
            sc.recurse_dialects.push(arg_dialect);
        }
        // `$(...)` placeholders were substituted left-to-right in text
        // order before splitting, so this command's share of
        // `subshell_recurse` is exactly as many entries, taken in
        // order, as it has placeholders in its own text.
        for _ in 0..trimmed.matches("__SUBSH__").count() {
            if let Some(inner) = subshell_recurse.get(subshell_idx) {
                sc.recurse.push(inner.clone());
                sc.recurse_dialects.push(dialect);
            }
            subshell_idx += 1;
        }
        if dialect == Dialect::PowerShell {
            // A block that is the command itself, or what it already
            // recurses into, is not judged twice: that doubles per level.
            let bare = |s: &str| {
                let brace = |c: char| c == '{' || c == '}' || c.is_whitespace();
                s.trim_matches(brace).to_string()
            };
            let mut seen: Vec<String> = sc.recurse.iter().map(|r| bare(r)).collect();
            seen.push(bare(&sc.raw));
            for block in script_blocks(trimmed) {
                if !seen.contains(&bare(&block)) {
                    sc.recurse.push(block);
                    sc.recurse_dialects.push(dialect);
                }
            }
        }
        simple_commands.push(sc);
        sep_before = sep_after;
    }
    ParsedCommand {
        simple_commands,
        too_deep: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_rm_is_data_not_a_command() {
        let p = parse(
            r#"git commit -m "remove rm -rf .git from docs""#,
            Dialect::Posix,
        );
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
        assert_eq!(
            p.simple_commands[0].args(),
            &["commit", "-m", "remove rm -rf .git from docs"]
        );
    }

    #[test]
    fn splits_on_operators_but_not_fd_dup() {
        let p = parse("git status --short 2>&1 && echo done", Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(
            p.simple_commands[0].redirect_targets,
            vec!["&1".to_string()]
        );
        assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("echo"));
    }

    #[test]
    fn heredoc_body_is_not_parsed_as_commands() {
        let p = parse(
            "git commit -m \"$(cat <<'EOF'\nfix: stop rm -rf .git\n\nbody\nEOF\n)\"",
            Dialect::Posix,
        );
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
        let p = parse("echo $(rm -rf /)", Dialect::Posix);
        assert_eq!(p.simple_commands[0].recurse, vec!["rm -rf /".to_string()]);
    }

    #[test]
    fn double_quoted_subshell_recurses() {
        // `$(...)` inside a double-quoted word is still command
        // substitution in real shells; it must be recursed into just
        // like the unquoted form, including a nested `"..."` immediately
        // inside it (its own fresh quoting context).
        let p = parse(
            r#"grep -n foo "$(find / -iname "x.dart" 2>/dev/null | head -1)""#,
            Dialect::Posix,
        );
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
        let p = parse(r#"echo '$(rm -rf /) x'"#, Dialect::Posix);
        assert!(p.simple_commands[0].recurse.is_empty());
        assert_eq!(p.simple_commands[0].args(), &["$(rm -rf /) x"]);
    }

    #[test]
    fn escaped_dollar_before_paren_in_double_quotes_is_not_recursed() {
        // `\$(` inside double quotes is the POSIX escape for a literal
        // `$`, not command substitution.
        let p = parse(r#"echo "\$(rm -rf /)""#, Dialect::Posix);
        assert!(p.simple_commands[0].recurse.is_empty());
    }

    // --- `$(...)`'s paren-depth scan must not count parens inside an
    // embedded heredoc body — the real shell still runs whatever
    // follows the heredoc terminator, inside the same substitution. ---

    #[test]
    fn double_quoted_subshell_heredoc_body_paren_does_not_end_scan_early() {
        let cmd = "x=\"$(cat <<'EOF'\nfix: thanks :)\nEOF\nrm -rf /outside)\"";
        let p = parse(cmd, Dialect::Posix);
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
        let p = parse(cmd, Dialect::Posix);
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
        let p = parse(cmd, Dialect::Posix);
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
        let p = parse(cmd, Dialect::Posix);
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
        // recursed into (that happens in `strip_comments_and_heredocs` on the
        // recursed text, unaffected by this fix, but this confirms the
        // depth fix doesn't drop the closing `)` for the *well-formed*
        // case either).
        let cmd = "git commit -m \"$(cat <<'EOF'\n1) item, :), a stray ( and text like find / or rm -rf\nEOF\n)\"";
        let p = parse(cmd, Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
        assert_eq!(p.simple_commands[0].args(), &["commit", "-m", "__SUBSH__"]);
    }

    #[test]
    fn bash_dash_c_recurses() {
        let p = parse(r#"bash -c "rm -rf build""#, Dialect::Posix);
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf build".to_string()]
        );
    }

    #[test]
    fn env_and_sudo_are_skipped_for_command_word() {
        let p = parse("FOO=bar sudo rm -rf x", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn double_quoted_windows_path_keeps_backslashes() {
        let p = parse(
            r#"tee "C:\Users\u\AppData\Local\Temp\claude\sess\scratchpad\out.txt""#,
            Dialect::Posix,
        );
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("tee"));
        assert_eq!(
            p.simple_commands[0].args(),
            &[r"C:\Users\u\AppData\Local\Temp\claude\sess\scratchpad\out.txt"]
        );
    }

    #[test]
    fn double_quoted_redirect_target_keeps_backslashes() {
        let p = parse(
            r#"git diff > "C:\Users\u\scratchpad\out.diff""#,
            Dialect::Posix,
        );
        assert_eq!(
            p.simple_commands[0].redirect_targets,
            vec![r"C:\Users\u\scratchpad\out.diff".to_string()]
        );
    }

    #[test]
    fn double_quote_escapes_only_the_posix_set() {
        // `\$`, `` \` ``, `\"`, `\\` are real escapes; anything else
        // keeps the backslash.
        let p = parse(r#"echo "a\$b\`c\"d\\e\nf""#, Dialect::Posix);
        assert_eq!(p.simple_commands[0].args(), &[r#"a$b`c"d\e\nf"#]);
    }

    #[test]
    fn pure_assignment_is_tracked_not_a_command() {
        let p = parse("SCRATCH=/tmp/work", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert_eq!(
            p.simple_commands[0].pure_assignments(),
            vec![("SCRATCH".to_string(), "/tmp/work".to_string())]
        );
    }

    #[test]
    fn scoped_assignment_before_a_command_is_not_a_pure_assignment() {
        let p = parse("FOO=bar rm -rf x", Dialect::Posix);
        assert_eq!(p.simple_commands[0].pure_assignments(), Vec::new());
    }

    // --- Grouping (`{ }`/`( )`) ---

    #[test]
    fn brace_group_spaced_strips_to_inner_command() {
        let p = parse("{ rm -rf /outside; }", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn brace_group_glued_leading_strips_to_inner_command() {
        let p = parse("{rm -rf /outside; }", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn paren_group_glued_both_sides_strips_to_inner_command() {
        let p = parse("(rm -rf /outside)", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn paren_group_spaced_strips_to_inner_command() {
        let p = parse("( rm -rf /outside )", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn ungrouped_command_is_not_marked_grouped() {
        let p = parse("rm -rf /outside", Dialect::Posix);
        assert!(!p.simple_commands[0].grouped);
    }

    // --- `eval`/`Invoke-Expression` recurse into their joined args ---

    #[test]
    fn eval_quoted_arg_recurses() {
        let p = parse(r#"eval "rm -rf /outside""#, Dialect::Posix);
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf /outside".to_string()]
        );
    }

    #[test]
    fn eval_unquoted_args_join_and_recurse() {
        let p = parse("eval rm -rf /outside", Dialect::Posix);
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf /outside".to_string()]
        );
    }

    #[test]
    fn invoke_expression_alias_iex_recurses() {
        let p = parse(r#"iex "rm -rf /outside""#, Dialect::Posix);
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf /outside".to_string()]
        );
    }

    // --- Wrapper words ---

    #[test]
    fn xargs_skips_flags_to_find_command() {
        let p = parse("xargs -n1 -I{} rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn timeout_skips_duration_to_find_command() {
        let p = parse("timeout 5 rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn env_skips_i_flag_and_assignments_to_find_command() {
        let p = parse("env -i FOO=bar rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn nice_and_stdbuf_and_builtin_find_inner_command() {
        assert_eq!(
            parse("nice rm -rf /outside", Dialect::Posix).simple_commands[0]
                .command_word()
                .as_deref(),
            Some("rm")
        );
        assert_eq!(
            parse("stdbuf -oL rm -rf /outside", Dialect::Posix).simple_commands[0]
                .command_word()
                .as_deref(),
            Some("rm")
        );
        assert_eq!(
            parse("builtin rm -rf /outside", Dialect::Posix).simple_commands[0]
                .command_word()
                .as_deref(),
            Some("rm")
        );
    }

    #[test]
    fn bare_wrapper_with_no_target_is_reported() {
        let p = parse("sudo", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert!(p.simple_commands[0].wrapper_without_target());
    }

    #[test]
    fn env_with_no_target_is_its_own_command_word() {
        let p = parse("env -i FOO=bar", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("env"));
        assert!(!p.simple_commands[0].wrapper_without_target());
    }

    #[test]
    fn plain_assignment_is_not_a_wrapper_without_target() {
        // A bare `SCRATCH=x` has no command word either, but it's not
        // a wrapper that failed to find its target.
        let p = parse("SCRATCH=x", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert!(!p.simple_commands[0].wrapper_without_target());
    }

    // --- Value-taking wrapper flags (separate word and glued forms) ---

    #[test]
    fn nice_value_flag_separate_word_skips_flag_and_value() {
        let p = parse("nice -n 10 rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert_eq!(p.simple_commands[0].args(), &["-rf", "/outside"]);
    }

    #[test]
    fn nice_value_flag_glued_skips_one_word() {
        let p = parse("nice -n10 rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn env_unset_value_flag_finds_command() {
        let p = parse("env -u NAME rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn timeout_signal_value_flag_then_duration_finds_command() {
        let p = parse("timeout -s KILL 5 rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn timeout_signal_glued_long_flag_then_duration_finds_command() {
        let p = parse("timeout --signal=KILL 5 rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn sudo_user_value_flag_finds_command() {
        let p = parse("sudo -u root rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn xargs_capital_i_value_flag_finds_command_and_keeps_placeholder() {
        let p = parse("xargs -I {} rm -rf {}", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        // The trailing `{}` placeholder must survive intact, not be
        // mistaken for a dangling group delimiter.
        assert_eq!(p.simple_commands[0].args(), &["-rf", "{}"]);
    }

    // --- Fail closed on an unrecognised wrapper flag ---

    #[test]
    fn nice_unrecognised_flag_fails_closed() {
        let p = parse("nice --bogus-flag rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert!(p.simple_commands[0].wrapper_without_target());
    }

    #[test]
    fn sudo_bare_dash_s_denies_no_target() {
        let p = parse("sudo -s", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert!(p.simple_commands[0].wrapper_without_target());
    }

    #[test]
    fn sudo_bare_dash_i_denies_no_target() {
        let p = parse("sudo -i", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word(), None);
        assert!(p.simple_commands[0].wrapper_without_target());
    }

    // --- `command -v`/`-V` lookups and `command -p` ---

    #[test]
    fn command_lookup_is_its_own_command_word() {
        let p = parse("command -v rm npm", Dialect::Posix);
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
            let p = parse(cmd, Dialect::Posix);
            assert_eq!(
                p.simple_commands[0].command_word().as_deref(),
                Some("command"),
                "{cmd}"
            );
        }
    }

    #[test]
    fn command_dash_p_finds_inner_command() {
        let p = parse("command -p rm -rf /outside", Dialect::Posix);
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
            let p = parse(cmd, Dialect::Posix);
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
            let p = parse(cmd, Dialect::Posix);
            assert_eq!(p.simple_commands[0].command_word(), None, "{cmd}");
            assert!(p.simple_commands[0].wrapper_without_target(), "{cmd}");
        }
    }

    // --- `env -S` recurses like `eval` ---

    #[test]
    fn env_split_string_recurses() {
        let p = parse(r#"env -S "rm -rf /outside""#, Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("env"));
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf /outside".to_string()]
        );
    }

    #[test]
    fn env_split_string_long_flag_glued_recurses() {
        let p = parse(r#"env --split-string="rm -rf /outside""#, Dialect::Posix);
        assert_eq!(
            p.simple_commands[0].recurse,
            vec!["rm -rf /outside".to_string()]
        );
    }

    // --- `& { ... }` / `. { ... }` script-block call operator ---

    #[test]
    fn ampersand_brace_block_is_one_command_not_a_background_split() {
        let p = parse("& { rm -rf /outside }", Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn dot_brace_block_finds_inner_command() {
        let p = parse(". { rm -rf /outside }", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn ampersand_still_backgrounds_a_plain_command() {
        // Only a *leading* `&` directly opening a block is special;
        // an ordinary trailing background `&` is unaffected.
        let p = parse("sleep 5 &", Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].sep_after, Sep::Background);
    }

    #[test]
    fn ampersand_before_another_command_still_backgrounds() {
        // `&` not immediately followed by `>` is still the background
        // operator, splitting into two simple commands.
        let p = parse("cmd & other", Dialect::Posix);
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
        let p = parse("git diff > out.diff 2>&1 &> both.log", Dialect::Posix);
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
        let p = parse("git diff &>> both.log", Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(
            p.simple_commands[0].redirect_targets,
            vec!["both.log".to_string()]
        );
    }

    #[test]
    fn ampersand_greater_than_target_gets_command_word_and_backslash_flag() {
        let p = parse(
            r"git diff HEAD -- x.json &> C:\Users\u\scratch\x.diff",
            Dialect::Posix,
        );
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
        let p = parse(r"rm my\ file.txt", Dialect::Posix);
        assert!(
            !p.simple_commands[0]
                .words_unquoted_backslash
                .contains(&true)
        );
    }

    #[test]
    fn backslash_before_ordinary_char_is_flagged() {
        let p = parse(r"git diff > C:\Users\x", Dialect::Posix);
        assert_eq!(p.simple_commands[0].redirect_unquoted_backslash, vec![true]);
    }

    // --- `<<` inside arithmetic is a shift operator, not a heredoc ---

    #[test]
    fn dollar_double_paren_shift_is_not_a_heredoc() {
        let p = parse("echo $((2<<3)); rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("echo"));
        assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn assignment_double_paren_shift_is_not_a_heredoc() {
        let p = parse("x=$((2<<3)); rm -rf .git", Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
    }

    #[test]
    fn bare_double_paren_shift_is_not_a_heredoc() {
        // No `$` at all — a standalone `((...))` arithmetic command.
        let p = parse("((2<<3)); rm -rf /outside", Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
    }

    // --- `<<<` (here-string) is never a heredoc ---

    #[test]
    fn herestring_is_not_a_heredoc() {
        let p = parse(r#"cat <<<"hi"; rm -rf .git"#, Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 2);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("cat"));
        assert_eq!(p.simple_commands[1].command_word().as_deref(), Some("rm"));
    }

    // --- Fail closed: an unterminated heredoc marker is not treated as
    // a heredoc at all, so later commands are still parsed rather than
    // silently swallowed. ---

    #[test]
    fn unterminated_heredoc_marker_does_not_swallow_the_rest() {
        let p = parse("cat <<EOF\nrm -rf /outside", Dialect::Posix);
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
        let p = parse("cat <<EOF\nrm -rf /outside\nEOF\necho done", Dialect::Posix);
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
        let p = parse(r#"echo '$(rm -rf /)'"#, Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("echo"));
        assert_eq!(p.simple_commands[0].args(), &["$(rm -rf /)"]);
        assert!(!p.simple_commands[0].grouped);
        assert!(p.simple_commands[0].recurse.is_empty());
    }

    #[test]
    fn double_quoted_trailing_paren_not_stripped_as_grouping() {
        let p = parse(r#"echo "a)""#, Dialect::Posix);
        assert_eq!(p.simple_commands[0].args(), &["a)"]);
        assert!(!p.simple_commands[0].grouped);
    }

    #[test]
    fn unquoted_trailing_paren_is_still_stripped_as_grouping() {
        // Existing behaviour for a *real* unquoted group must survive.
        let p = parse("(rm -rf /outside)", Dialect::Posix);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
        assert!(p.simple_commands[0].grouped);
    }

    #[test]
    fn scribe_commit_heredoc_with_paren_and_smiley_still_allowed_shape() {
        // The exact shape scribe uses for multi-line commit messages;
        // must still collapse to one `git commit -m ...` command with no
        // `rm` command word ever surfacing, unaffected by either fix.
        let cmd = "git commit -m \"$(cat <<'EOF'\nmsg with 1) and :)\nEOF\n)\"";
        let p = parse(cmd, Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("git"));
        assert!(
            p.simple_commands
                .iter()
                .all(|c| c.command_word().as_deref() != Some("rm"))
        );
    }

    // --- Quoting and escapes, per dialect ---

    fn span(text: &str, dialect: Dialect) -> Option<(usize, String)> {
        let chars: Vec<char> = text.chars().collect();
        quoted_span(&chars, 0, dialect).map(|s| (s.end, s.text))
    }

    #[test]
    fn backslash_escapes_only_in_posix() {
        assert_eq!(span(r"\'x", Dialect::Posix), Some((2, "'".into())));
        assert_eq!(span(r"\'x", Dialect::PowerShell), None);
        assert_eq!(span(r#""a\" x"#, Dialect::Posix), Some((6, "a\" x".into())));
        assert_eq!(
            span(r#""a\" x"#, Dialect::PowerShell),
            Some((4, r"a\".into()))
        );
    }

    #[test]
    fn backtick_escapes_only_in_powershell() {
        assert_eq!(
            span(r#""a`"; b" c"#, Dialect::PowerShell),
            Some((8, "a\"; b".into()))
        );
        assert_eq!(span("`'x", Dialect::Posix), Some((1, String::new())));
        assert_eq!(span("`'x", Dialect::PowerShell), Some((2, "'".into())));
    }

    #[test]
    fn ansi_c_strings_are_decoded() {
        let posix = |s| span(s, Dialect::Posix);
        assert_eq!(posix(r"$'\'' x"), Some((5, "'".into())));
        assert_eq!(
            posix(r"$'\x72\155\u0020\U41\cA\q'").map(|s| s.1),
            Some("rm A\x01\\q".into())
        );
        assert_eq!(posix(r"$'rm\0x'").map(|s| s.1), Some("rm".into()));
        assert_eq!(posix(r#"$"a b""#), Some((6, "a b".into())));
        assert_eq!(posix(r"$$'\'"), Some((2, "$$".into())));
        assert_eq!(span(r"$'x'", Dialect::PowerShell), None);
    }

    #[test]
    fn posix_escapes_are_resolved_into_words() {
        let p = parse(r"A=x\ y r\m a\;b C:\x\y", Dialect::Posix);
        assert_eq!(p.simple_commands.len(), 1);
        assert_eq!(
            p.simple_commands[0].words,
            ["A=x y", "rm", "a;b", r"C:\x\y"]
        );
        assert_eq!(p.simple_commands[0].words_spelled[1], r"r\m");
    }

    #[test]
    fn line_continuation_does_not_split() {
        let p = parse("git log \\\n --oneline", Dialect::Posix);
        assert_eq!(p.simple_commands[0].words, ["git", "log", "--oneline"]);
        let p = parse("git `\r\n push", Dialect::PowerShell);
        assert_eq!(p.simple_commands[0].words, ["git", "push"]);
    }

    #[test]
    fn backticks_bound_quotes_and_words() {
        for cmd in ["`rm -rf .git`", "env rm`:` -rf`:` .git"] {
            let p = parse(cmd, Dialect::Posix);
            assert!(
                p.simple_commands
                    .iter()
                    .any(|c| c.command_word().as_deref() == Some("rm")),
                "{cmd}"
            );
        }
    }

    #[test]
    fn recursed_text_carries_its_own_dialect() {
        for (cmd, parent, child) in [
            ("bash -c x", Dialect::PowerShell, Dialect::Posix),
            ("pwsh -Command x", Dialect::Posix, Dialect::PowerShell),
            ("cmd /c x", Dialect::Posix, Dialect::Cmd),
            ("iex x", Dialect::Posix, Dialect::PowerShell),
            ("eval x", Dialect::Posix, Dialect::Posix),
            ("echo $(x)", Dialect::PowerShell, Dialect::PowerShell),
        ] {
            let p = parse(cmd, parent);
            assert_eq!(p.simple_commands[0].recurse_dialects, [child], "{cmd}");
        }
    }
}

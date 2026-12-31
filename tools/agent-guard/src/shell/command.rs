//! What a `SimpleCommand` says about itself, and the text it hands to another shell.

use super::wrappers::{env_split_string_value, is_env_assignment, locate_command};
use super::{Dialect, Sep, SimpleCommand, basename_noext};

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
pub(super) fn shell_recurse_arg(cmd: &SimpleCommand, parent: Dialect) -> Option<(String, Dialect)> {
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

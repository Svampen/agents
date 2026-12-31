//! Minimal shell/PowerShell tokenizer: enough to split a command line
//! into simple commands, find each one's command word and arguments,
//! collect redirection targets, and pull out text that needs its own
//! recursive check ($(...) contents, `bash -c "..."` style arguments).
//!
//! This is deliberately not a full shell grammar. Known gaps are
//! documented on the functions where they apply and summarised in
//! main.rs's module doc comment.

mod command;
mod grouping;
mod heredoc;
mod quoting;
mod redirect;
mod words;
mod wrappers;

use command::shell_recurse_arg;
use grouping::{after_keywords, script_blocks, strip_grouping_tokens};
use heredoc::strip_comments_and_heredocs;
pub(crate) use heredoc::{unquoted_text, without_heredocs};
#[cfg(test)]
use quoting::quoted_span;
pub(crate) use redirect::is_fd_word;
use words::{Tokens, extract_subshells, split_simple, tokenize_simple};
use wrappers::locate_command;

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
mod tests;

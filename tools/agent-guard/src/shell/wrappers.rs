//! Wrapper words (`sudo`, `env`, `xargs`, ...), their flags, and finding the command word behind them.

use super::basename_noext;
use super::redirect::only_plain_redirects;

pub(super) fn is_env_assignment(w: &str) -> bool {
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
pub(super) fn is_inert(c: char) -> bool {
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
pub(super) fn env_split_string_value(rest: &[String]) -> Option<String> {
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
pub(super) fn locate_command(words: &[String], raw: &str) -> Result<Option<usize>, ()> {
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

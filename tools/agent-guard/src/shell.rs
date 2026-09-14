//! Minimal shell/PowerShell tokenizer: enough to split a command line
//! into simple commands, find each one's command word and arguments,
//! collect redirection targets, and pull out text that needs its own
//! recursive check ($(...) contents, `bash -c "..."` style arguments).
//!
//! This is deliberately not a full shell grammar. Known gaps are
//! documented on the functions where they apply and summarised in
//! main.rs's module doc comment.

/// One command between `;`/`&&`/`||`/`|`/`&`/newline separators.
#[derive(Debug, Clone, Default)]
pub struct SimpleCommand {
    /// All words (env assignments, wrapper programs, command, args),
    /// in order, with quotes resolved and redirections removed.
    pub words: Vec<String>,
    /// Targets of `>`/`>>` (and fd-prefixed/`*>` variants) redirects.
    pub redirect_targets: Vec<String>,
    /// The original text of this simple command, for messages.
    pub raw: String,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedCommand {
    pub simple_commands: Vec<SimpleCommand>,
    /// Text pulled from `$(...)`, backtick-substitution (not handled;
    /// see known gap below) and `-c`/`-Command`/`/c` shell arguments,
    /// to be parsed and checked the same way as the top-level command.
    pub recurse: Vec<String>,
}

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

impl SimpleCommand {
    /// Index into `words` of the actual command, after leading env
    /// assignments and wrapper programs (`sudo`, `env`, `time`, `nohup`,
    /// `xargs`, `exec`, `command`) and PowerShell's `&`/`.` call
    /// operators.
    pub fn command_index(&self) -> Option<usize> {
        let mut i = 0;
        while i < self.words.len() && is_env_assignment(&self.words[i]) {
            i += 1;
        }
        loop {
            if i >= self.words.len() {
                return None;
            }
            if self.words[i] == "&" || self.words[i] == "." {
                i += 1;
                continue;
            }
            let base = basename_noext(&self.words[i]);
            if matches!(
                base.as_str(),
                "sudo" | "command" | "env" | "time" | "nohup" | "xargs" | "exec"
            ) {
                i += 1;
                while i < self.words.len() && is_env_assignment(&self.words[i]) {
                    i += 1;
                }
                continue;
            }
            return Some(i);
        }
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
}

/// Text arguments of `bash -c`, `sh -c`, `powershell -Command`,
/// `pwsh -c`, `cmd /c|/k` invocations, to be checked recursively.
pub fn shell_recurse_arg(cmd: &SimpleCommand) -> Option<String> {
    let idx = cmd.command_index()?;
    let base = basename_noext(&cmd.words[idx]);
    let rest = &cmd.words[idx + 1..];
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

/// Strip heredoc bodies (`<<WORD`, `<<-WORD`, `<<'WORD'`, `<<"WORD"`)
/// and PowerShell here-strings (`@'...'@`, `@"..."@`); their contents
/// are data, not commands. The introducing token is left in place so
/// later tokenization sees `<<EOF` (harmless) but never the body text.
fn strip_heredocs(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::new();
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
                out.push(c);
                i += 1;
                continue;
            }
            if let Some(q) = quote
                && j < chars.len()
                && chars[j] == q
            {
                j += 1;
            }
            out.extend(&chars[i..j]);
            let mut k = j;
            while k < chars.len() && chars[k] != '\n' {
                k += 1;
            }
            if k < chars.len() {
                out.push('\n');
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
            i = terminator_end.unwrap_or(chars.len());
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Replace unquoted `$( ... )` with a placeholder word, returning the
/// inner text for recursive checking. Backtick command substitution is
/// NOT recursed into (known gap — see main.rs); a lone backtick is
/// instead treated as an escape character, matching PowerShell.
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
        if c == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            let mut depth = 1i32;
            let mut j = i + 2;
            let start = j;
            let mut inner_single = false;
            let mut inner_double = false;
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
                    '(' => {
                        depth += 1;
                        j += 1;
                    }
                    ')' => {
                        depth -= 1;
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
        out.push(c);
        i += 1;
    }
    (out, recurse)
}

/// Split on top-level `;`, `&&`, `||`, `|`, `&` and newlines. A bare
/// `&` right after `>` (as in `2>&1`) is kept — it is a redirect
/// duplication target, not the background operator.
fn split_simple(s: &str) -> Vec<String> {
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
                out.push(std::mem::take(&mut cur));
                i += 1;
            }
            '&' if i + 1 < chars.len() && chars[i + 1] == '&' => {
                out.push(std::mem::take(&mut cur));
                i += 2;
            }
            '|' if i + 1 < chars.len() && chars[i + 1] == '|' => {
                out.push(std::mem::take(&mut cur));
                i += 2;
            }
            '|' => {
                out.push(std::mem::take(&mut cur));
                i += 1;
            }
            '&' => {
                if cur.ends_with('>') {
                    cur.push(c);
                } else {
                    out.push(std::mem::take(&mut cur));
                }
                i += 1;
            }
            _ => {
                cur.push(c);
                i += 1;
            }
        }
    }
    out.push(cur);
    out
}

/// Tokenize one simple command's text into words, pulling `>`/`>>`
/// (with optional fd-number/`*` prefix) redirects out as targets.
/// `<`/`<<` are consumed the same way but their targets are discarded
/// (input redirection is not a state-changing concern here).
fn tokenize_simple(s: &str) -> (Vec<String>, Vec<String>) {
    let chars: Vec<char> = s.chars().collect();
    let mut words = Vec::new();
    let mut redirects = Vec::new();
    let mut cur = String::new();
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
                    if chars[*i] == '\\' && *i + 1 < chars.len() {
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

    fn read_word(chars: &[char], i: &mut usize) -> String {
        let mut out = String::new();
        if *i < chars.len() && chars[*i] == '&' {
            out.push('&');
            *i += 1;
            while *i < chars.len() && chars[*i].is_ascii_digit() {
                out.push(chars[*i]);
                *i += 1;
            }
            if out.len() > 1 {
                return out;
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
            out.push(c);
            *i += 1;
        }
        out
    }

    while i < chars.len() {
        let c = chars[i];
        if c == ' ' || c == '\t' {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            i += 1;
            continue;
        }
        if c == '>' || c == '<' {
            let prefix =
                if !cur.is_empty() && (cur.chars().all(|ch| ch.is_ascii_digit()) || cur == "*") {
                    std::mem::take(&mut cur)
                } else {
                    if !cur.is_empty() {
                        words.push(std::mem::take(&mut cur));
                    }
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
            let target = if i < chars.len() {
                read_word(&chars, &mut i)
            } else {
                String::new()
            };
            if op.starts_with('>') && !target.is_empty() {
                redirects.push(target);
            }
            let _ = prefix; // fd number/`*` recorded in op but not needed further
            continue;
        }
        if read_quoted_or_escaped(&chars, &mut i, &mut cur) {
            continue;
        }
        cur.push(c);
        i += 1;
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    (words, redirects)
}

pub fn parse(raw: &str) -> ParsedCommand {
    let stripped = strip_heredocs(raw);
    let (sub_stripped, mut recurse) = extract_subshells(&stripped);
    let parts = split_simple(&sub_stripped);
    let mut simple_commands = Vec::new();
    for part in parts {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (words, redirect_targets) = tokenize_simple(trimmed);
        if words.is_empty() && redirect_targets.is_empty() {
            continue;
        }
        let sc = SimpleCommand {
            words,
            redirect_targets,
            raw: trimmed.to_string(),
        };
        if let Some(arg) = shell_recurse_arg(&sc) {
            recurse.push(arg);
        }
        simple_commands.push(sc);
    }
    ParsedCommand {
        simple_commands,
        recurse,
    }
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
            p.recurse
                .iter()
                .all(|r| !r.contains("rm -rf") || r.contains("cat"))
        );
    }

    #[test]
    fn subshell_recurses() {
        let p = parse("echo $(rm -rf /)");
        assert_eq!(p.recurse, vec!["rm -rf /".to_string()]);
    }

    #[test]
    fn bash_dash_c_recurses() {
        let p = parse(r#"bash -c "rm -rf build""#);
        assert_eq!(p.recurse, vec!["rm -rf build".to_string()]);
    }

    #[test]
    fn env_and_sudo_are_skipped_for_command_word() {
        let p = parse("FOO=bar sudo rm -rf x");
        assert_eq!(p.simple_commands[0].command_word().as_deref(), Some("rm"));
    }
}

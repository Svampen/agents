//! Body templating: one role body renders for Claude Code or OpenCode.
//!
//! Tags: `{{tool:<id>}}`, `{{skein:<x>}}`, `{{hindsight:<x>}}`,
//! `{{hindsight-team:<x>}}` (full tool name in Claude, as `recall` alone would
//! clash with the personal server), `{{harness}}`,
//! `{{instructions}}`, `{{agent}}` (the output agent's own name, a variant's
//! included), inline `{{claude:text}}` / `{{opencode:text}}`, and
//! block markers `{{#claude}}`..`{{/claude}}`, `{{#opencode}}`..`{{/opencode}}`
//! alone on their line (the marker lines are dropped). `{{standing-decisions}}`
//! alone on its line becomes the list from `src/standing-decisions.toml`; it
//! is put in when the role is loaded, before the rendering here.

use anyhow::{Result, bail};

/// MCP server name of the per-project team Hindsight server.
pub const HINDSIGHT_TEAM: &str = "hindsight-team";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Harness {
    Claude,
    OpenCode,
}

/// `(id, Claude Code name, OpenCode name)`; `None` = no counterpart.
const TOOLS: &[(&str, Option<&str>, Option<&str>)] = &[
    ("read", Some("Read"), Some("read")),
    ("glob", Some("Glob"), Some("glob")),
    ("grep", Some("Grep"), Some("grep")),
    ("edit", Some("Edit"), Some("edit")),
    ("write", Some("Write"), Some("write")),
    ("webfetch", Some("WebFetch"), Some("webfetch")),
    ("websearch", Some("WebSearch"), Some("websearch")),
    ("skill", Some("Skill"), Some("skill")),
    ("ask", Some("AskUserQuestion"), Some("question")),
    ("continue", Some("SendMessage"), None),
    ("stop", Some("TaskStop"), None),
    ("monitor", Some("Monitor"), None),
    ("notify", Some("PushNotification"), None),
    ("lsp", Some("LSP"), Some("lsp")),
    ("todo", None, Some("todowrite")),
];

/// Tool ids a role may list in `tools` (plus `shell`).
pub fn is_tool_id(id: &str) -> bool {
    id == "shell" || TOOLS.iter().any(|(i, _, _)| *i == id)
}

/// Claude Code name for a tool id (`shell` is handled by the caller).
pub fn claude_tool(id: &str) -> Option<&'static str> {
    TOOLS.iter().find(|(i, _, _)| *i == id).and_then(|t| t.1)
}

fn tool_name(id: &str, h: Harness) -> Result<&'static str> {
    if id == "shell" {
        bail!("{{{{tool:shell}}}} is not supported");
    }
    let Some((_, c, o)) = TOOLS.iter().find(|(i, _, _)| *i == id) else {
        bail!("unknown tool id '{id}'");
    };
    let name = match h {
        Harness::Claude => *c,
        Harness::OpenCode => *o,
    };
    match name {
        Some(n) => Ok(n),
        None => bail!("tool '{id}' has no counterpart in {}", harness_name(h)),
    }
}

fn harness_name(h: Harness) -> &'static str {
    match h {
        Harness::Claude => "Claude Code",
        Harness::OpenCode => "OpenCode",
    }
}

fn block_marker(line: &str) -> Option<(bool, Harness)> {
    match line.trim() {
        "{{#claude}}" => Some((true, Harness::Claude)),
        "{{/claude}}" => Some((false, Harness::Claude)),
        "{{#opencode}}" => Some((true, Harness::OpenCode)),
        "{{/opencode}}" => Some((false, Harness::OpenCode)),
        _ => None,
    }
}

/// `agent` is the name of the agent file being written (a variant's own name
/// for variants); it is what `{{agent}}` renders to.
pub fn render(body: &str, h: Harness, agent: &str) -> Result<String> {
    let mut out = String::new();
    let mut open: Option<Harness> = None;
    for (n, line) in body.split_inclusive('\n').enumerate() {
        let lineno = n + 1;
        if let Some((start, mh)) = block_marker(line) {
            match (start, open) {
                (true, None) => open = Some(mh),
                (true, Some(_)) => bail!("line {lineno}: nested block"),
                (false, Some(o)) if o == mh => open = None,
                (false, _) => bail!("line {lineno}: mismatched or unopened block end"),
            }
            continue;
        }
        if open.is_some_and(|o| o != h) {
            continue;
        }
        out.push_str(&inline(line, h, agent).map_err(|e| anyhow::anyhow!("line {lineno}: {e}"))?);
    }
    if open.is_some() {
        bail!("unclosed block");
    }
    Ok(out)
}

fn inline(line: &str, h: Harness, agent: &str) -> Result<String> {
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let Some(j) = after.find("}}") else {
            bail!("unterminated tag");
        };
        out.push_str(&tag(&after[..j], h, agent)?);
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

fn tag(t: &str, h: Harness, agent: &str) -> Result<String> {
    let (kind, arg) = match t.split_once(':') {
        Some((k, a)) => (k, Some(a)),
        None => (t, None),
    };
    Ok(match (kind, arg) {
        ("harness", None) => harness_name(h).to_owned(),
        ("agent", None) => agent.to_owned(),
        ("instructions", None) => match h {
            Harness::Claude => "CLAUDE.md",
            Harness::OpenCode => "AGENTS.md",
        }
        .to_owned(),
        ("tool", Some(id)) => tool_name(id, h)?.to_owned(),
        ("skein", Some(x)) if !x.is_empty() => match h {
            Harness::Claude => x.to_owned(),
            Harness::OpenCode => format!("skein_{x}"),
        },
        ("hindsight", Some(x)) if !x.is_empty() => match h {
            Harness::Claude => x.to_owned(),
            Harness::OpenCode => format!("hindsight_{x}"),
        },
        ("hindsight-team", Some(x)) if !x.is_empty() => match h {
            // Full name: a bare `recall` would be ambiguous with the personal server.
            Harness::Claude => format!("mcp__{HINDSIGHT_TEAM}__{x}"),
            Harness::OpenCode => format!("{HINDSIGHT_TEAM}_{x}"),
        },
        ("claude", Some(text)) => {
            if h == Harness::Claude {
                text.to_owned()
            } else {
                String::new()
            }
        }
        ("opencode", Some(text)) => {
            if h == Harness::OpenCode {
                text.to_owned()
            } else {
                String::new()
            }
        }
        _ => bail!("unknown tag '{{{{{t}}}}}'"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Harness::{Claude, OpenCode};

    fn render(body: &str, h: Harness) -> Result<String> {
        super::render(body, h, "coder")
    }

    #[test]
    fn agent_renders_the_passed_name() {
        for h in [Claude, OpenCode] {
            assert_eq!(
                super::render("I am {{agent}}.", h, "director-opus").unwrap(),
                "I am director-opus."
            );
        }
    }

    #[test]
    fn tool_names_per_harness() {
        assert_eq!(render("{{tool:ask}}", Claude).unwrap(), "AskUserQuestion");
        assert_eq!(render("{{tool:ask}}", OpenCode).unwrap(), "question");
        assert_eq!(render("{{tool:lsp}}", Claude).unwrap(), "LSP");
    }

    #[test]
    fn harness_only_tool_is_an_error_in_the_other_harness() {
        assert!(render("{{tool:stop}}", OpenCode).is_err());
        assert!(render("{{tool:todo}}", Claude).is_err());
        assert_eq!(render("{{tool:todo}}", OpenCode).unwrap(), "todowrite");
    }

    #[test]
    fn harness_only_tool_allowed_inside_its_block() {
        let b = "{{#claude}}\nuse {{tool:stop}}\n{{/claude}}\n";
        assert_eq!(render(b, Claude).unwrap(), "use TaskStop\n");
        assert_eq!(render(b, OpenCode).unwrap(), "");
    }

    #[test]
    fn shell_and_unknown_tools_rejected() {
        assert!(render("{{tool:shell}}", Claude).is_err());
        assert!(render("{{tool:nope}}", Claude).is_err());
    }

    #[test]
    fn skein_and_hindsight_prefixes() {
        assert_eq!(render("{{skein:get_diff}}", Claude).unwrap(), "get_diff");
        assert_eq!(
            render("{{skein:get_diff}}", OpenCode).unwrap(),
            "skein_get_diff"
        );
        assert_eq!(render("{{hindsight:recall}}", Claude).unwrap(), "recall");
        assert_eq!(
            render("{{hindsight:recall}}", OpenCode).unwrap(),
            "hindsight_recall"
        );
    }

    #[test]
    fn hindsight_team_prefixes() {
        assert_eq!(
            render("{{hindsight-team:recall}}", Claude).unwrap(),
            "mcp__hindsight-team__recall"
        );
        assert_eq!(
            render("{{hindsight-team:recall}}", OpenCode).unwrap(),
            "hindsight-team_recall"
        );
        assert!(render("{{hindsight-team:}}", Claude).is_err());
    }

    #[test]
    fn harness_and_instructions() {
        let b = "{{harness}} reads {{instructions}}";
        assert_eq!(render(b, Claude).unwrap(), "Claude Code reads CLAUDE.md");
        assert_eq!(render(b, OpenCode).unwrap(), "OpenCode reads AGENTS.md");
    }

    #[test]
    fn inline_harness_text() {
        let b = "a {{claude:X}}{{opencode:Y}} b";
        assert_eq!(render(b, Claude).unwrap(), "a X b");
        assert_eq!(render(b, OpenCode).unwrap(), "a Y b");
    }

    #[test]
    fn block_markers_leave_no_blank_line() {
        let b = "a\n{{#opencode}}\nonly oc\n{{/opencode}}\nb\n{{#claude}}\nonly cc\n{{/claude}}\n";
        assert_eq!(render(b, Claude).unwrap(), "a\nb\nonly cc\n");
        assert_eq!(render(b, OpenCode).unwrap(), "a\nonly oc\nb\n");
    }

    #[test]
    fn errors() {
        assert!(render("{{bogus}}", Claude).is_err());
        assert!(render("{{harness:x}}", Claude).is_err());
        assert!(render("{{agent:x}}", Claude).is_err());
        assert!(render("{{#claude}}\nx\n", Claude).is_err());
        assert!(render("x\n{{/claude}}\n", Claude).is_err());
        assert!(
            render(
                "{{#claude}}\n{{#opencode}}\n{{/opencode}}\n{{/claude}}\n",
                Claude
            )
            .is_err()
        );
        assert!(render("{{#claude}}\nx\n{{/opencode}}\n", Claude).is_err());
        assert!(render("{{tool:read", Claude).is_err());
    }

    #[test]
    fn plain_text_is_verbatim() {
        let b = "no tags { here }\n\n  indented\n";
        assert_eq!(render(b, Claude).unwrap(), b);
    }
}

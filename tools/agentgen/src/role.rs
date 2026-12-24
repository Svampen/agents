//! Harness-neutral role source: `agents/src/roles/<role>.md`, TOML
//! frontmatter between `+++` lines followed by a templated body.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::template::{self, Harness};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
    None,
    Readonly,
    Build,
    Git,
    Full,
    Tally,
}

impl Shell {
    /// Name of the OpenCode bash policy in permissions.toml.
    pub fn policy_name(self) -> &'static str {
        match self {
            Shell::None => "none",
            Shell::Readonly => "readonly",
            Shell::Build => "build",
            Shell::Git => "git",
            Shell::Full => "full",
            Shell::Tally => "tally",
        }
    }

    /// agent-guard mode, for the policies that install the hook.
    fn guard_mode(self) -> Option<&'static str> {
        match self {
            Shell::Readonly => Some("readonly"),
            Shell::Build => Some("build"),
            Shell::Git => Some("git"),
            Shell::Tally => Some("tally"),
            Shell::None | Shell::Full => None,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct ClaudeExtra {
    pub model: Option<String>,
    /// Further frontmatter keys, emitted after `color` in key order.
    #[serde(flatten)]
    pub extra: BTreeMap<String, String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenCodeExtra {
    #[serde(default)]
    pub permission: toml::Table,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frontmatter {
    name: String,
    description: String,
    color: String,
    mode: String,
    #[serde(default)]
    tools: Vec<String>,
    #[serde(default = "default_shell")]
    shell: Shell,
    #[serde(default)]
    subagents: Vec<String>,
    #[serde(default)]
    skein: Vec<String>,
    #[serde(default)]
    hindsight: Vec<String>,
    #[serde(default)]
    hindsight_team: Vec<String>,
    #[serde(default)]
    mcp: Vec<String>,
    #[serde(default)]
    claude: ClaudeExtra,
    #[serde(default)]
    opencode: OpenCodeExtra,
}

fn default_shell() -> Shell {
    Shell::None
}

#[derive(Debug)]
pub struct Role {
    pub name: String,
    pub description: String,
    pub color: String,
    pub mode: String,
    pub tools: Vec<String>,
    pub shell: Shell,
    pub subagents: Vec<String>,
    pub skein: Vec<String>,
    pub hindsight: Vec<String>,
    /// Tools of the per-project team Hindsight server (`HINDSIGHT_TEAM`).
    pub hindsight_team: Vec<String>,
    /// Whole project MCP servers the role may use, by server key.
    pub mcp: Vec<String>,
    pub claude: ClaudeExtra,
    pub opencode: OpenCodeExtra,
    pub body: String,
}

impl Role {
    pub fn parse(text: &str) -> Result<Role> {
        let text = text.replace("\r\n", "\n");
        let rest = text
            .strip_prefix("+++\n")
            .context("role must start with a '+++' frontmatter line")?;
        let (fm, body) = rest
            .split_once("\n+++\n")
            .context("role frontmatter is not closed by a '+++' line")?;
        let f: Frontmatter = toml::from_str(fm).context("role frontmatter")?;
        for t in &f.tools {
            if !template::is_tool_id(t) {
                bail!("unknown tool id '{t}'");
            }
        }
        if !matches!(f.mode.as_str(), "primary" | "subagent") {
            bail!("mode must be 'primary' or 'subagent', got '{}'", f.mode);
        }
        let has_shell = f.tools.iter().any(|t| t == "shell");
        if has_shell != (f.shell != Shell::None) {
            bail!("'shell' in tools and a shell policy other than 'none' must go together");
        }
        for s in &f.mcp {
            if s.is_empty()
                || !s
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                || s.contains("__")
            {
                bail!("invalid mcp server name '{s}': use [A-Za-z0-9_-], non-empty, no '__'");
            }
        }
        Ok(Role {
            name: f.name,
            description: f.description,
            color: f.color,
            mode: f.mode,
            tools: f.tools,
            shell: f.shell,
            subagents: f.subagents,
            skein: f.skein,
            hindsight: f.hindsight,
            hindsight_team: f.hindsight_team,
            mcp: f.mcp,
            claude: f.claude,
            opencode: f.opencode,
            body: body.to_owned(),
        })
    }

    /// Claude Code frontmatter as ordered `key -> value` lines.
    pub fn claude_frontmatter(&self) -> Vec<(String, String)> {
        let mut tools: Vec<String> = Vec::new();
        for id in &self.tools {
            if id == "shell" {
                tools.push("Bash".into());
                tools.push("PowerShell".into());
            } else if let Some(n) = template::claude_tool(id) {
                tools.push(n.into());
            }
        }
        // Claude Code loads MCP tool definitions upfront unless ToolSearch is
        // available; list it for every role that has any MCP entry.
        if !self.skein.is_empty()
            || !self.hindsight.is_empty()
            || !self.hindsight_team.is_empty()
            || !self.mcp.is_empty()
        {
            tools.push("ToolSearch".into());
        }
        tools.extend(
            self.skein
                .iter()
                .map(|x| format!("mcp__plugin_skein_api__{x}")),
        );
        tools.extend(
            self.hindsight
                .iter()
                .map(|x| format!("mcp__hindsight__{x}")),
        );
        tools.extend(
            self.hindsight_team
                .iter()
                .map(|x| format!("mcp__{}__{x}", template::HINDSIGHT_TEAM)),
        );
        tools.extend(self.mcp.iter().map(|x| format!("mcp__{x}__*")));
        if !self.subagents.is_empty() {
            tools.push(format!("Agent({})", self.subagents.join(", ")));
        }

        let mut fm = vec![
            ("name".to_owned(), self.name.clone()),
            ("description".to_owned(), self.description.clone()),
            ("tools".to_owned(), tools.join(", ")),
        ];
        if let Some(m) = &self.claude.model {
            fm.push(("model".to_owned(), m.clone()));
        }
        fm.push(("color".to_owned(), self.color.clone()));
        for (k, v) in &self.claude.extra {
            fm.push((k.clone(), v.clone()));
        }
        if let Some(mode) = self.shell.guard_mode() {
            fm.push((
                "hooks".to_owned(),
                format!(
                    "{{\"PreToolUse\": [{{\"matcher\": \"Bash|PowerShell\", \"hooks\": [{{\"type\": \"command\", \"command\": \"~/.claude/agents/bin/agent-guard {mode}\"}}]}}]}}"
                ),
            ));
        }
        fm
    }

    pub fn render_body(&self, h: Harness, agent: &str) -> Result<String> {
        template::render(&self.body, h, agent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "+++\nname = \"x\"\ndescription = \"d: with colon\"\ncolor = \"red\"\nmode = \"subagent\"\ntools = [\"read\", \"shell\", \"stop\"]\nshell = \"build\"\nsubagents = [\"a\", \"b\"]\nskein = [\"get_diff\"]\nhindsight = [\"recall\"]\n[claude]\nmodel = \"sonnet\"\n+++\n\nbody\n";

    #[test]
    fn claude_frontmatter_order_and_tools() {
        let r = Role::parse(SRC).unwrap();
        let fm = r.claude_frontmatter();
        let keys: Vec<_> = fm.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            keys,
            ["name", "description", "tools", "model", "color", "hooks"]
        );
        assert_eq!(
            fm[2].1,
            "Read, Bash, PowerShell, TaskStop, ToolSearch, mcp__plugin_skein_api__get_diff, mcp__hindsight__recall, Agent(a, b)"
        );
        assert!(fm[5].1.ends_with("agent-guard build\"}]}]}"));
        assert_eq!(r.body, "\nbody\n");
    }

    #[test]
    fn mcp_servers_in_tools_before_agent() {
        let src = SRC.replace(
            "hindsight = [\"recall\"]\n",
            "hindsight = [\"recall\"]\nmcp = [\"pixellab\", \"retro-diffusion\"]\n",
        );
        let r = Role::parse(&src).unwrap();
        let tools = &r.claude_frontmatter()[2].1;
        assert!(tools.ends_with(
            "mcp__hindsight__recall, mcp__pixellab__*, mcp__retro-diffusion__*, Agent(a, b)"
        ));
        let none = Role::parse(SRC).unwrap().claude_frontmatter();
        assert!(!none[2].1.contains("mcp__pixellab"));
    }

    #[test]
    fn hindsight_team_in_tools_after_hindsight() {
        let src = SRC.replace(
            "hindsight = [\"recall\"]\n",
            "hindsight = [\"recall\"]\nhindsight_team = [\"recall\", \"retain\"]\nmcp = [\"pixellab\"]\n",
        );
        let r = Role::parse(&src).unwrap();
        assert_eq!(r.hindsight_team, ["recall", "retain"]);
        assert!(r.claude_frontmatter()[2].1.ends_with(
            "mcp__hindsight__recall, mcp__hindsight-team__recall, mcp__hindsight-team__retain, mcp__pixellab__*, Agent(a, b)"
        ));
        // Alone, the key still triggers ToolSearch.
        let only = SRC.replace("skein = [\"get_diff\"]\n", "").replace(
            "hindsight = [\"recall\"]\n",
            "hindsight_team = [\"recall\"]\n",
        );
        let tools = &Role::parse(&only).unwrap().claude_frontmatter()[2].1;
        assert!(tools.contains("ToolSearch") && tools.contains("mcp__hindsight-team__recall"));
    }

    #[test]
    fn toolsearch_only_with_mcp_entries() {
        let src = SRC
            .replace("skein = [\"get_diff\"]\n", "")
            .replace("hindsight = [\"recall\"]\n", "");
        let r = Role::parse(&src).unwrap();
        assert!(!r.claude_frontmatter()[2].1.contains("ToolSearch"));
        let with_mcp = src.replace("[claude]", "mcp = [\"godot\"]\n[claude]");
        let t = Role::parse(&with_mcp).unwrap().claude_frontmatter()[2]
            .1
            .clone();
        assert!(t.contains("TaskStop, ToolSearch, mcp__godot__*"));
    }

    #[test]
    fn claude_ai_connector_in_claude_tools() {
        let src = SRC.replace(
            "hindsight = [\"recall\"]
",
            "hindsight = [\"recall\"]
mcp = [\"claude_ai_Miro\"]
",
        );
        let r = Role::parse(&src).unwrap();
        assert!(
            r.claude_frontmatter()[2]
                .1
                .contains("mcp__claude_ai_Miro__*")
        );
    }

    #[test]
    fn claude_in_chrome_in_claude_tools() {
        let src = SRC.replace(
            "hindsight = [\"recall\"]
",
            "hindsight = [\"recall\"]
mcp = [\"claude-in-chrome\"]
",
        );
        let r = Role::parse(&src).unwrap();
        assert!(
            r.claude_frontmatter()[2]
                .1
                .contains("mcp__claude-in-chrome__*")
        );
    }

    #[test]
    fn rejects_bad_mcp_names() {
        for bad in ["", "a b", "a__b", "a.b", "a*"] {
            let src = SRC.replace(
                "hindsight = [\"recall\"]\n",
                &format!("hindsight = [\"recall\"]\nmcp = [\"{bad}\"]\n"),
            );
            assert!(Role::parse(&src).is_err(), "accepted '{bad}'");
        }
    }

    #[test]
    fn no_hook_for_full_and_no_model_when_unset() {
        let full = SRC
            .replace("\"build\"", "\"full\"")
            .replace("[claude]\nmodel = \"sonnet\"\n", "");
        let fm = Role::parse(&full).unwrap().claude_frontmatter();
        assert!(!fm.iter().any(|(k, _)| k == "hooks" || k == "model"));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(Role::parse(&SRC.replace("color", "colour")).is_err());
        assert!(Role::parse(&SRC.replace("\"read\"", "\"nope\"")).is_err());
        assert!(Role::parse(&SRC.replace("shell = \"build\"", "shell = \"none\"")).is_err());
        assert!(Role::parse(&SRC.replace("\"subagent\"", "\"x\"")).is_err());
        assert!(Role::parse(&SRC.replace("shell = \"build\"", "shell = \"bogus\"")).is_err());
        assert!(Role::parse("---\nname: x\n---\n").is_err());
        assert!(Role::parse(&SRC.replace("[claude]", "[opencode]\nbogus = 1\n[claude]")).is_err());
    }
}

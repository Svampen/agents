//! The standing decisions (`src/standing-decisions.toml`): parsed, checked and
//! rendered as the list that replaces the [`TAG`] line in a role body. The
//! rules for changing the file are in `docs/standing-decisions.md`.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

/// Stands alone on its line in a role body.
pub const TAG: &str = "{{standing-decisions}}";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    #[expect(dead_code, reason = "a sweep record, never rendered")]
    swept_through: Option<String>,
    #[serde(default)]
    line: Vec<Line>,
    #[serde(default)]
    retired: Vec<Retired>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "the records are required but never rendered")]
struct Line {
    id: String,
    tier: i64,
    text: String,
    basis: String,
    accepted: String,
    strikes: Vec<String>,
}

/// A [`Line`]'s fields plus why it left; serde cannot combine `flatten` with
/// `deny_unknown_fields`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "the records are required but never rendered")]
struct Retired {
    id: String,
    tier: i64,
    text: String,
    basis: String,
    accepted: String,
    strikes: Vec<String>,
    retired: String,
    reason: String,
}

/// Reads `path` and renders its active lines.
pub fn load(path: &Path) -> Result<String> {
    let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    render(&text).with_context(|| format!("parse {}", path.display()))
}

/// One `- <id> (tier <n>): <text>` per active line, in file order.
pub fn render(source: &str) -> Result<String> {
    let source: Source = toml::from_str(source)?;
    let active = source.line.iter().map(|l| (&l.id, l.tier, &l.text));
    let retired = source.retired.iter().map(|r| (&r.id, r.tier, &r.text));
    let mut ids = BTreeSet::new();
    for (id, tier, text) in active.chain(retired) {
        if !ids.insert(id) {
            bail!("duplicate id '{id}'");
        }
        if !(1..=3).contains(&tier) {
            bail!("{id}: tier must be 1, 2 or 3, got {tier}");
        }
        if text.trim().is_empty() || text.contains(['\n', '\r']) || text.contains("{{") {
            bail!("{id}: text must be one non-empty line without '{{{{'");
        }
    }
    let lines: Vec<String> = source
        .line
        .iter()
        .map(|l| format!("- {} (tier {}): {}", l.id, l.tier, l.text))
        .collect();
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "[[line]]\nid = \"SD-01\"\ntier = 2\ntext = \"Do it.\"\nbasis = \"3 for\"\naccepted = \"2001-02-03\"\nstrikes = [\"2002-03-04\"]\n";

    fn retired(id: &str) -> String {
        LINE.replace("[[line]]", "[[retired]]")
            .replace("SD-01", id)
            .replace("Do it.", "Gone.")
            + "retired = \"2003-04-05\"\nreason = \"stale\"\n"
    }

    #[test]
    fn renders_only_id_tier_and_text_of_active_lines() {
        let second = LINE
            .replace("SD-01", "SD-00")
            .replace("tier = 2", "tier = 3");
        let source = format!(
            "swept_through = \"2004-05-06\"\n{LINE}{second}{}",
            retired("SD-02")
        );
        assert_eq!(
            render(&source).unwrap(),
            "- SD-01 (tier 2): Do it.\n- SD-00 (tier 3): Do it."
        );
    }

    #[test]
    fn rejects_bad_sources() {
        let fails = |source: String, want: &str| {
            let err = format!("{:#}", render(&source).expect_err(&source));
            assert!(err.contains(want), "{source}: {err}");
        };
        fails(format!("{LINE}{LINE}"), "duplicate id");
        fails(format!("{LINE}{}", retired("SD-01")), "duplicate id");
        for tier in ["0", "4"] {
            fails(
                LINE.replace("tier = 2", &format!("tier = {tier}")),
                "tier must be",
            );
        }
        for text in ["", "  ", "a\\nb", "a {{tool:ask}}"] {
            fails(LINE.replace("Do it.", text), "text must be");
        }
        fails(format!("{LINE}extra = 1\n"), "unknown field");
        fails(format!("extra = 1\n{LINE}"), "unknown field");
        for field in ["id", "tier", "text", "basis", "accepted", "strikes"] {
            let without: String = LINE
                .lines()
                .filter(|l| !l.starts_with(&format!("{field} =")))
                .map(|l| format!("{l}\n"))
                .collect();
            fails(without, "missing field");
        }
        for field in ["retired", "reason"] {
            let without: String = retired("SD-02")
                .lines()
                .filter(|l| !l.starts_with(&format!("{field} =")))
                .map(|l| format!("{l}\n"))
                .collect();
            fails(without, "missing field");
        }
    }
}

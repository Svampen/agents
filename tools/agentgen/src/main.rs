//! agentgen — stamps the installed Claude Code agent files from
//! templates, so one prompt body can ship as several variants that
//! differ only in frontmatter (model, effort, name).
//!
//! Layout:
//!   agents/src/claude/<name>.md      template: YAML frontmatter + body
//!   agents/src/claude/variants.toml  extra variants derived from a template
//!   agents/claude/<name>.md          generated; this is what ~/.claude/agents links to
//!
//! Every template is emitted as-is under its own name, then each
//! variant is emitted with the listed frontmatter keys replaced or
//! appended. Frontmatter is handled line by line (`key: value`), no
//! YAML library: the fields Claude Code reads are flat scalars.
//!
//!   cargo run -p agentgen            # regenerate agents/claude
//!   cargo run -p agentgen -- --check # exit 1 if agents/claude is stale

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Variants {
    #[serde(default)]
    variant: Vec<Variant>,
}

#[derive(Debug, Deserialize)]
struct Variant {
    /// Output agent name (file stem and `name:` field).
    name: String,
    /// Template to derive from (file stem under agents/src/claude).
    from: String,
    /// Frontmatter keys to set; replaces an existing line or appends.
    #[serde(default)]
    set: BTreeMap<String, String>,
    /// Frontmatter keys to drop.
    #[serde(default)]
    unset: Vec<String>,
}

struct Template {
    frontmatter: Vec<(String, String)>,
    body: String,
}

fn parse(text: &str) -> Result<Template> {
    let text = text.replace("\r\n", "\n");
    let rest = text
        .strip_prefix("---\n")
        .context("template must start with a '---' frontmatter line")?;
    let (fm, body) = rest
        .split_once("\n---\n")
        .context("template frontmatter is not closed by a '---' line")?;
    let mut frontmatter = Vec::new();
    for line in fm.lines() {
        let Some((k, v)) = line.split_once(':') else {
            bail!("frontmatter line without 'key: value': {line:?}");
        };
        frontmatter.push((k.trim().to_owned(), v.trim().to_owned()));
    }
    Ok(Template {
        frontmatter,
        body: body.to_owned(),
    })
}

fn render(t: &Template) -> String {
    let mut out = String::from("---\n");
    for (k, v) in &t.frontmatter {
        out.push_str(k);
        out.push_str(": ");
        out.push_str(v);
        out.push('\n');
    }
    out.push_str("---\n");
    out.push_str(&t.body);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn apply(base: &Template, v: &Variant) -> Template {
    let mut fm: Vec<(String, String)> = base
        .frontmatter
        .iter()
        .filter(|(k, _)| !v.unset.contains(k))
        .cloned()
        .collect();
    let mut sets = v.set.clone();
    sets.insert("name".into(), v.name.clone());
    for (k, val) in &mut fm {
        if let Some(new) = sets.remove(k) {
            *val = new;
        }
    }
    for (k, val) in sets {
        fm.push((k, val));
    }
    Template {
        frontmatter: fm,
        body: base.body.clone(),
    }
}

fn repo_root() -> Result<PathBuf> {
    // CARGO_MANIFEST_DIR is tools/agentgen; the repo root is two up.
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .context("repo root")
}

fn main() -> Result<()> {
    let check = std::env::args().any(|a| a == "--check");
    let root = repo_root()?;
    let src = root.join("agents").join("src").join("claude");
    let dst = root.join("agents").join("claude");
    fs::create_dir_all(&dst)?;

    let mut outputs: BTreeMap<String, String> = BTreeMap::new();
    let mut templates: BTreeMap<String, Template> = BTreeMap::new();
    for entry in fs::read_dir(&src).with_context(|| format!("read {}", src.display()))? {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "md") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("template name")?
            .to_owned();
        let text = fs::read_to_string(&path)?;
        let t = parse(&text).with_context(|| format!("parse {}", path.display()))?;
        outputs.insert(stem.clone(), render(&t));
        templates.insert(stem, t);
    }

    let variants_path = src.join("variants.toml");
    if variants_path.exists() {
        let v: Variants = toml::from_str(&fs::read_to_string(&variants_path)?)
            .with_context(|| format!("parse {}", variants_path.display()))?;
        for variant in &v.variant {
            let base = templates.get(&variant.from).with_context(|| {
                format!("variant {}: no template '{}'", variant.name, variant.from)
            })?;
            if outputs.contains_key(&variant.name) {
                bail!("variant {} collides with an existing agent", variant.name);
            }
            outputs.insert(variant.name.clone(), render(&apply(base, variant)));
        }
    }

    let mut stale = Vec::new();
    for (name, text) in &outputs {
        let path = dst.join(format!("{name}.md"));
        let current = fs::read_to_string(&path).ok();
        if current.as_deref() == Some(text.as_str()) {
            continue;
        }
        stale.push(name.clone());
        if !check {
            fs::write(&path, text)?;
        }
    }
    // Remove generated files whose template or variant is gone.
    for entry in fs::read_dir(&dst)? {
        let path = entry?.path();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        if path.extension().is_some_and(|e| e == "md") && !outputs.contains_key(&stem) {
            stale.push(format!("{stem} (removed)"));
            if !check {
                fs::remove_file(&path)?;
            }
        }
    }

    if check {
        if stale.is_empty() {
            println!("agents/claude is up to date ({} agents)", outputs.len());
            return Ok(());
        }
        bail!("agents/claude is stale: {}", stale.join(", "));
    }
    println!(
        "generated {} agents into {} ({} changed)",
        outputs.len(),
        dst.display(),
        stale.len()
    );
    Ok(())
}

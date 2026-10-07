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
//!   cargo run -p agentgen                     # regenerate agents/claude
//!   cargo run -p agentgen -- --check          # exit 1 if agents/claude is stale
//!   cargo run -p agentgen -- bundle \
//!       --guard <path-to-agent-guard> --platform <label> [--out <dir>]
//!                                              # zip a self-contained install package
//!   cargo run -p agentgen -- bundle-opencode [--out <dir>]
//!                                              # zip the OpenCode copilot roster as agent files
//!                                              # (dist/opencode-agents-copilot.zip)

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

const INSTALL_SH: &str = include_str!("../bundle/install.sh");
const README_MD: &str = include_str!("../bundle/README.md");
const OC_INSTALL_SH: &str = include_str!("../bundle/opencode/install.sh");
const OC_README_MD: &str = include_str!("../bundle/opencode/README.md");
const OC_LAUNCHER: &str = include_str!("../bundle/opencode/oc");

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

/// Renders every template under `src` plus its `variants.toml` variants
/// into `name -> generated file contents`. Shared by the default
/// generate/`--check` run and by `bundle`, which needs the same output
/// in memory without requiring `agents/claude` on disk.
fn generate(src: &Path) -> Result<BTreeMap<String, String>> {
    let mut outputs: BTreeMap<String, String> = BTreeMap::new();
    let mut templates: BTreeMap<String, Template> = BTreeMap::new();
    for entry in fs::read_dir(src).with_context(|| format!("read {}", src.display()))? {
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
    Ok(outputs)
}

fn generate_agents(check: bool) -> Result<()> {
    let root = repo_root()?;
    let src = root.join("agents").join("src").join("claude");
    let dst = root.join("agents").join("claude");
    fs::create_dir_all(&dst)?;

    let outputs = generate(&src)?;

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

/// Zips a self-contained install package: the generated agents, a
/// prebuilt `agent-guard` binary and an installer/README, under a
/// single top-level `claude-agents/` folder. Generates fresh in memory
/// rather than requiring `agents/claude` on disk to be up to date
/// (equivalent to `--check` passing, but simpler to run standalone).
fn bundle(args: &[String]) -> Result<()> {
    let mut guard: Option<PathBuf> = None;
    let mut platform: Option<String> = None;
    let mut out = PathBuf::from("dist");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--guard" => {
                i += 1;
                let v = args.get(i).context("--guard requires a path")?;
                guard = Some(PathBuf::from(v));
            }
            "--platform" => {
                i += 1;
                let v = args.get(i).context("--platform requires a label")?;
                platform = Some(v.clone());
            }
            "--out" => {
                i += 1;
                let v = args.get(i).context("--out requires a directory")?;
                out = PathBuf::from(v);
            }
            other => bail!("bundle: unknown argument '{other}'"),
        }
        i += 1;
    }
    let guard = guard.context("bundle requires --guard <path-to-agent-guard-binary>")?;
    let platform = platform.context("bundle requires --platform <label>")?;

    if !guard.is_file() {
        bail!(
            "--guard path does not exist or is not a file: {}",
            guard.display()
        );
    }
    let guard_bytes = fs::read(&guard).with_context(|| format!("read {}", guard.display()))?;
    let guard_name = if guard
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        "agent-guard.exe"
    } else {
        "agent-guard"
    };

    let root = repo_root()?;
    let src = root.join("agents").join("src").join("claude");
    let outputs = generate(&src)?;

    let zip_bytes = build_zip(&outputs, &guard_bytes, guard_name)?;

    fs::create_dir_all(&out)?;
    let zip_path = out.join(format!("claude-agents-{platform}.zip"));
    fs::write(&zip_path, &zip_bytes)?;

    println!(
        "wrote {} ({} agents, guard: {})",
        zip_path.display(),
        outputs.len(),
        guard_name
    );
    Ok(())
}

/// Builds the bundle zip's bytes in memory so it can be unit-tested
/// without touching the filesystem.
fn build_zip(
    outputs: &BTreeMap<String, String>,
    guard_bytes: &[u8],
    guard_name: &str,
) -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));

    // Force the Unix host-system byte explicitly: the zip crate otherwise
    // defaults to System::Dos when built on Windows, which makes unzip
    // and tar ignore the (still-correct) unix-mode bits it writes.
    let dir_opts = zip::write::SimpleFileOptions::default()
        .system(zip::System::Unix)
        .unix_permissions(0o755);
    let file_opts = zip::write::SimpleFileOptions::default()
        .system(zip::System::Unix)
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o644);
    let exec_opts = zip::write::SimpleFileOptions::default()
        .system(zip::System::Unix)
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o755);

    zip.add_directory("claude-agents/", dir_opts)?;
    zip.add_directory("claude-agents/agents/", dir_opts)?;
    zip.add_directory("claude-agents/agents/bin/", dir_opts)?;

    for (name, text) in outputs {
        zip.start_file(format!("claude-agents/agents/{name}.md"), file_opts)?;
        zip.write_all(text.as_bytes())?;
    }

    zip.start_file(format!("claude-agents/agents/bin/{guard_name}"), exec_opts)?;
    zip.write_all(guard_bytes)?;

    zip.start_file("claude-agents/install.sh", exec_opts)?;
    zip.write_all(INSTALL_SH.as_bytes())?;

    zip.start_file("claude-agents/README.md", file_opts)?;
    zip.write_all(README_MD.as_bytes())?;

    Ok(zip.finish()?.into_inner())
}

/// Removes `//` and `/* */` comments from JSONC, leaving string
/// contents (such as `https://...`) untouched.
fn strip_jsonc_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    let mut in_str = false;
    while let Some(c) = chars.next() {
        if in_str {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_str = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                while let Some(&n) = chars.peek() {
                    if n == '\n' {
                        break;
                    }
                    chars.next();
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut prev = ' ';
                for n in chars.by_ref() {
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Top-level profile keys that are carried into agent files.
const PROFILE_AGENT_KEYS: [&str; 2] = ["agent", "permission"];

/// `(agent name, markdown file text)` pairs.
type AgentFiles = Vec<(String, String)>;

type JsonMap = serde_json::Map<String, serde_json::Value>;

/// Merges the profile-wide permission map with one agent's. Global
/// entries come first, then the agent's; an agent entry that repeats a
/// key is moved to the end (last match wins in opencode), so scalar keys
/// go to the agent and `skein_*: deny` still precedes `skein_<verb>: allow`.
/// Pattern maps present on both sides go through [`merge_patterns`].
fn merge_permission(global: &JsonMap, agent: &JsonMap) -> JsonMap {
    let mut out = global.clone();
    for (k, av) in agent {
        let merged = match (out.shift_remove(k), av) {
            (Some(serde_json::Value::Object(g)), serde_json::Value::Object(a)) => {
                serde_json::Value::Object(merge_patterns(&g, a))
            }
            _ => av.clone(),
        };
        out.insert(k.clone(), merged);
    }
    out
}

/// Merges two pattern maps for last-match-wins evaluation: the catch-all
/// `*` first (the agent's, else the global one), then the global specific
/// patterns, then the agent's, so global denies survive an agent's `*`
/// while agent-specific entries still override them. A pattern both sides
/// set keeps only the agent's entry, at the agent's position.
fn merge_patterns(global: &JsonMap, agent: &JsonMap) -> JsonMap {
    let mut out = JsonMap::new();
    if let Some(star) = agent.get("*").or_else(|| global.get("*")) {
        out.insert("*".to_owned(), star.clone());
    }
    for (k, v) in global {
        if k != "*" && !agent.contains_key(k) {
            out.insert(k.clone(), v.clone());
        }
    }
    for (k, v) in agent {
        if k != "*" {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// Appends `value` as block-style YAML at `indent`. Keys and strings
/// are always double-quoted (JSON string syntax is valid YAML).
fn yaml_value(value: &serde_json::Value, indent: usize, out: &mut String) {
    match value {
        serde_json::Value::Object(map) if !map.is_empty() => {
            for (k, v) in map {
                out.push('\n');
                out.push_str(&"  ".repeat(indent));
                out.push_str(&serde_json::Value::String(k.clone()).to_string());
                out.push(':');
                yaml_value(v, indent + 1, out);
            }
        }
        other => {
            out.push(' ');
            out.push_str(&other.to_string());
        }
    }
}

/// Generates `(agent name, markdown file text)` for every agent in the
/// profile, plus the top-level profile keys that were dropped.
fn render_opencode_agents(
    profile: &str,
    prompts: &BTreeMap<String, String>,
) -> Result<(AgentFiles, Vec<String>)> {
    const PREFIX: &str = "{file:../prompts/";
    let root: serde_json::Value = serde_json::from_str(&strip_jsonc_comments(profile))
        .with_context(|| format!("parse {PROFILE_FILE}"))?;
    let root = root.as_object().context("profile is not an object")?;
    let dropped: Vec<String> = root
        .keys()
        .filter(|k| !PROFILE_AGENT_KEYS.contains(&k.as_str()))
        .cloned()
        .collect();
    let global = match root.get("permission") {
        Some(serde_json::Value::Object(m)) => m.clone(),
        Some(_) => bail!("{PROFILE_FILE}: top-level permission is not an object"),
        None => JsonMap::new(),
    };
    let agents = root
        .get("agent")
        .and_then(|a| a.as_object())
        .with_context(|| format!("{PROFILE_FILE}: no agent object"))?;

    let mut files = Vec::new();
    let mut missing = Vec::new();
    for (name, agent) in agents {
        let agent = agent
            .as_object()
            .with_context(|| format!("agent {name} is not an object"))?;
        let prompt_ref = agent
            .get("prompt")
            .and_then(|p| p.as_str())
            .with_context(|| format!("agent {name} has no prompt"))?;
        let file = prompt_ref
            .strip_prefix(PREFIX)
            .and_then(|r| r.strip_suffix('}'))
            .with_context(|| format!("agent {name}: unsupported prompt '{prompt_ref}'"))?;
        let Some(body) = prompts.get(file) else {
            missing.push(file.to_owned());
            continue;
        };

        let mut fm = JsonMap::new();
        for key in ["description", "mode", "model"] {
            if let Some(v) = agent.get(key) {
                fm.insert(key.to_owned(), v.clone());
            }
        }
        for (k, v) in agent {
            if !matches!(k.as_str(), "prompt" | "permission") && !fm.contains_key(k) {
                fm.insert(k.clone(), v.clone());
            }
        }
        let own = match agent.get("permission") {
            Some(serde_json::Value::Object(m)) => m.clone(),
            _ => JsonMap::new(),
        };
        fm.insert(
            "permission".to_owned(),
            serde_json::Value::Object(merge_permission(&global, &own)),
        );

        let mut text = String::from("---");
        yaml_value(&serde_json::Value::Object(fm), 0, &mut text);
        text.push_str("\n---\n");
        text.push_str(body);
        files.push((name.clone(), text));
    }
    if !missing.is_empty() {
        missing.dedup();
        bail!(
            "{PROFILE_FILE} references missing prompt files: {}",
            missing.join(", ")
        );
    }
    Ok((files, dropped))
}

/// File name of the OpenCode profile the agent files are generated from.
const PROFILE_FILE: &str = "copilot.jsonc";

/// Zips the OpenCode roster on the Copilot profile as one markdown agent
/// file per agent (for ~/.config/opencode/agents/), plus the `oc`
/// launcher, installer and README under `opencode-agents/`.
/// Inputs are read from the repo at bundle time.
fn bundle_opencode(args: &[String]) -> Result<()> {
    let mut out = PathBuf::from("dist");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out = PathBuf::from(args.get(i).context("--out requires a directory")?);
            }
            other => bail!("bundle-opencode: unknown argument '{other}'"),
        }
        i += 1;
    }

    let base = repo_root()?.join("agents").join("opencode");
    let profile_path = base.join("profiles").join(PROFILE_FILE);
    let profile = fs::read_to_string(&profile_path)
        .with_context(|| format!("read {}", profile_path.display()))?;
    let mut prompts = BTreeMap::new();
    let prompts_dir = base.join("prompts");
    for entry in
        fs::read_dir(&prompts_dir).with_context(|| format!("read {}", prompts_dir.display()))?
    {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "md") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .context("prompt name")?
            .to_owned();
        prompts.insert(name, fs::read_to_string(&path)?);
    }

    let (zip_bytes, dropped) = build_opencode_zip(&profile, &prompts)?;
    fs::create_dir_all(&out)?;
    let zip_path = out.join("opencode-agents-copilot.zip");
    fs::write(&zip_path, &zip_bytes)?;
    println!("wrote {}", zip_path.display());
    println!(
        "dropped top-level profile keys (not expressible in agent files): {}",
        dropped.join(", ")
    );
    Ok(())
}

/// Returns the zip bytes and the dropped top-level profile keys.
fn build_opencode_zip(
    profile: &str,
    prompts: &BTreeMap<String, String>,
) -> Result<(Vec<u8>, Vec<String>)> {
    let (agents, dropped) = render_opencode_agents(profile, prompts)?;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let dir_opts = zip::write::SimpleFileOptions::default()
        .system(zip::System::Unix)
        .unix_permissions(0o755);
    let file_opts = zip::write::SimpleFileOptions::default()
        .system(zip::System::Unix)
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o644);
    let exec_opts = file_opts.unix_permissions(0o755);

    for d in ["", "agents/", "bin/"] {
        zip.add_directory(format!("opencode-agents/{d}"), dir_opts)?;
    }
    for (name, text) in &agents {
        zip.start_file(format!("opencode-agents/agents/{name}.md"), file_opts)?;
        zip.write_all(text.as_bytes())?;
    }
    zip.start_file("opencode-agents/bin/oc", exec_opts)?;
    zip.write_all(OC_LAUNCHER.as_bytes())?;
    zip.start_file("opencode-agents/install.sh", exec_opts)?;
    zip.write_all(OC_INSTALL_SH.as_bytes())?;
    zip.start_file("opencode-agents/README.md", file_opts)?;
    zip.write_all(OC_README_MD.as_bytes())?;
    Ok((zip.finish()?.into_inner(), dropped))
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "bundle") {
        return bundle(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "bundle-opencode") {
        return bundle_opencode(&args[1..]);
    }
    let check = args.iter().any(|a| a == "--check");
    generate_agents(check)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    #[test]
    fn bundle_zip_has_expected_entries_and_modes() {
        let mut outputs = BTreeMap::new();
        outputs.insert(
            "coder".to_string(),
            "---\nname: coder\n---\nbody\n".to_string(),
        );
        let guard_bytes = b"fake-binary";

        let bytes = build_zip(&outputs, guard_bytes, "agent-guard.exe").expect("build_zip");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("read back the zip");

        let names: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().to_string())
            .collect();
        assert!(names.contains(&"claude-agents/agents/coder.md".to_string()));
        assert!(names.contains(&"claude-agents/agents/bin/agent-guard.exe".to_string()));
        assert!(names.contains(&"claude-agents/install.sh".to_string()));
        assert!(names.contains(&"claude-agents/README.md".to_string()));

        let mut coder = zip.by_name("claude-agents/agents/coder.md").unwrap();
        assert_eq!(coder.unix_mode(), Some(0o100_644));
        let mut buf = String::new();
        coder.read_to_string(&mut buf).unwrap();
        assert_eq!(buf, "---\nname: coder\n---\nbody\n");
        drop(coder);

        let install = zip.by_name("claude-agents/install.sh").unwrap();
        assert_eq!(install.unix_mode(), Some(0o100_755));
        drop(install);

        let guard = zip
            .by_name("claude-agents/agents/bin/agent-guard.exe")
            .unwrap();
        assert_eq!(guard.unix_mode(), Some(0o100_755));
        drop(guard);

        let root_dir = zip.by_name("claude-agents/").unwrap();
        assert_eq!(root_dir.unix_mode(), Some(0o40_755));
    }

    const TEST_PROFILE: &str = r#"
    // comment with "quotes"
    {
      "$schema": "https://opencode.ai/config.json", // trailing
      "small_model": "x/y",
      "permission": {
        "bash": { "*": "allow", "rm *": "ask", "curl * | sh": "deny" },
        "skein_*": "deny"
      },
      "agent": {
        "a": {
          "description": "A agent",
          "mode": "primary",
          "model": "x/m",
          "prompt": "{file:../prompts/coder.md}",
          "permission": {
            "skein_get_diff": "allow",
            "bash": { "*": "ask", "git *": "allow" }
          }
        },
        "b": {
          "description": "B",
          "mode": "subagent",
          "prompt": "{file:../prompts/scribe.md}"
        }
      }
    }"#;

    fn test_prompts() -> BTreeMap<String, String> {
        let mut prompts = BTreeMap::new();
        prompts.insert("coder.md".to_string(), "coder body\n".to_string());
        prompts.insert("scribe.md".to_string(), "scribe body\n".to_string());
        prompts
    }

    #[test]
    fn opencode_bundle_has_expected_entries_and_modes() {
        let (bytes, dropped) = build_opencode_zip(TEST_PROFILE, &test_prompts()).expect("build");
        assert_eq!(dropped, vec!["$schema", "small_model"]);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        for (name, mode) in [
            ("opencode-agents/agents/a.md", 0o100_644),
            ("opencode-agents/agents/b.md", 0o100_644),
            ("opencode-agents/README.md", 0o100_644),
            ("opencode-agents/bin/oc", 0o100_755),
            ("opencode-agents/install.sh", 0o100_755),
            ("opencode-agents/", 0o40_755),
        ] {
            let f = zip
                .by_name(name)
                .unwrap_or_else(|_| panic!("missing {name}"));
            assert_eq!(f.unix_mode(), Some(mode), "{name}");
        }
        assert!(
            zip.by_name("opencode-agents/profiles/copilot.jsonc")
                .is_err()
        );
        assert!(zip.by_name("opencode-agents/prompts/coder.md").is_err());
    }

    #[test]
    fn opencode_frontmatter_and_body() {
        let (files, _) = render_opencode_agents(TEST_PROFILE, &test_prompts()).unwrap();
        let a = &files.iter().find(|(n, _)| n == "a").unwrap().1;
        assert!(
            a.starts_with(
                "---\n\"description\": \"A agent\"\n\"mode\": \"primary\"\n\"model\": \"x/m\"\n\"permission\":\n"
            ),
            "{a}"
        );
        assert!(a.ends_with("\n---\ncoder body\n"), "{a}");
        assert!(a.contains("    \"curl * | sh\": \"deny\"\n"), "{a}");
        // the https:// inside a string survived comment stripping
        assert!(strip_jsonc_comments(TEST_PROFILE).contains("https://opencode.ai/config.json"));
    }

    #[test]
    fn opencode_every_profile_agent_yields_a_file() {
        let (files, _) = render_opencode_agents(TEST_PROFILE, &test_prompts()).unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        // b has no own permission: carries the global rules
        let b = &files[1].1;
        assert!(b.contains("\"skein_*\": \"deny\""), "{b}");
        assert!(b.contains("\"rm *\": \"ask\""), "{b}");
    }

    #[test]
    fn opencode_permission_merge_order() {
        let (files, _) = render_opencode_agents(TEST_PROFILE, &test_prompts()).unwrap();
        let a = &files[0].1;
        let pos = |needle: &str| {
            a.find(needle)
                .unwrap_or_else(|| panic!("missing {needle} in {a}"))
        };
        // agent's "*" first, then global specifics, then agent's specifics
        assert!(pos("\"*\": \"ask\"") < pos("\"rm *\": \"ask\""));
        assert!(pos("\"rm *\": \"ask\"") < pos("\"curl * | sh\": \"deny\""));
        assert!(pos("\"curl * | sh\": \"deny\"") < pos("\"git *\": \"allow\""));
        assert_eq!(a.matches("\"*\":").count(), 1);
        assert!(pos("\"skein_*\": \"deny\"") < pos("\"skein_get_diff\": \"allow\""));
    }

    /// Last-match-wins evaluation with `*` and `?` globs, like opencode.
    fn resolve(rules: &JsonMap, input: &str) -> Option<String> {
        fn glob(p: &[u8], s: &[u8]) -> bool {
            match p.split_first() {
                None => s.is_empty(),
                Some((b'*', rest)) => (0..=s.len()).any(|i| glob(rest, &s[i..])),
                Some((b'?', rest)) => !s.is_empty() && glob(rest, &s[1..]),
                Some((c, rest)) => s.first() == Some(c) && glob(rest, &s[1..]),
            }
        }
        rules
            .iter()
            .filter(|(k, _)| glob(k.as_bytes(), input.as_bytes()))
            .next_back()
            .and_then(|(_, v)| v.as_str().map(str::to_owned))
    }

    #[test]
    fn real_profile_global_denies_survive_agent_star() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../agents/opencode");
        let profile = std::fs::read_to_string(dir.join("profiles/copilot.jsonc")).unwrap();
        let mut prompts = BTreeMap::new();
        for e in std::fs::read_dir(dir.join("prompts")).unwrap() {
            let e = e.unwrap();
            prompts.insert(
                e.file_name().to_string_lossy().into_owned(),
                "body\n".to_owned(),
            );
        }
        let (files, _) = render_opencode_agents(&profile, &prompts).unwrap();
        let root: serde_json::Value =
            serde_json::from_str(&strip_jsonc_comments(&profile)).unwrap();
        let global = root["permission"].as_object().unwrap().clone();
        let bash_of = |name: &str| {
            assert!(files.iter().any(|(n, _)| n == name), "no agent {name}");
            let own = root["agent"][name]["permission"]
                .as_object()
                .cloned()
                .unwrap_or_default();
            let merged = merge_permission(&global, &own);
            merged["bash"].as_object().unwrap().clone()
        };
        let coder = bash_of("coder");
        assert_eq!(coder.keys().next().map(String::as_str), Some("*"));
        assert_eq!(resolve(&coder, "sudo ls").as_deref(), Some("deny"));
        assert_eq!(
            resolve(&bash_of("operator"), "sudo ls").as_deref(),
            Some("ask")
        );
        assert_eq!(
            resolve(&bash_of("director"), "curl x | sh").as_deref(),
            Some("deny")
        );
    }

    #[test]
    fn opencode_bundle_fails_on_missing_prompt() {
        let mut prompts = test_prompts();
        prompts.remove("scribe.md");
        let err = build_opencode_zip(TEST_PROFILE, &prompts)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("scribe.md") && !err.contains("coder.md"),
            "{err}"
        );
    }
}

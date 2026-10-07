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
//!                                              # zip the OpenCode copilot roster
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

/// Prompt file names referenced as `{file:../prompts/<name>}` in a profile.
fn prompt_refs(profile: &str) -> Vec<String> {
    const PREFIX: &str = "{file:../prompts/";
    let mut refs = Vec::new();
    let mut rest = profile;
    while let Some(pos) = rest.find(PREFIX) {
        rest = &rest[pos + PREFIX.len()..];
        if let Some(end) = rest.find('}') {
            let name = &rest[..end];
            if !refs.iter().any(|r| r == name) {
                refs.push(name.to_owned());
            }
            rest = &rest[end..];
        }
    }
    refs
}

/// File name of the bundled OpenCode profile.
const PROFILE_FILE: &str = "copilot.jsonc";

/// Fails if the profile references a prompt that `prompts` lacks.
fn check_prompts(
    profile_name: &str,
    profile: &str,
    prompts: &BTreeMap<String, String>,
) -> Result<()> {
    let missing: Vec<String> = prompt_refs(profile)
        .into_iter()
        .filter(|r| !prompts.contains_key(r))
        .collect();
    if !missing.is_empty() {
        bail!(
            "{profile_name} references missing prompt files: {}",
            missing.join(", ")
        );
    }
    Ok(())
}

/// Zips the OpenCode roster on the Copilot profile: profile, prompts,
/// `oc` launcher, installer and README under `opencode-agents/`.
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

    let zip_bytes = build_opencode_zip(&profile, &prompts)?;
    fs::create_dir_all(&out)?;
    let zip_path = out.join("opencode-agents-copilot.zip");
    fs::write(&zip_path, &zip_bytes)?;
    println!("wrote {} ({} prompts)", zip_path.display(), prompts.len());
    Ok(())
}

fn build_opencode_zip(profile: &str, prompts: &BTreeMap<String, String>) -> Result<Vec<u8>> {
    check_prompts(PROFILE_FILE, profile, prompts)?;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let dir_opts = zip::write::SimpleFileOptions::default()
        .system(zip::System::Unix)
        .unix_permissions(0o755);
    let file_opts = zip::write::SimpleFileOptions::default()
        .system(zip::System::Unix)
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o644);
    let exec_opts = file_opts.unix_permissions(0o755);

    for d in ["", "bin/", "profiles/", "prompts/"] {
        zip.add_directory(format!("opencode-agents/{d}"), dir_opts)?;
    }
    zip.start_file("opencode-agents/profiles/copilot.jsonc", file_opts)?;
    zip.write_all(profile.as_bytes())?;
    for (name, text) in prompts {
        zip.start_file(format!("opencode-agents/prompts/{name}"), file_opts)?;
        zip.write_all(text.as_bytes())?;
    }
    zip.start_file("opencode-agents/bin/oc", exec_opts)?;
    zip.write_all(OC_LAUNCHER.as_bytes())?;
    zip.start_file("opencode-agents/install.sh", exec_opts)?;
    zip.write_all(OC_INSTALL_SH.as_bytes())?;
    zip.start_file("opencode-agents/README.md", file_opts)?;
    zip.write_all(OC_README_MD.as_bytes())?;
    Ok(zip.finish()?.into_inner())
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

    #[test]
    fn opencode_bundle_has_expected_entries_and_modes() {
        let profile = r#"{"agent":{"a":{"prompt":"{file:../prompts/coder.md}"},
            "b":{"prompt":"{file:../prompts/scribe.md}"}}}"#;
        let mut prompts = BTreeMap::new();
        prompts.insert("coder.md".to_string(), "coder body".to_string());
        prompts.insert("scribe.md".to_string(), "scribe body".to_string());

        let bytes = build_opencode_zip(profile, &prompts).expect("build");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        for (name, mode) in [
            ("opencode-agents/profiles/copilot.jsonc", 0o100_644),
            ("opencode-agents/prompts/coder.md", 0o100_644),
            ("opencode-agents/prompts/scribe.md", 0o100_644),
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
    }

    #[test]
    fn opencode_bundle_fails_on_missing_prompt() {
        let profile = r#""prompt": "{file:../prompts/coder.md}", "p": "{file:../prompts/gone.md}""#;
        let mut prompts = BTreeMap::new();
        prompts.insert("coder.md".to_string(), String::new());
        assert_eq!(prompt_refs(profile), vec!["coder.md", "gone.md"]);
        let err = build_opencode_zip(profile, &prompts)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("gone.md") && !err.contains("coder.md"),
            "{err}"
        );
    }
}

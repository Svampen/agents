//! agentgen — stamps the installed Claude Code agent files from
//! harness-neutral role sources, so one prompt body can ship as several
//! variants that differ only in frontmatter (model, effort, name).
//!
//! Layout:
//!   agents/src/roles/<name>.md   role: TOML frontmatter (+++) + templated body
//!   agents/src/variants.toml     extra variants derived from a role
//!   agents/claude/<name>.md      generated; this is what ~/.claude/agents links to
//!   agents/opencode/agents.local/<profile>/<name>.md
//!                                generated, gitignored: global OpenCode agent files
//!                                for each machine-local profile
//!
//! Every role is emitted under its own name, then each variant is
//! emitted with the listed (rendered Claude) frontmatter keys replaced
//! or appended.
//!
//!   cargo run -p agentgen                     # regenerate agents/claude
//!   cargo run -p agentgen -- --check          # exit 1 if agents/claude is stale
//!   cargo run -p agentgen -- bundle //!       --guard <path-to-agent-guard> --room-asks <path-to-room-asks>
//!       --platform <label> [--out <dir>]
//!                                              # zip a self-contained install package
//!   cargo run -p agentgen -- bundle-opencode [--out <dir>] [--copilot-only]
//!                                              # zip the OpenCode copilot roster as agent files
//!                                              # (dist/opencode-agents-copilot.zip)

mod opencode;
mod role;
mod standing;
mod template;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use role::Role;
use template::Harness;

const INSTALL_SH: &str = include_str!("../bundle/install.sh");
const README_MD: &str = include_str!("../bundle/README.md");
const OC_INSTALL_SH: &str = include_str!("../bundle/opencode/install.sh");
const OC_README_MD: &str = include_str!("../bundle/opencode/README.md");
const OC_LAUNCHER: &str = include_str!("../bundle/opencode/oc");
// Single source: the same snippet the repo's oc.sh sources.
const OC_ENV_SH: &str = include_str!("../../../env/opencode-env.sh");
const OC_LAUNCHER_PS1: &str = include_str!("../bundle/opencode/oc.ps1");
const OC_LAUNCHER_CMD: &str = include_str!("../bundle/opencode/oc.cmd");
const OC_ENV_PS1: &str = include_str!("../../../env/opencode-env.ps1");
const OC_INSTALL_PS1: &str = include_str!("../bundle/opencode/install.ps1");
// Settings merged into the user's global opencode.json by the installer.
const OC_GLOBAL_JSON: &str = include_str!("../../../agents/src/opencode/global.json");

#[derive(Debug, Deserialize)]
struct Variants {
    #[serde(default)]
    variant: Vec<Variant>,
}

#[derive(Debug, Deserialize)]
struct Variant {
    /// Output agent name (file stem and `name:` field).
    name: String,
    /// Role to derive from (file stem under agents/src/roles).
    from: String,
    /// Harnesses this variant is generated for (default: Claude only).
    #[serde(default = "default_harnesses")]
    harnesses: Vec<String>,
    /// Frontmatter keys to set; replaces an existing line or appends.
    #[serde(default)]
    set: BTreeMap<String, String>,
    /// Frontmatter keys to drop.
    #[serde(default)]
    unset: Vec<String>,
}

fn default_harnesses() -> Vec<String> {
    vec!["claude".to_owned()]
}

struct Template {
    frontmatter: Vec<(String, String)>,
    body: String,
}

fn render(t: &Template) -> String {
    let mut out = String::from("---\n");
    for (k, v) in &t.frontmatter {
        out.push_str(k);
        out.push_str(": ");
        // Free text such as "a: b" is invalid as a plain YAML scalar, and
        // Claude Code silently skips the file; a JSON string is valid YAML.
        // Other keys stay raw: `hooks` and `skills` must remain structures.
        if k == "description" {
            out.push_str(&serde_json::Value::String(v.clone()).to_string());
        } else {
            out.push_str(v);
        }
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

/// Reads every file under `<root>/skills`, keyed by its path relative to
/// `skills/` with `/` separators (e.g. `illustrate/SKILL.md`).
fn read_skills(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    fn walk(dir: &Path, prefix: &str, out: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
        for entry in fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if entry.file_type()?.is_dir() {
                walk(&path, &rel, out)?;
            } else {
                out.insert(rel, fs::read(&path)?);
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    let dir = root.join("skills");
    if dir.is_dir() {
        walk(&dir, "", &mut out)?;
    }
    Ok(out)
}

/// Adds `skills` to a bundle zip under `<top>/skills/`, with the
/// directory entries they need.
fn add_skills<W: std::io::Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    top: &str,
    skills: &BTreeMap<String, Vec<u8>>,
    dir_opts: zip::write::SimpleFileOptions,
    file_opts: zip::write::SimpleFileOptions,
) -> Result<()> {
    if skills.is_empty() {
        return Ok(());
    }
    let mut dirs = std::collections::BTreeSet::new();
    dirs.insert(format!("{top}/skills/"));
    for rel in skills.keys() {
        let mut parts: Vec<&str> = rel.split('/').collect();
        parts.pop();
        let mut acc = format!("{top}/skills");
        for p in parts {
            acc = format!("{acc}/{p}");
            dirs.insert(format!("{acc}/"));
        }
    }
    for d in dirs {
        zip.add_directory(d, dir_opts)?;
    }
    for (rel, bytes) in skills {
        zip.start_file(format!("{top}/skills/{rel}"), file_opts)?;
        zip.write_all(bytes)?;
    }
    Ok(())
}

/// Parses every role under `src/roles`, keyed by file stem, with the
/// standing decisions put in where a body asks for them.
fn load_roles(src: &Path) -> Result<BTreeMap<String, Role>> {
    let mut roles = BTreeMap::new();
    let mut decisions: Option<String> = None;
    let roles_dir = src.join("roles");
    for entry in
        fs::read_dir(&roles_dir).with_context(|| format!("read {}", roles_dir.display()))?
    {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "md") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("role name")?
            .to_owned();
        let text = fs::read_to_string(&path)?;
        let mut role = Role::parse(&text).with_context(|| format!("parse {}", path.display()))?;
        if role.name != stem {
            bail!(
                "{}: name '{}' does not match the file name",
                path.display(),
                role.name
            );
        }
        if role.body.lines().any(|l| l == standing::TAG) {
            let list: &str = match &mut decisions {
                Some(list) => list,
                none => none.insert(standing::load(&src.join("standing-decisions.toml"))?),
            };
            let lines: Vec<&str> = role
                .body
                .split('\n')
                .map(|l| if l == standing::TAG { list } else { l })
                .collect();
            role.body = lines.join("\n");
        }
        roles.insert(stem, role);
    }
    Ok(roles)
}

/// Parses and validates `src/variants.toml` (absent = no variants).
fn load_variants(src: &Path, roles: &BTreeMap<String, Role>) -> Result<Vec<Variant>> {
    let variants_path = src.join("variants.toml");
    if !variants_path.exists() {
        return Ok(Vec::new());
    }
    let v: Variants = toml::from_str(&fs::read_to_string(&variants_path)?)
        .with_context(|| format!("parse {}", variants_path.display()))?;
    let mut seen: Vec<&str> = Vec::new();
    for variant in &v.variant {
        if !roles.contains_key(&variant.from) {
            bail!("variant {}: no role '{}'", variant.name, variant.from);
        }
        if roles.contains_key(&variant.name) || seen.contains(&variant.name.as_str()) {
            bail!("variant {} collides with an existing agent", variant.name);
        }
        seen.push(&variant.name);
        for h in &variant.harnesses {
            if !matches!(h.as_str(), "claude" | "opencode") {
                bail!("variant {}: unknown harness '{h}'", variant.name);
            }
        }
    }
    Ok(v.variant)
}

/// Renders every role plus its `src/variants.toml` variants into
/// `name -> generated Claude file contents`. Shared by the default
/// generate/`--check` run and by `bundle`, which needs the same output in
/// memory without requiring `agents/claude` on disk.
fn generate(src: &Path) -> Result<BTreeMap<String, String>> {
    let roles = load_roles(src)?;
    let mut outputs: BTreeMap<String, String> = BTreeMap::new();
    let mut templates: BTreeMap<String, Template> = BTreeMap::new();
    for (stem, role) in &roles {
        let t = Template {
            frontmatter: role.claude_frontmatter(),
            body: role
                .render_body(Harness::Claude, stem)
                .with_context(|| format!("render {stem}"))?,
        };
        outputs.insert(stem.clone(), render(&t));
        templates.insert(stem.clone(), t);
    }
    for variant in load_variants(src, &roles)? {
        if variant.harnesses.iter().any(|h| h == "claude") {
            let mut t = apply(&templates[&variant.from], &variant);
            t.body = roles[&variant.from]
                .render_body(Harness::Claude, &variant.name)
                .with_context(|| format!("render {}", variant.name))?;
            outputs.insert(variant.name.clone(), render(&t));
        }
    }
    Ok(outputs)
}

/// Renders the OpenCode prompts and profiles: every role under its own
/// name, plus each variant that lists the `opencode` harness. Primary
/// agents come first, then alphabetical.
fn generate_opencode(src: &Path) -> Result<opencode::Generated> {
    let roles = load_roles(src)?;
    let mut agents: Vec<(String, &Role)> = roles.iter().map(|(n, r)| (n.clone(), r)).collect();
    let mut efforts = BTreeMap::new();
    for v in load_variants(src, &roles)? {
        if v.harnesses.iter().any(|h| h == "opencode") {
            agents.push((v.name.clone(), &roles[&v.from]));
            if let Some(e) = v.set.get("effort") {
                efforts.insert(v.name.clone(), e.clone());
            }
        }
    }
    agents.sort_by(|a, b| (a.1.mode != "primary", &a.0).cmp(&(b.1.mode != "primary", &b.0)));
    opencode::generate(src, &agents, &efforts)
}

/// Writes (or, with `check`, only compares) one generated directory and
/// returns the problems found, each prefixed with `label`.
fn sync_tree(
    label: &str,
    dir: &Path,
    ext: &str,
    files: &BTreeMap<String, String>,
    check: bool,
) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    if !check {
        fs::create_dir_all(dir)?;
    }
    for (name, text) in files {
        let path = dir.join(name);
        match fs::read_to_string(&path) {
            Ok(cur) if cur == *text => continue,
            Ok(_) => problems.push(format!("{label}/{name} (stale)")),
            Err(_) => problems.push(format!("{label}/{name} (missing)")),
        }
        if !check {
            fs::write(&path, text)?;
        }
    }
    // Generated files whose source is gone.
    if dir.is_dir() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned();
            if path.extension().is_some_and(|e| e == ext) && !files.contains_key(&name) {
                problems.push(format!("{label}/{name} (orphan)"));
                if !check {
                    fs::remove_file(&path)?;
                }
            }
        }
    }
    Ok(problems)
}

/// Global OpenCode agent files (`<name>.md`) rendered from the copilot
/// profile; the content of `agents/opencode/agents` and of the bundle.
fn render_global_agent_files(oc: &opencode::Generated) -> Result<BTreeMap<String, String>> {
    let profile = oc
        .profiles
        .get(PROFILE_FILE)
        .with_context(|| format!("no generated profile {PROFILE_FILE}"))?;
    render_agent_md_files(PROFILE_FILE, profile, &oc.prompts)
}

/// `<name>.md -> agent file` for one generated profile; `profile_file` is
/// only used in error messages.
fn render_agent_md_files(
    profile_file: &str,
    profile: &str,
    prompts: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let (files, _) = render_opencode_agents(profile_file, profile, prompts)?;
    Ok(files
        .into_iter()
        .map(|(n, t)| (format!("{n}.md"), t))
        .collect())
}

/// Syncs `<dir>/<profile>/`, one set of global agent files per local
/// profile. A directory whose profile is gone loses its `.md` files, and is
/// then removed if nothing else is in it. That happens first: on a
/// case-insensitive filesystem `Foo/`, left by `Foo.jsonc`, is also `foo/`.
fn sync_local_agents(
    dir: &Path,
    local_profiles: &BTreeMap<String, String>,
    prompts: &BTreeMap<String, String>,
    check: bool,
) -> Result<Vec<String>> {
    const LABEL: &str = "agents/opencode/agents.local";
    let mut sets = BTreeMap::new();
    for (file, profile) in local_profiles {
        let name = file.strip_suffix(".jsonc").unwrap_or(file);
        let files = render_agent_md_files(&format!("profiles.local/{file}"), profile, prompts)?;
        sets.insert(name, files);
    }
    let mut problems = Vec::new();
    let mut found = Vec::new();
    if dir.is_dir() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                found.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    for name in found.iter().filter(|n| !sets.contains_key(n.as_str())) {
        let path = dir.join(name);
        let orphans = sync_tree(
            &format!("{LABEL}/{name}"),
            &path,
            "md",
            &BTreeMap::new(),
            check,
        )?;
        problems.extend(orphans.iter().cloned());
        if check {
            continue;
        }
        if !orphans.is_empty() && fs::read_dir(&path)?.next().is_none() {
            fs::remove_dir(&path)?;
            continue;
        }
        // Kept for its other files. If it is also the directory of a
        // profile renamed only in case, give it the new name, or the next
        // run would take the new set for orphans.
        let renamed = sets.keys().find(|n| {
            n.eq_ignore_ascii_case(name) && !found.iter().any(|f| f == *n) && dir.join(n).exists()
        });
        if let Some(new) = renamed {
            fs::rename(&path, dir.join(new))?;
        }
    }
    for (name, files) in &sets {
        problems.extend(sync_tree(
            &format!("{LABEL}/{name}"),
            &dir.join(name),
            "md",
            files,
            check,
        )?);
    }
    Ok(problems)
}

fn generate_agents(check: bool) -> Result<()> {
    let root = repo_root()?;
    let src = root.join("agents").join("src");
    let out = root.join("agents");

    let claude: BTreeMap<String, String> = generate(&src)?
        .into_iter()
        .map(|(n, t)| (format!("{n}.md"), t))
        .collect();
    let oc = generate_opencode(&src)?;

    let global_agents = render_global_agent_files(&oc)?;

    let mut problems = Vec::new();
    for (label, dir, ext, files) in [
        (
            "agents/opencode/agents",
            out.join("opencode").join("agents"),
            "md",
            &global_agents,
        ),
        ("agents/claude", out.join("claude"), "md", &claude),
        (
            "agents/opencode/prompts",
            out.join("opencode").join("prompts"),
            "md",
            &oc.prompts,
        ),
        (
            "agents/opencode/profiles",
            out.join("opencode").join("profiles"),
            "jsonc",
            &oc.profiles,
        ),
    ] {
        problems.extend(sync_tree(label, &dir, ext, files, check)?);
    }
    // Machine-local profiles: synced only when there are some or their
    // output dir exists (so stale output is flagged and cleaned).
    let local_out = out.join("opencode").join("profiles.local");
    if !oc.local_profiles.is_empty() || local_out.is_dir() {
        problems.extend(sync_tree(
            "agents/opencode/profiles.local",
            &local_out,
            "jsonc",
            &oc.local_profiles,
            check,
        )?);
    }
    problems.extend(sync_local_agents(
        &out.join("opencode").join("agents.local"),
        &oc.local_profiles,
        &oc.prompts,
        check,
    )?);

    let mut summary = format!(
        "{} claude agents, {} opencode prompts, {} opencode profiles",
        claude.len(),
        oc.prompts.len(),
        oc.profiles.len()
    );
    if !oc.local_profiles.is_empty() {
        summary.push_str(&format!(
            " (+{} local, each with agent files)",
            oc.local_profiles.len()
        ));
    }
    if check {
        if problems.is_empty() {
            println!("generated trees are up to date ({summary})");
            return Ok(());
        }
        bail!("generated trees are stale: {}", problems.join(", "));
    }
    println!("generated {summary} ({} changed)", problems.len());
    for p in &problems {
        println!("  {p}");
    }
    Ok(())
}

/// Zips a self-contained install package: the generated agents, prebuilt
/// `agent-guard` and `room-asks` binaries and an installer/README, under a
/// single top-level `claude-agents/` folder. Generates fresh in memory
/// rather than requiring `agents/claude` on disk to be up to date
/// (equivalent to `--check` passing, but simpler to run standalone).
fn bundle(args: &[String]) -> Result<()> {
    let mut guard: Option<PathBuf> = None;
    let mut room_asks: Option<PathBuf> = None;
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
            "--room-asks" => {
                i += 1;
                let v = args.get(i).context("--room-asks requires a path")?;
                room_asks = Some(PathBuf::from(v));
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
    let room_asks = room_asks.context("bundle requires --room-asks <path-to-room-asks-binary>")?;
    let platform = platform.context("bundle requires --platform <label>")?;

    let bins = [
        read_binary("--guard", &guard, "agent-guard")?,
        read_binary("--room-asks", &room_asks, "room-asks")?,
    ];

    let root = repo_root()?;
    let src = root.join("agents").join("src");
    let outputs = generate(&src)?;

    let skills = read_skills(&root)?;
    let zip_bytes = build_zip(&outputs, &bins, &skills)?;

    fs::create_dir_all(&out)?;
    let zip_path = out.join(format!("claude-agents-{platform}.zip"));
    fs::write(&zip_path, &zip_bytes)?;

    println!(
        "wrote {} ({} agents, binaries: {}, {})",
        zip_path.display(),
        outputs.len(),
        bins[0].0,
        bins[1].0
    );
    Ok(())
}

/// Reads a prebuilt binary and names it as it ships in `bin/`: `stem`, plus
/// `.exe` when the given file has that extension.
fn read_binary(flag: &str, path: &Path, stem: &str) -> Result<(String, Vec<u8>)> {
    if !path.is_file() {
        bail!(
            "{flag} path does not exist or is not a file: {}",
            path.display()
        );
    }
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let exe = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let name = if exe {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    };
    Ok((name, bytes))
}

/// Builds the bundle zip's bytes in memory so it can be unit-tested
/// without touching the filesystem.
fn build_zip(
    outputs: &BTreeMap<String, String>,
    bins: &[(String, Vec<u8>)],
    skills: &BTreeMap<String, Vec<u8>>,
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

    add_skills(&mut zip, "claude-agents", skills, dir_opts, file_opts)?;

    for (name, bytes) in bins {
        zip.start_file(format!("claude-agents/agents/bin/{name}"), exec_opts)?;
        zip.write_all(bytes)?;
    }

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

/// Merges the profile-wide permission map with one agent's. Generated
/// agent maps are complete policies, so a key the agent defines replaces
/// the global value wholesale (no pattern merge); keys only in the global
/// map are kept, first, so `skein_*: deny` still precedes
/// `skein_<verb>: allow`.
fn merge_permission(global: &JsonMap, agent: &JsonMap) -> JsonMap {
    let mut out = JsonMap::new();
    for (k, v) in global {
        if !agent.contains_key(k) {
            out.insert(k.clone(), v.clone());
        }
    }
    for (k, v) in agent {
        out.insert(k.clone(), v.clone());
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
    profile_file: &str,
    profile: &str,
    prompts: &BTreeMap<String, String>,
) -> Result<(AgentFiles, Vec<String>)> {
    const PREFIX: &str = "{file:../prompts/";
    let root: serde_json::Value = serde_json::from_str(&strip_jsonc_comments(profile))
        .with_context(|| format!("parse {profile_file}"))?;
    let root = root.as_object().context("profile is not an object")?;
    let dropped: Vec<String> = root
        .keys()
        .filter(|k| !PROFILE_AGENT_KEYS.contains(&k.as_str()))
        .cloned()
        .collect();
    let global = match root.get("permission") {
        Some(serde_json::Value::Object(m)) => m.clone(),
        Some(_) => bail!("{profile_file}: top-level permission is not an object"),
        None => JsonMap::new(),
    };
    let agents = root
        .get("agent")
        .and_then(|a| a.as_object())
        .with_context(|| format!("{profile_file}: no agent object"))?;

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
            "{profile_file} references missing prompt files: {}",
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
    let mut copilot_only = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out = PathBuf::from(args.get(i).context("--out requires a directory")?);
            }
            "--copilot-only" => copilot_only = true,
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

    let skills = read_skills(&repo_root()?)?;
    let (zip_bytes, dropped) = build_opencode_zip(&profile, &prompts, &skills, copilot_only)?;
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
    skills: &BTreeMap<String, Vec<u8>>,
    copilot_only: bool,
) -> Result<(Vec<u8>, Vec<String>)> {
    let (agents, dropped) = render_opencode_agents(PROFILE_FILE, profile, prompts)?;
    let mut global: serde_json::Value =
        serde_json::from_str(OC_GLOBAL_JSON).context("global.json is not valid JSON")?;
    if copilot_only {
        global["enabled_providers"] = serde_json::json!(["github-copilot"]);
    }
    let global_text = serde_json::to_string_pretty(&global)? + "\n";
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
    add_skills(&mut zip, "opencode-agents", skills, dir_opts, file_opts)?;
    zip.start_file("opencode-agents/bin/oc", exec_opts)?;
    zip.write_all(OC_LAUNCHER.as_bytes())?;
    zip.start_file("opencode-agents/bin/opencode-env.sh", file_opts)?;
    zip.write_all(OC_ENV_SH.as_bytes())?;
    zip.start_file("opencode-agents/bin/oc.ps1", file_opts)?;
    zip.write_all(OC_LAUNCHER_PS1.as_bytes())?;
    zip.start_file("opencode-agents/bin/oc.cmd", file_opts)?;
    zip.write_all(OC_LAUNCHER_CMD.as_bytes())?;
    zip.start_file("opencode-agents/bin/opencode-env.ps1", file_opts)?;
    zip.write_all(OC_ENV_PS1.as_bytes())?;
    zip.start_file("opencode-agents/global.json", file_opts)?;
    zip.write_all(global_text.as_bytes())?;
    zip.start_file("opencode-agents/install.sh", exec_opts)?;
    zip.write_all(OC_INSTALL_SH.as_bytes())?;
    zip.start_file("opencode-agents/install.ps1", file_opts)?;
    zip.write_all(OC_INSTALL_PS1.as_bytes())?;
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

    /// Parses the YAML frontmatter of a generated agent file.
    fn frontmatter(file: &str, text: &str) -> serde_json::Value {
        let (yaml, _) = text
            .strip_prefix("---\n")
            .and_then(|r| r.split_once("\n---\n"))
            .unwrap_or_else(|| panic!("{file}: no frontmatter"));
        serde_saphyr::from_str(yaml).unwrap_or_else(|e| panic!("{file}: invalid YAML: {e}"))
    }

    #[test]
    fn claude_frontmatter_is_valid_yaml() {
        let agents = repo_root().unwrap().join("agents");
        let src = agents.join("src");
        let roles = load_roles(&src).unwrap();
        let variants = load_variants(&src, &roles).unwrap();
        let check = |file: &str, stem: &str, text: &str| {
            // The source frontmatter, with the variant applied if it is one.
            let variant = variants.iter().find(|v| v.name == stem);
            let from = variant.map_or(stem, |v| v.from.as_str());
            let role = roles
                .get(from)
                .unwrap_or_else(|| panic!("{file}: no source"));
            let mut source = Template {
                frontmatter: role.claude_frontmatter(),
                body: String::new(),
            };
            if let Some(v) = variant {
                source = apply(&source, v);
            }
            let expected: BTreeMap<String, String> = source.frontmatter.into_iter().collect();

            let fm = frontmatter(file, text);
            let fm = fm
                .as_object()
                .unwrap_or_else(|| panic!("{file}: frontmatter is not a mapping"));
            assert_eq!(
                fm.keys().collect::<std::collections::BTreeSet<_>>(),
                expected.keys().collect(),
                "{file}: keys"
            );
            for (key, want) in &expected {
                let got = &fm[key];
                if key == "hooks" {
                    let want: serde_json::Value = serde_json::from_str(want).unwrap();
                    assert_eq!(got, &want, "{file}: {key}");
                } else if let Some(list) = want.strip_prefix('[').and_then(|w| w.strip_suffix(']'))
                {
                    let want: Vec<&str> = list.split(',').map(str::trim).collect();
                    assert_eq!(got, &serde_json::json!(want), "{file}: {key}");
                } else {
                    // YAML types numbers and booleans; compare their text.
                    let got = match got {
                        serde_json::Value::Number(n) => n.to_string(),
                        serde_json::Value::Bool(b) => b.to_string(),
                        other => other
                            .as_str()
                            .unwrap_or_else(|| panic!("{file}: {key} is {other}"))
                            .to_owned(),
                    };
                    assert_eq!(&got, want, "{file}: {key}");
                }
            }
        };

        let generated = generate(&src).unwrap();
        for (stem, text) in &generated {
            check(&format!("generated {stem}.md"), stem, text);
        }

        let mut on_disk = Vec::new();
        for entry in fs::read_dir(agents.join("claude")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "md") {
                continue;
            }
            let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
            let text = fs::read_to_string(&path).unwrap();
            check(&format!("agents/claude/{stem}.md"), &stem, &text);
            on_disk.push(stem);
        }
        on_disk.sort();
        assert_eq!(on_disk, generated.keys().cloned().collect::<Vec<_>>());
    }

    /// Every standing decision reaches the director and orchestrator outputs,
    /// variants included, in both harnesses, and no other role.
    #[test]
    fn standing_decisions_reach_director_and_orchestrator_only() {
        let src = repo_root().unwrap().join("agents").join("src");
        let list = standing::load(&src.join("standing-decisions.toml")).unwrap();
        let claude = generate(&src).unwrap();
        let prompts = generate_opencode(&src).unwrap().prompts;
        let outputs = claude
            .iter()
            .map(|(name, text)| (format!("claude {name}"), name.as_str(), text))
            .chain(prompts.iter().map(|(file, text)| {
                let name = file.trim_end_matches(".md");
                (format!("opencode {name}"), name, text)
            }));
        let mut problems = Vec::new();
        for (label, name, text) in outputs {
            let role = name.split('-').next().unwrap_or(name);
            let wanted = matches!(role, "director" | "orchestrator");
            let found = list
                .lines()
                .filter(|d| text.lines().any(|l| l == *d))
                .count();
            let want = if wanted { list.lines().count() } else { 0 };
            if found != want {
                problems.push(format!("{label}: {found} lines, want {want}"));
            }
        }
        assert!(problems.is_empty(), "{problems:#?}");
    }

    #[test]
    fn standing_decisions_file_is_needed_by_the_tag_and_checked_for_staleness() {
        let tmp = std::env::temp_dir().join(format!("agentgen-standing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let src = tmp.join("src");
        let out = tmp.join("out");
        fs::create_dir_all(src.join("roles")).unwrap();
        let role = |body: &str| {
            let text = format!(
                "+++\nname = \"a\"\ndescription = \"d\"\ncolor = \"red\"\nmode = \"primary\"\ntools = []\nshell = \"none\"\n+++\n{body}\n"
            );
            fs::write(src.join("roles").join("a.md"), text).unwrap();
        };
        let decide = |text: &str| {
            let source = format!(
                "[[line]]\nid = \"SD-01\"\ntier = 1\ntext = \"{text}\"\nbasis = \"b\"\naccepted = \"d\"\nstrikes = []\n"
            );
            fs::write(src.join("standing-decisions.toml"), source).unwrap();
        };
        let sync = |check| {
            let files = generate(&src)
                .unwrap()
                .into_iter()
                .map(|(n, t)| (format!("{n}.md"), t))
                .collect();
            sync_tree("out", &out, "md", &files, check).unwrap()
        };

        role("no tag");
        assert!(generate(&src).is_ok());
        role("before\n{{standing-decisions}}\nafter");
        let err = generate(&src).unwrap_err();
        assert!(format!("{err:#}").contains("standing-decisions.toml"));

        decide("Old.");
        sync(false);
        let text = fs::read_to_string(out.join("a.md")).unwrap();
        assert!(
            text.ends_with("\nbefore\n- SD-01 (tier 1): Old.\nafter\n"),
            "{text}"
        );
        assert!(sync(true).is_empty());
        decide("New.");
        assert_eq!(sync(true), ["out/a.md (stale)"]);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn variant_description_override_round_trips() {
        let description = r#"a: "quoted" back\slash # not a comment"#;
        let base = Template {
            frontmatter: vec![
                ("name".to_owned(), "a".to_owned()),
                ("description".to_owned(), "plain".to_owned()),
            ],
            body: "body\n".to_owned(),
        };
        let variant = Variant {
            name: "a-opus".to_owned(),
            from: "a".to_owned(),
            harnesses: default_harnesses(),
            set: BTreeMap::from([("description".to_owned(), description.to_owned())]),
            unset: Vec::new(),
        };
        let text = render(&apply(&base, &variant));
        let fm = frontmatter("a-opus.md", &text);
        assert_eq!(fm["name"], "a-opus");
        assert_eq!(fm["description"], description);
    }

    #[test]
    fn bundle_zip_has_expected_entries_and_modes() {
        let mut outputs = BTreeMap::new();
        outputs.insert(
            "coder".to_string(),
            "---\nname: coder\n---\nbody\n".to_string(),
        );
        let bins =
            ["agent-guard.exe", "room-asks.exe"].map(|n| (n.to_string(), b"fake-binary".to_vec()));

        let bytes = build_zip(&outputs, &bins, &test_skills()).expect("build_zip");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("read back the zip");

        let names: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().to_string())
            .collect();
        assert!(names.contains(&"claude-agents/agents/coder.md".to_string()));
        assert!(names.contains(&"claude-agents/agents/bin/agent-guard.exe".to_string()));
        assert!(names.contains(&"claude-agents/agents/bin/room-asks.exe".to_string()));
        assert!(names.contains(&"claude-agents/install.sh".to_string()));
        assert!(names.contains(&"claude-agents/README.md".to_string()));
        assert!(names.contains(&"claude-agents/skills/illustrate/SKILL.md".to_string()));
        assert!(names.contains(&"claude-agents/skills/illustrate/".to_string()));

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

        let asks = zip
            .by_name("claude-agents/agents/bin/room-asks.exe")
            .unwrap();
        assert_eq!(asks.unix_mode(), Some(0o100_755));
        drop(asks);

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

    fn test_skills() -> BTreeMap<String, Vec<u8>> {
        let mut skills = BTreeMap::new();
        skills.insert("illustrate/SKILL.md".to_string(), b"skill".to_vec());
        skills
    }

    fn test_prompts() -> BTreeMap<String, String> {
        let mut prompts = BTreeMap::new();
        prompts.insert("coder.md".to_string(), "coder body\n".to_string());
        prompts.insert("scribe.md".to_string(), "scribe body\n".to_string());
        prompts
    }

    #[test]
    fn opencode_bundle_has_expected_entries_and_modes() {
        let (bytes, dropped) =
            build_opencode_zip(TEST_PROFILE, &test_prompts(), &test_skills(), false)
                .expect("build");
        assert_eq!(dropped, vec!["$schema", "small_model"]);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        for (name, mode) in [
            ("opencode-agents/agents/a.md", 0o100_644),
            ("opencode-agents/agents/b.md", 0o100_644),
            ("opencode-agents/README.md", 0o100_644),
            ("opencode-agents/skills/illustrate/SKILL.md", 0o100_644),
            ("opencode-agents/skills/illustrate/", 0o40_755),
            ("opencode-agents/bin/oc", 0o100_755),
            ("opencode-agents/install.sh", 0o100_755),
            ("opencode-agents/bin/oc.ps1", 0o100_644),
            ("opencode-agents/bin/oc.cmd", 0o100_644),
            ("opencode-agents/bin/opencode-env.ps1", 0o100_644),
            ("opencode-agents/install.ps1", 0o100_644),
            ("opencode-agents/global.json", 0o100_644),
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
    fn opencode_bundle_global_json() {
        use std::io::Read;
        let read = |copilot_only| {
            let (bytes, _) =
                build_opencode_zip(TEST_PROFILE, &test_prompts(), &test_skills(), copilot_only)
                    .unwrap();
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            let mut text = String::new();
            zip.by_name("opencode-agents/global.json")
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            serde_json::from_str::<serde_json::Value>(&text).unwrap()
        };
        let g = read(false);
        assert_eq!(g["share"], "disabled");
        assert_eq!(g["autoupdate"], false);
        assert_eq!(g["mcp"]["hindsight"]["type"], "remote");
        assert_eq!(g["permission"]["hindsight_*"], "deny");
        assert!(g.get("enabled_providers").is_none());
        assert_eq!(read(true)["enabled_providers"][0], "github-copilot");
    }

    #[test]
    fn opencode_frontmatter_and_body() {
        let (files, _) = render_opencode_agents("t.jsonc", TEST_PROFILE, &test_prompts()).unwrap();
        let a = &files.iter().find(|(n, _)| n == "a").unwrap().1;
        assert!(
            a.starts_with(
                "---\n\"description\": \"A agent\"\n\"mode\": \"primary\"\n\"model\": \"x/m\"\n\"permission\":\n"
            ),
            "{a}"
        );
        assert!(a.ends_with("\n---\ncoder body\n"), "{a}");
        assert!(a.contains("    \"git *\": \"allow\"\n"), "{a}");
        // the https:// inside a string survived comment stripping
        assert!(strip_jsonc_comments(TEST_PROFILE).contains("https://opencode.ai/config.json"));
    }

    #[test]
    fn opencode_effort_becomes_variant_in_profile_and_bundle() {
        let policies: opencode::Policies = toml::from_str(
            "[global]\nexternal_directory = []\n[bash]\nfull = [[\"*\", \"allow\"]]\n",
        )
        .unwrap();
        let base = opencode::ProfileBase::parse(
            r#"{"agent": {"a": {"model": "x/m"}, "a-opus": {"model": "x/m"}}}"#,
        )
        .unwrap();
        let role = Role::parse(
            "+++\nname = \"a\"\ndescription = \"d\"\ncolor = \"red\"\nmode = \"primary\"\ntools = []\nshell = \"none\"\n+++\nbody\n",
        )
        .unwrap();
        let agents = [("a".to_owned(), &role), ("a-opus".to_owned(), &role)];
        let efforts = BTreeMap::from([("a-opus".to_owned(), "high".to_owned())]);
        let profile = opencode::render_profile("p", &base, &agents, &efforts, &policies).unwrap();
        assert_eq!(
            profile.matches("\"variant\": \"high\"").count(),
            1,
            "{profile}"
        );
        let prompts = BTreeMap::from([
            ("a.md".to_owned(), "body\n".to_owned()),
            ("a-opus.md".to_owned(), "body\n".to_owned()),
        ]);
        let (files, _) = render_opencode_agents("p.jsonc", &profile, &prompts).unwrap();
        assert!(!files[0].1.contains("variant"), "{}", files[0].1);
        assert!(
            files[1].1.contains("variant: high\n")
                || files[1].1.contains("\"variant\": \"high\"\n"),
            "{}",
            files[1].1
        );
    }

    #[test]
    fn opencode_every_profile_agent_yields_a_file() {
        let (files, _) = render_opencode_agents("t.jsonc", TEST_PROFILE, &test_prompts()).unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        // b has no own permission: carries the global rules
        let b = &files[1].1;
        assert!(b.contains("\"skein_*\": \"deny\""), "{b}");
        assert!(b.contains("\"rm *\": \"ask\""), "{b}");
    }

    #[test]
    fn opencode_permission_merge_order() {
        let (files, _) = render_opencode_agents("t.jsonc", TEST_PROFILE, &test_prompts()).unwrap();
        let a = &files[0].1;
        let pos = |needle: &str| {
            a.find(needle)
                .unwrap_or_else(|| panic!("missing {needle} in {a}"))
        };
        // agent's bash map replaces the global one wholesale
        assert!(!a.contains("\"rm *\""), "{a}");
        assert!(!a.contains("\"curl * | sh\""), "{a}");
        assert!(pos("\"*\": \"ask\"") < pos("\"git *\": \"allow\""));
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
        // As in OpenCode, a trailing " *" is optional.
        let matches = |p: &str| {
            glob(p.as_bytes(), input.as_bytes())
                || p.strip_suffix(" *")
                    .is_some_and(|p| glob(p.as_bytes(), input.as_bytes()))
        };
        rules
            .iter()
            .filter(|(k, _)| matches(k))
            .next_back()
            .and_then(|(_, v)| v.as_str().map(str::to_owned))
    }

    /// The committed `agents/opencode/agents` tree must equal what the
    /// bundle renders (the same function), with no extra files.
    #[test]
    fn committed_global_agents_match_render() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../agents");
        let generated = generate_opencode(&root.join("src")).unwrap();
        let expected = render_global_agent_files(&generated).unwrap();
        let dir = root.join("opencode").join("agents");
        let problems = sync_tree("agents/opencode/agents", &dir, "md", &expected, true).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// The committed example local profile, rendered for the real roster
    /// (all roles plus opencode variants).
    fn example_local_profile() -> String {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../agents/src");
        let roles = load_roles(&src).unwrap();
        let mut agents: Vec<(String, &Role)> = roles.iter().map(|(n, r)| (n.clone(), r)).collect();
        let mut efforts = BTreeMap::new();
        for v in load_variants(&src, &roles).unwrap() {
            if v.harnesses.iter().any(|h| h == "opencode") {
                agents.push((v.name.clone(), &roles[&v.from]));
                if let Some(e) = v.set.get("effort") {
                    efforts.insert(v.name.clone(), e.clone());
                }
            }
        }
        let oc = src.join("opencode");
        let policies = opencode::Policies::load(&oc.join("permissions.toml")).unwrap();
        let text =
            fs::read_to_string(oc.join("profiles.local").join("example.jsonc.example")).unwrap();
        let base = opencode::ProfileBase::parse(&text).unwrap();
        opencode::render_profile("example", &base, &agents, &efforts, &policies)
            .unwrap_or_else(|e| panic!("example profile out of date: {e:#}"))
    }

    /// The example must keep parsing and rendering, so it cannot rot when a
    /// role is added.
    #[test]
    fn example_local_profile_renders_for_real_roster() {
        assert!(!example_local_profile().is_empty());
    }

    #[test]
    fn local_agent_files_differ_from_copilot_only_in_model() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../agents/src");
        let generated = generate_opencode(&src).unwrap();
        let copilot = render_global_agent_files(&generated).unwrap();
        let local = render_agent_md_files(
            "example.jsonc",
            &example_local_profile(),
            &generated.prompts,
        )
        .unwrap();
        assert_eq!(
            local.keys().collect::<Vec<_>>(),
            copilot.keys().collect::<Vec<_>>()
        );
        for (name, text) in &local {
            assert_eq!(
                frontmatter(name, text)["model"],
                "selfhosted/my-model",
                "{name}"
            );
            let without_model = |t: &str| {
                t.split('\n')
                    .filter(|l| !l.starts_with("\"model\": "))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            assert_eq!(without_model(text), without_model(&copilot[name]), "{name}");
        }
    }

    #[test]
    fn local_agent_sets_are_synced_and_removed() {
        let tmp = std::env::temp_dir().join(format!("agentgen-sets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let profiles = BTreeMap::from([
            ("p.jsonc".to_owned(), TEST_PROFILE.to_owned()),
            ("q.jsonc".to_owned(), TEST_PROFILE.to_owned()),
        ]);
        let sync = |profiles: &BTreeMap<String, String>, check| {
            sync_local_agents(&tmp, profiles, &test_prompts(), check).unwrap()
        };

        assert_eq!(sync(&profiles, false).len(), 4);
        assert!(tmp.join("p").join("a.md").is_file() && tmp.join("q").join("b.md").is_file());
        assert!(sync(&profiles, true).is_empty());

        // Both profiles gone; only p holds a file agentgen did not write.
        fs::write(tmp.join("p").join("notes.txt"), "mine").unwrap();
        let none = BTreeMap::new();
        let problems = sync(&none, true);
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems.iter().all(|p| p.ends_with("(orphan)")));
        assert!(tmp.join("p").join("a.md").is_file() && tmp.join("q").join("b.md").is_file());

        assert_eq!(sync(&none, false).len(), 4);
        assert!(!tmp.join("p").join("a.md").exists());
        assert!(tmp.join("p").join("notes.txt").is_file());
        assert!(!tmp.join("q").exists());
        assert!(sync(&none, true).is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    /// Passes on case-sensitive and case-insensitive filesystems alike.
    #[test]
    fn local_agent_sets_survive_a_case_only_rename() {
        let tmp = std::env::temp_dir().join(format!("agentgen-case-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let profiles = |names: [&str; 2]| {
            BTreeMap::from(names.map(|n| (format!("{n}.jsonc"), TEST_PROFILE.to_owned())))
        };
        let sync = |names, check| {
            sync_local_agents(&tmp, &profiles(names), &test_prompts(), check).unwrap()
        };
        sync(["Foo", "Bar"], false);
        fs::write(tmp.join("Bar").join("notes.txt"), "mine").unwrap();

        sync(["foo", "bar"], false);
        for name in ["foo", "bar"] {
            for file in ["a.md", "b.md"] {
                assert!(tmp.join(name).join(file).is_file(), "{name}/{file}");
            }
        }
        assert!(tmp.join("Bar").join("notes.txt").is_file());
        let problems = sync(["foo", "bar"], true);
        assert!(problems.is_empty(), "{problems:?}");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn no_local_profiles_creates_and_flags_nothing() {
        let tmp = std::env::temp_dir().join(format!("agentgen-nosets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        for check in [true, false] {
            let problems =
                sync_local_agents(&tmp, &BTreeMap::new(), &test_prompts(), check).unwrap();
            assert!(problems.is_empty(), "{problems:?}");
            assert!(!tmp.exists());
        }
    }

    /// The generated copilot profile, as the bundle consumes it: every
    /// agent carries a complete bash policy, and the bundle's merge with
    /// the global map must keep the guard-style denies intact.
    #[test]
    fn real_profile_policies_hold_after_bundle_merge() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../agents/src");
        let generated = generate_opencode(&src).unwrap();
        let profile = &generated.profiles["copilot.jsonc"];
        let (files, _) = render_opencode_agents(PROFILE_FILE, profile, &generated.prompts).unwrap();
        assert!(files.iter().any(|(n, _)| n == "analyst-opus"));
        let root: serde_json::Value = serde_json::from_str(&strip_jsonc_comments(profile)).unwrap();
        let global = root["permission"].as_object().unwrap().clone();
        let bash_of = |name: &str| {
            let own = root["agent"][name]["permission"]
                .as_object()
                .cloned()
                .unwrap();
            let merged = merge_permission(&global, &own);
            merged["bash"].as_object().unwrap().clone()
        };
        let coder = bash_of("coder");
        assert_eq!(resolve(&coder, "cargo test").as_deref(), Some("allow"));
        assert_eq!(
            resolve(&coder, "git reset --hard HEAD").as_deref(),
            Some("deny")
        );
        assert_eq!(
            resolve(&coder, "git push --force origin x").as_deref(),
            Some("deny")
        );
        assert_eq!(resolve(&coder, "rm foo").as_deref(), Some("allow"));
        assert_eq!(resolve(&coder, "sudo ls").as_deref(), Some("ask"));
        let reviewer = bash_of("reviewer");
        assert_eq!(resolve(&reviewer, "rm foo").as_deref(), Some("deny"));
        assert_eq!(resolve(&reviewer, "git status").as_deref(), Some("allow"));
        assert_eq!(
            resolve(&reviewer, "git commit -m x").as_deref(),
            Some("deny")
        );
        assert_eq!(resolve(&reviewer, "git tag -l").as_deref(), Some("allow"));
        assert_eq!(resolve(&reviewer, "git tag v1").as_deref(), Some("deny"));
        let tally = bash_of("tally");
        for c in [
            "room-asks",
            "room-asks --dir /w/x",
            "~/.claude/agents/bin/room-asks",
            "git diff -- '*.rs'",
            "git rev-parse --sq-quote x",
            "~/.claude/agents/bin/room-asks --dir \"/w/x\" --page 2",
            "git diff",
            "git --no-pager diff --stat main...HEAD",
            "git rev-parse HEAD",
            "git merge-base main HEAD",
            "gh issue view 1 --comments",
            "glab issue view 1",
            "tea issues 12 --comments",
            "head -n 5",
            "wc -l",
            "cd /w/x",
        ] {
            assert_eq!(resolve(&tally, c).as_deref(), Some("allow"), "{c}");
        }
        for c in [
            "gh issue comment 1 -b x",
            "gh issue close 1",
            "gh api -X POST repos/a/b/issues",
            "gh issue view 1 --web",
            "gh issue view 1 -w",
            "cat file",
            "git log",
            "git commit -m x",
            "git diff --output=x",
            "git diff HEAD --outp x",
            "git -c diff.external=x diff",
            "GIT_EXTERNAL_DIFF=x git diff",
            "git diff > f",
            "room-asks > f",
            "tee f",
            "rm /w/.claude/agents/bin/room-asks",
            "rm ~/.claude/agents/bin/room-asks",
            "touch x",
            "bash -c \"touch x\"",
            "tea issues create",
            "Out-File x",
            "Remove-Item x",
            // Wildcard paths would span a second program's arguments.
            "\"touch\" \"x/.claude/agents/bin/room-asks\"",
            "/home/u/anytool /home/u/.claude/agents/bin/room-asks y",
            "/Users/u/anytool /Users/u/.claude/agents/bin/room-asks y",
            "C:/Users/u/anytool C:/Users/u/.claude/agents/bin/room-asks y",
            "/home/u/.claude/agents/bin/room-asks",
            "$HOME/.claude/agents/bin/room-asks",
            // Function definitions and the commands inside them.
            "cd () { touch x; }",
            "room-asks () { touch x; }",
            "function cd { touch x; }",
            "touch x",
            "[[ -n x ]]",
            "! git diff",
            "coproc git diff",
            "time git diff",
            "exec touch x",
            ". ./room-asks",
            "source ./room-asks",
            "alias git=touch",
            "~+/git diff",
            "/usr/bin/tou?h x/room-asks",
            "\"cd\" x",
            "g\"\"it diff",
            "% Delete",
            "& .\\git diff",
            // Arguments that hold a second command or a hidden option.
            "room-asks $(touch x)",
            "git diff `touch x`",
            "room-asks <(touch x)",
            "git diff a\rRemove-Item x",
            "git diff a\nRemove-Item x",
            "git diff a\tx",
            "git diff a\u{a0}--output=x",
            "git diff a\u{3000}--output=x",
            "git diff \u{2014}output=x",
            "grep \u{2018}x\u{2019}",
            "git diff a,--output=x",
            "git diff --% x",
            "git diff '\" --output=x \"'",
            "git diff \"a\"\" --output=x \"\"b\"",
            "git diff @{u}",
            "git diff $X",
            "git diff -O/etc/passwd",
            "git diff --help",
            "git diff -h",
            "git rev-parse -h HEAD",
            "git merge-base --help",
            "git diff > nul",
            "git diff >$null",
            "head < f",
        ] {
            assert_eq!(resolve(&tally, c).as_deref(), Some("deny"), "{c}");
        }
        assert_eq!(
            resolve(&bash_of("scribe"), "git commit -m x").as_deref(),
            Some("allow")
        );
        assert_eq!(
            resolve(&bash_of("scribe"), "git push -f").as_deref(),
            Some("deny")
        );
        assert_eq!(
            resolve(&bash_of("orchestrator"), "rm foo").as_deref(),
            Some("allow")
        );
        assert_eq!(
            resolve(&bash_of("orchestrator"), "rm -rf build").as_deref(),
            Some("ask")
        );
        assert_eq!(
            resolve(&bash_of("orchestrator"), "rm -rf /tmp/x").as_deref(),
            Some("allow")
        );
        assert_eq!(
            resolve(&bash_of("orchestrator"), "rm -rf /tmp/../etc").as_deref(),
            Some("deny")
        );
        assert_eq!(
            resolve(&bash_of("orchestrator"), "git push origin main").as_deref(),
            Some("ask")
        );
        assert_eq!(
            resolve(&bash_of("orchestrator"), "git push -f origin main").as_deref(),
            Some("deny")
        );
        assert_eq!(
            resolve(&bash_of("orchestrator"), "sudo ls").as_deref(),
            Some("deny")
        );
        assert_eq!(
            resolve(&bash_of("director"), "sh -s").as_deref(),
            Some("deny")
        );
        assert_eq!(resolve(&coder, "bash script.sh").as_deref(), Some("allow"));
        assert_eq!(resolve(&coder, "bash").as_deref(), Some("deny"));
        let orchestrator = bash_of("orchestrator");
        let rm_cases = [
            ("rm -rf /tmp/x /home/u/data", "ask"),
            ("rm -rf ./a /etc", "ask"),
            ("rm -rf /tmp/x ~/Documents", "ask"),
            ("rm -rf /tmp/", "deny"),
            ("rm -fr /tmp/x ../y", "deny"),
            ("rm -f -r ./a ../b", "deny"),
            ("rm -fr /tmp/x /", "deny"),
            ("rm -rf /tmp/build", "allow"),
            ("rm -rf ./target", "allow"),
            ("rm foo", "allow"),
            ("rm -rf build", "ask"),
        ];
        for (name, rules) in [("orchestrator", &orchestrator), ("coder", &coder)] {
            for (cmd, want) in rm_cases {
                assert_eq!(resolve(rules, cmd).as_deref(), Some(want), "{name}: {cmd}");
            }
        }
    }

    #[test]
    fn opencode_bundle_fails_on_missing_prompt() {
        let mut prompts = test_prompts();
        prompts.remove("scribe.md");
        let err = build_opencode_zip(TEST_PROFILE, &prompts, &test_skills(), false)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("scribe.md") && !err.contains("coder.md"),
            "{err}"
        );
    }
}

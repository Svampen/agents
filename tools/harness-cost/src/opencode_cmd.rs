//! opencode: period report and per-run post-mortem over
//! `~/.local/share/opencode/opencode.db`. opencode records its own USD
//! estimate per message and per session, so that is the primary number;
//! the pricing table is only used for the counterfactual.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use rusqlite::Connection;
use skein_harness::opencode::{self, Session, Tokens};

use crate::fmt::{self, Table, Window};
use crate::pricing::Pricing;

fn open(home: &Path) -> Result<Connection> {
    let path = opencode::db_path(home);
    if !path.exists() {
        bail!("no opencode database at {}", path.display());
    }
    opencode::open_read_only(&path).with_context(|| format!("open {}", path.display()))
}

#[derive(Default)]
struct Bucket {
    calls: u64,
    tokens: Tokens,
    usd: f64,
}

pub struct ReportArgs<'a> {
    pub window: Window,
    pub by: &'a str,
    pub project: Option<&'a str>,
}

fn project_of(cwd: Option<&str>) -> String {
    cwd.map(|c| {
        Path::new(c)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(c)
            .to_owned()
    })
    .unwrap_or_else(|| "?".into())
}

pub fn report(home: &Path, args: &ReportArgs) -> Result<()> {
    let by: Vec<&str> = args.by.split(',').map(str::trim).collect();
    for k in &by {
        if !["model", "day", "project", "agent", "session"].contains(k) {
            bail!("--by must be a comma list of model|day|project|agent|session (got '{k}')");
        }
    }
    let conn = open(home)?;
    let msgs = opencode::assistant_messages(&conn, None, args.window.lo)?;

    let mut groups: BTreeMap<String, Bucket> = BTreeMap::new();
    let mut total = Bucket::default();
    for m in msgs.iter().filter(|m| args.window.contains(m.time_created)) {
        let project = project_of(m.cwd.as_deref());
        if let Some(p) = args.project
            && !project.contains(p)
            && !m.cwd.as_deref().is_some_and(|c| c.contains(p))
        {
            continue;
        }
        let key: Vec<String> = by
            .iter()
            .map(|k| match *k {
                "model" => match (&m.provider_id, &m.model_id) {
                    (Some(p), Some(id)) => format!("{p}/{id}"),
                    (_, Some(id)) => id.clone(),
                    _ => "?".into(),
                },
                "day" => fmt::local_day(m.time_created),
                "project" => project.clone(),
                "session" => m.session_id[..12.min(m.session_id.len())].to_owned(),
                _ => m.agent.clone().unwrap_or_else(|| "?".into()),
            })
            .collect();
        for b in [groups.entry(key.join(" / ")).or_default(), &mut total] {
            b.calls += 1;
            b.tokens.add(&m.tokens);
            b.usd += m.cost;
        }
    }

    println!(
        "opencode usage — {}{}   grouped by {}",
        args.window.label,
        args.project
            .map(|p| format!(", project ~ {p}"))
            .unwrap_or_default(),
        by.join(", ")
    );
    println!();
    let mut t = Table::new(&[
        ("group", false),
        ("calls", true),
        ("input", true),
        ("cache_w", true),
        ("cache_r", true),
        ("output", true),
        ("opencode $", true),
    ]);
    let mut ordered: Vec<(&String, &Bucket)> = groups.iter().collect();
    ordered.sort_by(|a, b| {
        b.1.usd
            .partial_cmp(&a.1.usd)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for (k, b) in ordered {
        t.row(row(&fmt::short(k, 44), b));
    }
    t.row(row("TOTAL", &total));
    t.print();
    println!();
    let cache_share = if total.tokens.total_input() > 0 {
        total.tokens.cache_read as f64 / total.tokens.total_input() as f64 * 100.0
    } else {
        0.0
    };
    println!("cache reads are {cache_share:.0}% of all input tokens");
    println!("$ is opencode's own per-message estimate; local models record $0.");
    Ok(())
}

fn row(name: &str, b: &Bucket) -> Vec<String> {
    vec![
        name.to_owned(),
        fmt::thousands(b.calls),
        fmt::thousands(b.tokens.input),
        fmt::thousands(b.tokens.cache_write),
        fmt::thousands(b.tokens.cache_read),
        fmt::thousands(b.tokens.output),
        fmt::usd(b.usd),
    ]
}

pub struct RunArgs<'a> {
    pub session: Option<&'a str>,
    pub agent: Option<&'a str>,
    pub project: Option<&'a str>,
    pub counterfactual: Option<&'a str>,
    pub pricing: &'a Pricing,
}

fn pick_root(conn: &Connection, args: &RunArgs) -> Result<Session> {
    if let Some(id) = args.session {
        return opencode::session(conn, id)?
            .with_context(|| format!("no session matches '{id}' (or the prefix is ambiguous)"));
    }
    let roots = opencode::root_sessions(conn, args.project)?;
    roots
        .into_iter()
        .find(|s| args.agent.is_none_or(|a| s.agent.as_deref() == Some(a)))
        .context("no matching root session")
}

pub fn run(home: &Path, args: &RunArgs) -> Result<()> {
    let conn = open(home)?;
    let root = pick_root(&conn, args)?;
    let tree = opencode::session_tree(&conn, &root.id)?;

    println!("opencode run {}", root.id);
    println!("dir: {}", root.directory);
    println!(
        "span: {} → {}  ({})",
        fmt::local_datetime(root.time_created),
        fmt::local_datetime(root.time_updated),
        fmt::duration(root.time_updated - root.time_created)
    );
    println!();

    let mut t = Table::new(&[
        ("node", false),
        ("agent", false),
        ("model", false),
        ("input", true),
        ("cache_w", true),
        ("cache_r", true),
        ("output", true),
        ("opencode $", true),
    ]);
    let mut root_usd = 0.0;
    let mut delegated_usd = 0.0;
    let mut delegated: Vec<Session> = Vec::new();
    for (depth, s) in &tree {
        t.row(vec![
            format!("{}{}", "  ".repeat(*depth), fmt::short(&s.title, 36)),
            s.agent.clone().unwrap_or_else(|| "-".into()),
            s.model_ref().unwrap_or_else(|| "-".into()),
            fmt::thousands(s.tokens.input),
            fmt::thousands(s.tokens.cache_write),
            fmt::thousands(s.tokens.cache_read),
            fmt::thousands(s.tokens.output),
            fmt::usd(s.cost),
        ]);
        if *depth == 0 {
            root_usd = s.cost;
        } else {
            delegated_usd += s.cost;
            delegated.push(s.clone());
        }
    }
    t.print();
    println!();

    let total = root_usd + delegated_usd;
    let share = if total > 0.0 {
        root_usd / total * 100.0
    } else {
        100.0
    };
    println!(
        "opencode total: {}   root {} ({share:.0}%)   delegated {} across {} subagent session(s)",
        fmt::usd(total),
        fmt::usd(root_usd),
        fmt::usd(delegated_usd),
        delegated.len()
    );

    let cf_name = args
        .counterfactual
        .map(str::to_owned)
        .or_else(|| root.model_id.clone());
    if let Some(name) = cf_name {
        match args.pricing.resolve(&name) {
            Some(key) => {
                // Aggregated tokens: base tier, long-context tiers are approximate.
                let cf: f64 = delegated
                    .iter()
                    .filter_map(|s| {
                        args.pricing.usd_tokens_base(
                            &key,
                            s.tokens.input,
                            s.tokens.cache_write,
                            s.tokens.cache_read,
                            s.tokens.output,
                        )
                    })
                    .sum();
                let saving = cf - delegated_usd;
                println!(
                    "if the delegated work had run on {key} at Anthropic list price: {}  → saved {} ({:.0}%)",
                    fmt::usd(cf),
                    fmt::usd(saving),
                    if cf > 0.0 { saving / cf * 100.0 } else { 0.0 }
                );
                println!(
                    "(opencode $ may come from a different price list, e.g. Copilot credits; compare shapes, not cents)"
                );
            }
            None => println!("no Anthropic list price for counterfactual model '{name}'"),
        }
    }
    Ok(())
}

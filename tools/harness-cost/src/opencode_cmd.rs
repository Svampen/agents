//! opencode: period report and per-run post-mortem over
//! `~/.local/share/opencode/opencode.db`. opencode records its own USD
//! estimate per message and per session, so that is the primary number;
//! the pricing table is only used for the counterfactual.

use std::collections::{BTreeMap, BTreeSet};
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

/// How one message (or session) is priced.
#[derive(Debug, PartialEq)]
enum Price {
    /// opencode's own recorded cost (also zero-token calls).
    Recorded(f64),
    /// opencode recorded $0 but the model is in pricing.toml.
    List(f64),
    /// Tokens but no cost and no known price.
    Unpriced,
}

/// Classify usage. `per_request` picks the long-context tier from the
/// prompt size (messages); sessions are aggregated and use the base tier.
fn price(
    pricing: &Pricing,
    model_id: Option<&str>,
    cost: f64,
    t: &Tokens,
    per_request: bool,
) -> Price {
    let any_tokens = t.input + t.cache_write + t.cache_read + t.output > 0;
    if cost > 0.0 || !any_tokens {
        return Price::Recorded(cost);
    }
    let usd = model_id.and_then(|m| {
        let key = pricing.resolve(m)?;
        if per_request {
            pricing.usd_tokens(&key, t.input, t.cache_write, t.cache_read, t.output)
        } else {
            pricing.usd_tokens_base(&key, t.input, t.cache_write, t.cache_read, t.output)
        }
    });
    usd.map_or(Price::Unpriced, Price::List)
}

/// Dollar cell: plain amount, "?" when nothing was priced, or "$X + ?".
fn cell(usd: f64, unpriced: u64, priced: u64) -> String {
    if unpriced == 0 {
        fmt::usd(usd)
    } else if priced == 0 && usd == 0.0 {
        "?".to_owned()
    } else {
        format!("{} + ?", fmt::usd(usd))
    }
}

#[derive(Default)]
struct Bucket {
    calls: u64,
    tokens: Tokens,
    usd: f64,
    /// Calls priced from pricing.toml because opencode recorded $0.
    list_calls: u64,
    /// Calls with tokens but no price at all.
    unpriced_calls: u64,
    /// Calls with tokens and a dollar amount (recorded or list).
    priced_calls: u64,
}

impl Bucket {
    fn add_price(&mut self, p: &Price) {
        match p {
            Price::Recorded(c) => {
                self.usd += c;
                if *c > 0.0 {
                    self.priced_calls += 1;
                }
            }
            Price::List(c) => {
                self.usd += c;
                self.list_calls += 1;
                self.priced_calls += 1;
            }
            Price::Unpriced => self.unpriced_calls += 1,
        }
    }

    fn cell(&self) -> String {
        cell(self.usd, self.unpriced_calls, self.priced_calls)
    }
}

pub struct ReportArgs<'a> {
    pub window: Window,
    pub by: &'a str,
    pub project: Option<&'a str>,
    pub pricing: &'a Pricing,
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
        if !["model", "day", "month", "project", "agent", "session"].contains(k) {
            bail!("--by must be a comma list of model|day|month|project|agent|session (got '{k}')");
        }
    }
    let conn = open(home)?;
    let msgs = opencode::assistant_messages(&conn, None, args.window.lo)?;

    let mut groups: BTreeMap<String, Bucket> = BTreeMap::new();
    let mut total = Bucket::default();
    let mut unpriced_models: BTreeSet<String> = BTreeSet::new();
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
                "month" => fmt::local_month(m.time_created),
                "project" => project.clone(),
                "session" => m.session_id[..12.min(m.session_id.len())].to_owned(),
                _ => m.agent.clone().unwrap_or_else(|| "?".into()),
            })
            .collect();
        let p = price(args.pricing, m.model_id.as_deref(), m.cost, &m.tokens, true);
        if p == Price::Unpriced {
            unpriced_models.insert(match (&m.provider_id, &m.model_id) {
                (Some(pr), Some(id)) => format!("{pr}/{id}"),
                (_, Some(id)) => id.clone(),
                _ => "?".into(),
            });
        }
        for b in [groups.entry(key.join(" / ")).or_default(), &mut total] {
            b.calls += 1;
            b.tokens.add(&m.tokens);
            b.add_price(&p);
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
        ("$", true),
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
    println!("$ is opencode's own per-message estimate.");
    if total.list_calls > 0 {
        println!(
            "{} call(s) recorded $0 and were priced at Anthropic list price from pricing.toml.",
            fmt::thousands(total.list_calls)
        );
    }
    if total.unpriced_calls > 0 {
        println!(
            "? = {} call(s) with tokens but no price (opencode recorded $0, model not in pricing.toml): {}",
            fmt::thousands(total.unpriced_calls),
            unpriced_models.into_iter().collect::<Vec<_>>().join(", ")
        );
    }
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
        b.cell(),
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
        ("$", true),
    ]);
    let mut root_b = Bucket::default();
    let mut deleg_b = Bucket::default();
    let mut delegated: Vec<Session> = Vec::new();
    for (depth, s) in &tree {
        let p = price(
            args.pricing,
            s.model_id.as_deref(),
            s.cost,
            &s.tokens,
            false,
        );
        let mut one = Bucket::default();
        one.add_price(&p);
        t.row(vec![
            format!("{}{}", "  ".repeat(*depth), fmt::short(&s.title, 36)),
            s.agent.clone().unwrap_or_else(|| "-".into()),
            s.model_ref().unwrap_or_else(|| "-".into()),
            fmt::thousands(s.tokens.input),
            fmt::thousands(s.tokens.cache_write),
            fmt::thousands(s.tokens.cache_read),
            fmt::thousands(s.tokens.output),
            one.cell(),
        ]);
        let b = if *depth == 0 {
            &mut root_b
        } else {
            delegated.push(s.clone());
            &mut deleg_b
        };
        b.add_price(&p);
    }
    t.print();
    println!();

    let root_usd = root_b.usd;
    let delegated_usd = deleg_b.usd;
    let total = root_usd + delegated_usd;
    let share = if total > 0.0 {
        root_usd / total * 100.0
    } else {
        100.0
    };
    let total_cell = cell(
        total,
        root_b.unpriced_calls + deleg_b.unpriced_calls,
        root_b.priced_calls + deleg_b.priced_calls,
    );
    println!(
        "opencode total: {total_cell}   root {} ({share:.0}%)   delegated {} across {} subagent session(s)",
        root_b.cell(),
        deleg_b.cell(),
        delegated.len()
    );
    let list_n = root_b.list_calls + deleg_b.list_calls;
    if list_n > 0 {
        println!(
            "{list_n} session(s) recorded $0 and were priced at Anthropic list price from pricing.toml."
        );
    }
    let unpriced_n = root_b.unpriced_calls + deleg_b.unpriced_calls;
    if unpriced_n > 0 {
        println!(
            "? = {unpriced_n} session(s) with tokens but no price (opencode recorded $0, model not in pricing.toml)"
        );
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(input: u64, output: u64) -> Tokens {
        Tokens {
            input,
            output,
            ..Default::default()
        }
    }

    #[test]
    fn unknown_model_is_unpriced() {
        let p = Pricing::load(None).unwrap();
        let got = price(&p, Some("custom/model-x"), 0.0, &toks(100, 10), true);
        assert_eq!(got, Price::Unpriced);
        let mut b = Bucket::default();
        b.add_price(&got);
        assert_eq!(b.cell(), "?");
        assert_eq!(price(&p, None, 0.0, &toks(1, 1), true), Price::Unpriced);
    }

    #[test]
    fn known_model_is_list_priced() {
        let p = Pricing::load(None).unwrap();
        let got = price(
            &p,
            Some("github-copilot/claude-sonnet-5-5"),
            0.0,
            &toks(0, 1_000_000),
            true,
        );
        let Price::List(usd) = got else {
            panic!("expected List, got {got:?}");
        };
        assert!((usd - 10.0).abs() < 1e-9);
        let base = price(
            &p,
            Some("claude-sonnet-5-5"),
            0.0,
            &toks(0, 1_000_000),
            false,
        );
        assert_eq!(base, Price::List(usd));
    }

    #[test]
    fn recorded_cost_wins() {
        let p = Pricing::load(None).unwrap();
        assert_eq!(
            price(&p, Some("custom/model-x"), 0.5, &toks(10, 10), true),
            Price::Recorded(0.5)
        );
        assert_eq!(
            price(&p, Some("custom/model-x"), 0.0, &toks(0, 0), true),
            Price::Recorded(0.0)
        );
    }

    #[test]
    fn mixed_bucket_renders_plus_question() {
        let mut b = Bucket::default();
        b.add_price(&Price::Recorded(1.23));
        b.add_price(&Price::Unpriced);
        assert_eq!(b.cell(), format!("{} + ?", fmt::usd(1.23)));
        let mut ok = Bucket::default();
        ok.add_price(&Price::Recorded(1.23));
        assert_eq!(ok.cell(), fmt::usd(1.23));
    }
}

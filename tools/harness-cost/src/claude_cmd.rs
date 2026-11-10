//! Claude Code: period report and per-run post-mortem over the JSONL
//! transcripts under `~/.claude/projects`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use skein_harness::claude::{self, AssistantRow, Row, SessionFile, Usage};

use crate::fmt::{self, Table, Window};
use crate::pricing::Pricing;

/// Claude writes placeholder rows with this model name and zero usage.
const SYNTHETIC: &str = "<synthetic>";

/// `agent-<id>.meta.json` next to a subagent transcript.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentMeta {
    pub agent_type: String,
    pub description: String,
    pub tool_use_id: String,
    pub spawn_depth: u32,
}

fn read_meta(agent_jsonl: &Path) -> AgentMeta {
    let meta_path = agent_jsonl.with_extension("meta.json");
    std::fs::read_to_string(meta_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// One API response after dedupe, with where it came from.
struct Call {
    model: String,
    usage: Usage,
    ts: Option<i64>,
    cwd: Option<String>,
    session_id: String,
    /// `main` for the session transcript, else the subagent's type.
    agent: String,
}

/// Read a transcript (main or subagent) into deduped calls. Returns how
/// many of the kept calls come after the last `cost-state` row, or `None`
/// when the transcript has no such row.
fn calls_from(path: &Path, session_id: &str, agent: &str, out: &mut Vec<Call>) -> Option<usize> {
    let Ok(rows) = claude::rows(path) else {
        return None;
    };
    calls_from_rows(rows, session_id, agent, out)
}

fn calls_from_rows(
    rows: impl IntoIterator<Item = Row>,
    session_id: &str,
    agent: &str,
    out: &mut Vec<Call>,
) -> Option<usize> {
    let mut seen = HashSet::new();
    let mut after_last_cost_state = None;
    for row in rows {
        match row {
            Row::CostState(_) => after_last_cost_state = Some(0),
            Row::Assistant(a) => {
                if !keep(&a, &mut seen) {
                    continue;
                }
                if let Some(n) = after_last_cost_state.as_mut() {
                    *n += 1;
                }
                out.push(Call {
                    model: a.model.unwrap_or_else(|| "unknown".into()),
                    usage: a.usage,
                    ts: a.timestamp_ms,
                    cwd: a.cwd,
                    session_id: session_id.to_owned(),
                    agent: agent.to_owned(),
                });
            }
            _ => {}
        }
    }
    after_last_cost_state
}

/// The last cost-state snapshot per session, summed, with how many of the
/// sessions had one. Claude Code writes the row only at a few moments, so
/// this is a lower bound over a subset, never a session total.
#[derive(Default)]
struct Snapshots {
    usd: f64,
    with_row: usize,
    sessions: usize,
}

impl Snapshots {
    fn add(&mut self, cost_state: Option<&claude::CostState>) {
        self.sessions += 1;
        if let Some(cs) = cost_state {
            self.with_row += 1;
            self.usd += cs.total_cost_usd;
        }
    }

    fn line(&self) -> String {
        if self.with_row == 0 {
            return format!(
                "Claude cost-state snapshot: none of the {} sessions has one",
                self.sessions
            );
        }
        format!(
            "Claude cost-state snapshot (last per session): {}, {} of {} sessions have one; a lower bound, not comparable with the API-equivalent total",
            fmt::usd(self.usd),
            self.with_row,
            self.sessions
        )
    }
}

fn keep(a: &AssistantRow, seen: &mut HashSet<String>) -> bool {
    if a.model.as_deref() == Some(SYNTHETIC) {
        return false;
    }
    match a.dedupe_key() {
        Some(k) => seen.insert(k),
        None => true,
    }
}

fn project_name(cwd: Option<&str>, session: &SessionFile) -> String {
    cwd.map(|c| {
        Path::new(c)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(c)
            .to_owned()
    })
    .unwrap_or_else(|| {
        session
            .project_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_owned()
    })
}

#[derive(Default)]
struct Bucket {
    calls: u64,
    usage: Usage,
    usd: f64,
    unknown: bool,
}

pub struct ReportArgs<'a> {
    pub window: Window,
    pub by: &'a str,
    pub project: Option<&'a str>,
    /// Keep only sessions that ran as this agent definition; `plain`
    /// keeps sessions with no agent setting.
    pub ran_as: Option<&'a str>,
    pub pricing: &'a Pricing,
}

/// Label for the agent definition a session ran as.
const PLAIN: &str = "plain";

fn ran_as_label(agent_setting: Option<&str>) -> &str {
    agent_setting.filter(|s| !s.is_empty()).unwrap_or(PLAIN)
}

fn ran_as_matches(filter: Option<&str>, agent_setting: Option<&str>) -> bool {
    filter.is_none_or(|f| f.eq_ignore_ascii_case(ran_as_label(agent_setting)))
}

pub fn report(home: &Path, args: &ReportArgs) -> Result<()> {
    let by: Vec<&str> = args.by.split(',').map(str::trim).collect();
    for k in &by {
        if ![
            "model", "day", "month", "project", "session", "agent", "ran-as",
        ]
        .contains(k)
        {
            bail!(
                "--by must be a comma list of model|day|month|project|session|agent|ran-as (got '{k}')"
            );
        }
    }

    let mut groups: BTreeMap<String, Bucket> = BTreeMap::new();
    let mut total = Bucket::default();
    let mut snapshots = Snapshots::default();
    let mut unknown_models = HashSet::new();
    let mut sessions_seen = 0;

    for session in claude::list_sessions(home) {
        let mut calls = Vec::new();
        calls_from(&session.path, &session.session_id, "main", &mut calls);
        for sub in session.subagent_files() {
            let meta = read_meta(&sub);
            let agent = if meta.agent_type.is_empty() {
                "subagent".to_owned()
            } else {
                meta.agent_type
            };
            calls_from(&sub, &session.session_id, &agent, &mut calls);
        }
        let cwd = calls.iter().find_map(|c| c.cwd.clone());
        let project = project_name(cwd.as_deref(), &session);
        if let Some(p) = args.project
            && !project.contains(p)
            && !cwd.as_deref().is_some_and(|c| c.contains(p))
        {
            continue;
        }
        // Claude's own total, taken once per session when the session
        // has any call inside the window.
        let in_window: Vec<&Call> = calls
            .iter()
            .filter(|c| c.ts.is_some_and(|t| args.window.contains(t)))
            .collect();
        if in_window.is_empty() {
            continue;
        }
        let summary = claude::rows(&session.path)
            .map(claude::summarize)
            .unwrap_or_default();
        if !ran_as_matches(args.ran_as, summary.agent_setting.as_deref()) {
            continue;
        }
        let ran_as = ran_as_label(summary.agent_setting.as_deref()).to_owned();
        sessions_seen += 1;
        snapshots.add(summary.cost_state.as_ref());
        for c in in_window {
            let usd = args.pricing.usd_claude(&c.model, &c.usage);
            if usd.is_none() {
                unknown_models.insert(c.model.clone());
            }
            let key: Vec<String> = by
                .iter()
                .map(|k| match *k {
                    "model" => c.model.clone(),
                    "day" => c.ts.map(fmt::local_day).unwrap_or_else(|| "?".into()),
                    "month" => c.ts.map(fmt::local_month).unwrap_or_else(|| "?".into()),
                    "project" => project.clone(),
                    "session" => c.session_id[..8.min(c.session_id.len())].to_owned(),
                    "ran-as" => ran_as.clone(),
                    _ => c.agent.clone(),
                })
                .collect();
            for b in [groups.entry(key.join(" / ")).or_default(), &mut total] {
                b.calls += 1;
                b.usage.add(&c.usage);
                b.usd += usd.unwrap_or(0.0);
                b.unknown |= usd.is_none();
            }
        }
    }

    println!(
        "Claude Code usage — {}{}{}   grouped by {}",
        args.window.label,
        args.project
            .map(|p| format!(", project ~ {p}"))
            .unwrap_or_default(),
        args.ran_as
            .map(|a| format!(", ran as {a}"))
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
        ("api $", true),
    ]);
    let mut ordered: Vec<(&String, &Bucket)> = groups.iter().collect();
    ordered.sort_by(|a, b| {
        b.1.usd
            .partial_cmp(&a.1.usd)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for (k, b) in ordered {
        t.row(bucket_row(&fmt::short(k, 44), b));
    }
    t.row(bucket_row("TOTAL", &total));
    t.print();
    println!();
    println!(
        "sessions in window: {sessions_seen}   API-equivalent: {}",
        fmt::usd(total.usd)
    );
    println!("{}", snapshots.line());
    let cache_share = if total.usage.total_input() > 0 {
        total.usage.cache_read as f64 / total.usage.total_input() as f64 * 100.0
    } else {
        0.0
    };
    println!("cache reads are {cache_share:.0}% of all input tokens");
    if !unknown_models.is_empty() {
        let mut m: Vec<_> = unknown_models.into_iter().collect();
        m.sort();
        println!("* no price for: {} (counted at $0)", m.join(", "));
    }
    println!(
        "API-equivalent uses Anthropic list prices; on a subscription it is a comparison number, not a bill."
    );
    Ok(())
}

fn bucket_row(name: &str, b: &Bucket) -> Vec<String> {
    vec![
        name.to_owned(),
        fmt::thousands(b.calls),
        fmt::thousands(b.usage.input),
        fmt::thousands(b.usage.cache_creation),
        fmt::thousands(b.usage.cache_read),
        fmt::thousands(b.usage.output),
        format!("{}{}", fmt::usd(b.usd), if b.unknown { "*" } else { "" }),
    ]
}

// ── run post-mortem ────────────────────────────────────────────────

pub struct RunArgs<'a> {
    pub session: Option<&'a str>,
    pub project: Option<&'a str>,
    /// When picking the latest session, require it to have run as this
    /// agent definition (`plain` for none).
    pub ran_as: Option<&'a str>,
    pub counterfactual: Option<&'a str>,
    /// Price the main session's own token mix as if it had run on this
    /// model (alias or id). Repeatable.
    pub main_on: &'a [String],
    pub pricing: &'a Pricing,
}

struct Node {
    label: String,
    detail: String,
    model_usage: BTreeMap<String, (u64, Usage)>,
    /// Per-call USD summed per model (None once any call lacks a rate).
    model_usd: BTreeMap<String, Option<f64>>,
    usd: f64,
    unknown: bool,
    first: Option<i64>,
    last: Option<i64>,
    /// Deduped calls after the last `cost-state` row (None: no such row).
    after_cost_state: Option<usize>,
    /// Deduped calls in total.
    call_count: usize,
}

fn node_from(path: &Path, label: &str, detail: &str, pricing: &Pricing) -> Node {
    let mut calls = Vec::new();
    let after_cost_state = calls_from(path, "", "", &mut calls);
    let mut n = Node {
        after_cost_state,
        call_count: calls.len(),
        label: label.to_owned(),
        detail: detail.to_owned(),
        model_usage: BTreeMap::new(),
        model_usd: BTreeMap::new(),
        usd: 0.0,
        unknown: false,
        first: None,
        last: None,
    };
    for c in calls {
        let e = n.model_usage.entry(c.model.clone()).or_default();
        e.0 += 1;
        e.1.add(&c.usage);
        let call_usd = pricing.usd_claude(&c.model, &c.usage);
        let mu = n.model_usd.entry(c.model.clone()).or_insert(Some(0.0));
        *mu = mu.zip(call_usd).map(|(a, b)| a + b);
        match call_usd {
            Some(u) => n.usd += u,
            None => n.unknown = true,
        }
        if let Some(t) = c.ts {
            n.first = Some(n.first.map_or(t, |f| f.min(t)));
            n.last = Some(n.last.map_or(t, |l| l.max(t)));
        }
    }
    n
}

fn pick_session(home: &Path, args: &RunArgs) -> Result<SessionFile> {
    let sessions = claude::list_sessions(home);
    if let Some(prefix) = args.session {
        let mut hits: Vec<SessionFile> = sessions
            .into_iter()
            .filter(|s| s.session_id.starts_with(prefix))
            .collect();
        return match hits.len() {
            0 => bail!("no session id starts with '{prefix}'"),
            1 => Ok(hits.remove(0)),
            n => bail!("'{prefix}' matches {n} sessions; give more characters"),
        };
    }
    // Latest: by file modification time, filtered by project substring
    // against the encoded project dir (cheap) — avoids parsing every file.
    let mut best: Option<(std::time::SystemTime, SessionFile)> = None;
    for s in sessions {
        if let Some(p) = args.project {
            let enc = s
                .project_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            if !enc.to_ascii_lowercase().contains(&p.to_ascii_lowercase()) {
                continue;
            }
        }
        let Ok(m) = std::fs::metadata(&s.path).and_then(|m| m.modified()) else {
            continue;
        };
        if best.as_ref().is_some_and(|(t, _)| m <= *t) {
            continue;
        }
        // Only parse the transcript when a --ran-as filter needs it.
        if args.ran_as.is_some() {
            let setting = claude::rows(&s.path)
                .map(claude::summarize)
                .unwrap_or_default()
                .agent_setting;
            if !ran_as_matches(args.ran_as, setting.as_deref()) {
                continue;
            }
        }
        best = Some((m, s));
    }
    best.map(|(_, s)| s)
        .context("no Claude sessions found (or none matching --project / --ran-as)")
}

pub fn run(home: &Path, args: &RunArgs) -> Result<()> {
    let session = pick_session(home, args)?;
    let pricing = args.pricing;

    let main = node_from(&session.path, "main", "", pricing);
    let summary = claude::rows(&session.path)
        .map(claude::summarize)
        .unwrap_or_default();
    let mut subs: Vec<Node> = session
        .subagent_files()
        .iter()
        .map(|p: &PathBuf| {
            let meta = read_meta(p);
            let id = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("agent")
                .trim_start_matches("agent-")
                .to_owned();
            let label = if meta.agent_type.is_empty() {
                format!("agent {id}")
            } else {
                format!("{} {}", meta.agent_type, &id[..6.min(id.len())])
            };
            node_from(p, &label, &meta.description, pricing)
        })
        .collect();
    subs.sort_by_key(|n| n.first.unwrap_or(i64::MAX));

    println!("Claude Code run {}", session.session_id);
    if let Some(cwd) = &summary.cwd {
        println!("cwd: {cwd}");
    }
    println!("ran as: {}", ran_as_label(summary.agent_setting.as_deref()));
    if let (Some(f), Some(l)) = (summary.first_timestamp_ms, summary.last_timestamp_ms) {
        println!(
            "span: {} → {}  ({})",
            fmt::local_datetime(f),
            fmt::local_datetime(l),
            fmt::duration(l - f)
        );
    }
    if let Some(cs) = &summary.cost_state {
        println!(
            "Claude cost-state snapshot: {}  (last cost-state row, not a session total; lines +{} −{}, api time {})",
            fmt::usd(cs.total_cost_usd),
            cs.total_lines_added,
            cs.total_lines_removed,
            fmt::duration(cs.total_api_duration_ms as i64)
        );
        if let Some(k) = main.after_cost_state {
            println!("  {k} of {} main calls came after it", main.call_count);
        }
    }
    println!();

    let mut t = Table::new(&[
        ("node", false),
        ("model", false),
        ("calls", true),
        ("input", true),
        ("cache_w", true),
        ("cache_r", true),
        ("output", true),
        ("api $", true),
    ]);
    let mut delegated_usd = 0.0;
    let mut delegated_usage: Vec<(String, Usage)> = Vec::new();
    for (i, n) in std::iter::once(&main).chain(subs.iter()).enumerate() {
        let mut first = true;
        for (model, (calls, usage)) in &n.model_usage {
            let usd = n.model_usd.get(model).copied().flatten();
            t.row(vec![
                if first {
                    if i == 0 {
                        "main".to_owned()
                    } else {
                        format!("  └ {}", fmt::short(&n.label, 28))
                    }
                } else {
                    String::new()
                },
                model.clone(),
                fmt::thousands(*calls),
                fmt::thousands(usage.input),
                fmt::thousands(usage.cache_creation),
                fmt::thousands(usage.cache_read),
                fmt::thousands(usage.output),
                usd.map_or_else(|| "?".to_owned(), fmt::usd),
            ]);
            first = false;
            if i > 0 {
                delegated_usage.push((model.clone(), *usage));
            }
        }
        if i > 0 {
            delegated_usd += n.usd;
            if !n.detail.is_empty() {
                t.row(vec![format!("      {}", fmt::short(&n.detail, 60))]);
            }
        }
    }
    t.print();
    println!();

    let total = main.usd + delegated_usd;
    let primary_share = if total > 0.0 {
        main.usd / total * 100.0
    } else {
        100.0
    };
    println!(
        "API-equivalent total: {}   main {} ({primary_share:.0}%)   delegated {} across {} subagent(s)",
        fmt::usd(total),
        fmt::usd(main.usd),
        fmt::usd(delegated_usd),
        subs.len()
    );
    if main.unknown || subs.iter().any(|n| n.unknown) {
        println!("* some calls used a model with no price and count as $0");
    }

    // Counterfactual: the main session's own token mix on another model.
    // Cache reads dominate, and models differ most on the cache-read
    // rate, so this is the number that decides between orchestrator
    // variants.
    for name in args.main_on {
        match pricing.resolve(name) {
            Some(key) => {
                // Aggregated usage: base tier, long-context tiers are approximate.
                let cf: f64 = main
                    .model_usage
                    .values()
                    .filter_map(|(_, u)| pricing.usd_claude_base(&key, u))
                    .sum();
                let delta = cf - main.usd;
                println!(
                    "if the main session had run on {key}: {} ({}{} vs actual)",
                    fmt::usd(cf),
                    if delta >= 0.0 { "+" } else { "-" },
                    fmt::usd(delta.abs())
                );
            }
            None => println!("no price for --main-on model '{name}'"),
        }
    }

    // Counterfactual: what the delegated work would cost on one model.
    let cf_name = args.counterfactual.map(str::to_owned).or_else(|| {
        main.model_usage
            .iter()
            .max_by_key(|(_, (c, _))| *c)
            .map(|(m, _)| m.clone())
    });
    if subs.is_empty() {
        println!("no subagents were used in this session");
        return Ok(());
    }
    if let Some(name) = cf_name {
        match pricing.resolve(&name) {
            Some(key) => {
                // Aggregated usage: base tier, long-context tiers are approximate.
                let cf: f64 = delegated_usage
                    .iter()
                    .filter_map(|(_, u)| pricing.usd_claude_base(&key, u))
                    .sum();
                let saving = cf - delegated_usd;
                println!(
                    "if the delegated work had run on {key}: {}  → delegation saved {} ({:.0}% of that work)",
                    fmt::usd(cf),
                    fmt::usd(saving),
                    if cf > 0.0 { saving / cf * 100.0 } else { 0.0 }
                );
            }
            None => println!("no price for counterfactual model '{name}'"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assistant(msg: &str) -> String {
        format!(
            r#"{{"type":"assistant","uuid":"u-{msg}","timestamp":"2026-09-08T11:16:21.559Z","sessionId":"s","requestId":"req-{msg}","message":{{"id":"{msg}","model":"claude-fable-5-1","usage":{{"input_tokens":1,"output_tokens":1}}}}}}"#
        )
    }

    fn cost_state(usd: f64) -> String {
        format!(r#"{{"type":"cost-state","sessionId":"s","totalCostUSD":{usd}}}"#)
    }

    fn parse(lines: &[String]) -> Vec<Row> {
        lines.iter().filter_map(|l| claude::parse_row(l)).collect()
    }

    #[test]
    fn calls_after_last_cost_state_are_counted_after_dedupe() {
        let rows = parse(&[
            assistant("m1"),
            cost_state(1.0),
            assistant("m2"),
            cost_state(2.0),
            assistant("m3"),
            assistant("m3"), // streamed duplicate, not a new call
            assistant("m4"),
        ]);
        let mut out = Vec::new();
        let after = calls_from_rows(rows, "s", "main", &mut out);
        assert_eq!(out.len(), 4);
        assert_eq!(after, Some(2));
    }

    #[test]
    fn response_straddling_the_cost_state_row_counts_once_before_it() {
        let rows = parse(&[
            assistant("m1"),
            cost_state(1.0),
            assistant("m1"), // same response written again after the row
            assistant("m2"),
        ]);
        let mut out = Vec::new();
        let after = calls_from_rows(rows, "s", "main", &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(after, Some(1));
    }

    #[test]
    fn no_cost_state_row_means_no_count() {
        let rows = parse(&[assistant("m1"), assistant("m2")]);
        let mut out = Vec::new();
        assert_eq!(calls_from_rows(rows, "s", "main", &mut out), None);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn snapshot_coverage_counts_sessions_with_and_without_a_row() {
        let with = |usd| match claude::parse_row(&cost_state(usd)) {
            Some(Row::CostState(c)) => c,
            _ => panic!("expected cost-state"),
        };
        let mut s = Snapshots::default();
        s.add(Some(&with(1.5)));
        s.add(None);
        s.add(Some(&with(2.0)));
        s.add(None);
        assert_eq!((s.with_row, s.sessions), (2, 4));
        let line = s.line();
        assert!(line.contains("2 of 4 sessions have one"), "{line}");
        assert!(line.contains("lower bound"), "{line}");
        assert!(line.contains("not comparable"), "{line}");
    }

    #[test]
    fn snapshot_line_says_so_when_no_session_has_a_row() {
        let mut s = Snapshots::default();
        s.add(None);
        s.add(None);
        let line = s.line();
        assert!(line.contains("none of the 2 sessions has one"), "{line}");
        assert!(!line.contains('$'), "{line}");
    }
}

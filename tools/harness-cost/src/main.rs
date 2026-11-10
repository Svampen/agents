//! harness-cost — usage and cost reports for Claude Code and opencode
//! sessions, read from the tools' own on-disk stores via `skein-harness`.
//!
//! Two questions, per harness:
//!   report  — where did the tokens go over a period (by model, day,
//!             project, session or agent)?
//!   run     — how did one session perform: the delegation tree, the
//!             primary-vs-subagent split, and what the delegated work
//!             would have cost on one model.

mod claude_cmd;
mod fmt;
mod opencode_cmd;
mod pricing;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};

use crate::fmt::Window;
use crate::pricing::Pricing;

#[derive(Parser)]
#[command(name = "harness-cost", version, about)]
struct Cli {
    /// Override the embedded Anthropic price table (TOML).
    #[arg(long, global = true, value_name = "FILE")]
    pricing: Option<PathBuf>,
    /// Home directory to read stores from (default: the current user's).
    #[arg(long, global = true, value_name = "DIR")]
    home: Option<PathBuf>,
    #[command(subcommand)]
    harness: Harness,
}

#[derive(Subcommand)]
enum Harness {
    /// Claude Code transcripts under ~/.claude/projects
    Claude {
        #[command(subcommand)]
        cmd: ClaudeCmd,
    },
    /// opencode's sqlite database under ~/.local/share/opencode
    Opencode {
        #[command(subcommand)]
        cmd: OpencodeCmd,
    },
}

#[derive(Args)]
struct Period {
    /// Only the last N calendar days (local time).
    #[arg(long, conflicts_with_all = ["month", "all"])]
    days: Option<u32>,
    /// One month, YYYY-MM (default: the current month).
    #[arg(long, conflicts_with = "all")]
    month: Option<String>,
    /// Entire history.
    #[arg(long)]
    all: bool,
    /// Only sessions whose project name or cwd contains this text.
    #[arg(long, value_name = "SUBSTR")]
    project: Option<String>,
}

impl Period {
    fn window(&self) -> Result<Window> {
        Window::from_args(self.all, self.days, self.month.as_deref())
    }
}

#[derive(Subcommand)]
enum ClaudeCmd {
    /// Token and cost roll-up over a period.
    Report {
        #[command(flatten)]
        period: Period,
        /// Grouping: model | day | month | project | session | agent | ran-as, comma-separated for nesting.
        #[arg(long, default_value = "model")]
        by: String,
        /// Only sessions that ran as this agent definition (e.g. `orchestrator`); `plain` for none.
        #[arg(long, value_name = "AGENT")]
        ran_as: Option<String>,
    },
    /// Post-mortem of one session: main transcript plus every subagent.
    Run {
        /// Session id or unique prefix. Default: the most recently modified transcript.
        session: Option<String>,
        /// Restrict the default pick to project dirs containing this text.
        #[arg(long, value_name = "SUBSTR")]
        project: Option<String>,
        /// Restrict the default pick to sessions that ran as this agent definition; `plain` for none.
        #[arg(long, value_name = "AGENT")]
        ran_as: Option<String>,
        /// Price the delegated work as if it had run on this model
        /// (alias like `fable`/`opus`, or a model id). Default: the main session's model.
        #[arg(long, value_name = "MODEL")]
        counterfactual: Option<String>,
        /// Price the main session's own token mix on this model instead (repeatable):
        /// the number that decides between orchestrator variants.
        #[arg(long, value_name = "MODEL")]
        main_on: Vec<String>,
    },
}

#[derive(Subcommand)]
enum OpencodeCmd {
    /// Token and cost roll-up over a period.
    Report {
        #[command(flatten)]
        period: Period,
        /// Grouping: model | day | month | project | agent | session, comma-separated for nesting.
        #[arg(long, default_value = "model")]
        by: String,
    },
    /// Post-mortem of one root session and the subagent sessions it spawned.
    Run {
        /// Session id or unique prefix. Default: the latest root session.
        session: Option<String>,
        /// When picking the latest, require this root agent name.
        #[arg(long)]
        agent: Option<String>,
        /// When picking the latest, require the directory to contain this text.
        #[arg(long, value_name = "SUBSTR")]
        project: Option<String>,
        /// Price the delegated work as if it had run on this model. Default: the root's model.
        #[arg(long, value_name = "MODEL")]
        counterfactual: Option<String>,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let pricing = Pricing::load(cli.pricing.as_deref())?;
    let home = match cli.home {
        Some(h) => h,
        None => skein_harness::home_dir().context("no home directory (HOME/USERPROFILE unset)")?,
    };

    match cli.harness {
        Harness::Claude { cmd } => match cmd {
            ClaudeCmd::Report { period, by, ran_as } => claude_cmd::report(
                &home,
                &claude_cmd::ReportArgs {
                    window: period.window()?,
                    by: &by,
                    project: period.project.as_deref(),
                    ran_as: ran_as.as_deref(),
                    pricing: &pricing,
                },
            ),
            ClaudeCmd::Run {
                session,
                project,
                ran_as,
                counterfactual,
                main_on,
            } => claude_cmd::run(
                &home,
                &claude_cmd::RunArgs {
                    session: session.as_deref(),
                    project: project.as_deref(),
                    ran_as: ran_as.as_deref(),
                    counterfactual: counterfactual.as_deref(),
                    main_on: &main_on,
                    pricing: &pricing,
                },
            ),
        },
        Harness::Opencode { cmd } => match cmd {
            OpencodeCmd::Report { period, by } => opencode_cmd::report(
                &home,
                &opencode_cmd::ReportArgs {
                    window: period.window()?,
                    by: &by,
                    project: period.project.as_deref(),
                    pricing: &pricing,
                },
            ),
            OpencodeCmd::Run {
                session,
                agent,
                project,
                counterfactual,
            } => opencode_cmd::run(
                &home,
                &opencode_cmd::RunArgs {
                    session: session.as_deref(),
                    agent: agent.as_deref(),
                    project: project.as_deref(),
                    counterfactual: counterfactual.as_deref(),
                    pricing: &pricing,
                },
            ),
        },
    }
}

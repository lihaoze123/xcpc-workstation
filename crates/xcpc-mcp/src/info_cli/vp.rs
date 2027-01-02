//! `xcpc info vp` subcommand handler.

use std::path::Path;
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::Arc;

use clap::Subcommand;
use serde_json::json;
use xcpc_info::{BoardRuleSet, BoardRunStatus, InfoService};
use xcpc_plugin::{PluginManager, SystemKeyringStore, UreqHttpClient};

use super::info_fatal;
use crate::{Cli, Fatal, open_workspace_optional};

#[derive(Subcommand)]
pub(crate) enum InfoVpCommand {
    /// Start a new local Virtual Participation (VP) session.
    Start {
        /// Indexed contest ID.
        contest_id: String,
        /// Virtual team display name (default: `Virtual Team`).
        #[arg(long, default_value = "Virtual Team")]
        team: String,
        /// Disable last-hour scoreboard freeze simulation.
        #[arg(long)]
        no_freeze: bool,
        /// Scoring ruleset (`original`, `icpc`, `ccpc2026`).
        #[arg(long = "rule-set")]
        rule_set: Option<String>,
    },
    /// Record a manual submission run in an active VP session.
    Submit {
        /// VP session ID.
        session_id: String,
        /// Problem label (e.g. `A`, `B`) or 0-based index.
        problem_label: String,
        /// Submission verdict (`AC`, `WA`, `TLE`, `MLE`, `RE`, `CE`).
        status: String,
        /// Timestamp in minutes since VP start (defaults to session elapsed time).
        #[arg(long)]
        at: Option<u64>,
    },
    /// Finish a VP session, locking final rank/medal and returning upsolve recommendations.
    /// With a writable workspace, its AC problems are recorded in `training/logs.jsonl`.
    Finish {
        /// VP session ID.
        session_id: String,
    },
    /// List persisted local VP sessions.
    List {
        /// Optional contest ID filter.
        #[arg(long)]
        contest: Option<String>,
        /// Maximum number of sessions to return.
        #[arg(long)]
        limit: Option<usize>,
    },
}

fn vp_fatal((code, message): (String, String)) -> Fatal {
    let static_code: &'static str = match code.as_str() {
        "read_only" => "read_only",
        "not_found" => "not_found",
        "validation" => "validation",
        "no_workspace" => "no_workspace",
        _ => "vp_error",
    };
    Fatal {
        code: static_code,
        message,
        human: None,
        exit_code: 2,
    }
}

pub(super) fn run_vp(
    cli: &Cli,
    data_dir: &Path,
    pm: &PluginManager,
    svc: &InfoService,
    action: &InfoVpCommand,
) -> Result<ExitCode, Fatal> {
    let ws = open_workspace_optional(cli)?.ok_or_else(|| Fatal {
        code: "no_workspace",
        message:
            "VP sessions require an open workspace (pass `-w <dir>` or run inside a workspace)"
                .to_owned(),
        human: None,
        exit_code: 2,
    })?;
    if !ws.is_read_only() {
        xcpc_app::vp_store::import_legacy_vp_export(&ws, data_dir).map_err(vp_fatal)?;
    }

    match action {
        InfoVpCommand::Start {
            contest_id,
            team,
            no_freeze,
            rule_set,
        } => {
            let parsed_rule = match rule_set.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(raw) => BoardRuleSet::from_str(raw).map_err(info_fatal)?,
                None => BoardRuleSet::Original,
            };
            let session =
                xcpc_app::vp_store::start_vp(&ws, svc, contest_id, team, !*no_freeze, parsed_rule)
                    .map_err(vp_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "session": session,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "Started VP session {} for {} (team={})",
                    session.id, session.contest_title, session.team_name
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoVpCommand::Submit {
            session_id,
            problem_label,
            status,
            at,
        } => {
            let parsed_status = BoardRunStatus::from_str(status).map_err(info_fatal)?;
            let session = xcpc_app::vp_store::get_vp_session(&ws, session_id)
                .map_err(vp_fatal)?
                .ok_or_else(|| Fatal {
                    code: "not_found",
                    message: format!("VP session not found: {session_id}"),
                    human: None,
                    exit_code: 2,
                })?;
            let summary = svc
                .get_board_contest_meta(&session.contest_id)
                .map_err(info_fatal)?
                .ok_or_else(|| Fatal {
                    code: "not_found",
                    message: format!("board contest not found: {}", session.contest_id),
                    human: None,
                    exit_code: 2,
                })?;
            let mut meta = summary.meta;
            meta.ensure_problem_labels();
            let problem_index = meta
                .resolve_problem_index(problem_label)
                .ok_or_else(|| Fatal {
                    code: "validation",
                    message: format!(
                        "unknown problem label '{problem_label}' for contest {}",
                        summary.id
                    ),
                    human: None,
                    exit_code: 2,
                })?;
            let timestamp_seconds = at
                .map(|m| m.saturating_mul(60))
                .unwrap_or(session.elapsed_seconds);
            let run = xcpc_app::vp_store::add_vp_run(
                &ws,
                session_id,
                problem_index,
                timestamp_seconds,
                parsed_status,
                Some("manual"),
                None,
            )
            .map_err(vp_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "run": run,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "Recorded VP run {} ({} {} at {}m)",
                    run.id,
                    problem_label,
                    run.status,
                    run.timestamp_seconds / 60
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoVpCommand::Finish { session_id } => {
            let session = xcpc_app::vp_store::get_vp_session(&ws, session_id)
                .map_err(vp_fatal)?
                .ok_or_else(|| Fatal {
                    code: "not_found",
                    message: format!("VP session not found: {session_id}"),
                    human: None,
                    exit_code: 2,
                })?;
            let _ = xcpc_app::info::ensure_board_contest_data_loaded_with_host(
                pm,
                svc,
                &session.contest_id,
                false,
                Arc::new(UreqHttpClient::new()),
                Arc::new(SystemKeyringStore::new()),
            )
            .map_err(info_fatal)?;
            let summary =
                xcpc_app::vp_store::finish_vp(&ws, svc, session_id, None).map_err(vp_fatal)?;
            if !ws.is_read_only() {
                let _ = xcpc_app::practice::record_vp_acs(svc, &ws, session_id);
            }
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "summary": summary,
                    }))
                    .expect("serializable")
                );
            } else {
                let rank = summary
                    .session
                    .final_rank
                    .map(|r| format!("#{r}"))
                    .unwrap_or_else(|| "-".to_owned());
                let medal = summary
                    .session
                    .final_medal
                    .map(|m| m.as_str())
                    .unwrap_or("none");
                println!(
                    "Finished VP {} ({}) — rank={}, medal={}, solved={}, penalty={}m",
                    summary.session.id,
                    summary.session.contest_title,
                    rank,
                    medal,
                    summary.session.solved_count,
                    summary.session.penalty_minutes
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoVpCommand::List { contest, limit } => {
            let sessions = xcpc_app::vp_store::list_vp_sessions(&ws, contest.as_deref(), *limit)
                .map_err(vp_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "sessions": sessions,
                    }))
                    .expect("serializable")
                );
            } else if sessions.is_empty() {
                println!("No VP sessions found.");
            } else {
                for s in &sessions {
                    let status = if s.ended_at.is_some() {
                        "finished"
                    } else {
                        "active"
                    };
                    let rank = s
                        .final_rank
                        .map(|r| format!("#{r}"))
                        .unwrap_or_else(|| "-".to_owned());
                    let medal = s.final_medal.map(|m| m.as_str()).unwrap_or("-");
                    println!(
                        "{}\t{}\t{}\t{}\t{}\t{} ({})",
                        s.id, status, s.contest_title, s.team_name, rank, s.solved_count, medal
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

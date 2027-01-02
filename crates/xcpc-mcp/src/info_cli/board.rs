//! `xcpc info board` subcommand handler.

use std::path::PathBuf;
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::Arc;

use clap::Subcommand;
use serde_json::json;
use xcpc_info::{
    BoardContestQuery, BoardRuleSet, InfoService, StandingsOptions, compute_standings,
};
use xcpc_plugin::{PluginManager, SystemKeyringStore, UreqHttpClient};

use super::info_fatal;
use crate::{Cli, Fatal};

#[derive(Subcommand)]
pub(crate) enum InfoBoardCommand {
    /// List indexed board contests.
    List {
        /// Optional keyword search across contest title and ID.
        #[arg(long)]
        query: Option<String>,
        /// Optional year filter (e.g. `2025`).
        #[arg(long)]
        year: Option<i32>,
        /// Optional top-level group filter, case-insensitive (e.g. `ICPC`, `省赛`).
        #[arg(long)]
        group: Option<String>,
        /// Filter by source ID.
        #[arg(long)]
        source: Option<String>,
        /// Show only contests whose full data is cached locally.
        #[arg(long)]
        cached_only: bool,
        /// Maximum number of contests to return.
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Show computed standings for a contest (lazily fetching remote data if uncached).
    Show {
        /// Contest ID (`<source_id>::<contest_key>`).
        contest_id: String,
        /// Optional time cutoff in minutes from contest start.
        #[arg(long)]
        at: Option<u64>,
        /// Filter rows by team name substring.
        #[arg(long)]
        team: Option<String>,
        /// Filter rows by organization/school substring.
        #[arg(long)]
        org: Option<String>,
        /// Filter rows by group ID (e.g. `official`, `unofficial`, `girl`).
        #[arg(long)]
        group: Option<String>,
        /// Scoring ruleset (`original`, `icpc`, `ccpc2026`).
        #[arg(long = "rule-set")]
        rule_set: Option<String>,
        /// Do not apply contest freeze (show unfrozen results).
        #[arg(long)]
        no_freeze: bool,
    },
    /// Import a local board file (`.srk.json`, `.zip`) or directory (XCPCIO / CLICS).
    #[command(name = "import-local")]
    ImportLocal {
        /// Path to `.srk.json`, `.zip`, or contest directory.
        path: PathBuf,
    },
    /// Clear all cached board contest payloads (preserves VP history).
    #[command(name = "clear-cache")]
    ClearCache,
}

pub(super) fn run_board(
    cli: &Cli,
    pm: &PluginManager,
    svc: &mut InfoService,
    action: &InfoBoardCommand,
) -> Result<ExitCode, Fatal> {
    match action {
        InfoBoardCommand::List {
            query,
            year,
            group,
            source,
            cached_only,
            limit,
        } => {
            if !cli.read_only {
                let _ = xcpc_app::info::sync_plugins_into_info_service(pm, svc);
            }
            let contests = svc
                .list_board_contests(&BoardContestQuery {
                    source_id: source.clone(),
                    query: query.clone(),
                    year: *year,
                    group: group.clone(),
                    cached_only: *cached_only,
                    limit: *limit,
                    offset: None,
                })
                .map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "contests": contests,
                    }))
                    .expect("serializable")
                );
            } else if contests.is_empty() {
                println!("No board contests found.");
            } else {
                for c in &contests {
                    let cached_mark = if c.is_cached { "cached" } else { "index" };
                    let year_str = c
                        .year
                        .map(|y| y.to_string())
                        .unwrap_or_else(|| "-".to_owned());
                    let group_str = if c.meta.group.is_empty() {
                        "-".to_owned()
                    } else {
                        c.meta.group.join(" / ")
                    };
                    println!(
                        "{}\t{}\t{}\t{}\t{}",
                        c.id, year_str, group_str, cached_mark, c.title
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoBoardCommand::Show {
            contest_id,
            at,
            team,
            org,
            group,
            rule_set,
            no_freeze,
        } => {
            let parsed_rule = match rule_set.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(raw) => BoardRuleSet::from_str(raw).map_err(info_fatal)?,
                None => BoardRuleSet::Original,
            };
            let data = if cli.read_only {
                match svc
                    .load_cached_board_contest_data(contest_id)
                    .map_err(info_fatal)?
                {
                    Some(cached) => cached,
                    None => {
                        if svc
                            .get_board_contest_meta(contest_id)
                            .map_err(info_fatal)?
                            .is_some()
                        {
                            return Err(xcpc_storage::Error::ReadOnly.into());
                        }
                        return Err(Fatal {
                            code: "not_found",
                            message: format!("board contest not found: {contest_id}"),
                            human: None,
                            exit_code: 2,
                        });
                    }
                }
            } else {
                xcpc_app::info::ensure_board_contest_data_loaded_with_host(
                    pm,
                    svc,
                    contest_id,
                    false,
                    Arc::new(UreqHttpClient::new()),
                    Arc::new(SystemKeyringStore::new()),
                )
                .map_err(info_fatal)?
            };
            let cutoff_seconds = at.map(|m| m.saturating_mul(60));
            let apply_freeze = !*no_freeze && cutoff_seconds.is_some();
            let standings = compute_standings(
                &data,
                &StandingsOptions {
                    cutoff_seconds,
                    apply_freeze,
                    rule_set: parsed_rule,
                    group_filter: group.as_deref(),
                    team_query: team.as_deref(),
                    org_query: org.as_deref(),
                    virtual_team: None,
                },
            );
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "standings": standings,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "{} (teams={}, rule={}, frozen={})",
                    standings.title, standings.total_teams, standings.rule_set, standings.is_frozen
                );
                for row in standings.rows.iter().take(50) {
                    let rank = row
                        .rank
                        .map(|r| r.to_string())
                        .unwrap_or_else(|| "*".to_owned());
                    let medal = row.medal.map(|m| m.as_str()).unwrap_or("-");
                    let org_name = row.organization.as_deref().unwrap_or("-");
                    println!(
                        "#{rank}\t{}\t{}\t{}\t{} ({})",
                        row.team_name, org_name, medal, row.solved, row.penalty_minutes
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoBoardCommand::ImportLocal { path } => {
            let summary = svc.import_local_board(path).map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "contest": summary,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Imported board contest {} ({})", summary.id, summary.title);
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoBoardCommand::ClearCache => {
            let removed = svc.clear_board_cache().map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "removed": removed,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Cleared {removed} cached board file(s).");
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

//! Training dashboard, logs, progression, skill tree, difficulty, and problem sheets CLI.

use std::process::ExitCode;

use clap::{Subcommand, ValueEnum};
use serde_json::json;
use xcpc_domain::{Difficulty, TrainingLogStatus};

use crate::Cli;
use crate::cli_common::{
    Fatal, level, open_workspace, open_workspace_optional, parse_difficulty_args, resolve_data_dir,
};

#[derive(Subcommand)]
pub(crate) enum TrainingCommand {
    /// Record a manual training status change for a problem and show its derived status.
    Status {
        /// Problem ID (slug under problems/), or `board:<board_contest_id>/<label>` for a VP problem.
        problem_id: String,
        /// Status to record (`todo`, `attempted`, `ac`, or `clear`).
        status: TrainingStatusArg,
    },
    /// Show personal training dashboard metrics, streaks, rating curves, difficulty distribution, and tags.
    Dashboard {
        /// Global time window (`30d`, `90d`, `year`, or `all`).
        #[arg(long, default_value = "all")]
        window: TimeWindowArg,
        /// Heatmap calendar year (defaults to current year).
        #[arg(long)]
        year: Option<i32>,
        /// Minimum difficulty (1-5) for the tag distribution.
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        min_difficulty: Option<u8>,
    },
    /// Show aggregated upcoming/running contests from synced OJ platforms.
    Contests {
        /// Filter by platform ID (e.g. codeforces, atcoder).
        #[arg(long)]
        platform: Option<String>,
        /// Include already finished contests.
        #[arg(long)]
        all: bool,
    },
    /// Query synced OJ submissions with optional per-problem deduplication and filters.
    Submissions {
        /// Deduplicate by problem (show latest attempt, total attempts, and solved status).
        #[arg(long)]
        by_problem: bool,
        /// Only show problems not yet solved (typically combined with `--by-problem`).
        #[arg(long)]
        unsolved: bool,
        /// Filter by platform ID (e.g. codeforces, atcoder).
        #[arg(long)]
        platform: Option<String>,
        /// Filter by normalized verdict (e.g. AC, WA, TLE).
        #[arg(long)]
        verdict: Option<String>,
        /// Minimum self-rated difficulty (1-5, inclusive).
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        min_difficulty: Option<u8>,
        /// Maximum self-rated difficulty (1-5, inclusive).
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        max_difficulty: Option<u8>,
        /// Filter by problem tag (case-insensitive).
        #[arg(long)]
        tag: Option<String>,
        /// Free-text search against problem key, title, and contest ID.
        #[arg(long)]
        search: Option<String>,
        /// Maximum number of rows to return (default 100).
        #[arg(long)]
        limit: Option<usize>,
        /// Number of rows to skip for pagination (default 0).
        #[arg(long)]
        offset: Option<usize>,
    },
    /// Record a manual training log entry (workspace check-in or standalone external/offline record).
    Log {
        /// Existing workspace problem ID (optional; omit for standalone logs).
        #[arg(long = "problem")]
        problem: Option<String>,
        /// Problem title (required for standalone logs unless resolved from URL / problem).
        #[arg(long)]
        title: Option<String>,
        /// Training status to record (`ac`, `attempted`, `todo`, or `clear`).
        #[arg(long, default_value = "ac")]
        status: TrainingStatusArg,
        /// Your difficulty, 1 (very easy) to 5 (very hard).
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        difficulty: Option<u8>,
        /// Comma-separated tags (e.g. `dp,graphs`).
        #[arg(long, value_delimiter = ',')]
        tags: Vec<String>,
        /// Platform label (e.g. `codeforces`, `luogu`, `local`).
        #[arg(long)]
        platform: Option<String>,
        /// External problem URL (offline-resolved via enabled plugins when recognized).
        #[arg(long)]
        url: Option<String>,
        /// Timestamp in RFC 3339 format (defaults to current UTC time).
        #[arg(long)]
        at: Option<String>,
        /// Optional short note for this training entry.
        #[arg(long)]
        note: Option<String>,
    },
    /// Show full-history algorithm skill tree, problem sheets, and milestone achievements progression.
    Progression {
        /// Optional skill tree preset ID (e.g. `builtin:xcpc-default` or `plugin:<id>/<tree>`).
        #[arg(long)]
        preset: Option<String>,
    },
    /// Set or clear a manual status override (`auto`, `learning`, or `proficient`) for a skill node.
    #[command(name = "skill-set")]
    SkillSet {
        /// Skill node ID (e.g. `dsu`, `bbst`, `dp-mono`).
        node_id: String,
        /// Manual status override (`auto`, `learning`, or `proficient`).
        status: SkillStatusArg,
    },
    /// Batch-update manual status overrides (`auto`, `learning`, or `proficient`) for a skill domain.
    #[command(name = "domain-set")]
    DomainSet {
        /// Skill domain ID (e.g. `intro`, `basic`, `ds`, `graph`).
        domain_id: String,
        /// Manual status override (`auto`, `learning`, or `proficient`).
        status: SkillStatusArg,
    },
    /// Manage built-in, plugin, and workspace training problem sheets.
    Sheets {
        #[command(subcommand)]
        action: TrainingSheetsCommand,
    },
    /// Set your own difficulty (1 very easy .. 5 very hard) for training problems, or clear it with
    /// `--clear`. Keys look like `codeforces:1999A` or `board:<contest>/<label>`.
    Difficulty {
        /// Clear the difficulty from the specified keys.
        #[arg(long)]
        clear: bool,
        /// Difficulty level followed by keys (or only keys when `--clear` is set).
        #[arg(value_name = "ARGS", required = true)]
        args: Vec<String>,
    },
}

#[derive(Subcommand)]
pub(crate) enum TrainingSheetsCommand {
    /// List all active problem sheets (built-in, plugin, and workspace) with progress summary.
    List,
    /// Show detailed sections, problem AC statuses, and attribution for one problem sheet.
    Show {
        /// Problem sheet ID (e.g. `builtin:sfoi-luogu`).
        sheet_id: String,
    },
    /// Create a new editable workspace problem sheet under `training/sheets/<id>.toml`.
    Create {
        /// Sheet ID (`^[a-z0-9][a-z0-9:_-]{0,63}$`).
        id: String,
        /// Primary display name (Chinese or default).
        #[arg(long)]
        name: String,
        /// Optional English display name.
        #[arg(long)]
        name_en: Option<String>,
        /// Optional short description.
        #[arg(long)]
        description: Option<String>,
    },
    /// Append a problem item to a section of a workspace problem sheet.
    #[command(name = "add-item")]
    AddItem {
        /// Workspace problem sheet ID.
        sheet_id: String,
        /// Section ID within the sheet.
        section_id: String,
        /// External OJ platform ID (e.g. `luogu`, `codeforces`, `atcoder`).
        #[arg(long)]
        platform: Option<String>,
        /// External OJ problem key (e.g. `P1020`, `1984D`).
        #[arg(long)]
        problem_key: Option<String>,
        /// Workspace library problem slug under `problems/`.
        #[arg(long)]
        problem_id: Option<String>,
        /// Optional display title override.
        #[arg(long)]
        title: Option<String>,
        /// Optional `http://` or `https://` problem URL.
        #[arg(long)]
        url: Option<String>,
        /// Mark this item as optional instead of required.
        #[arg(long)]
        optional: bool,
        /// Optional short study note.
        #[arg(long)]
        note: Option<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum SkillStatusArg {
    Auto,
    Learning,
    Proficient,
}

impl SkillStatusArg {
    fn into_manual_status(self) -> xcpc_domain::SkillManualStatus {
        match self {
            SkillStatusArg::Auto => xcpc_domain::SkillManualStatus::Auto,
            SkillStatusArg::Learning => xcpc_domain::SkillManualStatus::Learning,
            SkillStatusArg::Proficient => xcpc_domain::SkillManualStatus::Proficient,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum TimeWindowArg {
    #[value(name = "30d")]
    Days30,
    #[value(name = "90d")]
    Days90,
    #[value(name = "year")]
    Year,
    #[value(name = "all")]
    All,
}

impl TimeWindowArg {
    fn into_time_window(self) -> xcpc_sync::TimeWindow {
        match self {
            TimeWindowArg::Days30 => xcpc_sync::TimeWindow::Days30,
            TimeWindowArg::Days90 => xcpc_sync::TimeWindow::Days90,
            TimeWindowArg::Year => xcpc_sync::TimeWindow::Year,
            TimeWindowArg::All => xcpc_sync::TimeWindow::All,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum TrainingStatusArg {
    Todo,
    Attempted,
    Ac,
    Clear,
}

impl TrainingStatusArg {
    fn into_log_status(self) -> TrainingLogStatus {
        match self {
            TrainingStatusArg::Todo => TrainingLogStatus::Todo,
            TrainingStatusArg::Attempted => TrainingLogStatus::Attempted,
            TrainingStatusArg::Ac => TrainingLogStatus::Ac,
            TrainingStatusArg::Clear => TrainingLogStatus::Clear,
        }
    }
}

fn training_fatal(err: xcpc_app::training::TrainingError) -> Fatal {
    match err {
        xcpc_app::training::TrainingError::Storage(e) => e.into(),
        xcpc_app::training::TrainingError::Sync(e) => e.into(),
        xcpc_app::training::TrainingError::Invalid(message) => Fatal {
            code: "invalid",
            message,
            human: None,
            exit_code: 2,
        },
        xcpc_app::training::TrainingError::NotFound(message) => Fatal {
            code: "not_found",
            message,
            human: None,
            exit_code: 2,
        },
    }
}

pub(crate) fn run_training(cli: &Cli, action: &TrainingCommand) -> Result<ExitCode, Fatal> {
    match action {
        TrainingCommand::Status { problem_id, status } => {
            let ws = open_workspace(cli)?;
            let data_dir = resolve_data_dir().ok();
            let outcome = xcpc_app::training::record_problem_training_status(
                &ws,
                data_dir.as_deref(),
                problem_id,
                status.into_log_status(),
                None,
            )
            .map_err(training_fatal)?;

            if cli.json {
                let payload = match outcome.synced {
                    Some(synced) => json!({
                        "ok": true,
                        "problem_id": outcome.problem_id,
                        "recorded": outcome.recorded,
                        "status": outcome.status,
                        "synced": {
                            "ac": synced.ac,
                            "attempted": synced.attempted,
                        },
                        "at": outcome.at,
                    }),
                    None => json!({
                        "ok": true,
                        "problem_id": outcome.problem_id,
                        "recorded": outcome.recorded,
                        "status": outcome.status,
                        "at": outcome.at,
                    }),
                };
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload).expect("serializable")
                );
            } else {
                println!(
                    "{}\trecorded={}\tstatus={}",
                    outcome.problem_id, outcome.recorded, outcome.status
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Dashboard {
            window,
            year,
            min_difficulty,
        } => {
            let data_dir = resolve_data_dir()?;
            let ws = open_workspace_optional(cli)?;
            let query = xcpc_sync::TrainingDashboardQuery {
                window: window.into_time_window(),
                heatmap_year: *year,
                tag_min_difficulty: level(*min_difficulty),
                platform: None,
                now_unix: None,
            };
            let dashboard =
                xcpc_app::training::compute_training_dashboard(&data_dir, ws.as_ref(), &query)
                    .map_err(training_fatal)?;

            if cli.json {
                let mut value = serde_json::to_value(&dashboard).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_training_dashboard(&dashboard);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Contests { platform, all } => {
            let data_dir = resolve_data_dir()?;
            let query = xcpc_sync::ContestsQuery {
                platform: platform.clone(),
                include_finished: *all,
                now_unix: None,
            };
            let contests = xcpc_app::training::query_training_contests(&data_dir, &query)
                .map_err(training_fatal)?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "count": contests.len(),
                        "contests": contests,
                    }))
                    .expect("serializable")
                );
            } else {
                print_training_contests(&contests);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Submissions {
            by_problem,
            unsolved,
            platform,
            verdict,
            min_difficulty,
            max_difficulty,
            tag,
            search,
            limit,
            offset,
        } => {
            let data_dir = resolve_data_dir()?;
            let ws = open_workspace_optional(cli)?;
            let query = xcpc_sync::SubmissionsQuery {
                by_problem: *by_problem,
                platform: platform.clone(),
                problem_key: None,
                verdict: verdict.clone(),
                unsolved_only: *unsolved,
                min_difficulty: level(*min_difficulty),
                max_difficulty: level(*max_difficulty),
                tag: tag.clone(),
                search: search.clone(),
                limit: *limit,
                offset: *offset,
            };
            let page =
                xcpc_app::training::query_training_submissions(&data_dir, ws.as_ref(), &query)
                    .map_err(training_fatal)?;

            if cli.json {
                let mut value = serde_json::to_value(&page).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_training_submissions(&page, *by_problem);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Log {
            problem,
            title,
            status,
            difficulty,
            tags,
            platform,
            url,
            at,
            note,
        } => {
            let ws = open_workspace(cli)?;
            let data_dir = resolve_data_dir()?;
            let cleaned_tags: Vec<String> = tags
                .iter()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            let req = xcpc_sync::ManualLogRequest {
                problem_id: problem.clone(),
                title: title.clone(),
                url: url.clone(),
                platform: platform.clone(),
                difficulty: level(*difficulty),
                tags: cleaned_tags,
                status: status.into_log_status(),
                at: at.clone(),
                note: note.clone(),
                ..Default::default()
            };
            let res = xcpc_app::training::log_training_record(&ws, &data_dir, &req)
                .map_err(training_fatal)?;
            if cli.json {
                let mut value = serde_json::to_value(&res).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                let label = res
                    .entry
                    .title
                    .as_deref()
                    .or(res.entry.problem_id.as_deref())
                    .or(res.entry.url.as_deref())
                    .unwrap_or("(untitled)");
                let lib = res
                    .library_problem_id
                    .as_deref()
                    .map(|id| format!("\tlibrary_problem_id={id}"))
                    .unwrap_or_default();
                println!(
                    "{}\tstatus={}\tat={}{}",
                    label, res.entry.status, res.entry.at, lib
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Progression { preset } => {
            let data_dir = resolve_data_dir()?;
            let ws = open_workspace_optional(cli)?;
            let progression = xcpc_app::training::compute_training_progression(
                &data_dir,
                ws.as_ref(),
                preset.as_deref(),
            )
            .map_err(training_fatal)?;

            if cli.json {
                let mut value = serde_json::to_value(&progression).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_training_progression(&progression);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::SkillSet { node_id, status } => {
            let ws = open_workspace(cli)?;
            let data_dir = resolve_data_dir()?;
            let outcome = xcpc_app::training::set_skill_node_status(
                &ws,
                &data_dir,
                node_id,
                status.into_manual_status(),
            )
            .map_err(training_fatal)?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "node_id": outcome.node_id,
                        "status": outcome.status.to_string(),
                        "node": outcome.node,
                        "progression": outcome.progression,
                    }))
                    .expect("serializable")
                );
            } else if let Some(node) = outcome.node {
                let suffix = if node.self_assessed {
                    " (self-assessed)"
                } else {
                    ""
                };
                println!(
                    "{}\tmanual={}\tlevel={}{}",
                    node.id, outcome.status, node.level, suffix
                );
            } else {
                println!("{}\tmanual={}", outcome.node_id, outcome.status);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::DomainSet { domain_id, status } => {
            let ws = open_workspace(cli)?;
            let data_dir = resolve_data_dir()?;
            let outcome = xcpc_app::training::set_domain_skill_status(
                &ws,
                &data_dir,
                domain_id,
                status.into_manual_status(),
            )
            .map_err(training_fatal)?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "domain_id": outcome.domain_id,
                        "status": outcome.status.to_string(),
                        "affected_nodes": outcome.affected_nodes,
                        "progression": outcome.progression,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "{}\tmanual={}\taffected={}",
                    outcome.domain_id,
                    outcome.status,
                    outcome.affected_nodes.len()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Sheets { action } => run_training_sheets(cli, action),
        TrainingCommand::Difficulty { clear, args } => {
            let ws = open_workspace(cli)?;
            let (difficulty, keys) = parse_difficulty_args(*clear, args)?;
            xcpc_app::training::set_training_difficulty(&ws, keys, difficulty)
                .map_err(training_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &json!({ "ok": true, "keys": keys, "difficulty": difficulty })
                    )
                    .expect("serializable")
                );
            } else {
                let label = difficulty.map_or("cleared", Difficulty::label_en);
                println!("{label}: {}", keys.join(", "));
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn run_training_sheets(cli: &Cli, action: &TrainingSheetsCommand) -> Result<ExitCode, Fatal> {
    match action {
        TrainingSheetsCommand::List => {
            let data_dir = resolve_data_dir()?;
            let ws = open_workspace_optional(cli)?;
            let sheets = xcpc_app::training::list_problem_sheets(&data_dir, ws.as_ref())
                .map_err(training_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "count": sheets.len(),
                        "sheets": sheets,
                    }))
                    .expect("serializable")
                );
            } else {
                print_problem_sheets_list(&sheets);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingSheetsCommand::Show { sheet_id } => {
            let data_dir = resolve_data_dir()?;
            let ws = open_workspace_optional(cli)?;
            let sheet = xcpc_app::training::show_problem_sheet(&data_dir, ws.as_ref(), sheet_id)
                .map_err(training_fatal)?;
            if cli.json {
                let mut value = serde_json::to_value(&sheet).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_problem_sheet_detail(&sheet);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingSheetsCommand::Create {
            id,
            name,
            name_en,
            description,
        } => {
            let ws = open_workspace(cli)?;
            let created = xcpc_app::training::create_workspace_sheet(
                &ws,
                id,
                name,
                name_en.as_deref(),
                description.as_deref(),
            )
            .map_err(training_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "sheet": created,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "created workspace problem sheet '{}' ({})",
                    created.id,
                    created.name.resolve("en")
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingSheetsCommand::AddItem {
            sheet_id,
            section_id,
            platform,
            problem_key,
            problem_id,
            title,
            url,
            optional,
            note,
        } => {
            let ws = open_workspace(cli)?;
            let item = xcpc_domain::ProblemSheetItemDef {
                platform: platform
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                problem_key: problem_key
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                problem_id: problem_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                title: title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                url: url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                rating: None,
                required: !*optional,
                note: note
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| xcpc_domain::LocalizedText::Plain(s.to_owned())),
            };
            let updated =
                xcpc_app::training::add_workspace_sheet_item(&ws, sheet_id, section_id, item)
                    .map_err(training_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "sheet": updated,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "added item to '{}/{}' (sections={})",
                    updated.id,
                    section_id.trim(),
                    updated.sections.len()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn sheet_source_label(source: xcpc_domain::SheetSourceKind) -> &'static str {
    match source {
        xcpc_domain::SheetSourceKind::Builtin => "builtin",
        xcpc_domain::SheetSourceKind::Plugin => "plugin",
        xcpc_domain::SheetSourceKind::Workspace => "workspace",
    }
}

fn print_training_progression(p: &xcpc_sync::TrainingProgression) {
    println!(
        "Training Progression (preset={}: {})",
        p.active_preset_id,
        p.active_preset_name.resolve("en")
    );
    if let Some(notice) = &p.fallback_notice {
        println!("Notice: {}", notice.resolve("en"));
    }
    let s = &p.tree_summary;
    println!(
        "\nSkill Tree: {}/{} lit (proficient={}, familiar={}, novice={}, learning={}, snippets={})",
        s.lit_nodes,
        s.total_nodes,
        s.proficient_nodes,
        s.familiar_nodes,
        s.novice_nodes,
        s.learning_nodes,
        s.verified_snippets_total,
    );
    for d in &p.domains {
        println!(
            "  {:<10} {:<24} {}/{} lit (proficient={}, solves={}, snippets={})",
            d.id,
            d.name.resolve("en"),
            d.lit_nodes,
            d.total_nodes,
            d.proficient_nodes,
            d.unique_solves,
            d.verified_snippets,
        );
    }
    if !p.recommended_problems.is_empty() {
        println!("\nRecommended Problems:");
        for rp in &p.recommended_problems {
            let tag = if rp.required { "required" } else { "optional" };
            let reason = match rp.reason {
                xcpc_sync::RecommendationReason::InProgress => {
                    format!("in progress, {}% proficiency", rp.proficiency)
                }
                xcpc_sync::RecommendationReason::Ready => "prerequisites ready".to_owned(),
            };
            println!(
                "  [{}/{}] {} ({}) - {} ({})",
                rp.domain_id, rp.node_id, rp.title, tag, reason, rp.sheet_id,
            );
        }
    } else if !p.recommended_next_ids.is_empty() {
        println!(
            "\nRecommended Next: {}",
            p.recommended_next_ids
                .iter()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if !p.sheets.is_empty() {
        println!("\nProblem Sheets:");
        for sh in &p.sheets {
            let attr = sh
                .attribution
                .as_ref()
                .map(|a| match &a.license {
                    Some(lic) => format!("  by {} ({lic})", a.author),
                    None => format!("  by {}", a.author),
                })
                .unwrap_or_default();
            println!(
                "  {:<22} [{}] {}/{} items ({}/{} sections){}",
                sh.id,
                sheet_source_label(sh.source),
                sh.solved_items,
                sh.total_items,
                sh.completed_sections,
                sh.total_sections,
                attr,
            );
        }
    }
    let a = &p.achievement_summary;
    println!(
        "\nAchievements: {}/{} unlocked (tiers {}/{}, unread={})",
        a.unlocked_count, a.total_count, a.earned_tiers, a.total_tiers, a.unread_count,
    );
    for ach in &p.achievements {
        if ach.unlocked {
            let date = ach.unlocked_date.as_deref().unwrap_or("-");
            let trigger = ach
                .trigger_label
                .as_deref()
                .map(|t| format!(" [{t}]"))
                .unwrap_or_default();
            println!(
                "  [T{}/{}] {:<20} {} ({}){}",
                ach.current_tier,
                ach.max_tier,
                ach.id,
                ach.title.resolve("en"),
                date,
                trigger
            );
        }
    }
}

fn print_problem_sheets_list(sheets: &[xcpc_sync::ProblemSheetState]) {
    if sheets.is_empty() {
        println!("No active problem sheets.");
        return;
    }
    println!("Problem Sheets ({}):", sheets.len());
    for sh in sheets {
        let attr = sh
            .attribution
            .as_ref()
            .map(|a| match &a.license {
                Some(lic) => format!("  [{} / {lic}]", a.author),
                None => format!("  [{}]", a.author),
            })
            .unwrap_or_default();
        println!(
            "  {:<22} {:<9} {:<28} {}/{} items (req {}/{}, sections {}/{}){}",
            sh.id,
            sheet_source_label(sh.source),
            sh.name.resolve("en"),
            sh.solved_items,
            sh.total_items,
            sh.solved_required_items,
            sh.required_items,
            sh.completed_sections,
            sh.total_sections,
            attr,
        );
    }
}

fn print_problem_sheet_detail(sh: &xcpc_sync::ProblemSheetState) {
    println!(
        "{} ({}) [{}]",
        sh.name.resolve("en"),
        sh.id,
        sheet_source_label(sh.source)
    );
    if let Some(desc) = &sh.description {
        let text = desc.resolve("en");
        if !text.is_empty() {
            println!("{text}");
        }
    }
    println!(
        "Progress: {}/{} items solved (required {}/{}, sections {}/{})",
        sh.solved_items,
        sh.total_items,
        sh.solved_required_items,
        sh.required_items,
        sh.completed_sections,
        sh.total_sections,
    );
    for sec in &sh.sections {
        let nodes = if sec.skill_nodes.is_empty() {
            String::new()
        } else {
            format!("  [nodes: {}]", sec.skill_nodes.join(", "))
        };
        println!(
            "\n## {} ({})  {}/{} ({}%){}",
            sec.name.resolve("en"),
            sec.id,
            sec.solved_items,
            sec.total_items,
            sec.proficiency,
            nodes,
        );
        for item in &sec.items {
            let mark = if item.solved { "x" } else { " " };
            let req = if item.required { "" } else { " [optional]" };
            let oj = if item.solved_by_oj { " (OJ)" } else { "" };
            let url = item
                .url
                .as_deref()
                .map(|u| format!("  {u}"))
                .unwrap_or_default();
            println!("  [{mark}] {}{}{}{}", item.title, req, oj, url);
        }
    }
    if let Some(attr) = &sh.attribution {
        println!("\nAttribution:");
        println!("  Author:  {}", attr.author);
        if let Some(lic) = &attr.license {
            println!("  License: {lic}");
        }
        if let Some(src) = &attr.source_url {
            println!("  Source:  {src}");
        }
        if let Some(home) = &attr.homepage_url {
            println!("  Home:    {home}");
        }
        if let Some(notice) = &attr.notice {
            let text = notice.resolve("en");
            if !text.is_empty() {
                println!("  Notice:  {text}");
            }
        }
    }
}

fn print_training_dashboard(d: &xcpc_sync::TrainingDashboard) {
    let synced = d.last_synced_at.as_deref().unwrap_or("never");
    println!(
        "Training Dashboard (window={}, heatmap={}, last_sync={})",
        d.window, d.heatmap_year, synced
    );

    if !d.accounts.is_empty() {
        println!("\nAccounts:");
        for acc in &d.accounts {
            let rating_str = match (acc.rating, acc.max_rating) {
                (Some(r), Some(m)) if m != r => format!("{r} (max {m})"),
                (Some(r), _) => format!("{r}"),
                (None, _) => "-".to_owned(),
            };
            let rank_str = acc
                .rank
                .as_deref()
                .map(|r| format!(" [{r}]"))
                .unwrap_or_default();
            println!(
                "  {:<12} {:<16} rating={:<16} ac={:<6} sub={}{}",
                acc.platform,
                acc.handle,
                rating_str,
                acc.solved_count,
                acc.submission_count,
                rank_str
            );
        }
    }

    let k = &d.kpi;
    println!("\nSummary:");
    println!(
        "  Today: {} AC / {} sub | Week: {} AC / {} sub | Month: {} AC / {} sub",
        k.today_ac,
        k.today_submissions,
        k.week_ac,
        k.week_submissions,
        k.month_ac,
        k.month_submissions
    );
    println!(
        "  Window ({}): {} AC / {} sub | Total: {} AC / {} sub",
        d.window, k.window_ac, k.window_submissions, k.total_ac, k.total_submissions
    );
    println!(
        "  Streak: {}d (longest {}d) | Unsolved attempted: {} | Library backlog: {} todo, {} attempted",
        k.streak_days,
        k.longest_streak_days,
        k.unsolved_attempted_count,
        k.library_todo_count,
        k.library_attempted_count
    );

    let dist = &d.difficulty_distribution;
    let mut levels: Vec<String> = Difficulty::ALL
        .into_iter()
        .filter(|l| dist.levels[l.index()] > 0)
        .map(|l| format!("{}={}", l.label_en(), dist.levels[l.index()]))
        .collect();
    if dist.unrated > 0 {
        levels.push(format!("Unrated={}", dist.unrated));
    }
    if !levels.is_empty() {
        println!("\nDifficulty:");
        println!("  {}", levels.join(", "));
    }

    if !d.tag_distribution.is_empty() {
        println!("\nTop Tags:");
        for t in d.tag_distribution.iter().take(10) {
            println!("  {:<24} {}", t.tag, t.ac_count);
        }
    }
}

fn print_training_contests(contests: &[xcpc_sync::ContestCalendarItem]) {
    if contests.is_empty() {
        println!("no contests found");
        return;
    }
    for c in contests {
        let start = xcpc_sync::unix_secs_to_rfc3339_utc(c.start_time);
        let dur_min = c.duration_sec.max(0) / 60;
        let dur = if dur_min % 60 == 0 {
            format!("{}h", dur_min / 60)
        } else {
            format!("{}h{}m", dur_min / 60, dur_min % 60)
        };
        let url = c.url.as_deref().unwrap_or("");
        println!(
            "{:<9} {:<11} {} ({:<6}) {}\t{}",
            c.status, c.platform, start, dur, c.name, url
        );
    }
}

fn print_training_submissions(page: &xcpc_sync::SubmissionsPage, by_problem: bool) {
    if page.items.is_empty() {
        println!("no submissions found (total=0)");
        return;
    }
    let from = page.offset + 1;
    let to = page.offset + page.items.len();
    println!("showing {from}-{to} of {}", page.total);
    for row in &page.items {
        let ts = xcpc_sync::unix_secs_to_rfc3339_utc(row.submitted_at);
        let rating = row
            .difficulty
            .map_or_else(|| "-".to_owned(), |d| d.level().to_string());
        let title = row.problem_title.as_deref().unwrap_or("");
        let lib = row
            .library_problem_id
            .as_deref()
            .map(|id| format!(" [lib:{id}]"))
            .unwrap_or_default();
        if by_problem {
            let state = if row.solved { "SOLVED" } else { &row.verdict };
            println!(
                "{}  {:<10} {:<12} {:<5} {:<7} ({} tries) {}{}",
                ts, row.platform, row.problem_key, rating, state, row.attempt_count, title, lib
            );
        } else {
            println!(
                "{}  {:<10} {:<12} {:<5} {:<7} {}{}",
                ts, row.platform, row.problem_key, rating, row.verdict, title, lib
            );
        }
    }
}

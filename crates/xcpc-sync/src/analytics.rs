use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use xcpc_domain::{
    BOARD_PLATFORM, Difficulty, DifficultyDistribution, ProblemSource, SyncedProblemStatus,
    TrainingLogEntry, TrainingLogStatus, TrainingStatus, derive_training_status_with_timestamps,
    parse_contest_group_note,
};
use xcpc_storage::{Workspace, WorkspaceIndex};

use crate::config::SyncConfig;
use crate::db::{AggregatedProblemSubmission, CachedProblemMeta, CachedSubmission, SyncDb};
use crate::difficulty::{DifficultyBook, DifficultyResolver};
use crate::error::Result;

const SECS_PER_DAY: i64 = 86_400;
const MAX_UNSOLVED_DASHBOARD_ITEMS: usize = 50;
const DEFAULT_SUBMISSIONS_LIMIT: usize = 100;

/// Global time window for training dashboard analytics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TimeWindow {
    #[serde(rename = "30d")]
    Days30,
    #[serde(rename = "90d")]
    Days90,
    /// Rolling past 365 days (「近一年」).
    #[serde(rename = "year")]
    Year,
    #[default]
    #[serde(rename = "all")]
    All,
}

impl TimeWindow {
    pub fn as_str(self) -> &'static str {
        match self {
            TimeWindow::Days30 => "30d",
            TimeWindow::Days90 => "90d",
            TimeWindow::Year => "year",
            TimeWindow::All => "all",
        }
    }

    pub fn cutoff_unix(self, now_unix: i64) -> Option<i64> {
        match self {
            TimeWindow::Days30 => Some(now_unix - 30 * SECS_PER_DAY),
            TimeWindow::Days90 => Some(now_unix - 90 * SECS_PER_DAY),
            TimeWindow::Year => Some(now_unix - 365 * SECS_PER_DAY),
            TimeWindow::All => None,
        }
    }
}

impl fmt::Display for TimeWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TimeWindow {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "30d" | "days30" => Ok(TimeWindow::Days30),
            "90d" | "days90" => Ok(TimeWindow::Days90),
            "year" | "1y" => Ok(TimeWindow::Year),
            "all" => Ok(TimeWindow::All),
            other => Err(format!(
                "invalid time window {other:?}; expected one of: 30d, 90d, year, all"
            )),
        }
    }
}

/// Query parameters for [`compute_training_dashboard`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingDashboardQuery {
    #[serde(default)]
    pub window: TimeWindow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heatmap_year: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_min_difficulty: Option<Difficulty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_unix: Option<i64>,
}

/// Per-platform account summary card on the training dashboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformAccountMetric {
    pub platform: String,
    pub handle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<String>,
    pub solved_count: u64,
    pub submission_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

/// High-level KPI metrics for the training dashboard.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingKpi {
    pub today_ac: u64,
    pub today_submissions: u64,
    pub week_ac: u64,
    pub week_submissions: u64,
    pub month_ac: u64,
    pub month_submissions: u64,
    pub window_ac: u64,
    pub window_submissions: u64,
    pub total_ac: u64,
    pub total_submissions: u64,
    pub streak_days: u64,
    pub longest_streak_days: u64,
    pub unsolved_attempted_count: u64,
    pub library_todo_count: u64,
    pub library_attempted_count: u64,
}

/// One active day cell for the heatmap: AC count and the hardest (self-rated) problem solved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeatmapCell {
    pub date: String,
    pub ac_count: u64,
    pub submission_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_problem_platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_problem_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_problem_title: Option<String>,
    /// Self-rated difficulty of the hardest problem solved that day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_difficulty: Option<Difficulty>,
}

/// One contest point in a platform's rating trajectory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RatingPoint {
    pub contest_id: String,
    pub contest_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating_before: Option<i64>,
    pub rating_after: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<i64>,
    pub at: i64,
}

/// Chronological rating series for a single OJ platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformRatingSeries {
    pub platform: String,
    pub points: Vec<RatingPoint>,
}

/// Per-tag AC count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagStat {
    pub tag: String,
    pub ac_count: u64,
}

/// Workspace problem currently in `todo` or `attempted` derived training state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceBacklogItem {
    pub problem_id: String,
    pub title: String,
    pub status: TrainingStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sources: Vec<ProblemSource>,
}

/// Complete payload for the Phase 4B training dashboard (GUI, CLI `--json`, MCP).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingDashboard {
    pub window: TimeWindow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<String>,
    #[serde(default)]
    pub has_local_records: bool,
    #[serde(default)]
    pub local_solved_count: u64,
    pub accounts: Vec<PlatformAccountMetric>,
    pub kpi: TrainingKpi,
    pub available_years: Vec<i32>,
    pub heatmap_year: i32,
    pub heatmap: Vec<HeatmapCell>,
    pub rating_series: Vec<PlatformRatingSeries>,
    /// Self-rated difficulty of the distinct problems solved in the window.
    pub difficulty_distribution: DifficultyDistribution,
    pub tag_distribution: Vec<TagStat>,
    pub unsolved_problems: Vec<SubmissionViewRow>,
    pub workspace_backlog: Vec<WorkspaceBacklogItem>,
}

/// Query parameters for [`query_contests`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContestsQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default)]
    pub include_finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_unix: Option<i64>,
}

/// Aggregated contest entry for the contest calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContestCalendarItem {
    pub platform: String,
    pub contest_id: String,
    pub name: String,
    pub start_time: i64,
    pub duration_sec: i64,
    pub end_time: i64,
    /// `"running" | "upcoming" | "finished"`
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub updated_at: String,
}

/// Query parameters for [`query_submissions`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmissionsQuery {
    #[serde(default)]
    pub by_problem: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<String>,
    #[serde(default)]
    pub unsolved_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_difficulty: Option<Difficulty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_difficulty: Option<Difficulty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
}

/// One row in the submissions table (either a raw submission or a per-problem aggregate).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmissionViewRow {
    pub platform: String,
    pub submission_id: String,
    pub handle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contest_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_index: Option<String>,
    pub problem_key: String,
    /// Short display key with the platform abbreviation (`CF 165D`, `AT agc079D`, `LG P5594`).
    #[serde(default)]
    pub display_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_rating: Option<i64>,
    /// Self-rated difficulty (Phase 11E).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    /// Native difficulty label on the home platform (from plugin `[difficulty]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_label_en: Option<String>,
    /// Native difficulty hex color on the home platform (from plugin `[difficulty]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_color: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub verdict: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub submitted_at: i64,
    pub attempt_count: u64,
    pub solved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_problem_id: Option<String>,
}

/// Paginated response from [`query_submissions`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmissionsPage {
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub items: Vec<SubmissionViewRow>,
}

/// Computes the complete training dashboard analytics payload from `oj_sync.db`, global config,
/// and an optional workspace (using the built-in plugins' native difficulty display).
pub fn compute_training_dashboard(
    db: &SyncDb,
    config: &SyncConfig,
    workspace: Option<&Workspace>,
    query: &TrainingDashboardQuery,
) -> Result<TrainingDashboard> {
    let resolver = DifficultyResolver::from_builtin();
    compute_training_dashboard_with_resolver(db, config, workspace, query, &resolver)
}

/// Computes the complete training dashboard analytics payload using an explicit
/// [`DifficultyResolver`] for native difficulty display (e.g. built from `data_dir` plugins).
pub fn compute_training_dashboard_with_resolver(
    db: &SyncDb,
    config: &SyncConfig,
    workspace: Option<&Workspace>,
    query: &TrainingDashboardQuery,
    resolver: &DifficultyResolver,
) -> Result<TrainingDashboard> {
    compute_training_dashboard_with_index(db, config, workspace, None, query, resolver)
}

/// Computes the training dashboard, reusing an in-memory [`WorkspaceIndex`] when provided
/// to avoid per-problem `problem.toml` filesystem scans.
pub fn compute_training_dashboard_with_index(
    db: &SyncDb,
    config: &SyncConfig,
    workspace: Option<&Workspace>,
    index: Option<&WorkspaceIndex>,
    query: &TrainingDashboardQuery,
    resolver: &DifficultyResolver,
) -> Result<TrainingDashboard> {
    let now_unix = query.now_unix.unwrap_or_else(crate::current_unix_secs);
    let today_day = now_unix.div_euclid(SECS_PER_DAY);
    let (current_year, _, _) = days_to_ymd(today_day);
    let heatmap_year = query.heatmap_year.unwrap_or(current_year);
    let rolling_heatmap_start = today_day - 371;
    let window_cutoff = query.window.cutoff_unix(now_unix);
    let week_cutoff = now_unix - 7 * SECS_PER_DAY;
    let month_cutoff = now_unix - 30 * SECS_PER_DAY;

    let cached_accounts = db.list_accounts()?;
    let cached_summaries = db.list_summaries()?;
    let rating_history = db.list_rating_history(None)?;
    let submissions = db.list_submissions(None)?;

    let summary_solved_keys = build_summary_solved_set(&cached_summaries);

    // Pre-scan workspace once if provided (or reuse WorkspaceIndex with zero disk I/O).
    let ws_info = if let Some(ws) = workspace {
        collect_workspace_training_info(db, ws, index)?
    } else {
        WorkspaceTrainingInfo::default()
    };
    let source_to_problem = ws_info.source_map;
    let problems_by_id = ws_info.problems_by_id;
    let book = match workspace {
        Some(ws) => DifficultyBook::new(ws.read_training_difficulties()?).with_library_entries(
            problems_by_id
                .iter()
                .map(|(id, m)| (id.as_str(), m.difficulty, m.sources.as_slice())),
        ),
        None => DifficultyBook::default(),
    };
    let manual_logs = ws_info.logs;
    let board_bindings = ws_info.board_bindings;
    let workspace_backlog = ws_info.backlog;
    let library_todo_count = ws_info.todo_count;
    let library_attempted_count = ws_info.attempted_count;

    // Track OJ keys & normalized URLs for cross-source deduplication with local manual logs.
    let mut oj_known_keys: HashSet<(String, String)> = summary_solved_keys.clone();
    let mut oj_url_to_key: HashMap<String, (String, String)> = HashMap::new();

    // Per-platform submission aggregates + global KPI sets.
    let mut platform_sub_counts: HashMap<String, u64> = HashMap::new();
    let mut platform_ac_keys: HashMap<String, HashSet<String>> = HashMap::new();
    let mut platform_first_handle: HashMap<String, String> = HashMap::new();

    let mut today_ac_set: HashSet<(String, String)> = HashSet::new();
    let mut today_submissions = 0u64;
    let mut week_ac_set: HashSet<(String, String)> = HashSet::new();
    let mut week_submissions = 0u64;
    let mut month_ac_set: HashSet<(String, String)> = HashSet::new();
    let mut month_submissions = 0u64;
    let mut window_ac_set: HashSet<(String, String)> = HashSet::new();
    let mut window_submissions = 0u64;
    let mut all_ac_set: HashSet<(String, String)> = HashSet::new();
    let mut all_ac_day_keys: BTreeMap<i64, HashSet<(String, String)>> = BTreeMap::new();
    let mut oj_ac_days_by_key: HashMap<(String, String), Vec<i64>> = HashMap::new();
    let mut oj_earliest_ac: HashMap<(String, String), i64> = HashMap::new();
    let mut years_set: BTreeSet<i32> = BTreeSet::new();
    years_set.insert(current_year);

    // Heatmap aggregation for `heatmap_year`; each day keeps its hardest self-rated AC problem.
    struct DayTopProblem {
        difficulty: Difficulty,
        platform: String,
        problem_key: String,
        title: Option<String>,
    }
    struct DayAgg {
        ac_keys: HashSet<(String, String)>,
        submission_count: u64,
        top: Option<DayTopProblem>,
    }
    let mut heatmap_days: BTreeMap<i64, DayAgg> = BTreeMap::new();

    // Window distinct AC problems with merged metadata (difficulty distribution & tag_distribution).
    struct WindowAcProblem {
        difficulty: Option<Difficulty>,
        tags: Vec<String>,
    }
    let mut window_ac_problems: HashMap<(String, String), WindowAcProblem> = HashMap::new();

    for sub in &submissions {
        let p_lower = sub.platform.trim().to_ascii_lowercase();
        let k_lower = sub.problem_key.trim().to_ascii_lowercase();
        let pk = (p_lower.clone(), k_lower.clone());
        oj_known_keys.insert(pk.clone());
        if let Some(ref url) = sub.problem_url {
            let norm = normalize_url(url);
            if !norm.is_empty() {
                oj_url_to_key.entry(norm).or_insert_with(|| pk.clone());
            }
        }
        let ac = is_ac_verdict(&sub.verdict);
        let has_known_time = sub.submitted_at > 0;
        let sub_day = sub.submitted_at.div_euclid(SECS_PER_DAY);
        let (sub_year, _, _) = days_to_ymd(sub_day);
        if has_known_time {
            years_set.insert(sub_year);
        }
        let difficulty = book.get(&p_lower, &sub.problem_key);

        *platform_sub_counts.entry(p_lower.clone()).or_insert(0) += 1;
        platform_first_handle
            .entry(p_lower.clone())
            .or_insert_with(|| sub.handle.clone());

        if ac {
            platform_ac_keys
                .entry(p_lower.clone())
                .or_default()
                .insert(k_lower.clone());
            all_ac_set.insert(pk.clone());
            if has_known_time {
                if all_ac_day_keys
                    .entry(sub_day)
                    .or_default()
                    .insert(pk.clone())
                {
                    oj_ac_days_by_key
                        .entry(pk.clone())
                        .or_default()
                        .push(sub_day);
                }
                oj_earliest_ac
                    .entry(pk.clone())
                    .and_modify(|prev| *prev = (*prev).min(sub.submitted_at))
                    .or_insert(sub.submitted_at);
            }
        }

        if has_known_time && sub_day == today_day {
            today_submissions += 1;
            if ac {
                today_ac_set.insert(pk.clone());
            }
        }
        if has_known_time && sub.submitted_at >= week_cutoff {
            week_submissions += 1;
            if ac {
                week_ac_set.insert(pk.clone());
            }
        }
        if has_known_time && sub.submitted_at >= month_cutoff {
            month_submissions += 1;
            if ac {
                month_ac_set.insert(pk.clone());
            }
        }

        let in_window = window_cutoff.is_none_or(|c| has_known_time && sub.submitted_at >= c);
        if in_window {
            window_submissions += 1;
            if ac {
                window_ac_set.insert(pk.clone());

                let entry =
                    window_ac_problems
                        .entry(pk.clone())
                        .or_insert_with(|| WindowAcProblem {
                            difficulty,
                            tags: Vec::new(),
                        });
                if entry.tags.is_empty() && !sub.tags.is_empty() {
                    entry.tags = sub.tags.clone();
                }
            }
        }

        let in_heatmap = has_known_time
            && match query.heatmap_year {
                Some(y) => sub_year == y,
                None => sub_day >= rolling_heatmap_start && sub_day <= today_day,
            };
        if in_heatmap {
            let cell = heatmap_days.entry(sub_day).or_insert_with(|| DayAgg {
                ac_keys: HashSet::new(),
                submission_count: 0,
                top: None,
            });
            cell.submission_count += 1;
            if ac {
                cell.ac_keys.insert(pk);
                if let Some(d) = difficulty
                    && cell.top.as_ref().is_none_or(|prev| d > prev.difficulty)
                {
                    cell.top = Some(DayTopProblem {
                        difficulty: d,
                        platform: p_lower.clone(),
                        problem_key: sub.problem_key.clone(),
                        title: sub.problem_title.clone(),
                    });
                }
            }
        }
    }

    // Build per-platform account metrics (merging oj_accounts, oj_summaries, config.handles, submissions).
    let mut account_map: HashMap<String, crate::db::CachedAccount> = HashMap::new();
    for acc in cached_accounts {
        account_map.insert(acc.platform.trim().to_ascii_lowercase(), acc);
    }
    let mut summary_map: HashMap<String, crate::db::CachedSummary> = HashMap::new();
    for sum in cached_summaries {
        summary_map.insert(sum.platform.trim().to_ascii_lowercase(), sum);
    }

    let mut all_platforms: BTreeSet<String> = BTreeSet::new();
    all_platforms.extend(account_map.keys().cloned());
    all_platforms.extend(summary_map.keys().cloned());
    all_platforms.extend(platform_sub_counts.keys().cloned());
    for (k, v) in &config.handles {
        let p = k.trim().to_ascii_lowercase();
        if !p.is_empty() && !v.trim().is_empty() {
            all_platforms.insert(p);
        }
    }

    let mut accounts = Vec::with_capacity(all_platforms.len());
    let mut total_ac = 0u64;
    let mut total_submissions = 0u64;

    for platform in all_platforms {
        let acc = account_map.get(&platform);
        let sum = summary_map.get(&platform);

        let handle = acc
            .map(|a| a.handle.clone())
            .or_else(|| sum.map(|s| s.handle.clone()))
            .or_else(|| config.handle_for(&platform).map(str::to_owned))
            .or_else(|| platform_first_handle.get(&platform).cloned())
            .unwrap_or_default();

        let rating = acc
            .and_then(|a| a.rating)
            .or_else(|| sum.and_then(|s| s.rating));
        let max_rating = acc.and_then(|a| a.max_rating).or(rating);
        let rank = acc.and_then(|a| a.rank.clone());

        let mut merged_ac_keys = platform_ac_keys.get(&platform).cloned().unwrap_or_default();
        if let Some(s) = sum {
            for k in &s.solved_keys {
                let norm = k.trim().to_ascii_lowercase();
                if !norm.is_empty() {
                    merged_ac_keys.insert(norm);
                }
            }
        }
        let solved_count = (merged_ac_keys.len() as u64).max(sum.map_or(0, |s| s.solved_count));

        let sub_count = platform_sub_counts.get(&platform).copied().unwrap_or(0);
        let submission_count = sub_count.max(sum.and_then(|s| s.submission_count).unwrap_or(0));

        let updated_at = match (
            acc.map(|a| a.updated_at.as_str()),
            sum.map(|s| s.updated_at.as_str()),
        ) {
            (Some(a), Some(b)) => Some(a.max(b).to_string()),
            (Some(a), None) => Some(a.to_string()),
            (None, Some(b)) => Some(b.to_string()),
            (None, None) => None,
        };

        total_ac += solved_count;
        total_submissions += submission_count;

        accounts.push(PlatformAccountMetric {
            platform,
            handle,
            rating,
            max_rating,
            rank,
            solved_count,
            submission_count,
            updated_at,
        });
    }

    // Merge local manual training logs from `training/logs.jsonl`, deduplicating against OJ solves.
    let mut oj_solved_keys: HashSet<(String, String)> = all_ac_set.clone();
    oj_solved_keys.extend(summary_solved_keys.iter().cloned());

    let mut has_local_records = false;
    let mut local_solved_count = 0u64;

    if !manual_logs.is_empty() {
        let resolved_manual = resolve_manual_log_problems_cached(
            workspace,
            &manual_logs,
            &problems_by_id,
            &source_to_problem,
            &oj_known_keys,
            &oj_url_to_key,
        );

        // Merge manual/board AC records that map to the same canonical OJ key via `training/bindings.json`,
        // retaining the earliest AC timestamp (Phase 10.5 §1.3).
        let mut merged_manual_acs: HashMap<(String, String), (ResolvedManualProblem, i64)> =
            HashMap::new();
        for rec in resolved_manual.into_values() {
            if rec.latest_status == TrainingLogStatus::Clear {
                continue;
            }
            has_local_records = true;

            if rec.latest_status != TrainingLogStatus::Ac {
                continue;
            }
            let effective_key = if rec.canonical_key.0 == BOARD_PLATFORM {
                board_bindings
                    .get(&rec.canonical_key)
                    .cloned()
                    .unwrap_or_else(|| rec.canonical_key.clone())
            } else {
                rec.canonical_key.clone()
            };
            let at = rec.effective_ac_at.unwrap_or(rec.latest_at);
            match merged_manual_acs.entry(effective_key) {
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert((rec, at));
                }
                std::collections::hash_map::Entry::Occupied(mut o) => {
                    let (existing_rec, existing_at) = o.get_mut();
                    let pick_new = match (*existing_at > 0, at > 0) {
                        (true, true) => at < *existing_at,
                        (false, true) => true,
                        _ => false,
                    };
                    if pick_new {
                        *existing_at = at;
                        *existing_rec = rec;
                    }
                }
            }
        }

        for (effective_key, (rec, at)) in merged_manual_acs {
            let has_known_time = at > 0;
            let ac_day = at.div_euclid(SECS_PER_DAY);
            let (ac_year, _, _) = days_to_ymd(ac_day);

            if oj_solved_keys.contains(&effective_key) {
                // Already solved in `oj_sync.db`: never double-count total/local AC.
                // If this local/VP AC happened strictly earlier than the earliest OJ AC,
                // preserve the earliest AC timestamp in KPI windows, streaks, and heatmap.
                if has_known_time
                    && oj_earliest_ac
                        .get(&effective_key)
                        .is_none_or(|&oj_at| at < oj_at)
                {
                    years_set.insert(ac_year);
                    // Remove from later recorded OJ AC days so the problem is counted once at its earliest AC.
                    if let Some(oj_days) = oj_ac_days_by_key.get(&effective_key) {
                        for &day in oj_days {
                            if day > ac_day {
                                if let Some(keys) = all_ac_day_keys.get_mut(&day) {
                                    keys.remove(&effective_key);
                                }
                                if let Some(cell) = heatmap_days.get_mut(&day) {
                                    cell.ac_keys.remove(&effective_key);
                                }
                            }
                        }
                    }
                    all_ac_day_keys
                        .entry(ac_day)
                        .or_default()
                        .insert(effective_key.clone());

                    let in_heatmap = match query.heatmap_year {
                        Some(y) => ac_year == y,
                        None => ac_day >= rolling_heatmap_start && ac_day <= today_day,
                    };
                    if in_heatmap {
                        let cell = heatmap_days.entry(ac_day).or_insert_with(|| DayAgg {
                            ac_keys: HashSet::new(),
                            submission_count: 0,
                            top: None,
                        });
                        cell.ac_keys.insert(effective_key.clone());
                    }

                    today_ac_set.remove(&effective_key);
                    week_ac_set.remove(&effective_key);
                    month_ac_set.remove(&effective_key);
                    window_ac_set.remove(&effective_key);
                    if ac_day == today_day {
                        today_ac_set.insert(effective_key.clone());
                    }
                    if at >= week_cutoff {
                        week_ac_set.insert(effective_key.clone());
                    }
                    if at >= month_cutoff {
                        month_ac_set.insert(effective_key.clone());
                    }
                    if window_cutoff.is_none_or(|c| at >= c) {
                        window_ac_set.insert(effective_key);
                    }
                }
                continue;
            }

            local_solved_count += 1;
            total_ac += 1;
            total_submissions += 1;

            let pk = effective_key;
            if has_known_time {
                years_set.insert(ac_year);
                all_ac_day_keys
                    .entry(ac_day)
                    .or_default()
                    .insert(pk.clone());
            }
            all_ac_set.insert(pk.clone());

            if has_known_time && ac_day == today_day {
                today_submissions += 1;
                today_ac_set.insert(pk.clone());
            }
            if has_known_time && at >= week_cutoff {
                week_submissions += 1;
                week_ac_set.insert(pk.clone());
            }
            if has_known_time && at >= month_cutoff {
                month_submissions += 1;
                month_ac_set.insert(pk.clone());
            }

            let in_window = window_cutoff.is_none_or(|c| has_known_time && at >= c);
            let manual_platform = pk.0.clone();
            let manual_key = rec.display_key.clone();
            let manual_difficulty = book.get(&pk.0, &pk.1).or(rec.difficulty);

            if in_window {
                window_submissions += 1;
                window_ac_set.insert(pk.clone());

                let entry =
                    window_ac_problems
                        .entry(pk.clone())
                        .or_insert_with(|| WindowAcProblem {
                            difficulty: manual_difficulty,
                            tags: Vec::new(),
                        });
                if entry.tags.is_empty() && !rec.tags.is_empty() {
                    entry.tags = rec.tags.clone();
                }
            }

            let in_heatmap = has_known_time
                && match query.heatmap_year {
                    Some(y) => ac_year == y,
                    None => ac_day >= rolling_heatmap_start && ac_day <= today_day,
                };
            if in_heatmap {
                let cell = heatmap_days.entry(ac_day).or_insert_with(|| DayAgg {
                    ac_keys: HashSet::new(),
                    submission_count: 0,
                    top: None,
                });
                cell.submission_count += 1;
                cell.ac_keys.insert(pk);
                if let Some(d) = manual_difficulty
                    && cell.top.as_ref().is_none_or(|prev| d > prev.difficulty)
                {
                    cell.top = Some(DayTopProblem {
                        difficulty: d,
                        platform: manual_platform,
                        problem_key: manual_key,
                        title: rec.title,
                    });
                }
            }
        }
    }

    // Compute streaks.
    let all_ac_days: BTreeSet<i64> = all_ac_day_keys
        .iter()
        .filter(|(_, keys)| !keys.is_empty())
        .map(|(&day, _)| day)
        .collect();
    let (streak_days, longest_streak_days) = compute_streaks(&all_ac_days, today_day);

    // Build heatmap cells (sorted ascending by date).
    let heatmap: Vec<HeatmapCell> = heatmap_days
        .into_iter()
        .map(|(day, agg)| {
            let (y, m, d) = days_to_ymd(day);
            let top = agg.top;
            HeatmapCell {
                date: format!("{y:04}-{m:02}-{d:02}"),
                ac_count: agg.ac_keys.len() as u64,
                submission_count: agg.submission_count,
                top_problem_platform: top.as_ref().map(|t| t.platform.clone()),
                top_problem_key: top.as_ref().map(|t| t.problem_key.clone()),
                top_problem_title: top.as_ref().and_then(|t| t.title.clone()),
                top_difficulty: top.map(|t| t.difficulty),
            }
        })
        .collect();

    // Available years descending.
    let available_years: Vec<i32> = years_set.into_iter().rev().collect();

    // Rating series grouped by platform over full history (independent of the time window),
    // sorted by `at` asc.
    let mut series_map: BTreeMap<String, Vec<RatingPoint>> = BTreeMap::new();
    for item in rating_history {
        let p = item.platform.trim().to_ascii_lowercase();
        let delta = item.rating_before.map(|before| item.rating_after - before);
        series_map.entry(p).or_default().push(RatingPoint {
            contest_id: item.contest_id,
            contest_name: item.contest_name,
            rating_before: item.rating_before,
            rating_after: item.rating_after,
            delta,
            rank: item.rank,
            at: item.at,
        });
    }
    let rating_series: Vec<PlatformRatingSeries> = series_map
        .into_iter()
        .map(|(platform, mut points)| {
            points.sort_by(|a, b| {
                a.at.cmp(&b.at)
                    .then_with(|| a.contest_id.cmp(&b.contest_id))
            });
            PlatformRatingSeries { platform, points }
        })
        .collect();

    let mut difficulty_distribution = DifficultyDistribution::default();
    for prob in window_ac_problems.values() {
        difficulty_distribution.add(prob.difficulty);
    }

    // Tag distribution (filtered by global window + tag_min_difficulty).
    struct TagAgg {
        display: String,
        ac_count: u64,
    }
    let mut tag_map: HashMap<String, TagAgg> = HashMap::new();
    for prob in window_ac_problems.values() {
        if let Some(min) = query.tag_min_difficulty
            && prob.difficulty.is_none_or(|d| d < min)
        {
            continue;
        }
        let mut seen_in_problem: HashSet<String> = HashSet::new();
        for raw_tag in &prob.tags {
            let trimmed = raw_tag.trim();
            if trimmed.is_empty() {
                continue;
            }
            let norm = trimmed.to_ascii_lowercase();
            if !seen_in_problem.insert(norm.clone()) {
                continue;
            }
            let entry = tag_map.entry(norm).or_insert_with(|| TagAgg {
                display: trimmed.to_string(),
                ac_count: 0,
            });
            entry.ac_count += 1;
        }
    }
    let mut tag_distribution: Vec<TagStat> = tag_map
        .into_values()
        .map(|agg| TagStat {
            tag: agg.display,
            ac_count: agg.ac_count,
        })
        .collect();
    tag_distribution.sort_by(|a, b| {
        b.ac_count
            .cmp(&a.ac_count)
            .then_with(|| a.tag.to_ascii_lowercase().cmp(&b.tag.to_ascii_lowercase()))
    });

    // Unsolved attempted problems (aggregated by problem, max 50, newest first).
    let mut global_solved = all_ac_set;
    global_solved.extend(summary_solved_keys);

    let aggregated_problems = aggregate_submissions_by_problem(&submissions, &global_solved);
    let mut unsolved_all: Vec<SubmissionViewRow> = aggregated_problems
        .into_iter()
        .filter(|row| !row.solved)
        .collect();
    let unsolved_attempted_count = unsolved_all.len() as u64;
    unsolved_all.truncate(MAX_UNSOLVED_DASHBOARD_ITEMS);
    for row in &mut unsolved_all {
        row.library_problem_id =
            lookup_library_problem_id(&source_to_problem, &row.platform, &row.problem_key);
        enrich_submission_row_difficulty(row, resolver, &book);
    }

    let kpi = TrainingKpi {
        today_ac: today_ac_set.len() as u64,
        today_submissions,
        week_ac: week_ac_set.len() as u64,
        week_submissions,
        month_ac: month_ac_set.len() as u64,
        month_submissions,
        window_ac: window_ac_set.len() as u64,
        window_submissions,
        total_ac,
        total_submissions,
        streak_days,
        longest_streak_days,
        unsolved_attempted_count,
        library_todo_count,
        library_attempted_count,
    };

    Ok(TrainingDashboard {
        window: query.window,
        last_synced_at: config.last_synced_at.clone(),
        has_local_records,
        local_solved_count,
        accounts,
        kpi,
        available_years,
        heatmap_year,
        heatmap,
        rating_series,
        difficulty_distribution,
        tag_distribution,
        unsolved_problems: unsolved_all,
        workspace_backlog,
    })
}

/// Aggregates synced contests across all platforms, computing `end_time` and `status`
/// (`"running" | "upcoming" | "finished"`), ordered by `start_time` ascending.
pub fn query_contests(db: &SyncDb, query: &ContestsQuery) -> Result<Vec<ContestCalendarItem>> {
    let now_unix = query.now_unix.unwrap_or_else(crate::current_unix_secs);
    let platform_filter = query
        .platform
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    let contests = db.list_contests()?;
    let mut out = Vec::with_capacity(contests.len());

    for c in contests {
        if let Some(ref pf) = platform_filter
            && !c.platform.eq_ignore_ascii_case(pf)
        {
            continue;
        }
        let end_time = c.start_time.saturating_add(c.duration_sec.max(0));
        let status = if now_unix < c.start_time {
            "upcoming"
        } else if now_unix < end_time {
            "running"
        } else {
            "finished"
        };
        if !query.include_finished && status == "finished" {
            continue;
        }
        out.push(ContestCalendarItem {
            platform: c.platform,
            contest_id: c.contest_id,
            name: c.name,
            start_time: c.start_time,
            duration_sec: c.duration_sec,
            end_time,
            status: status.to_string(),
            url: c.url,
            updated_at: c.updated_at,
        });
    }

    Ok(out)
}

/// Queries synced submissions with optional per-problem deduplication, multi-dimensional filters,
/// pagination, and workspace `library_problem_id` enrichment (using built-in difficulty specs).
pub fn query_submissions(
    db: &SyncDb,
    workspace: Option<&Workspace>,
    query: &SubmissionsQuery,
) -> Result<SubmissionsPage> {
    query_submissions_with_resolver(db, workspace, query, &DifficultyResolver::from_builtin())
}

/// Queries synced submissions using an explicit [`DifficultyResolver`] for the native
/// difficulty shown as a reference; filtering uses the self-rated difficulty.
pub fn query_submissions_with_resolver(
    db: &SyncDb,
    workspace: Option<&Workspace>,
    query: &SubmissionsQuery,
    resolver: &DifficultyResolver,
) -> Result<SubmissionsPage> {
    query_submissions_with_index(db, workspace, None, query, resolver)
}

/// Queries synced submissions, reusing an in-memory [`WorkspaceIndex`] when provided
/// to avoid per-problem `problem.toml` filesystem scans.
pub fn query_submissions_with_index(
    db: &SyncDb,
    workspace: Option<&Workspace>,
    index: Option<&WorkspaceIndex>,
    query: &SubmissionsQuery,
    resolver: &DifficultyResolver,
) -> Result<SubmissionsPage> {
    let platform_filter = query
        .platform
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let problem_key_filter = query
        .problem_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let verdict_filter = query
        .verdict
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let tag_filter = query
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let search_filter = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(DEFAULT_SUBMISSIONS_LIMIT);
    let needs_enrichment_before_filter =
        query.min_difficulty.is_some() || query.max_difficulty.is_some() || search_filter.is_some();

    if !query.by_problem {
        let push_pagination_to_sql =
            !query.unsolved_only && !needs_enrichment_before_filter && tag_filter.is_none();

        let (submissions, sql_total) = db.query_submissions_page(
            platform_filter.as_deref(),
            problem_key_filter.as_deref(),
            verdict_filter,
            push_pagination_to_sql.then_some(limit),
            push_pagination_to_sql.then_some(offset),
        )?;

        if submissions.is_empty() {
            return Ok(SubmissionsPage {
                total: if push_pagination_to_sql { sql_total } else { 0 },
                offset,
                limit,
                items: Vec::new(),
            });
        }

        let summaries = db.list_summaries()?;
        let mut solved_set = build_summary_solved_set(&summaries);
        for sub in &submissions {
            if is_ac_verdict(&sub.verdict) {
                solved_set.insert((
                    sub.platform.trim().to_ascii_lowercase(),
                    sub.problem_key.trim().to_ascii_lowercase(),
                ));
            }
        }

        if push_pagination_to_sql || verdict_filter.is_some() {
            let mut unchecked_keys: Vec<(String, String)> = Vec::new();
            let mut seen_unchecked: HashSet<(String, String)> = HashSet::new();
            for sub in &submissions {
                let pk = (
                    sub.platform.trim().to_ascii_lowercase(),
                    sub.problem_key.trim().to_ascii_lowercase(),
                );
                if !solved_set.contains(&pk) && seen_unchecked.insert(pk.clone()) {
                    unchecked_keys.push(pk);
                }
            }
            if !unchecked_keys.is_empty() {
                solved_set.extend(db.find_ac_problems(&unchecked_keys)?);
            }
        }

        // Timeline mode (!by_problem) only returns real OJ submissions; manual training
        // status transitions (TODO / ATTEMPTED / AC) are not submissions (Phase 11 v2 A2).
        // Rows are already ordered by SQLite:
        // `submitted_at DESC, platform ASC, problem_key ASC, submission_id DESC`.
        let mut rows: Vec<SubmissionViewRow> = submissions
            .into_iter()
            .map(|sub| {
                let solved = solved_set.contains(&(
                    sub.platform.trim().to_ascii_lowercase(),
                    sub.problem_key.trim().to_ascii_lowercase(),
                ));
                SubmissionViewRow {
                    platform: sub.platform,
                    submission_id: sub.submission_id,
                    handle: sub.handle,
                    contest_id: sub.contest_id,
                    problem_index: sub.problem_index,
                    problem_key: sub.problem_key,
                    display_key: String::new(),
                    problem_title: sub.problem_title,
                    problem_url: sub.problem_url,
                    raw_rating: sub.raw_rating,
                    normalized_rating: sub.normalized_rating,
                    difficulty: None,
                    difficulty_label: None,
                    difficulty_label_en: None,
                    difficulty_color: None,
                    tags: sub.tags,
                    verdict: sub.verdict,
                    language: sub.language,
                    submitted_at: sub.submitted_at,
                    attempt_count: 1,
                    solved,
                    library_problem_id: None,
                }
            })
            .collect();

        if push_pagination_to_sql {
            enrich_submission_rows(&mut rows, workspace, index, None, resolver)?;
            return Ok(SubmissionsPage {
                total: sql_total,
                offset,
                limit,
                items: rows,
            });
        }

        if needs_enrichment_before_filter {
            enrich_submission_rows(&mut rows, workspace, index, None, resolver)?;
        }

        let filtered: Vec<SubmissionViewRow> = rows
            .into_iter()
            .filter(|row| {
                submission_row_matches_filters(
                    row,
                    query,
                    problem_key_filter.as_deref(),
                    verdict_filter,
                    tag_filter.as_deref(),
                    search_filter.as_deref(),
                )
            })
            .collect();

        let total = filtered.len();
        let mut page_items: Vec<SubmissionViewRow> =
            filtered.into_iter().skip(offset).take(limit).collect();

        if !needs_enrichment_before_filter {
            enrich_submission_rows(&mut page_items, workspace, index, None, resolver)?;
        }

        return Ok(SubmissionsPage {
            total,
            offset,
            limit,
            items: page_items,
        });
    }

    // Per-problem deduplicated mode (`query.by_problem == true`):
    // Aggregate OJ submissions directly in SQLite per `(LOWER(TRIM(platform)), LOWER(TRIM(problem_key)))`.
    let manual_logs = if let Some(ws) = workspace {
        ws.read_training_logs_arc()?
    } else {
        Arc::new(Vec::new())
    };

    let push_by_problem_to_sql = manual_logs.is_empty()
        && !query.unsolved_only
        && verdict_filter.is_none()
        && tag_filter.is_none()
        && !needs_enrichment_before_filter;

    let (agg_rows, sql_total) = db.query_submissions_by_problem_page(
        platform_filter.as_deref(),
        problem_key_filter.as_deref(),
        push_by_problem_to_sql.then_some(limit),
        push_by_problem_to_sql.then_some(offset),
    )?;
    let summaries = db.list_summaries()?;
    let mut solved_set = build_summary_solved_set(&summaries);
    for agg in &agg_rows {
        if agg.any_ac {
            solved_set.insert((
                agg.platform.trim().to_ascii_lowercase(),
                agg.problem_key.trim().to_ascii_lowercase(),
            ));
        }
    }

    if push_by_problem_to_sql {
        let mut rows: Vec<SubmissionViewRow> = agg_rows
            .into_iter()
            .map(|agg| aggregated_to_view_row(agg, &solved_set))
            .collect();
        enrich_submission_rows(&mut rows, workspace, index, None, resolver)?;
        return Ok(SubmissionsPage {
            total: sql_total,
            offset,
            limit,
            items: rows,
        });
    }

    let mut oj_known_keys: HashSet<(String, String)> = solved_set.clone();
    let mut oj_url_to_key: HashMap<String, (String, String)> = HashMap::new();
    let mut rows: Vec<SubmissionViewRow> = Vec::with_capacity(agg_rows.len());
    for agg in agg_rows {
        let pk = (
            agg.platform.trim().to_ascii_lowercase(),
            agg.problem_key.trim().to_ascii_lowercase(),
        );
        oj_known_keys.insert(pk.clone());
        if let Some(ref url) = agg.problem_url {
            let norm = normalize_url(url);
            if !norm.is_empty() {
                oj_url_to_key.entry(norm).or_insert_with(|| pk.clone());
            }
        }
        rows.push(aggregated_to_view_row(agg, &solved_set));
    }
    let mut loaded_maps: Option<WorkspaceProblemMaps> = None;

    if !manual_logs.is_empty() {
        let maps = if let Some(ws) = workspace {
            WorkspaceProblemMaps::load(ws, index)?
        } else {
            WorkspaceProblemMaps::default()
        };
        let resolved_manual = resolve_manual_log_problems_cached(
            workspace,
            &manual_logs,
            &maps.problems_by_id,
            &maps.source_map,
            &oj_known_keys,
            &oj_url_to_key,
        );
        loaded_maps = Some(maps);

        let mut existing_idx: HashMap<(String, String), usize> = HashMap::new();
        for (i, row) in rows.iter().enumerate() {
            existing_idx.insert(
                (
                    row.platform.trim().to_ascii_lowercase(),
                    row.problem_key.trim().to_ascii_lowercase(),
                ),
                i,
            );
        }
        for rec in resolved_manual.into_values() {
            // VP results live in 做题, not in the OJ submission stream.
            if rec.latest_status == TrainingLogStatus::Clear
                || rec.canonical_key.0 == BOARD_PLATFORM
            {
                continue;
            }
            let manual_solved = rec.latest_status == TrainingLogStatus::Ac;
            if let Some(&idx) = existing_idx.get(&rec.canonical_key) {
                let row = &mut rows[idx];
                if manual_solved && !row.solved {
                    row.solved = true;
                    row.verdict = "AC".to_string();
                }
                if row.library_problem_id.is_none() && rec.problem_id.is_some() {
                    row.library_problem_id = rec.problem_id;
                }
                if row.problem_title.is_none() && rec.title.is_some() {
                    row.problem_title = rec.title;
                }
                if row.problem_url.is_none() && rec.url.is_some() {
                    row.problem_url = rec.url;
                }
                if row.difficulty.is_none() && rec.difficulty.is_some() {
                    row.difficulty = rec.difficulty;
                }
                if row.tags.is_empty() && !rec.tags.is_empty() {
                    row.tags = rec.tags;
                }
            } else {
                if let Some(ref pf) = platform_filter
                    && pf != "local"
                    && !rec.display_platform.eq_ignore_ascii_case(pf)
                {
                    continue;
                }
                let solved = manual_solved || solved_set.contains(&rec.canonical_key);
                let verdict = if solved {
                    "AC".to_string()
                } else {
                    manual_status_verdict(rec.latest_status).to_string()
                };
                let submission_id =
                    format!("local:{}:{}", rec.canonical_key.0, rec.canonical_key.1);
                rows.push(SubmissionViewRow {
                    platform: rec.display_platform,
                    submission_id,
                    handle: "local".to_string(),
                    contest_id: None,
                    problem_index: None,
                    problem_key: rec.display_key,
                    display_key: String::new(),
                    problem_title: rec.title,
                    problem_url: rec.url,
                    raw_rating: None,
                    normalized_rating: None,
                    difficulty: rec.difficulty,
                    difficulty_label: None,
                    difficulty_label_en: None,
                    difficulty_color: None,
                    tags: rec.tags,
                    verdict,
                    language: None,
                    submitted_at: rec.latest_at,
                    attempt_count: rec.attempt_count.max(1),
                    solved,
                    library_problem_id: rec.problem_id,
                });
            }
        }
        rows.sort_by(|a, b| {
            b.submitted_at
                .cmp(&a.submitted_at)
                .then_with(|| a.platform.cmp(&b.platform))
                .then_with(|| a.problem_key.cmp(&b.problem_key))
        });
    }

    if needs_enrichment_before_filter {
        enrich_submission_rows(&mut rows, workspace, index, loaded_maps.take(), resolver)?;
    }

    let filtered: Vec<SubmissionViewRow> = rows
        .into_iter()
        .filter(|row| {
            submission_row_matches_filters(
                row,
                query,
                problem_key_filter.as_deref(),
                verdict_filter,
                tag_filter.as_deref(),
                search_filter.as_deref(),
            )
        })
        .collect();

    let total = filtered.len();
    let mut page_items: Vec<SubmissionViewRow> =
        filtered.into_iter().skip(offset).take(limit).collect();

    if !needs_enrichment_before_filter {
        enrich_submission_rows(&mut page_items, workspace, index, loaded_maps, resolver)?;
    }

    Ok(SubmissionsPage {
        total,
        offset,
        limit,
        items: page_items,
    })
}

fn aggregated_to_view_row(
    agg: AggregatedProblemSubmission,
    solved_set: &HashSet<(String, String)>,
) -> SubmissionViewRow {
    let key = (
        agg.platform.trim().to_ascii_lowercase(),
        agg.problem_key.trim().to_ascii_lowercase(),
    );
    let solved = agg.any_ac || solved_set.contains(&key);
    let verdict = if solved {
        "AC".to_string()
    } else {
        agg.verdict
    };
    SubmissionViewRow {
        platform: agg.platform,
        submission_id: agg.submission_id,
        handle: agg.handle,
        contest_id: agg.contest_id,
        problem_index: agg.problem_index,
        problem_key: agg.problem_key,
        display_key: String::new(),
        problem_title: agg.problem_title,
        problem_url: agg.problem_url,
        raw_rating: agg.raw_rating,
        normalized_rating: agg.normalized_rating,
        difficulty: None,
        difficulty_label: None,
        difficulty_label_en: None,
        difficulty_color: None,
        tags: agg.tags,
        verdict,
        language: agg.language,
        submitted_at: agg.submitted_at,
        attempt_count: agg.attempt_count,
        solved,
        library_problem_id: None,
    }
}

fn enrich_submission_rows(
    rows: &mut [SubmissionViewRow],
    workspace: Option<&Workspace>,
    index: Option<&WorkspaceIndex>,
    loaded_maps: Option<WorkspaceProblemMaps>,
    resolver: &DifficultyResolver,
) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let (source_map, book) = if let Some(ws) = workspace {
        let maps = match loaded_maps {
            Some(maps) => maps,
            None => WorkspaceProblemMaps::load(ws, index)?,
        };
        let book = DifficultyBook::new(ws.read_training_difficulties()?).with_library_entries(
            maps.problems_by_id
                .iter()
                .map(|(id, m)| (id.as_str(), m.difficulty, m.sources.as_slice())),
        );
        (maps.source_map, book)
    } else {
        (HashMap::new(), DifficultyBook::default())
    };
    for row in rows {
        if workspace.is_some() && row.library_problem_id.is_none() {
            row.library_problem_id =
                lookup_library_problem_id(&source_map, &row.platform, &row.problem_key);
        }
        enrich_submission_row_difficulty(row, resolver, &book);
    }
    Ok(())
}

fn submission_row_matches_filters(
    row: &SubmissionViewRow,
    query: &SubmissionsQuery,
    problem_key_filter: Option<&str>,
    verdict_filter: Option<&str>,
    tag_filter: Option<&str>,
    search_filter: Option<&str>,
) -> bool {
    if let Some(pkf) = problem_key_filter
        && row.problem_key.trim().to_ascii_lowercase() != pkf
    {
        return false;
    }
    if query.unsolved_only && row.solved {
        return false;
    }
    if let Some(vf) = verdict_filter {
        if is_ac_verdict(vf) {
            if !is_ac_verdict(&row.verdict) {
                return false;
            }
        } else if !row.verdict.trim().eq_ignore_ascii_case(vf) {
            return false;
        }
    }
    if let Some(min) = query.min_difficulty
        && row.difficulty.is_none_or(|d| d < min)
    {
        return false;
    }
    if let Some(max) = query.max_difficulty
        && row.difficulty.is_none_or(|d| d > max)
    {
        return false;
    }
    if let Some(tf) = tag_filter
        && !row.tags.iter().any(|t| t.trim().eq_ignore_ascii_case(tf))
    {
        return false;
    }
    if let Some(needle) = search_filter {
        let key_match = row.problem_key.to_ascii_lowercase().contains(needle);
        let title_match = row
            .problem_title
            .as_deref()
            .is_some_and(|t| t.to_ascii_lowercase().contains(needle));
        let tag_match = row
            .tags
            .iter()
            .any(|t| t.to_ascii_lowercase().contains(needle));
        let contest_match = row
            .contest_id
            .as_deref()
            .is_some_and(|c| c.to_ascii_lowercase().contains(needle));
        if !(key_match || title_match || tag_match || contest_match) {
            return false;
        }
    }
    true
}

pub(crate) fn is_ac_verdict(verdict: &str) -> bool {
    let v = verdict.trim();
    v.eq_ignore_ascii_case("AC") || v.eq_ignore_ascii_case("OK")
}

/// A problem the user put into 做题 outside any VP (manual add, submissions, sheets, skill tree),
/// resolved from `training/logs.jsonl` and merged with synced OJ status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PracticeLogItem {
    /// Stable `<platform>:<key>` identity (lowercase).
    pub key: String,
    pub platform: String,
    pub problem_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Difficulty recorded on the manual log entry or its library problem.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_problem_id: Option<String>,
    pub status: TrainingStatus,
    /// Unix seconds of the event that (re-)added it.
    pub added_at: i64,
    /// Unix seconds of its latest activity: a status event or a synced submission (Phase 11C
    /// 第六轮: the default order of 做题 → 题目).
    pub updated_at: i64,
    /// Official contest ID when imported as part of an official contest upsolve group (Phase 10.5 §2.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contest_id: Option<String>,
    /// Official contest display name when imported as part of an official contest upsolve group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contest_name: Option<String>,
}

/// Shared batch snapshot of OJ submissions, summaries, and problem metadata loaded in
/// a constant number of SQLite queries (3 queries) for practice view assembly.
#[derive(Debug, Default, Clone)]
pub struct PracticeSyncSnapshot {
    pub submissions: Vec<CachedSubmission>,
    pub solved_set: HashSet<(String, String)>,
    pub latest_ac_at: HashMap<(String, String), i64>,
    pub latest_sub_at: HashMap<(String, String), i64>,
    pub oj_known_keys: HashSet<(String, String)>,
    pub oj_url_to_key: HashMap<String, (String, String)>,
    pub problem_meta: HashMap<(String, String), CachedProblemMeta>,
}

impl PracticeSyncSnapshot {
    /// Loads all submissions, summaries, and problem metadata from `oj_sync.db` in 3 queries.
    pub fn load(db: &SyncDb) -> Result<Self> {
        let submissions = db.list_submissions(None)?;
        let summaries = db.list_summaries()?;
        let mut problem_meta = db.list_all_problem_meta()?;

        let mut solved_set = build_summary_solved_set(&summaries);
        let mut latest_ac_at: HashMap<(String, String), i64> = HashMap::new();
        let mut latest_sub_at: HashMap<(String, String), i64> = HashMap::new();
        let mut oj_known_keys: HashSet<(String, String)> = solved_set.clone();
        let mut oj_url_to_key: HashMap<String, (String, String)> = HashMap::new();

        for sub in &submissions {
            let pk = (
                sub.platform.trim().to_ascii_lowercase(),
                sub.problem_key.trim().to_ascii_lowercase(),
            );
            if pk.0.is_empty() || pk.1.is_empty() {
                continue;
            }
            oj_known_keys.insert(pk.clone());
            if sub.submitted_at > 0 {
                let at = latest_sub_at.entry(pk.clone()).or_insert(sub.submitted_at);
                *at = (*at).max(sub.submitted_at);
            }
            if let Some(ref url) = sub.problem_url {
                let norm = normalize_url(url);
                if !norm.is_empty() {
                    oj_url_to_key.entry(norm).or_insert_with(|| pk.clone());
                }
            }
            if is_ac_verdict(&sub.verdict) {
                solved_set.insert(pk.clone());
                if sub.submitted_at > 0 {
                    latest_ac_at
                        .entry(pk.clone())
                        .and_modify(|prev| *prev = (*prev).max(sub.submitted_at))
                        .or_insert(sub.submitted_at);
                }
            }
            // `list_submissions(None)` is ordered `submitted_at DESC`, so the first row seen
            // for `(p, k)` is the latest submission, matching `SyncDb::lookup_problem_meta`.
            problem_meta.entry(pk).or_insert_with(|| CachedProblemMeta {
                platform: sub.platform.clone(),
                problem_key: sub.problem_key.clone(),
                title: sub.problem_title.clone(),
                url: sub.problem_url.clone(),
                raw_rating: sub.raw_rating,
                normalized_rating: sub.normalized_rating,
                tags: sub.tags.clone(),
                updated_at: crate::unix_secs_to_rfc3339_utc(sub.submitted_at),
            });
        }

        Ok(Self {
            submissions,
            solved_set,
            latest_ac_at,
            latest_sub_at,
            oj_known_keys,
            oj_url_to_key,
            problem_meta,
        })
    }

    /// Constant-time equivalent of [`SyncDb::get_problem_sync_status_with_ac_at`] for one source.
    pub fn status_with_ac_at(&self, source: &ProblemSource) -> (SyncedProblemStatus, Option<i64>) {
        let p = source.platform.trim().to_ascii_lowercase();
        let k = source.id.trim().to_ascii_lowercase();
        if p.is_empty() || k.is_empty() {
            return (SyncedProblemStatus::default(), None);
        }
        let key = (p, k);
        let ac = self.solved_set.contains(&key);
        let attempted = ac || self.oj_known_keys.contains(&key);
        let ac_at = self.latest_ac_at.get(&key).copied();
        (SyncedProblemStatus { ac, attempted }, ac_at)
    }

    /// Constant-time equivalent of [`SyncDb::lookup_problem_meta`].
    pub fn lookup_problem_meta(
        &self,
        platform: &str,
        problem_key: &str,
    ) -> Option<&CachedProblemMeta> {
        let p = platform.trim().to_ascii_lowercase();
        let k = problem_key.trim().to_ascii_lowercase();
        if p.is_empty() || k.is_empty() {
            return None;
        }
        self.problem_meta.get(&(p, k))
    }
}

/// Result of a single-pass scan over `training/logs.jsonl` for 训练 → 做题,
/// combining board activity / clear indexes and resolved non-VP practice items while
/// parsing each RFC 3339 timestamp once.
#[derive(Debug, Default)]
pub struct PracticeLogsPass {
    pub items: Vec<PracticeLogItem>,
    pub board_activity: HashMap<String, i64>,
    pub latest_board_event: HashMap<String, (TrainingLogStatus, Option<i64>)>,
    pub cleared_at: HashMap<(String, String), i64>,
}

/// Builds both the VP/board log index and non-VP [`PracticeLogItem`] list in a single
/// pass over `logs`, reusing preloaded [`WorkspaceProblemMaps`] and [`PracticeSyncSnapshot`].
pub fn build_practice_logs_single_pass(
    snapshot: &PracticeSyncSnapshot,
    maps: &WorkspaceProblemMaps,
    logs: &[TrainingLogEntry],
) -> PracticeLogsPass {
    let mut board_activity: HashMap<String, i64> = HashMap::new();
    let mut latest_board_event: HashMap<String, (TrainingLogStatus, Option<i64>)> = HashMap::new();
    let mut cleared_at: HashMap<(String, String), i64> = HashMap::new();
    let mut resolved: HashMap<(String, String), ResolvedManualProblem> = HashMap::new();

    for entry in logs {
        let raw_ts = parse_rfc3339_to_unix_secs(&entry.at);
        if let Some(ref src) = entry.source {
            let plat = src.platform.trim().to_ascii_lowercase();
            let id = src.id.trim().to_ascii_lowercase();
            let clear_key = (plat.clone(), id.clone());
            if entry.status == TrainingLogStatus::Clear {
                cleared_at.insert(clear_key, raw_ts.unwrap_or(0));
            } else {
                cleared_at.remove(&clear_key);
            }
            if plat == BOARD_PLATFORM && !id.is_empty() {
                latest_board_event.insert(id, (entry.status, raw_ts.filter(|&t| t > 0)));
            }
            if let Some((contest, _)) = src.board_parts()
                && let Some(ts) = raw_ts
            {
                board_activity
                    .entry(contest.to_owned())
                    .and_modify(|prev| *prev = (*prev).max(ts))
                    .or_insert(ts);
            }
        }

        let Some(ctx) = resolve_manual_entry_context(
            entry,
            &maps.problems_by_id,
            &maps.source_map,
            &snapshot.oj_known_keys,
            &snapshot.oj_url_to_key,
            ManualTagMergeMode::Override,
        ) else {
            continue;
        };
        if ctx.canonical_key.0 == BOARD_PLATFORM {
            continue;
        }
        let ts = raw_ts.unwrap_or(0);
        let contest_group = entry.note.as_deref().and_then(parse_contest_group_note);
        apply_resolved_manual_entry(&mut resolved, ctx, entry.status, ts, contest_group);
    }

    let items = resolved_map_to_practice_items(
        resolved,
        &snapshot.solved_set,
        &snapshot.latest_ac_at,
        &snapshot.latest_sub_at,
        &snapshot.oj_known_keys,
        &maps.source_map,
    );

    PracticeLogsPass {
        items,
        board_activity,
        latest_board_event,
        cleared_at,
    }
}

/// Lists the non-VP problems currently in 做题 (latest event is not `clear`), newest first,
/// reusing a preloaded [`PracticeSyncSnapshot`] and `logs` slice.
pub fn practice_log_items_with_snapshot(
    snapshot: &PracticeSyncSnapshot,
    workspace: &Workspace,
    logs: &[TrainingLogEntry],
) -> Result<Vec<PracticeLogItem>> {
    if logs.is_empty() {
        return Ok(Vec::new());
    }
    let maps = WorkspaceProblemMaps::load(workspace, None)?;
    Ok(build_practice_log_items(
        logs,
        &snapshot.solved_set,
        &snapshot.latest_ac_at,
        &snapshot.latest_sub_at,
        &snapshot.oj_known_keys,
        &snapshot.oj_url_to_key,
        &maps.problems_by_id,
        &maps.source_map,
    ))
}

/// Lists the non-VP problems currently in 做题 (latest event is not `clear`), newest first.
/// `board:` identities are skipped; VP groups are assembled by the caller.
pub fn practice_log_items(db: &SyncDb, workspace: &Workspace) -> Result<Vec<PracticeLogItem>> {
    let logs = workspace.read_training_logs_arc()?;
    if logs.is_empty() {
        return Ok(Vec::new());
    }
    let r = PracticeResolution::load(db, workspace, None)?;
    Ok(build_practice_log_items(
        &logs,
        &r.solved_set,
        &r.latest_ac_at,
        &r.latest_sub_at,
        &r.oj_known_keys,
        &r.oj_url_to_key,
        &r.problems_by_id,
        &r.source_map,
    ))
}

#[allow(clippy::too_many_arguments)]
fn build_practice_log_items(
    logs: &[TrainingLogEntry],
    solved_set: &HashSet<(String, String)>,
    latest_ac_at: &HashMap<(String, String), i64>,
    latest_sub_at: &HashMap<(String, String), i64>,
    oj_known_keys: &HashSet<(String, String)>,
    oj_url_to_key: &HashMap<String, (String, String)>,
    problems_by_id: &HashMap<String, WorkspaceProblemInfo>,
    source_map: &HashMap<(String, String), String>,
) -> Vec<PracticeLogItem> {
    let resolved = resolve_manual_log_problems(
        logs,
        problems_by_id,
        source_map,
        oj_known_keys,
        oj_url_to_key,
    );
    resolved_map_to_practice_items(
        resolved,
        solved_set,
        latest_ac_at,
        latest_sub_at,
        oj_known_keys,
        source_map,
    )
}

fn resolved_map_to_practice_items(
    resolved: HashMap<(String, String), ResolvedManualProblem>,
    solved_set: &HashSet<(String, String)>,
    latest_ac_at: &HashMap<(String, String), i64>,
    latest_sub_at: &HashMap<(String, String), i64>,
    oj_known_keys: &HashSet<(String, String)>,
    source_map: &HashMap<(String, String), String>,
) -> Vec<PracticeLogItem> {
    let mut items: Vec<PracticeLogItem> = resolved
        .into_values()
        .filter(|rec| rec.canonical_key.0 != BOARD_PLATFORM)
        .filter_map(|rec| {
            let manual = rec.latest_status.to_training_status()?;
            let synced = SyncedProblemStatus {
                ac: solved_set.contains(&rec.canonical_key),
                attempted: oj_known_keys.contains(&rec.canonical_key),
            };
            let synced_ac_at = latest_ac_at.get(&rec.canonical_key).copied();
            // Activity: the latest status event, or a newer synced submission.
            let updated_at = latest_sub_at
                .get(&rec.canonical_key)
                .copied()
                .map_or(rec.latest_at, |at| at.max(rec.latest_at));
            let manual_at = (rec.latest_at > 0).then_some(rec.latest_at);
            let library_problem_id = rec.problem_id.clone().or_else(|| {
                lookup_library_problem_id(source_map, &rec.canonical_key.0, &rec.canonical_key.1)
            });
            let (contest_id, contest_name) = match rec.contest_group {
                Some((_, cid, cname)) => (Some(cid), (!cname.is_empty()).then_some(cname)),
                None => (None, None),
            };
            let cleaned_title = rec.title.and_then(|t| {
                let s = xcpc_domain::strip_problem_id_prefix(
                    &t,
                    &rec.display_key,
                    Some(&rec.display_platform),
                );
                (!s.is_empty()).then_some(s)
            });
            Some(PracticeLogItem {
                key: format!("{}:{}", rec.canonical_key.0, rec.canonical_key.1),
                platform: rec.display_platform,
                problem_key: rec.display_key,
                title: cleaned_title,
                url: rec.url,
                difficulty: rec.difficulty,
                library_problem_id,
                status: derive_training_status_with_timestamps(
                    synced,
                    synced_ac_at,
                    Some(manual),
                    manual_at,
                ),
                added_at: rec.added_at.unwrap_or(rec.latest_at),
                updated_at,
                contest_id,
                contest_name,
            })
        })
        .collect();
    items.sort_by(|a, b| b.added_at.cmp(&a.added_at).then_with(|| a.key.cmp(&b.key)));
    items
}

/// What resolving `training/logs.jsonl` entries to canonical problems needs.
struct PracticeResolution {
    solved_set: HashSet<(String, String)>,
    latest_ac_at: HashMap<(String, String), i64>,
    /// Unix seconds of the latest synced submission (any verdict), by problem.
    latest_sub_at: HashMap<(String, String), i64>,
    oj_known_keys: HashSet<(String, String)>,
    oj_url_to_key: HashMap<String, (String, String)>,
    problems_by_id: HashMap<String, WorkspaceProblemInfo>,
    source_map: HashMap<(String, String), String>,
}

impl PracticeResolution {
    fn load(db: &SyncDb, workspace: &Workspace, index: Option<&WorkspaceIndex>) -> Result<Self> {
        let submissions = db.list_submissions(None)?;
        let summaries = db.list_summaries()?;
        let mut solved_set = build_summary_solved_set(&summaries);
        let mut latest_ac_at: HashMap<(String, String), i64> = HashMap::new();
        let mut latest_sub_at: HashMap<(String, String), i64> = HashMap::new();
        let mut oj_known_keys: HashSet<(String, String)> = solved_set.clone();
        let mut oj_url_to_key: HashMap<String, (String, String)> = HashMap::new();
        for sub in &submissions {
            let pk = (
                sub.platform.trim().to_ascii_lowercase(),
                sub.problem_key.trim().to_ascii_lowercase(),
            );
            oj_known_keys.insert(pk.clone());
            if sub.submitted_at > 0 {
                let at = latest_sub_at.entry(pk.clone()).or_insert(sub.submitted_at);
                *at = (*at).max(sub.submitted_at);
            }
            if let Some(ref url) = sub.problem_url {
                let norm = normalize_url(url);
                if !norm.is_empty() {
                    oj_url_to_key.entry(norm).or_insert_with(|| pk.clone());
                }
            }
            if is_ac_verdict(&sub.verdict) {
                solved_set.insert(pk.clone());
                if sub.submitted_at > 0 {
                    latest_ac_at
                        .entry(pk)
                        .and_modify(|prev| *prev = (*prev).max(sub.submitted_at))
                        .or_insert(sub.submitted_at);
                }
            }
        }
        let maps = WorkspaceProblemMaps::load(workspace, index)?;
        Ok(Self {
            solved_set,
            latest_ac_at,
            latest_sub_at,
            oj_known_keys,
            oj_url_to_key,
            problems_by_id: maps.problems_by_id,
            source_map: maps.source_map,
        })
    }
}

/// Sets the 做题 status of a loose problem (its `PracticeLogItem::key`; `clear` removes it):
/// appends a copy of the problem's latest log entry with the new status, so the new event
/// resolves to the same problem. Returns `false` when no entry matches `key`.
pub fn set_practice_status(
    db: &SyncDb,
    workspace: &Workspace,
    key: &str,
    status: TrainingLogStatus,
) -> Result<bool> {
    if workspace.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    let logs = workspace.read_training_logs_arc()?;
    let r = PracticeResolution::load(db, workspace, None)?;
    let key = key.trim();
    let latest = logs.iter().rev().find(|entry| {
        resolve_manual_entry_context(
            entry,
            &r.problems_by_id,
            &r.source_map,
            &r.oj_known_keys,
            &r.oj_url_to_key,
            ManualTagMergeMode::Override,
        )
        .is_some_and(|ctx| {
            format!("{}:{}", ctx.canonical_key.0, ctx.canonical_key.1).eq_ignore_ascii_case(key)
        })
    });
    let Some(latest) = latest else {
        return Ok(false);
    };
    let preserved_note = latest
        .note
        .as_deref()
        .filter(|n| parse_contest_group_note(n).is_some())
        .map(str::to_owned);
    let entry = TrainingLogEntry {
        at: crate::now_rfc3339_utc(),
        status,
        note: preserved_note,
        ..latest.clone()
    };
    workspace.append_training_log(&entry)?;
    Ok(true)
}

/// One unsolved problem inside a recent official OJ contest (Phase 10.5 §2.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentContestProblem {
    pub platform: String,
    pub problem_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_index: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_label_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_color: Option<String>,
    pub attempt_count: u64,
    pub already_in_practice: bool,
}

/// One recent official OJ contest aggregated from `oj_submissions.contest_id` that still has
/// unsolved problems (Phase 10.5 §2.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentOfficialContest {
    pub platform: String,
    pub contest_id: String,
    pub contest_name: String,
    /// Unix seconds of the latest submission in this contest.
    pub at: i64,
    /// UTC `YYYY-MM-DD` date string.
    pub date: String,
    pub solved_count: usize,
    pub unsolved_count: usize,
    pub unsolved_problems: Vec<RecentContestProblem>,
}

/// Aggregates recent official OJ contests from `oj_submissions.contest_id` that have at least one
/// unsolved problem, ordered newest first (Phase 10.5 §2.2).
pub fn list_recent_official_contests(
    db: &SyncDb,
    workspace: Option<&Workspace>,
    resolver: &DifficultyResolver,
    limit: Option<usize>,
) -> Result<Vec<RecentOfficialContest>> {
    let submissions = db.list_submissions(None)?;
    let summaries = db.list_summaries()?;
    let mut global_solved = build_summary_solved_set(&summaries);
    for sub in &submissions {
        if is_ac_verdict(&sub.verdict) {
            global_solved.insert((
                sub.platform.trim().to_ascii_lowercase(),
                sub.problem_key.trim().to_ascii_lowercase(),
            ));
        }
    }

    // Lookup contest display names from rating history and contest calendar cache.
    let mut contest_names: HashMap<(String, String), String> = HashMap::new();
    for c in db.list_contests()? {
        let p = c.platform.trim().to_ascii_lowercase();
        let cid = c.contest_id.trim().to_owned();
        if !p.is_empty() && !cid.is_empty() && !c.name.trim().is_empty() {
            contest_names.insert((p, cid), c.name.trim().to_owned());
        }
    }
    for r in db.list_rating_history(None)? {
        let p = r.platform.trim().to_ascii_lowercase();
        let cid = r.contest_id.trim().to_owned();
        if !p.is_empty() && !cid.is_empty() && !r.contest_name.trim().is_empty() {
            contest_names.insert((p, cid), r.contest_name.trim().to_owned());
        }
    }

    let in_practice_keys: HashSet<String> = match workspace {
        Some(ws) => practice_log_items(db, ws)?
            .into_iter()
            .map(|item| item.key.to_ascii_lowercase())
            .collect(),
        None => HashSet::new(),
    };

    struct ProblemAgg {
        problem_key: String,
        problem_index: Option<String>,
        title: Option<String>,
        url: Option<String>,
        rating: Option<i64>,
        attempt_count: u64,
        solved: bool,
    }
    struct ContestAgg {
        platform: String,
        contest_id: String,
        latest_at: i64,
        problems: HashMap<String, ProblemAgg>,
    }

    let mut contests: HashMap<(String, String), ContestAgg> = HashMap::new();
    for sub in &submissions {
        let Some(raw_cid) = sub
            .contest_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let p = sub.platform.trim().to_ascii_lowercase();
        let k_lower = sub.problem_key.trim().to_ascii_lowercase();
        if p.is_empty() || k_lower.is_empty() {
            continue;
        }
        let solved = global_solved.contains(&(p.clone(), k_lower.clone()));
        let contest = contests
            .entry((p.clone(), raw_cid.to_owned()))
            .or_insert_with(|| ContestAgg {
                platform: p.clone(),
                contest_id: raw_cid.to_owned(),
                latest_at: sub.submitted_at,
                problems: HashMap::new(),
            });
        if sub.submitted_at > contest.latest_at {
            contest.latest_at = sub.submitted_at;
        }
        let prob = contest
            .problems
            .entry(k_lower)
            .or_insert_with(|| ProblemAgg {
                problem_key: sub.problem_key.clone(),
                problem_index: sub.problem_index.clone(),
                title: sub.problem_title.clone(),
                url: sub.problem_url.clone(),
                rating: sub.raw_rating,
                attempt_count: 0,
                solved,
            });
        prob.attempt_count += 1;
        prob.solved |= solved;
        if prob.problem_index.is_none() && sub.problem_index.is_some() {
            prob.problem_index = sub.problem_index.clone();
        }
        if prob.title.is_none() && sub.problem_title.is_some() {
            prob.title = sub.problem_title.clone();
        }
        if prob.url.is_none() && sub.problem_url.is_some() {
            prob.url = sub.problem_url.clone();
        }
        if prob.rating.is_none() && sub.raw_rating.is_some() {
            prob.rating = sub.raw_rating;
        }
    }

    let mut out: Vec<RecentOfficialContest> = Vec::new();
    for ((p, cid), agg) in contests {
        let mut solved_count = 0usize;
        let mut unsolved_problems: Vec<RecentContestProblem> = Vec::new();
        for (k_lower, prob) in agg.problems {
            if prob.solved {
                solved_count += 1;
                continue;
            }
            let display = resolver.resolve_display(&p, prob.rating);
            let practice_key = format!("{p}:{k_lower}");
            unsolved_problems.push(RecentContestProblem {
                platform: p.clone(),
                problem_key: prob.problem_key,
                problem_index: prob.problem_index,
                title: prob.title,
                url: prob.url,
                rating: prob.rating,
                difficulty_label: display.as_ref().map(|d| d.label.clone()),
                difficulty_label_en: display.as_ref().and_then(|d| d.label_en.clone()),
                difficulty_color: display.as_ref().map(|d| d.color.clone()),
                attempt_count: prob.attempt_count,
                already_in_practice: in_practice_keys.contains(&practice_key),
            });
        }
        if unsolved_problems.is_empty() {
            continue;
        }
        unsolved_problems.sort_by(|a, b| {
            a.problem_index
                .as_deref()
                .unwrap_or("")
                .cmp(b.problem_index.as_deref().unwrap_or(""))
                .then_with(|| a.problem_key.cmp(&b.problem_key))
        });
        let contest_name = contest_names
            .get(&(p.clone(), cid.clone()))
            .cloned()
            .unwrap_or_else(|| format!("{} {}", platform_abbrev(&p), cid));
        let (y, m, d) = days_to_ymd(agg.latest_at.div_euclid(SECS_PER_DAY));
        let date = if agg.latest_at > 0 {
            format!("{y:04}-{m:02}-{d:02}")
        } else {
            String::new()
        };
        let unsolved_count = unsolved_problems.len();
        out.push(RecentOfficialContest {
            platform: agg.platform,
            contest_id: agg.contest_id,
            contest_name,
            at: agg.latest_at,
            date,
            solved_count,
            unsolved_count,
            unsolved_problems,
        });
    }

    out.sort_by(|a, b| {
        b.at.cmp(&a.at)
            .then_with(|| a.platform.cmp(&b.platform))
            .then_with(|| a.contest_id.cmp(&b.contest_id))
    });
    if let Some(max_items) = limit {
        out.truncate(max_items);
    }
    Ok(out)
}

fn build_summary_solved_set(summaries: &[crate::db::CachedSummary]) -> HashSet<(String, String)> {
    let mut set = HashSet::new();
    for s in summaries {
        let p = s.platform.trim().to_ascii_lowercase();
        for k in &s.solved_keys {
            let norm = k.trim().to_ascii_lowercase();
            if !p.is_empty() && !norm.is_empty() {
                set.insert((p.clone(), norm));
            }
        }
    }
    set
}

fn aggregate_submissions_by_problem(
    submissions: &[CachedSubmission],
    solved_set: &HashSet<(String, String)>,
) -> Vec<SubmissionViewRow> {
    let mut map: HashMap<(String, String), SubmissionViewRow> = HashMap::new();

    for sub in submissions {
        let key = (
            sub.platform.trim().to_ascii_lowercase(),
            sub.problem_key.trim().to_ascii_lowercase(),
        );
        let sub_ac = is_ac_verdict(&sub.verdict);
        let is_solved = sub_ac || solved_set.contains(&key);

        if let Some(existing) = map.get_mut(&key) {
            existing.attempt_count += 1;
            if is_solved && !existing.solved {
                existing.solved = true;
                existing.verdict = "AC".to_string();
            }
            if sub.submitted_at > existing.submitted_at {
                existing.submitted_at = sub.submitted_at;
                existing.submission_id = sub.submission_id.clone();
                if !existing.solved {
                    existing.verdict = sub.verdict.clone();
                }
                if sub.language.is_some() {
                    existing.language = sub.language.clone();
                }
            }
            if existing.problem_title.is_none() && sub.problem_title.is_some() {
                existing.problem_title = sub.problem_title.clone();
            }
            if existing.problem_url.is_none() && sub.problem_url.is_some() {
                existing.problem_url = sub.problem_url.clone();
            }
            if existing.raw_rating.is_none() && sub.raw_rating.is_some() {
                existing.raw_rating = sub.raw_rating;
            }
            if existing.normalized_rating.is_none() && sub.normalized_rating.is_some() {
                existing.normalized_rating = sub.normalized_rating;
            }
            if existing.tags.is_empty() && !sub.tags.is_empty() {
                existing.tags = sub.tags.clone();
            }
            if existing.contest_id.is_none() && sub.contest_id.is_some() {
                existing.contest_id = sub.contest_id.clone();
            }
            if existing.problem_index.is_none() && sub.problem_index.is_some() {
                existing.problem_index = sub.problem_index.clone();
            }
        } else {
            let verdict = if is_solved {
                "AC".to_string()
            } else {
                sub.verdict.clone()
            };
            map.insert(
                key,
                SubmissionViewRow {
                    platform: sub.platform.clone(),
                    submission_id: sub.submission_id.clone(),
                    handle: sub.handle.clone(),
                    contest_id: sub.contest_id.clone(),
                    problem_index: sub.problem_index.clone(),
                    problem_key: sub.problem_key.clone(),
                    display_key: String::new(),
                    problem_title: sub.problem_title.clone(),
                    problem_url: sub.problem_url.clone(),
                    raw_rating: sub.raw_rating,
                    normalized_rating: sub.normalized_rating,
                    difficulty: None,
                    difficulty_label: None,
                    difficulty_label_en: None,
                    difficulty_color: None,
                    tags: sub.tags.clone(),
                    verdict,
                    language: sub.language.clone(),
                    submitted_at: sub.submitted_at,
                    attempt_count: 1,
                    solved: is_solved,
                    library_problem_id: None,
                },
            );
        }
    }

    let mut out: Vec<SubmissionViewRow> = map.into_values().collect();
    out.sort_by(|a, b| {
        b.submitted_at
            .cmp(&a.submitted_at)
            .then_with(|| a.platform.cmp(&b.platform))
            .then_with(|| a.problem_key.cmp(&b.problem_key))
    });
    out
}

/// Lightweight projection of a workspace problem's training-relevant metadata.
#[derive(Debug, Clone)]
pub struct WorkspaceProblemInfo {
    pub title: String,
    pub difficulty: Option<Difficulty>,
    pub tags: Vec<String>,
    pub sources: Vec<ProblemSource>,
}

/// Unified workspace problem lookup maps (`problem_id -> info` and `(platform, key) -> problem_id`),
/// constructed directly from [`WorkspaceIndex`] when available or via a single fallback disk scan.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceProblemMaps {
    pub problems_by_id: HashMap<String, WorkspaceProblemInfo>,
    pub source_map: HashMap<(String, String), String>,
}

impl WorkspaceProblemMaps {
    /// Projects problem metadata directly from an in-memory [`WorkspaceIndex`] with zero disk I/O.
    pub fn from_index(index: &WorkspaceIndex) -> Self {
        let summaries = index.problems();
        let mut problems_by_id = HashMap::with_capacity(summaries.len());
        let mut source_map = HashMap::new();
        for summary in summaries {
            for src in &summary.sources {
                let p = src.platform.trim().to_ascii_lowercase();
                let k = src.id.trim().to_ascii_lowercase();
                if !p.is_empty() && !k.is_empty() {
                    source_map
                        .entry((p, k))
                        .or_insert_with(|| summary.id.clone());
                }
            }
            problems_by_id.insert(
                summary.id.clone(),
                WorkspaceProblemInfo {
                    title: summary.title.clone(),
                    difficulty: summary.difficulty,
                    tags: summary.tags.clone(),
                    sources: summary.sources.clone(),
                },
            );
        }
        Self {
            problems_by_id,
            source_map,
        }
    }

    /// Loads problem metadata from `index` if provided, otherwise falls back to a single
    /// workspace disk scan via `list_problems` + `load_problem_meta`.
    pub fn load(workspace: &Workspace, index: Option<&WorkspaceIndex>) -> Result<Self> {
        if let Some(idx) = index {
            return Ok(Self::from_index(idx));
        }
        let ids = workspace.list_problems()?;
        let mut problems_by_id = HashMap::with_capacity(ids.len());
        let mut source_map = HashMap::new();
        for id in ids {
            let Ok(meta) = workspace.load_problem_meta(&id) else {
                continue;
            };
            for src in &meta.sources {
                let p = src.platform.trim().to_ascii_lowercase();
                let k = src.id.trim().to_ascii_lowercase();
                if !p.is_empty() && !k.is_empty() {
                    source_map.entry((p, k)).or_insert_with(|| id.clone());
                }
            }
            problems_by_id.insert(
                id,
                WorkspaceProblemInfo {
                    title: meta.title,
                    difficulty: meta.difficulty,
                    tags: meta.tags,
                    sources: meta.sources,
                },
            );
        }
        Ok(Self {
            problems_by_id,
            source_map,
        })
    }

    /// Builds a [`DifficultyBook`] using `training/difficulty.toml` and this library snapshot.
    pub fn difficulty_book(&self, workspace: &Workspace) -> Result<DifficultyBook> {
        Ok(
            DifficultyBook::new(workspace.read_training_difficulties()?).with_library_entries(
                self.problems_by_id
                    .iter()
                    .map(|(id, m)| (id.as_str(), m.difficulty, m.sources.as_slice())),
            ),
        )
    }
}

fn manual_status_verdict(status: TrainingLogStatus) -> &'static str {
    match status {
        TrainingLogStatus::Ac => "AC",
        TrainingLogStatus::Attempted => "ATTEMPTED",
        TrainingLogStatus::Todo => "TODO",
        TrainingLogStatus::Clear => "CLEAR",
    }
}

pub(crate) fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_ascii_lowercase()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ManualTagMergeMode {
    Override,
    Union,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ManualEntryContext {
    pub(crate) canonical_key: (String, String),
    pub(crate) problem_id: Option<String>,
    pub(crate) display_platform: String,
    pub(crate) display_key: String,
    pub(crate) title: Option<String>,
    pub(crate) url: Option<String>,
    pub(crate) difficulty: Option<Difficulty>,
    pub(crate) tags: Vec<String>,
}

struct ResolvedManualProblem {
    canonical_key: (String, String),
    problem_id: Option<String>,
    display_platform: String,
    display_key: String,
    title: Option<String>,
    url: Option<String>,
    difficulty: Option<Difficulty>,
    tags: Vec<String>,
    contest_group: Option<(String, String, String)>,
    latest_status: TrainingLogStatus,
    latest_at: i64,
    /// When the problem was (re-)added: the first event after the latest `clear`.
    added_at: Option<i64>,
    effective_ac_at: Option<i64>,
    attempt_count: u64,
}

pub(crate) fn resolve_manual_entry_context(
    entry: &TrainingLogEntry,
    problems_by_id: &HashMap<String, WorkspaceProblemInfo>,
    source_map: &HashMap<(String, String), String>,
    oj_known_keys: &HashSet<(String, String)>,
    oj_url_to_key: &HashMap<String, (String, String)>,
    tag_mode: ManualTagMergeMode,
) -> Option<ManualEntryContext> {
    let entry_pid = entry
        .problem_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let entry_src = entry
        .source
        .as_ref()
        .filter(|s| !s.platform.trim().is_empty() && !s.id.trim().is_empty());

    let ws_prob: Option<(&String, &WorkspaceProblemInfo)> = entry_pid
        .and_then(|pid| problems_by_id.get_key_value(pid))
        .or_else(|| {
            entry_src.and_then(|src| {
                let key = (
                    src.platform.trim().to_ascii_lowercase(),
                    src.id.trim().to_ascii_lowercase(),
                );
                source_map
                    .get(&key)
                    .and_then(|pid| problems_by_id.get_key_value(pid))
            })
        });

    let linked_pid = ws_prob
        .map(|(id, _)| id.clone())
        .or_else(|| entry_pid.map(str::to_owned));

    // Determine external (platform, id) if linked to an external OJ problem.
    let external_pair: Option<(String, String, Option<String>)> = if let Some(src) = entry_src {
        Some((
            src.platform.trim().to_ascii_lowercase(),
            src.id.trim().to_string(),
            src.url.clone(),
        ))
    } else if let Some((_, meta)) = ws_prob {
        let best_src = meta
            .sources
            .iter()
            .find(|s| {
                !s.platform.trim().is_empty()
                    && !s.id.trim().is_empty()
                    && oj_known_keys.contains(&(
                        s.platform.trim().to_ascii_lowercase(),
                        s.id.trim().to_ascii_lowercase(),
                    ))
            })
            .or_else(|| {
                meta.sources
                    .iter()
                    .find(|s| !s.platform.trim().is_empty() && !s.id.trim().is_empty())
            });
        best_src.map(|s| {
            (
                s.platform.trim().to_ascii_lowercase(),
                s.id.trim().to_string(),
                s.url.clone(),
            )
        })
    } else if let Some(url) = entry.url.as_deref() {
        let norm = normalize_url(url);
        oj_url_to_key
            .get(&norm)
            .map(|(p, k)| (p.clone(), k.clone(), Some(url.trim().to_string())))
    } else {
        None
    };

    let title = entry
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| ws_prob.map(|(_, m)| m.title.clone()));

    let url = entry
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| external_pair.as_ref().and_then(|(_, _, u)| u.clone()));

    let difficulty = entry
        .difficulty
        .or_else(|| ws_prob.and_then(|(_, m)| m.difficulty));

    let tags = match tag_mode {
        ManualTagMergeMode::Override => {
            if !entry.tags.is_empty() {
                entry.tags.clone()
            } else if let Some((_, meta)) = ws_prob {
                meta.tags.clone()
            } else {
                Vec::new()
            }
        }
        ManualTagMergeMode::Union => {
            let mut tags = Vec::new();
            if let Some((_, meta)) = ws_prob {
                tags.extend(meta.tags.iter().cloned());
            }
            tags.extend(entry.tags.iter().cloned());
            tags
        }
    };

    let canonical_key = if let Some((ref p, ref k, _)) = external_pair {
        (p.clone(), k.to_ascii_lowercase())
    } else if let Some(ref pid) = linked_pid {
        (
            "local".to_string(),
            format!("id:{}", pid.to_ascii_lowercase()),
        )
    } else if let Some(ref u) = url {
        ("local".to_string(), format!("url:{}", normalize_url(u)))
    } else if let Some(ref t) = title {
        (
            "local".to_string(),
            format!("title:{}", t.trim().to_ascii_lowercase()),
        )
    } else {
        return None;
    };

    let display_platform = entry
        .platform
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .or_else(|| external_pair.as_ref().map(|(p, _, _)| p.clone()))
        .unwrap_or_else(|| "local".to_string());

    let display_key = external_pair
        .as_ref()
        .map(|(_, k, _)| k.clone())
        .or_else(|| linked_pid.clone())
        .or_else(|| title.clone())
        .or_else(|| url.clone())
        .unwrap_or_else(|| canonical_key.1.clone());

    Some(ManualEntryContext {
        canonical_key,
        problem_id: linked_pid,
        display_platform,
        display_key,
        title,
        url,
        difficulty,
        tags,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct RawLogIdentity {
    problem_id: Option<String>,
    source: Option<(String, String)>,
    url: Option<String>,
    title: Option<String>,
}

/// Compact pre-aggregated manual log rollup cached on [`Workspace`] keyed by `FileStamp`.
///
/// Parses each RFC 3339 timestamp and contest-group note once per file modification and
/// collapses repeated status updates sharing the exact same raw identity into one group.
struct CachedManualLogRollup {
    groups: Vec<RawLogGroup>,
}

struct RawLogGroup {
    representative: TrainingLogEntry,
    contest_group: Option<(String, String, String)>,
    latest_status: TrainingLogStatus,
    latest_at: i64,
    added_at: Option<i64>,
    effective_ac_at: Option<i64>,
    attempt_count: u64,
}

fn raw_log_identity(entry: &TrainingLogEntry) -> Option<RawLogIdentity> {
    let problem_id = entry
        .problem_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let source = entry
        .source
        .as_ref()
        .filter(|s| !s.platform.trim().is_empty() && !s.id.trim().is_empty())
        .map(|s| {
            (
                s.platform.trim().to_ascii_lowercase(),
                s.id.trim().to_ascii_lowercase(),
            )
        });
    let url = if problem_id.is_none() && source.is_none() {
        entry
            .url
            .as_deref()
            .map(normalize_url)
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    let title = if problem_id.is_none() && source.is_none() && url.is_none() {
        entry
            .title
            .as_deref()
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    if problem_id.is_none() && source.is_none() && url.is_none() && title.is_none() {
        return None;
    }
    Some(RawLogIdentity {
        problem_id,
        source,
        url,
        title,
    })
}

fn build_manual_log_rollup(logs: &[TrainingLogEntry]) -> CachedManualLogRollup {
    let mut index_by_id: HashMap<RawLogIdentity, usize> = HashMap::new();
    let mut groups: Vec<RawLogGroup> = Vec::new();

    for entry in logs {
        let Some(raw_id) = raw_log_identity(entry) else {
            continue;
        };
        let ts = parse_rfc3339_to_unix_secs(&entry.at).unwrap_or(0);
        let contest_group = entry.note.as_deref().and_then(parse_contest_group_note);
        let is_ac = entry.status == TrainingLogStatus::Ac;

        if let Some(&idx) = index_by_id.get(&raw_id) {
            let grp = &mut groups[idx];
            if entry
                .title
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty())
            {
                grp.representative.title = entry.title.clone();
            }
            if entry
                .url
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty())
            {
                grp.representative.url = entry.url.clone();
            }
            if entry.difficulty.is_some() {
                grp.representative.difficulty = entry.difficulty;
            }
            if !entry.tags.is_empty() {
                grp.representative.tags = entry.tags.clone();
            }
            if grp
                .representative
                .platform
                .as_deref()
                .map(str::trim)
                .is_none_or(|p| p.is_empty() || p.eq_ignore_ascii_case("local"))
                && entry
                    .platform
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|p| !p.is_empty() && !p.eq_ignore_ascii_case("local"))
            {
                grp.representative.platform = entry.platform.clone();
            }
            if contest_group.is_some() {
                grp.contest_group = contest_group;
            }
            grp.latest_status = entry.status;
            grp.latest_at = ts;
            if entry.status == TrainingLogStatus::Clear {
                grp.effective_ac_at = None;
                grp.added_at = None;
                grp.contest_group = None;
            } else {
                grp.added_at.get_or_insert(ts);
                grp.attempt_count += 1;
                grp.effective_ac_at = is_ac.then_some(ts);
            }
        } else {
            let idx = groups.len();
            index_by_id.insert(raw_id, idx);
            let mut grp = RawLogGroup {
                representative: entry.clone(),
                contest_group: if entry.status == TrainingLogStatus::Clear {
                    None
                } else {
                    contest_group
                },
                latest_status: entry.status,
                latest_at: ts,
                added_at: None,
                effective_ac_at: None,
                attempt_count: 0,
            };
            if entry.status != TrainingLogStatus::Clear {
                grp.added_at = Some(ts);
                grp.attempt_count = 1;
                grp.effective_ac_at = is_ac.then_some(ts);
            }
            groups.push(grp);
        }
    }

    CachedManualLogRollup { groups }
}

fn resolve_manual_log_problems_cached(
    workspace: Option<&Workspace>,
    logs: &[TrainingLogEntry],
    problems_by_id: &HashMap<String, WorkspaceProblemInfo>,
    source_map: &HashMap<(String, String), String>,
    oj_known_keys: &HashSet<(String, String)>,
    oj_url_to_key: &HashMap<String, (String, String)>,
) -> HashMap<(String, String), ResolvedManualProblem> {
    let Some(ws) = workspace else {
        return resolve_manual_log_problems(
            logs,
            problems_by_id,
            source_map,
            oj_known_keys,
            oj_url_to_key,
        );
    };
    let Ok(rollup) = ws.cached_training_log_rollup(build_manual_log_rollup) else {
        return resolve_manual_log_problems(
            logs,
            problems_by_id,
            source_map,
            oj_known_keys,
            oj_url_to_key,
        );
    };

    let mut map: HashMap<(String, String), ResolvedManualProblem> =
        HashMap::with_capacity(rollup.groups.len());
    for grp in &rollup.groups {
        let Some(ctx) = resolve_manual_entry_context(
            &grp.representative,
            problems_by_id,
            source_map,
            oj_known_keys,
            oj_url_to_key,
            ManualTagMergeMode::Override,
        ) else {
            continue;
        };
        if map.contains_key(&ctx.canonical_key) {
            // Two distinct raw identities mapped to the same canonical key (e.g. a `problem_id`
            // log and a `source` log for the same library problem). Fall back to exact replay
            // so chronological `Clear` / field-override interleaving is 100% preserved.
            return resolve_manual_log_problems(
                logs,
                problems_by_id,
                source_map,
                oj_known_keys,
                oj_url_to_key,
            );
        }
        map.insert(
            ctx.canonical_key.clone(),
            ResolvedManualProblem {
                canonical_key: ctx.canonical_key,
                problem_id: ctx.problem_id,
                display_platform: ctx.display_platform,
                display_key: ctx.display_key,
                title: ctx.title,
                url: ctx.url,
                difficulty: ctx.difficulty,
                tags: ctx.tags,
                contest_group: grp.contest_group.clone(),
                latest_status: grp.latest_status,
                latest_at: grp.latest_at,
                added_at: grp.added_at,
                effective_ac_at: grp.effective_ac_at,
                attempt_count: grp.attempt_count,
            },
        );
    }
    map
}

fn apply_resolved_manual_entry(
    map: &mut HashMap<(String, String), ResolvedManualProblem>,
    ctx: ManualEntryContext,
    status: TrainingLogStatus,
    ts: i64,
    contest_group: Option<(String, String, String)>,
) {
    let is_ac = status == TrainingLogStatus::Ac;
    let rec = map
        .entry(ctx.canonical_key.clone())
        .or_insert_with(|| ResolvedManualProblem {
            canonical_key: ctx.canonical_key,
            problem_id: ctx.problem_id.clone(),
            display_platform: ctx.display_platform.clone(),
            display_key: ctx.display_key.clone(),
            title: ctx.title.clone(),
            url: ctx.url.clone(),
            difficulty: ctx.difficulty,
            tags: ctx.tags.clone(),
            contest_group: contest_group.clone(),
            latest_status: status,
            latest_at: ts,
            added_at: None,
            effective_ac_at: None,
            attempt_count: 0,
        });

    if rec.problem_id.is_none() && ctx.problem_id.is_some() {
        rec.problem_id = ctx.problem_id;
    }
    if ctx.title.is_some() {
        rec.title = ctx.title;
    }
    if ctx.url.is_some() {
        rec.url = ctx.url;
    }
    if ctx.difficulty.is_some() {
        rec.difficulty = ctx.difficulty;
    }
    if !ctx.tags.is_empty() {
        rec.tags = ctx.tags;
    }
    if contest_group.is_some() {
        rec.contest_group = contest_group;
    }
    if rec.display_platform == "local" && ctx.display_platform != "local" {
        rec.display_platform = ctx.display_platform;
    }

    rec.latest_status = status;
    rec.latest_at = ts;

    if status == TrainingLogStatus::Clear {
        rec.effective_ac_at = None;
        rec.added_at = None;
        rec.contest_group = None;
    } else {
        rec.added_at.get_or_insert(ts);
        rec.attempt_count += 1;
        if is_ac {
            rec.effective_ac_at = Some(ts);
        } else {
            rec.effective_ac_at = None;
        }
    }
}

fn resolve_manual_log_problems(
    logs: &[TrainingLogEntry],
    problems_by_id: &HashMap<String, WorkspaceProblemInfo>,
    source_map: &HashMap<(String, String), String>,
    oj_known_keys: &HashSet<(String, String)>,
    oj_url_to_key: &HashMap<String, (String, String)>,
) -> HashMap<(String, String), ResolvedManualProblem> {
    let mut map: HashMap<(String, String), ResolvedManualProblem> = HashMap::new();

    for entry in logs {
        let Some(ctx) = resolve_manual_entry_context(
            entry,
            problems_by_id,
            source_map,
            oj_known_keys,
            oj_url_to_key,
            ManualTagMergeMode::Override,
        ) else {
            continue;
        };
        let ts = parse_rfc3339_to_unix_secs(&entry.at).unwrap_or(0);
        let contest_group = entry.note.as_deref().and_then(parse_contest_group_note);
        apply_resolved_manual_entry(&mut map, ctx, entry.status, ts, contest_group);
    }

    map
}

fn lookup_library_problem_id(
    source_map: &HashMap<(String, String), String>,
    platform: &str,
    problem_key: &str,
) -> Option<String> {
    let p = platform.trim().to_ascii_lowercase();
    let k = problem_key.trim().to_ascii_lowercase();
    source_map.get(&(p, k)).cloned()
}

#[derive(Default)]
struct WorkspaceTrainingInfo {
    source_map: HashMap<(String, String), String>,
    problems_by_id: HashMap<String, WorkspaceProblemInfo>,
    logs: Arc<Vec<TrainingLogEntry>>,
    board_bindings: HashMap<(String, String), (String, String)>,
    backlog: Vec<WorkspaceBacklogItem>,
    todo_count: u64,
    attempted_count: u64,
}

fn collect_workspace_training_info(
    db: &SyncDb,
    workspace: &Workspace,
    index: Option<&WorkspaceIndex>,
) -> Result<WorkspaceTrainingInfo> {
    let maps = WorkspaceProblemMaps::load(workspace, index)?;
    let lookup_items: Vec<(&str, &[ProblemSource])> = maps
        .problems_by_id
        .iter()
        .map(|(id, meta)| (id.as_str(), meta.sources.as_slice()))
        .collect();
    let synced_map = db.get_problems_sync_statuses(&lookup_items)?;
    let logs = workspace.read_training_logs_arc()?;
    let bindings = workspace.read_training_bindings()?;
    let mut board_bindings = HashMap::new();
    for (contest_id, cb) in &bindings.contests {
        for (label, bound) in &cb.problems {
            if let Some(src) = bound.source() {
                let board_key = (
                    BOARD_PLATFORM.to_owned(),
                    format!("{}/{}", contest_id.trim(), label.trim()).to_ascii_lowercase(),
                );
                let oj_key = (
                    src.platform.trim().to_ascii_lowercase(),
                    src.id.trim().to_ascii_lowercase(),
                );
                board_bindings.insert(board_key, oj_key);
            }
        }
    }
    let derived = Workspace::derive_problem_training_statuses(
        &logs,
        maps.problems_by_id.iter().map(|(id, meta)| {
            (
                id.as_str(),
                meta.sources.as_slice(),
                synced_map.get(id).copied().unwrap_or_default(),
            )
        }),
    );

    let mut backlog = Vec::new();
    let mut todo_count = 0u64;
    let mut attempted_count = 0u64;

    for (id, meta) in &maps.problems_by_id {
        let status = derived.get(id).copied().unwrap_or_default();
        match status {
            TrainingStatus::Todo => {
                todo_count += 1;
                backlog.push(WorkspaceBacklogItem {
                    problem_id: id.clone(),
                    title: meta.title.clone(),
                    status,
                    difficulty: meta.difficulty,
                    tags: meta.tags.clone(),
                    sources: meta.sources.clone(),
                });
            }
            TrainingStatus::Attempted => {
                attempted_count += 1;
                backlog.push(WorkspaceBacklogItem {
                    problem_id: id.clone(),
                    title: meta.title.clone(),
                    status,
                    difficulty: meta.difficulty,
                    tags: meta.tags.clone(),
                    sources: meta.sources.clone(),
                });
            }
            TrainingStatus::None | TrainingStatus::Ac => {}
        }
    }

    backlog.sort_by(|a, b| {
        let rank = |s: TrainingStatus| match s {
            TrainingStatus::Attempted => 0u8,
            TrainingStatus::Todo => 1u8,
            _ => 2u8,
        };
        rank(a.status)
            .cmp(&rank(b.status))
            .then_with(|| a.problem_id.cmp(&b.problem_id))
    });

    Ok(WorkspaceTrainingInfo {
        source_map: maps.source_map,
        problems_by_id: maps.problems_by_id,
        logs,
        board_bindings,
        backlog,
        todo_count,
        attempted_count,
    })
}

fn compute_streaks(ac_days: &BTreeSet<i64>, today_day: i64) -> (u64, u64) {
    if ac_days.is_empty() {
        return (0, 0);
    }

    // Current streak: consecutive days ending at today_day or today_day - 1.
    let mut current = 0u64;
    let start_day = if ac_days.contains(&today_day) {
        Some(today_day)
    } else if ac_days.contains(&(today_day - 1)) {
        Some(today_day - 1)
    } else {
        None
    };
    if let Some(mut cursor) = start_day {
        while ac_days.contains(&cursor) {
            current += 1;
            cursor -= 1;
        }
    }

    // Longest streak across all history.
    let mut longest = 0u64;
    let mut run = 0u64;
    let mut prev: Option<i64> = None;
    for &day in ac_days {
        if prev == Some(day - 1) {
            run += 1;
        } else {
            run = 1;
        }
        if run > longest {
            longest = run;
        }
        prev = Some(day);
    }

    (current, longest)
}

fn enrich_submission_row_difficulty(
    row: &mut SubmissionViewRow,
    resolver: &DifficultyResolver,
    book: &DifficultyBook,
) {
    row.display_key = platform_problem_key(&row.platform, &row.problem_key);
    if let Some(ref title) = row.problem_title {
        let cleaned =
            xcpc_domain::strip_problem_id_prefix(title, &row.problem_key, Some(&row.platform));
        row.problem_title = (!cleaned.is_empty()).then_some(cleaned);
    }
    if let Some(d) = book.get(&row.platform, &row.problem_key) {
        row.difficulty = Some(d);
    }
    if let Some(display) = resolver.resolve_display(&row.platform, row.raw_rating) {
        row.difficulty_label = Some(display.label);
        row.difficulty_label_en = display.label_en;
        row.difficulty_color = Some(display.color);
    }
}

/// Short platform abbreviation shown before problem keys (delegates to Core's platform display table).
pub(crate) fn platform_abbrev(platform: &str) -> String {
    xcpc_domain::platform_short_name(platform, false)
}

/// `CF 165D`, `洛谷 P1000`, `AtCoder ABC300 A`; local or platform-less keys stay as they are.
pub(crate) fn platform_problem_key(platform: &str, problem_key: &str) -> String {
    xcpc_domain::format_platform_problem_key(platform, problem_key)
}

/// Converts days since 1970-01-01 to proleptic Gregorian `(year, month, day)`.
pub(crate) fn days_to_ymd(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year as i32, m as u32, d as u32)
}

/// Converts proleptic Gregorian `(year, month, day)` to days since 1970-01-01.
pub(crate) fn ymd_to_days(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

pub(crate) fn ymd_to_unix_secs(year: i32, month: u32, day: u32) -> i64 {
    ymd_to_days(year, month, day) * SECS_PER_DAY
}

/// Parses an RFC 3339 timestamp (e.g. `2026-11-24T12:34:56Z`, `2026-11-24T20:34:56+08:00`,
/// with optional fractional seconds) or `YYYY-MM-DD` date into Unix seconds (UTC).
pub fn parse_rfc3339_to_unix_secs(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i32 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }

    let base_day_secs = ymd_to_unix_secs(year, month, day);
    if s.len() == 10 {
        return Some(base_day_secs);
    }

    if !matches!(bytes[10], b'T' | b't' | b' ') || s.len() < 19 {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let hour: i64 = s[11..13].parse().ok()?;
    let minute: i64 = s[14..16].parse().ok()?;
    let second: i64 = s[17..19].parse().ok()?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) || !(0..=60).contains(&second) {
        return None;
    }

    let mut rest = &s[19..];
    if let Some(after_dot) = rest.strip_prefix('.') {
        let digits = after_dot.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        rest = &after_dot[digits..];
    }

    let offset_secs: i64 = if rest.eq_ignore_ascii_case("Z") {
        0
    } else if rest.len() == 6 && (rest.starts_with('+') || rest.starts_with('-')) {
        let rb = rest.as_bytes();
        if rb[3] != b':' {
            return None;
        }
        let sign = if rb[0] == b'-' { -1 } else { 1 };
        let oh: i64 = rest[1..3].parse().ok()?;
        let om: i64 = rest[4..6].parse().ok()?;
        if !(0..=23).contains(&oh) || !(0..=59).contains(&om) {
            return None;
        }
        sign * (oh * 3600 + om * 60)
    } else {
        return None;
    };

    Some(base_day_secs + hour * 3600 + minute * 60 + second - offset_secs)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
            if leap { 29 } else { 28 }
        }
        _ => 0,
    }
}

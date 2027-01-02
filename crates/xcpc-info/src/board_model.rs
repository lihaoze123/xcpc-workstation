use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{InfoError, Result};

pub const DEFAULT_BOARD_DURATION_SECONDS: u64 = 18_000;
pub const DEFAULT_BOARD_FROZEN_SECONDS: u64 = 3_600;
pub const DEFAULT_BOARD_PENALTY_MINUTES: u64 = 20;

fn default_duration_seconds() -> u64 {
    DEFAULT_BOARD_DURATION_SECONDS
}

fn default_frozen_seconds() -> u64 {
    DEFAULT_BOARD_FROZEN_SECONDS
}

fn default_penalty_minutes() -> u64 {
    DEFAULT_BOARD_PENALTY_MINUTES
}

/// Medal allocation rule for a contest (either fixed counts or ratios of ranked teams).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum BoardMedalConfig {
    /// Fixed number of gold / silver / bronze medals.
    Count {
        gold: usize,
        silver: usize,
        bronze: usize,
    },
    /// Ratios of eligible ranked teams (e.g., 0.1, 0.2, 0.3).
    Ratio { gold: f64, silver: f64, bronze: f64 },
}

impl BoardMedalConfig {
    /// Resolve concrete `(gold, silver, bronze)` counts for `total_ranked` teams.
    pub fn resolve_counts(&self, total_ranked: usize) -> (usize, usize, usize) {
        match *self {
            Self::Count {
                gold,
                silver,
                bronze,
            } => (gold, silver, bronze),
            Self::Ratio {
                gold,
                silver,
                bronze,
            } => {
                let g = ((total_ranked as f64) * gold.max(0.0)).round() as usize;
                let s = ((total_ranked as f64) * silver.max(0.0)).round() as usize;
                let b = ((total_ranked as f64) * bronze.max(0.0)).round() as usize;
                (g, s, b)
            }
        }
    }
}

/// Unified contest metadata across RankLand (`.srk.json`), XCPCIO, CLICS, and `info_source` plugins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardContestMeta {
    pub id: String,
    pub source_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// Browse path chosen by the source (at most two levels, e.g. `["ICPC", "ICPC 2026 (51st)"]`).
    /// Empty: the UI files the contest under 「其他 › 开赛年份」.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group: Vec<String>,
    /// Short name inside its group (e.g. 「西安站」); absent: the full title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_title: Option<String>,
    /// Position in the source's own index (sections keep the source's order).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_order: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_time: Option<i64>,
    #[serde(default = "default_duration_seconds")]
    pub duration_seconds: u64,
    #[serde(default = "default_frozen_seconds")]
    pub frozen_seconds: u64,
    #[serde(default)]
    pub problem_count: usize,
    #[serde(default)]
    pub problem_labels: Vec<String>,
    #[serde(default = "default_penalty_minutes")]
    pub penalty_minutes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medals: Option<BoardMedalConfig>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub groups: BTreeMap<String, String>,
    /// Optional remote URL or relative path for lazy downloading full contest `teams + runs`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
    /// Preserved unknown/extension fields from upstream formats (e.g. SRK v0.3.14).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl BoardContestMeta {
    /// Ensure `problem_labels` and `problem_count` are consistent, filling `"A"`, `"B"`, ... if absent.
    pub fn ensure_problem_labels(&mut self) {
        if self.problem_labels.is_empty() && self.problem_count > 0 {
            self.problem_labels = (0..self.problem_count).map(default_problem_label).collect();
        } else if self.problem_count == 0 && !self.problem_labels.is_empty() {
            self.problem_count = self.problem_labels.len();
        } else if self.problem_labels.len() < self.problem_count {
            for idx in self.problem_labels.len()..self.problem_count {
                self.problem_labels.push(default_problem_label(idx));
            }
        }
    }

    /// Resolve a problem label (e.g. `"A"`, `"B"`, `"0"`) to a 0-based problem index.
    pub fn resolve_problem_index(&self, label: &str) -> Option<usize> {
        let trimmed = label.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(pos) = self
            .problem_labels
            .iter()
            .position(|l| l.eq_ignore_ascii_case(trimmed))
        {
            return Some(pos);
        }
        if let Ok(idx) = trimmed.parse::<usize>()
            && idx < self.problem_count.max(self.problem_labels.len())
        {
            return Some(idx);
        }
        None
    }
}

/// Generate default problem label (`"A"`..`"Z"`, then `"AA"`, `"AB"`, ...).
pub fn default_problem_label(index: usize) -> String {
    if index < 26 {
        ((b'A' + index as u8) as char).to_string()
    } else {
        let first = (b'A' + ((index / 26) - 1) as u8) as char;
        let second = (b'A' + (index % 26) as u8) as char;
        format!("{first}{second}")
    }
}

/// Lightweight indexed contest summary returned by DB queries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardContestSummary {
    pub id: String,
    pub source_id: String,
    pub title: String,
    pub year: Option<i32>,
    pub start_time: Option<i64>,
    pub duration_seconds: u64,
    pub frozen_seconds: u64,
    pub problem_count: usize,
    pub meta: BoardContestMeta,
    pub data_cached_at: Option<i64>,
    pub is_cached: bool,
    /// Per-problem on-site solve counts persisted when board data is cached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solved_counts: Option<Vec<usize>>,
}

/// Query parameters for listing indexed board contests.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BoardContestQuery {
    pub source_id: Option<String>,
    pub query: Option<String>,
    pub year: Option<i32>,
    /// Top-level group (e.g. `ICPC`), case-insensitive.
    pub group: Option<String>,
    pub cached_only: bool,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

/// Unified team record inside a contest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardTeam {
    pub team_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
}

/// Normalized submission verdict across all board protocols and VP manual/OJ runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum BoardRunStatus {
    #[serde(
        alias = "ac",
        alias = "Ac",
        alias = "Accepted",
        alias = "ACCEPTED",
        alias = "CORRECT",
        alias = "OK",
        alias = "FB"
    )]
    Ac,
    #[serde(
        alias = "wa",
        alias = "Wa",
        alias = "WrongAnswer",
        alias = "WRONG_ANSWER"
    )]
    Wa,
    #[serde(
        alias = "tle",
        alias = "Tle",
        alias = "TimeLimitExceeded",
        alias = "TIME_LIMIT_EXCEEDED"
    )]
    Tle,
    #[serde(
        alias = "mle",
        alias = "Mle",
        alias = "MemoryLimitExceeded",
        alias = "MEMORY_LIMIT_EXCEEDED"
    )]
    Mle,
    #[serde(
        alias = "re",
        alias = "Re",
        alias = "RuntimeError",
        alias = "RUNTIME_ERROR",
        alias = "RTE"
    )]
    Re,
    #[serde(
        alias = "ce",
        alias = "Ce",
        alias = "CompilationError",
        alias = "COMPILATION_ERROR",
        alias = "COMPILE_ERROR",
        alias = "je",
        alias = "Je",
        alias = "JE",
        alias = "se",
        alias = "Se",
        alias = "SE",
        alias = "JUDGE_ERROR",
        alias = "SYSTEM_ERROR"
    )]
    Ce,
    #[serde(
        alias = "pending",
        alias = "Pending",
        alias = "FROZEN",
        alias = "RUNNING",
        alias = "JUDGING",
        alias = "?",
        alias = "UNDEFINED"
    )]
    Pending,
    #[serde(
        alias = "rejected",
        alias = "Rejected",
        alias = "RJ",
        alias = "WRONG",
        alias = "INCORRECT",
        alias = "PE",
        alias = "OLE",
        alias = "PRESENTATION_ERROR",
        alias = "OUTPUT_LIMIT_EXCEEDED"
    )]
    Rejected,
}

impl BoardRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ac => "AC",
            Self::Wa => "WA",
            Self::Tle => "TLE",
            Self::Mle => "MLE",
            Self::Re => "RE",
            Self::Ce => "CE",
            Self::Pending => "PENDING",
            Self::Rejected => "REJECTED",
        }
    }

    pub fn is_accepted(self) -> bool {
        matches!(self, Self::Ac)
    }

    pub fn is_pending(self) -> bool {
        matches!(self, Self::Pending)
    }

    pub fn is_compilation_error(self) -> bool {
        matches!(self, Self::Ce)
    }

    /// Whether this verdict adds a wrong-attempt penalty before the first AC.
    pub fn counts_as_penalty(self) -> bool {
        matches!(
            self,
            Self::Wa | Self::Tle | Self::Mle | Self::Re | Self::Rejected
        )
    }

    /// Lenient parser folding multi-protocol status aliases into `BoardRunStatus`.
    pub fn parse_lenient(raw: &str) -> Self {
        let norm = raw.trim().to_ascii_uppercase().replace(['-', ' '], "_");
        match norm.as_str() {
            "AC" | "ACCEPTED" | "CORRECT" | "OK" | "FB" | "FIRST_BLOOD" => Self::Ac,
            "WA" | "WRONG_ANSWER" | "WRONGANSWER" => Self::Wa,
            "TLE" | "TIME_LIMIT_EXCEEDED" | "TIMELIMITEXCEEDED" | "TIMELIMIT" => Self::Tle,
            "MLE" | "MEMORY_LIMIT_EXCEEDED" | "MEMORYLIMITEXCEEDED" | "MEMORYLIMIT" => Self::Mle,
            "RE" | "RTE" | "RUNTIME_ERROR" | "RUNTIMEERROR" | "RUN_ERROR" => Self::Re,
            "CE" | "COMPILE_ERROR" | "COMPILATION_ERROR" | "COMPILATIONERROR" | "JE" | "SE"
            | "JUDGE_ERROR" | "JUDGEERROR" | "JUDGING_ERROR" | "SYSTEM_ERROR" | "SYSTEMERROR" => {
                Self::Ce
            }
            "PENDING" | "FROZEN" | "RUNNING" | "JUDGING" | "QUEUED" | "WAIT" | "WAITING"
            | "UNDEFINED" | "?" | "UNKNOWN" => Self::Pending,
            _ => Self::Rejected,
        }
    }
}

impl fmt::Display for BoardRunStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BoardRunStatus {
    type Err = InfoError;

    fn from_str(s: &str) -> Result<Self> {
        let norm = s.trim().to_ascii_uppercase().replace(['-', ' '], "_");
        match norm.as_str() {
            "AC" | "ACCEPTED" | "CORRECT" | "OK" | "FB" => Ok(Self::Ac),
            "WA" | "WRONG_ANSWER" => Ok(Self::Wa),
            "TLE" | "TIME_LIMIT_EXCEEDED" => Ok(Self::Tle),
            "MLE" | "MEMORY_LIMIT_EXCEEDED" => Ok(Self::Mle),
            "RE" | "RTE" | "RUNTIME_ERROR" => Ok(Self::Re),
            "CE" | "COMPILE_ERROR" | "COMPILATION_ERROR" | "JE" | "SE" | "JUDGE_ERROR"
            | "SYSTEM_ERROR" => Ok(Self::Ce),
            "PENDING" | "FROZEN" | "RUNNING" | "JUDGING" | "?" => Ok(Self::Pending),
            "REJECTED" | "RJ" | "WRONG" | "INCORRECT" | "PE" | "OLE" => Ok(Self::Rejected),
            other => Err(InfoError::Validation(format!(
                "unknown run status: '{other}'"
            ))),
        }
    }
}

/// Normalized submission run inside a contest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardRun {
    pub run_id: String,
    pub team_id: String,
    pub problem_index: usize,
    pub timestamp_seconds: u64,
    pub status: BoardRunStatus,
}

/// Full cached contest payload (`meta + teams + runs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardContestData {
    pub meta: BoardContestMeta,
    pub teams: Vec<BoardTeam>,
    pub runs: Vec<BoardRun>,
}

/// Scoring / ranking ruleset variant for standings recomputation and VP playback.
///
/// - `Original`: Follow the contest's own `meta.penalty_minutes` (default 20), per-problem
///   minute truncation (`ac_seconds / 60 + penalty_minutes * wrong_before_ac`), CE excluded
///   from penalty, tie-broken by `(solved DESC, penalty_minutes ASC, last_ac_seconds ASC)`.
/// - `Icpc`: Standard ICPC / traditional CCPC rules — fixed 20-minute wrong-attempt penalty,
///   per-problem minute truncation, CE excluded from penalty.
/// - `Ccpc2026`: CCPC 2026 ruleset variant (matching `vp.xcpc.link` / `ccpc-neo-vp-worker`) —
///   fixed 20-minute (1200s) wrong-attempt penalty with **second-precision** total penalty
///   accumulation (`sum(ac_seconds + 1200 * wrong_before_ac)`), displayed in whole minutes
///   (`total_penalty_seconds / 60`) and tie-broken at exact second granularity before falling
///   back to `last_ac_seconds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardRuleSet {
    #[default]
    Original,
    Icpc,
    Ccpc2026,
}

impl BoardRuleSet {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Icpc => "icpc",
            Self::Ccpc2026 => "ccpc2026",
        }
    }
}

impl fmt::Display for BoardRuleSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BoardRuleSet {
    type Err = InfoError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "original" => Ok(Self::Original),
            "icpc" | "traditional" => Ok(Self::Icpc),
            "ccpc2026" | "ccpc_2026" | "ccpc-2026" => Ok(Self::Ccpc2026),
            other => Err(InfoError::Validation(format!(
                "unknown board rule set: '{other}'"
            ))),
        }
    }
}

/// Medal tier awarded to a team.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardMedal {
    Gold,
    Silver,
    Bronze,
    Honorable,
}

impl BoardMedal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gold => "gold",
            Self::Silver => "silver",
            Self::Bronze => "bronze",
            Self::Honorable => "honorable",
        }
    }
}

impl fmt::Display for BoardMedal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BoardMedal {
    type Err = InfoError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gold" => Ok(Self::Gold),
            "silver" => Ok(Self::Silver),
            "bronze" => Ok(Self::Bronze),
            "honorable" | "iron" => Ok(Self::Honorable),
            other => Err(InfoError::Validation(format!("unknown medal: '{other}'"))),
        }
    }
}

/// Display status of a single problem cell on the scoreboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardProblemCellStatus {
    Untried,
    Accepted,
    FirstBlood,
    Attempted,
    Frozen,
}

/// Per-team, per-problem cell in computed standings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardProblemCell {
    pub problem_index: usize,
    pub status: BoardProblemCellStatus,
    pub attempts: u32,
    pub pending_attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ac_time_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ac_time_minutes: Option<u64>,
    pub is_first_blood: bool,
}

/// Single team row in computed standings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardRow {
    /// Overall competition rank (`R#`) among all teams in the active filter.
    pub rank: Option<usize>,
    /// Official competition rank (`#`), excluding unofficial/star teams (`None` renders as `*`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub official_rank: Option<usize>,
    /// School rank (`S#`) among official teams (`None` for unofficial teams or non-top teams of the same school).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub school_rank: Option<usize>,
    #[serde(default)]
    pub is_unofficial: bool,
    pub team_id: String,
    pub team_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    pub is_virtual: bool,
    pub solved: u32,
    pub penalty_minutes: u64,
    pub last_ac_seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medal: Option<BoardMedal>,
    pub cells: Vec<BoardProblemCell>,
}

/// Per-problem aggregate statistics across the contest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardProblemStat {
    pub problem_index: usize,
    pub label: String,
    pub solved_count: usize,
    pub attempted_teams: usize,
    pub total_submissions: usize,
    pub solve_rate: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_blood_team_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_blood_time_seconds: Option<u64>,
}

/// Cutoff threshold for a single medal tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardMedalLine {
    pub medal: BoardMedal,
    pub cutoff_rank: usize,
    pub solved: u32,
    pub penalty_minutes: u64,
}

/// Gold / Silver / Bronze cutoff lines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardMedalLines {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gold: Option<BoardMedalLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silver: Option<BoardMedalLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bronze: Option<BoardMedalLine>,
}

/// Distance from the virtual team's current standing to the next higher medal line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualMedalDelta {
    pub target_medal: BoardMedal,
    pub solved_gap: i32,
    pub penalty_gap_minutes: i64,
}

/// Chronological submission event for a single team's timeline drawer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamTimelineEntry {
    pub run_id: String,
    pub problem_index: usize,
    pub problem_label: String,
    pub timestamp_seconds: u64,
    pub status: BoardRunStatus,
    pub is_first_blood: bool,
}

/// Recommended upsolve problem ordered by real contest solve rate descending.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpsolveRecommendation {
    pub problem_index: usize,
    pub problem_label: String,
    pub solved_count: usize,
    pub solve_rate: f64,
    pub virtual_attempts: u32,
}

/// Complete recomputed standings snapshot returned by `compute_standings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardStandings {
    pub contest_id: String,
    pub title: String,
    pub cutoff_seconds: u64,
    pub duration_seconds: u64,
    #[serde(default)]
    pub frozen_seconds: u64,
    pub is_frozen: bool,
    pub rule_set: BoardRuleSet,
    pub total_teams: usize,
    #[serde(default)]
    pub official_teams: usize,
    #[serde(default)]
    pub unofficial_teams: usize,
    #[serde(default)]
    pub organization_count: usize,
    pub rows: Vec<BoardRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virtual_row: Option<BoardRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virtual_next_medal: Option<VirtualMedalDelta>,
    pub problem_stats: Vec<BoardProblemStat>,
    pub medal_lines: BoardMedalLines,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub upsolve_recommendations: Vec<UpsolveRecommendation>,
}

/// Persisted local Virtual Participation (VP) session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VpSession {
    pub id: String,
    pub contest_id: String,
    pub contest_title: String,
    pub team_name: String,
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    pub elapsed_seconds: u64,
    pub apply_freeze: bool,
    pub rule_set: BoardRuleSet,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_rank: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_medal: Option<BoardMedal>,
    pub solved_count: u32,
    pub penalty_minutes: u64,
}

/// Single submission recorded for a VP virtual team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VpRun {
    pub id: String,
    pub session_id: String,
    pub problem_index: usize,
    pub timestamp_seconds: u64,
    pub status: BoardRunStatus,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_run_id: Option<String>,
}

/// Summary returned when finishing a VP session (unfrozen standings + upsolve list).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VpFinishSummary {
    pub session: VpSession,
    pub standings: BoardStandings,
    pub upsolve_recommendations: Vec<UpsolveRecommendation>,
}

// ── Board Directory: Warmup Pairing & Multi-Source Taxonomy Grouping ─────────

/// Types shown first in this fixed order; remaining types keep merged source order,
/// and the fallback type (`BOARD_FALLBACK_TYPE_OTHER`) always appears last.
pub const BOARD_TYPE_ORDER: &[&str] = &["ICPC", "CCPC", "省赛", "校赛"];

/// Locale-neutral fallback type key for contests without a source-supplied `meta.group`.
/// Frontend layers map this key to a localized display label (e.g. `"其他"` / `"Other"`).
pub const BOARD_FALLBACK_TYPE_OTHER: &str = "__other__";

/// Locale-neutral fallback section key for undated fallback contests (`year: None`).
/// Frontend layers map this key to a localized display label (e.g. `"未注明年份"` / `"Undated"`).
pub const BOARD_FALLBACK_SECTION_UNDATED: &str = "__undated__";

/// One row of the contest directory: a formal contest and its paired warmup, if any.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardListEntry {
    pub contest: BoardContestSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warmup: Option<BoardContestSummary>,
}

/// Resolved taxonomy path for a contest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardGroupPath {
    pub board_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    pub fallback: bool,
}

/// One section under a board type tab (e.g. a season, province, or year).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardSection {
    pub key: String,
    pub board_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub entries: Vec<BoardListEntry>,
}

/// Top-level browse tab in the contest directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardTypeTab {
    pub key: String,
    pub sections: Vec<BoardSection>,
    pub count: usize,
}

fn strip_trailing_dash_separator(s: &str) -> &str {
    let trimmed = s.trim_end();
    for sep in ['-', '–', '—'] {
        if let Some(rest) = trimmed.strip_suffix(sep) {
            return rest.trim_end();
        }
    }
    trimmed
}

fn strip_warmup_key(id: &str) -> Option<&str> {
    let lower = id.to_ascii_lowercase();
    for suffix in ["-warm-up", "_warm-up", "-warmup", "_warmup"] {
        if lower.ends_with(suffix) {
            return Some(&id[..id.len() - suffix.len()]);
        }
    }
    None
}

fn strip_warmup_suffix(title: &str) -> Option<&str> {
    let trimmed = title.trim();
    if let Some(rest) = trimmed.strip_suffix("热身赛") {
        return Some(strip_trailing_dash_separator(rest));
    }
    let lower = trimmed.to_ascii_lowercase();
    for suffix in ["warm-up", "warmup"] {
        if lower.ends_with(suffix) {
            let rest = &trimmed[..trimmed.len() - suffix.len()];
            return Some(strip_trailing_dash_separator(rest));
        }
    }
    None
}

fn strip_formal_suffix(title: &str) -> &str {
    let trimmed = title.trim();
    if let Some(rest) = trimmed.strip_suffix("正式赛") {
        return strip_trailing_dash_separator(rest);
    }
    trimmed
}

/// True when a contest is a warmup (`…-warmup` / `…_warmup` key or a title ending in
/// `热身赛` / `warmup` / `warm-up`).
pub fn is_warmup_contest(id: &str, title: &str) -> bool {
    strip_warmup_key(id).is_some() || strip_warmup_suffix(title).is_some()
}

/// Strips trailing warmup and formal contest suffixes from a contest title.
pub fn warmup_base_title(title: &str) -> String {
    let after_warmup = strip_warmup_suffix(title).unwrap_or(title);
    strip_formal_suffix(after_warmup).trim().to_owned()
}

/// Folds each warmup under its formal contest: same source, and the same id without the
/// `-warmup` suffix or the same base title without `热身赛` / `正式赛`. Standalone warmups
/// without a matching formal contest remain as rows of their own.
pub fn pair_board_warmups(contests: Vec<BoardContestSummary>) -> Vec<BoardListEntry> {
    use std::collections::{HashMap, HashSet};

    let mut formal_by_id: HashMap<String, usize> = HashMap::new();
    let mut formal_by_title: HashMap<(String, String), usize> = HashMap::new();
    let is_warmup: Vec<bool> = contests
        .iter()
        .map(|c| is_warmup_contest(&c.id, &c.title))
        .collect();

    for (idx, c) in contests.iter().enumerate() {
        if is_warmup[idx] {
            continue;
        }
        formal_by_id.insert(c.id.clone(), idx);
        formal_by_title.insert((c.source_id.clone(), warmup_base_title(&c.title)), idx);
    }

    let mut warmup_of: HashMap<usize, usize> = HashMap::new();
    let mut standalone: HashSet<usize> = HashSet::new();
    for (idx, c) in contests.iter().enumerate() {
        if !is_warmup[idx] {
            continue;
        }
        let by_id = strip_warmup_key(&c.id)
            .and_then(|base_id| formal_by_id.get(base_id).copied())
            .filter(|&f_idx| contests[f_idx].source_id == c.source_id);
        let formal_idx = by_id.or_else(|| {
            formal_by_title
                .get(&(c.source_id.clone(), warmup_base_title(&c.title)))
                .copied()
        });
        if let Some(f_idx) = formal_idx
            && !warmup_of.contains_key(&f_idx)
        {
            warmup_of.insert(f_idx, idx);
        } else {
            standalone.insert(idx);
        }
    }

    let mut slots: Vec<Option<BoardContestSummary>> = contests.into_iter().map(Some).collect();
    let mut out = Vec::new();
    for idx in 0..slots.len() {
        if is_warmup[idx] && !standalone.contains(&idx) {
            continue;
        }
        let Some(contest) = slots[idx].take() else {
            continue;
        };
        let warmup = warmup_of.get(&idx).and_then(|&w_idx| slots[w_idx].take());
        out.push(BoardListEntry { contest, warmup });
    }
    out
}

/// Resolves where a contest sits in the taxonomy tree: its source's `meta.group`, or
/// `[BOARD_FALLBACK_TYPE_OTHER, year | BOARD_FALLBACK_SECTION_UNDATED]` when absent.
pub fn board_group_path(contest: &BoardContestSummary) -> BoardGroupPath {
    let group: Vec<&str> = contest
        .meta
        .group
        .iter()
        .map(|g| g.trim())
        .filter(|g| !g.is_empty())
        .collect();
    if let Some(&first) = group.first() {
        return BoardGroupPath {
            board_type: first.to_owned(),
            section: group.get(1).map(|&s| s.to_owned()),
            fallback: false,
        };
    }
    let section = contest
        .year
        .map(|y| y.to_string())
        .unwrap_or_else(|| BOARD_FALLBACK_SECTION_UNDATED.to_owned());
    BoardGroupPath {
        board_type: BOARD_FALLBACK_TYPE_OTHER.to_owned(),
        section: Some(section),
        fallback: true,
    }
}

/// Merges per-source orderings by taking the longest list as the base and inserting keys
/// from other sources immediately after their predecessor (or before their successor) so
/// multiple sources interleave rather than sorting one wholly before another.
fn merge_source_orders(
    seen: &std::collections::HashMap<String, std::collections::HashMap<String, usize>>,
    first_seen: &std::collections::HashMap<String, usize>,
) -> Vec<String> {
    use std::collections::HashMap;

    let mut per_source: HashMap<&str, Vec<(&str, usize)>> = HashMap::new();
    for (key, by_source) in seen {
        for (source, &order) in by_source {
            per_source
                .entry(source.as_str())
                .or_default()
                .push((key.as_str(), order));
        }
    }

    let mut lists: Vec<Vec<&str>> = per_source
        .into_values()
        .map(|mut list| {
            list.sort_by(|x, y| {
                x.1.cmp(&y.1).then_with(|| {
                    first_seen
                        .get(x.0)
                        .copied()
                        .unwrap_or(0)
                        .cmp(&first_seen.get(y.0).copied().unwrap_or(0))
                })
            });
            list.into_iter().map(|(key, _)| key).collect()
        })
        .collect();

    lists.sort_by(|x, y| {
        y.len().cmp(&x.len()).then_with(|| {
            let x_first = x
                .first()
                .and_then(|k| first_seen.get(*k).copied())
                .unwrap_or(0);
            let y_first = y
                .first()
                .and_then(|k| first_seen.get(*k).copied())
                .unwrap_or(0);
            x_first.cmp(&y_first)
        })
    });

    let mut out: Vec<String> = Vec::new();
    for list in lists {
        for (i, &key) in list.iter().enumerate() {
            if out.iter().any(|k| k == key) {
                continue;
            }
            if let Some(prev) = list[..i]
                .iter()
                .rev()
                .find(|&&k| out.iter().any(|o| o == k))
                && let Some(pos) = out.iter().position(|o| o == prev)
            {
                out.insert(pos + 1, key.to_owned());
                continue;
            }
            if let Some(next) = list[i + 1..].iter().find(|&&k| out.iter().any(|o| o == k))
                && let Some(pos) = out.iter().position(|o| o == next)
            {
                out.insert(pos, key.to_owned());
            } else {
                out.push(key.to_owned());
            }
        }
    }
    out
}

/// Builds the grouped contest directory tree:
/// types (`BOARD_TYPE_ORDER` first, then merged source order, fallback type last) ->
/// sections (merged source order, or year descending with undated last under fallback) ->
/// contests (newest `start_time` first).
pub fn build_board_tree(entries: Vec<BoardListEntry>) -> Vec<BoardTypeTab> {
    use std::collections::HashMap;

    struct SectionAcc {
        label: Option<String>,
        entries: Vec<BoardListEntry>,
    }
    struct TypeAcc {
        fallback: bool,
        count: usize,
        sections: HashMap<String, SectionAcc>,
        section_order: HashMap<String, HashMap<String, usize>>,
        section_seen: HashMap<String, usize>,
    }

    let mut types: HashMap<String, TypeAcc> = HashMap::new();
    let mut type_order: HashMap<String, HashMap<String, usize>> = HashMap::new();
    let mut type_seen: HashMap<String, usize> = HashMap::new();

    let note = |orders: &mut HashMap<String, HashMap<String, usize>>,
                key: &str,
                source: &str,
                order: usize| {
        let by_source = orders.entry(key.to_owned()).or_default();
        by_source
            .entry(source.to_owned())
            .and_modify(|cur| *cur = (*cur).min(order))
            .or_insert(order);
    };

    for (i, entry) in entries.into_iter().enumerate() {
        let path = board_group_path(&entry.contest);
        let order = entry.contest.meta.index_order.map_or(i, |o| o as usize);
        let source = entry.contest.source_id.clone();

        let type_acc = types.entry(path.board_type.clone()).or_insert_with(|| {
            type_seen.insert(path.board_type.clone(), i);
            TypeAcc {
                fallback: path.fallback,
                count: 0,
                sections: HashMap::new(),
                section_order: HashMap::new(),
                section_seen: HashMap::new(),
            }
        });
        note(&mut type_order, &path.board_type, &source, order);
        type_acc.count += 1;

        let skey = path.section.clone().unwrap_or_default();
        let sec = type_acc.sections.entry(skey.clone()).or_insert_with(|| {
            type_acc.section_seen.insert(skey.clone(), i);
            SectionAcc {
                label: path.section,
                entries: Vec::new(),
            }
        });
        note(&mut type_acc.section_order, &skey, &source, order);
        sec.entries.push(entry);
    }

    let type_rank: HashMap<String, usize> = merge_source_orders(&type_order, &type_seen)
        .into_iter()
        .enumerate()
        .map(|(idx, k)| (k, idx))
        .collect();

    let type_tier = |key: &str, fallback: bool| -> u8 {
        if fallback {
            2
        } else if BOARD_TYPE_ORDER.contains(&key) {
            0
        } else {
            1
        }
    };
    let fixed_pos = |key: &str| -> usize {
        BOARD_TYPE_ORDER
            .iter()
            .position(|&k| k == key)
            .unwrap_or(usize::MAX)
    };

    let mut type_entries: Vec<(String, TypeAcc)> = types.into_iter().collect();
    type_entries.sort_by(|a, b| {
        type_tier(&a.0, a.1.fallback)
            .cmp(&type_tier(&b.0, b.1.fallback))
            .then_with(|| fixed_pos(&a.0).cmp(&fixed_pos(&b.0)))
            .then_with(|| {
                type_rank
                    .get(&a.0)
                    .copied()
                    .unwrap_or(0)
                    .cmp(&type_rank.get(&b.0).copied().unwrap_or(0))
            })
    });

    type_entries
        .into_iter()
        .map(|(key, mut t)| {
            let mut section_keys: Vec<String> = if t.fallback {
                let mut keys: Vec<String> = t.sections.keys().cloned().collect();
                keys.sort_by(|a, b| {
                    let year_of = |k: &str| -> i64 {
                        t.sections
                            .get(k)
                            .and_then(|s| s.label.as_deref())
                            .and_then(|l| l.parse::<i64>().ok())
                            .unwrap_or(i64::MIN)
                    };
                    year_of(b).cmp(&year_of(a))
                });
                keys
            } else {
                merge_source_orders(&t.section_order, &t.section_seen)
            };

            let sections = section_keys
                .drain(..)
                .filter_map(|skey| {
                    let mut sec = t.sections.remove(&skey)?;
                    sec.entries.sort_by(|a, b| {
                        let a_start = a.contest.start_time.unwrap_or(i64::MIN);
                        let b_start = b.contest.start_time.unwrap_or(i64::MIN);
                        b_start.cmp(&a_start)
                    });
                    Some(BoardSection {
                        key: format!("{key}::{skey}"),
                        board_type: key.clone(),
                        label: sec.label,
                        entries: sec.entries,
                    })
                })
                .collect();

            BoardTypeTab {
                key,
                sections,
                count: t.count,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_contest(
        id: &str,
        title: &str,
        source_id: &str,
        year: Option<i32>,
        start_time: Option<i64>,
        group: Vec<&str>,
        index_order: Option<u32>,
    ) -> BoardContestSummary {
        let group_owned: Vec<String> = group.into_iter().map(str::to_owned).collect();
        let meta = BoardContestMeta {
            id: id.to_owned(),
            source_id: source_id.to_owned(),
            title: title.to_owned(),
            year,
            group: group_owned,
            short_title: None,
            index_order,
            start_time,
            duration_seconds: DEFAULT_BOARD_DURATION_SECONDS,
            frozen_seconds: DEFAULT_BOARD_FROZEN_SECONDS,
            problem_count: 10,
            problem_labels: Vec::new(),
            penalty_minutes: DEFAULT_BOARD_PENALTY_MINUTES,
            medals: None,
            groups: BTreeMap::new(),
            data_url: None,
            extra: BTreeMap::new(),
        };
        BoardContestSummary {
            id: id.to_owned(),
            source_id: source_id.to_owned(),
            title: title.to_owned(),
            year,
            start_time,
            duration_seconds: DEFAULT_BOARD_DURATION_SECONDS,
            frozen_seconds: DEFAULT_BOARD_FROZEN_SECONDS,
            problem_count: 10,
            meta,
            data_cached_at: None,
            is_cached: false,
            solved_counts: None,
        }
    }

    #[test]
    fn warmup_detection_and_pairing_matches_expected_rules() {
        assert!(is_warmup_contest(
            "x::ccpc/12th/xiamen-warmup",
            "厦门站 - 热身赛"
        ));
        assert!(is_warmup_contest("x::abc_warm-up", "Contest"));
        assert!(is_warmup_contest("x::abc", "2026 Regional Warmup"));
        assert!(!is_warmup_contest("x::ccpc/12th/xiamen", "厦门站 - 正式赛"));

        let contests = vec![
            make_contest(
                "s::ccpc/12th/xiamen",
                "CCPC 厦门站 - 正式赛",
                "s",
                Some(2026),
                Some(300),
                vec![],
                None,
            ),
            make_contest(
                "s::ccpc/12th/xiamen-warmup",
                "CCPC 厦门站 - 热身赛",
                "s",
                Some(2026),
                Some(200),
                vec![],
                None,
            ),
            make_contest(
                "s::prov/2026/shanghai",
                "2026 上海市赛",
                "s",
                Some(2026),
                Some(500),
                vec![],
                None,
            ),
            make_contest(
                "s::prov/2026/shanghai-warmup",
                "2026 上海市赛 热身赛",
                "s",
                Some(2026),
                Some(400),
                vec![],
                None,
            ),
            make_contest(
                "s::lonely-warmup",
                "孤立热身赛",
                "s",
                Some(2025),
                Some(100),
                vec![],
                None,
            ),
            make_contest("s::undated", "Undated Cup", "s", None, None, vec![], None),
        ];

        let paired = pair_board_warmups(contests);
        let pairs: Vec<(&str, Option<&str>)> = paired
            .iter()
            .map(|e| {
                (
                    e.contest.id.as_str(),
                    e.warmup.as_ref().map(|w| w.id.as_str()),
                )
            })
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("s::ccpc/12th/xiamen", Some("s::ccpc/12th/xiamen-warmup")),
                (
                    "s::prov/2026/shanghai",
                    Some("s::prov/2026/shanghai-warmup")
                ),
                ("s::lonely-warmup", None),
                ("s::undated", None),
            ]
        );

        let fallback = build_board_tree(paired);
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].key, BOARD_FALLBACK_TYPE_OTHER);
        let sec_labels: Vec<Option<&str>> = fallback[0]
            .sections
            .iter()
            .map(|s| s.label.as_deref())
            .collect();
        assert_eq!(
            sec_labels,
            vec![
                Some("2026"),
                Some("2025"),
                Some(BOARD_FALLBACK_SECTION_UNDATED)
            ]
        );
        let ids_2026: Vec<&str> = fallback[0].sections[0]
            .entries
            .iter()
            .map(|e| e.contest.id.as_str())
            .collect();
        assert_eq!(
            ids_2026,
            vec!["s::prov/2026/shanghai", "s::ccpc/12th/xiamen"]
        );
    }

    #[test]
    fn build_board_tree_orders_types_and_interleaves_sources() {
        let contests = vec![
            make_contest(
                "a::ucup",
                "a::ucup 正式赛",
                "a",
                Some(2026),
                Some(10),
                vec!["Universal Cup", "Season 3"],
                Some(0),
            ),
            make_contest(
                "a::bj",
                "a::bj 正式赛",
                "a",
                Some(2026),
                Some(10),
                vec!["省赛", "北京市赛"],
                Some(1),
            ),
            make_contest(
                "a::hb",
                "a::hb 正式赛",
                "a",
                Some(2026),
                Some(10),
                vec!["省赛", "河北省赛"],
                Some(2),
            ),
            make_contest(
                "a::icpc-xa",
                "a::icpc-xa 正式赛",
                "a",
                Some(2026),
                Some(30),
                vec!["ICPC", "ICPC 2026 (51st)"],
                Some(3),
            ),
            make_contest(
                "a::icpc-old",
                "a::icpc-old 正式赛",
                "a",
                Some(2025),
                Some(5),
                vec!["ICPC", "ICPC 2025 (50th)"],
                Some(4),
            ),
            make_contest(
                "b::icpc-nj",
                "b::icpc-nj 正式赛",
                "b",
                Some(2026),
                Some(40),
                vec!["ICPC", "ICPC 2026 (51st)"],
                Some(0),
            ),
            make_contest(
                "b::icpc-xa",
                "b::icpc-xa 正式赛",
                "b",
                Some(2026),
                Some(30),
                vec!["ICPC", "ICPC 2026 (51st)"],
                Some(1),
            ),
            make_contest(
                "a::ccpc",
                "a::ccpc 正式赛",
                "a",
                Some(2026),
                Some(10),
                vec!["CCPC"],
                Some(5),
            ),
            make_contest("a::loose", "Loose Cup", "a", Some(2024), None, vec![], None),
        ];

        let tree = build_board_tree(pair_board_warmups(contests));
        let keys: Vec<&str> = tree.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "ICPC",
                "CCPC",
                "省赛",
                "Universal Cup",
                BOARD_FALLBACK_TYPE_OTHER
            ]
        );
        assert_eq!(tree[0].count, 4);
        assert_eq!(
            tree[0]
                .sections
                .iter()
                .map(|s| s.label.as_deref())
                .collect::<Vec<_>>(),
            vec![Some("ICPC 2026 (51st)"), Some("ICPC 2025 (50th)")]
        );
        assert_eq!(
            tree[0].sections[0]
                .entries
                .iter()
                .map(|e| e.contest.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b::icpc-nj", "a::icpc-xa", "b::icpc-xa"]
        );
        assert_eq!(
            tree[1]
                .sections
                .iter()
                .map(|s| s.label.as_deref())
                .collect::<Vec<_>>(),
            vec![None]
        );
        assert_eq!(
            tree[2]
                .sections
                .iter()
                .map(|s| s.label.as_deref())
                .collect::<Vec<_>>(),
            vec![Some("北京市赛"), Some("河北省赛")]
        );
        assert_eq!(
            tree[4]
                .sections
                .iter()
                .map(|s| s.label.as_deref())
                .collect::<Vec<_>>(),
            vec![Some("2024")]
        );

        // Two sources' lists interleave by each source's own order.
        let interleaved = build_board_tree(pair_board_warmups(vec![
            make_contest(
                "a::bj",
                "bj",
                "a",
                None,
                None,
                vec!["省赛", "北京市赛"],
                Some(300),
            ),
            make_contest(
                "a::ln",
                "ln",
                "a",
                None,
                None,
                vec!["省赛", "辽宁省赛"],
                Some(301),
            ),
            make_contest(
                "a::sh",
                "sh",
                "a",
                None,
                None,
                vec!["省赛", "上海市赛"],
                Some(302),
            ),
            make_contest(
                "b::ln",
                "ln",
                "b",
                None,
                None,
                vec!["省赛", "辽宁省赛"],
                Some(2),
            ),
            make_contest(
                "b::sh",
                "sh",
                "b",
                None,
                None,
                vec!["省赛", "上海市赛"],
                Some(3),
            ),
        ]));
        assert_eq!(
            interleaved[0]
                .sections
                .iter()
                .map(|s| s.label.as_deref())
                .collect::<Vec<_>>(),
            vec![Some("北京市赛"), Some("辽宁省赛"), Some("上海市赛")]
        );
    }
}

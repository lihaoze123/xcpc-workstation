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

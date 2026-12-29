//! Typed JavaScript-facing DTOs (`#[derive(JsObject)]`) for Training, Platform Metadata,
//! and Plugin Difficulty / Rating / OJ Metadata.
//!
//! Reflected directly into `.nsh/types/xcpc-workstation/native.d.ts` by `nsh check`.
//! Rust `i64`/`u64`/`usize` timestamps and counters are converted to `f64`/`u32`/`i32`
//! at this boundary, matching `crates/xcpc-app/src/types.rs`.

use std::collections::BTreeMap;

#[cfg(feature = "nsh")]
use nsh_core::element::{JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, TsTypes};
use xcpc_domain::{
    AchievementKind, BoundProblem, ContestBinding, DifficultyDistribution, LocalizedText,
    MasteryLevel, PlatformDisplayInfo, PracticeGroup, ProblemSheetItemDef, ProblemSheetSectionDef,
    ProblemSource, ProficiencySource, SheetAttribution, SheetSourceKind, SkillManualStatus,
    TrainingStatus,
};
use xcpc_info::{BoardMedal, VpSession};
use xcpc_plugin::{
    DifficultyKind, DifficultySpec, DifficultyTierSpec, OjMetaSpec, OjWebLoginSpec, RatingSpec,
    RatingTierSpec,
};
use xcpc_sync::{
    AchievementState, AchievementSummary, AchievementTierUnlock, BoundSheetSectionRef,
    ConfigFileIssue, ContestCalendarItem, HeatmapCell, MatchedProblemRef, MatchedSnippetRef,
    NewlyUnlockedAchievement, NextLevelGap, PlatformAccountMetric, PlatformRatingSeries,
    PracticeLogItem, ProblemSheetItemState, ProblemSheetSectionState, ProblemSheetState,
    ProgressionPresetOption, RatingPoint, RecentContestProblem, RecentOfficialContest,
    RecommendationReason, RecommendedProblem, SkillDomainState, SkillNodeState, SkillTreeSummary,
    SubmissionViewRow, SubmissionsPage, SyncError, TagStat, ToggleSheetItemAcRequest,
    TrainingDashboard, TrainingKpi, TrainingProgression, WorkspaceBacklogItem,
};

use crate::practice::{
    BindContestResult, ContestBindingProblem, ContestBindingView, DerivedContest,
    ImportContestUpsolveResult, PracticeBoardProblem, PracticeContestGroup, PracticeView,
    PracticeVpGroup,
};
use crate::types::difficulty_to_js;

fn u32_sat(v: usize) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

fn u32_sat_u64(v: u64) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

fn i32_sat_i64(v: i64) -> i32 {
    i32::try_from(v).unwrap_or(if v < 0 { i32::MIN } else { i32::MAX })
}

// ---- Shared LocalizedTextJs ------------------------------------------------------------

/// Bilingual or plain localized text reflected as `string | Record<string, string>` in TS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalizedTextJs {
    Plain(String),
    Map(BTreeMap<String, String>),
}

impl Default for LocalizedTextJs {
    fn default() -> Self {
        Self::Plain(String::new())
    }
}

impl From<LocalizedText> for LocalizedTextJs {
    fn from(value: LocalizedText) -> Self {
        match value {
            LocalizedText::Plain(s) => Self::Plain(s),
            LocalizedText::Map(m) => Self::Map(m),
        }
    }
}

impl From<LocalizedTextJs> for LocalizedText {
    fn from(value: LocalizedTextJs) -> Self {
        match value {
            LocalizedTextJs::Plain(s) => Self::Plain(s),
            LocalizedTextJs::Map(m) => Self::Map(m),
        }
    }
}

#[cfg(feature = "nsh")]
impl JsValue for LocalizedTextJs {
    fn ts_type(_types: &mut TsTypes) -> String {
        "string | Record<string, string>".into()
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        match value.kind() {
            JsKind::String => String::from_js(value).map(Self::Plain),
            JsKind::Object => BTreeMap::<String, String>::from_js(value).map(Self::Map),
            _ => Err(value.expected("a string or localized text map")),
        }
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        match self {
            Self::Plain(s) => s.to_js(host),
            Self::Map(m) => m.to_js(host),
        }
    }
}

// ---- Plugin & Platform Metadata --------------------------------------------------------

/// One difficulty tier in a plugin's `[difficulty]` spec.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct DifficultyTierSpecJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub min: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub value: Option<i32>,
    pub label: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub label_en: Option<String>,
    pub color: String,
}

impl From<&DifficultyTierSpec> for DifficultyTierSpecJs {
    fn from(spec: &DifficultyTierSpec) -> Self {
        Self {
            min: spec.min.map(i32_sat_i64),
            value: spec.value.map(i32_sat_i64),
            label: spec.label.clone(),
            label_en: spec.label_en.clone(),
            color: spec.color.clone(),
        }
    }
}

impl From<&DifficultyTierSpecJs> for DifficultyTierSpec {
    fn from(spec: &DifficultyTierSpecJs) -> Self {
        Self {
            min: spec.min.map(i64::from),
            value: spec.value.map(i64::from),
            label: spec.label.clone(),
            label_en: spec.label_en.clone(),
            color: spec.color.clone(),
        }
    }
}

/// Plugin `[difficulty]` spec (`kind = "rating" | "tiers"`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct DifficultySpecJs {
    /// `"rating"` or `"tiers"`.
    pub kind: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tiers: Vec<DifficultyTierSpecJs>,
}

impl From<&DifficultySpec> for DifficultySpecJs {
    fn from(spec: &DifficultySpec) -> Self {
        Self {
            kind: match spec.kind {
                DifficultyKind::Rating => "rating".to_owned(),
                DifficultyKind::Tiers => "tiers".to_owned(),
            },
            tiers: spec.tiers.iter().map(DifficultyTierSpecJs::from).collect(),
        }
    }
}

impl From<&DifficultySpecJs> for DifficultySpec {
    fn from(spec: &DifficultySpecJs) -> Self {
        Self {
            kind: if spec.kind.trim().eq_ignore_ascii_case("tiers") {
                DifficultyKind::Tiers
            } else {
                DifficultyKind::Rating
            },
            tiers: spec.tiers.iter().map(DifficultyTierSpec::from).collect(),
        }
    }
}

/// One account/contest rating tier in a plugin's `[rating]` spec.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RatingTierSpecJs {
    pub min: i32,
    pub label: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub label_en: Option<String>,
    pub color: String,
}

impl From<&RatingTierSpec> for RatingTierSpecJs {
    fn from(spec: &RatingTierSpec) -> Self {
        Self {
            min: i32_sat_i64(spec.min),
            label: spec.label.clone(),
            label_en: spec.label_en.clone(),
            color: spec.color.clone(),
        }
    }
}

impl From<&RatingTierSpecJs> for RatingTierSpec {
    fn from(spec: &RatingTierSpecJs) -> Self {
        Self {
            min: i64::from(spec.min),
            label: spec.label.clone(),
            label_en: spec.label_en.clone(),
            color: spec.color.clone(),
        }
    }
}

/// Plugin `[rating]` spec.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RatingSpecJs {
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tiers: Vec<RatingTierSpecJs>,
}

impl From<&RatingSpec> for RatingSpecJs {
    fn from(spec: &RatingSpec) -> Self {
        Self {
            tiers: spec.tiers.iter().map(RatingTierSpecJs::from).collect(),
        }
    }
}

impl From<&RatingSpecJs> for RatingSpec {
    fn from(spec: &RatingSpecJs) -> Self {
        Self {
            tiers: spec.tiers.iter().map(RatingTierSpec::from).collect(),
        }
    }
}

/// Declarative WebView login spec (`[oj.web_login]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct OjWebLoginSpecJs {
    pub login_url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub origin: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub check_js: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub extract_handle_js: Option<String>,
}

impl From<&OjWebLoginSpec> for OjWebLoginSpecJs {
    fn from(spec: &OjWebLoginSpec) -> Self {
        Self {
            login_url: spec.login_url.clone(),
            origin: spec.origin.clone(),
            check_js: spec.check_js.clone(),
            extract_handle_js: spec.extract_handle_js.clone(),
        }
    }
}

/// Plugin `[oj]` metadata spec.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct OjMetaSpecJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub short_name: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub handle_placeholder: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub handle_placeholder_en: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub slug_prefix: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub web_login: Option<OjWebLoginSpecJs>,
}

impl From<&OjMetaSpec> for OjMetaSpecJs {
    fn from(spec: &OjMetaSpec) -> Self {
        Self {
            short_name: spec.short_name.clone(),
            handle_placeholder: spec.handle_placeholder.clone(),
            handle_placeholder_en: spec.handle_placeholder_en.clone(),
            slug_prefix: spec.slug_prefix.clone(),
            web_login: spec.web_login.as_ref().map(OjWebLoginSpecJs::from),
        }
    }
}

/// Discovered `oj_source` plugin metadata returned by `ojPlatformsMetadata()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct OjPlatformMetadataJs {
    pub plugin_id: String,
    pub name: String,
    pub enabled: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub pending_trust: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<DifficultySpecJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rating: Option<RatingSpecJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub oj: Option<OjMetaSpecJs>,
}

/// Result of `ojPlatformsMetadata()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct OjPlatformsMetadataResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub platforms: Vec<OjPlatformMetadataJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl OjPlatformsMetadataResultJs {
    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            platforms: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One built-in platform display entry from `xcpc_domain::platform_display_table()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CorePlatformDisplayInfoJs {
    pub id: String,
    pub full_name: String,
    pub full_name_en: String,
    pub short_name: String,
    pub short_name_en: String,
}

impl From<&PlatformDisplayInfo> for CorePlatformDisplayInfoJs {
    fn from(info: &PlatformDisplayInfo) -> Self {
        Self {
            id: info.id.to_owned(),
            full_name: info.full_name.to_owned(),
            full_name_en: info.full_name_en.to_owned(),
            short_name: info.short_name.to_owned(),
            short_name_en: info.short_name_en.to_owned(),
        }
    }
}

/// Result of `platformDisplayTable()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PlatformDisplayTableResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub platforms: Vec<CorePlatformDisplayInfoJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

// ---- Training Dashboard, Contests, Submissions & Manual Log ----------------------------

/// External source reference inside a training backlog item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingProblemSourceJs {
    pub platform: String,
    pub id: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
}

impl From<ProblemSource> for TrainingProblemSourceJs {
    fn from(src: ProblemSource) -> Self {
        Self {
            platform: src.platform,
            id: src.id,
            url: src.url,
        }
    }
}

/// Per-platform account summary card on the training dashboard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PlatformAccountMetricJs {
    pub platform: String,
    pub handle: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rating: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub max_rating: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rank: Option<String>,
    pub solved_count: u32,
    pub submission_count: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub updated_at: Option<String>,
}

impl From<PlatformAccountMetric> for PlatformAccountMetricJs {
    fn from(m: PlatformAccountMetric) -> Self {
        Self {
            platform: m.platform,
            handle: m.handle,
            rating: m.rating.map(i32_sat_i64),
            max_rating: m.max_rating.map(i32_sat_i64),
            rank: m.rank,
            solved_count: u32_sat_u64(m.solved_count),
            submission_count: u32_sat_u64(m.submission_count),
            updated_at: m.updated_at,
        }
    }
}

/// High-level KPI metrics for the training dashboard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingKpiJs {
    pub today_ac: u32,
    pub today_submissions: u32,
    pub week_ac: u32,
    pub week_submissions: u32,
    pub month_ac: u32,
    pub month_submissions: u32,
    pub window_ac: u32,
    pub window_submissions: u32,
    pub total_ac: u32,
    pub total_submissions: u32,
    pub streak_days: u32,
    pub longest_streak_days: u32,
    pub unsolved_attempted_count: u32,
    pub library_todo_count: u32,
    pub library_attempted_count: u32,
}

impl From<TrainingKpi> for TrainingKpiJs {
    fn from(k: TrainingKpi) -> Self {
        Self {
            today_ac: u32_sat_u64(k.today_ac),
            today_submissions: u32_sat_u64(k.today_submissions),
            week_ac: u32_sat_u64(k.week_ac),
            week_submissions: u32_sat_u64(k.week_submissions),
            month_ac: u32_sat_u64(k.month_ac),
            month_submissions: u32_sat_u64(k.month_submissions),
            window_ac: u32_sat_u64(k.window_ac),
            window_submissions: u32_sat_u64(k.window_submissions),
            total_ac: u32_sat_u64(k.total_ac),
            total_submissions: u32_sat_u64(k.total_submissions),
            streak_days: u32_sat_u64(k.streak_days),
            longest_streak_days: u32_sat_u64(k.longest_streak_days),
            unsolved_attempted_count: u32_sat_u64(k.unsolved_attempted_count),
            library_todo_count: u32_sat_u64(k.library_todo_count),
            library_attempted_count: u32_sat_u64(k.library_attempted_count),
        }
    }
}

/// One active day cell for the training heatmap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct HeatmapCellJs {
    pub date: String,
    pub ac_count: u32,
    pub submission_count: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub top_problem_platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub top_problem_key: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub top_problem_title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub top_difficulty: Option<u32>,
}

impl From<HeatmapCell> for HeatmapCellJs {
    fn from(c: HeatmapCell) -> Self {
        Self {
            date: c.date,
            ac_count: u32_sat_u64(c.ac_count),
            submission_count: u32_sat_u64(c.submission_count),
            top_problem_platform: c.top_problem_platform,
            top_problem_key: c.top_problem_key,
            top_problem_title: c.top_problem_title,
            top_difficulty: difficulty_to_js(c.top_difficulty),
        }
    }
}

/// One contest point in a platform's rating trajectory.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RatingPointJs {
    pub contest_id: String,
    pub contest_name: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rating_before: Option<i32>,
    pub rating_after: i32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub delta: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rank: Option<i32>,
    pub at: f64,
}

impl From<RatingPoint> for RatingPointJs {
    fn from(p: RatingPoint) -> Self {
        Self {
            contest_id: p.contest_id,
            contest_name: p.contest_name,
            rating_before: p.rating_before.map(i32_sat_i64),
            rating_after: i32_sat_i64(p.rating_after),
            delta: p.delta.map(i32_sat_i64),
            rank: p.rank.map(i32_sat_i64),
            at: p.at as f64,
        }
    }
}

/// Chronological rating series for a single OJ platform.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PlatformRatingSeriesJs {
    pub platform: String,
    pub points: Vec<RatingPointJs>,
}

impl From<PlatformRatingSeries> for PlatformRatingSeriesJs {
    fn from(s: PlatformRatingSeries) -> Self {
        Self {
            platform: s.platform,
            points: s.points.into_iter().map(RatingPointJs::from).collect(),
        }
    }
}

/// Solved problems per self-rated difficulty level (`levels[0..5]` + `unrated`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct DifficultyDistributionJs {
    pub levels: Vec<u32>,
    pub unrated: u32,
}

impl From<DifficultyDistribution> for DifficultyDistributionJs {
    fn from(d: DifficultyDistribution) -> Self {
        Self {
            levels: d.levels.into_iter().map(u32_sat).collect(),
            unrated: u32_sat(d.unrated),
        }
    }
}

/// Per-tag AC count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TagStatJs {
    pub tag: String,
    pub ac_count: u32,
}

impl From<TagStat> for TagStatJs {
    fn from(t: TagStat) -> Self {
        Self {
            tag: t.tag,
            ac_count: u32_sat_u64(t.ac_count),
        }
    }
}

/// One row in the training submissions table or unsolved list.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SubmissionViewRowJs {
    pub platform: String,
    pub submission_id: String,
    pub handle: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub contest_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_index: Option<String>,
    pub problem_key: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub display_key: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub raw_rating: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub normalized_rating: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_label: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_label_en: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_color: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tags: Vec<String>,
    pub verdict: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub language: Option<String>,
    pub submitted_at: f64,
    pub attempt_count: u32,
    pub solved: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub library_problem_id: Option<String>,
}

impl From<SubmissionViewRow> for SubmissionViewRowJs {
    fn from(r: SubmissionViewRow) -> Self {
        Self {
            platform: r.platform,
            submission_id: r.submission_id,
            handle: r.handle,
            contest_id: r.contest_id,
            problem_index: r.problem_index,
            problem_key: r.problem_key,
            display_key: r.display_key,
            problem_title: r.problem_title,
            problem_url: r.problem_url,
            raw_rating: r.raw_rating.map(i32_sat_i64),
            normalized_rating: r.normalized_rating.map(i32_sat_i64),
            difficulty: difficulty_to_js(r.difficulty),
            difficulty_label: r.difficulty_label,
            difficulty_label_en: r.difficulty_label_en,
            difficulty_color: r.difficulty_color,
            tags: r.tags,
            verdict: r.verdict,
            language: r.language,
            submitted_at: r.submitted_at as f64,
            attempt_count: u32_sat_u64(r.attempt_count),
            solved: r.solved,
            library_problem_id: r.library_problem_id,
        }
    }
}

/// Workspace problem currently in `todo` or `attempted` derived training state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceBacklogItemJs {
    pub problem_id: String,
    pub title: String,
    pub status: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tags: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub sources: Vec<TrainingProblemSourceJs>,
}

impl From<WorkspaceBacklogItem> for WorkspaceBacklogItemJs {
    fn from(b: WorkspaceBacklogItem) -> Self {
        Self {
            problem_id: b.problem_id,
            title: b.title,
            status: training_status_str(b.status).to_owned(),
            difficulty: difficulty_to_js(b.difficulty),
            tags: b.tags,
            sources: b
                .sources
                .into_iter()
                .map(TrainingProblemSourceJs::from)
                .collect(),
        }
    }
}

/// Complete payload for the training dashboard.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingDashboardJs {
    pub window: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_synced_at: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub has_local_records: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub local_solved_count: u32,
    pub accounts: Vec<PlatformAccountMetricJs>,
    pub kpi: TrainingKpiJs,
    pub available_years: Vec<i32>,
    pub heatmap_year: i32,
    pub heatmap: Vec<HeatmapCellJs>,
    pub rating_series: Vec<PlatformRatingSeriesJs>,
    pub difficulty_distribution: DifficultyDistributionJs,
    pub tag_distribution: Vec<TagStatJs>,
    pub unsolved_problems: Vec<SubmissionViewRowJs>,
    pub workspace_backlog: Vec<WorkspaceBacklogItemJs>,
}

impl From<TrainingDashboard> for TrainingDashboardJs {
    fn from(d: TrainingDashboard) -> Self {
        Self {
            window: d.window.as_str().to_owned(),
            last_synced_at: d.last_synced_at,
            has_local_records: d.has_local_records,
            local_solved_count: u32_sat_u64(d.local_solved_count),
            accounts: d
                .accounts
                .into_iter()
                .map(PlatformAccountMetricJs::from)
                .collect(),
            kpi: TrainingKpiJs::from(d.kpi),
            available_years: d.available_years,
            heatmap_year: d.heatmap_year,
            heatmap: d.heatmap.into_iter().map(HeatmapCellJs::from).collect(),
            rating_series: d
                .rating_series
                .into_iter()
                .map(PlatformRatingSeriesJs::from)
                .collect(),
            difficulty_distribution: DifficultyDistributionJs::from(d.difficulty_distribution),
            tag_distribution: d
                .tag_distribution
                .into_iter()
                .map(TagStatJs::from)
                .collect(),
            unsolved_problems: d
                .unsolved_problems
                .into_iter()
                .map(SubmissionViewRowJs::from)
                .collect(),
            workspace_backlog: d
                .workspace_backlog
                .into_iter()
                .map(WorkspaceBacklogItemJs::from)
                .collect(),
        }
    }
}

/// Result of `trainingDashboard` / `trainingDashboardAsync`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingDashboardResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub dashboard: Option<TrainingDashboardJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl TrainingDashboardResultJs {
    pub fn ok(dashboard: TrainingDashboardJs) -> Self {
        Self {
            ok: true,
            dashboard: Some(dashboard),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            dashboard: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }

    pub fn from_sync_error(err: &SyncError) -> Self {
        let code = match err {
            SyncError::ConfigFile(_) => "invalid_config",
            _ => "sync_error",
        };
        Self::err(code, err.to_string())
    }
}

/// Aggregated contest entry for the contest calendar.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestCalendarItemJs {
    pub platform: String,
    pub contest_id: String,
    pub name: String,
    pub start_time: f64,
    pub duration_sec: f64,
    pub end_time: f64,
    pub status: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    pub updated_at: String,
}

impl From<ContestCalendarItem> for ContestCalendarItemJs {
    fn from(c: ContestCalendarItem) -> Self {
        Self {
            platform: c.platform,
            contest_id: c.contest_id,
            name: c.name,
            start_time: c.start_time as f64,
            duration_sec: c.duration_sec as f64,
            end_time: c.end_time as f64,
            status: c.status,
            url: c.url,
            updated_at: c.updated_at,
        }
    }
}

/// Result of `trainingContests`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingContestsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub contests: Vec<ContestCalendarItemJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl TrainingContestsResultJs {
    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            contests: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Paginated submissions payload returned by `trainingSubmissions`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SubmissionsPageJs {
    pub total: u32,
    pub offset: u32,
    pub limit: u32,
    pub items: Vec<SubmissionViewRowJs>,
}

impl From<SubmissionsPage> for SubmissionsPageJs {
    fn from(p: SubmissionsPage) -> Self {
        Self {
            total: u32_sat(p.total),
            offset: u32_sat(p.offset),
            limit: u32_sat(p.limit),
            items: p.items.into_iter().map(SubmissionViewRowJs::from).collect(),
        }
    }
}

/// Result of `trainingSubmissions`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingSubmissionsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub page: Option<SubmissionsPageJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl TrainingSubmissionsResultJs {
    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            page: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Input payload for `trainingLogRecord`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ManualLogRequestJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_key: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tags: Vec<String>,
    /// `"ac" | "attempted" | "todo" | "clear"`.
    pub status: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub keep_existing: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub at: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub note: Option<String>,
}

// ---- Training Progression (Skill Tree, Problem Sheets, Achievements) -------------------

/// User-editable config file problem reported by Core (`invalid_config`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ConfigFileIssueJs {
    pub file: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub line: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub column: Option<u32>,
    pub message: String,
}

impl From<&ConfigFileIssue> for ConfigFileIssueJs {
    fn from(issue: &ConfigFileIssue) -> Self {
        Self {
            file: issue.file.clone(),
            line: issue.line.map(u32_sat),
            column: issue.column.map(u32_sat),
            message: issue.message.clone(),
        }
    }
}

/// Selectable skill tree preset option.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProgressionPresetOptionJs {
    pub id: String,
    pub name: LocalizedTextJs,
}

impl From<ProgressionPresetOption> for ProgressionPresetOptionJs {
    fn from(o: ProgressionPresetOption) -> Self {
        Self {
            id: o.id,
            name: o.name.into(),
        }
    }
}

/// Global summary of the skill tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SkillTreeSummaryJs {
    pub total_nodes: u32,
    pub lit_nodes: u32,
    pub proficient_nodes: u32,
    pub familiar_nodes: u32,
    pub novice_nodes: u32,
    pub learning_nodes: u32,
    pub inferred_nodes: u32,
    pub untouched_nodes: u32,
    pub verified_snippets_total: u32,
}

impl From<SkillTreeSummary> for SkillTreeSummaryJs {
    fn from(s: SkillTreeSummary) -> Self {
        Self {
            total_nodes: u32_sat(s.total_nodes),
            lit_nodes: u32_sat(s.lit_nodes),
            proficient_nodes: u32_sat(s.proficient_nodes),
            familiar_nodes: u32_sat(s.familiar_nodes),
            novice_nodes: u32_sat(s.novice_nodes),
            learning_nodes: u32_sat(s.learning_nodes),
            inferred_nodes: u32_sat(s.inferred_nodes),
            untouched_nodes: u32_sat(s.untouched_nodes),
            verified_snippets_total: u32_sat(s.verified_snippets_total),
        }
    }
}

/// Per-domain rollup in the skill tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SkillDomainStateJs {
    pub id: String,
    pub name: LocalizedTextJs,
    pub order: u32,
    pub total_nodes: u32,
    pub lit_nodes: u32,
    pub proficient_nodes: u32,
    pub verified_snippets: u32,
    pub has_recommended_next: bool,
    pub unique_solves: u32,
}

impl From<SkillDomainState> for SkillDomainStateJs {
    fn from(d: SkillDomainState) -> Self {
        Self {
            id: d.id,
            name: d.name.into(),
            order: d.order,
            total_nodes: u32_sat(d.total_nodes),
            lit_nodes: u32_sat(d.lit_nodes),
            proficient_nodes: u32_sat(d.proficient_nodes),
            verified_snippets: u32_sat(d.verified_snippets),
            has_recommended_next: d.has_recommended_next,
            unique_solves: u32_sat_u64(d.unique_solves),
        }
    }
}

/// Matched solved problem attached to a skill node inspector.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct MatchedProblemRefJs {
    pub platform: String,
    pub problem_key: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rating: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_label: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_label_en: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_color: Option<String>,
    pub solved_at: f64,
    pub solved_date: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub library_problem_id: Option<String>,
    pub has_editorial: bool,
}

impl From<MatchedProblemRef> for MatchedProblemRefJs {
    fn from(r: MatchedProblemRef) -> Self {
        Self {
            platform: r.platform,
            problem_key: r.problem_key,
            title: r.title,
            url: r.url,
            rating: r.rating.map(i32_sat_i64),
            difficulty: difficulty_to_js(r.difficulty),
            difficulty_label: r.difficulty_label,
            difficulty_label_en: r.difficulty_label_en,
            difficulty_color: r.difficulty_color,
            solved_at: r.solved_at as f64,
            solved_date: r.solved_date,
            library_problem_id: r.library_problem_id,
            has_editorial: r.has_editorial,
        }
    }
}

/// Verified snippet attached to a skill node.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct MatchedSnippetRefJs {
    pub slug: String,
    pub title: String,
    pub verified_at: f64,
}

impl From<MatchedSnippetRef> for MatchedSnippetRefJs {
    fn from(s: MatchedSnippetRef) -> Self {
        Self {
            slug: s.slug,
            title: s.title,
            verified_at: s.verified_at as f64,
        }
    }
}

/// Gap hint toward the next proven proficiency level.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NextLevelGapJs {
    pub target_level: String,
    pub proficiency_needed: u32,
    pub required_items_remaining: u32,
}

impl From<NextLevelGap> for NextLevelGapJs {
    fn from(g: NextLevelGap) -> Self {
        Self {
            target_level: mastery_level_str(g.target_level).to_owned(),
            proficiency_needed: u32::from(g.proficiency_needed),
            required_items_remaining: u32_sat(g.required_items_remaining),
        }
    }
}

/// Sheet attribution metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SheetAttributionJs {
    pub author: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub license: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source_url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub homepage_url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub notice: Option<LocalizedTextJs>,
}

impl From<SheetAttribution> for SheetAttributionJs {
    fn from(a: SheetAttribution) -> Self {
        Self {
            author: a.author,
            license: a.license,
            source_url: a.source_url,
            homepage_url: a.homepage_url,
            notice: a.notice.map(Into::into),
        }
    }
}

/// Derived runtime state of a single item in a problem sheet.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemSheetItemStateJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_key: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_id: Option<String>,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rating: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_label: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_label_en: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_color: Option<String>,
    pub required: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub note: Option<LocalizedTextJs>,
    pub solved: bool,
    pub solved_by_oj: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub solved_at: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub solved_date: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub library_problem_id: Option<String>,
    pub has_editorial: bool,
}

impl From<ProblemSheetItemState> for ProblemSheetItemStateJs {
    fn from(i: ProblemSheetItemState) -> Self {
        Self {
            platform: i.platform,
            problem_key: i.problem_key,
            problem_id: i.problem_id,
            title: i.title,
            url: i.url,
            rating: i.rating.map(i32_sat_i64),
            difficulty_label: i.difficulty_label,
            difficulty_label_en: i.difficulty_label_en,
            difficulty_color: i.difficulty_color,
            required: i.required,
            note: i.note.map(Into::into),
            solved: i.solved,
            solved_by_oj: i.solved_by_oj,
            solved_at: i.solved_at.map(|v| v as f64),
            solved_date: i.solved_date,
            library_problem_id: i.library_problem_id,
            has_editorial: i.has_editorial,
        }
    }
}

/// Derived runtime state of one section in a problem sheet.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemSheetSectionStateJs {
    pub id: String,
    pub name: LocalizedTextJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub description: Option<LocalizedTextJs>,
    pub skill_nodes: Vec<String>,
    pub items: Vec<ProblemSheetItemStateJs>,
    pub total_items: u32,
    pub solved_items: u32,
    pub required_items: u32,
    pub solved_required_items: u32,
    pub optional_items: u32,
    pub solved_optional_items: u32,
    pub completed: bool,
    pub proficiency: u32,
}

impl From<ProblemSheetSectionState> for ProblemSheetSectionStateJs {
    fn from(s: ProblemSheetSectionState) -> Self {
        Self {
            id: s.id,
            name: s.name.into(),
            description: s.description.map(Into::into),
            skill_nodes: s.skill_nodes,
            items: s
                .items
                .into_iter()
                .map(ProblemSheetItemStateJs::from)
                .collect(),
            total_items: u32_sat(s.total_items),
            solved_items: u32_sat(s.solved_items),
            required_items: u32_sat(s.required_items),
            solved_required_items: u32_sat(s.solved_required_items),
            optional_items: u32_sat(s.optional_items),
            solved_optional_items: u32_sat(s.solved_optional_items),
            completed: s.completed,
            proficiency: u32::from(s.proficiency),
        }
    }
}

/// Derived runtime state of a complete problem sheet.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemSheetStateJs {
    pub id: String,
    pub name: LocalizedTextJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub description: Option<LocalizedTextJs>,
    pub source: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub plugin_id: Option<String>,
    pub editable: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub attribution: Option<SheetAttributionJs>,
    pub sections: Vec<ProblemSheetSectionStateJs>,
    pub total_sections: u32,
    pub completed_sections: u32,
    pub total_items: u32,
    pub solved_items: u32,
    pub required_items: u32,
    pub solved_required_items: u32,
    pub completed: bool,
}

impl From<ProblemSheetState> for ProblemSheetStateJs {
    fn from(s: ProblemSheetState) -> Self {
        Self {
            id: s.id,
            name: s.name.into(),
            description: s.description.map(Into::into),
            source: sheet_source_str(s.source).to_owned(),
            plugin_id: s.plugin_id,
            editable: s.editable,
            attribution: s.attribution.map(SheetAttributionJs::from),
            sections: s
                .sections
                .into_iter()
                .map(ProblemSheetSectionStateJs::from)
                .collect(),
            total_sections: u32_sat(s.total_sections),
            completed_sections: u32_sat(s.completed_sections),
            total_items: u32_sat(s.total_items),
            solved_items: u32_sat(s.solved_items),
            required_items: u32_sat(s.required_items),
            solved_required_items: u32_sat(s.solved_required_items),
            completed: s.completed,
        }
    }
}

/// Compact reference to a bound problem sheet section shown on a skill node.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoundSheetSectionRefJs {
    pub sheet_id: String,
    pub sheet_name: LocalizedTextJs,
    pub section_id: String,
    pub section_name: LocalizedTextJs,
    pub total_items: u32,
    pub solved_items: u32,
    pub required_items: u32,
    pub solved_required_items: u32,
}

impl From<BoundSheetSectionRef> for BoundSheetSectionRefJs {
    fn from(b: BoundSheetSectionRef) -> Self {
        Self {
            sheet_id: b.sheet_id,
            sheet_name: b.sheet_name.into(),
            section_id: b.section_id,
            section_name: b.section_name.into(),
            total_items: u32_sat(b.total_items),
            solved_items: u32_sat(b.solved_items),
            required_items: u32_sat(b.required_items),
            solved_required_items: u32_sat(b.solved_required_items),
        }
    }
}

/// Concrete problem-level next-step recommendation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RecommendedProblemJs {
    pub domain_id: String,
    pub sheet_id: String,
    pub sheet_name: LocalizedTextJs,
    pub section_id: String,
    pub section_name: LocalizedTextJs,
    pub node_id: String,
    pub node_name: LocalizedTextJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_key: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_id: Option<String>,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    pub required: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub note: Option<LocalizedTextJs>,
    pub reason: String,
    pub proficiency: u32,
}

impl From<RecommendedProblem> for RecommendedProblemJs {
    fn from(r: RecommendedProblem) -> Self {
        Self {
            domain_id: r.domain_id,
            sheet_id: r.sheet_id,
            sheet_name: r.sheet_name.into(),
            section_id: r.section_id,
            section_name: r.section_name.into(),
            node_id: r.node_id,
            node_name: r.node_name.into(),
            platform: r.platform,
            problem_key: r.problem_key,
            problem_id: r.problem_id,
            title: r.title,
            url: r.url,
            required: r.required,
            note: r.note.map(Into::into),
            reason: match r.reason {
                RecommendationReason::InProgress => "in_progress".to_owned(),
                RecommendationReason::Ready => "ready".to_owned(),
            },
            proficiency: u32::from(r.proficiency),
        }
    }
}

/// Full derived state for one skill tree node.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SkillNodeStateJs {
    pub id: String,
    pub domain: String,
    pub name: LocalizedTextJs,
    pub layer: u32,
    pub prereqs: Vec<String>,
    pub tags: Vec<String>,
    pub level: String,
    pub proven_level: String,
    pub manual_status: String,
    pub self_assessed: bool,
    pub inferred: bool,
    pub recommended_next: bool,
    pub proficiency: u32,
    pub proficiency_source: String,
    pub solves: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub max_difficulty: Option<u32>,
    pub bound_sections: Vec<BoundSheetSectionRefJs>,
    pub verified_snippets: Vec<MatchedSnippetRefJs>,
    pub recent_problems: Vec<MatchedProblemRefJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub next_level_gap: Option<NextLevelGapJs>,
}

impl From<SkillNodeState> for SkillNodeStateJs {
    fn from(n: SkillNodeState) -> Self {
        Self {
            id: n.id,
            domain: n.domain,
            name: n.name.into(),
            layer: n.layer,
            prereqs: n.prereqs,
            tags: n.tags,
            level: mastery_level_str(n.level).to_owned(),
            proven_level: mastery_level_str(n.proven_level).to_owned(),
            manual_status: skill_manual_status_str(n.manual_status).to_owned(),
            self_assessed: n.self_assessed,
            inferred: n.inferred,
            recommended_next: n.recommended_next,
            proficiency: u32::from(n.proficiency),
            proficiency_source: proficiency_source_str(n.proficiency_source).to_owned(),
            solves: u32_sat_u64(n.solves),
            max_difficulty: difficulty_to_js(n.max_difficulty),
            bound_sections: n
                .bound_sections
                .into_iter()
                .map(BoundSheetSectionRefJs::from)
                .collect(),
            verified_snippets: n
                .verified_snippets
                .into_iter()
                .map(MatchedSnippetRefJs::from)
                .collect(),
            recent_problems: n
                .recent_problems
                .into_iter()
                .map(MatchedProblemRefJs::from)
                .collect(),
            next_level_gap: n.next_level_gap.map(NextLevelGapJs::from),
        }
    }
}

/// Historical unlock record for a single tier of an achievement.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AchievementTierUnlockJs {
    pub tier: u32,
    pub threshold: u32,
    pub unlocked_at: f64,
    pub unlocked_date: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub trigger_label: Option<String>,
}

impl From<AchievementTierUnlock> for AchievementTierUnlockJs {
    fn from(u: AchievementTierUnlock) -> Self {
        Self {
            tier: u32::from(u.tier),
            threshold: u32_sat_u64(u.threshold),
            unlocked_at: u.unlocked_at as f64,
            unlocked_date: u.unlocked_date,
            trigger_label: u.trigger_label,
        }
    }
}

/// Derived state for one achievement card.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AchievementStateJs {
    pub id: String,
    pub title: LocalizedTextJs,
    pub description: LocalizedTextJs,
    pub icon: String,
    pub kind: String,
    pub hidden_hint: LocalizedTextJs,
    pub unit: LocalizedTextJs,
    pub tiers: Vec<u32>,
    pub display_tier: u32,
    pub current_tier: u32,
    pub max_tier: u32,
    pub unlocked: bool,
    pub is_new: bool,
    pub current_value: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub next_threshold: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub unlocked_at: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub unlocked_date: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub trigger_label: Option<String>,
    pub tier_unlocks: Vec<AchievementTierUnlockJs>,
}

impl From<AchievementState> for AchievementStateJs {
    fn from(a: AchievementState) -> Self {
        Self {
            id: a.id,
            title: a.title.into(),
            description: a.description.into(),
            icon: a.icon,
            kind: achievement_kind_str(a.kind).to_owned(),
            hidden_hint: a.hidden_hint.into(),
            unit: a.unit.into(),
            tiers: a.tiers.into_iter().map(u32_sat_u64).collect(),
            display_tier: u32::from(a.display_tier),
            current_tier: u32::from(a.current_tier),
            max_tier: u32::from(a.max_tier),
            unlocked: a.unlocked,
            is_new: a.is_new,
            current_value: u32_sat_u64(a.current_value),
            next_threshold: a.next_threshold.map(u32_sat_u64),
            unlocked_at: a.unlocked_at.map(|v| v as f64),
            unlocked_date: a.unlocked_date,
            trigger_label: a.trigger_label,
            tier_unlocks: a
                .tier_unlocks
                .into_iter()
                .map(AchievementTierUnlockJs::from)
                .collect(),
        }
    }
}

/// Summary of a newly unlocked achievement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NewlyUnlockedAchievementJs {
    pub id: String,
    pub title: LocalizedTextJs,
    pub tier: u32,
    pub display_tier: u32,
    pub kind: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub trigger_label: Option<String>,
}

impl From<NewlyUnlockedAchievement> for NewlyUnlockedAchievementJs {
    fn from(n: NewlyUnlockedAchievement) -> Self {
        Self {
            id: n.id,
            title: n.title.into(),
            tier: u32::from(n.tier),
            display_tier: u32::from(n.display_tier),
            kind: achievement_kind_str(n.kind).to_owned(),
            trigger_label: n.trigger_label,
        }
    }
}

/// High-level summary of all achievements.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AchievementSummaryJs {
    pub total_count: u32,
    pub unlocked_count: u32,
    pub earned_tiers: u32,
    pub total_tiers: u32,
    pub unread_count: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub latest_unlocked_id: Option<String>,
}

impl From<AchievementSummary> for AchievementSummaryJs {
    fn from(s: AchievementSummary) -> Self {
        Self {
            total_count: u32_sat(s.total_count),
            unlocked_count: u32_sat(s.unlocked_count),
            earned_tiers: u32_sat(s.earned_tiers),
            total_tiers: u32_sat(s.total_tiers),
            unread_count: u32_sat(s.unread_count),
            latest_unlocked_id: s.latest_unlocked_id,
        }
    }
}

/// Complete training progression payload.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingProgressionJs {
    pub active_preset_id: String,
    pub active_preset_name: LocalizedTextJs,
    pub available_presets: Vec<ProgressionPresetOptionJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub fallback_notice: Option<LocalizedTextJs>,
    pub tree_summary: SkillTreeSummaryJs,
    pub domains: Vec<SkillDomainStateJs>,
    pub nodes: Vec<SkillNodeStateJs>,
    pub recommended_next_ids: Vec<String>,
    pub recommended_problems: Vec<RecommendedProblemJs>,
    pub sheets: Vec<ProblemSheetStateJs>,
    pub achievement_summary: AchievementSummaryJs,
    pub achievements: Vec<AchievementStateJs>,
    pub newly_unlocked: Vec<NewlyUnlockedAchievementJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub warnings: Vec<ConfigFileIssueJs>,
}

impl From<TrainingProgression> for TrainingProgressionJs {
    fn from(p: TrainingProgression) -> Self {
        Self {
            active_preset_id: p.active_preset_id,
            active_preset_name: p.active_preset_name.into(),
            available_presets: p
                .available_presets
                .into_iter()
                .map(ProgressionPresetOptionJs::from)
                .collect(),
            fallback_notice: p.fallback_notice.map(Into::into),
            tree_summary: SkillTreeSummaryJs::from(p.tree_summary),
            domains: p
                .domains
                .into_iter()
                .map(SkillDomainStateJs::from)
                .collect(),
            nodes: p.nodes.into_iter().map(SkillNodeStateJs::from).collect(),
            recommended_next_ids: p.recommended_next_ids,
            recommended_problems: p
                .recommended_problems
                .into_iter()
                .map(RecommendedProblemJs::from)
                .collect(),
            sheets: p
                .sheets
                .into_iter()
                .map(ProblemSheetStateJs::from)
                .collect(),
            achievement_summary: AchievementSummaryJs::from(p.achievement_summary),
            achievements: p
                .achievements
                .into_iter()
                .map(AchievementStateJs::from)
                .collect(),
            newly_unlocked: p
                .newly_unlocked
                .into_iter()
                .map(NewlyUnlockedAchievementJs::from)
                .collect(),
            warnings: p.warnings.iter().map(ConfigFileIssueJs::from).collect(),
        }
    }
}

/// Result of progression read & mutation endpoints (`trainingProgressionAsync`,
/// `trainingSkillSet`, `trainingDomainSkillSet`, `trainingSheet*`).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingProgressionResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub progression: Option<TrainingProgressionJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub config_issue: Option<ConfigFileIssueJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl TrainingProgressionResultJs {
    pub fn ok(progression: TrainingProgressionJs) -> Self {
        Self {
            ok: true,
            progression: Some(progression),
            config_issue: None,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            progression: None,
            config_issue: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }

    pub fn from_sync_error(err: &SyncError) -> Self {
        match err {
            SyncError::ConfigFile(issue) => Self {
                ok: false,
                progression: None,
                config_issue: Some(ConfigFileIssueJs::from(issue)),
                error: Some(err.to_string()),
                code: Some("invalid_config".to_owned()),
            },
            _ => Self::err("sync_error", err.to_string()),
        }
    }
}

/// Input payload for `trainingSheetToggleAc`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ToggleSheetItemAcRequestJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_key: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    pub solved: bool,
}

impl From<ToggleSheetItemAcRequestJs> for ToggleSheetItemAcRequest {
    fn from(r: ToggleSheetItemAcRequestJs) -> Self {
        Self {
            platform: r.platform,
            problem_key: r.problem_key,
            problem_id: r.problem_id,
            title: r.title,
            url: r.url,
            solved: r.solved,
        }
    }
}

/// Input payload for `trainingSheetCreate`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CreateWorkspaceSheetRequestJs {
    pub id: String,
    pub name: LocalizedTextJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub description: Option<LocalizedTextJs>,
}

/// Input payload for `trainingSheetUpsertSection`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemSheetSectionInputJs {
    pub id: String,
    pub name: LocalizedTextJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub description: Option<LocalizedTextJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub skill_nodes: Vec<String>,
}

impl From<ProblemSheetSectionInputJs> for ProblemSheetSectionDef {
    fn from(s: ProblemSheetSectionInputJs) -> Self {
        Self {
            id: s.id,
            name: s.name.into(),
            description: s.description.map(Into::into),
            skill_nodes: s.skill_nodes,
            items: Vec::new(),
        }
    }
}

/// Input payload for `trainingSheetAddItem`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemSheetItemInputJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_key: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rating: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub required: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub note: Option<LocalizedTextJs>,
}

impl From<ProblemSheetItemInputJs> for ProblemSheetItemDef {
    fn from(i: ProblemSheetItemInputJs) -> Self {
        Self {
            platform: i.platform,
            problem_key: i.problem_key,
            problem_id: i.problem_id,
            title: i.title,
            url: i.url,
            rating: i.rating.map(i64::from),
            required: i.required,
            note: i.note.map(Into::into),
        }
    }
}

// ---- Training Practice, Bindings, Upsolve & Recent Official Contests -------------------

/// Typed VP session embedded inside [`PracticeVpGroupJs`].
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeVpSessionJs {
    pub id: String,
    pub contest_id: String,
    pub contest_title: String,
    pub team_name: String,
    pub started_at: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ended_at: Option<f64>,
    pub elapsed_seconds: f64,
    pub apply_freeze: bool,
    pub rule_set: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub final_rank: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub final_medal: Option<String>,
    pub solved_count: u32,
    pub penalty_minutes: f64,
}

impl From<VpSession> for PracticeVpSessionJs {
    fn from(s: VpSession) -> Self {
        Self {
            id: s.id,
            contest_id: s.contest_id,
            contest_title: s.contest_title,
            team_name: s.team_name,
            started_at: s.started_at as f64,
            ended_at: s.ended_at.map(|v| v as f64),
            elapsed_seconds: s.elapsed_seconds as f64,
            apply_freeze: s.apply_freeze,
            rule_set: s.rule_set.as_str().to_owned(),
            final_rank: s.final_rank.map(u32_sat),
            final_medal: s.final_medal.map(|m| m.as_str().to_owned()),
            solved_count: s.solved_count,
            penalty_minutes: s.penalty_minutes as f64,
        }
    }
}

/// One problem inside a VP'd contest group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeBoardProblemJs {
    pub key: String,
    pub label: String,
    pub index: u32,
    pub status: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub solved_count: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_key: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rating: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_label: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_label_en: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_color: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<u32>,
    pub manual_binding: bool,
    pub vp_status: String,
}

impl From<PracticeBoardProblem> for PracticeBoardProblemJs {
    fn from(p: PracticeBoardProblem) -> Self {
        Self {
            key: p.key,
            label: p.label,
            index: u32_sat(p.index),
            status: training_status_str(p.status).to_owned(),
            solved_count: p.solved_count.map(u32_sat),
            url: p.url,
            platform: p.platform,
            problem_key: p.problem_key,
            title: p.title,
            rating: p.rating.map(i32_sat_i64),
            difficulty_label: p.difficulty_label,
            difficulty_label_en: p.difficulty_label_en,
            difficulty_color: p.difficulty_color,
            difficulty: difficulty_to_js(p.difficulty),
            manual_binding: p.manual_binding,
            vp_status: training_status_str(p.vp_status).to_owned(),
        }
    }
}

/// One VP'd contest group in `PracticeViewJs`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeVpGroupJs {
    pub contest_id: String,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub short_title: Option<String>,
    pub session: PracticeVpSessionJs,
    pub active: bool,
    pub duration_seconds: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub final_rank: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub final_medal: Option<String>,
    pub done: u32,
    pub total: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub binding_url: Option<String>,
    pub problems: Vec<PracticeBoardProblemJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub in_contest_ac: Vec<PracticeBoardProblemJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub removed: Vec<PracticeBoardProblemJs>,
    pub updated_at: f64,
}

impl From<PracticeVpGroup> for PracticeVpGroupJs {
    fn from(g: PracticeVpGroup) -> Self {
        Self {
            contest_id: g.contest_id,
            title: g.title,
            short_title: g.short_title,
            session: PracticeVpSessionJs::from(g.session),
            active: g.active,
            duration_seconds: g.duration_seconds as f64,
            final_rank: g.final_rank.map(u32_sat),
            final_medal: g.final_medal.map(board_medal_str),
            done: u32_sat(g.done),
            total: u32_sat(g.total),
            binding_url: g.binding_url,
            problems: g
                .problems
                .into_iter()
                .map(PracticeBoardProblemJs::from)
                .collect(),
            in_contest_ac: g
                .in_contest_ac
                .into_iter()
                .map(PracticeBoardProblemJs::from)
                .collect(),
            removed: g
                .removed
                .into_iter()
                .map(PracticeBoardProblemJs::from)
                .collect(),
            updated_at: g.updated_at as f64,
        }
    }
}

/// One problem in 做题 (loose or inside an official contest group).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeLogItemJs {
    pub key: String,
    pub platform: String,
    pub problem_key: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub library_problem_id: Option<String>,
    pub status: String,
    pub added_at: f64,
    pub updated_at: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub contest_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub contest_name: Option<String>,
}

impl From<PracticeLogItem> for PracticeLogItemJs {
    fn from(it: PracticeLogItem) -> Self {
        Self {
            key: it.key,
            platform: it.platform,
            problem_key: it.problem_key,
            title: it.title,
            url: it.url,
            difficulty: difficulty_to_js(it.difficulty),
            library_problem_id: it.library_problem_id,
            status: training_status_str(it.status).to_owned(),
            added_at: it.added_at as f64,
            updated_at: it.updated_at as f64,
            contest_id: it.contest_id,
            contest_name: it.contest_name,
        }
    }
}

/// One official OJ contest imported for upsolving.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeContestGroupJs {
    pub key: String,
    pub platform: String,
    pub contest_id: String,
    pub title: String,
    pub done: u32,
    pub total: u32,
    pub problems: Vec<PracticeLogItemJs>,
    pub updated_at: f64,
}

impl From<PracticeContestGroup> for PracticeContestGroupJs {
    fn from(c: PracticeContestGroup) -> Self {
        Self {
            key: c.key,
            platform: c.platform,
            contest_id: c.contest_id,
            title: c.title,
            done: u32_sat(c.done),
            total: u32_sat(c.total),
            problems: c
                .problems
                .into_iter()
                .map(PracticeLogItemJs::from)
                .collect(),
            updated_at: c.updated_at as f64,
        }
    }
}

/// Derived contest grouping metadata for a loose CF/AtCoder problem.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct DerivedContestJs {
    pub key: String,
    pub platform: String,
    pub contest_id: String,
    pub title: String,
}

impl From<DerivedContest> for DerivedContestJs {
    fn from(d: DerivedContest) -> Self {
        Self {
            key: d.key,
            platform: d.platform,
            contest_id: d.contest_id,
            title: d.title,
        }
    }
}

/// One user-defined custom 做题 group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeCustomGroupJs {
    pub name: String,
    pub keys: Vec<String>,
}

impl From<PracticeGroup> for PracticeCustomGroupJs {
    fn from(g: PracticeGroup) -> Self {
        Self {
            name: g.name,
            keys: g.keys,
        }
    }
}

/// Complete payload for `训练 → 做题`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeViewJs {
    pub vp_groups: Vec<PracticeVpGroupJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub contest_groups: Vec<PracticeContestGroupJs>,
    pub loose: Vec<PracticeLogItemJs>,
    pub done: Vec<PracticeLogItemJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub derived_contests: BTreeMap<String, DerivedContestJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub custom_groups: Vec<PracticeCustomGroupJs>,
}

impl From<PracticeView> for PracticeViewJs {
    fn from(v: PracticeView) -> Self {
        Self {
            vp_groups: v
                .vp_groups
                .into_iter()
                .map(PracticeVpGroupJs::from)
                .collect(),
            contest_groups: v
                .contest_groups
                .into_iter()
                .map(PracticeContestGroupJs::from)
                .collect(),
            loose: v.loose.into_iter().map(PracticeLogItemJs::from).collect(),
            done: v.done.into_iter().map(PracticeLogItemJs::from).collect(),
            derived_contests: v
                .derived_contests
                .into_iter()
                .map(|(k, val)| (k, DerivedContestJs::from(val)))
                .collect(),
            custom_groups: v
                .custom_groups
                .into_iter()
                .map(PracticeCustomGroupJs::from)
                .collect(),
        }
    }
}

/// Result of `trainingPractice` / `trainingPracticeAsync`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingPracticeResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub view: Option<PracticeViewJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl TrainingPracticeResultJs {
    pub fn ok(view: PracticeViewJs) -> Self {
        Self {
            ok: true,
            view: Some(view),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            view: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One bound problem entry in [`ContestBindingViewJs`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestBindingProblemJs {
    pub key: String,
    pub label: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_key: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    pub manual_binding: bool,
}

impl From<ContestBindingProblem> for ContestBindingProblemJs {
    fn from(p: ContestBindingProblem) -> Self {
        Self {
            key: p.key,
            label: p.label,
            url: p.url,
            platform: p.platform,
            problem_key: p.problem_key,
            title: p.title,
            manual_binding: p.manual_binding,
        }
    }
}

/// Scoped binding metadata for a single board contest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestBindingViewJs {
    pub contest_id: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub binding_url: Option<String>,
    pub problems: Vec<ContestBindingProblemJs>,
}

impl From<ContestBindingView> for ContestBindingViewJs {
    fn from(v: ContestBindingView) -> Self {
        Self {
            contest_id: v.contest_id,
            binding_url: v.binding_url,
            problems: v
                .problems
                .into_iter()
                .map(ContestBindingProblemJs::from)
                .collect(),
        }
    }
}

/// Result of `trainingContestBindingAsync`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingContestBindingResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub binding: Option<ContestBindingViewJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl TrainingContestBindingResultJs {
    pub fn ok(binding: Option<ContestBindingViewJs>) -> Self {
        Self {
            ok: true,
            binding,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            binding: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Input payload for `trainingPracticeGroupsEdit`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeGroupsEditJs {
    /// `"create" | "rename" | "delete" | "move"`.
    pub op: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub name: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub to: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub keys: Vec<String>,
}

/// Result of `trainingPracticeGroupsEdit`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeGroupsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub groups: Vec<PracticeCustomGroupJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticeGroupsResultJs {
    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            groups: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One OJ problem bound to a board label.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoundProblemJs {
    pub url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub manual: bool,
}

impl From<&BoundProblem> for BoundProblemJs {
    fn from(b: &BoundProblem) -> Self {
        Self {
            url: b.url.clone(),
            platform: b.platform.clone(),
            id: b.id.clone(),
            manual: b.manual,
        }
    }
}

/// Persisted OJ contest binding for a board contest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestBindingJs {
    pub url: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub problems: BTreeMap<String, BoundProblemJs>,
}

impl From<&ContestBinding> for ContestBindingJs {
    fn from(b: &ContestBinding) -> Self {
        Self {
            url: b.url.clone(),
            problems: b
                .problems
                .iter()
                .map(|(k, v)| (k.clone(), BoundProblemJs::from(v)))
                .collect(),
        }
    }
}

/// Match report returned by `trainingBindContest`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BindContestReportJs {
    pub matched: u32,
    pub total: u32,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub unmatched_labels: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub binding: Option<ContestBindingJs>,
}

impl From<BindContestResult> for BindContestReportJs {
    fn from(r: BindContestResult) -> Self {
        Self {
            matched: u32_sat(r.matched),
            total: u32_sat(r.total),
            unmatched_labels: r.unmatched_labels,
            binding: r.binding.as_ref().map(ContestBindingJs::from),
        }
    }
}

/// Result of `trainingBindContest`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BindContestResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<BindContestReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BindContestResultJs {
    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `trainingBindProblem`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BindProblemResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub binding: Option<ContestBindingJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BindProblemResultJs {
    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            binding: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Payload of `trainingImportContestUpsolve`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ImportContestUpsolveDataJs {
    pub key: String,
    pub platform: String,
    pub contest_id: String,
    pub contest_name: String,
    pub imported: u32,
    pub skipped: u32,
}

impl From<ImportContestUpsolveResult> for ImportContestUpsolveDataJs {
    fn from(r: ImportContestUpsolveResult) -> Self {
        Self {
            key: r.key,
            platform: r.platform,
            contest_id: r.contest_id,
            contest_name: r.contest_name,
            imported: u32_sat(r.imported),
            skipped: u32_sat(r.skipped),
        }
    }
}

/// Result of `trainingImportContestUpsolve`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ImportContestUpsolveResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub result: Option<ImportContestUpsolveDataJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl ImportContestUpsolveResultJs {
    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            result: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One unsolved problem inside a recent official OJ contest (mirrors `xcpc_sync::RecentContestProblem`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RecentContestProblemJs {
    pub platform: String,
    pub problem_key: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_index: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rating: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_label: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_label_en: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_color: Option<String>,
    pub attempt_count: u32,
    pub already_in_practice: bool,
}

impl From<RecentContestProblem> for RecentContestProblemJs {
    fn from(p: RecentContestProblem) -> Self {
        Self {
            platform: p.platform,
            problem_key: p.problem_key,
            problem_index: p.problem_index,
            title: p.title,
            url: p.url,
            rating: p.rating.map(i32_sat_i64),
            difficulty_label: p.difficulty_label,
            difficulty_label_en: p.difficulty_label_en,
            difficulty_color: p.difficulty_color,
            attempt_count: u32_sat_u64(p.attempt_count),
            already_in_practice: p.already_in_practice,
        }
    }
}

/// One recent official OJ contest with unsolved problems (mirrors `xcpc_sync::RecentOfficialContest`).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RecentOfficialContestJs {
    pub platform: String,
    pub contest_id: String,
    pub contest_name: String,
    pub at: f64,
    pub date: String,
    pub solved_count: u32,
    pub unsolved_count: u32,
    pub unsolved_problems: Vec<RecentContestProblemJs>,
}

impl From<RecentOfficialContest> for RecentOfficialContestJs {
    fn from(c: RecentOfficialContest) -> Self {
        Self {
            platform: c.platform,
            contest_id: c.contest_id,
            contest_name: c.contest_name,
            at: c.at as f64,
            date: c.date,
            solved_count: u32_sat(c.solved_count),
            unsolved_count: u32_sat(c.unsolved_count),
            unsolved_problems: c
                .unsolved_problems
                .into_iter()
                .map(RecentContestProblemJs::from)
                .collect(),
        }
    }
}

/// Result of `trainingRecentOfficialContests`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RecentOfficialContestsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub contests: Vec<RecentOfficialContestJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl RecentOfficialContestsResultJs {
    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            contests: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

// ---- Enum string conversions -----------------------------------------------------------

fn training_status_str(s: TrainingStatus) -> &'static str {
    match s {
        TrainingStatus::None => "none",
        TrainingStatus::Todo => "todo",
        TrainingStatus::Attempted => "attempted",
        TrainingStatus::Ac => "ac",
    }
}

fn mastery_level_str(l: MasteryLevel) -> &'static str {
    match l {
        MasteryLevel::Untouched => "untouched",
        MasteryLevel::Learning => "learning",
        MasteryLevel::Novice => "novice",
        MasteryLevel::Familiar => "familiar",
        MasteryLevel::Proficient => "proficient",
    }
}

fn skill_manual_status_str(s: SkillManualStatus) -> &'static str {
    match s {
        SkillManualStatus::Auto => "auto",
        SkillManualStatus::Learning => "learning",
        SkillManualStatus::Proficient => "proficient",
    }
}

fn proficiency_source_str(s: ProficiencySource) -> &'static str {
    match s {
        ProficiencySource::None => "none",
        ProficiencySource::Sheet => "sheet",
        ProficiencySource::Tags => "tags",
        ProficiencySource::Snippet => "snippet",
    }
}

fn sheet_source_str(s: SheetSourceKind) -> &'static str {
    match s {
        SheetSourceKind::Builtin => "builtin",
        SheetSourceKind::Plugin => "plugin",
        SheetSourceKind::Workspace => "workspace",
    }
}

fn achievement_kind_str(k: AchievementKind) -> &'static str {
    match k {
        AchievementKind::Tiered => "tiered",
        AchievementKind::Highlight => "highlight",
        AchievementKind::Hidden => "hidden",
    }
}

fn board_medal_str(m: BoardMedal) -> String {
    m.as_str().to_owned()
}

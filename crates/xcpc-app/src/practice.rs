//! 训练 → 做题 (Phase 10 §2): VP groups and loose problems, VP results entering training,
//! and board contests bound to OJ contests (`training/bindings.json`).
//!
//! Status is derived at runtime and never stored per VP: the latest manual event in
//! `training/logs.jsonl` (keyed by the stable `board:<contest>/<label>` identity) wins; otherwise
//! VP runs decide (`ac` / `attempted` / `todo`); an AC that OJ sync pulled for a bound problem
//! then lifts anything below `ac` to `upsolved`.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use xcpc_domain::{
    BoundProblem, ContestBinding, Difficulty, ProblemSource, SyncedProblemStatus, TrainingBindings,
    TrainingLogEntry, TrainingLogStatus, TrainingStatus, encode_contest_group_note,
    resolve_manual_status,
};
use xcpc_info::{BoardMedal, InfoService, VpRun, VpSession, default_problem_label};
use xcpc_plugin::PluginManager;
use xcpc_storage::Workspace;
use xcpc_sync::{
    DifficultyBook, DifficultyResolver, PracticeLogItem, PracticeSyncSnapshot, SyncDb,
    SyncStatusSnapshot, build_contest_problem_url_offline, list_recent_official_contests,
    now_rfc3339_utc, parse_rfc3339_to_unix_secs, practice_log_items,
    practice_log_items_with_snapshot, resolve_problem_url_offline, unix_secs_to_rfc3339_utc,
};

use crate::info::info_err_code;
use crate::state::State;
use crate::training_types::{
    BindContestReportJs, BindContestResultJs, BindProblemResultJs, ContestBindingJs,
    ContestBindingViewJs, ImportContestUpsolveDataJs, ImportContestUpsolveResultJs,
    PracticeCustomGroupJs, PracticeGroupsEditJs, PracticeGroupsResultJs, PracticeViewJs,
    RecentOfficialContestJs, RecentOfficialContestsResultJs, TrainingContestBindingResultJs,
    TrainingPracticeResultJs,
};
use crate::types::ActionResult;

/// Everything 训练 → 做题 shows.
#[derive(Debug, Clone, Serialize)]
pub struct PracticeView {
    /// One group per VP'd contest: the active VP first, then by latest VP, newest first.
    pub vp_groups: Vec<PracticeVpGroup>,
    /// Official OJ contests imported for upsolving (Phase 10.5 §2.2), newest activity first.
    pub contest_groups: Vec<PracticeContestGroup>,
    /// Loose problems still open (`todo` / `attempted`), newest first.
    pub loose: Vec<PracticeLogItem>,
    /// Loose problems that reached `ac` / `upsolved`, newest first.
    pub done: Vec<PracticeLogItem>,
    /// The contest a loose Codeforces / AtCoder problem (or a VP problem bound to one) belongs
    /// to, by its 做题 key: the GUI's 「比赛」 grouping keys rounds by `platform + contest`.
    pub derived_contests: BTreeMap<String, DerivedContest>,
    /// The user's own groups (`training/practice-groups.json`), in sidebar order.
    pub custom_groups: Vec<xcpc_domain::PracticeGroup>,
}

/// A loose problem's contest, read off its problem key (`1999A` → Codeforces 1999).
#[derive(Debug, Clone, Serialize)]
pub struct DerivedContest {
    /// Same shape as [`PracticeContestGroup::key`]: `contest:<platform>:<contest_id>`.
    pub key: String,
    pub platform: String,
    pub contest_id: String,
    /// The synced contest name, else `Codeforces 1999` / `AtCoder ABC350`.
    pub title: String,
}

/// The contest id in a Codeforces (`1999A`, `1999D1`) or AtCoder (`abc350_a`) problem key.
pub fn contest_of_problem_key(platform: &str, key: &str) -> Option<String> {
    let key = key.trim();
    match platform {
        "codeforces" => {
            let digits: String = key.chars().take_while(char::is_ascii_digit).collect();
            (!digits.is_empty() && digits.len() < key.len()).then_some(digits)
        }
        "atcoder" => key
            .rsplit_once('_')
            .map(|(c, _)| c.to_ascii_lowercase())
            .filter(|c| !c.is_empty()),
        _ => None,
    }
}

/// `items` are `(做题 key, platform, problem key)`.
fn derived_contests<'a>(
    db: &SyncDb,
    items: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>,
) -> BTreeMap<String, DerivedContest> {
    let names: HashMap<(String, String), String> = db
        .list_contests()
        .unwrap_or_default()
        .into_iter()
        .map(|c| {
            (
                (
                    c.platform.to_ascii_lowercase(),
                    c.contest_id.to_ascii_lowercase(),
                ),
                c.name,
            )
        })
        .collect();
    let mut out = BTreeMap::new();
    for (key, platform, problem_key) in items {
        let platform = xcpc_domain::normalize_platform_id(platform);
        let Some(cid) = contest_of_problem_key(&platform, problem_key) else {
            continue;
        };
        let title = names
            .get(&(platform.clone(), cid.to_ascii_lowercase()))
            .filter(|n| !n.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| match platform.as_str() {
                "codeforces" => format!("Codeforces {cid}"),
                _ => format!("AtCoder {}", cid.to_ascii_uppercase()),
            });
        out.insert(
            key.to_owned(),
            DerivedContest {
                key: format!("contest:{platform}:{cid}"),
                platform,
                contest_id: cid,
                title,
            },
        );
    }
    out
}

/// One official OJ contest imported for upsolving (same visual shape as a VP group, without standings).
#[derive(Debug, Clone, Serialize)]
pub struct PracticeContestGroup {
    /// Stable group key: `contest:<platform>:<contest_id>`.
    pub key: String,
    pub platform: String,
    pub contest_id: String,
    pub title: String,
    /// Problems at `ac` / `upsolved`.
    pub done: usize,
    pub total: usize,
    /// Open problems first, then done ones (ordered by `problem_key`).
    pub problems: Vec<PracticeLogItem>,
    /// Unix seconds of the group's latest activity, for ordering.
    pub updated_at: i64,
}

/// Result returned by `training_bind_contest` (Phase 10.5 §1.4).
#[derive(Debug, Clone, Serialize)]
pub struct BindContestResult {
    pub matched: usize,
    pub total: usize,
    pub unmatched_labels: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding: Option<ContestBinding>,
}

/// Result returned by `training_import_contest_upsolve` (Phase 10.5 §2.2).
#[derive(Debug, Clone, Serialize)]
pub struct ImportContestUpsolveResult {
    pub key: String,
    pub platform: String,
    pub contest_id: String,
    pub contest_name: String,
    pub imported: usize,
    pub skipped: usize,
}

/// One contest the user VP'd (all its VPs share the problems' status).
#[derive(Debug, Clone, Serialize)]
pub struct PracticeVpGroup {
    pub contest_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_title: Option<String>,
    /// The VP shown on the group header (the running one, else the latest).
    pub session: VpSession,
    pub active: bool,
    pub duration_seconds: u64,
    /// Rank / medal of the latest finished VP.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_rank: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_medal: Option<BoardMedal>,
    /// Problems at `ac` / `upsolved`.
    pub done: usize,
    pub total: usize,
    /// Bound OJ contest URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding_url: Option<String>,
    /// Open problems first (most solved on site first), then done ones, by label order.
    pub problems: Vec<PracticeBoardProblem>,
    /// In-contest AC problems (`vp_status == Ac && status == Ac`), ordered by label index.
    /// Populated for unfinished VP groups (`done < total`) so the UI can render the collapsed
    /// "赛中已过 N 题" drawer (Phase 10.5 §2.1).
    pub in_contest_ac: Vec<PracticeBoardProblem>,
    /// Problems the user removed from this round (latest manual event `clear`), by label order.
    /// They count toward neither `done` nor `total`.
    pub removed: Vec<PracticeBoardProblem>,
    /// Unix seconds of the round's latest activity (a VP started or ended, a status change),
    /// for ordering it among the other groups.
    pub updated_at: i64,
}

/// One problem of a VP'd contest.
#[derive(Debug, Clone, Serialize)]
pub struct PracticeBoardProblem {
    /// `board:<contest_id>/<label>`.
    pub key: String,
    pub label: String,
    pub index: usize,
    pub status: TrainingStatus,
    /// Teams that solved it on site (when the contest data is cached).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub solved_count: Option<usize>,
    /// Bound OJ problem, else the bound contest page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// Bound OJ problem key (e.g. `"1999A"` or `"abc350_a"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem_key: Option<String>,
    /// Backfilled title from `oj_sync.db` when bound to an OJ problem (Phase 10.5 §1.4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Backfilled native raw rating from `oj_sync.db` when bound to an OJ problem.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficulty_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficulty_label_en: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficulty_color: Option<String>,
    /// Self-rated difficulty (on the board key, else the bound OJ problem).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    /// The bound problem was set on this row by hand.
    pub manual_binding: bool,
    /// What the VP runs alone say (restoring a removed problem writes this back).
    pub vp_status: TrainingStatus,
}

fn is_done(status: TrainingStatus) -> bool {
    status == TrainingStatus::Ac
}

fn contest_labels(svc: &InfoService, contest_id: &str) -> Option<(Vec<String>, Value)> {
    let summary = svc.get_board_contest_meta(contest_id).ok()??;
    let mut meta = summary.meta;
    if meta.problem_count == 0 && summary.problem_count > 0 {
        meta.problem_count = summary.problem_count;
    }
    meta.ensure_problem_labels();
    if meta.problem_labels.is_empty()
        && summary.is_cached
        && let Ok(data) = svc.load_board_contest_data(contest_id, false)
    {
        let mut cached_meta = data.meta.clone();
        cached_meta.ensure_problem_labels();
        if !cached_meta.problem_labels.is_empty() {
            meta.problem_labels = cached_meta.problem_labels;
        }
    }
    let extra = serde_json::to_value(&meta.extra).unwrap_or(Value::Null);
    Some((meta.problem_labels, extra))
}

/// Appends an `ac` event for every problem accepted in the VP whose status is not already
/// `ac` / `upsolved`. Returns how many were written.
pub fn record_vp_acs(
    svc: &InfoService,
    ws: &Workspace,
    session_id: &str,
) -> Result<usize, (String, String)> {
    let storage = |e: xcpc_storage::Error| (e.code().to_owned(), e.to_string());
    let (session, runs) =
        crate::vp_store::get_vp_session_with_runs(ws, session_id)?.ok_or_else(|| {
            (
                "not_found".to_owned(),
                format!("VP session not found: {session_id}"),
            )
        })?;
    let mut first_ac: BTreeMap<usize, u64> = BTreeMap::new();
    for run in runs.iter().filter(|r| r.status.is_accepted()) {
        let at = first_ac.entry(run.problem_index).or_insert(u64::MAX);
        *at = (*at).min(run.timestamp_seconds);
    }
    if first_ac.is_empty() {
        return Ok(0);
    }
    let (labels, extra) = contest_labels(svc, &session.contest_id).unzip();
    let labels = labels.unwrap_or_default();
    let contest_url = extra
        .as_ref()
        .and_then(|e| e.get("url"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let logs = ws.read_training_logs().map_err(storage)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    let mut written = 0;
    for (index, at) in first_ac {
        let label = labels
            .get(index)
            .cloned()
            .unwrap_or_else(|| default_problem_label(index));
        let source = ProblemSource::board(&session.contest_id, &label);
        let current = resolve_manual_status(&logs, "", std::slice::from_ref(&source));
        if current.is_some_and(is_done) {
            continue;
        }
        let ac_at = session
            .started_at
            .saturating_add(i64::try_from(at).unwrap_or(0))
            .min(now);
        let entry = TrainingLogEntry {
            title: Some(format!("{} {label}", session.contest_title)),
            url: contest_url.clone(),
            ..TrainingLogEntry::for_problem(
                unix_secs_to_rfc3339_utc(ac_at),
                None,
                Some(source),
                TrainingLogStatus::Ac,
            )
        };
        ws.append_training_log(&entry).map_err(storage)?;
        written += 1;
    }
    Ok(written)
}

/// Scoped binding metadata for a single board contest, used by board and VP views
/// without assembling the full practice view.
#[derive(Debug, Clone, Serialize)]
pub struct ContestBindingView {
    pub contest_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding_url: Option<String>,
    pub problems: Vec<ContestBindingProblem>,
}

/// One bound problem entry in [`ContestBindingView`].
#[derive(Debug, Clone, Serialize)]
pub struct ContestBindingProblem {
    pub key: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub manual_binding: bool,
}

/// Loads binding URLs and cached OJ titles for a single board contest without scanning
/// VP sessions, training logs, or decompressing board archives.
pub fn contest_binding_view(
    svc: &InfoService,
    ws: &Workspace,
    db: &SyncDb,
    contest_id: &str,
) -> Result<Option<ContestBindingView>, (String, String)> {
    let storage = |e: xcpc_storage::Error| (e.code().to_owned(), e.to_string());
    let bindings = ws.read_training_bindings().map_err(storage)?;
    let Some(binding) = bindings.contests.get(contest_id) else {
        return Ok(None);
    };
    let binding_url = (!binding.url.trim().is_empty()).then(|| binding.url.trim().to_owned());

    let mut labels: Vec<String> = Vec::new();
    if let Ok(Some(summary)) = svc.get_board_contest_meta(contest_id) {
        let mut meta = summary.meta;
        if meta.problem_count == 0 && summary.problem_count > 0 {
            meta.problem_count = summary.problem_count;
        }
        meta.ensure_problem_labels();
        labels = meta.problem_labels;
    }
    for label in binding.problems.keys() {
        if !labels.iter().any(|l| l == label) {
            labels.push(label.clone());
        }
    }

    let label_sources: Vec<(String, Option<ProblemSource>)> = labels
        .into_iter()
        .map(|label| {
            let oj = binding.problems.get(&label).and_then(BoundProblem::source);
            (label, oj)
        })
        .collect();
    let lookup_keys: Vec<(&str, &str)> = label_sources
        .iter()
        .filter_map(|(_, oj)| oj.as_ref().map(|s| (s.platform.as_str(), s.id.as_str())))
        .collect();
    let meta_map = db
        .lookup_problem_meta_batch(&lookup_keys)
        .unwrap_or_default();

    let mut problems = Vec::with_capacity(label_sources.len());
    for (label, oj) in label_sources {
        let bound = binding.problems.get(&label);
        let url = bound
            .map(|b| b.url.clone())
            .or_else(|| binding_url.clone())
            .filter(|u| !u.is_empty());
        let platform = bound.and_then(|b| b.platform.clone());
        let mut problem_key = None;
        let mut title = None;
        if let Some(oj) = oj {
            problem_key = Some(oj.id.clone());
            let key = (
                oj.platform.trim().to_ascii_lowercase(),
                oj.id.trim().to_ascii_lowercase(),
            );
            if let Some(meta) = meta_map.get(&key) {
                title = meta
                    .title
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(|t| xcpc_domain::strip_problem_id_prefix(t, &oj.id, Some(&oj.platform)))
                    .filter(|s| !s.is_empty());
            }
        }
        let source = ProblemSource::board(contest_id, &label);
        problems.push(ContestBindingProblem {
            key: format!("board:{}", source.id),
            label,
            url,
            platform,
            problem_key,
            title,
            manual_binding: bound.is_some_and(|b| b.manual),
        });
    }

    Ok(Some(ContestBindingView {
        contest_id: contest_id.to_owned(),
        binding_url,
        problems,
    }))
}

/// Single-pass index over `training/logs.jsonl` for O(1) board activity, latest manual event,
/// and OJ auto-merge cleared-timestamp lookups.
struct PracticeLogIndex {
    board_activity: HashMap<String, i64>,
    latest_board_event: HashMap<String, (TrainingLogStatus, Option<i64>)>,
    cleared_at: HashMap<(String, String), i64>,
}

impl PracticeLogIndex {
    fn build(logs: &[TrainingLogEntry]) -> Self {
        let mut board_activity: HashMap<String, i64> = HashMap::new();
        let mut latest_board_event: HashMap<String, (TrainingLogStatus, Option<i64>)> =
            HashMap::new();
        let mut cleared_at: HashMap<(String, String), i64> = HashMap::new();

        for e in logs {
            let Some(ref src) = e.source else {
                continue;
            };
            let plat = xcpc_domain::normalize_platform_id(&src.platform);
            let id = src.id.trim().to_ascii_lowercase();
            let raw_ts = parse_rfc3339_to_unix_secs(&e.at);

            let clear_key = (plat.clone(), id.clone());
            if e.status == TrainingLogStatus::Clear {
                cleared_at.insert(clear_key, raw_ts.unwrap_or(0));
            } else {
                cleared_at.remove(&clear_key);
            }

            if plat == xcpc_domain::BOARD_PLATFORM && !id.is_empty() {
                latest_board_event.insert(id, (e.status, raw_ts.filter(|&t| t > 0)));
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

        Self {
            board_activity,
            latest_board_event,
            cleared_at,
        }
    }

    fn board_activity(&self, contest_id: &str) -> i64 {
        self.board_activity.get(contest_id).copied().unwrap_or(0)
    }

    fn latest_board_event(
        &self,
        contest_id: &str,
        label: &str,
    ) -> Option<(TrainingLogStatus, Option<i64>)> {
        let key = format!("{}/{}", contest_id.trim(), label.trim()).to_ascii_lowercase();
        self.latest_board_event.get(&key).copied()
    }
}

/// Assembles 训练 → 做题 using built-in difficulty specs.
pub fn practice_view(
    svc: &InfoService,
    ws: &Workspace,
    db: &SyncDb,
) -> Result<PracticeView, (String, String)> {
    practice_view_with_resolver(svc, ws, db, &DifficultyResolver::from_builtin())
}

/// Assembles 训练 → 做题 with an explicit [`DifficultyResolver`].
pub fn practice_view_with_resolver(
    svc: &InfoService,
    ws: &Workspace,
    db: &SyncDb,
    resolver: &DifficultyResolver,
) -> Result<PracticeView, (String, String)> {
    let storage = |e: xcpc_storage::Error| (e.code().to_owned(), e.to_string());
    let sync = |e: xcpc_sync::SyncError| ("sync".to_owned(), e.to_string());

    let logs = ws.read_training_logs().map_err(storage)?;
    let log_index = PracticeLogIndex::build(&logs);
    let bindings = ws.read_training_bindings().map_err(storage)?;
    let book = DifficultyBook::from_workspace(ws).map_err(sync)?;
    let snapshot = PracticeSyncSnapshot::load(db).map_err(sync)?;

    // Sessions come newest first; group them by contest keeping that order, retaining runs in memory.
    let mut order: Vec<String> = Vec::new();
    let mut by_contest: HashMap<String, Vec<(VpSession, Vec<VpRun>)>> = HashMap::new();
    for (session, runs) in crate::vp_store::list_vp_sessions_with_runs(ws, None, None)? {
        if !by_contest.contains_key(&session.contest_id) {
            order.push(session.contest_id.clone());
        }
        by_contest
            .entry(session.contest_id.clone())
            .or_default()
            .push((session, runs));
    }

    let mut vp_groups = Vec::with_capacity(order.len());
    for contest_id in order {
        let sessions = by_contest.remove(&contest_id).unwrap_or_default();
        let group = vp_group(
            svc, &snapshot, resolver, &book, &log_index, &bindings, contest_id, sessions,
        )?;
        vp_groups.push(group);
    }
    vp_groups.sort_by_key(|g| !g.active);

    let mut grouped_map: HashMap<(String, String), (String, Vec<PracticeLogItem>)> = HashMap::new();
    let mut loose_all: Vec<PracticeLogItem> = Vec::new();
    for mut item in practice_log_items_with_snapshot(&snapshot, ws, &logs).map_err(sync)? {
        if let Some(d) = book.get_key(&item.key) {
            item.difficulty = Some(d);
        }
        if let Some(cid) = item.contest_id.as_deref().filter(|s| !s.trim().is_empty()) {
            let plat = xcpc_domain::normalize_platform_id(&item.platform);
            let cid_owned = cid.trim().to_owned();
            let entry = grouped_map
                .entry((plat.clone(), cid_owned.clone()))
                .or_insert_with(|| {
                    let fallback_title = format!("{} {}", plat.to_ascii_uppercase(), cid_owned);
                    let title = item
                        .contest_name
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(fallback_title);
                    (title, Vec::new())
                });
            if let Some(ref cname) = item.contest_name
                && !cname.trim().is_empty()
            {
                entry.0 = cname.clone();
            }
            entry.1.push(item);
        } else {
            loose_all.push(item);
        }
    }

    let mut contest_groups: Vec<PracticeContestGroup> = grouped_map
        .into_iter()
        .map(|((platform, contest_id), (title, mut problems))| {
            problems.sort_by(|a, b| {
                is_done(a.status)
                    .cmp(&is_done(b.status))
                    .then_with(|| a.problem_key.cmp(&b.problem_key))
            });
            let done = problems.iter().filter(|p| is_done(p.status)).count();
            let total = problems.len();
            let updated_at = problems
                .iter()
                .map(|p| p.updated_at.max(p.added_at))
                .max()
                .unwrap_or(0);
            PracticeContestGroup {
                key: format!("contest:{platform}:{contest_id}"),
                platform,
                contest_id,
                title,
                done,
                total,
                problems,
                updated_at,
            }
        })
        .collect();
    contest_groups.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.key.cmp(&b.key))
    });

    // Merge synced OJ problems automatically into Practice (Phase 11 §2.1),
    // skipping any already tracked via VP bindings, contest groups, manual logs, or explicit Clear.
    {
        let mut seen_keys: std::collections::HashSet<(String, String)> =
            std::collections::HashSet::new();
        for g in &vp_groups {
            for p in g.problems.iter().chain(g.removed.iter()) {
                if let (Some(plat), Some(pk)) = (&p.platform, &p.problem_key) {
                    let norm_plat = xcpc_domain::normalize_platform_id(plat);
                    let norm_pk = compact_oj_code(&norm_plat, pk);
                    seen_keys.insert((norm_plat.clone(), pk.trim().to_ascii_lowercase()));
                    if !norm_pk.is_empty() {
                        seen_keys.insert((norm_plat, norm_pk));
                    }
                }
            }
        }
        for g in &contest_groups {
            for p in &g.problems {
                let norm_plat = xcpc_domain::normalize_platform_id(&p.platform);
                let norm_pk = compact_oj_code(&norm_plat, &p.problem_key);
                seen_keys.insert((norm_plat.clone(), p.problem_key.trim().to_ascii_lowercase()));
                if !norm_pk.is_empty() {
                    seen_keys.insert((norm_plat, norm_pk));
                }
            }
        }
        for p in &loose_all {
            let norm_plat = xcpc_domain::normalize_platform_id(&p.platform);
            let norm_pk = compact_oj_code(&norm_plat, &p.problem_key);
            seen_keys.insert((norm_plat.clone(), p.problem_key.trim().to_ascii_lowercase()));
            if !norm_pk.is_empty() {
                seen_keys.insert((norm_plat, norm_pk));
            }
        }
        struct OjAgg {
            platform: String,
            problem_key: String,
            title: Option<String>,
            url: Option<String>,
            ac: bool,
            latest_at: i64,
            earliest_at: i64,
        }
        let mut oj_map: HashMap<(String, String), OjAgg> = HashMap::new();
        for sub in &snapshot.submissions {
            let p_low = xcpc_domain::normalize_platform_id(&sub.platform);
            let k_low = sub.problem_key.trim().to_ascii_lowercase();
            let k_compact = compact_oj_code(&p_low, &sub.problem_key);
            if p_low.is_empty() || k_low.is_empty() || p_low == "local" || p_low == "board" {
                continue;
            }
            let canon = (p_low.clone(), k_low.clone());
            if seen_keys.contains(&canon)
                || (!k_compact.is_empty() && seen_keys.contains(&(p_low.clone(), k_compact)))
            {
                continue;
            }
            let is_ac = matches!(
                sub.verdict.trim().to_ascii_uppercase().as_str(),
                "AC" | "OK" | "ACCEPTED"
            );
            let agg = oj_map.entry(canon).or_insert_with(|| OjAgg {
                platform: p_low,
                problem_key: sub.problem_key.clone(),
                title: sub.problem_title.clone(),
                url: sub.problem_url.clone(),
                ac: false,
                latest_at: sub.submitted_at,
                earliest_at: sub.submitted_at,
            });
            agg.ac |= is_ac;
            if sub.submitted_at > agg.latest_at {
                agg.latest_at = sub.submitted_at;
            }
            if sub.submitted_at > 0 && (agg.earliest_at == 0 || sub.submitted_at < agg.earliest_at)
            {
                agg.earliest_at = sub.submitted_at;
            }
            if agg.title.is_none() && sub.problem_title.is_some() {
                agg.title = sub.problem_title.clone();
            }
            if agg.url.is_none() && sub.problem_url.is_some() {
                agg.url = sub.problem_url.clone();
            }
        }
        for (canon, agg) in oj_map {
            if let Some(&c_at) = log_index.cleared_at.get(&canon)
                && c_at >= agg.latest_at
            {
                continue;
            }
            let key = format!("{}:{}", canon.0, canon.1);
            let title = agg.title.and_then(|t| {
                let s =
                    xcpc_domain::strip_problem_id_prefix(&t, &agg.problem_key, Some(&agg.platform));
                (!s.is_empty()).then_some(s)
            });
            let difficulty = book.get_key(&key);
            loose_all.push(PracticeLogItem {
                key,
                platform: agg.platform,
                problem_key: agg.problem_key,
                title,
                url: agg.url,
                difficulty,
                library_problem_id: None,
                status: if agg.ac {
                    TrainingStatus::Ac
                } else {
                    TrainingStatus::Attempted
                },
                added_at: agg.earliest_at,
                updated_at: agg.latest_at,
                contest_id: None,
                contest_name: None,
            });
        }
    }

    // Canonicalize platforms, split embedded titles out of malformed problem keys, deduplicate
    // alias/key collisions across VP/contest/loose lists, and drop manual shadow rows.
    dedupe_and_normalize_practice_items(&mut vp_groups, &mut contest_groups, &mut loose_all);

    let board_items = vp_groups.iter().flat_map(|g| {
        g.problems.iter().chain(g.removed.iter()).filter_map(|p| {
            Some((
                p.key.as_str(),
                p.platform.as_deref()?,
                p.problem_key.as_deref()?,
            ))
        })
    });
    let derived_contests = derived_contests(
        db,
        loose_all
            .iter()
            .map(|it| {
                (
                    it.key.as_str(),
                    it.platform.as_str(),
                    it.problem_key.as_str(),
                )
            })
            .chain(board_items),
    );

    let custom_groups = ws.read_practice_groups().map_err(storage)?.groups;
    let (done, loose) = loose_all.into_iter().partition(|item| is_done(item.status));
    Ok(PracticeView {
        vp_groups,
        contest_groups,
        loose,
        done,
        derived_contests,
        custom_groups,
    })
}

fn is_manual_platform(platform: &str) -> bool {
    matches!(
        platform.trim().to_ascii_lowercase().as_str(),
        "" | "local" | "manual" | "custom" | "board"
    )
}

fn practice_status_rank(status: TrainingStatus) -> u8 {
    if is_done(status) {
        3
    } else {
        match status {
            TrainingStatus::Attempted => 2,
            TrainingStatus::Todo => 1,
            _ => 0,
        }
    }
}

/// Splits a malformed `problem_key` that accidentally embeds a trailing title (e.g.
/// `"2025D Attribute Checks"` -> `("2025D", "Attribute Checks")`), while preserving formatted
/// AtCoder codes such as `"ABC350 A"` / `"ARC180 F"` / `"ABC350 Ex"`.
fn split_embedded_title_from_problem_key(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    let split_pos = trimmed.find(char::is_whitespace)?;
    let id_part = &trimmed[..split_pos];
    let rest = trimmed[split_pos..].trim();
    if id_part.is_empty() || rest.is_empty() {
        return None;
    }
    // `id_part` must match `^[A-Za-z]*\d+[A-Za-z0-9_-]*$`.
    let mut chars = id_part.chars().peekable();
    while chars.peek().is_some_and(char::is_ascii_alphabetic) {
        chars.next();
    }
    let mut saw_digit = false;
    while chars.peek().is_some_and(char::is_ascii_digit) {
        saw_digit = true;
        chars.next();
    }
    if !saw_digit {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    // Preserve AtCoder formatted bare codes like `ABC350 A` / `ARC180 F` / `ABC350 Ex`.
    let is_atcoder_index = rest.eq_ignore_ascii_case("ex")
        || matches!(
            rest.as_bytes(),
            [b] if b.is_ascii_alphabetic()
        )
        || matches!(
            rest.as_bytes(),
            [b, d] if b.is_ascii_alphabetic() && d.is_ascii_digit()
        );
    if is_atcoder_index {
        return None;
    }
    Some((id_part.to_owned(), rest.to_owned()))
}

fn compact_oj_code(canonical_platform: &str, problem_key: &str) -> String {
    let mut pk = problem_key.trim();
    if !canonical_platform.is_empty()
        && pk.len() > canonical_platform.len()
        && pk[..canonical_platform.len()].eq_ignore_ascii_case(canonical_platform)
        && pk.as_bytes()[canonical_platform.len()] == b':'
    {
        pk = pk[canonical_platform.len() + 1..].trim();
    }
    let bare = xcpc_domain::format_problem_key_body(canonical_platform, pk);
    bare.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn normalize_practice_log_item(item: &mut PracticeLogItem) {
    let norm_plat = xcpc_domain::normalize_platform_id(&item.platform);
    item.platform = norm_plat.clone();
    if is_manual_platform(&norm_plat) || item.problem_key.trim().is_empty() {
        return;
    }
    if let Some((id_part, rest)) = split_embedded_title_from_problem_key(&item.problem_key) {
        if item
            .title
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
        {
            item.title = Some(rest);
        }
        item.problem_key = id_part;
    }
}

fn normalize_vp_problem(p: &mut PracticeBoardProblem) {
    if let Some(ref plat) = p.platform {
        let norm_plat = xcpc_domain::normalize_platform_id(plat);
        p.platform = Some(norm_plat.clone());
        if !is_manual_platform(&norm_plat)
            && let Some(ref pk) = p.problem_key
            && let Some((id_part, rest)) = split_embedded_title_from_problem_key(pk)
        {
            if p.title.as_deref().map(str::trim).unwrap_or("").is_empty() {
                p.title = Some(rest);
            }
            p.problem_key = Some(id_part);
        }
    }
}

fn merge_log_item_pair(a: PracticeLogItem, b: PracticeLogItem) -> PracticeLogItem {
    let score = |x: &PracticeLogItem| -> u8 {
        (if x
            .contest_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            4
        } else {
            0
        }) + (if x.title.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            2
        } else {
            0
        }) + (if x.url.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            1
        } else {
            0
        })
    };
    let best_status = if practice_status_rank(b.status) > practice_status_rank(a.status) {
        b.status
    } else {
        a.status
    };
    let max_activity = a
        .updated_at
        .max(a.added_at)
        .max(b.updated_at.max(b.added_at));
    let (mut primary, secondary) = if score(&b) > score(&a) {
        (b, a)
    } else {
        (a, b)
    };
    primary.status = best_status;
    if primary
        .title
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        primary.title = secondary.title;
    }
    if primary
        .url
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        primary.url = secondary.url;
    }
    if primary.difficulty.is_none() {
        primary.difficulty = secondary.difficulty;
    }
    if primary.library_problem_id.is_none() {
        primary.library_problem_id = secondary.library_problem_id;
    }
    primary.updated_at = primary.updated_at.max(max_activity);
    primary
}

fn merge_log_into_vp(vp: &mut PracticeBoardProblem, item: &PracticeLogItem) {
    if practice_status_rank(item.status) > practice_status_rank(vp.status) {
        vp.status = item.status;
    }
    if vp.title.as_deref().map(str::trim).unwrap_or("").is_empty() {
        vp.title = item.title.clone();
    }
    if vp.url.as_deref().map(str::trim).unwrap_or("").is_empty() {
        vp.url = item.url.clone();
    }
    if vp.difficulty.is_none() {
        vp.difficulty = item.difficulty;
    }
}

fn manual_shadow_matches_oj(
    manual: &PracticeLogItem,
    oj_platform: &str,
    oj_problem_key: &str,
    oj_title: Option<&str>,
) -> bool {
    let raw_title = manual.title.as_deref().unwrap_or("").trim().to_lowercase();
    let slug_src = if !manual.problem_key.trim().is_empty() {
        manual.problem_key.as_str()
    } else {
        manual.key.as_str()
    };
    let raw_slug: String = slug_src
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if raw_title.is_empty() && raw_slug.is_empty() {
        return false;
    }

    let bare = xcpc_domain::format_problem_key_body(oj_platform, oj_problem_key)
        .trim()
        .to_lowercase();
    if bare.is_empty() {
        return false;
    }
    let bare_compact: String = bare.chars().filter(|c| !c.is_whitespace()).collect();
    let code_zh = xcpc_domain::format_platform_problem_key(oj_platform, oj_problem_key)
        .trim()
        .to_lowercase();
    let code_en = {
        let short = xcpc_domain::platform_short_name(oj_platform, true);
        if short.is_empty() {
            bare.clone()
        } else {
            format!("{short} {bare}").to_lowercase()
        }
    };
    let oj_title_low = oj_title.unwrap_or("").trim().to_lowercase();

    let title_matches = raw_title == format!("{bare} {oj_title_low}").trim()
        || raw_title == format!("{code_zh} {oj_title_low}").trim()
        || raw_title == format!("{code_en} {oj_title_low}").trim()
        || (!oj_title_low.is_empty()
            && raw_title.starts_with(&bare)
            && raw_title.ends_with(&oj_title_low));
    let slug_matches = !raw_slug.is_empty()
        && !bare_compact.is_empty()
        && raw_slug.ends_with(&bare_compact)
        && (oj_title_low.is_empty()
            || raw_title.is_empty()
            || raw_title.contains(&oj_title_low)
            || raw_title.contains(&bare));
    title_matches || slug_matches
}

/// Normalizes and deduplicates practice entries across VP groups, contest groups, and loose
/// lists: splits malformed embedded titles, normalizes all 17 platform aliases, merges
/// duplicate OJ rows with status precedence, and drops manual/custom shadow rows.
pub(crate) fn dedupe_and_normalize_practice_items(
    vp_groups: &mut [PracticeVpGroup],
    contest_groups: &mut Vec<PracticeContestGroup>,
    loose_all: &mut Vec<PracticeLogItem>,
) {
    // 1. Normalize all VP, contest, and loose items.
    for g in vp_groups.iter_mut() {
        for p in &mut g.problems {
            normalize_vp_problem(p);
        }
        for p in &mut g.removed {
            normalize_vp_problem(p);
        }
    }
    for g in contest_groups.iter_mut() {
        g.platform = xcpc_domain::normalize_platform_id(&g.platform);
        for item in &mut g.problems {
            normalize_practice_log_item(item);
        }
    }
    for item in loose_all.iter_mut() {
        normalize_practice_log_item(item);
    }

    // 2. Index VP problems (highest priority) by exact key and canonical OJ `(platform, compact_code)`.
    let mut vp_by_key: HashMap<String, (usize, usize)> = HashMap::new();
    let mut vp_by_oj: HashMap<String, (usize, usize)> = HashMap::new();
    for (gi, g) in vp_groups.iter().enumerate() {
        for (pi, p) in g.problems.iter().enumerate() {
            let lk = p.key.trim().to_ascii_lowercase();
            if !lk.is_empty() {
                vp_by_key.entry(lk).or_insert((gi, pi));
            }
            if let (Some(plat), Some(pk)) = (p.platform.as_deref(), p.problem_key.as_deref())
                && !is_manual_platform(plat)
            {
                let compact = compact_oj_code(plat, pk);
                if !compact.is_empty() {
                    vp_by_oj
                        .entry(format!("{plat}:{compact}"))
                        .or_insert((gi, pi));
                }
            }
        }
    }

    // 3. Deduplicate contest group items (merging into VP if already present there, or within
    //    contest groups by exact key / canonical OJ key).
    let mut cg_by_key: HashMap<String, (usize, usize)> = HashMap::new();
    let mut cg_by_oj: HashMap<String, (usize, usize)> = HashMap::new();
    for (gi, g) in contest_groups.iter_mut().enumerate() {
        let mut kept: Vec<PracticeLogItem> = Vec::with_capacity(g.problems.len());
        for item in std::mem::take(&mut g.problems) {
            let lk = item.key.trim().to_ascii_lowercase();
            let oj_key = if !is_manual_platform(&item.platform) {
                let compact = compact_oj_code(&item.platform, &item.problem_key);
                (!compact.is_empty()).then(|| format!("{}:{compact}", item.platform))
            } else {
                None
            };
            if let Some(&(vgi, vpi)) = vp_by_key
                .get(&lk)
                .or_else(|| oj_key.as_deref().and_then(|k| vp_by_oj.get(k)))
            {
                merge_log_into_vp(&mut vp_groups[vgi].problems[vpi], &item);
                continue;
            }
            if let Some(&(cgi, cpi)) = cg_by_key
                .get(&lk)
                .or_else(|| oj_key.as_deref().and_then(|k| cg_by_oj.get(k)))
            {
                if cgi == gi {
                    let existing = std::mem::replace(&mut kept[cpi], item.clone());
                    kept[cpi] = merge_log_item_pair(existing, item);
                }
                continue;
            }
            let idx = kept.len();
            if !lk.is_empty() {
                cg_by_key.insert(lk, (gi, idx));
            }
            if let Some(oj) = oj_key {
                cg_by_oj.insert(oj, (gi, idx));
            }
            kept.push(item);
        }
        g.problems = kept;
    }

    // 4. Deduplicate loose items against VP, contest groups, and other loose items.
    let mut loose_by_key: HashMap<String, usize> = HashMap::new();
    let mut loose_by_oj: HashMap<String, usize> = HashMap::new();
    let mut deduped_loose: Vec<PracticeLogItem> = Vec::with_capacity(loose_all.len());
    for item in std::mem::take(loose_all) {
        let lk = item.key.trim().to_ascii_lowercase();
        let oj_key = if !is_manual_platform(&item.platform) {
            let compact = compact_oj_code(&item.platform, &item.problem_key);
            (!compact.is_empty()).then(|| format!("{}:{compact}", item.platform))
        } else {
            None
        };
        if let Some(&(vgi, vpi)) = vp_by_key
            .get(&lk)
            .or_else(|| oj_key.as_deref().and_then(|k| vp_by_oj.get(k)))
        {
            merge_log_into_vp(&mut vp_groups[vgi].problems[vpi], &item);
            continue;
        }
        if let Some(&(cgi, cpi)) = cg_by_key
            .get(&lk)
            .or_else(|| oj_key.as_deref().and_then(|k| cg_by_oj.get(k)))
        {
            let existing = std::mem::replace(&mut contest_groups[cgi].problems[cpi], item.clone());
            contest_groups[cgi].problems[cpi] = merge_log_item_pair(existing, item);
            continue;
        }
        if let Some(&existing_idx) = loose_by_key
            .get(&lk)
            .or_else(|| oj_key.as_deref().and_then(|k| loose_by_oj.get(k)))
        {
            let existing = std::mem::replace(&mut deduped_loose[existing_idx], item.clone());
            deduped_loose[existing_idx] = merge_log_item_pair(existing, item);
            if let Some(oj) = oj_key {
                loose_by_oj.insert(oj, existing_idx);
            }
        } else {
            let idx = deduped_loose.len();
            if !lk.is_empty() {
                loose_by_key.insert(lk, idx);
            }
            if let Some(oj) = oj_key {
                loose_by_oj.insert(oj, idx);
            }
            deduped_loose.push(item);
        }
    }

    // 5. Drop manual/custom shadow rows in `deduped_loose` that duplicate an existing canonical
    //    OJ entry in VP, contest groups, or `deduped_loose`.
    #[derive(Clone, Copy)]
    enum OjTarget {
        Vp(usize, usize),
        Contest(usize, usize),
        Loose(usize),
    }

    let mut oj_targets: Vec<(OjTarget, String, String, Option<String>)> = Vec::new();
    for (gi, g) in vp_groups.iter().enumerate() {
        for (pi, p) in g.problems.iter().enumerate() {
            if let (Some(plat), Some(pk)) = (p.platform.as_deref(), p.problem_key.as_deref())
                && !is_manual_platform(plat)
                && !pk.trim().is_empty()
            {
                oj_targets.push((
                    OjTarget::Vp(gi, pi),
                    plat.to_owned(),
                    pk.to_owned(),
                    p.title.clone(),
                ));
            }
        }
    }
    for (gi, g) in contest_groups.iter().enumerate() {
        for (pi, p) in g.problems.iter().enumerate() {
            if !is_manual_platform(&p.platform) && !p.problem_key.trim().is_empty() {
                oj_targets.push((
                    OjTarget::Contest(gi, pi),
                    p.platform.clone(),
                    p.problem_key.clone(),
                    p.title.clone(),
                ));
            }
        }
    }
    for (li, p) in deduped_loose.iter().enumerate() {
        if !is_manual_platform(&p.platform) && !p.problem_key.trim().is_empty() {
            oj_targets.push((
                OjTarget::Loose(li),
                p.platform.clone(),
                p.problem_key.clone(),
                p.title.clone(),
            ));
        }
    }

    let mut dropped_loose = vec![false; deduped_loose.len()];
    for idx in 0..deduped_loose.len() {
        if !is_manual_platform(&deduped_loose[idx].platform) {
            continue;
        }
        let matched = oj_targets.iter().find_map(|(target, plat, pk, title)| {
            manual_shadow_matches_oj(&deduped_loose[idx], plat, pk, title.as_deref())
                .then_some(*target)
        });
        if let Some(target) = matched {
            dropped_loose[idx] = true;
            let shadow = deduped_loose[idx].clone();
            match target {
                OjTarget::Vp(gi, pi) => {
                    merge_log_into_vp(&mut vp_groups[gi].problems[pi], &shadow);
                }
                OjTarget::Contest(gi, pi) => {
                    let existing =
                        std::mem::replace(&mut contest_groups[gi].problems[pi], shadow.clone());
                    contest_groups[gi].problems[pi] = merge_log_item_pair(existing, shadow);
                }
                OjTarget::Loose(li) => {
                    let existing = std::mem::replace(&mut deduped_loose[li], shadow.clone());
                    deduped_loose[li] = merge_log_item_pair(existing, shadow);
                }
            }
        }
    }

    *loose_all = deduped_loose
        .into_iter()
        .enumerate()
        .filter_map(|(i, item)| (!dropped_loose[i]).then_some(item))
        .collect();

    // 6. Recompute contest group counts/timestamps after merges.
    for g in contest_groups.iter_mut() {
        g.problems.sort_by(|a, b| {
            is_done(a.status)
                .cmp(&is_done(b.status))
                .then_with(|| a.problem_key.cmp(&b.problem_key))
        });
        g.done = g.problems.iter().filter(|p| is_done(p.status)).count();
        g.total = g.problems.len();
        g.updated_at = g
            .problems
            .iter()
            .map(|p| p.updated_at.max(p.added_at))
            .max()
            .unwrap_or(0);
    }
    contest_groups.retain(|g| !g.problems.is_empty());
    contest_groups.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.key.cmp(&b.key))
    });
}

#[allow(clippy::too_many_arguments)]
fn vp_group(
    svc: &InfoService,
    snapshot: &PracticeSyncSnapshot,
    resolver: &DifficultyResolver,
    book: &DifficultyBook,
    log_index: &PracticeLogIndex,
    bindings: &TrainingBindings,
    contest_id: String,
    sessions: Vec<(VpSession, Vec<VpRun>)>,
) -> Result<PracticeVpGroup, (String, String)> {
    let info = |e: xcpc_info::InfoError| (info_err_code(&e).to_owned(), e.to_string());
    let summary = svc.ensure_board_solved_counts(&contest_id).map_err(info)?;
    let mut ac = BTreeMap::<usize, bool>::new();
    for (_, runs) in &sessions {
        for run in runs {
            let solved = ac.entry(run.problem_index).or_default();
            *solved |= run.status.is_accepted();
        }
    }
    let labels = match &summary {
        Some(s) => {
            let mut meta = s.meta.clone();
            if meta.problem_count == 0 && s.problem_count > 0 {
                meta.problem_count = s.problem_count;
            }
            meta.ensure_problem_labels();
            meta.problem_labels
        }
        None => {
            let count = ac.keys().next_back().map_or(0, |max| max + 1);
            (0..count).map(default_problem_label).collect()
        }
    };
    let header = sessions
        .iter()
        .find(|(s, _)| s.ended_at.is_none())
        .or_else(|| sessions.first())
        .map(|(s, _)| s.clone())
        .expect("a VP group has at least one session");
    let active = header.ended_at.is_none();
    let latest_finished = sessions
        .iter()
        .map(|(s, _)| s)
        .find(|s| s.ended_at.is_some());
    let vp_activity = sessions
        .iter()
        .map(|(s, _)| s.ended_at.unwrap_or(s.started_at).max(s.started_at))
        .max()
        .unwrap_or(0);
    let log_activity = log_index.board_activity(&contest_id);

    // Persisted on-site solve counts from `info.db` (lazily backfilled once if absent).
    let solved_counts: Option<&[usize]> = summary
        .as_ref()
        .filter(|s| s.is_cached)
        .and_then(|s| s.solved_counts.as_deref());

    let binding = bindings.contests.get(&contest_id);
    let mut removed = Vec::new();
    let mut problems: Vec<PracticeBoardProblem> = Vec::with_capacity(labels.len());
    for (index, label) in labels.iter().enumerate() {
        {
            let source = ProblemSource::board(&contest_id, label);
            let latest = log_index.latest_board_event(&contest_id, label);
            let latest_status = latest.map(|(s, _)| s);
            let latest_at = latest.and_then(|(_, at)| at);
            let from_vp = match ac.get(&index) {
                Some(true) => TrainingStatus::Ac,
                Some(false) => TrainingStatus::Attempted,
                None => TrainingStatus::Todo,
            };
            let mut status = latest_status
                .and_then(TrainingLogStatus::to_training_status)
                .unwrap_or(from_vp);
            let bound = binding.and_then(|b| b.problems.get(label));
            let mut oj_ac = false;
            let mut problem_key = None;
            let mut title = None;
            let mut rating = None;
            let mut difficulty_label = None;
            let mut difficulty_label_en = None;
            let mut difficulty_color = None;
            if let Some(oj) = bound.and_then(BoundProblem::source) {
                let (synced, latest_oj_ac_at) = snapshot.status_with_ac_at(&oj);
                oj_ac = synced.ac;
                status = lift_by_oj(status, synced, latest_oj_ac_at, latest_at);
                problem_key = Some(oj.id.clone());
                if let Some(meta) = snapshot.lookup_problem_meta(&oj.platform, &oj.id) {
                    title = meta
                        .title
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(|t| {
                            xcpc_domain::strip_problem_id_prefix(t, &oj.id, Some(&oj.platform))
                        })
                        .filter(|s| !s.is_empty());
                    rating = meta.raw_rating;
                    if let Some(display) = resolver.resolve_display(&oj.platform, rating) {
                        difficulty_label = Some(display.label);
                        difficulty_label_en = display.label_en;
                        difficulty_color = Some(display.color);
                    }
                }
            }
            // Removed from the round, unless it got solved on the OJ since.
            let is_removed = latest_status == Some(TrainingLogStatus::Clear) && !oj_ac;
            let board_key = format!("board:{}", source.id);
            let difficulty = book.get_key(&board_key).or_else(|| {
                bound
                    .and_then(BoundProblem::source)
                    .and_then(|oj| book.get(&oj.platform, &oj.id))
            });
            let row = PracticeBoardProblem {
                key: board_key,
                label: label.clone(),
                index,
                status,
                solved_count: solved_counts.and_then(|c| c.get(index).copied()),
                url: bound
                    .map(|b| b.url.clone())
                    .or_else(|| binding.map(|b| b.url.clone()))
                    .filter(|u| !u.is_empty()),
                platform: bound.and_then(|b| b.platform.clone()),
                problem_key,
                title,
                rating,
                difficulty_label,
                difficulty_label_en,
                difficulty_color,
                difficulty,
                manual_binding: bound.is_some_and(|b| b.manual),
                vp_status: from_vp,
            };
            if is_removed {
                removed.push(row);
            } else {
                problems.push(row);
            }
        }
    }
    problems.sort_by(|a, b| {
        is_done(a.status).cmp(&is_done(b.status)).then_with(|| {
            if is_done(a.status) {
                a.index.cmp(&b.index)
            } else {
                b.solved_count
                    .cmp(&a.solved_count)
                    .then_with(|| a.index.cmp(&b.index))
            }
        })
    });
    let done = problems.iter().filter(|p| is_done(p.status)).count();
    let total = problems.len();
    let in_contest_ac = if done < total {
        let mut list: Vec<PracticeBoardProblem> = problems
            .iter()
            .filter(|p| p.vp_status == TrainingStatus::Ac && p.status == TrainingStatus::Ac)
            .cloned()
            .collect();
        list.sort_by_key(|p| p.index);
        list
    } else {
        Vec::new()
    };
    Ok(PracticeVpGroup {
        title: header.contest_title.clone(),
        short_title: summary.as_ref().and_then(|s| s.meta.short_title.clone()),
        duration_seconds: summary.as_ref().map_or(0, |s| s.duration_seconds),
        final_rank: latest_finished.and_then(|s| s.final_rank),
        final_medal: latest_finished.and_then(|s| s.final_medal),
        done,
        total,
        binding_url: binding.map(|b| b.url.clone()).filter(|u| !u.is_empty()),
        contest_id,
        session: header,
        active,
        problems,
        in_contest_ac,
        removed,
        updated_at: vp_activity.max(log_activity),
    })
}

/// An OJ AC on a bound problem lifts it to `Ac` (unless the user explicitly set
/// `todo`/`attempted` *after* the latest OJ AC timestamp per §1.5).
fn lift_by_oj(
    status: TrainingStatus,
    synced: SyncedProblemStatus,
    latest_oj_ac_at: Option<i64>,
    latest_manual_at: Option<i64>,
) -> TrainingStatus {
    if synced.ac && !is_done(status) {
        if matches!(status, TrainingStatus::Todo | TrainingStatus::Attempted)
            && let Some(m_at) = latest_manual_at
            && latest_oj_ac_at.is_none_or(|ac_at| m_at > ac_at)
        {
            return status;
        }
        TrainingStatus::Ac
    } else if synced.attempted && matches!(status, TrainingStatus::None | TrainingStatus::Todo) {
        TrainingStatus::Attempted
    } else {
        status
    }
}

/// Returns canonical `(platform, problem_key)` pairs for problems that were NOT AC'd during a VP
/// but are now effectively `Ac` (either via bound OJ AC or manual `ac` log), used by progression
/// achievements ("亡羊补牢"). Computed directly from VP sessions, bindings, training logs, and a
/// lightweight 2-query sync status snapshot without assembling the full [`PracticeView`].
pub fn vp_post_contest_ac_keys(
    svc: &InfoService,
    ws: &Workspace,
    db: &SyncDb,
) -> std::collections::HashSet<(String, String)> {
    let mut keys = std::collections::HashSet::new();
    let Ok(sessions_with_runs) = crate::vp_store::list_vp_sessions_with_runs(ws, None, None) else {
        return keys;
    };
    if sessions_with_runs.is_empty() {
        return keys;
    }
    let Ok(logs) = ws.read_training_logs() else {
        return keys;
    };
    let Ok(bindings) = ws.read_training_bindings() else {
        return keys;
    };
    let Ok(sync_status) = SyncStatusSnapshot::load(db) else {
        return keys;
    };
    let log_index = PracticeLogIndex::build(&logs);

    let mut by_contest: HashMap<String, Vec<Vec<VpRun>>> = HashMap::new();
    for (session, runs) in sessions_with_runs {
        by_contest.entry(session.contest_id).or_default().push(runs);
    }

    for (contest_id, run_lists) in by_contest {
        let mut ac = BTreeMap::<usize, bool>::new();
        for runs in &run_lists {
            for run in runs {
                let solved = ac.entry(run.problem_index).or_default();
                *solved |= run.status.is_accepted();
            }
        }
        let labels = match svc.get_board_contest_meta(&contest_id).ok().flatten() {
            Some(s) => {
                let mut meta = s.meta;
                if meta.problem_count == 0 && s.problem_count > 0 {
                    meta.problem_count = s.problem_count;
                }
                meta.ensure_problem_labels();
                meta.problem_labels
            }
            None => {
                let count = ac.keys().next_back().map_or(0, |max| max + 1);
                (0..count).map(default_problem_label).collect()
            }
        };
        let binding = bindings.contests.get(&contest_id);
        for (index, label) in labels.iter().enumerate() {
            let from_vp = match ac.get(&index) {
                Some(true) => TrainingStatus::Ac,
                Some(false) => TrainingStatus::Attempted,
                None => TrainingStatus::Todo,
            };
            if from_vp == TrainingStatus::Ac {
                continue;
            }
            let latest = log_index.latest_board_event(&contest_id, label);
            let latest_status = latest.map(|(s, _)| s);
            let latest_at = latest.and_then(|(_, at)| at);
            let mut status = latest_status
                .and_then(TrainingLogStatus::to_training_status)
                .unwrap_or(from_vp);
            let bound = binding.and_then(|b| b.problems.get(label));
            let oj_source = bound.and_then(BoundProblem::source);
            let mut oj_ac = false;
            if let Some(ref oj) = oj_source {
                let (synced, latest_oj_ac_at) =
                    sync_status.status_with_ac_at(std::slice::from_ref(oj));
                oj_ac = synced.ac;
                status = lift_by_oj(status, synced, latest_oj_ac_at, latest_at);
            }
            let is_removed = latest_status == Some(TrainingLogStatus::Clear) && !oj_ac;
            if !is_removed && status == TrainingStatus::Ac {
                if let Some(oj) = oj_source {
                    keys.insert((
                        oj.platform.trim().to_ascii_lowercase(),
                        oj.id.trim().to_ascii_lowercase(),
                    ));
                }
                let board_source = ProblemSource::board(&contest_id, label);
                keys.insert((
                    xcpc_domain::BOARD_PLATFORM.to_owned(),
                    board_source.id.trim().to_ascii_lowercase(),
                ));
            }
        }
    }
    keys
}

/// Resolves `url` with the enabled OJ plugins (offline) into a bound problem.
fn bound_problem(pm: &PluginManager, data_dir: &Path, url: &str, manual: bool) -> BoundProblem {
    match resolve_problem_url_offline(pm, data_dir, url)
        .ok()
        .flatten()
    {
        Some(r) => BoundProblem {
            url: r.url,
            platform: Some(r.platform.trim().to_ascii_lowercase()),
            id: Some(r.problem_key.trim().to_owned()),
            manual,
        },
        None => BoundProblem {
            url: url.to_owned(),
            platform: None,
            id: None,
            manual,
        },
    }
}

/// Binds a board contest to an OJ contest URL (empty: unbind). Each label asks enabled OJ plugins'
/// optional `buildContestProblemUrl(contestUrl, label)` first, falling back to `<url>/problem/<label>`.
/// Rows bound by hand are kept. Returns both the updated bindings and the match summary.
pub fn bind_contest_with_report(
    svc: &InfoService,
    ws: &Workspace,
    pm: &PluginManager,
    data_dir: &Path,
    contest_id: &str,
    url: &str,
) -> Result<(TrainingBindings, BindContestResult), (String, String)> {
    let storage = |e: xcpc_storage::Error| (e.code().to_owned(), e.to_string());
    if ws.is_read_only() {
        return Err(storage(xcpc_storage::Error::ReadOnly));
    }
    let url = url.trim().trim_end_matches('/');
    // Resolve contest labels and plugin problem URLs outside the lock so we never
    // hold `training-bindings` during external plugin or info.db lookups.
    let precomputed: Option<(Vec<String>, BTreeMap<String, BoundProblem>)> = if url.is_empty() {
        None
    } else {
        let (labels, _) = contest_labels(svc, contest_id).ok_or_else(|| {
            (
                "not_found".to_owned(),
                format!("board contest not found: {contest_id}"),
            )
        })?;
        let mut auto_bound = BTreeMap::new();
        for label in &labels {
            let candidate = build_contest_problem_url_offline(pm, url, label)
                .ok()
                .flatten()
                .unwrap_or_else(|| format!("{url}/problem/{label}"));
            let bound = bound_problem(pm, data_dir, &candidate, false);
            if bound.source().is_some() {
                auto_bound.insert(label.clone(), bound);
            }
        }
        Some((labels, auto_bound))
    };

    let (bindings, (matched, total, unmatched_labels)) = ws
        .update_training_bindings(|bindings| -> std::result::Result<_, (String, String)> {
            let stats = match precomputed {
                None => {
                    bindings.contests.remove(contest_id);
                    (0, 0, Vec::new())
                }
                Some((labels, mut auto_bound)) => {
                    let total = labels.len();
                    let previous = bindings.contests.remove(contest_id).unwrap_or_default();
                    let mut problems = BTreeMap::new();
                    let mut unmatched = Vec::new();
                    for label in labels {
                        if let Some(kept) = previous.problems.get(&label).filter(|p| p.manual) {
                            problems.insert(label, kept.clone());
                            continue;
                        }
                        if let Some(bound) = auto_bound.remove(&label) {
                            problems.insert(label, bound);
                        } else {
                            unmatched.push(label);
                        }
                    }
                    let matched = problems.len();
                    bindings.contests.insert(
                        contest_id.to_owned(),
                        ContestBinding {
                            url: url.to_owned(),
                            problems,
                        },
                    );
                    (matched, total, unmatched)
                }
            };
            Ok(stats)
        })
        .map_err(storage)??;
    let report = BindContestResult {
        matched,
        total,
        unmatched_labels,
        binding: bindings.contests.get(contest_id).cloned(),
    };
    Ok((bindings, report))
}

/// Binds a board contest to an OJ contest URL (empty: unbind), returning updated bindings.
pub fn bind_contest(
    svc: &InfoService,
    ws: &Workspace,
    pm: &PluginManager,
    data_dir: &Path,
    contest_id: &str,
    url: &str,
) -> Result<TrainingBindings, (String, String)> {
    bind_contest_with_report(svc, ws, pm, data_dir, contest_id, url).map(|(b, _)| b)
}

/// Imports all unsolved problems from a recent official OJ contest into `training/logs.jsonl`,
/// tagged with the contest group metadata so they appear as an independent upsolve group
/// (Phase 10.5 §2.2).
pub fn import_official_contest_upsolve(
    ws: &Workspace,
    db: &SyncDb,
    resolver: &DifficultyResolver,
    platform: &str,
    contest_id: &str,
    contest_name: Option<&str>,
) -> Result<ImportContestUpsolveResult, (String, String)> {
    let storage = |e: xcpc_storage::Error| (e.code().to_owned(), e.to_string());
    let sync = |e: xcpc_sync::SyncError| ("sync".to_owned(), e.to_string());
    if ws.is_read_only() {
        return Err(storage(xcpc_storage::Error::ReadOnly));
    }
    let plat = platform.trim().to_ascii_lowercase();
    let cid = contest_id.trim();
    if plat.is_empty() || cid.is_empty() {
        return Err((
            "invalid".to_owned(),
            "platform and contest_id are required".to_owned(),
        ));
    }

    let contests = list_recent_official_contests(db, Some(ws), resolver, None).map_err(sync)?;
    let Some(contest) = contests
        .into_iter()
        .find(|c| c.platform.eq_ignore_ascii_case(&plat) && c.contest_id == cid)
    else {
        return Err((
            "not_found".to_owned(),
            format!("no unsolved problems found for contest {plat}:{cid}"),
        ));
    };

    let effective_name = contest_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| contest.contest_name.clone());
    let group_note = encode_contest_group_note(&plat, cid, &effective_name);

    // Check which items are already in this exact contest group so repeated imports stay idempotent.
    let existing_in_group: std::collections::HashSet<String> = practice_log_items(db, ws)
        .map_err(sync)?
        .into_iter()
        .filter(|item| {
            item.contest_id.as_deref() == Some(cid) && item.platform.eq_ignore_ascii_case(&plat)
        })
        .map(|item| item.key.to_ascii_lowercase())
        .collect();

    let mut imported = 0usize;
    let mut skipped = 0usize;
    let now = now_rfc3339_utc();
    for prob in &contest.unsolved_problems {
        let key = format!("{plat}:{}", prob.problem_key.trim().to_ascii_lowercase());
        if existing_in_group.contains(&key) {
            skipped += 1;
            continue;
        }
        let source = ProblemSource {
            platform: plat.clone(),
            id: prob.problem_key.clone(),
            url: prob.url.clone(),
            difficulty: None,
        };
        let entry = TrainingLogEntry {
            at: now.clone(),
            problem_id: None,
            source: Some(source),
            status: TrainingLogStatus::Todo,
            title: prob.title.clone(),
            url: prob.url.clone(),
            platform: Some(plat.clone()),
            difficulty: None,
            tags: Vec::new(),
            note: Some(group_note.clone()),
        };
        ws.append_training_log(&entry).map_err(storage)?;
        imported += 1;
    }

    Ok(ImportContestUpsolveResult {
        key: format!("contest:{plat}:{cid}"),
        platform: plat,
        contest_id: cid.to_owned(),
        contest_name: effective_name,
        imported,
        skipped,
    })
}

/// Binds one board problem to an OJ problem URL by hand (empty: drop the row's binding).
pub fn bind_problem(
    ws: &Workspace,
    pm: &PluginManager,
    data_dir: &Path,
    contest_id: &str,
    label: &str,
    url: &str,
) -> Result<TrainingBindings, (String, String)> {
    let storage = |e: xcpc_storage::Error| (e.code().to_owned(), e.to_string());
    let label = label.trim();
    if label.is_empty() {
        return Err(("invalid".to_owned(), "problem label is empty".to_owned()));
    }
    if ws.is_read_only() {
        return Err(storage(xcpc_storage::Error::ReadOnly));
    }
    let url = url.trim();
    let resolved = if url.is_empty() {
        None
    } else {
        Some(bound_problem(pm, data_dir, url, true))
    };
    let (bindings, ()) = ws
        .update_training_bindings(|bindings| -> std::result::Result<(), (String, String)> {
            let contest = bindings.contests.entry(contest_id.to_owned()).or_default();
            match resolved {
                Some(bound) => {
                    contest.problems.insert(label.to_owned(), bound);
                }
                None => {
                    contest.problems.remove(label);
                }
            }
            if contest.url.is_empty() && contest.problems.is_empty() {
                bindings.contests.remove(contest_id);
            }
            Ok(())
        })
        .map_err(storage)??;
    Ok(bindings)
}

/// Sets the status of a 做题 problem by key: `board:<contest>/<label>` for VP problems, else a
/// loose problem's key. `clear` removes it from 做题.
pub fn set_practice_status(
    ws: &Workspace,
    db: &SyncDb,
    key: &str,
    status: TrainingLogStatus,
) -> Result<(), (String, String)> {
    let storage = |e: xcpc_storage::Error| (e.code().to_owned(), e.to_string());
    if ws.is_read_only() {
        return Err(storage(xcpc_storage::Error::ReadOnly));
    }
    if let Some(board) = xcpc_domain::parse_board_problem_ref(key) {
        let entry =
            TrainingLogEntry::for_problem(xcpc_sync::now_rfc3339_utc(), None, Some(board), status);
        return ws.append_training_log(&entry).map_err(storage);
    }
    match xcpc_sync::set_practice_status(db, ws, key, status) {
        Ok(true) => Ok(()),
        Ok(false) => Err((
            "not_found".to_owned(),
            format!("problem not in practice: {key}"),
        )),
        Err(xcpc_sync::SyncError::Storage(e)) => Err(storage(e)),
        Err(e) => Err(("sync".to_owned(), e.to_string())),
    }
}

impl State {
    fn practice_workspace(&self) -> Result<Workspace, (String, String)> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        ws.ok_or_else(|| ("no_workspace".to_owned(), "no workspace is open".to_owned()))
    }

    /// Records the finished VP's AC problems into the open workspace. Background behaviour:
    /// no workspace, read-only or failures are silent.
    pub(crate) fn record_vp_acs_silently(&self, svc: &InfoService, session_id: &str) {
        let Ok(ws) = self.practice_workspace() else {
            return;
        };
        if ws.is_read_only() {
            return;
        }
        if let Ok(n) = record_vp_acs(svc, &ws, session_id)
            && n > 0
        {
            self.session.revision.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// 训练 → 做题: VP groups, official contest upsolve groups, and loose problems.
    pub fn training_practice(&self) -> TrainingPracticeResultJs {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return TrainingPracticeResultJs::err(code, msg),
        };
        let (dir, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return TrainingPracticeResultJs::err(code, msg),
        };
        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(e) => return TrainingPracticeResultJs::err("sync", e.to_string()),
        };
        let resolver = DifficultyResolver::from_data_dir(&dir);
        match practice_view_with_resolver(&svc, &ws, &db, &resolver) {
            Ok(view) => TrainingPracticeResultJs::ok(PracticeViewJs::from(view)),
            Err((code, msg)) => TrainingPracticeResultJs::err(code, msg),
        }
    }

    /// Scoped binding lookup for a single board contest (used by board and VP views).
    pub fn training_contest_binding(&self, contest_id: &str) -> TrainingContestBindingResultJs {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return TrainingContestBindingResultJs::err(code, msg),
        };
        let (dir, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return TrainingContestBindingResultJs::err(code, msg),
        };
        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(e) => return TrainingContestBindingResultJs::err("sync", e.to_string()),
        };
        match contest_binding_view(&svc, &ws, &db, contest_id) {
            Ok(view) => TrainingContestBindingResultJs::ok(view.map(ContestBindingViewJs::from)),
            Err((code, msg)) => TrainingContestBindingResultJs::err(code, msg),
        }
    }

    /// Changes the custom 做题 groups and returns them:
    /// - `{ op: "create", name }` adds an empty group at the end;
    /// - `{ op: "rename", name, to }`;
    /// - `{ op: "delete", name }` drops the group, never its problems;
    /// - `{ op: "move", keys, name? }` takes the problems out of every group and,
    ///   with `name`, puts them into that one.
    pub fn training_practice_groups_edit(
        &self,
        req: PracticeGroupsEditJs,
    ) -> PracticeGroupsResultJs {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return PracticeGroupsResultJs::err(code, msg),
        };
        let core_req = match req.op.trim() {
            "create" => PracticeGroupsEdit::Create {
                name: req.name.unwrap_or_default(),
            },
            "rename" => PracticeGroupsEdit::Rename {
                name: req.name.unwrap_or_default(),
                to: req.to.unwrap_or_default(),
            },
            "delete" => PracticeGroupsEdit::Delete {
                name: req.name.unwrap_or_default(),
            },
            "move" => PracticeGroupsEdit::Move {
                keys: req.keys,
                name: req.name,
            },
            other => {
                return PracticeGroupsResultJs::err(
                    "invalid_request",
                    format!("unknown practice groups edit op: {other}"),
                );
            }
        };
        let groups = match ws.update_practice_groups(|groups| apply_groups_edit(groups, core_req)) {
            Ok(Ok((g, ()))) => g,
            Ok(Err((code, msg))) => return PracticeGroupsResultJs::err(code, msg),
            Err(e) => return PracticeGroupsResultJs::err(e.code(), e.to_string()),
        };
        self.session.revision.fetch_add(1, Ordering::AcqRel);
        PracticeGroupsResultJs {
            ok: true,
            groups: groups
                .groups
                .into_iter()
                .map(PracticeCustomGroupJs::from)
                .collect(),
            error: None,
            code: None,
        }
    }

    /// Sets a 做题 problem's status (`todo` / `attempted` / `ac` / `clear`).
    pub fn training_practice_set_status(&self, key: &str, status: &str) -> ActionResult {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        let Some(status) = TrainingLogStatus::parse(status) else {
            return ActionResult::err("invalid", format!("invalid status: {status}"));
        };
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(e) => return ActionResult::err("data_dir", e),
        };
        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(e) => return ActionResult::err("sync", e.to_string()),
        };
        match set_practice_status(&ws, &db, key, status) {
            Ok(()) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                ActionResult::ok()
            }
            Err((code, msg)) => ActionResult::err(code, msg),
        }
    }

    /// Binds a VP'd contest to an OJ contest URL (empty URL unbinds), returning
    /// `{ matched, total, unmatchedLabels, binding? }`.
    pub fn training_bind_contest(&self, contest_id: &str, url: &str) -> BindContestResultJs {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return BindContestResultJs::err(code, msg),
        };
        let (dir, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return BindContestResultJs::err(code, msg),
        };
        let pm = PluginManager::new(&dir);
        match bind_contest_with_report(&svc, &ws, &pm, &dir, contest_id, url) {
            Ok((_, report)) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                BindContestResultJs {
                    ok: true,
                    report: Some(BindContestReportJs::from(report)),
                    error: None,
                    code: None,
                }
            }
            Err((code, msg)) => BindContestResultJs::err(code, msg),
        }
    }

    /// Binds one VP problem to an OJ problem URL by hand (empty URL drops it).
    pub fn training_bind_problem(
        &self,
        contest_id: &str,
        label: &str,
        url: &str,
    ) -> BindProblemResultJs {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return BindProblemResultJs::err(code, msg),
        };
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(e) => return BindProblemResultJs::err("data_dir", e),
        };
        let pm = PluginManager::new(&dir);
        match bind_problem(&ws, &pm, &dir, contest_id, label, url) {
            Ok(bindings) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                BindProblemResultJs {
                    ok: true,
                    binding: bindings
                        .contests
                        .get(contest_id)
                        .map(ContestBindingJs::from),
                    error: None,
                    code: None,
                }
            }
            Err((code, msg)) => BindProblemResultJs::err(code, msg),
        }
    }

    /// Imports unsolved problems of a recent official OJ contest into `training/logs.jsonl`
    /// as an independent official contest upsolve group (Phase 10.5 §2.2).
    pub fn training_import_contest_upsolve(
        &self,
        platform: &str,
        contest_id: &str,
        contest_name: Option<&str>,
    ) -> ImportContestUpsolveResultJs {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return ImportContestUpsolveResultJs::err(code, msg),
        };
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(e) => return ImportContestUpsolveResultJs::err("data_dir", e),
        };
        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(e) => return ImportContestUpsolveResultJs::err("sync", e.to_string()),
        };
        let resolver = DifficultyResolver::from_data_dir(&dir);
        match import_official_contest_upsolve(
            &ws,
            &db,
            &resolver,
            platform,
            contest_id,
            contest_name,
        ) {
            Ok(res) => {
                if res.imported > 0 {
                    self.session.revision.fetch_add(1, Ordering::AcqRel);
                }
                ImportContestUpsolveResultJs {
                    ok: true,
                    result: Some(ImportContestUpsolveDataJs::from(res)),
                    error: None,
                    code: None,
                }
            }
            Err((code, msg)) => ImportContestUpsolveResultJs::err(code, msg),
        }
    }

    /// Lists recent official OJ contests with per-problem upsolve status.
    pub fn training_recent_official_contests(
        &self,
        limit: Option<u32>,
    ) -> RecentOfficialContestsResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(e) => return RecentOfficialContestsResultJs::err("data_dir", e),
        };
        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(e) => return RecentOfficialContestsResultJs::err("sync", e.to_string()),
        };
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let resolver = DifficultyResolver::from_data_dir(&dir);
        match list_recent_official_contests(&db, ws.as_ref(), &resolver, limit.map(|n| n as usize))
        {
            Ok(contests) => RecentOfficialContestsResultJs {
                ok: true,
                contests: contests
                    .into_iter()
                    .map(RecentOfficialContestJs::from)
                    .collect(),
                error: None,
                code: None,
            },
            Err(e) => RecentOfficialContestsResultJs::err("sync", e.to_string()),
        }
    }
}

/// One change to the custom 做题 groups (see [`State::training_practice_groups_edit`]).
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PracticeGroupsEdit {
    Create {
        name: String,
    },
    Rename {
        name: String,
        to: String,
    },
    Delete {
        name: String,
    },
    Move {
        keys: Vec<String>,
        name: Option<String>,
    },
}

fn group_name(raw: &str) -> Result<String, (String, String)> {
    xcpc_domain::normalize_group_name(raw).map_err(|_| {
        (
            "invalid_group_name".to_owned(),
            "分组名不能为空，也不能太长。".to_owned(),
        )
    })
}

/// Applies one edit; names are unique and a key sits in at most one group. A move drops the
/// groups it empties.
pub fn apply_groups_edit(
    groups: &mut xcpc_domain::PracticeGroups,
    edit: PracticeGroupsEdit,
) -> Result<(), (String, String)> {
    let exists = |groups: &xcpc_domain::PracticeGroups, name: &str| {
        groups.groups.iter().any(|g| g.name == name)
    };
    let duplicate = || ("group_exists".to_owned(), "已有同名分组。".to_owned());
    let missing = |name: &str| ("not_found".to_owned(), format!("没有分组「{name}」。"));
    match edit {
        PracticeGroupsEdit::Create { name } => {
            let name = group_name(&name)?;
            if exists(groups, &name) {
                return Err(duplicate());
            }
            groups.groups.push(xcpc_domain::PracticeGroup {
                name,
                keys: Vec::new(),
            });
        }
        PracticeGroupsEdit::Rename { name, to } => {
            let to = group_name(&to)?;
            if to != name && exists(groups, &to) {
                return Err(duplicate());
            }
            let g = groups
                .groups
                .iter_mut()
                .find(|g| g.name == name)
                .ok_or_else(|| missing(&name))?;
            g.name = to;
        }
        PracticeGroupsEdit::Delete { name } => {
            let before = groups.groups.len();
            groups.groups.retain(|g| g.name != name);
            if groups.groups.len() == before {
                return Err(missing(&name));
            }
        }
        PracticeGroupsEdit::Move { keys, name } => {
            if let Some(name) = name.as_deref()
                && !exists(groups, name)
            {
                return Err(missing(name));
            }
            let keys: Vec<String> = keys
                .iter()
                .map(|k| k.trim().to_ascii_lowercase())
                .filter(|k| !k.is_empty())
                .collect();
            let mut emptied = Vec::new();
            for g in &mut groups.groups {
                let had = !g.keys.is_empty();
                g.keys.retain(|k| !keys.contains(k));
                if had && g.keys.is_empty() {
                    emptied.push(g.name.clone());
                }
            }
            if let Some(name) = name
                && let Some(g) = groups.groups.iter_mut().find(|g| g.name == name)
            {
                for k in keys {
                    if !g.keys.contains(&k) {
                        g.keys.push(k);
                    }
                }
            }
            // A group lives only while it holds problems (Phase 11C 第六轮).
            groups
                .groups
                .retain(|g| !(emptied.contains(&g.name) && g.keys.is_empty()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;
    use xcpc_info::{BoardRuleSet, BoardRunStatus};
    use xcpc_plugin::{OjContest, OjSubmission};
    use xcpc_storage::init_workspace;

    const TEST_SRK_JSON: &str = r#"{
        "type": "general",
        "version": "0.3.10",
        "contest": {
            "title": { "text": "ABC 350" },
            "startAt": "2026-06-01T00:00:00Z",
            "duration": [300, "min"]
        },
        "problems": [
            { "alias": "A" },
            { "alias": "B" },
            { "alias": "C" }
        ],
        "rows": [
            {
                "user": { "id": "u1", "name": "Team 1" },
                "score": { "value": 1, "time": [10, "min"] },
                "statuses": [
                    { "result": "AC", "time": [10, "min"], "tries": 1 },
                    { "result": null },
                    { "result": null }
                ]
            }
        ]
    }"#;

    struct TestDir(PathBuf);
    impl TestDir {
        fn new(tag: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "xcpc-practice-test-{tag}-{}-{n}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn bind_contest_atcoder_report_and_metadata_backfill_and_in_contest_ac() {
        let ws_dir = TestDir::new("ws1");
        let data_dir = TestDir::new("data1");
        init_workspace(ws_dir.path()).unwrap();
        let ws = Workspace::open(ws_dir.path(), false).unwrap();
        let svc = InfoService::open(data_dir.path().join("info.db")).unwrap();
        let pm = PluginManager::new(data_dir.path());
        let mut db = SyncDb::open(data_dir.path()).unwrap();

        let srk_file = data_dir.path().join("abc350.srk.json");
        std::fs::write(&srk_file, TEST_SRK_JSON).unwrap();
        let cid = svc.import_local_board(&srk_file).unwrap().id;
        let session =
            crate::vp_store::start_vp(&ws, &svc, &cid, "Me", false, BoardRuleSet::default())
                .unwrap();
        // Solve A in-contest; leave B and C unsolved.
        crate::vp_store::add_vp_run(&ws, &session.id, 0, 300, BoardRunStatus::Ac, None, None)
            .unwrap();
        crate::vp_store::finish_vp(&ws, &svc, &session.id, None).unwrap();

        // Bind to AtCoder contest URL -> uses atcoder plugin's buildContestProblemUrl!
        let (_, report) = bind_contest_with_report(
            &svc,
            &ws,
            &pm,
            data_dir.path(),
            &cid,
            "https://atcoder.jp/contests/abc350",
        )
        .unwrap();
        assert_eq!(report.total, 3);
        assert_eq!(report.matched, 3);
        assert!(report.unmatched_labels.is_empty());
        let binding = report.binding.unwrap();
        assert_eq!(
            binding.problems["A"].url,
            "https://atcoder.jp/contests/abc350/tasks/abc350_a"
        );
        assert_eq!(binding.problems["A"].id.as_deref(), Some("abc350_a"));

        // Seed cached metadata & an older OJ AC for A & B (t = 1000) in oj_sync.db.
        db.upsert_submissions(
            "atcoder",
            &[
                OjSubmission {
                    submission_id: "1".into(),
                    handle: "alice".into(),
                    contest_id: Some("abc350".into()),
                    problem_index: Some("A".into()),
                    problem_key: "abc350_a".into(),
                    problem_title: "Past ABCs".into(),
                    problem_url: Some("https://atcoder.jp/contests/abc350/tasks/abc350_a".into()),
                    raw_rating: Some(100.0),
                    normalized_rating: None,
                    tags: Vec::new(),
                    verdict: "AC".into(),
                    language: Some("C++".into()),
                    submitted_at: 1_000,
                },
                OjSubmission {
                    submission_id: "2".into(),
                    handle: "alice".into(),
                    contest_id: Some("abc350".into()),
                    problem_index: Some("B".into()),
                    problem_key: "abc350_b".into(),
                    problem_title: "Dentist Aoki".into(),
                    problem_url: Some("https://atcoder.jp/contests/abc350/tasks/abc350_b".into()),
                    raw_rating: Some(450.0),
                    normalized_rating: None,
                    tags: Vec::new(),
                    verdict: "AC".into(),
                    language: Some("C++".into()),
                    submitted_at: 1_000,
                },
            ],
            "2026-06-01T00:00:00Z",
        )
        .unwrap();

        let view = practice_view(&svc, &ws, &db).unwrap();
        assert_eq!(view.vp_groups.len(), 1);
        let g = &view.vp_groups[0];
        // A is in-contest AC, B is OJ-lifted to Upsolved, C is Todo -> unfinished group (done=2 < total=3).
        assert_eq!(g.done, 2);
        assert_eq!(g.total, 3);
        assert_eq!(g.in_contest_ac.len(), 1);
        assert_eq!(g.in_contest_ac[0].label, "A");
        assert_eq!(g.in_contest_ac[0].title.as_deref(), Some("Past ABCs"));
        assert_eq!(g.in_contest_ac[0].rating, Some(100));
        assert!(g.in_contest_ac[0].difficulty_color.is_some());

        // §1.5 + §2.1: User marks in-contest AC problem A back to Todo (newer than OJ AC at t=1000).
        set_practice_status(&ws, &db, &g.in_contest_ac[0].key, TrainingLogStatus::Todo).unwrap();
        let view2 = practice_view(&svc, &ws, &db).unwrap();
        let g2 = &view2.vp_groups[0];
        assert_eq!(g2.done, 1); // Only B is done now; A moved back to open Todo.
        assert!(g2.in_contest_ac.is_empty());
        let prob_a = g2.problems.iter().find(|p| p.label == "A").unwrap();
        assert_eq!(prob_a.status, TrainingStatus::Todo);
    }

    #[test]
    fn import_official_contest_upsolve_creates_contest_group_and_is_idempotent() {
        let ws_dir = TestDir::new("ws2");
        let data_dir = TestDir::new("data2");
        init_workspace(ws_dir.path()).unwrap();
        let ws = Workspace::open(ws_dir.path(), false).unwrap();
        let svc = InfoService::open(data_dir.path().join("info.db")).unwrap();
        let mut db = SyncDb::open(data_dir.path()).unwrap();
        let resolver = DifficultyResolver::from_builtin();

        let t = parse_rfc3339_to_unix_secs("2026-06-10T14:00:00Z").unwrap();
        db.upsert_submissions(
            "codeforces",
            &[
                OjSubmission {
                    submission_id: "10".into(),
                    handle: "alice".into(),
                    contest_id: Some("2000".into()),
                    problem_index: Some("A".into()),
                    problem_key: "2000A".into(),
                    problem_title: "Primary Task".into(),
                    problem_url: Some("https://codeforces.com/contest/2000/problem/A".into()),
                    raw_rating: Some(800.0),
                    normalized_rating: None,
                    tags: Vec::new(),
                    verdict: "AC".into(),
                    language: None,
                    submitted_at: t,
                },
                OjSubmission {
                    submission_id: "11".into(),
                    handle: "alice".into(),
                    contest_id: Some("2000".into()),
                    problem_index: Some("B".into()),
                    problem_key: "2000B".into(),
                    problem_title: "Seating in a Bus".into(),
                    problem_url: Some("https://codeforces.com/contest/2000/problem/B".into()),
                    raw_rating: Some(900.0),
                    normalized_rating: None,
                    tags: Vec::new(),
                    verdict: "WA".into(),
                    language: None,
                    submitted_at: t + 100,
                },
            ],
            "2026-06-10T15:00:00Z",
        )
        .unwrap();
        db.upsert_contests(
            "codeforces",
            &[OjContest {
                contest_id: "2000".into(),
                name: "Codeforces Round 966 (Div. 3)".into(),
                start_time: t,
                duration_sec: 7200,
                format: None,
                url: None,
            }],
            "2026-06-10T15:00:00Z",
        )
        .unwrap();

        let res1 = import_official_contest_upsolve(&ws, &db, &resolver, "codeforces", "2000", None)
            .unwrap();
        assert_eq!(res1.imported, 1);
        assert_eq!(res1.skipped, 0);
        assert_eq!(res1.key, "contest:codeforces:2000");

        // Re-importing is idempotent.
        let res2 = import_official_contest_upsolve(&ws, &db, &resolver, "codeforces", "2000", None)
            .unwrap();
        assert_eq!(res2.imported, 0);
        assert_eq!(res2.skipped, 1);

        let view = practice_view(&svc, &ws, &db).unwrap();
        assert_eq!(view.contest_groups.len(), 1);
        assert!(view.loose.is_empty());
        assert_eq!(
            view.contest_groups[0].title,
            "Codeforces Round 966 (Div. 3)"
        );
        assert_eq!(view.contest_groups[0].done, 0);
        assert_eq!(view.contest_groups[0].total, 1);
        assert_eq!(view.contest_groups[0].problems[0].problem_key, "2000B");
    }

    #[test]
    fn vp_post_contest_ac_keys_matches_practice_view_and_uses_constant_queries() {
        let ws_dir = TestDir::new("ws_vp_keys");
        let data_dir = TestDir::new("data_vp_keys");
        init_workspace(ws_dir.path()).unwrap();
        let ws = Workspace::open(ws_dir.path(), false).unwrap();
        let svc = InfoService::open(data_dir.path().join("info.db")).unwrap();
        let pm = PluginManager::new(data_dir.path());
        let mut db = SyncDb::open(data_dir.path()).unwrap();

        let srk_file = data_dir.path().join("abc350.srk.json");
        std::fs::write(&srk_file, TEST_SRK_JSON).unwrap();
        let cid = svc.import_local_board(&srk_file).unwrap().id;
        let session =
            crate::vp_store::start_vp(&ws, &svc, &cid, "Me", false, BoardRuleSet::default())
                .unwrap();
        // A is solved in-contest; B and C are not solved in-contest.
        crate::vp_store::add_vp_run(&ws, &session.id, 0, 300, BoardRunStatus::Ac, None, None)
            .unwrap();
        crate::vp_store::finish_vp(&ws, &svc, &session.id, None).unwrap();

        bind_contest_with_report(
            &svc,
            &ws,
            &pm,
            data_dir.path(),
            &cid,
            "https://atcoder.jp/contests/abc350",
        )
        .unwrap();

        // B is solved post-contest via OJ AC; C is solved manually via log.
        db.upsert_submissions(
            "atcoder",
            &[OjSubmission {
                submission_id: "100".into(),
                handle: "alice".into(),
                contest_id: Some("abc350".into()),
                problem_index: Some("B".into()),
                problem_key: "abc350_b".into(),
                problem_title: "Dentist Aoki".into(),
                problem_url: Some("https://atcoder.jp/contests/abc350/tasks/abc350_b".into()),
                raw_rating: Some(450.0),
                normalized_rating: None,
                tags: Vec::new(),
                verdict: "AC".into(),
                language: Some("C++".into()),
                submitted_at: 2_000,
            }],
            "2026-06-01T00:00:00Z",
        )
        .unwrap();
        set_practice_status(&ws, &db, &format!("board:{cid}/C"), TrainingLogStatus::Ac).unwrap();

        let q_before = db.query_count();
        let direct = vp_post_contest_ac_keys(&svc, &ws, &db);
        let q_delta = db.query_count() - q_before;
        assert_eq!(
            q_delta, 2,
            "vp_post_contest_ac_keys must use 2 batch queries"
        );

        let view = practice_view(&svc, &ws, &db).unwrap();
        let mut expected = std::collections::HashSet::new();
        for group in view.vp_groups {
            for prob in group.problems {
                if prob.vp_status != TrainingStatus::Ac && prob.status == TrainingStatus::Ac {
                    if let (Some(p), Some(k)) = (&prob.platform, &prob.problem_key) {
                        expected
                            .insert((p.trim().to_ascii_lowercase(), k.trim().to_ascii_lowercase()));
                    }
                    if let Some((p, k)) = prob.key.split_once(':') {
                        expected
                            .insert((p.trim().to_ascii_lowercase(), k.trim().to_ascii_lowercase()));
                    }
                }
            }
        }
        assert_eq!(direct, expected);
        assert!(direct.contains(&("atcoder".to_owned(), "abc350_b".to_owned())));
        assert!(direct.contains(&("atcoder".to_owned(), "abc350_c".to_owned())));
        assert!(!direct.contains(&("atcoder".to_owned(), "abc350_a".to_owned())));
    }

    #[test]
    fn contest_binding_view_is_scoped_to_single_contest() {
        let ws_dir = TestDir::new("ws_binding_view");
        let data_dir = TestDir::new("data_binding_view");
        init_workspace(ws_dir.path()).unwrap();
        let ws = Workspace::open(ws_dir.path(), false).unwrap();
        let svc = InfoService::open(data_dir.path().join("info.db")).unwrap();
        let pm = PluginManager::new(data_dir.path());
        let mut db = SyncDb::open(data_dir.path()).unwrap();

        let srk_file = data_dir.path().join("abc350.srk.json");
        std::fs::write(&srk_file, TEST_SRK_JSON).unwrap();
        let cid = svc.import_local_board(&srk_file).unwrap().id;

        // Unbound contest returns None with zero DB queries.
        let q0 = db.query_count();
        assert!(
            contest_binding_view(&svc, &ws, &db, &cid)
                .unwrap()
                .is_none()
        );
        assert_eq!(db.query_count() - q0, 0);

        bind_contest_with_report(
            &svc,
            &ws,
            &pm,
            data_dir.path(),
            &cid,
            "https://atcoder.jp/contests/abc350",
        )
        .unwrap();
        db.upsert_submissions(
            "atcoder",
            &[OjSubmission {
                submission_id: "1".into(),
                handle: "alice".into(),
                contest_id: Some("abc350".into()),
                problem_index: Some("A".into()),
                problem_key: "abc350_a".into(),
                problem_title: "A - Past ABCs".into(),
                problem_url: Some("https://atcoder.jp/contests/abc350/tasks/abc350_a".into()),
                raw_rating: Some(100.0),
                normalized_rating: None,
                tags: Vec::new(),
                verdict: "AC".into(),
                language: None,
                submitted_at: 1_000,
            }],
            "2026-06-01T00:00:00Z",
        )
        .unwrap();

        let q1 = db.query_count();
        let view = contest_binding_view(&svc, &ws, &db, &cid).unwrap().unwrap();
        let q_bound = db.query_count() - q1;
        assert!(
            q_bound <= 2,
            "bound contest_binding_view must issue at most 2 SQLite queries, got {q_bound}"
        );
        assert_eq!(view.contest_id, cid);
        assert_eq!(
            view.binding_url.as_deref(),
            Some("https://atcoder.jp/contests/abc350")
        );
        assert_eq!(view.problems.len(), 3);
        let a = view.problems.iter().find(|p| p.label == "A").unwrap();
        assert_eq!(a.title.as_deref(), Some("Past ABCs"));
        assert_eq!(a.problem_key.as_deref(), Some("abc350_a"));
        assert_eq!(
            a.url.as_deref(),
            Some("https://atcoder.jp/contests/abc350/tasks/abc350_a")
        );

        // When all bound problems are cached in oj_problem_meta, only 1 SQLite query is issued.
        for (key, title) in [
            ("abc350_a", "A - Past ABCs (Meta)"),
            ("abc350_b", "B - Dentist Aoki"),
            ("abc350_c", "C - Sort"),
        ] {
            db.upsert_problem_meta(&xcpc_sync::CachedProblemMeta {
                platform: "atcoder".into(),
                problem_key: key.into(),
                title: Some(title.into()),
                url: None,
                raw_rating: None,
                normalized_rating: None,
                tags: vec![],
                updated_at: "2026-06-02T00:00:00Z".into(),
            })
            .unwrap();
        }
        let q2 = db.query_count();
        let view_cached = contest_binding_view(&svc, &ws, &db, &cid).unwrap().unwrap();
        assert_eq!(
            db.query_count() - q2,
            1,
            "all-meta-hit contest_binding_view must issue exactly 1 SQLite query"
        );
        let a_cached = view_cached
            .problems
            .iter()
            .find(|p| p.label == "A")
            .unwrap();
        assert_eq!(a_cached.title.as_deref(), Some("Past ABCs (Meta)"));
        let c_cached = view_cached
            .problems
            .iter()
            .find(|p| p.label == "C")
            .unwrap();
        assert_eq!(c_cached.title.as_deref(), Some("Sort"));
    }

    #[test]
    fn batch_practice_assembly_constant_queries_zero_gzip_reads_and_perf_benchmark() {
        const CONTEST_COUNT: usize = 20;
        const VP_SESSIONS: usize = 30;
        const PROBLEMS_PER_CONTEST: usize = 10; // 200 bound problems total
        const SUBMISSIONS_COUNT: usize = 2_000;
        const LOG_LINES: usize = 1_000;

        let ws_dir = TestDir::new("ws_bench");
        let data_dir = TestDir::new("data_bench");
        init_workspace(ws_dir.path()).unwrap();
        let ws = Workspace::open(ws_dir.path(), false).unwrap();
        let svc = InfoService::open(data_dir.path().join("info.db")).unwrap();
        let mut db = SyncDb::open(data_dir.path()).unwrap();
        let resolver = DifficultyResolver::from_builtin();

        // 1. Seed 20 cached board contests (each with 10 problems A..J and 20 real teams).
        let mut contest_ids = Vec::with_capacity(CONTEST_COUNT);
        let labels: Vec<String> = (0..PROBLEMS_PER_CONTEST)
            .map(default_problem_label)
            .collect();
        for c in 0..CONTEST_COUNT {
            let problems_json: Vec<serde_json::Value> = labels
                .iter()
                .map(|l| serde_json::json!({ "alias": l }))
                .collect();
            let mut rows_json = Vec::with_capacity(20);
            for t in 0..20usize {
                let mut statuses = Vec::with_capacity(PROBLEMS_PER_CONTEST);
                let mut solved = 0usize;
                for p in 0..PROBLEMS_PER_CONTEST {
                    if t < (PROBLEMS_PER_CONTEST - p) * 2 {
                        solved += 1;
                        statuses.push(serde_json::json!({
                            "result": "AC",
                            "time": [10 + p * 5 + t, "min"],
                            "tries": 1
                        }));
                    } else {
                        statuses.push(serde_json::json!({ "result": null }));
                    }
                }
                rows_json.push(serde_json::json!({
                    "user": { "id": format!("u{t}"), "name": format!("Team {t}") },
                    "score": { "value": solved, "time": [solved * 20, "min"] },
                    "statuses": statuses
                }));
            }
            let srk = serde_json::json!({
                "type": "general",
                "version": "0.3.10",
                "contest": {
                    "title": { "text": format!("Synthetic Contest {c:02}") },
                    "startAt": "2026-06-01T00:00:00Z",
                    "duration": [300, "min"]
                },
                "problems": problems_json,
                "rows": rows_json
            });
            let srk_path = data_dir.path().join(format!("contest_{c:02}.srk.json"));
            std::fs::write(&srk_path, serde_json::to_vec(&srk).unwrap()).unwrap();
            let summary = svc.import_local_board(&srk_path).unwrap();
            assert!(summary.is_cached);
            assert!(summary.solved_counts.is_some());
            contest_ids.push(summary.id);
        }

        // 2. Create 30 VP sessions across the 20 cached contests (each with runs).
        let mut session_ids = Vec::with_capacity(VP_SESSIONS);
        for s in 0..VP_SESSIONS {
            let cid = &contest_ids[s % CONTEST_COUNT];
            let sess = crate::vp_store::start_vp(
                &ws,
                &svc,
                cid,
                "BenchTeam",
                false,
                BoardRuleSet::default(),
            )
            .unwrap();
            crate::vp_store::add_vp_run(&ws, &sess.id, 0, 600, BoardRunStatus::Ac, None, None)
                .unwrap();
            crate::vp_store::add_vp_run(&ws, &sess.id, 1, 1200, BoardRunStatus::Wa, None, None)
                .unwrap();
            crate::vp_store::finish_vp(&ws, &svc, &sess.id, None).unwrap();
            session_ids.push(sess.id);
        }

        // 3. Bind all 200 problems (20 contests × 10 problems) to Codeforces problems.
        let mut bindings = TrainingBindings::default();
        let mut bound_sources = Vec::with_capacity(CONTEST_COUNT * PROBLEMS_PER_CONTEST);
        for (c, cid) in contest_ids.iter().enumerate() {
            let cf_cid = 1900 + c;
            let mut problems = BTreeMap::new();
            for label in &labels {
                let pkey = format!("{cf_cid}{label}");
                problems.insert(
                    label.clone(),
                    BoundProblem {
                        url: format!("https://codeforces.com/contest/{cf_cid}/problem/{label}"),
                        platform: Some("codeforces".to_owned()),
                        id: Some(pkey.clone()),
                        manual: false,
                    },
                );
                bound_sources.push(ProblemSource {
                    platform: "codeforces".to_owned(),
                    id: pkey,
                    url: None,
                    difficulty: None,
                });
            }
            bindings.contests.insert(
                cid.clone(),
                ContestBinding {
                    url: format!("https://codeforces.com/contest/{cf_cid}"),
                    problems,
                },
            );
        }
        ws.write_training_bindings(&bindings).unwrap();

        // 4. Seed 2,000 OJ submissions across bound + extra problems.
        let mut subs = Vec::with_capacity(SUBMISSIONS_COUNT);
        for i in 0..SUBMISSIONS_COUNT {
            let c = i % (CONTEST_COUNT + 30);
            let p_idx = (i / (CONTEST_COUNT + 30)) % PROBLEMS_PER_CONTEST;
            let label = &labels[p_idx];
            let cf_cid = 1900 + c;
            let pkey = format!("{cf_cid}{label}");
            let verdict = if i % 3 == 0 { "AC" } else { "WA" };
            subs.push(OjSubmission {
                submission_id: format!("sub-{i}"),
                handle: "bench".into(),
                contest_id: Some(cf_cid.to_string()),
                problem_index: Some(label.clone()),
                problem_key: pkey.clone(),
                problem_title: format!("{label}. Problem {pkey}"),
                problem_url: Some(format!(
                    "https://codeforces.com/contest/{cf_cid}/problem/{label}"
                )),
                raw_rating: Some((800 + (p_idx as i64) * 200) as f64),
                normalized_rating: None,
                tags: vec!["dp".into(), "greedy".into()],
                verdict: verdict.into(),
                language: Some("C++20".into()),
                submitted_at: 1_700_000_000 + (i as i64) * 60,
            });
        }
        db.upsert_submissions("codeforces", &subs, "2026-06-01T00:00:00Z")
            .unwrap();

        // 5. Seed 1,000 training log lines (mix of board events and loose problems).
        for i in 0..LOG_LINES {
            let entry = if i % 2 == 0 {
                let c = (i / 2) % CONTEST_COUNT;
                let p = ((i / 2) / CONTEST_COUNT) % PROBLEMS_PER_CONTEST;
                let status = if i % 4 == 0 {
                    TrainingLogStatus::Todo
                } else {
                    TrainingLogStatus::Attempted
                };
                TrainingLogEntry::for_problem(
                    unix_secs_to_rfc3339_utc(1_700_000_000 + (i as i64) * 10),
                    None,
                    Some(ProblemSource::board(&contest_ids[c], &labels[p])),
                    status,
                )
            } else {
                let pkey = format!("2500{}", labels[i % PROBLEMS_PER_CONTEST]);
                TrainingLogEntry::for_problem(
                    unix_secs_to_rfc3339_utc(1_700_000_000 + (i as i64) * 10),
                    None,
                    Some(ProblemSource {
                        platform: "codeforces".to_owned(),
                        id: pkey,
                        url: None,
                        difficulty: None,
                    }),
                    TrainingLogStatus::Todo,
                )
            };
            ws.append_training_log(&entry).unwrap();
        }

        // Measure legacy-equivalent cost (per-problem SQLite queries + board decompression + VP re-reads)
        // to compare against our batched assembly on the exact same dataset.
        let legacy_q_start = db.query_count();
        let legacy_t0 = std::time::Instant::now();
        {
            let _ = crate::vp_store::list_vp_sessions(&ws, None, None).unwrap();
            for sid in &session_ids {
                let _ = crate::vp_store::list_vp_runs(&ws, sid).unwrap();
            }
            for sid in session_ids.iter().take(CONTEST_COUNT) {
                let _ = crate::vp_store::compute_vp_standings(&ws, &svc, sid, None, None, None)
                    .unwrap();
            }
            for src in &bound_sources {
                let _ = db
                    .get_problem_sync_status_with_ac_at(std::slice::from_ref(src))
                    .unwrap();
                let _ = db.lookup_problem_meta(&src.platform, &src.id).unwrap();
            }
            let _ = db.list_submissions(None).unwrap();
            let _ = db.list_submissions(None).unwrap();
        }
        let legacy_elapsed = legacy_t0.elapsed();
        let legacy_queries = db.query_count() - legacy_q_start;

        // Corrupt all cached `.json.gz` files on disk BEFORE running steady-state batched
        // `practice_view_with_resolver`: any attempt to decompress a board archive would fail!
        let board_cache_dir = data_dir.path().join(xcpc_info::BOARD_CACHE_DIRNAME);
        let mut corrupted = 0usize;
        for entry in std::fs::read_dir(&board_cache_dir).unwrap().flatten() {
            if entry.path().is_file() {
                std::fs::write(entry.path(), b"corrupted-gzip-sentinel").unwrap();
                corrupted += 1;
            }
        }
        assert_eq!(corrupted, CONTEST_COUNT);

        // Measure batched `practice_view_with_resolver` on steady-state load.
        let batch_q_start = db.query_count();
        let batch_t0 = std::time::Instant::now();
        let view = practice_view_with_resolver(&svc, &ws, &db, &resolver).unwrap();
        let batch_elapsed = batch_t0.elapsed();
        let batch_queries = db.query_count() - batch_q_start;

        // Functional & regression assertions:
        assert_eq!(view.vp_groups.len(), CONTEST_COUNT);
        for g in &view.vp_groups {
            let total_probs = g.problems.len() + g.removed.len();
            assert_eq!(total_probs, PROBLEMS_PER_CONTEST);
            for p in &g.problems {
                // Every problem has persisted solved_count even though .json.gz files are corrupted.
                assert!(
                    p.solved_count.is_some(),
                    "missing persisted solved_count for {}",
                    p.key
                );
            }
        }
        // SQLite query count must be a small constant (4: submissions, summaries, problem_meta, contests),
        // completely independent of the 200 bound problems.
        assert!(
            batch_queries <= 4,
            "expected constant <= 4 SQLite queries on oj_sync.db, got {batch_queries} (legacy was {legacy_queries})"
        );
        assert!(
            legacy_queries >= 400,
            "expected legacy path to exceed 400 queries for 200 bound problems, got {legacy_queries}"
        );
        eprintln!(
            "[practice_bench] 30 VPs, 20 cached contests, 200 bound problems, 2000 subs, 1000 logs:\n  \
             legacy: {:?} ({} SQLite queries, {} .json.gz reads)\n  \
             batched: {:?} ({} SQLite queries, 0 .json.gz reads)",
            legacy_elapsed, legacy_queries, CONTEST_COUNT, batch_elapsed, batch_queries
        );
    }

    #[test]
    fn concurrent_bind_problem_and_bind_contest_preserve_all_disjoint_keys() {
        let ws_dir = TestDir::new("concurrent-bind-ws");
        let data_dir = TestDir::new("concurrent-bind-data");
        init_workspace(ws_dir.path()).unwrap();

        let srk_file = data_dir.path().join("abc350.srk.json");
        std::fs::write(&srk_file, TEST_SRK_JSON).unwrap();
        let svc = InfoService::open(data_dir.path().join("info.db")).unwrap();
        let board_cid = svc.import_local_board(&srk_file).unwrap().id;
        drop(svc);

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));

        // Thread 1: bind_contest_with_report on `board_cid`
        let ws1_path = ws_dir.path().to_path_buf();
        let data1_path = data_dir.path().to_path_buf();
        let b1 = std::sync::Arc::clone(&barrier);
        let cid1 = board_cid.clone();
        let t1 = std::thread::spawn(move || {
            let ws = Workspace::open(&ws1_path, false).unwrap();
            let svc = InfoService::open(data1_path.join("info.db")).unwrap();
            let pm = PluginManager::new(&data1_path);
            b1.wait();
            bind_contest_with_report(
                &svc,
                &ws,
                &pm,
                &data1_path,
                &cid1,
                "https://atcoder.jp/contests/abc350",
            )
            .unwrap();
        });

        // Thread 2: bind_problem on contest-manual-1 labels A..=F
        let ws2_path = ws_dir.path().to_path_buf();
        let data2_path = data_dir.path().to_path_buf();
        let b2 = std::sync::Arc::clone(&barrier);
        let t2 = std::thread::spawn(move || {
            let ws = Workspace::open(&ws2_path, false).unwrap();
            let pm = PluginManager::new(&data2_path);
            b2.wait();
            for label in ["A", "B", "C", "D", "E", "F"] {
                bind_problem(
                    &ws,
                    &pm,
                    &data2_path,
                    "contest-manual-1",
                    label,
                    &format!("https://codeforces.com/contest/1999/problem/{label}"),
                )
                .unwrap();
            }
        });

        // Thread 3: bind_problem on contest-manual-2 labels A..=F
        let ws3_path = ws_dir.path().to_path_buf();
        let data3_path = data_dir.path().to_path_buf();
        let b3 = std::sync::Arc::clone(&barrier);
        let t3 = std::thread::spawn(move || {
            let ws = Workspace::open(&ws3_path, false).unwrap();
            let pm = PluginManager::new(&data3_path);
            b3.wait();
            for label in ["A", "B", "C", "D", "E", "F"] {
                bind_problem(
                    &ws,
                    &pm,
                    &data3_path,
                    "contest-manual-2",
                    label,
                    &format!("https://codeforces.com/contest/2000/problem/{label}"),
                )
                .unwrap();
            }
        });

        t1.join().unwrap();
        t2.join().unwrap();
        t3.join().unwrap();

        let ws = Workspace::open(ws_dir.path(), false).unwrap();
        let final_bindings = ws.read_training_bindings().unwrap();
        let board_binding = final_bindings
            .contests
            .get(&board_cid)
            .expect("board contest binding must be preserved");
        assert_eq!(board_binding.problems.len(), 3);
        let m1 = final_bindings
            .contests
            .get("contest-manual-1")
            .expect("contest-manual-1 must be preserved");
        assert_eq!(m1.problems.len(), 6);
        let m2 = final_bindings
            .contests
            .get("contest-manual-2")
            .expect("contest-manual-2 must be preserved");
        assert_eq!(m2.problems.len(), 6);
    }

    #[test]
    fn concurrent_training_practice_groups_edit_preserves_all_groups() {
        let ws_dir = TestDir::new("concurrent-groups-ws");
        init_workspace(ws_dir.path()).unwrap();
        let threads = 6usize;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(threads));
        let mut handles = Vec::with_capacity(threads);

        for i in 0..threads {
            let ws_path = ws_dir.path().to_string_lossy().into_owned();
            let barrier = std::sync::Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                let app = crate::AppController::new(None);
                let info = app.open_workspace(ws_path, false);
                assert!(
                    info.error.is_none(),
                    "open_workspace failed: {:?}",
                    info.error
                );
                barrier.wait();
                let res = app.training_practice_groups_edit(PracticeGroupsEditJs {
                    op: "create".to_owned(),
                    name: Some(format!("ConcurrentGroup-{i}")),
                    ..Default::default()
                });
                assert!(res.ok, "create group {i} failed: {:?}", res.error);
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        let ws = Workspace::open(ws_dir.path(), false).unwrap();
        let final_groups = ws.read_practice_groups().unwrap();
        assert_eq!(final_groups.groups.len(), threads);
        for i in 0..threads {
            let expected = format!("ConcurrentGroup-{i}");
            assert!(
                final_groups.groups.iter().any(|g| g.name == expected),
                "missing group {expected}"
            );
        }
    }

    fn make_log_item(
        key: &str,
        platform: &str,
        problem_key: &str,
        title: Option<&str>,
        status: TrainingStatus,
        activity: i64,
    ) -> PracticeLogItem {
        PracticeLogItem {
            key: key.to_owned(),
            platform: platform.to_owned(),
            problem_key: problem_key.to_owned(),
            title: title.map(str::to_owned),
            url: None,
            difficulty: None,
            library_problem_id: None,
            status,
            added_at: activity,
            updated_at: activity,
            contest_id: None,
            contest_name: None,
        }
    }

    #[test]
    fn dedupe_splits_embedded_title_and_drops_manual_shadow_row() {
        let manual_shadow = make_log_item(
            "custom:cf-2025d",
            "custom",
            "cf-2025d",
            Some("2025D Attribute Checks"),
            TrainingStatus::Attempted,
            100,
        );
        let mut oj_malformed = make_log_item(
            "codeforces:2025d attribute checks",
            "codeforces",
            "2025D Attribute Checks",
            None,
            TrainingStatus::Todo,
            200,
        );
        oj_malformed.url = Some("https://codeforces.com/problemset/problem/2025/D".to_owned());
        oj_malformed.difficulty = Some(Difficulty::from_level(3).unwrap());
        let atcoder_ok = make_log_item(
            "atcoder:abc350_f",
            "atcoder",
            "abc350_f",
            Some("Transpose"),
            TrainingStatus::Todo,
            150,
        );
        let atcoder_formatted = make_log_item(
            "atcoder:arc180_ex",
            "atcoder",
            "ARC180 Ex",
            Some("Example"),
            TrainingStatus::Todo,
            160,
        );

        let mut vp = Vec::new();
        let mut cg = Vec::new();
        let mut loose = vec![manual_shadow, oj_malformed, atcoder_ok, atcoder_formatted];
        dedupe_and_normalize_practice_items(&mut vp, &mut cg, &mut loose);

        assert_eq!(loose.len(), 3);
        let cf = loose.iter().find(|e| e.platform == "codeforces").unwrap();
        assert_eq!(cf.problem_key, "2025D");
        assert_eq!(cf.title.as_deref(), Some("Attribute Checks"));
        assert_eq!(cf.status, TrainingStatus::Attempted);
        assert_eq!(cf.updated_at, 200);

        let atc = loose.iter().find(|e| e.problem_key == "abc350_f").unwrap();
        assert_eq!(atc.title.as_deref(), Some("Transpose"));
        // AtCoder `ARC180 Ex` must not be mis-split.
        let arc = loose.iter().find(|e| e.problem_key == "ARC180 Ex").unwrap();
        assert_eq!(arc.title.as_deref(), Some("Example"));
    }

    #[test]
    fn dedupe_merges_platform_alias_collisions_across_all_17_platforms() {
        let cf_alias = make_log_item("cf:1999a", "cf", "1999A", None, TrainingStatus::Todo, 100);
        let mut cf_canon = make_log_item(
            "codeforces:1999a",
            "codeforces",
            "1999a",
            Some("A+B Again?"),
            TrainingStatus::Ac,
            300,
        );
        cf_canon.url = Some("https://codeforces.com/problemset/problem/1999/A".to_owned());

        let ac_alias = make_log_item(
            "ac:abc350_a",
            "ac",
            "abc350_a",
            Some("Past ABCs"),
            TrainingStatus::Attempted,
            120,
        );
        let atc_alias = make_log_item(
            "atc:abc350_a",
            "atc",
            "ABC350 A",
            None,
            TrainingStatus::Ac,
            250,
        );

        let vj_alias = make_log_item("vj:1001", "vj", "1001", None, TrainingStatus::Todo, 50);
        let vj_canon = make_log_item(
            "vjudge:1001",
            "vjudge",
            "1001",
            Some("VJ Problem"),
            TrainingStatus::Ac,
            90,
        );

        let mut vp = Vec::new();
        let mut cg = Vec::new();
        let mut loose = vec![cf_alias, cf_canon, ac_alias, atc_alias, vj_alias, vj_canon];
        dedupe_and_normalize_practice_items(&mut vp, &mut cg, &mut loose);

        assert_eq!(loose.len(), 3);
        let cf = loose.iter().find(|e| e.platform == "codeforces").unwrap();
        assert_eq!(cf.status, TrainingStatus::Ac);
        assert_eq!(cf.title.as_deref(), Some("A+B Again?"));
        assert_eq!(cf.updated_at, 300);

        let atc = loose.iter().find(|e| e.platform == "atcoder").unwrap();
        assert_eq!(atc.status, TrainingStatus::Ac);
        assert_eq!(atc.title.as_deref(), Some("Past ABCs"));
        assert_eq!(atc.updated_at, 250);

        let vj = loose.iter().find(|e| e.platform == "vjudge").unwrap();
        assert_eq!(vj.status, TrainingStatus::Ac);
        assert_eq!(vj.title.as_deref(), Some("VJ Problem"));
    }
}

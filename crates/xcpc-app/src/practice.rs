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

use serde::Serialize;
use serde_json::Value;
use xcpc_domain::{
    BoundProblem, ContestBinding, ProblemSource, SyncedProblemStatus, TrainingBindings,
    TrainingLogEntry, TrainingLogStatus, TrainingStatus, resolve_manual_status,
};
use xcpc_info::{BoardMedal, InfoService, VpSession, default_problem_label};
use xcpc_plugin::PluginManager;
use xcpc_storage::Workspace;
use xcpc_sync::{
    PracticeLogItem, SyncDb, parse_rfc3339_to_unix_secs, practice_log_items,
    resolve_problem_url_offline, unix_secs_to_rfc3339_utc,
};

use crate::info::{err_json, info_err_code, ok_json};
use crate::state::State;
use crate::types::{ActionResult, JsonReportResultJs};

/// Everything 训练 → 做题 shows.
#[derive(Debug, Clone, Serialize)]
pub struct PracticeView {
    /// One group per VP'd contest: the active VP first, then by latest VP, newest first.
    pub vp_groups: Vec<PracticeVpGroup>,
    /// Loose problems still open (`todo` / `attempted`), newest first.
    pub loose: Vec<PracticeLogItem>,
    /// Loose problems that reached `ac` / `upsolved`, newest first.
    pub done: Vec<PracticeLogItem>,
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
    /// The bound problem was set on this row by hand.
    pub manual_binding: bool,
    /// What the VP runs alone say (restoring a removed problem writes this back).
    pub vp_status: TrainingStatus,
}

fn is_done(status: TrainingStatus) -> bool {
    matches!(status, TrainingStatus::Ac | TrainingStatus::Upsolved)
}

fn contest_labels(svc: &InfoService, contest_id: &str) -> Option<(Vec<String>, Value)> {
    let summary = svc.get_board_contest_meta(contest_id).ok()??;
    let mut meta = summary.meta;
    meta.ensure_problem_labels();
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
    let info = |e: xcpc_info::InfoError| (info_err_code(&e).to_owned(), e.to_string());
    let storage = |e: xcpc_storage::Error| (e.code().to_owned(), e.to_string());
    let session = svc
        .get_vp_session(session_id)
        .map_err(info)?
        .ok_or_else(|| {
            (
                "not_found".to_owned(),
                format!("VP session not found: {session_id}"),
            )
        })?;
    let runs = svc.list_vp_runs(session_id).map_err(info)?;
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

/// Assembles 训练 → 做题.
pub fn practice_view(
    svc: &InfoService,
    ws: &Workspace,
    db: &SyncDb,
) -> Result<PracticeView, (String, String)> {
    let info = |e: xcpc_info::InfoError| (info_err_code(&e).to_owned(), e.to_string());
    let storage = |e: xcpc_storage::Error| (e.code().to_owned(), e.to_string());
    let sync = |e: xcpc_sync::SyncError| ("sync".to_owned(), e.to_string());

    let logs = ws.read_training_logs().map_err(storage)?;
    let bindings = ws.read_training_bindings().map_err(storage)?;

    // Sessions come newest first; group them by contest keeping that order.
    let mut order: Vec<String> = Vec::new();
    let mut by_contest: HashMap<String, Vec<VpSession>> = HashMap::new();
    for session in svc.list_vp_sessions(None, None).map_err(info)? {
        if !by_contest.contains_key(&session.contest_id) {
            order.push(session.contest_id.clone());
        }
        by_contest
            .entry(session.contest_id.clone())
            .or_default()
            .push(session);
    }

    let mut vp_groups = Vec::with_capacity(order.len());
    for contest_id in order {
        let sessions = by_contest.remove(&contest_id).unwrap_or_default();
        let group = vp_group(svc, db, &logs, &bindings, contest_id, sessions).map_err(info)?;
        vp_groups.push(group);
    }
    vp_groups.sort_by_key(|g| !g.active);

    let (done, loose) = practice_log_items(db, ws)
        .map_err(sync)?
        .into_iter()
        .partition(|item| is_done(item.status));
    Ok(PracticeView {
        vp_groups,
        loose,
        done,
    })
}

fn vp_group(
    svc: &InfoService,
    db: &SyncDb,
    logs: &[TrainingLogEntry],
    bindings: &TrainingBindings,
    contest_id: String,
    sessions: Vec<VpSession>,
) -> Result<PracticeVpGroup, xcpc_info::InfoError> {
    let summary = svc.get_board_contest_meta(&contest_id)?;
    let mut ac = BTreeMap::<usize, bool>::new();
    for session in &sessions {
        for run in svc.list_vp_runs(&session.id)? {
            let solved = ac.entry(run.problem_index).or_default();
            *solved |= run.status.is_accepted();
        }
    }
    let labels = match &summary {
        Some(s) => {
            let mut meta = s.meta.clone();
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
        .find(|s| s.ended_at.is_none())
        .or_else(|| sessions.first())
        .cloned()
        .expect("a VP group has at least one session");
    let active = header.ended_at.is_none();
    let latest_finished = sessions.iter().find(|s| s.ended_at.is_some());
    let vp_activity = sessions
        .iter()
        .map(|s| s.ended_at.unwrap_or(s.started_at).max(s.started_at))
        .max()
        .unwrap_or(0);
    let log_activity = logs
        .iter()
        .filter(|e| {
            e.source
                .as_ref()
                .and_then(ProblemSource::board_parts)
                .is_some_and(|(c, _)| c == contest_id)
        })
        .filter_map(|e| parse_rfc3339_to_unix_secs(&e.at))
        .max()
        .unwrap_or(0);

    // On-site solve counts need the cached contest data; skip them otherwise.
    let solved_counts: Option<Vec<usize>> = summary
        .as_ref()
        .filter(|s| s.is_cached)
        .and_then(|_| svc.compute_vp_standings(&header.id, None, None, None).ok())
        .map(|st| st.problem_stats.iter().map(|p| p.solved_count).collect());

    let binding = bindings.contests.get(&contest_id);
    let mut removed = Vec::new();
    let mut problems: Vec<PracticeBoardProblem> = Vec::with_capacity(labels.len());
    for (index, label) in labels.iter().enumerate() {
        {
            let source = ProblemSource::board(&contest_id, label);
            let latest = latest_manual_event(logs, &source);
            let from_vp = match ac.get(&index) {
                Some(true) => TrainingStatus::Ac,
                Some(false) => TrainingStatus::Attempted,
                None => TrainingStatus::Todo,
            };
            let mut status = latest
                .and_then(TrainingLogStatus::to_training_status)
                .unwrap_or(from_vp);
            let bound = binding.and_then(|b| b.problems.get(label));
            let mut oj_ac = false;
            if let Some(oj) = bound.and_then(BoundProblem::source) {
                let synced = db
                    .get_problem_sync_status(std::slice::from_ref(&oj))
                    .unwrap_or_default();
                oj_ac = synced.ac;
                status = lift_by_oj(status, synced);
            }
            // Removed from the round, unless it got solved on the OJ since.
            let is_removed = latest == Some(TrainingLogStatus::Clear) && !oj_ac;
            let row = PracticeBoardProblem {
                key: format!("board:{}", source.id),
                label: label.clone(),
                index,
                status,
                solved_count: solved_counts.as_ref().and_then(|c| c.get(index).copied()),
                url: bound
                    .map(|b| b.url.clone())
                    .or_else(|| binding.map(|b| b.url.clone()))
                    .filter(|u| !u.is_empty()),
                platform: bound.and_then(|b| b.platform.clone()),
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
    Ok(PracticeVpGroup {
        title: header.contest_title.clone(),
        short_title: summary.as_ref().and_then(|s| s.meta.short_title.clone()),
        duration_seconds: summary.as_ref().map_or(0, |s| s.duration_seconds),
        final_rank: latest_finished.and_then(|s| s.final_rank),
        final_medal: latest_finished.and_then(|s| s.final_medal),
        done,
        total: problems.len(),
        binding_url: binding.map(|b| b.url.clone()).filter(|u| !u.is_empty()),
        contest_id,
        session: header,
        active,
        problems,
        removed,
        updated_at: vp_activity.max(log_activity),
    })
}

/// The latest manual event on `source` in the logs, `clear` included.
fn latest_manual_event(
    logs: &[TrainingLogEntry],
    source: &ProblemSource,
) -> Option<TrainingLogStatus> {
    logs.iter()
        .rev()
        .find(|e| e.matches_problem("", std::slice::from_ref(source)))
        .map(|e| e.status)
}

/// An OJ AC on a bound problem means it was upsolved (unless it was already solved in the VP).
fn lift_by_oj(status: TrainingStatus, synced: SyncedProblemStatus) -> TrainingStatus {
    if synced.ac && !is_done(status) {
        TrainingStatus::Upsolved
    } else if synced.attempted && matches!(status, TrainingStatus::None | TrainingStatus::Todo) {
        TrainingStatus::Attempted
    } else {
        status
    }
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

/// Binds a board contest to an OJ contest URL (empty: unbind). Each label maps to
/// `<url>/problem/<label>` when an OJ plugin recognises it; rows bound by hand are kept.
pub fn bind_contest(
    svc: &InfoService,
    ws: &Workspace,
    pm: &PluginManager,
    data_dir: &Path,
    contest_id: &str,
    url: &str,
) -> Result<TrainingBindings, (String, String)> {
    let storage = |e: xcpc_storage::Error| (e.code().to_owned(), e.to_string());
    let mut bindings = ws.read_training_bindings().map_err(storage)?;
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() {
        bindings.contests.remove(contest_id);
    } else {
        let (labels, _) = contest_labels(svc, contest_id).ok_or_else(|| {
            (
                "not_found".to_owned(),
                format!("board contest not found: {contest_id}"),
            )
        })?;
        let previous = bindings.contests.remove(contest_id).unwrap_or_default();
        let mut problems = BTreeMap::new();
        for label in labels {
            if let Some(kept) = previous.problems.get(&label).filter(|p| p.manual) {
                problems.insert(label, kept.clone());
                continue;
            }
            let candidate = format!("{url}/problem/{label}");
            let bound = bound_problem(pm, data_dir, &candidate, false);
            if bound.source().is_some() {
                problems.insert(label, bound);
            }
        }
        bindings.contests.insert(
            contest_id.to_owned(),
            ContestBinding {
                url: url.to_owned(),
                problems,
            },
        );
    }
    ws.write_training_bindings(&bindings).map_err(storage)?;
    Ok(bindings)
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
    let mut bindings = ws.read_training_bindings().map_err(storage)?;
    let url = url.trim();
    let contest = bindings.contests.entry(contest_id.to_owned()).or_default();
    if url.is_empty() {
        contest.problems.remove(label);
    } else {
        contest
            .problems
            .insert(label.to_owned(), bound_problem(pm, data_dir, url, true));
    }
    if contest.url.is_empty() && contest.problems.is_empty() {
        bindings.contests.remove(contest_id);
    }
    ws.write_training_bindings(&bindings).map_err(storage)?;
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
    fn practice_workspace(&self) -> Result<Workspace, JsonReportResultJs> {
        let ws = self.core.lock().unwrap().workspace.clone();
        ws.ok_or_else(|| err_json("no_workspace", "no workspace is open"))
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
            self.revision.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// 训练 → 做题: VP groups and loose problems.
    pub fn training_practice(&self) -> JsonReportResultJs {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err(e) => return e,
        };
        let (dir, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return err_json(code, msg),
        };
        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(e) => return err_json("sync", e.to_string()),
        };
        match practice_view(&svc, &ws, &db) {
            Ok(view) => ok_json(&view),
            Err((code, msg)) => err_json(code, msg),
        }
    }

    /// Sets a 做题 problem's status (`todo` / `attempted` / `ac` / `upsolved` / `clear`).
    pub fn training_practice_set_status(&self, key: &str, status: &str) -> ActionResult {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err(_) => return ActionResult::err("no_workspace", "no workspace is open"),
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
                self.revision.fetch_add(1, Ordering::AcqRel);
                ActionResult::ok()
            }
            Err((code, msg)) => ActionResult::err(code, msg),
        }
    }

    /// Binds a VP'd contest to an OJ contest URL (empty URL unbinds).
    pub fn training_bind_contest(&self, contest_id: &str, url: &str) -> JsonReportResultJs {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err(e) => return e,
        };
        let (dir, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return err_json(code, msg),
        };
        let pm = PluginManager::new(&dir);
        match bind_contest(&svc, &ws, &pm, &dir, contest_id, url) {
            Ok(bindings) => {
                self.revision.fetch_add(1, Ordering::AcqRel);
                ok_json(&bindings.contests.get(contest_id))
            }
            Err((code, msg)) => err_json(code, msg),
        }
    }

    /// Binds one VP problem to an OJ problem URL by hand (empty URL drops it).
    pub fn training_bind_problem(
        &self,
        contest_id: &str,
        label: &str,
        url: &str,
    ) -> JsonReportResultJs {
        let ws = match self.practice_workspace() {
            Ok(ws) => ws,
            Err(e) => return e,
        };
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(e) => return err_json("data_dir", e),
        };
        let pm = PluginManager::new(&dir);
        match bind_problem(&ws, &pm, &dir, contest_id, label, url) {
            Ok(bindings) => {
                self.revision.fetch_add(1, Ordering::AcqRel);
                ok_json(&bindings.contests.get(contest_id))
            }
            Err((code, msg)) => err_json(code, msg),
        }
    }
}

//! Workspace-first Virtual Participation (VP) storage adapter and one-time idempotent
//! migration from legacy `<dataDir>/info.db` into `<workspace>/training/vp/<session_id>.json`.
//!
//! When a workspace is open, all VP reads and writes target `training/vp/*.json` (enforcing
//! `--read-only`). When no workspace is open, reads and writes fall back to `info.db`.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use xcpc_info::{
    BoardMedal, BoardRuleSet, BoardRunStatus, BoardStandings, InfoError, InfoService,
    VpFinishSummary, VpRun, VpSession,
};
use xcpc_storage::{
    VP_SCHEMA_VERSION, WORKSPACE_VP_MIGRATED_REL_PATH, Workspace, WorkspaceVpRun,
    WorkspaceVpSessionFile, check_vp_session_id, content_hash, sanitize_vp_session_id,
    write_atomic,
};

use crate::info::info_err_code;

static VP_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn short_hex(input: &str) -> String {
    let hex = content_hash(input.as_bytes());
    hex.chars().take(12).collect()
}

fn generate_vp_session_id(contest_id: &str, team_name: &str, now: i64) -> String {
    let seq = VP_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let hash = short_hex(&format!("{contest_id}:{team_name}:{now}:{seq}"));
    format!("vp-{now}-{}", &hash[..6])
}

fn generate_vp_run_id(session_id: &str, problem_index: usize, timestamp_seconds: u64) -> String {
    let seq = VP_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let hash = short_hex(&format!(
        "{session_id}:{problem_index}:{timestamp_seconds}:{}:{seq}",
        now_unix_secs()
    ));
    format!("run-{hash}")
}

fn storage_err(e: xcpc_storage::Error) -> (String, String) {
    (e.code().to_owned(), e.to_string())
}

fn info_err(e: InfoError) -> (String, String) {
    (info_err_code(&e).to_owned(), e.to_string())
}

/// Converts a [`WorkspaceVpSessionFile`] into `(VpSession, Vec<VpRun>)`.
pub fn workspace_file_to_vp(file: &WorkspaceVpSessionFile) -> (VpSession, Vec<VpRun>) {
    let rule_set = BoardRuleSet::from_str(&file.rule_set).unwrap_or(BoardRuleSet::Original);
    let final_medal = file
        .final_medal
        .as_deref()
        .and_then(|s| BoardMedal::from_str(s).ok());
    let session = VpSession {
        id: file.id.clone(),
        contest_id: file.contest_id.clone(),
        contest_title: file.contest_title.clone(),
        team_name: file.team_name.clone(),
        started_at: file.started_at,
        ended_at: file.ended_at,
        elapsed_seconds: file.elapsed_seconds,
        apply_freeze: file.apply_freeze,
        rule_set,
        final_rank: file.final_rank,
        final_medal,
        solved_count: file.solved_count,
        penalty_minutes: file.penalty_minutes,
    };
    let mut runs: Vec<VpRun> = file
        .runs
        .iter()
        .map(|r| VpRun {
            id: r.id.clone(),
            session_id: file.id.clone(),
            problem_index: r.problem_index,
            timestamp_seconds: r.timestamp_seconds,
            status: BoardRunStatus::parse_lenient(&r.status),
            source: r.source.clone(),
            external_run_id: r.external_run_id.clone(),
        })
        .collect();
    runs.sort_by(|a, b| {
        a.timestamp_seconds
            .cmp(&b.timestamp_seconds)
            .then_with(|| a.id.cmp(&b.id))
    });
    (session, runs)
}

/// Builds a [`WorkspaceVpSessionFile`] from a [`VpSession`] and its [`VpRun`]s,
/// preserving any unknown `extra` fields from `existing` when updating in place.
pub fn vp_to_workspace_file(
    session: &VpSession,
    runs: &[VpRun],
    existing: Option<&WorkspaceVpSessionFile>,
) -> WorkspaceVpSessionFile {
    let existing_run_extra: BTreeMap<&str, &BTreeMap<String, serde_json::Value>> = existing
        .map(|e| e.runs.iter().map(|r| (r.id.as_str(), &r.extra)).collect())
        .unwrap_or_default();

    let mut ws_runs: Vec<WorkspaceVpRun> = runs
        .iter()
        .map(|r| WorkspaceVpRun {
            id: r.id.clone(),
            problem_index: r.problem_index,
            timestamp_seconds: r.timestamp_seconds,
            status: r.status.as_str().to_owned(),
            source: r.source.clone(),
            external_run_id: r.external_run_id.clone(),
            extra: existing_run_extra
                .get(r.id.as_str())
                .map(|m| (*m).clone())
                .unwrap_or_default(),
        })
        .collect();
    ws_runs.sort_by(|a, b| {
        a.timestamp_seconds
            .cmp(&b.timestamp_seconds)
            .then_with(|| a.id.cmp(&b.id))
    });

    WorkspaceVpSessionFile {
        schema_version: existing
            .map(|e| e.schema_version)
            .filter(|&v| v > 0)
            .unwrap_or(VP_SCHEMA_VERSION),
        id: session.id.clone(),
        contest_id: session.contest_id.clone(),
        contest_title: session.contest_title.clone(),
        team_name: session.team_name.clone(),
        started_at: session.started_at,
        ended_at: session.ended_at,
        elapsed_seconds: session.elapsed_seconds,
        apply_freeze: session.apply_freeze,
        rule_set: session.rule_set.as_str().to_owned(),
        final_rank: session.final_rank,
        final_medal: session.final_medal.map(|m| m.as_str().to_owned()),
        solved_count: session.solved_count,
        penalty_minutes: session.penalty_minutes,
        runs: ws_runs,
        extra: existing.map(|e| e.extra.clone()).unwrap_or_default(),
    }
}

/// Lists VP sessions along with their sorted runs in a single read per file
/// (workspace `training/vp/*.json` when `ws` is `Some`, else `info.db`).
pub fn list_vp_sessions_with_runs(
    ws: Option<&Workspace>,
    svc: &InfoService,
    contest_id: Option<&str>,
    limit: Option<usize>,
) -> VpStoreResult<Vec<(VpSession, Vec<VpRun>)>> {
    if let Some(ws) = ws {
        let mut sessions: Vec<(VpSession, Vec<VpRun>)> = ws
            .list_vp_sessions()
            .map_err(storage_err)?
            .into_iter()
            .map(|f| workspace_file_to_vp(&f))
            .filter(|(s, _)| contest_id.is_none_or(|cid| s.contest_id == cid))
            .collect();
        if let Some(lim) = limit {
            sessions.truncate(lim);
        }
        return Ok(sessions);
    }
    let sessions = svc.list_vp_sessions(contest_id, limit).map_err(info_err)?;
    let mut out = Vec::with_capacity(sessions.len());
    for session in sessions {
        let runs = svc.list_vp_runs(&session.id).map_err(info_err)?;
        out.push((session, runs));
    }
    Ok(out)
}

/// Lists VP sessions (workspace `training/vp/*.json` when `ws` is `Some`, else `info.db`).
pub fn list_vp_sessions(
    ws: Option<&Workspace>,
    svc: &InfoService,
    contest_id: Option<&str>,
    limit: Option<usize>,
) -> Result<Vec<VpSession>, (String, String)> {
    if let Some(ws) = ws {
        let mut sessions: Vec<VpSession> = ws
            .list_vp_sessions()
            .map_err(storage_err)?
            .into_iter()
            .map(|f| workspace_file_to_vp(&f).0)
            .filter(|s| contest_id.is_none_or(|cid| s.contest_id == cid))
            .collect();
        if let Some(lim) = limit {
            sessions.truncate(lim);
        }
        return Ok(sessions);
    }
    svc.list_vp_sessions(contest_id, limit).map_err(info_err)
}

/// Result type for workspace-first VP store operations (`(code, message)` error pair).
pub type VpStoreResult<T> = Result<T, (String, String)>;

/// Reads a single VP session and its sorted runs.
pub fn get_vp_session_with_runs(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
) -> VpStoreResult<Option<(VpSession, Vec<VpRun>)>> {
    if let Some(ws) = ws {
        if check_vp_session_id(session_id).is_err() {
            return Ok(None);
        }
        return match ws.read_vp_session(session_id).map_err(storage_err)? {
            Some(file) => Ok(Some(workspace_file_to_vp(&file))),
            None => Ok(None),
        };
    }
    let Some(session) = svc.get_vp_session(session_id).map_err(info_err)? else {
        return Ok(None);
    };
    let runs = svc.list_vp_runs(session_id).map_err(info_err)?;
    Ok(Some((session, runs)))
}

/// Reads a single VP session.
pub fn get_vp_session(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
) -> Result<Option<VpSession>, (String, String)> {
    Ok(get_vp_session_with_runs(ws, svc, session_id)?.map(|(s, _)| s))
}

/// Lists runs for a VP session.
pub fn list_vp_runs(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
) -> Result<Vec<VpRun>, (String, String)> {
    if let Some(ws) = ws {
        if check_vp_session_id(session_id).is_err() {
            return Ok(Vec::new());
        }
        return Ok(ws
            .read_vp_session(session_id)
            .map_err(storage_err)?
            .map(|f| workspace_file_to_vp(&f).1)
            .unwrap_or_default());
    }
    svc.list_vp_runs(session_id).map_err(info_err)
}

/// Starts a new VP session (workspace-first, enforcing `--read-only`).
pub fn start_vp(
    ws: Option<&Workspace>,
    svc: &InfoService,
    contest_id: &str,
    team_name: &str,
    apply_freeze: bool,
    rule_set: BoardRuleSet,
) -> Result<VpSession, (String, String)> {
    let Some(ws) = ws else {
        return svc
            .start_vp(contest_id, team_name, apply_freeze, rule_set)
            .map_err(info_err);
    };
    if ws.is_read_only() {
        return Err((
            "read_only".to_owned(),
            "the workspace is open read-only".to_owned(),
        ));
    }
    let trimmed_team = team_name.trim();
    if trimmed_team.is_empty() {
        return Err((
            "validation".to_owned(),
            "VP team_name must not be empty".to_owned(),
        ));
    }
    let summary = svc
        .get_board_contest_meta(contest_id)
        .map_err(info_err)?
        .ok_or_else(|| {
            (
                "not_found".to_owned(),
                format!("board contest not found: {contest_id}"),
            )
        })?;
    let now = now_unix_secs();
    let id = generate_vp_session_id(&summary.id, trimmed_team, now);
    let session = VpSession {
        id,
        contest_id: summary.id,
        contest_title: summary.title,
        team_name: trimmed_team.to_owned(),
        started_at: now,
        ended_at: None,
        elapsed_seconds: 0,
        apply_freeze,
        rule_set,
        final_rank: None,
        final_medal: None,
        solved_count: 0,
        penalty_minutes: 0,
    };
    let file = vp_to_workspace_file(&session, &[], None);
    let _lock = ws
        .lock_scope(&format!("vp-session-{}", session.id))
        .map_err(storage_err)?;
    ws.write_vp_session(&file).map_err(storage_err)?;
    Ok(session)
}

/// Updates `elapsed_seconds` of a VP session.
pub fn update_vp_elapsed(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
    elapsed_seconds: u64,
) -> Result<VpSession, (String, String)> {
    let Some(ws) = ws else {
        return svc
            .update_vp_elapsed(session_id, elapsed_seconds)
            .map_err(info_err);
    };
    if ws.is_read_only() {
        return Err((
            "read_only".to_owned(),
            "the workspace is open read-only".to_owned(),
        ));
    }
    check_vp_session_id(session_id).map_err(storage_err)?;
    let _lock = ws
        .lock_scope(&format!("vp-session-{session_id}"))
        .map_err(storage_err)?;
    let mut file = ws
        .read_vp_session(session_id)
        .map_err(storage_err)?
        .ok_or_else(|| {
            (
                "not_found".to_owned(),
                format!("VP session not found: {session_id}"),
            )
        })?;
    file.elapsed_seconds = elapsed_seconds;
    ws.write_vp_session(&file).map_err(storage_err)?;
    Ok(workspace_file_to_vp(&file).0)
}

/// Updates settings (`apply_freeze`, `rule_set`, `team_name`) of a VP session.
pub fn update_vp_settings(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
    apply_freeze: Option<bool>,
    rule_set: Option<BoardRuleSet>,
    team_name: Option<&str>,
) -> Result<VpSession, (String, String)> {
    let Some(ws) = ws else {
        return svc
            .update_vp_settings(session_id, apply_freeze, rule_set, team_name)
            .map_err(info_err);
    };
    if ws.is_read_only() {
        return Err((
            "read_only".to_owned(),
            "the workspace is open read-only".to_owned(),
        ));
    }
    check_vp_session_id(session_id).map_err(storage_err)?;
    let _lock = ws
        .lock_scope(&format!("vp-session-{session_id}"))
        .map_err(storage_err)?;
    let mut file = ws
        .read_vp_session(session_id)
        .map_err(storage_err)?
        .ok_or_else(|| {
            (
                "not_found".to_owned(),
                format!("VP session not found: {session_id}"),
            )
        })?;
    if let Some(freeze) = apply_freeze {
        file.apply_freeze = freeze;
    }
    if let Some(rs) = rule_set {
        file.rule_set = rs.as_str().to_owned();
    }
    if let Some(name) = team_name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err((
                "validation".to_owned(),
                "VP team_name must not be empty".to_owned(),
            ));
        }
        file.team_name = trimmed.to_owned();
    }
    ws.write_vp_session(&file).map_err(storage_err)?;
    Ok(workspace_file_to_vp(&file).0)
}

/// Appends one run to a VP session.
#[allow(clippy::too_many_arguments)]
pub fn add_vp_run(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
    problem_index: usize,
    timestamp_seconds: u64,
    status: BoardRunStatus,
    source: Option<&str>,
    external_run_id: Option<&str>,
) -> Result<VpRun, (String, String)> {
    let Some(ws) = ws else {
        return svc
            .add_vp_run(
                session_id,
                problem_index,
                timestamp_seconds,
                status,
                source,
                external_run_id,
            )
            .map_err(info_err);
    };
    if ws.is_read_only() {
        return Err((
            "read_only".to_owned(),
            "the workspace is open read-only".to_owned(),
        ));
    }
    check_vp_session_id(session_id).map_err(storage_err)?;
    let _lock = ws
        .lock_scope(&format!("vp-session-{session_id}"))
        .map_err(storage_err)?;
    let mut file = ws
        .read_vp_session(session_id)
        .map_err(storage_err)?
        .ok_or_else(|| {
            (
                "not_found".to_owned(),
                format!("VP session not found: {session_id}"),
            )
        })?;
    let run_id = generate_vp_run_id(session_id, problem_index, timestamp_seconds);
    let source_str = source.unwrap_or("manual").to_owned();
    let run = VpRun {
        id: run_id.clone(),
        session_id: session_id.to_owned(),
        problem_index,
        timestamp_seconds,
        status,
        source: source_str.clone(),
        external_run_id: external_run_id.map(ToOwned::to_owned),
    };
    file.runs.push(WorkspaceVpRun {
        id: run_id,
        problem_index,
        timestamp_seconds,
        status: status.as_str().to_owned(),
        source: source_str,
        external_run_id: external_run_id.map(ToOwned::to_owned),
        extra: BTreeMap::new(),
    });
    ws.write_vp_session(&file).map_err(storage_err)?;
    Ok(run)
}

/// Updates one run by `run_id` across workspace VP sessions (or `info.db`).
pub fn update_vp_run(
    ws: Option<&Workspace>,
    svc: &InfoService,
    run_id: &str,
    problem_index: Option<usize>,
    timestamp_seconds: Option<u64>,
    status: Option<BoardRunStatus>,
) -> Result<VpRun, (String, String)> {
    let Some(ws) = ws else {
        return svc
            .update_vp_run(run_id, problem_index, timestamp_seconds, status)
            .map_err(info_err);
    };
    if ws.is_read_only() {
        return Err((
            "read_only".to_owned(),
            "the workspace is open read-only".to_owned(),
        ));
    }
    let target_session_id = ws
        .list_vp_sessions()
        .map_err(storage_err)?
        .into_iter()
        .find(|file| file.runs.iter().any(|r| r.id == run_id))
        .map(|file| file.id);
    let Some(session_id) = target_session_id else {
        return Err((
            "not_found".to_owned(),
            format!("VP run not found: {run_id}"),
        ));
    };
    let _lock = ws
        .lock_scope(&format!("vp-session-{session_id}"))
        .map_err(storage_err)?;
    let Some(mut file) = ws.read_vp_session(&session_id).map_err(storage_err)? else {
        return Err((
            "not_found".to_owned(),
            format!("VP run not found: {run_id}"),
        ));
    };
    let Some(target) = file.runs.iter_mut().find(|r| r.id == run_id) else {
        return Err((
            "not_found".to_owned(),
            format!("VP run not found: {run_id}"),
        ));
    };
    if let Some(idx) = problem_index {
        target.problem_index = idx;
    }
    if let Some(ts) = timestamp_seconds {
        target.timestamp_seconds = ts;
    }
    if let Some(st) = status {
        target.status = st.as_str().to_owned();
    }
    let updated = VpRun {
        id: target.id.clone(),
        session_id: file.id.clone(),
        problem_index: target.problem_index,
        timestamp_seconds: target.timestamp_seconds,
        status: BoardRunStatus::parse_lenient(&target.status),
        source: target.source.clone(),
        external_run_id: target.external_run_id.clone(),
    };
    ws.write_vp_session(&file).map_err(storage_err)?;
    Ok(updated)
}

/// Deletes one run from a VP session.
pub fn delete_vp_run(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
    run_id: &str,
) -> Result<bool, (String, String)> {
    let Some(ws) = ws else {
        if !session_id.trim().is_empty() {
            let runs = svc.list_vp_runs(session_id).map_err(info_err)?;
            if !runs.iter().any(|r| r.id == run_id) {
                return Ok(false);
            }
        }
        return svc.delete_vp_run(run_id).map_err(info_err);
    };
    if ws.is_read_only() {
        return Err((
            "read_only".to_owned(),
            "the workspace is open read-only".to_owned(),
        ));
    }
    let trimmed_sid = session_id.trim();
    let target_session_id = if !trimmed_sid.is_empty() {
        if check_vp_session_id(trimmed_sid).is_err() {
            return Ok(false);
        }
        trimmed_sid.to_owned()
    } else {
        let Some(found) = ws
            .list_vp_sessions()
            .map_err(storage_err)?
            .into_iter()
            .find(|file| file.runs.iter().any(|r| r.id == run_id))
            .map(|file| file.id)
        else {
            return Ok(false);
        };
        found
    };
    let _lock = ws
        .lock_scope(&format!("vp-session-{target_session_id}"))
        .map_err(storage_err)?;
    let Some(mut file) = ws
        .read_vp_session(&target_session_id)
        .map_err(storage_err)?
    else {
        return Ok(false);
    };
    let before = file.runs.len();
    file.runs.retain(|r| r.id != run_id);
    if file.runs.len() == before {
        return Ok(false);
    }
    ws.write_vp_session(&file).map_err(storage_err)?;
    Ok(true)
}

/// Recomputes live or finished standings for a VP session using already-loaded `BoardContestData`,
/// avoiding a redundant contest blob reload.
pub fn compute_vp_standings_with_data(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
    data: &xcpc_info::BoardContestData,
    group_filter: Option<&str>,
    team_query: Option<&str>,
    org_query: Option<&str>,
) -> Result<BoardStandings, (String, String)> {
    let (session, runs) = get_vp_session_with_runs(ws, svc, session_id)?.ok_or_else(|| {
        (
            "not_found".to_owned(),
            format!("VP session not found: {session_id}"),
        )
    })?;
    Ok(InfoService::compute_vp_standings_from_session_with_data(
        &session,
        &runs,
        data,
        group_filter,
        team_query,
        org_query,
    ))
}

/// Recomputes live or finished standings for a VP session using `InfoService::compute_vp_standings_from_session`.
pub fn compute_vp_standings(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
    group_filter: Option<&str>,
    team_query: Option<&str>,
    org_query: Option<&str>,
) -> Result<BoardStandings, (String, String)> {
    let (session, runs) = get_vp_session_with_runs(ws, svc, session_id)?.ok_or_else(|| {
        (
            "not_found".to_owned(),
            format!("VP session not found: {session_id}"),
        )
    })?;
    svc.compute_vp_standings_from_session(&session, &runs, group_filter, team_query, org_query)
        .map_err(info_err)
}

/// Finishes a VP session using already-loaded `BoardContestData`, locks final standings/medal,
/// and persists the updated session without reloading the contest blob.
pub fn finish_vp_with_data(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
    elapsed_seconds: Option<u64>,
    data: &xcpc_info::BoardContestData,
) -> Result<VpFinishSummary, (String, String)> {
    let Some(ws) = ws else {
        return svc
            .finish_vp_with_data(session_id, elapsed_seconds, data)
            .map_err(info_err);
    };
    if ws.is_read_only() {
        return Err((
            "read_only".to_owned(),
            "the workspace is open read-only".to_owned(),
        ));
    }
    check_vp_session_id(session_id).map_err(storage_err)?;
    let _lock = ws
        .lock_scope(&format!("vp-session-{session_id}"))
        .map_err(storage_err)?;
    let existing = ws
        .read_vp_session(session_id)
        .map_err(storage_err)?
        .ok_or_else(|| {
            (
                "not_found".to_owned(),
                format!("VP session not found: {session_id}"),
            )
        })?;
    let (session, runs) = workspace_file_to_vp(&existing);
    let summary = InfoService::compute_vp_finish_from_session_with_data(
        &session,
        &runs,
        elapsed_seconds,
        data,
    );
    let updated_file = vp_to_workspace_file(&summary.session, &runs, Some(&existing));
    ws.write_vp_session(&updated_file).map_err(storage_err)?;
    Ok(summary)
}

/// Finishes a VP session, locks final standings/medal, and persists the updated session.
pub fn finish_vp(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
    elapsed_seconds: Option<u64>,
) -> Result<VpFinishSummary, (String, String)> {
    let Some(ws) = ws else {
        return svc.finish_vp(session_id, elapsed_seconds).map_err(info_err);
    };
    if ws.is_read_only() {
        return Err((
            "read_only".to_owned(),
            "the workspace is open read-only".to_owned(),
        ));
    }
    check_vp_session_id(session_id).map_err(storage_err)?;
    let _lock = ws
        .lock_scope(&format!("vp-session-{session_id}"))
        .map_err(storage_err)?;
    let existing = ws
        .read_vp_session(session_id)
        .map_err(storage_err)?
        .ok_or_else(|| {
            (
                "not_found".to_owned(),
                format!("VP session not found: {session_id}"),
            )
        })?;
    let (session, runs) = workspace_file_to_vp(&existing);
    let summary = svc
        .compute_vp_finish_from_session(&session, &runs, elapsed_seconds)
        .map_err(info_err)?;
    let updated_file = vp_to_workspace_file(&summary.session, &runs, Some(&existing));
    ws.write_vp_session(&updated_file).map_err(storage_err)?;
    Ok(summary)
}

/// Deletes a VP session (workspace-first, enforcing `--read-only`).
pub fn delete_vp_session(
    ws: Option<&Workspace>,
    svc: &InfoService,
    session_id: &str,
) -> Result<bool, (String, String)> {
    let Some(ws) = ws else {
        return svc.delete_vp_session(session_id).map_err(info_err);
    };
    if ws.is_read_only() {
        return Err((
            "read_only".to_owned(),
            "the workspace is open read-only".to_owned(),
        ));
    }
    if check_vp_session_id(session_id).is_err() {
        return Ok(false);
    }
    let _lock = ws
        .lock_scope(&format!("vp-session-{session_id}"))
        .map_err(storage_err)?;
    ws.delete_vp_session(session_id).map_err(storage_err)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct VpMigrationMarker {
    schema_version: u32,
    completed_dbs: Vec<String>,
    migrated_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    personal_workspace_eligible_dbs: BTreeMap<String, bool>,
}

fn persist_vp_migration_marker(
    marker_abs: &Path,
    marker: &VpMigrationMarker,
) -> Result<(), String> {
    if let Some(parent) = marker_abs.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create marker dir: {e}"))?;
    }
    let mut bytes =
        serde_json::to_vec_pretty(marker).map_err(|e| format!("serialize VP marker: {e}"))?;
    bytes.push(b'\n');
    write_atomic(marker_abs, &bytes).map_err(|e| format!("write VP marker: {e}"))
}

/// One-time non-destructive idempotent migration of legacy `info.db` `vp_sessions` into
/// `<workspace>/training/vp/<session_id>.json`, tracked via `.xcpc/cache/vp-migrated.json`
/// (spec §2.2). Never deletes rows from `info.db` and never overwrites existing workspace files.
pub fn migrate_legacy_vp_sessions(
    ws: &Workspace,
    info_db_path: &Path,
    nav_hidden: &[String],
) -> Result<usize, String> {
    migrate_legacy_vp_sessions_with_hook(ws, info_db_path, nav_hidden, |_| Ok(()))
}

fn migrate_legacy_vp_sessions_with_hook<F>(
    ws: &Workspace,
    info_db_path: &Path,
    nav_hidden: &[String],
    mut after_session: F,
) -> Result<usize, String>
where
    F: FnMut(&str) -> Result<(), String>,
{
    if ws.is_read_only() || !info_db_path.is_file() {
        return Ok(0);
    }

    let _lock = ws.lock_scope("vp-migration").map_err(|e| e.to_string())?;

    let db_key = std::fs::canonicalize(info_db_path)
        .unwrap_or_else(|_| info_db_path.to_path_buf())
        .to_string_lossy()
        .into_owned();

    let marker_abs = ws.root().join(WORKSPACE_VP_MIGRATED_REL_PATH);
    let mut marker: VpMigrationMarker = fs::read_to_string(&marker_abs)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    if marker.completed_dbs.iter().any(|p| p == &db_key) {
        return Ok(0);
    }

    let svc = InfoService::open(info_db_path).map_err(|e| e.to_string())?;
    let legacy_sessions = svc
        .list_vp_sessions(None, None)
        .map_err(|e| e.to_string())?;
    if legacy_sessions.is_empty() {
        return Ok(0);
    }

    // Collect contest IDs explicitly referenced by this workspace's bindings or logs.
    let mut known_contests: HashSet<String> = HashSet::new();
    if let Ok(bindings) = ws.read_training_bindings() {
        for cid in bindings.contests.keys() {
            known_contests.insert(cid.clone());
        }
    }
    if let Ok(logs) = ws.read_training_logs() {
        for entry in logs {
            if let Some(src) = entry.source
                && src.platform.eq_ignore_ascii_case("board")
                && let Some((cid, _)) = src.id.split_once('/')
            {
                known_contests.insert(cid.to_owned());
            }
        }
    }

    let is_personal_workspace = ws.root().join("training").is_dir()
        || ws.has_workspace_profile_files()
        || !nav_hidden.iter().any(|s| s == "training");

    // Record initial personal-workspace eligibility before writing the first session so a crash
    // mid-migration does not lose eligibility on retry when `training/vp/` is no longer empty.
    let personal_eligible =
        if let Some(&saved) = marker.personal_workspace_eligible_dbs.get(&db_key) {
            saved
        } else {
            let eligible = is_personal_workspace && !ws.has_vp_session_files();
            marker.schema_version = 1;
            marker
                .personal_workspace_eligible_dbs
                .insert(db_key.clone(), eligible);
            persist_vp_migration_marker(&marker_abs, &marker)?;
            eligible
        };

    let mut migrated_set: HashSet<String> = marker.migrated_ids.iter().cloned().collect();
    let mut migrated_count = 0usize;

    for mut session in legacy_sessions {
        let orig_id = session.id.clone();
        if migrated_set.contains(&orig_id) {
            continue;
        }
        let belongs = known_contests.contains(&session.contest_id) || personal_eligible;
        if !belongs {
            continue;
        }

        let safe_id = if check_vp_session_id(&orig_id).is_ok() {
            orig_id.clone()
        } else {
            sanitize_vp_session_id(&orig_id)
        };
        session.id = safe_id.clone();

        // Non-destructive: never overwrite an existing workspace VP session file.
        let already_exists = ws.read_vp_session(&safe_id).ok().flatten().is_some();
        if !already_exists {
            let mut runs = svc.list_vp_runs(&orig_id).map_err(|e| e.to_string())?;
            for r in &mut runs {
                r.session_id = safe_id.clone();
            }
            let file = vp_to_workspace_file(&session, &runs, None);
            ws.write_vp_session(&file).map_err(|e| e.to_string())?;
            migrated_count += 1;
        }

        migrated_set.insert(orig_id.clone());
        marker.schema_version = 1;
        marker.migrated_ids.push(orig_id.clone());
        persist_vp_migration_marker(&marker_abs, &marker)?;

        after_session(&orig_id)?;
    }

    marker.schema_version = 1;
    if !marker.completed_dbs.iter().any(|p| p == &db_key) {
        marker.completed_dbs.push(db_key);
    }
    persist_vp_migration_marker(&marker_abs, &marker)?;

    Ok(migrated_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xcpc_info::db::InfoDb;
    use xcpc_storage::init_workspace;

    fn sample_legacy_session(id: &str, contest_id: &str, team_name: &str) -> VpSession {
        VpSession {
            id: id.to_owned(),
            contest_id: contest_id.to_owned(),
            contest_title: format!("Contest {contest_id}"),
            team_name: team_name.to_owned(),
            started_at: 1_700_000_000,
            ended_at: None,
            elapsed_seconds: 120,
            apply_freeze: true,
            rule_set: BoardRuleSet::Icpc,
            final_rank: None,
            final_medal: None,
            solved_count: 0,
            penalty_minutes: 0,
        }
    }

    #[test]
    fn migrate_legacy_vp_sessions_resumes_after_simulated_mid_migration_crash() {
        let dir = tempfile::tempdir().unwrap();
        let ws_dir = dir.path().join("ws");
        let ws = init_workspace(&ws_dir).unwrap();
        let db_path = dir.path().join("info.db");

        {
            let db = InfoDb::open(&db_path).unwrap();
            db.insert_vp_session(&sample_legacy_session("vp-s1", "c-alpha", "Team A"))
                .unwrap();
            db.insert_vp_session(&sample_legacy_session("vp-s2", "c-beta", "Team B"))
                .unwrap();
        }

        // First run: simulate a crash immediately after migrating and checkpointing the 1st session.
        let mut seen_first = false;
        let err = migrate_legacy_vp_sessions_with_hook(&ws, &db_path, &[], |_id| {
            if !seen_first {
                seen_first = true;
                return Err("simulated crash".to_owned());
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err, "simulated crash");

        let marker_abs = ws.root().join(WORKSPACE_VP_MIGRATED_REL_PATH);
        let partial_marker: VpMigrationMarker =
            serde_json::from_str(&fs::read_to_string(&marker_abs).unwrap()).unwrap();
        assert!(
            partial_marker.completed_dbs.is_empty(),
            "completed_dbs must remain empty after mid-migration crash"
        );
        assert_eq!(partial_marker.migrated_ids.len(), 1);
        assert!(ws.has_vp_session_files());

        // Capture the first migrated file's bytes to verify retry never overwrites existing files.
        let first_id = partial_marker.migrated_ids[0].clone();
        let first_file_path = ws.root().join(format!("training/vp/{first_id}.json"));
        let first_file_before = fs::read(&first_file_path).unwrap();

        // Retry with normal migration: even though `training/vp/` is no longer empty, the
        // remaining session must be migrated and `completed_dbs` recorded only now.
        let migrated_on_retry = migrate_legacy_vp_sessions(&ws, &db_path, &[]).unwrap();
        assert_eq!(migrated_on_retry, 1);

        assert!(ws.read_vp_session("vp-s1").unwrap().is_some());
        assert!(ws.read_vp_session("vp-s2").unwrap().is_some());
        assert_eq!(fs::read(&first_file_path).unwrap(), first_file_before);

        let final_marker: VpMigrationMarker =
            serde_json::from_str(&fs::read_to_string(&marker_abs).unwrap()).unwrap();
        assert_eq!(final_marker.completed_dbs.len(), 1);
        assert_eq!(final_marker.migrated_ids.len(), 2);

        // Legacy `info.db` rows must remain untouched.
        let svc = InfoService::open(&db_path).unwrap();
        assert_eq!(svc.list_vp_sessions(None, None).unwrap().len(), 2);

        // Subsequent call is a no-op because `completed_dbs` is populated.
        assert_eq!(migrate_legacy_vp_sessions(&ws, &db_path, &[]).unwrap(), 0);
    }

    #[test]
    fn concurrent_update_vp_elapsed_and_add_vp_run_preserve_both_updates() {
        let dir = tempfile::tempdir().unwrap();
        let ws_dir = dir.path().join("ws");
        let ws = std::sync::Arc::new(init_workspace(&ws_dir).unwrap());
        let db_path = dir.path().join("info.db");
        let _svc = InfoService::open(&db_path).unwrap();

        let session_id = "vp-concurrent-1";
        let seed = vp_to_workspace_file(
            &sample_legacy_session(session_id, "c-alpha", "Team Alpha"),
            &[],
            None,
        );
        ws.write_vp_session(&seed).unwrap();

        let runs_to_add = 20usize;
        let elapsed_updates = 20u64;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));

        let ws1 = std::sync::Arc::clone(&ws);
        let db1 = db_path.clone();
        let b1 = std::sync::Arc::clone(&barrier);
        let t1 = std::thread::spawn(move || {
            let svc = InfoService::open(&db1).unwrap();
            b1.wait();
            for step in 1..=elapsed_updates {
                update_vp_elapsed(Some(&ws1), &svc, session_id, step * 60).unwrap();
            }
        });

        let ws2 = std::sync::Arc::clone(&ws);
        let db2 = db_path.clone();
        let b2 = std::sync::Arc::clone(&barrier);
        let t2 = std::thread::spawn(move || {
            let svc = InfoService::open(&db2).unwrap();
            b2.wait();
            for i in 0..runs_to_add {
                add_vp_run(
                    Some(&ws2),
                    &svc,
                    session_id,
                    i % 10,
                    (i as u64 + 1) * 30,
                    BoardRunStatus::Ac,
                    Some("manual"),
                    None,
                )
                .unwrap();
            }
        });

        t1.join().unwrap();
        t2.join().unwrap();

        let final_file = ws.read_vp_session(session_id).unwrap().unwrap();
        assert_eq!(final_file.elapsed_seconds, elapsed_updates * 60);
        assert_eq!(
            final_file.runs.len(),
            runs_to_add,
            "every concurrently added VP run must be preserved"
        );
    }

    #[test]
    fn concurrent_update_vp_run_and_update_vp_elapsed_preserve_both_updates() {
        let dir = tempfile::tempdir().unwrap();
        let ws_dir = dir.path().join("ws");
        let ws = std::sync::Arc::new(init_workspace(&ws_dir).unwrap());
        let db_path = dir.path().join("info.db");
        let svc = InfoService::open(&db_path).unwrap();

        let session_id = "vp-concurrent-2";
        let seed = vp_to_workspace_file(
            &sample_legacy_session(session_id, "c-beta", "Team Beta"),
            &[],
            None,
        );
        ws.write_vp_session(&seed).unwrap();
        let run1 = add_vp_run(
            Some(&ws),
            &svc,
            session_id,
            0,
            300,
            BoardRunStatus::Wa,
            None,
            None,
        )
        .unwrap();
        let run2 = add_vp_run(
            Some(&ws),
            &svc,
            session_id,
            1,
            600,
            BoardRunStatus::Wa,
            None,
            None,
        )
        .unwrap();

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let ws1 = std::sync::Arc::clone(&ws);
        let db1 = db_path.clone();
        let b1 = std::sync::Arc::clone(&barrier);
        let run1_id = run1.id.clone();
        let t1 = std::thread::spawn(move || {
            let svc = InfoService::open(&db1).unwrap();
            b1.wait();
            update_vp_run(
                Some(&ws1),
                &svc,
                &run1_id,
                None,
                None,
                Some(BoardRunStatus::Ac),
            )
            .unwrap();
        });

        let ws2 = std::sync::Arc::clone(&ws);
        let db2 = db_path.clone();
        let b2 = std::sync::Arc::clone(&barrier);
        let run2_id = run2.id.clone();
        let t2 = std::thread::spawn(move || {
            let svc = InfoService::open(&db2).unwrap();
            b2.wait();
            assert!(delete_vp_run(Some(&ws2), &svc, "", &run2_id).unwrap());
        });

        let ws3 = std::sync::Arc::clone(&ws);
        let db3 = db_path.clone();
        let b3 = std::sync::Arc::clone(&barrier);
        let t3 = std::thread::spawn(move || {
            let svc = InfoService::open(&db3).unwrap();
            b3.wait();
            update_vp_elapsed(Some(&ws3), &svc, session_id, 999).unwrap();
        });

        t1.join().unwrap();
        t2.join().unwrap();
        t3.join().unwrap();

        let final_file = ws.read_vp_session(session_id).unwrap().unwrap();
        assert_eq!(final_file.elapsed_seconds, 999);
        assert_eq!(final_file.runs.len(), 1);
        assert_eq!(final_file.runs[0].id, run1.id);
        assert_eq!(final_file.runs[0].status, "AC");
    }
}

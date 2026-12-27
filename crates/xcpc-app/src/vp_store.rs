//! Workspace JSON Virtual Participation (VP) storage under `<workspace>/training/vp/<session_id>.json`.
//!
//! All VP reads and writes target workspace JSON files directly (enforcing `--read-only` and
//! `Workspace::lock_scope` for atomic read-modify-write cycles).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use xcpc_info::{
    BoardMedal, BoardRuleSet, BoardRunStatus, BoardStandings, InfoError, InfoService,
    LEGACY_VP_EXPORT_FILENAME, LEGACY_VP_EXPORT_IMPORTED_FILENAME, LegacyVpExportFile,
    LegacyVpSessionRecord, VpFinishSummary, VpRun, VpSession,
};
use xcpc_storage::{
    VP_SCHEMA_VERSION, Workspace, WorkspaceVpRun, WorkspaceVpSessionFile, check_vp_session_id,
    content_hash, sanitize_vp_session_id,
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

/// Result type for workspace VP store operations (`(code, message)` error pair).
pub type VpStoreResult<T> = Result<T, (String, String)>;

fn legacy_record_to_workspace_file(
    record: &LegacyVpSessionRecord,
    session_id: String,
) -> WorkspaceVpSessionFile {
    let rule_set = BoardRuleSet::from_str(&record.rule_set)
        .unwrap_or(BoardRuleSet::Original)
        .as_str()
        .to_owned();
    let final_medal = record
        .final_medal
        .as_deref()
        .and_then(|s| BoardMedal::from_str(s).ok())
        .map(|m| m.as_str().to_owned());
    let mut runs: Vec<WorkspaceVpRun> = record
        .runs
        .iter()
        .map(|r| {
            let source = if r.source.trim().is_empty() {
                "manual".to_owned()
            } else {
                r.source.clone()
            };
            WorkspaceVpRun {
                id: r.id.clone(),
                problem_index: r.problem_index,
                timestamp_seconds: r.timestamp_seconds,
                status: BoardRunStatus::parse_lenient(&r.status).as_str().to_owned(),
                source,
                external_run_id: r.external_run_id.clone(),
                extra: BTreeMap::new(),
            }
        })
        .collect();
    runs.sort_by(|a, b| {
        a.timestamp_seconds
            .cmp(&b.timestamp_seconds)
            .then_with(|| a.id.cmp(&b.id))
    });

    WorkspaceVpSessionFile {
        schema_version: VP_SCHEMA_VERSION,
        id: session_id,
        contest_id: record.contest_id.clone(),
        contest_title: record.contest_title.clone(),
        team_name: record.team_name.clone(),
        started_at: record.started_at,
        ended_at: record.ended_at,
        elapsed_seconds: record.elapsed_seconds,
        apply_freeze: record.apply_freeze,
        rule_set,
        final_rank: record.final_rank,
        final_medal,
        solved_count: record.solved_count,
        penalty_minutes: record.penalty_minutes,
        runs,
        extra: BTreeMap::new(),
    }
}

/// Idempotently imports legacy VP sessions from `<data_dir>/legacy-vp-export.json` into
/// `<workspace>/training/vp/<session_id>.json`, then archives the export file to
/// `<data_dir>/legacy-vp-export.imported.json`.
///
/// - Never mutates `<workspace>/training/vp/` or renames the export file when `ws` is read-only.
/// - Never overwrites an existing `training/vp/<session_id>.json` file.
/// - Returns the number of newly written session files.
pub fn import_legacy_vp_export(ws: &Workspace, data_dir: &Path) -> VpStoreResult<usize> {
    if ws.is_read_only() {
        return Ok(0);
    }
    let export_path = data_dir.join(LEGACY_VP_EXPORT_FILENAME);
    if !export_path.is_file() {
        return Ok(0);
    }

    let _import_lock = ws.lock_scope("vp-legacy-import").map_err(storage_err)?;
    if !export_path.is_file() {
        return Ok(0);
    }

    let raw = fs::read_to_string(&export_path).map_err(|e| {
        (
            "io".to_owned(),
            format!("failed to read {}: {e}", export_path.display()),
        )
    })?;
    let export: LegacyVpExportFile = serde_json::from_str(&raw).map_err(|e| {
        (
            "invalid".to_owned(),
            format!(
                "invalid legacy VP export JSON {}: {e}",
                export_path.display()
            ),
        )
    })?;

    let mut imported_count = 0usize;
    let mut used_ids_in_batch = HashSet::new();

    for record in &export.sessions {
        let base_id = if check_vp_session_id(&record.id).is_ok() {
            record.id.clone()
        } else {
            sanitize_vp_session_id(&record.id)
        };
        let session_id = if used_ids_in_batch.insert(base_id.clone()) {
            base_id
        } else {
            let suffix = short_hex(&record.id);
            let candidate = format!("{base_id}-{}", &suffix[..6]);
            let disambiguated = if check_vp_session_id(&candidate).is_ok() {
                candidate
            } else {
                sanitize_vp_session_id(&candidate)
            };
            used_ids_in_batch.insert(disambiguated.clone());
            disambiguated
        };

        let rel = Workspace::vp_session_rel_path(&session_id).map_err(storage_err)?;
        let abs = ws.resolve(&rel).map_err(storage_err)?;
        if abs.exists() {
            continue;
        }

        let _session_lock = ws
            .lock_scope(&format!("vp-session-{session_id}"))
            .map_err(storage_err)?;
        if abs.exists() {
            continue;
        }

        let file = legacy_record_to_workspace_file(record, session_id);
        ws.write_vp_session(&file).map_err(storage_err)?;
        imported_count += 1;
    }

    let imported_path = data_dir.join(LEGACY_VP_EXPORT_IMPORTED_FILENAME);
    #[cfg(windows)]
    if imported_path.exists() {
        let _ = fs::remove_file(&imported_path);
    }
    fs::rename(&export_path, &imported_path).map_err(|e| {
        (
            "io".to_owned(),
            format!(
                "failed to archive {} to {}: {e}",
                export_path.display(),
                imported_path.display()
            ),
        )
    })?;

    Ok(imported_count)
}

/// Lists VP sessions along with their sorted runs in a single read per file from
/// `<workspace>/training/vp/*.json`.
pub fn list_vp_sessions_with_runs(
    ws: &Workspace,
    contest_id: Option<&str>,
    limit: Option<usize>,
) -> VpStoreResult<Vec<(VpSession, Vec<VpRun>)>> {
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
    Ok(sessions)
}

/// Lists VP sessions from `<workspace>/training/vp/*.json`.
pub fn list_vp_sessions(
    ws: &Workspace,
    contest_id: Option<&str>,
    limit: Option<usize>,
) -> VpStoreResult<Vec<VpSession>> {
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
    Ok(sessions)
}

/// Reads a single VP session and its sorted runs from `<workspace>/training/vp/<session_id>.json`.
pub fn get_vp_session_with_runs(
    ws: &Workspace,
    session_id: &str,
) -> VpStoreResult<Option<(VpSession, Vec<VpRun>)>> {
    if check_vp_session_id(session_id).is_err() {
        return Ok(None);
    }
    match ws.read_vp_session(session_id).map_err(storage_err)? {
        Some(file) => Ok(Some(workspace_file_to_vp(&file))),
        None => Ok(None),
    }
}

/// Reads a single VP session from `<workspace>/training/vp/<session_id>.json`.
pub fn get_vp_session(ws: &Workspace, session_id: &str) -> VpStoreResult<Option<VpSession>> {
    Ok(get_vp_session_with_runs(ws, session_id)?.map(|(s, _)| s))
}

/// Lists runs for a VP session from `<workspace>/training/vp/<session_id>.json`.
pub fn list_vp_runs(ws: &Workspace, session_id: &str) -> VpStoreResult<Vec<VpRun>> {
    if check_vp_session_id(session_id).is_err() {
        return Ok(Vec::new());
    }
    Ok(ws
        .read_vp_session(session_id)
        .map_err(storage_err)?
        .map(|f| workspace_file_to_vp(&f).1)
        .unwrap_or_default())
}

/// Starts a new VP session in `<workspace>/training/vp/`, enforcing `--read-only`.
pub fn start_vp(
    ws: &Workspace,
    svc: &InfoService,
    contest_id: &str,
    team_name: &str,
    apply_freeze: bool,
    rule_set: BoardRuleSet,
) -> VpStoreResult<VpSession> {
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
    ws: &Workspace,
    session_id: &str,
    elapsed_seconds: u64,
) -> VpStoreResult<VpSession> {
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
    ws: &Workspace,
    session_id: &str,
    apply_freeze: Option<bool>,
    rule_set: Option<BoardRuleSet>,
    team_name: Option<&str>,
) -> VpStoreResult<VpSession> {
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
    ws: &Workspace,
    session_id: &str,
    problem_index: usize,
    timestamp_seconds: u64,
    status: BoardRunStatus,
    source: Option<&str>,
    external_run_id: Option<&str>,
) -> VpStoreResult<VpRun> {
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

/// Updates one run by `run_id` across workspace VP sessions.
pub fn update_vp_run(
    ws: &Workspace,
    run_id: &str,
    problem_index: Option<usize>,
    timestamp_seconds: Option<u64>,
    status: Option<BoardRunStatus>,
) -> VpStoreResult<VpRun> {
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
pub fn delete_vp_run(ws: &Workspace, session_id: &str, run_id: &str) -> VpStoreResult<bool> {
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
    ws: &Workspace,
    session_id: &str,
    data: &xcpc_info::BoardContestData,
    group_filter: Option<&str>,
    team_query: Option<&str>,
    org_query: Option<&str>,
) -> VpStoreResult<BoardStandings> {
    let (session, runs) = get_vp_session_with_runs(ws, session_id)?.ok_or_else(|| {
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
    ws: &Workspace,
    svc: &InfoService,
    session_id: &str,
    group_filter: Option<&str>,
    team_query: Option<&str>,
    org_query: Option<&str>,
) -> VpStoreResult<BoardStandings> {
    let (session, runs) = get_vp_session_with_runs(ws, session_id)?.ok_or_else(|| {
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
    ws: &Workspace,
    session_id: &str,
    elapsed_seconds: Option<u64>,
    data: &xcpc_info::BoardContestData,
) -> VpStoreResult<VpFinishSummary> {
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
    ws: &Workspace,
    svc: &InfoService,
    session_id: &str,
    elapsed_seconds: Option<u64>,
) -> VpStoreResult<VpFinishSummary> {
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

/// Deletes a VP session from `<workspace>/training/vp/`, enforcing `--read-only`.
pub fn delete_vp_session(ws: &Workspace, session_id: &str) -> VpStoreResult<bool> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use xcpc_storage::init_workspace;

    fn sample_session(id: &str, contest_id: &str, team_name: &str) -> VpSession {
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
    fn concurrent_update_vp_elapsed_and_add_vp_run_preserve_both_updates() {
        let dir = tempfile::tempdir().unwrap();
        let ws_dir = dir.path().join("ws");
        let ws = std::sync::Arc::new(init_workspace(&ws_dir).unwrap());

        let session_id = "vp-concurrent-1";
        let seed = vp_to_workspace_file(
            &sample_session(session_id, "c-alpha", "Team Alpha"),
            &[],
            None,
        );
        ws.write_vp_session(&seed).unwrap();

        let runs_to_add = 20usize;
        let elapsed_updates = 20u64;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));

        let ws1 = std::sync::Arc::clone(&ws);
        let b1 = std::sync::Arc::clone(&barrier);
        let t1 = std::thread::spawn(move || {
            b1.wait();
            for step in 1..=elapsed_updates {
                update_vp_elapsed(&ws1, session_id, step * 60).unwrap();
            }
        });

        let ws2 = std::sync::Arc::clone(&ws);
        let b2 = std::sync::Arc::clone(&barrier);
        let t2 = std::thread::spawn(move || {
            b2.wait();
            for i in 0..runs_to_add {
                add_vp_run(
                    &ws2,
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

        let session_id = "vp-concurrent-2";
        let seed = vp_to_workspace_file(
            &sample_session(session_id, "c-beta", "Team Beta"),
            &[],
            None,
        );
        ws.write_vp_session(&seed).unwrap();
        let run1 = add_vp_run(&ws, session_id, 0, 300, BoardRunStatus::Wa, None, None).unwrap();
        let run2 = add_vp_run(&ws, session_id, 1, 600, BoardRunStatus::Wa, None, None).unwrap();

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let ws1 = std::sync::Arc::clone(&ws);
        let b1 = std::sync::Arc::clone(&barrier);
        let run1_id = run1.id.clone();
        let t1 = std::thread::spawn(move || {
            b1.wait();
            update_vp_run(&ws1, &run1_id, None, None, Some(BoardRunStatus::Ac)).unwrap();
        });

        let ws2 = std::sync::Arc::clone(&ws);
        let b2 = std::sync::Arc::clone(&barrier);
        let run2_id = run2.id.clone();
        let t2 = std::thread::spawn(move || {
            b2.wait();
            assert!(delete_vp_run(&ws2, "", &run2_id).unwrap());
        });

        let ws3 = std::sync::Arc::clone(&ws);
        let b3 = std::sync::Arc::clone(&barrier);
        let t3 = std::thread::spawn(move || {
            b3.wait();
            update_vp_elapsed(&ws3, session_id, 999).unwrap();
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

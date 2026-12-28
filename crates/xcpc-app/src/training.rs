//! Headless training orchestration helpers shared by the CLI and application layer.

use std::path::Path;

use xcpc_domain::{
    SkillManualStatus, SyncedProblemStatus, TrainingLogEntry, TrainingLogStatus, TrainingStatus,
};
use xcpc_storage::Workspace;
use xcpc_sync::{
    ContestCalendarItem, ContestsQuery, DifficultyResolver, ManualLogRequest, ManualLogResult,
    ProgressionOptions, SkillNodeState, SubmissionsPage, SubmissionsQuery, SyncConfig, SyncDb,
    SyncError, TrainingDashboard, TrainingDashboardQuery, TrainingProgression,
};

/// Error returned by headless training operations.
#[derive(Debug)]
pub enum TrainingError {
    Storage(xcpc_storage::Error),
    Sync(SyncError),
    Invalid(String),
    NotFound(String),
}

impl From<xcpc_storage::Error> for TrainingError {
    fn from(e: xcpc_storage::Error) -> Self {
        Self::Storage(e)
    }
}

impl From<SyncError> for TrainingError {
    fn from(e: SyncError) -> Self {
        Self::Sync(e)
    }
}

/// Outcome of recording a manual training status for a workspace or board problem.
#[derive(Debug, Clone)]
pub struct RecordedTrainingStatus {
    pub problem_id: String,
    pub recorded: TrainingLogStatus,
    pub status: TrainingStatus,
    /// Present for workspace library problems; `None` for `board:<contest>/<label>` references.
    pub synced: Option<SyncedProblemStatus>,
    pub at: String,
}

/// Outcome of setting a manual status on a single skill tree node.
#[derive(Debug, Clone)]
pub struct SkillSetOutcome {
    pub node_id: String,
    pub status: SkillManualStatus,
    pub node: Option<SkillNodeState>,
    pub progression: TrainingProgression,
}

/// Outcome of setting a manual status across a skill tree domain.
#[derive(Debug, Clone)]
pub struct DomainSetOutcome {
    pub domain_id: String,
    pub status: SkillManualStatus,
    pub affected_nodes: Vec<String>,
    pub progression: TrainingProgression,
}

/// Appends a training log entry for either a `board:<contest>/<label>` ref or a workspace
/// problem and derives its updated training status (merging synced OJ status when `data_dir`
/// is available).
pub fn record_problem_training_status(
    ws: &Workspace,
    data_dir: Option<&Path>,
    problem_id: &str,
    log_status: TrainingLogStatus,
) -> Result<RecordedTrainingStatus, TrainingError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    if let Some(board) = xcpc_domain::parse_board_problem_ref(problem_id) {
        let entry = TrainingLogEntry::for_problem(
            xcpc_sync::now_rfc3339_utc(),
            None,
            Some(board.clone()),
            log_status,
        );
        ws.append_training_log(&entry)?;
        let logs = ws.read_training_logs()?;
        let derived = xcpc_domain::resolve_manual_status(&logs, "", std::slice::from_ref(&board))
            .unwrap_or_default();
        return Ok(RecordedTrainingStatus {
            problem_id: format!("board:{}", board.id),
            recorded: log_status,
            status: derived,
            synced: None,
            at: entry.at,
        });
    }

    let problem = ws.load_problem(problem_id)?;
    let entry = TrainingLogEntry::for_problem(
        xcpc_sync::now_rfc3339_utc(),
        Some(problem.id.clone()),
        problem.meta.sources.first().cloned(),
        log_status,
    );
    ws.append_training_log(&entry)?;

    let synced = match data_dir {
        Some(dir) => match SyncDb::open_read_only(dir)? {
            Some(db) => db.get_problem_sync_status(&problem.meta.sources)?,
            None => SyncedProblemStatus::default(),
        },
        None => SyncedProblemStatus::default(),
    };
    let derived = ws.derive_problem_training_status(&problem.id, &problem.meta.sources, synced)?;

    Ok(RecordedTrainingStatus {
        problem_id: problem.id,
        recorded: log_status,
        status: derived,
        synced: Some(synced),
        at: entry.at,
    })
}

/// Computes the training dashboard using `sync.db`, `sync.toml`, difficulty resolver, and optional workspace.
pub fn compute_training_dashboard(
    data_dir: &Path,
    ws: Option<&Workspace>,
    query: &TrainingDashboardQuery,
) -> Result<TrainingDashboard, TrainingError> {
    let db = SyncDb::open_read_only_or_empty(data_dir)?;
    let config = SyncConfig::load(data_dir)?;
    let resolver = DifficultyResolver::from_data_dir(data_dir);
    Ok(xcpc_sync::compute_training_dashboard_with_resolver(
        &db,
        config_ref(&config),
        ws,
        query,
        &resolver,
    )?)
}

fn config_ref(config: &SyncConfig) -> &SyncConfig {
    config
}

/// Queries cached OJ contests from `sync.db`.
pub fn query_training_contests(
    data_dir: &Path,
    query: &ContestsQuery,
) -> Result<Vec<ContestCalendarItem>, TrainingError> {
    let db = SyncDb::open_read_only_or_empty(data_dir)?;
    Ok(xcpc_sync::query_contests(&db, query)?)
}

/// Queries synced and workspace submissions with plugin difficulty resolution.
pub fn query_training_submissions(
    data_dir: &Path,
    ws: Option<&Workspace>,
    query: &SubmissionsQuery,
) -> Result<SubmissionsPage, TrainingError> {
    let db = SyncDb::open_read_only_or_empty(data_dir)?;
    let resolver = DifficultyResolver::from_data_dir(data_dir);
    Ok(xcpc_sync::query_submissions_with_resolver(
        &db, ws, query, &resolver,
    )?)
}

/// Appends a manual training log record into the workspace.
pub fn log_training_record(
    ws: &Workspace,
    data_dir: &Path,
    req: &ManualLogRequest,
) -> Result<ManualLogResult, TrainingError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    Ok(xcpc_sync::log_training_record(ws, data_dir, None, req)?)
}

/// Computes skill-tree and achievement progression for the optional workspace.
pub fn compute_training_progression(
    data_dir: &Path,
    ws: Option<&Workspace>,
    preset_override: Option<&str>,
) -> Result<TrainingProgression, TrainingError> {
    let db = SyncDb::open_read_only_or_empty(data_dir)?;
    let (plugin_presets, plugin_overlays, plugin_sheets) =
        xcpc_sync::load_plugin_progression_packs(data_dir);
    let difficulty_resolver = Some(DifficultyResolver::from_data_dir(data_dir));
    let opts = ProgressionOptions {
        preset_override: preset_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        workspace_key: Some(xcpc_sync::progression_workspace_key(ws)),
        plugin_presets,
        plugin_overlays,
        plugin_sheets,
        tz_offset_secs: Some(xcpc_sync::local_tz_offset_secs()),
        now_unix: Some(xcpc_sync::current_unix_secs()),
        verified_snippets_override: None,
        difficulty_resolver,
        ..Default::default()
    };
    Ok(xcpc_sync::compute_progression(&db, ws, &opts)?)
}

/// Validates and updates the manual status of a single skill node, then recomputes progression.
pub fn set_skill_node_status(
    ws: &Workspace,
    data_dir: &Path,
    node_id: &str,
    manual_status: SkillManualStatus,
) -> Result<SkillSetOutcome, TrainingError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    let node_id = node_id.trim();
    if node_id.is_empty() {
        return Err(TrainingError::Invalid(
            "skill node ID cannot be empty".to_owned(),
        ));
    }
    let (plugin_presets, plugin_overlays, plugin_sheets) =
        xcpc_sync::load_plugin_progression_packs(data_dir);
    let ws_config = xcpc_sync::read_progression_config(ws)?;
    let resolved = xcpc_sync::resolve_progression_definitions(
        None,
        &plugin_presets,
        &plugin_overlays,
        &ws_config,
    )?;
    let known_node = resolved.tree.nodes.iter().any(|n| n.id == node_id)
        || plugin_presets
            .iter()
            .any(|p| p.tree.nodes.iter().any(|n| n.id == node_id));
    if !known_node {
        return Err(TrainingError::NotFound(format!(
            "unknown skill node '{node_id}' in active skill tree"
        )));
    }
    xcpc_sync::set_skill_node_manual_status(ws, node_id, manual_status)?;

    let db = SyncDb::open_read_only_or_empty(data_dir)?;
    let difficulty_resolver = Some(DifficultyResolver::from_data_dir(data_dir));
    let opts = ProgressionOptions {
        preset_override: None,
        workspace_key: Some(xcpc_sync::progression_workspace_key(Some(ws))),
        plugin_presets,
        plugin_overlays,
        plugin_sheets,
        tz_offset_secs: Some(xcpc_sync::local_tz_offset_secs()),
        now_unix: Some(xcpc_sync::current_unix_secs()),
        verified_snippets_override: None,
        difficulty_resolver,
        ..Default::default()
    };
    let progression = xcpc_sync::compute_progression(&db, Some(ws), &opts)?;
    let node = progression.nodes.iter().find(|n| n.id == node_id).cloned();

    Ok(SkillSetOutcome {
        node_id: node_id.to_owned(),
        status: manual_status,
        node,
        progression,
    })
}

/// Validates and updates the manual status of all nodes in a skill domain, then recomputes progression.
pub fn set_domain_skill_status(
    ws: &Workspace,
    data_dir: &Path,
    domain_id: &str,
    manual_status: SkillManualStatus,
) -> Result<DomainSetOutcome, TrainingError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    let domain_id = domain_id.trim();
    if domain_id.is_empty() {
        return Err(TrainingError::Invalid(
            "skill domain ID cannot be empty".to_owned(),
        ));
    }
    let (plugin_presets, plugin_overlays, plugin_sheets) =
        xcpc_sync::load_plugin_progression_packs(data_dir);
    let ws_config = xcpc_sync::read_progression_config(ws)?;
    let resolved = xcpc_sync::resolve_progression_definitions(
        None,
        &plugin_presets,
        &plugin_overlays,
        &ws_config,
    )?;
    if !resolved.tree.domains.iter().any(|d| d.id == domain_id) {
        return Err(TrainingError::NotFound(format!(
            "unknown skill domain '{domain_id}' in active skill tree"
        )));
    }
    let db = SyncDb::open_read_only_or_empty(data_dir)?;
    let difficulty_resolver = Some(DifficultyResolver::from_data_dir(data_dir));
    let opts = ProgressionOptions {
        preset_override: None,
        workspace_key: Some(xcpc_sync::progression_workspace_key(Some(ws))),
        plugin_presets,
        plugin_overlays,
        plugin_sheets,
        tz_offset_secs: Some(xcpc_sync::local_tz_offset_secs()),
        now_unix: Some(xcpc_sync::current_unix_secs()),
        verified_snippets_override: None,
        difficulty_resolver,
        ..Default::default()
    };
    let current_nodes = if manual_status == SkillManualStatus::Proficient {
        Some(xcpc_sync::compute_progression(&db, Some(ws), &opts)?.nodes)
    } else {
        None
    };
    let (_states, affected_nodes) = xcpc_sync::set_domain_skill_status(
        ws,
        &resolved.tree,
        current_nodes.as_deref(),
        domain_id,
        manual_status,
    )?;
    let progression = xcpc_sync::compute_progression(&db, Some(ws), &opts)?;

    Ok(DomainSetOutcome {
        domain_id: domain_id.to_owned(),
        status: manual_status,
        affected_nodes,
        progression,
    })
}

/// Sets or clears manual training difficulty overrides for one or more problem keys.
pub fn set_training_difficulty(
    ws: &Workspace,
    keys: &[String],
    difficulty: Option<xcpc_domain::Difficulty>,
) -> Result<(), TrainingError> {
    ws.set_training_difficulty(keys, difficulty)?;
    Ok(())
}

/// Lists all problem sheets (built-in, plugin, and workspace) with computed completion state.
pub fn list_problem_sheets(
    data_dir: &Path,
    ws: Option<&Workspace>,
) -> Result<Vec<xcpc_sync::ProblemSheetState>, TrainingError> {
    let db = SyncDb::open_read_only_or_empty(data_dir)?;
    let (plugin_presets, plugin_overlays, plugin_sheets) =
        xcpc_sync::load_plugin_progression_packs(data_dir);
    let opts = ProgressionOptions {
        preset_override: None,
        workspace_key: Some(xcpc_sync::progression_workspace_key(ws)),
        plugin_presets,
        plugin_overlays,
        plugin_sheets,
        tz_offset_secs: Some(xcpc_sync::local_tz_offset_secs()),
        now_unix: Some(xcpc_sync::current_unix_secs()),
        verified_snippets_override: None,
        difficulty_resolver: None,
        ..Default::default()
    };
    let progression = xcpc_sync::compute_progression(&db, ws, &opts)?;
    Ok(progression.sheets)
}

/// Finds a single problem sheet by ID with computed completion state.
pub fn show_problem_sheet(
    data_dir: &Path,
    ws: Option<&Workspace>,
    sheet_id: &str,
) -> Result<xcpc_sync::ProblemSheetState, TrainingError> {
    let target = sheet_id.trim();
    list_problem_sheets(data_dir, ws)?
        .into_iter()
        .find(|s| s.id == target)
        .ok_or_else(|| TrainingError::NotFound(format!("problem sheet '{target}' not found")))
}

/// Creates a new workspace-owned problem sheet under `training/sheets/<id>.toml`.
pub fn create_workspace_sheet(
    ws: &Workspace,
    id: &str,
    name: &str,
    name_en: Option<&str>,
    description: Option<&str>,
) -> Result<xcpc_domain::ProblemSheetDef, TrainingError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    let localized_name = match name_en.map(str::trim).filter(|s| !s.is_empty()) {
        Some(en) => xcpc_domain::LocalizedText::bilingual(name.trim(), en),
        None => xcpc_domain::LocalizedText::Plain(name.trim().to_owned()),
    };
    let localized_desc = description
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| xcpc_domain::LocalizedText::Plain(s.to_owned()));
    let created = xcpc_sync::create_workspace_sheet(ws, id.trim(), localized_name, localized_desc)?;
    Ok(created)
}

/// Adds a problem item to a section of a workspace problem sheet, creating the section
/// automatically if it does not yet exist.
pub fn add_workspace_sheet_item(
    ws: &Workspace,
    sheet_id: &str,
    section_id: &str,
    item: xcpc_domain::ProblemSheetItemDef,
) -> Result<xcpc_domain::ProblemSheetDef, TrainingError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    let sheet_id = sheet_id.trim();
    let section_id = section_id.trim();
    if let Some(existing) = xcpc_sync::read_workspace_sheet(ws, sheet_id)?
        && !existing.sections.iter().any(|s| s.id == section_id)
    {
        xcpc_sync::upsert_workspace_sheet_section(
            ws,
            sheet_id,
            xcpc_domain::ProblemSheetSectionDef {
                id: section_id.to_owned(),
                name: xcpc_domain::LocalizedText::Plain(section_id.to_owned()),
                description: None,
                skill_nodes: Vec::new(),
                items: Vec::new(),
            },
        )?;
    }
    let updated = xcpc_sync::add_workspace_sheet_item(ws, sheet_id, section_id, item)?;
    Ok(updated)
}

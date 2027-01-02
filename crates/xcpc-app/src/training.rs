//! Headless training orchestration helpers shared by the CLI and application layer.

use std::path::Path;
use std::str::FromStr;
use std::sync::atomic::Ordering;

use xcpc_domain::{LocalizedText, ProblemSheetDef};
use xcpc_plugin::{PluginCapability, PluginManager};
use xcpc_sync::{
    TimeWindow, ToggleSheetItemAcRequest, compute_progression,
    compute_training_dashboard_with_resolver, current_unix_secs, load_plugin_progression_packs,
    local_tz_offset_secs, progression_workspace_key, query_contests,
    query_submissions_with_resolver, read_progression_config, resolve_progression_definitions,
    save_workspace_sheet, set_skill_node_manual_status, toggle_sheet_item_ac,
    upsert_workspace_sheet_section,
};

use crate::types::{
    ActionResult, JsonReportResultJs, ManualLogResultJs, TrainingSubmissionsQueryJs,
    difficulty_from_js,
};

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

/// Outcome of appending items to a workspace problem sheet section.
#[derive(Debug, Clone)]
pub struct AddSheetItemsOutcome {
    pub sheet_id: String,
    pub section_id: String,
    pub added: usize,
    pub skipped: usize,
    pub sheet: Option<xcpc_sync::ProblemSheetState>,
}

/// Appends a training log entry for either a `board:<contest>/<label>` ref or a workspace
/// problem and derives its updated training status (merging synced OJ status when `data_dir`
/// is available).
pub fn record_problem_training_status(
    ws: &Workspace,
    data_dir: Option<&Path>,
    problem_id: &str,
    log_status: TrainingLogStatus,
    source_override: Option<(&str, &str)>,
) -> Result<RecordedTrainingStatus, TrainingError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    if let Some(board) = xcpc_domain::parse_board_problem_ref(problem_id) {
        if source_override.is_some() {
            return Err(TrainingError::Invalid(
                "`platform` / `source_id` do not apply to a `board:` problem".to_owned(),
            ));
        }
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
    let source = match source_override {
        Some((p, sid)) => {
            let existing_url = problem
                .meta
                .sources
                .iter()
                .find(|s| s.matches(p, sid))
                .and_then(|s| s.url.clone());
            Some(xcpc_domain::ProblemSource {
                platform: p.to_owned(),
                id: sid.to_owned(),
                url: existing_url,
                difficulty: None,
            })
        }
        None => problem.meta.sources.first().cloned(),
    };
    let entry = TrainingLogEntry::for_problem(
        xcpc_sync::now_rfc3339_utc(),
        Some(problem.id.clone()),
        source,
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

/// Atomically creates or replaces a workspace problem sheet under `training/sheets/<id>.toml`
/// with a scoped lock, then recomputes its derived completion state.
pub fn upsert_workspace_sheet(
    ws: &Workspace,
    data_dir: &Path,
    sheet: &xcpc_domain::ProblemSheetDef,
) -> Result<Option<xcpc_sync::ProblemSheetState>, TrainingError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    {
        let _lock = ws.lock_scope(&format!("sheet-{}", sheet.id.trim()))?;
        xcpc_sync::save_workspace_sheet(ws, sheet)?;
    }
    let derived = list_problem_sheets(data_dir, Some(ws))?
        .into_iter()
        .find(|s| s.id == sheet.id);
    Ok(derived)
}

/// Appends one or more problem items to a workspace problem sheet section under a scoped lock,
/// optionally creating the section when `section_name` is provided, skipping exact duplicates,
/// and recomputing the sheet's derived completion state.
pub fn add_workspace_sheet_items(
    ws: &Workspace,
    data_dir: &Path,
    sheet_id: &str,
    section_id: &str,
    section_name: Option<xcpc_domain::LocalizedText>,
    section_skill_nodes: Vec<String>,
    new_items: Vec<xcpc_domain::ProblemSheetItemDef>,
) -> Result<AddSheetItemsOutcome, TrainingError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    let sheet_id = sheet_id.trim();
    if sheet_id.is_empty() {
        return Err(TrainingError::Invalid(
            "sheet_id cannot be empty".to_owned(),
        ));
    }
    let section_id = section_id.trim();
    if section_id.is_empty() {
        return Err(TrainingError::Invalid(
            "section_id cannot be empty".to_owned(),
        ));
    }

    let (saved_sheet_id, added, skipped) = {
        let _lock = ws.lock_scope(&format!("sheet-{sheet_id}"))?;
        let mut sheet = xcpc_sync::read_workspace_sheet(ws, sheet_id)?.ok_or_else(|| {
            TrainingError::NotFound(format!("workspace problem sheet '{sheet_id}' not found"))
        })?;

        let sec = if let Some(existing) = sheet.sections.iter_mut().find(|s| s.id == section_id) {
            existing
        } else if let Some(name) = section_name {
            sheet.sections.push(xcpc_domain::ProblemSheetSectionDef {
                id: section_id.to_owned(),
                name,
                description: None,
                skill_nodes: section_skill_nodes,
                items: Vec::new(),
            });
            sheet.sections.last_mut().expect("section just pushed")
        } else {
            return Err(TrainingError::NotFound(format!(
                "section '{section_id}' not found in workspace sheet '{sheet_id}' (pass `section_name` to create it)"
            )));
        };

        let mut added = 0usize;
        let mut skipped = 0usize;
        for item in new_items {
            let duplicate = sec.items.iter().any(|existing| {
                let same_external = match (
                    existing.platform.as_deref(),
                    existing.problem_key.as_deref(),
                    item.platform.as_deref(),
                    item.problem_key.as_deref(),
                ) {
                    (Some(ep), Some(ek), Some(ip), Some(ik)) => {
                        ep.trim().eq_ignore_ascii_case(ip.trim())
                            && ek.trim().eq_ignore_ascii_case(ik.trim())
                    }
                    _ => false,
                };
                let same_local = match (existing.problem_id.as_deref(), item.problem_id.as_deref())
                {
                    (Some(el), Some(il)) => el.trim() == il.trim(),
                    _ => false,
                };
                same_external || same_local
            });
            if duplicate {
                skipped += 1;
            } else {
                sec.items.push(item);
                added += 1;
            }
        }

        xcpc_sync::save_workspace_sheet(ws, &sheet)?;
        (sheet.id, added, skipped)
    };

    let derived = list_problem_sheets(data_dir, Some(ws))?
        .into_iter()
        .find(|s| s.id == saved_sheet_id);
    Ok(AddSheetItemsOutcome {
        sheet_id: saved_sheet_id,
        section_id: section_id.to_owned(),
        added,
        skipped,
        sheet: derived,
    })
}

/// Computes the aggregated practice queue view for `ws` using `data_dir`'s `oj_sync.db` and
/// plugin difficulty resolver.
pub fn practice_view_for_workspace(
    svc: &xcpc_info::InfoService,
    ws: &Workspace,
    data_dir: &Path,
) -> Result<crate::practice::PracticeView, (String, String)> {
    let db = SyncDb::open_read_only_or_empty(data_dir)
        .map_err(|e| ("sqlite".to_owned(), e.to_string()))?;
    let resolver = DifficultyResolver::from_data_dir(data_dir);
    crate::practice::practice_view_with_resolver(svc, ws, &db, &resolver)
}

/// Binds (or unbinds) a VP contest to an external OJ contest URL using `data_dir`'s plugins.
pub fn bind_practice_contest(
    svc: &xcpc_info::InfoService,
    ws: &Workspace,
    data_dir: &Path,
    contest_id: &str,
    url: &str,
) -> Result<
    (
        xcpc_domain::TrainingBindings,
        crate::practice::BindContestResult,
    ),
    (String, String),
> {
    let pm = xcpc_plugin::PluginManager::new(data_dir);
    crate::practice::bind_contest_with_report(svc, ws, &pm, data_dir, contest_id, url)
}

/// Binds (or unbinds) a single VP problem label to an external OJ problem URL using `data_dir`'s plugins.
pub fn bind_practice_problem(
    ws: &Workspace,
    data_dir: &Path,
    contest_id: &str,
    label: &str,
    url: &str,
) -> Result<xcpc_domain::TrainingBindings, (String, String)> {
    let pm = xcpc_plugin::PluginManager::new(data_dir);
    crate::practice::bind_problem(ws, &pm, data_dir, contest_id, label, url)
}

// ── Desktop State: Training Dashboard, Progression, Sheets & Difficulty ────

impl crate::state::State {
    // ---- Phase 4B: Training Dashboard, Contests Calendar, Submissions & Ingest ---------

    pub fn training_dashboard(
        &self,
        window: Option<String>,
        heatmap_year: Option<i32>,
        tag_min_difficulty: Option<u32>,
    ) -> crate::training_types::TrainingDashboardResultJs {
        use crate::training_types::{TrainingDashboardJs, TrainingDashboardResultJs};
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return TrainingDashboardResultJs::err("data_dir", err),
        };
        let parsed_window = match window.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => match TimeWindow::from_str(raw) {
                Ok(w) => w,
                Err(err) => return TrainingDashboardResultJs::err("invalid", err),
            },
            None => TimeWindow::All,
        };
        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(err) => return TrainingDashboardResultJs::from_sync_error(&err),
        };
        let config = SyncConfig::load(&dir).unwrap_or_default();
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let query = TrainingDashboardQuery {
            window: parsed_window,
            heatmap_year,
            tag_min_difficulty: difficulty_from_js(tag_min_difficulty),
            platform: None,
            now_unix: None,
        };
        let resolver = DifficultyResolver::from_data_dir(&dir);
        match compute_training_dashboard_with_resolver(&db, &config, ws.as_ref(), &query, &resolver)
        {
            Ok(dashboard) => TrainingDashboardResultJs::ok(TrainingDashboardJs::from(dashboard)),
            Err(err) => TrainingDashboardResultJs::from_sync_error(&err),
        }
    }

    // ---- Phase 8: Training Progression (Skill Tree, Problem Sheets & Achievements) -----

    fn vp_upsolve_keys(
        &self,
        ws: Option<&Workspace>,
        db: &SyncDb,
    ) -> std::collections::HashSet<(String, String)> {
        let Some(ws) = ws else {
            return std::collections::HashSet::new();
        };
        let Ok((_, svc)) = self.open_info_service() else {
            return std::collections::HashSet::new();
        };
        crate::practice::vp_post_contest_ac_keys(&svc, ws, db)
    }

    pub fn platform_display_table(&self) -> crate::training_types::PlatformDisplayTableResultJs {
        let table = xcpc_domain::platform_display_table();
        let platforms = table
            .iter()
            .map(crate::training_types::CorePlatformDisplayInfoJs::from)
            .collect();
        crate::training_types::PlatformDisplayTableResultJs {
            ok: true,
            platforms,
            error: None,
            code: None,
        }
    }

    pub(crate) fn compute_current_progression(
        &self,
        preset: Option<String>,
    ) -> Result<
        xcpc_sync::TrainingProgression,
        Box<crate::training_types::TrainingProgressionResultJs>,
    > {
        use crate::training_types::TrainingProgressionResultJs;
        let dir = self
            .effective_data_dir()
            .map_err(|err| Box::new(TrainingProgressionResultJs::err("data_dir", err)))?;
        let db = SyncDb::open(&dir)
            .map_err(|err| Box::new(TrainingProgressionResultJs::from_sync_error(&err)))?;
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let (plugin_presets, plugin_overlays, plugin_sheets) = load_plugin_progression_packs(&dir);
        let preset_override = preset
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let difficulty_resolver = Some(DifficultyResolver::from_data_dir(&dir));
        let vp_post_contest_ac_keys = self.vp_upsolve_keys(ws.as_ref(), &db);
        let opts = ProgressionOptions {
            preset_override,
            workspace_key: Some(progression_workspace_key(ws.as_ref())),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(local_tz_offset_secs()),
            now_unix: Some(current_unix_secs()),
            verified_snippets_override: None,
            difficulty_resolver,
            vp_post_contest_ac_keys,
        };
        compute_progression(&db, ws.as_ref(), &opts)
            .map_err(|err| Box::new(TrainingProgressionResultJs::from_sync_error(&err)))
    }

    pub(crate) fn resolve_skill_node_names(
        &self,
        ws: Option<&Workspace>,
    ) -> Result<Vec<(String, LocalizedText)>, JsonReportResultJs> {
        let dir = self
            .effective_data_dir()
            .map_err(|err| JsonReportResultJs::err("data_dir", err))?;
        let (plugin_presets, plugin_overlays, _) = load_plugin_progression_packs(&dir);
        let ws_config = match ws {
            Some(ws) => read_progression_config(ws)
                .map_err(|err| JsonReportResultJs::from_sync_error(&err))?,
            None => xcpc_domain::ProgressionConfig::default(),
        };
        let resolved =
            resolve_progression_definitions(None, &plugin_presets, &plugin_overlays, &ws_config)
                .map_err(|err| JsonReportResultJs::from_sync_error(&err))?;
        Ok(resolved
            .tree
            .nodes
            .into_iter()
            .map(|n| (n.id, n.name))
            .collect())
    }

    pub fn training_progression(
        &self,
        preset: Option<String>,
    ) -> crate::training_types::TrainingProgressionResultJs {
        use crate::training_types::{TrainingProgressionJs, TrainingProgressionResultJs};
        match self.compute_current_progression(preset) {
            Ok(progression) => {
                TrainingProgressionResultJs::ok(TrainingProgressionJs::from(progression))
            }
            Err(err_res) => *err_res,
        }
    }

    pub fn training_skill_set(
        &self,
        node_id: &str,
        status: &str,
    ) -> crate::training_types::TrainingProgressionResultJs {
        use crate::training_types::{TrainingProgressionJs, TrainingProgressionResultJs};
        let node_id = node_id.trim();
        if node_id.is_empty() {
            return TrainingProgressionResultJs::err("invalid", "skill node ID cannot be empty");
        }
        let parsed_status = match SkillManualStatus::from_str(status.trim()) {
            Ok(s) => s,
            Err(err) => return TrainingProgressionResultJs::err("invalid", err),
        };
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return TrainingProgressionResultJs::err("no_workspace", "no workspace is open");
        };
        if ws.is_read_only() {
            return TrainingProgressionResultJs::err(
                "read_only",
                "the workspace is open read-only",
            );
        }
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return TrainingProgressionResultJs::err("data_dir", err),
        };
        let (plugin_presets, plugin_overlays, plugin_sheets) = load_plugin_progression_packs(&dir);
        let ws_config = match read_progression_config(&ws) {
            Ok(c) => c,
            Err(err) => return TrainingProgressionResultJs::from_sync_error(&err),
        };
        let resolved = match resolve_progression_definitions(
            None,
            &plugin_presets,
            &plugin_overlays,
            &ws_config,
        ) {
            Ok(r) => r,
            Err(err) => return TrainingProgressionResultJs::from_sync_error(&err),
        };
        let known_node = resolved.tree.nodes.iter().any(|n| n.id == node_id)
            || plugin_presets
                .iter()
                .any(|p| p.tree.nodes.iter().any(|n| n.id == node_id));
        if !known_node {
            return TrainingProgressionResultJs::err(
                "not_found",
                format!("unknown skill node '{node_id}' in active skill tree"),
            );
        }
        if let Err(err) = set_skill_node_manual_status(&ws, node_id, parsed_status) {
            return TrainingProgressionResultJs::from_sync_error(&err);
        }
        self.session.revision.fetch_add(1, Ordering::AcqRel);

        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(err) => return TrainingProgressionResultJs::from_sync_error(&err),
        };
        let difficulty_resolver = Some(DifficultyResolver::from_data_dir(&dir));
        let opts = ProgressionOptions {
            preset_override: None,
            workspace_key: Some(progression_workspace_key(Some(&ws))),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(local_tz_offset_secs()),
            now_unix: Some(current_unix_secs()),
            verified_snippets_override: None,
            difficulty_resolver,
            vp_post_contest_ac_keys: self.vp_upsolve_keys(Some(&ws), &db),
        };
        match compute_progression(&db, Some(&ws), &opts) {
            Ok(progression) => {
                TrainingProgressionResultJs::ok(TrainingProgressionJs::from(progression))
            }
            Err(err) => TrainingProgressionResultJs::from_sync_error(&err),
        }
    }

    pub fn training_domain_skill_set(
        &self,
        domain_id: &str,
        status: &str,
    ) -> crate::training_types::TrainingProgressionResultJs {
        use crate::training_types::{TrainingProgressionJs, TrainingProgressionResultJs};
        let domain_id = domain_id.trim();
        if domain_id.is_empty() {
            return TrainingProgressionResultJs::err("invalid", "skill domain ID cannot be empty");
        }
        let parsed_status = match SkillManualStatus::from_str(status.trim()) {
            Ok(s) => s,
            Err(err) => return TrainingProgressionResultJs::err("invalid", err),
        };
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return TrainingProgressionResultJs::err("no_workspace", "no workspace is open");
        };
        if ws.is_read_only() {
            return TrainingProgressionResultJs::err(
                "read_only",
                "the workspace is open read-only",
            );
        }
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return TrainingProgressionResultJs::err("data_dir", err),
        };
        let (plugin_presets, plugin_overlays, plugin_sheets) = load_plugin_progression_packs(&dir);
        let ws_config = match read_progression_config(&ws) {
            Ok(c) => c,
            Err(err) => return TrainingProgressionResultJs::from_sync_error(&err),
        };
        let resolved = match resolve_progression_definitions(
            None,
            &plugin_presets,
            &plugin_overlays,
            &ws_config,
        ) {
            Ok(r) => r,
            Err(err) => return TrainingProgressionResultJs::from_sync_error(&err),
        };
        if !resolved.tree.domains.iter().any(|d| d.id == domain_id) {
            return TrainingProgressionResultJs::err(
                "not_found",
                format!("unknown skill domain '{domain_id}' in active skill tree"),
            );
        }

        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(err) => return TrainingProgressionResultJs::from_sync_error(&err),
        };
        let difficulty_resolver = Some(DifficultyResolver::from_data_dir(&dir));
        let opts = ProgressionOptions {
            preset_override: None,
            workspace_key: Some(progression_workspace_key(Some(&ws))),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(local_tz_offset_secs()),
            now_unix: Some(current_unix_secs()),
            verified_snippets_override: None,
            difficulty_resolver,
            vp_post_contest_ac_keys: self.vp_upsolve_keys(Some(&ws), &db),
        };
        let current_nodes = if parsed_status == SkillManualStatus::Proficient {
            match compute_progression(&db, Some(&ws), &opts) {
                Ok(p) => Some(p.nodes),
                Err(err) => return TrainingProgressionResultJs::from_sync_error(&err),
            }
        } else {
            None
        };

        if let Err(err) = xcpc_sync::set_domain_skill_status(
            &ws,
            &resolved.tree,
            current_nodes.as_deref(),
            domain_id,
            parsed_status,
        ) {
            return TrainingProgressionResultJs::from_sync_error(&err);
        }
        self.session.revision.fetch_add(1, Ordering::AcqRel);

        match compute_progression(&db, Some(&ws), &opts) {
            Ok(progression) => {
                TrainingProgressionResultJs::ok(TrainingProgressionJs::from(progression))
            }
            Err(err) => TrainingProgressionResultJs::from_sync_error(&err),
        }
    }

    pub fn training_achievements_mark_seen(&self) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(err) => return ActionResult::err("sync_error", err.to_string()),
        };
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let workspace_key = progression_workspace_key(ws.as_ref());
        let now_unix = current_unix_secs();
        let (plugin_presets, plugin_overlays, plugin_sheets) = load_plugin_progression_packs(&dir);
        let difficulty_resolver = Some(DifficultyResolver::from_data_dir(&dir));
        let opts = ProgressionOptions {
            preset_override: None,
            workspace_key: Some(workspace_key.clone()),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(local_tz_offset_secs()),
            now_unix: Some(now_unix),
            verified_snippets_override: None,
            difficulty_resolver,
            vp_post_contest_ac_keys: self.vp_upsolve_keys(ws.as_ref(), &db),
        };
        let progression = match compute_progression(&db, ws.as_ref(), &opts) {
            Ok(p) => p,
            Err(err) => return ActionResult::err("sync_error", err.to_string()),
        };
        let current_tiers: Vec<(String, u8)> = progression
            .achievements
            .iter()
            .map(|a| (a.id.clone(), a.current_tier))
            .collect();
        match db.mark_achievements_seen(&workspace_key, &current_tiers, now_unix) {
            Ok(_) => ActionResult::ok(),
            Err(err) => ActionResult::err("sync_error", err.to_string()),
        }
    }

    // ---- Phase 8C: Problem Sheets (3-tier read, workspace CRUD, quick AC toggle) -------

    pub fn list_problem_sheets(&self) -> JsonReportResultJs {
        match self.compute_current_progression(None) {
            Ok(progression) => match serde_json::to_string(&progression.sheets) {
                Ok(json) => JsonReportResultJs {
                    ok: true,
                    report_json: Some(json),
                    markdown: None,
                    error: None,
                    code: None,
                },
                Err(err) => JsonReportResultJs::err("serialize", err.to_string()),
            },
            Err(err_res) => JsonReportResultJs::err(
                err_res.code.unwrap_or_else(|| "sync_error".to_owned()),
                err_res.error.unwrap_or_default(),
            ),
        }
    }

    pub fn get_problem_sheet(&self, sheet_id: &str) -> JsonReportResultJs {
        let sheet_id = sheet_id.trim();
        if sheet_id.is_empty() {
            return JsonReportResultJs::err("invalid", "sheet ID cannot be empty");
        }
        match self.compute_current_progression(None) {
            Ok(progression) => match progression.sheets.into_iter().find(|s| s.id == sheet_id) {
                Some(sheet) => match serde_json::to_string(&sheet) {
                    Ok(json) => JsonReportResultJs {
                        ok: true,
                        report_json: Some(json),
                        markdown: None,
                        error: None,
                        code: None,
                    },
                    Err(err) => JsonReportResultJs::err("serialize", err.to_string()),
                },
                None => JsonReportResultJs::err(
                    "not_found",
                    format!("problem sheet '{sheet_id}' not found"),
                ),
            },
            Err(err_res) => JsonReportResultJs::err(
                err_res.code.unwrap_or_else(|| "sync_error".to_owned()),
                err_res.error.unwrap_or_default(),
            ),
        }
    }

    pub fn create_workspace_problem_sheet(
        &self,
        req: crate::training_types::CreateWorkspaceSheetRequestJs,
    ) -> crate::training_types::TrainingProgressionResultJs {
        use crate::training_types::TrainingProgressionResultJs;
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return TrainingProgressionResultJs::err("no_workspace", "no workspace is open");
        };
        if ws.is_read_only() {
            return TrainingProgressionResultJs::err(
                "read_only",
                "the workspace is open read-only",
            );
        }
        if let Err(err) = xcpc_sync::create_workspace_sheet(
            &ws,
            &req.id,
            req.name.into(),
            req.description.map(Into::into),
        ) {
            return TrainingProgressionResultJs::from_sync_error(&err);
        }
        self.session.revision.fetch_add(1, Ordering::AcqRel);
        self.training_progression(None)
    }

    pub fn upsert_workspace_problem_sheet(&self, sheet_json: &str) -> JsonReportResultJs {
        let sheet: ProblemSheetDef = match serde_json::from_str(sheet_json) {
            Ok(s) => s,
            Err(err) => return JsonReportResultJs::err("invalid", format!("invalid JSON: {err}")),
        };
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return JsonReportResultJs::err("no_workspace", "no workspace is open");
        };
        if ws.is_read_only() {
            return JsonReportResultJs::err("read_only", "the workspace is open read-only");
        }
        {
            let _lock = match ws.lock_scope(&format!("sheet-{}", sheet.id.trim())) {
                Ok(lock) => lock,
                Err(err) => return JsonReportResultJs::err(err.code(), err.to_string()),
            };
            if let Err(err) = save_workspace_sheet(&ws, &sheet) {
                return JsonReportResultJs::from_sync_error(&err);
            }
        }
        self.session.revision.fetch_add(1, Ordering::AcqRel);
        match self.compute_current_progression(None) {
            Ok(progression) => match serde_json::to_string(&progression) {
                Ok(json) => JsonReportResultJs::ok(Some(json), None),
                Err(err) => JsonReportResultJs::err("serialize", err.to_string()),
            },
            Err(err_res) => JsonReportResultJs::err(
                err_res.code.unwrap_or_else(|| "sync_error".to_owned()),
                err_res.error.unwrap_or_default(),
            ),
        }
    }

    pub fn upsert_workspace_sheet_section(
        &self,
        sheet_id: &str,
        section: crate::training_types::ProblemSheetSectionInputJs,
    ) -> crate::training_types::TrainingProgressionResultJs {
        use crate::training_types::TrainingProgressionResultJs;
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return TrainingProgressionResultJs::err("no_workspace", "no workspace is open");
        };
        if ws.is_read_only() {
            return TrainingProgressionResultJs::err(
                "read_only",
                "the workspace is open read-only",
            );
        }
        if let Err(err) = upsert_workspace_sheet_section(&ws, sheet_id.trim(), section.into()) {
            return TrainingProgressionResultJs::from_sync_error(&err);
        }
        self.session.revision.fetch_add(1, Ordering::AcqRel);
        self.training_progression(None)
    }

    pub fn add_workspace_sheet_item(
        &self,
        sheet_id: &str,
        section_id: &str,
        item: crate::training_types::ProblemSheetItemInputJs,
    ) -> crate::training_types::TrainingProgressionResultJs {
        use crate::training_types::TrainingProgressionResultJs;
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return TrainingProgressionResultJs::err("no_workspace", "no workspace is open");
        };
        if ws.is_read_only() {
            return TrainingProgressionResultJs::err(
                "read_only",
                "the workspace is open read-only",
            );
        }
        if let Err(err) = xcpc_sync::add_workspace_sheet_item(
            &ws,
            sheet_id.trim(),
            section_id.trim(),
            item.into(),
        ) {
            return TrainingProgressionResultJs::from_sync_error(&err);
        }
        self.session.revision.fetch_add(1, Ordering::AcqRel);
        self.training_progression(None)
    }

    pub fn toggle_sheet_item_ac(
        &self,
        req: crate::training_types::ToggleSheetItemAcRequestJs,
    ) -> crate::training_types::TrainingProgressionResultJs {
        use crate::training_types::TrainingProgressionResultJs;
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return TrainingProgressionResultJs::err("no_workspace", "no workspace is open");
        };
        if ws.is_read_only() {
            return TrainingProgressionResultJs::err(
                "read_only",
                "the workspace is open read-only",
            );
        }
        let core_req: ToggleSheetItemAcRequest = req.into();
        if let Err(err) = toggle_sheet_item_ac(&ws, &core_req) {
            return TrainingProgressionResultJs::from_sync_error(&err);
        }
        self.session.revision.fetch_add(1, Ordering::AcqRel);
        self.training_progression(None)
    }

    pub fn training_contests(
        &self,
        platform: Option<String>,
        include_finished: bool,
    ) -> crate::training_types::TrainingContestsResultJs {
        use crate::training_types::{ContestCalendarItemJs, TrainingContestsResultJs};
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return TrainingContestsResultJs::err("data_dir", err),
        };
        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(err) => return TrainingContestsResultJs::err("sync_error", err.to_string()),
        };
        let query = ContestsQuery {
            platform: platform
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            include_finished,
            now_unix: None,
        };
        match query_contests(&db, &query) {
            Ok(contests) => TrainingContestsResultJs {
                ok: true,
                contests: contests
                    .into_iter()
                    .map(ContestCalendarItemJs::from)
                    .collect(),
                error: None,
                code: None,
            },
            Err(err) => TrainingContestsResultJs::err("sync_error", err.to_string()),
        }
    }

    pub fn training_submissions(
        &self,
        query: TrainingSubmissionsQueryJs,
    ) -> crate::training_types::TrainingSubmissionsResultJs {
        use crate::training_types::{SubmissionsPageJs, TrainingSubmissionsResultJs};
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return TrainingSubmissionsResultJs::err("data_dir", err),
        };
        let db = match SyncDb::open(&dir) {
            Ok(db) => db,
            Err(err) => return TrainingSubmissionsResultJs::err("sync_error", err.to_string()),
        };
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let resolver = DifficultyResolver::from_data_dir(&dir);
        let core_query = SubmissionsQuery {
            by_problem: query.by_problem,
            platform: query.platform,
            problem_key: query.problem_key,
            verdict: query.verdict,
            unsolved_only: query.unsolved_only,
            min_difficulty: difficulty_from_js(query.min_difficulty),
            max_difficulty: difficulty_from_js(query.max_difficulty),
            tag: query.tag,
            search: query.search,
            limit: query.limit.map(|v| v as usize),
            offset: query.offset.map(|v| v as usize),
        };
        match query_submissions_with_resolver(&db, ws.as_ref(), &core_query, &resolver) {
            Ok(page) => TrainingSubmissionsResultJs {
                ok: true,
                page: Some(SubmissionsPageJs::from(page)),
                error: None,
                code: None,
            },
            Err(err) => TrainingSubmissionsResultJs::err("sync_error", err.to_string()),
        }
    }

    // ---- Native difficulty metadata (reference only) & self-rated difficulty ------------

    /// Returns typed metadata for all discovered `oj_source` plugins (`[difficulty]`, effective
    /// `[rating]`, `[oj]`), used to show native difficulty as a reference.
    pub fn oj_platforms_metadata(&self) -> crate::training_types::OjPlatformsMetadataResultJs {
        use crate::training_types::{
            DifficultySpecJs, OjMetaSpecJs, OjPlatformMetadataJs, OjPlatformsMetadataResultJs,
            RatingSpecJs,
        };
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return OjPlatformsMetadataResultJs::err("data_dir", err),
        };
        let pm = PluginManager::new(&dir);
        let plugins = match pm.list_plugins() {
            Ok(list) => list,
            Err(err) => return OjPlatformsMetadataResultJs::err(err.code(), err.to_string()),
        };

        let platforms: Vec<OjPlatformMetadataJs> = plugins
            .into_iter()
            .filter(|p| p.manifest.has_capability(PluginCapability::OjSource))
            .map(|p| {
                let meta = p.manifest.oj_metadata();
                OjPlatformMetadataJs {
                    plugin_id: meta.plugin_id,
                    name: meta.name,
                    enabled: p.enabled,
                    pending_trust: p.pending_trust,
                    difficulty: meta.difficulty.as_ref().map(DifficultySpecJs::from),
                    rating: meta.rating.as_ref().map(RatingSpecJs::from),
                    oj: meta.oj.as_ref().map(OjMetaSpecJs::from),
                }
            })
            .collect();

        OjPlatformsMetadataResultJs {
            ok: true,
            platforms,
            error: None,
            code: None,
        }
    }

    /// Sets (or clears) the self-rated difficulty of training keys in `training/difficulty.toml`.
    pub fn set_training_difficulty(
        &self,
        keys: &[String],
        difficulty: Option<u32>,
    ) -> ActionResult {
        let level = difficulty_from_js(difficulty);
        if difficulty.is_some() && level.is_none() {
            return ActionResult::err("invalid", "difficulty must be 1..=5");
        }
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace is open");
        };
        match ws.set_training_difficulty(keys, level) {
            Ok(()) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                ActionResult::ok()
            }
            Err(err) => ActionResult::err(err.code(), err.to_string()),
        }
    }

    pub fn training_log_record(
        &self,
        req: crate::training_types::ManualLogRequestJs,
    ) -> ManualLogResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return ManualLogResultJs {
                    ok: false,
                    error: Some(err),
                    ..Default::default()
                };
            }
        };
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return ManualLogResultJs {
                ok: false,
                error: Some("no workspace is open".to_owned()),
                ..Default::default()
            };
        };
        let Some(status) = xcpc_domain::TrainingLogStatus::parse(&req.status) else {
            return ManualLogResultJs {
                ok: false,
                error: Some(format!("invalid manual log status: {}", req.status)),
                ..Default::default()
            };
        };
        let difficulty = difficulty_from_js(req.difficulty);
        if req.difficulty.is_some() && difficulty.is_none() {
            return ManualLogResultJs {
                ok: false,
                error: Some("difficulty must be 1..=5".to_owned()),
                ..Default::default()
            };
        }
        let core_req = ManualLogRequest {
            problem_id: req.problem_id,
            title: req.title,
            url: req.url,
            platform: req.platform,
            problem_key: req.problem_key,
            difficulty,
            tags: req.tags,
            status,
            keep_existing: req.keep_existing,
            at: req.at,
            note: req.note,
        };
        let pm = PluginManager::new(&dir);
        match xcpc_sync::log_training_record(&ws, &dir, Some(&pm), &core_req) {
            Ok(res) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                ManualLogResultJs {
                    ok: true,
                    library_problem_id: res.library_problem_id,
                    error: None,
                }
            }
            Err(err) => ManualLogResultJs {
                ok: false,
                library_problem_id: None,
                error: Some(err.to_string()),
            },
        }
    }
}

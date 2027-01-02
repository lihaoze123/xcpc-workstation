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

/// Preloaded plugin progression packs `(presets, overlays, sheets)`.
pub type PluginProgressionPacks = (
    Vec<xcpc_sync::PluginSkillTreePreset>,
    Vec<xcpc_sync::PluginProgressionOverlay>,
    Vec<xcpc_sync::PluginProblemSheet>,
);

/// Builds a complete [`ProgressionOptions`] for `data_dir`, optional `ws`, and `db`,
/// loading plugin packs on demand and opening `InfoService` read-only when `info_svc` is `None`.
pub fn build_progression_options(
    data_dir: &Path,
    ws: Option<&Workspace>,
    db: &SyncDb,
    preset_override: Option<&str>,
    info_svc: Option<&xcpc_info::InfoService>,
) -> ProgressionOptions {
    let packs = xcpc_sync::load_plugin_progression_packs(data_dir);
    build_progression_options_with_packs(data_dir, ws, db, preset_override, packs, info_svc)
}

/// Builds a complete [`ProgressionOptions`] from already-loaded plugin packs and an optional
/// borrowed [`xcpc_info::InfoService`].
///
/// When `ws` is `Some` and `info_svc` is `None`, opens `InfoService` read-only via
/// [`crate::info::open_info_context`] to compute `vp_post_contest_ac_keys`, falling back
/// to an empty set if no workspace is open or the info database cannot be opened.
pub fn build_progression_options_with_packs(
    data_dir: &Path,
    ws: Option<&Workspace>,
    db: &SyncDb,
    preset_override: Option<&str>,
    packs: PluginProgressionPacks,
    info_svc: Option<&xcpc_info::InfoService>,
) -> ProgressionOptions {
    let (plugin_presets, plugin_overlays, plugin_sheets) = packs;
    let vp_post_contest_ac_keys = match (ws, info_svc) {
        (Some(ws), Some(svc)) => crate::practice::vp_post_contest_ac_keys(svc, ws, db),
        (Some(ws), None) => match crate::info::open_info_context(data_dir, true) {
            Ok((svc, _)) => crate::practice::vp_post_contest_ac_keys(&svc, ws, db),
            Err(_) => std::collections::HashSet::new(),
        },
        (None, _) => std::collections::HashSet::new(),
    };
    ProgressionOptions {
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
        difficulty_resolver: Some(DifficultyResolver::from_data_dir(data_dir)),
        vp_post_contest_ac_keys,
    }
}

/// Computes skill-tree and achievement progression for the optional workspace.
pub fn compute_training_progression(
    data_dir: &Path,
    ws: Option<&Workspace>,
    preset_override: Option<&str>,
) -> Result<TrainingProgression, TrainingError> {
    let db = SyncDb::open_read_only_or_empty(data_dir)?;
    let opts = build_progression_options(data_dir, ws, &db, preset_override, None);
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
    let opts = build_progression_options_with_packs(
        data_dir,
        Some(ws),
        &db,
        None,
        (plugin_presets, plugin_overlays, plugin_sheets),
        None,
    );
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
    let opts = build_progression_options_with_packs(
        data_dir,
        Some(ws),
        &db,
        None,
        (plugin_presets, plugin_overlays, plugin_sheets),
        None,
    );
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
    let opts = build_progression_options(data_dir, ws, &db, None, None);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_progression_options_handles_none_and_preloaded_packs() {
        let dir = tempfile::tempdir().unwrap();
        let db = SyncDb::open_read_only_or_empty(dir.path()).unwrap();

        let opts =
            build_progression_options(dir.path(), None, &db, Some("  icpc-standard  "), None);
        assert_eq!(opts.preset_override.as_deref(), Some("icpc-standard"));
        assert_eq!(
            opts.workspace_key.as_deref(),
            Some(xcpc_sync::progression_workspace_key(None).as_str())
        );
        assert!(opts.tz_offset_secs.is_some());
        assert!(opts.now_unix.is_some());
        assert!(opts.difficulty_resolver.is_some());
        assert!(opts.vp_post_contest_ac_keys.is_empty());

        let blank_preset = build_progression_options(dir.path(), None, &db, Some("   "), None);
        assert_eq!(blank_preset.preset_override, None);

        let ws_dir = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::init_workspace(ws_dir.path()).unwrap();
        let custom_sheet = xcpc_sync::PluginProblemSheet {
            plugin_id: "demo".to_owned(),
            sheet: xcpc_domain::ProblemSheetDef {
                id: "custom-sheet".to_owned(),
                name: xcpc_domain::LocalizedText::Plain("Custom Sheet".to_owned()),
                description: None,
                attribution: None,
                sections: Vec::new(),
            },
        };
        let opts_with_packs = build_progression_options_with_packs(
            dir.path(),
            Some(&ws),
            &db,
            None,
            (Vec::new(), Vec::new(), vec![custom_sheet]),
            None,
        );
        assert_eq!(opts_with_packs.plugin_sheets.len(), 1);
        assert_eq!(opts_with_packs.plugin_sheets[0].sheet.id, "custom-sheet");
        assert_eq!(
            opts_with_packs.workspace_key.as_deref(),
            Some(xcpc_sync::progression_workspace_key(Some(&ws)).as_str())
        );
        assert!(opts_with_packs.difficulty_resolver.is_some());
        assert!(opts_with_packs.vp_post_contest_ac_keys.is_empty());
    }

    #[test]
    fn build_progression_options_populates_vp_post_contest_ac_keys_from_info_db() {
        let dir = tempfile::tempdir().unwrap();
        let ws_dir = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::init_workspace(ws_dir.path()).unwrap();
        let svc = xcpc_info::InfoService::open(dir.path().join("info.db")).unwrap();
        let pm = xcpc_plugin::PluginManager::new(dir.path());
        let mut db = SyncDb::open(dir.path()).unwrap();

        let srk_file = dir.path().join("abc350.srk.json");
        std::fs::write(
            &srk_file,
            r#"{
                "type": "general",
                "version": "0.3.7",
                "contest": {
                    "title": { "en": "AtCoder Beginner Contest 350" },
                    "startAt": "2024-04-20T12:00:00Z",
                    "duration": [100, "min"]
                },
                "problems": [
                    { "alias": "A", "title": "Past ABCs" },
                    { "alias": "B", "title": "Dentist Aoki" }
                ],
                "rows": []
            }"#,
        )
        .unwrap();
        let cid = svc.import_local_board(&srk_file).unwrap().id;
        let session = crate::vp_store::start_vp(
            &ws,
            &svc,
            &cid,
            "Me",
            false,
            xcpc_info::BoardRuleSet::default(),
        )
        .unwrap();
        // A is solved in-contest; B is not solved in-contest.
        crate::vp_store::add_vp_run(
            &ws,
            &session.id,
            0,
            300,
            xcpc_info::BoardRunStatus::Ac,
            None,
            None,
        )
        .unwrap();
        crate::vp_store::finish_vp(&ws, &svc, &session.id, None).unwrap();

        crate::practice::bind_contest_with_report(
            &svc,
            &ws,
            &pm,
            dir.path(),
            &cid,
            "https://atcoder.jp/contests/abc350",
        )
        .unwrap();

        // B is solved post-contest via OJ AC.
        db.upsert_submissions(
            "atcoder",
            &[xcpc_plugin::OjSubmission {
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

        // Both borrowed InfoService and auto-opened read-only InfoService produce the same upsolve key.
        let opts_borrowed = build_progression_options(dir.path(), Some(&ws), &db, None, Some(&svc));
        let opts_auto = build_progression_options(dir.path(), Some(&ws), &db, None, None);
        let expected = ("atcoder".to_owned(), "abc350_b".to_owned());
        assert!(opts_borrowed.vp_post_contest_ac_keys.contains(&expected));
        assert_eq!(
            opts_auto.vp_post_contest_ac_keys,
            opts_borrowed.vp_post_contest_ac_keys
        );
    }
}

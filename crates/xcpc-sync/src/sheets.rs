//! Phase 8C: Three-tier problem sheet loading (`builtin:sfoi-luogu` -> `training_pack`
//! plugins -> workspace `training/sheets/*.toml`), atomic workspace sheet persistence,
//! and quick AC / clear logging to `training/logs.jsonl`.

use std::collections::{HashMap, HashSet};
use std::fs;

use serde::{Deserialize, Serialize};
use xcpc_domain::{
    LocalizedText, ProblemSheetDef, ProblemSheetItemDef, ProblemSheetSectionDef, ProblemSource,
    SHEETS_REL_DIR, SheetAttribution, SheetSourceKind, TrainingLogEntry, TrainingLogStatus,
    builtin_sfoi_luogu_sheet, is_valid_sheet_id, validate_problem_sheet,
};
use xcpc_storage::Workspace;

use crate::error::{ConfigFileIssue, Result, SyncError};

/// External plugin-provided problem sheet (`[[problem_sheets]]` in `training_pack` manifest).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginProblemSheet {
    pub plugin_id: String,
    pub sheet: ProblemSheetDef,
}

/// Loaded sheet definition paired with its source tier metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedProblemSheet {
    pub source: SheetSourceKind,
    pub plugin_id: Option<String>,
    pub def: ProblemSheetDef,
}

/// Derived runtime state of a single item in a problem sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemSheetItemState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_id: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_label_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_color: Option<String>,
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<LocalizedText>,
    pub solved: bool,
    /// `true` when AC comes from `oj_sync.db` (auto-synced, read-only in UI).
    pub solved_by_oj: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solved_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solved_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_problem_id: Option<String>,
    pub has_editorial: bool,
}

/// Derived runtime state of one section in a problem sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemSheetSectionState {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<LocalizedText>,
    #[serde(default)]
    pub skill_nodes: Vec<String>,
    #[serde(default)]
    pub items: Vec<ProblemSheetItemState>,
    pub total_items: usize,
    pub solved_items: usize,
    pub required_items: usize,
    pub solved_required_items: usize,
    pub optional_items: usize,
    pub solved_optional_items: usize,
    pub completed: bool,
    /// Section completion proficiency (0–100, required 75% / optional 25%).
    pub proficiency: u8,
}

/// Derived runtime state of a complete problem sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemSheetState {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<LocalizedText>,
    pub source: SheetSourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// `true` for workspace-owned sheets (`training/sheets/*.toml`).
    pub editable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<SheetAttribution>,
    #[serde(default)]
    pub sections: Vec<ProblemSheetSectionState>,
    pub total_sections: usize,
    pub completed_sections: usize,
    pub total_items: usize,
    pub solved_items: usize,
    pub required_items: usize,
    pub solved_required_items: usize,
    pub completed: bool,
}

/// Compact reference to a bound problem sheet section shown on a skill node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundSheetSectionRef {
    pub sheet_id: String,
    pub sheet_name: LocalizedText,
    pub section_id: String,
    pub section_name: LocalizedText,
    pub total_items: usize,
    pub solved_items: usize,
    pub required_items: usize,
    pub solved_required_items: usize,
}

/// Concrete problem-level next-step recommendation (Phase 8C §5.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecommendedProblem {
    /// Domain of `node_id` (the GUI lists at most 3 recommendations per domain).
    pub domain_id: String,
    pub sheet_id: String,
    pub sheet_name: LocalizedText,
    pub section_id: String,
    pub section_name: LocalizedText,
    pub node_id: String,
    pub node_name: LocalizedText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_id: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<LocalizedText>,
    pub reason: RecommendationReason,
    /// Current proficiency of `node_id` (0–100).
    pub proficiency: u8,
}

/// Why a problem is recommended (display copy is produced by each frontend).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecommendationReason {
    /// The node is already in progress (learning, novice or familiar).
    InProgress,
    /// The node is untouched and all of its prerequisites are known.
    Ready,
}

/// Request to toggle a problem sheet item's local AC status in `training/logs.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToggleSheetItemAcRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// `true` appends `status = "ac"`; `false` appends `status = "clear"`.
    pub solved: bool,
}

// ---- Three-Tier Sheet Loading ----------------------------------------------------------

/// Resolves all active problem sheets across the 3-tier hierarchy (Phase 8C §2.1):
/// 1. Built-in `builtin:sfoi-luogu`
/// 2. Enabled `training_pack` plugin sheets (sorted deterministically by `(plugin_id, sheet.id)`)
/// 3. Workspace `training/sheets/*.toml` (sorted by filename; overrides matching IDs)
///
/// Any sheet ID listed in `disabled_sheets` is excluded from the returned list.
pub fn load_active_problem_sheets(
    workspace: Option<&Workspace>,
    plugin_sheets: &[PluginProblemSheet],
    disabled_sheets: &[String],
) -> Result<Vec<LoadedProblemSheet>> {
    let disabled: HashSet<&str> = disabled_sheets
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();

    let mut ordered_ids: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, LoadedProblemSheet> = HashMap::new();

    let mut insert_or_override = |loaded: LoadedProblemSheet| {
        let id = loaded.def.id.clone();
        if !by_id.contains_key(&id) {
            ordered_ids.push(id.clone());
        }
        by_id.insert(id, loaded);
    };

    // 1. Built-in SFOI Luogu sheet.
    let builtin = builtin_sfoi_luogu_sheet();
    insert_or_override(LoadedProblemSheet {
        source: SheetSourceKind::Builtin,
        plugin_id: None,
        def: builtin,
    });

    // 2. Plugin sheets in deterministic `(plugin_id, sheet.id)` order.
    let mut sorted_plugins: Vec<&PluginProblemSheet> = plugin_sheets.iter().collect();
    sorted_plugins.sort_by(|a, b| {
        a.plugin_id
            .cmp(&b.plugin_id)
            .then_with(|| a.sheet.id.cmp(&b.sheet.id))
    });
    for ps in sorted_plugins {
        if validate_problem_sheet(&ps.sheet, None).is_err() {
            continue;
        }
        insert_or_override(LoadedProblemSheet {
            source: SheetSourceKind::Plugin,
            plugin_id: Some(ps.plugin_id.clone()),
            def: ps.sheet.clone(),
        });
    }

    // 3. Workspace `training/sheets/*.toml`.
    if let Some(ws) = workspace {
        for ws_sheet in read_workspace_sheets(ws)? {
            insert_or_override(LoadedProblemSheet {
                source: SheetSourceKind::Workspace,
                plugin_id: None,
                def: ws_sheet,
            });
        }
    }

    let mut out = Vec::with_capacity(ordered_ids.len());
    for id in ordered_ids {
        if disabled.contains(id.as_str()) {
            continue;
        }
        if let Some(loaded) = by_id.remove(&id) {
            out.push(loaded);
        }
    }
    Ok(out)
}

// ---- Workspace Sheet Atomic Read / Write APIs ------------------------------------------

fn workspace_sheet_rel_path(sheet_id: &str) -> Result<String> {
    let trimmed = sheet_id.trim();
    if !is_valid_sheet_id(trimmed) {
        return Err(SyncError::ProgressionValidation(
            xcpc_domain::ProgressionValidationError::InvalidSheetId {
                id: trimmed.to_owned(),
            },
        ));
    }
    // Replace `:` with `__` for cross-platform filename safety (e.g. Windows).
    let file_stem = trimmed.replace(':', "__");
    if file_stem.contains('/') || file_stem.contains('\\') || file_stem.contains("..") {
        return Err(SyncError::InvalidInput(format!(
            "invalid workspace sheet filename for id {trimmed:?}"
        )));
    }
    Ok(format!("{SHEETS_REL_DIR}/{file_stem}.toml"))
}

fn read_workspace_sheets_with_paths(
    workspace: &Workspace,
) -> Result<Vec<(String, ProblemSheetDef)>> {
    let sheets_dir = workspace.root().join(SHEETS_REL_DIR);
    if !sheets_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut filenames: Vec<String> = Vec::new();
    for entry in fs::read_dir(&sheets_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".toml") && !name.starts_with('.') {
            filenames.push(name);
        }
    }
    filenames.sort();

    let mut seen_ids: HashMap<String, String> = HashMap::new();
    let mut out = Vec::with_capacity(filenames.len());
    for name in filenames {
        let rel = format!("{SHEETS_REL_DIR}/{name}");
        // Route through Workspace::read_text to enforce symlink/path-escape boundary checks.
        let raw = workspace.read_text(&rel)?;
        let sheet: ProblemSheetDef = toml::from_str(&raw)
            .map_err(|e| SyncError::ConfigFile(ConfigFileIssue::from_toml(&rel, &raw, &e)))?;
        let _ = validate_problem_sheet(&sheet, None)
            .map_err(|e| SyncError::ConfigFile(ConfigFileIssue::new(&rel, e.to_string())))?;
        if let Some(first_rel) = seen_ids.get(&sheet.id) {
            return Err(SyncError::ConfigFile(ConfigFileIssue::new(
                &rel,
                format!(
                    "duplicate problem sheet id {:?}: already defined in {first_rel} (conflicts with {rel})",
                    sheet.id
                ),
            )));
        }
        seen_ids.insert(sheet.id.clone(), rel.clone());
        out.push((rel, sheet));
    }
    Ok(out)
}

/// Reads and validates all `training/sheets/*.toml` files from `workspace` (sorted by filename).
pub fn read_workspace_sheets(workspace: &Workspace) -> Result<Vec<ProblemSheetDef>> {
    Ok(read_workspace_sheets_with_paths(workspace)?
        .into_iter()
        .map(|(_, sheet)| sheet)
        .collect())
}

/// Reads a single workspace sheet by `sheet_id`, returning `None` if absent.
pub fn read_workspace_sheet(
    workspace: &Workspace,
    sheet_id: &str,
) -> Result<Option<ProblemSheetDef>> {
    let all = read_workspace_sheets(workspace)?;
    Ok(all.into_iter().find(|s| s.id == sheet_id))
}

/// Atomically writes a validated [`ProblemSheetDef`] to its existing workspace sheet path
/// when already present, or to `training/sheets/<id>.toml` when creating a new sheet.
///
/// Enforces read-only mode, path boundaries, and schema validation in Core.
pub fn save_workspace_sheet(workspace: &Workspace, sheet: &ProblemSheetDef) -> Result<()> {
    let _ = validate_problem_sheet(sheet, None)?;
    let canonical_rel = workspace_sheet_rel_path(&sheet.id)?;
    let rel = read_workspace_sheets_with_paths(workspace)?
        .into_iter()
        .find_map(|(path, existing)| (existing.id == sheet.id).then_some(path))
        .unwrap_or(canonical_rel);
    let body = toml::to_string_pretty(sheet)
        .map_err(|e| SyncError::InvalidInput(format!("failed to serialize problem sheet: {e}")))?;
    workspace.write(&rel, body.as_bytes())?;
    Ok(())
}

/// Creates a new empty workspace problem sheet at `training/sheets/<id>.toml`.
///
/// Returns an error if a workspace sheet with the same ID already exists.
pub fn create_workspace_sheet(
    workspace: &Workspace,
    id: &str,
    name: LocalizedText,
    description: Option<LocalizedText>,
) -> Result<ProblemSheetDef> {
    let id = id.trim();
    let _ = workspace_sheet_rel_path(id)?;
    let _lock = workspace.lock_scope(&format!("sheet-{id}"))?;
    if read_workspace_sheet(workspace, id)?.is_some() {
        return Err(SyncError::InvalidInput(format!(
            "workspace problem sheet {id:?} already exists"
        )));
    }
    let sheet = ProblemSheetDef {
        id: id.to_owned(),
        name,
        description,
        attribution: None,
        sections: Vec::new(),
    };
    save_workspace_sheet(workspace, &sheet)?;
    Ok(sheet)
}

/// Upserts a section (by `section.id`) in an existing workspace sheet and saves atomically.
pub fn upsert_workspace_sheet_section(
    workspace: &Workspace,
    sheet_id: &str,
    section: ProblemSheetSectionDef,
) -> Result<ProblemSheetDef> {
    let _lock = workspace.lock_scope(&format!("sheet-{}", sheet_id.trim()))?;
    let mut sheet = read_workspace_sheet(workspace, sheet_id)?.ok_or_else(|| {
        SyncError::InvalidInput(format!("workspace problem sheet {sheet_id:?} not found"))
    })?;
    if let Some(existing) = sheet.sections.iter_mut().find(|s| s.id == section.id) {
        *existing = section;
    } else {
        sheet.sections.push(section);
    }
    save_workspace_sheet(workspace, &sheet)?;
    Ok(sheet)
}

/// Appends an item to a section of an existing workspace sheet and saves atomically.
pub fn add_workspace_sheet_item(
    workspace: &Workspace,
    sheet_id: &str,
    section_id: &str,
    item: ProblemSheetItemDef,
) -> Result<ProblemSheetDef> {
    let _lock = workspace.lock_scope(&format!("sheet-{}", sheet_id.trim()))?;
    let mut sheet = read_workspace_sheet(workspace, sheet_id)?.ok_or_else(|| {
        SyncError::InvalidInput(format!("workspace problem sheet {sheet_id:?} not found"))
    })?;
    let sec = sheet
        .sections
        .iter_mut()
        .find(|s| s.id == section_id)
        .ok_or_else(|| {
            SyncError::InvalidInput(format!(
                "section {section_id:?} not found in workspace sheet {sheet_id:?}"
            ))
        })?;
    sec.items.push(item);
    save_workspace_sheet(workspace, &sheet)?;
    Ok(sheet)
}

/// Resolves the status to write when unchecking AC on a problem sheet item (Phase 10.5 §1.5):
/// if the problem was explicitly in the practice queue (`todo` or `attempted`) before being
/// marked `ac` (after any prior `clear`), restore that open status instead of
/// silently removing it from the practice queue with `clear`.
fn restore_status_on_uncheck(
    logs: &[TrainingLogEntry],
    problem_id: Option<&str>,
    source: Option<&ProblemSource>,
) -> TrainingLogStatus {
    let pid = problem_id.unwrap_or("");
    let sources: &[ProblemSource] = match source {
        Some(s) => std::slice::from_ref(s),
        None => &[],
    };
    let mut restored = TrainingLogStatus::Clear;
    for entry in logs {
        if !entry.matches_problem(pid, sources) {
            continue;
        }
        match entry.status {
            TrainingLogStatus::Todo => restored = TrainingLogStatus::Todo,
            TrainingLogStatus::Attempted => restored = TrainingLogStatus::Attempted,
            TrainingLogStatus::Clear => restored = TrainingLogStatus::Clear,
            TrainingLogStatus::Ac => {}
        }
    }
    restored
}

/// Toggles a problem sheet item's local AC status by appending to `training/logs.jsonl`.
///
/// Enforces read-only mode and workspace safety boundaries via [`Workspace::append_training_log`].
/// Never modifies `problem.toml` or any sheet TOML definition.
pub fn toggle_sheet_item_ac(
    workspace: &Workspace,
    req: &ToggleSheetItemAcRequest,
) -> Result<TrainingLogEntry> {
    let platform = req
        .platform
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let problem_key = req
        .problem_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let problem_id = req
        .problem_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let source = match (&platform, &problem_key) {
        (Some(p), Some(k)) => Some(ProblemSource {
            platform: p.clone(),
            id: k.clone(),
            url: req.url.clone(),
            difficulty: None,
        }),
        _ => None,
    };

    if source.is_none() && problem_id.is_none() {
        return Err(SyncError::InvalidInput(
            "toggle_sheet_item_ac requires either (platform + problem_key) or problem_id"
                .to_owned(),
        ));
    }

    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let url = req
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    if req.solved {
        let entry = TrainingLogEntry {
            at: crate::now_rfc3339_utc(),
            status: TrainingLogStatus::Ac,
            problem_id,
            source,
            title,
            platform,
            url,
            difficulty: None,
            tags: Vec::new(),
            note: None,
        };
        workspace.append_training_log(&entry)?;
        Ok(entry)
    } else {
        let entry = workspace.append_training_log_with(|logs| {
            let status = restore_status_on_uncheck(logs, problem_id.as_deref(), source.as_ref());
            TrainingLogEntry {
                at: crate::now_rfc3339_utc(),
                status,
                problem_id,
                source,
                title,
                platform,
                url,
                difficulty: None,
                tags: Vec::new(),
                note: None,
            }
        })?;
        Ok(entry)
    }
}

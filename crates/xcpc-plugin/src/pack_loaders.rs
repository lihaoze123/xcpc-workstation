use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::archive::walk_dir_size_checked;
use crate::error::{PluginError, Result};
use crate::manager::PluginManager;
use crate::manifest::{PluginCapability, PluginManifest, SkillTreeMode};

/// A validated skill tree preset (`mode = "preset"`) loaded from an enabled `training_pack` plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedTrainingPackPreset {
    /// Qualified preset identifier (`"plugin:<plugin_id>/<tree_id>"`).
    pub id: String,
    pub plugin_id: String,
    pub tree_id: String,
    pub name: xcpc_domain::LocalizedText,
    pub tree: xcpc_domain::SkillTreeDef,
}

/// Validated overlay skill tree(s) (`mode = "overlay"`) and/or achievement packs
/// loaded from an enabled `training_pack` plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedTrainingPackOverlay {
    pub plugin_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_overlay: Option<xcpc_domain::SkillTreeDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub achievements: Vec<xcpc_domain::AchievementDef>,
}

/// A validated problem sheet loaded from an enabled `training_pack` plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedTrainingPackSheet {
    pub plugin_id: String,
    pub sheet: xcpc_domain::ProblemSheetDef,
}

/// Non-fatal warning emitted while validating a `training_pack` plugin (for example, when a
/// problem sheet section references a `skill_nodes` ID not present in the validation tree).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingPackWarning {
    pub plugin_id: String,
    pub code: String,
    pub message: String,
}

/// Structured validation error emitted when a `training_pack` plugin fails validation
/// and is skipped cleanly during loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingPackLoadError {
    pub plugin_id: String,
    pub code: String,
    pub message: String,
}

/// Validated resources loaded from a single `training_pack` plugin directory.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedSingleTrainingPack {
    #[serde(default)]
    pub presets: Vec<LoadedTrainingPackPreset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay: Option<LoadedTrainingPackOverlay>,
    #[serde(default)]
    pub sheets: Vec<LoadedTrainingPackSheet>,
    #[serde(default)]
    pub warnings: Vec<TrainingPackWarning>,
}

/// Aggregated result of loading all enabled, trusted `training_pack` plugins.
/// Presets, overlays, and problem sheets are deterministically sorted by `plugin_id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedTrainingPacks {
    #[serde(default)]
    pub presets: Vec<LoadedTrainingPackPreset>,
    #[serde(default)]
    pub overlays: Vec<LoadedTrainingPackOverlay>,
    #[serde(default)]
    pub sheets: Vec<LoadedTrainingPackSheet>,
    #[serde(default)]
    pub warnings: Vec<TrainingPackWarning>,
    #[serde(default)]
    pub errors: Vec<TrainingPackLoadError>,
}

impl PluginManager {
    /// Returns read-only virtual mounts (`/plugins/<plugin_id>/...`) for all enabled,
    /// trusted plugins declaring the `template` capability.
    pub fn list_plugin_template_mounts(&self) -> Vec<xcpc_engine::PluginMount> {
        let Ok(plugins) = self.list_plugins() else {
            return Vec::new();
        };
        let mut mounts = Vec::new();
        for plugin in plugins {
            if !plugin.enabled
                || plugin.pending_trust
                || !plugin.manifest.has_capability(PluginCapability::Template)
                || plugin.manifest.templates.is_empty()
            {
                continue;
            }
            let Some(root) = plugin.local_dir else {
                continue;
            };
            let Ok(canonical_root) = std::fs::canonicalize(&root) else {
                continue;
            };
            let mut font_dirs = Vec::new();
            for rel in &plugin.manifest.font_dirs {
                let candidate = canonical_root.join(rel);
                if let Ok(canon) = std::fs::canonicalize(&candidate)
                    && canon.is_dir()
                    && canon.starts_with(&canonical_root)
                {
                    font_dirs.push(canon);
                }
            }
            let templates = plugin
                .manifest
                .templates
                .iter()
                .map(|t| xcpc_engine::PluginTemplateEntry {
                    id: t.id.clone(),
                    entry: t.entry.clone(),
                    kind: t.kind,
                    name: t.name.clone(),
                    description: t.description.clone(),
                })
                .collect();
            mounts.push(xcpc_engine::PluginMount {
                plugin_id: plugin.manifest.id,
                plugin_name: plugin.manifest.name,
                version: plugin.manifest.version,
                root: canonical_root,
                font_dirs,
                templates,
            });
        }
        mounts
    }

    /// Loads and validates declarative `training_pack` skill trees, problem sheets, and
    /// achievement packs from all enabled, trusted plugins declaring `training_pack`.
    ///
    /// Plugins are processed in deterministic lexicographical order by `plugin_id`.
    /// Any plugin whose pack fails validation emits a structured [`TrainingPackLoadError`]
    /// and is skipped cleanly without affecting other plugins.
    pub fn load_training_packs(&self) -> LoadedTrainingPacks {
        let Ok(mut plugins) = self.list_plugins() else {
            return LoadedTrainingPacks::default();
        };
        plugins.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));

        let mut loaded = LoadedTrainingPacks::default();
        for plugin in plugins {
            if !plugin.enabled
                || plugin.pending_trust
                || !plugin
                    .manifest
                    .has_capability(PluginCapability::TrainingPack)
                || (plugin.manifest.skill_trees.is_empty()
                    && plugin.manifest.achievement_packs.is_empty()
                    && plugin.manifest.problem_sheets.is_empty())
            {
                continue;
            }
            let Some(root) = plugin.local_dir else {
                continue;
            };
            match load_training_pack_from_dir(&root, &plugin.manifest) {
                Ok(single) => {
                    loaded.presets.extend(single.presets);
                    if let Some(ov) = single.overlay {
                        loaded.overlays.push(ov);
                    }
                    loaded.sheets.extend(single.sheets);
                    loaded.warnings.extend(single.warnings);
                }
                Err(e) => {
                    loaded.errors.push(TrainingPackLoadError {
                        plugin_id: plugin.manifest.id,
                        code: e.code().to_string(),
                        message: e.detail(),
                    });
                }
            }
        }
        loaded
    }

    /// Loads all validated problem sheets declared by enabled, trusted `training_pack` plugins,
    /// deterministically sorted by `plugin_id`.
    pub fn list_plugin_problem_sheets(&self) -> Vec<(String, xcpc_domain::ProblemSheetDef)> {
        self.load_training_packs()
            .sheets
            .into_iter()
            .map(|s| (s.plugin_id, s.sheet))
            .collect()
    }

    /// Loads and validates declarative `knowledge_pack` entries from all enabled, trusted plugins
    /// declaring `knowledge_pack`.
    ///
    /// Plugins are processed in deterministic lexicographical order by `plugin_id`.
    /// Any plugin whose pack fails validation emits a structured
    /// [`crate::knowledge::KnowledgePackLoadError`] and is skipped cleanly without affecting other plugins.
    pub fn load_knowledge_packs(&self) -> crate::knowledge::LoadedKnowledgePacks {
        let Ok(mut plugins) = self.list_plugins() else {
            return crate::knowledge::LoadedKnowledgePacks::default();
        };
        plugins.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));

        let mut loaded = crate::knowledge::LoadedKnowledgePacks::default();
        for plugin in plugins {
            if !plugin.enabled
                || plugin.pending_trust
                || !plugin
                    .manifest
                    .has_capability(PluginCapability::KnowledgePack)
                || plugin.manifest.knowledge_packs.is_empty()
            {
                continue;
            }
            let Some(root) = plugin.local_dir else {
                continue;
            };
            match crate::knowledge::load_knowledge_pack_from_dir(&root, &plugin.manifest) {
                Ok(packs) => {
                    loaded.packs.extend(packs);
                }
                Err(e) => {
                    loaded
                        .errors
                        .push(crate::knowledge::KnowledgePackLoadError {
                            plugin_id: plugin.manifest.id,
                            code: e.code().to_string(),
                            message: e.detail(),
                        });
                }
            }
        }
        loaded
    }
}

/// Loads and validates all declarative `skill_trees`, `problem_sheets`, and `achievement_packs`
/// declared by `manifest` inside `dir`, enforcing all security guardrails:
/// - UTF-8 TOML files strictly inside `dir` (no path traversal, no symlinks)
/// - Total pack size `<= MAX_TRAINING_PACK_BYTES` (2 MiB)
/// - Skill tree limits (`<= 256` nodes, `<= 16` domains) and DAG acyclicity
/// - Problem sheet limits (`<= 256` sections, `<= 2000` items, valid HTTP(S) URLs); unknown
///   `skill_nodes` references emit non-fatal warnings without blocking load
/// - Achievement limits (`<= 128`), icon whitelist, and declarative metric validation
pub fn load_training_pack_from_dir(
    dir: &Path,
    manifest: &PluginManifest,
) -> Result<LoadedSingleTrainingPack> {
    let canonical_dir = std::fs::canonicalize(dir).map_err(|e| {
        PluginError::InvalidPackage(format!(
            "failed to resolve plugin directory '{}': {e}",
            dir.display()
        ))
    })?;

    // Pure training_pack plugins must keep their entire unpacked directory within 2 MiB.
    if is_pure_training_pack(manifest) {
        let mut dir_bytes: u64 = 0;
        walk_dir_size_checked(&canonical_dir, &canonical_dir, &mut dir_bytes)?;
        if dir_bytes > xcpc_domain::MAX_TRAINING_PACK_BYTES as u64 {
            return Err(PluginError::InvalidPackage(format!(
                "training_pack plugin '{}' total size ({dir_bytes} bytes) exceeds 2 MiB limit ({} bytes)",
                manifest.id,
                xcpc_domain::MAX_TRAINING_PACK_BYTES
            )));
        }
    }

    let mut pack_bytes: usize = 0;
    let mut presets: Vec<LoadedTrainingPackPreset> = Vec::new();
    let mut merged_overlay: Option<xcpc_domain::SkillTreeDef> = None;
    let mut combined_achievements: Vec<xcpc_domain::AchievementDef> = Vec::new();
    let mut sheets: Vec<LoadedTrainingPackSheet> = Vec::new();
    let mut warnings: Vec<TrainingPackWarning> = Vec::new();

    for st in &manifest.skill_trees {
        let raw = crate::safe_fs::read_plugin_text_file_safe(
            &canonical_dir,
            &st.entry,
            "skill_trees[].entry",
            &[".toml"],
            None,
        )?;
        pack_bytes = pack_bytes.saturating_add(raw.len());
        if pack_bytes > xcpc_domain::MAX_TRAINING_PACK_BYTES {
            return Err(PluginError::InvalidPackage(format!(
                "training_pack plugin '{}' resources ({pack_bytes} bytes) exceed 2 MiB limit ({} bytes)",
                manifest.id,
                xcpc_domain::MAX_TRAINING_PACK_BYTES
            )));
        }

        let mut tree: xcpc_domain::SkillTreeDef = toml::from_str(&raw).map_err(|e| {
            PluginError::InvalidPackage(format!(
                "skill tree '{}' ('{}') invalid TOML: {e}",
                st.id, st.entry
            ))
        })?;

        match st.mode {
            SkillTreeMode::Preset => {
                let qualified_id = format!("plugin:{}/{}", manifest.id, st.id);
                tree.id = qualified_id.clone();
                if tree.name.resolve("en").trim().is_empty() {
                    tree.name = st.name.clone();
                }
                xcpc_domain::validate_skill_tree(&tree).map_err(|e| {
                    PluginError::InvalidPackage(format!("skill tree '{}': {e}", st.id))
                })?;
                presets.push(LoadedTrainingPackPreset {
                    id: qualified_id,
                    plugin_id: manifest.id.clone(),
                    tree_id: st.id.clone(),
                    name: st.name.clone(),
                    tree,
                });
            }
            SkillTreeMode::Overlay => {
                xcpc_domain::validate_skill_tree_overlay(&tree).map_err(|e| {
                    PluginError::InvalidPackage(format!("skill tree overlay '{}': {e}", st.id))
                })?;
                match merged_overlay {
                    None => merged_overlay = Some(tree),
                    Some(ref mut acc) => {
                        acc.domains.extend(tree.domains);
                        acc.nodes.extend(tree.nodes);
                        for (node_id, aliases) in tree.tag_aliases {
                            acc.tag_aliases.entry(node_id).or_default().extend(aliases);
                        }
                        xcpc_domain::validate_skill_tree_overlay(acc).map_err(|e| {
                            PluginError::InvalidPackage(format!(
                                "merged skill tree overlays in plugin '{}': {e}",
                                manifest.id
                            ))
                        })?;
                    }
                }
            }
        }
    }

    for ap in &manifest.achievement_packs {
        let raw = crate::safe_fs::read_plugin_text_file_safe(
            &canonical_dir,
            &ap.entry,
            "achievement_packs[].entry",
            &[".toml"],
            None,
        )?;
        pack_bytes = pack_bytes.saturating_add(raw.len());
        if pack_bytes > xcpc_domain::MAX_TRAINING_PACK_BYTES {
            return Err(PluginError::InvalidPackage(format!(
                "training_pack plugin '{}' resources ({pack_bytes} bytes) exceed 2 MiB limit ({} bytes)",
                manifest.id,
                xcpc_domain::MAX_TRAINING_PACK_BYTES
            )));
        }

        let pack: xcpc_domain::AchievementPackDef = toml::from_str(&raw).map_err(|e| {
            PluginError::InvalidPackage(format!(
                "achievement pack '{}' ('{}') invalid TOML: {e}",
                ap.id, ap.entry
            ))
        })?;
        xcpc_domain::validate_achievements(&pack.achievements).map_err(|e| {
            PluginError::InvalidPackage(format!("achievement pack '{}': {e}", ap.id))
        })?;
        combined_achievements.extend(pack.achievements);
    }

    if !combined_achievements.is_empty() {
        xcpc_domain::validate_achievements(&combined_achievements).map_err(|e| {
            PluginError::InvalidPackage(format!(
                "combined achievement packs in plugin '{}': {e}",
                manifest.id
            ))
        })?;
    }

    if !manifest.problem_sheets.is_empty() {
        // Validate `skill_nodes` references against the plugin's own preset (if single) or the
        // built-in default skill tree (plus any plugin overlay nodes) to surface helpful warnings
        // without blocking load when users switch presets.
        let mut validation_tree = if presets.len() == 1 {
            presets[0].tree.clone()
        } else {
            xcpc_domain::builtin_default_skill_tree()
        };
        if let Some(ref ov) = merged_overlay {
            validation_tree.nodes.extend(ov.nodes.iter().cloned());
        }

        for ps in &manifest.problem_sheets {
            let raw = crate::safe_fs::read_plugin_text_file_safe(
                &canonical_dir,
                &ps.entry,
                "problem_sheets[].entry",
                &[".toml"],
                None,
            )?;
            pack_bytes = pack_bytes.saturating_add(raw.len());
            if pack_bytes > xcpc_domain::MAX_TRAINING_PACK_BYTES {
                return Err(PluginError::InvalidPackage(format!(
                    "training_pack plugin '{}' resources ({pack_bytes} bytes) exceed 2 MiB limit ({} bytes)",
                    manifest.id,
                    xcpc_domain::MAX_TRAINING_PACK_BYTES
                )));
            }

            let mut sheet: xcpc_domain::ProblemSheetDef = toml::from_str(&raw).map_err(|e| {
                PluginError::InvalidPackage(format!(
                    "problem sheet '{}' ('{}') invalid TOML: {e}",
                    ps.id, ps.entry
                ))
            })?;
            if sheet.id != ps.id {
                return Err(PluginError::InvalidPackage(format!(
                    "problem sheet '{}' ('{}') id mismatch: manifest declares '{}' but TOML defines '{}'",
                    ps.id, ps.entry, ps.id, sheet.id
                )));
            }
            if sheet.name.resolve("en").trim().is_empty()
                && !ps.name.resolve("en").trim().is_empty()
            {
                sheet.name = ps.name.clone();
            }

            let sheet_warnings =
                xcpc_domain::validate_problem_sheet(&sheet, Some(&validation_tree)).map_err(
                    |e| PluginError::InvalidPackage(format!("problem sheet '{}': {e}", ps.id)),
                )?;
            for w in sheet_warnings {
                warnings.push(TrainingPackWarning {
                    plugin_id: manifest.id.clone(),
                    code: w.code.to_string(),
                    message: format!("problem sheet '{}': {}", ps.id, w.message),
                });
            }
            sheets.push(LoadedTrainingPackSheet {
                plugin_id: manifest.id.clone(),
                sheet,
            });
        }
    }

    let overlay = if merged_overlay.is_some() || !combined_achievements.is_empty() {
        Some(LoadedTrainingPackOverlay {
            plugin_id: manifest.id.clone(),
            tree_overlay: merged_overlay,
            achievements: combined_achievements,
        })
    } else {
        None
    };

    Ok(LoadedSingleTrainingPack {
        presets,
        overlay,
        sheets,
        warnings,
    })
}

pub(crate) fn is_pure_training_pack(manifest: &PluginManifest) -> bool {
    manifest.has_capability(PluginCapability::TrainingPack)
        && !manifest.has_capability(PluginCapability::Template)
        && manifest.font_dirs.is_empty()
}

//! Problem difficulty (Phase 11E).
//!
//! - [`DifficultyBook`]: the user's own 5-level difficulty, the only difficulty the app groups,
//!   filters, and aggregates by. Self-ratings live in the workspace `training/difficulty.toml`;
//!   a problem without one falls back to the matching library problem's `problem.toml`
//!   `difficulty`.
//! - [`DifficultyResolver`]: read-only display of a platform's native difficulty (tier label and
//!   color from the plugin `[difficulty]` spec). Never converted, compared, or aggregated.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};
use xcpc_domain::{
    Difficulty, ProblemMeta, ProblemSource, ProblemSummary, normalize_training_key, training_key,
};
use xcpc_plugin::{
    DifficultyKind, DifficultySpec, PluginCapability, PluginManager, PluginManifest,
};
use xcpc_storage::{Workspace, WorkspaceIndex};

use crate::error::Result;

/// Self-rated difficulty lookup for training-side problems.
#[derive(Debug, Clone, Default)]
pub struct DifficultyBook {
    self_rated: HashMap<String, Difficulty>,
    library_by_source: HashMap<String, Difficulty>,
    library_by_id: HashMap<String, Difficulty>,
}

impl DifficultyBook {
    /// Builds a book from self-ratings keyed by training key (`codeforces:1999a`).
    pub fn new(self_rated: BTreeMap<String, Difficulty>) -> Self {
        Self {
            self_rated: self_rated
                .into_iter()
                .map(|(k, v)| (normalize_training_key(&k), v))
                .collect(),
            ..Self::default()
        }
    }

    /// Adds library problems' `problem.toml` difficulty as the fallback for their sources.
    pub fn with_library<'a>(
        mut self,
        problems: impl IntoIterator<Item = (&'a str, &'a ProblemMeta)>,
    ) -> Self {
        for (id, meta) in problems {
            let Some(d) = meta.difficulty else {
                continue;
            };
            self.library_by_id.insert(id.to_owned(), d);
            for src in &meta.sources {
                if src.platform.trim().is_empty() || src.id.trim().is_empty() {
                    continue;
                }
                self.library_by_source
                    .entry(training_key(&src.platform, &src.id))
                    .or_insert(d);
            }
        }
        self
    }

    /// Adds library problems' `problem.toml` difficulty from `(id, difficulty, sources)` entries
    /// without requiring full [`ProblemMeta`] structs.
    pub fn with_library_entries<'a>(
        mut self,
        entries: impl IntoIterator<Item = (&'a str, Option<Difficulty>, &'a [ProblemSource])>,
    ) -> Self {
        for (id, difficulty, sources) in entries {
            let Some(d) = difficulty else {
                continue;
            };
            self.library_by_id.insert(id.to_owned(), d);
            for src in sources {
                if src.platform.trim().is_empty() || src.id.trim().is_empty() {
                    continue;
                }
                self.library_by_source
                    .entry(training_key(&src.platform, &src.id))
                    .or_insert(d);
            }
        }
        self
    }

    /// Adds library problems' `problem.toml` difficulty from in-memory [`ProblemSummary`]
    /// records (e.g. [`WorkspaceIndex::problems`]) without filesystem I/O.
    pub fn with_library_summaries<'a>(
        mut self,
        problems: impl IntoIterator<Item = &'a ProblemSummary>,
    ) -> Self {
        for summary in problems {
            let Some(d) = summary.difficulty else {
                continue;
            };
            self.library_by_id.insert(summary.id.clone(), d);
            for src in &summary.sources {
                if src.platform.trim().is_empty() || src.id.trim().is_empty() {
                    continue;
                }
                self.library_by_source
                    .entry(training_key(&src.platform, &src.id))
                    .or_insert(d);
            }
        }
        self
    }

    /// Reads `training/difficulty.toml` and the library's difficulties from `workspace`,
    /// reusing `index` in memory when provided.
    pub fn from_workspace_with_index(
        workspace: &Workspace,
        index: Option<&WorkspaceIndex>,
    ) -> Result<Self> {
        if let Some(idx) = index {
            let self_rated = workspace.read_training_difficulties()?;
            return Ok(Self::new(self_rated).with_library_summaries(idx.problems()));
        }
        Self::from_workspace(workspace)
    }

    /// Reads `training/difficulty.toml` and the library's difficulties from `workspace`.
    pub fn from_workspace(workspace: &Workspace) -> Result<Self> {
        let self_rated = workspace.read_training_difficulties()?;
        let mut metas = Vec::new();
        for id in workspace.list_problems()? {
            if let Ok(meta) = workspace.load_problem_meta(&id) {
                metas.push((id, meta));
            }
        }
        Ok(Self::new(self_rated).with_library(metas.iter().map(|(id, m)| (id.as_str(), m))))
    }

    /// Difficulty of `(platform, problem_key)`: self-rated first, then the library fallback.
    pub fn get(&self, platform: &str, problem_key: &str) -> Option<Difficulty> {
        self.get_key(&training_key(platform, problem_key))
    }

    /// Difficulty by training key (`codeforces:1999a`, `board:<contest>/<label>`).
    pub fn get_key(&self, key: &str) -> Option<Difficulty> {
        let key = normalize_training_key(key);
        self.self_rated
            .get(&key)
            .or_else(|| self.library_by_source.get(&key))
            .copied()
    }

    /// Self-rated difficulty only (no library fallback).
    pub fn self_rated(&self, platform: &str, problem_key: &str) -> Option<Difficulty> {
        self.self_rated
            .get(&training_key(platform, problem_key))
            .copied()
    }

    /// Library `problem.toml` difficulty of workspace problem `id`.
    pub fn for_problem_id(&self, id: &str) -> Option<Difficulty> {
        self.library_by_id.get(id).copied()
    }
}

/// Native display metadata for a problem's difficulty on its home platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeDifficultyDisplay {
    pub platform: String,
    pub raw_rating: i64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_en: Option<String>,
    pub color: String,
    pub kind: DifficultyKind,
}

/// Resolves native difficulty display metadata from the plugins' `[difficulty]` specs.
#[derive(Debug, Clone, Default)]
pub struct DifficultyResolver {
    platform_specs: HashMap<String, DifficultySpec>,
}

impl DifficultyResolver {
    /// Builds a resolver from explicit `platform -> [difficulty]` specs.
    pub fn new(platform_specs: HashMap<String, DifficultySpec>) -> Self {
        Self {
            platform_specs: platform_specs
                .into_iter()
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v))
                .collect(),
        }
    }

    /// Builds a resolver from loaded plugin manifests.
    pub fn from_manifests(manifests: &[PluginManifest]) -> Self {
        let mut specs = HashMap::new();
        for manifest in manifests {
            if let Some(ref diff) = manifest.difficulty {
                specs.insert(manifest.id.clone(), diff.clone());
            }
        }
        Self::new(specs)
    }

    /// Builds a resolver from the built-in OJ plugin manifests (Codeforces, AtCoder).
    pub fn from_builtin() -> Self {
        let mut specs = HashMap::new();
        for builtin in xcpc_plugin::builtin::BUILTIN_PLUGINS {
            if let Ok(manifest) = PluginManifest::from_toml_str(builtin.manifest_toml)
                && let Some(diff) = manifest.difficulty
            {
                specs.insert(manifest.id, diff);
            }
        }
        Self::new(specs)
    }

    /// Builds a resolver from all installed (and built-in) `oj_source` plugins under `data_dir`.
    pub fn from_data_dir(data_dir: &Path) -> Self {
        let pm = PluginManager::new(data_dir);
        let Ok(plugins) = pm.list_plugins() else {
            return Self::from_builtin();
        };
        let mut specs = HashMap::new();
        for plugin in plugins {
            if plugin
                .manifest
                .capabilities
                .contains(&PluginCapability::OjSource)
                && let Some(diff) = plugin.manifest.difficulty
            {
                specs.insert(plugin.manifest.id, diff);
            }
        }
        Self::new(specs)
    }

    /// Returns the `[difficulty]` spec declared for `platform`, if any.
    pub fn difficulty_spec(&self, platform: &str) -> Option<&DifficultySpec> {
        self.platform_specs
            .get(&platform.trim().to_ascii_lowercase())
    }

    /// Resolves native difficulty display metadata (`label`, `label_en`, `color`, `kind`) for a
    /// problem's `raw_rating` on its home platform.
    pub fn resolve_display(
        &self,
        platform: &str,
        raw_rating: Option<i64>,
    ) -> Option<NativeDifficultyDisplay> {
        let raw = raw_rating?;
        let p = platform.trim().to_ascii_lowercase();
        let spec = self.platform_specs.get(&p)?;
        let tier = spec.match_tier(raw)?;
        Some(NativeDifficultyDisplay {
            platform: p,
            raw_rating: raw,
            label: tier.label.clone(),
            label_en: tier.label_en.clone(),
            color: tier.color.clone(),
            kind: spec.kind,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xcpc_domain::Source;

    #[test]
    fn self_rating_wins_over_library_fallback() {
        let mut self_rated = BTreeMap::new();
        self_rated.insert("Codeforces:1999A".to_owned(), Difficulty::Hard);
        let lib = ProblemMeta {
            title: "x".into(),
            difficulty: Some(Difficulty::Easy),
            sources: vec![
                Source {
                    platform: "codeforces".into(),
                    id: "1999A".into(),
                    url: None,
                    difficulty: None,
                },
                Source {
                    platform: "luogu".into(),
                    id: "CF1999A".into(),
                    url: None,
                    difficulty: None,
                },
            ],
            ..Default::default()
        };
        let book = DifficultyBook::new(self_rated).with_library([("two-sum", &lib)]);
        assert_eq!(book.get("codeforces", "1999a"), Some(Difficulty::Hard));
        assert_eq!(book.get("LUOGU", "cf1999a"), Some(Difficulty::Easy));
        assert_eq!(book.self_rated("luogu", "CF1999A"), None);
        assert_eq!(book.for_problem_id("two-sum"), Some(Difficulty::Easy));
        assert_eq!(book.get("atcoder", "abc1_a"), None);
    }
}

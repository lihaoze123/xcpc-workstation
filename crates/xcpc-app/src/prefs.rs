//! Persistent desktop preferences and Frecency history stored atomically in
//! `<data_dir>/prefs.json`, plus MCP client config snippet formatting.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value as JsonValue;

use crate::types::AppPrefsJs;

/// Half-life for Frecency decay (7 days in seconds), matching `WorkspaceIndex`.
const FRECENCY_HALF_LIFE_SECS: f64 = 7.0 * 24.0 * 3600.0;

/// Maximum number of recent workspaces remembered.
const MAX_RECENT_WORKSPACES: usize = 10;

/// Maximum number of persisted Frecency entries.
const MAX_FRECENCY_ENTRIES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FrecencyRecord {
    pub(crate) score: f64,
    pub(crate) last_used_secs: u64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct StoredPrefs {
    pub(crate) app: AppPrefsJs,
    pub(crate) frecency: HashMap<String, FrecencyRecord>,
    /// Reserved Phase 2.5 window placement/state payload preserved verbatim across
    /// `prefs.json` read/write cycles (omitted from JSON when `None`).
    pub(crate) window_state: Option<JsonValue>,
    /// Set when the user explicitly closes the active workspace so the next launch
    /// stays on the brand page instead of auto-reopening `recent_workspaces[0]`.
    pub(crate) workspace_closed: bool,
    /// Phase 11B personal practice directory layout, platform aliases, and C++ skeleton config.
    pub practice: xcpc_storage::PracticeConfig,
}

impl StoredPrefs {
    /// Loads `<data_dir>/prefs.json`, falling back to legacy `<data_dir>/last-workspace`
    /// if `prefs.json` does not exist yet.
    pub(crate) fn load(data_dir: Option<&Path>) -> Self {
        let Some(dir) = data_dir else {
            return Self::default();
        };
        if let Ok(text) = std::fs::read_to_string(prefs_file(dir))
            && let Some(parsed) = parse_prefs_json(&text)
        {
            return parsed;
        }
        let mut prefs = Self::default();
        if let Some(last) = read_legacy_last_workspace(dir) {
            prefs.remember_workspace(&last);
        }
        prefs
    }

    /// Atomically writes `<data_dir>/prefs.json`.
    pub(crate) fn persist(&self, data_dir: Option<&Path>) {
        let Some(dir) = data_dir else {
            return;
        };
        let _ = std::fs::create_dir_all(dir);
        let json = serialize_prefs_json(self);
        let _ = xcpc_storage::write_atomic(&prefs_file(dir), json.as_bytes());
    }

    /// Prepends `root` to `recent_workspaces`, deduplicating and capping length.
    pub(crate) fn remember_workspace(&mut self, root: &Path) {
        let entry = normalize_workspace_entry(root);
        if entry.is_empty() {
            return;
        }
        self.workspace_closed = false;
        self.app.recent_workspaces.retain(|p| p != &entry);
        self.app.recent_workspaces.insert(0, entry);
        self.app.recent_workspaces.truncate(MAX_RECENT_WORKSPACES);
    }

    /// Marks that the user explicitly closed the active workspace without clearing history.
    pub(crate) fn mark_workspace_closed(&mut self) {
        self.workspace_closed = true;
    }

    /// Removes `path` from `recent_workspaces` without touching any files on disk.
    pub(crate) fn remove_recent_workspace(&mut self, path: &str) -> Vec<String> {
        let trimmed = path.trim();
        let normalized = if trimmed.is_empty() {
            String::new()
        } else {
            normalize_workspace_entry(Path::new(trimmed))
        };
        self.app
            .recent_workspaces
            .retain(|p| p != trimmed && (normalized.is_empty() || p != &normalized));
        self.app.recent_workspaces.clone()
    }

    /// Returns the most recent workspace path, if any, unless explicitly closed.
    pub(crate) fn latest_workspace(&self) -> Option<PathBuf> {
        if self.workspace_closed {
            return None;
        }
        self.app.recent_workspaces.first().map(PathBuf::from)
    }

    /// Updates user-visible UI preferences while preserving persisted Frecency records
    /// and fields owned by dedicated Rust setters (`cxx_override`, `library_checker_*`,
    /// `recent_workspaces`) so stale frontend `savePrefs` snapshots can never clobber them.
    pub(crate) fn apply_app_prefs(&mut self, mut next: AppPrefsJs) {
        if !next.split_ratio.is_finite() {
            next.split_ratio = 0.5;
        } else {
            next.split_ratio = next.split_ratio.clamp(0.1, 0.9);
        }
        if next.last_space.is_empty() {
            next.last_space = "training".to_owned();
        }
        if next.last_book != "editorial" {
            next.last_book = "statements".to_owned();
        }
        next.language = normalize_language_pref(next.language.as_deref());
        next.library_group_by = normalize_library_group_by(next.library_group_by.as_deref());
        next.practice_group_by = normalize_practice_group_by(next.practice_group_by.as_deref());
        next.nav_order = normalize_space_list(next.nav_order.iter().map(String::as_str));
        next.nav_hidden = normalize_space_list(next.nav_hidden.iter().map(String::as_str));
        next.authoring_tab = normalize_authoring_tab(next.authoring_tab.as_deref());
        // Preserve fields mutated by dedicated Rust-side setters so debounced/stale
        // frontend `savePrefs` snapshots cannot silently reset them.
        next.cxx_override = self.app.cxx_override.clone();
        next.library_checker_mirror_url = self.app.library_checker_mirror_url.clone();
        next.library_checker_local_repo_path = self.app.library_checker_local_repo_path.clone();
        next.recent_workspaces = self.app.recent_workspaces.clone();
        self.app = next;
    }

    /// Updates the persisted C++ compiler path override (empty string clears it).
    pub(crate) fn set_cxx_override(&mut self, path: Option<&str>) {
        self.app.cxx_override = normalize_cxx_override(path);
    }

    /// Updates the persisted Library Checker mirror URL and local repo path.
    pub(crate) fn set_library_checker_config(
        &mut self,
        mirror_url: Option<&str>,
        local_repo_path: Option<&str>,
    ) {
        self.app.library_checker_mirror_url = normalize_cxx_override(mirror_url);
        self.app.library_checker_local_repo_path = normalize_cxx_override(local_repo_path);
    }

    /// Updates the persisted practice directory / skeleton configuration.
    pub(crate) fn set_practice_config(&mut self, config: xcpc_storage::PracticeConfig) {
        self.practice = config;
    }

    /// Records a visit to `key` at the current wall-clock time.
    pub(crate) fn record_visit(&mut self, key: &str) {
        self.record_visit_at(key, now_epoch_secs());
    }

    /// Records a visit to `key` at an explicit Unix timestamp (for deterministic tests).
    pub(crate) fn record_visit_at(&mut self, key: &str, now_secs: u64) {
        if key.is_empty() {
            return;
        }
        let decayed = self
            .frecency
            .get(key)
            .map(|r| decayed_frecency(*r, now_secs))
            .unwrap_or(0.0);
        self.frecency.insert(
            key.to_owned(),
            FrecencyRecord {
                score: decayed + 1.0,
                last_used_secs: now_secs,
            },
        );
        if self.frecency.len() > MAX_FRECENCY_ENTRIES {
            let mut ranked: Vec<(String, f64)> = self
                .frecency
                .iter()
                .map(|(k, r)| (k.clone(), decayed_frecency(*r, now_secs)))
                .collect();
            ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
            ranked.truncate(MAX_FRECENCY_ENTRIES);
            let keep: std::collections::HashSet<String> =
                ranked.into_iter().map(|(k, _)| k).collect();
            self.frecency.retain(|k, _| keep.contains(k));
        }
    }

    /// Computes the Frecency score boost for `key` at `now_secs`, using the same
    /// bounded logarithmic curve as `WorkspaceIndex`.
    pub(crate) fn frecency_boost(&self, key: &str, now_secs: u64) -> f64 {
        let Some(rec) = self.frecency.get(key) else {
            return 0.0;
        };
        let f = decayed_frecency(*rec, now_secs);
        12.0 * (1.0 + f).ln()
    }

    pub(crate) fn last_visited_secs(&self, key: &str) -> Option<f64> {
        self.frecency.get(key).map(|rec| rec.last_used_secs as f64)
    }
}

pub(crate) fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// How many recently read wiki pages the preferences keep.
const WIKI_RECENT_MAX: usize = 8;

/// Recently read wiki pages: trimmed, first occurrence kept, at most `WIKI_RECENT_MAX`.
fn normalize_wiki_recent<'a>(uids: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut recent: Vec<String> = Vec::new();
    for uid in uids.map(str::trim) {
        if recent.len() == WIKI_RECENT_MAX {
            break;
        }
        if !uid.is_empty() && !recent.iter().any(|r| r == uid) {
            recent.push(uid.to_owned());
        }
    }
    recent
}

fn decayed_frecency(rec: FrecencyRecord, now_secs: u64) -> f64 {
    let elapsed = now_secs.saturating_sub(rec.last_used_secs) as f64;
    rec.score * 0.5_f64.powf(elapsed / FRECENCY_HALF_LIFE_SECS)
}

/// Loads the persisted `cxxOverride` compiler path from `<data_dir>/prefs.json`, if set.
pub fn load_cxx_override(data_dir: Option<&Path>) -> Option<PathBuf> {
    StoredPrefs::load(data_dir)
        .app
        .cxx_override
        .map(|raw| raw.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn prefs_file(data_dir: &Path) -> PathBuf {
    data_dir.join("prefs.json")
}

/// Cold-start preview snapshot directory (`<dataDir>/snapshots`).
pub(crate) fn snapshots_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("snapshots")
}

fn read_legacy_last_workspace(data_dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(data_dir.join("last-workspace")).ok()?;
    let trimmed = text.trim_end_matches(['\r', '\n']);
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

fn normalize_language_pref(raw: Option<&str>) -> Option<String> {
    match raw.map(str::trim) {
        Some("system") => Some("system".to_owned()),
        Some("zh-CN") => Some("zh-CN".to_owned()),
        Some("en") => Some("en".to_owned()),
        _ => None,
    }
}

fn normalize_cxx_override(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn normalize_practice_group_by(raw: Option<&str>) -> Option<String> {
    match raw.map(str::trim) {
        Some(mode @ ("none" | "group" | "platform" | "contest" | "difficulty")) => {
            Some(mode.to_owned())
        }
        _ => None,
    }
}

fn normalize_library_group_by(raw: Option<&str>) -> Option<String> {
    match raw.map(str::trim) {
        Some("none") => Some("none".to_owned()),
        Some("group") => Some("group".to_owned()),
        Some("difficulty") => Some("difficulty".to_owned()),
        Some("platform") => Some("platform".to_owned()),
        Some("contest") => Some("contest".to_owned()),
        Some("package_status") => Some("package_status".to_owned()),
        _ => None,
    }
}

/// Keeps unique, non-empty space ids in their given order.
fn normalize_space_list<'a>(items: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in items {
        let id = raw.trim();
        if !id.is_empty() && !out.iter().any(|s| s == id) {
            out.push(id.to_owned());
        }
    }
    out
}

fn normalize_authoring_tab(raw: Option<&str>) -> Option<String> {
    match raw.map(str::trim) {
        Some("problems") => Some("problems".to_owned()),
        Some("contests") => Some("contests".to_owned()),
        _ => None,
    }
}

fn normalize_workspace_entry(path: &Path) -> String {
    let normalized = xcpc_storage::canonicalize_clean(path)
        .unwrap_or_else(|_| xcpc_storage::strip_verbatim_prefix(path));
    normalized.display().to_string()
}

fn dedup_recent(list: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(list.len().min(MAX_RECENT_WORKSPACES));
    for item in list {
        let cleaned = normalize_workspace_entry(Path::new(&item));
        if !cleaned.is_empty() && !out.contains(&cleaned) {
            out.push(cleaned);
            if out.len() >= MAX_RECENT_WORKSPACES {
                break;
            }
        }
    }
    out
}

fn parse_prefs_json(text: &str) -> Option<StoredPrefs> {
    let val: JsonValue = serde_json::from_str(text).ok()?;
    let obj = val.as_object()?;
    let mut app = AppPrefsJs::default();

    if let Some(arr) = obj.get("recentWorkspaces").and_then(JsonValue::as_array) {
        let list = arr
            .iter()
            .filter_map(JsonValue::as_str)
            .map(str::to_owned)
            .collect();
        app.recent_workspaces = dedup_recent(list);
    }
    if let Some(ratio) = obj.get("splitRatio").and_then(JsonValue::as_f64)
        && ratio.is_finite()
    {
        app.split_ratio = ratio.clamp(0.1, 0.9);
    }
    if let Some(space) = obj.get("lastSpace").and_then(JsonValue::as_str)
        && !space.is_empty()
    {
        app.last_space = space.to_owned();
    }
    app.last_target = obj
        .get("lastTarget")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    app.last_id = obj
        .get("lastId")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    app.last_label = obj
        .get("lastLabel")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(book) = obj.get("lastBook").and_then(JsonValue::as_str) {
        app.last_book = if book == "editorial" {
            "editorial".to_owned()
        } else {
            "statements".to_owned()
        };
    }
    if let Some(props_open) = obj.get("propsOpen").and_then(JsonValue::as_bool) {
        app.props_open = props_open;
    }
    app.language = normalize_language_pref(obj.get("language").and_then(JsonValue::as_str));
    app.cxx_override = normalize_cxx_override(obj.get("cxxOverride").and_then(JsonValue::as_str));
    if let Some(arr) = obj.get("collapsedSidebars").and_then(JsonValue::as_array) {
        let mut views: Vec<String> = arr
            .iter()
            .filter_map(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        views.sort();
        views.dedup();
        app.collapsed_sidebars = views;
    }
    if let Some(arr) = obj.get("wikiRecent").and_then(JsonValue::as_array) {
        app.wiki_recent = normalize_wiki_recent(arr.iter().filter_map(JsonValue::as_str));
    }
    app.library_group_by =
        normalize_library_group_by(obj.get("libraryGroupBy").and_then(JsonValue::as_str));
    app.practice_group_by =
        normalize_practice_group_by(obj.get("practiceGroupBy").and_then(JsonValue::as_str));
    if let Some(arr) = obj.get("navOrder").and_then(JsonValue::as_array) {
        app.nav_order = normalize_space_list(arr.iter().filter_map(JsonValue::as_str));
    }
    if let Some(arr) = obj.get("navHidden").and_then(JsonValue::as_array) {
        app.nav_hidden = normalize_space_list(arr.iter().filter_map(JsonValue::as_str));
    }
    app.authoring_tab =
        normalize_authoring_tab(obj.get("authoringTab").and_then(JsonValue::as_str));
    app.library_checker_mirror_url = normalize_cxx_override(
        obj.get("libraryCheckerMirrorUrl")
            .and_then(JsonValue::as_str),
    );
    app.library_checker_local_repo_path = normalize_cxx_override(
        obj.get("libraryCheckerLocalRepoPath")
            .and_then(JsonValue::as_str),
    );
    if let Some(ai_enabled) = obj.get("aiEnabled").and_then(JsonValue::as_bool) {
        app.ai_enabled = ai_enabled;
    }
    app.ai_mode = match obj.get("aiMode").and_then(JsonValue::as_str).map(str::trim) {
        Some("ask") => Some("ask".to_owned()),
        Some("agent") => Some("agent".to_owned()),
        _ => None,
    };
    app.ai_panel_width = obj
        .get("aiPanelWidth")
        .and_then(JsonValue::as_f64)
        .filter(|w| w.is_finite())
        .map(|w| w.clamp(320.0, 560.0));

    let mut frecency = HashMap::new();
    if let Some(frec_obj) = obj.get("frecency").and_then(JsonValue::as_object) {
        for (k, entry) in frec_obj {
            let Some(score) = entry.get("score").and_then(JsonValue::as_f64) else {
                continue;
            };
            let Some(last_used_secs) = entry.get("lastUsedSecs").and_then(JsonValue::as_u64) else {
                continue;
            };
            if score.is_finite() && score > 0.0 {
                frecency.insert(
                    k.clone(),
                    FrecencyRecord {
                        score,
                        last_used_secs,
                    },
                );
            }
        }
    }

    let window_state = obj.get("windowState").filter(|v| !v.is_null()).cloned();
    let workspace_closed = obj
        .get("workspaceClosed")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let practice = obj
        .get("practice")
        .and_then(|v| serde_json::from_value::<xcpc_storage::PracticeConfig>(v.clone()).ok())
        .unwrap_or_default();

    Some(StoredPrefs {
        app,
        frecency,
        window_state,
        workspace_closed,
        practice,
    })
}

fn empty_json_object() -> JsonValue {
    JsonValue::Object(serde_json::Map::new())
}

fn serialize_prefs_json(prefs: &StoredPrefs) -> String {
    let mut root = empty_json_object();
    root["recentWorkspaces"] = JsonValue::Array(
        prefs
            .app
            .recent_workspaces
            .iter()
            .cloned()
            .map(JsonValue::String)
            .collect(),
    );
    if prefs.workspace_closed {
        root["workspaceClosed"] = JsonValue::Bool(true);
    }
    root["splitRatio"] = JsonValue::from(prefs.app.split_ratio);
    root["lastSpace"] = JsonValue::from(prefs.app.last_space.as_str());
    if let Some(ref target) = prefs.app.last_target {
        root["lastTarget"] = JsonValue::from(target.as_str());
    }
    if let Some(ref id) = prefs.app.last_id {
        root["lastId"] = JsonValue::from(id.as_str());
    }
    if let Some(ref label) = prefs.app.last_label {
        root["lastLabel"] = JsonValue::from(label.as_str());
    }
    root["lastBook"] = JsonValue::from(prefs.app.last_book.as_str());
    root["propsOpen"] = JsonValue::from(prefs.app.props_open);
    if let Some(ref lang) = prefs.app.language {
        root["language"] = JsonValue::from(lang.as_str());
    }
    if let Some(ref cxx) = prefs.app.cxx_override {
        root["cxxOverride"] = JsonValue::from(cxx.as_str());
    }
    if !prefs.app.collapsed_sidebars.is_empty() {
        root["collapsedSidebars"] = JsonValue::Array(
            prefs
                .app
                .collapsed_sidebars
                .iter()
                .cloned()
                .map(JsonValue::from)
                .collect(),
        );
    }
    let recent = normalize_wiki_recent(prefs.app.wiki_recent.iter().map(String::as_str));
    if !recent.is_empty() {
        root["wikiRecent"] = JsonValue::Array(recent.into_iter().map(JsonValue::from).collect());
    }
    if let Some(ref group_by) = prefs.app.library_group_by {
        root["libraryGroupBy"] = JsonValue::from(group_by.as_str());
    }
    if let Some(ref group_by) = prefs.app.practice_group_by {
        root["practiceGroupBy"] = JsonValue::from(group_by.as_str());
    }
    if !prefs.app.nav_order.is_empty() {
        root["navOrder"] = JsonValue::Array(
            prefs
                .app
                .nav_order
                .iter()
                .cloned()
                .map(JsonValue::from)
                .collect(),
        );
    }
    if !prefs.app.nav_hidden.is_empty() {
        root["navHidden"] = JsonValue::Array(
            prefs
                .app
                .nav_hidden
                .iter()
                .cloned()
                .map(JsonValue::from)
                .collect(),
        );
    }
    if let Some(ref tab) = prefs.app.authoring_tab {
        root["authoringTab"] = JsonValue::from(tab.as_str());
    }
    if let Some(ref mirror) = prefs.app.library_checker_mirror_url {
        root["libraryCheckerMirrorUrl"] = JsonValue::from(mirror.as_str());
    }
    if let Some(ref repo) = prefs.app.library_checker_local_repo_path {
        root["libraryCheckerLocalRepoPath"] = JsonValue::from(repo.as_str());
    }
    root["aiEnabled"] = JsonValue::from(prefs.app.ai_enabled);
    if let Some(ref mode) = prefs.app.ai_mode {
        root["aiMode"] = JsonValue::from(mode.as_str());
    }
    if let Some(width) = prefs.app.ai_panel_width
        && width.is_finite()
    {
        root["aiPanelWidth"] = JsonValue::from(width.clamp(320.0, 560.0));
    }
    if let Some(ref window_state) = prefs.window_state {
        root["windowState"] = window_state.clone();
    }
    if prefs.practice != xcpc_storage::PracticeConfig::default()
        && let Ok(practice_val) = serde_json::to_value(&prefs.practice)
    {
        root["practice"] = practice_val;
    }

    let mut frec = empty_json_object();
    let mut keys: Vec<&String> = prefs.frecency.keys().collect();
    keys.sort();
    for k in keys {
        let rec = prefs.frecency[k];
        let mut entry = empty_json_object();
        entry["score"] = JsonValue::from(rec.score);
        entry["lastUsedSecs"] = JsonValue::from(rec.last_used_secs);
        frec[k.as_str()] = entry;
    }
    root["frecency"] = frec;

    format!(
        "{}\n",
        serde_json::to_string_pretty(&root).unwrap_or_default()
    )
}

/// Loads the persisted [`xcpc_storage::PracticeConfig`] from `<data_dir>/prefs.json`,
/// returning defaults when absent or unreadable.
pub fn load_practice_config(data_dir: Option<&Path>) -> xcpc_storage::PracticeConfig {
    let mut config = StoredPrefs::load(data_dir).practice;
    crate::practice_bench::apply_template_file(&mut config, data_dir);
    config
}

/// Atomically persists `config` into `<data_dir>/prefs.json` without disturbing other
/// preference fields.
pub fn save_practice_config(data_dir: Option<&Path>, config: xcpc_storage::PracticeConfig) {
    let mut stored = StoredPrefs::load(data_dir);
    stored.set_practice_config(config);
    stored.persist(data_dir);
}

/// Generates a ready-to-paste MCP client JSON configuration snippet pointing at `root`.
pub fn mcp_config_snippet(root: Option<&Path>, command: &str, read_only: bool) -> String {
    let mut server = empty_json_object();
    server["command"] = JsonValue::from(command);
    let mut args = match root {
        Some(dir) => vec![
            JsonValue::from("-w"),
            JsonValue::from(dir.display().to_string()),
            JsonValue::from("mcp"),
        ],
        None => vec![JsonValue::from("mcp")],
    };
    if read_only {
        args.push(JsonValue::from("--read-only"));
    }
    server["args"] = JsonValue::Array(args);

    let mut servers = empty_json_object();
    servers["xcpc"] = server;

    let mut root_obj = empty_json_object();
    root_obj["mcpServers"] = servers;
    serde_json::to_string_pretty(&root_obj).unwrap_or_default()
}

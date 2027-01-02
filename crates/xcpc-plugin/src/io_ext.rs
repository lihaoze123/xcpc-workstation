use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use serde::{Deserialize, Serialize};
use xcpc_domain::{ContestMeta, MAX_CONTEST_PROBLEMS, ProblemMeta, ProblemSource, check_id};
use xcpc_storage::{ImportEntityKind, StagedImportEntity, Workspace, write_atomic_ensuring_parent};

use crate::credentials::MemoryCredentialStore;
use crate::error::{PluginError, Result};
use crate::http::UreqHttpClient;
use crate::kv::KvStore;
use crate::manager::PluginManager;
use crate::manifest::{ExporterSpec, ImporterSpec, PluginCapability};
use crate::runtime::{HostContext, PluginRuntime, SandboxLimits};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredImporter {
    pub plugin_id: String,
    pub plugin_name: String,
    pub importer: ImporterSpec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredExporter {
    pub plugin_id: String,
    pub plugin_name: String,
    pub exporter: ExporterSpec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportFileInput {
    pub name: String,
    #[serde(default)]
    pub content_base64: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftSample {
    pub input: String,
    pub output: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProblemDraft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
    pub statement_md: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editorial_md: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_limit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_limit: Option<String>,
    #[serde(default)]
    pub samples: Vec<DraftSample>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ProblemSource>,
    /// Map of relative path under `assets/` -> base64-encoded file bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContestDraft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub problems: Vec<ProblemDraft>,
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportDraft {
    Problem(ProblemDraft),
    Contest(ContestDraft),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportAppliedReport {
    pub kind: String,
    #[serde(default)]
    pub created_ids: Vec<String>,
    #[serde(default)]
    pub skipped_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportContext {
    /// `"problem"` or `"contest"`.
    pub kind: String,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub metadata: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statement_md: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editorial_md: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub samples: Option<Vec<DraftSample>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_base64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ExportContext>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportFileEntry {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_base64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportOutput {
    #[serde(default)]
    pub files: Vec<ExportFileEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

impl PluginManager {
    /// Lists all importers declared by enabled plugins with the `importer` capability.
    pub fn list_importers(&self) -> Vec<RegisteredImporter> {
        let Ok(plugins) = self.list_plugins() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for p in plugins {
            if !p.enabled
                || p.pending_trust
                || !p.manifest.has_capability(PluginCapability::Importer)
            {
                continue;
            }
            for importer in p.manifest.importers {
                out.push(RegisteredImporter {
                    plugin_id: p.manifest.id.clone(),
                    plugin_name: p.manifest.name.clone(),
                    importer,
                });
            }
        }
        out
    }

    /// Lists all exporters declared by enabled plugins with the `exporter` capability.
    pub fn list_exporters(&self) -> Vec<RegisteredExporter> {
        let Ok(plugins) = self.list_plugins() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for p in plugins {
            if !p.enabled
                || p.pending_trust
                || !p.manifest.has_capability(PluginCapability::Exporter)
            {
                continue;
            }
            for exporter in p.manifest.exporters {
                out.push(RegisteredExporter {
                    plugin_id: p.manifest.id.clone(),
                    plugin_name: p.manifest.name.clone(),
                    exporter,
                });
            }
        }
        out
    }

    /// Runs a plugin importer's `importPackage(files, importerId)` in the QuickJS sandbox.
    pub fn run_importer(
        &self,
        plugin_id: &str,
        importer_id: &str,
        files: &[ImportFileInput],
    ) -> Result<ImportDraft> {
        let loaded = self.load_plugin(plugin_id)?;
        if !loaded.info.enabled {
            return Err(PluginError::Disabled(plugin_id.to_string()));
        }
        if !loaded
            .info
            .manifest
            .has_capability(PluginCapability::Importer)
        {
            return Err(PluginError::PermissionDenied {
                plugin_id: plugin_id.to_string(),
                permission: "importer".to_string(),
            });
        }

        let kv = self
            .kv_store(plugin_id)
            .unwrap_or_else(|_| KvStore::in_memory());
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client: Arc::new(UreqHttpClient::new()),
            credentials: Arc::new(MemoryCredentialStore::new()),
            kv: Arc::new(kv),
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits::default(),
        };

        let args = [serde_json::to_value(files)?, serde_json::json!(importer_id)];
        match PluginRuntime::call_function(&loaded.entry_source, "importPackage", &args, &host_ctx)
        {
            Ok(call) => {
                let draft: ImportDraft = serde_json::from_value(call.value)?;
                let _ = self.clear_error(plugin_id);
                Ok(draft)
            }
            Err(err) => {
                let _ = self.record_error(plugin_id, err.to_string());
                Err(err)
            }
        }
    }

    /// Runs a plugin exporter's `exportPackage(ctx, exporterId)` in the QuickJS sandbox.
    pub fn run_exporter(
        &self,
        plugin_id: &str,
        exporter_id: &str,
        ctx: &ExportContext,
    ) -> Result<ExportOutput> {
        let loaded = self.load_plugin(plugin_id)?;
        if !loaded.info.enabled {
            return Err(PluginError::Disabled(plugin_id.to_string()));
        }
        if !loaded
            .info
            .manifest
            .has_capability(PluginCapability::Exporter)
        {
            return Err(PluginError::PermissionDenied {
                plugin_id: plugin_id.to_string(),
                permission: "exporter".to_string(),
            });
        }

        let kv = self
            .kv_store(plugin_id)
            .unwrap_or_else(|_| KvStore::in_memory());
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client: Arc::new(UreqHttpClient::new()),
            credentials: Arc::new(MemoryCredentialStore::new()),
            kv: Arc::new(kv),
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits::default(),
        };

        let args = [serde_json::to_value(ctx)?, serde_json::json!(exporter_id)];
        match PluginRuntime::call_function(&loaded.entry_source, "exportPackage", &args, &host_ctx)
        {
            Ok(call) => {
                let output: ExportOutput = serde_json::from_value(call.value)?;
                let _ = self.clear_error(plugin_id);
                Ok(output)
            }
            Err(err) => {
                let _ = self.record_error(plugin_id, err.to_string());
                Err(err)
            }
        }
    }
}

/// Applies an `ImportDraft` returned by an importer plugin into `workspace`, enforcing:
/// - Read-only workspace rejection;
/// - Slug validation & deduplication;
/// - Strict asset relative path traversal checks (rejecting `..`, absolute paths, backslashes, illegal chars);
/// - Atomic writes through `Workspace`.
pub fn apply_import_draft(
    workspace: &Workspace,
    draft: &ImportDraft,
) -> Result<ImportAppliedReport> {
    if workspace.is_read_only() {
        return Err(PluginError::PermissionDenied {
            plugin_id: "importer".to_string(),
            permission: "workspace_write (workspace is read-only)".to_string(),
        });
    }

    match draft {
        ImportDraft::Problem(problem) => {
            let decoded_assets = validate_and_decode_problem_draft(problem)?;
            let mut existing_problems: HashSet<String> = workspace
                .list_problems()
                .map_err(map_storage_err)?
                .into_iter()
                .collect();
            let mut batch_sources: HashMap<(String, String), String> = HashMap::new();
            let mut created_ids = Vec::new();
            let mut skipped_ids = Vec::new();

            if let Some((slug, entity)) = stage_single_problem(
                workspace,
                problem,
                decoded_assets,
                &mut existing_problems,
                &mut batch_sources,
            )? {
                workspace
                    .commit_staged_import(&[entity])
                    .map_err(map_storage_err)?;
                workspace
                    .ensure_default_statement_template()
                    .map_err(map_storage_err)?;
                created_ids.push(slug);
            } else if let Some(ref src) = problem.source
                && let Some(existing_id) = workspace
                    .find_problem_by_source(&src.platform, &src.id)
                    .map_err(map_storage_err)?
            {
                skipped_ids.push(existing_id);
            }

            Ok(ImportAppliedReport {
                kind: "problem".to_string(),
                created_ids,
                skipped_ids,
            })
        }
        ImportDraft::Contest(contest) => {
            if let Some(ref cid) = contest.id {
                validate_explicit_slug(cid)?;
            }
            let mut decoded_problems = Vec::with_capacity(contest.problems.len());
            for problem in &contest.problems {
                decoded_problems.push((problem, validate_and_decode_problem_draft(problem)?));
            }

            let mut existing_problems: HashSet<String> = workspace
                .list_problems()
                .map_err(map_storage_err)?
                .into_iter()
                .collect();
            let existing_contests: HashSet<String> = workspace
                .list_contests()
                .map_err(map_storage_err)?
                .into_iter()
                .collect();
            let mut batch_sources: HashMap<(String, String), String> = HashMap::new();

            let mut created_ids = Vec::new();
            let mut skipped_ids = Vec::new();
            let mut problem_ids = Vec::with_capacity(contest.problems.len());
            let mut entities = Vec::with_capacity(contest.problems.len() + 1);

            for (problem, decoded_assets) in decoded_problems {
                if let Some((slug, entity)) = stage_single_problem(
                    workspace,
                    problem,
                    decoded_assets,
                    &mut existing_problems,
                    &mut batch_sources,
                )? {
                    created_ids.push(slug.clone());
                    if !problem_ids.contains(&slug) {
                        problem_ids.push(slug);
                    }
                    entities.push(entity);
                } else if let Some(ref src) = problem.source {
                    let key = (src.platform.clone(), src.id.clone());
                    let existing_id = if let Some(id) = batch_sources.get(&key).cloned() {
                        id
                    } else if let Some(id) = workspace
                        .find_problem_by_source(&src.platform, &src.id)
                        .map_err(map_storage_err)?
                    {
                        id
                    } else {
                        continue;
                    };
                    skipped_ids.push(existing_id.clone());
                    if !problem_ids.contains(&existing_id) {
                        problem_ids.push(existing_id);
                    }
                }
            }

            if problem_ids.len() > MAX_CONTEST_PROBLEMS {
                return Err(PluginError::InvalidPackage(format!(
                    "contest has {} problems, exceeding maximum of {MAX_CONTEST_PROBLEMS}",
                    problem_ids.len()
                )));
            }

            let base_slug = contest
                .id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| slugify(&contest.title, "imported-contest"));
            let contest_id = allocate_unique_slug(&existing_contests, &base_slug, "contest")?;

            let contest_toml = render_contest_toml(&contest_id, contest, &problem_ids)?;
            entities.push(StagedImportEntity {
                kind: ImportEntityKind::Contest,
                id: contest_id.clone(),
                files: BTreeMap::from([("contest.toml".to_owned(), contest_toml.into_bytes())]),
            });

            workspace
                .commit_staged_import(&entities)
                .map_err(map_storage_err)?;
            workspace
                .ensure_default_statement_template()
                .map_err(map_storage_err)?;
            created_ids.push(contest_id);

            Ok(ImportAppliedReport {
                kind: "contest".to_string(),
                created_ids,
                skipped_ids,
            })
        }
    }
}

/// Safely writes an `ExportOutput` produced by an exporter plugin to `out_dir`, enforcing:
/// - Every file path is a safe relative path (rejects `..`, absolute paths, backslashes, null bytes);
/// - Read-only workspace protection when `out_dir` is inside `workspace.root()`;
/// - Symlink escape checks and atomic file writes.
pub fn write_export_output(
    workspace: &Workspace,
    output: &ExportOutput,
    out_dir: &Path,
) -> Result<Vec<PathBuf>> {
    // 1. Validate all output paths before touching the filesystem.
    for entry in &output.files {
        validate_safe_rel_path(&entry.path)?;
    }

    // 2. Enforce read-only guard if out_dir targets inside the workspace.
    if workspace.is_read_only() && path_is_within_or_resolves_into(out_dir, workspace.root()) {
        return Err(PluginError::PermissionDenied {
            plugin_id: "exporter".to_string(),
            permission: "workspace_write (workspace is read-only)".to_string(),
        });
    }

    // 3. Create and canonicalize out_dir.
    std::fs::create_dir_all(out_dir)?;
    let canonical_out = std::fs::canonicalize(out_dir)?;
    if workspace.is_read_only() && canonical_out.starts_with(workspace.root()) {
        return Err(PluginError::PermissionDenied {
            plugin_id: "exporter".to_string(),
            permission: "workspace_write (workspace is read-only)".to_string(),
        });
    }

    // 4. Write all files atomically after verifying each resolved destination stays under canonical_out.
    let mut written = Vec::with_capacity(output.files.len());
    for entry in &output.files {
        let target = canonical_out.join(&entry.path);
        if !target.starts_with(&canonical_out) {
            return Err(PluginError::ZipSlip(entry.path.clone()));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
            let canonical_parent = std::fs::canonicalize(parent)?;
            if !canonical_parent.starts_with(&canonical_out) {
                return Err(PluginError::ZipSlip(entry.path.clone()));
            }
        }
        let bytes = if let Some(ref b64) = entry.content_base64 {
            base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .map_err(|e| {
                    PluginError::InvalidPackage(format!(
                        "invalid base64 in export file '{}': {e}",
                        entry.path
                    ))
                })?
        } else if let Some(ref text) = entry.text {
            text.as_bytes().to_vec()
        } else {
            Vec::new()
        };
        write_atomic_ensuring_parent(&target, &bytes)?;
        written.push(target);
    }

    Ok(written)
}

fn validate_and_decode_problem_draft(draft: &ProblemDraft) -> Result<BTreeMap<String, Vec<u8>>> {
    if let Some(ref id) = draft.id {
        validate_explicit_slug(id)?;
    }
    let mut decoded_assets = BTreeMap::new();
    if let Some(ref assets) = draft.assets {
        for (rel_path, b64) in assets {
            validate_safe_rel_path(rel_path)?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .map_err(|e| {
                    PluginError::InvalidPackage(format!(
                        "invalid base64 for asset '{rel_path}': {e}"
                    ))
                })?;
            decoded_assets.insert(rel_path.clone(), bytes);
        }
    }
    Ok(decoded_assets)
}

fn validate_explicit_slug(id: &str) -> Result<()> {
    let trimmed = id.trim();
    if trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\') {
        return Err(PluginError::ZipSlip(trimmed.to_string()));
    }
    check_id(trimmed)
        .map_err(|e| PluginError::InvalidPackage(format!("invalid slug '{trimmed}': {e}")))
}

fn validate_safe_rel_path(rel: &str) -> Result<()> {
    if rel.trim().is_empty()
        || rel.contains('\\')
        || rel.starts_with('/')
        || rel.contains('\0')
        || rel.chars().any(|c| c.is_control())
    {
        return Err(PluginError::ZipSlip(rel.to_string()));
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(PluginError::ZipSlip(rel.to_string()));
    }
    let mut has_normal = false;
    for comp in path.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty()
                    || s == "."
                    || s == ".."
                    || s.contains(':')
                    || s.contains('*')
                    || s.contains('?')
                    || s.contains('<')
                    || s.contains('>')
                    || s.contains('|')
                    || s.contains('"')
                {
                    return Err(PluginError::ZipSlip(rel.to_string()));
                }
                has_normal = true;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PluginError::ZipSlip(rel.to_string()));
            }
        }
    }
    if !has_normal {
        return Err(PluginError::ZipSlip(rel.to_string()));
    }
    Ok(())
}

fn stage_single_problem(
    workspace: &Workspace,
    draft: &ProblemDraft,
    decoded_assets: BTreeMap<String, Vec<u8>>,
    used_slugs: &mut HashSet<String>,
    batch_sources: &mut HashMap<(String, String), String>,
) -> Result<Option<(String, StagedImportEntity)>> {
    // Source-based deduplication (workspace + current batch)
    if let Some(ref src) = draft.source {
        let key = (src.platform.clone(), src.id.clone());
        if batch_sources.contains_key(&key) {
            return Ok(None);
        }
        if workspace
            .find_problem_by_source(&src.platform, &src.id)
            .map_err(map_storage_err)?
            .is_some()
        {
            return Ok(None);
        }
    }

    let base_slug = draft
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| slugify(&draft.title, "imported-problem"));
    let slug = allocate_unique_slug(used_slugs, &base_slug, "problem")?;
    used_slugs.insert(slug.clone());

    if let Some(ref src) = draft.source {
        batch_sources.insert((src.platform.clone(), src.id.clone()), slug.clone());
    }

    let problem_toml = render_problem_toml(&slug, draft)?;
    let mut files = BTreeMap::new();
    files.insert("problem.toml".to_owned(), problem_toml.into_bytes());
    files.insert(
        "statement.md".to_owned(),
        draft.statement_md.as_bytes().to_vec(),
    );

    if let Some(ref editorial) = draft.editorial_md {
        files.insert("editorial.md".to_owned(), editorial.as_bytes().to_vec());
    }

    for (idx, sample) in draft.samples.iter().enumerate() {
        let num = format!("{:02}", idx + 1);
        files.insert(
            format!("samples/{num}.in"),
            sample.input.as_bytes().to_vec(),
        );
        files.insert(
            format!("samples/{num}.ans"),
            sample.output.as_bytes().to_vec(),
        );
    }

    for (rel_path, bytes) in decoded_assets {
        files.insert(format!("assets/{rel_path}"), bytes);
    }

    Ok(Some((
        slug.clone(),
        StagedImportEntity {
            kind: ImportEntityKind::Problem,
            id: slug,
            files,
        },
    )))
}

fn render_problem_toml(slug: &str, draft: &ProblemDraft) -> Result<String> {
    let title = if draft.title.trim().is_empty() {
        slug.to_string()
    } else {
        draft.title.trim().to_string()
    };

    let mut table = toml::map::Map::new();
    table.insert("title".to_owned(), toml::Value::String(title));

    if let Some(ref tags) = draft.tags {
        let mut seen = HashSet::new();
        let clean_tags: Vec<toml::Value> = tags
            .iter()
            .map(|t| t.trim())
            .filter(|t| !t.is_empty() && seen.insert(*t))
            .map(|t| toml::Value::String(t.to_owned()))
            .collect();
        if !clean_tags.is_empty() {
            table.insert("tags".to_owned(), toml::Value::Array(clean_tags));
        }
    }

    let time = draft
        .time_limit
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("1s")
        .to_owned();
    let memory = draft
        .memory_limit
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("256MB")
        .to_owned();
    let mut limits = toml::map::Map::new();
    limits.insert("time".to_owned(), toml::Value::String(time));
    limits.insert("memory".to_owned(), toml::Value::String(memory));
    table.insert("limits".to_owned(), toml::Value::Table(limits));

    if let Some(ref src) = draft.source {
        let src_val = toml::Value::try_from(src)
            .map_err(|e| PluginError::InvalidPackage(format!("invalid source metadata: {e}")))?;
        table.insert("source".to_owned(), toml::Value::Array(vec![src_val]));
    }

    let rendered = toml::to_string_pretty(&toml::Value::Table(table)).map_err(|e| {
        PluginError::InvalidPackage(format!("failed to serialize problem.toml: {e}"))
    })?;
    let _: ProblemMeta = toml::from_str(&rendered)
        .map_err(|e| PluginError::InvalidPackage(format!("invalid generated problem.toml: {e}")))?;
    Ok(rendered)
}

fn render_contest_toml(
    contest_id: &str,
    draft: &ContestDraft,
    problem_ids: &[String],
) -> Result<String> {
    let title = if draft.title.trim().is_empty() {
        contest_id.to_string()
    } else {
        draft.title.trim().to_string()
    };

    let mut table = toml::map::Map::new();
    table.insert("name".to_owned(), toml::Value::String(title));
    table.insert(
        "language".to_owned(),
        toml::Value::String("chinese".to_owned()),
    );
    if let Some(subtitle) = draft
        .subtitle
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        table.insert(
            "location".to_owned(),
            toml::Value::String(subtitle.to_owned()),
        );
    }

    let mut problems = Vec::with_capacity(problem_ids.len());
    for (idx, pid) in problem_ids.iter().enumerate() {
        let label = ((b'A' + idx as u8) as char).to_string();
        let mut entry = toml::map::Map::new();
        entry.insert("label".to_owned(), toml::Value::String(label));
        entry.insert("id".to_owned(), toml::Value::String(pid.clone()));
        problems.push(toml::Value::Table(entry));
    }
    if !problems.is_empty() {
        table.insert("problem".to_owned(), toml::Value::Array(problems));
    }

    let rendered = toml::to_string_pretty(&toml::Value::Table(table)).map_err(|e| {
        PluginError::InvalidPackage(format!("failed to serialize contest.toml: {e}"))
    })?;
    let _: ContestMeta = toml::from_str(&rendered)
        .map_err(|e| PluginError::InvalidPackage(format!("invalid generated contest.toml: {e}")))?;
    Ok(rendered)
}

fn allocate_unique_slug(existing: &HashSet<String>, base: &str, kind: &str) -> Result<String> {
    if !existing.contains(base) {
        return Ok(base.to_string());
    }
    for n in 2..=9999u32 {
        let suffix = format!("-{n}");
        let max_prefix = 64usize.saturating_sub(suffix.len());
        let prefix: String = base.chars().take(max_prefix).collect();
        let candidate = format!("{prefix}{suffix}");
        if !existing.contains(&candidate) {
            return Ok(candidate);
        }
    }
    Err(PluginError::InvalidPackage(format!(
        "unable to allocate unique {kind} slug for '{base}'"
    )))
}

fn slugify(title: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in title.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            prev_dash = false;
        } else if !out.is_empty() && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() || check_id(&trimmed).is_err() {
        fallback.to_string()
    } else {
        trimmed
    }
}

fn path_is_within_or_resolves_into(candidate: &Path, root: &Path) -> bool {
    if candidate.starts_with(root) {
        return true;
    }
    // Walk up to the nearest existing ancestor and canonicalize it to detect symlink or relative matches.
    let mut cur = Some(candidate);
    while let Some(p) = cur {
        if let Ok(canon) = std::fs::canonicalize(p) {
            return canon.starts_with(root);
        }
        cur = p.parent();
    }
    false
}

fn map_storage_err(err: xcpc_storage::Error) -> PluginError {
    match err {
        xcpc_storage::Error::PathEscape(p) => PluginError::ZipSlip(p),
        xcpc_storage::Error::ReadOnly => PluginError::PermissionDenied {
            plugin_id: "importer".to_string(),
            permission: "workspace_write (workspace is read-only)".to_string(),
        },
        other => PluginError::InvalidPackage(other.to_string()),
    }
}

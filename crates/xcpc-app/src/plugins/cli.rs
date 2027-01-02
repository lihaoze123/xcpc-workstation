use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use xcpc_domain::{Language, Problem, ProblemMeta};
use xcpc_plugin::{DraftSample, ExportContext, PluginCapability, PluginManager, UreqHttpClient};
use xcpc_storage::Workspace;

/// Policy for attaching PDF data to an [`ExportContext`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportPdfSource {
    /// Do not include PDF bytes.
    None,
    /// Attach pre-compiled base64-encoded PDF bytes (e.g. live-compiled by CLI `--with-pdf`).
    Provided(String),
    /// Look up a cached PDF if present (desktop exporter path):
    /// `<workspace>/contests/<id>/snapshot/<id>.pdf` for frozen contests,
    /// or `<workspace>/build/<id>.pdf` otherwise.
    CachedBuildFile,
}

fn resolve_export_pdf_base64(cached_path: &Path, pdf: ExportPdfSource) -> Option<String> {
    match pdf {
        ExportPdfSource::None => None,
        ExportPdfSource::Provided(b64) => Some(b64),
        ExportPdfSource::CachedBuildFile => std::fs::read(cached_path)
            .ok()
            .map(|b| base64::engine::general_purpose::STANDARD.encode(b)),
    }
}

fn problem_to_export_context(
    problem: Problem,
    effective_meta: ProblemMeta,
    language: Language,
    pdf_base64: Option<String>,
) -> ExportContext {
    let metadata = serde_json::to_value(&effective_meta).unwrap_or_else(|_| serde_json::json!({}));
    let statement_md = problem.statement(language).map(|s| s.file.text.clone());
    let editorial_md = problem.editorial.map(|e| e.text);
    let samples = problem
        .samples
        .into_iter()
        .map(|s| DraftSample {
            input: s.input,
            output: s.output,
        })
        .collect();
    ExportContext {
        kind: "problem".to_owned(),
        id: problem.id,
        title: effective_meta.title,
        metadata,
        statement_md,
        editorial_md,
        samples: Some(samples),
        pdf_base64,
        problems: None,
    }
}

/// Builds an [`ExportContext`] for a single workspace problem.
pub fn build_problem_export_context(
    ws: &Workspace,
    id: &str,
    pdf: ExportPdfSource,
) -> Result<ExportContext, xcpc_storage::Error> {
    let problem = ws.load_problem(id)?;
    let lang = problem.default_language();
    let effective_meta = problem.meta.clone();
    let pdf_path = ws.root().join("build").join(format!("{id}.pdf"));
    let pdf_base64 = resolve_export_pdf_base64(&pdf_path, pdf);
    Ok(problem_to_export_context(
        problem,
        effective_meta,
        lang,
        pdf_base64,
    ))
}

/// Builds an [`ExportContext`] for a workspace contest, propagating any missing child problem error.
pub fn build_contest_export_context(
    ws: &Workspace,
    id: &str,
    pdf: ExportPdfSource,
) -> Result<ExportContext, xcpc_storage::Error> {
    let contest = ws.load_contest(id)?;
    let metadata = serde_json::to_value(&contest.meta).unwrap_or_else(|_| serde_json::json!({}));
    let contest_problems = ws.contest_problems(&contest)?;
    let mut problems = Vec::with_capacity(contest_problems.len());
    for (item, problem) in contest_problems {
        let effective_meta = item.apply(&problem.meta);
        problems.push(problem_to_export_context(
            problem,
            effective_meta,
            contest.meta.language,
            None,
        ));
    }
    let pdf_path = if contest.meta.frozen {
        ws.root()
            .join(&contest.dir)
            .join("snapshot")
            .join(format!("{}.pdf", contest.id))
    } else {
        ws.root().join("build").join(format!("{}.pdf", contest.id))
    };
    let pdf_base64 = resolve_export_pdf_base64(&pdf_path, pdf);
    Ok(ExportContext {
        kind: "contest".to_owned(),
        id: contest.id,
        title: contest.meta.name,
        metadata,
        statement_md: None,
        editorial_md: None,
        samples: None,
        pdf_base64,
        problems: Some(problems),
    })
}

/// Builds an [`ExportContext`] for either `"problem"` or `"contest"`.
pub fn build_export_context(
    ws: &Workspace,
    kind: &str,
    id: &str,
    pdf: ExportPdfSource,
) -> Result<ExportContext, xcpc_storage::Error> {
    if kind.eq_ignore_ascii_case("contest") {
        build_contest_export_context(ws, id, pdf)
    } else {
        build_problem_export_context(ws, id, pdf)
    }
}

// ---- Headless Plugin Management Helpers (shared by CLI and app layer) ------------------

/// Classified install target for `xcpc plugin install <target>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginInstallTarget {
    Directory(PathBuf),
    ZipFile(PathBuf),
    RepoPluginId(String),
}

/// Classifies a plugin install target string into a local directory, zip archive, or repo plugin ID.
pub fn classify_plugin_install_target(target: &str) -> xcpc_plugin::Result<PluginInstallTarget> {
    let candidate = Path::new(target);
    if candidate.exists() {
        if candidate.is_dir() {
            Ok(PluginInstallTarget::Directory(candidate.to_path_buf()))
        } else if candidate.is_file() {
            Ok(PluginInstallTarget::ZipFile(candidate.to_path_buf()))
        } else {
            Err(xcpc_plugin::PluginError::InvalidPackage(format!(
                "plugin path is not a directory or file: {target}"
            )))
        }
    } else if target.contains('/')
        || target.contains('\\')
        || target.starts_with('.')
        || target.ends_with(".zip")
    {
        Err(xcpc_plugin::PluginError::InvalidPackage(format!(
            "plugin path does not exist: {target}"
        )))
    } else {
        Ok(PluginInstallTarget::RepoPluginId(target.to_owned()))
    }
}

pub fn list_plugins(data_dir: &Path) -> xcpc_plugin::Result<Vec<xcpc_plugin::InstalledPlugin>> {
    PluginManager::new(data_dir).list_plugins()
}

/// Serializable metadata summary for one discovered `oj_source` plugin.
#[derive(Debug, Clone, serde::Serialize)]
pub struct OjPlatformMetadata {
    pub plugin_id: String,
    pub name: String,
    pub enabled: bool,
    pub pending_trust: bool,
    pub difficulty: Option<xcpc_plugin::DifficultySpec>,
    pub rating: Option<xcpc_plugin::RatingSpec>,
    pub oj: Option<xcpc_plugin::OjMetaSpec>,
}

/// Lists discovered `oj_source` plugins along with their declared difficulty, rating, and OJ metadata.
pub fn list_oj_platforms_metadata(
    data_dir: &Path,
) -> Result<Vec<OjPlatformMetadata>, (String, String)> {
    let plugins = PluginManager::new(data_dir)
        .list_plugins()
        .map_err(|e| (e.code().to_owned(), e.to_string()))?;
    Ok(plugins
        .into_iter()
        .filter(|p| p.manifest.has_capability(PluginCapability::OjSource))
        .map(|p| {
            let meta = p.manifest.oj_metadata();
            OjPlatformMetadata {
                plugin_id: meta.plugin_id,
                name: meta.name,
                enabled: p.enabled,
                pending_trust: p.pending_trust,
                difficulty: meta.difficulty,
                rating: meta.rating,
                oj: meta.oj,
            }
        })
        .collect())
}

pub fn install_plugin_target(
    data_dir: &Path,
    target: &str,
) -> xcpc_plugin::Result<xcpc_plugin::InstalledPlugin> {
    let pm = PluginManager::new(data_dir);
    match classify_plugin_install_target(target)? {
        PluginInstallTarget::Directory(dir) => pm.install_from_dir(&dir),
        PluginInstallTarget::ZipFile(zip) => pm.install_from_zip(&zip),
        PluginInstallTarget::RepoPluginId(id) => pm.install_from_repos(&id, &UreqHttpClient::new()),
    }
}

pub fn uninstall_plugin(data_dir: &Path, id: &str) -> xcpc_plugin::Result<bool> {
    PluginManager::new(data_dir).uninstall_plugin(id)
}

pub fn set_plugin_enabled(data_dir: &Path, id: &str, enabled: bool) -> xcpc_plugin::Result<()> {
    PluginManager::new(data_dir).set_enabled(id, enabled)
}

pub fn trust_plugin(data_dir: &Path, id: &str) -> xcpc_plugin::Result<()> {
    PluginManager::new(data_dir).trust_plugin(id)
}

pub fn export_builtin_plugin_copy(data_dir: &Path, id: &str) -> xcpc_plugin::Result<PathBuf> {
    PluginManager::new(data_dir).export_builtin_copy(id)
}

pub fn link_plugin_dir(
    data_dir: &Path,
    dir: &Path,
) -> xcpc_plugin::Result<xcpc_plugin::InstalledPlugin> {
    PluginManager::new(data_dir).link_plugin_dir(dir)
}

pub fn unlink_plugin(data_dir: &Path, id: &str) -> xcpc_plugin::Result<bool> {
    PluginManager::new(data_dir).unlink_plugin(id)
}

pub fn list_plugin_repos(
    data_dir: &Path,
) -> xcpc_plugin::Result<Vec<xcpc_plugin::PluginRepoConfig>> {
    PluginManager::new(data_dir).list_repos()
}

pub fn fetch_plugin_repo_catalogs(
    data_dir: &Path,
) -> xcpc_plugin::Result<xcpc_plugin::AggregatedRepoCatalog> {
    PluginManager::new(data_dir).fetch_all_repo_catalogs(&UreqHttpClient::new())
}

pub fn add_plugin_repo(
    data_dir: &Path,
    url: &str,
    name: Option<String>,
) -> xcpc_plugin::Result<()> {
    PluginManager::new(data_dir).add_repo(url, name)
}

pub fn remove_plugin_repo(data_dir: &Path, url: &str) -> xcpc_plugin::Result<bool> {
    PluginManager::new(data_dir).remove_repo(url)
}

pub fn list_plugin_template_mounts(data_dir: &Path) -> Vec<xcpc_engine::PluginMount> {
    PluginManager::new(data_dir).list_plugin_template_mounts()
}

/// Builds a read-only [`xcpc_plugin::WorkspaceReader`] for exporter plugins.
///
/// For frozen contests, each child problem's directory is remapped to its immutable
/// snapshot directory (`contests/<id>/snapshot/<label>/`) so problem file APIs read
/// from the frozen snapshot rather than live `problems/<slug>/` files.
pub(crate) fn build_export_workspace_reader(
    ws: &Workspace,
    kind: &str,
    id: &str,
) -> Arc<dyn xcpc_plugin::WorkspaceReader> {
    let mut bridge = xcpc_plugin::StorageWorkspaceBridge::new(ws.clone());
    if kind.eq_ignore_ascii_case("contest")
        && let Ok(contest) = ws.load_contest(id)
        && contest.meta.frozen
        && let Ok(items) = ws.contest_problems(&contest)
    {
        let mut overrides = std::collections::BTreeMap::new();
        for (item, problem) in items {
            let snap_dir = ws
                .root()
                .join(&contest.dir)
                .join("snapshot")
                .join(&item.label);
            overrides.insert(problem.id, snap_dir);
        }
        bridge = bridge.with_problem_dir_overrides(overrides);
    }
    Arc::new(bridge)
}

pub fn run_plugin_exporter(
    ws: &Workspace,
    data_dir: &Path,
    plugin_id: &str,
    exporter_id: &str,
    ctx: &ExportContext,
) -> xcpc_plugin::Result<xcpc_plugin::ExportOutput> {
    let ws_reader = build_export_workspace_reader(ws, &ctx.kind, &ctx.id);
    let creds: Arc<dyn xcpc_plugin::CredentialStore> =
        Arc::new(xcpc_plugin::SystemKeyringStore::new());
    PluginManager::new(data_dir).run_exporter(plugin_id, exporter_id, ctx, Some(ws_reader), creds)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct WorkspacePluginSyncFailure {
    pub id: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct WorkspacePluginSyncOutcome {
    pub active: bool,
    pub added_repos: Vec<String>,
    pub installed: Vec<String>,
    pub trusted: Vec<String>,
    pub pending_trust: Vec<String>,
    pub failed: Vec<WorkspacePluginSyncFailure>,
    pub had_missing_plugins: bool,
}

#[derive(Debug)]
pub enum WorkspacePluginSyncError {
    InvalidProfile(String),
    Plugin(xcpc_plugin::PluginError),
}

impl From<xcpc_plugin::PluginError> for WorkspacePluginSyncError {
    fn from(e: xcpc_plugin::PluginError) -> Self {
        Self::Plugin(e)
    }
}

/// Installs missing repos and plugins declared in `.xcpc/profile.toml`.
pub fn sync_workspace_plugins(
    ws: &Workspace,
    data_dir: &Path,
    trust: bool,
) -> Result<WorkspacePluginSyncOutcome, WorkspacePluginSyncError> {
    let diff = crate::workspace_config::compute_missing_extensions(ws, data_dir)
        .map_err(WorkspacePluginSyncError::InvalidProfile)?;

    let pm = PluginManager::new(data_dir);
    let mut added_repos = Vec::new();
    for repo in &diff.missing_repos {
        let name = (!repo.name.trim().is_empty()).then(|| repo.name.clone());
        pm.add_repo(&repo.url, name)?;
        added_repos.push(repo.url.clone());
    }

    let http = UreqHttpClient::new();
    let mut installed = Vec::new();
    let mut trusted = Vec::new();
    let mut pending_trust = Vec::new();
    let mut failed = Vec::new();
    let had_missing_plugins = !diff.missing_plugins.is_empty();

    for plugin in &diff.missing_plugins {
        match pm.install_from_repos(&plugin.id, &http) {
            Ok(item) => {
                let pid = item.manifest.id.clone();
                if item.pending_trust {
                    if trust {
                        pm.trust_plugin(&pid)?;
                        trusted.push(pid.clone());
                        if !plugin.enabled {
                            let _ = pm.set_enabled(&pid, false);
                        }
                    } else {
                        pending_trust.push(pid.clone());
                    }
                } else if !plugin.enabled {
                    let _ = pm.set_enabled(&pid, false);
                }
                installed.push(pid);
            }
            Err(e) => {
                failed.push(WorkspacePluginSyncFailure {
                    id: plugin.id.clone(),
                    code: e.code().to_owned(),
                    message: e.to_string(),
                });
            }
        }
    }

    Ok(WorkspacePluginSyncOutcome {
        active: diff.active,
        added_repos,
        installed,
        trusted,
        pending_trust,
        failed,
        had_missing_plugins,
    })
}

/// Outcome of [`init_plugin_scaffold`].
pub struct PluginScaffoldOutcome {
    pub use_vite: bool,
    pub files: Vec<&'static str>,
}

/// Scaffolds a new plugin project in `dir` (choosing Vite or plain template as appropriate).
pub fn init_plugin_scaffold(
    dir: &Path,
    kind: xcpc_plugin::ScaffoldKind,
    vite: bool,
) -> xcpc_plugin::Result<PluginScaffoldOutcome> {
    let is_declarative = matches!(
        kind,
        xcpc_plugin::ScaffoldKind::Template
            | xcpc_plugin::ScaffoldKind::TrainingPack
            | xcpc_plugin::ScaffoldKind::KnowledgePack
    );
    let use_vite = vite && !is_declarative;
    let files: Vec<&'static str> = if use_vite {
        xcpc_plugin::init_plugin_scaffold_vite(dir, kind)?;
        match kind {
            xcpc_plugin::ScaffoldKind::Oj | xcpc_plugin::ScaffoldKind::InfoSource => {
                vec![
                    "package.json",
                    "vite.config.ts",
                    "tsconfig.json",
                    ".gitignore",
                    "manifest.toml",
                    "src/index.ts",
                ]
            }
            xcpc_plugin::ScaffoldKind::Tool => vec![
                "package.json",
                "vite.config.ts",
                "tsconfig.json",
                ".gitignore",
                "manifest.toml",
                "index.html",
                "src/index.ts",
                "src/main.ts",
                "src/style.css",
            ],
            xcpc_plugin::ScaffoldKind::Template
            | xcpc_plugin::ScaffoldKind::TrainingPack
            | xcpc_plugin::ScaffoldKind::KnowledgePack => unreachable!(),
        }
    } else {
        xcpc_plugin::init_plugin_scaffold(dir, kind)?;
        match kind {
            xcpc_plugin::ScaffoldKind::Oj => vec!["manifest.toml", "index.js"],
            xcpc_plugin::ScaffoldKind::Tool => vec!["manifest.toml", "index.js", "ui.html"],
            xcpc_plugin::ScaffoldKind::Template => {
                vec!["manifest.toml", "templates/sample.typ", "assets/badge.svg"]
            }
            xcpc_plugin::ScaffoldKind::TrainingPack => vec![
                "manifest.toml",
                "trees/starter.toml",
                "achievements/starter.toml",
            ],
            xcpc_plugin::ScaffoldKind::InfoSource => {
                vec!["manifest.toml", "nav/starter.toml", "README.md"]
            }
            xcpc_plugin::ScaffoldKind::KnowledgePack => vec![
                "manifest.toml",
                "pack/pack.toml",
                "pack/LICENSE",
                "pack/docs/index.md",
            ],
        }
    };
    Ok(PluginScaffoldOutcome { use_vite, files })
}

/// Validates a local plugin directory's manifest, entry script, and exports.
pub fn check_plugin_dir(dir: &Path) -> xcpc_plugin::PluginCheckReport {
    xcpc_plugin::check_plugin_dir(dir)
}

/// Packages a local plugin directory into a `.xcpc-plugin.zip` archive.
pub fn pack_plugin_dir(
    dir: &Path,
    output: Option<&Path>,
) -> xcpc_plugin::Result<xcpc_plugin::PluginPackReport> {
    xcpc_plugin::pack_plugin_dir(dir, output)
}

/// Tests a local plugin directory by executing a single action in the QuickJS sandbox.
pub fn test_plugin_dir(
    dir: &Path,
    action: Option<&str>,
    args: Option<&str>,
    workspace: Option<Workspace>,
    read_only: bool,
) -> xcpc_plugin::Result<xcpc_plugin::PluginTestReport> {
    let manifest = xcpc_plugin::PluginManifest::from_file(&dir.join("manifest.toml"))?;
    let (resolved_action, resolved_args) = match action {
        Some(a) => (a.to_owned(), args.unwrap_or_default().to_owned()),
        None => {
            let is_tool_only = manifest.has_capability(xcpc_plugin::PluginCapability::Tool)
                && !manifest.has_capability(xcpc_plugin::PluginCapability::OjSource);
            if is_tool_only {
                let first_tool = manifest
                    .tools
                    .first()
                    .map(|t| t.id.as_str())
                    .unwrap_or("hello");
                let default_args = serde_json::to_string(&serde_json::json!([first_tool, {}]))
                    .expect("serializable");
                (
                    "runTool".to_owned(),
                    args.map(str::to_owned).unwrap_or(default_args),
                )
            } else {
                (
                    "verify".to_owned(),
                    args.map(str::to_owned)
                        .unwrap_or_else(|| r#"{"handle":"test"}"#.to_owned()),
                )
            }
        }
    };
    let ws_bridge = workspace.map(|ws| Arc::new(xcpc_plugin::StorageWorkspaceBridge::new(ws)));
    let ws_reader: Option<Arc<dyn xcpc_plugin::WorkspaceReader>> = ws_bridge
        .as_ref()
        .map(|b| Arc::clone(b) as Arc<dyn xcpc_plugin::WorkspaceReader>);
    let ws_writer: Option<Arc<dyn xcpc_plugin::WorkspaceWriter>> = if read_only {
        None
    } else {
        ws_bridge
            .as_ref()
            .map(|b| Arc::clone(b) as Arc<dyn xcpc_plugin::WorkspaceWriter>)
    };
    xcpc_plugin::test_plugin_dir_with_writer(
        dir,
        &resolved_action,
        &resolved_args,
        Arc::new(UreqHttpClient::new()),
        Arc::new(xcpc_plugin::SystemKeyringStore::new()),
        ws_reader,
        ws_writer,
    )
}

/// Lists all enabled tool plugins and their declared tools.
pub fn list_tools(data_dir: &Path) -> Vec<xcpc_plugin::PluginToolGroup> {
    PluginManager::new(data_dir).list_tools()
}

/// Checks whether a tool plugin declares workspace read or write permissions.
pub fn plugin_workspace_permissions(data_dir: &Path, plugin_id: &str) -> (bool, bool) {
    let pm = PluginManager::new(data_dir);
    pm.load_plugin(plugin_id)
        .map(|p| {
            (
                p.info.manifest.permissions.workspace_read,
                p.info.manifest.permissions.workspace_write,
            )
        })
        .unwrap_or((false, false))
}

/// Runs a tool plugin action with optional workspace read/write bridge.
pub fn run_tool(
    data_dir: &Path,
    plugin_id: &str,
    tool_id: &str,
    input: serde_json::Value,
    workspace: Option<Workspace>,
    needs_read: bool,
    needs_write: bool,
) -> xcpc_plugin::Result<xcpc_plugin::ToolExecutionResult> {
    let pm = PluginManager::new(data_dir);
    let bridge = workspace.map(|ws| Arc::new(xcpc_plugin::StorageWorkspaceBridge::new(ws)));
    let ws_reader: Option<Arc<dyn xcpc_plugin::WorkspaceReader>> = if needs_read {
        bridge
            .as_ref()
            .map(|b| Arc::clone(b) as Arc<dyn xcpc_plugin::WorkspaceReader>)
    } else {
        None
    };
    let ws_writer: Option<Arc<dyn xcpc_plugin::WorkspaceWriter>> = if needs_write {
        bridge
            .as_ref()
            .map(|b| Arc::clone(b) as Arc<dyn xcpc_plugin::WorkspaceWriter>)
    } else {
        None
    };
    let creds: Arc<dyn xcpc_plugin::CredentialStore> =
        Arc::new(xcpc_plugin::SystemKeyringStore::new());
    pm.run_tool_with_writer(plugin_id, tool_id, input, ws_reader, ws_writer, creds)
}

/// Reads input files, executes a plugin importer, and applies the resulting draft into `ws`.
pub fn run_plugin_importer(
    ws: &Workspace,
    data_dir: &Path,
    plugin_id: &str,
    importer_id: &str,
    files: &[PathBuf],
) -> anyhow::Result<xcpc_plugin::ImportAppliedReport> {
    use anyhow::Context as _;
    let mut file_inputs = Vec::with_capacity(files.len());
    for path in files {
        let bytes = std::fs::read(path)
            .with_context(|| format!("reading import file {}", path.display()))?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| path.display().to_string());
        let content_base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let text = String::from_utf8(bytes).ok();
        file_inputs.push(xcpc_plugin::ImportFileInput {
            name,
            content_base64,
            text,
        });
    }
    let pm = PluginManager::new(data_dir);
    let creds: Arc<dyn xcpc_plugin::CredentialStore> =
        Arc::new(xcpc_plugin::SystemKeyringStore::new());
    let draft = pm.run_importer(plugin_id, importer_id, &file_inputs, creds)?;
    let report = xcpc_plugin::apply_import_draft(ws, &draft)?;
    Ok(report)
}

/// Writes plugin exporter output files safely to `out_dir`.
pub fn write_plugin_export_output(
    ws: &Workspace,
    output: &xcpc_plugin::ExportOutput,
    out_dir: &Path,
) -> xcpc_plugin::Result<Vec<PathBuf>> {
    xcpc_plugin::write_export_output(ws, output, out_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xcpc_domain::ProblemSource;
    use xcpc_storage::CreateProblemOptions;

    #[test]
    fn build_problem_export_context_unifies_metadata_language_and_pdf_modes() {
        let tmp = tempfile::tempdir().unwrap();
        xcpc_storage::init_workspace(tmp.path()).unwrap();
        let ws = Workspace::open(tmp.path(), false).unwrap();
        let opts = CreateProblemOptions {
            sources: vec![ProblemSource {
                platform: "codeforces".to_owned(),
                id: "1000A".to_owned(),
                url: Some("https://codeforces.com/problemset/problem/1000/A".to_owned()),
                difficulty: None,
            }],
            tags: vec!["dp".to_owned(), "greedy".to_owned()],
            difficulty: Some(xcpc_domain::Difficulty::Medium),
        };
        ws.create_problem_with_options("p1", "Problem One", &opts)
            .unwrap();
        ws.write("problems/p1/editorial.md", b"## Editorial\nUse DP.")
            .unwrap();
        ws.write("problems/p1/samples/01.in", b"1 2\n").unwrap();
        ws.write("problems/p1/samples/01.out", b"3\n").unwrap();

        let ctx_none =
            build_problem_export_context(&ws, "p1", ExportPdfSource::None).expect("context");
        assert_eq!(ctx_none.kind, "problem");
        assert_eq!(ctx_none.id, "p1");
        assert_eq!(ctx_none.title, "Problem One");
        assert!(ctx_none.statement_md.is_some());
        assert_eq!(
            ctx_none.editorial_md.as_deref(),
            Some("## Editorial\nUse DP.")
        );
        assert_eq!(ctx_none.samples.as_ref().map(Vec::len), Some(1));
        assert!(ctx_none.pdf_base64.is_none());
        assert_eq!(
            ctx_none.metadata["tags"],
            serde_json::json!(["dp", "greedy"])
        );
        assert_eq!(ctx_none.metadata["source"][0]["platform"], "codeforces");
        assert!(ctx_none.metadata.get("limits").is_some());

        let ctx_provided = build_problem_export_context(
            &ws,
            "p1",
            ExportPdfSource::Provided("JVBERi0=".to_owned()),
        )
        .expect("provided pdf");
        assert_eq!(ctx_provided.pdf_base64.as_deref(), Some("JVBERi0="));

        std::fs::create_dir_all(ws.root().join("build")).unwrap();
        std::fs::write(ws.root().join("build/p1.pdf"), b"%PDF-1.7").unwrap();
        let ctx_cached = build_problem_export_context(&ws, "p1", ExportPdfSource::CachedBuildFile)
            .expect("cached pdf");
        assert_eq!(
            ctx_cached.pdf_base64.as_deref(),
            Some(
                base64::engine::general_purpose::STANDARD
                    .encode(b"%PDF-1.7")
                    .as_str()
            )
        );
    }

    #[test]
    fn build_contest_export_context_includes_children_and_propagates_missing_problem() {
        let tmp = tempfile::tempdir().unwrap();
        xcpc_storage::init_workspace(tmp.path()).unwrap();
        let ws = Workspace::open(tmp.path(), false).unwrap();
        ws.create_problem("p1", "Alpha").unwrap();
        ws.write(
            "contests/c1/contest.toml",
            b"name = \"Round 1\"\n\n[[problem]]\nlabel = \"A\"\nid = \"p1\"\n",
        )
        .unwrap();

        let ctx = build_export_context(&ws, "contest", "c1", ExportPdfSource::None)
            .expect("contest context");
        assert_eq!(ctx.kind, "contest");
        assert_eq!(ctx.id, "c1");
        assert_eq!(ctx.title, "Round 1");
        assert_eq!(ctx.metadata["problem"][0]["id"], "p1");
        let children = ctx.problems.expect("child problems");
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].id, "p1");
        assert!(children[0].pdf_base64.is_none());

        // Strict contest error policy: a missing child problem must fail rather than be silently skipped.
        ws.write(
            "contests/c1/contest.toml",
            b"name = \"Round 1\"\n\n[[problem]]\nlabel = \"A\"\nid = \"missing-problem\"\n",
        )
        .unwrap();
        let err = build_contest_export_context(&ws, "c1", ExportPdfSource::None)
            .expect_err("missing child problem should error");
        assert_eq!(err.code(), "not_found");
    }

    #[test]
    fn build_contest_export_context_applies_overrides_language_and_unfrozen_cached_pdf() {
        let tmp = tempfile::tempdir().unwrap();
        xcpc_storage::init_workspace(tmp.path()).unwrap();
        let ws = Workspace::open(tmp.path(), false).unwrap();
        ws.create_problem("p1", "Original Title").unwrap();
        ws.write(
            "problems/p1/problem.toml",
            br#"title = "Original Title"

[limits]
time = "1s"
memory = "256MB"

[template-options.olymp-classic]
accent = "blue"
keep = "yes"
"#,
        )
        .unwrap();
        ws.write("problems/p1/statement.zh.md", b"Chinese statement.\n")
            .unwrap();
        ws.write("problems/p1/statement.en.md", b"English statement.\n")
            .unwrap();
        std::fs::remove_file(ws.root().join("problems/p1/statement.md")).unwrap();

        ws.write(
            "contests/c1/contest.toml",
            br#"name = "Override Round"
language = "english"

[[problem]]
label = "A"
id = "p1"
title = "Contest Override Title"

[problem.limits]
time = "3s"

[problem.options.olymp-classic]
accent = "red"
extra = "on"
"#,
        )
        .unwrap();

        std::fs::create_dir_all(ws.root().join("build")).unwrap();
        std::fs::write(ws.root().join("build/c1.pdf"), b"%PDF-1.7-UNFROZEN").unwrap();

        let ctx = build_contest_export_context(&ws, "c1", ExportPdfSource::CachedBuildFile)
            .expect("unfrozen contest context");
        assert_eq!(
            ctx.pdf_base64.as_deref(),
            Some(
                base64::engine::general_purpose::STANDARD
                    .encode(b"%PDF-1.7-UNFROZEN")
                    .as_str()
            )
        );
        let children = ctx.problems.expect("child problems");
        assert_eq!(children.len(), 1);
        let child = &children[0];
        assert_eq!(child.id, "p1");
        assert_eq!(child.title, "Contest Override Title");
        assert_eq!(child.metadata["title"], "Contest Override Title");
        assert_eq!(child.metadata["limits"]["time"], "3s");
        assert_eq!(child.metadata["limits"]["memory"], "256MB");
        assert_eq!(
            child.metadata["template-options"]["olymp-classic"]["accent"],
            "red"
        );
        assert_eq!(
            child.metadata["template-options"]["olymp-classic"]["keep"],
            "yes"
        );
        assert_eq!(
            child.metadata["template-options"]["olymp-classic"]["extra"],
            "on"
        );
        assert_eq!(child.statement_md.as_deref(), Some("English statement.\n"));
    }

    #[test]
    fn build_contest_export_context_frozen_isolates_live_edits_deletions_and_snapshot_pdf() {
        let tmp = tempfile::tempdir().unwrap();
        xcpc_storage::init_workspace(tmp.path()).unwrap();
        let ws = Workspace::open(tmp.path(), false).unwrap();
        ws.create_problem("p1", "Frozen Base Title").unwrap();
        ws.write(
            "problems/p1/problem.toml",
            br#"title = "Frozen Base Title"

[limits]
time = "1s"
memory = "256MB"

[template-options.olymp-classic]
accent = "blue"
"#,
        )
        .unwrap();
        ws.write("problems/p1/statement.zh.md", b"Frozen ZH statement.\n")
            .unwrap();
        ws.write("problems/p1/statement.en.md", b"Frozen EN statement.\n")
            .unwrap();
        std::fs::remove_file(ws.root().join("problems/p1/statement.md")).unwrap();
        ws.write("problems/p1/editorial.md", b"Frozen editorial.\n")
            .unwrap();
        ws.write("problems/p1/samples/01.in", b"1 2\n").unwrap();
        ws.write("problems/p1/samples/01.ans", b"3\n").unwrap();

        ws.write(
            "contests/c1/contest.toml",
            br#"name = "Frozen Round"
language = "english"

[[problem]]
label = "A"
id = "p1"
title = "Frozen Override Title"

[problem.limits]
time = "2s"

[problem.options.olymp-classic]
accent = "gold"
"#,
        )
        .unwrap();

        let snapshot_pdf = b"%PDF-1.7-SNAPSHOT";
        ws.freeze_commit("c1", snapshot_pdf, None)
            .expect("freeze contest");

        // Write a stale build PDF to confirm frozen exports never read `build/<id>.pdf`.
        std::fs::create_dir_all(ws.root().join("build")).unwrap();
        std::fs::write(ws.root().join("build/c1.pdf"), b"%PDF-1.7-STALE-BUILD").unwrap();

        // Mutate the live problem after freeze; frozen export must remain isolated.
        ws.write(
            "problems/p1/problem.toml",
            b"title = \"Mutated Live Title\"\n\n[limits]\ntime = \"9s\"\nmemory = \"1024MB\"\n",
        )
        .unwrap();
        ws.write("problems/p1/statement.en.md", b"Mutated live EN.\n")
            .unwrap();
        ws.write("problems/p1/editorial.md", b"Mutated live editorial.\n")
            .unwrap();
        ws.write("problems/p1/samples/01.in", b"99\n").unwrap();
        ws.write("problems/p1/samples/01.ans", b"100\n").unwrap();

        let after_edit = build_contest_export_context(&ws, "c1", ExportPdfSource::CachedBuildFile)
            .expect("frozen context after live edit");
        assert_eq!(
            after_edit.pdf_base64.as_deref(),
            Some(
                base64::engine::general_purpose::STANDARD
                    .encode(snapshot_pdf)
                    .as_str()
            )
        );
        let child = &after_edit.problems.as_ref().unwrap()[0];
        assert_eq!(child.title, "Frozen Override Title");
        assert_eq!(child.metadata["limits"]["time"], "2s");
        assert_eq!(child.metadata["limits"]["memory"], "256MB");
        assert_eq!(
            child.metadata["template-options"]["olymp-classic"]["accent"],
            "gold"
        );
        assert_eq!(
            child.statement_md.as_deref(),
            Some("Frozen EN statement.\n")
        );
        assert_eq!(child.editorial_md.as_deref(), Some("Frozen editorial.\n"));
        assert_eq!(
            child.samples,
            Some(vec![DraftSample {
                input: "1 2\n".to_owned(),
                output: "3\n".to_owned(),
            }])
        );

        // Delete the live problem completely; frozen export must still succeed identically.
        std::fs::remove_dir_all(ws.root().join("problems/p1")).unwrap();
        let after_delete =
            build_contest_export_context(&ws, "c1", ExportPdfSource::CachedBuildFile)
                .expect("frozen context after live delete");
        assert_eq!(after_delete, after_edit);

        // Remove the frozen snapshot PDF; CachedBuildFile must omit pdf_base64 rather than falling back to build/c1.pdf.
        std::fs::remove_file(ws.root().join("contests/c1/snapshot/c1.pdf")).unwrap();
        let missing_snapshot_pdf =
            build_contest_export_context(&ws, "c1", ExportPdfSource::CachedBuildFile)
                .expect("frozen context without snapshot pdf");
        assert!(
            missing_snapshot_pdf.pdf_base64.is_none(),
            "frozen contest must never fall back to build/<id>.pdf"
        );
    }

    #[test]
    fn classify_plugin_install_target_distinguishes_dir_file_missing_path_and_repo_id() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("my-plugin");
        std::fs::create_dir_all(&dir).unwrap();
        let zip = tmp.path().join("my-plugin.zip");
        std::fs::write(&zip, b"PK").unwrap();

        assert_eq!(
            classify_plugin_install_target(dir.to_str().unwrap()).unwrap(),
            PluginInstallTarget::Directory(dir)
        );
        assert_eq!(
            classify_plugin_install_target(zip.to_str().unwrap()).unwrap(),
            PluginInstallTarget::ZipFile(zip)
        );
        assert_eq!(
            classify_plugin_install_target("community-plugin").unwrap(),
            PluginInstallTarget::RepoPluginId("community-plugin".to_owned())
        );
        assert!(classify_plugin_install_target("./nonexistent-plugin").is_err());
        assert!(classify_plugin_install_target("missing.zip").is_err());
    }

    #[test]
    fn build_export_workspace_reader_frozen_contest_reads_snapshot_files() {
        let tmp = tempfile::tempdir().unwrap();
        xcpc_storage::init_workspace(tmp.path()).unwrap();
        let ws = Workspace::open(tmp.path(), false).unwrap();
        ws.create_problem("p1", "Snap Files").unwrap();
        ws.write("problems/p1/tests/01.in", b"frozen-input\n")
            .unwrap();
        ws.write("problems/p1/solutions/std.cpp", b"// frozen-std\n")
            .unwrap();
        ws.write(
            "contests/c1/contest.toml",
            b"name = \"Frozen Round\"\n\n[[problem]]\nlabel = \"A\"\nid = \"p1\"\n",
        )
        .unwrap();
        ws.freeze_commit("c1", b"%PDF-1.7-SNAP", None)
            .expect("freeze contest");

        // Mutate and delete live problem files after freeze.
        ws.write("problems/p1/tests/01.in", b"mutated-live-input\n")
            .unwrap();
        std::fs::remove_file(ws.root().join("problems/p1/solutions/std.cpp")).unwrap();

        let reader = build_export_workspace_reader(&ws, "contest", "c1");
        let files = reader
            .list_problem_files("p1", &xcpc_plugin::ListProblemFilesOptions::default())
            .unwrap();
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"tests/01.in"), "paths={paths:?}");
        assert!(paths.contains(&"solutions/std.cpp"), "paths={paths:?}");

        let test_in = reader
            .read_problem_file(
                "p1",
                "tests/01.in",
                &xcpc_plugin::ReadProblemFileOptions {
                    encoding: Some("utf8".into()),
                },
            )
            .unwrap()
            .expect("snapshot test file");
        assert_eq!(test_in.text.as_deref(), Some("frozen-input\n"));
    }

    #[test]
    fn state_non_oj_runners_access_saved_plugin_credentials() {
        let ws_dir = tempfile::tempdir().unwrap();
        xcpc_storage::init_workspace(ws_dir.path()).unwrap();
        let ws = Workspace::open(ws_dir.path(), false).unwrap();
        ws.create_problem("p1", "Cred Export").unwrap();

        let data_dir = tempfile::tempdir().unwrap();
        let pm = PluginManager::new(data_dir.path());
        let plugin_src = tempfile::tempdir().unwrap();
        std::fs::write(
            plugin_src.path().join("manifest.toml"),
            r#"
id = "app-cred-demo"
name = "App Cred Demo"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool", "commands", "importer", "exporter"]

[[credentials]]
key = "api_token"
label = "API Token"
kind = "token"

[[tools]]
id = "t1"
name = "T1"

[[commands]]
id = "c1"
title = "C1"
context = "global"

[[importers]]
id = "i1"
name = "I1"
extensions = [".txt"]

[[exporters]]
id = "e1"
name = "E1"
extension = ".txt"
"#,
        )
        .unwrap();
        std::fs::write(
            plugin_src.path().join("index.js"),
            r#"
module.exports = {
  runTool() {
    return { blocks: [{ type: "text", content: "tool:" + host.credentials.get("api_token") }] };
  },
  runCommand() {
    return { type: "message", text: "cmd:" + host.credentials.get("api_token") };
  },
  importPackage() {
    return {
      kind: "problem",
      id: "imported-cred",
      title: "imp:" + host.credentials.get("api_token"),
      statement_md: "ok",
      samples: [],
    };
  },
  exportPackage() {
    return {
      summary: "exp:" + host.credentials.get("api_token"),
      files: [{ path: "out.txt", text: host.credentials.get("api_token") }],
    };
  },
};
"#,
        )
        .unwrap();
        pm.install_from_dir(plugin_src.path()).unwrap();
        pm.trust_plugin("app-cred-demo").unwrap();

        let mut state = crate::State::new_with_sources(
            Some(data_dir.path().to_path_buf()),
            Some(ws_dir.path()),
            ws_dir.path(),
        );
        state.services.credentials = Arc::new(xcpc_plugin::MemoryCredentialStore::default());

        let save_res = state.set_plugin_credential("app-cred-demo", "api_token", "tok-999");
        assert!(
            save_res.ok,
            "set_plugin_credential failed: {:?}",
            save_res.error
        );

        let tool_res = state.plugin_run_tool("app-cred-demo", "t1", "{}");
        assert!(tool_res.ok, "tool failed: {:?}", tool_res.error);
        assert!(
            tool_res
                .report_json
                .as_deref()
                .unwrap_or("")
                .contains("tool:tok-999"),
            "unexpected tool json: {:?}",
            tool_res.report_json
        );

        let cmd_res = state.plugin_run_command("app-cred-demo", "c1", "{}");
        assert!(cmd_res.ok, "cmd failed: {:?}", cmd_res.error);
        assert!(
            cmd_res
                .report_json
                .as_deref()
                .unwrap_or("")
                .contains("cmd:tok-999"),
            "unexpected cmd json: {:?}",
            cmd_res.report_json
        );

        let imp_file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(imp_file.path(), b"hello").unwrap();
        let imp_res = state.plugin_run_importer_paths(
            "app-cred-demo",
            "i1",
            &[imp_file.path().to_path_buf()],
        );
        assert!(imp_res.ok, "importer failed: {:?}", imp_res.error);
        let imported = ws.load_problem("imported-cred").unwrap();
        assert_eq!(imported.meta.title, "imp:tok-999");

        let exp_res = state.plugin_run_exporter("app-cred-demo", "e1", "problem", "p1");
        assert!(exp_res.ok, "exporter failed: {:?}", exp_res.error);
        assert!(
            exp_res
                .report_json
                .as_deref()
                .unwrap_or("")
                .contains("exp:tok-999"),
            "unexpected exporter json: {:?}",
            exp_res.report_json
        );
    }
}

//! Headless workspace initialization, publishing, rendering, search, and template workflows
//! shared across CLI and desktop shells.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use base64::Engine as _;
use xcpc_convert::publish::{self, Kind, MergedBookOptions, Report, Target};
use xcpc_domain::{
    CheckStage, Language, PresetInfo, ProblemSummary, SearchQuery, TemplateInfo,
    TemplateOptionValue,
};
use xcpc_engine::{Engine, FontOptions};
use xcpc_storage::{Workspace, WorkspaceIndex};

use crate::views::ContestSummary;

/// Error returned by [`init_workspace`].
#[derive(Debug)]
pub enum InitWorkspaceError {
    DirNotEmpty(PathBuf),
    Storage(xcpc_storage::Error),
}

impl From<xcpc_storage::Error> for InitWorkspaceError {
    fn from(e: xcpc_storage::Error) -> Self {
        Self::Storage(e)
    }
}

/// Error returned by [`compile_export_pdf_base64`].
#[derive(Debug)]
pub enum ExportPdfError {
    CompileFailed,
    Other(anyhow::Error),
}

impl From<anyhow::Error> for ExportPdfError {
    fn from(e: anyhow::Error) -> Self {
        Self::Other(e)
    }
}

impl From<xcpc_storage::Error> for ExportPdfError {
    fn from(e: xcpc_storage::Error) -> Self {
        Self::Other(e.into())
    }
}

/// Result of compiling a single problem or contest document.
pub struct BuildSingleOutcome {
    pub report: Report,
    pub typst_source: Option<String>,
    pub pdf: Option<Vec<u8>>,
    pub default_rel: String,
}

/// Result of compiling a merged book of multiple problems.
pub struct BuildMergedOutcome {
    pub report: Report,
    pub typst_source: Option<String>,
    pub pdf: Option<Vec<u8>>,
    pub default_rel: String,
}

/// Result of rendering one or more pages to PNG bytes.
pub struct RenderOutcome {
    pub report: Report,
    pub default_dir: String,
    /// `(1-based page number, png bytes)` pairs.
    pub pages: Vec<(usize, Vec<u8>)>,
}

/// Result of listing workspace templates and built-in presets.
pub struct TemplateListOutcome {
    pub default_template: String,
    pub default_editorial_template: Option<String>,
    pub workspace_options: BTreeMap<String, BTreeMap<String, TemplateOptionValue>>,
    pub templates: Vec<TemplateInfo>,
    pub presets: Vec<PresetInfo>,
}

/// Construct a Typst [`Engine`] for `ws` with any installed plugin template mounts attached.
pub fn engine_with_plugins(ws: &Workspace, font_opts: &FontOptions) -> Engine {
    let mut engine = publish::engine(ws, font_opts);
    if let Some(data_dir) = xcpc_sync::default_data_dir() {
        let mounts = crate::plugins::list_plugin_template_mounts(&data_dir);
        if !mounts.is_empty() {
            engine.set_plugin_mounts(mounts);
        }
    }
    engine
}

/// Lists discovered font families and their face counts.
pub fn list_font_families(font_opts: &FontOptions) -> Vec<(String, usize)> {
    Engine::new(font_opts, None).font_families()
}

fn dir_has_entries(dir: &Path) -> Result<bool, xcpc_storage::Error> {
    match std::fs::read_dir(dir) {
        Ok(mut entries) => Ok(entries.next().is_some()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(xcpc_storage::Error::Io {
            path: dir.display().to_string(),
            source: e,
        }),
    }
}

/// Initializes a new workspace (or example workspace) at `dir`.
pub fn init_workspace(
    dir: &Path,
    example: bool,
    language: Language,
) -> Result<Workspace, InitWorkspaceError> {
    if example && dir_has_entries(dir)? {
        return Err(InitWorkspaceError::DirNotEmpty(dir.to_path_buf()));
    }
    let ws = if example {
        xcpc_storage::init_example_workspace_with_options(dir, None, language)?
    } else {
        xcpc_storage::init_workspace(dir)?
    };
    Ok(ws)
}

/// Lists workspace problem IDs and contest summaries.
pub fn list_workspace_entities(
    ws: &Workspace,
) -> Result<(Vec<String>, Vec<ContestSummary>), xcpc_storage::Error> {
    let problems = ws.list_problems()?;
    let contests = crate::views::list_contests(ws)?;
    Ok((problems, contests))
}

/// Scans the workspace index and executes a structured problem search query.
pub fn search_problems(
    ws: &Workspace,
    query: &SearchQuery,
) -> Result<Vec<ProblemSummary>, xcpc_storage::Error> {
    let index = WorkspaceIndex::scan(ws)?;
    Ok(index.search_problems(query))
}

/// Builds a single problem or contest PDF (and optionally returns its Typst source).
#[allow(clippy::too_many_arguments)]
pub fn build_single(
    ws: &Workspace,
    font_opts: &FontOptions,
    target: &Target,
    kind: Kind,
    language: Option<Language>,
    stage: CheckStage,
    template: Option<&str>,
) -> anyhow::Result<BuildSingleOutcome> {
    let mut engine = engine_with_plugins(ws, font_opts);
    let (compiled, doc, report) = publish::check_with_stage_and_template(
        ws,
        &mut engine,
        target,
        kind,
        language,
        None,
        stage,
        template,
    )?;
    let typst_source = doc.map(|d| d.source);
    let pdf = match (compiled, report.ok) {
        (Some(compiled), true) => Some(
            compiled
                .pdf()
                .map_err(|e| anyhow::anyhow!("PDF export failed: {}", e[0].message))?,
        ),
        _ => None,
    };
    let default_rel = publish::default_output(ws, target, kind);
    Ok(BuildSingleOutcome {
        report,
        typst_source,
        pdf,
        default_rel,
    })
}

/// Checks each problem and builds a merged multi-problem PDF booklet.
pub fn build_merged_problems(
    ws: &Workspace,
    font_opts: &FontOptions,
    ids: &[String],
    opts: &MergedBookOptions,
    stage: CheckStage,
    check_default_writable: bool,
) -> anyhow::Result<BuildMergedOutcome> {
    let mut engine = engine_with_plugins(ws, font_opts);
    let unique_ids: Vec<&str> = {
        let mut seen = HashSet::with_capacity(ids.len());
        ids.iter()
            .filter_map(|id| seen.insert(id.as_str()).then_some(id.as_str()))
            .collect()
    };
    let default_rel = publish::default_merged_output(unique_ids.len(), opts);
    if check_default_writable {
        ws.check_writable(&default_rel)?;
    }

    let push_unique_diag = |existing: &mut Vec<publish::Diagnostic>, diag: publish::Diagnostic| {
        if !existing.iter().any(|e| {
            e.severity == diag.severity
                && e.code == diag.code
                && e.file == diag.file
                && e.line == diag.line
                && e.column == diag.column
                && e.page == diag.page
                && e.message == diag.message
        }) {
            existing.push(diag);
        }
    };

    let mut check_diagnostics = Vec::new();
    let mut checks_ok = true;
    let mut check_compile_ms = 0u64;
    for id in &unique_ids {
        let target = Target::Problem((*id).to_owned());
        let (_, _, check_report) = publish::check_with_stage_and_template(
            ws,
            &mut engine,
            &target,
            opts.kind,
            opts.language,
            None,
            stage,
            opts.template.as_deref(),
        )?;
        checks_ok &= check_report.ok;
        check_compile_ms = check_compile_ms.saturating_add(check_report.compile_ms);
        for diag in check_report.diagnostics {
            push_unique_diag(&mut check_diagnostics, diag);
        }
    }

    if !checks_ok {
        let report = Report {
            ok: false,
            stage,
            pages: None,
            problems: Vec::new(),
            diagnostics: check_diagnostics,
            compile_ms: check_compile_ms,
        };
        return Ok(BuildMergedOutcome {
            report,
            typst_source: None,
            pdf: None,
            default_rel,
        });
    }

    let doc = publish::document_problems_with_engine(ws, Some(&engine), ids, opts)?;
    let typst_source = Some(doc.source.clone());
    engine.reset_files();
    let (compiled, mut report) = publish::compile(&mut engine, &doc);
    report.stage = stage;
    for diag in check_diagnostics {
        push_unique_diag(&mut report.diagnostics, diag);
    }
    let pdf = match (compiled, report.ok) {
        (Some(compiled), true) => Some(
            compiled
                .pdf()
                .map_err(|e| anyhow::anyhow!("PDF export failed: {}", e[0].message))?,
        ),
        _ => None,
    };
    Ok(BuildMergedOutcome {
        report,
        typst_source,
        pdf,
        default_rel,
    })
}

/// Runs preflight check and compilation diagnostics without writing output files.
pub fn check_target(
    ws: &Workspace,
    font_opts: &FontOptions,
    target: &Target,
    kind: Kind,
    language: Option<Language>,
    stage: CheckStage,
) -> anyhow::Result<Report> {
    let mut engine = engine_with_plugins(ws, font_opts);
    let (_, _, report) =
        publish::check_with_stage(ws, &mut engine, target, kind, language, None, stage)?;
    Ok(report)
}

/// Compiles and renders one or all pages of a problem or contest to PNG bytes.
#[allow(clippy::too_many_arguments)]
pub fn render_target(
    ws: &Workspace,
    font_opts: &FontOptions,
    target: &Target,
    kind: Kind,
    language: Option<Language>,
    template: Option<&str>,
    scale: f32,
    page: Option<usize>,
) -> anyhow::Result<RenderOutcome> {
    let mut engine = engine_with_plugins(ws, font_opts);
    let (compiled, _, report) =
        publish::check_with_template(ws, &mut engine, target, kind, language, None, template)?;
    let default_dir = match kind {
        Kind::Statements => format!("build/{}", target.id()),
        Kind::Editorial => format!("build/{}-editorial", target.id()),
    };
    let mut rendered_pages = Vec::new();
    if let Some(compiled) = compiled {
        let indices: Vec<usize> = match page {
            Some(p) => vec![p.checked_sub(1).context("pages are 1-based")?],
            None => (0..compiled.page_count()).collect(),
        };
        for index in indices {
            let png = compiled
                .render_png(index, scale)
                .with_context(|| format!("there is no page {}", index + 1))?;
            rendered_pages.push((index + 1, png));
        }
    }
    Ok(RenderOutcome {
        report,
        default_dir,
        pages: rendered_pages,
    })
}

/// Compiles a statement PDF and encodes it as base64 for plugin exporters.
pub fn compile_export_pdf_base64(
    ws: &Workspace,
    font_opts: &FontOptions,
    target: &Target,
) -> Result<String, ExportPdfError> {
    let mut engine = engine_with_plugins(ws, font_opts);
    let (compiled, _, report) =
        publish::check(ws, &mut engine, target, Kind::Statements, None, None)?;
    let compiled = compiled
        .filter(|_| report.ok)
        .ok_or(ExportPdfError::CompileFailed)?;
    let pdf = compiled
        .pdf()
        .map_err(|e| anyhow::anyhow!("PDF export failed: {}", e[0].message))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(&pdf))
}

/// Lists all available templates (built-in, workspace, plugin) and built-in presets.
pub fn list_templates(ws: &Workspace, font_opts: &FontOptions) -> TemplateListOutcome {
    let engine = engine_with_plugins(ws, font_opts);
    let templates = publish::list_templates(ws, &engine);
    let presets = xcpc_engine::list_presets();
    let default_template = ws
        .default_template()
        .unwrap_or_else(|| "olymp-classic".into());
    let default_editorial_template = ws.default_editorial_template();
    let workspace_options = ws.workspace_template_options();
    TemplateListOutcome {
        default_template,
        default_editorial_template,
        workspace_options,
        templates,
        presets,
    }
}

/// Inspects a workspace, built-in, or plugin template by name.
pub fn inspect_template(
    ws: &Workspace,
    font_opts: &FontOptions,
    name: &str,
) -> Result<TemplateInfo, xcpc_storage::Error> {
    let engine = engine_with_plugins(ws, font_opts);
    let info = if let Some((pid, tid)) = xcpc_domain::parse_plugin_template_ref(name) {
        publish::inspect_plugin_template(&engine, pid, tid)
    } else {
        publish::inspect_template(ws, &engine, name)
    };
    info.ok_or_else(|| xcpc_storage::Error::NotFound(format!("template {name:?}")))
}

/// Installs a built-in template preset into the workspace `templates/` directory.
pub fn add_preset_template(
    ws: &Workspace,
    preset: &str,
    name: Option<&str>,
) -> Result<(String, String), xcpc_storage::Error> {
    let rel = ws.install_preset_template(preset, name)?;
    let id = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(preset)
        .to_owned();
    Ok((id, rel))
}

/// Forks an existing template into `templates/<new_name>.typ`.
pub fn fork_template(
    ws: &Workspace,
    source: &str,
    new_name: &str,
) -> Result<String, xcpc_storage::Error> {
    publish::fork_template(ws, source, new_name)
}

/// Ejects a plugin template into the workspace `templates/` directory.
/// Returns `(normalized_source, ejected_id, workspace_rel_path)`.
pub fn eject_plugin_template(
    ws: &Workspace,
    font_opts: &FontOptions,
    plugin_id: &str,
    template_id: &str,
    name: Option<&str>,
) -> Result<(String, String), xcpc_storage::Error> {
    let engine = engine_with_plugins(ws, font_opts);
    publish::eject_plugin_template(ws, &engine, plugin_id, template_id, name)
}

// ── Warm-engine variants (shared with xcpc-agent ToolDispatcher) ────────────

/// Checks and compiles a problem or contest using a caller-owned warm [`Engine`].
pub fn check_with_engine(
    ws: &Workspace,
    engine: &mut Engine,
    target: &Target,
    kind: Kind,
    language: Option<Language>,
) -> Result<(Option<xcpc_engine::Compiled>, Report), xcpc_storage::Error> {
    let (compiled, _, report) = publish::check(ws, engine, target, kind, language, None)?;
    Ok((compiled, report))
}

/// Checks and compiles a TRD using a caller-owned warm [`Engine`] and snippet verify statuses.
pub fn check_trd_with_engine(
    ws: &Workspace,
    engine: &mut Engine,
    id: &str,
    cxx_override: Option<&Path>,
) -> Result<Report, (String, String)> {
    let statuses = xcpc_judge::all_snippet_verify_statuses_with_cxx(ws, cxx_override)
        .map_err(|e| (e.code().to_owned(), e.to_string()))?;
    let (_, _, report) = publish::check_trd(ws, engine, id, &statuses)
        .map_err(|e| (e.code().to_owned(), e.to_string()))?;
    Ok(report)
}

/// Compiles a TRD using a caller-owned warm [`Engine`].
pub fn compile_trd_with_engine(
    ws: &Workspace,
    engine: &mut Engine,
    id: &str,
) -> Result<(Option<xcpc_engine::Compiled>, Report), xcpc_storage::Error> {
    let (compiled, _, report) = publish::compile_trd(ws, engine, id)?;
    Ok((compiled, report))
}

/// Exports a TRD PDF using a caller-owned warm [`Engine`].
pub fn export_trd_pdf_with_engine(
    ws: &Workspace,
    engine: &mut Engine,
    id: &str,
    output: Option<&Path>,
) -> Result<(Option<String>, Report), xcpc_storage::Error> {
    publish::export_trd_pdf(ws, engine, id, output)
}

/// Exports a problem or contest PDF into the workspace using a caller-owned warm [`Engine`].
pub fn export_pdf_with_engine(
    ws: &Workspace,
    engine: &mut Engine,
    target: &Target,
    kind: Kind,
    language: Option<Language>,
    output: Option<&str>,
) -> Result<(Option<String>, Report), (String, String)> {
    let output = match output {
        Some(path) => path.to_owned(),
        None => publish::default_output(ws, target, kind),
    };
    ws.check_writable(&output)
        .map_err(|e| (e.code().to_owned(), e.to_string()))?;
    let (compiled, _, report) = publish::check(ws, engine, target, kind, language, None)
        .map_err(|e| (e.code().to_owned(), e.to_string()))?;
    let mut written = None;
    if let (Some(compiled), true) = (compiled, report.ok) {
        let pdf = compiled.pdf().map_err(|e| {
            (
                "pdf_failed".to_owned(),
                e.first().map(|d| d.message.clone()).unwrap_or_default(),
            )
        })?;
        ws.write(&output, &pdf)
            .map_err(|e| (e.code().to_owned(), e.to_string()))?;
        written = Some(output);
    }
    Ok((written, report))
}

/// Lists all available templates and presets using a caller-owned warm [`Engine`].
pub fn list_templates_with_engine(ws: &Workspace, engine: &mut Engine) -> TemplateListOutcome {
    engine.reset_files();
    let templates = publish::list_templates(ws, engine);
    let presets = xcpc_engine::list_presets();
    let default_template = ws
        .default_template()
        .unwrap_or_else(|| "olymp-classic".into());
    let default_editorial_template = ws.default_editorial_template();
    let workspace_options = ws.workspace_template_options();
    TemplateListOutcome {
        default_template,
        default_editorial_template,
        workspace_options,
        templates,
        presets,
    }
}

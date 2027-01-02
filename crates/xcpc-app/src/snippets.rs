//! Phase 5 desktop bridge: algorithm snippets, C++ single-file bundler, background
//! snippet verification (self / problem / Library Checker), and Living TRD publishing.
//!
//! All domain, storage, judge, and conversion rules live in `crates/`; this module is a
//! thin glue layer over `State`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use xcpc_convert::publish;
use xcpc_domain::{
    BundleOptions, BundleResult, LibraryCheckerConfig, SnippetDetail, SnippetMeta,
    SnippetMetaPatch, SnippetSummary, SnippetVerifyReport, SnippetVerifyStatus, TemplateKind,
    TrdChapter, TrdDetail, TrdFreezeResult, TrdMetaPatch, TrdPreflightIssue, TrdSummary,
    TrdUnfreezeDiff,
};
pub use xcpc_judge::{JudgeError, SnippetVerifyOptions};
use xcpc_judge::{
    all_snippet_verify_statuses_with_cxx, load_snippet_verify_report,
    snippet_verify_status_with_cxx, verify_all_snippets, verify_snippet, verify_snippet_cascade,
};
use xcpc_storage::Workspace;

use crate::render_doc_types::FeedRenderDocJs;
use crate::snippets_types::{
    BundleResultJs, BundleSnippetResultJs, FreezeTrdResultJs, SnippetDetailJs,
    SnippetDetailPayloadJs, SnippetDetailResultJs, SnippetListPayloadJs, SnippetListResultJs,
    SnippetMetaJs, SnippetMetaPatchJs, SnippetSummaryItemJs, SnippetVerifyJobResultJs,
    SnippetVerifyJobStateJs, SnippetVerifyReportJs, TrdChapterJs, TrdDetailJs, TrdDetailPayloadJs,
    TrdDetailResultJs, TrdFreezePayloadJs, TrdListResultJs, TrdMetaPatchJs, TrdPreflightIssueJs,
    TrdSummaryItemJs, TrdUnfreezeDiffJs, TrdUnfreezeDiffResultJs,
};
use crate::state::State;
use crate::types::{ActionResult, PdfFreshnessJs, WorkspaceFile};

/// Background snippet verification runner state polled/observed by the UI.
#[derive(Default)]
pub(crate) struct SnippetVerifySlot {
    pub(crate) seq: u32,
    pub(crate) running: bool,
    pub(crate) mode: String,
    pub(crate) target: Option<String>,
    pub(crate) completed: u32,
    pub(crate) total: u32,
    pub(crate) reports: Vec<SnippetVerifyReport>,
    pub(crate) error: Option<String>,
    pub(crate) error_code: Option<String>,
}

fn format_judge_verify_error(err: JudgeError) -> (Option<String>, String) {
    match err {
        JudgeError::NoCompiler => (
            Some("no_compiler".to_owned()),
            "未找到可用的 C++ 编译器，请先在设置中配置工具链".to_owned(),
        ),
        other => (None, other.to_string()),
    }
}

// ---- Pure-Rust Snippet, Bundler & TRD Helpers ------------------------------------------

/// Verification scope for [`verify_snippets`].
#[derive(Debug, Clone, Copy)]
pub enum SnippetVerifyMode<'a> {
    Single(&'a str),
    Cascade(&'a str),
    All,
}

/// Lists all workspace snippets paired with their current verification status.
pub fn list_snippets_with_status(
    ws: &Workspace,
    cxx_override: Option<&Path>,
) -> xcpc_storage::Result<Vec<(SnippetSummary, SnippetVerifyStatus)>> {
    let summaries = ws.list_snippet_summaries()?;
    let statuses = all_snippet_verify_statuses_with_cxx(ws, cxx_override).unwrap_or_default();
    Ok(summaries
        .into_iter()
        .map(|s| {
            let st = statuses
                .get(&s.slug)
                .copied()
                .unwrap_or(SnippetVerifyStatus::Unverified);
            (s, st)
        })
        .collect())
}

/// Loads a single snippet along with its verification status and cached verification report.
pub fn load_snippet_with_verify(
    ws: &Workspace,
    slug: &str,
    cxx_override: Option<&Path>,
) -> xcpc_storage::Result<(
    SnippetDetail,
    SnippetVerifyStatus,
    Option<SnippetVerifyReport>,
)> {
    let detail = ws.load_snippet(slug)?;
    let status = snippet_verify_status_with_cxx(ws, slug, cxx_override);
    let report = load_snippet_verify_report(ws, slug);
    Ok((detail, status, report))
}

/// Best-effort regenerates `<workspace>/snippets/snippets.h` from standalone-compilable snippets.
pub fn sync_snippets_header(ws: &Workspace, cxx_override: Option<&Path>) {
    let _ = xcpc_judge::sync_snippets_header_checked(ws, cxx_override, None);
}

/// Creates a snippet and synchronously updates `snippets.h` when starter code is provided.
pub fn create_snippet_with_header_sync(
    ws: &Workspace,
    slug: &str,
    meta: &SnippetMeta,
    code: Option<&str>,
    notes: Option<&str>,
    cxx_override: Option<&Path>,
) -> xcpc_storage::Result<SnippetDetail> {
    let detail = ws.create_snippet(slug, meta, code, notes)?;
    if code.is_some() {
        sync_snippets_header(ws, cxx_override);
    }
    Ok(detail)
}

/// Deletes a snippet and synchronously updates `snippets.h`.
pub fn delete_snippet_with_header_sync(
    ws: &Workspace,
    slug: &str,
    cxx_override: Option<&Path>,
) -> xcpc_storage::Result<()> {
    ws.delete_snippet(slug)?;
    sync_snippets_header(ws, cxx_override);
    Ok(())
}

/// Verifies a single snippet, a snippet plus its downstream dependents, or all snippets.
pub fn verify_snippets(
    ws: &Workspace,
    mode: SnippetVerifyMode<'_>,
    opts: &SnippetVerifyOptions,
) -> Result<Vec<SnippetVerifyReport>, JudgeError> {
    match mode {
        SnippetVerifyMode::Single(s) => verify_snippet(ws, s, opts).map(|r| vec![r]),
        SnippetVerifyMode::Cascade(s) => verify_snippet_cascade(ws, s, opts),
        SnippetVerifyMode::All => verify_all_snippets(ws, opts),
    }
}

/// Bundles a workspace snippet and all its transitive local `#include "..."` dependencies.
pub fn bundle_snippet(
    ws: &Workspace,
    slug: &str,
    opts: &BundleOptions,
) -> xcpc_storage::Result<BundleResult> {
    ws.bundle_snippet(slug, opts)
}

/// Bundles a local C++ file with optional workspace `snippets/` search path.
pub fn bundle_local_file(
    ws: Option<&Workspace>,
    path: &Path,
    opts: &BundleOptions,
) -> xcpc_storage::Result<BundleResult> {
    xcpc_storage::bundle_local_file(ws, path, opts)
}

/// Lists all TRD summaries in the workspace.
pub fn list_trd_summaries(ws: &Workspace) -> xcpc_storage::Result<Vec<TrdSummary>> {
    ws.list_trd_summaries()
}

/// Loads a TRD detail along with its preflight issues.
pub fn load_trd_with_preflight(
    ws: &Workspace,
    id: &str,
    cxx_override: Option<&Path>,
) -> xcpc_storage::Result<(TrdDetail, Vec<TrdPreflightIssue>)> {
    let trd = ws.load_trd(id)?;
    let statuses = if trd.meta.frozen {
        BTreeMap::new()
    } else {
        all_snippet_verify_statuses_with_cxx(ws, cxx_override).unwrap_or_default()
    };
    let preflight = ws.preflight_trd(id, &statuses)?;
    Ok((trd, preflight))
}

/// Creates or updates a TRD's chapters and metadata.
pub fn compose_trd(
    ws: &Workspace,
    id: &str,
    chapters: &[TrdChapter],
    patch: Option<&TrdMetaPatch>,
) -> xcpc_storage::Result<TrdDetail> {
    ws.compose_trd(id, chapters, patch)
}

/// Validates, compiles snapshot PDF, and freezes a TRD into `trds/<id>/snapshot/`.
pub fn freeze_trd_with_pdf(
    ws: &Workspace,
    engine: &mut xcpc_engine::Engine,
    id: &str,
    strict: bool,
    cxx_override: Option<&Path>,
) -> xcpc_storage::Result<(Option<TrdFreezeResult>, publish::Report)> {
    let statuses = all_snippet_verify_statuses_with_cxx(ws, cxx_override).unwrap_or_default();
    publish::freeze_trd_with_pdf(ws, engine, id, strict, &statuses)
}

/// Computes the diff between a frozen TRD snapshot and live workspace snippets.
pub fn diff_trd_for_unfreeze(ws: &Workspace, id: &str) -> xcpc_storage::Result<TrdUnfreezeDiff> {
    ws.diff_trd_for_unfreeze(id)
}

/// Unfreezes a TRD.
pub fn unfreeze_trd(ws: &Workspace, id: &str) -> xcpc_storage::Result<TrdDetail> {
    ws.unfreeze_trd(id)
}

/// Runs TRD preflight (with snippet verification statuses) and Typst compilation check.
pub fn check_trd_with_verify(
    ws: &Workspace,
    engine: &mut xcpc_engine::Engine,
    id: &str,
    cxx_override: Option<&Path>,
) -> xcpc_storage::Result<publish::Report> {
    let statuses = all_snippet_verify_statuses_with_cxx(ws, cxx_override).unwrap_or_default();
    let (_, _, report) = publish::check_trd(ws, engine, id, &statuses)?;
    Ok(report)
}

/// Compiles a TRD to PDF bytes and returns `(pdf_bytes, converted_doc, report, default_rel_path)`.
pub fn compile_trd_pdf_bytes(
    ws: &Workspace,
    engine: &mut xcpc_engine::Engine,
    id: &str,
) -> xcpc_storage::Result<(
    Option<Vec<u8>>,
    xcpc_convert::Document,
    publish::Report,
    String,
)> {
    let (pdf_bytes, doc, report) = publish::compile_trd_pdf_bytes(ws, engine, id)?;
    let default_rel = publish::default_trd_output(ws, id);
    Ok((pdf_bytes, doc, report, default_rel))
}

/// Compiles a TRD into a rendered [`xcpc_engine::Compiled`] for page PNG rendering.
pub fn compile_trd(
    ws: &Workspace,
    engine: &mut xcpc_engine::Engine,
    id: &str,
) -> xcpc_storage::Result<(
    Option<xcpc_engine::Compiled>,
    xcpc_convert::Document,
    publish::Report,
)> {
    publish::compile_trd(ws, engine, id)
}

impl State {
    pub fn snippet_verify_options(&self, force: bool) -> SnippetVerifyOptions {
        let (cxx_override, mirror_url, local_repo_path) = {
            let core = self.session.core.lock().unwrap();
            (
                core.prefs
                    .app
                    .cxx_override
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from),
                core.prefs.app.library_checker_mirror_url.clone(),
                core.prefs.app.library_checker_local_repo_path.clone(),
            )
        };
        SnippetVerifyOptions {
            cxx_override,
            cache_dir: None,
            library_checker: LibraryCheckerConfig {
                mirror_url,
                local_repo_path,
            },
            jobs: None,
            force,
        }
    }

    pub fn set_library_checker_config(
        &self,
        mirror_url: Option<String>,
        local_repo_path: Option<String>,
    ) -> ActionResult {
        let mut core = self.session.core.lock().unwrap();
        core.prefs
            .set_library_checker_config(mirror_url.as_deref(), local_repo_path.as_deref());
        core.prefs.persist(self.data_dir.as_deref());
        ActionResult::ok()
    }

    // ---- Snippets ----------------------------------------------------------------------

    pub fn list_snippets(&self) -> SnippetListResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return SnippetListResultJs::err("no_workspace", "no workspace open");
        };
        let cxx_override = self.cxx_override();
        let entries = match list_snippets_with_status(&ws, cxx_override.as_deref()) {
            Ok(list) => list,
            Err(e) => return SnippetListResultJs::err(e.code(), e.human_message()),
        };
        let reverse_refs = ws.all_snippet_reverse_refs().unwrap_or_default();

        let mut tags = std::collections::BTreeSet::new();
        let mut items = Vec::with_capacity(entries.len());
        for (s, status) in entries {
            for tag in &s.tags {
                tags.insert(tag.clone());
            }
            let refs = reverse_refs.get(&s.slug).cloned().unwrap_or_default();
            items.push(SnippetSummaryItemJs::from_core(s, status, refs));
        }

        let tags_vec: Vec<String> = tags.into_iter().collect();
        SnippetListResultJs::ok(SnippetListPayloadJs {
            snippets: items,
            tags: tags_vec,
        })
    }

    pub fn load_snippet(&self, slug: &str) -> SnippetDetailResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return SnippetDetailResultJs::err("no_workspace", "no workspace open");
        };
        let cxx_override = self.cxx_override();
        let (detail, status, report) =
            match load_snippet_with_verify(&ws, slug, cxx_override.as_deref()) {
                Ok(v) => v,
                Err(e) => return SnippetDetailResultJs::err(e.code(), e.human_message()),
            };
        let report = report.map(SnippetVerifyReportJs::from);
        let notes_render = detail
            .notes
            .as_ref()
            .map(|n| FeedRenderDocJs::from(xcpc_info::render_note_markdown(&n.text)));
        SnippetDetailResultJs::ok(SnippetDetailPayloadJs {
            detail: SnippetDetailJs::from(detail),
            status: status.as_str().to_owned(),
            report,
            notes_render,
        })
    }

    fn spawn_sync_snippets_header(&self, ws: xcpc_storage::Workspace) {
        let cxx = self
            .session
            .core
            .lock()
            .unwrap()
            .prefs
            .app
            .cxx_override
            .clone()
            .map(std::path::PathBuf::from);
        let _ = std::thread::Builder::new()
            .name("xcpc-snippets-header".into())
            .spawn(move || {
                sync_snippets_header(&ws, cxx.as_deref());
            });
    }

    pub fn suggest_snippet_slug(&self, title: &str) -> String {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let existing: std::collections::HashSet<String> = ws
            .as_ref()
            .and_then(|w| w.list_snippets().ok())
            .map(|list| list.into_iter().collect())
            .unwrap_or_default();
        xcpc_domain::generate_unique_slug(title, "snippet", |cand| existing.contains(cand))
    }

    pub fn create_snippet(
        &self,
        slug: &str,
        meta: SnippetMetaJs,
        code: Option<&str>,
        notes: Option<&str>,
    ) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let meta = SnippetMeta::from(meta);
        let effective_slug = if slug.trim().is_empty() {
            let existing: std::collections::HashSet<String> = ws
                .list_snippets()
                .map(|list| list.into_iter().collect())
                .unwrap_or_default();
            xcpc_domain::generate_unique_slug(&meta.title, "snippet", |cand| {
                existing.contains(cand)
            })
        } else {
            slug.trim().to_owned()
        };
        match ws.create_snippet(&effective_slug, &meta, code, notes) {
            Ok(_) => {
                self.invalidate_cache();
                if code.is_some() {
                    self.spawn_sync_snippets_header(ws);
                }
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn update_snippet_meta(&self, slug: &str, patch: SnippetMetaPatchJs) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let patch = SnippetMetaPatch::from(patch);
        match ws.update_snippet_meta(slug, &patch) {
            Ok(_) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn write_snippet_file(&self, slug: &str, file_name: &str, content: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let mut files = BTreeMap::new();
        files.insert(file_name.to_owned(), content.to_owned());
        match ws.write_snippet_files(slug, &files) {
            Ok(_) => {
                self.invalidate_cache();
                if file_name == "code.hpp" {
                    self.spawn_sync_snippets_header(ws);
                }
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn delete_snippet(&self, slug: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.delete_snippet(slug) {
            Ok(()) => {
                self.invalidate_cache();
                self.spawn_sync_snippets_header(ws);
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn start_snippet_verify(
        &self,
        mode: &str,
        slug: Option<String>,
        force: bool,
    ) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let opts = self.snippet_verify_options(force);
        let slot = Arc::clone(&self.jobs.snippet_verify);
        let mode_str = mode.to_owned();

        let seq = {
            let mut guard = slot.lock().unwrap();
            if guard.running {
                return ActionResult::err("busy", "verification already running");
            }
            guard.seq = guard.seq.wrapping_add(1);
            guard.running = true;
            guard.mode = mode_str.clone();
            guard.target = slug.clone();
            guard.completed = 0;
            guard.total = 0;
            guard.reports.clear();
            guard.error = None;
            guard.error_code = None;
            guard.seq
        };

        std::thread::spawn(move || {
            let res: Result<Vec<SnippetVerifyReport>, (Option<String>, String)> =
                match mode_str.as_str() {
                    "single" => match slug.as_deref() {
                        Some(s) => verify_snippets(&ws, SnippetVerifyMode::Single(s), &opts)
                            .map_err(format_judge_verify_error),
                        None => Err((None, "缺少模板标识名".into())),
                    },
                    "cascade" => match slug.as_deref() {
                        Some(s) => verify_snippets(&ws, SnippetVerifyMode::Cascade(s), &opts)
                            .map_err(format_judge_verify_error),
                        None => Err((None, "缺少模板标识名".into())),
                    },
                    _ => verify_snippets(&ws, SnippetVerifyMode::All, &opts)
                        .map_err(format_judge_verify_error),
                };

            let mut guard = slot.lock().unwrap();
            if guard.seq != seq {
                return;
            }
            guard.running = false;
            match res {
                Ok(reports) => {
                    guard.completed = reports.len() as u32;
                    guard.total = reports.len() as u32;
                    guard.reports = reports;
                }
                Err((code, err)) => {
                    guard.error_code = code;
                    guard.error = Some(err);
                }
            }
        });

        ActionResult::ok()
    }

    pub fn snippet_verify_status(&self) -> SnippetVerifyJobResultJs {
        let guard = self.jobs.snippet_verify.lock().unwrap();
        SnippetVerifyJobResultJs::ok(SnippetVerifyJobStateJs {
            seq: guard.seq,
            running: guard.running,
            mode: guard.mode.clone(),
            target: guard.target.clone(),
            completed: guard.completed,
            total: guard.total,
            reports: guard
                .reports
                .iter()
                .cloned()
                .map(SnippetVerifyReportJs::from)
                .collect(),
            error: guard.error.clone(),
            error_code: guard.error_code.clone(),
        })
    }

    // ---- Bundler -----------------------------------------------------------------------

    pub fn bundle_snippet(&self, slug: &str, compact: bool) -> BundleSnippetResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return BundleSnippetResultJs::err("no_workspace", "no workspace open");
        };
        let opts = BundleOptions {
            include_dirs: Vec::new(),
            compact,
            include_boundary_comments: !compact,
        };
        match bundle_snippet(&ws, slug, &opts) {
            Ok(res) => BundleSnippetResultJs::ok(BundleResultJs::from(res)),
            Err(e) => BundleSnippetResultJs::err(e.code(), e.human_message()),
        }
    }

    pub fn bundle_local_file(
        &self,
        path: &str,
        include_dirs: Vec<String>,
        compact: bool,
    ) -> BundleSnippetResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return BundleSnippetResultJs::err("no_workspace", "no workspace open");
        };
        let opts = BundleOptions {
            include_dirs,
            compact,
            include_boundary_comments: !compact,
        };
        match bundle_local_file(Some(&ws), std::path::Path::new(path), &opts) {
            Ok(res) => BundleSnippetResultJs::ok(BundleResultJs::from(res)),
            Err(e) => BundleSnippetResultJs::err(e.code(), e.human_message()),
        }
    }

    // ---- TRDs --------------------------------------------------------------------------

    pub fn list_trds(&self) -> TrdListResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return TrdListResultJs::err("no_workspace", "no workspace open");
        };
        let ids = match ws.list_trds() {
            Ok(list) => list,
            Err(e) => return TrdListResultJs::err(e.code(), e.human_message()),
        };
        let mut items = Vec::with_capacity(ids.len());
        for id in ids {
            let trd = match ws.load_trd(&id) {
                Ok(t) => t,
                Err(e) => return TrdListResultJs::err(e.code(), e.human_message()),
            };
            let item_count: usize = trd.meta.chapters.iter().map(|c| c.items.len()).sum();
            items.push(TrdSummaryItemJs {
                id: trd.id,
                name: trd.meta.name,
                author: trd.meta.author,
                date: trd.meta.date,
                template: trd.meta.template,
                frozen: trd.meta.frozen,
                archived: trd.meta.archived,
                chapter_count: u32::try_from(trd.meta.chapters.len()).unwrap_or(u32::MAX),
                item_count: u32::try_from(item_count).unwrap_or(u32::MAX),
                chapters: trd
                    .meta
                    .chapters
                    .into_iter()
                    .map(TrdChapterJs::from)
                    .collect(),
            });
        }
        TrdListResultJs::ok(items)
    }

    pub fn load_trd(&self, id: &str) -> TrdDetailResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return TrdDetailResultJs::err("no_workspace", "no workspace open");
        };
        let cxx_override = self.cxx_override();
        let (detail, preflight) = match load_trd_with_preflight(&ws, id, cxx_override.as_deref()) {
            Ok(v) => v,
            Err(e) => return TrdDetailResultJs::err(e.code(), e.human_message()),
        };
        let preflight = preflight
            .into_iter()
            .map(TrdPreflightIssueJs::from)
            .collect();
        let local_template_json = if detail.has_local_template {
            let rel = format!("trds/{id}/template.typ");
            self.inspect_local_template_cached(&ws, &rel, |engine| {
                publish::inspect_trd_template(&ws, engine, id)
            })
            .and_then(|tpl| serde_json::to_string(&tpl).ok())
        } else {
            None
        };
        TrdDetailResultJs::ok(TrdDetailPayloadJs {
            detail: TrdDetailJs::from(detail),
            preflight,
            local_template_json,
        })
    }

    pub fn compose_trd(
        &self,
        id: &str,
        chapters: Vec<TrdChapterJs>,
        meta_patch: Option<TrdMetaPatchJs>,
    ) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let chapters: Vec<TrdChapter> = chapters.into_iter().map(TrdChapter::from).collect();
        let patch: Option<TrdMetaPatch> = match meta_patch {
            Some(p) => match p.into_core() {
                Ok(p) => Some(p),
                Err(e) => return ActionResult::err("invalid", format!("invalid trd patch: {e}")),
            },
            None => None,
        };
        match ws.compose_trd(id, &chapters, patch.as_ref()) {
            Ok(_) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn update_trd_meta(&self, id: &str, patch: TrdMetaPatchJs) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let patch = match patch.into_core() {
            Ok(p) => p,
            Err(e) => return ActionResult::err("invalid", format!("invalid trd patch: {e}")),
        };
        match ws.update_trd_meta(id, &patch) {
            Ok(_) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn delete_trd(&self, id: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.delete_trd(id) {
            Ok(()) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn set_trd_archived(&self, id: &str, archived: bool) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.set_trd_archived(id, archived) {
            Ok(_) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn export_trd_pdf(&self, id: &str) -> WorkspaceFile {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return WorkspaceFile {
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        let rel_path = publish::default_trd_output(&ws, id);
        let fail = |error: String| WorkspaceFile {
            path: rel_path.clone(),
            error: Some(error),
            ..Default::default()
        };
        if ws.is_read_only() {
            return fail(xcpc_storage::Error::ReadOnly.to_string());
        }
        if let Err(e) = ws.check_writable(&rel_path) {
            return fail(e.to_string());
        }
        let compiled_res = {
            let mut compiler = self.render.compiler.lock().unwrap();
            compiler.sync_root(&ws);
            publish::compile_trd(&ws, &mut compiler.engine, id)
        };
        let (compiled, _doc, report) = match compiled_res {
            Ok(r) => r,
            Err(e) => return fail(e.to_string()),
        };
        let Some(compiled) = compiled.filter(|_| report.ok) else {
            let err = report
                .diagnostics
                .iter()
                .find(|d| d.is_error())
                .map(|d| d.message.clone())
                .unwrap_or_else(|| "导出失败".into());
            return fail(err);
        };
        let pdf_bytes = match compiled.pdf() {
            Ok(bytes) => bytes,
            Err(errs) => {
                let err = errs
                    .first()
                    .map(|d| d.message.clone())
                    .unwrap_or_else(|| "导出失败".into());
                return fail(err);
            }
        };
        match ws.write(&rel_path, &pdf_bytes) {
            Ok(()) => WorkspaceFile {
                path: rel_path,
                ..Default::default()
            },
            Err(e) => fail(e.to_string()),
        }
    }

    pub fn trd_export_status(&self, id: &str) -> PdfFreshnessJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return PdfFreshnessJs::default();
        };
        let rel_path = publish::default_trd_output(&ws, id);
        let abs = ws.root().join(&rel_path);
        let exists = abs.is_file();
        PdfFreshnessJs {
            rel_path,
            abs_path: abs.display().to_string(),
            exists,
            fresh: exists,
        }
    }

    pub fn freeze_trd(&self, id: &str, strict: bool) -> FreezeTrdResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return FreezeTrdResultJs::err("no_workspace", "no workspace open");
        };
        let cxx_override = self.cxx_override();
        let statuses =
            all_snippet_verify_statuses_with_cxx(&ws, cxx_override.as_deref()).unwrap_or_default();
        let prepared = {
            let mut compiler = self.render.compiler.lock().unwrap();
            compiler.sync_root(&ws);
            publish::prepare_freeze_trd(&ws, &mut compiler.engine, id, strict, &statuses)
        };
        match prepared.and_then(|p| publish::commit_freeze_trd(&ws, p, &statuses)) {
            Ok((Some(res), _report)) => {
                self.invalidate_cache();
                FreezeTrdResultJs::ok(TrdFreezePayloadJs::from(res))
            }
            Ok((None, report)) => {
                let err = report
                    .diagnostics
                    .iter()
                    .find(|d| d.is_error())
                    .map(|d| d.message.clone())
                    .unwrap_or_else(|| "定稿失败".into());
                FreezeTrdResultJs::err("compile_error", err)
            }
            Err(e) => FreezeTrdResultJs::err(e.code(), e.human_message()),
        }
    }

    pub fn diff_trd_for_unfreeze(&self, id: &str) -> TrdUnfreezeDiffResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return TrdUnfreezeDiffResultJs::err("no_workspace", "no workspace open");
        };
        match ws.diff_trd_for_unfreeze(id) {
            Ok(diff) => TrdUnfreezeDiffResultJs::ok(TrdUnfreezeDiffJs::from(diff)),
            Err(e) => TrdUnfreezeDiffResultJs::err(e.code(), e.human_message()),
        }
    }

    pub fn unfreeze_trd(&self, id: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.unfreeze_trd(id) {
            Ok(_) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn list_trd_templates_json(&self) -> String {
        let presets = xcpc_engine::list_presets_by_kind(TemplateKind::Trd);
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return serde_json::to_string(&serde_json::json!({
                "default": "trd-compact",
                "templates": [],
                "presets": presets,
                "fonts": [],
            }))
            .unwrap_or_else(|_| "{}".into());
        };
        let root = ws.root().to_path_buf();
        let fingerprint = crate::state::template_files_fingerprint(&root);
        let cached = {
            let guard = self.render.trd_templates_cache.lock().unwrap();
            guard
                .as_ref()
                .filter(|c| c.root == root && c.fingerprint == fingerprint)
                .map(|c| (c.templates.clone(), c.fonts.clone()))
        };
        let (templates, fonts) = match cached {
            Some(hit) => hit,
            None => {
                let (templates, fonts) = {
                    let mut engine = self.render.math_engine.lock().unwrap();
                    engine.set_root(Some(root.clone()));
                    engine.reset_files();
                    let templates =
                        publish::list_templates_by_kind(&ws, &engine, TemplateKind::Trd);
                    let mut fonts: Vec<String> = engine
                        .font_families()
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect();
                    fonts.sort();
                    fonts.dedup();
                    (templates, fonts)
                };
                *self.render.trd_templates_cache.lock().unwrap() =
                    Some(crate::state::TemplatesCache {
                        root,
                        fingerprint,
                        templates: templates.clone(),
                        fonts: fonts.clone(),
                    });
                (templates, fonts)
            }
        };
        serde_json::to_string(&serde_json::json!({
            "default": "trd-compact",
            "templates": templates,
            "presets": presets,
            "fonts": fonts,
        }))
        .unwrap_or_else(|_| "{}".into())
    }
}

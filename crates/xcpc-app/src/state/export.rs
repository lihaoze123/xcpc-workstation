//! PDF export & freshness tracking, Polygon import, OJ package export, and async batch export.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Instant, SystemTime};

use xcpc_convert::publish::{self, Kind, MergedBookOptions, Target};
use xcpc_domain::{Language, check_id};
use xcpc_engine::{Engine, FontOptions};
use xcpc_storage::{Workspace, WorkspaceIndex, content_hash};

use super::build::dedup_ids_preserve_order;
use super::{BatchTaskSlot, ExportRecord, State};
use crate::cache::CachedSnapshot;
use crate::types::{
    BatchExportRequestJs, BatchStartResultJs, BatchTaskEventJs, BatchTaskItemJs,
    ExportBookStatusJs, ExportOjResultJs, PdfFreshnessJs, PolygonImportResultJs, PreviewRequest,
    WorkspaceFile, first_error,
};

impl State {
    pub fn export(&self, request: &PreviewRequest) -> WorkspaceFile {
        let target = request.target();
        let kind = request.kind();
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let path = match ws.as_ref() {
            Some(ws) => publish::default_output(ws, &target, kind),
            None => publish::default_output_for_title(&target, kind, None),
        };
        let fail = |error: String| WorkspaceFile {
            path: path.clone(),
            error: Some(error),
            ..Default::default()
        };

        let Some(ws) = ws else {
            return fail("当前未打开工作区，无法导出 PDF。请先打开或新建工作区。".into());
        };

        // Compile (or reuse cached `Arc<Compiled>`) under `compiler` lock, then drop
        // the lock before PDF serialization and disk writes.
        let cxx_override = self.cxx_override();
        let (compiled, doc_source) = {
            let mut compiler = self.render.compiler.lock().unwrap();
            compiler.sync_root(&ws);
            let rev = self.revision();

            if let Some(cached) = compiler
                .cached
                .as_ref()
                .filter(|c| c.matches_request(request, rev) && c.report.ok)
            {
                (Arc::clone(&cached.compiled), cached.doc.source.clone())
            } else {
                compiler.cached = None;
                *self.render.snapshot.lock().unwrap() = None;
                let baseline_rev = self.render.contest_baseline_rev.load(Ordering::Acquire);
                let (compiled, doc, report) = match compiler.compile(
                    &ws,
                    request,
                    cxx_override.as_deref(),
                    rev,
                    baseline_rev,
                ) {
                    Ok(r) => r,
                    Err(e) => return fail(e),
                };
                let (Some(compiled), Some(doc)) = (compiled.filter(|_| report.ok), doc) else {
                    return fail(first_error(&report).unwrap_or_default());
                };
                (Arc::new(compiled), doc.source)
            }
        };

        let pdf = match compiled.pdf() {
            Ok(pdf) => pdf,
            Err(e) => {
                return fail(e.first().map(|d| d.message.clone()).unwrap_or_default());
            }
        };

        match ws.write(&path, &pdf) {
            Ok(()) => {
                let abs_path = ws.root().join(&path);
                let pdf_meta = std::fs::metadata(&abs_path).ok();
                let pdf_len = pdf_meta.as_ref().map_or(pdf.len() as u64, |m| m.len());
                let pdf_mtime = pdf_meta.and_then(|m| m.modified().ok());
                if let Some(fingerprint) =
                    compute_book_fingerprint(&ws, &target, kind, Some(doc_source.as_str()))
                {
                    self.session.core.lock().unwrap().exports.insert(
                        (target, kind),
                        ExportRecord {
                            fingerprint,
                            pdf_len,
                            pdf_mtime,
                        },
                    );
                }
                WorkspaceFile {
                    path: abs_path.display().to_string(),
                    ..Default::default()
                }
            }
            Err(e) => fail(e.to_string()),
        }
    }

    /// Computes independent PDF freshness states for both `statements` and `editorial` books
    /// of `request`'s target (in-session content fingerprint with restart `mtime` fallback).
    /// Never blocks on `compiler`.
    pub fn export_status(&self, request: &PreviewRequest) -> ExportBookStatusJs {
        let _span = xcpc_trace::span_with("desktop", "export_status", || {
            serde_json::json!({
                "target": request.target,
                "id": request.id,
            })
        });
        let target = request.target();
        let (ws, stmt_rec, ed_rec) = {
            let core = self.session.core.lock().unwrap();
            (
                core.workspace.clone(),
                core.exports
                    .get(&(target.clone(), Kind::Statements))
                    .cloned(),
                core.exports
                    .get(&(target.clone(), Kind::Editorial))
                    .cloned(),
            )
        };
        let rev = self.revision();
        let snap = {
            let guard = self.render.snapshot.lock().unwrap();
            guard.as_ref().filter(|s| s.revision == rev).cloned()
        };
        ExportBookStatusJs {
            statements: book_freshness(
                ws.as_ref(),
                stmt_rec.as_ref(),
                snap.as_deref(),
                &target,
                Kind::Statements,
                request,
            ),
            editorial: book_freshness(
                ws.as_ref(),
                ed_rec.as_ref(),
                snap.as_deref(),
                &target,
                Kind::Editorial,
                request,
            ),
        }
    }

    // ---- Phase 3B: Polygon import & OJ package export ----------------------------------

    /// Fast pre-check before opening the native file picker for Polygon ZIP import.
    pub fn validate_polygon_import_writable(&self) -> Result<(), (String, String, String)> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return Err((
                "no_workspace".into(),
                "没有打开的工作区".into(),
                "no workspace open".into(),
            ));
        };
        if ws.is_read_only() {
            return Err((
                "read_only".into(),
                "工作区以只读方式打开，无法导入。".into(),
                "workspace is read-only".into(),
            ));
        }
        Ok(())
    }

    /// Imports a Polygon single-problem or contest ZIP into the open workspace, refreshing
    /// the in-memory index and invalidating preview caches on success.
    pub fn import_polygon(
        &self,
        zip_path: &Path,
        target_id: Option<String>,
    ) -> PolygonImportResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return polygon_import_err("no_workspace", "没有打开的工作区", "no workspace open");
        };
        if ws.is_read_only() {
            return polygon_import_err(
                "read_only",
                "工作区以只读方式打开，无法导入。",
                "workspace is read-only",
            );
        }

        let archive_kind = match xcpc_packages::detect_archive_kind(zip_path) {
            Ok(kind) => kind,
            Err(err) => return polygon_import_pkg_err(err),
        };
        let target_id = target_id.filter(|s| !s.trim().is_empty());

        match archive_kind {
            xcpc_packages::DetectedArchiveKind::Xcpc => {
                self.import_xcpc_archive(&ws, zip_path, target_id)
            }
            xcpc_packages::DetectedArchiveKind::Unknown => polygon_import_err(
                "invalid_format",
                "无法识别压缩包格式：未找到 XCPC 题包清单（xcpc-package.toml）或 Polygon 描述文件（problem.xml / contest.xml）。",
                "unrecognized ZIP package format",
            ),
            _ => self.import_polygon_archive(&ws, zip_path, target_id),
        }
    }

    fn refresh_index_after_import(&self, ws: &Workspace) {
        if let Ok(new_index) = WorkspaceIndex::scan(ws) {
            let mut core = self.session.core.lock().unwrap();
            if core
                .workspace
                .as_ref()
                .is_some_and(|w| w.root() == ws.root())
            {
                core.index = new_index;
            }
        }
        self.invalidate_cache();
    }

    fn import_xcpc_archive(
        &self,
        ws: &Workspace,
        zip_path: &Path,
        target_id: Option<String>,
    ) -> PolygonImportResultJs {
        let opts = xcpc_packages::ImportXcpcOptions {
            target_id,
            ..Default::default()
        };
        match xcpc_packages::import_xcpc_package(ws, zip_path, &opts) {
            Ok(res) => {
                self.refresh_index_after_import(ws);
                let (kind, id, title) = match res.kind {
                    xcpc_packages::XcpcPackageKind::Contest => {
                        let cid = res.contest_id.unwrap_or_default();
                        let name = ws
                            .load_contest(&cid)
                            .map(|c| c.meta.name)
                            .unwrap_or_else(|_| cid.clone());
                        ("contest".to_owned(), cid, name)
                    }
                    xcpc_packages::XcpcPackageKind::Problem => {
                        let first = res.problems.first();
                        let pid = first.map(|p| p.id.clone()).unwrap_or_default();
                        let ptitle = first
                            .map(|p| p.title.clone())
                            .unwrap_or_else(|| pid.clone());
                        ("problem".to_owned(), pid, ptitle)
                    }
                };
                PolygonImportResultJs {
                    ok: true,
                    cancelled: false,
                    kind,
                    id,
                    title,
                    problem_ids: res.problems.into_iter().map(|p| p.id).collect(),
                    warnings: res.warnings.into_iter().map(Into::into).collect(),
                    error: None,
                    code: None,
                    detail: None,
                }
            }
            Err(err) => polygon_import_pkg_err(err),
        }
    }

    fn import_polygon_archive(
        &self,
        ws: &Workspace,
        zip_path: &Path,
        target_id: Option<String>,
    ) -> PolygonImportResultJs {
        let opts = xcpc_packages::PolygonImportOptions {
            target_id,
            ..Default::default()
        };
        match xcpc_packages::import_polygon(ws, zip_path, &opts) {
            Ok(res) => {
                self.refresh_index_after_import(ws);
                let (kind, id, title) = match res.kind {
                    xcpc_packages::PolygonImportKind::Contest => {
                        let cid = res.contest_id.unwrap_or_default();
                        let name = ws
                            .load_contest(&cid)
                            .map(|c| c.meta.name)
                            .unwrap_or_else(|_| cid.clone());
                        ("contest".to_owned(), cid, name)
                    }
                    xcpc_packages::PolygonImportKind::Problem => {
                        let first = res.problems.first();
                        let pid = first.map(|p| p.id.clone()).unwrap_or_default();
                        let ptitle = first
                            .map(|p| p.title.clone())
                            .unwrap_or_else(|| pid.clone());
                        ("problem".to_owned(), pid, ptitle)
                    }
                };
                PolygonImportResultJs {
                    ok: true,
                    cancelled: false,
                    kind,
                    id,
                    title,
                    problem_ids: res.problems.into_iter().map(|p| p.id).collect(),
                    warnings: res.warnings.into_iter().map(Into::into).collect(),
                    error: None,
                    code: None,
                    detail: None,
                }
            }
            Err(err) => polygon_import_pkg_err(err),
        }
    }

    /// Exports an XCPC native package (`"xcpc"`), DOMjudge (`"domjudge"`), or Hydro (`"hydro"`)
    /// package into `build/packages/` inside the open workspace.
    pub fn export_oj_package(&self, format: &str, target: &str, id: &str) -> ExportOjResultJs {
        let export_target = match target {
            "problem" => xcpc_packages::ExportTarget::Problem(id.to_owned()),
            "contest" => xcpc_packages::ExportTarget::Contest(id.to_owned()),
            other => {
                return export_oj_err(
                    format,
                    "invalid_format",
                    format!("不支持的导出目标：{other}"),
                    format!("unsupported export target: {other:?}"),
                );
            }
        };

        if format.trim().eq_ignore_ascii_case("xcpc") {
            return self.export_xcpc_archive(&export_target, id);
        }

        let Some(fmt) = xcpc_packages::OjFormat::parse(format) else {
            return export_oj_err(
                format,
                "invalid_format",
                format!("不支持的导出格式：{format}"),
                format!("unsupported OJ format: {format:?}"),
            );
        };
        self.export_oj_archive(fmt, &export_target)
    }

    fn export_xcpc_archive(
        &self,
        export_target: &xcpc_packages::ExportTarget,
        id: &str,
    ) -> ExportOjResultJs {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return export_oj_err(
                "xcpc",
                "no_workspace",
                "没有打开的工作区",
                "no workspace open",
            );
        };
        let output_path = ws
            .root()
            .join("build")
            .join("packages")
            .join(format!("{id}.xcpc.zip"));
        let opts = xcpc_packages::ExportXcpcOptions {
            output_path: output_path.clone(),
        };
        match xcpc_packages::export_xcpc_package(&ws, export_target, &opts) {
            Ok(res) => {
                let paths: Vec<String> = res.artifacts.into_iter().map(|a| a.zip_path).collect();
                let reveal_path = paths
                    .first()
                    .cloned()
                    .unwrap_or_else(|| output_path.display().to_string());
                ExportOjResultJs {
                    ok: true,
                    format: "xcpc".to_owned(),
                    paths,
                    reveal_path,
                    warnings: res.warnings.into_iter().map(Into::into).collect(),
                    error: None,
                    code: None,
                    detail: None,
                }
            }
            Err(err) => export_oj_err("xcpc", err.code(), err.human_message(), err.to_string()),
        }
    }

    fn export_oj_archive(
        &self,
        fmt: xcpc_packages::OjFormat,
        export_target: &xcpc_packages::ExportTarget,
    ) -> ExportOjResultJs {
        let fmt_str = fmt.as_str();
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return export_oj_err(
                fmt_str,
                "no_workspace",
                "没有打开的工作区",
                "no workspace open",
            );
        };
        let packages_dir = ws.root().join("build").join("packages");
        let output_path = match export_target {
            xcpc_packages::ExportTarget::Problem(slug) => {
                packages_dir.join(format!("{slug}-{fmt_str}.zip"))
            }
            xcpc_packages::ExportTarget::Contest(cid) => {
                packages_dir.join(format!("{cid}-{fmt_str}"))
            }
        };
        let font_options = self
            .render
            .compiler
            .lock()
            .unwrap()
            .engine
            .font_options()
            .clone();
        let opts = xcpc_packages::ExportOjOptions {
            format: fmt,
            output_path: output_path.clone(),
            force: false,
            language: None,
            plugin_mounts: self.list_plugin_template_mounts(),
            font_options: Some(font_options),
        };
        match xcpc_packages::export_oj_package(&ws, export_target, &opts) {
            Ok(res) => {
                let paths: Vec<String> = res.artifacts.into_iter().map(|a| a.zip_path).collect();
                let reveal_path = match export_target {
                    xcpc_packages::ExportTarget::Contest(_) => output_path.display().to_string(),
                    xcpc_packages::ExportTarget::Problem(_) => paths
                        .first()
                        .cloned()
                        .unwrap_or_else(|| output_path.display().to_string()),
                };
                ExportOjResultJs {
                    ok: true,
                    format: fmt_str.to_owned(),
                    paths,
                    reveal_path,
                    warnings: res.warnings.into_iter().map(Into::into).collect(),
                    error: None,
                    code: None,
                    detail: None,
                }
            }
            Err(err) => export_oj_err(fmt_str, err.code(), err.human_message(), err.to_string()),
        }
    }

    pub fn start_batch_export(self: &Arc<Self>, req: BatchExportRequestJs) -> BatchStartResultJs {
        let unique_ids = dedup_ids_preserve_order(&req.problem_ids);
        if unique_ids.is_empty() {
            return BatchStartResultJs::err("invalid_argument", "请至少选择一道题目。");
        }
        let (export_mode, kind) = match parse_batch_export_mode(&req.format) {
            Ok(v) => v,
            Err(err) => return err,
        };

        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return BatchStartResultJs::err("no_workspace", "没有打开的工作区。");
        };
        if ws.is_read_only() {
            return BatchStartResultJs::err(
                "read_only",
                xcpc_storage::Error::ReadOnly.human_message(),
            );
        }

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<BatchTaskEventJs>();
        let my_task_id = match self.claim_batch_task_slot(
            kind,
            &unique_ids,
            cancel_flag.clone(),
            tx.clone(),
            rx,
        ) {
            Ok(id) => id,
            Err(err) => return err,
        };

        let slot_arc = self.jobs.batch_task.clone();
        let total = unique_ids.len() as u32;
        let language = req.language.as_deref().and_then(Language::parse);
        let book_kind = if req
            .book
            .as_deref()
            .is_some_and(|b| b.eq_ignore_ascii_case("editorial"))
        {
            Kind::Editorial
        } else {
            Kind::Statements
        };
        let title = req.title;
        let output_path_req = req.output_path.filter(|s| !s.trim().is_empty());
        let plugin_mounts = self.list_plugin_template_mounts();
        let font_options = self
            .render
            .compiler
            .lock()
            .unwrap()
            .engine
            .font_options()
            .clone();

        let spawned = std::thread::Builder::new()
            .name("xcpc-batch-export".into())
            .spawn(move || match export_mode {
                BatchExportMode::Oj(fmt) => run_batch_oj_export(
                    &ws,
                    fmt,
                    &unique_ids,
                    language,
                    output_path_req,
                    plugin_mounts,
                    font_options,
                    my_task_id,
                    cancel_flag,
                    &slot_arc,
                    &tx,
                ),
                BatchExportMode::MergedPdf => run_batch_merged_pdf_export(
                    &ws,
                    &unique_ids,
                    total,
                    title,
                    language,
                    book_kind,
                    output_path_req,
                    my_task_id,
                    cancel_flag,
                    &slot_arc,
                    &tx,
                ),
            });

        if let Err(e) = spawned {
            return self.fail_batch_task_spawn(my_task_id, "spawn batch export thread failed", e);
        }

        BatchStartResultJs::ok(my_task_id)
    }
}

enum BatchExportMode {
    Oj(xcpc_packages::OjFormat),
    MergedPdf,
}

fn parse_batch_export_mode(
    format: &str,
) -> Result<(BatchExportMode, &'static str), BatchStartResultJs> {
    if format.eq_ignore_ascii_case("merged_pdf") {
        return Ok((BatchExportMode::MergedPdf, "export_merged_pdf"));
    }
    if let Some(fmt) = xcpc_packages::OjFormat::parse(format) {
        let kind = match fmt {
            xcpc_packages::OjFormat::Domjudge => "export_domjudge",
            xcpc_packages::OjFormat::Hydro => "export_hydro",
        };
        return Ok((BatchExportMode::Oj(fmt), kind));
    }
    Err(BatchStartResultJs::err(
        "invalid_format",
        format!("不支持的批量导出格式：{format}"),
    ))
}

fn polygon_import_err(code: &str, error: &str, detail: &str) -> PolygonImportResultJs {
    PolygonImportResultJs {
        ok: false,
        cancelled: false,
        code: Some(code.to_owned()),
        error: Some(error.to_owned()),
        detail: Some(detail.to_owned()),
        ..Default::default()
    }
}

fn polygon_import_pkg_err(err: xcpc_packages::PackageError) -> PolygonImportResultJs {
    PolygonImportResultJs {
        ok: false,
        cancelled: false,
        error: Some(err.human_message()),
        code: Some(err.code().to_owned()),
        detail: Some(err.to_string()),
        ..Default::default()
    }
}

fn export_oj_err(
    format: &str,
    code: &str,
    error: impl Into<String>,
    detail: impl Into<String>,
) -> ExportOjResultJs {
    ExportOjResultJs {
        ok: false,
        format: format.to_owned(),
        code: Some(code.to_owned()),
        error: Some(error.into()),
        detail: Some(detail.into()),
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn run_batch_oj_export(
    ws: &Workspace,
    fmt: xcpc_packages::OjFormat,
    unique_ids: &[String],
    language: Option<Language>,
    output_path_req: Option<String>,
    plugin_mounts: Vec<xcpc_engine::PluginMount>,
    font_options: xcpc_engine::FontOptions,
    task_id: u32,
    cancel_flag: Arc<AtomicBool>,
    slot_arc: &Arc<Mutex<BatchTaskSlot>>,
    tx: &mpsc::Sender<BatchTaskEventJs>,
) {
    let started_at = Instant::now();
    let opts = xcpc_packages::ExportOjOptions {
        format: fmt,
        output_path: output_path_req.map(PathBuf::from).unwrap_or_default(),
        force: false,
        language,
        plugin_mounts,
        font_options: Some(font_options),
    };
    let slot_cb = slot_arc.clone();
    let tx_cb = tx.clone();
    let progress_cb = move |ev: xcpc_packages::BatchExportEvent| {
        let Ok(mut slot) = slot_cb.lock() else {
            return;
        };
        if slot.task_id == task_id {
            apply_batch_export_event(&mut slot, task_id, &tx_cb, ev);
        }
    };
    let result = xcpc_packages::export_oj_packages_batch(
        ws,
        unique_ids,
        &opts,
        Some(cancel_flag),
        Some(&progress_cb),
    );
    if let Ok(mut slot) = slot_arc.lock()
        && slot.task_id == task_id
    {
        finish_batch_oj_export(&mut slot, task_id, tx, started_at, result);
    }
}

fn apply_batch_export_event(
    slot: &mut BatchTaskSlot,
    task_id: u32,
    tx: &mpsc::Sender<BatchTaskEventJs>,
    ev: xcpc_packages::BatchExportEvent,
) {
    match ev {
        xcpc_packages::BatchExportEvent::ProblemStarted {
            problem_id,
            index,
            total,
        } => {
            if let Some(item) = slot
                .snapshot
                .items
                .iter_mut()
                .find(|x| x.problem_id == problem_id)
            {
                item.status = "running".to_owned();
            }
            slot.snapshot.current_problem_id = Some(problem_id.clone());
            slot.snapshot.current_phase = Some("exporting".to_owned());
            slot.snapshot.current_detail = None;
            let _ = tx.send(BatchTaskEventJs {
                kind: "problem_started".to_owned(),
                task_id,
                problem_id: Some(problem_id),
                index: index as u32,
                total: total as u32,
                phase: Some("exporting".to_owned()),
                snapshot: slot.snapshot.clone(),
                ..Default::default()
            });
        }
        xcpc_packages::BatchExportEvent::ProblemFinished { item, index, total } => {
            let problem_id = item.problem_id.clone();
            let item_js = batch_export_item_to_js(item);
            match item_js.status.as_str() {
                "exported" => slot.snapshot.succeeded += 1,
                "skipped" => slot.snapshot.skipped += 1,
                "cancelled" => slot.snapshot.cancelled_count += 1,
                _ => slot.snapshot.failed += 1,
            }
            slot.snapshot.completed += 1;
            if let Some(existing) = slot
                .snapshot
                .items
                .iter_mut()
                .find(|x| x.problem_id == problem_id)
            {
                *existing = item_js.clone();
            } else {
                slot.snapshot.items.push(item_js.clone());
            }
            let _ = tx.send(BatchTaskEventJs {
                kind: "problem_finished".to_owned(),
                task_id,
                problem_id: Some(problem_id),
                index: index as u32,
                total: total as u32,
                item: Some(item_js),
                snapshot: slot.snapshot.clone(),
                ..Default::default()
            });
        }
        xcpc_packages::BatchExportEvent::Cancelled { completed, total } => {
            slot.snapshot.cancelled = true;
            let _ = tx.send(BatchTaskEventJs {
                kind: "cancelled".to_owned(),
                task_id,
                index: completed as u32,
                total: total as u32,
                snapshot: slot.snapshot.clone(),
                ..Default::default()
            });
        }
        xcpc_packages::BatchExportEvent::AllFinished {
            exported,
            skipped,
            failed,
            cancelled,
            total,
            output_dir,
        } => {
            slot.snapshot.succeeded = exported as u32;
            slot.snapshot.skipped = skipped as u32;
            slot.snapshot.failed = failed as u32;
            slot.snapshot.cancelled_count = cancelled as u32;
            slot.snapshot.total = total as u32;
            slot.snapshot.completed = total as u32;
            slot.snapshot.output_path = Some(output_dir);
        }
    }
}

fn finish_batch_oj_export(
    slot: &mut BatchTaskSlot,
    task_id: u32,
    tx: &mpsc::Sender<BatchTaskEventJs>,
    started_at: Instant,
    result: Result<xcpc_packages::BatchExportOjResult, xcpc_packages::PackageError>,
) {
    slot.running = false;
    slot.snapshot.running = false;
    slot.cancel_flag = None;
    slot.close_tx = None;
    slot.snapshot.current_problem_id = None;
    slot.snapshot.current_phase = None;
    slot.snapshot.current_detail = None;
    slot.snapshot.elapsed_ms = started_at.elapsed().as_secs_f64() * 1000.0;
    match result {
        Ok(res) => {
            slot.snapshot.cancelled = res.cancelled;
            slot.snapshot.total = res.total as u32;
            slot.snapshot.completed = res.total as u32;
            slot.snapshot.succeeded = res.exported as u32;
            slot.snapshot.skipped = res.skipped as u32;
            slot.snapshot.failed = res.failed as u32;
            slot.snapshot.cancelled_count = res.cancelled_count as u32;
            slot.snapshot.output_path = Some(res.output_dir);
            slot.snapshot.items = res.items.into_iter().map(batch_export_item_to_js).collect();
            let _ = tx.send(BatchTaskEventJs {
                kind: "all_finished".to_owned(),
                task_id,
                index: slot.snapshot.completed,
                total: slot.snapshot.total,
                snapshot: slot.snapshot.clone(),
                ..Default::default()
            });
        }
        Err(err) => {
            let code = err.code().to_owned();
            let message = err.human_message();
            slot.snapshot.code = Some(code.clone());
            slot.snapshot.error = Some(message.clone());
            let _ = tx.send(BatchTaskEventJs {
                kind: "error".to_owned(),
                task_id,
                total: slot.snapshot.total,
                snapshot: slot.snapshot.clone(),
                error: Some(message),
                code: Some(code),
                ..Default::default()
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_batch_merged_pdf_export(
    ws: &Workspace,
    unique_ids: &[String],
    total: u32,
    title: Option<String>,
    language: Option<Language>,
    book_kind: Kind,
    output_path_req: Option<String>,
    task_id: u32,
    cancel_flag: Arc<AtomicBool>,
    slot_arc: &Arc<Mutex<BatchTaskSlot>>,
    tx: &mpsc::Sender<BatchTaskEventJs>,
) {
    let started_at = Instant::now();
    if cancel_flag.load(Ordering::Relaxed) {
        if let Ok(mut slot) = slot_arc.lock()
            && slot.task_id == task_id
        {
            mark_merged_pdf_cancelled(&mut slot, task_id, total, tx);
        }
        return;
    }

    if let Ok(mut slot) = slot_arc.lock()
        && slot.task_id == task_id
    {
        for item in &mut slot.snapshot.items {
            item.status = "running".to_owned();
        }
        slot.snapshot.current_phase = Some("compiling".to_owned());
        let first_id = unique_ids.first().cloned();
        slot.snapshot.current_problem_id = first_id.clone();
        let _ = tx.send(BatchTaskEventJs {
            kind: "problem_started".to_owned(),
            task_id,
            problem_id: first_id,
            index: 0,
            total,
            phase: Some("compiling".to_owned()),
            snapshot: slot.snapshot.clone(),
            ..Default::default()
        });
    }

    let opts = MergedBookOptions {
        title,
        language,
        kind: book_kind,
        template: None,
        cover: None,
    };
    let outcome = compile_merged_pdf_outcome(ws, unique_ids, &opts, output_path_req, &cancel_flag);
    let elapsed_ms = started_at.elapsed().as_secs_f64() * 1000.0;
    if let Ok(mut slot) = slot_arc.lock()
        && slot.task_id == task_id
    {
        finish_batch_merged_pdf_export(&mut slot, task_id, total, elapsed_ms, tx, outcome);
    }
}

fn compile_merged_pdf_outcome(
    ws: &Workspace,
    unique_ids: &[String],
    opts: &MergedBookOptions,
    output_path_req: Option<String>,
    cancel_flag: &AtomicBool,
) -> Result<(String, usize), (String, String)> {
    let mut engine = Engine::new(&FontOptions::from_env(), Some(ws.root().to_path_buf()));
    match output_path_req {
        Some(ref p) if Path::new(p).is_absolute() => {
            match publish::compile_merged_pdf_bytes(ws, &mut engine, unique_ids, opts) {
                Ok((Some(bytes), report, _)) => {
                    if cancel_flag.load(Ordering::Relaxed) {
                        Err(("cancelled".to_owned(), "任务已取消".to_owned()))
                    } else {
                        let dest = Path::new(p);
                        if let Some(parent) = dest.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        match xcpc_storage::write_atomic(dest, &bytes) {
                            Ok(()) => Ok((dest.display().to_string(), report.pages.unwrap_or(0))),
                            Err(e) => Err(("io".to_owned(), format!("写入 PDF 失败：{e}"))),
                        }
                    }
                }
                Ok((None, report, _)) => Err((
                    "pdf_compile_failed".to_owned(),
                    first_error(&report).unwrap_or_else(|| "合并 PDF 编译失败".to_owned()),
                )),
                Err(e) => Err((e.code().to_owned(), e.human_message())),
            }
        }
        other => {
            let rel_opt = other.as_deref().map(Path::new);
            match publish::export_merged_pdf(ws, &mut engine, unique_ids, opts, rel_opt) {
                Ok(res) if !res.path.is_empty() => {
                    Ok((ws.root().join(&res.path).display().to_string(), res.pages))
                }
                Ok(res) => Err((
                    "pdf_compile_failed".to_owned(),
                    first_error(&res.report).unwrap_or_else(|| "合并 PDF 编译失败".to_owned()),
                )),
                Err(e) => Err((e.code().to_owned(), e.human_message())),
            }
        }
    }
}

fn mark_merged_pdf_cancelled(
    slot: &mut BatchTaskSlot,
    task_id: u32,
    total: u32,
    tx: &mpsc::Sender<BatchTaskEventJs>,
) {
    slot.running = false;
    slot.snapshot.running = false;
    slot.snapshot.cancelled = true;
    slot.snapshot.cancelled_count = total;
    slot.snapshot.completed = total;
    slot.cancel_flag = None;
    slot.close_tx = None;
    for item in &mut slot.snapshot.items {
        item.status = "cancelled".to_owned();
    }
    let _ = tx.send(BatchTaskEventJs {
        kind: "cancelled".to_owned(),
        task_id,
        index: 0,
        total,
        snapshot: slot.snapshot.clone(),
        ..Default::default()
    });
    let _ = tx.send(BatchTaskEventJs {
        kind: "all_finished".to_owned(),
        task_id,
        index: total,
        total,
        snapshot: slot.snapshot.clone(),
        ..Default::default()
    });
}

fn finish_batch_merged_pdf_export(
    slot: &mut BatchTaskSlot,
    task_id: u32,
    total: u32,
    elapsed_ms: f64,
    tx: &mpsc::Sender<BatchTaskEventJs>,
    outcome: Result<(String, usize), (String, String)>,
) {
    slot.running = false;
    slot.snapshot.running = false;
    slot.cancel_flag = None;
    slot.close_tx = None;
    slot.snapshot.current_problem_id = None;
    slot.snapshot.current_phase = None;
    slot.snapshot.current_detail = None;
    slot.snapshot.elapsed_ms = elapsed_ms;
    match outcome {
        Ok((abs_path, _pages)) => {
            slot.snapshot.output_path = Some(abs_path.clone());
            slot.snapshot.succeeded = total;
            slot.snapshot.completed = total;
            for item in &mut slot.snapshot.items {
                item.status = "exported".to_owned();
                item.output_path = Some(abs_path.clone());
            }
            let _ = tx.send(BatchTaskEventJs {
                kind: "all_finished".to_owned(),
                task_id,
                index: total,
                total,
                snapshot: slot.snapshot.clone(),
                ..Default::default()
            });
        }
        Err((code, _message)) if code == "cancelled" => {
            mark_merged_pdf_cancelled(slot, task_id, total, tx);
        }
        Err((code, message)) => {
            slot.snapshot.failed = total;
            slot.snapshot.completed = total;
            slot.snapshot.code = Some(code.clone());
            slot.snapshot.error = Some(message.clone());
            for item in &mut slot.snapshot.items {
                item.status = "failed".to_owned();
                item.code = Some(code.clone());
                item.message = Some(message.clone());
            }
            let _ = tx.send(BatchTaskEventJs {
                kind: "error".to_owned(),
                task_id,
                total,
                snapshot: slot.snapshot.clone(),
                error: Some(message),
                code: Some(code),
                ..Default::default()
            });
        }
    }
}

fn batch_export_item_to_js(item: xcpc_packages::BatchExportItemResult) -> BatchTaskItemJs {
    let status = match item.status {
        xcpc_packages::BatchExportItemStatus::Exported => "exported",
        xcpc_packages::BatchExportItemStatus::Skipped => "skipped",
        xcpc_packages::BatchExportItemStatus::Failed => "failed",
        xcpc_packages::BatchExportItemStatus::Cancelled => "cancelled",
    };
    BatchTaskItemJs {
        problem_id: item.problem_id,
        status: status.to_owned(),
        verified: item.verified,
        elapsed_ms: 0.0,
        phase: None,
        detail: None,
        code: item.code,
        message: item.message,
        output_path: item.zip_path,
    }
}

fn book_freshness(
    ws: Option<&Workspace>,
    export_rec: Option<&ExportRecord>,
    snap: Option<&CachedSnapshot>,
    target: &Target,
    kind: Kind,
    request: &PreviewRequest,
) -> PdfFreshnessJs {
    let Some(ws) = ws else {
        return PdfFreshnessJs {
            rel_path: publish::default_output_for_title(target, kind, None),
            abs_path: String::new(),
            exists: false,
            fresh: false,
        };
    };
    let rel_path = publish::default_output(ws, target, kind);
    let abs_buf = ws.root().join(&rel_path);
    let abs_path = abs_buf.display().to_string();
    let Ok(pdf_meta) = std::fs::metadata(&abs_buf) else {
        return PdfFreshnessJs {
            rel_path,
            abs_path,
            exists: false,
            fresh: false,
        };
    };
    if !pdf_meta.is_file() {
        return PdfFreshnessJs {
            rel_path,
            abs_path,
            exists: false,
            fresh: false,
        };
    }

    // Unsaved editor edits belonging to this book immediately mark the on-disk PDF stale.
    if unsaved_affects_book(ws, target, kind, request.unsaved()) {
        return PdfFreshnessJs {
            rel_path,
            abs_path,
            exists: true,
            fresh: false,
        };
    }

    let disk_len = pdf_meta.len();
    let disk_mtime = pdf_meta.modified().ok();

    // In-session export cache: exact content fingerprint match when the on-disk PDF is
    // still the file we wrote in this session.
    if let Some(rec) = export_rec
        && rec.pdf_len == disk_len
        && rec.pdf_mtime == disk_mtime
    {
        let cached_source = snap
            .filter(|s| {
                s.request.target() == *target
                    && s.request.kind() == kind
                    && (s.matches_disk.load(Ordering::Acquire)
                        || !unsaved_affects_book(ws, target, kind, s.request.unsaved()))
            })
            .map(|s| s.doc_source.as_str());
        let fresh = compute_book_fingerprint(ws, target, kind, cached_source)
            .is_some_and(|fp| fp == rec.fingerprint);
        return PdfFreshnessJs {
            rel_path,
            abs_path,
            exists: true,
            fresh,
        };
    }

    // Restart recovery (or PDF produced externally): compare PDF mtime against the
    // newest source file mtime for this book.
    let fresh = match (disk_mtime, latest_book_source_mtime(ws, target, kind)) {
        (Some(pdf_t), Some(src_t)) => pdf_t >= src_t,
        _ => false,
    };
    PdfFreshnessJs {
        rel_path,
        abs_path,
        exists: true,
        fresh,
    }
}

// ---- PDF freshness helpers (fingerprint + unsaved check + restart mtime recovery) ------

/// Returns `(contest_dir_opt, problem_dirs)` for `target`:
/// - Single problem: `(None, ["problems/<id>"])`
/// - Unfrozen contest: `(Some("contests/<id>"), ["problems/<item.id>", ...])`
/// - Frozen contest: `(Some("contests/<id>"), ["contests/<id>/snapshot/<label>", ...])`
fn target_source_dirs(ws: &Workspace, target: &Target) -> Option<(Option<String>, Vec<String>)> {
    match target {
        Target::Problem(id) => {
            check_id(id).ok()?;
            Some((None, vec![format!("problems/{id}")]))
        }
        Target::Contest(id) => {
            let contest = ws.load_contest(id).ok()?;
            let dirs = contest
                .meta
                .problems
                .iter()
                .map(|item| {
                    if contest.meta.frozen {
                        format!("{}/snapshot/{}", contest.dir, item.label)
                    } else {
                        format!("problems/{}", item.id)
                    }
                })
                .collect();
            Some((Some(contest.dir), dirs))
        }
    }
}

pub(super) fn normalize_ws_rel(rel: &str) -> String {
    let replaced = rel.replace('\\', "/");
    replaced
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_owned()
}

fn path_belongs_to_book(ws: &Workspace, target: &Target, kind: Kind, rel: &str) -> bool {
    let Some((contest_dir, problem_dirs)) = target_source_dirs(ws, target) else {
        return false;
    };
    let norm = normalize_ws_rel(rel);
    if let Some(cdir) = contest_dir
        && (norm == format!("{cdir}/contest.toml") || norm.starts_with(&format!("{cdir}/assets/")))
    {
        return true;
    }
    for pdir in problem_dirs {
        let Some(sub) = norm.strip_prefix(&format!("{pdir}/")) else {
            continue;
        };
        if sub == "problem.toml" || sub.starts_with("assets/") {
            return true;
        }
        match kind {
            Kind::Statements => {
                if sub == "statement.md"
                    || (sub.starts_with("statement.") && sub.ends_with(".md"))
                    || sub.starts_with("samples/")
                {
                    return true;
                }
            }
            Kind::Editorial => {
                if sub == "editorial.md" {
                    return true;
                }
            }
        }
    }
    false
}

fn unsaved_affects_book(
    ws: &Workspace,
    target: &Target,
    kind: Kind,
    unsaved: Option<(&str, &str)>,
) -> bool {
    let Some((path, text)) = unsaved else {
        return false;
    };
    if !path_belongs_to_book(ws, target, kind, path) {
        return false;
    }
    match ws.read_text(path) {
        Ok(disk) => disk != text,
        Err(xcpc_storage::Error::NotFound(_)) => !text.is_empty(),
        Err(_) => true,
    }
}

/// Computes a deterministic SHA-256 content fingerprint for `(target, kind)` combining
/// the generated Typst document source (from disk) and every file under `assets/**`.
fn compute_book_fingerprint(
    ws: &Workspace,
    target: &Target,
    kind: Kind,
    known_doc_source: Option<&str>,
) -> Option<String> {
    let owned_source;
    let doc_source = match known_doc_source {
        Some(s) => s,
        None => {
            let doc = publish::document_with(ws, target, kind, None, None).ok()?;
            owned_source = doc.source;
            &owned_source
        }
    };

    let mut summary = String::new();
    summary.push_str("doc:");
    summary.push_str(&content_hash(doc_source.as_bytes()));
    summary.push('\n');

    let mut asset_hashes = BTreeMap::<String, String>::new();
    if let Some((contest_dir, problem_dirs)) = target_source_dirs(ws, target) {
        if let Some(cdir) = contest_dir {
            collect_tree_hashes(ws, &format!("{cdir}/assets"), &mut asset_hashes);
        }
        for pdir in problem_dirs {
            collect_tree_hashes(ws, &format!("{pdir}/assets"), &mut asset_hashes);
        }
    }
    for (rel, hash) in asset_hashes {
        summary.push_str(&rel);
        summary.push(':');
        summary.push_str(&hash);
        summary.push('\n');
    }

    Some(content_hash(summary.as_bytes()))
}

fn collect_tree_hashes(ws: &Workspace, rel_dir: &str, out: &mut BTreeMap<String, String>) {
    let Ok(abs_dir) = ws.resolve(rel_dir) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&abs_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let child_rel = format!("{rel_dir}/{name}");
        let Ok(child_abs) = ws.resolve(&child_rel) else {
            continue;
        };
        if child_abs.is_dir() {
            collect_tree_hashes(ws, &child_rel, out);
        } else if child_abs.is_file()
            && let Ok(bytes) = std::fs::read(&child_abs)
        {
            out.insert(child_rel, content_hash(&bytes));
        }
    }
}

/// Returns the latest `mtime` across every source file contributing to `(target, kind)`
/// for restart freshness recovery.
fn latest_book_source_mtime(ws: &Workspace, target: &Target, kind: Kind) -> Option<SystemTime> {
    let (contest_dir, problem_dirs) = target_source_dirs(ws, target)?;
    let mut latest: Option<SystemTime> = None;
    let bump = |latest: &mut Option<SystemTime>, t: SystemTime| {
        *latest = Some(match *latest {
            Some(cur) => cur.max(t),
            None => t,
        });
    };

    if let Some(cdir) = contest_dir {
        record_file_mtime(ws, &format!("{cdir}/contest.toml"), &mut latest, &bump);
        record_tree_mtime(ws, &format!("{cdir}/assets"), &mut latest, &bump);
    }

    for pdir in problem_dirs {
        record_file_mtime(ws, &format!("{pdir}/problem.toml"), &mut latest, &bump);
        record_tree_mtime(ws, &format!("{pdir}/assets"), &mut latest, &bump);
        match kind {
            Kind::Statements => {
                for name in ["statement.md", "statement.zh.md", "statement.en.md"] {
                    record_file_mtime(ws, &format!("{pdir}/{name}"), &mut latest, &bump);
                }
                record_tree_mtime(ws, &format!("{pdir}/samples"), &mut latest, &bump);
            }
            Kind::Editorial => {
                record_file_mtime(ws, &format!("{pdir}/editorial.md"), &mut latest, &bump);
            }
        }
    }

    latest
}

fn record_file_mtime(
    ws: &Workspace,
    rel: &str,
    latest: &mut Option<SystemTime>,
    bump: &impl Fn(&mut Option<SystemTime>, SystemTime),
) {
    if let Ok(abs) = ws.resolve(rel)
        && let Ok(meta) = std::fs::metadata(&abs)
        && meta.is_file()
        && let Ok(mtime) = meta.modified()
    {
        bump(latest, mtime);
    }
}

fn record_tree_mtime(
    ws: &Workspace,
    rel_dir: &str,
    latest: &mut Option<SystemTime>,
    bump: &impl Fn(&mut Option<SystemTime>, SystemTime),
) {
    let Ok(abs_dir) = ws.resolve(rel_dir) else {
        return;
    };
    let Ok(dir_meta) = std::fs::metadata(&abs_dir) else {
        return;
    };
    if !dir_meta.is_dir() {
        return;
    }
    // Include the directory's own mtime so deleting a sample or asset also invalidates.
    if let Ok(mtime) = dir_meta.modified() {
        bump(latest, mtime);
    }
    let Ok(entries) = std::fs::read_dir(&abs_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let child_rel = format!("{rel_dir}/{name}");
        let Ok(child_abs) = ws.resolve(&child_rel) else {
            continue;
        };
        if child_abs.is_dir() {
            record_tree_mtime(ws, &child_rel, latest, bump);
        } else if let Ok(meta) = std::fs::metadata(&child_abs)
            && meta.is_file()
            && let Ok(mtime) = meta.modified()
        {
            bump(latest, mtime);
        }
    }
}

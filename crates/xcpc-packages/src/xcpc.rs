//! Native XCPC Workstation standard package exporter and importer (Format v1).
//!
//! Exports lossless source-only `.xcpc.zip` archives for single problems, batches of problems,
//! or entire contests (including contest-specific templates, assets, referenced problems, and
//! frozen `snapshot/` directories), and imports them back into any workspace with full safety
//! checks and conflict protection.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{SecondsFormat, Utc};
use toml_edit::{DocumentMut, value};
use xcpc_domain::{ContestMeta, MAX_GROUP_NAME_CHARS, ProblemMeta, check_id, normalize_group_name};
use xcpc_storage::Workspace;
use zip::ZipArchive;

use crate::error::{PackageError, Result, io_err};
use crate::types::{
    BatchExportEvent, BatchExportItemResult, BatchExportItemStatus, BatchExportXcpcResult,
    DetectedArchiveKind, ExportTarget, ExportXcpcArtifact, ExportXcpcOptions, ExportXcpcResult,
    ImportXcpcOptions, ImportXcpcResult, ImportedProblemSummary, PackageWarning, XcpcPackageKind,
    XcpcPackageManifest,
};
use crate::zip_util::{
    AtomicZipWriter, DEFAULT_MAX_ENTRY_COUNT, DEFAULT_MAX_UNCOMPRESSED_BYTES, SafeZipContents,
    sanitize_zip_path,
};

/// Manifest file name at the root of every XCPC native package archive.
pub const XCPC_PACKAGE_MANIFEST_FILE: &str = "xcpc-package.toml";

/// Current XCPC native package format version.
pub const XCPC_PACKAGE_FORMAT_VERSION: u32 = 1;

const BUILTIN_TEMPLATE_NAMES: &[&str] = &["olymp-classic", "cnoi-classic", "minimal"];

/// Inspects only the ZIP central directory to detect whether an archive is an XCPC native
/// package, a Codeforces Polygon archive, or an unknown ZIP format.
pub fn detect_archive_kind(zip_path: &Path) -> Result<DetectedArchiveKind> {
    let file = File::open(zip_path)
        .map_err(|e| io_err(format!("open archive {}", zip_path.display()), e))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| PackageError::InvalidArchive(e.to_string()))?;

    let mut paths = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| PackageError::InvalidArchive(e.to_string()))?;
        let raw_name = entry.name().to_owned();
        if entry.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\') {
            continue;
        }
        if let Some(clean) = sanitize_zip_path(&raw_name)? {
            paths.push(clean);
        }
    }

    if paths.is_empty() {
        return Ok(DetectedArchiveKind::Unknown);
    }

    let normalized = strip_single_root_from_paths(&paths);
    if normalized.iter().any(|p| p == XCPC_PACKAGE_MANIFEST_FILE) {
        return Ok(DetectedArchiveKind::Xcpc);
    }
    if normalized
        .iter()
        .any(|p| p == "problem.xml" || p == "contest.xml")
    {
        return Ok(DetectedArchiveKind::Polygon);
    }
    Ok(DetectedArchiveKind::Unknown)
}

fn strip_single_root_from_paths(paths: &[String]) -> Vec<String> {
    if paths
        .iter()
        .any(|p| p == XCPC_PACKAGE_MANIFEST_FILE || p == "problem.xml" || p == "contest.xml")
    {
        return paths.to_vec();
    }
    let mut prefix: Option<&str> = None;
    for path in paths {
        let Some((first, _)) = path.split_once('/') else {
            return paths.to_vec();
        };
        match prefix {
            None => prefix = Some(first),
            Some(p) if p == first => {}
            Some(_) => return paths.to_vec(),
        }
    }
    let Some(p) = prefix else {
        return paths.to_vec();
    };
    let strip = format!("{p}/");
    paths
        .iter()
        .filter_map(|path| path.strip_prefix(&strip).filter(|s| !s.is_empty()))
        .map(str::to_owned)
        .collect()
}

/// Default relative output path under the workspace for a single XCPC export:
/// `build/<id>.xcpc.zip`.
pub fn default_xcpc_export_path(target: &ExportTarget) -> PathBuf {
    let id = match target {
        ExportTarget::Problem(slug) => slug,
        ExportTarget::Contest(cid) => cid,
    };
    PathBuf::from(format!("build/{id}.xcpc.zip"))
}

/// Default relative output directory under the workspace for a batch XCPC export:
/// `build/batch-xcpc-<YYYYMMDD-HHMMSS>`.
pub fn default_batch_xcpc_export_dir() -> PathBuf {
    let ts = Utc::now().format("%Y%m%d-%H%M%S");
    PathBuf::from(format!("build/batch-xcpc-{ts}"))
}

/// Exports a single problem or an entire contest to a lossless XCPC native `.xcpc.zip` package.
pub fn export_xcpc_package(
    ws: &Workspace,
    target: &ExportTarget,
    opts: &ExportXcpcOptions,
) -> Result<ExportXcpcResult> {
    let mut warnings = Vec::new();
    match target {
        ExportTarget::Problem(slug) => {
            let problem = ws.load_problem(slug)?;
            let prob_dir = ws.resolve(&format!("problems/{}", problem.id))?;
            let entries = collect_source_tree(&prob_dir, "problem")?;
            let manifest = XcpcPackageManifest {
                format_version: XCPC_PACKAGE_FORMAT_VERSION,
                kind: XcpcPackageKind::Problem,
                id: problem.id.clone(),
                title: problem.meta.title.clone(),
                exported_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
                exporter_version: env!("CARGO_PKG_VERSION").to_owned(),
                problems: Vec::new(),
            };
            let zip_path = resolve_single_zip_path(&opts.output_path, &problem.id);
            ws.check_external_or_workspace_writable(&zip_path)?;
            let (files_count, size_bytes) = write_xcpc_zip(&zip_path, &manifest, &entries)?;
            Ok(ExportXcpcResult {
                artifacts: vec![ExportXcpcArtifact {
                    kind: XcpcPackageKind::Problem,
                    id: problem.id,
                    title: problem.meta.title,
                    zip_path: zip_path.display().to_string(),
                    files_count,
                    problems_count: 1,
                    size_bytes,
                }],
                warnings,
            })
        }
        ExportTarget::Contest(contest_id) => {
            let contest = ws.load_contest(contest_id)?;
            let contest_dir = ws.resolve(&format!("contests/{}", contest.id))?;
            let mut entries = collect_source_tree(&contest_dir, "contest")?;

            // Warn if an unfrozen contest relies on a non-builtin workspace template without its own `template.typ`.
            let has_snapshot_template = contest.meta.frozen
                && (contest_dir.join("snapshot/template.typ").is_file()
                    || contest_dir.join("snapshot/template.toml").is_file());
            if !has_snapshot_template
                && !contest_dir.join("template.typ").is_file()
                && let Some(ref tpl) = contest.meta.template
                && !BUILTIN_TEMPLATE_NAMES.contains(&tpl.as_str())
            {
                warnings.push(PackageWarning::with_path(
                    "external_workspace_template",
                    format!(
                        "contest `{}` references workspace template `{tpl}` which is not bundled; ensure `templates/{tpl}.typ` exists in the target workspace",
                        contest.id
                    ),
                    format!("contests/{}/contest.toml", contest.id),
                ));
            }

            let mut bundled_problem_ids = Vec::new();
            let mut seen_ids = BTreeSet::new();
            for item in &contest.meta.problems {
                if !seen_ids.insert(item.id.clone()) {
                    continue;
                }
                let (prob_rel, prob_dir) = if contest.meta.frozen {
                    let rel = format!("contests/{}/snapshot/{}", contest.id, item.label);
                    let dir = ws.resolve(&rel)?;
                    if !dir.is_dir() {
                        warnings.push(PackageWarning::with_path(
                            "missing_referenced_problem",
                            format!(
                                "frozen contest snapshot is missing `{}` for problem `{}`; skipped from problems/ payload",
                                rel, item.id
                            ),
                            rel,
                        ));
                        continue;
                    }
                    // Validate frozen snapshot problem metadata before packaging.
                    let _ = ws.load_problem_at(&item.id, &rel)?;
                    (rel, dir)
                } else {
                    let rel = format!("problems/{}", item.id);
                    let dir = ws.resolve(&rel)?;
                    if !dir.is_dir() {
                        return Err(PackageError::Storage(xcpc_storage::Error::NotFound(rel)));
                    }
                    // Validate problem metadata before packaging.
                    let _ = ws.load_problem(&item.id)?;
                    (rel, dir)
                };
                let _ = prob_rel;
                let prob_entries =
                    collect_source_tree(&prob_dir, &format!("problems/{}", item.id))?;
                entries.extend(prob_entries);
                bundled_problem_ids.push(item.id.clone());
            }

            let manifest = XcpcPackageManifest {
                format_version: XCPC_PACKAGE_FORMAT_VERSION,
                kind: XcpcPackageKind::Contest,
                id: contest.id.clone(),
                title: contest.meta.name.clone(),
                exported_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
                exporter_version: env!("CARGO_PKG_VERSION").to_owned(),
                problems: bundled_problem_ids.clone(),
            };
            let zip_path = resolve_single_zip_path(&opts.output_path, &contest.id);
            ws.check_external_or_workspace_writable(&zip_path)?;
            let (files_count, size_bytes) = write_xcpc_zip(&zip_path, &manifest, &entries)?;
            Ok(ExportXcpcResult {
                artifacts: vec![ExportXcpcArtifact {
                    kind: XcpcPackageKind::Contest,
                    id: contest.id,
                    title: contest.meta.name,
                    zip_path: zip_path.display().to_string(),
                    files_count,
                    problems_count: bundled_problem_ids.len(),
                    size_bytes,
                }],
                warnings,
            })
        }
    }
}

/// Batch-exports multiple problems to individual `<slug>.xcpc.zip` archives in `output_dir`.
pub fn export_xcpc_packages_batch(
    ws: &Workspace,
    ids: &[String],
    output_dir: &Path,
    cancel: Option<Arc<AtomicBool>>,
    mut on_event: Option<&mut dyn FnMut(BatchExportEvent)>,
) -> Result<BatchExportXcpcResult> {
    if ids.is_empty() {
        return Err(PackageError::InvalidFormat(
            "no problems specified for batch export".to_owned(),
        ));
    }

    ws.check_external_or_workspace_writable(output_dir)?;
    fs::create_dir_all(output_dir).map_err(|e| {
        io_err(
            format!("create output directory {}", output_dir.display()),
            e,
        )
    })?;

    let total = ids.len();
    let mut items = Vec::with_capacity(total);
    let mut warnings = Vec::new();
    let mut exported = 0usize;
    let skipped = 0usize;
    let mut failed = 0usize;
    let mut cancelled_count = 0usize;
    let mut was_cancelled = false;

    for (idx, slug) in ids.iter().enumerate() {
        if cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed)) {
            was_cancelled = true;
            for rem in &ids[idx..] {
                cancelled_count += 1;
                items.push(BatchExportItemResult {
                    problem_id: rem.clone(),
                    status: BatchExportItemStatus::Cancelled,
                    zip_path: None,
                    size_bytes: None,
                    sample_count: 0,
                    secret_count: 0,
                    verified: false,
                    forced: false,
                    code: Some("cancelled".to_owned()),
                    message: Some("cancelled".to_owned()),
                });
            }
            if let Some(cb) = on_event.as_deref_mut() {
                cb(BatchExportEvent::Cancelled {
                    completed: idx,
                    total,
                });
            }
            break;
        }

        if let Some(cb) = on_event.as_deref_mut() {
            cb(BatchExportEvent::ProblemStarted {
                problem_id: slug.clone(),
                index: idx,
                total,
            });
        }

        let target_zip = output_dir.join(format!("{slug}.xcpc.zip"));
        let item_res = match export_xcpc_package(
            ws,
            &ExportTarget::Problem(slug.clone()),
            &ExportXcpcOptions {
                output_path: target_zip,
            },
        ) {
            Ok(mut res) => {
                warnings.append(&mut res.warnings);
                let art = res.artifacts.into_iter().next();
                exported += 1;
                BatchExportItemResult {
                    problem_id: slug.clone(),
                    status: BatchExportItemStatus::Exported,
                    zip_path: art.as_ref().map(|a| a.zip_path.clone()),
                    size_bytes: art.as_ref().map(|a| a.size_bytes),
                    sample_count: 0,
                    secret_count: 0,
                    verified: false,
                    forced: false,
                    code: None,
                    message: None,
                }
            }
            Err(err) => {
                failed += 1;
                BatchExportItemResult {
                    problem_id: slug.clone(),
                    status: BatchExportItemStatus::Failed,
                    zip_path: None,
                    size_bytes: None,
                    sample_count: 0,
                    secret_count: 0,
                    verified: false,
                    forced: false,
                    code: Some(err.code().to_owned()),
                    message: Some(err.human_message()),
                }
            }
        };

        if let Some(cb) = on_event.as_deref_mut() {
            cb(BatchExportEvent::ProblemFinished {
                item: item_res.clone(),
                index: idx,
                total,
            });
        }
        items.push(item_res);
    }

    let output_dir_str = output_dir.display().to_string();
    if let Some(cb) = on_event {
        cb(BatchExportEvent::AllFinished {
            exported,
            skipped,
            failed,
            cancelled: cancelled_count,
            total,
            output_dir: output_dir_str.clone(),
        });
    }

    Ok(BatchExportXcpcResult {
        ok: failed == 0 && !was_cancelled,
        output_dir: output_dir_str,
        cancelled: was_cancelled,
        total,
        exported,
        skipped,
        failed,
        cancelled_count,
        items,
        warnings,
    })
}

/// Imports an XCPC native `.xcpc.zip` archive (single problem or entire contest) into `ws`.
pub fn import_xcpc_package(
    ws: &Workspace,
    zip_path: &Path,
    opts: &ImportXcpcOptions,
) -> Result<ImportXcpcResult> {
    if ws.is_read_only() {
        return Err(PackageError::Storage(xcpc_storage::Error::ReadOnly));
    }

    let max_bytes = opts
        .max_uncompressed_bytes
        .unwrap_or(DEFAULT_MAX_UNCOMPRESSED_BYTES);
    let max_entries = opts.max_entry_count.unwrap_or(DEFAULT_MAX_ENTRY_COUNT);
    let raw_zip = SafeZipContents::read_from_path(zip_path, max_bytes, max_entries)?;
    let zip = raw_zip.strip_single_root_prefix();

    let manifest_text = zip.get_text(XCPC_PACKAGE_MANIFEST_FILE).ok_or_else(|| {
        PackageError::InvalidFormat(format!(
            "missing `{XCPC_PACKAGE_MANIFEST_FILE}` at archive root"
        ))
    })?;
    let manifest: XcpcPackageManifest = toml::from_str(&manifest_text).map_err(|e| {
        PackageError::InvalidFormat(format!("parse {XCPC_PACKAGE_MANIFEST_FILE}: {e}"))
    })?;

    if manifest.format_version != XCPC_PACKAGE_FORMAT_VERSION {
        return Err(PackageError::Unsupported(format!(
            "XCPC package format_version {} is not supported (expected {})",
            manifest.format_version, XCPC_PACKAGE_FORMAT_VERSION
        )));
    }

    match manifest.kind {
        XcpcPackageKind::Problem => import_xcpc_problem(ws, &zip, &manifest, opts),
        XcpcPackageKind::Contest => import_xcpc_contest(ws, &zip, &manifest, opts),
    }
}

fn import_xcpc_problem(
    ws: &Workspace,
    zip: &SafeZipContents,
    manifest: &XcpcPackageManifest,
    opts: &ImportXcpcOptions,
) -> Result<ImportXcpcResult> {
    let target_slug = resolve_exact_id(opts.target_id.as_deref(), &manifest.id)?;
    ensure_problem_not_exists(ws, &target_slug)?;

    let effective_group = match opts.group.as_deref() {
        Some(g) => Some(normalize_group_name(g).map_err(xcpc_storage::Error::from)?),
        None => None,
    };

    let sub = zip.subtree("problem");
    let problem_toml_bytes = sub.get_bytes("problem.toml").ok_or_else(|| {
        PackageError::InvalidFormat("XCPC problem package is missing `problem/problem.toml`".into())
    })?;
    let problem_toml_str = std::str::from_utf8(problem_toml_bytes).map_err(|e| {
        PackageError::InvalidFormat(format!("`problem/problem.toml` is not valid UTF-8: {e}"))
    })?;
    let meta: ProblemMeta = toml::from_str(problem_toml_str)
        .map_err(|e| PackageError::InvalidFormat(format!("parse `problem/problem.toml`: {e}")))?;

    let mut staged = BTreeMap::new();
    for (rel, bytes) in &sub.files {
        if is_ignored_file(rel) {
            continue;
        }
        let dest = format!("problems/{target_slug}/{rel}");
        if rel == "problem.toml"
            && let Some(ref group) = effective_group
        {
            let updated = set_problem_toml_group(problem_toml_str, group)?;
            staged.insert(dest, updated.into_bytes());
        } else {
            staged.insert(dest, bytes.clone());
        }
    }

    let summary = summarize_problem_files(&target_slug, None, &meta, &sub);
    commit_staged_files(ws, &staged, None)?;
    if let Some(group) = effective_group.as_ref().or(meta.group.as_ref()) {
        ws.ensure_group_registered(group)?;
    }

    Ok(ImportXcpcResult {
        kind: XcpcPackageKind::Problem,
        contest_id: None,
        group: effective_group.or(meta.group),
        problems: vec![summary],
        warnings: Vec::new(),
    })
}

fn import_xcpc_contest(
    ws: &Workspace,
    zip: &SafeZipContents,
    manifest: &XcpcPackageManifest,
    opts: &ImportXcpcOptions,
) -> Result<ImportXcpcResult> {
    let contest_id = resolve_exact_id(opts.target_id.as_deref(), &manifest.id)?;
    ensure_contest_not_exists(ws, &contest_id)?;

    let contest_sub = zip.subtree("contest");
    let contest_toml_bytes = contest_sub.get_bytes("contest.toml").ok_or_else(|| {
        PackageError::InvalidFormat("XCPC contest package is missing `contest/contest.toml`".into())
    })?;
    let contest_toml_str = std::str::from_utf8(contest_toml_bytes).map_err(|e| {
        PackageError::InvalidFormat(format!("`contest/contest.toml` is not valid UTF-8: {e}"))
    })?;
    let contest_meta: ContestMeta = toml::from_str(contest_toml_str)
        .map_err(|e| PackageError::InvalidFormat(format!("parse `contest/contest.toml`: {e}")))?;

    let effective_group = match opts.group.as_deref() {
        Some(g) => Some(normalize_group_name(g).map_err(xcpc_storage::Error::from)?),
        None if opts.no_auto_group => None,
        None => sanitize_auto_group_name(&contest_meta.name),
    };

    // Discover all problem directories packaged under `problems/<slug>/`.
    let problems_sub = zip.subtree("problems");
    let mut packaged_slugs = BTreeSet::new();
    for path in problems_sub.files.keys() {
        if let Some((slug, _)) = path.split_once('/')
            && !slug.is_empty()
        {
            packaged_slugs.insert(slug.to_owned());
        }
    }

    // Pre-validate every packaged problem slug and check for conflicts before writing anything.
    for slug in &packaged_slugs {
        check_id(slug).map_err(xcpc_storage::Error::from)?;
        ensure_problem_not_exists(ws, slug)?;
    }

    // Order summaries by contest order first, then any additional packaged problems.
    let mut ordered_slugs = Vec::new();
    let mut label_by_slug: BTreeMap<String, String> = BTreeMap::new();
    for item in &contest_meta.problems {
        label_by_slug
            .entry(item.id.clone())
            .or_insert_with(|| item.label.clone());
        if packaged_slugs.contains(&item.id) && !ordered_slugs.contains(&item.id) {
            ordered_slugs.push(item.id.clone());
        }
    }
    for slug in &packaged_slugs {
        if !ordered_slugs.contains(slug) {
            ordered_slugs.push(slug.clone());
        }
    }

    let mut staged = BTreeMap::new();
    let mut summaries = Vec::with_capacity(ordered_slugs.len());
    let mut registered_groups = BTreeSet::new();

    for slug in &ordered_slugs {
        let psub = problems_sub.subtree(slug);
        let ptoml_bytes = psub.get_bytes("problem.toml").ok_or_else(|| {
            PackageError::InvalidFormat(format!(
                "packaged problem `{slug}` is missing `problems/{slug}/problem.toml`"
            ))
        })?;
        let ptoml_str = std::str::from_utf8(ptoml_bytes).map_err(|e| {
            PackageError::InvalidFormat(format!(
                "`problems/{slug}/problem.toml` is not valid UTF-8: {e}"
            ))
        })?;
        let pmeta: ProblemMeta = toml::from_str(ptoml_str).map_err(|e| {
            PackageError::InvalidFormat(format!("parse `problems/{slug}/problem.toml`: {e}"))
        })?;

        for (rel, bytes) in &psub.files {
            if is_ignored_file(rel) {
                continue;
            }
            let dest = format!("problems/{slug}/{rel}");
            if rel == "problem.toml"
                && let Some(ref group) = effective_group
            {
                let updated = set_problem_toml_group(ptoml_str, group)?;
                staged.insert(dest, updated.into_bytes());
            } else {
                staged.insert(dest, bytes.clone());
            }
        }

        if let Some(ref g) = effective_group {
            registered_groups.insert(g.clone());
        } else if let Some(ref g) = pmeta.group {
            registered_groups.insert(g.clone());
        }

        summaries.push(summarize_problem_files(
            slug,
            label_by_slug.get(slug).cloned(),
            &pmeta,
            &psub,
        ));
    }

    let contest_toml_dest = format!("contests/{contest_id}/contest.toml");
    for (rel, bytes) in &contest_sub.files {
        if is_ignored_file(rel) {
            continue;
        }
        staged.insert(format!("contests/{contest_id}/{rel}"), bytes.clone());
    }

    // Write `contest.toml` LAST so frozen/archived contests do not block writing `snapshot/` or `assets/`.
    commit_staged_files(ws, &staged, Some(&contest_toml_dest))?;
    for group in &registered_groups {
        ws.ensure_group_registered(group)?;
    }

    let mut warnings = Vec::new();
    if !contest_sub.files.contains_key("template.typ")
        && let Some(ref tpl) = contest_meta.template
        && !BUILTIN_TEMPLATE_NAMES.contains(&tpl.as_str())
    {
        let tpl_path = ws.resolve(&format!("templates/{tpl}.typ"));
        if !tpl_path.is_ok_and(|p| p.is_file()) {
            warnings.push(PackageWarning::with_path(
                "missing_workspace_template",
                format!(
                    "contest `{contest_id}` references template `{tpl}` which is not present in this workspace (`templates/{tpl}.typ`)"
                ),
                format!("contests/{contest_id}/contest.toml"),
            ));
        }
    }

    Ok(ImportXcpcResult {
        kind: XcpcPackageKind::Contest,
        contest_id: Some(contest_id),
        group: effective_group,
        problems: summaries,
        warnings,
    })
}

fn resolve_single_zip_path(output_path: &Path, id: &str) -> PathBuf {
    if output_path.is_dir() {
        output_path.join(format!("{id}.xcpc.zip"))
    } else {
        output_path.to_path_buf()
    }
}

fn collect_source_tree(root: &Path, zip_prefix: &str) -> Result<BTreeMap<String, (Vec<u8>, u32)>> {
    let meta = fs::symlink_metadata(root)
        .map_err(|e| io_err(format!("stat directory {}", root.display()), e))?;
    if meta.file_type().is_symlink() {
        return Err(PackageError::InvalidFormat(format!(
            "symlinks are not allowed in XCPC packages: {}",
            root.display()
        )));
    }
    let mut out = BTreeMap::new();
    walk_source_dir(root, root, zip_prefix, &mut out)?;
    Ok(out)
}

fn walk_source_dir(
    root: &Path,
    dir: &Path,
    zip_prefix: &str,
    out: &mut BTreeMap<String, (Vec<u8>, u32)>,
) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| io_err(format!("read directory {}", dir.display()), e))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| io_err(format!("read directory entry {}", dir.display()), e))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if is_ignored_component(&file_name) {
            continue;
        }
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| io_err(format!("stat {}", path.display()), e))?;
        if meta.file_type().is_symlink() {
            return Err(PackageError::InvalidFormat(format!(
                "symlinks are not allowed in XCPC packages: {}",
                path.display()
            )));
        }
        if meta.is_dir() {
            walk_source_dir(root, &path, zip_prefix, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| PackageError::InvalidFormat(format!("relative path error: {e}")))?;
            let rel_posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let zip_path = format!("{zip_prefix}/{rel_posix}");
            let bytes =
                fs::read(&path).map_err(|e| io_err(format!("read {}", path.display()), e))?;
            let mode = file_unix_mode(&meta);
            out.insert(zip_path, (bytes, mode));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn file_unix_mode(meta: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    if (meta.permissions().mode() & 0o111) != 0 {
        0o755
    } else {
        0o644
    }
}

#[cfg(not(unix))]
fn file_unix_mode(_meta: &fs::Metadata) -> u32 {
    0o644
}

fn write_xcpc_zip(
    zip_path: &Path,
    manifest: &XcpcPackageManifest,
    entries: &BTreeMap<String, (Vec<u8>, u32)>,
) -> Result<(usize, u64)> {
    let manifest_toml = toml::to_string_pretty(manifest).map_err(|e| {
        PackageError::InvalidFormat(format!("serialize {XCPC_PACKAGE_MANIFEST_FILE}: {e}"))
    })?;
    let mut writer = AtomicZipWriter::create(zip_path)?;
    writer.add_file(XCPC_PACKAGE_MANIFEST_FILE, manifest_toml.as_bytes())?;
    for (name, (bytes, mode)) in entries {
        writer.add_file_with_mode(name, bytes, *mode)?;
    }
    let size_bytes = writer.finish()?;
    Ok((entries.len() + 1, size_bytes))
}

fn is_ignored_component(name: &str) -> bool {
    matches!(name, ".DS_Store" | "Thumbs.db" | "__MACOSX")
        || name.ends_with(".swp")
        || name.ends_with('~')
}

fn is_ignored_file(rel: &str) -> bool {
    rel.split('/').any(is_ignored_component)
}

fn resolve_exact_id(explicit: Option<&str>, manifest_id: &str) -> Result<String> {
    let raw = explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| manifest_id.trim());
    check_id(raw).map_err(xcpc_storage::Error::from)?;
    Ok(raw.to_owned())
}

fn ensure_problem_not_exists(ws: &Workspace, slug: &str) -> Result<()> {
    let dir = ws.resolve(&format!("problems/{slug}"))?;
    if dir.exists() {
        return Err(PackageError::TargetExists {
            kind: "problem",
            id: slug.to_owned(),
        });
    }
    Ok(())
}

fn ensure_contest_not_exists(ws: &Workspace, id: &str) -> Result<()> {
    let dir = ws.resolve(&format!("contests/{id}"))?;
    if dir.exists() {
        return Err(PackageError::TargetExists {
            kind: "contest",
            id: id.to_owned(),
        });
    }
    Ok(())
}

fn set_problem_toml_group(raw_toml: &str, group: &str) -> Result<String> {
    let mut doc: DocumentMut = raw_toml
        .parse()
        .map_err(|e| PackageError::InvalidFormat(format!("edit problem.toml: {e}")))?;
    doc["group"] = value(group);
    Ok(doc.to_string())
}

fn sanitize_auto_group_name(raw: &str) -> Option<String> {
    let mut collapsed = String::new();
    let mut last_was_space = false;
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if ch.is_whitespace() {
            if !last_was_space {
                collapsed.push(' ');
                last_was_space = true;
            }
        } else {
            collapsed.push(ch);
            last_was_space = false;
        }
    }
    let truncated: String = collapsed
        .trim()
        .chars()
        .take(MAX_GROUP_NAME_CHARS)
        .collect();
    let trimmed = truncated.trim();
    if trimmed.is_empty() {
        None
    } else {
        normalize_group_name(trimmed).ok()
    }
}

fn commit_staged_files(
    ws: &Workspace,
    staged: &BTreeMap<String, Vec<u8>>,
    write_last: Option<&str>,
) -> Result<()> {
    for rel in staged.keys() {
        ws.check_writable(rel)?;
        ws.resolve(rel)?;
    }
    for (rel, bytes) in staged {
        if write_last == Some(rel.as_str()) {
            continue;
        }
        ws.write(rel, bytes)?;
    }
    if let Some(last_rel) = write_last
        && let Some(bytes) = staged.get(last_rel)
    {
        ws.write(last_rel, bytes)?;
    }
    Ok(())
}

fn summarize_problem_files(
    slug: &str,
    label: Option<String>,
    meta: &ProblemMeta,
    sub: &SafeZipContents,
) -> ImportedProblemSummary {
    let mut languages = Vec::new();
    if sub.files.contains_key("statement.zh.md") {
        languages.push("zh".to_owned());
    }
    if sub.files.contains_key("statement.en.md") {
        languages.push("en".to_owned());
    }
    if languages.is_empty() && sub.files.contains_key("statement.md") {
        languages.push("default".to_owned());
    }

    let samples_count = sub
        .files
        .keys()
        .filter(|k| k.starts_with("samples/") && k.ends_with(".in"))
        .count();
    let generators_count = sub
        .files
        .keys()
        .filter(|k| k.starts_with("generators/") && !k.ends_with('/'))
        .count();
    let solutions_count = sub
        .files
        .keys()
        .filter(|k| k.starts_with("solutions/") && !k.ends_with('/'))
        .count();
    let assets_count = sub
        .files
        .keys()
        .filter(|k| k.starts_with("assets/") && !k.ends_with('/'))
        .count();
    let has_validator = sub.files.contains_key("validator.cpp");
    let has_interactor = sub.files.contains_key("interactor.cpp");
    let checker = if sub.files.contains_key("checker.cpp") {
        "custom".to_owned()
    } else {
        meta.package
            .as_ref()
            .and_then(|p| p.checker.clone())
            .unwrap_or_else(|| "wcmp".to_owned())
    };
    let runs = meta.package.as_ref().and_then(|p| p.runs);

    ImportedProblemSummary {
        id: slug.to_owned(),
        label,
        title: meta.title.clone(),
        languages,
        samples_count,
        tests_count: meta.test.len(),
        generators_count,
        solutions_count,
        has_validator,
        has_interactor,
        runs,
        subtasks_count: meta.subtask.len(),
        checker,
        assets_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_workspace() -> (TempDir, Workspace) {
        let dir = TempDir::new().unwrap();
        xcpc_storage::init_workspace(dir.path()).unwrap();
        let ws = Workspace::open(dir.path(), false).unwrap();
        (dir, ws)
    }

    fn seed_rich_problem(ws: &Workspace, slug: &str) {
        ws.write(
            &format!("problems/{slug}/problem.toml"),
            br#"title = "Two Sum"
tags = ["dp", "math"]
custom_unknown_field = "preserved"

[limits]
time = "1.5s"
memory = "512MB"

[[test]]
gen = "gen_random"
args = ["10"]

[solutions.std]
main = true
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/statement.zh.md"),
            "给定 $a, b$，求 $a+b$。\n".as_bytes(),
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/statement.en.md"),
            b"Given $a, b$, output $a+b$.\n",
        )
        .unwrap();
        ws.write(&format!("problems/{slug}/editorial.md"), b"Add them.\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/samples/01.in"), b"1 2\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/samples/01.ans"), b"3\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/assets/fig.bin"), b"\x89PNG\r\n")
            .unwrap();
        ws.write(
            &format!("problems/{slug}/generators/gen_random.cpp"),
            b"int main(){}\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/solutions/std.cpp"),
            b"int main(){}\n",
        )
        .unwrap();
        ws.write(&format!("problems/{slug}/validator.cpp"), b"int main(){}\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/checker.cpp"), b"int main(){}\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/handmade.in"), b"5 6\n")
            .unwrap();
        ws.write(
            &format!("problems/{slug}/grader/grader.cpp"),
            b"int main(){}\n",
        )
        .unwrap();
    }

    #[test]
    fn single_problem_round_trip_preserves_all_source_files_and_unknown_fields() {
        let (_src_dir, src_ws) = make_workspace();
        let (_dst_dir, dst_ws) = make_workspace();
        seed_rich_problem(&src_ws, "two-sum");

        // Garbage files must be excluded from the archive.
        fs::write(src_ws.root().join("problems/two-sum/.DS_Store"), b"junk").unwrap();

        let out_dir = TempDir::new().unwrap();
        let zip_path = out_dir.path().join("two-sum.xcpc.zip");
        let export_res = export_xcpc_package(
            &src_ws,
            &ExportTarget::Problem("two-sum".into()),
            &ExportXcpcOptions {
                output_path: zip_path.clone(),
            },
        )
        .unwrap();
        assert_eq!(export_res.artifacts.len(), 1);
        assert_eq!(export_res.artifacts[0].kind, XcpcPackageKind::Problem);
        assert_eq!(export_res.artifacts[0].id, "two-sum");
        assert!(export_res.warnings.is_empty());

        assert_eq!(
            detect_archive_kind(&zip_path).unwrap(),
            DetectedArchiveKind::Xcpc
        );

        let import_res = import_xcpc_package(
            &dst_ws,
            &zip_path,
            &ImportXcpcOptions {
                target_id: Some("two-sum-copy".into()),
                group: Some("Imported".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(import_res.kind, XcpcPackageKind::Problem);
        assert_eq!(import_res.group.as_deref(), Some("Imported"));
        assert_eq!(import_res.problems.len(), 1);
        assert_eq!(import_res.problems[0].id, "two-sum-copy");
        assert_eq!(import_res.problems[0].samples_count, 1);
        assert_eq!(import_res.problems[0].generators_count, 1);
        assert_eq!(import_res.problems[0].solutions_count, 1);
        assert_eq!(import_res.problems[0].assets_count, 1);
        assert!(import_res.problems[0].has_validator);
        assert_eq!(import_res.problems[0].checker, "custom");

        // Verify files match byte-for-byte and garbage was skipped.
        assert!(
            !dst_ws
                .root()
                .join("problems/two-sum-copy/.DS_Store")
                .exists()
        );
        assert_eq!(
            fs::read(dst_ws.root().join("problems/two-sum-copy/assets/fig.bin")).unwrap(),
            b"\x89PNG\r\n"
        );
        assert_eq!(
            fs::read(
                dst_ws
                    .root()
                    .join("problems/two-sum-copy/grader/grader.cpp")
            )
            .unwrap(),
            b"int main(){}\n"
        );
        let toml_text =
            fs::read_to_string(dst_ws.root().join("problems/two-sum-copy/problem.toml")).unwrap();
        assert!(toml_text.contains("custom_unknown_field = \"preserved\""));
        assert!(toml_text.contains("group = \"Imported\""));
    }

    #[test]
    fn contest_round_trip_with_frozen_snapshot_and_missing_problem_warning() {
        let (_src_dir, src_ws) = make_workspace();
        let (_dst_dir, dst_ws) = make_workspace();
        seed_rich_problem(&src_ws, "p-a");

        // Write a frozen contest referencing p-a (exists) and p-deleted (deleted after freeze).
        src_ws
            .write(
                "contests/icpc-2026/template.typ",
                b"// custom contest template\n",
            )
            .unwrap();
        src_ws
            .write("contests/icpc-2026/assets/logo.png", b"LOGO")
            .unwrap();
        src_ws
            .write("contests/icpc-2026/snapshot/icpc-2026.pdf", b"%PDF-1.7")
            .unwrap();
        // Seed snapshot/A from p-a's frozen snapshot (while snapshot/B is absent).
        for rel in [
            "problem.toml",
            "statement.md",
            "statement.en.md",
            "editorial.md",
            "samples/01.in",
            "samples/01.ans",
            "assets/fig.png",
            "checker.cpp",
            "validator.cpp",
            "solutions/std.cpp",
            "generators/gen.cpp",
            "tests/01.in",
        ] {
            if let Ok(bytes) = src_ws.read_bytes(&format!("problems/p-a/{rel}")) {
                src_ws
                    .write(&format!("contests/icpc-2026/snapshot/A/{rel}"), &bytes)
                    .unwrap();
            }
        }
        src_ws
            .write(
                "contests/icpc-2026/contest.toml",
                br#"name = "ICPC 2026"
language = "chinese"
frozen = true

[[problem]]
id = "p-a"
label = "A"

[[problem]]
id = "p-deleted"
label = "B"
"#,
            )
            .unwrap();

        let out_dir = TempDir::new().unwrap();
        let zip_path = out_dir.path().join("icpc-2026.xcpc.zip");
        let export_res = export_xcpc_package(
            &src_ws,
            &ExportTarget::Contest("icpc-2026".into()),
            &ExportXcpcOptions {
                output_path: zip_path.clone(),
            },
        )
        .unwrap();
        assert_eq!(export_res.artifacts[0].kind, XcpcPackageKind::Contest);
        assert_eq!(export_res.artifacts[0].problems_count, 1);
        assert!(
            export_res
                .warnings
                .iter()
                .any(|w| w.code == "missing_referenced_problem")
        );

        let import_res =
            import_xcpc_package(&dst_ws, &zip_path, &ImportXcpcOptions::default()).unwrap();
        assert_eq!(import_res.kind, XcpcPackageKind::Contest);
        assert_eq!(import_res.contest_id.as_deref(), Some("icpc-2026"));
        assert_eq!(import_res.group.as_deref(), Some("ICPC 2026"));
        assert_eq!(import_res.problems.len(), 1);
        assert!(
            dst_ws
                .root()
                .join("contests/icpc-2026/snapshot/icpc-2026.pdf")
                .is_file()
        );
        assert!(
            dst_ws
                .root()
                .join("contests/icpc-2026/template.typ")
                .is_file()
        );
        assert!(dst_ws.load_contest("icpc-2026").unwrap().meta.frozen);
    }

    #[test]
    fn import_rejects_conflict_without_partial_writes() {
        let (_src_dir, src_ws) = make_workspace();
        let (_dst_dir, dst_ws) = make_workspace();
        seed_rich_problem(&src_ws, "p-a");
        seed_rich_problem(&src_ws, "p-b");
        src_ws
            .write(
                "contests/c1/contest.toml",
                br#"name = "C1"
language = "chinese"

[[problem]]
id = "p-a"
label = "A"

[[problem]]
id = "p-b"
label = "B"
"#,
            )
            .unwrap();

        let out_dir = TempDir::new().unwrap();
        let zip_path = out_dir.path().join("c1.xcpc.zip");
        export_xcpc_package(
            &src_ws,
            &ExportTarget::Contest("c1".into()),
            &ExportXcpcOptions {
                output_path: zip_path.clone(),
            },
        )
        .unwrap();

        // Pre-create `p-b` in destination to trigger conflict.
        seed_rich_problem(&dst_ws, "p-b");

        let err =
            import_xcpc_package(&dst_ws, &zip_path, &ImportXcpcOptions::default()).unwrap_err();
        assert_eq!(err.code(), "target_exists");
        // Neither `p-a` nor `contests/c1` should have been written.
        assert!(!dst_ws.root().join("problems/p-a").exists());
        assert!(!dst_ws.root().join("contests/c1").exists());
    }

    #[test]
    fn detect_archive_kind_distinguishes_xcpc_polygon_and_unknown() {
        let dir = TempDir::new().unwrap();

        let xcpc_zip = dir.path().join("x.zip");
        let mut w = AtomicZipWriter::create(&xcpc_zip).unwrap();
        w.add_file("wrap/xcpc-package.toml", b"format_version = 1\n")
            .unwrap();
        w.finish().unwrap();
        assert_eq!(
            detect_archive_kind(&xcpc_zip).unwrap(),
            DetectedArchiveKind::Xcpc
        );

        let poly_zip = dir.path().join("p.zip");
        let mut w = AtomicZipWriter::create(&poly_zip).unwrap();
        w.add_file("problem.xml", b"<problem/>").unwrap();
        w.finish().unwrap();
        assert_eq!(
            detect_archive_kind(&poly_zip).unwrap(),
            DetectedArchiveKind::Polygon
        );

        let unk_zip = dir.path().join("u.zip");
        let mut w = AtomicZipWriter::create(&unk_zip).unwrap();
        w.add_file("hello.txt", b"hi").unwrap();
        w.finish().unwrap();
        assert_eq!(
            detect_archive_kind(&unk_zip).unwrap(),
            DetectedArchiveKind::Unknown
        );
    }

    #[test]
    fn unsupported_format_version_is_rejected() {
        let (_dst_dir, dst_ws) = make_workspace();
        let dir = TempDir::new().unwrap();
        let zip_path = dir.path().join("future.xcpc.zip");
        let mut w = AtomicZipWriter::create(&zip_path).unwrap();
        w.add_file(
            XCPC_PACKAGE_MANIFEST_FILE,
            br#"format_version = 99
kind = "problem"
id = "foo"
title = "Foo"
exported_at = "2026-12-03T00:00:00Z"
exporter_version = "9.0.0"
"#,
        )
        .unwrap();
        w.finish().unwrap();

        let err =
            import_xcpc_package(&dst_ws, &zip_path, &ImportXcpcOptions::default()).unwrap_err();
        assert_eq!(err.code(), "unsupported");
    }

    #[cfg(unix)]
    #[test]
    fn export_rejects_symlinks() {
        let (_src_dir, src_ws) = make_workspace();
        seed_rich_problem(&src_ws, "sym");
        std::os::unix::fs::symlink("/etc/hosts", src_ws.root().join("problems/sym/leak.txt"))
            .unwrap();
        let out_dir = TempDir::new().unwrap();
        let err = export_xcpc_package(
            &src_ws,
            &ExportTarget::Problem("sym".into()),
            &ExportXcpcOptions {
                output_path: out_dir.path().join("sym.xcpc.zip"),
            },
        )
        .unwrap_err();
        assert_eq!(err.code(), "invalid_format");
    }

    #[test]
    fn batch_export_exports_multiple_problems() {
        let (_src_dir, src_ws) = make_workspace();
        seed_rich_problem(&src_ws, "p1");
        seed_rich_problem(&src_ws, "p2");
        let out_dir = TempDir::new().unwrap();
        let res = export_xcpc_packages_batch(
            &src_ws,
            &["p1".into(), "p2".into()],
            out_dir.path(),
            None,
            None,
        )
        .unwrap();
        assert!(res.ok);
        assert_eq!(res.exported, 2);
        assert!(out_dir.path().join("p1.xcpc.zip").is_file());
        assert!(out_dir.path().join("p2.xcpc.zip").is_file());
    }
}

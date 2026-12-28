//! Shared CLI helpers, error adapters, interactive confirmation, workspace openers,
//! output writers, and path-containment guards for `xcpc`.

use std::io::{IsTerminal as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context as _;
use clap::{Args, ValueEnum};
use serde::Serialize;
use serde_json::json;
use xcpc_convert::publish::{Kind, Report, Target};
use xcpc_domain::{BatchItemStatus, BatchReport, Difficulty, Language, Patch};
use xcpc_engine::FontOptions;
use xcpc_storage::Workspace;

use crate::Cli;

/// An error with a machine-readable code, exit code, and optional localized human message.
#[derive(Debug)]
pub(crate) struct Fatal {
    pub(crate) code: &'static str,
    pub(crate) message: String,
    pub(crate) human: Option<String>,
    pub(crate) exit_code: u8,
}

impl From<xcpc_storage::Error> for Fatal {
    fn from(e: xcpc_storage::Error) -> Self {
        Fatal {
            code: e.code(),
            message: e.to_string(),
            human: Some(e.human_message()),
            exit_code: 2,
        }
    }
}

impl From<xcpc_judge::JudgeError> for Fatal {
    fn from(e: xcpc_judge::JudgeError) -> Self {
        Fatal {
            code: e.code(),
            message: e.to_string(),
            human: Some(e.human_message()),
            exit_code: 2,
        }
    }
}

impl From<xcpc_app::packages::PackageError> for Fatal {
    fn from(e: xcpc_app::packages::PackageError) -> Self {
        let exit_code = match &e {
            xcpc_app::packages::PackageError::Storage(_)
            | xcpc_app::packages::PackageError::Io { .. } => 2,
            _ => 1,
        };
        Fatal {
            code: e.code(),
            message: e.to_string(),
            human: Some(e.human_message()),
            exit_code,
        }
    }
}

impl From<xcpc_plugin::PluginError> for Fatal {
    fn from(e: xcpc_plugin::PluginError) -> Self {
        Fatal {
            code: e.code(),
            message: e.to_string(),
            human: None,
            exit_code: 2,
        }
    }
}

impl From<xcpc_sync::SyncError> for Fatal {
    fn from(e: xcpc_sync::SyncError) -> Self {
        Fatal {
            code: e.code(),
            message: e.detail_message(),
            human: e.human_message(),
            exit_code: 2,
        }
    }
}

impl From<anyhow::Error> for Fatal {
    fn from(e: anyhow::Error) -> Self {
        match e.downcast::<xcpc_storage::Error>() {
            Ok(e) => e.into(),
            Err(e) => match e.downcast::<xcpc_plugin::PluginError>() {
                Ok(e) => e.into(),
                Err(e) => Fatal {
                    code: "failed",
                    message: format!("{e:#}"),
                    human: None,
                    exit_code: 2,
                },
            },
        }
    }
}

#[derive(Args)]
pub(crate) struct What {
    pub(crate) kind: TargetKind,
    pub(crate) id: String,
    /// The editorial book instead of the statements.
    #[arg(long)]
    pub(crate) editorial: bool,
    /// The language to set a single problem in (a contest has its own).
    #[arg(long)]
    pub(crate) language: Option<Lang>,
}

impl What {
    pub(crate) fn target(&self) -> Target {
        match self.kind {
            TargetKind::Problem => Target::Problem(self.id.clone()),
            TargetKind::Contest => Target::Contest(self.id.clone()),
        }
    }

    pub(crate) fn kind(&self) -> Kind {
        if self.editorial {
            Kind::Editorial
        } else {
            Kind::Statements
        }
    }

    pub(crate) fn language(&self) -> Option<Language> {
        self.language.map(Lang::into_language)
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum TargetKind {
    Problem,
    Contest,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum CliCheckStage {
    Draft,
    Ready,
    Release,
}

impl CliCheckStage {
    pub(crate) fn into_stage(self) -> xcpc_domain::CheckStage {
        match self {
            CliCheckStage::Draft => xcpc_domain::CheckStage::Draft,
            CliCheckStage::Ready => xcpc_domain::CheckStage::Ready,
            CliCheckStage::Release => xcpc_domain::CheckStage::Release,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum Lang {
    #[value(alias = "zh")]
    Chinese,
    #[value(alias = "en")]
    English,
}

impl Lang {
    pub(crate) fn into_language(self) -> Language {
        match self {
            Lang::Chinese => Language::Chinese,
            Lang::English => Language::English,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Output {
    #[serde(flatten)]
    pub(crate) report: Report,
    pub(crate) outputs: Vec<String>,
}

pub(crate) fn exit_code_for_ok(ok: bool) -> ExitCode {
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

pub(crate) fn emit_json_outcome(ok: bool, mut payload: serde_json::Value) -> ExitCode {
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("ok".to_owned(), json!(ok));
    } else {
        payload = json!({
            "ok": ok,
            "data": payload,
        });
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&payload).expect("serializable")
    );
    exit_code_for_ok(ok)
}

pub(crate) enum ConfirmExpect<'a> {
    Exact(&'a str),
    Yes,
}

pub(crate) fn confirm_or_fail(
    cli: &Cli,
    kind: &str,
    target: &str,
    expect: ConfirmExpect<'_>,
) -> Result<(), Fatal> {
    if cli.json || !std::io::stdin().is_terminal() {
        return Err(Fatal {
            code: "unconfirmed",
            message: format!(
                "pass `--yes` to confirm {kind} `{target}` in non-interactive or `--json` mode"
            ),
            human: Some(format!(
                "非交互或 `--json` 模式下请使用 `--yes` 确认操作 {kind}「{target}」。"
            )),
            exit_code: 2,
        });
    }
    match expect {
        ConfirmExpect::Exact(id) => eprint!("Type `{id}` to confirm: "),
        ConfirmExpect::Yes => {
            eprint!("Delete {kind} ({target})? Type \"yes\" to confirm: ")
        }
    }
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    let n = std::io::stdin().read_line(&mut line).map_err(|e| Fatal {
        code: "io",
        message: e.to_string(),
        human: None,
        exit_code: 2,
    })?;
    let matched = n > 0
        && match expect {
            ConfirmExpect::Exact(id) => line.trim() == id,
            ConfirmExpect::Yes => {
                matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
            }
        };
    if !matched {
        return Err(Fatal {
            code: "unconfirmed",
            message: "confirmation did not match".into(),
            human: Some("输入未确认或与目标不匹配，已取消操作。".into()),
            exit_code: 2,
        });
    }
    Ok(())
}

pub(crate) fn fonts(cli: &Cli) -> FontOptions {
    let mut fonts = FontOptions::from_env();
    fonts.system |= cli.system_fonts;
    fonts
}

pub(crate) fn open_workspace(cli: &Cli) -> Result<Workspace, Fatal> {
    let ws = match (&cli.workspace, std::env::var_os("XCPC_WORKSPACE")) {
        (Some(dir), _) => Workspace::open(dir, cli.read_only)?,
        (None, Some(dir)) => Workspace::open(dir, cli.read_only)?,
        (None, None) => Workspace::discover(".", cli.read_only)?,
    };
    Ok(ws)
}

pub(crate) fn open_workspace_optional(cli: &Cli) -> Result<Option<Workspace>, Fatal> {
    match (&cli.workspace, std::env::var_os("XCPC_WORKSPACE")) {
        (Some(dir), _) => Ok(Some(Workspace::open(dir, cli.read_only)?)),
        (None, Some(dir)) => Ok(Some(Workspace::open(dir, cli.read_only)?)),
        (None, None) => Ok(Workspace::discover(".", cli.read_only).ok()),
    }
}

pub(crate) fn resolve_data_dir() -> Result<PathBuf, Fatal> {
    xcpc_sync::default_data_dir().ok_or_else(|| Fatal {
        code: "invalid_data_dir",
        message: "cannot determine global data directory (set XCPC_DATA_DIR or HOME)".to_owned(),
        human: Some("无法定位全局数据目录，请设置 XCPC_DATA_DIR 或 HOME 环境变量。".to_owned()),
        exit_code: 2,
    })
}

pub(crate) fn flag_patch<T>(set: Option<T>, clear: bool) -> Patch<T> {
    if clear {
        Patch::Clear
    } else if let Some(v) = set {
        Patch::Set(v)
    } else {
        Patch::Keep
    }
}

pub(crate) fn split_plugin_ref<'a>(raw: &'a str, label: &str) -> Result<(&'a str, &'a str), Fatal> {
    let Some((plugin_id, item_id)) = raw.split_once(':') else {
        return Err(Fatal {
            code: "invalid_arguments",
            message: format!("expected `<plugin>:{label}` format, got {raw:?}"),
            human: Some(format!(
                "参数格式应为 `<plugin>:{label}`，实际收到「{raw}」。"
            )),
            exit_code: 2,
        });
    };
    let plugin_id = plugin_id.trim();
    let item_id = item_id.trim();
    if plugin_id.is_empty() || item_id.is_empty() || item_id.contains(':') {
        return Err(Fatal {
            code: "invalid_arguments",
            message: format!("invalid `<plugin>:{label}` reference: {raw:?}"),
            human: Some(format!("无效的 `<plugin>:{label}` 引用：「{raw}」。")),
            exit_code: 2,
        });
    }
    Ok((plugin_id, item_id))
}

/// Parses `<LEVEL> <ID>...` (or `--clear <ID>...`) for the difficulty commands.
pub(crate) fn parse_difficulty_args(
    clear: bool,
    args: &[String],
) -> Result<(Option<Difficulty>, &[String]), Fatal> {
    if clear {
        return Ok((None, args));
    }
    let level = args.first().and_then(|a| a.trim().parse::<i64>().ok());
    match (level.and_then(Difficulty::from_level), args.len() >= 2) {
        (Some(d), true) => Ok((Some(d), &args[1..])),
        _ => Err(Fatal {
            code: "invalid_arguments",
            message: "expected `<1-5> <ID>...` (or `--clear <ID>...`)".to_owned(),
            human: Some(
                "请提供难度（1 很简单 … 5 很难）和至少一个题目（或使用 `--clear <ID>...` 清除难度）。"
                    .to_owned(),
            ),
            exit_code: 2,
        }),
    }
}

/// A CLI difficulty level (`1..=5`, already range-checked by clap).
pub(crate) fn level(v: Option<u8>) -> Option<Difficulty> {
    v.and_then(|v| Difficulty::from_level(i64::from(v)))
}

pub(crate) fn finish_batch(cli: &Cli, report: &BatchReport, verb: &str) -> ExitCode {
    if cli.json {
        println!(
            "{}",
            serde_json::to_string_pretty(report).expect("serializable")
        );
    } else {
        println!(
            "{verb}: total={} succeeded={} skipped={} failed={}",
            report.total, report.succeeded, report.skipped, report.failed
        );
        for item in &report.items {
            let tag = match item.status {
                BatchItemStatus::Ok => "ok",
                BatchItemStatus::Skipped => "skipped",
                BatchItemStatus::Failed => "failed",
            };
            if let Some(ref msg) = item.message {
                println!("  [{tag}] {}: {msg}", item.id);
            } else if let Some(ref code) = item.code {
                println!("  [{tag}] {}: {code}", item.id);
            } else {
                println!("  [{tag}] {}", item.id);
            }
        }
    }
    exit_code_for_ok(report.ok)
}

/// Resolves `path` to an absolute canonicalized path built on [`xcpc_storage::canonicalize_clean`],
/// handling relative paths, `..` traversal, symlinks (including dangling symlinks and dangling
/// intermediate symlink directories), and non-existent trailing components.
pub(crate) fn resolve_path_for_containment(path: &Path) -> PathBuf {
    resolve_path_for_containment_depth(path, 0)
}

fn apply_tail(mut base: PathBuf, tail: &[Component<'_>]) -> PathBuf {
    for comp in tail.iter().rev() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                base.pop();
            }
            Component::Normal(seg) => {
                base.push(seg);
            }
            Component::RootDir | Component::Prefix(_) => {}
        }
    }
    base
}

fn resolve_path_for_containment_depth(path: &Path, depth: u8) -> PathBuf {
    let abs = if path.is_absolute() {
        xcpc_storage::strip_verbatim_prefix(path)
    } else {
        std::env::current_dir()
            .map(|cwd| xcpc_storage::strip_verbatim_prefix(&cwd))
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };

    if depth < 40
        && let Ok(meta) = std::fs::symlink_metadata(&abs)
        && meta.file_type().is_symlink()
        && let Ok(target) = std::fs::read_link(&abs)
    {
        let clean_target = xcpc_storage::strip_verbatim_prefix(&target);
        let next = if clean_target.is_absolute() {
            clean_target
        } else {
            abs.parent()
                .unwrap_or_else(|| Path::new("."))
                .join(clean_target)
        };
        return resolve_path_for_containment_depth(&next, depth + 1);
    }

    if let Ok(canon) = xcpc_storage::canonicalize_clean(&abs) {
        return canon;
    }

    let mut cur = abs.as_path();
    let mut tail: Vec<Component<'_>> = Vec::new();
    while let Some(parent) = cur.parent() {
        if let Some(comp) = cur.components().next_back() {
            tail.push(comp);
        }
        cur = parent;

        // Handle dangling symlinks at intermediate ancestors (e.g. `<dangling-link>/sub/out.pdf`).
        if depth < 40
            && let Ok(meta) = std::fs::symlink_metadata(cur)
            && meta.file_type().is_symlink()
            && let Ok(target) = std::fs::read_link(cur)
        {
            let clean_target = xcpc_storage::strip_verbatim_prefix(&target);
            let target_base = if clean_target.is_absolute() {
                clean_target
            } else {
                cur.parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(clean_target)
            };
            let next = apply_tail(target_base, &tail);
            return resolve_path_for_containment_depth(&next, depth + 1);
        }

        if let Ok(base) = xcpc_storage::canonicalize_clean(cur) {
            return apply_tail(base, &tail);
        }
    }

    abs
}

/// Refuses writes targeting any path inside a read-only workspace (including via relative
/// traversal, symlinks, or dangling symlinks), while allowing explicit paths outside the workspace.
pub(crate) fn reject_if_inside_read_only_workspace(
    ws: &Workspace,
    path: &Path,
) -> Result<(), Fatal> {
    if !ws.is_read_only() {
        return Ok(());
    }
    let canon_root = xcpc_storage::canonicalize_clean(ws.root())
        .unwrap_or_else(|_| xcpc_storage::strip_verbatim_prefix(ws.root()));
    let resolved = resolve_path_for_containment(path);
    if resolved == canon_root || resolved.starts_with(&canon_root) {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    Ok(())
}

/// Atomically writes bytes to an explicit user-specified path, creating parent directories if needed.
/// Refused when `ws` is read-only and `path` resolves inside the workspace root.
pub(crate) fn write_explicit_file(
    ws: &Workspace,
    path: &Path,
    bytes: &[u8],
) -> Result<String, Fatal> {
    reject_if_inside_read_only_workspace(ws, path)?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    xcpc_storage::write_atomic(path, bytes)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(path.display().to_string())
}

/// Writes to `explicit` (refused if inside a read-only workspace, allowed outside), else to
/// `default` in the workspace (atomic, sandboxed, refused when read-only).
pub(crate) fn write_output(
    ws: &Workspace,
    explicit: Option<&PathBuf>,
    default: &str,
    bytes: &[u8],
) -> Result<String, Fatal> {
    match explicit {
        Some(path) => write_explicit_file(ws, path, bytes),
        None => {
            ws.write(default, bytes)?;
            Ok(ws.root().join(default).display().to_string())
        }
    }
}

/// `contest`: the contest being checked, so a re-check hint carries `--contest` when that
/// contest overrides the problem's limits.
pub(crate) fn print_report(
    report: &Report,
    outputs: &[String],
    contest: Option<(&Workspace, &str)>,
) {
    for d in &report.diagnostics {
        eprintln!("{}", d.display());
        for hint in &d.hints {
            eprintln!("  提示：{hint}");
        }
        if matches!(
            d.code.as_deref(),
            Some("package_unverified" | "package_stale" | "package_failed")
        ) && let Some(slug) = d
            .file
            .as_deref()
            .and_then(|f| f.strip_prefix("problems/"))
            .and_then(|rest| rest.split('/').next())
            .filter(|s| !s.is_empty())
        {
            let in_contest = contest
                .map(|(_, cid)| format!(" --contest {cid}"))
                .unwrap_or_default();
            eprintln!("  提示：请先运行 `xcpc package build {slug} --strict{in_contest}`");
        }
    }
    if let Some(pages) = report.pages {
        eprintln!("{pages} page(s) in {} ms", report.compile_ms);
    }
    for p in &report.problems {
        eprintln!(
            "  {} {}: page {} ({} page(s))",
            p.label, p.id, p.first, p.count
        );
    }
    for path in outputs {
        eprintln!("wrote {path}");
    }
}

pub(crate) fn finish(cli: &Cli, out: Output) -> ExitCode {
    let ok = out.report.ok;
    if cli.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&out).expect("serializable")
        );
    } else {
        print_report(&out.report, &out.outputs, None);
    }
    exit_code_for_ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn init_read_only_workspace(dir: &Path) -> Workspace {
        let ws_dir = dir.join("ws");
        std::fs::create_dir_all(&ws_dir).unwrap();
        xcpc_storage::init_workspace(&ws_dir).unwrap();
        Workspace::open(&ws_dir, true).unwrap()
    }

    #[test]
    fn reject_blocks_non_existent_trailing_paths_inside_read_only_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = init_read_only_workspace(tmp.path());

        let nested_new = ws.root().join("build").join("deep").join("out.pdf");
        let err = reject_if_inside_read_only_workspace(&ws, &nested_new).unwrap_err();
        assert_eq!(err.code, "read_only");

        let outside = tmp.path().join("outside").join("new.pdf");
        assert!(reject_if_inside_read_only_workspace(&ws, &outside).is_ok());

        let reenter = outside.join("..").join("..").join("ws").join("new.pdf");
        let err = reject_if_inside_read_only_workspace(&ws, &reenter).unwrap_err();
        assert_eq!(err.code, "read_only");
    }

    #[test]
    fn allow_any_path_when_workspace_is_writable() {
        let tmp = tempfile::tempdir().unwrap();
        let ws_dir = tmp.path().join("ws");
        std::fs::create_dir_all(&ws_dir).unwrap();
        let ws = xcpc_storage::init_workspace(&ws_dir).unwrap();
        assert!(reject_if_inside_read_only_workspace(&ws, &ws.root().join("out.pdf")).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn reject_handles_symlinks_and_dangling_symlinks_into_read_only_workspace() {
        use std::os::unix::fs::symlink;

        let tmp = tempfile::tempdir().unwrap();
        let ws = init_read_only_workspace(tmp.path());

        // Symlink outside workspace pointing to existing workspace directory.
        let link_to_ws = tmp.path().join("link_to_ws");
        symlink(ws.root(), &link_to_ws).unwrap();
        let err =
            reject_if_inside_read_only_workspace(&ws, &link_to_ws.join("out.pdf")).unwrap_err();
        assert_eq!(err.code, "read_only");

        // Dangling symlink pointing directly to a non-existent file inside workspace.
        let dangling_file = tmp.path().join("dangling_file");
        symlink(ws.root().join("does_not_exist.pdf"), &dangling_file).unwrap();
        let err = reject_if_inside_read_only_workspace(&ws, &dangling_file).unwrap_err();
        assert_eq!(err.code, "read_only");

        // Dangling symlink pointing to a non-existent directory inside workspace, with trailing path.
        let dangling_dir = tmp.path().join("dangling_dir");
        symlink(ws.root().join("future_dir"), &dangling_dir).unwrap();
        let err = reject_if_inside_read_only_workspace(&ws, &dangling_dir.join("nested/out.pdf"))
            .unwrap_err();
        assert_eq!(err.code, "read_only");

        // Symlink inside workspace pointing outside workspace is allowed.
        let outside_dir = tmp.path().join("outside_dir");
        std::fs::create_dir_all(&outside_dir).unwrap();
        let escape_link = ws.root().join("escape_link");
        symlink(&outside_dir, &escape_link).unwrap();
        assert!(reject_if_inside_read_only_workspace(&ws, &escape_link.join("ok.pdf")).is_ok());
    }
}

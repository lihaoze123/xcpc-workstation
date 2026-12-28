//! Phase 11C: the practice workbench's Core side (训练 → 做题 → 本地 / 工作台 / 小窗).
//!
//! Every call takes a problem directory the GUI got from [`State::practice_local_list`] or
//! [`State::practice_open`]; it must sit inside the practice root and hold `meta.toml`, so the
//! GUI can never reach outside it. Writes are atomic and refused on a read-only workspace.
//! Compilation and runs go through `xcpc-judge`'s pure C++ practice core (PCH, `-DLOCAL`,
//! `-I <workspace>/snippets`, separate `stderr`, ASan/UBSan, stress).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};
use xcpc_domain::BundleOptions;
use xcpc_judge::{
    DEFAULT_STRESS_MAX_ITERATIONS, DEFAULT_STRESS_TIMEOUT_SECS, PracticeRunRequest,
    PracticeSampleCase, PracticeStressRequest, discover_sample_cases,
};
use xcpc_storage::{
    CompanionTask, PRACTICE_META_FILE, PracticeConfig, PracticeMeta, PracticeProblemEntry,
    PracticeProblemSpec, Workspace, ingest_companion_task, open_or_create_practice_problem,
    read_practice_meta, save_hack_to_samples, scan_practice_problems, write_atomic,
    write_practice_meta,
};

use crate::companion::CompanionProblem;
use crate::info::{err_json, ok_json};
use crate::state::State;
use crate::types::JsonReportResultJs;

/// The practice root and settings, as 设置 shows them.
#[derive(Debug, Clone, Serialize)]
pub struct PracticeSettingsView {
    pub config: PracticeConfig,
    /// The effective root (`root_dir`, else `<workspace>/practice`); `None` when neither exists.
    pub root: Option<PathBuf>,
    /// A custom `template.cpp` (workspace or global) is in use (else the built-in skeleton).
    pub custom_template: bool,
    /// Path of the active custom `template.cpp`, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_path: Option<PathBuf>,
    /// Active template scope: `"workspace"`, `"global"`, or `"builtin"`.
    pub template_scope: String,
}

/// Maximum UTF-8 bytes returned by [`State::practice_read_source`] (128 KiB, spec §4.1).
pub const MAX_PRACTICE_READ_SOURCE_BYTES: usize = 128 * 1024;

/// Read-only inline source preview returned by [`State::practice_read_source`] (spec §4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PracticeSourcePreview {
    pub exists: bool,
    pub file_name: String,
    pub code: String,
    pub total_lines: usize,
    pub truncated: bool,
}

/// One local problem plus its 做题 status key.
#[derive(Debug, Clone, Serialize)]
pub struct LocalPracticeEntry {
    #[serde(flatten)]
    pub entry: PracticeProblemEntry,
    /// The `training/logs.jsonl` identity this directory maps to (lowercase).
    pub log_key: String,
}

/// 训练 → 做题 → 本地.
#[derive(Debug, Clone, Serialize)]
pub struct LocalPracticeList {
    pub root: Option<PathBuf>,
    pub problems: Vec<LocalPracticeEntry>,
}

/// One sample as the workbench edits it.
#[derive(Debug, Clone, Serialize)]
pub struct BenchSample {
    pub name: String,
    pub input: String,
    pub expected: Option<String>,
}

/// `main.cpp` for the light code box, with a hash to detect external edits.
#[derive(Debug, Clone, Serialize)]
pub struct BenchSource {
    pub text: String,
    pub hash: String,
}

/// Everything the workbench shows for one directory.
#[derive(Debug, Clone, Serialize)]
pub struct BenchDetail {
    #[serde(flatten)]
    pub entry: LocalPracticeEntry,
    pub samples: Vec<BenchSample>,
    pub source: Option<BenchSource>,
    pub has_brute: bool,
    pub has_gen: bool,
    /// The other problems of the same contest next to this one (itself included, by index);
    /// empty for a problem on its own, so the practice window shows no problem row.
    pub siblings: Vec<BenchSibling>,
}

/// One problem of the contest the open problem belongs to (the practice window's A B C … row).
#[derive(Debug, Clone, Serialize)]
pub struct BenchSibling {
    pub dir: PathBuf,
    pub index: String,
    pub title: String,
    pub log_key: String,
}

/// 复制代码's result (see [`State::practice_bundle`]).
#[derive(Debug, Clone, Serialize)]
pub struct PracticeBundle {
    pub code: String,
    /// The used snippets could not be told apart: every snippet was expanded.
    pub all_snippets: bool,
    /// The snippets in `code`.
    pub snippets: Vec<String>,
}

/// 「添加单题」: what [`State::practice_new`] made, plus the 做题 key its status lives under.
#[derive(Debug, Clone, Serialize)]
pub struct PracticeNewResult {
    pub dir: PathBuf,
    pub log_key: String,
}

/// 「打开做题」 from a 做题 row or a typed URL / key.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PracticeOpenRequest {
    /// URL, `<platform>:<key>`, `vp:<contest>/<label>` or a custom slug.
    pub target: String,
    pub title: Option<String>,
    pub url: Option<String>,
}

fn deserialize_some<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

/// Fields the workbench changes in `meta.toml`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PracticeMetaPatch {
    pub checker: Option<String>,
    pub time_limit_ms: Option<u32>,
    pub memory_limit_mb: Option<u32>,
    pub elapsed_seconds: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub cpp_std: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub define_local: Option<Option<bool>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub extra_flags: Option<Option<Vec<String>>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub extra_flags_raw: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub use_pch: Option<Option<bool>>,
    pub clear_compile_overrides: Option<bool>,
}

fn resolve_custom_checker_path(problem_dir: &Path, raw: &str) -> PathBuf {
    let path = Path::new(raw);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        problem_dir.join(path)
    }
}

fn validate_practice_checker(problem_dir: &Path, raw: &str) -> Result<String, JsonReportResultJs> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(err_json("invalid_checker", "评测器名称或路径不能为空。"));
    }
    if xcpc_judge::is_standard_checker(trimmed) {
        return Ok(trimmed.to_owned());
    }
    let resolved = resolve_custom_checker_path(problem_dir, trimmed);
    let is_regular = std::fs::metadata(&resolved)
        .map(|m| m.is_file())
        .unwrap_or(false);
    if !is_regular {
        return Err(err_json(
            "invalid_checker",
            format!("找不到自定义评测器文件：{trimmed}"),
        ));
    }
    Ok(trimmed.to_owned())
}

fn resolve_checker_for_run(problem_dir: &Path, raw: &str) -> Result<String, JsonReportResultJs> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok("wcmp".to_owned());
    }
    if xcpc_judge::is_standard_checker(trimmed) {
        return Ok(trimmed.to_owned());
    }
    let resolved = resolve_custom_checker_path(problem_dir, trimmed);
    let is_regular = std::fs::metadata(&resolved)
        .map(|m| m.is_file())
        .unwrap_or(false);
    if !is_regular {
        return Err(err_json(
            "invalid_checker",
            format!("找不到自定义评测器文件：{trimmed}"),
        ));
    }
    Ok(resolved.to_string_lossy().into_owned())
}

/// The `training/logs.jsonl` key a practice `problem_key` maps to: lowercase, with local VP
/// problems (`vp:<contest>/<label>`) under their board identity (`board:<contest>/<label>`).
pub fn practice_log_key(problem_key: &str) -> String {
    let lower = problem_key.trim().to_ascii_lowercase();
    match lower.strip_prefix("vp:") {
        Some(rest) => format!("board:{rest}"),
        None => lower,
    }
}

fn local_entry(entry: PracticeProblemEntry) -> LocalPracticeEntry {
    let log_key = practice_log_key(&entry.meta.problem_key);
    LocalPracticeEntry { entry, log_key }
}

fn content_hash(text: &str) -> String {
    // FNV-1a: enough to notice an external edit between load and save.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn valid_sample_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A link or a known `<platform>:<key>`, as opposed to a bare title (which may hold a colon).
fn looks_like_problem_link(input: &str) -> bool {
    if input.starts_with("http://") || input.starts_with("https://") {
        return true;
    }
    input.split_once(':').is_some_and(|(p, rest)| {
        !rest.trim().is_empty()
            && matches!(
                p.trim().to_ascii_lowercase().as_str(),
                "cf" | "codeforces" | "atc" | "at" | "atcoder" | "lg" | "luogu" | "nc" | "nowcoder"
            )
    })
}

/// A title as one folder name: path separators, colons and control characters become `-`.
fn title_dir_segment(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for ch in title.trim().chars() {
        if matches!(ch, '/' | '\\' | ':') || ch.is_control() {
            if !out.ends_with('-') {
                out.push('-');
            }
        } else {
            out.push(ch);
        }
    }
    let out = out.trim_matches(|c: char| c == '-' || c == '.' || c.is_whitespace());
    out.to_owned()
}

/// The problems of the same contest as `dir` anywhere under the practice root (same platform and
/// contest in `meta.toml`, whatever the folder layout), by index. Empty unless there are at least two.
fn contest_siblings(root: &Path, dir: &Path) -> Vec<BenchSibling> {
    let Ok(meta) = read_practice_meta(dir) else {
        return Vec::new();
    };
    let Some(contest) = meta.contest.as_deref().filter(|c| !c.trim().is_empty()) else {
        return Vec::new();
    };
    let Ok(entries) = xcpc_storage::scan_practice_problems(root) else {
        return Vec::new();
    };
    let mut out: Vec<BenchSibling> = entries
        .into_iter()
        .filter(|e| e.meta.platform == meta.platform && e.meta.contest.as_deref() == Some(contest))
        .map(|e| BenchSibling {
            index: e.meta.index.clone().unwrap_or_else(|| e.meta.title.clone()),
            title: e.meta.title.clone(),
            log_key: practice_log_key(&e.meta.problem_key),
            dir: e.dir,
        })
        .collect();
    if out.len() < 2 {
        return Vec::new();
    }
    out.sort_by(|a, b| a.index.cmp(&b.index).then_with(|| a.dir.cmp(&b.dir)));
    out
}

fn effective_source_file_in(dir: &Path) -> String {
    read_practice_meta(dir)
        .map(|m| m.effective_source_file().to_owned())
        .unwrap_or_else(|_| xcpc_storage::DEFAULT_PRACTICE_SOURCE_FILE.to_owned())
}

fn entry_for_dir(root: &Path, dir: &Path) -> Result<PracticeProblemEntry, JsonReportResultJs> {
    let meta = read_practice_meta(dir).map_err(storage_err)?;
    let rel = dir.strip_prefix(root).unwrap_or(dir);
    let rel_path = rel
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    let group = rel_path.split('/').next().unwrap_or("").to_owned();
    let sample_count = std::fs::read_dir(dir.join("samples"))
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("in"))
                .count()
        })
        .unwrap_or(0);
    let source_file = meta.effective_source_file().to_owned();
    let has_main_cpp = dir.join(&source_file).is_file();
    Ok(PracticeProblemEntry {
        dir: dir.to_path_buf(),
        rel_path,
        group,
        meta,
        sample_count,
        source_file,
        has_main_cpp,
        main_cpp_created: false,
        has_stress: dir.join("stress").is_dir(),
    })
}

fn storage_err(e: xcpc_storage::Error) -> JsonReportResultJs {
    err_json(e.code(), e.to_string())
}

fn judge_err(e: xcpc_judge::JudgeError) -> JsonReportResultJs {
    err_json(e.code(), e.human_message())
}

/// Builds the external editor command for `preset` (`{file}` / `{dir}` substituted).
/// When `folder` is `Some`, VS Code and Cursor open `folder` (the practice root, so its
/// `.vscode/` applies to every problem) with `file` focused; when `None`, they open `file`
/// alone. On Windows, built-in presets return the bare executable name and `spawn_editor`
/// resolves the native binary directly without `cmd /C`. Returns `None` when the preset is
/// unknown or the custom template is empty.
pub fn editor_command(
    preset: &str,
    custom: &str,
    file: &Path,
    dir: &Path,
    folder: Option<&Path>,
) -> Option<(String, Vec<String>)> {
    let f = file.to_string_lossy().into_owned();
    let d = dir.to_string_lossy().into_owned();
    let root = folder.map(|p| p.to_string_lossy().into_owned());
    let workspace_or_file = |f: String| match root {
        Some(r) => vec![r, f],
        None => vec![f],
    };
    match preset.trim() {
        "vscode" | "" => Some(("code".to_owned(), workspace_or_file(f))),
        "cursor" => Some(("cursor".to_owned(), workspace_or_file(f))),
        "clion" => Some(("clion".to_owned(), vec![f])),
        "nvim" => Some(terminal_command(&["nvim".to_owned(), f])),
        "custom" => {
            let parts = split_command_template(custom);
            let mut it = parts
                .into_iter()
                .map(|p| p.replace("{file}", &f).replace("{dir}", &d));
            let program = it.next()?;
            Some((program, it.collect()))
        }
        _ => None,
    }
}

fn preset_needs_console(preset: &str) -> bool {
    preset.trim() == "nvim"
}

/// Wraps a terminal program (Neovim) in the platform's terminal emulator.
/// On Windows, returns the program and arguments directly so `spawn_editor` can launch it
/// with `CREATE_NEW_CONSOLE` without invoking `cmd /C start`.
fn terminal_command(cmd: &[String]) -> (String, Vec<String>) {
    if cfg!(windows) {
        let Some((program, args)) = cmd.split_first() else {
            return (String::new(), Vec::new());
        };
        return (program.clone(), args.to_vec());
    }
    if cfg!(target_os = "macos") {
        let line = cmd
            .iter()
            .map(|a| format!("'{}'", a.replace('\'', "'\\''")))
            .collect::<Vec<_>>()
            .join(" ");
        let script = format!(
            "tell application \"Terminal\" to do script \"{}\"",
            line.replace('\\', "\\\\").replace('"', "\\\"")
        );
        return ("osascript".to_owned(), vec!["-e".to_owned(), script]);
    }
    let term = std::env::var("TERMINAL")
        .ok()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| {
            [
                "kitty",
                "alacritty",
                "wezterm",
                "foot",
                "ghostty",
                "gnome-terminal",
                "konsole",
                "xterm",
            ]
            .into_iter()
            .find(|t| which(t))
            .map(str::to_owned)
        })
        .unwrap_or_else(|| "xterm".to_owned());
    let name = Path::new(&term)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut args = match name.as_str() {
        "wezterm" => vec!["start".to_owned(), "--".to_owned()],
        "gnome-terminal" => vec!["--".to_owned()],
        "kitty" | "foot" => Vec::new(),
        _ => vec!["-e".to_owned()],
    };
    args.extend(cmd.iter().cloned());
    (term, args)
}

fn which(bin: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|p| p.join(bin).is_file()))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn parse_windows_pathext(pathext_env: Option<&OsStr>) -> Vec<String> {
    let mut exts: Vec<String> = pathext_env
        .and_then(|v| v.to_str())
        .map(|raw| {
            raw.split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| {
                    if s.starts_with('.') {
                        s.to_owned()
                    } else {
                        format!(".{s}")
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    if exts.is_empty() {
        exts = [".COM", ".EXE", ".BAT", ".CMD"]
            .into_iter()
            .map(str::to_owned)
            .collect();
    }
    exts
}

#[cfg_attr(not(windows), allow(dead_code))]
fn has_pathext_extension(program: &str, pathext: &[String]) -> bool {
    let lower = program.to_ascii_lowercase();
    pathext
        .iter()
        .any(|ext| lower.len() > ext.len() && lower.ends_with(&ext.to_ascii_lowercase()))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn find_file_in_dir(dir: &Path, filename: &str) -> Option<PathBuf> {
    let direct = dir.join(filename);
    if direct.is_file() {
        return Some(direct);
    }
    #[cfg(not(windows))]
    {
        let lower = filename.to_ascii_lowercase();
        let lower_path = dir.join(&lower);
        if lower_path.is_file() {
            return Some(lower_path);
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(filename)
                    && entry.path().is_file()
                {
                    return Some(entry.path());
                }
            }
        }
    }
    None
}

/// When VS Code or Cursor resolves to `<install>/bin/code.cmd` or `<install>/bin/cursor.cmd`,
/// prefer the sibling native `<install>/Code.exe` or `<install>/Cursor.exe` binary when present.
#[cfg_attr(not(windows), allow(dead_code))]
fn prefer_native_editor_binary(resolved: PathBuf) -> PathBuf {
    let Some(file_name) = resolved.file_name().and_then(|n| n.to_str()) else {
        return resolved;
    };
    let native_name = if file_name.eq_ignore_ascii_case("code.cmd") {
        "Code.exe"
    } else if file_name.eq_ignore_ascii_case("cursor.cmd") {
        "Cursor.exe"
    } else {
        return resolved;
    };
    let Some(bin_dir) = resolved.parent() else {
        return resolved;
    };
    if !bin_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
    {
        return resolved;
    }
    let Some(install_dir) = bin_dir.parent() else {
        return resolved;
    };
    find_file_in_dir(install_dir, native_name).unwrap_or(resolved)
}

/// Resolves a Windows executable by searching `PATH` with `PATHEXT` extensions (or resolving an
/// explicit path directly), preferring native `Code.exe`/`Cursor.exe` over `bin/*.cmd` shims.
#[cfg_attr(not(windows), allow(dead_code))]
fn resolve_windows_executable(
    program: &str,
    path_env: Option<&OsStr>,
    pathext_env: Option<&OsStr>,
) -> Option<PathBuf> {
    let program = program.trim();
    if program.is_empty() {
        return None;
    }
    let pathext = parse_windows_pathext(pathext_env);
    let has_path_sep = program.contains('/') || program.contains('\\') || program.contains(':');
    if has_path_sep {
        let candidate = Path::new(program);
        if candidate.is_file()
            && (candidate.extension().is_some() || has_pathext_extension(program, &pathext))
        {
            return Some(prefer_native_editor_binary(candidate.to_path_buf()));
        }
        if let (Some(parent), Some(file_name)) = (
            candidate.parent(),
            candidate.file_name().and_then(|n| n.to_str()),
        ) {
            let dir = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            if has_pathext_extension(file_name, &pathext) {
                if let Some(found) = find_file_in_dir(dir, file_name) {
                    return Some(prefer_native_editor_binary(found));
                }
            } else {
                for ext in &pathext {
                    if let Some(found) = find_file_in_dir(dir, &format!("{file_name}{ext}")) {
                        return Some(prefer_native_editor_binary(found));
                    }
                }
            }
        }
        return None;
    }

    let paths = path_env?;
    let already_has_ext = has_pathext_extension(program, &pathext);
    for dir in std::env::split_paths(paths) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        if already_has_ext {
            if let Some(found) = find_file_in_dir(&dir, program) {
                return Some(prefer_native_editor_binary(found));
            }
        } else {
            for ext in &pathext {
                if let Some(found) = find_file_in_dir(&dir, &format!("{program}{ext}")) {
                    return Some(prefer_native_editor_binary(found));
                }
            }
        }
    }
    None
}

#[cfg_attr(not(windows), allow(dead_code))]
fn is_windows_batch_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn validate_windows_batch_args(args: &[String]) -> Result<(), String> {
    for arg in args {
        if arg.contains('%') || arg.contains('\r') || arg.contains('\n') || arg.contains('\0') {
            return Err(format!(
                "Windows 批处理脚本不支持包含 %、换行或空字符的参数：{arg}"
            ));
        }
    }
    Ok(())
}

#[cfg_attr(not(windows), allow(dead_code))]
fn prepare_windows_launch(
    program: &str,
    args: &[String],
    path_env: Option<&OsStr>,
    pathext_env: Option<&OsStr>,
) -> Result<PathBuf, (&'static str, String)> {
    let Some(resolved) = resolve_windows_executable(program, path_env, pathext_env) else {
        return Err((
            "editor_not_found",
            format!("找不到编辑器命令 {program}，请在设置里检查。"),
        ));
    };
    if is_windows_batch_file(&resolved)
        && let Err(msg) = validate_windows_batch_args(args)
    {
        return Err(("invalid_editor_arg", msg));
    }
    Ok(resolved)
}

/// Splits a command template on whitespace, keeping `"double"` / `'single'` quoted parts whole.
pub fn split_command_template(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in raw.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                has = true;
            }
            None if c.is_whitespace() => {
                if has || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            None => cur.push(c),
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

impl State {
    /// The effective practice settings (`prefs.json` → `practice`, overlaid with active
    /// `.xcpc/profile.toml` `[practice]` and 3-tier `template.cpp` resolution).
    pub fn practice_config(&self) -> PracticeConfig {
        let base = self.session.core.lock().unwrap().prefs.practice.clone();
        let mut config = if let Some(profile) = self.active_workspace_profile() {
            crate::workspace_config::merge_practice_config_with_profile(&base, &profile)
        } else {
            base
        };
        let ws = self.practice_ws();
        let has_custom = config
            .root_dir
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        let effective_root = if has_custom || ws.is_some() {
            Some(config.resolve_root_dir(ws.as_ref().map(Workspace::root)))
        } else {
            None
        };
        let resolved = xcpc_storage::resolve_practice_template(
            effective_root.as_deref(),
            self.data_dir.as_deref(),
        );
        config.skeleton_default = resolved.content;
        config
    }

    /// Writes VS Code / clangd configs into the practice root (quietly; failures are ignored,
    /// the editor still opens).
    fn practice_editor_setup(&self, folder: &Path) {
        let global = self.compile_defaults();
        let resolved = crate::prefs::resolve_compile_settings(None, None, &global);
        let mut opts = xcpc_judge::EditorSetupOptions::new(folder);
        opts.std = resolved.std;
        opts.define_local = resolved.define_local;
        opts.extra_flags = resolved.extra_flags;
        opts.cxx_override = self.cxx_override();
        opts.snippets_dir = self.practice_include_dirs().into_iter().next();
        let _ = xcpc_judge::setup_editor_configs(&opts);
    }

    /// 设置 → 做题 → 「main.cpp 模板」「编辑」: prefers `<effective_practice_root>/template.cpp`
    /// when a writable workspace is open (falling back to `<dataDir>/practice/template.cpp`),
    /// initializes it from the currently active template when missing, and opens it in the editor.
    pub fn practice_template_edit(&self) -> JsonReportResultJs {
        let ws = self.practice_ws();
        let path = if ws.as_ref().is_some_and(|w| !w.is_read_only())
            && let Some(root) = self.practice_root()
        {
            xcpc_storage::workspace_practice_template_path(&root)
        } else {
            let Some(global) = practice_template_path(self.data_dir.as_deref()) else {
                return err_json("data_dir", "数据目录不可用。");
            };
            global
        };
        if !path.is_file() {
            let text = self.practice_config().skeleton_default;
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = write_atomic(&path, text.as_bytes()) {
                return err_json("io", e.to_string());
            }
        }
        let config = self.practice_config();
        let path = xcpc_storage::strip_verbatim_prefix(&path);
        let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
        // Opening the data folder as a VS Code/Cursor workspace is noise; pass `None` for
        // `folder` so presets open the template file alone.
        let Some((program, args)) = editor_command(
            &config.editor_preset,
            &config.editor_command,
            &path,
            &parent,
            None,
        ) else {
            return err_json("no_editor", "请先在设置里填写编辑器命令。");
        };
        spawn_editor(
            &program,
            &args,
            &parent,
            preset_needs_console(&config.editor_preset),
        )
    }

    /// Deletes the workspace `template.cpp` if present (when writable), else deletes the global
    /// `<dataDir>/practice/template.cpp` so new problems fall back to the next tier.
    pub fn practice_template_reset(&self) -> JsonReportResultJs {
        let ws = self.practice_ws();
        let removed_ws = if ws.as_ref().is_some_and(|w| !w.is_read_only())
            && let Some(root) = self.practice_root()
        {
            let ws_tpl = xcpc_storage::workspace_practice_template_path(&root);
            if ws_tpl.is_file() {
                let _ = std::fs::remove_file(&ws_tpl);
                true
            } else {
                false
            }
        } else {
            false
        };
        if !removed_ws && let Some(path) = practice_template_path(self.data_dir.as_deref()) {
            let _ = std::fs::remove_file(path);
        }
        self.practice_settings()
    }

    fn practice_ws(&self) -> Option<Workspace> {
        self.session.core.lock().unwrap().workspace.clone()
    }

    /// The effective practice root: `root_dir`, else `<workspace>/practice`, else none.
    pub fn practice_root(&self) -> Option<PathBuf> {
        let config = self.practice_config();
        let has_custom = config
            .root_dir
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        let ws = self.practice_ws();
        if !has_custom && ws.is_none() {
            return None;
        }
        Some(config.resolve_root_dir(ws.as_ref().map(Workspace::root)))
    }

    fn practice_root_or_err(&self) -> Result<PathBuf, JsonReportResultJs> {
        self.practice_root().ok_or_else(|| {
            err_json(
                "no_practice_root",
                "请先打开工作区，或在设置里指定做题目录。",
            )
        })
    }

    fn practice_writable(&self) -> Result<(), JsonReportResultJs> {
        if self.practice_ws().is_some_and(|ws| ws.is_read_only()) {
            return Err(err_json(
                "read_only",
                "工作区以只读方式打开，不能修改做题目录。",
            ));
        }
        Ok(())
    }

    /// Resolves a GUI-supplied directory: inside the practice root and holding `meta.toml`.
    fn practice_dir(&self, raw: &str) -> Result<(PathBuf, PathBuf), JsonReportResultJs> {
        let root = self.practice_root_or_err()?;
        let not_found = || err_json("not_found", "做题目录不存在或已被移走。");
        let dir =
            xcpc_storage::canonicalize_clean(Path::new(raw.trim())).map_err(|_| not_found())?;
        let root_c = xcpc_storage::canonicalize_clean(&root).map_err(|_| not_found())?;
        if !dir.starts_with(&root_c) {
            return Err(err_json("outside_root", "该目录不在做题目录内。"));
        }
        if !dir.join(PRACTICE_META_FILE).is_file() {
            return Err(not_found());
        }
        Ok((root_c, dir))
    }

    /// 设置 → 做题: the settings and the effective root.
    pub fn practice_settings(&self) -> JsonReportResultJs {
        let root = self.practice_root();
        let resolved =
            xcpc_storage::resolve_practice_template(root.as_deref(), self.data_dir.as_deref());
        let (custom_template, template_path, template_scope) = match resolved.source {
            xcpc_storage::PracticeTemplateSource::Workspace(p) => {
                (true, Some(p), "workspace".to_owned())
            }
            xcpc_storage::PracticeTemplateSource::Global(p) => (true, Some(p), "global".to_owned()),
            xcpc_storage::PracticeTemplateSource::Builtin => (false, None, "builtin".to_owned()),
        };
        ok_json(&PracticeSettingsView {
            config: self.practice_config(),
            root,
            custom_template,
            template_path,
            template_scope,
        })
    }

    /// 设置 → 做题: where Codeforces 1999 A would land under the contest path `template`
    /// (`{platform}/{contest}/{index}`), or why the template is not usable.
    pub fn practice_path_example(&self, template: &str) -> JsonReportResultJs {
        let mut config = self.practice_config();
        let trimmed = template.trim();
        config.path_template_contest = trimmed.to_owned();
        if let Err(msg) = xcpc_storage::validate_practice_path_template(
            xcpc_storage::PracticeTargetKind::Contest,
            trimmed,
        ) {
            return err_json("invalid_template", msg);
        }
        let target = xcpc_storage::parse_practice_target("cf:1999A");
        let rel = match xcpc_storage::render_practice_rel_path_titled(
            &config,
            &target,
            Some("A+B Again?"),
        ) {
            Ok(r) => r,
            Err(e) => return err_json("invalid_template", format_template_error(&e)),
        };
        let root = self
            .practice_root()
            .unwrap_or_else(|| config.resolve_root_dir(None));
        let mut path = root.join(rel).to_string_lossy().into_owned();
        path.push(std::path::MAIN_SEPARATOR);
        ok_json(&serde_json::json!({ "path": path }))
    }

    /// 设置 → 做题: previews all three path templates (`contest`, `single`, `vp`) and the
    /// default source filename template together with draft `platform_aliases`.
    pub fn practice_path_preview(&self, req_json: &str) -> JsonReportResultJs {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct PreviewReq {
            path_template_contest: Option<String>,
            path_template_single: Option<String>,
            path_template_vp: Option<String>,
            source_file_template: Option<String>,
            platform_aliases: Option<std::collections::BTreeMap<String, String>>,
        }

        let req: PreviewReq = match serde_json::from_str(req_json) {
            Ok(r) => r,
            Err(e) => return err_json("invalid_request", e.to_string()),
        };
        let mut config = self.practice_config();
        if let Some(v) = req.path_template_contest {
            config.path_template_contest = v.trim().to_owned();
        }
        if let Some(v) = req.path_template_single {
            config.path_template_single = v.trim().to_owned();
        }
        if let Some(v) = req.path_template_vp {
            config.path_template_vp = v.trim().to_owned();
        }
        if let Some(v) = req.source_file_template {
            config.source_file_template = v.trim().to_owned();
        }
        if let Some(aliases) = req.platform_aliases {
            config.platform_aliases = aliases;
        }

        let root = self
            .practice_root()
            .unwrap_or_else(|| config.resolve_root_dir(None));

        let contest_target = xcpc_storage::parse_practice_target("cf:1999A");
        let single_target = xcpc_storage::parse_practice_target("luogu:P1001");
        let vp_target = xcpc_storage::parse_practice_target("vp:icpc-2025/A");

        let source_res = xcpc_storage::render_practice_source_file_now(
            &config,
            &contest_target,
            Some("A+B Again?"),
        );
        let source_ok = source_res.is_ok();
        let source_json = match &source_res {
            Ok(f) => serde_json::json!({ "ok": true, "file": f }),
            Err(e) => serde_json::json!({ "ok": false, "error": format_template_error(e) }),
        };

        let preview_one = |kind: xcpc_storage::PracticeTargetKind,
                           template: &str,
                           target: &xcpc_storage::ParsedPracticeTarget,
                           title: &str| {
            if let Err(msg) = xcpc_storage::validate_practice_path_template(kind, template) {
                return (false, serde_json::json!({ "ok": false, "error": msg }));
            }
            match xcpc_storage::render_practice_rel_path_titled(&config, target, Some(title)) {
                Ok(rel) => {
                    let mut p = root.join(rel);
                    if let Ok(file) =
                        xcpc_storage::render_practice_source_file_now(&config, target, Some(title))
                    {
                        p = p.join(file);
                    }
                    (
                        true,
                        serde_json::json!({ "ok": true, "path": p.to_string_lossy() }),
                    )
                }
                Err(e) => (
                    false,
                    serde_json::json!({ "ok": false, "error": format_template_error(&e) }),
                ),
            }
        };

        let (contest_ok, contest_json) = preview_one(
            xcpc_storage::PracticeTargetKind::Contest,
            &config.path_template_contest,
            &contest_target,
            "A+B Again?",
        );
        let (single_ok, single_json) = preview_one(
            xcpc_storage::PracticeTargetKind::Single,
            &config.path_template_single,
            &single_target,
            "A+B Problem",
        );
        let (vp_ok, vp_json) = preview_one(
            xcpc_storage::PracticeTargetKind::Vp,
            &config.path_template_vp,
            &vp_target,
            "Problem A",
        );

        ok_json(&serde_json::json!({
            "contest": contest_json,
            "single": single_json,
            "vp": vp_json,
            "source_file": source_json,
            "valid": contest_ok && single_ok && vp_ok && source_ok,
        }))
    }

    /// Saves the practice settings (`PracticeConfig` JSON). The caller re-syncs the receiver.
    pub fn set_practice_settings(&self, json: &str) -> JsonReportResultJs {
        let mut config: PracticeConfig = match serde_json::from_str(json) {
            Ok(c) => c,
            Err(e) => return err_json("invalid_config", format!("设置格式不对：{e}")),
        };
        if !matches!(
            config.companion_action.as_str(),
            "notify" | "open" | "editor"
        ) {
            config.companion_action = "notify".to_owned();
        }
        config.companion_ports = config.effective_companion_ports();
        if config.skeleton_default.trim().is_empty() {
            config.skeleton_default = PracticeConfig::default().skeleton_default;
        }
        config.source_file_template = {
            let t = config.source_file_template.trim();
            if t.is_empty() {
                xcpc_storage::DEFAULT_PRACTICE_SOURCE_FILE.to_owned()
            } else {
                t.to_owned()
            }
        };
        config.platform_aliases = config
            .platform_aliases
            .into_iter()
            .filter_map(|(k, v)| {
                let k = k.trim().to_ascii_lowercase();
                let v = v.trim().to_owned();
                (!k.is_empty() && !v.is_empty()).then_some((k, v))
            })
            .collect();
        {
            let mut core = self.session.core.lock().unwrap();
            core.prefs.set_practice_config(config.clone());
            core.prefs.persist(self.data_dir.as_deref());
        }
        self.write_back_workspace_practice(&config);
        self.practice_settings()
    }

    /// Lightweight read-only source preview for `PracticeDetailPane` (spec §4.1).
    ///
    /// Sandboxed via [`Self::practice_dir`]: `dir` must lie inside the active practice root
    /// and contain `meta.toml`. Reads `meta.effective_source_file()` (default `main.cpp`),
    /// capping returned content at 128 KiB on a UTF-8 char boundary.
    pub fn practice_read_source(&self, dir: &str) -> JsonReportResultJs {
        let (_, dir_path) = match self.practice_dir(dir) {
            Ok(pair) => pair,
            Err(e) => return e,
        };
        let file_name = effective_source_file_in(&dir_path);
        let source_path = dir_path.join(&file_name);
        if !source_path.is_file() {
            return ok_json(&PracticeSourcePreview {
                exists: false,
                file_name,
                code: String::new(),
                total_lines: 0,
                truncated: false,
            });
        }
        let raw = match std::fs::read(&source_path) {
            Ok(b) => b,
            Err(e) => return err_json("io", format!("无法读取源码文件：{e}")),
        };
        let text = String::from_utf8_lossy(&raw);
        let total_lines = text.lines().count();
        let (code, truncated) = if text.len() > MAX_PRACTICE_READ_SOURCE_BYTES {
            let mut end = MAX_PRACTICE_READ_SOURCE_BYTES;
            while end > 0 && !text.is_char_boundary(end) {
                end -= 1;
            }
            (text[..end].to_owned(), true)
        } else {
            (text.into_owned(), false)
        };
        ok_json(&PracticeSourcePreview {
            exists: true,
            file_name,
            code,
            total_lines,
            truncated,
        })
    }

    /// 训练 → 做题 → 本地: every problem directory under the root.
    pub fn practice_local_list(&self) -> JsonReportResultJs {
        let Some(root) = self.practice_root() else {
            return ok_json(&LocalPracticeList {
                root: None,
                problems: Vec::new(),
            });
        };
        match scan_practice_problems(&root) {
            Ok(list) => ok_json(&LocalPracticeList {
                root: Some(root),
                problems: list.into_iter().map(local_entry).collect(),
            }),
            Err(e) => storage_err(e),
        }
    }

    /// Opens (creating on first use) the directory for a 做题 row or a typed target.
    pub fn practice_open(&self, req_json: &str) -> JsonReportResultJs {
        let req: PracticeOpenRequest = match serde_json::from_str(req_json) {
            Ok(r) => r,
            Err(e) => return err_json("invalid_request", e.to_string()),
        };
        if req.target.trim().is_empty() {
            return err_json("invalid_request", "缺少题目链接或编号。");
        }
        let root = match self.practice_root_or_err() {
            Ok(r) => r,
            Err(e) => return e,
        };
        let config = self.practice_config();
        // A title-only 做题 row (`local:<title>`) lives in its title's folder.
        let req = match req.target.strip_prefix("local:") {
            Some(title) => PracticeOpenRequest {
                target: format!("local:{}", title_dir_segment(title)),
                title: req.title.clone().or_else(|| Some(title.trim().to_owned())),
                ..req
            },
            None => req,
        };
        // An existing directory opens even on a read-only workspace.
        let parsed = xcpc_storage::parse_practice_target(&req.target);
        if let Ok(rel) = xcpc_storage::render_practice_rel_path(&config, &parsed) {
            let dir = root.join(rel);
            if dir.join(PRACTICE_META_FILE).is_file() {
                return match self.practice_dir(&dir.to_string_lossy()) {
                    Ok((root_c, dir_c)) => self.practice_detail_at(&root_c, &dir_c),
                    Err(e) => e,
                };
            }
        }
        if let Some(existing) =
            xcpc_storage::find_existing_practice_problem(&root, &parsed.problem_key)
        {
            return match self.practice_dir(&existing.dir.to_string_lossy()) {
                Ok((root_c, dir_c)) => self.practice_detail_at(&root_c, &dir_c),
                Err(e) => e,
            };
        }
        if let Err(e) = self.practice_writable() {
            return e;
        }
        let spec = PracticeProblemSpec {
            target: req.target.clone(),
            title: req.title.clone(),
            url: req.url.clone(),
            ..Default::default()
        };
        match open_or_create_practice_problem(&root, &config, &spec) {
            Ok(entry) => match self.practice_dir(&entry.dir.to_string_lossy()) {
                Ok((root_c, dir_c)) => self.practice_detail_at(&root_c, &dir_c),
                Err(e) => e,
            },
            Err(e) => storage_err(e),
        }
    }

    /// 「添加单题」: a problem link (or `cf:1999A`-style key) or a bare title. Creates the folder
    /// with the default limits and no samples, records it in 做题 as 待做 unless it already has a
    /// status, and returns the folder and the 做题 key its status lives under.
    pub fn practice_new(&self, input: &str) -> JsonReportResultJs {
        let input = input.trim();
        if input.is_empty() {
            return err_json("invalid_request", "请输入题目链接或题名。");
        }
        if let Err(e) = self.practice_writable() {
            return e;
        }
        let root = match self.practice_root_or_err() {
            Ok(r) => r,
            Err(e) => return e,
        };
        let spec = if looks_like_problem_link(input) {
            let title = (input.starts_with("http://") || input.starts_with("https://"))
                .then(|| self.offline_problem_title(input))
                .flatten();
            PracticeProblemSpec {
                target: input.to_owned(),
                title,
                ..Default::default()
            }
        } else {
            let segment = title_dir_segment(input);
            if segment.is_empty() {
                return err_json("invalid_request", "请输入题目链接或题名。");
            }
            PracticeProblemSpec {
                target: format!("local:{segment}"),
                title: Some(input.to_owned()),
                ..Default::default()
            }
        };
        let entry = match open_or_create_practice_problem(&root, &self.practice_config(), &spec) {
            Ok(e) => e,
            Err(e) => return storage_err(e),
        };
        let log_key = if entry.meta.platform == "local" {
            // A title-only record: 做题 keys it by its title.
            format!(
                "local:title:{}",
                entry.meta.title.trim().to_ascii_lowercase()
            )
        } else {
            practice_log_key(&entry.meta.problem_key)
        };
        if self.practice_ws().is_some() {
            let mut req: serde_json::Value =
                serde_json::from_str(&log_request_json(&entry.meta, "todo", true))
                    .unwrap_or_default();
            if entry.meta.platform == "local" {
                // No platform key: 做题 then keys the record by its title.
                if let Some(obj) = req.as_object_mut() {
                    obj.remove("platform");
                    obj.remove("problem_key");
                }
            }
            let res = self.training_log_record(&req.to_string());
            if !res.ok {
                return err_json("training", res.error.unwrap_or_default());
            }
        }
        self.session.revision.fetch_add(1, Ordering::AcqRel);
        ok_json(&PracticeNewResult {
            dir: entry.dir,
            log_key,
        })
    }

    /// The problem's title from the synced OJ cache (never the network).
    fn offline_problem_title(&self, url: &str) -> Option<String> {
        let data_dir = self.effective_data_dir().ok()?;
        let pm = xcpc_plugin::PluginManager::new(&data_dir);
        xcpc_sync::resolve_problem_url_offline(&pm, &data_dir, url)
            .ok()
            .flatten()
            .and_then(|r| r.title)
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
    }

    /// The workbench's view of one directory.
    pub fn practice_detail(&self, dir: &str) -> JsonReportResultJs {
        match self.practice_dir(dir) {
            Ok((root, dir)) => self.practice_detail_at(&root, &dir),
            Err(e) => e,
        }
    }

    fn practice_detail_at(&self, root: &Path, dir: &Path) -> JsonReportResultJs {
        let entry = match entry_for_dir(root, dir) {
            Ok(e) => e,
            Err(e) => return e,
        };
        let samples = discover_sample_cases(&dir.join("samples"))
            .unwrap_or_default()
            .into_iter()
            .map(|c| BenchSample {
                name: c.name,
                input: c.input,
                expected: c.expected,
            })
            .collect();
        let source = std::fs::read_to_string(dir.join(&entry.source_file))
            .ok()
            .map(|text| BenchSource {
                hash: content_hash(&text),
                text,
            });
        ok_json(&BenchDetail {
            entry: local_entry(entry),
            samples,
            source,
            has_brute: dir.join("stress").join("brute.cpp").is_file(),
            has_gen: dir.join("stress").join("gen.cpp").is_file(),
            siblings: contest_siblings(root, dir),
        })
    }

    /// Writes one sample (`name` `None` → the next free `NN`). Returns the refreshed detail.
    pub fn practice_save_sample(
        &self,
        dir: &str,
        name: Option<&str>,
        input: &str,
        expected: &str,
    ) -> JsonReportResultJs {
        let (root, dir) = match self.practice_dir(dir) {
            Ok(p) => p,
            Err(e) => return e,
        };
        if let Err(e) = self.practice_writable() {
            return e;
        }
        match name.map(str::trim).filter(|s| !s.is_empty()) {
            None => {
                if let Err(e) =
                    save_hack_to_samples(&dir, &sample_text(input), &sample_text(expected))
                {
                    return storage_err(e);
                }
            }
            Some(n) => {
                if !valid_sample_name(n) {
                    return err_json("invalid_name", "样例名只能包含字母、数字、- 和 _。");
                }
                let samples = dir.join("samples");
                if let Err(e) = std::fs::create_dir_all(&samples) {
                    return err_json("io", e.to_string());
                }
                if let Err(e) = write_atomic(
                    &samples.join(format!("{n}.in")),
                    sample_text(input).as_bytes(),
                ) {
                    return err_json("io", e.to_string());
                }
                let ans = samples.join(format!("{n}.ans"));
                if expected.trim().is_empty() {
                    let _ = std::fs::remove_file(&ans);
                } else if let Err(e) = write_atomic(&ans, sample_text(expected).as_bytes()) {
                    return err_json("io", e.to_string());
                }
                // A legacy `.out` would shadow nothing but confuse; drop it once `.ans` is written.
                let _ = std::fs::remove_file(samples.join(format!("{n}.out")));
            }
        }
        self.practice_detail_at(&root, &dir)
    }

    /// Deletes one sample's `.in` / `.ans` / `.out`.
    pub fn practice_delete_sample(&self, dir: &str, name: &str) -> JsonReportResultJs {
        let (root, dir) = match self.practice_dir(dir) {
            Ok(p) => p,
            Err(e) => return e,
        };
        if let Err(e) = self.practice_writable() {
            return e;
        }
        if !valid_sample_name(name.trim()) {
            return err_json("invalid_name", "样例名不合法。");
        }
        let samples = dir.join("samples");
        for ext in ["in", "ans", "out"] {
            let _ = std::fs::remove_file(samples.join(format!("{}.{ext}", name.trim())));
        }
        self.practice_detail_at(&root, &dir)
    }

    /// Updates checker, limits or the stopwatch total in `meta.toml`.
    pub fn practice_update_meta(&self, dir: &str, patch_json: &str) -> JsonReportResultJs {
        let (_, dir) = match self.practice_dir(dir) {
            Ok(p) => p,
            Err(e) => return e,
        };
        if let Err(e) = self.practice_writable() {
            return e;
        }
        let patch: PracticeMetaPatch = match serde_json::from_str(patch_json) {
            Ok(p) => p,
            Err(e) => return err_json("invalid_request", e.to_string()),
        };
        let mut meta: PracticeMeta = match read_practice_meta(&dir) {
            Ok(m) => m,
            Err(e) => return storage_err(e),
        };
        if let Some(c) = patch.checker.as_deref() {
            match validate_practice_checker(&dir, c) {
                Ok(valid) => meta.checker = valid,
                Err(e) => return e,
            }
        }
        if let Some(tl) = patch.time_limit_ms.filter(|v| (1..=60_000).contains(v)) {
            meta.time_limit_ms = tl;
        }
        if let Some(ml) = patch.memory_limit_mb.filter(|v| (1..=8192).contains(v)) {
            meta.memory_limit_mb = ml;
        }
        if let Some(sec) = patch.elapsed_seconds {
            meta.elapsed_seconds = sec;
        }
        if patch.clear_compile_overrides == Some(true) {
            meta.cpp_std = None;
            meta.define_local = None;
            meta.extra_flags = None;
            meta.use_pch = None;
        }
        if let Some(std_opt) = patch.cpp_std {
            match std_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(raw) => match xcpc_judge::CppStd::parse(raw) {
                    Some(std) => meta.cpp_std = Some(std.as_str().to_owned()),
                    None => {
                        return err_json("invalid_cpp_std", format!("不支持的 C++ 标准：{raw}"));
                    }
                },
                None => meta.cpp_std = None,
            }
        }
        if let Some(dl_opt) = patch.define_local {
            meta.define_local = dl_opt;
        }
        if let Some(pch_opt) = patch.use_pch {
            meta.use_pch = pch_opt;
        }
        if let Some(flags_opt) = patch.extra_flags {
            match flags_opt {
                Some(flags) => match xcpc_judge::validate_extra_flags(&flags) {
                    Ok(valid) => meta.extra_flags = Some(valid),
                    Err(e) => return err_json("invalid_compile_flags", e.human_message()),
                },
                None => meta.extra_flags = None,
            }
        }
        if let Some(raw_opt) = patch.extra_flags_raw {
            match raw_opt {
                Some(raw) => match xcpc_judge::parse_extra_flags(&raw) {
                    Ok(valid) => meta.extra_flags = Some(valid),
                    Err(e) => return err_json("invalid_compile_flags", e.human_message()),
                },
                None => meta.extra_flags = None,
            }
        }
        meta.updated_at = xcpc_sync::now_rfc3339_utc();
        match write_practice_meta(&dir, &meta) {
            Ok(()) => ok_json(&meta),
            Err(e) => storage_err(e),
        }
    }

    /// `main.cpp`'s modification stamp (`""` when missing), for save-triggered runs.
    pub fn practice_source_stamp(&self, dir: &str) -> String {
        let Ok((_, dir)) = self.practice_dir(dir) else {
            return String::new();
        };
        source_stamp(&dir)
    }

    /// `<workspace>/snippets`, with `snippets.h` brought up to date first (skipping
    /// snippets that cannot compile as standalone headers).
    fn practice_include_dirs(&self) -> Vec<PathBuf> {
        let ws = self.practice_ws();
        let cxx = self.cxx_override();
        if let Some(ws) = &ws {
            let _ = xcpc_judge::sync_snippets_header_checked(ws, cxx.as_deref(), None);
        }
        ws.map(|ws| ws.root().join("snippets"))
            .filter(|p| p.is_dir())
            .into_iter()
            .collect()
    }

    pub(crate) fn cxx_override(&self) -> Option<PathBuf> {
        self.session
            .core
            .lock()
            .unwrap()
            .prefs
            .app
            .cxx_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    }

    fn compile_defaults(&self) -> crate::prefs::CompileDefaults {
        let core = self.session.core.lock().unwrap();
        crate::prefs::CompileDefaults::from_app_prefs(&core.prefs.app)
    }

    /// Compiles `main.cpp` and runs every sample (`sanitize` → ASan/UBSan build).
    pub fn practice_run(&self, dir: &str, sanitize: bool) -> JsonReportResultJs {
        let (_, dir) = match self.practice_dir(dir) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let meta = match read_practice_meta(&dir) {
            Ok(m) => m,
            Err(e) => return storage_err(e),
        };
        let global = self.compile_defaults();
        let resolved = crate::prefs::resolve_compile_settings(None, Some(&meta), &global);
        let checker = match resolve_checker_for_run(&dir, &meta.checker) {
            Ok(c) => c,
            Err(e) => return e,
        };
        let samples_dir = dir.join("samples");
        let req = PracticeRunRequest {
            source_file: dir.join(meta.effective_source_file()),
            samples_dir: samples_dir.is_dir().then_some(samples_dir),
            inline_cases: Vec::<PracticeSampleCase>::new(),
            checker,
            time_limit_ms: u64::from(meta.time_limit_ms),
            memory_limit_mb: u64::from(meta.memory_limit_mb),
            std: resolved.std,
            define_local: resolved.define_local,
            use_pch: resolved.use_pch,
            sanitize,
            extra_flags: resolved.extra_flags,
            include_dirs: self.practice_include_dirs(),
            cxx_override: self.cxx_override(),
            ..Default::default()
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicUsize::new(0));
        *self.jobs.practice_run.lock().unwrap() = Some((cancel.clone(), done.clone()));
        let result = xcpc_judge::run_cpp_samples_observed(&req, Some(cancel.clone()), Some(done));
        {
            let mut slot = self.jobs.practice_run.lock().unwrap();
            if slot.as_ref().is_some_and(|(c, _)| Arc::ptr_eq(c, &cancel)) {
                *slot = None;
            }
        }
        match result {
            Ok(report) => {
                // Phase 11 §2.3: local judge failure auto-transitions `todo` -> `attempted`
                // without downgrading `ac`.
                if !report.ok {
                    self.auto_mark_attempted_if_todo(&meta);
                }
                ok_json(&report)
            }
            Err(e) => judge_err(e),
        }
    }

    /// Stops the running sample judge, if any; the run then fails with code `cancelled`.
    pub fn practice_run_cancel(&self) {
        if let Some((cancel, _)) = self.jobs.practice_run.lock().unwrap().as_ref() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// How many sample cases or stress seeds the running judge has finished (0 when nothing runs).
    pub fn practice_run_progress(&self) -> u32 {
        self.jobs
            .practice_run
            .lock()
            .unwrap()
            .as_ref()
            .map_or(0, |(_, done)| done.load(Ordering::Relaxed) as u32)
    }

    /// Runs 3-file practice stress testing (`main.cpp` vs `stress/brute.cpp` with `stress/gen.cpp`),
    /// reusing the `practice_run` slot for live seed progress and cancellation.
    pub fn practice_stress(&self, dir: &str, opts_json: Option<&str>) -> JsonReportResultJs {
        #[derive(Debug, Default, Deserialize)]
        struct PracticeStressOpts {
            #[serde(default)]
            max_iterations: Option<u32>,
            #[serde(default)]
            timeout_secs: Option<u64>,
            #[serde(default)]
            gen_args: Option<Vec<String>>,
            #[serde(default)]
            sanitize: Option<bool>,
        }

        let (_, dir) = match self.practice_dir(dir) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let opts: PracticeStressOpts = match opts_json.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => match serde_json::from_str(raw) {
                Ok(v) => v,
                Err(e) => return err_json("invalid_request", e.to_string()),
            },
            None => PracticeStressOpts::default(),
        };
        let brute_path = dir.join("stress").join("brute.cpp");
        let gen_path = dir.join("stress").join("gen.cpp");
        if !brute_path.is_file() || !gen_path.is_file() {
            return err_json(
                "missing_stress_files",
                "缺少对拍文件（stress/brute.cpp 或 stress/gen.cpp）。",
            );
        }
        let meta = match read_practice_meta(&dir) {
            Ok(m) => m,
            Err(e) => return storage_err(e),
        };
        let global = self.compile_defaults();
        let resolved = crate::prefs::resolve_compile_settings(None, Some(&meta), &global);
        let checker = match resolve_checker_for_run(&dir, &meta.checker) {
            Ok(c) => c,
            Err(e) => return e,
        };
        let req = PracticeStressRequest {
            solution: dir.join(meta.effective_source_file()),
            brute: brute_path,
            generator: gen_path,
            gen_args: opts.gen_args.unwrap_or_default(),
            checker,
            max_iterations: opts
                .max_iterations
                .unwrap_or(DEFAULT_STRESS_MAX_ITERATIONS)
                .clamp(1, 100_000),
            timeout_secs: opts
                .timeout_secs
                .unwrap_or(DEFAULT_STRESS_TIMEOUT_SECS)
                .clamp(1, 600),
            time_limit_ms: u64::from(meta.time_limit_ms),
            memory_limit_mb: u64::from(meta.memory_limit_mb),
            std: resolved.std,
            define_local: resolved.define_local,
            use_pch: resolved.use_pch,
            sanitize: opts.sanitize.unwrap_or(false),
            extra_flags: resolved.extra_flags,
            include_dirs: self.practice_include_dirs(),
            cxx_override: self.cxx_override(),
            save_hack: None,
            ..Default::default()
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicUsize::new(0));
        *self.jobs.practice_run.lock().unwrap() = Some((cancel.clone(), done.clone()));
        let result = xcpc_judge::run_cpp_stress_observed(&req, Some(cancel.clone()), Some(done));
        {
            let mut slot = self.jobs.practice_run.lock().unwrap();
            if slot.as_ref().is_some_and(|(c, _)| Arc::ptr_eq(c, &cancel)) {
                *slot = None;
            }
        }
        match result {
            Ok(report) => ok_json(&report),
            Err(e) => judge_err(e),
        }
    }

    /// Atomically scaffolds missing `stress/brute.cpp` and `stress/gen.cpp` starter files
    /// (preserving any existing file) and returns the refreshed [`BenchDetail`].
    pub fn practice_stress_init(&self, dir: &str) -> JsonReportResultJs {
        const BRUTE_TEMPLATE: &str = "#include <bits/stdc++.h>\nusing namespace std;\n\nint main() {\n    ios::sync_with_stdio(false);\n    cin.tie(nullptr);\n    // Write brute-force reference solution here.\n    return 0;\n}\n";
        const GEN_TEMPLATE: &str = "#include <bits/stdc++.h>\nusing namespace std;\n\nint main(int argc, char* argv[]) {\n    unsigned long long seed = argc > 1 ? strtoull(argv[1], nullptr, 10) : 1;\n    mt19937_64 rng(seed);\n    // Generate random test input here.\n    return 0;\n}\n";

        let (root, dir) = match self.practice_dir(dir) {
            Ok(p) => p,
            Err(e) => return e,
        };
        if let Err(e) = self.practice_writable() {
            return e;
        }
        let stress_dir = dir.join("stress");
        if let Err(e) = std::fs::create_dir_all(&stress_dir) {
            return err_json("io", format!("无法创建 stress 目录：{e}"));
        }
        let brute_path = stress_dir.join("brute.cpp");
        if !brute_path.is_file()
            && let Err(e) = write_atomic(&brute_path, BRUTE_TEMPLATE.as_bytes())
        {
            return err_json("io", format!("无法写入 stress/brute.cpp：{e}"));
        }
        let gen_path = stress_dir.join("gen.cpp");
        if !gen_path.is_file()
            && let Err(e) = write_atomic(&gen_path, GEN_TEMPLATE.as_bytes())
        {
            return err_json("io", format!("无法写入 stress/gen.cpp：{e}"));
        }
        self.practice_detail_at(&root, &dir)
    }

    /// Atomically saves a stress counterexample into `samples/NN.in` + `samples/NN.ans`
    /// and returns the refreshed [`BenchDetail`].
    pub fn practice_save_stress_sample(
        &self,
        dir: &str,
        input: &str,
        expected: &str,
    ) -> JsonReportResultJs {
        let (root, dir) = match self.practice_dir(dir) {
            Ok(p) => p,
            Err(e) => return e,
        };
        if let Err(e) = self.practice_writable() {
            return e;
        }
        if let Err(e) = save_hack_to_samples(&dir, &sample_text(input), &sample_text(expected)) {
            return storage_err(e);
        }
        self.practice_detail_at(&root, &dir)
    }

    /// 复制代码: `main.cpp` as one file to submit. With `#include "snippets.h"` first, only the
    /// snippets it uses (by name, plus what they include) are expanded and the result is
    /// compiled once to make sure; when that fails every snippet is expanded instead
    /// (`all_snippets: true`, the GUI says so). Returns `{ code, all_snippets, snippets }`.
    pub fn practice_bundle(&self, dir: &str) -> JsonReportResultJs {
        let (_, dir) = match self.practice_dir(dir) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let main = dir.join(effective_source_file_in(&dir));
        let include_dirs: Vec<String> = self
            .practice_include_dirs()
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let opts = BundleOptions {
            include_dirs: include_dirs.clone(),
            compact: true,
            include_boundary_comments: false,
        };
        let ws = self.practice_ws();
        match xcpc_judge::bundle_snippets_solution(ws.as_ref(), &main, &opts, self.cxx_override()) {
            Ok(Some(b)) => ok_json(&PracticeBundle {
                code: b.result.code,
                all_snippets: b.all_snippets,
                snippets: b.result.inlined_snippets,
            }),
            Ok(None) => self.bundle_local_file_json(&main.to_string_lossy(), include_dirs, true),
            Err(e) => judge_err(e),
        }
    }

    /// Opens `main.cpp` (or `file`, relative to the directory) in the configured editor.
    pub fn practice_open_editor(&self, dir: &str, file: Option<&str>) -> JsonReportResultJs {
        let (root, dir) = match self.practice_dir(dir) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let default_source = effective_source_file_in(&dir);
        let rel = file
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&default_source);
        let target = dir.join(rel);
        let inside = xcpc_storage::canonicalize_clean(&target).is_ok_and(|t| t.starts_with(&dir));
        if !inside {
            return err_json("not_found", format!("{rel} 不存在。"));
        }
        let config = self.practice_config();
        let folder = xcpc_storage::canonicalize_clean(&root).unwrap_or(root);
        if matches!(config.editor_preset.as_str(), "vscode" | "cursor" | "")
            && ["tasks.json", "extensions.json"]
                .iter()
                .any(|f| !folder.join(".vscode").join(f).is_file())
        {
            self.practice_editor_setup(&folder);
        }
        let Some((program, args)) = editor_command(
            &config.editor_preset,
            &config.editor_command,
            &target,
            &dir,
            Some(&folder),
        ) else {
            return err_json("no_editor", "请先在设置里填写编辑器命令。");
        };
        spawn_editor(
            &program,
            &args,
            &dir,
            preset_needs_console(&config.editor_preset),
        )
    }

    /// Records the directory's problem status (`todo` / `attempted` / `ac`) in 做题.
    pub fn practice_mark(&self, dir: &str, status: &str) -> JsonReportResultJs {
        let (_, dir) = match self.practice_dir(dir) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let normalized = match status.trim().to_ascii_lowercase().as_str() {
            "ac" => "ac",
            "attempted" => "attempted",
            "todo" => "todo",
            _ => return err_json("invalid_status", format!("不支持的状态：{status}")),
        };
        let meta = match read_practice_meta(&dir) {
            Ok(m) => m,
            Err(e) => return storage_err(e),
        };
        let res = self.training_log_record(&log_request_json(&meta, normalized, false));
        if res.ok {
            ok_json(&serde_json::json!({ "log_key": practice_log_key(&meta.problem_key) }))
        } else {
            err_json("training", res.error.unwrap_or_default())
        }
    }

    /// Transitions a problem from `todo` (or unlogged) to `attempted` after a local judge failure.
    /// Never downgrades an already-`ac` problem.
    fn auto_mark_attempted_if_todo(&self, meta: &PracticeMeta) {
        if meta.platform == "vp" {
            return;
        }
        let Some(ws) = self.practice_ws() else {
            return;
        };
        if ws.is_read_only() {
            return;
        }
        let log_key = practice_log_key(&meta.problem_key);
        let Ok(dir) = self.effective_data_dir() else {
            return;
        };
        let Ok(db) = xcpc_sync::SyncDb::open(&dir) else {
            return;
        };
        if let Ok(items) = xcpc_sync::practice_log_items(&db, &ws)
            && let Some(item) = items.iter().find(|it| it.key == log_key)
            && item.status != xcpc_domain::TrainingStatus::Todo
        {
            return;
        }
        let _ = self.training_log_record(&log_request_json(meta, "attempted", false));
    }

    /// Saves a Competitive Companion task and lists it in 做题 as 待补 (unless it has a status).
    pub(crate) fn practice_ingest_companion(
        &self,
        task: &CompanionTask,
    ) -> Result<CompanionProblem, String> {
        if self.practice_ws().is_some_and(|ws| ws.is_read_only()) {
            return Err("工作区以只读方式打开".to_owned());
        }
        let root = self
            .practice_root()
            .ok_or_else(|| "请先打开工作区，或在设置里指定做题目录".to_owned())?;
        let config = self.practice_config();
        let entry = ingest_companion_task(&root, &config, task).map_err(|e| e.to_string())?;
        // Board / VP problems are tracked by their VP; record OJ problems only.
        if entry.meta.platform != "vp" && self.practice_ws().is_some() {
            let mut req: serde_json::Value =
                serde_json::from_str(&log_request_json(&entry.meta, "todo", true))
                    .unwrap_or_default();
            // A whole contest at once becomes one contest group, named as the extension sent it.
            if task.batch.as_ref().is_some_and(|b| b.size > 1)
                && let Some(contest) = entry.meta.contest.as_deref()
                && let Some(obj) = req.as_object_mut()
            {
                obj.insert(
                    "note".to_owned(),
                    xcpc_domain::encode_contest_group_note(
                        &entry.meta.platform,
                        contest,
                        task.group.trim(),
                    )
                    .into(),
                );
            }
            let _ = self.training_log_record(&req.to_string());
        }
        self.session.revision.fetch_add(1, Ordering::AcqRel);
        Ok(CompanionProblem::from(&entry))
    }
}

/// Normalizes a sample to `\n` line ends with one trailing newline (empty stays empty).
fn sample_text(s: &str) -> String {
    let s = s.replace("\r\n", "\n");
    if s.is_empty() || s.ends_with('\n') {
        s
    } else {
        format!("{s}\n")
    }
}

/// `<data_dir>/practice/template.cpp`: the user's `main.cpp` template, edited in their editor.
pub fn practice_template_path(data_dir: Option<&Path>) -> Option<PathBuf> {
    let dir = data_dir
        .map(Path::to_path_buf)
        .or_else(xcpc_sync::default_data_dir)?;
    Some(dir.join("practice").join("template.cpp"))
}

/// Uses the template file, when present and not empty, as the default skeleton.
pub fn apply_template_file(config: &mut PracticeConfig, data_dir: Option<&Path>) {
    if let Some(text) = practice_template_path(data_dir)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .filter(|t| !t.trim().is_empty())
    {
        config.skeleton_default = text;
    }
}

fn spawn_editor(
    program: &str,
    args: &[String],
    cwd: &Path,
    needs_console: bool,
) -> JsonReportResultJs {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let resolved = match prepare_windows_launch(
            program,
            args,
            std::env::var_os("PATH").as_deref(),
            std::env::var_os("PATHEXT").as_deref(),
        ) {
            Ok(path) => path,
            Err((code, msg)) => return err_json(code, msg),
        };
        let mut cmd = Command::new(&resolved);
        cmd.args(args).current_dir(cwd);
        if needs_console {
            cmd.creation_flags(CREATE_NEW_CONSOLE);
        } else {
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
        }
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let _ = needs_console;
        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd
    };
    let spawned = cmd.spawn();
    match spawned {
        Ok(mut child) => {
            // Reap it in the background so it never lingers as a zombie.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            ok_json(&serde_json::json!({ "program": program }))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => err_json(
            "editor_not_found",
            format!("找不到编辑器命令 {program}，请在设置里检查。"),
        ),
        Err(e) => err_json("io", format!("无法启动 {program}：{e}")),
    }
}

/// Lists a CLI-created practice problem in 做题 as 待做 (keeps any existing status).
pub fn record_practice_todo(
    workspace: &Workspace,
    data_dir: &Path,
    meta: &PracticeMeta,
) -> Result<(), String> {
    if workspace.is_read_only() {
        return Ok(());
    }
    let req: xcpc_sync::ManualLogRequest =
        serde_json::from_str(&log_request_json(meta, "todo", true)).map_err(|e| e.to_string())?;
    xcpc_sync::log_training_record(workspace, data_dir, None, &req)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn format_template_error(err: &xcpc_storage::Error) -> String {
    match err {
        xcpc_storage::Error::Invalid { message, .. } => message.clone(),
        xcpc_storage::Error::PathEscape(_) => "路径模板无效或包含非法字符。".to_owned(),
        other => other.to_string(),
    }
}

fn source_stamp(dir: &Path) -> String {
    let Ok(md) = std::fs::metadata(dir.join(effective_source_file_in(dir))) else {
        return String::new();
    };
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{mtime}:{}", md.len())
}

fn log_request_json(meta: &PracticeMeta, status: &str, keep_existing: bool) -> String {
    let mut req = serde_json::json!({ "status": status });
    if keep_existing {
        req["keep_existing"] = true.into();
    }
    if let Some(url) = meta.url.as_deref().filter(|u| !u.trim().is_empty()) {
        req["url"] = url.into();
    }
    if !meta.title.trim().is_empty() {
        req["title"] = meta.title.trim().into();
    }
    if meta.platform == "vp" {
        // `board:<contest>/<label>` is a board problem reference.
        req["problem_id"] = practice_log_key(&meta.problem_key).into();
    } else if let Some((platform, key)) = meta.problem_key.split_once(':') {
        req["platform"] = platform.into();
        req["problem_key"] = key.into();
    }
    req.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_keys_follow_training_identities() {
        assert_eq!(practice_log_key("codeforces:1999A"), "codeforces:1999a");
        assert_eq!(practice_log_key("vp:icpc-sh/A"), "board:icpc-sh/a");
    }

    #[test]
    fn custom_editor_template_substitutes_paths() {
        let (prog, args) = editor_command(
            "custom",
            "zed --add \"{dir}\" '{file}'",
            Path::new("/p/a b/main.cpp"),
            Path::new("/p/a b"),
            Some(Path::new("/p")),
        )
        .unwrap();
        assert_eq!(prog, "zed");
        assert_eq!(args, ["--add", "/p/a b", "/p/a b/main.cpp"]);
        let none = |preset: &str, cmd: &str| {
            editor_command(
                preset,
                cmd,
                Path::new("f"),
                Path::new("d"),
                Some(Path::new("r")),
            )
            .is_none()
        };
        assert!(none("custom", "  "));
        assert!(none("emacs", ""));
        let (_, args) = editor_command(
            "vscode",
            "",
            Path::new("/r/a/main.cpp"),
            Path::new("/r/a"),
            Some(Path::new("/r")),
        )
        .unwrap();
        assert!(args.contains(&"/r".to_owned()), "{args:?}");
    }

    #[test]
    fn single_file_preset_mode_omits_folder_and_preserves_preset_shim() {
        for (preset, expected_bin) in [
            ("vscode", "code"),
            ("", "code"),
            ("cursor", "cursor"),
            ("clion", "clion"),
        ] {
            let (prog, args) = editor_command(
                preset,
                "",
                Path::new("/data/practice/template.cpp"),
                Path::new("/data/practice"),
                None,
            )
            .unwrap();
            assert_eq!(prog, expected_bin);
            assert_eq!(args, ["/data/practice/template.cpp"]);
            assert!(!args.contains(&"/data/practice".to_owned()), "{args:?}");
        }
        let (nvim_prog, nvim_args) = editor_command(
            "nvim",
            "",
            Path::new("/data/practice/template.cpp"),
            Path::new("/data/practice"),
            None,
        )
        .unwrap();
        if cfg!(windows) {
            assert_eq!(nvim_prog, "nvim");
            assert_eq!(nvim_args, ["/data/practice/template.cpp"]);
        } else {
            assert_ne!(nvim_prog, "cmd");
        }
        assert!(preset_needs_console("nvim"));
        assert!(!preset_needs_console("vscode"));
        assert!(!preset_needs_console("cursor"));
        assert!(!preset_needs_console("clion"));
        assert!(!preset_needs_console("custom"));
    }

    #[test]
    fn windows_resolver_searches_path_with_pathext_and_skips_extensionless_scripts() {
        let tmp = tempfile::tempdir().unwrap();
        let dir1 = tmp.path().join("first");
        let dir2 = tmp.path().join("second");
        std::fs::create_dir_all(&dir1).unwrap();
        std::fs::create_dir_all(&dir2).unwrap();
        // Extensionless POSIX script in dir1 must not shadow a PATHEXT executable.
        std::fs::write(dir1.join("nvim"), "#!/bin/sh\n").unwrap();
        let nvim_exe = dir2.join("nvim.exe");
        std::fs::write(&nvim_exe, b"exe").unwrap();
        let clion_exe = dir1.join("clion.exe");
        let clion_cmd = dir1.join("clion.cmd");
        std::fs::write(&clion_exe, b"exe").unwrap();
        std::fs::write(&clion_cmd, b"@echo off\r\n").unwrap();

        let path_env = std::env::join_paths([&dir1, &dir2]).unwrap();
        let pathext = OsStr::new(".COM;.EXE;.BAT;.CMD");

        assert_eq!(
            resolve_windows_executable("nvim", Some(&path_env), Some(pathext)),
            Some(nvim_exe)
        );
        // `.EXE` precedes `.CMD` in PATHEXT.
        assert_eq!(
            resolve_windows_executable("clion", Some(&path_env), Some(pathext)),
            Some(clion_exe)
        );
        // Default PATHEXT fallback when PATHEXT is unset.
        assert!(resolve_windows_executable("nvim", Some(&path_env), None).is_some());
        // Missing binary returns None.
        assert_eq!(
            resolve_windows_executable("missing-editor", Some(&path_env), Some(pathext)),
            None
        );
    }

    #[test]
    fn windows_resolver_prefers_sibling_native_exe_for_vscode_and_cursor() {
        let tmp = tempfile::tempdir().unwrap();
        let vscode_root = tmp.path().join("Microsoft VS Code");
        let vscode_bin = vscode_root.join("bin");
        std::fs::create_dir_all(&vscode_bin).unwrap();
        std::fs::write(vscode_bin.join("code"), "#!/bin/sh\n").unwrap();
        std::fs::write(vscode_bin.join("code.cmd"), "@echo off\r\n").unwrap();
        let code_exe = vscode_root.join("Code.exe");
        std::fs::write(&code_exe, b"exe").unwrap();

        let cursor_root = tmp.path().join("Cursor");
        let cursor_bin = cursor_root.join("bin");
        std::fs::create_dir_all(&cursor_bin).unwrap();
        std::fs::write(cursor_bin.join("cursor.cmd"), "@echo off\r\n").unwrap();
        let cursor_exe = cursor_root.join("Cursor.exe");
        std::fs::write(&cursor_exe, b"exe").unwrap();

        let fallback_root = tmp.path().join("ShimOnly");
        let fallback_bin = fallback_root.join("bin");
        std::fs::create_dir_all(&fallback_bin).unwrap();
        let shim_only_cmd = fallback_bin.join("code.cmd");
        std::fs::write(&shim_only_cmd, "@echo off\r\n").unwrap();

        let path_env = std::env::join_paths([&vscode_bin, &cursor_bin]).unwrap();
        let pathext = OsStr::new(".COM;.EXE;.BAT;.CMD");

        assert_eq!(
            resolve_windows_executable("code", Some(&path_env), Some(pathext)),
            Some(code_exe)
        );
        assert_eq!(
            resolve_windows_executable("cursor", Some(&path_env), Some(pathext)),
            Some(cursor_exe)
        );

        let fallback_path = std::env::join_paths([&fallback_bin]).unwrap();
        assert_eq!(
            resolve_windows_executable("code", Some(&fallback_path), Some(pathext)),
            Some(shim_only_cmd)
        );
    }

    #[test]
    fn windows_native_exe_preserves_metacharacter_args_without_shell_wrapping() {
        let tmp = tempfile::tempdir().unwrap();
        let vscode_root = tmp.path().join("VSCode");
        let vscode_bin = vscode_root.join("bin");
        std::fs::create_dir_all(&vscode_bin).unwrap();
        std::fs::write(vscode_bin.join("code.cmd"), "@echo off\r\n").unwrap();
        let code_exe = vscode_root.join("Code.exe");
        std::fs::write(&code_exe, b"exe").unwrap();

        let weird_dir = Path::new(r"C:\work\a&b|c<d>e^f\%TEMP%");
        let weird_file = weird_dir.join("main.cpp");
        let (prog, args) =
            editor_command("vscode", "", &weird_file, weird_dir, Some(weird_dir)).unwrap();
        assert_eq!(prog, "code");
        assert_ne!(prog, "cmd");
        assert_eq!(
            args,
            vec![
                weird_dir.to_string_lossy().into_owned(),
                weird_file.to_string_lossy().into_owned(),
            ]
        );

        let path_env = std::env::join_paths([&vscode_bin]).unwrap();
        let resolved = prepare_windows_launch(
            &prog,
            &args,
            Some(&path_env),
            Some(OsStr::new(".COM;.EXE;.BAT;.CMD")),
        )
        .unwrap();
        assert_eq!(resolved, code_exe);
    }

    #[test]
    fn windows_batch_shim_rejects_percent_newline_and_nul_args() {
        let tmp = tempfile::tempdir().unwrap();
        let clion_cmd = tmp.path().join("clion.cmd");
        let custom_bat = tmp.path().join("myedit.bat");
        std::fs::write(&clion_cmd, "@echo off\r\n").unwrap();
        std::fs::write(&custom_bat, "@echo off\r\n").unwrap();
        let path_env = std::env::join_paths([tmp.path()]).unwrap();
        let pathext = OsStr::new(".COM;.EXE;.BAT;.CMD");

        // Safe arguments (including spaces and non-percent shell metacharacters) are allowed.
        let safe_args = vec![r"C:\work\a & b\main.cpp".to_owned()];
        assert_eq!(
            prepare_windows_launch("clion", &safe_args, Some(&path_env), Some(pathext)).unwrap(),
            clion_cmd
        );

        // `%`, `\r`, `\n`, and `\0` must be rejected explicitly for `.cmd` and `.bat` shims.
        for bad in [
            r"C:\work\%TEMP%\main.cpp",
            "C:\\work\\a\nb\\main.cpp",
            "C:\\work\\a\rb\\main.cpp",
            "C:\\work\\a\0b\\main.cpp",
        ] {
            let err_cmd =
                prepare_windows_launch("clion", &[bad.to_owned()], Some(&path_env), Some(pathext))
                    .unwrap_err();
            assert_eq!(err_cmd.0, "invalid_editor_arg", "bad arg: {bad:?}");

            let err_bat =
                prepare_windows_launch("myedit", &[bad.to_owned()], Some(&path_env), Some(pathext))
                    .unwrap_err();
            assert_eq!(err_bat.0, "invalid_editor_arg", "bad arg: {bad:?}");
        }
    }

    #[test]
    fn missing_editor_returns_editor_not_found() {
        let tmp = tempfile::tempdir().unwrap();
        let empty_path = std::env::join_paths([tmp.path()]).unwrap();
        let (code, _) = prepare_windows_launch(
            "definitely-not-an-installed-editor",
            &[r"C:\work\main.cpp".to_owned()],
            Some(&empty_path),
            Some(OsStr::new(".COM;.EXE;.BAT;.CMD")),
        )
        .unwrap_err();
        assert_eq!(code, "editor_not_found");

        let res = spawn_editor(
            "xcpc-definitely-missing-editor-binary-9999",
            &["main.cpp".to_owned()],
            tmp.path(),
            false,
        );
        assert!(!res.ok);
        assert_eq!(res.code.as_deref(), Some("editor_not_found"));
    }

    #[test]
    fn split_template_keeps_empty_quoted_args() {
        assert_eq!(split_command_template("a '' b"), ["a", "", "b"]);
    }

    #[test]
    fn sample_names_are_restricted() {
        assert!(valid_sample_name("01"));
        assert!(valid_sample_name("hack_2"));
        assert!(!valid_sample_name("../x"));
        assert!(!valid_sample_name(""));
    }

    #[test]
    fn checker_validation_accepts_all_standard_and_custom_files_and_rejects_invalid() {
        let tmp = tempfile::tempdir().unwrap();
        let problem_dir = tmp.path().join("prob");
        let sub_dir = problem_dir.join("sub");
        std::fs::create_dir_all(&sub_dir).unwrap();
        let rel_checker = problem_dir.join("checker.cpp");
        std::fs::write(&rel_checker, "int main() { return 0; }\n").unwrap();
        let abs_checker = tmp.path().join("external_checker.cpp");
        std::fs::write(&abs_checker, "int main() { return 0; }\n").unwrap();

        // All 9 bundled standard checkers are accepted and preserved as names.
        for &name in xcpc_judge::STANDARD_CHECKERS {
            assert_eq!(
                validate_practice_checker(&problem_dir, name).unwrap(),
                name,
                "standard checker {name} must be accepted"
            );
            assert_eq!(
                resolve_checker_for_run(&problem_dir, name).unwrap(),
                name,
                "standard checker {name} must stay a built-in name for run"
            );
        }

        // Valid relative custom checker path is accepted and resolved against problem_dir on run.
        assert_eq!(
            validate_practice_checker(&problem_dir, "checker.cpp").unwrap(),
            "checker.cpp"
        );
        assert_eq!(
            resolve_checker_for_run(&problem_dir, "checker.cpp").unwrap(),
            rel_checker.to_string_lossy()
        );

        // Valid absolute custom checker path is accepted and preserved on run.
        let abs_str = abs_checker.to_string_lossy().into_owned();
        assert_eq!(
            validate_practice_checker(&problem_dir, &abs_str).unwrap(),
            abs_str
        );
        assert_eq!(
            resolve_checker_for_run(&problem_dir, &abs_str).unwrap(),
            abs_str
        );

        // Nonexistent, empty, and directory paths are rejected with `invalid_checker`.
        for bad in [
            "",
            "   ",
            "nonexistent.cpp",
            "sub",
            &tmp.path().join("missing.cpp").to_string_lossy(),
        ] {
            let err = validate_practice_checker(&problem_dir, bad).unwrap_err();
            assert!(!err.ok);
            assert_eq!(
                err.code.as_deref(),
                Some("invalid_checker"),
                "expected invalid_checker for {bad:?}"
            );
        }

        // `resolve_checker_for_run` also rejects missing or directory custom checkers.
        for bad in ["nonexistent.cpp", "sub"] {
            let err = resolve_checker_for_run(&problem_dir, bad).unwrap_err();
            assert!(!err.ok);
            assert_eq!(err.code.as_deref(), Some("invalid_checker"));
        }
    }

    #[test]
    fn practice_stress_init_and_save_sample_are_atomic_and_non_destructive() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("practice");
        let dir = root.join("cf").join("1999").join("A");
        std::fs::create_dir_all(dir.join("samples")).unwrap();
        std::fs::write(
            dir.join(PRACTICE_META_FILE),
            "platform = \"codeforces\"\nid = \"1999A\"\n",
        )
        .unwrap();
        std::fs::write(dir.join("main.cpp"), "int main() { return 0; }\n").unwrap();

        let state = State::new(Some(tmp.path().join("data")));
        {
            let mut cfg = state.practice_config();
            cfg.root_dir = Some(root.to_string_lossy().into_owned());
            let mut core = state.session.core.lock().unwrap();
            core.prefs.set_practice_config(cfg);
        }

        let dir_str = dir.to_string_lossy().into_owned();
        // First init creates both stress/brute.cpp and stress/gen.cpp and returns refreshed BenchDetail.
        let init1 = state.practice_stress_init(&dir_str);
        assert!(init1.ok, "init1 failed: {:?}", init1.error);
        let init1_json: serde_json::Value =
            serde_json::from_str(init1.report_json.as_deref().unwrap()).unwrap();
        assert_eq!(init1_json["has_stress"], true);
        assert_eq!(init1_json["has_brute"], true);
        assert_eq!(init1_json["has_gen"], true);
        assert!(dir.join("stress/brute.cpp").is_file());
        assert!(dir.join("stress/gen.cpp").is_file());

        // Customize brute.cpp, then re-run init: existing file must NOT be overwritten.
        std::fs::write(dir.join("stress/brute.cpp"), "// custom brute\n").unwrap();
        let init2 = state.practice_stress_init(&dir_str);
        assert!(init2.ok);
        let init2_json: serde_json::Value =
            serde_json::from_str(init2.report_json.as_deref().unwrap()).unwrap();
        assert_eq!(init2_json["has_stress"], true);
        assert_eq!(
            std::fs::read_to_string(dir.join("stress/brute.cpp")).unwrap(),
            "// custom brute\n"
        );

        // Save a counterexample to samples/ atomically and verify refreshed BenchDetail includes it.
        let save = state.practice_save_stress_sample(&dir_str, "3 4\n", "7\n");
        assert!(save.ok, "save failed: {:?}", save.error);
        let save_json: serde_json::Value =
            serde_json::from_str(save.report_json.as_deref().unwrap()).unwrap();
        let samples = save_json["samples"].as_array().unwrap();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0]["input"], "3 4\n");
        assert_eq!(samples[0]["expected"], "7\n");
        assert!(dir.join("samples/01.in").is_file());
        assert!(dir.join("samples/01.ans").is_file());
    }

    #[test]
    fn practice_stress_finds_counterexample_and_reports_progress() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("practice");
        let dir = root.join("cf").join("1999").join("B");
        std::fs::create_dir_all(dir.join("stress")).unwrap();
        std::fs::write(
            dir.join(PRACTICE_META_FILE),
            "platform = \"codeforces\"\nid = \"1999B\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("main.cpp"),
            r#"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a == 2 ? a + b + 1 : a + b) << "\n";
    return 0;
}
"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("stress/brute.cpp"),
            r#"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a + b) << "\n";
    return 0;
}
"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("stress/gen.cpp"),
            r#"
#include <cstdlib>
#include <iostream>
int main(int argc, char** argv) {
    int seed = argc > 1 ? std::atoi(argv[1]) : 1;
    std::cout << seed << " 10\n";
    return 0;
}
"#,
        )
        .unwrap();

        let state = State::new(Some(tmp.path().join("data")));
        {
            let mut cfg = state.practice_config();
            cfg.root_dir = Some(root.to_string_lossy().into_owned());
            let mut core = state.session.core.lock().unwrap();
            core.prefs.set_practice_config(cfg);
        }

        let res = state.practice_stress(
            &dir.to_string_lossy(),
            Some(r#"{"max_iterations": 10, "timeout_secs": 15}"#),
        );
        assert!(res.ok, "practice_stress failed: {:?}", res.error);
        let json: serde_json::Value =
            serde_json::from_str(res.report_json.as_deref().unwrap()).unwrap();
        assert_eq!(json["found_counterexample"], true);
        assert_eq!(json["iterations_run"], 2);
        assert_eq!(json["counterexample"]["seed"], 2);
        assert_eq!(json["counterexample"]["verdict"], "WA");
    }
}

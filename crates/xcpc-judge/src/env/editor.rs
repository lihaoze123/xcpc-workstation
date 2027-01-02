//! One-click lossless editor configuration generator for VS Code / Cursor and `clangd`.
//!
//! All file writes are atomic (temporary file in same directory + rename) and preserve
//! unrelated user fields, comments (via JSONC-tolerant parsing for VS Code JSON files),
//! and unrelated YAML sections in `.clangd`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::cache::write_atomic;
use crate::env::detect_gdb;
use crate::error::{JudgeError, Result, io_err};
use crate::toolchain::{CompilerKind, CppStd, DetectedCompiler, detect_toolchain};

/// Target editor ecosystem for configuration generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EditorTarget {
    VsCode,
    Clangd,
    #[default]
    All,
}

impl EditorTarget {
    /// Parses a CLI/UI editor target string (`"vscode"`, `"cursor"`, `"clangd"`, `"all"`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "vscode" | "vs-code" | "cursor" => Some(Self::VsCode),
            "clangd" => Some(Self::Clangd),
            "all" | "" => Some(Self::All),
            _ => None,
        }
    }
}

/// Options for `setup_editor_configs`.
#[derive(Debug, Clone)]
pub struct EditorSetupOptions {
    /// Directory where `.vscode/`, `.clangd`, and `compile_flags.txt` will be written.
    pub target_dir: PathBuf,
    /// Which editor configs to generate (`VsCode`, `Clangd`, or `All`).
    pub target: EditorTarget,
    /// C++ language standard to inject (default C++20).
    pub std: CppStd,
    /// Whether to inject `-DLOCAL` / `LOCAL` define (default true).
    pub define_local: bool,
    /// Additional user compile flags to mirror in `.clangd` and `compile_flags.txt`.
    pub extra_flags: Vec<String>,
    /// Optional explicit compiler path override.
    pub cxx_override: Option<PathBuf>,
    /// Optional workspace `snippets/` directory to add to include paths (`-I`).
    pub snippets_dir: Option<PathBuf>,
}

impl EditorSetupOptions {
    pub fn new(target_dir: impl Into<PathBuf>) -> Self {
        Self {
            target_dir: target_dir.into(),
            target: EditorTarget::All,
            std: CppStd::Cpp20,
            define_local: true,
            extra_flags: Vec::new(),
            cxx_override: None,
            snippets_dir: None,
        }
    }
}

/// Per-file outcome reported by `setup_editor_configs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EditorFileStatus {
    Created,
    Updated,
    Unchanged,
}

/// One file written or checked by `setup_editor_configs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorFileReport {
    pub path: String,
    pub relative_path: String,
    pub status: EditorFileStatus,
}

/// Structured result of `setup_editor_configs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorSetupReport {
    pub target_dir: String,
    pub target: EditorTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compiler_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gdb_path: Option<String>,
    pub std: CppStd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippets_dir: Option<String>,
    pub files: Vec<EditorFileReport>,
}

/// Read-only inspection summary used by `run_env_doctor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EditorConfigInspection {
    pub vscode_present: usize,
    pub vscode_total: usize,
    pub clangd_present: usize,
    pub clangd_total: usize,
    pub missing_files: Vec<String>,
}

const VSCODE_FILES: &[&str] = &[
    ".vscode/c_cpp_properties.json",
    ".vscode/tasks.json",
    ".vscode/launch.json",
    ".vscode/settings.json",
    ".vscode/extensions.json",
];

const CLANGD_FILES: &[&str] = &[".clangd", "compile_flags.txt"];

pub(crate) fn inspect_editor_configs(target_dir: &Path) -> EditorConfigInspection {
    let mut missing_files = Vec::new();
    let mut vscode_present = 0;
    for rel in VSCODE_FILES {
        if target_dir.join(rel).is_file() {
            vscode_present += 1;
        } else {
            missing_files.push((*rel).to_owned());
        }
    }
    let mut clangd_present = 0;
    for rel in CLANGD_FILES {
        if target_dir.join(rel).is_file() {
            clangd_present += 1;
        } else {
            missing_files.push((*rel).to_owned());
        }
    }
    EditorConfigInspection {
        vscode_present,
        vscode_total: VSCODE_FILES.len(),
        clangd_present,
        clangd_total: CLANGD_FILES.len(),
        missing_files,
    }
}

/// Generates or losslessly updates external editor configuration files in `opts.target_dir`.
pub fn setup_editor_configs(opts: &EditorSetupOptions) -> Result<EditorSetupReport> {
    if !opts.target_dir.exists() {
        fs::create_dir_all(&opts.target_dir).map_err(|e| {
            io_err(
                format!("create target directory {}", opts.target_dir.display()),
                e,
            )
        })?;
    } else if !opts.target_dir.is_dir() {
        return Err(JudgeError::InvalidConfig(format!(
            "目标路径不是目录：{}",
            opts.target_dir.display()
        )));
    }

    let extra_flags = crate::toolchain::validate_extra_flags(&opts.extra_flags)?;
    let tc = detect_toolchain(opts.cxx_override.as_deref());
    let compiler = tc.active;
    let gdb = detect_gdb();
    let snippets_str = opts.snippets_dir.as_ref().map(|p| {
        xcpc_storage::strip_verbatim_prefix(p)
            .to_string_lossy()
            .into_owned()
    });
    let snippet_include_dirs = resolve_snippet_include_dirs(opts.snippets_dir.as_deref());

    let mut files = Vec::new();

    if matches!(opts.target, EditorTarget::VsCode | EditorTarget::All) {
        files.push(write_vscode_c_cpp_properties(
            &opts.target_dir,
            compiler.as_ref(),
            opts.std,
            opts.define_local,
            &snippet_include_dirs,
        )?);
        files.push(write_vscode_tasks(
            &opts.target_dir,
            compiler.as_ref(),
            opts.std,
            opts.define_local,
            &snippet_include_dirs,
        )?);
        files.push(write_vscode_launch(
            &opts.target_dir,
            gdb.as_ref().map(|g| g.path.as_str()),
        )?);
        files.push(write_vscode_settings(
            &opts.target_dir,
            compiler.as_ref(),
            opts.std,
            opts.define_local,
            &snippet_include_dirs,
        )?);
        files.push(write_vscode_extensions(&opts.target_dir)?);
    }

    if matches!(opts.target, EditorTarget::Clangd | EditorTarget::All) {
        files.push(write_dot_clangd(
            &opts.target_dir,
            compiler.as_ref(),
            opts.std,
            opts.define_local,
            &snippet_include_dirs,
            &extra_flags,
        )?);
        files.push(write_compile_flags_txt(
            &opts.target_dir,
            opts.std,
            opts.define_local,
            &snippet_include_dirs,
            &extra_flags,
        )?);
    }

    Ok(EditorSetupReport {
        target_dir: opts.target_dir.to_string_lossy().into_owned(),
        target: opts.target,
        compiler_path: compiler.map(|c| c.path),
        gdb_path: gdb.map(|g| g.path),
        std: opts.std,
        snippets_dir: snippets_str,
        files,
    })
}

fn resolve_snippet_include_dirs(snippets_dir: Option<&Path>) -> Vec<String> {
    let Some(snippets_dir) = snippets_dir else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    if snippets_dir.file_name().and_then(|n| n.to_str()) == Some("snippets")
        && let Some(ws_root) = snippets_dir.parent()
    {
        let cached = ws_root.join(xcpc_storage::SNIPPETS_HEADER_DIR_REL_PATH);
        dirs.push(
            xcpc_storage::strip_verbatim_prefix(&cached)
                .to_string_lossy()
                .into_owned(),
        );
    }
    let snip_str = xcpc_storage::strip_verbatim_prefix(snippets_dir)
        .to_string_lossy()
        .into_owned();
    if !dirs.iter().any(|d| d == &snip_str) {
        dirs.push(snip_str);
    }
    dirs
}

fn cpp_standard_name(std: CppStd) -> &'static str {
    match std {
        CppStd::Cpp17 => "c++17",
        CppStd::Cpp20 => "c++20",
        CppStd::Cpp23 => "c++23",
    }
}

fn intellisense_mode(compiler: Option<&DetectedCompiler>) -> &'static str {
    let is_clang = compiler.is_some_and(|c| c.kind == CompilerKind::Clangpp);
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    if cfg!(target_os = "macos") {
        match (is_clang, arch) {
            (true, "arm64") => "macos-clang-arm64",
            (true, _) => "macos-clang-x64",
            (false, "arm64") => "macos-gcc-arm64",
            (false, _) => "macos-gcc-x64",
        }
    } else if cfg!(windows) {
        if is_clang {
            "windows-clang-x64"
        } else {
            "windows-gcc-x64"
        }
    } else {
        match (is_clang, arch) {
            (true, "arm64") => "linux-clang-arm64",
            (true, _) => "linux-clang-x64",
            (false, "arm64") => "linux-gcc-arm64",
            (false, _) => "linux-gcc-x64",
        }
    }
}

fn write_vscode_c_cpp_properties(
    target_dir: &Path,
    compiler: Option<&DetectedCompiler>,
    std: CppStd,
    define_local: bool,
    snippet_include_dirs: &[String],
) -> Result<EditorFileReport> {
    let rel = ".vscode/c_cpp_properties.json";
    let path = target_dir.join(rel);
    let (existing_bytes, mut root) = load_jsonc_object(&path)?;

    root.entry("version".to_owned()).or_insert_with(|| json!(4));

    let mut include_path = vec![json!("${workspaceFolder}/**")];
    for snip in snippet_include_dirs {
        include_path.push(json!(snip));
    }
    let defines = if define_local {
        vec![json!("LOCAL")]
    } else {
        Vec::new()
    };

    let mut xcpc_cfg = Map::new();
    xcpc_cfg.insert("name".to_owned(), json!("XCPC"));
    xcpc_cfg.insert("includePath".to_owned(), Value::Array(include_path));
    xcpc_cfg.insert("defines".to_owned(), Value::Array(defines));
    if let Some(c) = compiler {
        xcpc_cfg.insert("compilerPath".to_owned(), json!(c.path));
    }
    xcpc_cfg.insert("cppStandard".to_owned(), json!(cpp_standard_name(std)));
    xcpc_cfg.insert(
        "intelliSenseMode".to_owned(),
        json!(intellisense_mode(compiler)),
    );

    upsert_named_array_entry(
        &mut root,
        "configurations",
        "name",
        "XCPC",
        Value::Object(xcpc_cfg),
    );

    write_json_report(&path, rel, existing_bytes.as_deref(), &Value::Object(root))
}

/// Where the plain gdb build task puts its binary: the cache, never the problem folder.
fn debug_binary_path() -> String {
    let dir = crate::cache::default_cache_root().join("debug");
    let name = if cfg!(windows) {
        "${fileBasenameNoExtension}.exe"
    } else {
        "${fileBasenameNoExtension}"
    };
    format!("{}/{name}", dir.to_string_lossy().replace('\\', "/"))
}

/// The `xcpc` CLI as tasks call it: its absolute path when on `PATH`, else the bare name.
fn xcpc_command() -> String {
    let bin = if cfg!(windows) { "xcpc.exe" } else { "xcpc" };
    std::env::var_os("PATH")
        .and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|p| p.join(bin))
                .find(|p| p.is_file())
        })
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "xcpc".to_owned())
}

/// Labels of the tasks this generator owns.
pub const TASK_RUN_SAMPLES: &str = "XCPC: Run samples";
pub const TASK_SANITIZE: &str = "XCPC: Check bounds & undefined behavior";
pub const TASK_COPY_BUNDLED: &str = "XCPC: Copy expanded code";
pub const TASK_BUILD_DEBUG: &str = "XCPC: Build C++";

fn write_vscode_tasks(
    target_dir: &Path,
    compiler: Option<&DetectedCompiler>,
    std: CppStd,
    define_local: bool,
    snippet_include_dirs: &[String],
) -> Result<EditorFileReport> {
    let rel = ".vscode/tasks.json";
    let path = target_dir.join(rel);
    let (existing_bytes, mut root) = load_jsonc_object(&path)?;

    root.entry("version".to_owned())
        .or_insert_with(|| json!("2.0.0"));

    // Compile errors from `xcpc run` carry absolute paths; relative ones resolve from the file.
    let matcher = json!({
        "base": "$gcc",
        "fileLocation": ["autoDetect", "${fileDirname}"]
    });
    let xcpc = xcpc_command();
    // Pin the compiler the desktop found, so a VS Code started with a different `PATH` judges with
    // the same one as the practice window (and as `c_cpp_properties.json`).
    let compiler_args: Vec<Value> = compiler
        .map(|c| vec![json!("--compiler"), json!(c.path)])
        .unwrap_or_default();
    let cli_task = |label: &str, mut args: Vec<Value>, default_build: bool| {
        args.extend(compiler_args.iter().cloned());
        let mut task = json!({
            "type": "process",
            "label": label,
            "command": xcpc,
            "args": args,
            "options": { "cwd": "${fileDirname}" },
            "presentation": { "reveal": "always", "clear": true, "focus": false },
            "problemMatcher": matcher.clone()
        });
        if default_build {
            task["group"] = json!({ "kind": "build", "isDefault": true });
        }
        task
    };
    upsert_named_array_entry(
        &mut root,
        "tasks",
        "label",
        TASK_RUN_SAMPLES,
        cli_task(TASK_RUN_SAMPLES, vec![json!("run")], true),
    );
    upsert_named_array_entry(
        &mut root,
        "tasks",
        "label",
        TASK_SANITIZE,
        cli_task(
            TASK_SANITIZE,
            vec![json!("run"), json!("--sanitize")],
            false,
        ),
    );
    upsert_named_array_entry(
        &mut root,
        "tasks",
        "label",
        TASK_COPY_BUNDLED,
        cli_task(
            TASK_COPY_BUNDLED,
            vec![json!("run"), json!("--bundle"), json!("--copy")],
            false,
        ),
    );

    // The plain gdb build behind `launch.json`: not the default, binary in the cache.
    let command = compiler
        .map(|c| c.path.as_str())
        .unwrap_or(if cfg!(windows) { "g++.exe" } else { "g++" });
    let mut args = vec![
        json!("-g"),
        json!("-O0"),
        json!(std.flag()),
        json!("-Wall"),
        json!("-Wextra"),
    ];
    if define_local {
        args.push(json!("-DLOCAL"));
    }
    for snip in snippet_include_dirs {
        args.push(json!("-I"));
        args.push(json!(snip));
    }
    args.push(json!("${file}"));
    args.push(json!("-o"));
    args.push(json!(debug_binary_path()));
    let mkdir = crate::cache::default_cache_root().join("debug");
    let _ = std::fs::create_dir_all(&mkdir);
    let build = json!({
        "type": "process",
        "label": TASK_BUILD_DEBUG,
        "command": command,
        "args": args,
        "options": { "cwd": "${fileDirname}" },
        "group": "build",
        "problemMatcher": ["$gcc"]
    });
    upsert_named_array_entry(&mut root, "tasks", "label", TASK_BUILD_DEBUG, build);

    write_json_report(&path, rel, existing_bytes.as_deref(), &Value::Object(root))
}

fn write_vscode_launch(target_dir: &Path, gdb_path: Option<&str>) -> Result<EditorFileReport> {
    let rel = ".vscode/launch.json";
    let path = target_dir.join(rel);
    let (existing_bytes, mut root) = load_jsonc_object(&path)?;

    root.entry("version".to_owned())
        .or_insert_with(|| json!("0.2.0"));

    let program = debug_binary_path();
    let mi_debugger = gdb_path.unwrap_or(if cfg!(windows) { "gdb.exe" } else { "gdb" });

    let config = json!({
        "name": "XCPC: Debug C++ (GDB)",
        "type": "cppdbg",
        "request": "launch",
        "program": program,
        "args": [],
        "stopAtEntry": false,
        "cwd": "${fileDirname}",
        "environment": [],
        "externalConsole": false,
        "MIMode": "gdb",
        "miDebuggerPath": mi_debugger,
        "preLaunchTask": TASK_BUILD_DEBUG
    });

    upsert_named_array_entry(
        &mut root,
        "configurations",
        "name",
        "XCPC: Debug C++ (GDB)",
        config,
    );

    write_json_report(&path, rel, existing_bytes.as_deref(), &Value::Object(root))
}

/// `launch.json` uses the `cppdbg` debugger from the Microsoft C/C++ extension; recommending it
/// makes VS Code offer the install instead of failing with "debug type not supported".
const CPPTOOLS_EXTENSION: &str = "ms-vscode.cpptools";

fn write_vscode_extensions(target_dir: &Path) -> Result<EditorFileReport> {
    let rel = ".vscode/extensions.json";
    let path = target_dir.join(rel);
    let (existing_bytes, mut root) = load_jsonc_object(&path)?;
    let recs = root
        .entry("recommendations".to_owned())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !recs.is_array() {
        *recs = Value::Array(Vec::new());
    }
    if let Some(arr) = recs.as_array_mut()
        && !arr.iter().any(|v| v.as_str() == Some(CPPTOOLS_EXTENSION))
    {
        arr.push(json!(CPPTOOLS_EXTENSION));
    }
    write_json_report(&path, rel, existing_bytes.as_deref(), &Value::Object(root))
}

fn write_vscode_settings(
    target_dir: &Path,
    compiler: Option<&DetectedCompiler>,
    std: CppStd,
    define_local: bool,
    snippet_include_dirs: &[String],
) -> Result<EditorFileReport> {
    let rel = ".vscode/settings.json";
    let path = target_dir.join(rel);
    let (existing_bytes, mut root) = load_jsonc_object(&path)?;

    root.insert(
        "C_Cpp.default.cppStandard".to_owned(),
        json!(cpp_standard_name(std)),
    );
    if let Some(c) = compiler {
        root.insert("C_Cpp.default.compilerPath".to_owned(), json!(c.path));
    }
    if define_local {
        let defines = root
            .entry("C_Cpp.default.defines".to_owned())
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(arr) = defines.as_array_mut()
            && !arr.iter().any(|v| v.as_str() == Some("LOCAL"))
        {
            arr.push(json!("LOCAL"));
        }
    }
    if !snippet_include_dirs.is_empty() {
        let includes = root
            .entry("C_Cpp.default.includePath".to_owned())
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(arr) = includes.as_array_mut() {
            for snip in snippet_include_dirs {
                if !arr.iter().any(|v| v.as_str() == Some(snip.as_str())) {
                    arr.push(json!(snip));
                }
            }
        }
    }

    let assoc = root
        .entry("files.associations".to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(obj) = assoc.as_object_mut() {
        obj.entry("*.cpp".to_owned())
            .or_insert_with(|| json!("cpp"));
    }

    write_json_report(&path, rel, existing_bytes.as_deref(), &Value::Object(root))
}

fn write_dot_clangd(
    target_dir: &Path,
    compiler: Option<&DetectedCompiler>,
    std: CppStd,
    define_local: bool,
    snippet_include_dirs: &[String],
    extra_flags: &[String],
) -> Result<EditorFileReport> {
    let rel = ".clangd";
    let path = target_dir.join(rel);
    let existing = fs::read_to_string(&path).ok();

    let desired_flags = clangd_desired_flags(std, define_local, snippet_include_dirs, extra_flags);
    let compiler_path = compiler.map(|c| c.path.as_str());

    let content = match existing.as_deref() {
        None => render_fresh_dot_clangd(&desired_flags, compiler_path),
        Some(prev) => merge_dot_clangd(prev, &desired_flags, define_local, compiler_path),
    };

    write_text_report(&path, rel, existing.as_deref().map(str::as_bytes), &content)
}

fn write_compile_flags_txt(
    target_dir: &Path,
    std: CppStd,
    define_local: bool,
    snippet_include_dirs: &[String],
    extra_flags: &[String],
) -> Result<EditorFileReport> {
    let rel = "compile_flags.txt";
    let path = target_dir.join(rel);
    let existing = fs::read_to_string(&path).ok();

    let desired_flags = clangd_desired_flags(std, define_local, snippet_include_dirs, extra_flags);
    let content = match existing.as_deref() {
        None => {
            let mut s = desired_flags.join("\n");
            s.push('\n');
            s
        }
        Some(prev) => merge_compile_flags_txt(prev, &desired_flags, std, define_local),
    };

    write_text_report(&path, rel, existing.as_deref().map(str::as_bytes), &content)
}

fn clangd_desired_flags(
    std: CppStd,
    define_local: bool,
    snippet_include_dirs: &[String],
    extra_flags: &[String],
) -> Vec<String> {
    let mut flags = vec![std.flag().to_owned()];
    if define_local {
        flags.push("-DLOCAL".to_owned());
    }
    flags.push("-Wall".to_owned());
    flags.push("-Wextra".to_owned());
    for extra in extra_flags {
        let trimmed = extra.trim();
        if !trimmed.is_empty() && !flags.iter().any(|f| f == trimmed) {
            flags.push(trimmed.to_owned());
        }
    }
    for snip in snippet_include_dirs {
        let inc = format!("-I{snip}");
        if !flags.iter().any(|f| f == &inc) {
            flags.push(inc);
        }
    }
    flags
}

fn yaml_scalar(s: &str) -> String {
    let needs_quotes = s.is_empty()
        || s.contains(' ')
        || s.contains(':')
        || s.contains('#')
        || s.contains('"')
        || s.contains('\'')
        || s.contains('\\');
    if needs_quotes {
        let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        s.to_owned()
    }
}

fn render_fresh_dot_clangd(flags: &[String], compiler_path: Option<&str>) -> String {
    let mut out = String::from("CompileFlags:\n");
    if let Some(c) = compiler_path {
        out.push_str(&format!("  Compiler: {}\n", yaml_scalar(c)));
    }
    out.push_str("  Add:\n");
    for f in flags {
        out.push_str(&format!("    - {}\n", yaml_scalar(f)));
    }
    out
}

/// Losslessly merges `desired_flags` and optional `Compiler:` into an existing `.clangd`
/// YAML file without touching unrelated top-level sections (e.g. `Diagnostics:`, `InlayHints:`).
fn merge_dot_clangd(
    existing: &str,
    desired_flags: &[String],
    define_local: bool,
    compiler_path: Option<&str>,
) -> String {
    let lines: Vec<&str> = existing.lines().collect();
    let Some(cf_start) = lines
        .iter()
        .position(|l| l.trim_end() == "CompileFlags:" && !l.starts_with([' ', '\t']))
    else {
        let mut out = existing.to_owned();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&render_fresh_dot_clangd(desired_flags, compiler_path));
        return out;
    };

    // Find end of the CompileFlags top-level block.
    let mut cf_end = lines.len();
    for (idx, line) in lines.iter().enumerate().skip(cf_start + 1) {
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') && !line.starts_with([' ', '\t']) {
            cf_end = idx;
            break;
        }
    }

    let mut section_lines: Vec<String> = lines[cf_start..cf_end]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();

    // Update or insert Compiler: inside CompileFlags if we have a compiler path.
    if let Some(c) = compiler_path {
        let compiler_line = format!("  Compiler: {}", yaml_scalar(c));
        if let Some(pos) = section_lines
            .iter()
            .position(|l| l.trim_start().starts_with("Compiler:"))
        {
            section_lines[pos] = compiler_line;
        } else {
            section_lines.insert(1, compiler_line);
        }
    }

    // Find `Add:` inside CompileFlags.
    if let Some(add_idx) = section_lines
        .iter()
        .position(|l| l.trim_start().starts_with("Add:"))
    {
        let add_line = section_lines[add_idx].clone();
        let after_colon = add_line
            .split_once("Add:")
            .map(|(_, r)| r.trim())
            .unwrap_or("");
        if after_colon.starts_with('[') && after_colon.ends_with(']') {
            // Inline flow array: `Add: [-std=c++17, -DFOO]`
            let inner = &after_colon[1..after_colon.len() - 1];
            let mut items: Vec<String> = inner
                .split(',')
                .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            if !define_local {
                items.retain(|v| v != "-DLOCAL");
            }
            merge_flag_list(&mut items, desired_flags);
            let rendered: Vec<String> = items.iter().map(|s| yaml_scalar(s)).collect();
            section_lines[add_idx] = format!("  Add: [{}]", rendered.join(", "));
        } else {
            // Block sequence under `Add:`.
            let add_indent = add_line.len() - add_line.trim_start().len();
            let mut block_end = section_lines.len();
            let mut existing_items: Vec<(usize, String)> = Vec::new();
            for (idx, line) in section_lines.iter().enumerate().skip(add_idx + 1) {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                let indent = line.len() - line.trim_start().len();
                if indent <= add_indent && !trimmed.starts_with('-') {
                    block_end = idx;
                    break;
                }
                if let Some(rest) = trimmed.strip_prefix('-') {
                    let val = rest.trim().trim_matches('"').trim_matches('\'').to_owned();
                    existing_items.push((idx, val));
                }
            }
            // Replace `-std=...` in place if present, remove `-DLOCAL` when disabled, and append missing flags.
            let std_flag = desired_flags.iter().find(|f| f.starts_with("-std="));
            if let Some(sf) = std_flag
                && let Some((line_idx, _)) =
                    existing_items.iter().find(|(_, v)| v.starts_with("-std="))
            {
                section_lines[*line_idx] = format!("    - {}", yaml_scalar(sf));
            }
            if !define_local {
                let remove_indices: Vec<usize> = existing_items
                    .iter()
                    .filter(|(_, v)| v == "-DLOCAL")
                    .map(|(idx, _)| *idx)
                    .collect();
                for idx in remove_indices.into_iter().rev() {
                    section_lines.remove(idx);
                    if idx < block_end {
                        block_end -= 1;
                    }
                }
                existing_items.retain(|(_, v)| v != "-DLOCAL");
            }
            let current_vals: Vec<String> = existing_items.into_iter().map(|(_, v)| v).collect();
            let mut to_append = Vec::new();
            for flag in desired_flags {
                let already = if flag.starts_with("-std=") {
                    current_vals.iter().any(|v| v.starts_with("-std="))
                } else {
                    current_vals.iter().any(|v| v == flag)
                };
                if !already {
                    to_append.push(format!("    - {}", yaml_scalar(flag)));
                }
            }
            for (offset, line) in to_append.into_iter().enumerate() {
                section_lines.insert(block_end + offset, line);
            }
        }
    } else {
        // No `Add:` yet inside `CompileFlags:` -> append it at the end of the section.
        section_lines.push("  Add:".to_owned());
        for f in desired_flags {
            section_lines.push(format!("    - {}", yaml_scalar(f)));
        }
    }

    let mut rebuilt: Vec<String> = Vec::with_capacity(lines.len() + desired_flags.len() + 2);
    rebuilt.extend(lines[..cf_start].iter().map(|s| (*s).to_owned()));
    rebuilt.extend(section_lines);
    rebuilt.extend(lines[cf_end..].iter().map(|s| (*s).to_owned()));
    let mut out = rebuilt.join("\n");
    out.push('\n');
    out
}

fn merge_flag_list(items: &mut Vec<String>, desired: &[String]) {
    for flag in desired {
        if flag.starts_with("-std=") {
            if let Some(slot) = items.iter_mut().find(|v| v.starts_with("-std=")) {
                *slot = flag.clone();
            } else {
                items.push(flag.clone());
            }
        } else if !items.iter().any(|v| v == flag) {
            items.push(flag.clone());
        }
    }
}

fn merge_compile_flags_txt(
    existing: &str,
    desired_flags: &[String],
    std: CppStd,
    define_local: bool,
) -> String {
    let mut lines: Vec<String> = existing.lines().map(str::to_owned).collect();
    if !define_local {
        lines.retain(|l| l.trim() != "-DLOCAL");
    }
    let std_flag = std.flag();
    let mut has_std = false;
    for line in &mut lines {
        if line.trim().starts_with("-std=") {
            *line = std_flag.to_owned();
            has_std = true;
        }
    }
    if !has_std {
        lines.push(std_flag.to_owned());
    }
    for flag in desired_flags {
        if flag.starts_with("-std=") {
            continue;
        }
        if !lines.iter().any(|l| l.trim() == flag) {
            lines.push(flag.clone());
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

fn upsert_named_array_entry(
    root: &mut Map<String, Value>,
    array_key: &str,
    id_field: &str,
    id_value: &str,
    entry: Value,
) {
    let arr = root
        .entry(array_key.to_owned())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !arr.is_array() {
        *arr = Value::Array(Vec::new());
    }
    if let Some(items) = arr.as_array_mut() {
        if let Some(existing) = items
            .iter_mut()
            .find(|item| item.get(id_field).and_then(Value::as_str) == Some(id_value))
        {
            *existing = entry;
        } else {
            items.push(entry);
        }
    }
}

type LoadedJsonObject = (Option<Vec<u8>>, Map<String, Value>);

fn load_jsonc_object(path: &Path) -> Result<LoadedJsonObject> {
    if !path.is_file() {
        return Ok((None, Map::new()));
    }
    let raw = fs::read(path).map_err(|e| io_err(format!("read {}", path.display()), e))?;
    let text = String::from_utf8_lossy(&raw);
    if text.trim().is_empty() {
        return Ok((Some(raw), Map::new()));
    }
    let cleaned = strip_jsonc(&text);
    let parsed: Value = serde_json::from_str(&cleaned).map_err(|e| {
        JudgeError::InvalidConfig(format!(
            "解析已有配置文件 {} 失败（为避免覆盖用户配置已中止）：{e}",
            path.display()
        ))
    })?;
    let obj = parsed.as_object().cloned().ok_or_else(|| {
        JudgeError::InvalidConfig(format!("配置文件 {} 顶层不是 JSON 对象", path.display()))
    })?;
    Ok((Some(raw), obj))
}

fn write_json_report(
    path: &Path,
    rel: &str,
    existing_bytes: Option<&[u8]>,
    value: &Value,
) -> Result<EditorFileReport> {
    let mut formatted = serde_json::to_string_pretty(value)
        .map_err(|e| JudgeError::Internal(format!("serialize {}: {e}", path.display())))?;
    formatted.push('\n');
    write_text_report(path, rel, existing_bytes, &formatted)
}

fn write_text_report(
    path: &Path,
    rel: &str,
    existing_bytes: Option<&[u8]>,
    content: &str,
) -> Result<EditorFileReport> {
    let status = match existing_bytes {
        None => {
            write_atomic(path, content.as_bytes())?;
            EditorFileStatus::Created
        }
        Some(prev) if prev == content.as_bytes() => EditorFileStatus::Unchanged,
        Some(_) => {
            write_atomic(path, content.as_bytes())?;
            EditorFileStatus::Updated
        }
    };
    Ok(EditorFileReport {
        path: path.to_string_lossy().into_owned(),
        relative_path: rel.to_owned(),
        status,
    })
}

/// Strips `//` line comments, `/* ... */` block comments, and trailing commas from JSONC
/// while preserving string literals verbatim.
pub(crate) fn strip_jsonc(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut no_comments = Vec::with_capacity(len);
    let mut i = 0;
    let mut in_string = false;

    while i < len {
        let b = bytes[i];
        if in_string {
            no_comments.push(b);
            if b == b'\\' && i + 1 < len {
                i += 1;
                no_comments.push(bytes[i]);
            } else if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            no_comments.push(b);
            i += 1;
        } else if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
        } else if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    no_comments.push(b'\n');
                }
                i += 1;
            }
            i = (i + 2).min(len);
        } else {
            no_comments.push(b);
            i += 1;
        }
    }

    // Second pass: remove trailing commas before `}` or `]`.
    let mut out = Vec::with_capacity(no_comments.len());
    let mut j = 0;
    let mut in_str = false;
    while j < no_comments.len() {
        let b = no_comments[j];
        if in_str {
            out.push(b);
            if b == b'\\' && j + 1 < no_comments.len() {
                j += 1;
                out.push(no_comments[j]);
            } else if b == b'"' {
                in_str = false;
            }
            j += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push(b);
            j += 1;
            continue;
        }
        if b == b',' {
            let mut k = j + 1;
            while k < no_comments.len() && no_comments[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < no_comments.len() && (no_comments[k] == b'}' || no_comments[k] == b']') {
                j += 1;
                continue;
            }
        }
        out.push(b);
        j += 1;
    }

    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

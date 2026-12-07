//! Competitor C++ environment assistant CLI (`xcpc env doctor|pch|setup`).
//!
//! Globally usable without requiring a workspace (`open_workspace_optional`). When invoked
//! inside a workspace, automatically inherits `snippets/` and respects `<data_dir>/prefs.json`'s
//! `cxxOverride` (which `--compiler` overrides).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Subcommand, ValueEnum};
use serde_json::json;
use xcpc_judge::{
    CppStd, DEFAULT_COMPANION_PORT, EditorFileStatus, EditorSetupOptions, EditorTarget,
    EnvCheckStatus, EnvDoctorOptions, EnvFixAction, PchOptions, PchSpec, build_pch, clean_pch,
    pch_status, run_env_doctor, setup_editor_configs,
};

use crate::{Cli, Fatal, open_workspace_optional};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum CppStdArg {
    #[value(name = "c++17", alias = "cpp17", alias = "17")]
    Cpp17,
    #[value(name = "c++20", alias = "cpp20", alias = "20")]
    Cpp20,
    #[value(name = "c++23", alias = "cpp23", alias = "23")]
    Cpp23,
}

impl CppStdArg {
    pub(crate) fn into_std(self) -> CppStd {
        match self {
            Self::Cpp17 => CppStd::Cpp17,
            Self::Cpp20 => CppStd::Cpp20,
            Self::Cpp23 => CppStd::Cpp23,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum EditorArg {
    #[value(name = "vscode", alias = "vs-code", alias = "cursor")]
    VsCode,
    #[value(name = "clangd")]
    Clangd,
    #[value(name = "all")]
    All,
}

impl EditorArg {
    fn into_target(self) -> EditorTarget {
        match self {
            Self::VsCode => EditorTarget::VsCode,
            Self::Clangd => EditorTarget::Clangd,
            Self::All => EditorTarget::All,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum EnvCommand {
    /// Run structured C++ competitor environment diagnostics (compiler, PCH, sanitizers, tools, editor configs, Companion port).
    Doctor {
        /// Directory to inspect for editor configs (defaults to workspace root, else current directory).
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Explicit C++ compiler path (overrides `prefs.json` `cxxOverride` and `XCPC_CXX`).
        #[arg(long)]
        compiler: Option<PathBuf>,
        /// C++ language standard to check PCH readiness against.
        #[arg(long = "std", value_enum, default_value_t = CppStdArg::Cpp20)]
        cpp_std: CppStdArg,
        /// Competitive Companion local receiver port to probe.
        #[arg(long, default_value_t = DEFAULT_COMPANION_PORT)]
        port: u16,
    },
    /// Manage precompiled header (`bits/stdc++.h.gch`) cache entries.
    Pch {
        #[command(subcommand)]
        action: EnvPchCommand,
    },
    /// Generate or losslessly update external editor configurations (VS Code / Cursor and `clangd`).
    Setup {
        /// Target editor ecosystem (`vscode`, `clangd`, or `all`).
        #[arg(long, value_enum, default_value_t = EditorArg::All)]
        editor: EditorArg,
        /// Target directory (defaults to workspace root, else current directory).
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Explicit C++ compiler path (overrides `prefs.json` `cxxOverride` and `XCPC_CXX`).
        #[arg(long)]
        compiler: Option<PathBuf>,
        /// C++ language standard to inject into generated configs.
        #[arg(long = "std", value_enum, default_value_t = CppStdArg::Cpp20)]
        cpp_std: CppStdArg,
    },
}

#[derive(Subcommand)]
pub(crate) enum EnvPchCommand {
    /// Build (or reuse cached) `bits/stdc++.h.gch` precompiled header.
    Build {
        /// Explicit C++ compiler path (overrides `prefs.json` `cxxOverride` and `XCPC_CXX`).
        #[arg(long)]
        compiler: Option<PathBuf>,
        /// C++ language standard to precompile for.
        #[arg(long = "std", value_enum, default_value_t = CppStdArg::Cpp20)]
        cpp_std: CppStdArg,
        /// Build with AddressSanitizer + UndefinedBehaviorSanitizer flags.
        #[arg(long)]
        sanitize: bool,
        /// Force rebuild even if a valid cached `.gch` already exists.
        #[arg(long)]
        force: bool,
    },
    /// Clean cached precompiled header entries (all by default, or one `--fingerprint`).
    Clean {
        /// Only remove the entry matching this 16-char fingerprint.
        #[arg(long, conflicts_with = "all")]
        fingerprint: Option<String>,
        /// Remove all cached PCH entries (default when `--fingerprint` is omitted).
        #[arg(long)]
        all: bool,
    },
    /// Inspect cached precompiled header entries and readiness for the active compiler.
    Status {
        /// Explicit C++ compiler path (overrides `prefs.json` `cxxOverride` and `XCPC_CXX`).
        #[arg(long)]
        compiler: Option<PathBuf>,
        /// C++ language standard to check readiness for.
        #[arg(long = "std", value_enum, default_value_t = CppStdArg::Cpp20)]
        cpp_std: CppStdArg,
        /// Check the ASan + UBSan PCH variant.
        #[arg(long)]
        sanitize: bool,
    },
}

fn read_prefs_cxx_override() -> Option<PathBuf> {
    let data_dir = xcpc_sync::default_data_dir()?;
    let raw = std::fs::read_to_string(data_dir.join("prefs.json")).ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let trimmed = parsed.get("cxxOverride")?.as_str()?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

pub(crate) fn resolve_cxx_override(compiler: Option<&Path>) -> Option<PathBuf> {
    compiler
        .map(Path::to_path_buf)
        .or_else(read_prefs_cxx_override)
}

fn resolve_target_dir(explicit: Option<&Path>, ws_root: Option<&Path>) -> PathBuf {
    if let Some(dir) = explicit {
        return dir.to_path_buf();
    }
    if let Some(root) = ws_root {
        return root.to_path_buf();
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn status_tag(status: EnvCheckStatus) -> &'static str {
    match status {
        EnvCheckStatus::Ok => "OK",
        EnvCheckStatus::Warn => "WARN",
        EnvCheckStatus::Missing => "MISSING",
    }
}

fn fix_hint(action: EnvFixAction) -> &'static str {
    match action {
        EnvFixAction::BuildPch => "run `xcpc env pch build`",
        EnvFixAction::SetupEditor => "run `xcpc env setup`",
        EnvFixAction::ConfigureCompiler => "install a C++ compiler or pass `--compiler <path>`",
    }
}

pub(crate) fn run_env(cli: &Cli, action: &EnvCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace_optional(cli)?;
    let ws_root = ws.as_ref().map(|w| w.root().to_path_buf());
    let snippets_dir = ws
        .as_ref()
        .map(|w| w.root().join("snippets"))
        .filter(|p| p.is_dir());

    match action {
        EnvCommand::Doctor {
            dir,
            compiler,
            cpp_std,
            port,
        } => {
            let target_dir = resolve_target_dir(dir.as_deref(), ws_root.as_deref());
            let cxx_override = resolve_cxx_override(compiler.as_deref());
            let opts = EnvDoctorOptions {
                cxx_override,
                cache_root: None,
                target_dir: Some(target_dir.clone()),
                companion_port: *port,
                companion_listening: false,
                pch_spec: PchSpec {
                    std: cpp_std.into_std(),
                    ..PchSpec::default()
                },
            };
            let report = run_env_doctor(&opts);
            let exit_code = if report.overall == EnvCheckStatus::Missing {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            };

            if cli.json {
                let body = json!({
                    "ok": true,
                    "report": report,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string())
                );
            } else {
                println!(
                    "Environment doctor: {} ({} ok, {} warn, {} missing)",
                    status_tag(report.overall),
                    report.ok_count,
                    report.warn_count,
                    report.missing_count,
                );
                println!("Target directory: {}", target_dir.display());
                println!();
                for item in &report.checks {
                    println!(
                        "[{:<7}] {} — {}",
                        status_tag(item.status),
                        item.title,
                        item.summary
                    );
                    if let Some(detail) = &item.detail {
                        println!("          {detail}");
                    }
                    for cmd in &item.install_commands {
                        println!("          install ({}): {}", cmd.label, cmd.command);
                    }
                    if let Some(action) = item.fix_action {
                        println!("          fix: {}", fix_hint(action));
                    }
                }
            }
            Ok(exit_code)
        }
        EnvCommand::Pch { action } => match action {
            EnvPchCommand::Build {
                compiler,
                cpp_std,
                sanitize,
                force,
            } => {
                if cli.read_only {
                    return Err(xcpc_storage::Error::ReadOnly.into());
                }
                let opts = PchOptions {
                    cxx_override: resolve_cxx_override(compiler.as_deref()),
                    cache_root: None,
                    spec: PchSpec {
                        std: cpp_std.into_std(),
                        define_local: true,
                        sanitize: *sanitize,
                        extra_flags: Vec::new(),
                    },
                    force: *force,
                };
                let result = build_pch(&opts)?;
                if cli.json {
                    let body = json!({
                        "ok": true,
                        "result": result,
                    });
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string())
                    );
                } else {
                    let verb = if result.rebuilt { "built" } else { "cached" };
                    println!(
                        "PCH {verb} [{}] ({}, {} ms)",
                        result.fingerprint,
                        format_bytes(result.size_bytes),
                        result.duration_ms
                    );
                    println!("  gch:         {}", result.gch_path);
                    println!("  include_dir: {}", result.include_dir);
                }
                Ok(ExitCode::SUCCESS)
            }
            EnvPchCommand::Clean {
                fingerprint,
                all: _,
            } => {
                if cli.read_only {
                    return Err(xcpc_storage::Error::ReadOnly.into());
                }
                let result = clean_pch(None, fingerprint.as_deref())?;
                if cli.json {
                    let body = json!({
                        "ok": true,
                        "result": result,
                    });
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string())
                    );
                } else {
                    println!(
                        "Removed {} PCH entry(ies), freed {}",
                        result.removed_count,
                        format_bytes(result.freed_bytes)
                    );
                    for fp in &result.removed_fingerprints {
                        println!("  - {fp}");
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            EnvPchCommand::Status {
                compiler,
                cpp_std,
                sanitize,
            } => {
                let opts = PchOptions {
                    cxx_override: resolve_cxx_override(compiler.as_deref()),
                    cache_root: None,
                    spec: PchSpec {
                        std: cpp_std.into_std(),
                        define_local: true,
                        sanitize: *sanitize,
                        extra_flags: Vec::new(),
                    },
                    force: false,
                };
                let report = pch_status(&opts);
                if cli.json {
                    let body = json!({
                        "ok": true,
                        "report": report,
                    });
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string())
                    );
                } else {
                    println!("PCH cache: {}", report.cache_dir);
                    if let Some(c) = &report.active_compiler {
                        println!("Compiler:  {} ({})", c.path, c.version);
                    } else {
                        println!("Compiler:  (not detected)");
                    }
                    println!(
                        "Spec:      {}{}{}",
                        report.spec.std.flag(),
                        if report.spec.define_local {
                            " -DLOCAL"
                        } else {
                            ""
                        },
                        if report.spec.sanitize {
                            " (sanitize)"
                        } else {
                            ""
                        }
                    );
                    println!(
                        "Status:    {}{}",
                        if report.ready { "ready" } else { "not built" },
                        report
                            .expected_fingerprint
                            .as_deref()
                            .map(|fp| format!(" (expected {fp})"))
                            .unwrap_or_default()
                    );
                    println!(
                        "Entries:   {} (total {})",
                        report.entries.len(),
                        format_bytes(report.total_size_bytes)
                    );
                    for entry in &report.entries {
                        let valid_str = if entry.valid { "valid" } else { "invalid" };
                        println!(
                            "  - {} [{}] {}",
                            entry.fingerprint,
                            valid_str,
                            format_bytes(entry.size_bytes)
                        );
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
        },
        EnvCommand::Setup {
            editor,
            dir,
            compiler,
            cpp_std,
        } => {
            if cli.read_only {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let target_dir = resolve_target_dir(dir.as_deref(), ws_root.as_deref());
            let mut opts = EditorSetupOptions::new(target_dir);
            opts.target = editor.into_target();
            opts.std = cpp_std.into_std();
            opts.cxx_override = resolve_cxx_override(compiler.as_deref());
            opts.snippets_dir = snippets_dir;

            let report = setup_editor_configs(&opts)?;
            if cli.json {
                let body = json!({
                    "ok": true,
                    "report": report,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string())
                );
            } else {
                println!("Editor setup: {}", report.target_dir);
                if let Some(c) = &report.compiler_path {
                    println!("  compiler: {c}");
                }
                if let Some(g) = &report.gdb_path {
                    println!("  gdb:      {g}");
                }
                if let Some(s) = &report.snippets_dir {
                    println!("  snippets: {s}");
                }
                for f in &report.files {
                    let tag = match f.status {
                        EditorFileStatus::Created => "created",
                        EditorFileStatus::Updated => "updated",
                        EditorFileStatus::Unchanged => "unchanged",
                    };
                    println!("  [{tag:<9}] {}", f.relative_path);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

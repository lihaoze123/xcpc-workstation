//! Phase 11B standalone competitor CLI: `xcpc run`, `xcpc stress`, and `xcpc practice`.
//!
//! All three commands work globally without requiring an XCPC workspace (`open_workspace_optional`).
//! When invoked inside a workspace, they automatically inherit `<workspace>/snippets/` as an
//! include directory, `<workspace>/practice/` as the default practice root (unless overridden in
//! `<data_dir>/prefs.json` or `--dir`), and `prefs.json`'s `cxxOverride`.

use std::collections::{BTreeMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use serde_json::json;
use xcpc_domain::{BundleOptions, BundleResult};
use xcpc_judge::{
    DEFAULT_PRACTICE_CHECKER, DEFAULT_PRACTICE_MEMORY_LIMIT_MB, DEFAULT_PRACTICE_TIME_LIMIT_MS,
    DEFAULT_STRESS_MAX_ITERATIONS, DEFAULT_STRESS_TIMEOUT_SECS, DiffKind, DiffLine,
    PracticeCaseResult, PracticeCaseVerdict, PracticeRunReport, PracticeRunRequest,
    PracticeStressReport, PracticeStressRequest, run_cpp_samples, run_cpp_stress,
};
use xcpc_storage::{
    CompanionListener, DEFAULT_COMPANION_PORT, PracticeConfig, PracticeMeta, PracticeProblemEntry,
    PracticeProblemSpec, Workspace, detect_practice_dir, expand_tilde, ingest_companion_task,
    open_or_create_practice_problem, read_practice_meta, save_hack_to_samples,
    scan_practice_problems,
};

use crate::env_cli::{
    CppStdArg, parse_cli_extra_flags, resolve_compile_for_cli, resolve_cxx_override,
};
use crate::trd_cli::copy_to_clipboard;
use crate::{Cli, Fatal, open_workspace_optional};

#[derive(Args)]
pub(crate) struct RunArgs {
    /// C++ source file to compile and run (defaults to `main.cpp` inside a practice problem dir).
    pub(crate) file: Option<PathBuf>,
    /// Sample directory containing `*.in` / `*.ans` pairs (overrides auto-detection).
    #[arg(long, value_name = "DIR")]
    pub(crate) samples: Option<PathBuf>,
    /// Use samples from a workspace problem (`problems/<slug>/samples/`).
    #[arg(long, value_name = "SLUG")]
    pub(crate) problem: Option<String>,
    /// Checker name (`wcmp`, `ncmp`, `fcmp`, `lcmp`, `rcmp4`, `rcmp6`, `rcmp9`, `yesno`, `nyesno`).
    #[arg(long)]
    pub(crate) checker: Option<String>,
    /// Time limit in milliseconds (overrides `meta.toml` and default 2000 ms).
    #[arg(long = "tl", value_name = "MS")]
    pub(crate) time_limit_ms: Option<u64>,
    /// Memory limit in megabytes (overrides `meta.toml` and default 256 MiB).
    #[arg(long = "ml", value_name = "MB")]
    pub(crate) memory_limit_mb: Option<u64>,
    /// C++ language standard (`c++17`, `c++20`, `c++23`; defaults to `c++20`).
    #[arg(long = "std", value_enum)]
    pub(crate) cpp_std: Option<CppStdArg>,
    /// Explicit C++ compiler path (overrides `prefs.json` `cxxOverride` and `XCPC_CXX`).
    #[arg(long)]
    pub(crate) compiler: Option<PathBuf>,
    /// Compile with AddressSanitizer + UndefinedBehaviorSanitizer.
    #[arg(long)]
    pub(crate) sanitize: bool,
    /// Skip precompiled header (`bits/stdc++.h.gch`) even if available.
    #[arg(long)]
    pub(crate) no_pch: bool,
    /// Disable the `-DLOCAL` preprocessor macro (overrides `meta.toml` and global defaults).
    #[arg(long)]
    pub(crate) no_local: bool,
    /// Additional whitespace-separated compiler flags (overrides `meta.toml` and global defaults).
    #[arg(long, value_name = "FLAGS", allow_hyphen_values = true)]
    pub(crate) flags: Option<String>,
    /// Additional `#include` search directory (repeatable; workspace `snippets/` added automatically).
    #[arg(short = 'I', long = "include-dir", value_name = "DIR")]
    pub(crate) include_dirs: Vec<PathBuf>,
    /// Expand local `#include "..."` directives into a single self-contained C++ file.
    #[arg(long)]
    pub(crate) bundle: bool,
    /// Copy bundled single-file C++ source to the system clipboard (requires `--bundle`).
    #[arg(long)]
    pub(crate) copy: bool,
}

#[derive(Args)]
pub(crate) struct StressArgs {
    /// Solution C++ file (defaults to `<problem_dir>/main.cpp`).
    pub(crate) solution: Option<PathBuf>,
    /// Brute-force reference C++ file (defaults to `<problem_dir>/stress/brute.cpp`).
    pub(crate) brute: Option<PathBuf>,
    /// Random input generator C++ file (defaults to `<problem_dir>/stress/gen.cpp`).
    pub(crate) generator: Option<PathBuf>,
    /// Whitespace-separated arguments passed to the generator before the seed.
    #[arg(long, value_name = "ARGS")]
    pub(crate) args: Option<String>,
    /// Checker name (overrides `meta.toml` and default `wcmp`).
    #[arg(long)]
    pub(crate) checker: Option<String>,
    /// Maximum number of stress iterations (default 100).
    #[arg(long, default_value_t = DEFAULT_STRESS_MAX_ITERATIONS)]
    pub(crate) max_iter: u32,
    /// Wall-clock timeout in seconds (default 30).
    #[arg(long, default_value_t = DEFAULT_STRESS_TIMEOUT_SECS)]
    pub(crate) timeout: u64,
    /// Time limit in milliseconds for solution runs.
    #[arg(long = "tl", value_name = "MS")]
    pub(crate) time_limit_ms: Option<u64>,
    /// Memory limit in megabytes for solution runs.
    #[arg(long = "ml", value_name = "MB")]
    pub(crate) memory_limit_mb: Option<u64>,
    /// C++ language standard (`c++17`, `c++20`, `c++23`; defaults to `c++20`).
    #[arg(long = "std", value_enum)]
    pub(crate) cpp_std: Option<CppStdArg>,
    /// Explicit C++ compiler path (overrides `prefs.json` `cxxOverride` and `XCPC_CXX`).
    #[arg(long)]
    pub(crate) compiler: Option<PathBuf>,
    /// Compile the solution with AddressSanitizer + UndefinedBehaviorSanitizer.
    #[arg(long)]
    pub(crate) sanitize: bool,
    /// Skip precompiled header (`bits/stdc++.h.gch`) even if available.
    #[arg(long)]
    pub(crate) no_pch: bool,
    /// Disable the `-DLOCAL` preprocessor macro (overrides `meta.toml` and global defaults).
    #[arg(long)]
    pub(crate) no_local: bool,
    /// Additional whitespace-separated compiler flags (overrides `meta.toml` and global defaults).
    #[arg(long, value_name = "FLAGS", allow_hyphen_values = true)]
    pub(crate) flags: Option<String>,
    /// Additional `#include` search directory (repeatable; workspace `snippets/` added automatically).
    #[arg(short = 'I', long = "include-dir", value_name = "DIR")]
    pub(crate) include_dirs: Vec<PathBuf>,
    /// Save the captured counterexample to this path or directory (e.g. `hack.in` or `samples/`).
    #[arg(long, value_name = "PATH")]
    pub(crate) save_hack: Option<PathBuf>,
    /// Append the captured counterexample as the next numbered sample in `<problem_dir>/samples/`.
    #[arg(long)]
    pub(crate) save_to_samples: bool,
}

#[derive(Subcommand)]
pub(crate) enum PracticeCommand {
    /// Open or create a self-contained practice problem directory from an OJ URL or short key.
    Open {
        /// OJ problem URL (e.g. Codeforces/AtCoder/Luogu) or key (e.g. `codeforces:1999A`, `vp:icpc/A`).
        target: String,
        /// Override the practice root directory.
        #[arg(long, value_name = "ROOT")]
        dir: Option<PathBuf>,
        /// Optional problem display title.
        #[arg(long)]
        title: Option<String>,
    },
    /// Create a custom single-problem practice directory.
    New {
        /// Problem slug or identifier (e.g. `two-sum` or `P1001`).
        slug: String,
        /// Optional problem display title.
        #[arg(long)]
        title: Option<String>,
        /// Optional platform name (defaults to `custom`).
        #[arg(long)]
        platform: Option<String>,
        /// Override the practice root directory.
        #[arg(long, value_name = "ROOT")]
        dir: Option<PathBuf>,
    },
    /// List practice problem directories grouped by top-level folder.
    List {
        /// Override the practice root directory.
        #[arg(long, value_name = "ROOT")]
        dir: Option<PathBuf>,
        /// Filter to entries under this group or relative path prefix (e.g. `cf` or `cf/1999`).
        #[arg(long)]
        group: Option<String>,
    },
    /// Listen on `127.0.0.1:<port>` for Competitive Companion browser extension payloads.
    Listen {
        /// Local TCP port to bind on `127.0.0.1` (default 10043; pass `0` for ephemeral port).
        #[arg(long, default_value_t = DEFAULT_COMPANION_PORT)]
        port: u16,
        /// Override the practice root directory.
        #[arg(long, value_name = "ROOT")]
        dir: Option<PathBuf>,
        /// Receive a single problem payload and exit cleanly.
        #[arg(long)]
        once: bool,
    },
}

/// Lists a freshly opened problem in 训练 → 做题 as 待做 (inside a workspace; best effort).
fn record_todo(ws: Option<&Workspace>, entry: &PracticeProblemEntry) {
    if entry.meta.platform == "vp" {
        return;
    }
    if let (Some(ws), Some(data_dir)) = (ws, xcpc_sync::default_data_dir())
        && let Err(e) = xcpc_app::practice_bench::record_practice_todo(ws, &data_dir, &entry.meta)
    {
        eprintln!("warning: could not add the problem to 做题: {e}");
    }
}

fn load_practice_config_for_workspace(ws: Option<&Workspace>) -> PracticeConfig {
    let data_dir = xcpc_sync::default_data_dir();
    let base = xcpc_app::prefs::load_practice_config(data_dir.as_deref());
    let Some(ws) = ws else {
        return base;
    };
    if let Ok(Some(profile)) = ws.read_workspace_profile() {
        xcpc_app::workspace_config::merge_practice_config_with_profile(&base, &profile)
    } else {
        base
    }
}

fn apply_3tier_template(config: &mut PracticeConfig, root: &Path) {
    let data_dir = xcpc_sync::default_data_dir();
    let resolved = xcpc_storage::resolve_practice_template(Some(root), data_dir.as_deref());
    config.skeleton_default = resolved.content;
}

fn resolve_practice_root(
    explicit_dir: Option<&Path>,
    config: &PracticeConfig,
    ws_root: Option<&Path>,
) -> PathBuf {
    if let Some(dir) = explicit_dir {
        let raw = dir.to_string_lossy();
        return expand_tilde(&raw);
    }
    config.resolve_root_dir(ws_root)
}

fn collect_include_dirs(user_dirs: &[PathBuf], ws: Option<&Workspace>) -> Vec<PathBuf> {
    let mut dirs = Vec::with_capacity(user_dirs.len() + 1);
    let mut seen = HashSet::new();
    for dir in user_dirs {
        if seen.insert(dir.clone()) {
            dirs.push(dir.clone());
        }
    }
    if let Some(ws) = ws {
        // `#include "snippets.h"` needs the aggregate header up to date before compiling.
        let _ = xcpc_judge::sync_snippets_header_checked(ws, None, None);
        let snippets = ws.root().join("snippets");
        if snippets.is_dir() && seen.insert(snippets.clone()) {
            dirs.push(snippets);
        }
    }
    dirs
}

fn format_memory_kib(kib: u64) -> String {
    if kib >= 1024 {
        format!("{:.1} MiB", kib as f64 / 1024.0)
    } else {
        format!("{kib} KiB")
    }
}

fn print_diff_lines(diff: &[DiffLine]) {
    if diff.is_empty() {
        return;
    }
    println!("    diff (expected vs actual):");
    for line in diff.iter().take(40) {
        match line.kind {
            DiffKind::Equal => {
                let text = line.expected.as_deref().unwrap_or("");
                println!("      = {text}");
            }
            DiffKind::Removed => {
                let text = line.expected.as_deref().unwrap_or("");
                let ln = line
                    .expected_line
                    .map(|n| format!("L{n} "))
                    .unwrap_or_default();
                println!("      - {ln}{text}");
            }
            DiffKind::Added => {
                let text = line.actual.as_deref().unwrap_or("");
                let ln = line
                    .actual_line
                    .map(|n| format!("L{n} "))
                    .unwrap_or_default();
                println!("      + {ln}{text}");
            }
            DiffKind::Changed => {
                let exp = line.expected.as_deref().unwrap_or("");
                let act = line.actual.as_deref().unwrap_or("");
                let exp_ln = line
                    .expected_line
                    .map(|n| format!("L{n} "))
                    .unwrap_or_default();
                let act_ln = line
                    .actual_line
                    .map(|n| format!("L{n} "))
                    .unwrap_or_default();
                println!("      - {exp_ln}{exp}");
                println!("      + {act_ln}{act}");
            }
        }
    }
    if diff.len() > 40 {
        println!("      ... ({} more diff line(s))", diff.len() - 40);
    }
}

fn print_stderr_block(stderr: &str) {
    let trimmed = stderr.trim_end();
    if trimmed.is_empty() {
        return;
    }
    println!("    stderr (isolated debug output):");
    let lines: Vec<&str> = trimmed.lines().collect();
    for line in lines.iter().take(20) {
        println!("      {line}");
    }
    if lines.len() > 20 {
        println!("      ... ({} more line(s))", lines.len() - 20);
    }
}

fn print_case_result(case: &PracticeCaseResult) {
    println!(
        "  [{:<11}] {:<12} {:>5} ms   {}",
        case.verdict.as_str(),
        case.name,
        case.cpu_time_ms,
        format_memory_kib(case.peak_memory_kib),
    );
    if !case.checker_message.trim().is_empty() && !case.verdict.is_ok() {
        println!("    checker: {}", case.checker_message.trim());
    }
    if case.verdict == PracticeCaseVerdict::NoExpected && !case.stdout.trim().is_empty() {
        println!("    stdout:");
        for line in case.stdout.lines().take(20) {
            println!("      {line}");
        }
    }
    if matches!(
        case.verdict,
        PracticeCaseVerdict::WA | PracticeCaseVerdict::PE
    ) {
        print_diff_lines(&case.diff);
    }
    print_stderr_block(&case.stderr);
}

fn write_compile_stderr_human(err: &mut impl std::io::Write, report: &PracticeRunReport) {
    if let Some(compile_err) = &report.compile_error {
        if !compile_err.stderr.trim().is_empty() {
            let _ = writeln!(err, "{}", compile_err.stderr.trim_end());
        } else if !compile_err.diagnostics.is_empty() {
            for d in &compile_err.diagnostics {
                let _ = writeln!(err, "{}: {}", d.severity, d.message);
            }
        }
        return;
    }

    if !report.compile_stderr.trim().is_empty() {
        let _ = writeln!(err, "{}", report.compile_stderr.trim_end());
    }
}

fn print_run_report_human(
    report: &PracticeRunReport,
    bundled_copied: bool,
    bundled_inlined: Option<usize>,
) {
    let compile_status = if report.verdict == PracticeCaseVerdict::CE {
        "CE".to_owned()
    } else {
        let mut tags = Vec::new();
        if report.compile_cache_hit {
            tags.push("cache hit");
        }
        if report.pch_hit {
            tags.push("PCH hit");
        }
        if tags.is_empty() {
            format!("compiled in {} ms", report.compile_time_ms)
        } else {
            format!(
                "compiled in {} ms ({})",
                report.compile_time_ms,
                tags.join(", ")
            )
        }
    };

    println!(
        "{}  {}  {}  {}",
        report.verdict.as_str(),
        report.source_file,
        report.std.flag(),
        compile_status,
    );

    let mut stderr_lock = std::io::stderr().lock();
    write_compile_stderr_human(&mut stderr_lock, report);
    drop(stderr_lock);

    if report.compile_error.is_some() {
        return;
    }

    if report.cases.is_empty() {
        println!("  (no sample cases found; compilation succeeded)");
    } else {
        for case in &report.cases {
            print_case_result(case);
        }
        println!(
            "Summary: {}/{} passed   max {} ms   peak {}",
            report.passed_cases,
            report.total_cases,
            report.max_cpu_time_ms,
            format_memory_kib(report.max_memory_kib),
        );
    }

    if let Some(n) = bundled_inlined {
        if bundled_copied {
            println!("Bundled ({n} file(s) inlined) and copied to clipboard.");
        } else {
            println!("Bundled ({n} file(s) inlined).");
        }
    }
}

/// Standalone local `#include "..."` bundler fallback used when `xcpc run --bundle` is invoked
/// outside any workspace.
fn bundle_standalone_file(path: &Path, include_dirs: &[PathBuf]) -> Result<BundleResult, Fatal> {
    let canonical = std::fs::canonicalize(path).map_err(|e| Fatal {
        code: if e.kind() == std::io::ErrorKind::NotFound {
            "not_found"
        } else {
            "io"
        },
        message: format!("failed to read {}: {e}", path.display()),
        human: None,
        exit_code: 2,
    })?;
    let mut visited = HashSet::new();
    let mut visiting = Vec::new();
    let mut inlined_files = Vec::new();
    let mut out = String::new();

    fn expand_recursive(
        file: &Path,
        include_dirs: &[PathBuf],
        visiting: &mut Vec<PathBuf>,
        visited: &mut HashSet<PathBuf>,
        inlined_files: &mut Vec<String>,
        out: &mut String,
    ) -> Result<(), Fatal> {
        let canon = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        if visited.contains(&canon) {
            return Ok(());
        }
        if visiting.contains(&canon) {
            return Err(Fatal {
                code: "dependency_cycle",
                message: format!("cyclic #include involving {}", canon.display()),
                human: None,
                exit_code: 2,
            });
        }
        let source = std::fs::read_to_string(&canon).map_err(|e| Fatal {
            code: "io",
            message: format!("failed to read {}: {e}", canon.display()),
            human: None,
            exit_code: 2,
        })?;
        visiting.push(canon.clone());
        visited.insert(canon.clone());
        inlined_files.push(canon.display().to_string());

        let parent = canon.parent().map(Path::to_path_buf);
        for line in source.lines() {
            let trimmed = line.trim();
            if trimmed == "#pragma once" {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("#include") {
                let rest = rest.trim();
                if let Some(inner) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                    let mut candidate: Option<PathBuf> = None;
                    if let Some(ref p) = parent {
                        let local = p.join(inner);
                        if local.is_file() {
                            candidate = Some(local);
                        }
                    }
                    if candidate.is_none() {
                        for dir in include_dirs {
                            let alt = dir.join(inner);
                            if alt.is_file() {
                                candidate = Some(alt);
                                break;
                            }
                        }
                    }
                    if let Some(target) = candidate {
                        expand_recursive(
                            &target,
                            include_dirs,
                            visiting,
                            visited,
                            inlined_files,
                            out,
                        )?;
                        continue;
                    }
                }
            }
            out.push_str(line);
            out.push('\n');
        }
        visiting.pop();
        Ok(())
    }

    expand_recursive(
        &canonical,
        include_dirs,
        &mut visiting,
        &mut visited,
        &mut inlined_files,
        &mut out,
    )?;

    Ok(BundleResult {
        code: out,
        system_includes: Vec::new(),
        inlined_files,
        inlined_snippets: Vec::new(),
        edges: Vec::new(),
    })
}

pub(crate) fn run_cpp(cli: &Cli, args: &RunArgs) -> Result<ExitCode, Fatal> {
    if args.copy && !args.bundle {
        return Err(Fatal {
            code: "invalid_arguments",
            message: "`--copy` requires `--bundle`".into(),
            human: Some("`--copy` 需要与 `--bundle` 搭配使用。".into()),
            exit_code: 2,
        });
    }

    let ws = open_workspace_optional(cli)?;
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    let (source_file, practice_dir, meta) = match &args.file {
        Some(path) => {
            let pdir = detect_practice_dir(path).or_else(|| detect_practice_dir(&cwd));
            let meta = pdir.as_deref().and_then(|dir| read_practice_meta(dir).ok());
            (path.clone(), pdir, meta)
        }
        None => {
            let Some(pdir) = detect_practice_dir(&cwd) else {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "no source file specified and no practice problem directory (`meta.toml`) found".into(),
                    human: Some(
                        "未指定源文件，且当前目录不在包含 `meta.toml` 的做题目录中。请传入 `<file.cpp>` 或先进入做题目录。".into(),
                    ),
                    exit_code: 2,
                });
            };
            let meta = read_practice_meta(&pdir).ok();
            let file_name = meta
                .as_ref()
                .map(|m| m.effective_source_file())
                .unwrap_or(xcpc_storage::DEFAULT_PRACTICE_SOURCE_FILE);
            (pdir.join(file_name), Some(pdir), meta)
        }
    };

    let samples_dir = if let Some(slug) = args.problem.as_deref() {
        let Some(ws_ref) = ws.as_ref() else {
            return Err(Fatal {
                code: "no_workspace",
                message: "`--problem` requires an XCPC workspace".into(),
                human: Some("使用 `--problem` 需要位于工作区内或通过 `-w` 指定工作区。".into()),
                exit_code: 2,
            });
        };
        xcpc_domain::check_id(slug).map_err(xcpc_storage::Error::from)?;
        let dir = ws_ref.resolve(&format!("problems/{slug}/samples"))?;
        if !dir.is_dir() {
            return Err(Fatal {
                code: "not_found",
                message: format!("samples directory not found for problem `{slug}`"),
                human: Some(format!("题目「{slug}」下未找到 `samples/` 目录。")),
                exit_code: 2,
            });
        }
        Some(dir)
    } else if let Some(dir) = &args.samples {
        if !dir.is_dir() {
            return Err(Fatal {
                code: "not_found",
                message: format!("samples directory not found: {}", dir.display()),
                human: Some(format!("找不到样例目录：{}", dir.display())),
                exit_code: 2,
            });
        }
        Some(dir.clone())
    } else if let Some(pdir) = practice_dir
        .as_deref()
        .filter(|d| d.join("samples").is_dir())
    {
        Some(pdir.join("samples"))
    } else {
        source_file
            .parent()
            .map(|p| p.join("samples"))
            .filter(|p| p.is_dir())
    };

    let checker = args
        .checker
        .clone()
        .or_else(|| {
            meta.as_ref()
                .map(|m| m.checker.clone())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| DEFAULT_PRACTICE_CHECKER.to_owned());
    let time_limit_ms = args
        .time_limit_ms
        .or_else(|| {
            meta.as_ref()
                .map(|m| u64::from(m.time_limit_ms))
                .filter(|&v| v > 0)
        })
        .unwrap_or(DEFAULT_PRACTICE_TIME_LIMIT_MS);
    let memory_limit_mb = args
        .memory_limit_mb
        .or_else(|| {
            meta.as_ref()
                .map(|m| u64::from(m.memory_limit_mb))
                .filter(|&v| v > 0)
        })
        .unwrap_or(DEFAULT_PRACTICE_MEMORY_LIMIT_MB);

    let include_dirs = collect_include_dirs(&args.include_dirs, ws.as_ref());
    let cli_extra_flags = parse_cli_extra_flags(args.flags.as_deref())?;
    let resolved = resolve_compile_for_cli(
        args.cpp_std.map(CppStdArg::into_std),
        args.no_local,
        cli_extra_flags,
        args.no_pch,
        meta.as_ref(),
    );
    let cxx_override = resolve_cxx_override(args.compiler.as_deref());

    let req = PracticeRunRequest {
        source_file: source_file.clone(),
        samples_dir,
        inline_cases: Vec::new(),
        checker,
        time_limit_ms,
        memory_limit_mb,
        std: resolved.std,
        define_local: resolved.define_local,
        use_pch: resolved.use_pch,
        sanitize: args.sanitize,
        extra_flags: resolved.extra_flags,
        include_dirs: include_dirs.clone(),
        cxx_override,
        cache_dir: None,
        pch_cache_root: None,
        jobs: None,
    };

    let report = run_cpp_samples(&req, None)?;

    let mut bundled: Option<BundleResult> = None;
    let mut bundled_copied = false;
    if args.bundle {
        let bundle_opts = BundleOptions {
            include_dirs: include_dirs
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            compact: false,
            include_boundary_comments: true,
        };
        // `#include "snippets.h"` first: only the snippets it uses, checked by compiling once.
        let snippets = xcpc_judge::bundle_snippets_solution(
            ws.as_ref(),
            &source_file,
            &bundle_opts,
            resolve_cxx_override(args.compiler.as_deref()),
        )?;
        let res = if let Some(b) = snippets {
            if b.all_snippets && !cli.json {
                eprintln!("没认全用到了哪些板子，已展开全部板子。");
            }
            b.result
        } else if let Some(ws_ref) = ws.as_ref() {
            ws_ref.bundle_local_file(&source_file, &bundle_opts)?
        } else {
            bundle_standalone_file(&source_file, &include_dirs)?
        };
        if args.copy {
            copy_to_clipboard(&res.code)?;
            bundled_copied = true;
        }
        bundled = Some(res);
    }

    let ok = report.ok;
    if cli.json {
        let mut body = json!({
            "report": report,
        });
        if let Some(ref b) = bundled
            && let Some(obj) = body.as_object_mut()
        {
            obj.insert(
                "bundled".to_owned(),
                json!({
                    "code": b.code,
                    "system_includes": b.system_includes,
                    "inlined_files": b.inlined_files,
                    "inlined_snippets": b.inlined_snippets,
                    "edges": b.edges,
                    "copied": bundled_copied,
                }),
            );
        }
        return Ok(crate::emit_json_outcome(ok, body));
    }

    print_run_report_human(
        &report,
        bundled_copied,
        bundled.as_ref().map(|b| b.inlined_files.len()),
    );
    if let Some(ref b) = bundled
        && !bundled_copied
    {
        println!("\n{}", b.code);
    }

    Ok(crate::exit_code_for_ok(ok))
}

fn is_samples_dir_target(path: &Path) -> bool {
    path.file_name().and_then(|s| s.to_str()) == Some("samples")
        && (path.is_dir() || path.parent().is_some_and(|p| p.join("meta.toml").is_file()))
}

pub(crate) fn run_stress(cli: &Cli, args: &StressArgs) -> Result<ExitCode, Fatal> {
    if cli.read_only && (args.save_hack.is_some() || args.save_to_samples) {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }

    let ws = open_workspace_optional(cli)?;
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    let practice_dir = args
        .solution
        .as_deref()
        .and_then(detect_practice_dir)
        .or_else(|| detect_practice_dir(&cwd));

    if args.save_to_samples && practice_dir.is_none() {
        return Err(Fatal {
            code: "invalid_arguments",
            message: "`--save-to-samples` requires running inside a practice problem directory (`meta.toml`)".into(),
            human: Some("`--save-to-samples` 需要在包含 `meta.toml` 的做题目录内使用。".into()),
            exit_code: 2,
        });
    }

    let solution = match &args.solution {
        Some(p) => p.clone(),
        None => match &practice_dir {
            Some(pdir) => {
                let file_name = read_practice_meta(pdir)
                    .ok()
                    .map(|m| m.effective_source_file().to_owned())
                    .unwrap_or_else(|| xcpc_storage::DEFAULT_PRACTICE_SOURCE_FILE.to_owned());
                pdir.join(file_name)
            }
            None => {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "missing `<sol.cpp>` (or run inside a practice problem directory)"
                        .into(),
                    human: Some(
                        "请指定 `<sol.cpp>`，或在包含 `meta.toml` 的做题目录中运行。".into(),
                    ),
                    exit_code: 2,
                });
            }
        },
    };
    let brute = match &args.brute {
        Some(p) => p.clone(),
        None => match &practice_dir {
            Some(pdir) => pdir.join("stress").join("brute.cpp"),
            None => {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "missing `<brute.cpp>` (or run inside a practice problem directory)"
                        .into(),
                    human: Some(
                        "请指定 `<brute.cpp>`，或在包含 `meta.toml` 的做题目录中运行。".into(),
                    ),
                    exit_code: 2,
                });
            }
        },
    };
    let generator = match &args.generator {
        Some(p) => p.clone(),
        None => match &practice_dir {
            Some(pdir) => pdir.join("stress").join("gen.cpp"),
            None => {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "missing `<gen.cpp>` (or run inside a practice problem directory)"
                        .into(),
                    human: Some(
                        "请指定 `<gen.cpp>`，或在包含 `meta.toml` 的做题目录中运行。".into(),
                    ),
                    exit_code: 2,
                });
            }
        },
    };

    let meta: Option<PracticeMeta> = practice_dir
        .as_deref()
        .and_then(|dir| read_practice_meta(dir).ok());

    let checker = args
        .checker
        .clone()
        .or_else(|| {
            meta.as_ref()
                .map(|m| m.checker.clone())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| DEFAULT_PRACTICE_CHECKER.to_owned());
    let time_limit_ms = args
        .time_limit_ms
        .or_else(|| {
            meta.as_ref()
                .map(|m| u64::from(m.time_limit_ms))
                .filter(|&v| v > 0)
        })
        .unwrap_or(DEFAULT_PRACTICE_TIME_LIMIT_MS);
    let memory_limit_mb = args
        .memory_limit_mb
        .or_else(|| {
            meta.as_ref()
                .map(|m| u64::from(m.memory_limit_mb))
                .filter(|&v| v > 0)
        })
        .unwrap_or(DEFAULT_PRACTICE_MEMORY_LIMIT_MB);

    let gen_args: Vec<String> = args
        .args
        .as_deref()
        .map(|s| s.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();

    let include_dirs = collect_include_dirs(&args.include_dirs, ws.as_ref());
    let cli_extra_flags = parse_cli_extra_flags(args.flags.as_deref())?;
    let resolved = resolve_compile_for_cli(
        args.cpp_std.map(CppStdArg::into_std),
        args.no_local,
        cli_extra_flags,
        args.no_pch,
        meta.as_ref(),
    );
    let cxx_override = resolve_cxx_override(args.compiler.as_deref());

    // Determine whether to delegate hack saving to `save_hack_to_samples` (numbered `NN.in`/`NN.ans`)
    // or pass `save_hack` directly to `run_cpp_stress`.
    let samples_save_parent: Option<PathBuf> = if args.save_to_samples {
        practice_dir.clone()
    } else if let Some(ref target) = args.save_hack
        && is_samples_dir_target(target)
    {
        target.parent().map(Path::to_path_buf)
    } else {
        None
    };

    let direct_save_hack = if samples_save_parent.is_some() {
        None
    } else {
        args.save_hack.clone()
    };

    let req = PracticeStressRequest {
        solution,
        brute,
        generator,
        gen_args,
        checker,
        max_iterations: args.max_iter,
        timeout_secs: args.timeout,
        time_limit_ms,
        memory_limit_mb,
        std: resolved.std,
        define_local: resolved.define_local,
        use_pch: resolved.use_pch,
        sanitize: args.sanitize,
        extra_flags: resolved.extra_flags,
        include_dirs,
        cxx_override,
        cache_dir: None,
        pch_cache_root: None,
        save_hack: direct_save_hack,
    };

    let mut report: PracticeStressReport = run_cpp_stress(&req, None)?;

    if let Some(parent_dir) = samples_save_parent
        && let Some(ref mut ce) = report.counterexample
    {
        let (in_path, ans_path) = save_hack_to_samples(&parent_dir, &ce.input, &ce.brute_stdout)?;
        ce.saved_input_path = Some(in_path);
        ce.saved_answer_path = Some(ans_path);
    }

    let ok = report.compile_error.is_none() && !report.found_counterexample;
    if cli.json {
        return Ok(crate::emit_json_outcome(ok, json!({ "report": report })));
    }
    print_stress_report_human(&report);
    Ok(crate::exit_code_for_ok(ok))
}

fn print_stress_report_human(report: &PracticeStressReport) {
    if let Some(err) = &report.compile_error {
        println!("CE  stress compilation failed");
        if !err.stderr.trim().is_empty() {
            eprintln!("{}", err.stderr.trim_end());
        }
        return;
    }

    if let Some(ce) = &report.counterexample {
        println!(
            "COUNTEREXAMPLE found on seed {} ({}) after {} iteration(s) in {} ms",
            ce.seed, ce.verdict, report.iterations_run, report.elapsed_ms
        );
        if !ce.checker_message.trim().is_empty() {
            println!("  checker: {}", ce.checker_message.trim());
        }
        if let (Some(in_p), Some(ans_p)) = (&ce.saved_input_path, &ce.saved_answer_path) {
            println!("  saved:   {}  {}", in_p.display(), ans_p.display());
        }
        print_diff_lines(&ce.diff);
        print_stderr_block(&ce.solution_stderr);
    } else if report.timed_out {
        println!(
            "PASSED {} / {} iteration(s) before timeout ({} ms)",
            report.iterations_run, report.max_iterations, report.elapsed_ms
        );
    } else {
        println!(
            "PASSED all {} iteration(s) in {} ms",
            report.iterations_run, report.elapsed_ms
        );
    }
}

fn print_practice_entry_human(verb: &str, entry: &PracticeProblemEntry) {
    let file = entry.source_file.as_str();
    let main_note = if entry.main_cpp_created {
        format!("{file} created")
    } else if entry.has_main_cpp {
        format!("{file} preserved")
    } else {
        format!("no {file}")
    };
    println!("{verb}: {} ({})", entry.meta.title, entry.meta.problem_key);
    println!("  dir:     {}", entry.dir.display());
    println!("  rel:     {}", entry.rel_path);
    println!(
        "  status:  {}   {} sample(s)",
        main_note, entry.sample_count
    );
}

pub(crate) fn run_practice(cli: &Cli, action: &PracticeCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace_optional(cli)?;
    let ws_root = ws.as_ref().map(|w| w.root().to_path_buf());
    let mut config = load_practice_config_for_workspace(ws.as_ref());

    match action {
        PracticeCommand::Open { target, dir, title } => {
            if cli.read_only {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let root = resolve_practice_root(dir.as_deref(), &config, ws_root.as_deref());
            apply_3tier_template(&mut config, &root);
            let spec = PracticeProblemSpec {
                target: target.clone(),
                title: title.clone(),
                ..Default::default()
            };
            let entry = open_or_create_practice_problem(&root, &config, &spec)?;
            record_todo(ws.as_ref(), &entry);
            if cli.json {
                let body = json!({
                    "ok": true,
                    "problem": entry,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string())
                );
            } else {
                let verb = if entry.main_cpp_created {
                    "Created"
                } else {
                    "Opened"
                };
                print_practice_entry_human(verb, &entry);
            }
            Ok(ExitCode::SUCCESS)
        }
        PracticeCommand::New {
            slug,
            title,
            platform,
            dir,
        } => {
            if cli.read_only {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let root = resolve_practice_root(dir.as_deref(), &config, ws_root.as_deref());
            apply_3tier_template(&mut config, &root);
            let target = match platform.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(p) if !slug.contains(':') => format!("{p}:{}", slug.trim()),
                _ => slug.trim().to_owned(),
            };
            let spec = PracticeProblemSpec {
                target,
                title: title.clone(),
                ..Default::default()
            };
            let entry = open_or_create_practice_problem(&root, &config, &spec)?;
            record_todo(ws.as_ref(), &entry);
            if cli.json {
                let body = json!({
                    "ok": true,
                    "problem": entry,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string())
                );
            } else {
                let verb = if entry.main_cpp_created {
                    "Created"
                } else {
                    "Opened"
                };
                print_practice_entry_human(verb, &entry);
            }
            Ok(ExitCode::SUCCESS)
        }
        PracticeCommand::List { dir, group } => {
            let root = resolve_practice_root(dir.as_deref(), &config, ws_root.as_deref());
            let mut entries = scan_practice_problems(&root)?;
            if let Some(prefix) = group.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let normalized = prefix.trim_end_matches('/');
                let slash_prefix = format!("{normalized}/");
                entries.retain(|e| {
                    e.group == normalized
                        || e.rel_path == normalized
                        || e.rel_path.starts_with(&slash_prefix)
                });
            }

            if cli.json {
                let body = json!({
                    "ok": true,
                    "root": root,
                    "problems": entries,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string())
                );
            } else if entries.is_empty() {
                println!("(no practice problems under {})", root.display());
            } else {
                let mut grouped: BTreeMap<&str, Vec<&PracticeProblemEntry>> = BTreeMap::new();
                for entry in &entries {
                    grouped.entry(&entry.group).or_default().push(entry);
                }
                for (grp, items) in grouped {
                    println!("[{grp}]");
                    for item in items {
                        let stress_tag = if item.has_stress { "  [stress]" } else { "" };
                        println!(
                            "  {:<24} {:<24} {} sample(s){}   {}",
                            item.rel_path,
                            item.meta.problem_key,
                            item.sample_count,
                            stress_tag,
                            item.meta.title,
                        );
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PracticeCommand::Listen { port, dir, once } => {
            if cli.read_only {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let root = resolve_practice_root(dir.as_deref(), &config, ws_root.as_deref());
            apply_3tier_template(&mut config, &root);
            let listener = CompanionListener::bind(*port)?;
            let actual_port = listener.local_port();
            eprintln!("Listening on http://127.0.0.1:{actual_port}");
            let _ = std::io::stderr().flush();

            if *once {
                let task = listener.accept_one()?;
                let entry = ingest_companion_task(&root, &config, &task)?;
                if cli.json {
                    let body = json!({
                        "ok": true,
                        "port": actual_port,
                        "problem": entry,
                    });
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string())
                    );
                } else {
                    print_practice_entry_human("Received", &entry);
                }
                return Ok(ExitCode::SUCCESS);
            }

            listener.serve_loop(|task| {
                match ingest_companion_task(&root, &config, &task) {
                    Ok(entry) => {
                        if cli.json {
                            let body = json!({
                                "ok": true,
                                "port": actual_port,
                                "problem": entry,
                            });
                            println!("{body}");
                        } else {
                            print_practice_entry_human("Received", &entry);
                        }
                        let _ = std::io::stdout().flush();
                    }
                    Err(e) => {
                        if cli.json {
                            let body = json!({
                                "ok": false,
                                "error": {
                                    "code": e.code(),
                                    "message": e.to_string(),
                                }
                            });
                            println!("{body}");
                            let _ = std::io::stdout().flush();
                        } else {
                            eprintln!("error: {e}");
                        }
                    }
                }
                true
            })?;

            Ok(ExitCode::SUCCESS)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xcpc_judge::{CompilerKind, CppStd, DetectedCompiler};

    fn sample_report(compile_stderr: &str) -> PracticeRunReport {
        PracticeRunReport {
            source_file: "main.cpp".to_owned(),
            compiler: DetectedCompiler {
                kind: CompilerKind::Gpp,
                name: "g++".to_owned(),
                path: "/usr/bin/g++".to_owned(),
                version: "13.3.0".to_owned(),
                target: "x86_64-linux-gnu".to_owned(),
            },
            std: CppStd::Cpp20,
            define_local: true,
            sanitize: false,
            checker: "wcmp".to_owned(),
            ok: true,
            verdict: PracticeCaseVerdict::AC,
            compile_cache_hit: false,
            pch_hit: false,
            compile_time_ms: 120,
            compile_stderr: compile_stderr.to_owned(),
            compile_error: None,
            total_cases: 1,
            passed_cases: 1,
            max_cpu_time_ms: 10,
            max_memory_kib: 1024,
            cases: Vec::new(),
        }
    }

    #[test]
    fn cli_prints_passing_build_warnings_to_stderr_and_omits_when_clean() {
        let with_warnings = sample_report("main.cpp:4:9: warning: unused variable 'x'\n");
        let mut buf = Vec::new();
        write_compile_stderr_human(&mut buf, &with_warnings);
        assert_eq!(
            String::from_utf8(buf).unwrap(),
            "main.cpp:4:9: warning: unused variable 'x'\n"
        );

        let clean = sample_report("");
        let mut clean_buf = Vec::new();
        write_compile_stderr_human(&mut clean_buf, &clean);
        assert!(clean_buf.is_empty());

        let whitespace_only = sample_report("   \n\t\n");
        let mut ws_buf = Vec::new();
        write_compile_stderr_human(&mut ws_buf, &whitespace_only);
        assert!(ws_buf.is_empty());
    }
}

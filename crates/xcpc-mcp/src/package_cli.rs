//! Local problem package CLI (`xcpc package inspect|init|build|stress|verify-external|adopt`).

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;

use crate::Cli;
use crate::cli_common::{
    Fatal, emit_json_outcome, exit_code_for_ok, open_workspace, write_explicit_file,
};

#[derive(Subcommand)]
pub(crate) enum PackageCommand {
    /// Inspect a local Polygon package (read-only: files, subtasks, freshness, latest report).
    Inspect {
        /// Problem ID (slug under problems/).
        id: String,
    },
    /// Scaffold a local Polygon package (validator, generator, std, validator self-tests) without overwriting existing files.
    Init {
        /// Problem ID (slug under problems/).
        id: String,
        /// Generate functional grader scaffold (`grader/grader.cpp`, `grader/<slug_ident>.h`, functional `std.cpp` and `wa.cpp`).
        #[arg(long)]
        grader: bool,
        /// Also generate `grader/sample_grader.cpp` (requires `--grader`).
        #[arg(long)]
        sample_grader: bool,
        /// Generate interactive problem scaffold (`interactor.cpp` and interactive `std.cpp`).
        #[arg(long)]
        interactive: bool,
        /// Multi-run communication pass count (`>= 2` writes `[package].runs = N`).
        #[arg(long)]
        runs: Option<u32>,
        /// Generate OI `[[subtask]]` scaffold in `problem.toml`.
        #[arg(long)]
        subtasks: bool,
    },
    /// Compile, generate tests, validate, and run solutions against the checker.
    Build {
        /// One or more problem IDs (slugs under problems/).
        #[arg(value_name = "ID", required = true)]
        ids: Vec<String>,
        /// Run full strict acceptance verification (all tests × all solutions, all hard gates).
        #[arg(long, conflicts_with = "sanitize")]
        strict: bool,
        /// Run isolated ASan/UBSan undefined-behavior check across generators, validator, checker, interactor, and expected-AC solutions.
        #[arg(long, conflicts_with = "strict")]
        sanitize: bool,
        /// Subset of tests to run (1-based index, name, or tag; comma-separated or repeatable; debug/sanitize mode).
        #[arg(long, value_delimiter = ',')]
        tests: Vec<String>,
        /// Subset of solution names to run (comma-separated or repeatable; debug/sanitize mode).
        #[arg(long, value_delimiter = ',')]
        solutions: Vec<String>,
        /// Parallel worker count (overrides both tool and solution concurrency).
        #[arg(long, short = 'j')]
        jobs: Option<usize>,
        /// Check under this contest's overridden time and memory limits.
        #[arg(long, value_name = "CONTEST", conflicts_with = "sanitize")]
        contest: Option<String>,
    },
    /// Run bounded differential stress testing against `std` and save the first counterexample to `tests/stress-<n>.in`.
    Stress {
        /// Problem ID (slug under problems/).
        id: String,
        /// Generator name under `generators/<name>.cpp`.
        #[arg(long = "gen")]
        generator: String,
        /// Generator arguments template (`{i}` or `{seed}` replaced by iteration number).
        #[arg(long, default_value = "", allow_hyphen_values = true)]
        args: String,
        /// Target solution names to compare against `std` (comma-separated or repeatable; defaults to all non-main solutions).
        #[arg(long, value_delimiter = ',')]
        solutions: Vec<String>,
        /// Maximum number of iterations.
        #[arg(long, default_value_t = 100)]
        max_iter: u32,
        /// Time budget in seconds.
        #[arg(long, default_value_t = 30)]
        timeout: u64,
    },
    /// Evaluate one or more external `.cpp` files against a problem's built test data without modifying the workspace.
    VerifyExternal {
        /// Problem ID (slug under problems/).
        id: String,
        /// External `.cpp` solution file(s) to evaluate.
        #[arg(value_name = "FILE", required = true)]
        files: Vec<PathBuf>,
        /// Automatically build test data in debug mode if not yet built.
        #[arg(long)]
        auto_build: bool,
        /// Parallel worker count (used when `--auto-build` triggers a build).
        #[arg(long, short = 'j')]
        jobs: Option<usize>,
        /// Also export a Markdown report to this file path.
        #[arg(long)]
        markdown: Option<PathBuf>,
    },
    /// Atomically adopt an external `.cpp` solution into `problems/<id>/solutions/` and register it in `problem.toml`.
    Adopt {
        /// Problem ID (slug under problems/).
        id: String,
        /// External `.cpp` file to adopt.
        file: PathBuf,
        /// Target solution name under `solutions/<name>.cpp` (defaults to file stem).
        #[arg(long)]
        name: Option<String>,
        /// Expected verdict(s) (comma-separated or repeatable, e.g. `AC` or `WA,TLE`; defaults to `AC`).
        #[arg(long, value_delimiter = ',')]
        expect: Vec<String>,
        /// Optional test tag filter(s) (comma-separated or repeatable).
        #[arg(long = "tag", value_delimiter = ',')]
        tags: Vec<String>,
        /// Mark the adopted solution as `main = true`.
        #[arg(long)]
        main: bool,
    },
}

pub(crate) fn external_submissions_ok(
    submissions: &[xcpc_judge::ExternalSubmissionResult],
) -> bool {
    submissions
        .iter()
        .all(|s| s.verdict == xcpc_judge::Verdict::AC && s.compile_error.is_none())
}

pub(crate) fn run_package(cli: &Cli, action: &PackageCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        PackageCommand::Inspect { id } => {
            let insp = xcpc_app::packages::inspect_package(&ws, id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&insp).expect("serializable")
                );
            } else {
                print_package_inspection(&insp);
            }
            Ok(ExitCode::SUCCESS)
        }
        PackageCommand::Init {
            id,
            grader,
            sample_grader,
            interactive,
            runs,
            subtasks,
        } => {
            if *sample_grader && !*grader {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "`--sample-grader` requires `--grader`".to_owned(),
                    human: Some("`--sample-grader` 必须与 `--grader` 配合使用。".to_owned()),
                    exit_code: 2,
                });
            }
            let opts = xcpc_judge::InitPackageOptions {
                interactive: *interactive,
                grader: *grader,
                sample_grader: *sample_grader,
                runs: *runs,
                subtasks: *subtasks,
            };
            let res = xcpc_app::packages::init_package(&ws, id, &opts)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "problem_id": res.problem_id,
                        "created_files": res.created_files,
                        "skipped_files": res.skipped_files,
                        "updated_problem_toml": res.updated_problem_toml,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("已初始化题目「{}」的题目包脚手架", res.problem_id);
                for f in &res.created_files {
                    println!("  新建：{f}");
                }
                for f in &res.skipped_files {
                    println!("  跳过（已存在）：{f}");
                }
                if res.updated_problem_toml {
                    println!("  已更新：problem.toml");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PackageCommand::Build {
            ids,
            strict,
            sanitize,
            tests,
            solutions,
            jobs,
            contest,
        } => {
            if *sanitize {
                let opts = xcpc_judge::SanitizeOptions {
                    tests: tests.clone(),
                    solutions: solutions.clone(),
                    jobs: *jobs,
                    contest: contest.clone(),
                    ..Default::default()
                };
                if ids.len() == 1 {
                    let report = xcpc_app::packages::sanitize_package(&ws, &ids[0], &opts)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).expect("serializable")
                        );
                    } else {
                        print_sanitizer_report(&report);
                    }
                    Ok(exit_code_for_ok(report.ok))
                } else {
                    let report = xcpc_app::packages::sanitize_packages_batch(&ws, ids, &opts)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).expect("serializable")
                        );
                    } else {
                        print_batch_build_report(&report);
                    }
                    Ok(exit_code_for_ok(report.ok))
                }
            } else {
                let opts = xcpc_judge::BuildOptions {
                    mode: if *strict {
                        xcpc_judge::BuildMode::Verify
                    } else {
                        xcpc_judge::BuildMode::Debug
                    },
                    tests: tests.clone(),
                    solutions: solutions.clone(),
                    jobs: *jobs,
                    solution_jobs: *jobs,
                    contest: contest.clone(),
                    ..Default::default()
                };
                if ids.len() == 1 {
                    let report = xcpc_app::packages::build_package(&ws, &ids[0], &opts)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).expect("serializable")
                        );
                    } else {
                        print_build_report(&report);
                    }
                    let passed = if *strict {
                        report.ok && report.verified
                    } else {
                        report.ok
                    };
                    Ok(exit_code_for_ok(passed))
                } else {
                    let report = xcpc_app::packages::build_packages_batch(&ws, ids, &opts)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).expect("serializable")
                        );
                    } else {
                        print_batch_build_report(&report);
                    }
                    Ok(exit_code_for_ok(report.ok))
                }
            }
        }
        PackageCommand::Stress {
            id,
            generator,
            args,
            solutions,
            max_iter,
            timeout,
        } => {
            let opts = xcpc_judge::StressOptions {
                generator: generator.clone(),
                args: args.clone(),
                solutions: solutions.clone(),
                max_iter: *max_iter,
                timeout_secs: *timeout,
                ..Default::default()
            };
            let res = xcpc_app::packages::stress_package(&ws, id, &opts, None)?;
            let ok = !res.found_counterexample;
            if cli.json {
                let value = serde_json::to_value(&res).expect("serializable");
                return Ok(emit_json_outcome(ok, value));
            }
            print_stress_result(&res);
            Ok(exit_code_for_ok(ok))
        }
        PackageCommand::VerifyExternal {
            id,
            files,
            auto_build,
            jobs,
            markdown,
        } => {
            let opts = xcpc_judge::ExternalRunOptions {
                auto_build: *auto_build,
                jobs: *jobs,
                ..Default::default()
            };
            let report = xcpc_app::packages::verify_external_problem(&ws, id, files, &opts)?;
            let md_written = if let Some(path) = markdown {
                let md = xcpc_app::packages::render_external_problem_markdown(&report);
                Some(write_explicit_file(&ws, path, md.as_bytes())?)
            } else {
                None
            };
            let ok = external_submissions_ok(&report.submissions);
            if cli.json {
                let mut value = serde_json::to_value(&report).expect("serializable");
                if let Some(ref p) = md_written {
                    value["markdown"] = json!(p);
                }
                return Ok(emit_json_outcome(ok, value));
            }
            print_external_problem_report(&report, md_written.as_deref());
            Ok(exit_code_for_ok(ok))
        }
        PackageCommand::Adopt {
            id,
            file,
            name,
            expect,
            tags,
            main,
        } => {
            let opts = xcpc_judge::AdoptSolutionOptions {
                name: name.clone(),
                expect: expect.clone(),
                tags: tags.clone(),
                is_main: *main,
            };
            let res = xcpc_app::packages::adopt_external_solution(&ws, id, file, &opts)?;
            if cli.json {
                let mut value = serde_json::to_value(&res).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                println!(
                    "已将验题人代码「{}」加入解法 {}（题目「{}」{}）",
                    res.solution_name,
                    res.dest_rel,
                    res.problem_id,
                    if res.updated_problem_toml {
                        "，已更新 problem.toml"
                    } else {
                        ""
                    }
                );
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn format_score_value(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    }
}

fn print_transcript(tr: &xcpc_judge::InteractionTranscript, indent: &str, max_lines: usize) {
    let mut shown = 0usize;
    for entry in &tr.head {
        if shown >= max_lines {
            break;
        }
        let arrow = match entry.direction {
            xcpc_judge::TranscriptDirection::InteractorToSolution => "→",
            xcpc_judge::TranscriptDirection::SolutionToInteractor => "←",
        };
        let run_prefix = match entry.run {
            Some(r) => format!("[run #{r}] "),
            None => String::new(),
        };
        println!("{indent}{run_prefix}{arrow} {}", entry.text);
        shown += 1;
    }
    if tr.omitted_entries > 0 {
        println!("{indent}...（省略 {} 行交互记录）...", tr.omitted_entries);
    }
    for entry in &tr.tail {
        if shown >= max_lines {
            break;
        }
        let arrow = match entry.direction {
            xcpc_judge::TranscriptDirection::InteractorToSolution => "→",
            xcpc_judge::TranscriptDirection::SolutionToInteractor => "←",
        };
        let run_prefix = match entry.run {
            Some(r) => format!("[run #{r}] "),
            None => String::new(),
        };
        println!("{indent}{run_prefix}{arrow} {}", entry.text);
        shown += 1;
    }
    if !tr.interactor_message.trim().is_empty() {
        println!("{indent}交互器输出：{}", tr.interactor_message.trim());
    }
}

fn print_package_inspection(insp: &xcpc_judge::PackageInspection) {
    let freshness_str = match &insp.freshness {
        xcpc_judge::PackageFreshness::NotAPackage => "仅题面",
        xcpc_judge::PackageFreshness::VerifiedFresh { .. } => "已通过",
        xcpc_judge::PackageFreshness::Stale { .. } => "未检查（改动后还没重新检查）",
        xcpc_judge::PackageFreshness::Unverified { .. } => "未检查",
        xcpc_judge::PackageFreshness::Failed { .. } => "有问题",
    };
    let mut modes = Vec::new();
    if insp.grader.is_some() {
        modes.push("函数实现".to_owned());
    }
    if insp.interactive {
        modes.push("交互题".to_owned());
    }
    if insp.runs > 1 {
        modes.push(format!("多轮 ×{}", insp.runs));
    }
    if !insp.subtasks.is_empty() {
        if let Some(total) = insp.total_score {
            modes.push(format!("子任务（总分 {total}）"));
        } else {
            modes.push(format!("子任务（{} 组）", insp.subtasks.len()));
        }
    }
    let mode_suffix = if modes.is_empty() {
        String::new()
    } else {
        format!("，{}", modes.join("，"))
    };
    println!(
        "题目「{}」：{freshness_str}（评测器：{}{}）",
        insp.problem_id, insp.checker, mode_suffix
    );
    if let Some(ref grader) = insp.files.grader {
        println!("  评测交互库：{grader}");
    }
    if let Some(ref sample_grader) = insp.files.sample_grader {
        println!("  样例交互库：{sample_grader}");
    }
    if !insp.files.grader_headers.is_empty() {
        println!("  头文件：{}", insp.files.grader_headers.join("、"));
    }
    if let Some(ref inter) = insp.files.interactor {
        println!("  交互器：{inter}");
    }
    if let Some(ref val) = insp.files.validator {
        println!("  校验器：{val}");
    }
    if let Some(ref chk) = insp.files.custom_checker {
        println!("  自定义评测器：{chk}");
    }
    println!(
        "  测试点：{} 组，生成器：{} 个，解法：{} 个",
        insp.expanded_tests.len(),
        insp.files.generators.len(),
        insp.solutions.len()
    );

    if !insp.subtasks.is_empty() {
        println!("\n子任务：");
        for st in &insp.subtasks {
            let scoring = match st.scoring {
                xcpc_domain::SubtaskScoring::Min => "全对才得分",
                xcpc_domain::SubtaskScoring::Sum => "按通过比例得分",
            };
            let deps = if st.depends.is_empty() {
                String::new()
            } else {
                format!("，依赖：{}", st.depends.join("、"))
            };
            println!(
                "  #{}：{} 分（{scoring}，{} 组测试点{deps}）",
                st.id, st.score, st.test_count
            );
        }
    }

    if !insp.solutions.is_empty() {
        println!("\n解法配置：");
        for s in &insp.solutions {
            let role = if s.is_main { " [标程]" } else { "" };
            let mut extra = Vec::new();
            if let Some(ref sc) = s.score {
                match sc {
                    xcpc_domain::ScoreExpect::Exact(v) => extra.push(format!("应得分数 {v}")),
                    xcpc_domain::ScoreExpect::Range([lo, hi]) => {
                        extra.push(format!("应得分数 {lo}..={hi}"))
                    }
                }
            }
            if !s.subtasks.is_empty() {
                let parts: Vec<String> = s
                    .subtasks
                    .iter()
                    .map(|(k, v)| match v {
                        xcpc_domain::ExpectVerdict::Single(one) => format!("{k}={one}"),
                        xcpc_domain::ExpectVerdict::Multiple(many) => {
                            format!("{k}={}", many.join("|"))
                        }
                    })
                    .collect();
                extra.push(format!("子任务预期 {{{}}}", parts.join(", ")));
            }
            let extra_str = if extra.is_empty() {
                String::new()
            } else {
                format!("，{}", extra.join("，"))
            };
            println!(
                "  {}{role}（{}）：预期 [{}]{extra_str}",
                s.name,
                s.source_rel,
                s.expected.join("|")
            );
        }
    }

    if !insp.next_steps.is_empty() {
        println!("\n下一步建议：");
        for step in &insp.next_steps {
            println!("  - {step}");
        }
    }
}

fn print_build_report(report: &xcpc_judge::BuildReport) {
    let mode_str = match report.mode {
        xcpc_judge::BuildMode::Debug => "快速调试",
        xcpc_judge::BuildMode::Verify => "检查",
    };
    let status_str = if report.verified {
        "已通过"
    } else if report.ok {
        "通过"
    } else {
        "有问题"
    };
    let mut mode_tags = Vec::new();
    if report.grader.is_some() {
        mode_tags.push("函数实现".to_owned());
    }
    if report.interactive {
        mode_tags.push("交互题".to_owned());
    }
    if report.runs > 1 {
        mode_tags.push(format!("多轮 ×{}", report.runs));
    }
    if !report.subtasks.is_empty() {
        if let Some(total) = report.total_score {
            mode_tags.push(format!("子任务，总分 {total}"));
        } else {
            mode_tags.push(format!("子任务 {} 组", report.subtasks.len()));
        }
    }
    let extra_tags = if mode_tags.is_empty() {
        String::new()
    } else {
        format!("，{}", mode_tags.join("，"))
    };
    println!(
        "题目「{}」：{}（模式：{}{}，评测器：{}{}）",
        report.problem_id,
        status_str,
        mode_str,
        if report.subset { "，局部运行" } else { "" },
        report.checker,
        extra_tags,
    );
    if let Some(ref grader) = report.grader {
        println!("  评测交互库：{grader}");
    }
    if let Some(ref sample_grader) = report.sample_grader {
        println!("  样例交互库：{sample_grader}");
    }
    if !report.grader_headers.is_empty() {
        println!("  头文件：{}", report.grader_headers.join("、"));
    }
    if let Some(ref c) = report.compiler {
        println!("  编译器：{}（{}）", c.name, c.version);
    }

    // Safety margin summary
    let sm = &report.safety_margin;
    let std_sec = sm.std_max_time_ms as f64 / 1000.0;
    let lim_sec = sm.time_limit_ms as f64 / 1000.0;
    let pct = sm.std_time_ratio * 100.0;
    println!(
        "  安全边际：最大输入 {}，标程最慢 {:.3}s / {:.2}s（{:.1}%），峰值内存 {:.1} MiB / {:.0} MiB",
        format_bytes(sm.max_input_bytes),
        std_sec,
        lim_sec,
        pct,
        sm.std_max_memory_kib as f64 / 1024.0,
        sm.memory_limit_kib as f64 / 1024.0,
    );
    if let (Some(ac_sol), Some(ac_ms), Some(tle_sol), Some(tle_ms)) = (
        &sm.slowest_ac_solution,
        sm.slowest_ac_time_ms,
        &sm.fastest_tle_solution,
        sm.fastest_tle_time_ms,
    ) {
        println!(
            "  耗时余量：最慢 AC 解「{ac_sol}」（{:.3}s）对比最快 TLE 错解「{tle_sol}」（{:.3}s）",
            ac_ms as f64 / 1000.0,
            tle_ms as f64 / 1000.0
        );
    }

    if !report.compile_failures.is_empty() {
        println!("\n编译失败：");
        for cf in &report.compile_failures {
            println!("  {}（{}）：", cf.target, cf.source_path);
            for line in cf.stderr.lines().take(20) {
                println!("    {line}");
            }
        }
    }

    if !report.dirty_inputs.is_empty() {
        println!("\n脏输入检查：");
        for d in &report.dirty_inputs {
            let mut flags = Vec::new();
            if d.has_crlf {
                flags.push("CRLF 换行");
            }
            if d.has_bom {
                flags.push("UTF-8 BOM");
            }
            if d.missing_trailing_newline {
                flags.push("缺少末尾换行");
            }
            println!("  {}：{}", d.path, flags.join("、"));
        }
    }

    let failed_self_tests: Vec<_> = report.self_tests.iter().filter(|st| !st.passed).collect();
    if !failed_self_tests.is_empty() {
        println!("\n自测未通过：");
        for st in failed_self_tests {
            let detail = if st.message.trim().is_empty() {
                String::new()
            } else {
                format!(" — {}", st.message.trim())
            };
            println!(
                "  [{}] {}：预期 {}，实际 {}{detail}",
                st.kind, st.name, st.expected, st.actual
            );
        }
    }

    let validator_failures: Vec<_> = report
        .tests
        .iter()
        .filter(|t| t.validator_ok == Some(false))
        .collect();
    if !validator_failures.is_empty() {
        println!("\n校验器未通过：");
        for t in validator_failures {
            let msg = t
                .validator_message
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("校验失败（无详细输出）");
            println!("  #{} {}：{msg}", t.index, t.name);
        }
    }

    if !report.subtasks.is_empty() {
        println!("\n子任务分组：");
        for st in &report.subtasks {
            let scoring = match st.scoring {
                xcpc_domain::SubtaskScoring::Min => "min",
                xcpc_domain::SubtaskScoring::Sum => "sum",
            };
            let deps = if st.depends.is_empty() {
                String::new()
            } else {
                format!("，依赖 [{}]", st.depends.join(", "))
            };
            println!(
                "  #{}：{} 分（{scoring}，{} 组测试点{deps}）",
                st.id, st.score, st.test_count
            );
        }
    }

    if !report.solutions.is_empty() {
        println!("\n解法结果：");
        for s in &report.solutions {
            let mark = if s.matched {
                "符合预期"
            } else {
                "不符预期"
            };
            let role = if s.is_main { " [标程]" } else { "" };
            let score_part = match (s.total_score, s.max_score) {
                (Some(got), Some(max)) => format!("，得分 {}/{max}", format_score_value(got)),
                (Some(got), None) => format!("，得分 {}", format_score_value(got)),
                _ => String::new(),
            };
            println!(
                "  [{mark}] {}{role}：实际 {}，预期 [{}]{score_part}，通过 {}/{}，最慢 {}ms，峰值 {:.1} MiB",
                s.name,
                s.actual_verdict,
                s.expected.join("|"),
                s.passed_tests,
                s.total_tests,
                s.max_time_ms,
                s.max_memory_kib as f64 / 1024.0,
            );
            if !s.subtask_scores.is_empty() {
                let parts: Vec<String> = s
                    .subtask_scores
                    .iter()
                    .map(|ss| {
                        format!(
                            "#{}: {}/{} ({})",
                            ss.subtask_id,
                            format_score_value(ss.score),
                            ss.max_score,
                            ss.verdict
                        )
                    })
                    .collect();
                println!("    子任务得分：{}", parts.join(" | "));
            }
        }
    }

    let failing_cells: Vec<_> = report
        .matrix
        .iter()
        .filter(|c| c.verdict != xcpc_judge::Verdict::AC)
        .collect();
    if !failing_cells.is_empty() {
        println!("\n非 AC 详情（最多显示 20 项）：");
        for c in failing_cells.iter().take(20) {
            let ratio_str = match c.score_ratio {
                Some(r) if r > 0.0 && r < 1.0 => format!("，得分率 {:.0}%", r * 100.0),
                _ => String::new(),
            };
            let detail = if !c.checker_message.is_empty() {
                format!(" — {}", c.checker_message.trim())
            } else if !c.stderr.is_empty() {
                format!(" — {}", c.stderr.lines().next().unwrap_or("").trim())
            } else {
                String::new()
            };
            println!(
                "  #{} {} × {}：{}（{}ms{ratio_str}）{detail}",
                c.test_index, c.test_name, c.solution, c.verdict, c.cpu_time_ms
            );
            if let Some(ref tr) = c.transcript {
                print_transcript(tr, "    ", 12);
            }
        }
    }

    if !report.gates.is_empty() {
        println!("\n检查项：");
        for g in &report.gates {
            let tag = match g.status {
                xcpc_judge::GateStatus::Pass => "通过",
                xcpc_judge::GateStatus::Fail => "有问题",
                xcpc_judge::GateStatus::Warn => "提醒",
                xcpc_judge::GateStatus::Skip => "跳过",
            };
            if let Some(ref file) = g.file {
                println!("  [{tag}] {}：{}（{file}）", g.title, g.message);
            } else {
                println!("  [{tag}] {}：{}", g.title, g.message);
            }
        }
    }

    if !report.repro_commands.is_empty() {
        println!("\n单步复现：");
        for cmd in &report.repro_commands {
            println!("  {cmd}");
        }
    }

    if !report.next_steps.is_empty() {
        println!("\n下一步建议：");
        for step in &report.next_steps {
            println!("  - {step}");
        }
    }
}

fn print_stress_result(res: &xcpc_judge::StressResult) {
    if res.found_counterexample {
        println!(
            "对拍「{}」：第 {} 轮发现反例（耗时 {} ms）",
            res.problem_id, res.iterations_run, res.elapsed_ms
        );
        if let Some(ref grader) = res.grader {
            println!("  评测交互库：{grader}");
        }
        if let Some(seed) = res.seed {
            println!("  种子：{seed}");
        }
        if let Some(ref cmd) = res.gen_cmd {
            println!("  生成命令：{cmd}");
        }
        if let Some(ref path) = res.saved_test_path {
            println!("  已保存反例：{path}");
        }
        if let (Some(sol), Some(v)) = (&res.failing_solution, res.verdict) {
            println!("  失败解法：{sol}（{v}）");
        }
        if let Some(ref msg) = res.checker_message {
            println!("  校验器输出：{}", msg.trim());
        }
        if let Some(ref inp) = res.input_preview {
            println!("--- 输入预览 ---\n{inp}");
        }
        if let Some(ref out) = res.std_output_preview {
            println!("--- 标程输出 ---\n{out}");
        }
        if let Some(ref out) = res.solution_output_preview {
            println!("--- 解法输出 ---\n{out}");
        }
        if let Some(ref tr) = res.transcript {
            println!("--- 交互日志 ---");
            print_transcript(tr, "  ", 20);
        }
    } else {
        println!(
            "对拍「{}」：通过（共 {} 轮，耗时 {} ms，未发现反例）",
            res.problem_id, res.iterations_run, res.elapsed_ms
        );
    }
}

fn print_batch_build_report(report: &xcpc_judge::BatchBuildReport) {
    println!(
        "批量检查完成（共 {} 题，耗时 {} ms）：已通过 {}，有问题 {}，跳过 {}",
        report.total, report.elapsed_ms, report.passed, report.failed, report.skipped
    );
    for item in &report.items {
        let tag = match item.status {
            xcpc_judge::BatchBuildItemStatus::Passed => {
                if item.verified {
                    "已通过"
                } else {
                    "通过"
                }
            }
            xcpc_judge::BatchBuildItemStatus::Failed => "有问题",
            xcpc_judge::BatchBuildItemStatus::Skipped => "跳过",
            xcpc_judge::BatchBuildItemStatus::Error => "有问题",
            xcpc_judge::BatchBuildItemStatus::Cancelled => "已取消",
        };
        if let Some(ref msg) = item.message {
            println!(
                "  [{tag}] {}（{}ms）：{msg}",
                item.problem_id, item.elapsed_ms
            );
        } else {
            println!("  [{tag}] {}（{}ms）", item.problem_id, item.elapsed_ms);
        }
    }
}

fn print_sanitizer_report(report: &xcpc_judge::SanitizerReport) {
    let status_str = match report.status {
        xcpc_judge::SanitizerStatus::Passed => "没有发现内存问题",
        xcpc_judge::SanitizerStatus::Failed => "发现内存问题",
        xcpc_judge::SanitizerStatus::Unsupported => "当前编译器不支持内存检查",
    };
    println!(
        "题目「{}」内存检查：{status_str}{}",
        report.problem_id,
        if report.subset {
            "（局部运行）"
        } else {
            ""
        }
    );
    if let Some(ref c) = report.compiler {
        println!("  编译器：{}（{}）", c.name, c.version);
    }
    if let Some(ref reason) = report.unsupported_reason {
        println!("  不支持原因：{reason}");
    }
    if !report.compile_failures.is_empty() {
        println!("\n编译失败：");
        for cf in &report.compile_failures {
            println!("  {}（{}）：", cf.target, cf.source_path);
            for line in cf.stderr.lines().take(20) {
                println!("    {line}");
            }
        }
    }
    if !report.targets.is_empty() {
        println!("\n检查目标：");
        for t in &report.targets {
            let tag = if t.passed { "通过" } else { "失败" };
            println!(
                "  [{tag}] {}（{}）：运行 {} 次，发现 {} 处异常",
                t.target, t.source_path, t.checked_runs, t.findings_count
            );
        }
    }
    if !report.findings.is_empty() {
        println!("\n发现异常（{} 处）：", report.findings.len());
        for f in &report.findings {
            let test_ctx = match (f.test_index, f.test_name.as_deref()) {
                (Some(idx), Some(name)) => format!("（测试 #{idx} {name}）"),
                (Some(idx), None) => format!("（测试 #{idx}）"),
                _ => String::new(),
            };
            println!("  {}{test_ctx}：{}", f.target, f.summary);
            for frame in f.stack_summary.iter().take(6) {
                println!("    {frame}");
            }
        }
    }
    if !report.diagnostics.is_empty() {
        println!("\n诊断信息：");
        for d in &report.diagnostics {
            println!("  - {d}");
        }
    }
    if !report.next_steps.is_empty() {
        println!("\n下一步建议：");
        for step in &report.next_steps {
            println!("  - {step}");
        }
    }
}

pub(crate) fn print_external_submission_line(s: &xcpc_judge::ExternalSubmissionResult) {
    let prefix = match (&s.tester, &s.problem_label) {
        (Some(t), Some(l)) => format!("{t}/{l}\t"),
        (Some(t), None) => format!("{t}\t"),
        (None, Some(l)) => format!("{l}\t"),
        (None, None) => String::new(),
    };
    let ratio = s
        .ratio_vs_std
        .map(|r| {
            if r >= 2.0 {
                format!("（比标程慢 {r:.1} 倍）")
            } else {
                "（与标程相近）".to_owned()
            }
        })
        .unwrap_or_default();
    let score = match (s.total_score, s.max_score) {
        (Some(got), Some(max)) => format!("，得分 {}/{max}", format_score_value(got)),
        (Some(got), None) => format!("，得分 {}", format_score_value(got)),
        _ => String::new(),
    };
    println!(
        "  {prefix}{}：{}，通过 {}/{}{score}，最慢 {}ms{ratio}",
        s.file_name, s.verdict, s.passed_tests, s.total_tests, s.max_time_ms
    );
    if let Some(ref ce) = s.compile_error {
        if let Some(first_line) = ce.lines().find(|l| !l.trim().is_empty()) {
            println!("    编译错误：{}", first_line.trim());
        }
    } else if let Some(ref ff) = s.first_failure {
        let msg = if ff.message.trim().is_empty() {
            String::new()
        } else {
            format!(" — {}", ff.message.trim())
        };
        println!(
            "    首个失败：#{} {}（{}）{msg}",
            ff.test_index, ff.test_name, ff.verdict
        );
    }
}

fn print_external_problem_report(
    report: &xcpc_judge::ExternalProblemReport,
    markdown_path: Option<&str>,
) {
    println!(
        "题目「{}」验题人代码试跑（共 {} 份）：",
        report.problem_id,
        report.submissions.len()
    );
    for s in &report.submissions {
        print_external_submission_line(s);
    }
    if let Some(path) = markdown_path {
        println!("已导出检查报告：{path}");
    }
}

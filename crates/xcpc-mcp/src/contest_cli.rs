//! Contest composition, overrides, freeze/unfreeze, archive, audit, and external verification CLI.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::json;
use xcpc_convert::publish::Report;
use xcpc_domain::{ContestMetaPatch, DiffKind, LimitsPatch, OverridePatch, Patch};

use crate::Cli;
use crate::cli_common::{
    ConfirmExpect, Fatal, Lang, confirm_or_fail, emit_json_outcome, exit_code_for_ok, flag_patch,
    fonts, open_workspace, print_report, write_explicit_file,
};
use crate::package_cli::{external_submissions_ok, format_bytes, print_external_submission_line};

#[derive(Subcommand)]
pub(crate) enum ContestCommand {
    /// Create or update a contest's ordered problem list (labels A..Z) and metadata.
    Compose {
        /// Contest ID (slug under contests/).
        id: String,
        /// Ordered list of problem IDs (max 26).
        #[arg(value_name = "PROBLEM_ID")]
        problems: Vec<String>,
        /// Contest name.
        #[arg(long)]
        name: Option<String>,
        /// Contest location.
        #[arg(long)]
        location: Option<String>,
        /// Contest date.
        #[arg(long)]
        date: Option<String>,
        /// Cover author line.
        #[arg(long)]
        author: Option<String>,
        /// Contest language.
        #[arg(long)]
        language: Option<Lang>,
        /// Template ID (e.g. olymp-classic, cnoi-classic, or custom templates/<name>.typ).
        #[arg(long)]
        template: Option<String>,
        /// Show cover page (`true` or `false`).
        #[arg(long)]
        cover: Option<bool>,
        /// Start every problem on an odd page (`true` or `false`).
        #[arg(long)]
        blank_pages: Option<bool>,
        /// Show the limits table by default (`true` or `false`).
        #[arg(long)]
        show_metadata: Option<bool>,
    },
    /// Set or clear metadata overrides for one problem inside a contest.
    Override {
        /// Contest ID.
        contest: String,
        /// Problem label (e.g. A, B, C).
        label: String,
        /// Override problem title.
        #[arg(long, conflicts_with = "clear_title")]
        title: Option<String>,
        /// Clear the title override.
        #[arg(long)]
        clear_title: bool,
        /// Override time limit (e.g. "2s").
        #[arg(long, conflicts_with = "clear_time")]
        time: Option<String>,
        /// Clear the time limit override.
        #[arg(long)]
        clear_time: bool,
        /// Override memory limit (e.g. "512MB").
        #[arg(long, conflicts_with = "clear_memory")]
        memory: Option<String>,
        /// Clear the memory limit override.
        #[arg(long)]
        clear_memory: bool,
        /// Override input filename (empty string for standard input).
        #[arg(long, conflicts_with = "clear_input")]
        input: Option<String>,
        /// Clear the input filename override.
        #[arg(long)]
        clear_input: bool,
        /// Override output filename (empty string for standard output).
        #[arg(long, conflicts_with = "clear_output")]
        output: Option<String>,
        /// Clear the output filename override.
        #[arg(long)]
        clear_output: bool,
        /// Override whether to show the limits table (`true` or `false`).
        #[arg(long, conflicts_with = "clear_show_metadata")]
        show_metadata: Option<bool>,
        /// Clear the show-metadata override.
        #[arg(long)]
        clear_show_metadata: bool,
    },
    /// Validate, export snapshot PDFs, and freeze a contest into a read-only archive.
    Freeze {
        /// Contest ID.
        id: String,
        /// Quality gate stage (`ready` or `release`; defaults to `ready`).
        #[arg(long, value_enum, conflicts_with = "strict")]
        stage: Option<FreezeStage>,
        /// Alias for `--stage release` (blocks freezing on readiness audit failures).
        #[arg(long)]
        strict: bool,
    },
    /// List differences between snapshot and library, then unfreeze a contest.
    Unfreeze {
        /// Contest ID.
        id: String,
        /// Skip interactive contest ID confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// Archive a contest (marks it read-only and moves it to the archived section).
    Archive {
        /// Contest ID.
        id: String,
    },
    /// Unarchive a contest, restoring its previous editable/frozen state.
    Unarchive {
        /// Contest ID.
        id: String,
    },
    /// Run a read-only contest readiness audit across all problems in the contest.
    Audit {
        /// Contest ID.
        id: String,
        /// Also export a Markdown audit report to this file path.
        #[arg(long)]
        markdown: Option<PathBuf>,
        /// CI failure policy threshold (`none`, `error`, `warning`); overrides contest and workspace `[audit]` config.
        #[arg(long, value_enum, conflicts_with = "strict")]
        fail_on: Option<AuditFailOnArg>,
        /// Alias for `--fail-on warning` (fail on any error or warning).
        #[arg(long, conflicts_with = "fail_on")]
        strict: bool,
    },
    /// Evaluate a directory of external tester submissions (single-level or `<dir>/<tester>/<prob>.cpp`) against a contest without modifying the workspace.
    VerifyExternal {
        /// Contest ID.
        id: String,
        /// External submissions directory (single-level or 2-level multi-tester layout).
        path: PathBuf,
        /// Automatically build missing test data in debug mode before evaluating.
        #[arg(long)]
        auto_build: bool,
        /// Parallel worker count (used when `--auto-build` triggers a build).
        #[arg(long, short = 'j')]
        jobs: Option<usize>,
        /// Also export a Markdown report to this file path.
        #[arg(long)]
        markdown: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum FreezeStage {
    Ready,
    Release,
}

impl FreezeStage {
    fn into_stage(self) -> xcpc_domain::CheckStage {
        match self {
            FreezeStage::Ready => xcpc_domain::CheckStage::Ready,
            FreezeStage::Release => xcpc_domain::CheckStage::Release,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum AuditFailOnArg {
    None,
    Error,
    Warning,
}

impl From<AuditFailOnArg> for xcpc_domain::AuditFailOn {
    fn from(arg: AuditFailOnArg) -> Self {
        match arg {
            AuditFailOnArg::None => Self::None,
            AuditFailOnArg::Error => Self::Error,
            AuditFailOnArg::Warning => Self::Warning,
        }
    }
}

#[derive(Serialize)]
struct FreezeOutput {
    id: String,
    frozen: bool,
    #[serde(flatten)]
    report: Report,
    outputs: Vec<String>,
}

pub(crate) fn run_contest(cli: &Cli, action: &ContestCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        ContestCommand::Compose {
            id,
            problems,
            name,
            location,
            date,
            author,
            language,
            template,
            cover,
            blank_pages,
            show_metadata,
        } => {
            let patch = ContestMetaPatch {
                name: name.clone(),
                location: location.clone().map_or(Patch::Keep, Patch::Set),
                date: date.clone().map_or(Patch::Keep, Patch::Set),
                author: author.clone().map_or(Patch::Keep, Patch::Set),
                language: language.map(Lang::into_language),
                template: template.clone().map_or(Patch::Keep, Patch::Set),
                show_metadata: *show_metadata,
                cover: cover.map_or(Patch::Keep, Patch::Set),
                blank_pages: *blank_pages,
                ..Default::default()
            };
            let has_patch = patch != ContestMetaPatch::default();
            let contest =
                xcpc_app::library::compose_contest(&ws, id, problems, has_patch.then_some(&patch))?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": contest.id,
                        "dir": contest.dir,
                        "meta": contest.meta,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "composed contest {} ({} problem(s))",
                    contest.id,
                    contest.meta.problems.len()
                );
                for item in &contest.meta.problems {
                    println!("  {}\t{}", item.label, item.id);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ContestCommand::Override {
            contest,
            label,
            title,
            clear_title,
            time,
            clear_time,
            memory,
            clear_memory,
            input,
            clear_input,
            output,
            clear_output,
            show_metadata,
            clear_show_metadata,
        } => {
            let patch = OverridePatch {
                title: flag_patch(title.clone(), *clear_title),
                limits: LimitsPatch {
                    time: flag_patch(time.clone(), *clear_time),
                    memory: flag_patch(memory.clone(), *clear_memory),
                    input: flag_patch(input.clone(), *clear_input),
                    output: flag_patch(output.clone(), *clear_output),
                },
                show_metadata: flag_patch(*show_metadata, *clear_show_metadata),
                ..Default::default()
            };
            let updated = xcpc_app::library::set_contest_override(&ws, contest, label, &patch)?;
            let item = updated.meta.problems.iter().find(|p| p.label == *label);
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": updated.id,
                        "label": label,
                        "item": item,
                        "meta": updated.meta,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("updated overrides for {} {}", updated.id, label);
            }
            Ok(ExitCode::SUCCESS)
        }
        ContestCommand::Freeze { id, stage, strict } => {
            let check_stage = if *strict {
                xcpc_domain::CheckStage::Release
            } else {
                stage
                    .map(FreezeStage::into_stage)
                    .unwrap_or(xcpc_domain::CheckStage::Ready)
            };
            let outcome = xcpc_app::library::freeze_contest(&ws, &fonts(cli), id, check_stage)?;
            let mut report = outcome.report;
            report.ok = outcome.frozen;
            let out = FreezeOutput {
                id: id.clone(),
                frozen: outcome.frozen,
                report,
                outputs: outcome.outputs,
            };
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&out).expect("serializable")
                );
            } else {
                print_report(&out.report, &out.outputs, Some((&ws, id.as_str())));
                if out.frozen {
                    println!("已定稿比赛「{}」", out.id);
                } else {
                    eprintln!("比赛「{}」未能定稿，请先修复上述错误。", out.id);
                }
            }
            Ok(exit_code_for_ok(out.frozen))
        }
        ContestCommand::Unfreeze { id, yes } => {
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let diffs = xcpc_app::library::unfreeze_diff(&ws, id)?;
            if !cli.json {
                if diffs.is_empty() {
                    println!("no differences between snapshot and problem library");
                } else {
                    println!(
                        "differences between snapshot and problem library ({} problem(s)):",
                        diffs.len()
                    );
                    for diff in &diffs {
                        let kinds = diff
                            .kinds
                            .iter()
                            .map(|k| format_diff_kind(*k))
                            .collect::<Vec<_>>()
                            .join(", ");
                        if diff.changed_files.is_empty() {
                            println!("  {} ({}): {}", diff.label, diff.problem_id, kinds);
                        } else {
                            println!(
                                "  {} ({}): {} [{}]",
                                diff.label,
                                diff.problem_id,
                                kinds,
                                diff.changed_files.join(", ")
                            );
                        }
                    }
                }
                let _ = std::io::stdout().flush();
            }

            if !*yes {
                confirm_or_fail(cli, "contest", id, ConfirmExpect::Exact(id))?;
            }

            let contest = xcpc_app::library::unfreeze_contest(&ws, id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": contest.id,
                        "frozen": contest.meta.frozen,
                        "diffs": diffs,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("unfrozen contest {}", contest.id);
            }
            Ok(ExitCode::SUCCESS)
        }
        ContestCommand::Archive { id } => {
            let meta = xcpc_app::library::set_contest_archived(&ws, id, true)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "archived": meta.archived,
                        "frozen": meta.frozen,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("archived contest {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        ContestCommand::Unarchive { id } => {
            let meta = xcpc_app::library::set_contest_archived(&ws, id, false)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "archived": meta.archived,
                        "frozen": meta.frozen,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("unarchived contest {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        ContestCommand::Audit {
            id,
            markdown,
            fail_on,
            strict,
        } => {
            let fail_on_override = if *strict {
                Some(xcpc_domain::AuditFailOn::Warning)
            } else {
                fail_on.map(Into::into)
            };
            let report = xcpc_app::library::audit_contest(&ws, id, fail_on_override)?;
            let md_written = if let Some(path) = markdown {
                let md = xcpc_app::library::render_contest_audit_markdown(&report);
                Some(write_explicit_file(&ws, path, md.as_bytes())?)
            } else {
                None
            };
            if cli.json {
                let mut value = serde_json::to_value(&report).expect("serializable");
                value["ok"] = json!(report.policy_result.passed);
                if let Some(ref p) = md_written {
                    value["markdown"] = json!(p);
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_contest_audit_report(&report, md_written.as_deref());
            }
            Ok(exit_code_for_ok(report.policy_result.passed))
        }
        ContestCommand::VerifyExternal {
            id,
            path,
            auto_build,
            jobs,
            markdown,
        } => {
            let opts = xcpc_judge::ExternalRunOptions {
                auto_build: *auto_build,
                jobs: *jobs,
                ..Default::default()
            };
            let report = xcpc_app::library::verify_external_contest(&ws, id, path, &opts)?;
            let md_written = if let Some(md_path) = markdown {
                let md = xcpc_app::library::render_external_contest_markdown(&report);
                Some(write_explicit_file(&ws, md_path, md.as_bytes())?)
            } else {
                None
            };
            let ok = report.unmatched.is_empty() && external_submissions_ok(&report.submissions);
            if cli.json {
                let mut value = serde_json::to_value(&report).expect("serializable");
                if let Some(ref p) = md_written {
                    value["markdown"] = json!(p);
                }
                return Ok(emit_json_outcome(ok, value));
            }
            print_external_contest_report(&report, md_written.as_deref());
            Ok(exit_code_for_ok(ok))
        }
    }
}

fn print_external_contest_report(
    report: &xcpc_judge::ExternalContestReport,
    markdown_path: Option<&str>,
) {
    let mode = match report.mode {
        xcpc_judge::ExternalContestMode::SingleDirectory => "单目录",
        xcpc_judge::ExternalContestMode::MultiTester => "多位验题人",
    };
    println!(
        "比赛「{}」（{}）验题人代码试跑（{mode}，共 {} 份）：",
        report.contest_id,
        report.contest_title,
        report.submissions.len()
    );
    if !report.testers.is_empty() {
        println!("  验题人：{}", report.testers.join("、"));
    }
    for s in &report.submissions {
        print_external_submission_line(s);
    }
    if !report.unmatched.is_empty() {
        println!("\n未匹配文件（{} 份，已跳过）：", report.unmatched.len());
        for u in &report.unmatched {
            if let Some(ref t) = u.tester {
                println!("  [{t}] {}：{}", u.file_path, u.reason);
            } else {
                println!("  {}：{}", u.file_path, u.reason);
            }
        }
    }
    if let Some(path) = markdown_path {
        println!("已导出检查报告：{path}");
    }
}

fn print_contest_audit_report(
    report: &xcpc_judge::ContestAuditReport,
    markdown_path: Option<&str>,
) {
    let s = &report.summary;
    let unchecked_count = s.stale_count + s.unbuilt_count;
    let ready = if s.ready_for_freeze {
        "可以定稿".to_owned()
    } else if s.failed_count > 0 {
        format!("{} 题有问题", s.failed_count)
    } else if unchecked_count > 0 {
        format!("{unchecked_count} 题未检查")
    } else {
        "存在问题".to_owned()
    };
    println!(
        "比赛「{}」（{}）检查结果：{ready}（共 {} 题：已通过 {} / 未检查 {} / 有问题 {} / 仅题面 {}）",
        report.contest_id,
        report.contest_title,
        s.total_problems,
        s.fresh_count,
        unchecked_count,
        s.failed_count,
        s.statement_only_count
    );
    println!(
        "  检查汇总：问题 {} 项，提醒 {} 项；内存检查：通过 {} / 发现问题 {} / 未检查 {}",
        s.error_risk_count,
        s.warning_risk_count,
        s.sanitizer_passed_count,
        s.sanitizer_failed_count,
        s.sanitizer_not_run_count
    );
    if !report.problems.is_empty() {
        println!("\n逐题总览：");
        println!(
            "  题号\t题目 ID\t状态\t标程耗时占比\t单点最大体积\t独立AC/错解\t内存检查\t题面告警(E/W)"
        );
        for row in &report.problems {
            let ratio = match (row.std_max_time_ms, row.time_limit_ms, row.std_time_ratio) {
                (Some(std_ms), Some(tl_ms), Some(r)) => format!(
                    "{:.2}s/{:.2}s({:.0}%)",
                    std_ms as f64 / 1000.0,
                    tl_ms as f64 / 1000.0,
                    r * 100.0
                ),
                _ => "-".to_owned(),
            };
            let max_file = if row.max_test_file_bytes > 0 {
                format_bytes(row.max_test_file_bytes)
            } else {
                "-".to_owned()
            };
            println!(
                "  {}\t{}\t{}\t{}\t{}\t{}/{}\t{}\t{}/{}",
                row.label,
                row.problem_id,
                row.verification_status.label_zh(),
                ratio,
                max_file,
                row.independent_ac_count,
                row.wrong_solution_count,
                row.sanitizer_status.label_zh(),
                row.lint_error_count,
                row.lint_warning_count,
            );
        }
    }
    if !report.risk_flags.is_empty() {
        println!("\n问题与提醒（{} 项）：", report.risk_flags.len());
        for flag in &report.risk_flags {
            let tag = match flag.level {
                xcpc_judge::AuditRiskLevel::Error => "问题",
                xcpc_judge::AuditRiskLevel::Warning => "提醒",
            };
            println!("  [{tag}] {}", flag.message);
        }
    }
    if !report.next_steps.is_empty() {
        println!("\n下一步建议：");
        for step in &report.next_steps {
            println!("  - {step}");
        }
    }
    if let Some(path) = markdown_path {
        println!("已导出检查报告：{path}");
    }
}

fn format_diff_kind(kind: DiffKind) -> &'static str {
    match kind {
        DiffKind::StatementChanged => "statement changed",
        DiffKind::SamplesChanged => "samples changed",
        DiffKind::EditorialChanged => "editorial changed",
        DiffKind::AssetsChanged => "assets changed",
        DiffKind::AttachmentsChanged => "attachments changed",
        DiffKind::TypstHelpersChanged => "typst helpers changed",
        DiffKind::PackageChanged => "package sources changed",
        DiffKind::MetaChanged => "metadata changed",
        DiffKind::ProblemDeleted => "problem deleted",
    }
}

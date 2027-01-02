//! Import and export CLI (`xcpc import`, `xcpc export`).

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, ValueEnum};
use serde_json::json;
use xcpc_app::packages::{ExportTarget, ImportXcpcOptions, OjFormat, PolygonImportOptions};
use xcpc_convert::publish::Target;

use crate::Cli;
use crate::cli_common::{
    Fatal, exit_code_for_ok, fonts, open_workspace, reject_if_inside_read_only_workspace,
    resolve_data_dir, split_plugin_ref,
};
use crate::package_cli::format_bytes;

#[derive(Args)]
pub(crate) struct ImportArgs {
    /// Importer target: `xcpc`, `polygon`, or `<plugin>:<importer>`.
    pub(crate) target: String,
    /// Input archive or file path(s).
    #[arg(value_name = "FILE", required = true)]
    pub(crate) files: Vec<PathBuf>,
    /// Override target problem slug or contest ID (for `xcpc` / `polygon`).
    #[arg(long)]
    pub(crate) id: Option<String>,
    /// Assign imported problem(s) to this persistent group (for `xcpc` / `polygon`).
    #[arg(long)]
    pub(crate) group: Option<String>,
    /// Disable automatic grouping by contest name for contest imports (`xcpc` / `polygon`).
    #[arg(long)]
    pub(crate) no_auto_group: bool,
}

#[derive(Args)]
pub(crate) struct ExportArgs {
    /// Target format: `xcpc`, `domjudge`, `hydro`, or `<plugin>:<exporter>`.
    pub(crate) format: String,
    /// Export a single `problem`, an entire `contest`, or a batch of `problems`.
    pub(crate) kind: ExportKind,
    /// Problem ID, contest ID, or one or more problem IDs (when kind is `problems`).
    #[arg(value_name = "ID", required = true)]
    pub(crate) ids: Vec<String>,
    /// Output `.zip` path (for single problem or XCPC contest) or directory (for OJ contest / problems / plugin exporter). Defaults under `build/`.
    #[arg(long = "output", alias = "out", short = 'o')]
    pub(crate) out: Option<PathBuf>,
    /// Bypass strict verification check (built testdata is still required; for `domjudge`/`hydro`).
    #[arg(long)]
    pub(crate) force: bool,
    /// Compile statement PDF and pass `pdf_base64` to plugin exporter (`<plugin>:<exporter>`).
    #[arg(long)]
    pub(crate) with_pdf: bool,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum ExportKind {
    Problem,
    Contest,
    Problems,
}

#[derive(Clone, Copy)]
enum ExportFormat {
    Domjudge,
    Hydro,
}

impl ExportFormat {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "domjudge" | "dj" => Some(ExportFormat::Domjudge),
            "hydro" | "hydrooj" => Some(ExportFormat::Hydro),
            _ => None,
        }
    }

    fn into_oj_format(self) -> OjFormat {
        match self {
            ExportFormat::Domjudge => OjFormat::Domjudge,
            ExportFormat::Hydro => OjFormat::Hydro,
        }
    }
}

pub(crate) fn run_import(cli: &Cli, args: &ImportArgs) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    if args.target.eq_ignore_ascii_case("xcpc") {
        if args.files.len() != 1 {
            return Err(Fatal {
                code: "invalid_arguments",
                message: "expected exactly one XCPC `.zip` archive path".to_owned(),
                human: Some("`import xcpc` 需要且仅需要一个 `.zip` 归档路径。".to_owned()),
                exit_code: 2,
            });
        }
        let opts = ImportXcpcOptions {
            target_id: args.id.clone(),
            group: args.group.clone(),
            no_auto_group: args.no_auto_group,
            ..Default::default()
        };
        let res = xcpc_app::packages::import_xcpc_package(&ws, &args.files[0], &opts)?;
        if cli.json {
            let mut value = serde_json::to_value(&res).expect("serializable");
            value["ok"] = json!(true);
            println!(
                "{}",
                serde_json::to_string_pretty(&value).expect("serializable")
            );
        } else {
            print_xcpc_import_result(&res);
        }
        return Ok(ExitCode::SUCCESS);
    }
    if args.target.eq_ignore_ascii_case("polygon") {
        if args.files.len() != 1 {
            return Err(Fatal {
                code: "invalid_arguments",
                message: "expected exactly one Polygon `.zip` archive path".to_owned(),
                human: Some("`import polygon` 需要且仅需要一个 `.zip` 归档路径。".to_owned()),
                exit_code: 2,
            });
        }
        let opts = PolygonImportOptions {
            target_id: args.id.clone(),
            group: args.group.clone(),
            no_auto_group: args.no_auto_group,
            ..Default::default()
        };
        let res = xcpc_app::packages::import_polygon(&ws, &args.files[0], &opts)?;
        if cli.json {
            let mut value = serde_json::to_value(&res).expect("serializable");
            value["ok"] = json!(true);
            println!(
                "{}",
                serde_json::to_string_pretty(&value).expect("serializable")
            );
        } else {
            print_polygon_import_result(&res);
        }
        return Ok(ExitCode::SUCCESS);
    }

    let (plugin_id, importer_id) = split_plugin_ref(&args.target, "importer")?;
    let data_dir = resolve_data_dir()?;
    let report = xcpc_app::plugins::run_plugin_importer(
        &ws,
        &data_dir,
        plugin_id,
        importer_id,
        &args.files,
    )?;

    if cli.json {
        let mut value = serde_json::to_value(&report).expect("serializable");
        value["ok"] = json!(true);
        value["plugin_id"] = json!(plugin_id);
        value["importer_id"] = json!(importer_id);
        println!(
            "{}",
            serde_json::to_string_pretty(&value).expect("serializable")
        );
    } else {
        println!(
            "imported {} via {plugin_id}:{importer_id}: created={} skipped={}",
            report.kind,
            report.created_ids.len(),
            report.skipped_ids.len()
        );
        for cid in &report.created_ids {
            println!("  + {cid}");
        }
        for sid in &report.skipped_ids {
            println!("  = {sid} (skipped)");
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn run_export(cli: &Cli, args: &ExportArgs) -> Result<ExitCode, Fatal> {
    if args.format.eq_ignore_ascii_case("xcpc") {
        let ws = open_workspace(cli)?;
        match &args.out {
            Some(path) => reject_if_inside_read_only_workspace(&ws, path)?,
            None if ws.is_read_only() => return Err(xcpc_storage::Error::ReadOnly.into()),
            None => {}
        }
        return match args.kind {
            ExportKind::Problem | ExportKind::Contest => {
                if args.ids.len() != 1 {
                    return Err(Fatal {
                        code: "invalid_arguments",
                        message: "expected exactly one ID for `export problem` / `export contest`"
                            .to_owned(),
                        human: Some(
                            "`export problem` 或 `export contest` 只能指定一个 ID；批量导出请使用 `export xcpc problems <ID>...`。"
                                .to_owned(),
                        ),
                        exit_code: 2,
                    });
                }
                let id = &args.ids[0];
                let target = match args.kind {
                    ExportKind::Problem => ExportTarget::Problem(id.clone()),
                    ExportKind::Contest => ExportTarget::Contest(id.clone()),
                    ExportKind::Problems => unreachable!(),
                };
                let res =
                    xcpc_app::packages::export_xcpc_package(&ws, &target, args.out.as_deref())?;
                if cli.json {
                    let mut value = serde_json::to_value(&res).expect("serializable");
                    value["ok"] = json!(true);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&value).expect("serializable")
                    );
                } else {
                    print_export_xcpc_result(&res);
                }
                Ok(ExitCode::SUCCESS)
            }
            ExportKind::Problems => {
                let res = xcpc_app::packages::export_xcpc_packages_batch(
                    &ws,
                    &args.ids,
                    args.out.as_deref(),
                )?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&res).expect("serializable")
                    );
                } else {
                    print_batch_export_xcpc_result(&res);
                }
                Ok(exit_code_for_ok(res.ok))
            }
        };
    }

    if let Some(oj_fmt) = ExportFormat::parse(&args.format) {
        let ws = open_workspace(cli)?;
        match &args.out {
            Some(path) => reject_if_inside_read_only_workspace(&ws, path)?,
            None if ws.is_read_only() => return Err(xcpc_storage::Error::ReadOnly.into()),
            None => {}
        }
        let oj_format = oj_fmt.into_oj_format();
        let data_dir = resolve_data_dir().ok();
        return match args.kind {
            ExportKind::Problem | ExportKind::Contest => {
                if args.ids.len() != 1 {
                    return Err(Fatal {
                        code: "invalid_arguments",
                        message: "expected exactly one ID for `export problem` / `export contest`"
                            .to_owned(),
                        human: Some(
                            "`export problem` 或 `export contest` 只能指定一个 ID；批量导出请使用 `export <format> problems <ID>...`。"
                                .to_owned(),
                        ),
                        exit_code: 2,
                    });
                }
                let id = &args.ids[0];
                let target = match args.kind {
                    ExportKind::Problem => ExportTarget::Problem(id.clone()),
                    ExportKind::Contest => ExportTarget::Contest(id.clone()),
                    ExportKind::Problems => unreachable!(),
                };
                let res = xcpc_app::packages::export_oj_package(
                    &ws,
                    data_dir.as_deref(),
                    &target,
                    oj_format,
                    args.out.as_deref(),
                    args.force,
                    Some(fonts(cli)),
                )?;
                if cli.json {
                    let mut value = serde_json::to_value(&res).expect("serializable");
                    value["ok"] = json!(true);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&value).expect("serializable")
                    );
                } else {
                    print_export_oj_result(&res);
                }
                Ok(ExitCode::SUCCESS)
            }
            ExportKind::Problems => {
                let res = xcpc_app::packages::export_oj_packages_batch(
                    &ws,
                    data_dir.as_deref(),
                    &args.ids,
                    oj_format,
                    args.out.as_deref(),
                    args.force,
                    Some(fonts(cli)),
                )?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&res).expect("serializable")
                    );
                } else {
                    print_batch_export_oj_result(&res);
                }
                Ok(exit_code_for_ok(res.ok))
            }
        };
    }

    let (plugin_id, exporter_id) = split_plugin_ref(&args.format, "exporter")?;
    if matches!(args.kind, ExportKind::Problems) || args.ids.len() != 1 {
        return Err(Fatal {
            code: "invalid_arguments",
            message: "plugin exporter expects `export <plugin>:<exporter> <problem|contest> <id>`"
                .to_owned(),
            human: Some(
                "插件导出格式为 `xcpc export <plugin>:<exporter> <problem|contest> <id>`。"
                    .to_owned(),
            ),
            exit_code: 2,
        });
    }
    let id = &args.ids[0];
    let ws = open_workspace(cli)?;
    let out_dir = args
        .out
        .clone()
        .unwrap_or_else(|| ws.root().join("build").join("exports"));
    reject_if_inside_read_only_workspace(&ws, &out_dir)?;

    let pdf = if args.with_pdf {
        let target = match args.kind {
            ExportKind::Problem => Target::Problem(id.clone()),
            ExportKind::Contest => Target::Contest(id.clone()),
            ExportKind::Problems => unreachable!(),
        };
        let encoded = xcpc_app::publish::compile_export_pdf_base64(&ws, &fonts(cli), &target)
            .map_err(|err| match err {
                xcpc_app::publish::ExportPdfError::CompileFailed => Fatal {
                    code: "pdf_compile_failed",
                    message: "failed to compile statement PDF for export".to_owned(),
                    human: Some(
                        "导出时编译题面 PDF 失败，请先使用 `xcpc check` 排查错误。".to_owned(),
                    ),
                    exit_code: 1,
                },
                xcpc_app::publish::ExportPdfError::Other(e) => e.into(),
            })?;
        xcpc_app::plugins::ExportPdfSource::Provided(encoded)
    } else {
        xcpc_app::plugins::ExportPdfSource::None
    };

    let ctx = match args.kind {
        ExportKind::Problem => xcpc_app::plugins::build_problem_export_context(&ws, id, pdf)?,
        ExportKind::Contest => xcpc_app::plugins::build_contest_export_context(&ws, id, pdf)?,
        ExportKind::Problems => unreachable!(),
    };

    let data_dir = resolve_data_dir()?;
    let output = xcpc_app::plugins::run_plugin_exporter(&data_dir, plugin_id, exporter_id, &ctx)?;
    let written = xcpc_app::plugins::write_plugin_export_output(&ws, &output, &out_dir)?;

    if cli.json {
        let files: Vec<String> = written.iter().map(|p| p.display().to_string()).collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "plugin_id": plugin_id,
                "exporter_id": exporter_id,
                "kind": ctx.kind,
                "id": ctx.id,
                "out_dir": out_dir.display().to_string(),
                "files": files,
                "summary": output.summary,
            }))
            .expect("serializable")
        );
    } else {
        if let Some(ref summary) = output.summary {
            println!("{summary}");
        }
        println!(
            "exported {} {} via {plugin_id}:{exporter_id} ({} file(s))",
            ctx.kind,
            ctx.id,
            written.len()
        );
        for p in &written {
            println!("  wrote {}", p.display());
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn print_polygon_import_result(res: &xcpc_app::packages::PolygonImportResult) {
    match res.kind {
        xcpc_app::packages::PolygonImportKind::Problem => {
            if let Some(p) = res.problems.first() {
                println!("已导入题目「{}」（{}）", p.id, p.title);
                let mut extras = Vec::new();
                if p.has_interactor {
                    extras.push("交互题".to_owned());
                }
                if let Some(r) = p.runs.filter(|&r| r > 1) {
                    extras.push(format!("多轮 ×{r}"));
                }
                if p.subtasks_count > 0 {
                    extras.push(format!("子任务 {} 个", p.subtasks_count));
                }
                let extra_str = if extras.is_empty() {
                    String::new()
                } else {
                    format!("，{}", extras.join("，"))
                };
                println!(
                    "  样例 {} 组，测试点 {} 组，生成器 {} 个，解法 {} 个，校验器：{}{extra_str}",
                    p.samples_count,
                    p.tests_count,
                    p.generators_count,
                    p.solutions_count,
                    p.checker
                );
            } else {
                println!("已导入题目（共 0 道）");
            }
        }
        xcpc_app::packages::PolygonImportKind::Contest => {
            let cid = res.contest_id.as_deref().unwrap_or("-");
            println!("已导入比赛「{cid}」（共 {} 道题）：", res.problems.len());
            for p in &res.problems {
                let label = p.label.as_deref().unwrap_or("-");
                println!(
                    "  {label}\t{}\t{}（样例 {}，测试点 {}）",
                    p.id, p.title, p.samples_count, p.tests_count
                );
            }
        }
    }
    if let Some(ref g) = res.group {
        println!("  分组：{g}");
    }
    print_package_warnings(&res.warnings);
}

fn print_xcpc_import_result(res: &xcpc_app::packages::ImportXcpcResult) {
    match res.kind {
        xcpc_app::packages::XcpcPackageKind::Problem => {
            if let Some(p) = res.problems.first() {
                println!(
                    "已导入 XCPC 题目「{}」（{}）：样例 {}，测试 {}，生成器 {}，解法 {}，Checker {}",
                    p.title,
                    p.id,
                    p.samples_count,
                    p.tests_count,
                    p.generators_count,
                    p.solutions_count,
                    p.checker
                );
            }
        }
        xcpc_app::packages::XcpcPackageKind::Contest => {
            println!(
                "已导入 XCPC 比赛「{}」（共 {} 题）：",
                res.contest_id.as_deref().unwrap_or(""),
                res.problems.len()
            );
            for p in &res.problems {
                let label = p.label.as_deref().unwrap_or("-");
                println!("  {label}\t{}\t{}", p.id, p.title);
            }
        }
    }
    if let Some(ref g) = res.group {
        println!("  分组：{g}");
    }
    print_package_warnings(&res.warnings);
}

fn print_export_xcpc_result(res: &xcpc_app::packages::ExportXcpcResult) {
    for a in &res.artifacts {
        match a.kind {
            xcpc_app::packages::XcpcPackageKind::Problem => {
                println!(
                    "已导出 XCPC 题目包：{} -> {}（{} 个文件，{}）",
                    a.id,
                    a.zip_path,
                    a.files_count,
                    format_bytes(a.size_bytes),
                );
            }
            xcpc_app::packages::XcpcPackageKind::Contest => {
                println!(
                    "已导出 XCPC 比赛包：{} -> {}（{} 道题，{} 个文件，{}）",
                    a.id,
                    a.zip_path,
                    a.problems_count,
                    a.files_count,
                    format_bytes(a.size_bytes),
                );
            }
        }
    }
    print_package_warnings(&res.warnings);
}

fn print_batch_export_xcpc_result(res: &xcpc_app::packages::BatchExportXcpcResult) {
    println!(
        "批量导出 XCPC 题目包（输出目录：{}）：已导出 {}，失败 {}",
        res.output_dir, res.exported, res.failed
    );
    for item in &res.items {
        match item.status {
            xcpc_app::packages::BatchExportItemStatus::Exported => {
                println!(
                    "  [导出] {} -> {}（{}）",
                    item.problem_id,
                    item.zip_path.as_deref().unwrap_or("-"),
                    format_bytes(item.size_bytes.unwrap_or(0)),
                );
            }
            xcpc_app::packages::BatchExportItemStatus::Skipped => {
                println!(
                    "  [跳过] {}：{}",
                    item.problem_id,
                    item.message
                        .as_deref()
                        .or(item.code.as_deref())
                        .unwrap_or("已跳过")
                );
            }
            xcpc_app::packages::BatchExportItemStatus::Failed => {
                println!(
                    "  [失败] {}：{}",
                    item.problem_id,
                    item.message
                        .as_deref()
                        .or(item.code.as_deref())
                        .unwrap_or("导出失败")
                );
            }
            xcpc_app::packages::BatchExportItemStatus::Cancelled => {
                println!("  [取消] {}", item.problem_id);
            }
        }
    }
    print_package_warnings(&res.warnings);
}

fn print_batch_export_oj_result(res: &xcpc_app::packages::BatchExportOjResult) {
    let format_label = match res.format {
        xcpc_app::packages::OjFormat::Domjudge => "DOMjudge",
        xcpc_app::packages::OjFormat::Hydro => "Hydro",
    };
    println!(
        "批量导出 {format_label} 题目包（输出目录：{}）：已导出 {}，跳过 {}，失败 {}",
        res.output_dir, res.exported, res.skipped, res.failed
    );
    for item in &res.items {
        match item.status {
            xcpc_app::packages::BatchExportItemStatus::Exported => {
                let forced = if item.forced { " [强制导出]" } else { "" };
                println!(
                    "  [导出] {} -> {}（样例 {}，测试点 {}，{}）{forced}",
                    item.problem_id,
                    item.zip_path.as_deref().unwrap_or("-"),
                    item.sample_count,
                    item.secret_count,
                    format_bytes(item.size_bytes.unwrap_or(0)),
                );
            }
            xcpc_app::packages::BatchExportItemStatus::Skipped => {
                println!(
                    "  [跳过] {}：{}",
                    item.problem_id,
                    item.message
                        .as_deref()
                        .or(item.code.as_deref())
                        .unwrap_or("已跳过")
                );
            }
            xcpc_app::packages::BatchExportItemStatus::Failed => {
                println!(
                    "  [失败] {}：{}",
                    item.problem_id,
                    item.message
                        .as_deref()
                        .or(item.code.as_deref())
                        .unwrap_or("导出失败")
                );
            }
            xcpc_app::packages::BatchExportItemStatus::Cancelled => {
                println!("  [取消] {}", item.problem_id);
            }
        }
    }
    print_package_warnings(&res.warnings);
}

fn print_export_oj_result(res: &xcpc_app::packages::ExportOjResult) {
    let format_label = match res.format {
        xcpc_app::packages::OjFormat::Domjudge => "DOMjudge",
        xcpc_app::packages::OjFormat::Hydro => "Hydro",
    };
    println!(
        "已导出 {format_label} 题目包（共 {} 个）：",
        res.artifacts.len()
    );
    for a in &res.artifacts {
        let forced = if a.forced { " [强制导出]" } else { "" };
        if let Some(ref label) = a.label {
            println!(
                "  {label}\t{} -> {}（样例 {}，测试点 {}，{}）{forced}",
                a.problem_id,
                a.zip_path,
                a.sample_count,
                a.secret_count,
                format_bytes(a.size_bytes),
            );
        } else {
            println!(
                "  {} -> {}（样例 {}，测试点 {}，{}）{forced}",
                a.problem_id,
                a.zip_path,
                a.sample_count,
                a.secret_count,
                format_bytes(a.size_bytes),
            );
        }
    }
    print_package_warnings(&res.warnings);
}

fn print_package_warnings(warnings: &[xcpc_app::packages::PackageWarning]) {
    if warnings.is_empty() {
        return;
    }
    println!("警告（{} 条）：", warnings.len());
    for w in warnings {
        if let Some(ref path) = w.path {
            println!("  [{}] {}（{path}）", w.code, w.message);
        } else {
            println!("  [{}] {}", w.code, w.message);
        }
    }
}

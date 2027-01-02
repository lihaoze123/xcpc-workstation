//! Problem package judging, stress testing, contest auditing, and Polygon/OJ/XCPC import/export tools.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Map, Value, json};

use super::args::{
    ToolErr, fail, is_supported_source_path, opt_bool, opt_str, opt_str_vec, opt_u32,
    reject_unknown_keys, req_str, req_str_vec, structured,
};
use super::{ToolCallOutcome, ToolDispatcher};

impl ToolDispatcher {
    pub(crate) fn tool_inspect_package(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["id"], "inspect_package")
            .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let insp = xcpc_app::packages::inspect_package(&self.ws, &id)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&insp).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_inspect_test_case(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &["id", "test", "head_lines", "tail_lines"],
            "inspect_test_case",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let selector = match args.get("test") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) if n.as_u64().is_some() => n.as_u64().unwrap().to_string(),
            _ => {
                return Err(fail(
                    "invalid_arguments",
                    "`test` is required and must be a test name or 1-based index",
                ));
            }
        };
        let head_lines = opt_u32(args, "head_lines")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(20) as usize;
        let tail_lines = opt_u32(args, "tail_lines")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(20) as usize;
        let preview =
            xcpc_app::packages::inspect_test_case(&self.ws, &id, &selector, head_lines, tail_lines)
                .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&preview).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_init_package(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &[
                "id",
                "grader",
                "sample_grader",
                "interactive",
                "runs",
                "subtasks",
            ],
            "init_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let grader = opt_bool(args, "grader")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let sample_grader = opt_bool(args, "sample_grader")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        if sample_grader && !grader {
            return Err(fail(
                "invalid_arguments",
                "`sample_grader` requires `grader: true`",
            ));
        }
        let interactive = opt_bool(args, "interactive")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let runs = opt_u32(args, "runs").map_err(|m| fail("invalid_arguments", m))?;
        let subtasks = opt_bool(args, "subtasks")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let opts = xcpc_judge::InitPackageOptions {
            interactive,
            grader,
            sample_grader,
            runs,
            subtasks,
        };
        let res = xcpc_app::packages::init_package(&self.ws, &id, &opts).map_err(|e| {
            if e.code() == "not_found" {
                fail(
                    "not_found",
                    format!(
                        "problem {id:?} does not exist yet (problems/{id}/problem.toml not found). \
                         Call `write_problem` first to create `problem.toml` (with `title` and `[limits]`), \
                         `statement.md`, and `samples/`, then call `init_package`."
                    ),
                )
            } else {
                fail(e.code(), e.to_string())
            }
        })?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_build_package(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["id", "mode", "tests", "solutions", "jobs", "contest"],
            "build_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let mode_raw = opt_str(args, "mode").map_err(|m| fail("invalid_arguments", m))?;
        let tests = opt_str_vec(args, "tests").map_err(|m| fail("invalid_arguments", m))?;
        let solutions = opt_str_vec(args, "solutions").map_err(|m| fail("invalid_arguments", m))?;
        let jobs = opt_u32(args, "jobs")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|n| n.max(1) as usize);
        let contest = opt_str(args, "contest").map_err(|m| fail("invalid_arguments", m))?;

        if mode_raw.as_deref() == Some("sanitize") {
            let opts = xcpc_judge::SanitizeOptions {
                tests,
                solutions,
                jobs,
                ..Default::default()
            };
            let report = xcpc_app::packages::sanitize_package(&self.ws, &id, &opts)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            return Ok(structured(
                serde_json::to_value(&report).expect("serializable"),
            ));
        }

        let mode = match mode_raw.as_deref() {
            None | Some("debug") => xcpc_judge::BuildMode::Debug,
            Some("verify") => xcpc_judge::BuildMode::Verify,
            Some(other) => {
                return Err(fail(
                    "invalid_arguments",
                    format!(
                        "unknown mode {other:?}: expected \"debug\", \"verify\", or \"sanitize\""
                    ),
                ));
            }
        };

        let opts = xcpc_judge::BuildOptions {
            mode,
            tests,
            solutions,
            jobs,
            solution_jobs: jobs,
            contest,
            ..Default::default()
        };
        let report = xcpc_app::packages::build_package(&self.ws, &id, &opts)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(
            serde_json::to_value(&report).expect("serializable"),
        ))
    }

    pub(crate) fn tool_audit_contest(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["id", "fail_on", "strict"], "audit_contest")
            .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let fail_on = match opt_str(args, "fail_on").map_err(|m| fail("invalid_arguments", m))? {
            Some(s) => Some(
                s.parse::<xcpc_domain::AuditFailOn>()
                    .map_err(|m| fail("invalid_arguments", m))?,
            ),
            None => None,
        };
        let strict = opt_bool(args, "strict")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        if strict && fail_on.is_some() {
            return Err(fail(
                "invalid_arguments",
                "`strict` cannot be combined with `fail_on`",
            ));
        }
        let fail_on_override = if strict {
            Some(xcpc_domain::AuditFailOn::Warning)
        } else {
            fail_on
        };
        let report = xcpc_app::library::audit_contest(&self.ws, &id, fail_on_override)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&report).expect("serializable");
        value["ok"] = json!(report.policy_result.passed);
        Ok(structured(value))
    }

    pub(crate) fn tool_run_external_solution(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &["target", "id", "path", "paths", "auto_build", "jobs"],
            "run_external_solution",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let target = req_str(args, "target").map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let auto_build = opt_bool(args, "auto_build")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        if auto_build && self.ws.is_read_only() {
            return Err(fail(
                "read_only",
                "cannot auto-build problem packages when the workspace is open read-only",
            ));
        }
        let jobs = opt_u32(args, "jobs")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|n| n.max(1) as usize);
        let opts = xcpc_judge::ExternalRunOptions {
            auto_build,
            jobs,
            ..Default::default()
        };

        let single_path = opt_str(args, "path").map_err(|m| fail("invalid_arguments", m))?;
        let has_paths = args.get("paths").is_some_and(|v| !v.is_null());

        match target.as_str() {
            "problem" => {
                if single_path.is_some() && has_paths {
                    return Err(fail(
                        "invalid_arguments",
                        "specify only one of `path` or `paths`",
                    ));
                }
                let raw_paths: Vec<String> = if let Some(p) = single_path {
                    vec![p]
                } else if has_paths {
                    let v = req_str_vec(args, "paths").map_err(|m| fail("invalid_arguments", m))?;
                    if v.is_empty() {
                        return Err(fail("invalid_arguments", "`paths` must not be empty"));
                    }
                    v
                } else {
                    return Err(fail(
                        "invalid_arguments",
                        "specify `path` or `paths` when `target` is \"problem\"",
                    ));
                };

                let mut resolved_files = Vec::with_capacity(raw_paths.len());
                for p in &raw_paths {
                    let raw = Path::new(p);
                    if !is_supported_source_path(p) {
                        return Err(fail(
                            "invalid_arguments",
                            format!(
                                "unsupported external source file (expected C/C++ source): {p:?}"
                            ),
                        ));
                    }
                    let resolved: PathBuf = if raw.is_absolute() {
                        raw.to_path_buf()
                    } else {
                        self.ws
                            .resolve(p)
                            .map_err(|e| fail(e.code(), e.to_string()))?
                    };
                    resolved_files.push(resolved);
                }

                let report = xcpc_app::packages::verify_external_problem(
                    &self.ws,
                    &id,
                    &resolved_files,
                    &opts,
                )
                .map_err(|e| fail(e.code(), e.to_string()))?;
                let mut value = serde_json::to_value(&report).expect("serializable");
                value["ok"] = json!(true);
                Ok(structured(value))
            }
            "contest" => {
                if has_paths {
                    return Err(fail(
                        "invalid_arguments",
                        "use `path` (a directory) when `target` is \"contest\"",
                    ));
                }
                let dir_str = single_path.ok_or_else(|| {
                    fail(
                        "invalid_arguments",
                        "`path` (directory) is required when `target` is \"contest\"",
                    )
                })?;
                let raw = Path::new(&dir_str);
                let resolved_dir: PathBuf = if raw.is_absolute() {
                    raw.to_path_buf()
                } else {
                    self.ws
                        .resolve(&dir_str)
                        .map_err(|e| fail(e.code(), e.to_string()))?
                };
                let report =
                    xcpc_app::library::verify_external_contest(&self.ws, &id, &resolved_dir, &opts)
                        .map_err(|e| fail(e.code(), e.to_string()))?;
                let mut value = serde_json::to_value(&report).expect("serializable");
                value["ok"] = json!(true);
                Ok(structured(value))
            }
            other => Err(fail(
                "invalid_arguments",
                format!("unknown target {other:?}: expected \"problem\" or \"contest\""),
            )),
        }
    }

    pub(crate) fn tool_stress_package(
        &mut self,
        args: &Map<String, Value>,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["id", "gen", "args", "solutions", "max_iter", "timeout"],
            "stress_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let generator = req_str(args, "gen").map_err(|m| fail("invalid_arguments", m))?;
        let gen_args = opt_str(args, "args")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or_default();
        let solutions = opt_str_vec(args, "solutions").map_err(|m| fail("invalid_arguments", m))?;
        let max_iter = opt_u32(args, "max_iter")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(100);
        let timeout_secs = opt_u32(args, "timeout")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(u64::from)
            .unwrap_or(30);

        let opts = xcpc_judge::StressOptions {
            generator,
            args: gen_args,
            solutions,
            max_iter,
            timeout_secs,
            ..Default::default()
        };
        let res = xcpc_app::packages::stress_package(&self.ws, &id, &opts, cancel)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_import_polygon(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["zip_path", "id", "group", "no_auto_group"],
            "import_polygon",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let zip_path = req_str(args, "zip_path").map_err(|m| fail("invalid_arguments", m))?;
        let target_id = opt_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let group = opt_str(args, "group").map_err(|m| fail("invalid_arguments", m))?;
        let no_auto_group = opt_bool(args, "no_auto_group")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);

        // Security boundary (docs/architecture.md §7.3): strictly require a `.zip` extension
        // before opening any external file; all writes remain confined to the workspace.
        let raw_path = Path::new(&zip_path);
        let is_zip = !zip_path.ends_with('/')
            && !zip_path.ends_with('\\')
            && raw_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !is_zip {
            return Err(fail(
                "invalid_arguments",
                format!("`zip_path` must point to a .zip file (got {zip_path:?})"),
            ));
        }

        let resolved_zip: PathBuf = if raw_path.is_absolute() {
            raw_path.to_path_buf()
        } else {
            self.ws
                .resolve(&zip_path)
                .map_err(|e| fail(e.code(), e.to_string()))?
        };

        let opts = xcpc_app::packages::PolygonImportOptions {
            target_id,
            group,
            no_auto_group,
            ..Default::default()
        };
        let res = xcpc_app::packages::import_polygon(&self.ws, &resolved_zip, &opts)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_export_oj_package(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["format", "target", "id", "ids", "output", "force"],
            "export_oj_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let format_raw = req_str(args, "format").map_err(|m| fail("invalid_arguments", m))?;
        let format = xcpc_app::packages::OjFormat::parse(&format_raw).ok_or_else(|| {
            fail(
                "invalid_arguments",
                format!("unknown format {format_raw:?}: expected \"domjudge\" or \"hydro\""),
            )
        })?;
        let target_raw = req_str(args, "target").map_err(|m| fail("invalid_arguments", m))?;
        let force = opt_bool(args, "force")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);

        if target_raw == "problems" {
            if args.get("id").is_some_and(|v| !v.is_null()) {
                return Err(fail(
                    "invalid_arguments",
                    "use `ids` (not `id`) when `target` is \"problems\"",
                ));
            }
            let ids = req_str_vec(args, "ids").map_err(|m| fail("invalid_arguments", m))?;
            if ids.is_empty() {
                return Err(fail("invalid_arguments", "`ids` must not be empty"));
            }
            let output_rel =
                match opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))? {
                    Some(rel) => rel,
                    None => xcpc_app::packages::default_batch_export_dir(format)
                        .to_string_lossy()
                        .into_owned(),
                };
            self.ws
                .check_writable(&output_rel)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            let output_path = self
                .ws
                .resolve(&output_rel)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            let build_root = self.ws.root().join("build");
            if !output_path.starts_with(&build_root) {
                return Err(fail(
                    "path_escape",
                    format!(
                        "`output` for batch export must stay inside `build/` (got {output_rel:?})"
                    ),
                ));
            }
            let plugin_mounts = self.engine.plugin_mounts().into_iter().cloned().collect();
            let font_options = Some(self.engine.font_options().clone());
            let res = xcpc_app::packages::export_oj_packages_batch_with_mounts(
                &self.ws,
                &ids,
                format,
                output_path,
                force,
                plugin_mounts,
                font_options,
            )
            .map_err(|e| fail(e.code(), e.to_string()))?;
            return Ok(structured(
                serde_json::to_value(&res).expect("serializable"),
            ));
        }

        if args.get("ids").is_some_and(|v| !v.is_null()) {
            return Err(fail(
                "invalid_arguments",
                "`ids` is only valid when `target` is \"problems\"",
            ));
        }
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let target = match target_raw.as_str() {
            "problem" => xcpc_app::packages::ExportTarget::Problem(id.clone()),
            "contest" => xcpc_app::packages::ExportTarget::Contest(id.clone()),
            other => {
                return Err(fail(
                    "invalid_arguments",
                    format!(
                        "unknown target {other:?}: expected \"problem\", \"contest\", or \"problems\""
                    ),
                ));
            }
        };
        let output_rel = match opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))? {
            Some(rel) => rel,
            None => match &target {
                xcpc_app::packages::ExportTarget::Problem(slug) => {
                    format!("build/{slug}-{}.zip", format.as_str())
                }
                xcpc_app::packages::ExportTarget::Contest(cid) => {
                    format!("build/{cid}-{}", format.as_str())
                }
            },
        };
        self.ws
            .check_writable(&output_rel)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let output_path = self
            .ws
            .resolve(&output_rel)
            .map_err(|e| fail(e.code(), e.to_string()))?;

        let plugin_mounts = self.engine.plugin_mounts().into_iter().cloned().collect();
        let font_options = Some(self.engine.font_options().clone());
        let res = xcpc_app::packages::export_oj_package_with_mounts(
            &self.ws,
            &target,
            format,
            output_path,
            force,
            plugin_mounts,
            font_options,
        )
        .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_import_xcpc_package(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["zip_path", "id", "group", "no_auto_group"],
            "import_xcpc_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let zip_path = req_str(args, "zip_path").map_err(|m| fail("invalid_arguments", m))?;
        let target_id = opt_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let group = opt_str(args, "group").map_err(|m| fail("invalid_arguments", m))?;
        let no_auto_group = opt_bool(args, "no_auto_group")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);

        let raw_path = Path::new(&zip_path);
        let is_zip = !zip_path.ends_with('/')
            && !zip_path.ends_with('\\')
            && raw_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !is_zip {
            return Err(fail(
                "invalid_arguments",
                format!("`zip_path` must point to a .zip file (got {zip_path:?})"),
            ));
        }

        let resolved_zip: PathBuf = if raw_path.is_absolute() {
            raw_path.to_path_buf()
        } else {
            self.ws
                .resolve(&zip_path)
                .map_err(|e| fail(e.code(), e.to_string()))?
        };

        let opts = xcpc_app::packages::ImportXcpcOptions {
            target_id,
            group,
            no_auto_group,
            ..Default::default()
        };
        let res = xcpc_app::packages::import_xcpc_package(&self.ws, &resolved_zip, &opts)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_export_xcpc_package(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["target", "id", "ids", "output"],
            "export_xcpc_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let target_raw = req_str(args, "target").map_err(|m| fail("invalid_arguments", m))?;

        if target_raw == "problems" {
            if args.get("id").is_some_and(|v| !v.is_null()) {
                return Err(fail(
                    "invalid_arguments",
                    "use `ids` (not `id`) when `target` is \"problems\"",
                ));
            }
            let ids = req_str_vec(args, "ids").map_err(|m| fail("invalid_arguments", m))?;
            if ids.is_empty() {
                return Err(fail("invalid_arguments", "`ids` must not be empty"));
            }
            let output_rel =
                match opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))? {
                    Some(rel) => rel,
                    None => xcpc_app::packages::default_batch_xcpc_export_dir()
                        .to_string_lossy()
                        .into_owned(),
                };
            self.ws
                .check_writable(&output_rel)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            let output_path = self
                .ws
                .resolve(&output_rel)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            let build_root = self.ws.root().join("build");
            if !output_path.starts_with(&build_root) {
                return Err(fail(
                    "path_escape",
                    format!(
                        "`output` for batch export must stay inside `build/` (got {output_rel:?})"
                    ),
                ));
            }
            let res =
                xcpc_app::packages::export_xcpc_packages_batch(&self.ws, &ids, Some(&output_path))
                    .map_err(|e| fail(e.code(), e.to_string()))?;
            return Ok(structured(
                serde_json::to_value(&res).expect("serializable"),
            ));
        }

        if args.get("ids").is_some_and(|v| !v.is_null()) {
            return Err(fail(
                "invalid_arguments",
                "`ids` is only valid when `target` is \"problems\"",
            ));
        }
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let target = match target_raw.as_str() {
            "problem" => xcpc_app::packages::ExportTarget::Problem(id.clone()),
            "contest" => xcpc_app::packages::ExportTarget::Contest(id.clone()),
            other => {
                return Err(fail(
                    "invalid_arguments",
                    format!(
                        "unknown target {other:?}: expected \"problem\", \"contest\", or \"problems\""
                    ),
                ));
            }
        };
        let output_rel = match opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))? {
            Some(rel) => rel,
            None => xcpc_app::packages::default_xcpc_export_path(&target)
                .to_string_lossy()
                .into_owned(),
        };
        self.ws
            .check_writable(&output_rel)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let output_path = self
            .ws
            .resolve(&output_rel)
            .map_err(|e| fail(e.code(), e.to_string()))?;

        let res = xcpc_app::packages::export_xcpc_package(&self.ws, &target, Some(&output_path))
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }
}

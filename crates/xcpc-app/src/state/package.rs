//! Local Polygon problem package inspection, initialization, and source/test/subtask CRUD.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use xcpc_domain::check_id;
use xcpc_storage::content_hash;

use super::State;
use super::build::freshness_status_str;
use crate::types::{
    ActionResult, AddedTestResultJs, NormalizeDirtyResultJs, PackageCreateResultJs,
    PackageFileContentJs, PackageInitResultJs, PackageInspectionResultJs, SamplePairJs,
    SavePackageFileResultJs, TestCasePreviewJs,
};

impl State {
    /// Fast O(1) check for whether `slug` has a local Polygon package, using the in-memory index.
    pub fn has_package(&self, slug: &str) -> bool {
        let ws = {
            let core = self.session.core.lock().unwrap();
            if let Some(has) = core.index.problem_has_package(slug) {
                return has;
            }
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return false;
        };
        let Ok(meta) = ws.load_problem_meta(slug) else {
            return false;
        };
        ws.resolve(&format!("problems/{slug}"))
            .ok()
            .is_some_and(|dir| {
                meta.has_package_in_dir(&dir) || xcpc_judge::find_grader_source(&dir).is_some()
            })
    }

    #[cfg(test)]
    pub fn inspect_package(&self, slug: &str) -> PackageInspectionResultJs {
        self.inspect_package_in(slug, None)
    }

    pub fn inspect_package_in(
        &self,
        slug: &str,
        contest: Option<&str>,
    ) -> PackageInspectionResultJs {
        let _span = xcpc_trace::span_with("desktop", "inspect_package_in", || {
            serde_json::json!({
                "slug": slug,
                "contest": contest,
            })
        });
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return PackageInspectionResultJs {
                ok: false,
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        match xcpc_judge::inspect_package_in(&ws, slug, contest) {
            Ok(insp) => {
                let freshness_status = freshness_status_str(&insp.freshness).to_owned();
                let has_package = insp.has_package;
                match serde_json::to_value(&insp) {
                    Ok(mut val) => {
                        if let Some(obj) = val.as_object_mut()
                            && !obj.contains_key("solutions")
                            && let Ok(problem) = ws.load_problem(slug)
                            && let Ok(prob_dir) = ws.resolve(&problem.dir)
                            && let Ok(discovered) =
                                xcpc_judge::discover_solutions(&prob_dir, &problem.meta)
                        {
                            let sols: Vec<serde_json::Value> = discovered
                                .into_iter()
                                .map(|s| {
                                    serde_json::json!({
                                        "name": s.name,
                                        "is_main": s.is_main,
                                        "expect": s.expect,
                                        "tags": s.tags,
                                        "score": s.score,
                                        "subtasks": s.subtasks,
                                    })
                                })
                                .collect();
                            obj.insert("solutions".to_owned(), serde_json::Value::Array(sols));
                        }
                        let inspection_json = val.to_string();
                        PackageInspectionResultJs {
                            ok: true,
                            has_package,
                            freshness_status,
                            inspection_json,
                            error: None,
                        }
                    }
                    Err(e) => PackageInspectionResultJs {
                        ok: false,
                        has_package,
                        freshness_status,
                        inspection_json: String::new(),
                        error: Some(format!("serialize inspection failed: {e}")),
                    },
                }
            }
            Err(e) => PackageInspectionResultJs {
                ok: false,
                error: Some(e.to_string()),
                ..Default::default()
            },
        }
    }

    pub fn init_package(&self, slug: &str) -> PackageInitResultJs {
        self.init_package_with_full_options(slug, false, false, false, None, false)
    }

    pub fn init_package_with_options(
        &self,
        slug: &str,
        interactive: bool,
        runs: Option<u32>,
        subtasks: bool,
    ) -> PackageInitResultJs {
        self.init_package_with_full_options(slug, interactive, false, false, runs, subtasks)
    }

    pub fn init_package_with_full_options(
        &self,
        slug: &str,
        interactive: bool,
        grader: bool,
        sample_grader: bool,
        runs: Option<u32>,
        subtasks: bool,
    ) -> PackageInitResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return PackageInitResultJs {
                ok: false,
                code: Some("no_workspace".into()),
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        if ws.is_read_only() {
            return PackageInitResultJs {
                ok: false,
                code: Some("read_only".into()),
                error: Some("workspace is read-only".into()),
                ..Default::default()
            };
        }
        let opts = xcpc_judge::InitPackageOptions {
            interactive,
            grader,
            sample_grader,
            runs,
            subtasks,
        };
        match xcpc_judge::init_package_with_options(&ws, slug, &opts) {
            Ok(res) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core
                        .index_mut()
                        .refresh_path(&ws, &format!("problems/{slug}/problem.toml"));
                }
                self.invalidate_cache();
                let inspection_json = xcpc_judge::inspect_package(&ws, slug)
                    .ok()
                    .and_then(|insp| serde_json::to_string(&insp).ok());
                PackageInitResultJs {
                    ok: true,
                    created_files: res.created_files,
                    skipped_files: res.skipped_files,
                    updated_problem_toml: res.updated_problem_toml,
                    inspection_json,
                    error: None,
                    code: None,
                }
            }
            Err(e) => PackageInitResultJs {
                ok: false,
                code: Some(e.code().to_owned()),
                error: Some(e.human_message()),
                ..Default::default()
            },
        }
    }

    pub fn resolve_package_file(
        &self,
        slug: &str,
        rel_path: &str,
    ) -> Result<PathBuf, ActionResult> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return Err(ActionResult::err("no_workspace", "no workspace open"));
        };
        if let Err(e) = check_id(slug) {
            return Err(ActionResult::err("invalid_id", e.to_string()));
        }
        let cleaned = rel_path.trim().trim_start_matches('/');
        if cleaned.is_empty() || cleaned.contains("..") {
            return Err(ActionResult::err(
                "path_escape",
                "invalid package file path",
            ));
        }
        let prob_dir_rel = format!("problems/{slug}");
        let prob_dir = ws
            .resolve(&prob_dir_rel)
            .map_err(ActionResult::from_storage_err)?;
        let canonical_prob = xcpc_storage::canonicalize_clean(&prob_dir)
            .map_err(|e| ActionResult::err("not_found", format!("{prob_dir_rel}: {e}")))?;

        let ws_rel = format!("{prob_dir_rel}/{cleaned}");
        let resolved = ws
            .resolve(&ws_rel)
            .map_err(ActionResult::from_storage_err)?;
        if !resolved.exists() {
            return Err(ActionResult::err(
                "not_found",
                format!("{cleaned} not found"),
            ));
        }
        let canonical = xcpc_storage::canonicalize_clean(&resolved)
            .map_err(|e| ActionResult::err("io", format!("{cleaned}: {e}")))?;
        if !canonical.starts_with(ws.root()) || !canonical.starts_with(&canonical_prob) {
            return Err(ActionResult::err(
                "path_escape",
                format!("path {cleaned:?} is outside problem directory"),
            ));
        }
        Ok(canonical)
    }

    pub fn inspect_test_case(
        &self,
        slug: &str,
        selector: &str,
        head_lines: Option<u32>,
        tail_lines: Option<u32>,
    ) -> TestCasePreviewJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return TestCasePreviewJs {
                ok: false,
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        let head = head_lines.unwrap_or(40) as usize;
        let tail = tail_lines.unwrap_or(20) as usize;
        match xcpc_judge::inspect_test_case(&ws, slug, selector, head, tail) {
            Ok(p) => TestCasePreviewJs {
                ok: true,
                index: p.index as u32,
                name: p.name,
                tag: p.tag,
                is_sample: p.is_sample,
                gen_cmd: p.gen_cmd,
                available_on_disk: p.available_on_disk,
                size_bytes: p.size_bytes as f64,
                total_lines: p.total_lines as u32,
                total_lines_exact: p.total_lines_exact.map(|n| n as u32),
                omitted_bytes: p.omitted_bytes.map(|n| n as f64),
                head: p.head,
                tail: p.tail,
                truncated: p.truncated,
                ans_available: p.ans_available,
                ans_source: p.ans_source,
                ans_size_bytes: p.ans_size_bytes as f64,
                ans_head: p.ans_head,
                ans_tail: p.ans_tail,
                ans_truncated: p.ans_truncated,
                ans_total_lines: p.ans_total_lines.map(|n| n as u32),
                std_output_available: p.std_output_available,
                std_output_size_bytes: p.std_output_size_bytes as f64,
                std_output_head: p.std_output_head,
                std_output_tail: p.std_output_tail,
                std_output_truncated: p.std_output_truncated,
                rule_index: p.rule_index.map(|n| n as u32),
                file_rel: p.file_rel,
                error: None,
            },
            Err(e) => TestCasePreviewJs {
                ok: false,
                error: Some(e.to_string()),
                ..Default::default()
            },
        }
    }

    pub fn set_package_checker(&self, slug: &str, checker: &str) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::set_package_checker(&ws, slug, checker) {
            Ok(()) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn set_solution_config(
        &self,
        slug: &str,
        name: &str,
        is_main: Option<bool>,
        expect: Option<Vec<String>>,
        tags: Option<Vec<String>>,
    ) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::set_solution_config(&ws, slug, name, is_main, expect, tags) {
            Ok(()) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn create_package_source(
        &self,
        slug: &str,
        kind: &str,
        name: &str,
    ) -> PackageCreateResultJs {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return PackageCreateResultJs {
                ok: false,
                code: Some("no_workspace".into()),
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        if ws.is_read_only() {
            return PackageCreateResultJs {
                ok: false,
                code: Some("read_only".into()),
                error: Some("workspace is read-only".into()),
                ..Default::default()
            };
        }
        let parsed_kind = match kind.trim().to_ascii_lowercase().as_str() {
            "solution" => xcpc_judge::PackageSourceKind::Solution,
            "generator" => xcpc_judge::PackageSourceKind::Generator,
            "validator" => xcpc_judge::PackageSourceKind::Validator,
            "interactor" => xcpc_judge::PackageSourceKind::Interactor,
            "custom_checker" | "checker" => xcpc_judge::PackageSourceKind::CustomChecker,
            "validator_self_test_valid" => xcpc_judge::PackageSourceKind::ValidatorSelfTestValid,
            "validator_self_test_invalid" => {
                xcpc_judge::PackageSourceKind::ValidatorSelfTestInvalid
            }
            "checker_self_test_ok" => xcpc_judge::PackageSourceKind::CheckerSelfTestOk,
            "checker_self_test_wa" => xcpc_judge::PackageSourceKind::CheckerSelfTestWa,
            "grader" => xcpc_judge::PackageSourceKind::Grader,
            "sample_grader" => xcpc_judge::PackageSourceKind::SampleGrader,
            "grader_header" => xcpc_judge::PackageSourceKind::GraderHeader,
            other => {
                return PackageCreateResultJs {
                    ok: false,
                    code: Some("invalid_config".into()),
                    error: Some(format!("unknown package source kind: {other}")),
                    ..Default::default()
                };
            }
        };
        match xcpc_judge::create_package_source(&ws, slug, parsed_kind, name) {
            Ok(rel_path) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                PackageCreateResultJs {
                    ok: true,
                    rel_path,
                    error: None,
                    code: None,
                }
            }
            Err(e) => PackageCreateResultJs {
                ok: false,
                code: Some(e.code().to_owned()),
                error: Some(e.human_message()),
                ..Default::default()
            },
        }
    }

    pub fn add_hand_test(
        &self,
        slug: &str,
        name: Option<&str>,
        tag: Option<&str>,
        content: &str,
    ) -> AddedTestResultJs {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return AddedTestResultJs {
                ok: false,
                code: Some("no_workspace".into()),
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        if ws.is_read_only() {
            return AddedTestResultJs {
                ok: false,
                code: Some("read_only".into()),
                error: Some("workspace is read-only".into()),
                ..Default::default()
            };
        }
        match xcpc_judge::add_hand_test(&ws, slug, name, tag, content) {
            Ok(info) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                AddedTestResultJs {
                    ok: true,
                    rule_index: info.rule_index as u32,
                    file_rel: info.file_rel,
                    name: info.name,
                    tag: info.tag,
                    error: None,
                    code: None,
                }
            }
            Err(e) => AddedTestResultJs {
                ok: false,
                code: Some(e.code().to_owned()),
                error: Some(e.human_message()),
                ..Default::default()
            },
        }
    }

    pub fn add_generator_test(
        &self,
        slug: &str,
        generator: &str,
        args: &str,
        repeat: u32,
        tag: Option<&str>,
        name: Option<&str>,
    ) -> AddedTestResultJs {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return AddedTestResultJs {
                ok: false,
                code: Some("no_workspace".into()),
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        if ws.is_read_only() {
            return AddedTestResultJs {
                ok: false,
                code: Some("read_only".into()),
                error: Some("workspace is read-only".into()),
                ..Default::default()
            };
        }
        match xcpc_judge::add_generator_test(&ws, slug, generator, args, repeat, tag, name) {
            Ok(info) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                AddedTestResultJs {
                    ok: true,
                    rule_index: info.rule_index as u32,
                    file_rel: info.file_rel,
                    name: info.name,
                    tag: info.tag,
                    error: None,
                    code: None,
                }
            }
            Err(e) => AddedTestResultJs {
                ok: false,
                code: Some(e.code().to_owned()),
                error: Some(e.human_message()),
                ..Default::default()
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_generator_test(
        &self,
        slug: &str,
        rule_index: u32,
        generator: &str,
        args: &str,
        repeat: u32,
        tag: Option<&str>,
        name: Option<&str>,
    ) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::update_generator_test(
            &ws,
            slug,
            rule_index as usize,
            generator,
            args,
            repeat,
            tag,
            name,
        ) {
            Ok(()) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn remove_test_rule(&self, slug: &str, rule_index: u32) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::remove_test_rule(&ws, slug, rule_index as usize) {
            Ok(()) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn delete_solution(&self, slug: &str, name: &str) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::delete_solution(&ws, slug, name) {
            Ok(()) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core
                        .index_mut()
                        .refresh_path(&ws, &format!("problems/{slug}/problem.toml"));
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn delete_generator(
        &self,
        slug: &str,
        filename: &str,
        remove_referencing_tests: bool,
    ) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::delete_generator(&ws, slug, filename, remove_referencing_tests) {
            Ok(_) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core
                        .index_mut()
                        .refresh_path(&ws, &format!("problems/{slug}/problem.toml"));
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn delete_self_test(&self, slug: &str, rel_path: &str) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::delete_self_test(&ws, slug, rel_path) {
            Ok(()) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn delete_interactor(&self, slug: &str) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::delete_interactor(&ws, slug) {
            Ok(_) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core
                        .index_mut()
                        .refresh_path(&ws, &format!("problems/{slug}/problem.toml"));
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn enable_grader_mode(&self, slug: &str) -> PackageInitResultJs {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return PackageInitResultJs {
                ok: false,
                code: Some("no_workspace".into()),
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        if ws.is_read_only() {
            return PackageInitResultJs {
                ok: false,
                code: Some("read_only".into()),
                error: Some("workspace is read-only".into()),
                ..Default::default()
            };
        }
        match xcpc_judge::enable_grader_mode(&ws, slug) {
            Ok(created_files) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                let inspection_json = xcpc_judge::inspect_package(&ws, slug)
                    .ok()
                    .and_then(|insp| serde_json::to_string(&insp).ok());
                PackageInitResultJs {
                    ok: true,
                    created_files,
                    skipped_files: Vec::new(),
                    updated_problem_toml: false,
                    inspection_json,
                    error: None,
                    code: None,
                }
            }
            Err(e) => PackageInitResultJs {
                ok: false,
                code: Some(e.code().into()),
                error: Some(e.human_message()),
                ..Default::default()
            },
        }
    }

    pub fn delete_grader_dir(&self, slug: &str) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::delete_grader_dir(&ws, slug) {
            Ok(_) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn read_package_source(&self, slug: &str, rel_path: &str) -> PackageFileContentJs {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return PackageFileContentJs {
                ok: false,
                code: Some("no_workspace".into()),
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        match xcpc_judge::read_package_source(&ws, slug, rel_path) {
            Ok(content) => {
                let bytes = content.as_bytes();
                PackageFileContentJs {
                    ok: true,
                    content_hash: content_hash(bytes),
                    size_bytes: bytes.len() as f64,
                    content,
                    too_large: false,
                    error: None,
                    code: None,
                }
            }
            Err(e) => PackageFileContentJs {
                ok: false,
                code: Some(e.code().into()),
                error: Some(e.human_message()),
                ..Default::default()
            },
        }
    }

    pub fn write_package_source(&self, slug: &str, rel_path: &str, content: &str) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::write_package_source(&ws, slug, rel_path, content) {
            Ok(()) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn delete_package_source(&self, slug: &str, rel_path: &str) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::delete_package_source(&ws, slug, rel_path) {
            Ok(_) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn add_package_attachment(
        &self,
        slug: &str,
        file: &str,
        name: Option<&str>,
    ) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::add_package_attachment(&ws, slug, file, name) {
            Ok(_) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn import_package_attachment(
        &self,
        slug: &str,
        src_path: &str,
        name: Option<&str>,
    ) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::import_package_attachment(&ws, slug, Path::new(src_path), name) {
            Ok(_) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn update_package_attachment_name(
        &self,
        slug: &str,
        index: usize,
        name: Option<&str>,
    ) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::update_package_attachment_name(&ws, slug, index, name) {
            Ok(_) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn remove_package_attachment(&self, slug: &str, index: usize) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::remove_package_attachment(&ws, slug, index) {
            Ok(()) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn rename_grader_header(
        &self,
        slug: &str,
        old_rel_path: &str,
        new_name: &str,
    ) -> PackageCreateResultJs {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return PackageCreateResultJs {
                ok: false,
                code: Some("no_workspace".into()),
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        if ws.is_read_only() {
            return PackageCreateResultJs {
                ok: false,
                code: Some("read_only".into()),
                error: Some("workspace is read-only".into()),
                ..Default::default()
            };
        }
        match xcpc_judge::rename_grader_header(&ws, slug, old_rel_path, new_name) {
            Ok(rel_path) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                PackageCreateResultJs {
                    ok: true,
                    rel_path,
                    error: None,
                    code: None,
                }
            }
            Err(e) => PackageCreateResultJs {
                ok: false,
                code: Some(e.code().into()),
                error: Some(e.human_message()),
                ..Default::default()
            },
        }
    }

    pub fn set_package_runs(&self, slug: &str, runs: Option<u32>) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::set_package_runs(&ws, slug, runs) {
            Ok(()) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core
                        .index_mut()
                        .refresh_path(&ws, &format!("problems/{slug}/problem.toml"));
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn upsert_subtask(
        &self,
        slug: &str,
        id: &str,
        score: u32,
        depends: Vec<String>,
        scoring: &str,
    ) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        let parsed_scoring = match scoring.trim().to_ascii_lowercase().as_str() {
            "" | "min" => xcpc_domain::SubtaskScoring::Min,
            "sum" => xcpc_domain::SubtaskScoring::Sum,
            other => {
                return ActionResult::err(
                    "invalid_config",
                    format!("unknown subtask scoring mode: {other}"),
                );
            }
        };
        let spec = xcpc_domain::SubtaskSpec {
            id: id.to_owned(),
            score,
            depends,
            scoring: parsed_scoring,
        };
        match xcpc_judge::upsert_subtask(&ws, slug, &spec) {
            Ok(()) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core
                        .index_mut()
                        .refresh_path(&ws, &format!("problems/{slug}/problem.toml"));
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn delete_subtask(
        &self,
        slug: &str,
        subtask_id: &str,
        clear_references: bool,
    ) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::delete_subtask(&ws, slug, subtask_id, clear_references) {
            Ok(_) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core
                        .index_mut()
                        .refresh_path(&ws, &format!("problems/{slug}/problem.toml"));
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn set_test_subtask(
        &self,
        slug: &str,
        rule_index: u32,
        subtask: Option<&str>,
    ) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        match xcpc_judge::set_test_subtask(&ws, slug, rule_index as usize, subtask) {
            Ok(()) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn set_solution_scoring(
        &self,
        slug: &str,
        name: &str,
        score_json: Option<&str>,
        subtasks_json: Option<&str>,
    ) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        let parsed_score: Option<Option<xcpc_domain::ScoreExpect>> = match score_json {
            None => None,
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() || trimmed == "null" {
                    Some(None)
                } else {
                    match serde_json::from_str::<xcpc_domain::ScoreExpect>(trimmed) {
                        Ok(exp) => Some(Some(exp)),
                        Err(e) => {
                            return ActionResult::err(
                                "invalid_config",
                                format!("invalid score expectation: {e}"),
                            );
                        }
                    }
                }
            }
        };
        let parsed_subtasks: Option<BTreeMap<String, xcpc_domain::ExpectVerdict>> =
            match subtasks_json {
                None => None,
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() || trimmed == "null" {
                        Some(BTreeMap::new())
                    } else {
                        match serde_json::from_str::<BTreeMap<String, xcpc_domain::ExpectVerdict>>(
                            trimmed,
                        ) {
                            Ok(map) => Some(map),
                            Err(e) => {
                                return ActionResult::err(
                                    "invalid_config",
                                    format!("invalid subtask expectations: {e}"),
                                );
                            }
                        }
                    }
                }
            };
        match xcpc_judge::set_solution_scoring(&ws, slug, name, parsed_score, parsed_subtasks) {
            Ok(()) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.human_message()),
        }
    }

    pub fn delete_sample(&self, slug: &str, sample_index: u32) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        let problem = match ws.load_problem(slug) {
            Ok(p) => p,
            Err(e) => return ActionResult::from_storage_err(e),
        };
        let idx = sample_index.saturating_sub(1) as usize;
        if sample_index == 0 || idx >= problem.samples.len() {
            return ActionResult::err("not_found", format!("sample #{sample_index} not found"));
        }
        let remaining: Vec<SamplePairJs> = problem
            .samples
            .into_iter()
            .enumerate()
            .filter(|(i, _)| *i != idx)
            .map(|(_, s)| SamplePairJs {
                name: s.name,
                input: s.input,
                output: s.output,
            })
            .collect();
        self.save_samples(slug, remaining)
    }

    pub fn normalize_dirty_inputs(&self, slug: &str) -> NormalizeDirtyResultJs {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return NormalizeDirtyResultJs {
                ok: false,
                code: Some("no_workspace".into()),
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        if ws.is_read_only() {
            return NormalizeDirtyResultJs {
                ok: false,
                code: Some("read_only".into()),
                error: Some("workspace is read-only".into()),
                ..Default::default()
            };
        }
        // Snapshot original bytes of dirty inputs so user can undo the normalization in one click.
        let mut backups: Vec<(String, Vec<u8>)> = Vec::new();
        if let Ok(problem) = ws.load_problem(slug)
            && let Ok(prob_dir) = ws.resolve(&problem.dir)
        {
            for issue in xcpc_judge::check_dirty_inputs(&prob_dir) {
                let ws_rel = format!("problems/{slug}/{}", issue.path);
                if let Ok(resolved) = ws.resolve(&ws_rel)
                    && let Ok(raw) = std::fs::read(&resolved)
                {
                    backups.push((ws_rel, raw));
                }
            }
        }
        match xcpc_judge::normalize_dirty_inputs(&ws, slug) {
            Ok(fixed) => {
                if !fixed.is_empty() && !backups.is_empty() {
                    *self.jobs.dirty_inputs_backup.lock().unwrap() =
                        Some((slug.to_owned(), backups));
                }
                self.invalidate_cache();
                NormalizeDirtyResultJs {
                    ok: true,
                    fixed,
                    error: None,
                    code: None,
                }
            }
            Err(e) => NormalizeDirtyResultJs {
                ok: false,
                code: Some(e.code().to_owned()),
                error: Some(e.human_message()),
                ..Default::default()
            },
        }
    }

    /// Restores the original bytes from the most recent `normalize_dirty_inputs` call for `slug`.
    pub fn undo_normalize_dirty_inputs(&self, slug: &str) -> ActionResult {
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        let backup = {
            let mut guard = self.jobs.dirty_inputs_backup.lock().unwrap();
            match guard.as_ref() {
                Some((s, _)) if s == slug => guard.take().map(|(_, files)| files),
                _ => None,
            }
        };
        let Some(files) = backup else {
            return ActionResult::err("not_found", "nothing to undo");
        };
        for (ws_rel, raw) in &files {
            if let Err(e) = ws.write(ws_rel, raw) {
                return ActionResult::from_storage_err(e);
            }
        }
        self.invalidate_cache();
        ActionResult::ok()
    }

    /// Bounded read of a package file inside `problems/<slug>/` for the lightweight quick-editor.
    /// Never loads files larger than 256 KiB into memory.
    pub fn read_package_file(&self, slug: &str, rel_path: &str) -> PackageFileContentJs {
        const MAX_QUICK_EDIT_BYTES: u64 = 256 * 1024;
        let canonical = match self.resolve_package_file(slug, rel_path) {
            Ok(p) => p,
            Err(err) => {
                return PackageFileContentJs {
                    ok: false,
                    code: err.code,
                    error: err.error,
                    ..Default::default()
                };
            }
        };
        let meta = match std::fs::metadata(&canonical) {
            Ok(m) => m,
            Err(e) => {
                return PackageFileContentJs {
                    ok: false,
                    code: Some("io".into()),
                    error: Some(e.to_string()),
                    ..Default::default()
                };
            }
        };
        if !meta.is_file() {
            return PackageFileContentJs {
                ok: false,
                code: Some("invalid_path".into()),
                error: Some(format!("{rel_path} is not a file")),
                ..Default::default()
            };
        }
        let size = meta.len();
        if size > MAX_QUICK_EDIT_BYTES {
            return PackageFileContentJs {
                ok: true,
                content: String::new(),
                content_hash: String::new(),
                size_bytes: size as f64,
                too_large: true,
                error: None,
                code: None,
            };
        }
        match std::fs::read(&canonical) {
            Ok(bytes) => PackageFileContentJs {
                ok: true,
                content_hash: content_hash(&bytes),
                content: String::from_utf8_lossy(&bytes).into_owned(),
                size_bytes: bytes.len() as f64,
                too_large: false,
                error: None,
                code: None,
            },
            Err(e) => PackageFileContentJs {
                ok: false,
                code: Some("io".into()),
                error: Some(e.to_string()),
                ..Default::default()
            },
        }
    }

    /// Atomically saves a package file inside `problems/<slug>/` (max 256 KiB, sandboxed,
    /// conflict-checked against `expected_hash`, watcher self-write suppressed).
    pub fn save_package_file(
        &self,
        slug: &str,
        rel_path: &str,
        content: &str,
        expected_hash: Option<&str>,
    ) -> SavePackageFileResultJs {
        const MAX_QUICK_EDIT_BYTES: usize = 256 * 1024;
        if content.len() > MAX_QUICK_EDIT_BYTES {
            return save_package_err(
                "too_large",
                "file exceeds 256 KiB quick-edit limit; open in external editor".into(),
            );
        }
        let Some(ws) = self.session.core.lock().unwrap().workspace.clone() else {
            return save_package_err("no_workspace", "no workspace open".into());
        };
        if ws.is_read_only() {
            return save_package_err("read_only", "workspace is read-only".into());
        }
        let ws_rel = match resolve_package_save_target(&ws, slug, rel_path) {
            Ok(rel) => rel,
            Err(err) => return err,
        };

        let expected = expected_hash.map(str::trim).filter(|s| !s.is_empty());
        match ws.write_checked(&ws_rel, content.as_bytes(), expected) {
            Ok(new_hash) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_path(&ws, &ws_rel);
                }
                self.invalidate_cache();
                SavePackageFileResultJs {
                    ok: true,
                    conflict: false,
                    content_hash: Some(new_hash),
                    error: None,
                    code: None,
                }
            }
            Err(xcpc_storage::Error::Conflict { .. }) => SavePackageFileResultJs {
                ok: false,
                conflict: true,
                content_hash: None,
                error: Some("file was modified externally since it was opened".into()),
                code: Some("conflict".into()),
            },
            Err(e) => save_package_storage_err(e),
        }
    }
}

fn save_package_err(code: &str, msg: String) -> SavePackageFileResultJs {
    SavePackageFileResultJs {
        ok: false,
        conflict: false,
        content_hash: None,
        error: Some(msg),
        code: Some(code.to_owned()),
    }
}

fn save_package_storage_err(e: xcpc_storage::Error) -> SavePackageFileResultJs {
    let a = ActionResult::from_storage_err(e);
    SavePackageFileResultJs {
        ok: false,
        conflict: false,
        content_hash: None,
        error: a.error,
        code: a.code,
    }
}

fn resolve_package_save_target(
    ws: &xcpc_storage::Workspace,
    slug: &str,
    rel_path: &str,
) -> Result<String, SavePackageFileResultJs> {
    if let Err(e) = check_id(slug) {
        return Err(save_package_err("invalid_id", e.to_string()));
    }
    let cleaned = rel_path.trim().trim_start_matches('/');
    if cleaned.is_empty() || cleaned.contains("..") {
        return Err(save_package_err(
            "path_escape",
            "invalid package file path".into(),
        ));
    }
    let prob_dir_rel = format!("problems/{slug}");
    let prob_dir = ws
        .resolve(&prob_dir_rel)
        .map_err(save_package_storage_err)?;
    let canonical_prob = xcpc_storage::canonicalize_clean(&prob_dir)
        .map_err(|e| save_package_err("not_found", format!("{prob_dir_rel}: {e}")))?;
    let ws_rel = format!("{prob_dir_rel}/{cleaned}");
    let target = ws.resolve(&ws_rel).map_err(save_package_storage_err)?;

    // Reject symlink escape if target or its parent already exists.
    if target.exists() {
        let canonical = xcpc_storage::canonicalize_clean(&target)
            .map_err(|_| save_package_err("io", format!("cannot resolve {cleaned}")))?;
        if !canonical.starts_with(ws.root()) || !canonical.starts_with(&canonical_prob) {
            return Err(save_package_err(
                "path_escape",
                format!("path {cleaned:?} is outside problem directory"),
            ));
        }
    } else if let Some(parent) = target.parent()
        && parent.exists()
        && let Ok(canon_parent) = xcpc_storage::canonicalize_clean(parent)
        && (!canon_parent.starts_with(ws.root()) || !canon_parent.starts_with(&canonical_prob))
    {
        return Err(save_package_err(
            "path_escape",
            format!("path {cleaned:?} is outside problem directory"),
        ));
    }
    Ok(ws_rel)
}

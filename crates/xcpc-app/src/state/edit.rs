//! Problem library, groups, synchronous batch mutations, and contest composition/freeze.

use std::collections::BTreeSet;

use xcpc_convert::publish;
use xcpc_domain::{
    BatchItemStatus, ContestMetaPatch, GroupFilter, Language, Problem, SearchQuery, check_id,
};
use xcpc_storage::{WORKSPACE_FILE, WorkspaceIndex, content_hash};

use super::State;
use super::build::package_status_fast;
use crate::types::{
    ActionResult, BatchDeleteResultJs, BatchMutationResultJs, ContestDetailJs, ContestItemDetailJs,
    ContestMetaPatchJs, ContestStatsJs, FreezeResultJs, GroupSummaryJs, OverridePatchJs,
    ProblemDetailJs, ProblemMetaPatchJs, ProblemSearchQuery, ProblemSummaryJs, SamplePairJs,
    TagCountJs, UnfreezeDiffResultJs, UnfreezeProblemDiffJs, WorkspaceFacets, WorkspaceFile,
    diff_kind_str, difficulty_from_js, difficulty_to_js, extract_report, limits_to_js,
    source_to_js,
};

impl State {
    // ---- Problem library & editing -----------------------------------------------------

    pub fn search_problems(&self, query: ProblemSearchQuery) -> Vec<ProblemSummaryJs> {
        let _span = xcpc_trace::span("desktop", "search_problems");
        let group = if query.ungrouped_only {
            Some(GroupFilter::Ungrouped)
        } else {
            query.group.and_then(|g| {
                let trimmed = g.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(GroupFilter::Named(trimmed.to_owned()))
                }
            })
        };
        let core_query = SearchQuery {
            text: query.text,
            tags: query.tags,
            difficulty_min: difficulty_from_js(query.difficulty_min),
            difficulty_max: difficulty_from_js(query.difficulty_max),
            platform: query.platform,
            group,
        };
        let (ws, matched, extras) = {
            let core = self.session.core.lock().unwrap();
            let ws = core.workspace.clone();
            let matched = core.index.search_problems(&core_query);
            let extras: Vec<(bool, Vec<String>)> = matched
                .iter()
                .map(|p| {
                    (
                        core.index.problem_has_package(&p.id).unwrap_or(false),
                        core.index.problem_contest_ids(&p.id),
                    )
                })
                .collect();
            (ws, matched, extras)
        };
        matched
            .into_iter()
            .zip(extras)
            .map(|(p, (has_package, contest_ids))| {
                let package_status = ws
                    .as_ref()
                    .and_then(|w| package_status_fast(w, &p.id, None, has_package));
                ProblemSummaryJs {
                    id: p.id,
                    title: p.title,
                    group: p.group,
                    difficulty: difficulty_to_js(p.difficulty),
                    tags: p.tags,
                    sources: p.sources.iter().map(source_to_js).collect(),
                    has_editorial: p.has_editorial,
                    has_solutions: p.has_solutions,
                    statement_path: p.statement_path,
                    package_status,
                    contest_ids,
                }
            })
            .collect()
    }

    pub fn workspace_facets(&self) -> WorkspaceFacets {
        let mut tags = BTreeSet::new();
        let mut platforms = BTreeSet::new();
        let core = self.session.core.lock().unwrap();
        let problems = core.index.problems();
        let total_count = problems.len() as u32;
        for p in problems {
            for t in &p.tags {
                if !t.is_empty() {
                    tags.insert(t.clone());
                }
            }
            for s in &p.sources {
                if !s.platform.is_empty() {
                    platforms.insert(s.platform.clone());
                }
            }
        }
        let (raw_groups, ungrouped_count) = core.index.group_counts();
        let groups = raw_groups
            .into_iter()
            .map(|g| GroupSummaryJs {
                name: g.name,
                count: g.count as u32,
                declared: g.declared,
            })
            .collect();
        WorkspaceFacets {
            tags: tags.into_iter().collect(),
            platforms: platforms.into_iter().collect(),
            groups,
            ungrouped_count: ungrouped_count as u32,
            total_count,
        }
    }

    pub fn problem_detail(&self, id: &str) -> ProblemDetailJs {
        let _span = xcpc_trace::span_with(
            "desktop",
            "problem_detail",
            || serde_json::json!({ "id": id }),
        );
        let (ws, referencing_contests) = {
            let core = self.session.core.lock().unwrap();
            let refs = core
                .index
                .contests()
                .into_iter()
                .filter(|(_, meta)| meta.problems.iter().any(|item| item.id == id))
                .map(|(cid, _)| cid.to_owned())
                .collect();
            (core.workspace.clone(), refs)
        };
        let Some(ws) = ws else {
            return ProblemDetailJs {
                id: id.to_owned(),
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        let problem = match ws.load_problem(id) {
            Ok(p) => p,
            Err(e) => {
                return ProblemDetailJs {
                    id: id.to_owned(),
                    error: Some(e.to_string()),
                    ..Default::default()
                };
            }
        };

        let read_only = ws.is_read_only();
        let statement = match problem.statement(problem.default_language()) {
            Some(s) => workspace_text_file(s.file.path.clone(), s.file.text.clone(), read_only),
            None => empty_workspace_file(format!("{}/statement.md", problem.dir), read_only),
        };
        let statements = problem
            .statements
            .iter()
            .map(|s| workspace_text_file(s.file.path.clone(), s.file.text.clone(), read_only))
            .collect();
        let has_editorial = problem.editorial.is_some();
        let editorial = match &problem.editorial {
            Some(ed) => workspace_text_file(ed.path.clone(), ed.text.clone(), read_only),
            None => empty_workspace_file(format!("{}/editorial.md", problem.dir), read_only),
        };
        let samples = problem
            .samples
            .iter()
            .map(|s| SamplePairJs {
                name: s.name.clone(),
                input: s.input.clone(),
                output: s.output.clone(),
            })
            .collect();
        let solutions = ws.list_solutions(id).unwrap_or_default();
        let template_options_json =
            serde_json::to_string(&problem.meta.template_options).unwrap_or_else(|_| "{}".into());

        ProblemDetailJs {
            id: problem.id,
            title: problem.meta.title,
            group: problem.meta.group,
            difficulty: difficulty_to_js(problem.meta.difficulty),
            tags: problem.meta.tags,
            author: problem.meta.author,
            limits: limits_to_js(&problem.meta.limits),
            sources: problem.meta.sources.iter().map(source_to_js).collect(),
            statement,
            statements,
            editorial,
            has_editorial,
            samples,
            solutions,
            referencing_contests,
            template_options_json,
            error: None,
        }
    }

    pub fn read_solution(&self, id: &str, name: &str) -> WorkspaceFile {
        let path = format!("problems/{id}/solutions/{name}");
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return WorkspaceFile {
                path,
                read_only: true,
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        match ws.read_solution(id, name) {
            Ok(text) => WorkspaceFile {
                path,
                hash: content_hash(text.as_bytes()),
                text,
                read_only: true,
                error: None,
            },
            Err(e) => WorkspaceFile {
                path,
                text: String::new(),
                hash: String::new(),
                read_only: true,
                error: Some(e.to_string()),
            },
        }
    }

    /// Assembles a standalone Markdown statement for `id` with its `samples/` embedded
    /// before `## 提示` / `## Note` (without modifying the source file on disk).
    pub fn export_markdown_with_samples(
        &self,
        id: &str,
        unsaved_statement: Option<&str>,
    ) -> Result<String, String> {
        let ws = self
            .session
            .core
            .lock()
            .unwrap()
            .workspace
            .clone()
            .ok_or_else(|| "当前没有打开工作区".to_owned())?;
        let problem = ws.load_problem(id).map_err(|e| e.human_message())?;
        let lang = problem.default_language();
        let stmt = match unsaved_statement {
            Some(text) => text.to_owned(),
            None => problem
                .statement(lang)
                .map(|s| s.file.text.clone())
                .unwrap_or_default(),
        };
        Ok(xcpc_convert::markdown_with_samples(
            &stmt,
            &problem.samples,
            lang,
        ))
    }

    pub fn suggest_problem_slug(&self, title: &str) -> String {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let existing: std::collections::HashSet<String> = ws
            .as_ref()
            .and_then(|w| w.list_problems().ok())
            .map(|list| list.into_iter().collect())
            .unwrap_or_default();
        xcpc_domain::generate_unique_slug(title, "problem", |cand| existing.contains(cand))
    }

    pub fn create_problem(&self, id: &str, title: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let effective_id = if id.trim().is_empty() {
            let existing: std::collections::HashSet<String> = ws
                .list_problems()
                .map(|list| list.into_iter().collect())
                .unwrap_or_default();
            xcpc_domain::generate_unique_slug(title, "problem", |cand| existing.contains(cand))
        } else {
            id.trim().to_owned()
        };
        match ws.create_problem(&effective_id, title) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_problem(&ws, &effective_id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn duplicate_problem(
        &self,
        source_id: &str,
        new_id: &str,
        title: Option<&str>,
    ) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.duplicate_problem(source_id, new_id, title) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_problem(&ws, new_id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn update_problem_meta(&self, id: &str, patch: ProblemMetaPatchJs) -> ActionResult {
        let _span = xcpc_trace::span_with(
            "desktop",
            "update_problem_meta",
            || serde_json::json!({ "id": id }),
        );
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let core_patch = match patch.into_core() {
            Ok(p) => p,
            Err(msg) => return ActionResult::err("invalid_argument", msg),
        };
        match ws.update_problem_meta(id, &core_patch) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_problem(&ws, id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn delete_problem(&self, id: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.delete_problem(id) {
            Ok(()) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_problem(&ws, id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    // ---- Persistent problem groups & synchronous batch mutations -----------------------

    pub fn create_group(&self, name: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.create_group(name) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_path(&ws, WORKSPACE_FILE);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn rename_group(&self, old_name: &str, new_name: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.rename_group(old_name, new_name) {
            Ok(_) => {
                if let Ok(idx) = WorkspaceIndex::scan(&ws) {
                    self.session.core.lock().unwrap().index = std::sync::Arc::new(idx);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn delete_group(&self, name: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.delete_group(name) {
            Ok(_) => {
                if let Ok(idx) = WorkspaceIndex::scan(&ws) {
                    self.session.core.lock().unwrap().index = std::sync::Arc::new(idx);
                }
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn reorder_groups(&self, names: &[String]) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.reorder_groups(names) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_path(&ws, WORKSPACE_FILE);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn batch_set_group(&self, ids: &[String], group: Option<&str>) -> BatchMutationResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return BatchMutationResultJs::err("no_workspace", "no workspace open");
        };
        match ws.batch_set_group(ids, group) {
            Ok(report) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_path(&ws, WORKSPACE_FILE);
                    for item in &report.items {
                        if item.status == BatchItemStatus::Ok {
                            let _ = core.index_mut().refresh_problem(&ws, &item.id);
                        }
                    }
                }
                if report.succeeded > 0 || group.is_some() {
                    self.invalidate_cache();
                }
                BatchMutationResultJs::from_report(report)
            }
            Err(e) => BatchMutationResultJs::from_storage_err(e),
        }
    }

    pub fn batch_edit_tags(
        &self,
        ids: &[String],
        add: &[String],
        remove: &[String],
    ) -> BatchMutationResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return BatchMutationResultJs::err("no_workspace", "no workspace open");
        };
        match ws.batch_edit_tags(ids, add, remove) {
            Ok(report) => {
                if report.succeeded > 0 {
                    {
                        let mut core = self.session.core.lock().unwrap();
                        for item in &report.items {
                            if item.status == BatchItemStatus::Ok {
                                let _ = core.index_mut().refresh_problem(&ws, &item.id);
                            }
                        }
                    }
                    self.invalidate_cache();
                }
                BatchMutationResultJs::from_report(report)
            }
            Err(e) => BatchMutationResultJs::from_storage_err(e),
        }
    }

    pub fn batch_set_difficulty(
        &self,
        ids: &[String],
        difficulty: Option<u32>,
    ) -> BatchMutationResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return BatchMutationResultJs::err("no_workspace", "no workspace open");
        };
        let level = difficulty_from_js(difficulty);
        if difficulty.is_some() && level.is_none() {
            return BatchMutationResultJs::err("invalid", "difficulty must be 1..=5");
        }
        match ws.batch_set_difficulty(ids, level) {
            Ok(report) => {
                if report.succeeded > 0 {
                    {
                        let mut core = self.session.core.lock().unwrap();
                        for item in &report.items {
                            if item.status == BatchItemStatus::Ok {
                                let _ = core.index_mut().refresh_problem(&ws, &item.id);
                            }
                        }
                    }
                    self.invalidate_cache();
                }
                BatchMutationResultJs::from_report(report)
            }
            Err(e) => BatchMutationResultJs::from_storage_err(e),
        }
    }

    pub fn batch_add_to_contest(
        &self,
        contest_id: &str,
        problem_ids: &[String],
    ) -> BatchMutationResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return BatchMutationResultJs::err("no_workspace", "no workspace open");
        };
        match ws.batch_add_to_contest(contest_id, problem_ids) {
            Ok(res) => {
                if !res.added_ids.is_empty() {
                    let rel = format!("contests/{contest_id}/contest.toml");
                    let _ = self
                        .session
                        .core
                        .lock()
                        .unwrap()
                        .index_mut()
                        .refresh_path(&ws, &rel);
                    self.invalidate_cache();
                }
                BatchMutationResultJs::from_report(res.report)
            }
            Err(e) => BatchMutationResultJs::from_storage_err(e),
        }
    }

    pub fn batch_delete_problems(&self, ids: &[String]) -> BatchDeleteResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return BatchDeleteResultJs::err("no_workspace", "no workspace open");
        };
        match ws.batch_delete_problems(ids) {
            Ok(report) => {
                if report.succeeded > 0 {
                    {
                        let mut core = self.session.core.lock().unwrap();
                        for item in &report.items {
                            if item.status == BatchItemStatus::Ok {
                                let _ = core.index_mut().refresh_problem(&ws, &item.id);
                            }
                        }
                    }
                    self.invalidate_cache();
                }
                BatchDeleteResultJs::from_report(report)
            }
            Err(e) => BatchDeleteResultJs::from_storage_err(e),
        }
    }

    pub fn save_samples(&self, id: &str, samples: Vec<SamplePairJs>) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let pairs: Vec<(String, String)> =
            samples.into_iter().map(|s| (s.input, s.output)).collect();
        match ws.save_samples(id, &pairs) {
            Ok(()) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_problem(&ws, id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    // ---- Contest composition, overrides, stats, freeze & unfreeze ----------------------

    pub fn contest_detail(&self, id: &str) -> ContestDetailJs {
        let _span = xcpc_trace::span_with(
            "desktop",
            "contest_detail",
            || serde_json::json!({ "id": id }),
        );
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ContestDetailJs {
                id: id.to_owned(),
                error: Some("no workspace open".into()),
                ..Default::default()
            };
        };
        let contest = match ws.load_contest(id) {
            Ok(c) => c,
            Err(e) => {
                return ContestDetailJs {
                    id: id.to_owned(),
                    error: Some(e.to_string()),
                    ..Default::default()
                };
            }
        };

        let meta = &contest.meta;
        let frozen = meta.frozen;
        let default_show = meta.show_metadata;
        let effective_template = if frozen && let Some(snap) = ws.load_snapshot_template(id) {
            snap.template
        } else {
            meta.template
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| ws.default_template())
                .unwrap_or_else(|| "olymp-classic".into())
        };
        let effective_editorial_template = if frozen {
            ws.load_snapshot_editorial_template(id)
                .map(|s| s.template)
                .unwrap_or_else(|| effective_template.clone())
        } else {
            meta.editorial_template
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| ws.default_editorial_template())
                .unwrap_or_else(|| effective_template.clone())
        };
        let has_contest_template = ws.has_contest_template(id);
        let contest_template_json = if has_contest_template {
            let rel = format!("contests/{id}/template.typ");
            self.inspect_local_template_cached(&ws, &rel, |engine| {
                publish::inspect_contest_template(&ws, engine, id)
            })
            .and_then(|info| serde_json::to_string(&info).ok())
        } else {
            None
        };
        let template_options_json =
            serde_json::to_string(&meta.template_options).unwrap_or_else(|_| "{}".into());

        let (items, error) = if frozen {
            build_frozen_contest_items(&ws, &contest, default_show)
        } else {
            (
                self.build_live_contest_items(&ws, &contest, default_show),
                None,
            )
        };

        ContestDetailJs {
            id: contest.id,
            name: meta.name.clone(),
            location: meta.location.clone(),
            date: meta.date.clone(),
            author: meta.author.clone(),
            language: meta.language.name().to_owned(),
            template: meta.template.clone(),
            effective_template,
            editorial_template: meta.editorial_template.clone(),
            effective_editorial_template,
            has_contest_template,
            contest_template_json,
            template_options_json,
            show_metadata: meta.show_metadata,
            cover: meta.cover,
            has_cover: meta.has_cover(),
            blank_pages: meta.blank_pages,
            frozen,
            archived: meta.archived,
            items,
            error,
        }
    }

    fn build_live_contest_items(
        &self,
        ws: &xcpc_storage::Workspace,
        contest: &xcpc_storage::Contest,
        default_show: bool,
    ) -> Vec<ContestItemDetailJs> {
        let meta = &contest.meta;
        let indexed_items: Vec<(String, Option<bool>)> = {
            let core = self.session.core.lock().unwrap();
            meta.problems
                .iter()
                .map(|item| {
                    (
                        core.index.statement_path_for(&item.id, meta.language),
                        core.index.problem_has_package(&item.id),
                    )
                })
                .collect()
        };
        meta.problems
            .iter()
            .zip(indexed_items)
            .map(|(item, (stmt_path, indexed_has_pkg))| {
                build_live_contest_item(
                    ws,
                    &contest.id,
                    item,
                    stmt_path,
                    indexed_has_pkg,
                    default_show,
                )
            })
            .collect()
    }

    pub fn contest_stats(&self, id: &str) -> ContestStatsJs {
        let stats = {
            let core = self.session.core.lock().unwrap();
            if let Some(s) = core.index.contest_stats_by_id(id) {
                s
            } else {
                let Some(ws) = &core.workspace else {
                    return ContestStatsJs {
                        error: Some("no workspace open".into()),
                        ..Default::default()
                    };
                };
                match ws.load_contest(id) {
                    Ok(c) => core.index.contest_stats(&c.meta),
                    Err(e) => {
                        return ContestStatsJs {
                            error: Some(e.to_string()),
                            ..Default::default()
                        };
                    }
                }
            }
        };

        let tag_counts = stats
            .tag_counts
            .into_iter()
            .map(|(tag, count)| TagCountJs {
                tag,
                count: count as u32,
            })
            .collect();

        ContestStatsJs {
            problem_count: stats.problem_count as u32,
            difficulty_levels: stats
                .difficulty_distribution
                .levels
                .iter()
                .map(|&n| n as u32)
                .collect(),
            unrated_count: stats.difficulty_distribution.unrated as u32,
            tag_counts,
            error: None,
        }
    }

    pub fn create_contest(&self, id: &str, name: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if let Err(e) = check_id(id) {
            return ActionResult::from_storage_err(e.into());
        }
        let rel = format!("contests/{id}/contest.toml");
        if let Err(e) = ws.check_writable(&rel) {
            return ActionResult::from_storage_err(e);
        }
        match ws.resolve(&rel) {
            Ok(p) if p.exists() => {
                return ActionResult::err("conflict", format!("contest {id:?} already exists"));
            }
            Ok(_) => {}
            Err(e) => return ActionResult::from_storage_err(e),
        }
        let patch = ContestMetaPatch {
            name: Some(name.to_owned()),
            ..Default::default()
        };
        match ws.compose_contest(id, &[], Some(&patch)) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_contest(&ws, id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn compose_contest(&self, id: &str, problem_ids: &[String]) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.compose_contest(id, problem_ids, None) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_contest(&ws, id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn remove_problem_from_contest(&self, contest_id: &str, problem_id: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.remove_problem_from_contest(contest_id, problem_id) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_contest(&ws, contest_id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn update_contest_meta(&self, id: &str, patch: ContestMetaPatchJs) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let core_patch = match patch.into_core() {
            Ok(p) => p,
            Err(msg) => return ActionResult::err("invalid_argument", msg),
        };
        match ws.update_contest_meta(id, &core_patch) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_contest(&ws, id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn set_contest_archived(&self, id: &str, archived: bool) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.set_contest_archived(id, archived) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_contest(&ws, id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn set_override(
        &self,
        contest_id: &str,
        label: &str,
        patch: OverridePatchJs,
    ) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let core_patch = match patch.into_core() {
            Ok(p) => p,
            Err(msg) => return ActionResult::err("invalid_argument", msg),
        };
        match ws.set_override(contest_id, label, &core_patch) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_contest(&ws, contest_id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn freeze_contest(&self, id: &str) -> FreezeResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return FreezeResultJs {
                ok: false,
                frozen: false,
                error: Some("no workspace open".into()),
                code: Some("no_workspace".into()),
                ..Default::default()
            };
        };
        // `publish::prepare_freeze_contest` compiles statements (and optionally editorial)
        // and resolves template archives using `compiler.engine`, so clear `cached` &
        // `snapshot` to preserve the engine/cached span invariant, then drop `compiler`
        // before PDF serialization and snapshot disk writes in `commit_freeze_contest`.
        let prepared = {
            let mut compiler = self.render.compiler.lock().unwrap();
            compiler.sync_root(&ws);
            compiler.cached = None;
            *self.render.snapshot.lock().unwrap() = None;
            publish::prepare_freeze_contest(&ws, &mut compiler.engine, id)
        };
        let outcome = prepared.and_then(|p| publish::commit_freeze_contest(&ws, p));
        match outcome {
            Ok(outcome) => {
                let (first_err, diagnostics, _) = extract_report(&outcome.report);
                if outcome.frozen {
                    let _ = self
                        .session
                        .core
                        .lock()
                        .unwrap()
                        .index_mut()
                        .refresh_contest(&ws, id);
                    self.invalidate_cache();
                }
                FreezeResultJs {
                    ok: outcome.frozen,
                    frozen: outcome.frozen,
                    outputs: outcome.outputs,
                    diagnostics,
                    error: if outcome.frozen { None } else { first_err },
                    code: None,
                }
            }
            Err(e) => FreezeResultJs {
                ok: false,
                frozen: false,
                outputs: Vec::new(),
                diagnostics: Vec::new(),
                error: Some(e.human_message()),
                code: Some(e.code().to_owned()),
            },
        }
    }

    pub fn unfreeze_diff(&self, id: &str) -> UnfreezeDiffResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return UnfreezeDiffResultJs {
                ok: false,
                error: Some("no workspace open".into()),
                code: Some("no_workspace".into()),
                ..Default::default()
            };
        };
        match ws.unfreeze_diff(id) {
            Ok(diffs) => UnfreezeDiffResultJs {
                ok: true,
                diffs: diffs
                    .into_iter()
                    .map(|d| UnfreezeProblemDiffJs {
                        label: d.label,
                        problem_id: d.problem_id,
                        kinds: d
                            .kinds
                            .into_iter()
                            .map(|k| diff_kind_str(k).to_owned())
                            .collect(),
                        changed_files: d.changed_files,
                    })
                    .collect(),
                error: None,
                code: None,
            },
            Err(e) => UnfreezeDiffResultJs {
                ok: false,
                diffs: Vec::new(),
                error: Some(e.human_message()),
                code: Some(e.code().to_owned()),
            },
        }
    }

    pub fn unfreeze_contest(&self, id: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.unfreeze_contest(id) {
            Ok(_) => {
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index_mut()
                    .refresh_contest(&ws, id);
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }
}

/// The statement file set in `language` (`statement.md` for a problem that has none yet).
fn statement_path(p: &Problem, language: Language) -> String {
    p.statement(language)
        .map(|s| s.file.path.clone())
        .unwrap_or_else(|| format!("{}/statement.md", p.dir))
}

fn workspace_text_file(path: String, text: String, read_only: bool) -> WorkspaceFile {
    WorkspaceFile {
        path,
        hash: content_hash(text.as_bytes()),
        text,
        read_only,
        error: None,
    }
}

fn empty_workspace_file(path: String, read_only: bool) -> WorkspaceFile {
    WorkspaceFile {
        path,
        text: String::new(),
        hash: String::new(),
        read_only,
        error: None,
    }
}

fn build_frozen_contest_items(
    ws: &xcpc_storage::Workspace,
    contest: &xcpc_storage::Contest,
    default_show: bool,
) -> (Vec<ContestItemDetailJs>, Option<String>) {
    match ws.contest_problems(contest) {
        Ok(list) => {
            let items = list
                .into_iter()
                .map(|(item, p)| {
                    let show_metadata = item.show_metadata.unwrap_or(default_show);
                    let opts_json = serde_json::to_string(&p.meta.template_options)
                        .unwrap_or_else(|_| "{}".into());
                    ContestItemDetailJs {
                        label: item.label,
                        id: item.id,
                        missing: false,
                        title: p.meta.title.clone(),
                        original_title: p.meta.title.clone(),
                        limits: limits_to_js(&p.meta.limits),
                        original_limits: limits_to_js(&p.meta.limits),
                        show_metadata,
                        default_show_metadata: default_show,
                        overridden_title: false,
                        overridden_time: false,
                        overridden_memory: false,
                        overridden_input: false,
                        overridden_output: false,
                        overridden_show_metadata: false,
                        statement: statement_path(&p, contest.meta.language),
                        editorial: format!("{}/editorial.md", p.dir),
                        difficulty: difficulty_to_js(p.meta.difficulty),
                        tags: p.meta.tags,
                        options_json: opts_json.clone(),
                        original_options_json: opts_json,
                        override_options_json: "{}".into(),
                        package_status: None,
                    }
                })
                .collect();
            (items, None)
        }
        Err(e) => (Vec::new(), Some(e.to_string())),
    }
}

fn build_live_contest_item(
    ws: &xcpc_storage::Workspace,
    contest_id: &str,
    item: &xcpc_domain::ContestItem,
    stmt_path: String,
    indexed_has_pkg: Option<bool>,
    default_show: bool,
) -> ContestItemDetailJs {
    let overridden_title = item.title.is_some();
    let overridden_time = item.limits.as_ref().is_some_and(|l| l.time.is_some());
    let overridden_memory = item.limits.as_ref().is_some_and(|l| l.memory.is_some());
    let overridden_input = item.limits.as_ref().is_some_and(|l| l.input.is_some());
    let overridden_output = item.limits.as_ref().is_some_and(|l| l.output.is_some());
    let overridden_show_metadata = item.show_metadata.is_some();
    let show_metadata = item.show_metadata.unwrap_or(default_show);
    let override_options_json =
        serde_json::to_string(&item.options).unwrap_or_else(|_| "{}".into());

    match ws.load_problem_meta(&item.id) {
        Ok(p_meta) => {
            let effective = item.apply(&p_meta);
            let options_json =
                serde_json::to_string(&effective.template_options).unwrap_or_else(|_| "{}".into());
            let original_options_json =
                serde_json::to_string(&p_meta.template_options).unwrap_or_else(|_| "{}".into());
            let has_package = indexed_has_pkg.unwrap_or_else(|| {
                ws.resolve(&format!("problems/{}", item.id))
                    .ok()
                    .is_some_and(|dir| p_meta.has_package_in_dir(&dir))
            });
            ContestItemDetailJs {
                label: item.label.clone(),
                id: item.id.clone(),
                missing: false,
                title: effective.title,
                original_title: p_meta.title.clone(),
                limits: limits_to_js(&effective.limits),
                original_limits: limits_to_js(&p_meta.limits),
                show_metadata,
                default_show_metadata: default_show,
                overridden_title,
                overridden_time,
                overridden_memory,
                overridden_input,
                overridden_output,
                overridden_show_metadata,
                statement: stmt_path,
                editorial: format!("problems/{}/editorial.md", item.id),
                difficulty: difficulty_to_js(p_meta.difficulty),
                tags: p_meta.tags,
                options_json,
                original_options_json,
                override_options_json,
                package_status: package_status_fast(ws, &item.id, Some(contest_id), has_package),
            }
        }
        Err(_) => {
            let override_limits = item.limits.clone().unwrap_or_default();
            ContestItemDetailJs {
                label: item.label.clone(),
                id: item.id.clone(),
                missing: true,
                title: item.title.clone().unwrap_or_else(|| item.id.clone()),
                original_title: String::new(),
                limits: limits_to_js(&override_limits),
                original_limits: Default::default(),
                show_metadata,
                default_show_metadata: default_show,
                overridden_title,
                overridden_time,
                overridden_memory,
                overridden_input,
                overridden_output,
                overridden_show_metadata,
                statement: format!("problems/{}/statement.md", item.id),
                editorial: format!("problems/{}/editorial.md", item.id),
                difficulty: None,
                tags: Vec::new(),
                options_json: override_options_json.clone(),
                original_options_json: "{}".into(),
                override_options_json,
                package_status: None,
            }
        }
    }
}

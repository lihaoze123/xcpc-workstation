//! Problem library, group management, and contest composition/lifecycle tools.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use xcpc_domain::{
    ContestMetaPatch, GroupFilter, Language, LimitsPatch, OverridePatch, ProblemMetaPatch,
    SearchQuery,
};

use super::args::{
    ToolErr, fail, opt_bool, opt_bool_alias, opt_difficulty, opt_str, opt_str_vec,
    parse_namespaced_options_patch, patch_bool, patch_bool_alias, patch_difficulty, patch_str,
    reject_unknown_keys, req_str, req_str_vec, structured,
};
use super::{ToolCallOutcome, ToolDispatcher, views};

impl ToolDispatcher {
    pub(crate) fn tool_search_problems(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        let query = opt_str(args, "query").map_err(|m| fail("invalid_arguments", m))?;
        let text = opt_str(args, "text").map_err(|m| fail("invalid_arguments", m))?;
        let tags = opt_str_vec(args, "tags").map_err(|m| fail("invalid_arguments", m))?;
        let difficulty_min =
            opt_difficulty(args, "difficulty_min").map_err(|m| fail("invalid_arguments", m))?;
        let difficulty_max =
            opt_difficulty(args, "difficulty_max").map_err(|m| fail("invalid_arguments", m))?;
        let platform = opt_str(args, "platform").map_err(|m| fail("invalid_arguments", m))?;
        let group = opt_str(args, "group").map_err(|m| fail("invalid_arguments", m))?;
        let ungrouped = opt_bool(args, "ungrouped").map_err(|m| fail("invalid_arguments", m))?;

        if group.is_some() && ungrouped == Some(true) {
            return Err(fail(
                "invalid_arguments",
                "specify only one of `group` or `ungrouped`",
            ));
        }
        let group_filter = if ungrouped == Some(true) {
            Some(GroupFilter::Ungrouped)
        } else {
            group.map(GroupFilter::Named)
        };

        let search = SearchQuery {
            text: query.or(text),
            tags,
            difficulty_min,
            difficulty_max,
            platform,
            group: group_filter,
        };
        let problems = xcpc_app::publish::search_problems(&self.ws, &search)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(json!({
            "ok": true,
            "problems": problems,
        })))
    }

    pub(crate) fn tool_manage_groups(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &["action", "name", "new_name", "order"],
            "manage_groups",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let action = req_str(args, "action").map_err(|m| fail("invalid_arguments", m))?;
        match action.as_str() {
            "list" => {
                let (groups, ungrouped_count) = xcpc_app::library::list_groups(&self.ws)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "groups": groups,
                    "ungrouped_count": ungrouped_count,
                })))
            }
            "create" => {
                if self.ws.is_read_only() {
                    return Err(fail("read_only", "the workspace is open read-only"));
                }
                let name = req_str(args, "name").map_err(|m| fail("invalid_arguments", m))?;
                let norm = xcpc_app::library::create_group(&self.ws, &name)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "name": norm,
                })))
            }
            "rename" => {
                if self.ws.is_read_only() {
                    return Err(fail("read_only", "the workspace is open read-only"));
                }
                let name = req_str(args, "name").map_err(|m| fail("invalid_arguments", m))?;
                let new_name =
                    req_str(args, "new_name").map_err(|m| fail("invalid_arguments", m))?;
                let report = xcpc_app::library::rename_group(&self.ws, &name, &new_name)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "old_name": report.old_name,
                    "new_name": report.new_name,
                    "updated_problems": report.updated_problems,
                })))
            }
            "delete" => {
                if self.ws.is_read_only() {
                    return Err(fail("read_only", "the workspace is open read-only"));
                }
                let name = req_str(args, "name").map_err(|m| fail("invalid_arguments", m))?;
                let report = xcpc_app::library::delete_group(&self.ws, &name)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "name": report.name,
                    "ungrouped_problems": report.ungrouped_problems,
                })))
            }
            "reorder" => {
                if self.ws.is_read_only() {
                    return Err(fail("read_only", "the workspace is open read-only"));
                }
                let order = req_str_vec(args, "order").map_err(|m| fail("invalid_arguments", m))?;
                let groups = xcpc_app::library::reorder_groups(&self.ws, &order)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "groups": groups,
                })))
            }
            other => Err(fail(
                "invalid_arguments",
                format!(
                    "unknown action {other:?}: expected \"list\", \"create\", \"rename\", \"delete\", or \"reorder\""
                ),
            )),
        }
    }

    pub(crate) fn tool_batch_update_problems(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["ids", "group", "tags_add", "tags_remove", "difficulty"],
            "batch_update_problems",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let ids = req_str_vec(args, "ids").map_err(|m| fail("invalid_arguments", m))?;
        let group = patch_str(args, "group").map_err(|m| fail("invalid_arguments", m))?;
        let tags_add = opt_str_vec(args, "tags_add").map_err(|m| fail("invalid_arguments", m))?;
        let tags_remove =
            opt_str_vec(args, "tags_remove").map_err(|m| fail("invalid_arguments", m))?;
        let difficulty =
            patch_difficulty(args, "difficulty").map_err(|m| fail("invalid_arguments", m))?;

        let report = xcpc_app::library::batch_update_problems(
            &self.ws,
            &ids,
            &group,
            &tags_add,
            &tags_remove,
            &difficulty,
        )
        .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(
            serde_json::to_value(&report).expect("serializable"),
        ))
    }

    pub(crate) fn tool_batch_delete_problems(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(args, &["ids"], "batch_delete_problems")
            .map_err(|m| fail("invalid_arguments", m))?;
        let ids = req_str_vec(args, "ids").map_err(|m| fail("invalid_arguments", m))?;
        let report = xcpc_app::library::batch_delete_problems(&self.ws, &ids)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(
            serde_json::to_value(&report).expect("serializable"),
        ))
    }

    pub(crate) fn tool_get_problem(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let detail =
            views::problem_detail(&self.ws, &id).map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(
            serde_json::to_value(&detail).expect("serializable"),
        ))
    }

    pub(crate) fn tool_get_contest(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        let id = opt_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        match id {
            None => {
                let contests =
                    views::list_contests(&self.ws).map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "contests": contests,
                })))
            }
            Some(id) => {
                let detail = views::contest_detail(&self.ws, &mut self.engine, &id)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(
                    serde_json::to_value(&detail).expect("serializable"),
                ))
            }
        }
    }

    pub(crate) fn tool_write_problem(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let files_obj = args
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                fail(
                    "invalid_arguments",
                    "`files` is required and must be an object mapping relative paths to strings",
                )
            })?;
        let mut files = BTreeMap::new();
        for (k, v) in files_obj {
            let content = v.as_str().ok_or_else(|| {
                fail(
                    "invalid_arguments",
                    format!("`files[{k:?}]` must be a string"),
                )
            })?;
            files.insert(k.clone(), content.to_owned());
        }
        let expected_hash =
            opt_str(args, "expected_hash").map_err(|m| fail("invalid_arguments", m))?;

        let outcome =
            xcpc_app::library::write_problem_files(&self.ws, &id, &files, expected_hash.as_deref())
                .map_err(|e| fail(e.code(), e.to_string()))?;

        let mut payload = json!({
            "ok": true,
            "id": id,
            "hashes": outcome.hashes,
        });
        if !outcome.warnings.is_empty() {
            payload["warnings"] = serde_json::to_value(&outcome.warnings).expect("serializable");
        }
        Ok(structured(payload))
    }

    pub(crate) fn tool_compose_contest(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        const ALLOWED_KEYS: &[&str] = &[
            "id",
            "problems",
            "name",
            "location",
            "date",
            "author",
            "language",
            "template",
            "show-metadata",
            "show_metadata",
            "cover",
            "blank-pages",
            "blank_pages",
        ];
        reject_unknown_keys(args, ALLOWED_KEYS, "compose_contest")
            .map_err(|m| fail("invalid_arguments", m))?;

        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let problems = req_str_vec(args, "problems").map_err(|m| fail("invalid_arguments", m))?;

        let name = opt_str(args, "name").map_err(|m| fail("invalid_arguments", m))?;
        let location = patch_str(args, "location").map_err(|m| fail("invalid_arguments", m))?;
        let date = patch_str(args, "date").map_err(|m| fail("invalid_arguments", m))?;
        let author = patch_str(args, "author").map_err(|m| fail("invalid_arguments", m))?;
        let language = match opt_str(args, "language").map_err(|m| fail("invalid_arguments", m))? {
            None => None,
            Some(l) => Some(
                Language::parse(&l)
                    .ok_or_else(|| fail("invalid_arguments", format!("unknown language {l:?}")))?,
            ),
        };
        let template = patch_str(args, "template").map_err(|m| fail("invalid_arguments", m))?;
        let show_metadata = opt_bool_alias(args, "show-metadata", "show_metadata")
            .map_err(|m| fail("invalid_arguments", m))?;
        let cover = patch_bool(args, "cover").map_err(|m| fail("invalid_arguments", m))?;
        let blank_pages = opt_bool_alias(args, "blank-pages", "blank_pages")
            .map_err(|m| fail("invalid_arguments", m))?;

        let patch = ContestMetaPatch {
            name,
            location,
            date,
            author,
            language,
            template,
            show_metadata,
            cover,
            blank_pages,
            ..Default::default()
        };
        let has_patch = patch != ContestMetaPatch::default();
        let contest = xcpc_app::library::compose_contest(
            &self.ws,
            &id,
            &problems,
            has_patch.then_some(&patch),
        )
        .map_err(|e| fail(e.code(), e.to_string()))?;

        Ok(structured(json!({
            "ok": true,
            "id": contest.id,
            "dir": contest.dir,
            "meta": contest.meta,
        })))
    }

    pub(crate) fn tool_set_override(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        let contest_id = req_str(args, "contest").map_err(|m| fail("invalid_arguments", m))?;
        let label = req_str(args, "label").map_err(|m| fail("invalid_arguments", m))?;
        let fields = args
            .get("fields")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                fail(
                    "invalid_arguments",
                    "`fields` is required and must be an object",
                )
            })?;
        reject_unknown_keys(
            fields,
            &[
                "title",
                "limits",
                "show-metadata",
                "show_metadata",
                "options",
            ],
            "fields",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let title = patch_str(fields, "title").map_err(|m| fail("invalid_arguments", m))?;
        let show_metadata = patch_bool_alias(fields, "show-metadata", "show_metadata")
            .map_err(|m| fail("invalid_arguments", m))?;
        let limits = match fields.get("limits") {
            None => LimitsPatch::default(),
            Some(Value::Null) => LimitsPatch::clear_all(),
            Some(Value::Object(lim_obj)) => {
                reject_unknown_keys(lim_obj, &["time", "memory", "input", "output"], "limits")
                    .map_err(|m| fail("invalid_arguments", m))?;
                LimitsPatch {
                    time: patch_str(lim_obj, "time").map_err(|m| fail("invalid_arguments", m))?,
                    memory: patch_str(lim_obj, "memory")
                        .map_err(|m| fail("invalid_arguments", m))?,
                    input: patch_str(lim_obj, "input").map_err(|m| fail("invalid_arguments", m))?,
                    output: patch_str(lim_obj, "output")
                        .map_err(|m| fail("invalid_arguments", m))?,
                }
            }
            Some(_) => {
                return Err(fail(
                    "invalid_arguments",
                    "`fields.limits` must be an object or null",
                ));
            }
        };
        let options = match fields.get("options") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(Value::Object(outer)) => {
                parse_namespaced_options_patch(outer).map_err(|m| fail("invalid_arguments", m))?
            }
            Some(_) => {
                return Err(fail(
                    "invalid_arguments",
                    "`fields.options` must be an object mapping template IDs to option patches",
                ));
            }
        };

        let patch = OverridePatch {
            title,
            limits,
            show_metadata,
            options,
        };
        let contest =
            xcpc_app::library::set_contest_override(&self.ws, &contest_id, &label, &patch)
                .map_err(|e| fail(e.code(), e.to_string()))?;
        let item = contest.meta.problems.iter().find(|p| p.label == label);

        Ok(structured(json!({
            "ok": true,
            "contest": contest.id,
            "label": label,
            "item": item,
            "meta": contest.meta,
        })))
    }

    pub(crate) fn tool_set_template_options(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &["scope", "id", "template", "editorial_template", "options"],
            "set_template_options",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let scope = req_str(args, "scope").map_err(|m| fail("invalid_arguments", m))?;
        let template_patch =
            patch_str(args, "template").map_err(|m| fail("invalid_arguments", m))?;
        let editorial_template_patch =
            patch_str(args, "editorial_template").map_err(|m| fail("invalid_arguments", m))?;
        let options_patch = match args.get("options") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(Value::Object(outer)) => {
                parse_namespaced_options_patch(outer).map_err(|m| fail("invalid_arguments", m))?
            }
            Some(_) => {
                return Err(fail(
                    "invalid_arguments",
                    "`options` must be an object mapping template IDs to option patches",
                ));
            }
        };

        match scope.as_str() {
            "workspace" => {
                xcpc_app::library::update_workspace_templates(
                    &self.ws,
                    &template_patch,
                    &editorial_template_patch,
                    &options_patch,
                )
                .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "scope": "workspace",
                    "default": self.ws.default_template().unwrap_or_else(|| "olymp-classic".into()),
                    "default_editorial": self.ws.default_editorial_template(),
                    "workspace_options": self.ws.workspace_template_options(),
                })))
            }
            "contest" => {
                let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
                let patch = ContestMetaPatch {
                    template: template_patch,
                    editorial_template: editorial_template_patch,
                    template_options: options_patch,
                    ..Default::default()
                };
                let meta = xcpc_app::library::update_contest_meta(&self.ws, &id, &patch)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "scope": "contest",
                    "id": id,
                    "meta": meta,
                })))
            }
            "problem" => {
                let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
                let patch = ProblemMetaPatch {
                    template_options: options_patch,
                    ..Default::default()
                };
                let meta = xcpc_app::library::update_problem_meta(&self.ws, &id, &patch)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "scope": "problem",
                    "id": id,
                    "meta": meta,
                })))
            }
            other => Err(fail(
                "invalid_arguments",
                format!(
                    "unknown scope {other:?}: expected \"workspace\", \"contest\", or \"problem\""
                ),
            )),
        }
    }

    pub(crate) fn tool_duplicate_problem(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["source_id", "new_id", "title"], "duplicate_problem")
            .map_err(|m| fail("invalid_arguments", m))?;
        let source_id = req_str(args, "source_id").map_err(|m| fail("invalid_arguments", m))?;
        let new_id = req_str(args, "new_id").map_err(|m| fail("invalid_arguments", m))?;
        let title = opt_str(args, "title").map_err(|m| fail("invalid_arguments", m))?;
        let problem =
            xcpc_app::library::duplicate_problem(&self.ws, &source_id, &new_id, title.as_deref())
                .map_err(|e| fail(e.code(), e.to_string()))?;
        let statements: Vec<String> = problem
            .statements
            .iter()
            .map(|s| s.file.path.clone())
            .collect();
        Ok(structured(json!({
            "ok": true,
            "source_id": source_id,
            "id": problem.id,
            "title": problem.meta.title,
            "path": problem.dir,
            "statements": statements,
            "samples": problem.samples.len(),
            "has_editorial": problem.editorial.is_some(),
        })))
    }

    pub(crate) fn tool_set_contest_archived(
        &mut self,
        args: &Map<String, Value>,
        archived: bool,
    ) -> Result<ToolCallOutcome, ToolErr> {
        let tool_name = if archived {
            "archive_contest"
        } else {
            "unarchive_contest"
        };
        reject_unknown_keys(args, &["id"], tool_name).map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let meta = xcpc_app::library::set_contest_archived(&self.ws, &id, archived)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(json!({
            "ok": true,
            "id": id,
            "archived": meta.archived,
            "frozen": meta.frozen,
        })))
    }

    pub(crate) fn tool_freeze_contest(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let outcome =
            xcpc_app::library::freeze_contest_with_engine(&self.ws, &mut self.engine, &id)
                .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&outcome.report).expect("serializable");
        value["id"] = json!(id);
        value["frozen"] = json!(outcome.frozen);
        value["outputs"] = json!(outcome.outputs);
        value["ok"] = json!(outcome.frozen);
        Ok(structured(value))
    }
}

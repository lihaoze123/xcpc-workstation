//! Training analytics, skill tree progression, problem sheets, training logs, ingestion,
//! OJ platform metadata, and practice queue binding tools.

use serde_json::{Map, Value, json};
use xcpc_domain::TrainingLogStatus;

use super::args::{
    ToolErr, fail, mcp_data_dir, opt_bool, opt_difficulty, opt_i32, opt_str, opt_str_vec,
    opt_str_vec_present, reject_unknown_keys, req_str, req_str_vec, structured, sync_err,
    training_err,
};
use super::{ToolCallOutcome, ToolDispatcher};

impl ToolDispatcher {
    pub(crate) fn tool_get_training_dashboard(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &["window", "heatmap_year", "tag_min_difficulty"],
            "get_training_dashboard",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let window = match opt_str(args, "window").map_err(|m| fail("invalid_arguments", m))? {
            None => xcpc_sync::TimeWindow::All,
            Some(raw) => raw
                .parse::<xcpc_sync::TimeWindow>()
                .map_err(|m| fail("invalid_arguments", m))?,
        };
        let heatmap_year =
            opt_i32(args, "heatmap_year").map_err(|m| fail("invalid_arguments", m))?;
        let tag_min_difficulty =
            opt_difficulty(args, "tag_min_difficulty").map_err(|m| fail("invalid_arguments", m))?;

        let data_dir = mcp_data_dir()?;
        let query = xcpc_sync::TrainingDashboardQuery {
            window,
            heatmap_year,
            tag_min_difficulty,
            platform: None,
            now_unix: None,
        };
        let dashboard =
            xcpc_app::training::compute_training_dashboard(&data_dir, Some(&self.ws), &query)
                .map_err(training_err)?;
        let mut value = serde_json::to_value(&dashboard).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_get_training_progression(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["preset"], "get_training_progression")
            .map_err(|m| fail("invalid_arguments", m))?;
        let preset = opt_str(args, "preset")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());

        let data_dir = mcp_data_dir()?;
        let progression = xcpc_app::training::compute_training_progression(
            &data_dir,
            Some(&self.ws),
            preset.as_deref(),
        )
        .map_err(training_err)?;
        let learning_nodes: Vec<&xcpc_sync::SkillNodeState> = progression
            .nodes
            .iter()
            .filter(|n| n.level == xcpc_domain::MasteryLevel::Learning)
            .collect();
        let recommended_next: Vec<&xcpc_sync::SkillNodeState> = progression
            .nodes
            .iter()
            .filter(|n| n.recommended_next)
            .collect();

        let mut value = serde_json::to_value(&progression).expect("serializable");
        value["ok"] = json!(true);
        value["learning_nodes"] = serde_json::to_value(&learning_nodes).expect("serializable");
        value["recommended_next"] = serde_json::to_value(&recommended_next).expect("serializable");
        Ok(structured(value))
    }

    pub(crate) fn tool_set_skill_status(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(args, &["node_id", "status"], "set_skill_status")
            .map_err(|m| fail("invalid_arguments", m))?;

        let node_id = req_str(args, "node_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if node_id.is_empty() {
            return Err(fail("invalid_arguments", "node_id cannot be empty"));
        }
        let status_raw = req_str(args, "status").map_err(|m| fail("invalid_arguments", m))?;
        let parsed_status = status_raw
            .trim()
            .parse::<xcpc_domain::SkillManualStatus>()
            .map_err(|m| fail("invalid_arguments", m))?;

        let data_dir = mcp_data_dir()?;
        let outcome =
            xcpc_app::training::set_skill_node_status(&self.ws, &data_dir, &node_id, parsed_status)
                .map_err(training_err)?;

        Ok(structured(json!({
            "ok": true,
            "node_id": outcome.node_id,
            "status": outcome.status.to_string(),
            "node": outcome.node,
            "tree_summary": outcome.progression.tree_summary,
        })))
    }

    pub(crate) fn tool_list_problem_sheets(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &[], "list_problem_sheets")
            .map_err(|m| fail("invalid_arguments", m))?;
        let data_dir = mcp_data_dir()?;
        let sheets = xcpc_app::training::list_problem_sheets(&data_dir, Some(&self.ws))
            .map_err(training_err)?;
        Ok(structured(json!({
            "ok": true,
            "count": sheets.len(),
            "sheets": sheets,
        })))
    }

    pub(crate) fn tool_get_problem_sheet(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["sheet_id"], "get_problem_sheet")
            .map_err(|m| fail("invalid_arguments", m))?;
        let sheet_id = req_str(args, "sheet_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if sheet_id.is_empty() {
            return Err(fail("invalid_arguments", "sheet_id cannot be empty"));
        }
        let data_dir = mcp_data_dir()?;
        let sheet = xcpc_app::training::show_problem_sheet(&data_dir, Some(&self.ws), &sheet_id)
            .map_err(training_err)?;
        Ok(structured(json!({
            "ok": true,
            "sheet": sheet,
        })))
    }

    pub(crate) fn tool_upsert_problem_sheet(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["id", "name", "description", "attribution", "sections"],
            "upsert_problem_sheet",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let sheet: xcpc_domain::ProblemSheetDef =
            serde_json::from_value(Value::Object(args.clone()))
                .map_err(|e| fail("invalid_arguments", format!("invalid problem sheet: {e}")))?;

        let data_dir = mcp_data_dir()?;
        let derived = xcpc_app::training::upsert_workspace_sheet(&self.ws, &data_dir, &sheet)
            .map_err(training_err)?;
        Ok(structured(json!({
            "ok": true,
            "sheet_id": sheet.id,
            "sheet": derived,
        })))
    }

    pub(crate) fn tool_set_training_status(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["problem_id", "status", "platform", "source_id"],
            "set_training_status",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let problem_id = req_str(args, "problem_id").map_err(|m| fail("invalid_arguments", m))?;
        let status_raw = req_str(args, "status").map_err(|m| fail("invalid_arguments", m))?;
        let log_status = status_raw
            .parse::<TrainingLogStatus>()
            .map_err(|m| fail("invalid_arguments", m))?;
        let platform = opt_str(args, "platform")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let source_id = opt_str(args, "source_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());

        let source_override = match (platform.as_deref(), source_id.as_deref()) {
            (Some(p), Some(sid)) => Some((p, sid)),
            (None, None) => None,
            _ => {
                if xcpc_domain::parse_board_problem_ref(&problem_id).is_some() {
                    return Err(fail(
                        "invalid_arguments",
                        "`platform` / `source_id` do not apply to a `board:` problem",
                    ));
                }
                return Err(fail(
                    "invalid_arguments",
                    "specify both `platform` and `source_id`, or omit both",
                ));
            }
        };

        let data_dir = mcp_data_dir().ok();
        let outcome = xcpc_app::training::record_problem_training_status(
            &self.ws,
            data_dir.as_deref(),
            &problem_id,
            log_status,
            source_override,
        )
        .map_err(training_err)?;

        let payload = match outcome.synced {
            Some(synced) => json!({
                "ok": true,
                "problem_id": outcome.problem_id,
                "recorded": outcome.recorded,
                "status": outcome.status,
                "synced": {
                    "ac": synced.ac,
                    "attempted": synced.attempted,
                },
                "at": outcome.at,
            }),
            None => json!({
                "ok": true,
                "problem_id": outcome.problem_id,
                "recorded": outcome.recorded,
                "status": outcome.status,
                "at": outcome.at,
            }),
        };
        Ok(structured(payload))
    }

    pub(crate) fn tool_ingest_problem(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &[
                "url",
                "platform",
                "problem_key",
                "id",
                "title",
                "tags",
                "difficulty",
                "initial_status",
            ],
            "ingest_problem",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let url = opt_str(args, "url").map_err(|m| fail("invalid_arguments", m))?;
        let platform = opt_str(args, "platform").map_err(|m| fail("invalid_arguments", m))?;
        let problem_key = opt_str(args, "problem_key").map_err(|m| fail("invalid_arguments", m))?;
        let id = opt_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let title = opt_str(args, "title").map_err(|m| fail("invalid_arguments", m))?;
        let tags = opt_str_vec_present(args, "tags").map_err(|m| fail("invalid_arguments", m))?;
        let difficulty =
            opt_difficulty(args, "difficulty").map_err(|m| fail("invalid_arguments", m))?;
        let initial_status =
            match opt_str(args, "initial_status").map_err(|m| fail("invalid_arguments", m))? {
                None => None,
                Some(raw) => Some(
                    raw.parse::<TrainingLogStatus>()
                        .map_err(|m| fail("invalid_arguments", m))?,
                ),
            };

        let data_dir = mcp_data_dir()?;
        let req = xcpc_sync::IngestProblemRequest {
            url,
            platform,
            problem_key,
            id,
            title,
            tags,
            difficulty,
            initial_status,
        };
        let res = xcpc_app::library::ingest_problem(&self.ws, &data_dir, &req).map_err(sync_err)?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_log_training_record(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &[
                "problem_id",
                "title",
                "url",
                "platform",
                "difficulty",
                "tags",
                "status",
                "at",
                "note",
            ],
            "log_training_record",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let problem_id = opt_str(args, "problem_id").map_err(|m| fail("invalid_arguments", m))?;
        let title = opt_str(args, "title").map_err(|m| fail("invalid_arguments", m))?;
        let url = opt_str(args, "url").map_err(|m| fail("invalid_arguments", m))?;
        let platform = opt_str(args, "platform").map_err(|m| fail("invalid_arguments", m))?;
        let difficulty =
            opt_difficulty(args, "difficulty").map_err(|m| fail("invalid_arguments", m))?;
        let tags = opt_str_vec(args, "tags").map_err(|m| fail("invalid_arguments", m))?;
        let status = match opt_str(args, "status").map_err(|m| fail("invalid_arguments", m))? {
            None => TrainingLogStatus::Ac,
            Some(raw) => raw
                .parse::<TrainingLogStatus>()
                .map_err(|m| fail("invalid_arguments", m))?,
        };
        let at = opt_str(args, "at").map_err(|m| fail("invalid_arguments", m))?;
        let note = opt_str(args, "note").map_err(|m| fail("invalid_arguments", m))?;

        let data_dir = mcp_data_dir()?;
        let req = xcpc_sync::ManualLogRequest {
            problem_id,
            title,
            url,
            platform,
            difficulty,
            tags,
            status,
            at,
            note,
            ..Default::default()
        };
        let res = xcpc_app::training::log_training_record(&self.ws, &data_dir, &req)
            .map_err(training_err)?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_get_oj_platforms_metadata(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &[], "get_oj_platforms_metadata")
            .map_err(|m| fail("invalid_arguments", m))?;
        let data_dir = mcp_data_dir()?;
        let platforms = xcpc_app::plugins::list_oj_platforms_metadata(&data_dir)
            .map_err(|(code, msg)| fail(&code, msg))?;
        Ok(structured(json!({
            "ok": true,
            "count": platforms.len(),
            "platforms": platforms,
        })))
    }

    pub(crate) fn tool_set_training_difficulty(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(args, &["keys", "difficulty"], "set_training_difficulty")
            .map_err(|m| fail("invalid_arguments", m))?;
        let keys = req_str_vec(args, "keys").map_err(|m| fail("invalid_arguments", m))?;
        if !args.contains_key("difficulty") {
            return Err(fail(
                "invalid_arguments",
                "`difficulty` is required (1..=5, or null to clear)",
            ));
        }
        let difficulty =
            opt_difficulty(args, "difficulty").map_err(|m| fail("invalid_arguments", m))?;
        xcpc_app::training::set_training_difficulty(&self.ws, &keys, difficulty)
            .map_err(training_err)?;
        Ok(structured(json!({
            "ok": true,
            "keys": keys,
            "difficulty": difficulty,
        })))
    }

    pub(crate) fn tool_get_practice_view(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &[], "get_practice_view")
            .map_err(|m| fail("invalid_arguments", m))?;
        let data_dir = mcp_data_dir()?;
        let svc = self.open_info_service()?;
        let view = xcpc_app::training::practice_view_for_workspace(&svc, &self.ws, &data_dir)
            .map_err(|(code, msg)| fail(&code, msg))?;
        let mut value = serde_json::to_value(&view).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_bind_practice(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["contest_id", "contest_url", "problems"],
            "bind_practice",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let contest_id = req_str(args, "contest_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if contest_id.is_empty() {
            return Err(fail("invalid_arguments", "contest_id cannot be empty"));
        }
        let contest_url = opt_str(args, "contest_url").map_err(|m| fail("invalid_arguments", m))?;
        let problem_entries: Vec<(String, String)> = match args.get("problems") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(arr)) => {
                let mut out = Vec::with_capacity(arr.len());
                for (idx, item) in arr.iter().enumerate() {
                    let Some(obj) = item.as_object() else {
                        return Err(fail(
                            "invalid_arguments",
                            format!("`problems[{idx}]` must be an object"),
                        ));
                    };
                    reject_unknown_keys(obj, &["label", "url"], "bind_practice.problems[]")
                        .map_err(|m| fail("invalid_arguments", m))?;
                    let label = req_str(obj, "label")
                        .map_err(|m| fail("invalid_arguments", m))?
                        .trim()
                        .to_owned();
                    if label.is_empty() {
                        return Err(fail(
                            "invalid_arguments",
                            format!("`problems[{idx}].label` cannot be empty"),
                        ));
                    }
                    let url = req_str(obj, "url").map_err(|m| fail("invalid_arguments", m))?;
                    out.push((label, url));
                }
                out
            }
            Some(_) => {
                return Err(fail(
                    "invalid_arguments",
                    "`problems` must be an array of { label, url } objects",
                ));
            }
        };

        if contest_url.is_none() && problem_entries.is_empty() {
            return Err(fail(
                "invalid_arguments",
                "specify at least one of `contest_url` or non-empty `problems`",
            ));
        }

        let data_dir = mcp_data_dir()?;
        let mut contest_result: Option<xcpc_app::practice::BindContestResult> = None;
        let mut latest_bindings: Option<xcpc_domain::TrainingBindings> = None;

        if let Some(ref url) = contest_url {
            let info_db_path = super::info_mcp::resolve_info_db_path()?;
            let svc = xcpc_info::InfoService::open(&info_db_path)
                .map_err(|e| fail("db", e.to_string()))?;
            let (bindings, report) = xcpc_app::training::bind_practice_contest(
                &svc,
                &self.ws,
                &data_dir,
                &contest_id,
                url,
            )
            .map_err(|(code, msg)| fail(&code, msg))?;
            latest_bindings = Some(bindings);
            contest_result = Some(report);
        }

        let problems_updated = problem_entries.len();
        for (label, url) in &problem_entries {
            let bindings = xcpc_app::training::bind_practice_problem(
                &self.ws,
                &data_dir,
                &contest_id,
                label,
                url,
            )
            .map_err(|(code, msg)| fail(&code, msg))?;
            latest_bindings = Some(bindings);
        }

        let binding = latest_bindings
            .as_ref()
            .and_then(|b| b.contests.get(&contest_id))
            .cloned();

        Ok(structured(json!({
            "ok": true,
            "contest_id": contest_id,
            "contest_result": contest_result,
            "problems_updated": problems_updated,
            "binding": binding,
        })))
    }

    pub(crate) fn tool_list_training_submissions(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &[
                "by_problem",
                "unsolved_only",
                "platform",
                "verdict",
                "min_difficulty",
                "max_difficulty",
                "tag",
                "search",
                "limit",
                "offset",
            ],
            "list_training_submissions",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let by_problem = opt_bool(args, "by_problem")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let unsolved_only = opt_bool(args, "unsolved_only")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let platform = opt_str(args, "platform")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let verdict = opt_str(args, "verdict")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let min_difficulty =
            opt_difficulty(args, "min_difficulty").map_err(|m| fail("invalid_arguments", m))?;
        let max_difficulty =
            opt_difficulty(args, "max_difficulty").map_err(|m| fail("invalid_arguments", m))?;
        let tag = opt_str(args, "tag")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let search = opt_str(args, "search")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let limit = super::info_mcp::opt_usize(args, "limit")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(50)
            .clamp(1, 200);
        let offset =
            super::info_mcp::opt_usize(args, "offset").map_err(|m| fail("invalid_arguments", m))?;

        let data_dir = mcp_data_dir()?;
        let query = xcpc_sync::SubmissionsQuery {
            by_problem,
            platform,
            problem_key: None,
            verdict,
            unsolved_only,
            min_difficulty,
            max_difficulty,
            tag,
            search,
            limit: Some(limit),
            offset,
        };
        let page =
            xcpc_app::training::query_training_submissions(&data_dir, Some(&self.ws), &query)
                .map_err(training_err)?;
        let mut value = serde_json::to_value(&page).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    pub(crate) fn tool_list_upcoming_contests(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &["platform", "include_finished"],
            "list_upcoming_contests",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let platform = opt_str(args, "platform")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let include_finished = opt_bool(args, "include_finished")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);

        let data_dir = mcp_data_dir()?;
        let query = xcpc_sync::ContestsQuery {
            platform,
            include_finished,
            now_unix: None,
        };
        let contests =
            xcpc_app::training::query_training_contests(&data_dir, &query).map_err(training_err)?;
        Ok(structured(json!({
            "ok": true,
            "count": contests.len(),
            "contests": contests,
        })))
    }

    pub(crate) fn tool_add_problem_sheet_item(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &[
                "sheet_id",
                "section_id",
                "section_name",
                "section_skill_nodes",
                "items",
            ],
            "add_problem_sheet_item",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let sheet_id = req_str(args, "sheet_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if sheet_id.is_empty() {
            return Err(fail("invalid_arguments", "sheet_id cannot be empty"));
        }
        let section_id = req_str(args, "section_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if section_id.is_empty() {
            return Err(fail("invalid_arguments", "section_id cannot be empty"));
        }
        let section_name: Option<xcpc_domain::LocalizedText> =
            match args.get("section_name") {
                None | Some(Value::Null) => None,
                Some(v) => Some(serde_json::from_value(v.clone()).map_err(|e| {
                    fail("invalid_arguments", format!("invalid `section_name`: {e}"))
                })?),
            };
        let section_skill_nodes =
            opt_str_vec(args, "section_skill_nodes").map_err(|m| fail("invalid_arguments", m))?;
        let new_items: Vec<xcpc_domain::ProblemSheetItemDef> = match args.get("items") {
            Some(Value::Array(arr)) if !arr.is_empty() => {
                serde_json::from_value(Value::Array(arr.clone()))
                    .map_err(|e| fail("invalid_arguments", format!("invalid `items`: {e}")))?
            }
            _ => {
                return Err(fail(
                    "invalid_arguments",
                    "`items` must be a non-empty array of problem sheet item objects",
                ));
            }
        };

        let data_dir = mcp_data_dir()?;
        let outcome = xcpc_app::training::add_workspace_sheet_items(
            &self.ws,
            &data_dir,
            &sheet_id,
            &section_id,
            section_name,
            section_skill_nodes,
            new_items,
        )
        .map_err(training_err)?;
        Ok(structured(json!({
            "ok": true,
            "sheet_id": outcome.sheet_id,
            "section_id": outcome.section_id,
            "added": outcome.added,
            "skipped": outcome.skipped,
            "sheet": outcome.sheet,
        })))
    }

    pub(crate) fn tool_set_domain_skill_status(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(args, &["domain_id", "status"], "set_domain_skill_status")
            .map_err(|m| fail("invalid_arguments", m))?;

        let domain_id = req_str(args, "domain_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if domain_id.is_empty() {
            return Err(fail("invalid_arguments", "domain_id cannot be empty"));
        }
        let status_raw = req_str(args, "status").map_err(|m| fail("invalid_arguments", m))?;
        let parsed_status = status_raw
            .trim()
            .parse::<xcpc_domain::SkillManualStatus>()
            .map_err(|m| fail("invalid_arguments", m))?;

        let data_dir = mcp_data_dir()?;
        let outcome = xcpc_app::training::set_domain_skill_status(
            &self.ws,
            &data_dir,
            &domain_id,
            parsed_status,
        )
        .map_err(training_err)?;

        Ok(structured(json!({
            "ok": true,
            "domain_id": outcome.domain_id,
            "status": outcome.status.to_string(),
            "affected_nodes": outcome.affected_nodes,
            "tree_summary": outcome.progression.tree_summary,
        })))
    }
}

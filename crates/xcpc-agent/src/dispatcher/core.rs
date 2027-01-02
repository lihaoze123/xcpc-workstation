//! Shared synchronous XCPC tool dispatcher core (extracted from `xcpc-mcp`).
//!
//! Used symmetrically by both `xcpc mcp` (stdio JSON-RPC 2.0 shell) and the built-in AI
//! Agent's in-process `xcpc` gateway.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::Value;

pub(crate) use super::args::{
    ToolErr, fail, opt_bool, opt_str, opt_str_vec, opt_u32, reject_unknown_keys, req_str,
    structured,
};
use super::{ToolCallOutcome, ToolDispatcher, is_tool_read_only};

impl ToolDispatcher {
    /// Dispatch a single tool call with explicit `read_only` enforcement and optional `cancel` token.
    pub(crate) fn dispatch(
        &mut self,
        name: &str,
        args: &Value,
        read_only: bool,
        cancel: Option<Arc<AtomicBool>>,
    ) -> ToolCallOutcome {
        let Some(obj) = args.as_object() else {
            return if is_known_tool(name) {
                ToolCallOutcome::ToolError {
                    code: "invalid_arguments".to_owned(),
                    message: "`arguments` must be an object".to_owned(),
                }
            } else {
                ToolCallOutcome::UnknownTool {
                    name: name.to_owned(),
                }
            };
        };

        let effective_read_only = read_only || self.ws.is_read_only();
        if effective_read_only {
            // `manage_groups(action: "list")` is read-only; all other non-read-only tools are
            // blocked uniformly here (so `Ask` mode blocks mutations even on a writable workspace).
            let is_manage_groups_list = name == "manage_groups"
                && obj.get("action").and_then(Value::as_str) == Some("list");
            let is_stress_practice_ro = name == "stress_practice"
                && obj.get("save_hack").is_none_or(Value::is_null)
                && obj.get("save_to_samples").and_then(Value::as_bool) != Some(true);
            if is_known_tool(name)
                && !is_tool_read_only(name)
                && !is_manage_groups_list
                && !is_stress_practice_ro
            {
                return ToolCallOutcome::ToolError {
                    code: "read_only".to_owned(),
                    message: "the workspace is open read-only".to_owned(),
                };
            }
            if name == "run_external_solution"
                && obj.get("auto_build").and_then(Value::as_bool) == Some(true)
            {
                return ToolCallOutcome::ToolError {
                    code: "read_only".to_owned(),
                    message:
                        "cannot auto-build problem packages when the workspace is open read-only"
                            .to_owned(),
                };
            }
        }

        let res = match name {
            "compile_and_diagnose" => self.tool_compile_and_diagnose(obj),
            "render_page_png" => self.tool_render_page_png(obj),
            "export_pdf" => self.tool_export_pdf(obj),
            "list_templates" => self.tool_list_templates(obj),
            "add_template" => self.tool_add_template(obj),
            "search_problems" => self.tool_search_problems(obj),
            "manage_groups" => self.tool_manage_groups(obj),
            "batch_update_problems" => self.tool_batch_update_problems(obj),
            "batch_delete_problems" => self.tool_batch_delete_problems(obj),
            "get_problem" => self.tool_get_problem(obj),
            "get_contest" => self.tool_get_contest(obj),
            "write_problem" => self.tool_write_problem(obj),
            "duplicate_problem" => self.tool_duplicate_problem(obj),
            "compose_contest" => self.tool_compose_contest(obj),
            "set_override" => self.tool_set_override(obj),
            "set_template_options" => self.tool_set_template_options(obj),
            "freeze_contest" => self.tool_freeze_contest(obj),
            "archive_contest" => self.tool_set_contest_archived(obj, true),
            "unarchive_contest" => self.tool_set_contest_archived(obj, false),
            "inspect_package" => self.tool_inspect_package(obj),
            "inspect_test_case" => self.tool_inspect_test_case(obj),
            "init_package" => self.tool_init_package(obj),
            "build_package" => self.tool_build_package(obj),
            "stress_package" => self.tool_stress_package(obj, cancel),
            "audit_contest" => self.tool_audit_contest(obj),
            "run_external_solution" => self.tool_run_external_solution(obj),
            "import_polygon" => self.tool_import_polygon(obj),
            "import_xcpc_package" => self.tool_import_xcpc_package(obj),
            "export_oj_package" => self.tool_export_oj_package(obj),
            "export_xcpc_package" => self.tool_export_xcpc_package(obj),
            "run_practice" => self.tool_run_practice(obj, cancel),
            "stress_practice" => self.tool_stress_practice(obj, effective_read_only, cancel),
            "get_training_dashboard" => self.tool_get_training_dashboard(obj),
            "get_training_progression" => self.tool_get_training_progression(obj),
            "set_skill_status" => self.tool_set_skill_status(obj),
            "set_domain_skill_status" => self.tool_set_domain_skill_status(obj),
            "list_problem_sheets" => self.tool_list_problem_sheets(obj),
            "get_problem_sheet" => self.tool_get_problem_sheet(obj),
            "upsert_problem_sheet" => self.tool_upsert_problem_sheet(obj),
            "add_problem_sheet_item" => self.tool_add_problem_sheet_item(obj),
            "set_training_status" => self.tool_set_training_status(obj),
            "ingest_problem" => self.tool_ingest_problem(obj),
            "log_training_record" => self.tool_log_training_record(obj),
            "get_oj_platforms_metadata" => self.tool_get_oj_platforms_metadata(obj),
            "set_training_difficulty" => self.tool_set_training_difficulty(obj),
            "get_practice_view" => self.tool_get_practice_view(obj),
            "bind_practice" => self.tool_bind_practice(obj),
            "list_training_submissions" => self.tool_list_training_submissions(obj),
            "list_upcoming_contests" => self.tool_list_upcoming_contests(obj),
            "search_snippets" => self.tool_search_snippets(obj),
            "get_snippet" => self.tool_get_snippet(obj),
            "get_trd" => self.tool_get_trd(obj),
            "bundle_code" => self.tool_bundle_code(obj),
            "verify_snippet" => self.tool_verify_snippet(obj),
            "write_snippet" => self.tool_write_snippet(obj),
            "compose_trd" => self.tool_compose_trd(obj),
            "freeze_trd" => self.tool_freeze_trd(obj),
            "info_list_sources" => self.tool_info_list_sources(obj),
            "info_list_items" => self.tool_info_list_items(obj),
            "info_get_item" => self.tool_info_get_item(obj),
            "info_list_nav" => self.tool_info_list_nav(obj),
            "info_list_boards" => self.tool_info_list_boards(obj),
            "info_get_board_summary" => self.tool_info_get_board_summary(obj),
            "info_list_vp_sessions" => self.tool_info_list_vp_sessions(obj),
            "info_get_vp_detail" => self.tool_info_get_vp_detail(obj),
            "wiki_search" => self.tool_wiki_search(obj),
            "wiki_get_toc" => self.tool_wiki_get_toc(obj),
            "wiki_get_section" => self.tool_wiki_get_section(obj),
            "list_notes" => self.tool_list_notes(obj),
            "read_note" => self.tool_read_note(obj),
            "write_note" => self.tool_write_note(obj),
            "wiki_resolve_skill" => self.tool_wiki_resolve_skill(obj),
            _ => Err(None),
        };

        match res {
            Ok(outcome) => outcome,
            Err(Some((code, message))) => ToolCallOutcome::ToolError { code, message },
            Err(None) => ToolCallOutcome::UnknownTool {
                name: name.to_owned(),
            },
        }
    }
}

pub fn is_known_tool(name: &str) -> bool {
    matches!(
        name,
        "compile_and_diagnose"
            | "render_page_png"
            | "export_pdf"
            | "list_templates"
            | "add_template"
            | "search_problems"
            | "manage_groups"
            | "batch_update_problems"
            | "batch_delete_problems"
            | "get_problem"
            | "get_contest"
            | "write_problem"
            | "duplicate_problem"
            | "compose_contest"
            | "set_override"
            | "set_template_options"
            | "freeze_contest"
            | "archive_contest"
            | "unarchive_contest"
            | "inspect_package"
            | "inspect_test_case"
            | "init_package"
            | "build_package"
            | "stress_package"
            | "audit_contest"
            | "run_external_solution"
            | "import_polygon"
            | "import_xcpc_package"
            | "export_oj_package"
            | "export_xcpc_package"
            | "run_practice"
            | "stress_practice"
            | "get_training_dashboard"
            | "get_training_progression"
            | "set_skill_status"
            | "set_domain_skill_status"
            | "list_problem_sheets"
            | "get_problem_sheet"
            | "upsert_problem_sheet"
            | "add_problem_sheet_item"
            | "set_training_status"
            | "ingest_problem"
            | "log_training_record"
            | "get_oj_platforms_metadata"
            | "set_training_difficulty"
            | "get_practice_view"
            | "bind_practice"
            | "list_training_submissions"
            | "list_upcoming_contests"
            | "search_snippets"
            | "get_snippet"
            | "get_trd"
            | "bundle_code"
            | "verify_snippet"
            | "write_snippet"
            | "compose_trd"
            | "freeze_trd"
            | "info_list_sources"
            | "info_list_items"
            | "info_get_item"
            | "info_list_nav"
            | "info_list_boards"
            | "info_get_board_summary"
            | "info_list_vp_sessions"
            | "info_get_vp_detail"
            | "wiki_search"
            | "wiki_get_toc"
            | "wiki_get_section"
            | "list_notes"
            | "read_note"
            | "write_note"
            | "wiki_resolve_skill"
    )
}

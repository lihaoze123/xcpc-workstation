//! Publishing, Typst compilation/diagnostics, PNG rendering, PDF export, and template tools.

use std::path::Path;

use base64::Engine as _;
use serde_json::{Map, Value, json};

use super::args::{
    McpTarget, ToolErr, What, fail, opt_str, reject_unknown_keys, req_str, structured,
};
use super::{ToolCallOutcome, ToolDispatcher, ToolImage};

impl ToolDispatcher {
    pub(crate) fn tool_compile_and_diagnose(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        let what = What::parse(args).map_err(|m| fail("invalid_arguments", m))?;
        let report = match what.target {
            McpTarget::Trd(id) => {
                let cxx_override = super::practice::read_prefs_cxx_override();
                xcpc_app::publish::check_trd_with_engine(
                    &self.ws,
                    &mut self.engine,
                    &id,
                    cxx_override.as_deref(),
                )
                .map_err(|(code, msg)| fail(&code, msg))?
            }
            McpTarget::Publish(target) => {
                let (_, report) = xcpc_app::publish::check_with_engine(
                    &self.ws,
                    &mut self.engine,
                    &target,
                    what.kind,
                    what.language,
                )
                .map_err(|e| fail(e.code(), e.to_string()))?;
                report
            }
        };
        Ok(structured(
            serde_json::to_value(&report).expect("serializable"),
        ))
    }

    pub(crate) fn tool_render_page_png(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        let what = What::parse(args).map_err(|m| fail("invalid_arguments", m))?;
        let page = match args.get("page") {
            None | Some(Value::Null) => 1usize,
            Some(v) => v
                .as_u64()
                .ok_or_else(|| fail("invalid_arguments", "`page` must be a positive integer"))?
                as usize,
        };
        let scale = match args.get("scale") {
            None | Some(Value::Null) => 1.5_f32,
            Some(v) => {
                let s = v
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| fail("invalid_arguments", "`scale` must be a finite number"))?;
                s.clamp(0.5, 4.0) as f32
            }
        };
        let (compiled, report) = match what.target {
            McpTarget::Trd(id) => {
                xcpc_app::publish::compile_trd_with_engine(&self.ws, &mut self.engine, &id)
                    .map_err(|e| fail(e.code(), e.to_string()))?
            }
            McpTarget::Publish(target) => xcpc_app::publish::check_with_engine(
                &self.ws,
                &mut self.engine,
                &target,
                what.kind,
                what.language,
            )
            .map_err(|e| fail(e.code(), e.to_string()))?,
        };
        let Some(compiled) = compiled else {
            return Ok(structured(
                serde_json::to_value(&report).expect("serializable"),
            ));
        };
        let png = page
            .checked_sub(1)
            .and_then(|p| compiled.render_png(p, scale))
            .ok_or_else(|| {
                fail(
                    "no_such_page",
                    format!("page {page} of {}", compiled.page_count()),
                )
            })?;
        let page_count = compiled.page_count();
        let caption = format!("page {page} of {page_count}");
        let base64_data = base64::engine::general_purpose::STANDARD.encode(png);
        Ok(ToolCallOutcome::Success {
            structured: json!({
                "ok": true,
                "page": page,
                "page_count": page_count,
                "caption": caption,
            }),
            image: Some(ToolImage {
                mime_type: "image/png".to_owned(),
                base64_data,
                caption,
            }),
            is_error: false,
        })
    }

    pub(crate) fn tool_export_pdf(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        let what = What::parse(args).map_err(|m| fail("invalid_arguments", m))?;
        let output = opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))?;
        let (written, report) = match what.target {
            McpTarget::Trd(id) => xcpc_app::publish::export_trd_pdf_with_engine(
                &self.ws,
                &mut self.engine,
                &id,
                output.as_deref().map(Path::new),
            )
            .map_err(|e| fail(e.code(), e.to_string()))?,
            McpTarget::Publish(target) => xcpc_app::publish::export_pdf_with_engine(
                &self.ws,
                &mut self.engine,
                &target,
                what.kind,
                what.language,
                output.as_deref(),
            )
            .map_err(|(code, msg)| fail(&code, msg))?,
        };
        let mut value = serde_json::to_value(&report).expect("serializable");
        if let Some(rel) = written {
            value["output"] = json!(rel);
        }
        Ok(structured(value))
    }

    pub(crate) fn tool_list_templates(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &[], "list_templates")
            .map_err(|m| fail("invalid_arguments", m))?;
        let outcome = xcpc_app::publish::list_templates_with_engine(&self.ws, &mut self.engine);
        Ok(structured(json!({
            "ok": true,
            "default": outcome.default_template,
            "default_editorial": outcome.default_editorial_template,
            "workspace_options": outcome.workspace_options,
            "templates": outcome.templates,
            "presets": outcome.presets,
        })))
    }

    pub(crate) fn tool_add_template(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["preset", "name"], "add_template")
            .map_err(|m| fail("invalid_arguments", m))?;
        let preset = req_str(args, "preset").map_err(|m| fail("invalid_arguments", m))?;
        let name = opt_str(args, "name").map_err(|m| fail("invalid_arguments", m))?;
        let (id, rel) = xcpc_app::publish::add_preset_template(&self.ws, &preset, name.as_deref())
            .map_err(|e| fail(e.code(), e.to_string()))?;
        self.engine.reset_files();
        Ok(structured(json!({
            "ok": true,
            "preset": preset,
            "id": id,
            "path": rel,
        })))
    }
}

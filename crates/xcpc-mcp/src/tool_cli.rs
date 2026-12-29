//! Plugin tool CLI (`xcpc tool list|run`).

use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;

use crate::Cli;
use crate::cli_common::{Fatal, open_workspace_optional, resolve_data_dir, split_plugin_ref};

#[derive(Subcommand)]
pub(crate) enum ToolCommand {
    /// List all enabled tool plugins, their tools, and input schemas.
    List,
    /// Run a headless tool (`<plugin>:<tool>`) in the plugin QuickJS sandbox.
    Run {
        /// Tool reference in `<plugin>:<tool>` format.
        target: String,
        /// Input parameter (`key=value`; repeatable; numbers/booleans parsed as JSON).
        #[arg(long = "input", value_name = "KEY=VALUE")]
        inputs: Vec<String>,
        /// Input parameters as a JSON object (merged before `--input`).
        #[arg(long = "input-json", value_name = "JSON")]
        input_json: Option<String>,
    },
}

fn parse_tool_input_value(raw: &str) -> serde_json::Value {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw)
        && matches!(
            val,
            serde_json::Value::Number(_) | serde_json::Value::Bool(_)
        )
    {
        return val;
    }
    serde_json::Value::String(raw.to_owned())
}

pub(crate) fn run_tool(cli: &Cli, action: &ToolCommand) -> Result<ExitCode, Fatal> {
    let data_dir = resolve_data_dir()?;
    match action {
        ToolCommand::List => {
            let groups = xcpc_app::plugins::list_tools(&data_dir);
            if cli.json {
                let items: Vec<serde_json::Value> = groups
                    .iter()
                    .map(|g| {
                        let tools: Vec<serde_json::Value> = g
                            .tools
                            .iter()
                            .map(|t| {
                                let mut tv = serde_json::to_value(t).expect("serializable");
                                tv["ref"] = json!(format!("{}:{}", g.plugin_id, t.id));
                                tv
                            })
                            .collect();
                        json!({
                            "plugin_id": g.plugin_id,
                            "plugin_name": g.plugin_name,
                            "plugin_description": g.plugin_description,
                            "has_ui": g.has_ui,
                            "ui_entry": g.ui_entry,
                            "is_builtin": g.is_builtin,
                            "tools": tools,
                        })
                    })
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "plugins": items,
                    }))
                    .expect("serializable")
                );
            } else if groups.is_empty() {
                println!("no enabled tool plugins");
            } else {
                for g in &groups {
                    let ui_tag = if g.has_ui { " [ui]" } else { "" };
                    println!("{} — {}{ui_tag}", g.plugin_id, g.plugin_name);
                    if !g.plugin_description.is_empty() {
                        println!("  {}", g.plugin_description);
                    }
                    for t in &g.tools {
                        let inputs_desc: Vec<String> = t
                            .inputs
                            .iter()
                            .map(|inp| {
                                let req = if inp.required { "*" } else { "" };
                                format!("{}{req}:{}", inp.name, inp.kind)
                            })
                            .collect();
                        let schema_str = if inputs_desc.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", inputs_desc.join(", "))
                        };
                        println!("  {}:{}  {}{schema_str}", g.plugin_id, t.id, t.name);
                        if let Some(ref desc) = t.description
                            && !desc.is_empty()
                        {
                            println!("    {desc}");
                        }
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ToolCommand::Run {
            target,
            inputs,
            input_json,
        } => {
            let (plugin_id, tool_id) = split_plugin_ref(target, "tool")?;
            let mut map = serde_json::Map::new();
            if let Some(raw_json) = input_json {
                let parsed: serde_json::Value =
                    serde_json::from_str(raw_json).map_err(|e| Fatal {
                        code: "invalid_arguments",
                        message: format!("invalid --input-json: {e}"),
                        human: Some(format!("`--input-json` 不是有效的 JSON：{e}")),
                        exit_code: 2,
                    })?;
                let obj = parsed.as_object().ok_or_else(|| Fatal {
                    code: "invalid_arguments",
                    message: "--input-json must be a JSON object".to_owned(),
                    human: Some("`--input-json` 必须是 JSON 对象。".to_owned()),
                    exit_code: 2,
                })?;
                for (k, v) in obj {
                    map.insert(k.clone(), v.clone());
                }
            }
            for pair in inputs {
                let Some((k, v)) = pair.split_once('=') else {
                    return Err(Fatal {
                        code: "invalid_arguments",
                        message: format!("invalid --input {pair:?}: expected `key=value`"),
                        human: Some(format!(
                            "`--input` 参数格式应为 `key=value`，实际收到「{pair}」。"
                        )),
                        exit_code: 2,
                    });
                };
                let key = k.trim();
                if key.is_empty() {
                    return Err(Fatal {
                        code: "invalid_arguments",
                        message: format!("empty input key in --input {pair:?}"),
                        human: Some(format!("`--input` 键名不能为空：「{pair}」。")),
                        exit_code: 2,
                    });
                }
                map.insert(key.to_owned(), parse_tool_input_value(v));
            }

            let (needs_read, needs_write) =
                xcpc_app::plugins::plugin_workspace_permissions(&data_dir, plugin_id);
            let workspace = if needs_read || needs_write {
                open_workspace_optional(cli)?
            } else {
                None
            };
            let result = xcpc_app::plugins::run_tool(
                &data_dir,
                plugin_id,
                tool_id,
                serde_json::Value::Object(map),
                workspace,
                needs_read,
                needs_write,
            )?;

            if cli.json {
                let mut value = serde_json::to_value(&result).expect("serializable");
                value["ok"] = json!(true);
                value["plugin_id"] = json!(plugin_id);
                value["tool_id"] = json!(tool_id);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_tool_result(&result);
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn print_tool_result(result: &xcpc_plugin::ToolExecutionResult) {
    if let Some(ref summary) = result.summary
        && !summary.trim().is_empty()
    {
        println!("{summary}");
    }
    for (idx, block) in result.blocks.iter().enumerate() {
        if idx > 0
            || result
                .summary
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
        {
            println!();
        }
        match block {
            xcpc_plugin::ToolOutputBlock::Text { title, content, .. }
            | xcpc_plugin::ToolOutputBlock::Markdown { title, content } => {
                if let Some(t) = title {
                    println!("=== {t} ===");
                }
                println!("{content}");
            }
            xcpc_plugin::ToolOutputBlock::Table {
                title,
                headers,
                rows,
                ..
            } => {
                if let Some(t) = title {
                    println!("=== {t} ===");
                }
                let col_count = headers
                    .len()
                    .max(rows.iter().map(Vec::len).max().unwrap_or(0));
                if col_count == 0 {
                    continue;
                }
                let mut widths = vec![0usize; col_count];
                for (i, h) in headers.iter().enumerate() {
                    widths[i] = widths[i].max(h.chars().count());
                }
                for row in rows {
                    for (i, cell) in row.iter().enumerate() {
                        widths[i] = widths[i].max(cell.chars().count());
                    }
                }
                let format_row = |cells: &[String]| -> String {
                    (0..col_count)
                        .map(|i| {
                            let cell = cells.get(i).map(String::as_str).unwrap_or("");
                            let pad = widths[i].saturating_sub(cell.chars().count());
                            format!("{cell}{}", " ".repeat(pad))
                        })
                        .collect::<Vec<_>>()
                        .join("  ")
                };
                if !headers.is_empty() {
                    println!("{}", format_row(headers));
                    let sep: Vec<String> = widths.iter().map(|&w| "-".repeat(w.max(1))).collect();
                    println!("{}", sep.join("  "));
                }
                for row in rows {
                    println!("{}", format_row(row));
                }
            }
            xcpc_plugin::ToolOutputBlock::Graph {
                title,
                directed,
                weighted,
                nodes,
                edges,
                layout,
                ..
            } => {
                if let Some(t) = title {
                    println!("=== {t} ===");
                }
                let is_directed = directed.unwrap_or(false);
                let is_weighted = weighted.unwrap_or(false);
                println!(
                    "graph: {} node(s), {} edge(s), directed={}, weighted={}, layout={}",
                    nodes.len(),
                    edges.len(),
                    is_directed,
                    is_weighted,
                    layout.as_deref().unwrap_or("default")
                );
                for e in edges {
                    let arrow = if e.directed.unwrap_or(is_directed) {
                        "->"
                    } else {
                        "--"
                    };
                    match (&e.weight, &e.label) {
                        (Some(w), _) => println!("  {} {arrow} {} [w={w}]", e.from, e.to),
                        (None, Some(l)) => println!("  {} {arrow} {} [{l}]", e.from, e.to),
                        (None, None) => println!("  {} {arrow} {}", e.from, e.to),
                    }
                }
            }
            xcpc_plugin::ToolOutputBlock::Svg {
                title,
                svg,
                width,
                height,
            } => {
                if let Some(t) = title {
                    println!("=== {t} ===");
                }
                match (width, height) {
                    (Some(w), Some(h)) => println!("[svg {w}x{h}, {} bytes]", svg.len()),
                    _ => println!("[svg, {} bytes]", svg.len()),
                }
                println!("{svg}");
            }
            xcpc_plugin::ToolOutputBlock::Image {
                title,
                png_base64,
                width,
                height,
            } => {
                if let Some(t) = title {
                    println!("=== {t} ===");
                }
                match (width, height) {
                    (Some(w), Some(h)) => {
                        println!("[image/png {w}x{h}, {} base64 chars]", png_base64.len())
                    }
                    _ => println!("[image/png, {} base64 chars]", png_base64.len()),
                }
            }
        }
    }
}

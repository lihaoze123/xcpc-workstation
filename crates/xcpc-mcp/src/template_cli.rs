//! Template management CLI (`xcpc template list|schema|add|fork|eject`).

use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;

use crate::Cli;
use crate::cli_common::{Fatal, fonts, open_workspace};

#[derive(Subcommand)]
pub(crate) enum TemplateCommand {
    /// List workspace templates (`templates/*.typ`) and available preset seeds.
    List,
    /// Show the parsed declarative `#let schema` of one workspace template.
    Schema {
        /// Template ID under `templates/<name>.typ`.
        name: String,
    },
    /// Install a bundled preset seed (`olymp-classic`, `cnoi-classic`, `minimal`) into `templates/`.
    Add {
        /// Preset seed ID (`olymp-classic`, `cnoi-classic`, or `minimal`).
        preset: String,
        /// Target template ID under `templates/<name>.typ` (defaults to preset ID).
        name: Option<String>,
    },
    /// Fork an existing workspace template into `templates/<new_name>.typ`.
    Fork {
        /// Source workspace template ID.
        source: String,
        /// New template ID (slug under templates/).
        new_name: String,
    },
    /// Copy a mounted plugin template (`plugin:<plugin_id>/<template_id>` or `<plugin_id>/<template_id>`) into `templates/`.
    Eject {
        /// Plugin template reference (`plugin:<plugin_id>/<template_id>` or `<plugin_id>/<template_id>`).
        target: String,
        /// Optional target template ID under `templates/<name>.typ`.
        name: Option<String>,
    },
}

pub(crate) fn run_template(cli: &Cli, action: &TemplateCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        TemplateCommand::List => {
            let outcome = xcpc_app::publish::list_templates_with_fonts(&ws, &fonts(cli));
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "default": outcome.default_template,
                        "default_editorial": outcome.default_editorial_template,
                        "workspace_options": outcome.workspace_options,
                        "templates": outcome.templates,
                        "presets": outcome.presets,
                    }))
                    .expect("serializable")
                );
            } else {
                for tpl in &outcome.templates {
                    let is_def = tpl.id == outcome.default_template;
                    let is_ed =
                        outcome.default_editorial_template.as_deref() == Some(tpl.id.as_str());
                    let mark = match (is_def, is_ed) {
                        (true, true) => "*E",
                        (true, false) => "* ",
                        (false, true) => " E",
                        (false, false) => "  ",
                    };
                    println!(
                        "{mark}\t{}\t{}\t{}\t{} field(s)",
                        tpl.id,
                        tpl.path,
                        tpl.name.resolve("zh-CN"),
                        tpl.schema.fields.len()
                    );
                }
                if !outcome.presets.is_empty() {
                    println!("\npresets:");
                    for p in &outcome.presets {
                        println!(
                            "  {}\t{}\t{}",
                            p.id,
                            p.name.resolve("zh-CN"),
                            p.description.resolve("zh-CN")
                        );
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        TemplateCommand::Schema { name } => {
            let info = xcpc_app::publish::inspect_template_with_fonts(&ws, &fonts(cli), name)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "template": info,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("{} ({})", info.name.resolve("zh-CN"), info.id);
                if let Some(desc) = &info.description {
                    println!("{}", desc.resolve("zh-CN"));
                }
                for f in &info.schema.fields {
                    println!(
                        "  {}\t{:?}\t{:?}\t{}",
                        f.key,
                        f.scope,
                        f.field_type,
                        f.label.resolve("zh-CN")
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        TemplateCommand::Add { preset, name } => {
            let (id, rel) = xcpc_app::publish::add_preset_template(&ws, preset, name.as_deref())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "preset": preset,
                        "id": id,
                        "path": rel,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("installed preset {preset} -> {rel}");
            }
            Ok(ExitCode::SUCCESS)
        }
        TemplateCommand::Fork { source, new_name } => {
            let rel = xcpc_app::publish::fork_template(&ws, source, new_name)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source": source,
                        "id": new_name,
                        "path": rel,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("forked template {source} -> {rel}");
            }
            Ok(ExitCode::SUCCESS)
        }
        TemplateCommand::Eject { target, name } => {
            let normalized = if target.trim().starts_with("plugin:") {
                target.trim().to_owned()
            } else {
                format!("plugin:{}", target.trim())
            };
            let Some((pid, tid)) = xcpc_domain::parse_plugin_template_ref(&normalized) else {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: format!(
                        "invalid plugin template reference '{target}' (expected plugin:<plugin_id>/<template_id>)"
                    ),
                    human: Some(format!(
                        "无效的插件模板引用「{target}」，请使用 `plugin:<plugin_id>/<template_id>` 格式。"
                    )),
                    exit_code: 2,
                });
            };
            let (ejected_id, rel) = xcpc_app::publish::eject_plugin_template_with_fonts(
                &ws,
                &fonts(cli),
                pid,
                tid,
                name.as_deref(),
            )?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source": normalized,
                        "id": ejected_id,
                        "path": rel,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("ejected template {normalized} -> {rel}");
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

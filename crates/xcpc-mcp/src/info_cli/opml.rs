//! `xcpc info opml` subcommand handler.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;
use xcpc_info::InfoService;

use super::info_fatal;
use crate::{Cli, Fatal, open_workspace_optional};

#[derive(Subcommand)]
pub(crate) enum InfoOpmlCommand {
    /// Import native feed sources from an OPML 2.0 XML file.
    Import {
        /// Path to `.opml` / `.xml` file.
        file: PathBuf,
    },
    /// Export native `feed_url` sources to an OPML 2.0 XML file.
    Export {
        /// Output `.opml` file path.
        file: PathBuf,
    },
}

pub(super) fn run_opml(
    cli: &Cli,
    svc: &InfoService,
    action: &InfoOpmlCommand,
) -> Result<ExitCode, Fatal> {
    match action {
        InfoOpmlCommand::Import { file } => {
            let report = xcpc_app::info::import_opml_file(svc, file).map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "added": report.added,
                        "skipped_duplicates": report.skipped_duplicates,
                        "warnings": report.warnings,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "Imported {} feed(s), skipped {} duplicate(s).",
                    report.added.len(),
                    report.skipped_duplicates
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoOpmlCommand::Export { file } => {
            let bytes = if let Some(ws) = open_workspace_optional(cli)? {
                ws.check_external_or_workspace_writable(file)?;
                let xml = svc.export_opml_string(None).map_err(info_fatal)?;
                ws.write_explicit(file, xml.as_bytes())?;
                xml.len()
            } else {
                xcpc_app::info::export_opml_file(svc, file, None).map_err(info_fatal)?
            };
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "file": file.display().to_string(),
                        "bytes": bytes,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Exported OPML to {}", file.display());
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

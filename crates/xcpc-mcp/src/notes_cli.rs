//! Notes CLI (`xcpc notes list|show`).

use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;

use crate::Cli;
use crate::cli_common::{Fatal, open_workspace};

#[derive(Subcommand)]
pub(crate) enum NotesCommand {
    /// List notes, newest first.
    List {
        /// Only notes carrying this tag (without `#`).
        #[arg(long)]
        tag: Option<String>,
        /// Only notes linking this object: `<kind>:<target>` (e.g. `problems:board:<contest>/F`),
        /// `contest:<board_contest_id>` for a whole VP round, or a bare target.
        #[arg(long)]
        link: Option<String>,
    },
    /// Show one note.
    Show {
        /// Note id (its file stem under `notes/`).
        id: String,
    },
}

pub(crate) fn run_notes(cli: &Cli, action: &NotesCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        NotesCommand::List { tag, link } => {
            let notes = xcpc_app::notes::list_notes(&ws, tag.as_deref(), link.as_deref())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({ "ok": true, "notes": notes }))
                        .expect("serializable")
                );
            } else {
                for n in notes {
                    let first = n.body.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
                    println!("{}\t{}", n.id, first);
                }
            }
        }
        NotesCommand::Show { id } => {
            let note = xcpc_app::notes::read_note(&ws, id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({ "ok": true, "note": note }))
                        .expect("serializable")
                );
            } else {
                println!("{}\n", note.created);
                println!("{}", note.body);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

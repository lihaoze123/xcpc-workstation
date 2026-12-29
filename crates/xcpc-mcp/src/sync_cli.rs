//! OJ account/submission sync CLI (`xcpc sync` and `xcpc sync handle`).

use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;

use crate::Cli;
use crate::cli_common::{Fatal, exit_code_for_ok, resolve_data_dir};

#[derive(Subcommand)]
pub(crate) enum SyncCommand {
    /// Get, set, or clear the configured handle for an OJ platform.
    Handle {
        /// Platform ID (e.g. codeforces, atcoder).
        platform: String,
        /// Handle to set (omit to show current handle).
        #[arg(conflicts_with = "clear")]
        handle: Option<String>,
        /// Clear the configured handle for this platform.
        #[arg(long)]
        clear: bool,
    },
}

pub(crate) fn run_sync(
    cli: &Cli,
    action: Option<&SyncCommand>,
    platform: Option<&str>,
    full: bool,
) -> Result<ExitCode, Fatal> {
    if cli.read_only {
        let is_mutating = match action {
            None => true,
            Some(SyncCommand::Handle { handle, clear, .. }) => *clear || handle.is_some(),
        };
        if is_mutating {
            return Err(xcpc_storage::Error::ReadOnly.into());
        }
    }
    let data_dir = resolve_data_dir()?;
    match action {
        Some(SyncCommand::Handle {
            platform,
            handle,
            clear,
        }) => {
            let platform_norm = platform.trim().to_ascii_lowercase();
            if platform_norm.is_empty() {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "platform ID cannot be empty".to_owned(),
                    human: Some("平台 ID 不能为空。".to_owned()),
                    exit_code: 2,
                });
            }
            if *clear {
                xcpc_app::sync::clear_handle(&data_dir, &platform_norm)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "platform": platform_norm,
                            "handle": serde_json::Value::Null,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("cleared handle for {platform_norm}");
                }
            } else if let Some(h) = handle {
                let saved = xcpc_app::sync::set_handle(&data_dir, &platform_norm, h)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "platform": platform_norm,
                            "handle": saved,
                        }))
                        .expect("serializable")
                    );
                } else if let Some(ref val) = saved {
                    println!("set {platform_norm} handle to {val}");
                } else {
                    println!("cleared handle for {platform_norm}");
                }
            } else {
                let current = xcpc_app::sync::get_handle(&data_dir, &platform_norm)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "platform": platform_norm,
                            "handle": current,
                        }))
                        .expect("serializable")
                    );
                } else if let Some(val) = current {
                    println!("{platform_norm}\t{val}");
                } else {
                    println!("{platform_norm}\t(not set)");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        None => {
            let report = xcpc_app::sync::run_sync(
                &data_dir,
                &xcpc_sync::SyncOptions {
                    platform: platform.map(str::to_owned),
                    full,
                },
            )?;
            let all_ok = report.platforms.iter().all(|p| p.ok);
            if cli.json {
                let mut val = serde_json::to_value(&report).expect("serializable");
                val["ok"] = json!(all_ok);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&val).expect("serializable")
                );
            } else if report.platforms.is_empty() {
                println!(
                    "no enabled oj_source platforms with configured handles (synced_at: {})",
                    report.synced_at
                );
            } else {
                println!("synced at {}:", report.synced_at);
                for p in &report.platforms {
                    if p.ok {
                        println!(
                            "  [ok] {} ({}): submissions={} rating_history={} contests={} account={} summary={}",
                            p.platform,
                            p.handle,
                            p.submissions_synced,
                            p.rating_history_synced,
                            p.contests_synced,
                            p.account_synced,
                            p.summary_synced,
                        );
                    } else {
                        println!(
                            "  [error] {} ({}): {}",
                            p.platform,
                            p.handle,
                            p.error.as_deref().unwrap_or("sync failed")
                        );
                    }
                }
            }
            Ok(exit_code_for_ok(all_ok))
        }
    }
}

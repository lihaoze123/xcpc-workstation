//! `xcpc info wiki` subcommand handler.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;
use xcpc_info::{InfoService, WikiSearchQuery};
use xcpc_plugin::PluginManager;

use super::info_fatal;
use crate::{Cli, Fatal};

#[derive(Subcommand)]
pub(crate) enum InfoWikiCommand {
    /// Mount a local Markdown / MkDocs / Git checkout directory (zero-copy) and index it.
    Mount {
        /// Path to the local wiki directory (e.g. OI-wiki, CP-Algorithms, or personal notes).
        local_dir: PathBuf,
        /// Optional display name override.
        #[arg(long)]
        name: Option<String>,
    },
    /// Import a `.kpack.tar.zst` archive into `<dataDir>/wiki_packs/` and index it.
    #[command(name = "import-pack")]
    ImportPack {
        /// Path to the `.kpack.tar.zst` archive file.
        file: PathBuf,
    },
    /// List all mounted local directories, imported kpacks, and plugin knowledge packs.
    #[command(name = "list-packs")]
    ListPacks,
    /// Remove a mounted or imported wiki pack (preserves personal notes as orphaned).
    Remove {
        /// Wiki pack ID.
        pack_id: String,
    },
    /// Incrementally sync one wiki pack (or all packs when omitted).
    Sync {
        /// Optional wiki pack ID.
        pack_id: Option<String>,
        /// Force full re-parse regardless of stat/hash cache.
        #[arg(long)]
        force: bool,
    },
    /// Run 3-layer hybrid Chinese FTS5 search across offline wiki packs.
    Search {
        /// Search query (supports 1–2 char CJK, >=3 char trigram, and contest aliases like DP/SAM/BIT).
        query: String,
        /// Optional pack ID filter.
        #[arg(long)]
        pack: Option<String>,
        /// Optional skill node ID filter.
        #[arg(long)]
        skill: Option<String>,
        /// Maximum number of hits to return (default 8, max 50).
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Show the outline (TOC), license attribution, linked skills, and notes summary of a wiki doc.
    Toc {
        /// Logical wiki document UID.
        doc_uid: String,
    },
    /// Show a single H2/H3 (or `intro`) section of a wiki document.
    Section {
        /// Logical wiki document UID.
        doc_uid: String,
        /// Section ID (from `toc` or `search`).
        section_id: String,
        /// Optional code language filter (e.g. `cpp`, `python`, or `none`).
        #[arg(long)]
        lang: Option<String>,
        /// Omit parent H1 intro block.
        #[arg(long)]
        no_intro: bool,
        /// Truncate section body to at most this many characters.
        #[arg(long = "max-chars")]
        max_chars: Option<usize>,
    },
    /// Build a pure declarative `.kpack.tar.zst` archive with 64 MiB & CC BY-SA TASL gates.
    #[command(name = "pack-build")]
    PackBuild {
        /// Source directory containing `pack.toml` and docs.
        source_dir: PathBuf,
        /// Output directory for `.kpack.tar.zst` (and optional companion media pack).
        #[arg(long)]
        out: PathBuf,
    },
    /// Manually link a skill tree node ID to a wiki document (`origin = "user"`).
    Link {
        /// Skill tree node ID (e.g. `segtree`).
        skill: String,
        /// Target wiki document UID (e.g. `wd_...`).
        doc_uid: String,
        /// Optional heading anchor ID inside the target document.
        #[arg(long)]
        anchor: Option<String>,
        /// Link kind: `primary` (default) or `reference`.
        #[arg(long, default_value = "primary")]
        kind: String,
    },
    /// Remove a user-created skill-to-wiki link (`origin = "user"`).
    Unlink {
        /// Skill tree node ID.
        skill: String,
        /// Target wiki document UID.
        doc_uid: String,
    },
}

fn run_wiki_mount_or_import(
    cli: &Cli,
    svc: &mut InfoService,
    local_dir: Option<(&Path, Option<&str>)>,
    kpack_file: Option<&Path>,
) -> Result<ExitCode, Fatal> {
    let (verb, pack, report) = if let Some((dir, name)) = local_dir {
        let (p, r) = svc.wiki_mount_local(dir, name).map_err(info_fatal)?;
        ("Mounted wiki pack", p, r)
    } else if let Some(file) = kpack_file {
        let (p, r) = svc.wiki_import_kpack(file).map_err(info_fatal)?;
        ("Imported wiki kpack", p, r)
    } else {
        unreachable!()
    };
    if cli.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "pack": pack,
                "report": report,
            }))
            .expect("serializable")
        );
    } else {
        println!(
            "{verb} {} ({}) — {} docs, {} chunks ({} ms)",
            pack.pack_id, pack.name, pack.doc_count, report.chunks_indexed, report.elapsed_ms
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn run_wiki_list_and_sync(
    cli: &Cli,
    pm: &PluginManager,
    svc: &mut InfoService,
    action: &InfoWikiCommand,
) -> Result<ExitCode, Fatal> {
    match action {
        InfoWikiCommand::ListPacks => {
            if !cli.read_only {
                let _ = xcpc_app::info::sync_knowledge_packs_into_info_service(pm, svc);
            }
            let packs = svc.wiki_list_packs().map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "packs": packs,
                    }))
                    .expect("serializable")
                );
            } else if packs.is_empty() {
                println!("No wiki packs mounted.");
            } else {
                for p in &packs {
                    println!(
                        "{}\t{}\t{}\t{} docs\t{}",
                        p.pack_id, p.kind, p.layout_flavor, p.doc_count, p.name
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoWikiCommand::Remove { pack_id } => {
            let removed = svc.wiki_remove_pack(pack_id).map_err(info_fatal)?;
            if !removed {
                return Err(Fatal {
                    code: "not_found",
                    message: format!("wiki pack not found: {pack_id}"),
                    human: None,
                    exit_code: 2,
                });
            }
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "removed": pack_id,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Removed wiki pack {pack_id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoWikiCommand::Sync { pack_id, force } => {
            let _ = xcpc_app::info::sync_knowledge_packs_into_info_service(pm, svc);
            let reports = svc
                .wiki_sync(pack_id.as_deref(), *force)
                .map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "reports": reports,
                    }))
                    .expect("serializable")
                );
            } else if reports.is_empty() {
                println!("No wiki packs to sync.");
            } else {
                for r in &reports {
                    println!(
                        "{}\tscanned={} parsed={} skipped_stat={} skipped_hash={} chunks={} ({} ms)",
                        r.pack_id,
                        r.files_scanned,
                        r.files_parsed,
                        r.files_skipped_stat,
                        r.files_skipped_hash,
                        r.chunks_indexed,
                        r.elapsed_ms
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        _ => unreachable!(),
    }
}

fn run_wiki_read(
    cli: &Cli,
    svc: &InfoService,
    action: &InfoWikiCommand,
) -> Result<ExitCode, Fatal> {
    match action {
        InfoWikiCommand::Search {
            query,
            pack,
            skill,
            limit,
        } => {
            let hits = svc
                .wiki_search(&WikiSearchQuery {
                    query: query.clone(),
                    pack_id: pack.clone(),
                    skill_node_id: skill.clone(),
                    limit: *limit,
                })
                .map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "hits": hits,
                    }))
                    .expect("serializable")
                );
            } else if hits.is_empty() {
                println!("No wiki results for '{query}'.");
            } else {
                for h in &hits {
                    println!(
                        "{}\t{}\t{} ({}) — {}",
                        h.doc_uid, h.section_id, h.heading_path, h.pack_id, h.excerpt
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoWikiCommand::Toc { doc_uid } => {
            let toc = svc.wiki_get_toc(doc_uid).map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "toc": toc,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("# {} ({} / {})", toc.title, toc.pack_id, toc.rel_path);
                if let Some(ref lic) = toc.license {
                    println!("License: {lic}");
                }
                if !toc.skill_links.is_empty() {
                    let ids: Vec<&str> = toc
                        .skill_links
                        .iter()
                        .map(|l| l.skill_node_id.as_str())
                        .collect();
                    println!("Skills: {}", ids.join(", "));
                }
                for s in &toc.sections {
                    let langs = if s.code_languages.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", s.code_languages.join(","))
                    };
                    println!(
                        "  {}\t{} (~{} tok){}",
                        s.section_id, s.heading_path, s.est_tokens, langs
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoWikiCommand::Section {
            doc_uid,
            section_id,
            lang,
            no_intro,
            max_chars,
        } => {
            let section = svc
                .wiki_get_section(doc_uid, section_id, !*no_intro, lang.as_deref(), *max_chars)
                .map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "section": section,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("# {} ({})", section.heading_path, section.section_id);
                if let Some(ref intro) = section.intro_md {
                    println!("\n{intro}\n");
                }
                println!("{}", section.body_md);
            }
            Ok(ExitCode::SUCCESS)
        }
        _ => unreachable!(),
    }
}

fn run_wiki_build_and_links(
    cli: &Cli,
    svc: &InfoService,
    action: &InfoWikiCommand,
) -> Result<ExitCode, Fatal> {
    match action {
        InfoWikiCommand::PackBuild { source_dir, out } => {
            let report = svc.wiki_pack_build(source_dir, out).map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "report": report,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "Built kpack {} -> {} ({} bytes, {} files)",
                    report.pack_id, report.main_archive, report.main_bytes, report.file_count
                );
                if let Some(ref media) = report.media_archive {
                    println!(
                        "  Media companion -> {} ({} bytes, {} files)",
                        media, report.media_bytes, report.media_file_count
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoWikiCommand::Link {
            skill,
            doc_uid,
            anchor,
            kind,
        } => {
            let link = svc
                .wiki_link_skill(skill, doc_uid, anchor.as_deref(), Some(kind.as_str()))
                .map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "link": link,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "Linked skill '{}' -> {} (origin: {}, kind: {})",
                    link.skill_node_id, link.target_doc_uid, link.origin, link.link_kind
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoWikiCommand::Unlink { skill, doc_uid } => {
            let deleted = svc.wiki_unlink_skill(skill, doc_uid).map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "deleted": deleted,
                    }))
                    .expect("serializable")
                );
            } else if deleted {
                println!("Removed user skill link '{}' -> {}", skill, doc_uid);
            } else {
                println!(
                    "No user skill link found for '{}' -> {} (builtin/pack links are managed by their pack)",
                    skill, doc_uid
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        _ => unreachable!(),
    }
}

pub(super) fn run_wiki(
    cli: &Cli,
    pm: &PluginManager,
    svc: &mut InfoService,
    action: &InfoWikiCommand,
) -> Result<ExitCode, Fatal> {
    match action {
        InfoWikiCommand::Mount { local_dir, name } => {
            run_wiki_mount_or_import(cli, svc, Some((local_dir, name.as_deref())), None)
        }
        InfoWikiCommand::ImportPack { file } => {
            run_wiki_mount_or_import(cli, svc, None, Some(file))
        }
        InfoWikiCommand::ListPacks
        | InfoWikiCommand::Remove { .. }
        | InfoWikiCommand::Sync { .. } => run_wiki_list_and_sync(cli, pm, svc, action),
        InfoWikiCommand::Search { .. }
        | InfoWikiCommand::Toc { .. }
        | InfoWikiCommand::Section { .. } => run_wiki_read(cli, svc, action),
        InfoWikiCommand::PackBuild { .. }
        | InfoWikiCommand::Link { .. }
        | InfoWikiCommand::Unlink { .. } => run_wiki_build_and_links(cli, svc, action),
    }
}

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use xcpc_domain::{
    LimitsPatch, Patch, ProblemMetaPatch, ProblemSource, TrainingLogEntry, TrainingLogStatus,
    check_id,
};
use xcpc_plugin::{CredentialStore, HttpClient, PluginManager, SystemKeyringStore, UreqHttpClient};
use xcpc_storage::{CreateProblemOptions, Workspace};

use crate::analytics::parse_rfc3339_to_unix_secs;
use crate::db::SyncDb;
use crate::error::{Result, SyncError};
use crate::now_rfc3339_utc;
use crate::scheduler::{
    resolve_problem_url_offline, resolve_problem_url_with_manager, suggest_problem_slug,
};

/// Request payload for [`ingest_problem`] (from a synced submission, external URL, or manual input).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IngestProblemRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_status: Option<TrainingLogStatus>,
}

/// Outcome of [`ingest_problem`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IngestProblemResult {
    pub problem_id: String,
    pub created: bool,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ProblemSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Request payload for [`log_training_record`] (workspace check-in or standalone manual log).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualLogRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// OJ problem key, with `platform`: identifies the problem when `url` does not resolve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub status: TrainingLogStatus,
    /// 「加入做题」: write nothing when the problem already has a status in the logs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_existing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Default for ManualLogRequest {
    fn default() -> Self {
        Self {
            problem_id: None,
            title: None,
            url: None,
            platform: None,
            problem_key: None,
            rating: None,
            tags: Vec::new(),
            status: TrainingLogStatus::Ac,
            keep_existing: false,
            at: None,
            note: None,
        }
    }
}

/// Outcome of [`log_training_record`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualLogResult {
    pub entry: TrainingLogEntry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_problem_id: Option<String>,
}

/// Records a manual training entry into `training/logs.jsonl`, optionally enriching from
/// offline OJ URL parsing / local `oj_sync.db` cache.
pub fn log_training_record(
    workspace: &Workspace,
    data_dir: &Path,
    plugins: Option<&PluginManager>,
    req: &ManualLogRequest,
) -> Result<ManualLogResult> {
    if workspace.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }

    let req_problem_id = req
        .problem_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let req_title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let req_url = req.url.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let req_platform = req
        .platform
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let req_note = req.note.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let at = match req.at.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if parse_rfc3339_to_unix_secs(raw).is_none() {
                return Err(SyncError::InvalidInput(format!(
                    "invalid RFC3339 timestamp {raw:?}"
                )));
            }
            raw.to_string()
        }
        None => now_rfc3339_utc(),
    };

    // Deduplicate and clean explicit tags while preserving order.
    let mut cleaned_tags: Vec<String> = Vec::new();
    let mut seen_tags: HashSet<String> = HashSet::new();
    for raw_tag in &req.tags {
        let t = raw_tag.trim();
        if !t.is_empty() && seen_tags.insert(t.to_ascii_lowercase()) {
            cleaned_tags.push(t.to_string());
        }
    }

    // Offline-safe URL resolution (never blocks on network) when a URL is provided.
    let resolved = if let Some(url) = req_url {
        if let Some(pm) = plugins {
            resolve_problem_url_offline(pm, data_dir, url)
                .ok()
                .flatten()
        } else {
            let owned_pm = PluginManager::new(data_dir);
            resolve_problem_url_offline(&owned_pm, data_dir, url)
                .ok()
                .flatten()
        }
    } else {
        None
    };

    let mut source = resolved.as_ref().map(|r| ProblemSource {
        platform: r.platform.trim().to_ascii_lowercase(),
        id: r.problem_key.trim().to_string(),
        url: Some(r.url.clone()),
        difficulty: None,
    });

    if source.is_none()
        && let (Some(platform), Some(key)) = (
            req_platform.as_deref(),
            req.problem_key
                .as_deref()
                .map(str::trim)
                .filter(|k| !k.is_empty()),
        )
        && platform != "local"
    {
        source = Some(ProblemSource {
            platform: platform.to_owned(),
            id: key.to_owned(),
            url: req_url.map(str::to_owned),
            difficulty: None,
        });
    }

    let mut final_platform = req_platform
        .or_else(|| {
            resolved
                .as_ref()
                .map(|r| r.platform.trim().to_ascii_lowercase())
        })
        .filter(|s| !s.is_empty());
    let final_url = req_url
        .map(str::to_owned)
        .or_else(|| resolved.as_ref().map(|r| r.url.clone()));
    let final_title = req_title
        .map(str::to_owned)
        .or_else(|| resolved.as_ref().and_then(|r| r.title.clone()));
    let final_rating = req.rating.or_else(|| {
        resolved
            .as_ref()
            .and_then(|r| r.raw_rating)
            .and_then(|v| i32::try_from(v).ok())
    });
    let final_tags = if !cleaned_tags.is_empty() {
        cleaned_tags
    } else {
        resolved
            .as_ref()
            .map(|r| r.tags.clone())
            .unwrap_or_default()
    };

    let mut entry_problem_id: Option<String> = None;
    let mut library_problem_id: Option<String> = None;

    if let Some(board) = req_problem_id.and_then(xcpc_domain::parse_board_problem_ref) {
        source = Some(board);
        final_platform = None;
    } else if let Some(pid) = req_problem_id {
        let problem = workspace.load_problem(pid)?;
        if source.is_none() {
            source = problem.meta.sources.first().cloned();
        }
        if final_platform.is_none() {
            final_platform = source
                .as_ref()
                .map(|s| s.platform.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty());
        }
        entry_problem_id = Some(problem.id.clone());
        library_problem_id = Some(problem.id);
    } else if let Some(ref src) = source {
        library_problem_id = workspace.find_problem_by_source(&src.platform, &src.id)?;
    }

    let entry = TrainingLogEntry {
        at,
        problem_id: entry_problem_id,
        source,
        status: req.status,
        title: final_title,
        url: final_url,
        platform: final_platform,
        rating: final_rating,
        tags: final_tags,
        note: req_note.map(str::to_owned),
    };

    entry.validate().map_err(SyncError::InvalidInput)?;
    if req.keep_existing {
        let logs = workspace.read_training_logs()?;
        let pid = entry.problem_id.as_deref().unwrap_or("");
        let sources: Vec<ProblemSource> = entry.source.iter().cloned().collect();
        if (!pid.is_empty() || !sources.is_empty())
            && xcpc_domain::resolve_manual_status(&logs, pid, &sources).is_some()
        {
            return Ok(ManualLogResult {
                entry,
                library_problem_id,
            });
        }
    }
    workspace.append_training_log(&entry)?;

    Ok(ManualLogResult {
        entry,
        library_problem_id,
    })
}

/// Ingests an external OJ problem (by URL or `(platform, problem_key)`) into `workspace`.
///
/// - Enforces workspace read-only boundaries (`xcpc_storage::Error::ReadOnly`).
/// - Resolves `req.url` via enabled `oj_source` plugins when provided.
/// - Enriches metadata (`title`, `url`, `normalized_rating`, `tags`) from `<data_dir>/oj_sync.db`.
/// - Deduplicates by `[[source]]`: if a matching problem already exists in `workspace`, returns
///   `created: false` (still appending `initial_status` to `training/logs.jsonl` if provided).
/// - Otherwise creates the problem atomically via [`Workspace::create_problem_with_options`],
///   never writing training status into `problem.toml`.
pub fn ingest_problem(
    workspace: &Workspace,
    data_dir: &Path,
    plugins: Option<&PluginManager>,
    req: &IngestProblemRequest,
) -> Result<IngestProblemResult> {
    ingest_problem_inner(workspace, data_dir, plugins, req, true)
}

fn ingest_problem_inner(
    workspace: &Workspace,
    data_dir: &Path,
    plugins: Option<&PluginManager>,
    req: &IngestProblemRequest,
    allow_network: bool,
) -> Result<IngestProblemResult> {
    if workspace.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }

    let req_url = req.url.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let req_platform = req
        .platform
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let req_key = req
        .problem_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let req_title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let req_id = req.id.as_deref().map(str::trim).filter(|s| !s.is_empty());

    // 1. Resolve URL via enabled `oj_source` plugins if provided (always requesting full
    //    statement & samples when network is allowed so workspace files are populated).
    let mut resolved = if let Some(url) = req_url {
        if allow_network {
            let http: Arc<dyn HttpClient> = Arc::new(UreqHttpClient::new());
            let creds: Arc<dyn CredentialStore> = Arc::new(SystemKeyringStore::new());
            if let Some(pm) = plugins {
                resolve_problem_url_with_manager(pm, data_dir, &http, &creds, url, true)?
            } else {
                let owned_pm = PluginManager::new(data_dir);
                resolve_problem_url_with_manager(&owned_pm, data_dir, &http, &creds, url, true)?
            }
        } else if let Some(pm) = plugins {
            resolve_problem_url_offline(pm, data_dir, url)?
        } else {
            let owned_pm = PluginManager::new(data_dir);
            resolve_problem_url_offline(&owned_pm, data_dir, url)?
        }
    } else {
        None
    };

    let platform = resolved
        .as_ref()
        .map(|r| r.platform.trim().to_ascii_lowercase())
        .or_else(|| req_platform.map(str::to_ascii_lowercase));
    let problem_key = resolved
        .as_ref()
        .map(|r| r.problem_key.trim().to_string())
        .or_else(|| req_key.map(str::to_owned));

    // 2. Enrich from `<data_dir>/oj_sync.db` (`oj_problem_meta` + `oj_submissions` fallback).
    let cached = if let (Some(p), Some(k)) = (platform.as_deref(), problem_key.as_deref())
        && SyncDb::db_path(data_dir).exists()
    {
        let db = SyncDb::open(data_dir)?;
        db.lookup_problem_meta(p, k)?
    } else {
        None
    };

    let final_url = resolved
        .as_ref()
        .map(|r| r.url.clone())
        .or_else(|| req_url.map(str::to_owned))
        .or_else(|| cached.as_ref().and_then(|c| c.url.clone()));

    // 2b. When ingesting by `(platform, problem_key)` without an explicit URL, if cache
    //     has a canonical URL and network is allowed, resolve it to fetch statement & samples.
    if resolved.is_none()
        && allow_network
        && let Some(ref url) = final_url
    {
        let http: Arc<dyn HttpClient> = Arc::new(UreqHttpClient::new());
        let creds: Arc<dyn CredentialStore> = Arc::new(SystemKeyringStore::new());
        let fetched = if let Some(pm) = plugins {
            resolve_problem_url_with_manager(pm, data_dir, &http, &creds, url, true).ok()
        } else {
            let owned_pm = PluginManager::new(data_dir);
            resolve_problem_url_with_manager(&owned_pm, data_dir, &http, &creds, url, true).ok()
        };
        if let Some(r) = fetched.flatten() {
            resolved = Some(r);
        }
    }

    // 4. Merge metadata (explicit request > URL resolution > oj_sync.db cache).
    let rating = req
        .rating
        .or_else(|| resolved.as_ref().and_then(|r| r.raw_rating))
        .or_else(|| cached.as_ref().and_then(|c| c.raw_rating));

    let source_difficulty = match (platform.as_deref(), rating) {
        (Some(p), Some(r)) if !p.is_empty() => {
            Some(format_native_source_difficulty(data_dir, plugins, p, r))
        }
        _ => None,
    };

    let source = match (platform.as_deref(), problem_key.as_deref()) {
        (Some(p), Some(k)) if !p.is_empty() && !k.is_empty() => Some(ProblemSource {
            platform: p.to_string(),
            id: k.to_string(),
            url: final_url.clone(),
            difficulty: source_difficulty,
        }),
        _ => None,
    };

    if source.is_none() && req_title.is_none() && req_id.is_none() {
        return Err(SyncError::InvalidInput(
            "must provide a recognizable problem URL, (platform, problem_key), or title/id".into(),
        ));
    }

    // 3. Deduplicate against existing workspace problems by `[[source]]`.
    if let Some(ref src) = source
        && let Some(existing_id) = workspace.find_problem_by_source(&src.platform, &src.id)?
    {
        if let Some(status) = req.initial_status {
            workspace.append_training_log(&TrainingLogEntry::for_problem(
                now_rfc3339_utc(),
                Some(existing_id.clone()),
                Some(src.clone()),
                status,
            ))?;
        }
        let existing = workspace.load_problem(&existing_id)?;
        let existing_source = existing
            .meta
            .sources
            .iter()
            .find(|s| s.matches(&src.platform, &src.id))
            .cloned()
            .or_else(|| Some(src.clone()));
        return Ok(IngestProblemResult {
            problem_id: existing.id,
            created: false,
            title: existing.meta.title,
            source: existing_source,
            rating: existing.meta.rating.map(i64::from),
            tags: existing.meta.tags,
        });
    }

    let tags = if let Some(ref explicit_tags) = req.tags {
        explicit_tags.clone()
    } else if let Some(ref r) = resolved
        && !r.tags.is_empty()
    {
        r.tags.clone()
    } else if let Some(ref c) = cached {
        c.tags.clone()
    } else {
        Vec::new()
    };

    // 5. Choose a valid, non-colliding slug.
    let slug = if let Some(explicit_id) = req_id {
        check_id(explicit_id).map_err(|e| {
            SyncError::InvalidInput(format!("invalid problem id {explicit_id:?}: {e}"))
        })?;
        explicit_id.to_string()
    } else {
        let base = if let Some(ref src) = source {
            suggest_problem_slug(&src.platform, &src.id)
        } else {
            suggest_problem_slug("", req_title.unwrap_or("problem"))
        };
        allocate_unique_slug(workspace, &base)?
    };

    let title = req_title
        .map(str::to_owned)
        .or_else(|| resolved.as_ref().and_then(|r| r.title.clone()))
        .or_else(|| cached.as_ref().and_then(|c| c.title.clone()))
        .or_else(|| problem_key.clone())
        .unwrap_or_else(|| slug.clone());

    // Phase 8E-UI B-7: When ingesting from an OJ source, native difficulty is stored in
    // `[[source]].difficulty` and top-level `rating` is left unset for problem authors to fill in.
    // Standalone manual problems without any OJ source keep their explicit `rating`.
    let top_level_rating = if source.is_some() {
        None
    } else {
        rating.and_then(|r| u32::try_from(r).ok())
    };
    let options = CreateProblemOptions {
        sources: source.clone().into_iter().collect(),
        tags,
        difficulty: None,
        rating: top_level_rating,
    };

    // 6. Atomically create the problem (never writing training status into `problem.toml`).
    // Clear the placeholder default limits (`1s` / `256MB`) written by `create_problem_with_options`
    // because OJ submission metadata does not provide true time/memory limits.
    let created = workspace.create_problem_with_options(&slug, &title, &options)?;
    workspace.update_problem_meta(
        &created.id,
        &ProblemMetaPatch {
            limits: LimitsPatch {
                time: Patch::Clear,
                memory: Patch::Clear,
                ..Default::default()
            },
            ..Default::default()
        },
    )?;

    if let Some(ref r) = resolved {
        let rewritten_md = r.statement_md.as_deref().map(|md| {
            if let Some(ref base) = final_url {
                rewrite_relative_markdown_links(md, base)
            } else {
                md.to_owned()
            }
        });
        persist_resolved_statement_and_samples(
            workspace,
            &created.id,
            rewritten_md.as_deref(),
            &r.samples,
        )?;
    }

    if let Some(status) = req.initial_status {
        workspace.append_training_log(&TrainingLogEntry::for_problem(
            now_rfc3339_utc(),
            Some(created.id.clone()),
            source.clone(),
            status,
        ))?;
    }

    Ok(IngestProblemResult {
        problem_id: created.id,
        created: true,
        title: created.meta.title,
        source,
        rating: created.meta.rating.map(i64::from).or(rating),
        tags: created.meta.tags,
    })
}

/// Atomically persists fetched `statement_md` (to `problems/<id>/statement.md`) and
/// `samples` (to `problems/<id>/samples/01.in`, `01.ans`, ...) when non-empty.
pub fn persist_resolved_statement_and_samples(
    workspace: &Workspace,
    problem_id: &str,
    statement_md: Option<&str>,
    samples: &[xcpc_plugin::OjSample],
) -> Result<()> {
    if let Some(md) = statement_md.map(str::trim).filter(|s| !s.is_empty()) {
        let mut content = md.replace("\r\n", "\n");
        if !content.ends_with('\n') {
            content.push('\n');
        }
        let rel = format!("problems/{problem_id}/statement.md");
        workspace.write_checked(&rel, content.as_bytes(), None)?;
    }
    if !samples.is_empty() {
        let pairs: Vec<(String, String)> = samples
            .iter()
            .map(|s| (s.input.clone(), s.output.clone()))
            .collect();
        workspace.save_samples(problem_id, &pairs)?;
    }
    Ok(())
}

/// Formats a platform's native difficulty string for `[[source]].difficulty`:
/// - `kind = "tiers"` platforms (e.g. Luogu): native tier label such as `"入门"`
/// - `kind = "rating"` platforms (e.g. Codeforces, AtCoder): numeric string such as `"1600"`
fn format_native_source_difficulty(
    data_dir: &Path,
    plugins: Option<&PluginManager>,
    platform: &str,
    raw_rating: i64,
) -> String {
    let target = platform.trim().to_ascii_lowercase();
    let owned_pm;
    let pm = match plugins {
        Some(p) => p,
        None => {
            owned_pm = PluginManager::new(data_dir);
            &owned_pm
        }
    };
    let spec = pm
        .list_plugins()
        .ok()
        .and_then(|list| {
            list.into_iter()
                .find(|p| p.manifest.id.eq_ignore_ascii_case(&target))
                .and_then(|p| p.manifest.difficulty)
        })
        .or_else(|| {
            xcpc_plugin::builtin::BUILTIN_PLUGINS
                .iter()
                .filter_map(|b| xcpc_plugin::PluginManifest::from_toml_str(b.manifest_toml).ok())
                .find(|m| m.id.eq_ignore_ascii_case(&target))
                .and_then(|m| m.difficulty)
        });

    if let Some(spec) = spec
        && spec.kind == xcpc_plugin::DifficultyKind::Tiers
        && let Some(tier) = spec.match_tier(raw_rating)
    {
        return tier.label.clone();
    }
    raw_rating.to_string()
}

/// Extracts `scheme://host[:port]` from an absolute HTTP(S) URL.
fn extract_url_origin(base_url: &str) -> Option<&str> {
    let trimmed = base_url.trim();
    let scheme_end = if trimmed.starts_with("https://") {
        8
    } else if trimmed.starts_with("http://") {
        7
    } else {
        return None;
    };
    let rest = &trimmed[scheme_end..];
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if host_end == 0 {
        return None;
    }
    Some(&trimmed[..scheme_end + host_end])
}

/// Rewrites site-relative Markdown links and images (`[text](/path)` / `![alt](/path)`) to
/// absolute URLs using the origin of `base_url` (e.g. `https://www.luogu.com.cn`).
///
/// Protocol-relative (`//...`), already-absolute (`http://...`, `https://...`), anchor (`#...`),
/// and links inside fenced code blocks or inline code spans are preserved untouched.
pub fn rewrite_relative_markdown_links(md: &str, base_url: &str) -> String {
    let Some(origin) = extract_url_origin(base_url) else {
        return md.to_owned();
    };

    let mut out = String::with_capacity(md.len() + 64);
    let mut in_fence = false;
    let mut fence_char = b'`';
    let mut fence_len = 0usize;

    for (line_idx, line) in md.split_inclusive('\n').enumerate() {
        let _ = line_idx;
        let trimmed = line.trim_start();
        if !in_fence {
            if let Some(first) = trimmed.as_bytes().first().copied()
                && (first == b'`' || first == b'~')
            {
                let count = trimmed.bytes().take_while(|&b| b == first).count();
                if count >= 3 {
                    in_fence = true;
                    fence_char = first;
                    fence_len = count;
                    out.push_str(line);
                    continue;
                }
            }
            out.push_str(&rewrite_relative_links_in_line(line, origin));
        } else {
            if let Some(first) = trimmed.as_bytes().first().copied()
                && first == fence_char
            {
                let count = trimmed.bytes().take_while(|&b| b == fence_char).count();
                if count >= fence_len && trimmed[count..].trim().is_empty() {
                    in_fence = false;
                }
            }
            out.push_str(line);
        }
    }
    out
}

fn rewrite_relative_links_in_line(line: &str, origin: &str) -> String {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 32);
    let mut i = 0usize;
    let mut inline_code_ticks: Option<usize> = None;

    while i < len {
        // Track inline code spans (`...`).
        if bytes[i] == b'`' {
            let start = i;
            while i < len && bytes[i] == b'`' {
                i += 1;
            }
            let count = i - start;
            match inline_code_ticks {
                None => inline_code_ticks = Some(count),
                Some(open) if open == count => inline_code_ticks = None,
                _ => {}
            }
            out.push_str(&line[start..i]);
            continue;
        }

        if inline_code_ticks.is_none() && bytes[i] == b']' && i + 1 < len && bytes[i + 1] == b'(' {
            // Copy `](`
            out.push_str("](");
            i += 2;
            // Preserve optional leading whitespace inside `(`.
            let ws_start = i;
            while i < len && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
            out.push_str(&line[ws_start..i]);

            // Rewrite single-slash relative path (`/foo`), skipping protocol-relative (`//foo`).
            if i < len && bytes[i] == b'/' && bytes.get(i + 1) != Some(&b'/') {
                out.push_str(origin);
            }
            continue;
        }

        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn allocate_unique_slug(workspace: &Workspace, base: &str) -> Result<String> {
    let existing: HashSet<String> = workspace.list_problems()?.into_iter().collect();
    if !existing.contains(base) {
        return Ok(base.to_string());
    }
    for suffix_num in 2u32..=10_000 {
        let suffix = format!("-{suffix_num}");
        let max_base_len = 64usize.saturating_sub(suffix.len());
        let mut prefix = base.chars().take(max_base_len).collect::<String>();
        while prefix.ends_with('-') || prefix.ends_with('_') {
            prefix.pop();
        }
        let candidate = if prefix.is_empty() {
            format!("p{suffix}")
        } else {
            format!("{prefix}{suffix}")
        };
        if check_id(&candidate).is_ok() && !existing.contains(&candidate) {
            return Ok(candidate);
        }
    }
    Err(SyncError::InvalidInput(format!(
        "could not allocate unique slug derived from {base:?}"
    )))
}

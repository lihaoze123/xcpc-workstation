//! In-memory workspace index: startup scan, incremental path/problem/contest refresh,
//! structured filtering + normalized substring search, contest statistics, and
//! Frecency-weighted fuzzy search for `Cmd+K` (docs/architecture.md §5, docs/roadmap.md Phase 2 §4).
//!
//! No SQLite or FTS5 is used.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use xcpc_domain::{
    ContestMeta, ContestStats, DifficultyDistribution, EditorialSummary, FuzzyHit, FuzzyMatchKind,
    GroupFilter, GroupSummary, Language, ProblemMeta, ProblemSummary, SearchQuery, check_id,
    normalize_group_name,
};

use crate::{Error, FileStamp, Result, Workspace, read_confined_problem_body};

/// Half-life for Frecency decay (7 days in seconds).
const FRECENCY_HALF_LIFE_SECS: f64 = 7.0 * 24.0 * 3600.0;

/// Cached immutable item metadata for a frozen contest snapshot.
#[derive(Debug, Clone)]
pub struct IndexedFrozenItem {
    pub id: String,
    pub label: String,
    pub title: String,
    pub statement: String,
    pub editorial: String,
}

#[derive(Debug, Clone)]
struct IndexedProblem {
    summary: ProblemSummary,
    editorial_updated_at: Option<String>,
    statements: Vec<(Option<Language>, String)>,
    has_package: bool,
    normalized_id: String,
    normalized_title: String,
    /// Normalized metadata corpus: id, title, group, author, tags, sources.
    normalized_meta: String,
    /// Lazily hydrated normalized body corpus: statements and optional editorial.
    normalized_body: OnceLock<String>,
}

impl IndexedProblem {
    fn normalized_body(&self, root: Option<&Path>) -> &str {
        self.normalized_body
            .get_or_init(|| {
                let Some(canonical_root) = root else {
                    return String::new();
                };
                let raw = read_confined_problem_body(
                    canonical_root,
                    &self.summary.id,
                    &self.statements,
                    self.summary.has_editorial,
                );
                normalize_text(&raw)
            })
            .as_str()
    }
}

#[derive(Debug, Clone)]
struct IndexedContest {
    id: String,
    meta: ContestMeta,
    frozen_items: Vec<IndexedFrozenItem>,
    normalized_id: String,
    normalized_name: String,
}

#[derive(Debug, Clone, Copy)]
struct FrecencyEntry {
    score: f64,
    last_used_secs: u64,
}

/// In-memory index of all problems and contests in a workspace.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceIndex {
    root: Option<PathBuf>,
    problems: BTreeMap<String, IndexedProblem>,
    contests: BTreeMap<String, IndexedContest>,
    problem_contests: HashMap<String, Vec<String>>,
    declared_groups: Vec<String>,
    frecency: HashMap<(FuzzyMatchKind, String), FrecencyEntry>,
}

impl WorkspaceIndex {
    /// Scans the entire workspace once at startup.
    ///
    /// Individual malformed `problem.toml` or `contest.toml` files are skipped so a
    /// syntax error in one file does not prevent indexing the rest of the workspace.
    pub fn scan(ws: &Workspace) -> Result<Self> {
        let mut index = Self {
            root: Some(ws.root().to_path_buf()),
            declared_groups: ws.workspace_groups(),
            ..Self::default()
        };
        let problem_ids = ws.list_problems()?;
        let workers = std::thread::available_parallelism()
            .map(|n| n.get().min(8))
            .unwrap_or(1);
        if workers > 1 && problem_ids.len() >= 32 {
            let chunk_size = problem_ids.len().div_ceil(workers);
            #[allow(clippy::type_complexity)]
            let loaded: Vec<
                Vec<(String, IndexedProblem, Option<(FileStamp, ProblemMeta)>)>,
            > = std::thread::scope(|s| {
                let handles: Vec<_> = problem_ids
                    .chunks(chunk_size)
                    .map(|chunk| {
                        s.spawn(move || {
                            let mut out = Vec::with_capacity(chunk.len());
                            for id in chunk {
                                if let Ok((entry, cache_entry)) = load_indexed_problem(ws, id) {
                                    out.push((id.clone(), entry, cache_entry));
                                }
                            }
                            out
                        })
                    })
                    .collect();
                handles.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            let mut cache_entries = Vec::with_capacity(problem_ids.len());
            for batch in loaded {
                for (id, entry, cache_entry) in batch {
                    if let Some((stamp, meta)) = cache_entry {
                        cache_entries.push((id.clone(), stamp, meta));
                    }
                    index.problems.insert(id, entry);
                }
            }
            ws.cache_problem_meta_batch(cache_entries);
        } else {
            let mut cache_entries = Vec::with_capacity(problem_ids.len());
            for id in problem_ids {
                if let Ok((entry, cache_entry)) = load_indexed_problem(ws, &id) {
                    if let Some((stamp, meta)) = cache_entry {
                        cache_entries.push((id.clone(), stamp, meta));
                    }
                    index.problems.insert(id, entry);
                }
            }
            ws.cache_problem_meta_batch(cache_entries);
        }
        let contest_ids = ws.list_contests()?;
        if workers > 1 && contest_ids.len() >= 32 {
            let chunk_size = contest_ids.len().div_ceil(workers);
            let loaded: Vec<Vec<(String, IndexedContest)>> = std::thread::scope(|s| {
                let handles: Vec<_> = contest_ids
                    .chunks(chunk_size)
                    .map(|chunk| {
                        s.spawn(move || {
                            let mut out = Vec::with_capacity(chunk.len());
                            for id in chunk {
                                if let Ok(entry) = load_indexed_contest(ws, id) {
                                    out.push((id.clone(), entry));
                                }
                            }
                            out
                        })
                    })
                    .collect();
                handles.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            for batch in loaded {
                for (id, entry) in batch {
                    index.insert_contest(id, entry);
                }
            }
        } else {
            for id in contest_ids {
                if let Ok(entry) = load_indexed_contest(ws, &id) {
                    index.insert_contest(id, entry);
                }
            }
        }
        Ok(index)
    }

    fn insert_contest(&mut self, id: String, entry: IndexedContest) {
        if let Some(old) = self.contests.remove(&id) {
            self.remove_contest_links(&old);
        }
        self.add_contest_links(&entry);
        self.contests.insert(id, entry);
    }

    fn remove_contest(&mut self, id: &str) {
        if let Some(old) = self.contests.remove(id) {
            self.remove_contest_links(&old);
        }
    }

    fn add_contest_links(&mut self, contest: &IndexedContest) {
        if contest.meta.archived {
            return;
        }
        for item in &contest.meta.problems {
            let list = self.problem_contests.entry(item.id.clone()).or_default();
            if let Err(pos) = list.binary_search(&contest.id) {
                list.insert(pos, contest.id.clone());
            }
        }
    }

    fn remove_contest_links(&mut self, contest: &IndexedContest) {
        if contest.meta.archived {
            return;
        }
        for item in &contest.meta.problems {
            if let Some(list) = self.problem_contests.get_mut(&item.id) {
                if let Ok(pos) = list.binary_search(&contest.id) {
                    list.remove(pos);
                }
                if list.is_empty() {
                    self.problem_contests.remove(&item.id);
                }
            }
        }
    }

    /// Refreshes workspace-level metadata (declared groups from `workspace.toml`).
    pub fn refresh_workspace_meta(&mut self, ws: &Workspace) {
        self.root.get_or_insert_with(|| ws.root().to_path_buf());
        self.declared_groups = ws.workspace_groups();
    }

    /// Incrementally refreshes one problem from disk (or removes it if deleted).
    pub fn refresh_problem(&mut self, ws: &Workspace, id: &str) -> Result<()> {
        check_id(id)?;
        self.root.get_or_insert_with(|| ws.root().to_path_buf());
        match load_indexed_problem(ws, id) {
            Ok((entry, cache_entry)) => {
                self.problems.insert(id.to_owned(), entry);
                if let Some((stamp, meta)) = cache_entry {
                    ws.cache_problem_meta_batch([(id.to_owned(), stamp, meta)]);
                } else {
                    ws.evict_problem_meta(id);
                }
                Ok(())
            }
            Err(Error::NotFound(_)) => {
                self.problems.remove(id);
                ws.evict_problem_meta(id);
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Incrementally refreshes one contest from disk (or removes it if deleted).
    pub fn refresh_contest(&mut self, ws: &Workspace, id: &str) -> Result<()> {
        check_id(id)?;
        self.root.get_or_insert_with(|| ws.root().to_path_buf());
        match load_indexed_contest(ws, id) {
            Ok(entry) => {
                self.insert_contest(id.to_owned(), entry);
                Ok(())
            }
            Err(Error::NotFound(_)) => {
                self.remove_contest(id);
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Incrementally refreshes the index entry affected by a workspace-relative path
    /// (typically received from [`crate::WatchEvent::Changed`]).
    ///
    /// Ignores unrelated paths and tolerates temporarily invalid TOML mid-edit.
    pub fn refresh_path(&mut self, ws: &Workspace, rel: &str) -> Result<()> {
        let norm = rel.replace('\\', "/");
        let trimmed = norm.trim_start_matches("./").trim_start_matches('/');
        let mut parts = trimmed.split('/');
        match (parts.next(), parts.next()) {
            (Some("workspace.toml"), None) => {
                self.refresh_workspace_meta(ws);
                Ok(())
            }
            (Some("problems"), Some(id)) if check_id(id).is_ok() => {
                match self.refresh_problem(ws, id) {
                    Ok(()) | Err(Error::Invalid { .. }) => Ok(()),
                    Err(e) => Err(e),
                }
            }
            (Some("contests"), Some(id)) if check_id(id).is_ok() => {
                match self.refresh_contest(ws, id) {
                    Ok(()) | Err(Error::Invalid { .. }) => Ok(()),
                    Err(e) => Err(e),
                }
            }
            _ => Ok(()),
        }
    }

    /// All indexed problems, sorted by ID.
    pub fn problems(&self) -> Vec<&ProblemSummary> {
        self.problems.values().map(|p| &p.summary).collect()
    }

    /// Looks up one indexed problem summary by ID.
    pub fn problem(&self, id: &str) -> Option<&ProblemSummary> {
        self.problems.get(id).map(|p| &p.summary)
    }

    /// Returns the RFC 3339 UTC mtime of `problems/<id>/editorial.md` if it is a non-empty file.
    pub fn problem_editorial_updated_at(&self, id: &str) -> Option<&str> {
        self.problems
            .get(id)
            .and_then(|p| p.editorial_updated_at.as_deref())
    }

    /// Builds editorial summaries directly from the in-memory index with zero filesystem I/O,
    /// matching [`Workspace::list_editorial_summaries_fast`] sort order and fields.
    pub fn editorial_summaries(&self) -> Vec<EditorialSummary> {
        let mut out: Vec<EditorialSummary> = self
            .problems
            .values()
            .filter_map(|p| {
                let updated_at = p.editorial_updated_at.as_ref()?;
                Some(EditorialSummary {
                    problem_id: p.summary.id.clone(),
                    title: p.summary.title.clone(),
                    difficulty: p.summary.difficulty,
                    tags: p.summary.tags.clone(),
                    sources: p.summary.sources.clone(),
                    excerpt: String::new(),
                    updated_at: updated_at.clone(),
                })
            })
            .collect();
        out.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.problem_id.cmp(&b.problem_id))
        });
        out
    }

    /// Resolves the statement file path for `id` in `language` from the in-memory index,
    /// matching [`xcpc_domain::Problem::statement`] fallback order with zero disk I/O.
    pub fn statement_path_for(&self, id: &str, language: Language) -> String {
        if let Some(entry) = self.problems.get(id)
            && let Some(path) = select_statement_path(&entry.statements, language)
        {
            return path;
        }
        format!("problems/{id}/statement.md")
    }

    /// Whether `id` has a local Polygon package (`validator.cpp`, `[[test]]`, etc.).
    pub fn problem_has_package(&self, id: &str) -> Option<bool> {
        self.problems.get(id).map(|p| p.has_package)
    }

    /// Cached immutable item entries for a frozen contest snapshot.
    pub fn contest_frozen_items(&self, id: &str) -> Option<&[IndexedFrozenItem]> {
        self.contests.get(id).map(|c| c.frozen_items.as_slice())
    }

    /// All indexed contests as `(id, &ContestMeta)`, sorted by ID.
    pub fn contests(&self) -> Vec<(&str, &ContestMeta)> {
        self.contests
            .values()
            .map(|c| (c.id.as_str(), &c.meta))
            .collect()
    }

    /// Looks up one indexed contest by ID.
    pub fn contest(&self, id: &str) -> Option<&ContestMeta> {
        self.contests.get(id).map(|c| &c.meta)
    }

    /// Returns persistent group summaries (declared groups in `workspace.toml` order,
    /// followed by undeclared groups from `problem.toml` in lexicographical order)
    /// along with the count of ungrouped problems.
    pub fn group_counts(&self) -> (Vec<GroupSummary>, usize) {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut ungrouped = 0usize;
        for entry in self.problems.values() {
            match &entry.summary.group {
                Some(g) => *counts.entry(g.clone()).or_insert(0) += 1,
                None => ungrouped += 1,
            }
        }
        let mut summaries = Vec::with_capacity(self.declared_groups.len() + counts.len());
        for name in &self.declared_groups {
            let count = counts.remove(name).unwrap_or(0);
            summaries.push(GroupSummary {
                name: name.clone(),
                count,
                declared: true,
            });
        }
        for (name, count) in counts {
            summaries.push(GroupSummary {
                name,
                count,
                declared: false,
            });
        }
        (summaries, ungrouped)
    }

    /// Returns the sorted IDs of all non-archived contests that include `problem_id`.
    pub fn problem_contest_ids(&self, problem_id: &str) -> Vec<String> {
        self.problem_contests
            .get(problem_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Builds a `problem_id -> Vec<contest_id>` map across all non-archived contests.
    pub fn problem_contest_map(&self) -> HashMap<String, Vec<String>> {
        self.problem_contests.clone()
    }

    /// Structured filtering + normalized substring search across indexed problems.
    pub fn search_problems(&self, query: &SearchQuery) -> Vec<ProblemSummary> {
        let req_tags: Vec<String> = query
            .tags
            .iter()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        let req_platform = query
            .platform
            .as_deref()
            .map(|p| p.trim().to_lowercase())
            .filter(|p| !p.is_empty());
        let text_tokens: Vec<String> = query
            .text
            .as_deref()
            .map(normalize_text)
            .filter(|s| !s.is_empty())
            .map(|s| s.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default();

        let mut ranked: Vec<(u8, &ProblemSummary)> = Vec::new();
        for entry in self.problems.values() {
            let summary = &entry.summary;

            if let Some(min) = query.difficulty_min
                && summary.difficulty.is_none_or(|r| r < min)
            {
                continue;
            }
            if let Some(max) = query.difficulty_max
                && summary.difficulty.is_none_or(|r| r > max)
            {
                continue;
            }
            if !req_tags.is_empty() {
                let has_all = req_tags
                    .iter()
                    .all(|wanted| summary.tags.iter().any(|t| t.to_lowercase() == *wanted));
                if !has_all {
                    continue;
                }
            }
            if let Some(plat) = &req_platform
                && !summary
                    .sources
                    .iter()
                    .any(|s| s.platform.to_lowercase() == *plat)
            {
                continue;
            }
            if let Some(group_filter) = &query.group {
                match group_filter {
                    GroupFilter::Named(name) => {
                        let wanted = name.trim();
                        if summary.group.as_deref() != Some(wanted) {
                            continue;
                        }
                    }
                    GroupFilter::Ungrouped => {
                        if summary.group.is_some() {
                            continue;
                        }
                    }
                }
            }
            if !text_tokens.is_empty()
                && !matches_text_tokens(self.root.as_deref(), entry, &text_tokens)
            {
                continue;
            }

            // Rank ID/title matches ahead of body-only matches when text is given.
            let bucket = if text_tokens.is_empty()
                || text_tokens
                    .iter()
                    .all(|tok| entry.normalized_id.contains(tok.as_str()))
            {
                0
            } else if text_tokens
                .iter()
                .all(|tok| entry.normalized_title.contains(tok.as_str()))
            {
                1
            } else {
                2
            };
            ranked.push((bucket, summary));
        }

        ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
        ranked.into_iter().map(|(_, s)| s.clone()).collect()
    }

    /// Computes difficulty distribution (5 levels + unrated) and tag counts for a
    /// contest's problems.
    pub fn contest_stats(&self, contest: &ContestMeta) -> ContestStats {
        let mut difficulty_distribution = DifficultyDistribution::default();
        let mut tag_map: BTreeMap<String, usize> = BTreeMap::new();

        for item in &contest.problems {
            match self.problems.get(&item.id) {
                Some(entry) => {
                    difficulty_distribution.add(entry.summary.difficulty);
                    for tag in &entry.summary.tags {
                        *tag_map.entry(tag.clone()).or_insert(0) += 1;
                    }
                }
                None => {
                    difficulty_distribution.add(None);
                }
            }
        }

        let mut tag_counts: Vec<(String, usize)> = tag_map.into_iter().collect();
        tag_counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        ContestStats {
            problem_count: contest.problems.len(),
            difficulty_distribution,
            tag_counts,
        }
    }

    /// Convenience wrapper around [`Self::contest_stats`] using an indexed contest ID.
    pub fn contest_stats_by_id(&self, contest_id: &str) -> Option<ContestStats> {
        self.contests
            .get(contest_id)
            .map(|c| self.contest_stats(&c.meta))
    }

    /// Records a user visit/selection for Frecency ranking in [`Self::fuzzy_search`].
    pub fn record_visit(&mut self, kind: FuzzyMatchKind, id: &str) {
        self.record_visit_at(kind, id, now_epoch_secs());
    }

    /// Records a visit at an explicit Unix timestamp (useful for deterministic tests).
    pub fn record_visit_at(&mut self, kind: FuzzyMatchKind, id: &str, now_secs: u64) {
        let key = (kind, id.to_owned());
        let decayed = self
            .frecency
            .get(&key)
            .map(|e| decayed_frecency(*e, now_secs))
            .unwrap_or(0.0);
        self.frecency.insert(
            key,
            FrecencyEntry {
                score: decayed + 1.0,
                last_used_secs: now_secs,
            },
        );
    }

    /// Fuzzy search across problems and contests with Frecency boost (for `Cmd+K`).
    pub fn fuzzy_search(&self, query: &str, limit: usize) -> Vec<FuzzyHit> {
        self.fuzzy_search_at(query, limit, now_epoch_secs())
    }

    /// Fuzzy search at an explicit Unix timestamp (useful for deterministic tests).
    pub fn fuzzy_search_at(&self, query: &str, limit: usize, now_secs: u64) -> Vec<FuzzyHit> {
        if limit == 0 {
            return Vec::new();
        }
        let q = normalize_text(query);
        let terms: Vec<&str> = q.split_whitespace().collect();
        let mut hits = Vec::new();

        for entry in self.problems.values() {
            let frec = self.frecency_boost(FuzzyMatchKind::Problem, &entry.summary.id, now_secs);
            let base = if terms.is_empty() {
                Some(0.0)
            } else {
                score_pair(&terms, &entry.normalized_id, &entry.normalized_title)
            };
            if let Some(match_score) = base {
                hits.push(FuzzyHit {
                    kind: FuzzyMatchKind::Problem,
                    id: entry.summary.id.clone(),
                    title: entry.summary.title.clone(),
                    score: match_score + frec,
                });
            }
        }

        for entry in self.contests.values() {
            let frec = self.frecency_boost(FuzzyMatchKind::Contest, &entry.id, now_secs);
            let base = if terms.is_empty() {
                Some(0.0)
            } else {
                score_pair(&terms, &entry.normalized_id, &entry.normalized_name)
            };
            if let Some(match_score) = base {
                hits.push(FuzzyHit {
                    kind: FuzzyMatchKind::Contest,
                    id: entry.id.clone(),
                    title: entry.meta.name.clone(),
                    score: match_score + frec,
                });
            }
        }

        hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.kind.cmp(&b.kind))
                .then_with(|| a.id.cmp(&b.id))
        });
        hits.truncate(limit);
        hits
    }

    fn frecency_boost(&self, kind: FuzzyMatchKind, id: &str, now_secs: u64) -> f64 {
        let Some(entry) = self.frecency.get(&(kind, id.to_owned())) else {
            return 0.0;
        };
        let f = decayed_frecency(*entry, now_secs);
        // Smoothly bounded boost so recent/frequent items win ties and close matches.
        12.0 * (1.0 + f).ln()
    }
}

fn matches_text_tokens(
    root: Option<&Path>,
    entry: &IndexedProblem,
    text_tokens: &[String],
) -> bool {
    let mut body: Option<&str> = None;
    for tok in text_tokens {
        let needle = tok.as_str();
        if entry.normalized_meta.contains(needle) {
            continue;
        }
        let corpus = *body.get_or_insert_with(|| entry.normalized_body(root));
        if !corpus.contains(needle) {
            return false;
        }
    }
    true
}

fn select_statement_path(
    statements: &[(Option<Language>, String)],
    language: Language,
) -> Option<String> {
    statements
        .iter()
        .find(|(lang, _)| *lang == Some(language))
        .or_else(|| statements.iter().find(|(lang, _)| lang.is_none()))
        .or_else(|| statements.first())
        .map(|(_, path)| path.clone())
}

fn default_language_for_statements(statements: &[(Option<Language>, String)]) -> Language {
    if statements.iter().any(|(lang, _)| lang.is_none()) {
        return Language::Chinese;
    }
    statements
        .first()
        .and_then(|(lang, _)| *lang)
        .unwrap_or_default()
}

#[allow(clippy::type_complexity)]
fn load_indexed_problem(
    ws: &Workspace,
    id: &str,
) -> Result<(IndexedProblem, Option<(FileStamp, ProblemMeta)>)> {
    check_id(id)?;
    let dir = format!("problems/{id}");
    let scanned = ws.scan_problem_dir_meta(&dir, true)?;
    let default_lang = default_language_for_statements(&scanned.statements);
    let statement_path = select_statement_path(&scanned.statements, default_lang);

    let mut meta_corpus = String::new();
    let mut push_part = |s: &str| {
        if !s.is_empty() {
            if !meta_corpus.is_empty() {
                meta_corpus.push(' ');
            }
            meta_corpus.push_str(s);
        }
    };

    let group = scanned
        .meta
        .group
        .as_deref()
        .and_then(|g| normalize_group_name(g).ok());

    push_part(id);
    push_part(&scanned.meta.title);
    if let Some(group) = &group {
        push_part(group);
    }
    if let Some(author) = &scanned.meta.author {
        push_part(author);
    }
    for tag in &scanned.meta.tags {
        push_part(tag);
    }
    for src in &scanned.meta.sources {
        push_part(&src.platform);
        push_part(&src.id);
        if let Some(url) = &src.url {
            push_part(url);
        }
    }

    let summary = ProblemSummary {
        id: id.to_owned(),
        title: scanned.meta.title.clone(),
        group,
        difficulty: scanned.meta.difficulty,
        tags: scanned.meta.tags.clone(),
        sources: scanned.meta.sources.clone(),
        has_editorial: scanned.has_editorial,
        has_solutions: scanned.has_solutions,
        statement_path,
    };

    let cache_entry = scanned.meta_stamp.map(|stamp| (stamp, scanned.meta));

    Ok((
        IndexedProblem {
            normalized_id: normalize_text(&summary.id),
            normalized_title: normalize_text(&summary.title),
            normalized_meta: normalize_text(&meta_corpus),
            normalized_body: OnceLock::new(),
            editorial_updated_at: scanned.editorial_updated_at,
            statements: scanned.statements,
            has_package: scanned.has_package,
            summary,
        },
        cache_entry,
    ))
}

fn load_indexed_contest(ws: &Workspace, id: &str) -> Result<IndexedContest> {
    let contest = ws.load_contest(id)?;
    let frozen_items = if contest.meta.frozen {
        contest
            .meta
            .problems
            .iter()
            .map(|item| {
                let dir = format!("{}/snapshot/{}", contest.dir, item.label);
                let scanned = ws.scan_problem_dir_meta(&dir, false)?;
                let statement = select_statement_path(&scanned.statements, contest.meta.language)
                    .unwrap_or_else(|| format!("{dir}/statement.md"));
                Ok(IndexedFrozenItem {
                    title: item.apply(&scanned.meta).title,
                    statement,
                    editorial: format!("{dir}/editorial.md"),
                    label: item.label.clone(),
                    id: item.id.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(IndexedContest {
        normalized_id: normalize_text(&contest.id),
        normalized_name: normalize_text(&contest.meta.name),
        id: contest.id,
        meta: contest.meta,
        frozen_items,
    })
}

/// Normalizes text for case-insensitive, whitespace-collapsed matching.
pub(crate) fn normalize_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn decayed_frecency(entry: FrecencyEntry, now_secs: u64) -> f64 {
    let elapsed = now_secs.saturating_sub(entry.last_used_secs) as f64;
    entry.score * 0.5_f64.powf(elapsed / FRECENCY_HALF_LIFE_SECS)
}

fn score_pair(terms: &[&str], id: &str, title: &str) -> Option<f64> {
    let mut total = 0.0;
    for term in terms {
        let best = match (fuzzy_score(term, id), fuzzy_score(term, title)) {
            (Some(a), Some(b)) => a.max(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return None,
        };
        total += best;
    }
    Some(total / terms.len() as f64)
}

/// Computes a fuzzy match score for `needle` inside `haystack` (both already normalized).
/// Returns `None` if `needle` is not a subsequence of `haystack`.
fn fuzzy_score(needle: &str, haystack: &str) -> Option<f64> {
    if needle.is_empty() {
        return Some(0.0);
    }
    if haystack == needle {
        return Some(120.0);
    }
    if haystack.starts_with(needle) {
        let len_penalty = (haystack.chars().count() - needle.chars().count()) as f64 * 0.2;
        return Some((100.0 - len_penalty).max(70.0));
    }
    if let Some(byte_pos) = haystack.find(needle) {
        let boundary = byte_pos == 0
            || haystack[..byte_pos]
                .chars()
                .next_back()
                .is_some_and(is_boundary_sep);
        let base = if boundary { 85.0 } else { 70.0 };
        let pos_penalty = haystack[..byte_pos].chars().count() as f64 * 0.3;
        return Some((base - pos_penalty).max(40.0));
    }

    // Subsequence match with consecutive + word-boundary bonuses.
    let hay: Vec<char> = haystack.chars().collect();
    let ned: Vec<char> = needle.chars().collect();
    let mut score = 20.0;
    let mut h_idx = 0usize;
    let mut prev_match: Option<usize> = None;

    for &nc in &ned {
        let mut found = None;
        for (i, &hc) in hay.iter().enumerate().skip(h_idx) {
            if hc == nc {
                found = Some(i);
                break;
            }
        }
        let pos = found?;
        if pos == 0 || is_boundary_sep(hay[pos - 1]) {
            score += 8.0;
        }
        if let Some(prev) = prev_match {
            if pos == prev + 1 {
                score += 6.0;
            } else {
                score -= (pos - prev - 1) as f64 * 0.5;
            }
        } else {
            score -= pos as f64 * 0.3;
        }
        prev_match = Some(pos);
        h_idx = pos + 1;
    }

    Some(score.max(1.0))
}

fn is_boundary_sep(c: char) -> bool {
    matches!(c, '-' | '_' | ' ' | '/' | '.' | ':')
}

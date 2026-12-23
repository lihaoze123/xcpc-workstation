use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

use crate::date::now_unix_secs;
use crate::db::InfoDb;
use crate::error::{InfoError, Result};
use crate::security::{sha256_hex, short_hash};
use crate::wiki_db::{WikiDocumentUpsert, WikiIndexDb};
use crate::wiki_model::{
    KpackManifest, SkillWikiLink, WikiDocRegistryEntry, WikiDocStatus, WikiNavNode, WikiPack,
    WikiRedirectSource, WikiSyncReport, normalize_rel_path,
};
use crate::wiki_nav::{detect_cp_redirect_stub, detect_pack_config, resolve_relative_md};
use crate::wiki_parser::{WikiParseContext, parse_wiki_document};

/// Built-in mapping from common OI-wiki & CP-Algorithms relative paths to `builtin:xcpc-default`
/// skill node IDs.
pub const BUILTIN_SKILL_WIKI_PATHS: &[(&str, &str)] = &[
    // Basic
    ("basic/simulate.md", "simulation"),
    ("basic/sort-intro.md", "sorting"),
    ("basic/prefix-sum.md", "prefix-diff"),
    ("basic/binary.md", "bsearch"),
    ("basic/divide-and-conquer.md", "dnc"),
    ("basic/greedy.md", "greedy"),
    ("basic/construction.md", "constructive"),
    ("math/bignum.md", "bigint"),
    ("algebra/big-integer.md", "bigint"),
    // Search
    ("search/dfs.md", "dfs"),
    ("graph/depth-first-search.md", "dfs"),
    ("search/bfs.md", "bfs"),
    ("graph/breadth-first-search.md", "bfs"),
    ("search/opt.md", "search-pruning"),
    ("search/bidirectional.md", "mitm"),
    ("search/astar.md", "astar"),
    ("search/idastar.md", "idastar"),
    ("search/dlx.md", "dlx"),
    // DP
    ("dp/basic.md", "dp-linear"),
    ("dp/knapsack/basic.md", "dp-knapsack"),
    ("dp/interval.md", "dp-interval"),
    ("dp/tree.md", "dp-tree"),
    ("dp/state.md", "dp-bitmask"),
    ("dp/number.md", "dp-digit"),
    ("dp/opt/monotonic-queue-stack.md", "dp-mono"),
    ("dp/opt/slope.md", "dp-cht"),
    ("dp/opt/quadrangle.md", "dp-dnc"),
    ("dp/plug.md", "dp-broken-profile"),
    ("dynamic_programming/divide-and-conquer-dp.md", "dp-dnc"),
    (
        "dynamic_programming/profile-dynamics.md",
        "dp-broken-profile",
    ),
    // String
    ("string/hash.md", "hash"),
    ("string/string-hashing.md", "hash"),
    ("string/kmp.md", "kmp"),
    ("string/prefix-function.md", "kmp"),
    ("string/trie.md", "trie"),
    ("string/manacher.md", "manacher"),
    ("string/ac-automaton.md", "acam"),
    ("string/aho_corasick.md", "acam"),
    ("string/pam.md", "pam"),
    ("string/sa.md", "sa"),
    ("string/suffix-array.md", "sa"),
    ("string/sam.md", "sam"),
    ("string/suffix-automaton.md", "sam"),
    // Math
    ("math/bit.md", "bit-ops"),
    ("math/number-theory/sieve.md", "primes"),
    ("algebra/sieve-of-eratosthenes.md", "primes"),
    ("math/number-theory/gcd.md", "gcd"),
    ("algebra/euclid-algorithm.md", "gcd"),
    ("algebra/extended-euclid-algorithm.md", "gcd"),
    ("math/number-theory/euler-totient.md", "euler-phi"),
    ("algebra/phi-function.md", "euler-phi"),
    ("math/number-theory/inverse.md", "mod-inv"),
    ("algebra/module-inverse.md", "mod-inv"),
    ("math/number-theory/crt.md", "crt"),
    ("algebra/chinese-remainder-theorem.md", "crt"),
    ("math/number-theory/discrete-logarithm.md", "bsgs"),
    ("algebra/discrete-log.md", "bsgs"),
    ("math/game-theory/impartial-game.md", "game"),
    ("game_theory/sprague-grundy-nim.md", "game"),
    ("math/probability/exp-var.md", "prob-ev"),
    ("math/combinatorics/combination.md", "comb"),
    ("math/combinatorics/catalan.md", "catalan-stirling"),
    ("math/combinatorics/stirling.md", "catalan-stirling"),
    ("math/combinatorics/inclusion-exclusion-principle.md", "ie"),
    ("combinatorics/inclusion-exclusion.md", "ie"),
    ("math/linear-algebra/matrix.md", "mat"),
    ("math/numerical/gauss.md", "gauss"),
    ("linear_algebra/linear-system-gauss.md", "gauss"),
    ("math/linear-algebra/basis.md", "linear-basis"),
    ("math/poly/ntt.md", "ntt"),
    ("math/poly/fft.md", "ntt"),
    ("algebra/fft.md", "ntt"),
    ("math/number-theory/mobius.md", "mobius"),
    ("math/number-theory/hyperbola.md", "sieve-adv"),
    ("math/simplex.md", "linear-prog"),
    ("basic/binary.md#三分", "ternary-search"),
    ("num_methods/ternary_search.md", "ternary-search"),
    ("math/numerical/integral.md", "simpson"),
    ("num_methods/simpson-integration.md", "simpson"),
    ("math/combinatorics/polya.md", "polya"),
    // Data Structures
    ("ds/linked-list.md", "linked-list"),
    ("ds/stack.md", "stack"),
    ("ds/queue.md", "queue"),
    ("ds/dsu.md", "dsu"),
    ("data_structures/disjoint_set_union.md", "dsu"),
    ("ds/binary-heap.md", "heap"),
    ("ds/sparse-table.md", "st"),
    ("data_structures/sparse-table.md", "st"),
    ("ds/fenwick.md", "bit"),
    ("ds/bit.md", "bit"),
    ("data_structures/fenwick.md", "bit"),
    ("ds/seg.md", "segtree"),
    ("data_structures/segment_tree.md", "segtree"),
    ("ds/decompose.md", "sqrt-decomp"),
    ("data_structures/sqrt_decomposition.md", "sqrt-decomp"),
    ("ds/leftist-tree.md", "mergeable-heap"),
    ("ds/persistent-seg.md", "hjt"),
    ("ds/treap.md", "bbst"),
    ("ds/splay.md", "bbst"),
    ("data_structures/treap.md", "bbst"),
    ("graph/hld.md", "hld"),
    ("ds/seg-in-seg.md", "seg-in-seg"),
    ("ds/lct.md", "lct"),
    ("ds/persistent-trie.md", "persistent-ds"),
    ("ds/kdt.md", "kdtree"),
    ("misc/odt.md", "odt"),
    // Graph
    ("graph/concept.md", "graph-basic"),
    ("graph/tree-basic.md", "binary-tree"),
    ("graph/shortest-path.md", "sp"),
    ("graph/dijkstra.md", "sp"),
    ("graph/dijkstra_sparse.md", "sp"),
    ("graph/tree-diameter.md", "tree-dia"),
    ("graph/lca.md", "lca"),
    ("graph/lca_binary_lifting.md", "lca"),
    ("graph/mst.md", "mst"),
    ("graph/mst_kruskal.md", "mst"),
    ("graph/topo.md", "toposort"),
    ("graph/topological-sort.md", "toposort"),
    ("graph/diff-constraints.md", "diff-constraints"),
    ("graph/scc.md", "scc"),
    ("graph/strongly-connected-components.md", "scc"),
    ("graph/bi-graph.md", "bipartite"),
    ("graph/bipartite-check.md", "bipartite"),
    ("graph/flow/max-flow.md", "flow"),
    ("graph/dinic.md", "flow"),
    ("graph/edmonds_karp.md", "flow"),
    ("graph/flow/min-cut.md", "min-cut"),
    ("graph/flow/min-cost.md", "mcmf"),
    ("graph/min_cost_flow.md", "mcmf"),
    ("graph/flow/bound.md", "bounded-flow"),
    ("graph/2-sat.md", "2sat"),
    ("graph/2SAT.md", "2sat"),
    ("graph/tree-divide.md", "centroid"),
    ("graph/virtual-tree.md", "vtree"),
    ("graph/matrix-tree.md", "matrix-tree"),
    // Geometry
    ("geometry/convex-hull.md", "convex"),
    ("geometry/rotating-calipers.md", "calipers"),
    ("geometry/half-plane.md", "halfplane"),
    // Misc
    ("misc/simulated-annealing.md", "simulated-annealing"),
    ("misc/frac-programming.md", "fractional-prog"),
    ("misc/cdq-divide.md", "cdq"),
    ("misc/parallel-binsearch.md", "parallel-bsearch"),
    ("misc/mo-algo.md", "mo"),
];

const WIKI_SYNC_BATCH_SIZE: usize = 128;

#[derive(Debug, Clone)]
struct DiskMdFile {
    rel_path: String,
    abs_path: PathBuf,
    mtime_ns: i64,
    byte_size: i64,
}

/// Run the 4-step incremental sync for a mounted/installed wiki pack:
/// 1. Stat -> Hash -> Parse short-circuit
/// 2. `--8<--` reverse dependency invalidation via `snippet_deps`
/// 3. Logical `doc_uid` inheritance via `pack_redirects` & `(title_norm, content_fingerprint)`;
///    keep deleted docs registered as `orphaned`
/// 4. Idle FTS5 segment merge
pub fn sync_wiki_pack(
    info_db: &mut InfoDb,
    index_db: &mut WikiIndexDb,
    pack: &WikiPack,
    force: bool,
    mut progress: Option<&mut crate::service::WikiProgressFn>,
) -> Result<WikiSyncReport> {
    let started = Instant::now();
    let pack_root = Path::new(&pack.root_path);
    if !pack_root.is_dir() {
        return Err(InfoError::WikiRootMissing(pack.root_path.clone()));
    }

    let mut report = WikiSyncReport {
        pack_id: pack.pack_id.clone(),
        ..Default::default()
    };

    // Load optional `pack.toml` manifest if present in root
    let manifest: Option<KpackManifest> = {
        let p = pack_root.join("pack.toml");
        if p.is_file() {
            fs::read_to_string(&p)
                .ok()
                .and_then(|s| toml::from_str::<KpackManifest>(&s).ok())
        } else {
            None
        }
    };

    // Detect config, docs_dir, nav, and static redirects
    let mut cfg = detect_pack_config(pack_root, manifest.as_ref())?;
    let mut nav_titles: HashMap<String, String> = HashMap::new();
    collect_nav_titles(&cfg.nav, &mut nav_titles);
    let docs_root = if cfg.docs_dir == "." || cfg.docs_dir.is_empty() {
        pack_root.to_path_buf()
    } else {
        pack_root.join(&cfg.docs_dir)
    };

    // Step 2 (pre-check): Detect changed snippet targets and compute invalidated consumer docs
    let invalidated_consumers =
        find_snippet_invalidated_consumers(index_db, &pack.pack_id, pack_root)?;
    report.files_invalidated_by_snippet = invalidated_consumers.len();

    // Scan disk for all `.md` files (skipping .git, node_modules, etc.)
    let mut disk_files = Vec::new();
    scan_md_files_stat(&docs_root, &docs_root, &mut disk_files)?;
    disk_files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    report.files_scanned = disk_files.len();

    let existing_meta = index_db.list_pack_files_meta(&pack.pack_id)?;
    let existing_registry = info_db.list_wiki_doc_registry_for_pack(&pack.pack_id)?;

    let disk_paths: HashSet<String> = disk_files.iter().map(|f| f.rel_path.clone()).collect();

    // Collect deleted paths (present in index/registry, absent on disk)
    let mut deleted_paths: Vec<String> = existing_meta
        .keys()
        .filter(|p| !disk_paths.contains(*p))
        .cloned()
        .collect();
    deleted_paths.sort();

    // Map old active/orphaned registry entries by rel_path and by (title_norm, content_fingerprint)
    let mut reg_by_path: HashMap<String, WikiDocRegistryEntry> = HashMap::new();
    let mut reg_by_uid: HashMap<String, WikiDocRegistryEntry> = HashMap::new();
    let mut deleted_candidates_by_fp: HashMap<(String, String), Vec<WikiDocRegistryEntry>> =
        HashMap::new();
    for entry in existing_registry {
        reg_by_uid.insert(entry.doc_uid.clone(), entry.clone());
        let is_deleted = !disk_paths.contains(&entry.current_rel_path);
        if is_deleted || entry.status == WikiDocStatus::Orphaned {
            deleted_candidates_by_fp
                .entry((entry.title_norm.clone(), entry.content_fingerprint.clone()))
                .or_default()
                .push(entry.clone());
        }
        reg_by_path.insert(entry.current_rel_path.clone(), entry);
    }

    // Remove deleted files from wiki_index.db in a single transaction
    index_db.remove_documents_batch(&pack.pack_id, &deleted_paths)?;

    // Collect redirects: start with config redirects, then gather frontmatter & CP stubs during parse
    let mut all_redirects = cfg.redirects.clone();

    // Pre-pass: check existing redirects in info.db + cfg.redirects to build redirect map for link rewriting
    let mut redirect_map: HashMap<String, String> = info_db.get_pack_redirect_map(&pack.pack_id)?;
    for (old_p, new_p, _) in &all_redirects {
        redirect_map.insert(old_p.clone(), new_p.clone());
    }
    // Compute transitive closure on `redirect_map`
    resolve_redirect_map_closure(&mut redirect_map);

    // Reverse redirect map: new_rel_path -> Vec<old_rel_path> for doc_uid inheritance
    let mut reverse_redirects: HashMap<String, Vec<String>> = HashMap::new();
    for (old_p, new_p) in &redirect_map {
        reverse_redirects
            .entry(new_p.clone())
            .or_default()
            .push(old_p.clone());
    }

    let mut inherited_uids: HashSet<String> = HashSet::new();
    let mut active_path_to_uid: HashMap<String, String> = HashMap::new();

    // Track already-unchanged files' doc_uids
    for f in &disk_files {
        if let Some(meta) = existing_meta.get(&f.rel_path) {
            active_path_to_uid.insert(f.rel_path.clone(), meta.doc_uid.clone());
        }
    }

    // Step 1 + 3: Process each file on disk, buffering DB writes in bounded batches outside SQLite transactions
    let total_files = disk_files.len();
    let mut pending_stat_touches: Vec<(String, i64, i64)> = Vec::new();
    let mut pending_reg_entries: Vec<WikiDocRegistryEntry> = Vec::new();
    let mut pending_doc_upserts: Vec<WikiDocumentUpsert> = Vec::new();
    for (done, file) in disk_files.iter().enumerate() {
        if let Some(report_progress) = progress.as_deref_mut() {
            report_progress(done, total_files);
        }
        let is_invalidated = invalidated_consumers.contains(&file.rel_path);
        let prev = existing_meta.get(&file.rel_path);

        // Layer 1: Stat short-circuit
        if !force
            && !is_invalidated
            && let Some(prev_meta) = prev
            && prev_meta.mtime_ns == file.mtime_ns
            && prev_meta.byte_size == file.byte_size
        {
            report.files_skipped_stat += 1;
            continue;
        }

        let raw_bytes = match fs::read(&file.abs_path) {
            Ok(b) => b,
            Err(e) => {
                report
                    .warnings
                    .push(format!("failed to read '{}': {e}", file.rel_path));
                continue;
            }
        };
        let content_sha256 = sha256_hex(&raw_bytes);

        // Layer 2: Hash short-circuit
        if !force
            && !is_invalidated
            && let Some(prev_meta) = prev
            && prev_meta.content_sha256 == content_sha256
        {
            pending_stat_touches.push((file.rel_path.clone(), file.mtime_ns, file.byte_size));
            report.files_skipped_hash += 1;
            if pending_stat_touches.len() >= WIKI_SYNC_BATCH_SIZE {
                index_db.touch_file_stats_batch(&pack.pack_id, &pending_stat_touches)?;
                pending_stat_touches.clear();
            }
            continue;
        }

        let raw_text = String::from_utf8_lossy(&raw_bytes);

        // Detect CP-Algorithms redirect stub
        if let Some(target) = detect_cp_redirect_stub(&file.rel_path, &raw_text) {
            all_redirects.push((
                file.rel_path.clone(),
                target.clone(),
                WikiRedirectSource::CpStub,
            ));
            redirect_map.insert(file.rel_path.clone(), target);
        }

        let ctx = WikiParseContext {
            pack_id: &pack.pack_id,
            pack_root,
            docs_dir: &cfg.docs_dir,
            rel_path: &file.rel_path,
            nav_title: nav_titles.get(&file.rel_path).map(String::as_str),
            snippets_base_paths: &cfg.snippets_base_paths,
            redirects: &redirect_map,
        };

        let parsed = parse_wiki_document(&raw_text, &ctx);
        report.files_parsed += 1;
        report.math_fallbacks += parsed.math_diagnostics.len();
        report.warnings.extend(parsed.warnings.clone());

        // Harvest frontmatter redirects
        for old_r in &parsed.frontmatter.redirects {
            let norm_old = normalize_rel_path(old_r);
            if !norm_old.is_empty() && norm_old != file.rel_path {
                all_redirects.push((
                    norm_old.clone(),
                    file.rel_path.clone(),
                    WikiRedirectSource::Frontmatter,
                ));
                reverse_redirects
                    .entry(file.rel_path.clone())
                    .or_default()
                    .push(norm_old);
            }
        }
        if let Some(ref rt) = parsed.frontmatter.redirect_to {
            let target = resolve_relative_md(&file.rel_path, rt);
            if !target.is_empty() && target != file.rel_path {
                all_redirects.push((
                    file.rel_path.clone(),
                    target,
                    WikiRedirectSource::Frontmatter,
                ));
            }
        }

        let title_norm = normalize_title(&parsed.title);
        let content_fp = compute_content_fingerprint(&parsed.body_md);

        // Determine logical `doc_uid` (reuse existing, inherit via redirects, inherit via fingerprint, or allocate new)
        let doc_uid = if let Some(prev_meta) = prev {
            prev_meta.doc_uid.clone()
        } else if let Some(reg) = reg_by_path.get(&file.rel_path) {
            inherited_uids.insert(reg.doc_uid.clone());
            reg.doc_uid.clone()
        } else if let Some(inherited) = try_inherit_uid_via_redirects(
            &file.rel_path,
            &reverse_redirects,
            &reg_by_path,
            &disk_paths,
            &inherited_uids,
        ) {
            inherited_uids.insert(inherited.clone());
            report.docs_migrated_uid += 1;
            inherited
        } else if let Some(inherited) = try_inherit_uid_via_fingerprint(
            &title_norm,
            &content_fp,
            &deleted_candidates_by_fp,
            &inherited_uids,
        ) {
            inherited_uids.insert(inherited.clone());
            report.docs_migrated_uid += 1;
            inherited
        } else {
            allocate_doc_uid(&pack.pack_id, &file.rel_path, &reg_by_uid)
        };

        // Compute SHA-256 of each snippet dependency for future reverse invalidation
        let mut deps_with_hash: Vec<(String, String)> =
            Vec::with_capacity(parsed.snippet_deps.len());
        for dep_rel in &parsed.snippet_deps {
            let dep_abs = pack_root.join(dep_rel);
            let dep_hash = fs::read(&dep_abs)
                .map(|b| sha256_hex(&b))
                .unwrap_or_default();
            deps_with_hash.push((dep_rel.clone(), dep_hash));
        }

        // Buffer registry entry for info.db and keep in-memory `reg_by_uid` up to date
        let reg_entry = WikiDocRegistryEntry {
            doc_uid: doc_uid.clone(),
            pack_id: pack.pack_id.clone(),
            current_rel_path: file.rel_path.clone(),
            title_norm,
            first_h1: parsed.first_h1,
            content_fingerprint: content_fp,
            status: WikiDocStatus::Active,
        };
        reg_by_uid.insert(doc_uid.clone(), reg_entry.clone());
        pending_reg_entries.push(reg_entry);

        // Buffer document + chunks + FTS5 update for wiki_index.db
        pending_doc_upserts.push(WikiDocumentUpsert {
            rel_path: file.rel_path.clone(),
            mtime_ns: file.mtime_ns,
            byte_size: file.byte_size,
            content_sha256,
            doc_uid: doc_uid.clone(),
            title: parsed.title,
            tags: parsed.frontmatter.tags,
            prerequisites: parsed.frontmatter.prerequisites,
            rendered_md: parsed.body_md,
            code_blocks: parsed.code_blocks,
            math_formulas: parsed.math_formulas,
            math_diagnostics: parsed.math_diagnostics,
            chunks: parsed.chunks,
            snippet_deps: deps_with_hash,
        });
        active_path_to_uid.insert(file.rel_path.clone(), doc_uid);

        if pending_doc_upserts.len() >= WIKI_SYNC_BATCH_SIZE {
            info_db.upsert_wiki_doc_registry_batch(&pending_reg_entries)?;
            pending_reg_entries.clear();
            report.chunks_indexed +=
                index_db.replace_documents_batch(&pack.pack_id, &pending_doc_upserts)?;
            pending_doc_upserts.clear();
        }
    }

    // Flush remaining buffered stat touches, registry entries, and parsed documents
    index_db.touch_file_stats_batch(&pack.pack_id, &pending_stat_touches)?;
    info_db.upsert_wiki_doc_registry_batch(&pending_reg_entries)?;
    report.chunks_indexed +=
        index_db.replace_documents_batch(&pack.pack_id, &pending_doc_upserts)?;

    // Mark truly deleted (uninherited) docs as `orphaned` in info.db so their identities (and skill links) survive
    let orphaned_uids: Vec<String> = deleted_paths
        .iter()
        .filter_map(|del_path| {
            let reg = reg_by_path.get(del_path)?;
            if inherited_uids.contains(&reg.doc_uid) {
                None
            } else {
                Some(reg.doc_uid.clone())
            }
        })
        .collect();
    info_db.mark_wiki_docs_orphaned_batch(&orphaned_uids)?;
    report.docs_removed_or_orphaned += orphaned_uids.len();

    // Persist collected redirects
    report.redirects_loaded = info_db.replace_pack_redirects(&pack.pack_id, &all_redirects)?;

    // Hydrate `doc_uid` into nav tree nodes
    hydrate_nav_uids(&mut cfg.nav, &active_path_to_uid);

    // Update pack sync metadata in wiki_index.db
    index_db.update_pack_sync_meta(
        &pack.pack_id,
        cfg.layout_flavor,
        &cfg.docs_dir,
        &cfg.snippets_base_paths,
        &cfg.nav,
        cfg.copyright.as_deref(),
        cfg.repo_url.as_deref(),
        now_unix_secs(),
    )?;

    // Seed built-in `skill_wiki_links` and sync pack-declared `skill_map_file` / `xcpc-skills.toml`
    seed_builtin_skill_links(info_db, &pack.pack_id, &active_path_to_uid)?;
    sync_pack_skill_map(info_db, &pack.pack_id, pack_root, &active_path_to_uid)?;

    // Step 4: Idle gentle FTS5 segment merge
    if report.files_parsed > 0 || !deleted_paths.is_empty() {
        index_db.merge_fts_index()?;
    }

    report.elapsed_ms = started.elapsed().as_millis() as u64;
    Ok(report)
}

fn find_snippet_invalidated_consumers(
    index_db: &WikiIndexDb,
    pack_id: &str,
    pack_root: &Path,
) -> Result<HashSet<String>> {
    let deps = index_db.list_snippet_deps_for_pack(pack_id)?;
    let mut hash_cache: HashMap<String, String> = HashMap::new();
    let mut invalidated = HashSet::new();

    for (target_rel, consumer_doc, stored_sha) in deps {
        let current_sha = hash_cache.entry(target_rel.clone()).or_insert_with(|| {
            let abs = pack_root.join(&target_rel);
            fs::read(&abs).map(|b| sha256_hex(&b)).unwrap_or_default()
        });
        if current_sha.as_str() != stored_sha.as_str() {
            invalidated.insert(consumer_doc);
        }
    }

    Ok(invalidated)
}

fn scan_md_files_stat(base: &Path, dir: &Path, out: &mut Vec<DiskMdFile>) -> Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    let entries = fs::read_dir(dir)?;
    for entry in entries.filter_map(std::result::Result::ok) {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.')
            || name_str == "node_modules"
            || name_str == "target"
            || name_str == "__pycache__"
        {
            continue;
        }
        let path = entry.path();
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            scan_md_files_stat(base, &path, out)?;
        } else if ft.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
            && let Ok(rel) = path.strip_prefix(base)
        {
            let norm = normalize_rel_path(&rel.to_string_lossy());
            if norm.is_empty() {
                continue;
            }
            let meta = entry.metadata()?;
            let mtime_ns = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos() as i64);
            let byte_size = meta.len() as i64;
            out.push(DiskMdFile {
                rel_path: norm,
                abs_path: path,
                mtime_ns,
                byte_size,
            });
        }
    }
    Ok(())
}

fn resolve_redirect_map_closure(map: &mut HashMap<String, String>) {
    let keys: Vec<String> = map.keys().cloned().collect();
    for k in keys {
        let mut cur = map.get(&k).cloned().unwrap_or_default();
        let mut hops = 0usize;
        while let Some(next) = map.get(&cur) {
            if next == &cur || next == &k || hops >= 8 {
                break;
            }
            cur = next.clone();
            hops += 1;
        }
        map.insert(k, cur);
    }
}

fn try_inherit_uid_via_redirects(
    new_rel_path: &str,
    reverse_redirects: &HashMap<String, Vec<String>>,
    reg_by_path: &HashMap<String, WikiDocRegistryEntry>,
    disk_paths: &HashSet<String>,
    already_inherited: &HashSet<String>,
) -> Option<String> {
    let old_paths = reverse_redirects.get(new_rel_path)?;
    for old_p in old_paths {
        if disk_paths.contains(old_p) {
            continue;
        }
        if let Some(reg) = reg_by_path.get(old_p)
            && !already_inherited.contains(&reg.doc_uid)
        {
            return Some(reg.doc_uid.clone());
        }
    }
    None
}

fn try_inherit_uid_via_fingerprint(
    title_norm: &str,
    content_fp: &str,
    candidates: &HashMap<(String, String), Vec<WikiDocRegistryEntry>>,
    already_inherited: &HashSet<String>,
) -> Option<String> {
    let list = candidates.get(&(title_norm.to_string(), content_fp.to_string()))?;
    for entry in list {
        if !already_inherited.contains(&entry.doc_uid) {
            return Some(entry.doc_uid.clone());
        }
    }
    None
}

fn allocate_doc_uid(
    pack_id: &str,
    rel_path: &str,
    existing: &HashMap<String, WikiDocRegistryEntry>,
) -> String {
    let base = format!("wd_{}", short_hash(&format!("{pack_id}:{rel_path}")));
    if !existing.contains_key(&base) {
        return base;
    }
    let mut n = 1usize;
    loop {
        let cand = format!("{base}_{n}");
        if !existing.contains_key(&cand) {
            return cand;
        }
        n += 1;
    }
}

fn normalize_title(title: &str) -> String {
    title
        .trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn compute_content_fingerprint(body_md: &str) -> String {
    // Stable fingerprint over normalized non-whitespace text
    let normalized: String = body_md
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    short_hash(&normalized)
}

fn collect_nav_titles(nodes: &[WikiNavNode], out: &mut HashMap<String, String>) {
    for node in nodes {
        if let Some(ref rel) = node.rel_path {
            let title = node.title.trim();
            if !title.is_empty() && title != rel {
                out.entry(rel.clone()).or_insert_with(|| title.to_string());
            }
        }
        if !node.children.is_empty() {
            collect_nav_titles(&node.children, out);
        }
    }
}

fn hydrate_nav_uids(nodes: &mut [WikiNavNode], path_to_uid: &HashMap<String, String>) {
    for node in nodes {
        if let Some(ref rel) = node.rel_path
            && let Some(uid) = path_to_uid.get(rel)
        {
            node.doc_uid = Some(uid.clone());
        }
        if !node.children.is_empty() {
            hydrate_nav_uids(&mut node.children, path_to_uid);
        }
    }
}

fn seed_builtin_skill_links(
    info_db: &mut InfoDb,
    pack_id: &str,
    active_path_to_uid: &HashMap<String, String>,
) -> Result<()> {
    let mut links = Vec::new();
    for &(raw_path, skill_node_id) in BUILTIN_SKILL_WIKI_PATHS {
        let (path_only, anchor_hint) = match raw_path.split_once('#') {
            Some((p, a)) => (p, Some(a.to_string())),
            None => (raw_path, None),
        };
        let norm_path = normalize_rel_path(path_only);
        if let Some(doc_uid) = active_path_to_uid.get(&norm_path) {
            links.push(SkillWikiLink {
                skill_node_id: skill_node_id.to_string(),
                pack_id: pack_id.to_string(),
                target_doc_uid: doc_uid.clone(),
                fallback_path: Some(norm_path),
                anchor_hint,
                link_kind: "primary".to_string(),
                origin: "builtin".to_string(),
            });
        }
    }
    info_db.upsert_skill_wiki_links_batch(&links)?;
    Ok(())
}

#[derive(serde::Deserialize)]
struct SkillMapFile {
    #[serde(default)]
    links: Vec<SkillMapEntry>,
}

#[derive(serde::Deserialize)]
struct SkillMapEntry {
    skill: String,
    path: String,
    #[serde(default)]
    anchor: Option<String>,
    #[serde(default)]
    kind: Option<String>,
}

fn resolve_safe_pack_file(pack_root: &Path, rel: &str) -> Option<PathBuf> {
    let trimmed = rel.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains('\\') {
        return None;
    }
    let rel_path = Path::new(trimmed);
    if rel_path.is_absolute()
        || rel_path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    let canon_root = fs::canonicalize(pack_root).ok()?;
    let candidate = canon_root.join(rel_path);
    let canon_file = fs::canonicalize(&candidate).ok()?;
    if !canon_file.starts_with(&canon_root) || !canon_file.is_file() {
        return None;
    }
    Some(canon_file)
}

fn sync_pack_skill_map(
    info_db: &mut InfoDb,
    pack_id: &str,
    pack_root: &Path,
    active_path_to_uid: &HashMap<String, String>,
) -> Result<()> {
    let mut skill_map_rel: Option<String> = None;
    let pack_toml_path = pack_root.join("pack.toml");
    if pack_toml_path.is_file()
        && let Ok(raw) = fs::read_to_string(&pack_toml_path)
        && let Ok(manifest) = toml::from_str::<KpackManifest>(&raw)
    {
        skill_map_rel = manifest
            .skill_map_file
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }

    let map_path = if let Some(ref rel) = skill_map_rel {
        resolve_safe_pack_file(pack_root, rel)
    } else {
        resolve_safe_pack_file(pack_root, "xcpc-skills.toml")
    };

    let mut links = Vec::new();
    if let Some(map_path) = map_path
        && let Ok(raw) = fs::read_to_string(&map_path)
        && let Ok(parsed) = toml::from_str::<SkillMapFile>(&raw)
    {
        for entry in parsed.links {
            let skill_node_id = entry.skill.trim();
            let raw_path = entry.path.trim();
            if skill_node_id.is_empty() || raw_path.is_empty() {
                continue;
            }
            let (path_only, path_anchor) = match raw_path.split_once('#') {
                Some((p, a)) => (p, Some(a.trim().to_string()).filter(|s| !s.is_empty())),
                None => (raw_path, None),
            };
            let norm_path = normalize_rel_path(path_only);
            let Some(doc_uid) = active_path_to_uid.get(&norm_path) else {
                continue;
            };
            let anchor_hint = entry
                .anchor
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .or(path_anchor);
            let link_kind = match entry.kind.as_deref().map(str::trim) {
                Some(k) if k.eq_ignore_ascii_case("reference") => "reference",
                _ => "primary",
            };
            links.push(SkillWikiLink {
                skill_node_id: skill_node_id.to_string(),
                pack_id: pack_id.to_string(),
                target_doc_uid: doc_uid.clone(),
                fallback_path: Some(norm_path),
                anchor_hint,
                link_kind: link_kind.to_string(),
                origin: "pack".to_string(),
            });
        }
    }

    // Always clear previous pack-declared links for this pack and insert new ones in one transaction;
    // `origin = 'user'` and `'builtin'` are untouched.
    info_db.replace_pack_skill_wiki_links(pack_id, &links)?;
    Ok(())
}

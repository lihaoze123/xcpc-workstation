use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::date::now_unix_secs;
use crate::error::{InfoError, Result};
use crate::security::short_hash;
use crate::service::InfoService;
use crate::wiki_kpack::{
    KpackArchiveKind, build_kpack, import_kpack, inspect_kpack_archive_kind,
    overlay_media_archive_into, parse_and_validate_kpack_manifest,
};
use crate::wiki_model::{
    KpackBuildReport, KpackManifest, SkillWikiLink, WikiAssetData, WikiCodeBlock, WikiDoc,
    WikiDocToc, WikiNavNode, WikiPack, WikiPackKind, WikiSearchHit, WikiSearchQuery, WikiSection,
    WikiSkillResolution, WikiSyncReport, estimate_tokens, normalize_rel_path,
};
use crate::wiki_nav::detect_pack_config;
use crate::wiki_sync::sync_wiki_pack;

/// Whether a folder holds wiki pages: a MkDocs / literate-nav / GitBook navigation file at its
/// root, or any `.md` file within a few levels (skipping hidden folders and `node_modules`).
fn dir_has_markdown(dir: &Path) -> bool {
    const NAV_FILES: &[&str] = &[
        "mkdocs.yml",
        "mkdocs.yaml",
        "navigation.md",
        "SUMMARY.md",
        "zensical.toml",
    ];
    if NAV_FILES.iter().any(|f| dir.join(f).is_file()) {
        return true;
    }
    fn walk(dir: &Path, depth: usize) -> bool {
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        let mut subdirs = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            if path.is_dir() {
                subdirs.push(path);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
            {
                return true;
            }
        }
        depth > 0 && subdirs.iter().any(|d| walk(d, depth - 1))
    }
    walk(dir, 6)
}

/// Strips Windows verbatim path prefixes (`\\?\C:\...` -> `C:\...`,
/// `\\?\UNC\server\share\...` -> `\\server\share\...`) returned by `fs::canonicalize()`.
fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let Some(s) = path.to_str() else {
        return path.to_path_buf();
    };
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/')
        {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

fn canonicalize_clean(path: &Path) -> std::io::Result<PathBuf> {
    fs::canonicalize(path).map(|p| strip_verbatim_prefix(&p))
}

/// Maximum local asset file size served via `wiki_read_asset` (16 MiB).
const MAX_WIKI_ASSET_BYTES: u64 = 16 * 1024 * 1024;

impl InfoService {
    /// Mount a local Markdown / MkDocs / Git checkout directory directly (zero-copy) and sync it.
    pub fn wiki_mount_local(
        &mut self,
        dir_path: &Path,
        name: Option<&str>,
    ) -> Result<(WikiPack, WikiSyncReport)> {
        if !dir_path.is_dir() {
            return Err(InfoError::NotFound(format!(
                "local wiki directory not found: {}",
                dir_path.display()
            )));
        }
        let canon_dir = canonicalize_clean(dir_path)?;
        let root_str = canon_dir.to_string_lossy().to_string();
        if !dir_has_markdown(&canon_dir) {
            return Err(InfoError::WikiNoMarkdown(root_str));
        }

        // Check for optional pack.toml inside the local directory
        let manifest: Option<KpackManifest> = {
            let p = canon_dir.join("pack.toml");
            if p.is_file() {
                fs::read_to_string(&p)
                    .ok()
                    .and_then(|s| toml::from_str::<KpackManifest>(&s).ok())
            } else {
                None
            }
        };

        let cfg = detect_pack_config(&canon_dir, manifest.as_ref())?;
        let dir_name = canon_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("wiki");

        let display_name = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| manifest.as_ref().map(|m| m.name.clone()))
            .or(cfg.site_name.clone())
            .unwrap_or_else(|| dir_name.to_string());

        let pack_id = manifest
            .as_ref()
            .map(|m| m.pack_id.clone())
            .unwrap_or_else(|| format!("local-{}", short_hash(&root_str)));

        let pack = WikiPack {
            pack_id: pack_id.clone(),
            name: display_name,
            kind: WikiPackKind::LocalDir,
            layout_flavor: cfg.layout_flavor,
            root_path: root_str,
            docs_dir: cfg.docs_dir,
            snippets_base_paths: cfg.snippets_base_paths,
            plugin_id: None,
            version: manifest.as_ref().map(|m| m.version.clone()),
            upstream_repo: manifest
                .as_ref()
                .and_then(|m| m.upstream_repo.clone())
                .or(cfg.repo_url),
            license: manifest.as_ref().map(|m| m.license.clone()),
            attribution: manifest.and_then(|m| m.attribution),
            copyright: cfg.copyright,
            doc_count: 0,
            last_synced_at: None,
            created_at: now_unix_secs(),
            root_missing: false,
        };

        self.wiki_index.upsert_pack(&pack, &cfg.nav)?;
        let report = sync_wiki_pack(
            &mut self.db,
            &mut self.wiki_index,
            &pack,
            false,
            self.wiki_progress.as_deref_mut(),
        )?;
        let updated = self.wiki_index.get_pack(&pack_id)?.unwrap_or(pack);
        Ok((updated, report))
    }

    /// Compute the per-pack media overlay directory (`<dataDir>/wiki_media/<pack_id>`),
    /// kept separate from plugin install directories so plugin upgrades preserve media assets.
    fn wiki_media_overlay_dir(&self, pack_id: &str) -> Option<PathBuf> {
        let packs_dir = self.wiki_packs_dir.as_ref()?;
        let base = packs_dir
            .parent()
            .map(|p| p.join("wiki_media"))
            .unwrap_or_else(|| packs_dir.join("_media"));
        Some(base.join(pack_id))
    }

    /// Import a `.kpack.tar.zst` archive into `<dataDir>/wiki_packs/<pack_id>`, validate it, and sync.
    /// Also accepts standalone companion `*-media.kpack.tar.zst` archives (`media.toml`), overlaying
    /// their bitmaps onto an already-installed `kpack` directory or into `<dataDir>/wiki_media/<pack_id>`
    /// for `plugin_pack` / `local_dir` packs.
    pub fn wiki_import_kpack(&mut self, archive_path: &Path) -> Result<(WikiPack, WikiSyncReport)> {
        let target_packs_dir = self.wiki_packs_dir.clone().ok_or_else(|| {
            InfoError::Validation(
                "wiki_packs_dir is not configured on this InfoService instance".to_string(),
            )
        })?;

        if let KpackArchiveKind::CompanionMedia(media_manifest) =
            inspect_kpack_archive_kind(archive_path)?
        {
            let pack = self
                .wiki_index
                .get_pack(&media_manifest.pack_id)?
                .ok_or_else(|| {
                    InfoError::NotFound(format!(
                        "base wiki pack '{}' is not installed; install the main knowledge pack before importing its companion media pack",
                        media_manifest.pack_id
                    ))
                })?;

            let overlay_target = match pack.kind {
                WikiPackKind::Kpack => PathBuf::from(&pack.root_path),
                WikiPackKind::PluginPack | WikiPackKind::LocalDir => {
                    self.wiki_media_overlay_dir(&pack.pack_id).ok_or_else(|| {
                        InfoError::Validation(
                            "wiki_packs_dir is not configured for companion media overlay"
                                .to_string(),
                        )
                    })?
                }
            };

            let (_validated, overlaid) = overlay_media_archive_into(
                archive_path,
                &overlay_target,
                Some(&pack.pack_id),
                None,
            )?;

            let report = WikiSyncReport {
                pack_id: pack.pack_id.clone(),
                files_scanned: overlaid,
                ..Default::default()
            };
            return Ok((pack, report));
        }

        let (manifest, dest_dir) = import_kpack(archive_path, &target_packs_dir)?;
        let cfg = detect_pack_config(&dest_dir, Some(&manifest))?;

        let pack = WikiPack {
            pack_id: manifest.pack_id.clone(),
            name: manifest.name.clone(),
            kind: WikiPackKind::Kpack,
            layout_flavor: cfg.layout_flavor,
            root_path: dest_dir.to_string_lossy().to_string(),
            docs_dir: cfg.docs_dir,
            snippets_base_paths: cfg.snippets_base_paths,
            plugin_id: None,
            version: Some(manifest.version.clone()),
            upstream_repo: manifest.upstream_repo.clone().or(cfg.repo_url),
            license: Some(manifest.license.clone()),
            attribution: manifest.attribution.clone(),
            copyright: cfg.copyright,
            doc_count: 0,
            last_synced_at: None,
            created_at: now_unix_secs(),
            root_missing: false,
        };

        self.wiki_index.upsert_pack(&pack, &cfg.nav)?;
        let report = sync_wiki_pack(
            &mut self.db,
            &mut self.wiki_index,
            &pack,
            false,
            self.wiki_progress.as_deref_mut(),
        )?;
        let updated = self.wiki_index.get_pack(&manifest.pack_id)?.unwrap_or(pack);
        Ok((updated, report))
    }

    /// Register a pure declarative `knowledge_pack` plugin (directory or `.kpack.tar.zst` file).
    pub fn wiki_register_plugin_pack(
        &mut self,
        plugin_id: &str,
        plugin_version: Option<&str>,
        pack_id: &str,
        name: &str,
        path: &Path,
    ) -> Result<(WikiPack, WikiSyncReport)> {
        let (root_dir, manifest): (PathBuf, Option<KpackManifest>) = if path.is_file() {
            let target_packs_dir = self.wiki_packs_dir.clone().ok_or_else(|| {
                InfoError::Validation(
                    "wiki_packs_dir is not configured for plugin kpack extraction".to_string(),
                )
            })?;
            let (m, dir) = import_kpack(path, &target_packs_dir)?;
            (dir, Some(m))
        } else if path.is_dir() {
            let canon = canonicalize_clean(path)?;
            let manifest_path = canon.join("pack.toml");
            let m = if manifest_path.is_file() {
                let raw = fs::read_to_string(&manifest_path)?;
                Some(parse_and_validate_kpack_manifest(&raw)?)
            } else {
                None
            };
            (canon, m)
        } else {
            return Err(InfoError::NotFound(format!(
                "plugin knowledge pack path not found: {}",
                path.display()
            )));
        };

        let cfg = detect_pack_config(&root_dir, manifest.as_ref())?;
        let effective_pack_id = if !pack_id.trim().is_empty() {
            pack_id.trim().to_string()
        } else if let Some(ref m) = manifest {
            m.pack_id.clone()
        } else {
            format!("plugin-{plugin_id}")
        };

        // If a directory-based plugin ships a companion media archive inside its root,
        // unpack it into the persistent media overlay directory.
        if path.is_dir()
            && let Some(ref m) = manifest
            && let Some(ref companion_rel) = m.companion_media_pack
        {
            let companion_path = root_dir.join(normalize_rel_path(companion_rel));
            if companion_path.is_file()
                && let Some(overlay_dir) = self.wiki_media_overlay_dir(&effective_pack_id)
            {
                let _ = overlay_media_archive_into(
                    &companion_path,
                    &overlay_dir,
                    Some(&m.pack_id),
                    m.companion_media_sha256.as_deref(),
                )?;
            }
        }

        let display_name = if !name.trim().is_empty() {
            name.trim().to_string()
        } else if let Some(ref m) = manifest {
            m.name.clone()
        } else {
            cfg.site_name
                .clone()
                .unwrap_or_else(|| effective_pack_id.clone())
        };

        let pack = WikiPack {
            pack_id: effective_pack_id.clone(),
            name: display_name,
            kind: WikiPackKind::PluginPack,
            layout_flavor: cfg.layout_flavor,
            root_path: root_dir.to_string_lossy().to_string(),
            docs_dir: cfg.docs_dir,
            snippets_base_paths: cfg.snippets_base_paths,
            plugin_id: Some(plugin_id.to_string()),
            version: plugin_version
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .or_else(|| manifest.as_ref().map(|m| m.version.clone())),
            upstream_repo: manifest
                .as_ref()
                .and_then(|m| m.upstream_repo.clone())
                .or(cfg.repo_url),
            license: manifest.as_ref().map(|m| m.license.clone()),
            attribution: manifest.and_then(|m| m.attribution),
            copyright: cfg.copyright,
            doc_count: 0,
            last_synced_at: None,
            created_at: now_unix_secs(),
            root_missing: false,
        };

        self.wiki_index.upsert_pack(&pack, &cfg.nav)?;
        let report = sync_wiki_pack(
            &mut self.db,
            &mut self.wiki_index,
            &pack,
            false,
            self.wiki_progress.as_deref_mut(),
        )?;
        let updated = self
            .wiki_index
            .get_pack(&effective_pack_id)?
            .unwrap_or(pack);
        Ok((updated, report))
    }

    /// List all mounted / installed wiki packs.
    pub fn wiki_list_packs(&self) -> Result<Vec<WikiPack>> {
        let mut packs = self.wiki_index.list_packs()?;
        for pack in &mut packs {
            pack.root_missing = !Path::new(&pack.root_path).is_dir();
        }
        Ok(packs)
    }

    /// Point a mounted pack at its folder's new location (moved or re-cloned), keeping its
    /// `pack_id` and documents' identities, then sync it.
    pub fn wiki_relocate_pack(
        &mut self,
        pack_id: &str,
        new_dir: &Path,
    ) -> Result<(WikiPack, WikiSyncReport)> {
        let mut pack = self
            .wiki_index
            .get_pack(pack_id)?
            .ok_or_else(|| InfoError::NotFound(format!("wiki pack not found: {pack_id}")))?;
        if !new_dir.is_dir() {
            return Err(InfoError::NotFound(format!(
                "local wiki directory not found: {}",
                new_dir.display()
            )));
        }
        let canon_dir = canonicalize_clean(new_dir)?;
        let root_str = canon_dir.to_string_lossy().to_string();
        if !dir_has_markdown(&canon_dir) {
            return Err(InfoError::WikiNoMarkdown(root_str));
        }
        let manifest: Option<KpackManifest> = {
            let p = canon_dir.join("pack.toml");
            p.is_file()
                .then(|| fs::read_to_string(&p).ok())
                .flatten()
                .and_then(|s| toml::from_str::<KpackManifest>(&s).ok())
        };
        let cfg = detect_pack_config(&canon_dir, manifest.as_ref())?;
        pack.root_path = root_str;
        pack.layout_flavor = cfg.layout_flavor;
        pack.docs_dir = cfg.docs_dir;
        pack.snippets_base_paths = cfg.snippets_base_paths;
        pack.root_missing = false;
        self.wiki_index.upsert_pack(&pack, &cfg.nav)?;
        let report = sync_wiki_pack(
            &mut self.db,
            &mut self.wiki_index,
            &pack,
            false,
            self.wiki_progress.as_deref_mut(),
        )?;
        let updated = self.wiki_index.get_pack(pack_id)?.unwrap_or(pack);
        Ok((updated, report))
    }

    /// Return the navigation tree for a mounted / installed wiki pack.
    pub fn wiki_get_pack_nav(&self, pack_id: &str) -> Result<Vec<WikiNavNode>> {
        self.wiki_index.get_pack_nav(pack_id)
    }

    /// Remove a wiki pack from the index (its registry entries stay as `orphaned` in `info.db`).
    pub fn wiki_remove_pack(&mut self, pack_id: &str) -> Result<bool> {
        let existing = self.wiki_index.get_pack(pack_id)?;
        let Some(pack) = existing else {
            return Ok(false);
        };
        // Keep registry docs as orphaned in info.db (skill links still name them)
        self.db.mark_pack_docs_orphaned(pack_id)?;
        let removed = self.wiki_index.remove_pack(pack_id)?;

        // Clean extracted kpack directory only for `Kpack` (NEVER touch `LocalDir`, and preserve
        // `wiki_media` overlay for `PluginPack` so toggling/upgrading a plugin keeps overlaid media).
        if removed
            && pack.kind == WikiPackKind::Kpack
            && let Some(ref packs_dir) = self.wiki_packs_dir
        {
            let pack_path = Path::new(&pack.root_path);
            if let (Ok(canon_base), Ok(canon_pack)) =
                (canonicalize_clean(packs_dir), canonicalize_clean(pack_path))
                && canon_pack.starts_with(&canon_base)
                && canon_pack != canon_base
            {
                let _ = fs::remove_dir_all(&canon_pack);
            }
            if let Some(overlay_dir) = self.wiki_media_overlay_dir(pack_id)
                && overlay_dir.is_dir()
            {
                let _ = fs::remove_dir_all(&overlay_dir);
            }
        }
        Ok(removed)
    }

    /// Incrementally sync one pack (when `pack_id` is `Some`) or all mounted packs (`None`).
    pub fn wiki_sync(&mut self, pack_id: Option<&str>, force: bool) -> Result<Vec<WikiSyncReport>> {
        let packs = if let Some(pid) = pack_id {
            let p = self
                .wiki_index
                .get_pack(pid)?
                .ok_or_else(|| InfoError::NotFound(format!("wiki pack not found: {pid}")))?;
            vec![p]
        } else {
            self.wiki_index.list_packs()?
        };

        // Syncing every pack skips the ones whose folder is gone (they stay readable and are
        // shown as missing); syncing one pack by id reports it.
        let all = pack_id.is_none();
        let mut reports = Vec::with_capacity(packs.len());
        for pack in packs {
            if all && !Path::new(&pack.root_path).is_dir() {
                continue;
            }
            let rep = sync_wiki_pack(
                &mut self.db,
                &mut self.wiki_index,
                &pack,
                force,
                self.wiki_progress.as_deref_mut(),
            )?;
            reports.push(rep);
        }
        Ok(reports)
    }

    /// 3-layer hybrid Chinese FTS5 search with alias expansion & weighted RRF fusion.
    /// Returns lightweight metadata & <= 180-char excerpts (never full document text).
    pub fn wiki_search(&self, query: &WikiSearchQuery) -> Result<Vec<WikiSearchHit>> {
        let limit = query.limit.unwrap_or(8).clamp(1, 50);

        let allowed_uids: Option<HashSet<String>> = if let Some(ref sid) = query.skill_node_id {
            let links = self.db.list_skill_wiki_links_for_skill(sid)?;
            Some(links.into_iter().map(|l| l.target_doc_uid).collect())
        } else {
            None
        };

        self.wiki_index.search_hybrid(
            &query.query,
            query.pack_id.as_deref(),
            allowed_uids.as_ref(),
            limit,
        )
    }

    /// Resolve a `xcpc-wiki://<pack_id>/<rel_path>` target to its `doc_uid`, following `pack_redirects`.
    pub fn wiki_resolve_doc_by_path(
        &self,
        pack_id: &str,
        rel_path: &str,
    ) -> Result<Option<String>> {
        let mut norm = normalize_rel_path(rel_path);
        let redirects = self.db.get_pack_redirect_map(pack_id)?;
        if let Some(target) = redirects.get(&norm) {
            norm = target.clone();
        }
        if let Some(file) = self.wiki_index.get_file_by_pack_path(pack_id, &norm)? {
            return Ok(Some(file.doc_uid));
        }
        if let Some(reg) = self.db.get_wiki_doc_registry_by_path(pack_id, &norm)? {
            return Ok(Some(reg.doc_uid));
        }
        Ok(None)
    }

    /// Return document outline, attribution, and linked skills (`wiki_get_toc`).
    pub fn wiki_get_toc(&self, doc_uid: &str) -> Result<WikiDocToc> {
        let file = self
            .wiki_index
            .get_file_by_uid(doc_uid)?
            .ok_or_else(|| InfoError::NotFound(format!("wiki document not found: {doc_uid}")))?;
        let pack = self.wiki_index.get_pack(&file.pack_id)?;
        let sections = self.wiki_index.list_section_metas_for_doc(doc_uid)?;
        let skill_links = self.db.list_skill_wiki_links_for_doc(doc_uid)?;

        let upstream_url = pack
            .as_ref()
            .and_then(|p| build_upstream_doc_url(p, &file.rel_path));

        Ok(WikiDocToc {
            doc_uid: file.doc_uid,
            pack_id: file.pack_id,
            rel_path: file.rel_path,
            title: file.title,
            tags: file.tags,
            prerequisites: file.prerequisites,
            license: pack.as_ref().and_then(|p| p.license.clone()),
            attribution: pack.and_then(|p| p.attribution),
            upstream_url,
            skill_links,
            sections,
        })
    }

    /// Fetch a single H2/H3 (or `intro`) section with optional parent intro, code language filtering,
    /// and strict character/token budget control (`wiki_get_section`).
    pub fn wiki_get_section(
        &self,
        doc_uid: &str,
        section_id: &str,
        include_intro: bool,
        code_lang: Option<&str>,
        max_chars: Option<usize>,
    ) -> Result<WikiSection> {
        let file = self
            .wiki_index
            .get_file_by_uid(doc_uid)?
            .ok_or_else(|| InfoError::NotFound(format!("wiki document not found: {doc_uid}")))?;

        let chunk = self
            .wiki_index
            .get_chunk_by_section(doc_uid, section_id)?
            .ok_or_else(|| {
                InfoError::NotFound(format!(
                    "wiki section '{section_id}' not found in document '{doc_uid}'"
                ))
            })?;

        let intro_md = if include_intro && chunk.section_id != "intro" {
            if let Some(intro_id) = chunk.parent_intro_chunk_id {
                self.wiki_index
                    .get_chunk_by_id(intro_id)?
                    .map(|c| c.body_md)
                    .filter(|s| !s.trim().is_empty())
            } else {
                None
            }
        } else {
            None
        };

        let mut body_md = if let Some(lang) = code_lang.map(str::trim).filter(|s| !s.is_empty()) {
            filter_markdown_code_lang(&chunk.body_md, lang)
        } else {
            chunk.body_md.clone()
        };

        let mut truncated = false;
        if let Some(limit) = max_chars.filter(|&n| n > 0) {
            let char_count = body_md.chars().count();
            if char_count > limit {
                body_md = body_md.chars().take(limit).collect::<String>();
                body_md.push('…');
                truncated = true;
            }
        }

        let section_code_blocks: Vec<WikiCodeBlock> = file
            .code_blocks
            .into_iter()
            .filter(|cb| cb.section_id.as_deref() == Some(chunk.section_id.as_str()))
            .filter(
                |cb| match code_lang.map(str::trim).filter(|s| !s.is_empty()) {
                    None => true,
                    Some("none") => false,
                    Some(lang) => cb.language.eq_ignore_ascii_case(lang),
                },
            )
            .collect();

        let est_tokens = estimate_tokens(&body_md);

        Ok(WikiSection {
            doc_uid: file.doc_uid,
            pack_id: file.pack_id,
            title: file.title,
            section_id: chunk.section_id,
            heading: chunk.heading,
            heading_path: chunk.heading_path,
            anchor: chunk.anchor,
            intro_md,
            body_md,
            code_languages: chunk.code_languages,
            code_blocks: section_code_blocks,
            est_tokens,
            truncated,
        })
    }

    /// Load the full rendered wiki document for the desktop reader (`wiki_get_doc`).
    pub fn wiki_get_doc(&self, doc_uid: &str) -> Result<WikiDoc> {
        let file = self
            .wiki_index
            .get_file_by_uid(doc_uid)?
            .ok_or_else(|| InfoError::NotFound(format!("wiki document not found: {doc_uid}")))?;
        let pack = self.wiki_index.get_pack(&file.pack_id)?;
        let sections = self.wiki_index.list_section_metas_for_doc(doc_uid)?;
        let skill_links = self.db.list_skill_wiki_links_for_doc(doc_uid)?;
        let upstream_url = pack
            .as_ref()
            .and_then(|p| build_upstream_doc_url(p, &file.rel_path));

        let render = crate::wiki_render::render_wiki_markdown(&file.rendered_md, &file.title);
        Ok(WikiDoc {
            doc_uid: file.doc_uid,
            pack_id: file.pack_id,
            rel_path: file.rel_path,
            title: file.title,
            tags: file.tags,
            prerequisites: file.prerequisites,
            body_md: file.rendered_md,
            sections,
            code_blocks: file.code_blocks,
            math_formulas: file.math_formulas,
            math_diagnostics: file.math_diagnostics,
            license: pack.as_ref().and_then(|p| p.license.clone()),
            attribution: pack.and_then(|p| p.attribution),
            upstream_url,
            skill_links,
            render,
        })
    }

    /// Safely read a local image/asset inside a mounted wiki pack (`xcpc-asset://<pack_id>/<rel_path>`).
    pub fn wiki_read_asset(&self, pack_id: &str, rel_path: &str) -> Result<WikiAssetData> {
        let pack = self
            .wiki_index
            .get_pack(pack_id)?
            .ok_or_else(|| InfoError::NotFound(format!("wiki pack not found: {pack_id}")))?;

        // Reject absolute paths or `..` components upfront
        let raw = rel_path.trim();
        if raw.is_empty() || raw.starts_with('/') || raw.starts_with('\\') {
            return Err(InfoError::Validation(format!(
                "invalid wiki asset path: {rel_path}"
            )));
        }
        for comp in Path::new(raw).components() {
            if matches!(
                comp,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            ) {
                return Err(InfoError::Validation(format!(
                    "blocked wiki asset path traversal: {rel_path}"
                )));
            }
        }

        let norm = normalize_rel_path(raw);
        let mut search_roots = Vec::new();
        if let Ok(canon_root) = canonicalize_clean(Path::new(&pack.root_path)) {
            search_roots.push(canon_root);
        }
        if let Some(overlay_dir) = self.wiki_media_overlay_dir(pack_id)
            && let Ok(canon_overlay) = canonicalize_clean(&overlay_dir)
        {
            search_roots.push(canon_overlay);
        }

        let mut resolved = None;
        'outer: for root in &search_roots {
            let candidates = [
                if pack.docs_dir == "." || pack.docs_dir.is_empty() {
                    root.join(&norm)
                } else {
                    root.join(&pack.docs_dir).join(&norm)
                },
                root.join(&norm),
            ];
            for cand in candidates {
                if let Ok(c) = canonicalize_clean(&cand) {
                    if !c.starts_with(root) {
                        return Err(InfoError::Validation(format!(
                            "blocked symlink asset escape: {rel_path}"
                        )));
                    }
                    if c.is_file() {
                        resolved = Some(c);
                        break 'outer;
                    }
                }
            }
        }

        let asset_path = resolved.ok_or_else(|| {
            InfoError::NotFound(format!("wiki asset not found: {pack_id}/{norm}"))
        })?;

        let meta = fs::metadata(&asset_path)?;
        if meta.len() > MAX_WIKI_ASSET_BYTES {
            return Err(InfoError::PayloadTooLarge {
                limit: MAX_WIKI_ASSET_BYTES as usize,
                actual: meta.len() as usize,
            });
        }

        let bytes = fs::read(&asset_path)?;
        let mime_type = guess_asset_mime(&asset_path).to_string();

        Ok(WikiAssetData {
            pack_id: pack_id.to_string(),
            rel_path: norm,
            mime_type,
            bytes,
        })
    }

    // -----------------------------------------------------------------------
    // Skill Tree Linkage
    // -----------------------------------------------------------------------

    pub fn wiki_resolve_skill(&self, skill_node_id: &str) -> Result<WikiSkillResolution> {
        let links = self.db.list_skill_wiki_links_for_skill(skill_node_id)?;
        let mut docs = Vec::new();
        for link in links {
            if let Ok(toc) = self.wiki_get_toc(&link.target_doc_uid) {
                docs.push(toc);
            }
        }
        Ok(WikiSkillResolution {
            skill_node_id: skill_node_id.to_string(),
            docs,
        })
    }

    pub fn wiki_get_skill_links_for_doc(&self, doc_uid: &str) -> Result<Vec<SkillWikiLink>> {
        self.db.list_skill_wiki_links_for_doc(doc_uid)
    }

    /// Manually bind a skill tree node ID to a wiki document (`origin = "user"`).
    /// Stored in `<dataDir>/info.db`, survives doc renames via `doc_uid`, and overrides pack/builtin links.
    pub fn wiki_link_skill(
        &self,
        skill_node_id: &str,
        doc_uid: &str,
        anchor_hint: Option<&str>,
        link_kind: Option<&str>,
    ) -> Result<SkillWikiLink> {
        let skill_id = skill_node_id.trim();
        let uid = doc_uid.trim();
        if skill_id.is_empty() {
            return Err(InfoError::Validation(
                "skill_node_id cannot be empty".to_string(),
            ));
        }
        if uid.is_empty() {
            return Err(InfoError::Validation("doc_uid cannot be empty".to_string()));
        }
        let reg = self
            .db
            .get_wiki_doc_registry(uid)?
            .ok_or_else(|| InfoError::NotFound(format!("wiki document not found: {uid}")))?;
        let anchor = anchor_hint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.trim_start_matches('#').to_string())
            .filter(|s| !s.is_empty());
        let kind = match link_kind.map(str::trim) {
            Some(k) if k.eq_ignore_ascii_case("reference") => "reference",
            _ => "primary",
        };
        let link = SkillWikiLink {
            skill_node_id: skill_id.to_string(),
            pack_id: reg.pack_id,
            target_doc_uid: uid.to_string(),
            fallback_path: Some(reg.current_rel_path),
            anchor_hint: anchor,
            link_kind: kind.to_string(),
            origin: "user".to_string(),
        };
        self.db.upsert_skill_wiki_link(&link)?;
        Ok(link)
    }

    /// Remove a user-created skill-to-wiki link (`origin = "user"`).
    pub fn wiki_unlink_skill(&self, skill_node_id: &str, doc_uid: &str) -> Result<bool> {
        let skill_id = skill_node_id.trim();
        let uid = doc_uid.trim();
        if skill_id.is_empty() || uid.is_empty() {
            return Ok(false);
        }
        self.db.delete_user_skill_wiki_link(skill_id, uid)
    }

    /// Build a `.kpack.tar.zst` archive from `source_dir` into `out_dir` with 64 MiB & TASL gates.
    pub fn wiki_pack_build(&self, source_dir: &Path, out_dir: &Path) -> Result<KpackBuildReport> {
        build_kpack(source_dir, out_dir)
    }
}

fn build_upstream_doc_url(pack: &WikiPack, rel_path: &str) -> Option<String> {
    let repo = pack.upstream_repo.as_deref()?.trim().trim_end_matches('/');
    if repo.is_empty() {
        return None;
    }
    let docs = pack.docs_dir.trim_matches('/');
    if docs.is_empty() || docs == "." {
        Some(format!("{repo}/blob/HEAD/{rel_path}"))
    } else {
        Some(format!("{repo}/blob/HEAD/{docs}/{rel_path}"))
    }
}

fn guess_asset_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("avif") => "image/avif",
        _ => "application/octet-stream",
    }
}

/// Filter fenced code blocks inside a Markdown section by requested `code_lang` (`"none"` strips all).
fn filter_markdown_code_lang(md: &str, code_lang: &str) -> String {
    let target = code_lang.trim().to_ascii_lowercase();
    let strip_all = target == "none";
    let mut out = String::with_capacity(md.len());
    let lines: Vec<&str> = md.lines().collect();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        let fence_char = trimmed.chars().next();
        if matches!(fence_char, Some('`') | Some('~')) {
            let fc = fence_char.unwrap();
            let flen = trimmed.chars().take_while(|&c| c == fc).count();
            if flen >= 3 {
                let info = trimmed[flen..].trim();
                let lang = info
                    .trim_matches(|c| c == '{' || c == '}')
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_start_matches('.')
                    .to_ascii_lowercase();
                let norm_lang = match lang.as_str() {
                    "c++" | "cc" | "cxx" | "cpp" => "cpp",
                    "py" | "python3" | "python" => "python",
                    "rs" | "rust" => "rust",
                    other => other,
                };
                let keep = !strip_all && (norm_lang == target || norm_lang.is_empty());

                // Collect until closing fence
                let start_i = i;
                i += 1;
                while i < lines.len() {
                    let t = lines[i].trim_start();
                    let cnt = t.chars().take_while(|&c| c == fc).count();
                    if cnt >= flen && t[cnt..].trim().is_empty() {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                if keep {
                    for l in &lines[start_i..i] {
                        out.push_str(l);
                        out.push('\n');
                    }
                }
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
        i += 1;
    }

    out.trim().to_string()
}

#[cfg(test)]
mod verbatim_prefix_tests {
    use super::*;

    #[test]
    fn strip_verbatim_prefix_handles_drive_unc_and_unix_paths() {
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\C:\Users\alice\wiki")),
            PathBuf::from(r"C:\Users\alice\wiki")
        );
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share\wiki")),
            PathBuf::from(r"\\server\share\wiki")
        );
        assert_eq!(
            strip_verbatim_prefix(Path::new("/tmp/wiki")),
            PathBuf::from("/tmp/wiki")
        );
    }
}

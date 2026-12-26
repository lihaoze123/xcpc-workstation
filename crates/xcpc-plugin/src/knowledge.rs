use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{PluginError, Result};
use crate::manifest::{PluginManifest, validate_plugin_id};

/// Maximum allowed size of a single knowledge pack archive (`.kpack.tar.zst`) or directory (64 MiB).
pub const MAX_KNOWLEDGE_PACK_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum allowed size of a `pack.toml` metadata file (2 MiB).
pub const MAX_KNOWLEDGE_PACK_TOML_BYTES: usize = 2 * 1024 * 1024;

/// Top-level keys strictly forbidden in `pack.toml` to guarantee read-only declarative metadata
/// (no executable scripts, template overrides, or remote fetch directives).
const FORBIDDEN_PACK_TOML_KEYS: &[&str] = &[
    "script",
    "scripts",
    "entry",
    "ui_entry",
    "hook",
    "hooks",
    "template",
    "templates",
    "template_override",
    "fetch",
    "remote",
    "remote_url",
    "download",
    "download_url",
    "exec",
    "command",
    "commands",
    "permissions",
    "network",
    "domains",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgePackTargetKind {
    Directory,
    KpackArchive,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgePackLayoutFlavor {
    Mkdocs,
    LiterateNav,
    #[default]
    FlatDir,
}

/// CC BY-SA 4.0 TASL four-element attribution metadata (`Title`, `Author`, `Source`, `License`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgePackTaslAttribution {
    pub title: String,
    pub author: String,
    pub source: String,
    pub license_url: String,
}

fn default_docs_dir() -> String {
    "docs".to_string()
}

/// Read-only declarative `pack.toml` metadata for a `knowledge_pack` directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgePackMeta {
    pub pack_id: String,
    pub name: xcpc_domain::LocalizedText,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<xcpc_domain::LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_repo: Option<String>,
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<KnowledgePackTaslAttribution>,
    #[serde(default)]
    pub layout_flavor: KnowledgePackLayoutFlavor,
    #[serde(default = "default_docs_dir")]
    pub docs_dir: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snippets_base_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirects_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_map_file: Option<String>,
    #[serde(
        default,
        alias = "files_sha256",
        alias = "checksums",
        alias = "sha256",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub files: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sata_notice: Option<bool>,
    #[serde(
        default,
        alias = "media_companion",
        skip_serializing_if = "Option::is_none"
    )]
    pub companion_media_pack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion_media_sha256: Option<String>,
}

/// A validated knowledge pack entry discovered from an enabled `knowledge_pack` plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedKnowledgePack {
    pub plugin_id: String,
    pub plugin_name: String,
    pub plugin_version: String,
    pub pack_id: String,
    pub name: xcpc_domain::LocalizedText,
    pub rel_path: String,
    pub resolved_path: PathBuf,
    pub target_kind: KnowledgePackTargetKind,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<KnowledgePackMeta>,
}

/// Structured validation error emitted when a `knowledge_pack` plugin fails validation
/// and is skipped cleanly during loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgePackLoadError {
    pub plugin_id: String,
    pub code: String,
    pub message: String,
}

/// Aggregated result of loading all enabled `knowledge_pack` plugins.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedKnowledgePacks {
    #[serde(default)]
    pub packs: Vec<LoadedKnowledgePack>,
    #[serde(default)]
    pub errors: Vec<KnowledgePackLoadError>,
}

fn normalize_license_tokens(license: &str) -> String {
    license
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns `true` when `license` declares a NonCommercial / CC BY-NC license.
pub fn is_noncommercial_license(license: &str) -> bool {
    let norm = normalize_license_tokens(license);
    norm.contains("by nc sa")
        || norm.contains("by nc")
        || norm.contains("nc sa")
        || norm.contains("noncommercial")
        || norm.contains("non commercial")
}

/// Returns `true` when `license` declares a CC BY-SA license (e.g. `CC-BY-SA-4.0` or `CC BY-SA 4.0`).
pub fn is_cc_by_sa_license(license: &str) -> bool {
    let norm = normalize_license_tokens(license);
    norm.contains("by sa") || norm.contains("by nc sa")
}

/// Validates a knowledge pack license identifier (must be non-empty).
pub fn validate_knowledge_pack_license(license: &str, field: &str) -> Result<()> {
    if license.trim().is_empty() {
        return Err(PluginError::ManifestInvalid(format!(
            "{field} cannot be empty"
        )));
    }
    Ok(())
}

fn validate_http_url(raw: &str, field: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PluginError::ManifestInvalid(format!(
            "{field} cannot be empty"
        )));
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|e| PluginError::ManifestInvalid(format!("invalid {field} URL '{raw}': {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(PluginError::ManifestInvalid(format!(
            "{field} '{raw}' must use http or https"
        )));
    }
    Ok(())
}

fn validate_pack_relative_path(raw: &str, field: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\\') || trimmed.starts_with('/') {
        return Err(PluginError::ZipSlip(format!(
            "{field} '{raw}' must be a safe relative path"
        )));
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        return Err(PluginError::ZipSlip(format!(
            "{field} '{raw}' must be a relative path"
        )));
    }
    for comp in p.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(PluginError::ZipSlip(format!(
                "{field} '{raw}' cannot escape pack directory"
            )));
        }
    }
    Ok(())
}

/// Parses and validates a `pack.toml` string according to the declarative `knowledge_pack` rules:
/// - Rejects any forbidden script, template override, or remote fetch keys
/// - Validates `pack_id`, `name`, `version`, `license`, and safe relative paths
/// - Rejects CC BY-NC-SA 4.0 / NonCommercial licenses or license URLs
/// - Requires complete TASL attribution (`title`, `author`, `source`, `license_url`) for CC BY-SA packs
pub fn validate_pack_toml_str(src: &str) -> Result<KnowledgePackMeta> {
    if src.len() > MAX_KNOWLEDGE_PACK_TOML_BYTES {
        return Err(PluginError::InvalidPackage(format!(
            "pack.toml ({} bytes) exceeds 2 MiB metadata limit",
            src.len()
        )));
    }

    let raw_val: toml::Value = toml::from_str(src)?;
    let Some(table) = raw_val.as_table() else {
        return Err(PluginError::ManifestInvalid(
            "pack.toml root must be a TOML table".into(),
        ));
    };
    for forbidden in FORBIDDEN_PACK_TOML_KEYS {
        if table.contains_key(*forbidden) {
            return Err(PluginError::ManifestInvalid(format!(
                "pack.toml contains forbidden key '{forbidden}': knowledge packs must be pure read-only metadata"
            )));
        }
    }

    let meta: KnowledgePackMeta = toml::from_str(src)?;
    validate_plugin_id(&meta.pack_id)?;
    if meta.name.resolve("en").trim().is_empty() {
        return Err(PluginError::ManifestInvalid(
            "pack.toml name cannot be empty".into(),
        ));
    }
    if meta.version.trim().is_empty() {
        return Err(PluginError::ManifestInvalid(
            "pack.toml version cannot be empty".into(),
        ));
    }
    validate_knowledge_pack_license(&meta.license, "pack.toml license")?;

    if let Some(ref repo) = meta.upstream_repo {
        validate_http_url(repo, "pack.toml upstream_repo")?;
    }

    if (is_cc_by_sa_license(&meta.license) || is_noncommercial_license(&meta.license))
        && meta.attribution.is_none()
    {
        return Err(PluginError::ManifestInvalid(
            "CC BY-SA / NonCommercial knowledge pack requires [attribution] with TASL fields (title, author, source, license_url)".into(),
        ));
    }

    if let Some(ref attr) = meta.attribution {
        if attr.title.trim().is_empty() {
            return Err(PluginError::ManifestInvalid(
                "pack.toml attribution.title cannot be empty".into(),
            ));
        }
        if attr.author.trim().is_empty() {
            return Err(PluginError::ManifestInvalid(
                "pack.toml attribution.author cannot be empty".into(),
            ));
        }
        validate_http_url(&attr.source, "pack.toml attribution.source")?;
        validate_http_url(&attr.license_url, "pack.toml attribution.license_url")?;
    }

    validate_pack_relative_path(&meta.docs_dir, "pack.toml docs_dir")?;
    for base in &meta.snippets_base_paths {
        validate_pack_relative_path(base, "pack.toml snippets_base_paths")?;
    }
    if let Some(ref redirects) = meta.redirects_file {
        validate_pack_relative_path(redirects, "pack.toml redirects_file")?;
    }
    if let Some(ref skill_map) = meta.skill_map_file {
        validate_pack_relative_path(skill_map, "pack.toml skill_map_file")?;
    }
    if let Some(ref media_pack) = meta.companion_media_pack {
        validate_pack_relative_path(media_pack, "pack.toml companion_media_pack")?;
    }
    for (file_path, digest) in &meta.files {
        validate_pack_relative_path(file_path, "pack.toml files")?;
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(PluginError::ManifestInvalid(format!(
                "pack.toml files['{file_path}'] checksum must be a 64-char hex SHA-256 digest"
            )));
        }
    }

    Ok(meta)
}

fn dir_size_checked(dir: &Path, root: &Path, limit: u64, total: &mut u64) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(name_str.as_ref(), ".git" | "node_modules") {
            continue;
        }
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if crate::safe_fs::is_symlink_or_reparse_point(&meta) {
            return Err(PluginError::SymlinkEscape(format!(
                "symlink not permitted in knowledge pack dir: {}",
                path.display()
            )));
        }
        if meta.is_dir() {
            dir_size_checked(&path, root, limit, total)?;
        } else if meta.is_file() {
            *total = total.saturating_add(meta.len());
            if *total > limit {
                return Err(PluginError::InvalidPackage(format!(
                    "knowledge pack directory '{}' exceeds 64 MiB size limit ({limit} bytes)",
                    root.display()
                )));
            }
        }
    }
    Ok(())
}

fn has_license_file(pack_dir: &Path) -> Result<bool> {
    for candidate in ["LICENSE", "LICENSE.md", "LICENSE.txt"] {
        let path = pack_dir.join(candidate);
        if let Ok(meta) = std::fs::symlink_metadata(&path) {
            if crate::safe_fs::is_symlink_or_reparse_point(&meta) {
                return Err(PluginError::SymlinkEscape(format!(
                    "knowledge pack license file '{candidate}' cannot be a symlink"
                )));
            }
            if meta.is_file() && meta.len() > 0 {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Validates and loads all `[[knowledge_packs]]` entries declared by `manifest` inside `dir`.
///
/// Enforces:
/// - No path traversal (`..`, absolute paths, backslashes) or symlink escapes
/// - Target is either a pack directory containing a valid `pack.toml`, or a non-empty `.kpack.tar.zst` file
/// - Size guardrail: `<= 64 MiB` per pack archive or directory
/// - Valid `pack.toml` / TASL metadata when present, and strict rejection of CC BY-NC-SA 4.0 mixing
pub fn load_knowledge_pack_from_dir(
    dir: &Path,
    manifest: &PluginManifest,
) -> Result<Vec<LoadedKnowledgePack>> {
    let canonical_dir = std::fs::canonicalize(dir).map_err(|e| {
        PluginError::InvalidPackage(format!(
            "failed to resolve plugin directory '{}': {e}",
            dir.display()
        ))
    })?;

    let mut packs = Vec::with_capacity(manifest.knowledge_packs.len());

    for kp in &manifest.knowledge_packs {
        validate_pack_relative_path(&kp.path, "knowledge_packs[].path")?;
        if let Some(ref license) = kp.license {
            validate_knowledge_pack_license(license, "knowledge_packs[].license")?;
        }

        let candidate = canonical_dir.join(&kp.path);
        let meta = std::fs::symlink_metadata(&candidate).map_err(|e| {
            PluginError::InvalidPackage(format!(
                "missing knowledge_packs['{}'] path '{}': {e}",
                kp.id, kp.path
            ))
        })?;
        if crate::safe_fs::is_symlink_or_reparse_point(&meta) {
            return Err(PluginError::SymlinkEscape(format!(
                "knowledge_packs['{}'] path '{}' cannot be a symlink",
                kp.id, kp.path
            )));
        }
        let canon = std::fs::canonicalize(&candidate)?;
        if !canon.starts_with(&canonical_dir) {
            return Err(PluginError::SymlinkEscape(format!(
                "knowledge_packs['{}'] path '{}' escapes plugin directory",
                kp.id, kp.path
            )));
        }

        if meta.is_dir() {
            let mut size_bytes: u64 = 0;
            dir_size_checked(&canon, &canon, MAX_KNOWLEDGE_PACK_BYTES, &mut size_bytes)?;

            let pack_toml_path = canon.join("pack.toml");
            let pack_toml_meta = std::fs::symlink_metadata(&pack_toml_path).map_err(|e| {
                PluginError::InvalidPackage(format!(
                    "knowledge_packs['{}'] directory '{}' must contain pack.toml: {e}",
                    kp.id, kp.path
                ))
            })?;
            if crate::safe_fs::is_symlink_or_reparse_point(&pack_toml_meta) {
                return Err(PluginError::SymlinkEscape(format!(
                    "knowledge_packs['{}'] pack.toml cannot be a symlink",
                    kp.id
                )));
            }
            if !pack_toml_meta.is_file() {
                return Err(PluginError::InvalidPackage(format!(
                    "knowledge_packs['{}'] pack.toml must be a regular file",
                    kp.id
                )));
            }
            if pack_toml_meta.len() as usize > MAX_KNOWLEDGE_PACK_TOML_BYTES {
                return Err(PluginError::InvalidPackage(format!(
                    "knowledge_packs['{}'] pack.toml exceeds 2 MiB limit",
                    kp.id
                )));
            }
            let raw_pack_toml = std::fs::read_to_string(&pack_toml_path).map_err(|e| {
                PluginError::InvalidPackage(format!(
                    "failed to read knowledge_packs['{}'] pack.toml: {e}",
                    kp.id
                ))
            })?;
            let pack_meta = validate_pack_toml_str(&raw_pack_toml)?;

            if (is_cc_by_sa_license(&pack_meta.license)
                || kp.license.as_deref().is_some_and(is_cc_by_sa_license))
                && !has_license_file(&canon)?
            {
                return Err(PluginError::InvalidPackage(format!(
                    "CC BY-SA knowledge pack '{}' must include a non-empty LICENSE file in '{}'",
                    kp.id, kp.path
                )));
            }

            let docs_candidate = canon.join(&pack_meta.docs_dir);
            if let Ok(docs_meta) = std::fs::symlink_metadata(&docs_candidate) {
                if crate::safe_fs::is_symlink_or_reparse_point(&docs_meta) {
                    return Err(PluginError::SymlinkEscape(format!(
                        "knowledge_packs['{}'] docs_dir '{}' cannot be a symlink",
                        kp.id, pack_meta.docs_dir
                    )));
                }
                if !docs_meta.is_dir() {
                    return Err(PluginError::InvalidPackage(format!(
                        "knowledge_packs['{}'] docs_dir '{}' must be a directory",
                        kp.id, pack_meta.docs_dir
                    )));
                }
                let docs_canon = std::fs::canonicalize(&docs_candidate)?;
                if !docs_canon.starts_with(&canon) {
                    return Err(PluginError::SymlinkEscape(format!(
                        "knowledge_packs['{}'] docs_dir '{}' escapes knowledge pack directory",
                        kp.id, pack_meta.docs_dir
                    )));
                }
            }

            let effective_license = Some(pack_meta.license.clone());
            let effective_repo = pack_meta
                .upstream_repo
                .clone()
                .or_else(|| kp.upstream_repo.clone());

            packs.push(LoadedKnowledgePack {
                plugin_id: manifest.id.clone(),
                plugin_name: manifest.name.clone(),
                plugin_version: manifest.version.clone(),
                pack_id: kp.id.clone(),
                name: kp.name.clone(),
                rel_path: kp.path.clone(),
                resolved_path: canon,
                target_kind: KnowledgePackTargetKind::Directory,
                size_bytes,
                license: effective_license,
                upstream_repo: effective_repo,
                meta: Some(pack_meta),
            });
        } else if meta.is_file() {
            if !kp.path.to_ascii_lowercase().ends_with(".kpack.tar.zst") {
                return Err(PluginError::InvalidPackage(format!(
                    "knowledge_packs['{}'] file '{}' must be a directory with pack.toml or a '.kpack.tar.zst' archive",
                    kp.id, kp.path
                )));
            }
            let size_bytes = meta.len();
            if size_bytes == 0 {
                return Err(PluginError::InvalidPackage(format!(
                    "knowledge_packs['{}'] archive '{}' cannot be empty",
                    kp.id, kp.path
                )));
            }
            if size_bytes > MAX_KNOWLEDGE_PACK_BYTES {
                return Err(PluginError::InvalidPackage(format!(
                    "knowledge_packs['{}'] archive '{}' ({size_bytes} bytes) exceeds 64 MiB limit ({MAX_KNOWLEDGE_PACK_BYTES} bytes)",
                    kp.id, kp.path
                )));
            }

            packs.push(LoadedKnowledgePack {
                plugin_id: manifest.id.clone(),
                plugin_name: manifest.name.clone(),
                plugin_version: manifest.version.clone(),
                pack_id: kp.id.clone(),
                name: kp.name.clone(),
                rel_path: kp.path.clone(),
                resolved_path: canon,
                target_kind: KnowledgePackTargetKind::KpackArchive,
                size_bytes,
                license: kp.license.clone(),
                upstream_repo: kp.upstream_repo.clone(),
                meta: None,
            });
        } else {
            return Err(PluginError::InvalidPackage(format!(
                "knowledge_packs['{}'] path '{}' must be a directory or '.kpack.tar.zst' file",
                kp.id, kp.path
            )));
        }
    }

    Ok(packs)
}

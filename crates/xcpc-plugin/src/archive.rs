//! In-memory ZIP archive reading/writing and SHA-256 helpers exposed to QuickJS plugins.
//!
//! Enforces strict Zip Slip path traversal protection, symlink rejection, compressed input
//! limit (20 MiB), decompressed total limit (50 MiB, anti-ZIP-bomb), and max entry count (1000).

use std::collections::HashSet;
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{PluginError, Result};
use crate::manifest::PluginManifest;
use crate::pack_loaders::is_pure_training_pack;
use crate::safe_fs::read_plugin_file_safe;

/// Maximum encoded ZIP archive byte size accepted as input (20 MiB).
pub const MAX_ARCHIVE_INPUT_BYTES: usize = 20 * 1024 * 1024;
/// Maximum total uncompressed output bytes allowed when reading or creating a ZIP (50 MiB).
pub const MAX_ARCHIVE_UNPACKED_BYTES: u64 = 50 * 1024 * 1024;
/// Maximum number of entries in a single ZIP archive.
pub const MAX_ARCHIVE_ENTRIES: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZipEntryMeta {
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZipEntryData {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_base64: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateZipEntry {
    pub path: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default, alias = "base64", alias = "contentBase64")]
    pub content_base64: Option<String>,
}

fn validate_archive_entry_path(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || raw.contains('\\') || raw.starts_with('/') {
        return Err(PluginError::ZipSlip(raw.to_owned()));
    }
    let rel = Path::new(raw);
    if rel.is_absolute() {
        return Err(PluginError::ZipSlip(raw.to_owned()));
    }
    for comp in rel.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PluginError::ZipSlip(raw.to_owned()));
            }
        }
    }
    Ok(raw.to_owned())
}

fn decode_zip_base64(zip_base64: &str) -> Result<Vec<u8>> {
    // Reject overly large base64 strings before allocating decoded buffer.
    let max_b64 = (MAX_ARCHIVE_INPUT_BYTES / 3 + 2) * 4 + 1024;
    if zip_base64.len() > max_b64 {
        return Err(PluginError::InvalidPackage(format!(
            "ZIP input exceeds maximum size of {MAX_ARCHIVE_INPUT_BYTES} bytes"
        )));
    }
    let cleaned: String = zip_base64.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(cleaned)
        .map_err(|e| PluginError::InvalidArgument(format!("invalid base64 ZIP payload: {e}")))?;
    if bytes.len() > MAX_ARCHIVE_INPUT_BYTES {
        return Err(PluginError::InvalidPackage(format!(
            "ZIP input ({} bytes) exceeds maximum size of {MAX_ARCHIVE_INPUT_BYTES} bytes",
            bytes.len()
        )));
    }
    Ok(bytes)
}

/// Lists all entries in a Base64-encoded ZIP archive with Zip Slip and entry-count validation.
pub fn list_zip(zip_base64: &str) -> Result<Vec<ZipEntryMeta>> {
    let bytes = decode_zip_base64(zip_base64)?;
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| PluginError::InvalidPackage(format!("invalid zip archive: {e}")))?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(PluginError::InvalidPackage(format!(
            "ZIP archive has {} entries (maximum is {MAX_ARCHIVE_ENTRIES})",
            archive.len()
        )));
    }
    let mut out = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let file = archive
            .by_index(i)
            .map_err(|e| PluginError::InvalidPackage(format!("zip entry error: {e}")))?;
        let raw_name = file.name().to_owned();
        if let Some(mode) = file.unix_mode()
            && (mode & 0o170000) == 0o120000
        {
            return Err(PluginError::ZipSlip(format!("symlink entry '{raw_name}'")));
        }
        let path = validate_archive_entry_path(&raw_name)?;
        out.push(ZipEntryMeta {
            path,
            size: file.size(),
            is_dir: file.is_dir(),
        });
    }
    Ok(out)
}

/// Reads selected (or all) file entries from a Base64-encoded ZIP archive into memory,
/// enforcing Zip Slip, symlink rejection, max entry count, and 50 MiB total decompressed limit.
pub fn read_zip(
    zip_base64: &str,
    paths: Option<&[String]>,
    as_text: bool,
) -> Result<Vec<ZipEntryData>> {
    let bytes = decode_zip_base64(zip_base64)?;
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| PluginError::InvalidPackage(format!("invalid zip archive: {e}")))?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(PluginError::InvalidPackage(format!(
            "ZIP archive has {} entries (maximum is {MAX_ARCHIVE_ENTRIES})",
            archive.len()
        )));
    }
    let filter: Option<HashSet<&str>> = paths.map(|list| list.iter().map(String::as_str).collect());

    let mut total_unpacked: u64 = 0;
    let mut out = Vec::new();
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| PluginError::InvalidPackage(format!("zip entry error: {e}")))?;
        let raw_name = file.name().to_owned();
        if let Some(mode) = file.unix_mode()
            && (mode & 0o170000) == 0o120000
        {
            return Err(PluginError::ZipSlip(format!("symlink entry '{raw_name}'")));
        }
        let path = validate_archive_entry_path(&raw_name)?;
        if file.is_dir() {
            continue;
        }
        if let Some(ref set) = filter
            && !set.contains(path.as_str())
        {
            continue;
        }
        let remaining = MAX_ARCHIVE_UNPACKED_BYTES.saturating_sub(total_unpacked);
        let mut buf = Vec::new();
        let mut limited = (&mut file).take(remaining.saturating_add(1));
        limited.read_to_end(&mut buf)?;
        if (buf.len() as u64) > remaining {
            return Err(PluginError::InvalidPackage(format!(
                "ZIP decompressed payload exceeds maximum size of {MAX_ARCHIVE_UNPACKED_BYTES} bytes"
            )));
        }
        total_unpacked = total_unpacked.saturating_add(buf.len() as u64);
        if as_text {
            let text = String::from_utf8(buf).map_err(|e| {
                PluginError::InvalidPackage(format!("ZIP entry '{path}' is not valid UTF-8: {e}"))
            })?;
            out.push(ZipEntryData {
                path,
                text: Some(text),
                content_base64: None,
            });
        } else {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&buf);
            out.push(ZipEntryData {
                path,
                text: None,
                content_base64: Some(b64),
            });
        }
    }
    Ok(out)
}

/// Creates a ZIP archive in memory from `entries` and returns it as a Base64 string.
pub fn create_zip(entries: &[CreateZipEntry]) -> Result<String> {
    if entries.len() > MAX_ARCHIVE_ENTRIES {
        return Err(PluginError::InvalidPackage(format!(
            "too many ZIP entries ({}, maximum is {MAX_ARCHIVE_ENTRIES})",
            entries.len()
        )));
    }
    let mut total_unpacked: u64 = 0;
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buf);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o644);
        for entry in entries {
            let path = validate_archive_entry_path(&entry.path)?;
            if path.ends_with('/') {
                return Err(PluginError::InvalidArgument(format!(
                    "ZIP file entry path '{path}' cannot end with '/'"
                )));
            }
            let data: Vec<u8> = if let Some(ref b64) = entry.content_base64 {
                let cleaned: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
                base64::engine::general_purpose::STANDARD
                    .decode(cleaned)
                    .map_err(|e| {
                        PluginError::InvalidArgument(format!(
                            "invalid base64 for entry '{path}': {e}"
                        ))
                    })?
            } else if let Some(ref text) = entry.text {
                text.as_bytes().to_vec()
            } else {
                Vec::new()
            };
            total_unpacked = total_unpacked.saturating_add(data.len() as u64);
            if total_unpacked > MAX_ARCHIVE_UNPACKED_BYTES {
                return Err(PluginError::InvalidPackage(format!(
                    "total ZIP entry payload exceeds {MAX_ARCHIVE_UNPACKED_BYTES} bytes"
                )));
            }
            writer
                .start_file(&path, options)
                .map_err(|e| PluginError::InvalidPackage(format!("zip write error: {e}")))?;
            writer.write_all(&data)?;
        }
        writer
            .finish()
            .map_err(|e| PluginError::InvalidPackage(format!("zip finish error: {e}")))?;
    }
    let zip_bytes = buf.into_inner();
    Ok(base64::engine::general_purpose::STANDARD.encode(zip_bytes))
}

/// Computes lowercase hex SHA-256 of `input` decoded as `"utf8"` (default) or `"base64"`.
pub fn sha256_encoded(input: &str, encoding: Option<&str>) -> Result<String> {
    match encoding.map(str::trim).unwrap_or("utf8") {
        "" | "utf8" | "utf-8" => Ok(sha256_hex(input.as_bytes())),
        "base64" => {
            let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(cleaned)
                .map_err(|e| PluginError::InvalidArgument(format!("invalid base64 input: {e}")))?;
            Ok(sha256_hex(&bytes))
        }
        other => Err(PluginError::InvalidArgument(format!(
            "unsupported encoding '{other}' (expected 'utf8' or 'base64')"
        ))),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Maximum allowed size of a single font file (`.ttf` / `.otf` / `.ttc`) inside a plugin (25 MiB).
pub const MAX_PLUGIN_FONT_FILE_BYTES: u64 = 25 * 1024 * 1024;
/// Maximum allowed unpacked total size of a plugin directory (64 MiB).
pub const MAX_PLUGIN_UNPACKED_TOTAL_BYTES: u64 = 64 * 1024 * 1024;

const MAX_ZIP_FILE_BYTES: u64 = MAX_PLUGIN_FONT_FILE_BYTES;
const MAX_ZIP_TOTAL_BYTES: u64 = MAX_PLUGIN_UNPACKED_TOTAL_BYTES;

/// Validates a plugin directory's template entries, font directories, symlink isolation,
/// per-font 25 MiB limit, and total unpacked 64 MiB size limit.
pub fn validate_plugin_package_limits(dir: &Path, manifest: &PluginManifest) -> Result<()> {
    let canonical_dir = std::fs::canonicalize(dir).map_err(|e| {
        PluginError::InvalidPackage(format!(
            "failed to resolve plugin directory '{}': {e}",
            dir.display()
        ))
    })?;

    for tpl in &manifest.templates {
        let _ = read_plugin_file_safe(&canonical_dir, &tpl.entry, "templates[].entry")?;
    }

    if !manifest.knowledge_packs.is_empty() {
        let _ = crate::knowledge::load_knowledge_pack_from_dir(&canonical_dir, manifest)?;
    }

    if !manifest.skill_trees.is_empty()
        || !manifest.achievement_packs.is_empty()
        || !manifest.problem_sheets.is_empty()
    {
        let mut pack_bytes: usize = 0;
        for st in &manifest.skill_trees {
            let raw = crate::safe_fs::read_plugin_text_file_safe(
                &canonical_dir,
                &st.entry,
                "skill_trees[].entry",
                &[".toml"],
                None,
            )?;
            pack_bytes = pack_bytes.saturating_add(raw.len());
        }
        for ap in &manifest.achievement_packs {
            let raw = crate::safe_fs::read_plugin_text_file_safe(
                &canonical_dir,
                &ap.entry,
                "achievement_packs[].entry",
                &[".toml"],
                None,
            )?;
            pack_bytes = pack_bytes.saturating_add(raw.len());
        }
        for ps in &manifest.problem_sheets {
            let raw = crate::safe_fs::read_plugin_text_file_safe(
                &canonical_dir,
                &ps.entry,
                "problem_sheets[].entry",
                &[".toml"],
                None,
            )?;
            pack_bytes = pack_bytes.saturating_add(raw.len());
        }
        if pack_bytes > xcpc_domain::MAX_TRAINING_PACK_BYTES {
            return Err(PluginError::InvalidPackage(format!(
                "training_pack plugin '{}' resources ({pack_bytes} bytes) exceed 2 MiB limit ({} bytes)",
                manifest.id,
                xcpc_domain::MAX_TRAINING_PACK_BYTES
            )));
        }
    }

    for font_dir in &manifest.font_dirs {
        if font_dir.trim().is_empty() || font_dir.contains('\\') || font_dir.starts_with('/') {
            return Err(PluginError::ZipSlip(font_dir.clone()));
        }
        let candidate = canonical_dir.join(font_dir);
        let meta = std::fs::symlink_metadata(&candidate).map_err(|e| {
            PluginError::InvalidPackage(format!("missing font_dirs entry '{font_dir}': {e}"))
        })?;
        if crate::safe_fs::is_symlink_or_reparse_point(&meta) {
            return Err(PluginError::SymlinkEscape(format!(
                "font_dirs entry '{font_dir}' cannot be a symlink"
            )));
        }
        if !meta.is_dir() {
            return Err(PluginError::InvalidPackage(format!(
                "font_dirs entry '{font_dir}' is not a directory"
            )));
        }
        let canon = std::fs::canonicalize(&candidate)?;
        if !canon.starts_with(&canonical_dir) {
            return Err(PluginError::SymlinkEscape(format!(
                "font_dirs entry '{font_dir}' escapes plugin directory"
            )));
        }
        check_font_dir_sizes(&canon, &canonical_dir)?;
    }

    let mut total_bytes: u64 = 0;
    walk_dir_size_checked(&canonical_dir, &canonical_dir, &mut total_bytes)?;
    if is_pure_training_pack(manifest) && total_bytes > xcpc_domain::MAX_TRAINING_PACK_BYTES as u64
    {
        return Err(PluginError::InvalidPackage(format!(
            "training_pack plugin '{}' unpacked size ({total_bytes} bytes) exceeds 2 MiB limit ({} bytes)",
            manifest.id,
            xcpc_domain::MAX_TRAINING_PACK_BYTES
        )));
    }
    if total_bytes > MAX_PLUGIN_UNPACKED_TOTAL_BYTES {
        return Err(PluginError::InvalidPackage(format!(
            "plugin '{}' unpacked size ({total_bytes} bytes) exceeds 64 MiB limit ({MAX_PLUGIN_UNPACKED_TOTAL_BYTES} bytes)",
            manifest.id
        )));
    }
    Ok(())
}

fn check_font_dir_sizes(dir: &Path, plugin_root: &Path) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if crate::safe_fs::is_symlink_or_reparse_point(&meta) {
            return Err(PluginError::SymlinkEscape(format!(
                "symlink not permitted in font_dirs: {}",
                path.display()
            )));
        }
        if meta.is_dir() {
            check_font_dir_sizes(&path, plugin_root)?;
            continue;
        }
        if meta.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            if matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc"))
                && meta.len() > MAX_PLUGIN_FONT_FILE_BYTES
            {
                let rel = path
                    .strip_prefix(plugin_root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                return Err(PluginError::InvalidPackage(format!(
                    "font file '{rel}' ({} bytes) exceeds 25 MiB limit ({MAX_PLUGIN_FONT_FILE_BYTES} bytes)",
                    meta.len()
                )));
            }
        }
    }
    Ok(())
}

pub(crate) fn walk_dir_size_checked(dir: &Path, root: &Path, total: &mut u64) -> Result<()> {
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
                "symlink not permitted in plugin dir: {}",
                path.display()
            )));
        }
        if meta.is_dir() {
            walk_dir_size_checked(&path, root, total)?;
        } else if meta.is_file() {
            *total = total.saturating_add(meta.len());
            if *total > MAX_PLUGIN_UNPACKED_TOTAL_BYTES {
                return Err(PluginError::InvalidPackage(format!(
                    "plugin directory '{}' exceeds 64 MiB unpacked size limit",
                    root.display()
                )));
            }
        }
    }
    Ok(())
}

/// Extracts a ZIP archive into `dest_dir` while strictly rejecting any path traversal (Zip Slip),
/// symlinks, or decompressed size bombs.
pub fn extract_zip_safe(zip_bytes: &[u8], dest_dir: &Path) -> Result<()> {
    let cursor = Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| PluginError::InvalidPackage(format!("invalid zip archive: {e}")))?;

    let canonical_dest = std::fs::canonicalize(dest_dir)?;
    let mut total_written: u64 = 0;

    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| PluginError::InvalidPackage(format!("zip entry error: {e}")))?;

        let raw_name = file.name().to_string();
        if raw_name.contains('\\') || raw_name.starts_with('/') {
            return Err(PluginError::ZipSlip(raw_name));
        }

        // Reject symlinks (Unix mode 0o120000).
        if let Some(mode) = file.unix_mode()
            && (mode & 0o170000) == 0o120000
        {
            return Err(PluginError::ZipSlip(format!("symlink entry '{raw_name}'")));
        }

        let rel_path = Path::new(&raw_name);
        if rel_path.is_absolute() {
            return Err(PluginError::ZipSlip(raw_name));
        }
        for comp in rel_path.components() {
            match comp {
                Component::Normal(_) | Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(PluginError::ZipSlip(raw_name));
                }
            }
        }

        let out_path = canonical_dest.join(rel_path);
        if !out_path.starts_with(&canonical_dest) {
            return Err(PluginError::ZipSlip(raw_name));
        }

        if file.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let remaining_total = MAX_ZIP_TOTAL_BYTES.saturating_sub(total_written);
            let max_for_entry = if raw_name.to_ascii_lowercase().ends_with(".kpack.tar.zst") {
                crate::knowledge::MAX_KNOWLEDGE_PACK_BYTES.min(remaining_total)
            } else {
                MAX_ZIP_FILE_BYTES.min(remaining_total)
            };
            let mut out_file = std::fs::File::create(&out_path)?;
            let mut limited = (&mut file).take(max_for_entry.saturating_add(1));
            let written = std::io::copy(&mut limited, &mut out_file)?;
            if written > max_for_entry {
                drop(out_file);
                let _ = std::fs::remove_file(&out_path);
                return Err(PluginError::InvalidPackage(format!(
                    "zip entry '{raw_name}' exceeds decompressed size limit"
                )));
            }
            total_written = total_written.saturating_add(written);
        }
    }

    Ok(())
}

pub(crate) fn locate_extracted_plugin_root(staging_dir: &Path) -> Result<PathBuf> {
    if staging_dir.join("manifest.toml").is_file() {
        return Ok(staging_dir.to_path_buf());
    }
    let mut subdirs = Vec::new();
    for entry in std::fs::read_dir(staging_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            subdirs.push(path);
        }
    }
    if subdirs.len() == 1 && subdirs[0].join("manifest.toml").is_file() {
        return Ok(subdirs.remove(0));
    }
    Err(PluginError::InvalidPackage(
        "zip archive does not contain manifest.toml at root or single top-level directory".into(),
    ))
}

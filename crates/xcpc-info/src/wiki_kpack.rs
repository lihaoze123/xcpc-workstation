use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use tar::{Archive, Builder, EntryType, Header};

use crate::error::{InfoError, Result};
use crate::security::sha256_hex;
use crate::wiki_model::{
    KPACK_MAX_BYTES, KPACK_MAX_ENTRIES, KPACK_MAX_UNCOMPRESSED_BYTES, KpackBuildReport,
    KpackManifest, KpackMediaManifest, TaslAttribution, normalize_rel_path,
};

/// Discriminated archive kind detected from a `.kpack.tar.zst` root manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KpackArchiveKind {
    Main,
    CompanionMedia(KpackMediaManifest),
}

const DISALLOWED_PACK_TOML_KEYS: &[&str] = &[
    "entry",
    "script",
    "scripts",
    "hooks",
    "fetch",
    "remote_url",
    "template_override",
    "wasm",
    "js",
];

const BITMAP_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif"];

/// Parse and strictly validate a declarative `pack.toml` manifest.
pub fn parse_and_validate_kpack_manifest(toml_text: &str) -> Result<KpackManifest> {
    let raw_val: toml::Value = toml::from_str(toml_text)?;
    if let Some(tbl) = raw_val.as_table() {
        for &bad_key in DISALLOWED_PACK_TOML_KEYS {
            if tbl.contains_key(bad_key) {
                return Err(InfoError::Validation(format!(
                    "pack.toml must be metadata-only: disallowed key '{bad_key}'"
                )));
            }
        }
    }

    let manifest: KpackManifest = toml::from_str(toml_text)?;
    validate_kpack_manifest(&manifest)?;
    Ok(manifest)
}

/// Strictly validate a `KpackManifest` for safe IDs, paths, license compliance, and TASL attribution.
pub fn validate_kpack_manifest(manifest: &KpackManifest) -> Result<()> {
    let pid = manifest.pack_id.trim();
    if pid.is_empty()
        || !pid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(InfoError::Validation(format!(
            "invalid pack_id '{pid}': must be non-empty ASCII alphanumeric, '-' or '_'"
        )));
    }
    if manifest.name.trim().is_empty() {
        return Err(InfoError::Validation(
            "pack.toml 'name' must not be empty".to_string(),
        ));
    }
    if manifest.version.trim().is_empty() {
        return Err(InfoError::Validation(
            "pack.toml 'version' must not be empty".to_string(),
        ));
    }

    // CC BY-SA / NonCommercial TASL 4-element attribution check (permissive packs like MIT may omit attribution)
    let lic_lower = manifest.license.to_ascii_lowercase();
    let needs_attribution = lic_lower.contains("cc-by-sa")
        || lic_lower.contains("cc by-sa")
        || lic_lower.contains("by-sa")
        || lic_lower.contains("by-nc")
        || lic_lower.contains("noncommercial")
        || lic_lower.contains("non-commercial");
    if needs_attribution
        && !manifest
            .attribution
            .as_ref()
            .is_some_and(TaslAttribution::is_complete)
    {
        return Err(InfoError::Validation(
            "CC BY-SA / NonCommercial knowledge pack requires complete TASL attribution (title, author, source, license_url)".to_string(),
        ));
    }

    // Path traversal checks on declared relative paths
    validate_safe_rel_path(&manifest.docs_dir, "docs_dir")?;
    for sp in &manifest.snippets_base_paths {
        validate_safe_rel_path(sp, "snippets_base_paths")?;
    }
    if let Some(ref rf) = manifest.redirects_file {
        validate_safe_rel_path(rf, "redirects_file")?;
    }
    if let Some(ref sm) = manifest.skill_map_file {
        validate_safe_rel_path(sm, "skill_map_file")?;
    }
    if let Some(ref cmp) = manifest.companion_media_pack {
        validate_safe_rel_path(cmp, "companion_media_pack")?;
    }

    Ok(())
}

/// Parse and strictly validate a companion media pack's `media.toml` manifest.
pub fn parse_and_validate_media_manifest(toml_text: &str) -> Result<KpackMediaManifest> {
    let raw_val: toml::Value = toml::from_str(toml_text)?;
    if let Some(tbl) = raw_val.as_table() {
        for &bad_key in DISALLOWED_PACK_TOML_KEYS {
            if tbl.contains_key(bad_key) {
                return Err(InfoError::Validation(format!(
                    "media.toml must be metadata-only: disallowed key '{bad_key}'"
                )));
            }
        }
    }

    let manifest: KpackMediaManifest = toml::from_str(toml_text)?;
    validate_media_manifest(&manifest)?;
    Ok(manifest)
}

/// Validate a parsed `KpackMediaManifest`.
pub fn validate_media_manifest(manifest: &KpackMediaManifest) -> Result<()> {
    let pid = manifest.pack_id.trim();
    if pid.is_empty()
        || !pid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(InfoError::Validation(format!(
            "invalid media pack_id '{pid}': must be non-empty ASCII alphanumeric, '-' or '_'"
        )));
    }
    if manifest.version.trim().is_empty() {
        return Err(InfoError::Validation(
            "media.toml 'version' must not be empty".to_string(),
        ));
    }
    for rel in manifest.files.keys() {
        validate_safe_rel_path(rel, "files")?;
    }
    Ok(())
}

fn validate_safe_rel_path(p: &str, field: &str) -> Result<()> {
    let trimmed = p.trim();
    if trimmed.is_empty() || trimmed == "." {
        return Ok(());
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(InfoError::Validation(format!(
            "pack.toml '{field}' must be relative, got '{trimmed}'"
        )));
    }
    for comp in Path::new(trimmed).components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(InfoError::Validation(format!(
                "pack.toml '{field}' contains disallowed path traversal: '{trimmed}'"
            )));
        }
    }
    Ok(())
}

/// Build a `.kpack.tar.zst` archive from `source_dir` into `out_dir`, enforcing the 64 MiB gate
/// (auto-splitting large bitmaps into a companion `*-media.kpack.tar.zst` archive).
pub fn build_kpack(source_dir: &Path, out_dir: &Path) -> Result<KpackBuildReport> {
    build_kpack_with_limit(source_dir, out_dir, KPACK_MAX_BYTES)
}

/// Same as [`build_kpack`] with a configurable size gate (used by tests to exercise media split).
pub fn build_kpack_with_limit(
    source_dir: &Path,
    out_dir: &Path,
    max_bytes: u64,
) -> Result<KpackBuildReport> {
    if !source_dir.is_dir() {
        return Err(InfoError::NotFound(format!(
            "kpack source directory not found: {}",
            source_dir.display()
        )));
    }
    let manifest_path = source_dir.join("pack.toml");
    if !manifest_path.is_file() {
        return Err(InfoError::Validation(format!(
            "missing pack.toml in {}",
            source_dir.display()
        )));
    }
    let raw_manifest = fs::read_to_string(&manifest_path)?;
    let mut manifest = parse_and_validate_kpack_manifest(&raw_manifest)?;

    fs::create_dir_all(out_dir)?;

    // Collect all files (excluding .git, node_modules, target, pack.toml which we regenerate with SHA-256)
    let mut all_files: Vec<(String, PathBuf, u64)> = Vec::new();
    collect_pack_files(source_dir, source_dir, &mut all_files)?;
    all_files.sort_by(|a, b| a.0.cmp(&b.0));

    // Compute SHA-256 for every file
    let mut file_hashes: BTreeMap<String, String> = BTreeMap::new();
    for (rel, abs, _) in &all_files {
        let bytes = fs::read(abs)?;
        file_hashes.insert(rel.clone(), sha256_hex(&bytes));
    }

    manifest.files = file_hashes.clone();
    manifest.companion_media_pack = None;
    manifest.companion_media_sha256 = None;

    let main_filename = format!("{}.kpack.tar.zst", manifest.pack_id);
    let main_path = out_dir.join(&main_filename);

    // First attempt: pack everything into the main archive
    write_tar_zst(&main_path, &manifest, &all_files)?;
    let main_bytes = fs::metadata(&main_path)?.len();

    if main_bytes <= max_bytes {
        return Ok(KpackBuildReport {
            pack_id: manifest.pack_id,
            main_archive: main_path.to_string_lossy().to_string(),
            main_bytes,
            media_archive: None,
            media_bytes: 0,
            file_count: all_files.len() + 1, // + pack.toml
            media_file_count: 0,
        });
    }

    // Over gate: auto-split bitmap media files into companion `*-media.kpack.tar.zst`
    let (media_files, non_media_files): (Vec<_>, Vec<_>) = all_files
        .into_iter()
        .partition(|(rel, _, _)| is_bitmap_media(rel));

    if media_files.is_empty() {
        let _ = fs::remove_file(&main_path);
        return Err(InfoError::PayloadTooLarge {
            limit: max_bytes as usize,
            actual: main_bytes as usize,
        });
    }

    let media_filename = format!("{}-media.kpack.tar.zst", manifest.pack_id);
    let media_path = out_dir.join(&media_filename);

    let mut media_hashes = BTreeMap::new();
    for (rel, _, _) in &media_files {
        if let Some(h) = file_hashes.get(rel) {
            media_hashes.insert(rel.clone(), h.clone());
        }
    }
    let media_manifest = KpackMediaManifest {
        pack_id: manifest.pack_id.clone(),
        version: manifest.version.clone(),
        files: media_hashes,
    };
    write_media_tar_zst(&media_path, &media_manifest, &media_files)?;
    let media_bytes = fs::metadata(&media_path)?.len();
    let media_archive_sha256 = sha256_hex(&fs::read(&media_path)?);

    let mut main_hashes = BTreeMap::new();
    for (rel, _, _) in &non_media_files {
        if let Some(h) = file_hashes.get(rel) {
            main_hashes.insert(rel.clone(), h.clone());
        }
    }
    manifest.files = main_hashes;
    manifest.companion_media_pack = Some(media_filename);
    manifest.companion_media_sha256 = Some(media_archive_sha256);

    write_tar_zst(&main_path, &manifest, &non_media_files)?;
    let final_main_bytes = fs::metadata(&main_path)?.len();
    if final_main_bytes > max_bytes {
        let _ = fs::remove_file(&main_path);
        let _ = fs::remove_file(&media_path);
        return Err(InfoError::PayloadTooLarge {
            limit: max_bytes as usize,
            actual: final_main_bytes as usize,
        });
    }

    Ok(KpackBuildReport {
        pack_id: manifest.pack_id,
        main_archive: main_path.to_string_lossy().to_string(),
        main_bytes: final_main_bytes,
        media_archive: Some(media_path.to_string_lossy().to_string()),
        media_bytes,
        file_count: non_media_files.len() + 1,
        media_file_count: media_files.len(),
    })
}

/// Inspect a `.kpack.tar.zst` archive to distinguish main packs (`pack.toml`) from
/// standalone companion media packs (`media.toml`).
pub fn inspect_kpack_archive_kind(archive_path: &Path) -> Result<KpackArchiveKind> {
    if !archive_path.is_file() {
        return Err(InfoError::NotFound(format!(
            "kpack archive not found: {}",
            archive_path.display()
        )));
    }
    let file = File::open(archive_path)?;
    let decoder = zstd::stream::Decoder::new(file)?;
    let mut archive = Archive::new(decoder);

    let mut entry_count = 0usize;
    for entry_res in archive.entries()? {
        entry_count += 1;
        if entry_count > KPACK_MAX_ENTRIES {
            break;
        }
        let entry = entry_res?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let raw_path = entry.path()?.into_owned();
        let norm = normalize_rel_path(&raw_path.to_string_lossy());
        if norm == "pack.toml" {
            return Ok(KpackArchiveKind::Main);
        }
        if norm == "media.toml" {
            let mut buf = String::new();
            entry.take(2 * 1024 * 1024).read_to_string(&mut buf)?;
            let manifest = parse_and_validate_media_manifest(&buf)?;
            return Ok(KpackArchiveKind::CompanionMedia(manifest));
        }
    }

    Err(InfoError::Validation(
        "kpack archive missing required root 'pack.toml' or 'media.toml'".to_string(),
    ))
}

/// RAII guard holding an exclusive OS advisory lock on a sibling `.lock` file.
///
/// The lock file is intentionally left in place when unlocked to avoid inode-unlink races
/// between concurrent callers.
struct PackLockGuard {
    file: File,
}

impl Drop for PackLockGuard {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

fn acquire_pack_lock(lock_path: &Path) -> Result<PackLockGuard> {
    if let Some(parent) = lock_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    file.lock()?;
    Ok(PackLockGuard { file })
}

fn staging_parent_dir(target_dir: &Path) -> &Path {
    match target_dir.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        Some(_) => Path::new("."),
        None => target_dir,
    }
}

fn record_and_create_dirs(base: &Path, dir: &Path, created_dirs: &mut Vec<PathBuf>) -> Result<()> {
    let mut missing = Vec::new();
    let mut cur = dir;
    while cur != base && !cur.exists() {
        missing.push(cur.to_path_buf());
        match cur.parent() {
            Some(p) if !p.as_os_str().is_empty() => cur = p,
            _ => break,
        }
    }
    for d in missing.into_iter().rev() {
        match fs::create_dir(&d) {
            Ok(()) => created_dirs.push(d),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Atomically replace `dest_dir` with `stage_dir` using a unique sibling backup directory.
/// If `rename_fn` fails, the previous `dest_dir` is restored from backup and `stage_dir` is
/// cleaned up so an installed pack is never lost.
pub(crate) fn swap_staged_dir_with_rename<F>(
    stage_dir: tempfile::TempDir,
    dest_dir: &Path,
    parent_dir: &Path,
    pack_id: &str,
    rename_fn: F,
) -> Result<()>
where
    F: FnOnce(&Path, &Path) -> io::Result<()>,
{
    let backup_path = if fs::symlink_metadata(dest_dir).is_ok() {
        let backup_dir = tempfile::Builder::new()
            .prefix(&format!(".{pack_id}.backup-"))
            .tempdir_in(parent_dir)?;
        let backup_path = backup_dir.keep();
        fs::remove_dir(&backup_path)?;
        fs::rename(dest_dir, &backup_path)?;
        Some(backup_path)
    } else {
        None
    };

    let staging_path = stage_dir.keep();
    if let Err(err) = rename_fn(&staging_path, dest_dir) {
        if let Some(ref backup_path) = backup_path {
            let _ = fs::rename(backup_path, dest_dir);
        }
        let _ = fs::remove_dir_all(&staging_path);
        return Err(err.into());
    }
    if let Some(backup_path) = backup_path {
        let _ = fs::remove_dir_all(&backup_path).or_else(|_| fs::remove_file(&backup_path));
    }
    Ok(())
}

/// Safely overlay a companion `*-media.kpack.tar.zst` archive into `target_dir` with Tar Slip
/// protection, decompression size limits, optional archive SHA-256 verification, and per-file
/// SHA-256 verification against `media.toml`.
pub fn overlay_media_archive_into(
    media_archive: &Path,
    target_dir: &Path,
    expected_pack_id: Option<&str>,
    expected_archive_sha256: Option<&str>,
) -> Result<(KpackMediaManifest, usize)> {
    overlay_media_archive_impl(
        media_archive,
        target_dir,
        expected_pack_id,
        expected_archive_sha256,
        true,
    )
}

fn overlay_media_archive_impl(
    media_archive: &Path,
    target_dir: &Path,
    expected_pack_id: Option<&str>,
    expected_archive_sha256: Option<&str>,
    acquire_lock: bool,
) -> Result<(KpackMediaManifest, usize)> {
    if !media_archive.is_file() {
        return Err(InfoError::NotFound(format!(
            "companion media archive not found: {}",
            media_archive.display()
        )));
    }

    if let Some(expected_sha) = expected_archive_sha256 {
        let actual_sha = sha256_hex(&fs::read(media_archive)?);
        if !actual_sha.eq_ignore_ascii_case(expected_sha) {
            return Err(InfoError::Validation(format!(
                "companion media archive SHA-256 mismatch for '{}'",
                media_archive.display()
            )));
        }
    }

    let stage_parent = staging_parent_dir(target_dir);
    fs::create_dir_all(stage_parent)?;

    let stage_dir = tempfile::Builder::new()
        .prefix(".kpack-media-stage-")
        .tempdir_in(stage_parent)?;

    extract_tar_zst_safe(media_archive, stage_dir.path())?;

    let manifest_path = stage_dir.path().join("media.toml");
    if !manifest_path.is_file() {
        return Err(InfoError::Validation(
            "companion media archive missing required root 'media.toml'".to_string(),
        ));
    }

    let raw_manifest = fs::read_to_string(&manifest_path)?;
    let manifest = parse_and_validate_media_manifest(&raw_manifest)?;

    if let Some(expected_pid) = expected_pack_id
        && manifest.pack_id != expected_pid
    {
        return Err(InfoError::Validation(format!(
            "companion media pack_id '{}' does not match base pack '{}'",
            manifest.pack_id, expected_pid
        )));
    }

    for (rel, expected_sha) in &manifest.files {
        validate_safe_rel_path(rel, "files")?;
        let fpath = stage_dir.path().join(normalize_rel_path(rel));
        if !fpath.is_file() {
            return Err(InfoError::Validation(format!(
                "companion media archive missing declared file '{rel}'"
            )));
        }
        let actual_sha = sha256_hex(&fs::read(&fpath)?);
        if !actual_sha.eq_ignore_ascii_case(expected_sha) {
            return Err(InfoError::Validation(format!(
                "companion media SHA-256 mismatch for '{rel}'"
            )));
        }
    }

    let mut staged_files = Vec::new();
    collect_pack_files(stage_dir.path(), stage_dir.path(), &mut staged_files)?;

    let _lock = if acquire_lock {
        let target_name = target_dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("pack");
        let lock_path = stage_parent.join(format!(".{target_name}.lock"));
        Some(acquire_pack_lock(&lock_path)?)
    } else {
        None
    };

    fs::create_dir_all(target_dir)?;

    let backup_dir = tempfile::Builder::new()
        .prefix(".kpack-media-backup-")
        .tempdir_in(stage_parent)?;

    let mut backed_up: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut added_files: Vec<PathBuf> = Vec::new();
    let mut created_dirs: Vec<PathBuf> = Vec::new();

    let apply_res: Result<usize> = (|| {
        let mut overlaid = 0usize;
        for (rel, abs, _) in &staged_files {
            if rel == "media.toml" || rel == "pack.toml" {
                continue;
            }
            let dest_path = target_dir.join(rel);
            if dest_path.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::IsADirectory,
                    format!(
                        "cannot overwrite directory '{}' with media file '{rel}'",
                        dest_path.display()
                    ),
                )
                .into());
            }
            if let Some(parent) = dest_path.parent() {
                record_and_create_dirs(target_dir, parent, &mut created_dirs)?;
            }
            if fs::symlink_metadata(&dest_path).is_ok() {
                let backup_path = backup_dir.path().join(rel);
                if let Some(bp) = backup_path.parent() {
                    fs::create_dir_all(bp)?;
                }
                if fs::rename(&dest_path, &backup_path).is_err() {
                    fs::copy(&dest_path, &backup_path)?;
                    fs::remove_file(&dest_path)?;
                }
                backed_up.push((backup_path, dest_path.clone()));
            } else {
                added_files.push(dest_path.clone());
            }
            if fs::rename(abs, &dest_path).is_err() {
                fs::copy(abs, &dest_path)?;
            }
            overlaid += 1;
        }
        Ok(overlaid)
    })();

    match apply_res {
        Ok(overlaid) => Ok((manifest, overlaid)),
        Err(err) => {
            for added in added_files.iter().rev() {
                let _ = fs::remove_file(added);
            }
            for (backup_path, dest_path) in backed_up.iter().rev() {
                let _ = fs::remove_file(dest_path);
                if fs::rename(backup_path, dest_path).is_err() {
                    let _ = fs::copy(backup_path, dest_path);
                }
            }
            for dir in created_dirs.iter().rev() {
                let _ = fs::remove_dir(dir);
            }
            Err(err)
        }
    }
}

/// Safely import a `.kpack.tar.zst` archive into `target_packs_dir/<pack_id>` with Tar Slip
/// protection, decompression size limits, and SHA-256 verification.
/// If a sibling companion media pack declared by `companion_media_pack` exists alongside
/// `archive_path`, it is automatically verified and overlaid into the extracted pack.
pub fn import_kpack(
    archive_path: &Path,
    target_packs_dir: &Path,
) -> Result<(KpackManifest, PathBuf)> {
    if !archive_path.is_file() {
        return Err(InfoError::NotFound(format!(
            "kpack archive not found: {}",
            archive_path.display()
        )));
    }
    fs::create_dir_all(target_packs_dir)?;

    let stage_dir = tempfile::Builder::new()
        .prefix(".kpack-stage-")
        .tempdir_in(target_packs_dir)?;

    extract_tar_zst_safe(archive_path, stage_dir.path())?;

    let manifest_path = stage_dir.path().join("pack.toml");
    if !manifest_path.is_file() {
        return Err(InfoError::Validation(
            "kpack archive missing required root 'pack.toml'".to_string(),
        ));
    }

    let raw_manifest = fs::read_to_string(&manifest_path)?;
    let manifest = parse_and_validate_kpack_manifest(&raw_manifest)?;

    // Verify SHA-256 checksums declared in pack.toml
    for (rel, expected_sha) in &manifest.files {
        validate_safe_rel_path(rel, "files")?;
        let fpath = stage_dir.path().join(normalize_rel_path(rel));
        if !fpath.is_file() {
            return Err(InfoError::Validation(format!(
                "kpack missing declared file '{rel}'"
            )));
        }
        let actual_sha = sha256_hex(&fs::read(&fpath)?);
        if !actual_sha.eq_ignore_ascii_case(expected_sha) {
            return Err(InfoError::Validation(format!(
                "kpack SHA-256 mismatch for '{rel}'"
            )));
        }
    }

    // Auto-overlay sibling companion media archive into our private staging dir before
    // acquiring the per-pack lock (avoids self-deadlock and orphaned stage lock files).
    if let Some(ref companion_rel) = manifest.companion_media_pack
        && let Some(parent_dir) = archive_path.parent()
    {
        let companion_path = parent_dir.join(normalize_rel_path(companion_rel));
        if companion_path.is_file() {
            overlay_media_archive_impl(
                &companion_path,
                stage_dir.path(),
                Some(&manifest.pack_id),
                manifest.companion_media_sha256.as_deref(),
                false,
            )?;
        }
    }

    let lock_path = target_packs_dir.join(format!(".{}.lock", manifest.pack_id));
    let _lock = acquire_pack_lock(&lock_path)?;

    let dest_dir = target_packs_dir.join(&manifest.pack_id);
    swap_staged_dir_with_rename(
        stage_dir,
        &dest_dir,
        target_packs_dir,
        &manifest.pack_id,
        |src, dst| fs::rename(src, dst),
    )?;

    Ok((manifest, dest_dir))
}

/// Extract a `.tar.zst` archive safely into `dest_dir` with Tar Slip & decompression bomb guards.
fn extract_tar_zst_safe(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    let file = File::open(archive_path)?;
    let decoder = zstd::stream::Decoder::new(file)?;
    let mut archive = Archive::new(decoder);

    let mut entry_count = 0usize;
    let mut total_bytes = 0u64;

    for entry_res in archive.entries()? {
        entry_count += 1;
        if entry_count > KPACK_MAX_ENTRIES {
            return Err(InfoError::Validation(format!(
                "kpack archive exceeds maximum entry count ({KPACK_MAX_ENTRIES})"
            )));
        }

        let mut entry = entry_res?;
        let entry_type = entry.header().entry_type();
        if entry_type == EntryType::Symlink
            || entry_type == EntryType::Link
            || entry_type == EntryType::Char
            || entry_type == EntryType::Block
            || entry_type == EntryType::Fifo
        {
            return Err(InfoError::Validation(
                "kpack archive contains disallowed symlink/hardlink/special entry".to_string(),
            ));
        }

        let raw_path = entry.path()?.into_owned();
        if raw_path.is_absolute() {
            return Err(InfoError::Validation(format!(
                "kpack archive contains absolute path: {}",
                raw_path.display()
            )));
        }
        let mut clean_rel = PathBuf::new();
        for comp in raw_path.components() {
            match comp {
                Component::Normal(s) => clean_rel.push(s),
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(InfoError::Validation(format!(
                        "kpack archive contains path traversal: {}",
                        raw_path.display()
                    )));
                }
            }
        }
        if clean_rel.as_os_str().is_empty() {
            continue;
        }

        let out_path = dest_dir.join(&clean_rel);
        if entry_type.is_dir() {
            fs::create_dir_all(&out_path)?;
            continue;
        }
        if !entry_type.is_file() {
            continue;
        }

        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut out_file = File::create(&out_path)?;
        let mut buf = [0u8; 16 * 1024];
        loop {
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total_bytes = total_bytes.saturating_add(n as u64);
            if total_bytes > KPACK_MAX_UNCOMPRESSED_BYTES {
                return Err(InfoError::PayloadTooLarge {
                    limit: KPACK_MAX_UNCOMPRESSED_BYTES as usize,
                    actual: total_bytes as usize,
                });
            }
            io::Write::write_all(&mut out_file, &buf[..n])?;
        }
    }

    Ok(())
}

fn collect_pack_files(
    base: &Path,
    dir: &Path,
    out: &mut Vec<(String, PathBuf, u64)>,
) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?
        .filter_map(std::result::Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == ".git"
            || name_str == "node_modules"
            || name_str == "target"
            || name_str == "__pycache__"
            || name_str == ".DS_Store"
        {
            continue;
        }
        let path = entry.path();
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            collect_pack_files(base, &path, out)?;
        } else if ft.is_file() {
            let rel = path
                .strip_prefix(base)
                .map_err(|e| InfoError::Validation(e.to_string()))?;
            let norm = normalize_rel_path(&rel.to_string_lossy());
            if norm.is_empty() || norm == "pack.toml" {
                continue;
            }
            let size = entry.metadata()?.len();
            out.push((norm, path, size));
        }
    }
    Ok(())
}

fn is_bitmap_media(rel_path: &str) -> bool {
    Path::new(rel_path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            let lower = ext.to_ascii_lowercase();
            BITMAP_EXTENSIONS.contains(&lower.as_str())
        })
}

fn write_tar_zst(
    out_path: &Path,
    manifest: &KpackManifest,
    files: &[(String, PathBuf, u64)],
) -> Result<()> {
    let out_file = File::create(out_path)?;
    let encoder = zstd::stream::Encoder::new(out_file, 3)?;
    let mut tar = Builder::new(encoder);

    // Write generated pack.toml first
    let toml_str = toml::to_string_pretty(manifest)
        .map_err(|e| InfoError::Validation(format!("failed to serialize pack.toml: {e}")))?;
    let toml_bytes = toml_str.as_bytes();
    let mut header = Header::new_gnu();
    header.set_size(toml_bytes.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, "pack.toml", toml_bytes)?;

    for (rel, abs, _) in files {
        let mut f = File::open(abs)?;
        tar.append_file(rel, &mut f)?;
    }

    let encoder = tar.into_inner()?;
    encoder.finish()?;
    Ok(())
}

fn write_media_tar_zst(
    out_path: &Path,
    manifest: &KpackMediaManifest,
    files: &[(String, PathBuf, u64)],
) -> Result<()> {
    let out_file = File::create(out_path)?;
    let encoder = zstd::stream::Encoder::new(out_file, 3)?;
    let mut tar = Builder::new(encoder);

    // Write generated media.toml first
    let toml_str = toml::to_string_pretty(manifest)
        .map_err(|e| InfoError::Validation(format!("failed to serialize media.toml: {e}")))?;
    let toml_bytes = toml_str.as_bytes();
    let mut header = Header::new_gnu();
    header.set_size(toml_bytes.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, "media.toml", toml_bytes)?;

    for (rel, abs, _) in files {
        let mut f = File::open(abs)?;
        tar.append_file(rel, &mut f)?;
    }

    let encoder = tar.into_inner()?;
    encoder.finish()?;
    Ok(())
}

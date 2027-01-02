use std::path::{Component, Path};

use crate::error::{PluginError, Result};

/// Returns `true` if `meta` represents a symlink on any platform or a Windows NTFS reparse point
/// (such as a directory junction or mount point, where `file_type().is_symlink()` returns `false`).
pub(crate) fn is_symlink_or_reparse_point(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_type().is_symlink()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn format_allowed_extensions(allowed_extensions: &[&str]) -> String {
    match allowed_extensions {
        [] => String::new(),
        [single] => (*single).to_string(),
        [first, second] => format!("{first} or {second}"),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
    }
}

/// Reads a plugin-relative UTF-8 text file after rejecting path traversal and any symlinks
/// along the path, verifying its canonical path stays inside `dir`, checking its file extension
/// (case-insensitively) against `allowed_extensions`, and optionally enforcing `max_bytes`
/// before and after reading.
pub(crate) fn read_plugin_text_file_safe(
    dir: &Path,
    rel_path: &str,
    field_name: &str,
    allowed_extensions: &[&str],
    max_bytes: Option<usize>,
) -> Result<String> {
    if rel_path.trim().is_empty() || rel_path.contains('\\') || rel_path.starts_with('/') {
        return Err(PluginError::ZipSlip(rel_path.to_string()));
    }

    if !allowed_extensions.is_empty() {
        let lower = rel_path.to_ascii_lowercase();
        let allowed = allowed_extensions
            .iter()
            .any(|ext| lower.ends_with(&ext.to_ascii_lowercase()));
        if !allowed {
            return Err(PluginError::InvalidPackage(format!(
                "{field_name} '{rel_path}' must be a {} file",
                format_allowed_extensions(allowed_extensions)
            )));
        }
    }

    let rel = Path::new(rel_path);
    if rel.is_absolute() {
        return Err(PluginError::ZipSlip(rel_path.to_string()));
    }

    let canonical_dir = std::fs::canonicalize(dir).map_err(|e| {
        PluginError::InvalidPackage(format!(
            "failed to resolve plugin directory '{}': {e}",
            dir.display()
        ))
    })?;

    let mut current = canonical_dir.clone();
    for comp in rel.components() {
        match comp {
            Component::CurDir => continue,
            Component::Normal(part) => {
                current.push(part);
                let meta = std::fs::symlink_metadata(&current).map_err(|e| {
                    PluginError::InvalidPackage(format!(
                        "failed to read {field_name} '{rel_path}': {e}"
                    ))
                })?;
                if is_symlink_or_reparse_point(&meta) {
                    return Err(PluginError::SymlinkEscape(format!(
                        "{field_name} '{rel_path}' contains a symlink"
                    )));
                }
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PluginError::ZipSlip(rel_path.to_string()));
            }
        }
    }

    let canonical_file = std::fs::canonicalize(&current).map_err(|e| {
        PluginError::InvalidPackage(format!("failed to read {field_name} '{rel_path}': {e}"))
    })?;
    if !canonical_file.starts_with(&canonical_dir) {
        return Err(PluginError::SymlinkEscape(format!(
            "{field_name} '{rel_path}' escapes plugin directory"
        )));
    }

    let meta = std::fs::metadata(&canonical_file).map_err(|e| {
        PluginError::InvalidPackage(format!("failed to stat {field_name} '{rel_path}': {e}"))
    })?;
    if !meta.is_file() {
        return Err(PluginError::InvalidPackage(format!(
            "{field_name} '{rel_path}' is not a regular file"
        )));
    }
    if let Some(limit) = max_bytes
        && meta.len() > limit as u64
    {
        return Err(PluginError::InvalidPackage(format!(
            "{field_name} '{rel_path}' size ({} bytes) exceeds limit ({limit} bytes)",
            meta.len()
        )));
    }

    let raw = std::fs::read_to_string(&canonical_file).map_err(|e| {
        PluginError::InvalidPackage(format!(
            "failed to read UTF-8 {field_name} '{rel_path}': {e}"
        ))
    })?;
    if let Some(limit) = max_bytes
        && raw.len() > limit
    {
        return Err(PluginError::InvalidPackage(format!(
            "{field_name} '{rel_path}' size ({} bytes) exceeds limit ({limit} bytes)",
            raw.len()
        )));
    }
    Ok(raw)
}

/// Reads a plugin-relative file after rejecting path traversal and verifying its canonical path stays within `dir`.
pub(crate) fn read_plugin_file_safe(
    dir: &Path,
    rel_path: &str,
    field_name: &str,
) -> Result<String> {
    if rel_path.trim().is_empty() || rel_path.contains('\\') || rel_path.starts_with('/') {
        return Err(PluginError::ZipSlip(rel_path.to_string()));
    }
    let rel = Path::new(rel_path);
    if rel.is_absolute() {
        return Err(PluginError::ZipSlip(rel_path.to_string()));
    }
    for comp in rel.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(PluginError::ZipSlip(rel_path.to_string()));
        }
    }

    let canonical_dir = std::fs::canonicalize(dir).map_err(|e| {
        PluginError::InvalidPackage(format!(
            "failed to resolve plugin directory '{}': {e}",
            dir.display()
        ))
    })?;
    let candidate = dir.join(rel_path);
    let canonical_file = std::fs::canonicalize(&candidate).map_err(|e| {
        PluginError::InvalidPackage(format!("failed to read {field_name} '{rel_path}': {e}"))
    })?;
    if !canonical_file.starts_with(&canonical_dir) {
        return Err(PluginError::SymlinkEscape(format!(
            "{field_name} '{rel_path}' escapes plugin directory"
        )));
    }
    std::fs::read_to_string(&canonical_file).map_err(|e| {
        PluginError::InvalidPackage(format!("failed to read {field_name} '{rel_path}': {e}"))
    })
}

pub(crate) fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if crate::safe_fs::is_symlink_or_reparse_point(&meta) {
            return Err(PluginError::SymlinkEscape(format!(
                "symlink not permitted in plugin dir: {}",
                path.display()
            )));
        }
        let target = dest.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else if meta.is_file() {
            std::fs::copy(&path, target)?;
        }
    }
    Ok(())
}

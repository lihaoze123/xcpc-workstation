//! Path sandbox and hard write guards for the 6 primitive tools.
//!
//! Enforces:
//! - Containment within `workspace_root` or optional `practice_root` via `canonicalize_clean`
//! - Rejection of `..` traversal and symlink escapes (including dangling symlinks)
//! - Strict write prohibition on `.git/` directories
//! - Strict write prohibition on `frozen = true` or `archived = true` contests (`contests/<id>/`)
//!   and TRDs (`trds/<id>/`)

use std::fs;
use std::path::{Component, Path, PathBuf};

use thiserror::Error;
use xcpc_storage::canonicalize_clean;

/// Sandbox configuration for the primitive tools.
#[derive(Debug, Clone, Default)]
pub struct SandboxConfig {
    /// Active workspace root directory, if a workspace is open.
    pub workspace_root: Option<PathBuf>,
    /// Optional configured practice root directory (may be inside or outside workspace).
    pub practice_root: Option<PathBuf>,
    /// Whether the active model supports multimodal vision inputs.
    pub vision_enabled: bool,
}

/// A path verified to lie inside an allowed sandbox root.
#[derive(Debug, Clone)]
pub struct ResolvedPath {
    /// Absolute path on disk (ready for read/write).
    pub abs_path: PathBuf,
    /// Canonicalized root directory that owns this path.
    pub root: PathBuf,
    /// Forward-slash relative path inside `root` (empty string for root itself).
    pub rel_path: String,
    /// `true` when resolved under `workspace_root`, `false` when under `practice_root`.
    pub is_workspace: bool,
}

/// Errors produced by the path sandbox and write guards.
#[derive(Debug, Error)]
pub enum SandboxError {
    #[error("no workspace or practice root is configured")]
    NoAllowedRoot,
    #[error("path `{0}` escapes allowed workspace/practice roots")]
    PathEscape(String),
    #[error("writing inside `.git/` is strictly forbidden: `{0}`")]
    GitWriteForbidden(String),
    #[error("contest `{0}` is frozen and strictly read-only")]
    ContestFrozen(String),
    #[error("contest `{0}` is archived and strictly read-only")]
    ContestArchived(String),
    #[error("TRD `{0}` is frozen and strictly read-only")]
    TrdFrozen(String),
    #[error("TRD `{0}` is archived and strictly read-only")]
    TrdArchived(String),
    #[error("I/O error resolving `{path}`: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Debug, Clone)]
struct CanonicalRoots {
    workspace: Option<PathBuf>,
    practice: Option<PathBuf>,
}

impl SandboxConfig {
    fn canonical_roots(&self) -> Result<CanonicalRoots, SandboxError> {
        let workspace = match &self.workspace_root {
            Some(p) => Some(canonicalize_clean(p).map_err(|source| SandboxError::Io {
                path: p.display().to_string(),
                source,
            })?),
            None => None,
        };
        let practice = match &self.practice_root {
            Some(p) if p.exists() => {
                Some(canonicalize_clean(p).map_err(|source| SandboxError::Io {
                    path: p.display().to_string(),
                    source,
                })?)
            }
            Some(_) => None,
            None => None,
        };
        if workspace.is_none() && practice.is_none() {
            return Err(SandboxError::NoAllowedRoot);
        }
        Ok(CanonicalRoots {
            workspace,
            practice,
        })
    }

    /// Resolves `raw_path` for read/list operations inside `workspace_root` or `practice_root`.
    pub fn resolve_read(&self, raw_path: &str) -> Result<ResolvedPath, SandboxError> {
        let roots = self.canonical_roots()?;
        resolve_under_roots(&roots, raw_path)
    }

    /// Resolves `raw_path` for write/edit operations, additionally enforcing:
    /// - No writes to `.git/`
    /// - No writes to `frozen = true` or `archived = true` contests (`contests/<id>/`)
    /// - No writes to `frozen = true` or `archived = true` TRDs (`trds/<id>/`)
    pub fn resolve_write(&self, raw_path: &str) -> Result<ResolvedPath, SandboxError> {
        let resolved = self.resolve_read(raw_path)?;
        check_write_guards(&resolved)?;
        Ok(resolved)
    }
}

/// Re-verifies that the parent directory of `resolved.abs_path` stays inside `resolved.root`
/// after `create_dir_all`.
pub fn verify_parent_dir_safe(resolved: &ResolvedPath) -> Result<(), SandboxError> {
    if let Some(parent) = resolved.abs_path.parent() {
        let canonical_parent = canonicalize_clean(parent).map_err(|source| SandboxError::Io {
            path: parent.display().to_string(),
            source,
        })?;
        if !canonical_parent.starts_with(&resolved.root) {
            return Err(SandboxError::PathEscape(resolved.rel_path.clone()));
        }
    }
    Ok(())
}

fn resolve_under_roots(
    roots: &CanonicalRoots,
    raw_path: &str,
) -> Result<ResolvedPath, SandboxError> {
    let trimmed = raw_path.trim();

    // Explicit `@practice` or `@practice/<rel>` prefix always targets `practice_root`.
    if trimmed == "@practice"
        || trimmed.starts_with("@practice/")
        || trimmed.starts_with("@practice\\")
    {
        let pr = roots
            .practice
            .as_ref()
            .ok_or_else(|| SandboxError::PathEscape(raw_path.to_owned()))?;
        let rel = trimmed
            .strip_prefix("@practice")
            .unwrap_or("")
            .trim_start_matches(['/', '\\']);
        return resolve_relative_in_root(pr, rel, false, raw_path);
    }

    let as_path = Path::new(trimmed);

    // Reject any explicit `..` component immediately.
    if as_path
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(SandboxError::PathEscape(raw_path.to_owned()));
    }

    if as_path.is_absolute() {
        // Match against workspace root first, then practice root.
        // Try both direct prefix match and canonicalized-prefix match (e.g. macOS /var -> /private/var).
        if let Some(ws) = &roots.workspace
            && let Some(rel) = strip_root_prefix(as_path, ws)
        {
            return resolve_relative_in_root(ws, &rel, true, raw_path);
        }
        if let Some(pr) = &roots.practice
            && let Some(rel) = strip_root_prefix(as_path, pr)
        {
            return resolve_relative_in_root(pr, &rel, false, raw_path);
        }
        return Err(SandboxError::PathEscape(raw_path.to_owned()));
    }

    // Relative path: use workspace_root if open, otherwise practice_root.
    if let Some(ws) = &roots.workspace {
        resolve_relative_in_root(ws, trimmed, true, raw_path)
    } else if let Some(pr) = &roots.practice {
        resolve_relative_in_root(pr, trimmed, false, raw_path)
    } else {
        Err(SandboxError::NoAllowedRoot)
    }
}

fn strip_root_prefix(abs: &Path, canonical_root: &Path) -> Option<String> {
    if let Ok(rel) = abs.strip_prefix(canonical_root) {
        return Some(rel.to_string_lossy().replace('\\', "/"));
    }
    // If `abs` exists (or its deepest existing ancestor exists), canonicalize that ancestor
    // and check if it starts with `canonical_root`.
    let mut tail = Vec::new();
    let mut cur = abs.to_path_buf();
    loop {
        if cur.exists() {
            let real = canonicalize_clean(&cur).ok()?;
            let base_rel = real.strip_prefix(canonical_root).ok()?;
            let mut full_rel = base_rel.to_path_buf();
            for part in tail.into_iter().rev() {
                full_rel.push(part);
            }
            return Some(full_rel.to_string_lossy().replace('\\', "/"));
        }
        let name = cur.file_name()?.to_os_string();
        tail.push(name);
        if !cur.pop() {
            return None;
        }
    }
}

fn resolve_relative_in_root(
    root: &Path,
    rel: &str,
    is_workspace: bool,
    original_raw: &str,
) -> Result<ResolvedPath, SandboxError> {
    let escape = || SandboxError::PathEscape(original_raw.to_owned());

    let mut path = root.to_path_buf();
    let mut rel_parts = Vec::<String>::new();
    let mut checking = true;

    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(part) => {
                path.push(part);
                rel_parts.push(part.to_string_lossy().into_owned());
                if checking {
                    match fs::symlink_metadata(&path) {
                        Ok(meta) => {
                            if meta.file_type().is_symlink() {
                                match canonicalize_clean(&path) {
                                    Ok(real) => {
                                        if !real.starts_with(root) {
                                            return Err(escape());
                                        }
                                    }
                                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                                        // Dangling symlink: inspect link target lexically.
                                        if !dangling_symlink_stays_inside(&path, root) {
                                            return Err(escape());
                                        }
                                        checking = false;
                                    }
                                    Err(source) => {
                                        return Err(SandboxError::Io {
                                            path: path.display().to_string(),
                                            source,
                                        });
                                    }
                                }
                            }
                        }
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                            ) =>
                        {
                            checking = false;
                        }
                        Err(source) => {
                            return Err(SandboxError::Io {
                                path: path.display().to_string(),
                                source,
                            });
                        }
                    }
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(escape());
            }
        }
    }

    // Defense-in-depth: if the final path exists, canonicalize it and re-check prefix.
    if path.exists() {
        let real = canonicalize_clean(&path).map_err(|source| SandboxError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if !real.starts_with(root) {
            return Err(escape());
        }
    }

    Ok(ResolvedPath {
        abs_path: path,
        root: root.to_path_buf(),
        rel_path: rel_parts.join("/"),
        is_workspace,
    })
}

fn dangling_symlink_stays_inside(link_path: &Path, root: &Path) -> bool {
    let Ok(target) = fs::read_link(link_path) else {
        return false;
    };
    let candidate = if target.is_absolute() {
        target
    } else {
        link_path.parent().unwrap_or(root).join(target)
    };
    let normalized = lexical_normalize(&candidate);
    normalized.starts_with(root)
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

fn check_write_guards(resolved: &ResolvedPath) -> Result<(), SandboxError> {
    // 1. Strictly forbid writing anywhere inside `.git/`.
    if Path::new(&resolved.rel_path)
        .components()
        .any(|c| matches!(c, Component::Normal(part) if part == ".git"))
    {
        return Err(SandboxError::GitWriteForbidden(resolved.rel_path.clone()));
    }

    // Also check canonicalized existing path in case a symlink inside root points into `.git/`.
    if resolved.abs_path.exists()
        && let Ok(real) = canonicalize_clean(&resolved.abs_path)
        && let Ok(rel_real) = real.strip_prefix(&resolved.root)
        && rel_real
            .components()
            .any(|c| matches!(c, Component::Normal(part) if part == ".git"))
    {
        return Err(SandboxError::GitWriteForbidden(resolved.rel_path.clone()));
    }

    if !resolved.is_workspace {
        return Ok(());
    }

    // 2. Forbid writing inside frozen or archived contests (`contests/<id>/...`).
    check_frozen_or_archived_entity(
        &resolved.root,
        &resolved.abs_path,
        "contests",
        "contest.toml",
        SandboxError::ContestFrozen,
        SandboxError::ContestArchived,
    )?;

    // 3. Forbid writing inside frozen or archived TRDs (`trds/<id>/...`).
    check_frozen_or_archived_entity(
        &resolved.root,
        &resolved.abs_path,
        "trds",
        "trd.toml",
        SandboxError::TrdFrozen,
        SandboxError::TrdArchived,
    )?;

    Ok(())
}

fn check_frozen_or_archived_entity(
    workspace_root: &Path,
    abs_path: &Path,
    collection_dir: &str,
    manifest_name: &str,
    frozen_err: impl FnOnce(String) -> SandboxError,
    archived_err: impl FnOnce(String) -> SandboxError,
) -> Result<(), SandboxError> {
    let base = workspace_root.join(collection_dir);
    // Check both logical path and (if existing) canonical path so internal symlinks can't bypass.
    let mut candidates = vec![abs_path.to_path_buf()];
    if abs_path.exists()
        && let Ok(real) = canonicalize_clean(abs_path)
        && real != abs_path
    {
        candidates.push(real);
    }

    for candidate in candidates {
        let Ok(inside) = candidate.strip_prefix(&base) else {
            continue;
        };
        let Some(Component::Normal(id_os)) = inside.components().next() else {
            continue;
        };
        let id = id_os.to_string_lossy().into_owned();
        let manifest_path = base.join(&id).join(manifest_name);
        if !manifest_path.is_file() {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(table) = raw.parse::<toml::Table>() else {
            continue;
        };
        let archived = table
            .get("archived")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false);
        if archived {
            return Err(archived_err(id));
        }
        let frozen = table
            .get("frozen")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false);
        if frozen {
            return Err(frozen_err(id));
        }
    }
    Ok(())
}

//! Path sandbox and hard write guards for the 6 primitive tools.
//!
//! Enforces:
//! - Containment within `workspace_root` or optional `practice_root` via `canonicalize_clean`
//! - Rejection of `..` traversal and symlink escapes (including dangling symlinks)
//! - Strict write prohibition on `.git/` directories
//! - Strict write prohibition on `frozen = true` or `archived = true` contests (`contests/<id>/`)
//!   and TRDs (`trds/<id>/`)

use std::path::{Component, Path, PathBuf};

use thiserror::Error;
use xcpc_storage::{canonicalize_clean, check_workspace_entity_writable, resolve_confined_path};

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
    let abs_path = resolve_confined_path(root, rel).map_err(|err| match err {
        xcpc_storage::Error::PathEscape(_) => SandboxError::PathEscape(original_raw.to_owned()),
        xcpc_storage::Error::Io { path, source } => SandboxError::Io { path, source },
        _ => SandboxError::PathEscape(original_raw.to_owned()),
    })?;
    let rel_path = abs_path
        .strip_prefix(root)
        .map_err(|_| SandboxError::PathEscape(original_raw.to_owned()))?
        .to_string_lossy()
        .replace('\\', "/");

    Ok(ResolvedPath {
        abs_path,
        root: root.to_path_buf(),
        rel_path,
        is_workspace,
    })
}

fn check_write_guards(resolved: &ResolvedPath) -> Result<(), SandboxError> {
    // 1. Strictly forbid writing anywhere inside `.git/` (resolved.abs_path & resolved.rel_path
    // are already canonicalized up to the deepest existing ancestor).
    if Path::new(&resolved.rel_path).components().any(|c| {
        matches!(c, Component::Normal(part) if part.to_string_lossy().eq_ignore_ascii_case(".git"))
    }) {
        return Err(SandboxError::GitWriteForbidden(resolved.rel_path.clone()));
    }

    if !resolved.is_workspace {
        return Ok(());
    }

    // 2. Forbid writing inside frozen or archived contests (`contests/<id>/...`)
    // and TRDs (`trds/<id>/...`).
    check_workspace_entity_writable(&resolved.root, &resolved.abs_path).map_err(
        |err| match err {
            xcpc_storage::Error::Frozen(id) => SandboxError::ContestFrozen(id),
            xcpc_storage::Error::Archived(id) => SandboxError::ContestArchived(id),
            xcpc_storage::Error::TrdFrozen(id) => SandboxError::TrdFrozen(id),
            xcpc_storage::Error::TrdArchived(id) => SandboxError::TrdArchived(id),
            xcpc_storage::Error::PathEscape(path) => SandboxError::PathEscape(path),
            xcpc_storage::Error::Io { path, source } => SandboxError::Io { path, source },
            _ => SandboxError::PathEscape(resolved.rel_path.clone()),
        },
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[cfg(unix)]
    #[test]
    fn resolve_write_blocks_new_files_through_internal_symlinks_to_git_or_frozen_entities() {
        use std::os::unix::fs::symlink;

        let ws = tempdir().unwrap();
        let root = ws.path();

        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("contests/c-frozen")).unwrap();
        fs::write(
            root.join("contests/c-frozen/contest.toml"),
            "name = \"Frozen\"\nfrozen = true\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("contests/c-archived")).unwrap();
        fs::write(
            root.join("contests/c-archived/contest.toml"),
            "name = \"Archived\"\narchived = true\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("trds/t-frozen")).unwrap();
        fs::write(
            root.join("trds/t-frozen/trd.toml"),
            "title = \"Frozen TRD\"\nfrozen = true\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("trds/t-archived")).unwrap();
        fs::write(
            root.join("trds/t-archived/trd.toml"),
            "title = \"Archived TRD\"\narchived = true\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("problems/writable")).unwrap();

        symlink(root.join(".git"), root.join("git-link")).unwrap();
        symlink(root.join("contests/c-frozen"), root.join("frozen-c-link")).unwrap();
        symlink(
            root.join("contests/c-archived"),
            root.join("archived-c-link"),
        )
        .unwrap();
        symlink(root.join("trds/t-frozen"), root.join("frozen-t-link")).unwrap();
        symlink(root.join("trds/t-archived"), root.join("archived-t-link")).unwrap();
        symlink(root.join("problems/writable"), root.join("ok-link")).unwrap();
        symlink("../../outside/evil.txt", root.join("dangling-escape")).unwrap();

        let sandbox = SandboxConfig {
            workspace_root: Some(root.to_path_buf()),
            practice_root: None,
            vision_enabled: false,
        };

        assert!(matches!(
            sandbox.resolve_write("git-link/hooks/new-hook"),
            Err(SandboxError::GitWriteForbidden(_))
        ));
        assert!(matches!(
            sandbox.resolve_write("frozen-c-link/new-file.txt"),
            Err(SandboxError::ContestFrozen(ref id)) if id == "c-frozen"
        ));
        assert!(matches!(
            sandbox.resolve_write("archived-c-link/new-file.txt"),
            Err(SandboxError::ContestArchived(ref id)) if id == "c-archived"
        ));
        assert!(matches!(
            sandbox.resolve_write("frozen-t-link/new-file.txt"),
            Err(SandboxError::TrdFrozen(ref id)) if id == "t-frozen"
        ));
        assert!(matches!(
            sandbox.resolve_write("archived-t-link/new-file.txt"),
            Err(SandboxError::TrdArchived(ref id)) if id == "t-archived"
        ));
        assert!(matches!(
            sandbox.resolve_write("dangling-escape"),
            Err(SandboxError::PathEscape(_))
        ));

        // Valid in-workspace symlink to a writable directory remains allowed.
        let ok = sandbox.resolve_write("ok-link/new-file.txt").unwrap();
        assert_eq!(ok.rel_path, "problems/writable/new-file.txt");
    }

    #[test]
    fn resolve_write_blocks_mixed_case_git_and_frozen_or_archived_entities() {
        let ws = tempdir().unwrap();
        let root = ws.path();

        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("contests/c-frozen")).unwrap();
        fs::write(
            root.join("contests/c-frozen/contest.toml"),
            "name = \"Frozen\"\nfrozen = true\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("contests/c-archived")).unwrap();
        fs::write(
            root.join("contests/c-archived/contest.toml"),
            "name = \"Archived\"\narchived = true\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("trds/t-frozen")).unwrap();
        fs::write(
            root.join("trds/t-frozen/trd.toml"),
            "title = \"Frozen TRD\"\nfrozen = true\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("trds/t-archived")).unwrap();
        fs::write(
            root.join("trds/t-archived/trd.toml"),
            "title = \"Archived TRD\"\narchived = true\n",
        )
        .unwrap();

        let sandbox = SandboxConfig {
            workspace_root: Some(root.to_path_buf()),
            practice_root: None,
            vision_enabled: false,
        };

        for git_path in [".GIT/config", ".Git/hooks/pre-commit", "sub/.GIT/HEAD"] {
            assert!(
                matches!(
                    sandbox.resolve_write(git_path),
                    Err(SandboxError::GitWriteForbidden(_))
                ),
                "expected GitWriteForbidden for {git_path}"
            );
        }

        assert!(matches!(
            sandbox.resolve_write("Contests/C-FROZEN/sub/new.txt"),
            Err(SandboxError::ContestFrozen(ref id)) if id == "c-frozen"
        ));
        assert!(matches!(
            sandbox.resolve_write("CONTESTS/C-ARCHIVED/new.txt"),
            Err(SandboxError::ContestArchived(ref id)) if id == "c-archived"
        ));
        assert!(matches!(
            sandbox.resolve_write("TRDS/T-FROZEN/new.typ"),
            Err(SandboxError::TrdFrozen(ref id)) if id == "t-frozen"
        ));
        assert!(matches!(
            sandbox.resolve_write("Trds/T-ARCHIVED/new.typ"),
            Err(SandboxError::TrdArchived(ref id)) if id == "t-archived"
        ));
    }
}

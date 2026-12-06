//! Precompiled header (`bits/stdc++.h.gch`) cache management.
//!
//! Layout: `<cache_root>/pch/<fingerprint>/`
//! - `bits/stdc++.h.gch` — compiled PCH artifact (written atomically via temp file + rename)
//! - `meta.json` — metadata describing compiler, standard, flags, size, and build time
//!
//! Subsequent single-file compilations pass `-I <cache_root>/pch/<fingerprint>` so GCC
//! automatically picks up `bits/stdc++.h.gch` on `#include <bits/stdc++.h>`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cache::{default_cache_root, write_atomic};
use crate::error::{JudgeError, Result, io_err};
use crate::toolchain::{
    CompilerKind, CppStd, DetectedCompiler, SourceLanguage, detect_toolchain,
    resolve_active_compiler,
};

static PCH_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Specification of compilation flags that partition PCH cache entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PchSpec {
    pub std: CppStd,
    pub define_local: bool,
    pub sanitize: bool,
    #[serde(default)]
    pub extra_flags: Vec<String>,
}

impl Default for PchSpec {
    fn default() -> Self {
        Self {
            std: CppStd::Cpp20,
            define_local: true,
            sanitize: false,
            extra_flags: Vec::new(),
        }
    }
}

/// Options for querying or building a precompiled header.
#[derive(Debug, Clone, Default)]
pub struct PchOptions {
    /// Optional explicit compiler path override (e.g. from desktop preferences).
    pub cxx_override: Option<PathBuf>,
    /// Optional custom cache root (defaults to `<cache_dir>/xcpc`; PCH lives under `<root>/pch/`).
    pub cache_root: Option<PathBuf>,
    /// Compilation flag specification (defaults to C++20 + `-DLOCAL`, non-sanitized).
    pub spec: PchSpec,
    /// When true, rebuilds the PCH even if a valid cached `.gch` already exists.
    pub force: bool,
}

/// Persisted metadata stored in `<pch_dir>/meta.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PchMeta {
    pub fingerprint: String,
    pub compiler_name: String,
    pub compiler_path: String,
    pub compiler_version: String,
    pub compiler_kind: CompilerKind,
    pub std: CppStd,
    pub define_local: bool,
    pub sanitize: bool,
    pub flags: Vec<String>,
    pub header_path: String,
    pub gch_path: String,
    pub size_bytes: u64,
    pub built_at_unix: u64,
}

/// Status of one cached PCH entry on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PchEntry {
    pub fingerprint: String,
    pub include_dir: String,
    pub gch_path: String,
    pub size_bytes: u64,
    pub valid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<PchMeta>,
}

/// Aggregate PCH cache status report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PchStatusReport {
    pub cache_dir: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_compiler: Option<DetectedCompiler>,
    pub spec: PchSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_fingerprint: Option<String>,
    pub ready: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_entry: Option<PchEntry>,
    pub entries: Vec<PchEntry>,
    pub total_size_bytes: u64,
}

/// Result of `build_pch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PchBuildResult {
    pub fingerprint: String,
    pub include_dir: String,
    pub gch_path: String,
    pub rebuilt: bool,
    pub size_bytes: u64,
    pub duration_ms: u64,
    pub meta: PchMeta,
}

/// Result of `clean_pch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PchCleanResult {
    pub removed_count: usize,
    pub freed_bytes: u64,
    pub removed_fingerprints: Vec<String>,
}

/// Returns the default PCH cache root (`<cache_dir>/xcpc/pch`).
pub fn default_pch_root() -> PathBuf {
    default_cache_root().join("pch")
}

fn pch_root_from(cache_root: Option<&Path>) -> PathBuf {
    match cache_root {
        Some(root) => root.join("pch"),
        None => default_pch_root(),
    }
}

/// Returns the deterministic list of compiler flags corresponding to `spec`.
pub fn pch_compile_flags(spec: &PchSpec) -> Vec<String> {
    let lang = SourceLanguage::Cpp { std: spec.std };
    let mut flags = if spec.sanitize {
        lang.sanitizer_compile_flags()
    } else {
        lang.compile_flags()
    };
    if spec.define_local {
        flags.push("-DLOCAL".to_owned());
    }
    for extra in &spec.extra_flags {
        let trimmed = extra.trim();
        if !trimmed.is_empty() {
            flags.push(trimmed.to_owned());
        }
    }
    flags
}

/// Computes a deterministic 16-hex-character SHA-256 fingerprint for `(compiler, spec)`.
pub fn pch_fingerprint(compiler: &DetectedCompiler, spec: &PchSpec) -> String {
    let canonical_path =
        fs::canonicalize(&compiler.path).unwrap_or_else(|_| PathBuf::from(&compiler.path));
    let canonical_str = xcpc_storage::strip_verbatim_prefix(&canonical_path)
        .to_string_lossy()
        .into_owned();
    let flags = pch_compile_flags(spec);

    let mut hasher = Sha256::new();
    hasher.update(b"xcpc-pch-v1\0");
    hasher.update(canonical_str.as_bytes());
    hasher.update(b"\0");
    hasher.update(compiler.version.as_bytes());
    hasher.update(b"\0");
    hasher.update(spec.std.flag().as_bytes());
    hasher.update(b"\0");
    for flag in &flags {
        hasher.update(flag.as_bytes());
        hasher.update(b"\0");
    }
    let hex = format!("{:x}", hasher.finalize());
    hex[..16].to_owned()
}

/// Locates the host `<bits/stdc++.h>` header using `compiler`.
pub fn locate_stdc_header(compiler: &DetectedCompiler, std: CppStd) -> Result<PathBuf> {
    let tmp_dir = tempfile::tempdir().map_err(|e| io_err("create temp dir for stdc++ probe", e))?;
    let probe_src = xcpc_storage::strip_verbatim_prefix(&tmp_dir.path().join("probe_stdc.cpp"));
    let out_null = xcpc_storage::strip_verbatim_prefix(&tmp_dir.path().join("probe_stdc.ii"));
    fs::write(&probe_src, "#include <bits/stdc++.h>\n")
        .map_err(|e| io_err("write stdc++ probe source", e))?;

    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    cmd.arg("-E")
        .arg("-x")
        .arg("c++")
        .arg(std.flag())
        .arg("-H")
        .arg(&probe_src)
        .arg("-o")
        .arg(&out_null);

    let output = cmd
        .output()
        .map_err(|e| io_err(format!("spawn compiler {}", compiler.path), e))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let first = stderr
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("header not found");
        return Err(JudgeError::InvalidConfig(format!(
            "当前编译器无法找到 <bits/stdc++.h>：{first}"
        )));
    }

    for line in stderr.lines() {
        if let Some(rest) = line.strip_prefix(". ") {
            let candidate = PathBuf::from(rest.trim());
            let lower = rest.trim().to_ascii_lowercase().replace('\\', "/");
            if lower.ends_with("bits/stdc++.h") && candidate.is_file() {
                return Ok(candidate);
            }
        }
    }

    Err(JudgeError::InvalidConfig(
        "编译器预处理成功，但未定位到 <bits/stdc++.h> 文件路径".to_owned(),
    ))
}

/// Inspects the PCH cache directory and checks whether the active compiler + `opts.spec`
/// has a ready precompiled header.
pub fn pch_status(opts: &PchOptions) -> PchStatusReport {
    let pch_root = pch_root_from(opts.cache_root.as_deref());
    let tc = detect_toolchain(opts.cxx_override.as_deref());
    let expected_fingerprint = tc.active.as_ref().map(|c| pch_fingerprint(c, &opts.spec));

    let mut entries = scan_pch_entries(&pch_root);
    entries.sort_by(|a, b| a.fingerprint.cmp(&b.fingerprint));

    let total_size_bytes: u64 = entries.iter().map(|e| e.size_bytes).sum();
    let active_entry = expected_fingerprint
        .as_ref()
        .and_then(|fp| entries.iter().find(|e| &e.fingerprint == fp).cloned());
    let ready = active_entry.as_ref().is_some_and(|e| e.valid);

    PchStatusReport {
        cache_dir: pch_root.to_string_lossy().into_owned(),
        active_compiler: tc.active,
        spec: opts.spec.clone(),
        expected_fingerprint,
        ready,
        active_entry,
        entries,
        total_size_bytes,
    }
}

/// Resolves the `-I <dir>` include directory for a ready PCH matching `(compiler, spec)`,
/// returning `None` if no valid `.gch` exists yet.
pub fn resolve_pch_include_dir(
    compiler: &DetectedCompiler,
    spec: &PchSpec,
    cache_root: Option<&Path>,
) -> Option<PathBuf> {
    let pch_root = pch_root_from(cache_root);
    let fp = pch_fingerprint(compiler, spec);
    let include_dir = pch_root.join(&fp);
    let gch_path = include_dir.join("bits").join("stdc++.h.gch");
    if gch_path.is_file() {
        Some(include_dir)
    } else {
        None
    }
}

/// Builds (or returns cached) `bits/stdc++.h.gch` for the active compiler and `opts.spec`.
///
/// The compiled `.gch` and `meta.json` are both written atomically (temp file in the same
/// directory + rename).
pub fn build_pch(opts: &PchOptions) -> Result<PchBuildResult> {
    let start = Instant::now();
    let compiler = resolve_active_compiler(opts.cxx_override.as_deref())?;
    let fp = pch_fingerprint(&compiler, &opts.spec);
    let pch_root = pch_root_from(opts.cache_root.as_deref());
    let include_dir = pch_root.join(&fp);
    let bits_dir = include_dir.join("bits");
    let gch_path = bits_dir.join("stdc++.h.gch");
    let meta_path = include_dir.join("meta.json");

    if !opts.force
        && gch_path.is_file()
        && let Ok(meta_bytes) = fs::read(&meta_path)
        && let Ok(meta) = serde_json::from_slice::<PchMeta>(&meta_bytes)
    {
        let size_bytes = fs::metadata(&gch_path)
            .map(|m| m.len())
            .unwrap_or(meta.size_bytes);
        return Ok(PchBuildResult {
            fingerprint: fp,
            include_dir: include_dir.to_string_lossy().into_owned(),
            gch_path: gch_path.to_string_lossy().into_owned(),
            rebuilt: false,
            size_bytes,
            duration_ms: start.elapsed().as_millis() as u64,
            meta,
        });
    }

    let header_path = locate_stdc_header(&compiler, opts.spec.std)?;
    fs::create_dir_all(&bits_dir)
        .map_err(|e| io_err(format!("create PCH dir {}", bits_dir.display()), e))?;

    let seq = PCH_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let tmp_gch = bits_dir.join(format!(".stdc++.h.{pid}.{seq}.tmp.gch"));

    let flags = pch_compile_flags(&opts.spec);
    let header_arg = xcpc_storage::strip_verbatim_prefix(&header_path);
    let tmp_arg = xcpc_storage::strip_verbatim_prefix(&tmp_gch);

    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    cmd.arg("-x").arg("c++-header");
    for f in &flags {
        cmd.arg(f);
    }
    cmd.arg(&header_arg).arg("-o").arg(&tmp_arg);

    let output = cmd
        .output()
        .map_err(|e| io_err(format!("spawn compiler {} for PCH build", compiler.path), e))?;
    if !output.status.success() {
        let _ = fs::remove_file(&tmp_gch);
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let first = stderr.lines().next().unwrap_or("PCH compilation failed");
        return Err(JudgeError::Internal(format!("构建 PCH 失败：{first}")));
    }

    if let Err(e) = fs::rename(&tmp_gch, &gch_path) {
        let _ = fs::remove_file(&tmp_gch);
        return Err(io_err(format!("rename PCH into {}", gch_path.display()), e));
    }

    let size_bytes = fs::metadata(&gch_path).map(|m| m.len()).unwrap_or(0);
    let built_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let meta = PchMeta {
        fingerprint: fp.clone(),
        compiler_name: compiler.name,
        compiler_path: compiler.path,
        compiler_version: compiler.version,
        compiler_kind: compiler.kind,
        std: opts.spec.std,
        define_local: opts.spec.define_local,
        sanitize: opts.spec.sanitize,
        flags,
        header_path: header_path.to_string_lossy().into_owned(),
        gch_path: gch_path.to_string_lossy().into_owned(),
        size_bytes,
        built_at_unix,
    };

    let meta_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|e| JudgeError::Internal(format!("serialize PCH meta: {e}")))?;
    write_atomic(&meta_path, &meta_bytes)?;

    Ok(PchBuildResult {
        fingerprint: fp,
        include_dir: include_dir.to_string_lossy().into_owned(),
        gch_path: gch_path.to_string_lossy().into_owned(),
        rebuilt: true,
        size_bytes,
        duration_ms: start.elapsed().as_millis() as u64,
        meta,
    })
}

/// Removes one PCH entry (when `fingerprint` is `Some`) or all cached PCH entries (when `None`).
pub fn clean_pch(cache_root: Option<&Path>, fingerprint: Option<&str>) -> Result<PchCleanResult> {
    let pch_root = pch_root_from(cache_root);
    if !pch_root.exists() {
        return Ok(PchCleanResult {
            removed_count: 0,
            freed_bytes: 0,
            removed_fingerprints: Vec::new(),
        });
    }

    if let Some(fp) = fingerprint {
        let trimmed = fp.trim();
        if trimmed.is_empty()
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains("..")
        {
            return Err(JudgeError::InvalidConfig(format!(
                "无效的 PCH 指纹：{trimmed:?}"
            )));
        }
        let target = pch_root.join(trimmed);
        if !target.exists() {
            return Ok(PchCleanResult {
                removed_count: 0,
                freed_bytes: 0,
                removed_fingerprints: Vec::new(),
            });
        }
        let bytes = dir_size_bytes(&target);
        fs::remove_dir_all(&target)
            .map_err(|e| io_err(format!("remove PCH entry {}", target.display()), e))?;
        return Ok(PchCleanResult {
            removed_count: 1,
            freed_bytes: bytes,
            removed_fingerprints: vec![trimmed.to_owned()],
        });
    }

    let mut removed_fingerprints = Vec::new();
    let mut freed_bytes = 0u64;
    let read_dir = fs::read_dir(&pch_root)
        .map_err(|e| io_err(format!("read PCH cache dir {}", pch_root.display()), e))?;
    for entry in read_dir.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let bytes = dir_size_bytes(&path);
        fs::remove_dir_all(&path)
            .map_err(|e| io_err(format!("remove PCH entry {}", path.display()), e))?;
        freed_bytes = freed_bytes.saturating_add(bytes);
        removed_fingerprints.push(name);
    }
    removed_fingerprints.sort();

    Ok(PchCleanResult {
        removed_count: removed_fingerprints.len(),
        freed_bytes,
        removed_fingerprints,
    })
}

fn scan_pch_entries(pch_root: &Path) -> Vec<PchEntry> {
    let Ok(read_dir) = fs::read_dir(pch_root) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for entry in read_dir.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let fingerprint = entry.file_name().to_string_lossy().into_owned();
        let gch_path = dir.join("bits").join("stdc++.h.gch");
        let meta_path = dir.join("meta.json");
        let valid = gch_path.is_file();
        let size_bytes = if valid {
            fs::metadata(&gch_path).map(|m| m.len()).unwrap_or(0)
        } else {
            0
        };
        let meta = fs::read(&meta_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<PchMeta>(&bytes).ok());
        entries.push(PchEntry {
            fingerprint,
            include_dir: dir.to_string_lossy().into_owned(),
            gch_path: gch_path.to_string_lossy().into_owned(),
            size_bytes,
            valid,
            meta,
        });
    }
    entries
}

fn dir_size_bytes(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

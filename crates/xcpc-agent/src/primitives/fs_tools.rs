//! Implementation of the 4 filesystem primitive tools: `read`, `write`, `edit`, `list`.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use base64::Engine as _;
use xcpc_storage::{canonicalize_clean, write_atomic};

use crate::primitives::sandbox::{SandboxConfig, verify_parent_dir_safe};
use crate::primitives::{PrimitiveImage, PrimitiveResult};

/// Default and maximum number of lines returned by a single `read` call.
pub const DEFAULT_READ_MAX_LINES: usize = 500;
/// Maximum UTF-8 output bytes returned by a single `read` call (64 KiB).
pub const MAX_READ_BYTES: usize = 64 * 1024;
/// Maximum image file size accepted by `read` (10 MiB).
pub const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
/// Maximum file size scanned during `list` keyword search (2 MiB).
const MAX_GREP_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Maximum single line length scanned/displayed during `list` keyword search.
const MAX_GREP_LINE_BYTES: usize = 4096;
/// Maximum file size for exact remaining-line counting in `read` (8 MiB).
const MAX_LINE_COUNT_SCAN_BYTES: u64 = 8 * 1024 * 1024;
/// Default max results for `list`.
const DEFAULT_LIST_MAX_RESULTS: usize = 100;
/// Hard ceiling on `max_results` for `list`.
const HARD_LIST_MAX_RESULTS: usize = 500;
/// Directory names automatically skipped during `list` traversal.
const SKIPPED_DIRS: &[&str] = &[".git", "build", "target", "node_modules"];

/// Executes `read(path, offset, limit)`.
pub fn exec_read(
    sandbox: &SandboxConfig,
    raw_path: &str,
    offset: Option<usize>,
    limit: Option<usize>,
) -> PrimitiveResult {
    let resolved = match sandbox.resolve_read(raw_path) {
        Ok(r) => r,
        Err(e) => return PrimitiveResult::error(e.to_string()),
    };

    let meta = match fs::metadata(&resolved.abs_path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return PrimitiveResult::error(format!("file not found: `{raw_path}`"));
        }
        Err(e) => {
            return PrimitiveResult::error(format!("failed to stat `{raw_path}`: {e}"));
        }
    };

    if meta.is_dir() {
        return PrimitiveResult::error(format!(
            "`{raw_path}` is a directory; use `list` to inspect directories"
        ));
    }

    if let Some(media_type) = image_media_type(&resolved.abs_path) {
        return read_image_file(
            &resolved.abs_path,
            raw_path,
            media_type,
            meta.len(),
            sandbox.vision_enabled,
        );
    }

    read_text_file(
        &resolved.abs_path,
        raw_path,
        meta.len(),
        offset.unwrap_or(1).max(1),
        limit
            .unwrap_or(DEFAULT_READ_MAX_LINES)
            .clamp(1, DEFAULT_READ_MAX_LINES),
    )
}

fn image_media_type(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn read_image_file(
    abs_path: &Path,
    display_path: &str,
    media_type: &str,
    size_bytes: u64,
    vision_enabled: bool,
) -> PrimitiveResult {
    if size_bytes > MAX_IMAGE_BYTES {
        return PrimitiveResult::error(format!(
            "image `{display_path}` is too large ({size_bytes} bytes; max {MAX_IMAGE_BYTES} bytes)"
        ));
    }

    let bytes = match fs::read(abs_path) {
        Ok(b) => b,
        Err(e) => return PrimitiveResult::error(format!("failed to read `{display_path}`: {e}")),
    };

    let dims = png_dimensions(&bytes);
    let dim_suffix = match dims {
        Some((w, h)) => format!(", {w}x{h}"),
        None => String::new(),
    };

    if !vision_enabled {
        return PrimitiveResult::ok(format!(
            "Image `{display_path}` ({size_bytes} bytes, {media_type}{dim_suffix}). \
             Vision is disabled for the current model; image bytes were not attached."
        ));
    }

    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    PrimitiveResult {
        text: format!("Image `{display_path}` ({size_bytes} bytes, {media_type}{dim_suffix})."),
        is_error: false,
        image: Some(PrimitiveImage {
            media_type: media_type.to_owned(),
            base64: b64,
            width: dims.map(|(w, _)| w),
            height: dims.map(|(_, h)| h),
        }),
    }
}

fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() >= 24 && &bytes[..8] == PNG_SIG && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return Some((w, h));
    }
    None
}

fn read_text_file(
    abs_path: &Path,
    display_path: &str,
    file_size: u64,
    start_line: usize,
    max_lines: usize,
) -> PrimitiveResult {
    let mut file = match File::open(abs_path) {
        Ok(f) => f,
        Err(e) => return PrimitiveResult::error(format!("failed to open `{display_path}`: {e}")),
    };

    // Binary check on first 8 KiB.
    let mut probe = [0u8; 8192];
    let probe_n = match file.read(&mut probe) {
        Ok(n) => n,
        Err(e) => return PrimitiveResult::error(format!("failed to read `{display_path}`: {e}")),
    };
    if probe[..probe_n].contains(&0) {
        return PrimitiveResult::error(format!(
            "`{display_path}` appears to be a binary file ({file_size} bytes) and cannot be read as UTF-8 text"
        ));
    }

    // Reopen from start for buffered streaming.
    let file = match File::open(abs_path) {
        Ok(f) => f,
        Err(e) => return PrimitiveResult::error(format!("failed to open `{display_path}`: {e}")),
    };
    let mut reader = BufReader::new(file);

    let mut current_line = 0usize;
    let mut collected_lines = 0usize;
    let mut output = String::new();
    let mut truncated_by_bytes = false;
    let mut has_more_lines = false;
    let mut bytes_consumed_from_file = 0u64;
    let mut raw_buf = Vec::<u8>::new();

    loop {
        raw_buf.clear();
        let n = match reader.read_until(b'\n', &mut raw_buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                return PrimitiveResult::error(format!("failed to read `{display_path}`: {e}"));
            }
        };
        bytes_consumed_from_file += n as u64;
        current_line += 1;

        if current_line < start_line {
            continue;
        }

        if collected_lines >= max_lines {
            has_more_lines = true;
            break;
        }

        let line_text = String::from_utf8_lossy(&raw_buf);
        let clean_line = line_text.trim_end_matches(['\r', '\n']);
        let formatted = format!("{current_line}: {clean_line}\n");

        if output.len() + formatted.len() > MAX_READ_BYTES {
            if collected_lines == 0 {
                // Even the first requested line exceeds 64 KiB: truncate cleanly on UTF-8 boundary.
                let prefix = format!("{current_line}: ");
                let budget = MAX_READ_BYTES.saturating_sub(prefix.len() + 32);
                let mut end = budget.min(clean_line.len());
                while end > 0 && !clean_line.is_char_boundary(end) {
                    end -= 1;
                }
                output.push_str(&prefix);
                output.push_str(&clean_line[..end]);
                output.push_str(" ... [line truncated]\n");
                collected_lines = 1;
            }
            truncated_by_bytes = true;
            has_more_lines = true;
            break;
        }

        output.push_str(&formatted);
        collected_lines += 1;
    }

    if current_line == 0 {
        return PrimitiveResult::ok(format!("[{display_path} | empty file (0 lines)]"));
    }

    if collected_lines == 0 && start_line > current_line {
        return PrimitiveResult::ok(format!(
            "[{display_path} | offset {start_line} is past EOF (file has {current_line} lines)]"
        ));
    }

    let end_line = start_line + collected_lines.saturating_sub(1);

    // Count remaining lines if there are more lines and the file is reasonably sized.
    let footer = if has_more_lines {
        let next_offset = end_line + 1;
        if file_size <= MAX_LINE_COUNT_SCAN_BYTES {
            // Count remaining lines (we already read one extra line if we broke on collected_lines >= max_lines).
            let mut remaining = if !truncated_by_bytes { 1usize } else { 0usize };
            loop {
                raw_buf.clear();
                match reader.read_until(b'\n', &mut raw_buf) {
                    Ok(0) => break,
                    Ok(_) => remaining += 1,
                    Err(_) => break,
                }
            }
            let total_lines = end_line + remaining;
            let reason = if truncated_by_bytes {
                "64 KiB limit reached"
            } else {
                "line limit reached"
            };
            format!(
                "\n[... {remaining} more lines remaining (showing lines {start_line}..={end_line} of {total_lines}; {reason}). Call `read` with offset={next_offset} to continue. ...]"
            )
        } else {
            let remaining_bytes = file_size.saturating_sub(bytes_consumed_from_file);
            format!(
                "\n[... ~{remaining_bytes} bytes remaining (showing lines {start_line}..={end_line}; file size {file_size} bytes). Call `read` with offset={next_offset} to continue. ...]"
            )
        }
    } else {
        String::new()
    };

    let header = format!("[{display_path} | lines {start_line}..={end_line}]\n");
    PrimitiveResult::ok(format!("{header}{output}{footer}"))
}

/// Executes `write(path, content)` atomically via `xcpc_storage::write_atomic`.
pub fn exec_write(sandbox: &SandboxConfig, raw_path: &str, content: &str) -> PrimitiveResult {
    let resolved = match sandbox.resolve_write(raw_path) {
        Ok(r) => r,
        Err(e) => return PrimitiveResult::error(e.to_string()),
    };

    if let Some(parent) = resolved.abs_path.parent() {
        if let Err(e) = fs::create_dir_all(parent) {
            return PrimitiveResult::error(format!(
                "failed to create parent directory for `{raw_path}`: {e}"
            ));
        }
        if let Err(e) = verify_parent_dir_safe(&resolved) {
            return PrimitiveResult::error(e.to_string());
        }
    }

    if let Err(e) = write_atomic(&resolved.abs_path, content.as_bytes()) {
        return PrimitiveResult::error(format!("failed to write `{raw_path}`: {e}"));
    }

    let line_count = content.lines().count();
    PrimitiveResult::ok(format!(
        "Wrote {} bytes ({} lines) to `{}`.",
        content.len(),
        line_count,
        raw_path
    ))
}

/// Executes `edit(path, old_text, new_text)` requiring a unique exact match and atomic write.
pub fn exec_edit(
    sandbox: &SandboxConfig,
    raw_path: &str,
    old_text: &str,
    new_text: &str,
) -> PrimitiveResult {
    if old_text.is_empty() {
        return PrimitiveResult::error("`old_text` must not be empty");
    }

    let resolved = match sandbox.resolve_write(raw_path) {
        Ok(r) => r,
        Err(e) => return PrimitiveResult::error(e.to_string()),
    };

    let existing = match fs::read_to_string(&resolved.abs_path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return PrimitiveResult::error(format!("file not found: `{raw_path}`"));
        }
        Err(e) => {
            return PrimitiveResult::error(format!("failed to read `{raw_path}`: {e}"));
        }
    };

    let matches: Vec<(usize, &str)> = existing.match_indices(old_text).collect();
    match matches.len() {
        0 => {
            return PrimitiveResult::error(format!(
                "`old_text` not found in `{raw_path}` (0 matches)"
            ));
        }
        1 => {}
        n => {
            return PrimitiveResult::error(format!(
                "`old_text` matched {n} times in `{raw_path}`; provide more surrounding context so it matches uniquely"
            ));
        }
    }

    let (idx, _) = matches[0];
    let mut updated = String::with_capacity(existing.len() - old_text.len() + new_text.len());
    updated.push_str(&existing[..idx]);
    updated.push_str(new_text);
    updated.push_str(&existing[idx + old_text.len()..]);

    if let Err(e) = write_atomic(&resolved.abs_path, updated.as_bytes()) {
        return PrimitiveResult::error(format!("failed to write `{raw_path}`: {e}"));
    }

    PrimitiveResult::ok(format!(
        "Edited `{raw_path}` (replaced 1 occurrence, {} -> {} bytes).",
        existing.len(),
        updated.len()
    ))
}

/// Executes `list(path, glob, query, max_results)`.
pub fn exec_list(
    sandbox: &SandboxConfig,
    raw_path: Option<&str>,
    glob: Option<&str>,
    query: Option<&str>,
    max_results: Option<usize>,
) -> PrimitiveResult {
    let base_arg = raw_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(".");
    let resolved = match sandbox.resolve_read(base_arg) {
        Ok(r) => r,
        Err(e) => return PrimitiveResult::error(e.to_string()),
    };

    if !resolved.abs_path.exists() {
        return PrimitiveResult::error(format!("path not found: `{base_arg}`"));
    }

    let limit = max_results
        .unwrap_or(DEFAULT_LIST_MAX_RESULTS)
        .clamp(1, HARD_LIST_MAX_RESULTS);
    let glob_pat = glob.map(str::trim).filter(|s| !s.is_empty());
    let query_str = query.map(str::trim).filter(|s| !s.is_empty());

    // Mode 1: Direct directory listing (neither glob nor query).
    if glob_pat.is_none() && query_str.is_none() {
        if resolved.abs_path.is_file() {
            let size = fs::metadata(&resolved.abs_path)
                .map(|m| m.len())
                .unwrap_or(0);
            return PrimitiveResult::ok(format!("{} ({size} bytes)", resolved.rel_path));
        }
        let entries = match fs::read_dir(&resolved.abs_path) {
            Ok(rd) => rd,
            Err(e) => return PrimitiveResult::error(format!("failed to list `{base_arg}`: {e}")),
        };
        let mut items = Vec::<String>::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if SKIPPED_DIRS.contains(&name.as_str()) {
                continue;
            }
            let path = entry.path();
            // Skip symlinks pointing outside root.
            if !path_stays_in_root(&path, &resolved.root) {
                continue;
            }
            let is_dir = path.is_dir();
            items.push(if is_dir { format!("{name}/") } else { name });
        }
        items.sort();
        let total = items.len();
        let truncated = total > limit;
        items.truncate(limit);
        if items.is_empty() {
            return PrimitiveResult::ok(format!("[{base_arg} | empty directory]"));
        }
        let mut out = items.join("\n");
        if truncated {
            out.push_str(&format!("\n[... showing {limit} of {total} entries ...]"));
        }
        return PrimitiveResult::ok(out);
    }

    // Collect candidate files recursively under `resolved.abs_path`.
    let mut files = Vec::<(String, std::path::PathBuf)>::new();
    collect_files_recursive(&resolved.root, &resolved.abs_path, &mut files);
    files.sort_by(|a, b| a.0.cmp(&b.0));

    // Mode 2: Glob path search only.
    if let Some(pat) = glob_pat
        && query_str.is_none()
    {
        let mut matched = Vec::<String>::new();
        let mut total_matched = 0usize;
        for (rel, _) in &files {
            if glob_matches(pat, rel) {
                total_matched += 1;
                if matched.len() < limit {
                    matched.push(rel.clone());
                }
            }
        }
        if matched.is_empty() {
            return PrimitiveResult::ok(format!(
                "No files matched glob `{pat}` under `{base_arg}`."
            ));
        }
        let mut out = matched.join("\n");
        if total_matched > limit {
            out.push_str(&format!(
                "\n[... showing {limit} of {total_matched} matching files ...]"
            ));
        }
        return PrimitiveResult::ok(out);
    }

    // Mode 3: Keyword line search (optionally filtered by glob).
    let needle = query_str.unwrap().to_ascii_lowercase();
    let mut hits = Vec::<String>::new();
    let mut truncated = false;

    for (rel, abs) in &files {
        if let Some(pat) = glob_pat
            && !glob_matches(pat, rel)
        {
            continue;
        }
        let Ok(meta) = fs::metadata(abs) else {
            continue;
        };
        if meta.len() > MAX_GREP_FILE_BYTES {
            continue;
        }
        let Ok(mut file) = File::open(abs) else {
            continue;
        };
        // Skip binary files.
        let mut probe = [0u8; 4096];
        let probe_n = match file.read(&mut probe) {
            Ok(n) => n,
            Err(_) => continue,
        };
        if probe[..probe_n].contains(&0) {
            continue;
        }
        let Ok(file) = File::open(abs) else {
            continue;
        };
        let mut reader = BufReader::new(file);
        let mut raw_line = Vec::<u8>::new();
        let mut line_no = 0usize;

        loop {
            raw_line.clear();
            match reader.read_until(b'\n', &mut raw_line) {
                Ok(0) => break,
                Ok(_) => {}
                Err(_) => break,
            }
            line_no += 1;
            if raw_line.len() > MAX_GREP_LINE_BYTES {
                // Skip huge single lines (minified files / huge test data lines).
                continue;
            }
            let text = String::from_utf8_lossy(&raw_line);
            let clean = text.trim_end_matches(['\r', '\n']);
            if clean.to_ascii_lowercase().contains(&needle) {
                if hits.len() >= limit {
                    truncated = true;
                    break;
                }
                let snippet = if clean.chars().count() > 200 {
                    let s: String = clean.chars().take(199).collect();
                    format!("{s}…")
                } else {
                    clean.to_owned()
                };
                hits.push(format!("{rel}:{line_no}: {snippet}"));
            }
        }
        if truncated {
            break;
        }
    }

    if hits.is_empty() {
        return PrimitiveResult::ok(format!(
            "No matches for `{}` under `{base_arg}`.",
            query_str.unwrap()
        ));
    }

    let mut out = hits.join("\n");
    if truncated {
        out.push_str(&format!("\n[... truncated at {limit} matches ...]"));
    }
    PrimitiveResult::ok(out)
}

fn path_stays_in_root(path: &Path, root: &Path) -> bool {
    match canonicalize_clean(path) {
        Ok(real) => real.starts_with(root),
        Err(_) => false,
    }
}

fn collect_files_recursive(
    root: &Path,
    current: &Path,
    out: &mut Vec<(String, std::path::PathBuf)>,
) {
    if current.is_file() {
        if path_stays_in_root(current, root)
            && let Ok(rel) = current.strip_prefix(root)
        {
            out.push((
                rel.to_string_lossy().replace('\\', "/"),
                current.to_path_buf(),
            ));
        }
        return;
    }

    let Ok(rd) = fs::read_dir(current) else {
        return;
    };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if SKIPPED_DIRS.contains(&name.as_str()) {
            continue;
        }
        let path = entry.path();
        if !path_stays_in_root(&path, root) {
            continue;
        }
        if path.is_dir() {
            collect_files_recursive(root, &path, out);
        } else if path.is_file()
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push((rel.to_string_lossy().replace('\\', "/"), path));
        }
    }
}

/// Glob matcher supporting `*`, `?`, and `**`.
/// If `pattern` has no `/`, it matches against either the full path or the basename.
pub fn glob_matches(pattern: &str, path: &str) -> bool {
    let pat = pattern.replace('\\', "/");
    let target = path.replace('\\', "/");
    if !pat.contains('/') {
        let basename = target.rsplit('/').next().unwrap_or(&target);
        return wildcard_match(&pat, basename) || wildcard_match(&pat, &target);
    }
    glob_segments_match(
        &pat.split('/').collect::<Vec<_>>(),
        &target.split('/').collect::<Vec<_>>(),
    )
}

fn glob_segments_match(pat: &[&str], path: &[&str]) -> bool {
    match (pat.first(), path.first()) {
        (None, None) => true,
        (Some(&"**"), _) => {
            // `**` matches zero or more path segments.
            glob_segments_match(&pat[1..], path)
                || (!path.is_empty() && glob_segments_match(pat, &path[1..]))
        }
        (Some(_), None) | (None, Some(_)) => false,
        (Some(&p), Some(&s)) => wildcard_match(p, s) && glob_segments_match(&pat[1..], &path[1..]),
    }
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None::<usize>, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

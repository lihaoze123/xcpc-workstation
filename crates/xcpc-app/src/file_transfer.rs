//! Pure-Rust file transfer, validation, MIME sniffing, base64 codec, and atomic write
//! helpers shared by desktop dialogs and core workflows.

use std::path::{Path, PathBuf};

use base64::Engine as _;

use crate::state::State;
use crate::types::{JsonReportResultJs, PluginPickedFileJs};

/// Maximum image attachment size for multimodal AI composer uploads (5 MiB).
pub const MAX_IMAGE_ATTACH_BYTES: u64 = 5 * 1024 * 1024;
/// Maximum decoded binary payload size for plugin `files.saveBinary` (50 MiB).
pub const MAX_PLUGIN_BINARY_SAVE_BYTES: usize = 50 * 1024 * 1024;
/// Maximum single file size for plugin `sdk.pickFile` (16 MiB).
pub const MAX_PLUGIN_PICK_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// Default per-file limit for plugin `files.pickFiles` (10 MiB).
pub const DEFAULT_PLUGIN_PICK_FILES_SINGLE_LIMIT: u64 = 10 * 1024 * 1024;
/// Maximum aggregate size for plugin `files.pickFiles` (30 MiB).
pub const MAX_PLUGIN_PICK_FILES_TOTAL_BYTES: u64 = 30 * 1024 * 1024;
/// Maximum OPML/XML file size for Info Hub feed import (2 MiB).
pub const MAX_OPML_IMPORT_BYTES: u64 = 2 * 1024 * 1024;

/// Infers the image MIME type from a file extension (`jpg`/`jpeg`, `webp`, defaulting to `png`).
pub fn sniff_image_mime(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "image/png",
    }
}

/// Reads an image file (capped at 5 MiB), sniffs its MIME type, base64-encodes it, and
/// returns the JSON payload expected by the AI composer attachment flow.
pub fn read_image_attachment(path: &Path) -> JsonReportResultJs {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) => return JsonReportResultJs::err("io", format!("读取图片失败：{e}")),
    };
    if meta.len() > MAX_IMAGE_ATTACH_BYTES {
        return JsonReportResultJs::err("too_large", "图片超过 5 MiB 上限");
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return JsonReportResultJs::err("io", format!("读取图片失败：{e}")),
    };
    let mime = sniff_image_mime(path);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image.png")
        .to_owned();
    let data_base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    JsonReportResultJs::ok(
        Some(
            serde_json::json!({
                "cancelled": false,
                "name": name,
                "mimeType": mime,
                "dataBase64": data_base64,
            })
            .to_string(),
        ),
        None,
    )
}

/// Decodes a standard base64 payload for `plugin_save_binary_dialog` and enforces the 50 MiB cap.
pub fn decode_plugin_binary_base64(base64_data: &str) -> Result<Vec<u8>, String> {
    let trimmed = base64_data.trim();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|err| format!("invalid base64 payload: {err}"))?;
    if bytes.len() > MAX_PLUGIN_BINARY_SAVE_BYTES {
        return Err(format!(
            "binary payload exceeds 50 MiB limit ({} bytes)",
            bytes.len()
        ));
    }
    Ok(bytes)
}

/// Decodes a standard base64 PNG payload for `plugin_save_png_dialog`.
pub fn decode_png_base64(png_base64: &str) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD
        .decode(png_base64.trim())
        .map_err(|err| format!("invalid PNG base64: {err}"))
}

/// Atomically writes `bytes` to `path`, creating parent directories when needed.
pub fn write_atomic_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    xcpc_storage::write_atomic_ensuring_parent(path, bytes).map_err(|e| e.to_string())
}

/// Reads a single plugin-picked file (up to 16 MiB), returning `(name, optional_utf8, base64)`.
pub fn read_plugin_picked_file(path: &Path) -> Result<(String, Option<String>, String), String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned());
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_PLUGIN_PICK_FILE_BYTES {
        return Err(format!("file exceeds 16 MiB limit ({} bytes)", meta.len()));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes.clone()).ok();
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok((name, text, b64))
}

/// Reads one or more plugin-picked files with per-file and 30 MiB total size caps.
pub fn read_plugin_picked_files(
    paths: &[PathBuf],
    max_bytes: Option<u32>,
) -> Result<Vec<PluginPickedFileJs>, String> {
    let single_limit = max_bytes
        .map(u64::from)
        .filter(|&v| v > 0)
        .unwrap_or(DEFAULT_PLUGIN_PICK_FILES_SINGLE_LIMIT)
        .min(MAX_PLUGIN_PICK_FILES_TOTAL_BYTES);

    let mut total: u64 = 0;
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_owned());
        let meta = std::fs::metadata(path).map_err(|e| format!("{name}: {e}"))?;
        if meta.len() > single_limit {
            return Err(format!(
                "file '{name}' exceeds single-file limit ({} > {single_limit} bytes)",
                meta.len()
            ));
        }
        total = total.saturating_add(meta.len());
        if total > MAX_PLUGIN_PICK_FILES_TOTAL_BYTES {
            return Err(format!(
                "selected files exceed 30 MiB total limit ({total} bytes)"
            ));
        }
        let bytes = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
        let text = String::from_utf8(bytes.clone()).ok();
        let content_base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        out.push(PluginPickedFileJs {
            name,
            text,
            content_base64,
        });
    }
    Ok(out)
}

/// Reads an OPML/XML file up to 2 MiB as UTF-8, returning `(error_code, message)` on failure.
pub fn read_opml_file(path: &Path) -> Result<String, (&'static str, String)> {
    let meta = std::fs::metadata(path).map_err(|e| ("io", e.to_string()))?;
    if meta.len() > MAX_OPML_IMPORT_BYTES {
        return Err((
            "payload_too_large",
            "OPML file exceeds 2 MiB limit".to_owned(),
        ));
    }
    std::fs::read_to_string(path).map_err(|e| ("io", e.to_string()))
}

/// Reads an OPML/XML file (capped at 2 MiB) and imports its feeds into `state`.
pub fn import_opml_from_path(state: &State, path: &Path) -> JsonReportResultJs {
    match read_opml_file(path) {
        Ok(content) => state.info_import_opml(&content),
        Err((code, msg)) => JsonReportResultJs {
            ok: false,
            report_json: None,
            markdown: None,
            error: Some(msg),
            code: Some(code.to_owned()),
        },
    }
}

/// Strips any Windows `\\?\` verbatim prefix from `path`.
pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    xcpc_storage::strip_verbatim_prefix(path)
}

/// Best-effort UTF-8 read of a small system/proc file, returning trimmed contents when readable.
pub fn read_optional_trimmed_file(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniff_image_mime_maps_extensions_case_insensitively() {
        assert_eq!(sniff_image_mime(Path::new("a.png")), "image/png");
        assert_eq!(sniff_image_mime(Path::new("a.PNG")), "image/png");
        assert_eq!(sniff_image_mime(Path::new("a.jpg")), "image/jpeg");
        assert_eq!(sniff_image_mime(Path::new("a.JPEG")), "image/jpeg");
        assert_eq!(sniff_image_mime(Path::new("a.webp")), "image/webp");
        assert_eq!(sniff_image_mime(Path::new("a.WEBP")), "image/webp");
        assert_eq!(sniff_image_mime(Path::new("no_ext")), "image/png");
        assert_eq!(sniff_image_mime(Path::new("other.gif")), "image/png");
    }

    #[test]
    fn read_image_attachment_encodes_valid_image_and_rejects_oversized() {
        let dir = tempfile::tempdir().unwrap();
        let small = dir.path().join("sample.jpg");
        std::fs::write(&small, b"\xff\xd8\xff\xe0test").unwrap();

        let res = read_image_attachment(&small);
        assert!(res.ok, "{:?}", res.error);
        let val: serde_json::Value =
            serde_json::from_str(res.report_json.as_deref().unwrap()).unwrap();
        assert_eq!(val["cancelled"], false);
        assert_eq!(val["name"], "sample.jpg");
        assert_eq!(val["mimeType"], "image/jpeg");
        assert_eq!(
            val["dataBase64"],
            base64::engine::general_purpose::STANDARD.encode(b"\xff\xd8\xff\xe0test")
        );

        let large = dir.path().join("huge.png");
        let file = std::fs::File::create(&large).unwrap();
        file.set_len(MAX_IMAGE_ATTACH_BYTES + 1).unwrap();
        let err = read_image_attachment(&large);
        assert!(!err.ok);
        assert_eq!(err.code.as_deref(), Some("too_large"));
    }

    #[test]
    fn base64_decoders_validate_format_and_size_caps() {
        let encoded = base64::engine::general_purpose::STANDARD.encode(b"hello world");
        let padded = format!("  {encoded}\n");
        assert_eq!(
            decode_plugin_binary_base64(&padded).unwrap(),
            b"hello world"
        );
        assert_eq!(decode_png_base64(&padded).unwrap(), b"hello world");

        let bad_bin = decode_plugin_binary_base64("!!!not-base64!!!").unwrap_err();
        assert!(bad_bin.contains("invalid base64 payload"));

        let bad_png = decode_png_base64("!!!not-base64!!!").unwrap_err();
        assert!(bad_png.contains("invalid PNG base64"));

        let too_big_raw = vec![0u8; MAX_PLUGIN_BINARY_SAVE_BYTES + 1];
        let too_big_b64 = base64::engine::general_purpose::STANDARD.encode(&too_big_raw);
        let cap_err = decode_plugin_binary_base64(&too_big_b64).unwrap_err();
        assert!(cap_err.contains("exceeds 50 MiB limit"));
    }

    #[test]
    fn read_plugin_picked_file_handles_text_binary_and_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let txt_path = dir.path().join("notes.txt");
        std::fs::write(&txt_path, "hello utf-8").unwrap();
        let (name, text, b64) = read_plugin_picked_file(&txt_path).unwrap();
        assert_eq!(name, "notes.txt");
        assert_eq!(text.as_deref(), Some("hello utf-8"));
        assert_eq!(
            b64,
            base64::engine::general_purpose::STANDARD.encode(b"hello utf-8")
        );

        let bin_path = dir.path().join("raw.bin");
        std::fs::write(&bin_path, [0xff, 0xfe, 0x00, 0x01]).unwrap();
        let (bname, btext, bb64) = read_plugin_picked_file(&bin_path).unwrap();
        assert_eq!(bname, "raw.bin");
        assert!(btext.is_none());
        assert_eq!(
            bb64,
            base64::engine::general_purpose::STANDARD.encode([0xff, 0xfe, 0x00, 0x01])
        );

        let big_path = dir.path().join("big.bin");
        let f = std::fs::File::create(&big_path).unwrap();
        f.set_len(MAX_PLUGIN_PICK_FILE_BYTES + 1).unwrap();
        let err = read_plugin_picked_file(&big_path).unwrap_err();
        assert!(err.contains("exceeds 16 MiB limit"));
    }

    #[test]
    fn read_plugin_picked_files_enforces_single_and_total_limits() {
        let dir = tempfile::tempdir().unwrap();
        let p1 = dir.path().join("a.txt");
        let p2 = dir.path().join("b.txt");
        std::fs::write(&p1, "alpha").unwrap();
        std::fs::write(&p2, "beta").unwrap();

        let ok = read_plugin_picked_files(&[p1.clone(), p2.clone()], Some(1024)).unwrap();
        assert_eq!(ok.len(), 2);
        assert_eq!(ok[0].name, "a.txt");
        assert_eq!(ok[0].text.as_deref(), Some("alpha"));
        assert_eq!(ok[1].name, "b.txt");

        let single_err = read_plugin_picked_files(std::slice::from_ref(&p1), Some(3)).unwrap_err();
        assert!(single_err.contains("exceeds single-file limit"));

        // Total limit (> 30 MiB across 4 sparse 9 MiB files)
        let mut sparse_paths = Vec::new();
        for i in 0..4 {
            let sp = dir.path().join(format!("chunk_{i}.bin"));
            let f = std::fs::File::create(&sp).unwrap();
            f.set_len(9 * 1024 * 1024).unwrap();
            sparse_paths.push(sp);
        }
        let total_err = read_plugin_picked_files(&sparse_paths, None).unwrap_err();
        assert!(total_err.contains("exceed 30 MiB total limit"));
    }

    #[test]
    fn read_opml_file_enforces_size_limit_and_reads_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let valid = dir.path().join("feeds.opml");
        std::fs::write(&valid, "<opml version=\"2.0\"/>").unwrap();
        assert_eq!(read_opml_file(&valid).unwrap(), "<opml version=\"2.0\"/>");

        let huge = dir.path().join("huge.opml");
        let f = std::fs::File::create(&huge).unwrap();
        f.set_len(MAX_OPML_IMPORT_BYTES + 1).unwrap();
        let (code, msg) = read_opml_file(&huge).unwrap_err();
        assert_eq!(code, "payload_too_large");
        assert!(msg.contains("2 MiB"));

        let missing = dir.path().join("missing.opml");
        let (mcode, _) = read_opml_file(&missing).unwrap_err();
        assert_eq!(mcode, "io");
    }

    #[test]
    fn write_atomic_file_creates_parents_and_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nested").join("dir").join("report.md");
        write_atomic_file(&target, b"# First").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "# First");

        write_atomic_file(&target, b"# Updated").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "# Updated");
    }
}

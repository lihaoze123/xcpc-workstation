//! Optional per-user CLI for external MCP clients. No shell or PATH mutations.
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::NamedTempFile;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/lihaoze123/xcpc-workstation/releases/download";
const BINARY: &str = if cfg!(windows) { "xcpc.exe" } else { "xcpc" };
const MAX_ARCHIVE: u64 = 128 << 20;
const MAX_BINARY: u64 = 256 << 20;

#[derive(Default)]
pub struct CliStatus {
    pub path: String,
    pub needs_update: bool,
    pub snippet: String,
}

fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    meta.is_file() && meta.len() > 0
}

fn managed_dir(data: &Path) -> Result<PathBuf> {
    ensure!(data.is_absolute(), "Invalid application data directory");
    let dir = data.join("cli");
    if let Ok(meta) = dir.symlink_metadata() {
        ensure!(meta.is_dir() && !meta.is_symlink(), "Invalid CLI directory");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                meta.file_attributes()
                    & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                    == 0,
                "Invalid CLI directory"
            );
        }
    }
    Ok(dir)
}

pub fn detect(data: Option<&Path>) -> CliStatus {
    let paths = env::var_os("PATH").unwrap_or_default();
    find(data, env::split_paths(&paths))
}

fn find(data: Option<&Path>, paths: impl Iterator<Item = PathBuf>) -> CliStatus {
    if let Some(dir) = data.and_then(|d| managed_dir(d).ok()) {
        let binary = dir.join(BINARY);
        if !binary.is_symlink() && executable(&binary) {
            return CliStatus {
                path: binary.display().to_string(),
                needs_update: fs::read_to_string(dir.join("version")).as_deref().ok()
                    != Some(VERSION),
                ..Default::default()
            };
        }
    }
    // Never probe an executable by running it or search relative to the workspace.
    let path = paths
        .filter(|p| p.is_absolute())
        .map(|p| p.join(BINARY))
        .find(|p| executable(p))
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    CliStatus {
        path,
        ..Default::default()
    }
}

fn asset() -> Result<String> {
    let suffix = match (env::consts::OS, env::consts::ARCH) {
        ("linux", "x86_64") => "linux-x86_64.tar.gz",
        ("macos", "aarch64") => "macos-aarch64.tar.gz",
        ("windows", "x86_64") => "windows-x86_64.zip",
        _ => anyhow::bail!("Unsupported CLI platform"),
    };
    Ok(format!("xcpc-cli-{VERSION}-{suffix}"))
}

fn download(name: &str, limit: u64, out: &mut impl Write) -> Result<()> {
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(180)))
        .user_agent(concat!("XCPC-Workstation/", env!("CARGO_PKG_VERSION")))
        .build();
    let response = ureq::Agent::new_with_config(config)
        .get(&format!("{RELEASES}/v{VERSION}/{name}"))
        .call()?;
    let size = io::copy(&mut response.into_body().into_reader().take(limit + 1), out)?;
    ensure!(size > 0 && size <= limit, "Invalid download size");
    Ok(())
}

fn verify(mut archive: impl Read, sums: &str, name: &str) -> Result<()> {
    let mut hash = Sha256::new();
    io::copy(&mut archive, &mut hash)?;
    let expected = format!("{:x}  {name}", hash.finalize());
    ensure!(
        sums.lines().any(|line| line == expected),
        "CLI checksum mismatch"
    );
    Ok(())
}

fn copy_binary(input: impl Read, out: &mut impl Write) -> Result<()> {
    let size = io::copy(&mut input.take(MAX_BINARY + 1), out)?;
    ensure!(size > 0 && size <= MAX_BINARY, "Invalid CLI size");
    Ok(())
}

fn extract(archive: impl Read + Seek, zip: bool, out: &mut impl Write) -> Result<()> {
    // Read precisely one regular file. Never unpack paths supplied by the archive.
    if zip {
        let mut files = zip::ZipArchive::new(archive)?;
        ensure!(files.len() == 1, "Unexpected CLI archive");
        let entry = files.by_index(0)?;
        ensure!(
            entry.name() == "xcpc.exe" && entry.is_file() && !entry.is_symlink(),
            "Invalid CLI entry"
        );
        copy_binary(entry, out)?;
    } else {
        let mut files = tar::Archive::new(flate2::read::GzDecoder::new(archive));
        let mut entries = files.entries()?;
        let entry = entries.next().context("Empty CLI archive")??;
        ensure!(
            entry.path_bytes().as_ref() == b"xcpc" && entry.header().entry_type().is_file(),
            "Invalid CLI entry"
        );
        copy_binary(entry, out)?;
        ensure!(entries.next().is_none(), "Unexpected CLI archive");
    }
    Ok(())
}

pub fn install(data: Option<&Path>) -> Result<()> {
    let name = asset()?;
    let dir = managed_dir(data.context("Missing application data directory")?)?;
    fs::create_dir_all(&dir)?;
    let mut sums = Vec::new();
    download("SHA256SUMS.txt", 1 << 20, &mut sums)?;
    let mut archive = tempfile::tempfile_in(&dir)?;
    download(&name, MAX_ARCHIVE, &mut archive)?;
    archive.rewind()?;
    verify(&mut archive, std::str::from_utf8(&sums)?, &name)?;
    archive.rewind()?;
    publish(&dir, archive, name.ends_with(".zip"))
}

fn publish(dir: &Path, archive: impl Read + Seek, zip: bool) -> Result<()> {
    let mut binary = NamedTempFile::new_in(dir)?;
    extract(archive, zip, &mut binary)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        binary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    let mut version = NamedTempFile::new_in(dir)?;
    version.write_all(VERSION.as_bytes())?;
    binary.as_file().sync_all()?;
    binary.persist(dir.join(BINARY))?;
    // Publish version last. An interrupted update remains retryable.
    version.persist(dir.join("version"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn zip(name: &str) -> Cursor<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"example").unwrap();
        let mut result = writer.finish().unwrap();
        result.set_position(0);
        result
    }

    #[test]
    fn checksum_must_match_both_asset_and_bytes() {
        let bytes = b"archive";
        let sums = format!("{:x}  xcpc.zip\n", Sha256::digest(bytes));
        assert!(verify(&bytes[..], &sums, "xcpc.zip").is_ok());
        assert!(verify(&bytes[..], &sums, "other.zip").is_err());
        assert!(verify(&b"corrupt"[..], &sums, "xcpc.zip").is_err());
    }

    #[test]
    fn rejects_paths_and_keeps_previous_install() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("cli");
        fs::create_dir(&dir).unwrap();
        publish(&dir, zip("xcpc.exe"), true).unwrap();
        fs::write(dir.join("version"), "older").unwrap();
        assert!(publish(&dir, zip("../xcpc.exe"), true).is_err());
        assert!(!temp.path().join("xcpc.exe").exists());
        assert_eq!(fs::read(dir.join(BINARY)).unwrap(), b"example");
        let status = find(Some(temp.path()), std::iter::empty());
        assert!(status.needs_update);
        publish(&dir, zip("xcpc.exe"), true).unwrap();
        let updated = find(Some(temp.path()), std::iter::empty());
        assert!(!updated.needs_update);
        assert_eq!(updated.path, status.path);
    }

    #[test]
    fn path_fallback_and_managed_precedence() {
        let temp = tempfile::tempdir().unwrap();
        let paths = || [PathBuf::from("."), temp.path().to_owned()].into_iter();
        assert!(find(None, paths()).path.is_empty());
        publish(temp.path(), zip("xcpc.exe"), true).unwrap();
        let external = find(None, paths());
        assert_eq!(Path::new(&external.path), temp.path().join(BINARY));
        assert!(!external.needs_update);
        let dir = temp.path().join("cli");
        fs::create_dir(&dir).unwrap();
        publish(&dir, zip("xcpc.exe"), true).unwrap();
        let managed = find(Some(temp.path()), paths());
        assert_eq!(Path::new(&managed.path), dir.join(BINARY));
    }

    #[test]
    fn extracts_tar_without_trusting_archive_permissions() {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(3);
        header.set_mode(0o600);
        tar.append_data(&mut header, "xcpc", &b"cli"[..]).unwrap();
        let bytes = tar.into_inner().unwrap().finish().unwrap();
        let temp = tempfile::tempdir().unwrap();
        publish(temp.path(), Cursor::new(bytes), false).unwrap();
        let path = temp.path().join(BINARY);
        assert!(executable(&path));
        assert_eq!(fs::read(path).unwrap(), b"cli");
    }
}

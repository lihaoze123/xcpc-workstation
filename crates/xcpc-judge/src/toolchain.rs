//! Native C++ toolchain detection, thin `Language` abstraction, and cached compilation.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::assets::ResolvedTestlib;
use crate::cache::{CompiledDepEntry, CompiledDepsManifest, JudgeCache};
use crate::error::{JudgeError, Result, io_err};
use crate::package::file_sha256_hex_cached;

/// Compiler family detected on the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CompilerKind {
    Gpp,
    Clangpp,
    Other,
}

/// One detected compiler binary on the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedCompiler {
    pub name: String,
    pub path: String,
    pub version: String,
    #[serde(default)]
    pub target: String,
    pub kind: CompilerKind,
}

/// Structured toolchain detection result for GUI Settings -> Toolchain and CLI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolchainStatus {
    /// All compilers discovered on `PATH` (plus any explicit override).
    pub compilers: Vec<DetectedCompiler>,
    /// The compiler that will be used for builds, or `None` if none found.
    pub active: Option<DetectedCompiler>,
    /// Explicit override path passed by caller (e.g. from GUI Settings).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_path: Option<String>,
    /// Value of `XCPC_CXX` environment variable if set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_override: Option<String>,
    /// Platform-specific installation instructions when no compiler is available.
    pub install_guide: String,
    /// Copyable install commands for this system only (the distro's package manager,
    /// plus Nix when it is installed).
    #[serde(default)]
    pub install_commands: Vec<InstallCommand>,
}

/// One copyable way to install a C++ compiler on this system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallCommand {
    /// Where it applies: 「Arch Linux」「Nix」「macOS」.
    pub label: String,
    pub command: String,
}

/// Supported C++ language standards, selected by file suffix (default C++20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CppStd {
    Cpp17,
    Cpp20,
    Cpp23,
}

impl CppStd {
    pub fn flag(self) -> &'static str {
        match self {
            CppStd::Cpp17 => "-std=c++17",
            CppStd::Cpp20 => "-std=c++20",
            CppStd::Cpp23 => "-std=c++23",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            CppStd::Cpp17 => "c++17",
            CppStd::Cpp20 => "c++20",
            CppStd::Cpp23 => "c++23",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "c++17" | "cpp17" | "17" => Some(Self::Cpp17),
            "c++20" | "cpp20" | "20" => Some(Self::Cpp20),
            "c++23" | "cpp23" | "23" => Some(Self::Cpp23),
            _ => None,
        }
    }
}

/// Shell metacharacters rejected in custom compiler flag tokens.
const DISALLOWED_FLAG_CHARS: &[char] = &[
    ';', '|', '&', '`', '$', '(', ')', '<', '>', '\n', '\r', '\0', '*', '?', '{', '}', '~', '!',
    '\'', '"', '\\',
];

fn validate_single_flag_token(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(JudgeError::InvalidConfig(
            "compile flag token cannot be empty".to_owned(),
        ));
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err(JudgeError::InvalidConfig(format!(
            "compile flag token must not contain whitespace: {trimmed}"
        )));
    }
    if let Some(ch) = trimmed.chars().find(|c| DISALLOWED_FLAG_CHARS.contains(c)) {
        return Err(JudgeError::InvalidConfig(format!(
            "compile flag contains disallowed character '{ch}': {trimmed}"
        )));
    }
    Ok(trimmed.to_owned())
}

/// Tokenizes a whitespace-separated custom compile flag string and validates every token.
///
/// Rejects shell metacharacters and control characters. An empty or whitespace-only string
/// returns an empty `Vec`.
pub fn parse_extra_flags(raw: &str) -> Result<Vec<String>> {
    if raw.contains(['\n', '\r', '\0']) {
        return Err(JudgeError::InvalidConfig(
            "compile flags must not contain newlines or null bytes".to_owned(),
        ));
    }
    let mut out = Vec::new();
    for token in raw.split_whitespace() {
        out.push(validate_single_flag_token(token)?);
    }
    Ok(out)
}

/// Validates and trims a list of custom compile flag tokens.
///
/// Rejects empty tokens, tokens containing internal whitespace, and shell metacharacters.
pub fn validate_extra_flags(flags: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::with_capacity(flags.len());
    for token in flags {
        out.push(validate_single_flag_token(token)?);
    }
    Ok(out)
}

/// Thin language abstraction layer (Phase 3A focuses on C++).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SourceLanguage {
    Cpp { std: CppStd },
}

impl SourceLanguage {
    /// Infers the source language and standard from a file path.
    ///
    /// Suffixes:
    /// - `.17.cpp` / `.17.cc` -> C++17
    /// - `.20.cpp` / `.20.cc` -> C++20
    /// - `.23.cpp` / `.23.cc` -> C++23
    /// - `.cpp` / `.cc` / `.cxx` -> C++20 (default)
    pub fn from_path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        let lower = name.to_ascii_lowercase();
        let is_cpp = lower.ends_with(".cpp") || lower.ends_with(".cc") || lower.ends_with(".cxx");
        if !is_cpp {
            return None;
        }
        let stem = lower
            .strip_suffix(".cpp")
            .or_else(|| lower.strip_suffix(".cc"))
            .or_else(|| lower.strip_suffix(".cxx"))
            .unwrap_or(&lower);
        let std = if stem.ends_with(".17") {
            CppStd::Cpp17
        } else if stem.ends_with(".23") {
            CppStd::Cpp23
        } else {
            CppStd::Cpp20
        };
        Some(SourceLanguage::Cpp { std })
    }

    /// Extracts the logical target name from a source filename (stripping `.17.cpp`, `.cpp`, etc.).
    pub fn logical_stem(path: &Path) -> Option<String> {
        let name = path.file_name()?.to_str()?;
        let lower = name.to_ascii_lowercase();
        let ext_len = if lower.ends_with(".17.cpp")
            || lower.ends_with(".20.cpp")
            || lower.ends_with(".23.cpp")
            || lower.ends_with(".17.cxx")
            || lower.ends_with(".20.cxx")
            || lower.ends_with(".23.cxx")
        {
            7
        } else if lower.ends_with(".17.cc")
            || lower.ends_with(".20.cc")
            || lower.ends_with(".23.cc")
        {
            6
        } else if lower.ends_with(".cpp") || lower.ends_with(".cxx") {
            4
        } else if lower.ends_with(".cc") {
            3
        } else {
            return None;
        };
        let stem = &name[..name.len() - ext_len];
        (!stem.is_empty()).then(|| stem.to_owned())
    }

    /// Returns compiler flags for this language (`-O2`, `-std=...`).
    ///
    /// Tests and CI may override the optimization level via `XCPC_JUDGE_OPT_LEVEL` (e.g. `0` ->
    /// `-O0`); production runs without that env var default to `-O2`.
    ///
    /// On Windows, also passes `-DFOR_LINUX` so `testlib.h` validators/checkers accept
    /// canonical Unix LF (`\n`) line endings used across XCPC Workstation test data.
    pub fn compile_flags(self) -> Vec<String> {
        match self {
            SourceLanguage::Cpp { std } => {
                #[allow(unused_mut)]
                let mut flags = vec![resolved_opt_flag().to_owned(), std.flag().to_owned()];
                #[cfg(windows)]
                flags.push("-DFOR_LINUX".to_owned());
                flags
            }
        }
    }

    /// Negotiates the C++ standard when linking two C++ translation units (`max(a, b)`).
    pub fn negotiate(self, other: Self) -> Self {
        match (self, other) {
            (SourceLanguage::Cpp { std: a }, SourceLanguage::Cpp { std: b }) => {
                SourceLanguage::Cpp { std: a.max(b) }
            }
        }
    }

    /// Returns ASan + UBSan instrumentation compiler flags for this language.
    ///
    /// Honors `XCPC_JUDGE_OPT_LEVEL` when set (e.g. `0` -> `-O0` in CI) and defaults to `-O1`
    /// when unset.
    pub fn sanitizer_compile_flags(self) -> Vec<String> {
        let val = std::env::var("XCPC_JUDGE_OPT_LEVEL").ok();
        self.sanitizer_compile_flags_for_env(val.as_deref())
    }

    fn sanitizer_compile_flags_for_env(self, opt_env: Option<&str>) -> Vec<String> {
        match self {
            SourceLanguage::Cpp { std } => {
                #[allow(unused_mut)]
                let mut flags = vec![
                    sanitizer_opt_flag_from_env_value(opt_env).to_owned(),
                    std.flag().to_owned(),
                    "-fsanitize=address,undefined".to_owned(),
                    "-fno-omit-frame-pointer".to_owned(),
                    "-g".to_owned(),
                    "-fno-sanitize-recover=undefined".to_owned(),
                ];
                #[cfg(windows)]
                flags.push("-DFOR_LINUX".to_owned());
                flags
            }
        }
    }
}

/// Structured compiler diagnostic parsed from compiler stderr.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompileDiagnostic {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    pub severity: String,
    pub message: String,
}

/// Result of compiling a single source target.
#[derive(Debug, Clone)]
pub struct CompileResult {
    pub binary_path: PathBuf,
    pub binary_hash: String,
    pub cache_hit: bool,
    pub stderr: String,
    /// Project-local header dependencies recorded via `-MMD -MF` depfiles, or `None`
    /// when the compiler does not support depfiles or depfile parsing failed.
    pub compiled_deps: Option<Vec<CompiledDepEntry>>,
}

/// Structured compile failure for one target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompileFailure {
    pub target: String,
    pub source_path: String,
    pub stderr: String,
    pub diagnostics: Vec<CompileDiagnostic>,
}

/// Detects available C++ compilers on the host.
///
/// Selection precedence for `active`:
/// 1. Explicit `cxx_override` argument (e.g. GUI Settings -> Toolchain)
/// 2. `XCPC_CXX` environment variable
/// 3. First detected compiler on `PATH` (`g++`, then `clang++`)
pub fn detect_toolchain(cxx_override: Option<&Path>) -> ToolchainStatus {
    let env_override = std::env::var("XCPC_CXX")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let override_path = cxx_override
        .map(|p| p.to_string_lossy().trim().to_owned())
        .filter(|s| !s.is_empty());

    let mut compilers = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut seen_name_versions = HashSet::new();

    let mut try_add = |candidate: &Path| {
        if let Some(info) = probe_compiler(candidate) {
            let path_key =
                fs::canonicalize(&info.path).unwrap_or_else(|_| PathBuf::from(&info.path));
            let nv_key = (info.name.clone(), info.version.clone(), info.target.clone());
            if seen_paths.insert(path_key) && seen_name_versions.insert(nv_key) {
                compilers.push(info);
            }
        }
    };

    // Scan PATH first so the first occurrence in PATH (e.g. NixOS gcc-wrapper before unwrapped
    // gcc) is preserved when deduplicating by (name, version).
    let mut search_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    // macOS `.app` bundles launched from Finder/Dock do not inherit Homebrew's PATH.
    if cfg!(target_os = "macos") {
        for extra in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let dir = PathBuf::from(extra);
            if !search_dirs.contains(&dir) && dir.is_dir() {
                search_dirs.push(dir);
            }
        }
    }

    // On macOS, Homebrew installs GNU GCC as versioned `g++-<N>` (e.g. `g++-15`, `g++-14`)
    // while `/usr/bin/g++` is Apple Clang (which lacks `<bits/stdc++.h>`). Scan versioned
    // `g++-<N>` (highest version first) before falling back to `g++` / `clang++`.
    if cfg!(target_os = "macos") {
        for dir in &search_dirs {
            for candidate in versioned_gpp_candidates(dir) {
                try_add(&candidate);
            }
        }
    }

    let names: &[&str] = if cfg!(windows) {
        &["g++.exe", "clang++.exe"]
    } else {
        &["g++", "clang++"]
    };
    for name in names {
        for dir in &search_dirs {
            let candidate = dir.join(name);
            if candidate.is_file() {
                try_add(&candidate);
            }
        }
    }

    let explicit_active = if let Some(ref ov) = override_path {
        let p = PathBuf::from(ov);
        let probed = resolve_in_path(&p).and_then(|found| probe_compiler(&found));
        if let Some(ref c) = probed {
            try_add(Path::new(&c.path));
        }
        probed
    } else if let Some(ref env_cxx) = env_override {
        let p = PathBuf::from(env_cxx);
        let probed = resolve_in_path(&p).and_then(|found| probe_compiler(&found));
        if let Some(ref c) = probed {
            try_add(Path::new(&c.path));
        }
        probed
    } else {
        None
    };

    // On macOS, prefer real GNU GCC (Homebrew) over Apple Clang when both are present,
    // since competitive programming solutions commonly `#include <bits/stdc++.h>`.
    if cfg!(target_os = "macos") {
        compilers.sort_by_key(|c| match c.kind {
            CompilerKind::Gpp => 0,
            CompilerKind::Clangpp => 1,
            CompilerKind::Other => 2,
        });
    }

    let active = if override_path.is_some() || env_override.is_some() {
        explicit_active
    } else {
        compilers.first().cloned()
    };

    ToolchainStatus {
        compilers,
        active,
        override_path,
        env_override,
        install_guide: platform_install_guide().to_owned(),
        install_commands: platform_install_commands(),
    }
}

fn platform_install_commands() -> Vec<InstallCommand> {
    if cfg!(target_os = "macos") {
        return vec![
            InstallCommand {
                label: "Homebrew (推荐)".to_owned(),
                command: "brew install gcc".to_owned(),
            },
            InstallCommand {
                label: "macOS Command Line Tools".to_owned(),
                command: "xcode-select --install".to_owned(),
            },
        ];
    }
    if cfg!(windows) {
        return vec![InstallCommand {
            label: "MSYS2".to_owned(),
            command: "winget install MSYS2.MSYS2\npacman -S mingw-w64-ucrt-x86_64-gcc".to_owned(),
        }];
    }
    let os_release = fs::read_to_string("/etc/os-release").ok();
    let has_nix = Path::new("/nix/store").is_dir();
    linux_install_commands(os_release.as_deref(), has_nix)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinuxDistro {
    NixOs,
    Arch,
    Debian,
    Fedora,
    OpenSuse,
    Alpine,
    Unknown,
}

pub(crate) fn detect_linux_distro(os_release: Option<&str>) -> LinuxDistro {
    let field = |key: &str| -> String {
        os_release
            .unwrap_or_default()
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
            .unwrap_or_default()
    };
    let id = field("ID");
    let like = field("ID_LIKE");
    let is = |names: &[&str]| {
        names
            .iter()
            .any(|n| id == *n || like.split_whitespace().any(|l| l == *n))
    };
    if id == "nixos" {
        LinuxDistro::NixOs
    } else if is(&["arch"]) {
        LinuxDistro::Arch
    } else if is(&["debian", "ubuntu"]) {
        LinuxDistro::Debian
    } else if is(&["fedora", "rhel", "centos"]) {
        LinuxDistro::Fedora
    } else if is(&["opensuse", "suse", "opensuse-tumbleweed", "opensuse-leap"]) {
        LinuxDistro::OpenSuse
    } else if is(&["alpine"]) {
        LinuxDistro::Alpine
    } else {
        LinuxDistro::Unknown
    }
}

/// The install commands for a Linux system described by `/etc/os-release` (`ID`,
/// `ID_LIKE`, `NAME`); every common one when the distro is unknown.
pub fn linux_install_commands(os_release: Option<&str>, has_nix: bool) -> Vec<InstallCommand> {
    let cmd = |label: &str, command: &str| InstallCommand {
        label: label.to_owned(),
        command: command.to_owned(),
    };
    let nix = cmd("Nix", "nix profile install nixpkgs#gcc");
    let distro = match detect_linux_distro(os_release) {
        LinuxDistro::NixOs => return vec![nix],
        LinuxDistro::Arch => Some(cmd("Arch Linux", "sudo pacman -S gcc")),
        LinuxDistro::Debian => Some(cmd("Debian / Ubuntu", "sudo apt install g++")),
        LinuxDistro::Fedora => Some(cmd("Fedora", "sudo dnf install gcc-c++")),
        LinuxDistro::OpenSuse => Some(cmd("openSUSE", "sudo zypper install gcc-c++")),
        LinuxDistro::Alpine => Some(cmd("Alpine", "sudo apk add g++")),
        LinuxDistro::Unknown => None,
    };
    let mut out = match distro {
        Some(d) => vec![d],
        None => vec![
            cmd("Debian / Ubuntu", "sudo apt install g++"),
            cmd("Arch Linux", "sudo pacman -S gcc"),
            cmd("Fedora", "sudo dnf install gcc-c++"),
        ],
    };
    if has_nix {
        out.push(nix);
    }
    out
}

/// Validates that `path` points to an existing, runnable C++ compiler and returns its
/// detected metadata. Rejects non-existent, non-executable, or non-compiler paths.
pub fn validate_compiler_path(path: &Path) -> Result<DetectedCompiler> {
    let display = path.to_string_lossy().trim().to_owned();
    if display.is_empty() {
        return Err(JudgeError::CompilerNotFound(display));
    }
    let resolved = resolve_in_path(Path::new(&display))
        .ok_or_else(|| JudgeError::CompilerNotFound(display.clone()))?;
    let info =
        probe_compiler(&resolved).ok_or_else(|| JudgeError::CompilerNotFound(display.clone()))?;
    let v_lower = info.version.to_ascii_lowercase();
    let looks_like_cxx = matches!(info.kind, CompilerKind::Gpp | CompilerKind::Clangpp)
        || v_lower.contains("c++")
        || v_lower.contains("mingw")
        || v_lower.contains("icpx")
        || v_lower.contains("zig");
    if !looks_like_cxx {
        return Err(JudgeError::CompilerNotFound(display));
    }
    Ok(info)
}

/// Fast resolution of the active compiler without probing unrelated compilers on `PATH`
/// when `cxx_override` or `XCPC_CXX` is explicitly set.
pub(crate) fn resolve_active_compiler_optional(
    cxx_override: Option<&Path>,
) -> Option<DetectedCompiler> {
    if let Some(ov) = cxx_override
        .map(|p| p.to_string_lossy().trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        return resolve_in_path(Path::new(&ov)).and_then(|found| probe_compiler(&found));
    }
    if let Some(env_cxx) = std::env::var("XCPC_CXX")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        return resolve_in_path(Path::new(&env_cxx)).and_then(|found| probe_compiler(&found));
    }
    detect_toolchain(None).active
}

/// Resolves the active compiler or returns an error if missing / invalid override.
pub fn resolve_active_compiler(cxx_override: Option<&Path>) -> Result<DetectedCompiler> {
    let status = detect_toolchain(cxx_override);
    if let Some(active) = status.active {
        return Ok(active);
    }
    if let Some(ov) = status.override_path {
        return Err(JudgeError::CompilerNotFound(ov));
    }
    if let Some(env_ov) = status.env_override {
        return Err(JudgeError::CompilerNotFound(env_ov));
    }
    Err(JudgeError::NoCompiler)
}

/// Discovers versioned Homebrew/GNU `g++-<major>` binaries inside `dir`, ordered from
/// newest major version to oldest (e.g. `g++-15`, `g++-14`, `g++-13`).
pub(crate) fn versioned_gpp_candidates(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(u32, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(suffix) = name.strip_prefix("g++-")
            && !suffix.is_empty()
            && suffix.bytes().all(|b| b.is_ascii_digit())
            && let Ok(major) = suffix.parse::<u32>()
        {
            found.push((major, path));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, p)| p).collect()
}

pub(crate) fn resolve_in_path(p: &Path) -> Option<PathBuf> {
    if p.components().count() > 1 || p.is_absolute() {
        return p.is_file().then(|| p.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    if cfg!(target_os = "macos") {
        for extra in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let dir = PathBuf::from(extra);
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    for dir in dirs {
        let candidate = dir.join(p);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let with_exe = dir.join(format!("{}.exe", p.to_string_lossy()));
            if with_exe.is_file() {
                return Some(with_exe);
            }
        }
    }
    None
}

fn probe_compiler(path: &Path) -> Option<DetectedCompiler> {
    let mut cmd = Command::new(path);
    cmd.arg("--version");
    crate::runner::configure_no_window(&mut cmd);
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first_line = stdout.lines().next().unwrap_or("").trim().to_owned();
    let lower = first_line.to_ascii_lowercase();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("c++")
        .to_owned();
    let kind = if lower.contains("clang") || file_name.to_ascii_lowercase().contains("clang") {
        CompilerKind::Clangpp
    } else if lower.contains("g++")
        || lower.contains("gcc")
        || file_name.to_ascii_lowercase().contains("g++")
    {
        CompilerKind::Gpp
    } else {
        CompilerKind::Other
    };
    let target = probe_compiler_target(path);
    Some(DetectedCompiler {
        name: file_name,
        path: path.to_string_lossy().into_owned(),
        version: first_line,
        target,
        kind,
    })
}

fn probe_compiler_target(path: &Path) -> String {
    let mut cmd = Command::new(path);
    cmd.arg("-dumpmachine");
    crate::runner::configure_no_window(&mut cmd);
    if let Ok(output) = cmd.output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Some(line) = stdout
            .lines()
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return line.to_owned();
        }
    }
    format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS)
}

fn platform_install_guide() -> &'static str {
    if cfg!(target_os = "macos") {
        "推荐通过 Homebrew 安装 GNU GCC（`brew install gcc`，完整支持 `<bits/stdc++.h>`），或运行 `xcode-select --install` 安装 Apple Clang。"
    } else if cfg!(windows) {
        "推荐安装 MSYS2（https://www.msys2.org/）后执行 `pacman -S mingw-w64-ucrt-x86_64-gcc`，并将 `C:\\msys64\\ucrt64\\bin` 加入 PATH，或在上方手动指定 `g++.exe` 路径。"
    } else {
        "在 Linux 上安装 GCC 或 Clang：Ubuntu/Debian 运行 `sudo apt install g++`，Arch 运行 `sudo pacman -S gcc`，Fedora 运行 `sudo dnf install gcc-c++`。"
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SanitizerProbeKey {
    canon_compiler: PathBuf,
    version: String,
    target: String,
    opt_flag: &'static str,
}

impl SanitizerProbeKey {
    fn from_compiler(compiler: &DetectedCompiler) -> Self {
        Self {
            canon_compiler: canonical_or_self(Path::new(&compiler.path)),
            version: compiler.version.clone(),
            target: compiler.target.clone(),
            opt_flag: resolved_sanitizer_opt_flag(),
        }
    }

    fn fingerprint(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"xcpc-sanitizer-probe-v1\0");
        hasher.update(
            xcpc_storage::strip_verbatim_prefix(&self.canon_compiler)
                .to_string_lossy()
                .as_bytes(),
        );
        hasher.update(b"\0");
        hasher.update(self.version.as_bytes());
        hasher.update(b"\0");
        hasher.update(self.target.as_bytes());
        hasher.update(b"\0");
        hasher.update(self.opt_flag.as_bytes());
        format!("{:x}", hasher.finalize())[..16].to_owned()
    }
}

fn sanitizer_probe_cache()
-> &'static Mutex<HashMap<SanitizerProbeKey, std::result::Result<(), String>>> {
    static CACHE: OnceLock<Mutex<HashMap<SanitizerProbeKey, std::result::Result<(), String>>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn sanitizer_probe_marker_path(cache: &JudgeCache, key: &SanitizerProbeKey) -> PathBuf {
    cache
        .root()
        .join("sanitize")
        .join(format!("probe-{}.ok", key.fingerprint()))
}

fn probe_sanitizer_support_uncached(
    compiler: &DetectedCompiler,
) -> std::result::Result<(), String> {
    let tmp_dir = tempfile::tempdir().map_err(|e| format!("create temp dir: {e}"))?;
    let src = xcpc_storage::strip_verbatim_prefix(&tmp_dir.path().join("probe_san.cpp"));
    let bin = xcpc_storage::strip_verbatim_prefix(&tmp_dir.path().join(if cfg!(windows) {
        "probe_san.exe"
    } else {
        "probe_san"
    }));
    fs::write(&src, "int main() { volatile int x = 0; return x; }\n")
        .map_err(|e| format!("write sanitizer probe source: {e}"))?;

    let flags = SourceLanguage::Cpp { std: CppStd::Cpp20 }.sanitizer_compile_flags();
    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    for f in &flags {
        cmd.arg(f);
    }
    cmd.arg(&src).arg("-o").arg(&bin);

    let output = cmd
        .output()
        .map_err(|e| format!("spawn compiler {} for sanitizer probe: {e}", compiler.path))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let first = stderr.lines().next().unwrap_or("sanitizer compile failed");
        return Err(format!("编译器不支持 ASan/UBSan：{first}"));
    }

    let mut run_cmd = Command::new(&bin);
    crate::runner::configure_no_window(&mut run_cmd);
    let run = run_cmd
        .env(
            "ASAN_OPTIONS",
            "detect_leaks=0:halt_on_error=1:abort_on_error=0",
        )
        .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1")
        .output()
        .map_err(|e| format!("execute sanitizer probe binary: {e}"))?;
    if !run.status.success() {
        let stderr = String::from_utf8_lossy(&run.stderr).trim().to_owned();
        let first = stderr.lines().next().unwrap_or("sanitizer runtime failed");
        return Err(format!("ASan/UBSan 运行库不可用：{first}"));
    }
    Ok(())
}

/// Probes whether `compiler` can compile and execute a minimal binary with
/// `-fsanitize=address,undefined -fno-omit-frame-pointer -g`.
///
/// Results are memoized in-process keyed by canonical compiler path, version, target, and
/// active sanitizer optimization flag. Returns `Ok(())` if supported, or `Err(reason)` if the
/// toolchain lacks ASan/UBSan runtime support on this host.
pub fn probe_sanitizer_support(compiler: &DetectedCompiler) -> std::result::Result<(), String> {
    let key = SanitizerProbeKey::from_compiler(compiler);
    if let Ok(guard) = sanitizer_probe_cache().lock()
        && let Some(cached) = guard.get(&key)
    {
        return cached.clone();
    }
    let result = probe_sanitizer_support_uncached(compiler);
    if let Ok(mut guard) = sanitizer_probe_cache().lock() {
        guard.insert(key, result.clone());
    }
    result
}

/// Like [`probe_sanitizer_support`], additionally persisting positive (`Ok(())`) probe markers
/// atomically under `<cache>/sanitize/` so separate processes (e.g. `cargo nextest`) reuse the
/// probe result. Negative results are never persisted on disk so toolchain fixes take effect
/// immediately in future runs.
pub fn probe_sanitizer_support_cached(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
) -> std::result::Result<(), String> {
    let key = SanitizerProbeKey::from_compiler(compiler);
    if let Ok(guard) = sanitizer_probe_cache().lock()
        && let Some(cached) = guard.get(&key)
    {
        return cached.clone();
    }
    let marker = sanitizer_probe_marker_path(cache, &key);
    if marker.is_file() {
        if let Ok(mut guard) = sanitizer_probe_cache().lock() {
            guard.insert(key, Ok(()));
        }
        return Ok(());
    }
    let result = probe_sanitizer_support_uncached(compiler);
    if result.is_ok() {
        let _ = crate::cache::write_atomic(&marker, b"ok\n");
    }
    if let Ok(mut guard) = sanitizer_probe_cache().lock() {
        guard.insert(key, result.clone());
    }
    result
}

/// Compiles a C++ source file with ASan + UBSan into the isolated sanitizer cache namespace
/// (`<cache>/sanitize/bin/`), never touching normal `-O2` binaries.
#[allow(clippy::too_many_arguments)]
pub fn compile_cached_sanitized(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    language: SourceLanguage,
    target_label: &str,
    source_path_for_display: &str,
    source_bytes: &[u8],
    source_disk_path: Option<&Path>,
    testlib: &ResolvedTestlib,
) -> std::result::Result<CompileResult, CompileFailure> {
    let flags = language.sanitizer_compile_flags();
    compile_cached_inner(
        cache,
        compiler,
        &flags,
        b"xcpc-judge-sanitize-v1\0",
        true,
        target_label,
        source_path_for_display,
        source_bytes,
        source_disk_path,
        testlib,
        &[],
        &[],
    )
}

/// Compiles a C++ source file directly into `output_binary_path` without touching the shared
/// judge cache (used for zero-pollution external tester submissions).
#[allow(clippy::too_many_arguments)]
pub fn compile_to_path(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    language: SourceLanguage,
    target_label: &str,
    source_disk_path: &Path,
    output_binary_path: &Path,
    testlib: &ResolvedTestlib,
) -> std::result::Result<String, CompileFailure> {
    let flags = language.compile_flags();
    let display = source_disk_path.to_string_lossy().into_owned();
    let inc_dir = match testlib {
        ResolvedTestlib::UserFile { include_dir, .. } => include_dir.clone(),
        ResolvedTestlib::Bundled { .. } => {
            cache
                .ensure_bundled_testlib_dir()
                .map_err(|e| CompileFailure {
                    target: target_label.to_owned(),
                    source_path: display.clone(),
                    stderr: e.to_string(),
                    diagnostics: vec![],
                })?
        }
    };

    let inc_dir = xcpc_storage::strip_verbatim_prefix(&inc_dir);
    let src_arg = xcpc_storage::strip_verbatim_prefix(source_disk_path);
    let out_arg = xcpc_storage::strip_verbatim_prefix(output_binary_path);

    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    for f in &flags {
        cmd.arg(f);
    }
    cmd.arg("-I").arg(&inc_dir);
    if let Some(parent) = src_arg.parent() {
        cmd.arg("-I").arg(parent);
    }
    cmd.arg(&src_arg).arg("-o").arg(&out_arg);

    let output = cmd.output().map_err(|e| CompileFailure {
        target: target_label.to_owned(),
        source_path: display.clone(),
        stderr: io_err(format!("spawn compiler {}", compiler.path), e).to_string(),
        diagnostics: vec![],
    })?;

    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        let diagnostics = parse_compiler_diagnostics(&stderr);
        return Err(CompileFailure {
            target: target_label.to_owned(),
            source_path: display,
            stderr,
            diagnostics,
        });
    }
    Ok(stderr)
}

/// Compiles a C++ source file (or in-memory source bytes for a built-in checker)
/// using the Level 1 content-hash cache.
#[allow(clippy::too_many_arguments)]
pub fn compile_cached(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    language: SourceLanguage,
    target_label: &str,
    source_path_for_display: &str,
    source_bytes: &[u8],
    source_disk_path: Option<&Path>,
    testlib: &ResolvedTestlib,
) -> std::result::Result<CompileResult, CompileFailure> {
    compile_cached_with_includes(
        cache,
        compiler,
        language,
        target_label,
        source_path_for_display,
        source_bytes,
        source_disk_path,
        testlib,
        &[],
        &[],
    )
}

/// Compiles a C++ source file using the Level 1 content-hash cache with additional
/// `-I` include directories and an optional `extra_hash_salt` (e.g. transitive header hash).
#[allow(clippy::too_many_arguments)]
pub fn compile_cached_with_includes(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    language: SourceLanguage,
    target_label: &str,
    source_path_for_display: &str,
    source_bytes: &[u8],
    source_disk_path: Option<&Path>,
    testlib: &ResolvedTestlib,
    extra_include_dirs: &[PathBuf],
    extra_hash_salt: &[u8],
) -> std::result::Result<CompileResult, CompileFailure> {
    let flags = language.compile_flags();
    compile_cached_inner(
        cache,
        compiler,
        &flags,
        b"xcpc-judge-compile-v1\0",
        false,
        target_label,
        source_path_for_display,
        source_bytes,
        source_disk_path,
        testlib,
        extra_include_dirs,
        extra_hash_salt,
    )
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

fn opt_flag_from_env_value_or(val: Option<&str>, default: &'static str) -> &'static str {
    match val.map(str::trim) {
        Some("0") => "-O0",
        Some("1") => "-O1",
        Some("2") => "-O2",
        Some("3") => "-O3",
        Some("s") => "-Os",
        Some("z") => "-Oz",
        _ => default,
    }
}

fn opt_flag_from_env_value(val: Option<&str>) -> &'static str {
    opt_flag_from_env_value_or(val, "-O2")
}

fn sanitizer_opt_flag_from_env_value(val: Option<&str>) -> &'static str {
    opt_flag_from_env_value_or(val, "-O1")
}

fn resolved_opt_flag() -> &'static str {
    let val = std::env::var("XCPC_JUDGE_OPT_LEVEL").ok();
    opt_flag_from_env_value(val.as_deref())
}

fn resolved_sanitizer_opt_flag() -> &'static str {
    let val = std::env::var("XCPC_JUDGE_OPT_LEVEL").ok();
    sanitizer_opt_flag_from_env_value(val.as_deref())
}

fn source_mentions_testlib(source_bytes: &[u8]) -> bool {
    source_bytes
        .windows(b"testlib.h".len())
        .any(|w| w == b"testlib.h")
}

/// Returns `true` if `source_bytes` contains any local quoted `#include "..."` (or non-`<...>`
/// computed `#include`) directive whose target is not listed in `allowed`.
fn has_local_quoted_include_outside(source_bytes: &[u8], allowed: &[&str]) -> bool {
    let text = String::from_utf8_lossy(source_bytes);
    let stripped = xcpc_storage::code_hash::strip_cpp_comments(&text);
    for line in stripped.lines() {
        let trimmed = line.trim_start_matches('\u{feff}').trim();
        let Some(after_hash) = trimmed.strip_prefix('#') else {
            continue;
        };
        let after_hash = after_hash.trim_start();
        let rest = if let Some(r) = after_hash.strip_prefix("include_next") {
            r
        } else if let Some(r) = after_hash.strip_prefix("include") {
            r
        } else {
            continue;
        };
        // Ensure `include` is a complete directive token (not e.g. `#included`).
        if let Some(first) = rest.chars().next()
            && (first.is_ascii_alphanumeric() || first == '_')
        {
            continue;
        }
        let arg = rest.trim_start();
        if arg.starts_with('<') {
            continue;
        }
        if let Some(after_quote) = arg.strip_prefix('"')
            && let Some(end) = after_quote.find('"')
        {
            let target = &after_quote[..end];
            if allowed.contains(&target) {
                continue;
            }
        }
        return true;
    }
    false
}

/// Returns `true` iff the first non-comment, non-empty line in `source_bytes` is
/// `#include "testlib.h"` or `#include <testlib.h>`.
///
/// Strictly rejects any leading macro definition, code, or other header before `testlib.h` so
/// Clang `-include-pch` can never alter compilation semantics.
fn first_preprocessor_directive_is_testlib(source_bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(source_bytes);
    let stripped = xcpc_storage::code_hash::strip_cpp_comments(&text);
    let Some(first_line) = stripped
        .lines()
        .map(|l| l.trim_start_matches('\u{feff}').trim())
        .find(|l| !l.is_empty())
    else {
        return false;
    };
    let Some(after_hash) = first_line.strip_prefix('#') else {
        return false;
    };
    let after_hash = after_hash.trim_start();
    let Some(rest) = after_hash.strip_prefix("include") else {
        return false;
    };
    if let Some(first) = rest.chars().next()
        && (first.is_ascii_alphanumeric() || first == '_')
    {
        return false;
    }
    let arg = rest.trim();
    arg == "\"testlib.h\"" || arg == "<testlib.h>"
}

#[derive(Debug, Clone)]
enum BundledTestlibPch {
    /// GCC discovers `testlib.h.gch` automatically when its directory precedes `inc_dir` via `-I`.
    GccIncludeDir(PathBuf),
    /// Clang requires an explicit `-include-pch <path>/testlib.h.pch`.
    ClangPchFile(PathBuf),
}

/// Ensures a precompiled header (`testlib.h.gch` for GCC or `testlib.h.pch` for Clang) exists in
/// `<cache>/pch-testlib/<fp>/` for the bundled `testlib.h` matching `(compiler, flags, testlib_hash)`.
///
/// Uses atomic temp-file renames so concurrent `nextest` processes never observe partial PCH
/// artifacts. Returns `None` on unsupported compilers or if PCH compilation fails (callers fall
/// back cleanly to normal `testlib.h`).
fn ensure_bundled_testlib_pch(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    flags: &[String],
    testlib_hash: &str,
    inc_dir: &Path,
) -> Option<BundledTestlibPch> {
    let (artifact_name, tmp_suffix) = match compiler.kind {
        CompilerKind::Gpp => ("testlib.h.gch", "gch"),
        CompilerKind::Clangpp => ("testlib.h.pch", "pch"),
        CompilerKind::Other => return None,
    };
    let header_path = inc_dir.join("testlib.h");
    if !header_path.is_file() {
        return None;
    }

    let canon_compiler = canonical_or_self(Path::new(&compiler.path));
    let mut hasher = Sha256::new();
    hasher.update(b"xcpc-testlib-pch-v1\0");
    hasher.update(tmp_suffix.as_bytes());
    hasher.update(b"\0");
    hasher.update(
        xcpc_storage::strip_verbatim_prefix(&canon_compiler)
            .to_string_lossy()
            .as_bytes(),
    );
    hasher.update(b"\0");
    hasher.update(compiler.version.as_bytes());
    hasher.update(b"\0");
    hasher.update(compiler.target.as_bytes());
    hasher.update(b"\0");
    for f in flags {
        hasher.update(f.as_bytes());
        hasher.update(b"\0");
    }
    hasher.update(testlib_hash.as_bytes());
    let fp = format!("{:x}", hasher.finalize())[..16].to_owned();

    let pch_dir = cache.root().join("pch-testlib").join(fp);
    let artifact_path = pch_dir.join(artifact_name);
    let wrap = || match compiler.kind {
        CompilerKind::Gpp => BundledTestlibPch::GccIncludeDir(pch_dir.clone()),
        CompilerKind::Clangpp => BundledTestlibPch::ClangPchFile(artifact_path.clone()),
        CompilerKind::Other => unreachable!(),
    };
    if artifact_path.is_file() {
        return Some(wrap());
    }
    let failed_marker = pch_dir.join("failed");
    if failed_marker.is_file() {
        return None;
    }

    fs::create_dir_all(&pch_dir).ok()?;
    let tmp_artifact = pch_dir.join(format!(".testlib.h.{}.{tmp_suffix}", unique_tmp_ext()));

    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    cmd.arg("-x").arg("c++-header");
    for f in flags {
        cmd.arg(f);
    }
    cmd.arg(xcpc_storage::strip_verbatim_prefix(&header_path))
        .arg("-o")
        .arg(xcpc_storage::strip_verbatim_prefix(&tmp_artifact));

    let ok = cmd.output().is_ok_and(|o| o.status.success());
    if !ok {
        let _ = fs::remove_file(&tmp_artifact);
        let _ = crate::cache::write_atomic(&failed_marker, b"");
        return None;
    }
    if replace_binary_atomic(&tmp_artifact, &artifact_path).is_err() {
        let _ = fs::remove_file(&tmp_artifact);
        return artifact_path.is_file().then(wrap);
    }
    Some(wrap())
}

fn unique_tmp_ext() -> String {
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    if cfg!(windows) {
        format!("{}.{seq}.tmp.exe", std::process::id())
    } else {
        format!("{}.{seq}.tmp", std::process::id())
    }
}

/// Replaces `bin_path` with `tmp_out`, handling existing destination files on Windows.
fn replace_binary_atomic(tmp_out: &Path, bin_path: &Path) -> std::io::Result<()> {
    match fs::rename(tmp_out, bin_path) {
        Ok(()) => Ok(()),
        Err(first_err) => {
            #[cfg(windows)]
            {
                if bin_path.exists() {
                    let _ = fs::remove_file(bin_path);
                    if fs::rename(tmp_out, bin_path).is_ok() {
                        return Ok(());
                    }
                }
            }
            Err(first_err)
        }
    }
}

fn stderr_suggests_depfile_unsupported(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("-mmd")
        || lower.contains("-mf")
        || lower.contains("unrecognized command-line option")
        || lower.contains("unrecognized command line option")
        || lower.contains("unknown argument")
        || lower.contains("unknown option")
        || lower.contains("unsupported option")
}

/// Parses a Make-style `.d` dependency file emitted by `-MMD -MF` / `-MM -MF`.
///
/// Handles POSIX paths, Windows drive letters (`C:\...`, `D:/...`), escaped spaces (`\ `),
/// escaped Make metacharacters (`\#`, `\:`, `\$`, `$$`), and multi-line `\` continuations.
/// Returns `None` if the depfile is empty or contains no valid `<target>: ...` rule.
pub(crate) fn parse_depfile(content: &str) -> Option<Vec<String>> {
    // 1. Normalize CRLF and unfold `\<newline>` continuations into logical lines.
    let normalized = content.replace("\r\n", "\n");
    let mut logical_lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for line in normalized.split('\n') {
        if let Some(prefix) = line.strip_suffix('\\') {
            current.push_str(prefix);
            current.push(' ');
        } else {
            current.push_str(line);
            logical_lines.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        logical_lines.push(current);
    }

    let mut deps = Vec::new();
    let mut saw_rule = false;

    for raw_line in logical_lines {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let colon_idx = find_depfile_rule_colon(&raw_line)?;
        saw_rule = true;
        let rhs = &raw_line[colon_idx + 1..];
        deps.extend(tokenize_depfile_paths(rhs));
    }

    saw_rule.then_some(deps)
}

/// Finds the byte index of the Make rule separator `:` in a logical depfile line,
/// skipping escaped `\:` and Windows drive-letter colons (`C:\...` / `C:/...`).
fn find_depfile_rule_colon(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            // Skip escaped metacharacter (`\:`, `\ `, `\\`).
            if i + 1 < bytes.len() && matches!(bytes[i + 1], b':' | b' ' | b'#' | b'$') {
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b':' {
            let next = bytes.get(i + 1).copied();
            // A rule separator `:` is followed by whitespace or end of line (not `\` or `/` of a drive letter).
            if next.is_none() || matches!(next, Some(b' ' | b'\t' | b'\r' | b'\n')) {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Tokenizes the dependency path list after the rule separator `:`.
fn tokenize_depfile_paths(rhs: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = rhs.chars().collect();
    let mut i = 0;
    let mut tok = String::new();

    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_whitespace() {
            if !tok.is_empty() {
                out.push(std::mem::take(&mut tok));
            }
            i += 1;
            continue;
        }
        if c == '\\' && i + 1 < chars.len() {
            let next = chars[i + 1];
            match next {
                ' ' | '#' | ':' | '$' => {
                    tok.push(next);
                    i += 2;
                    continue;
                }
                '\\' if i + 2 < chars.len() && chars[i + 2] == ' ' => {
                    // Escaped backslash immediately preceding an unescaped delimiter space.
                    tok.push('\\');
                    i += 2;
                    continue;
                }
                _ => {
                    // Preserve Windows path separator backslashes (`C:\Users\...`).
                    tok.push('\\');
                    i += 1;
                    continue;
                }
            }
        }
        if c == '$' && i + 1 < chars.len() && chars[i + 1] == '$' {
            tok.push('$');
            i += 2;
            continue;
        }
        tok.push(c);
        i += 1;
    }
    if !tok.is_empty() {
        out.push(tok);
    }
    out
}

fn canonical_or_self(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn find_ancestor_containing(start: &Path, marker: &str) -> Option<PathBuf> {
    let mut cur = if start.is_dir() {
        Some(start)
    } else {
        start.parent()
    };
    while let Some(dir) = cur {
        if dir.join(marker).is_file() {
            return Some(canonical_or_self(dir));
        }
        cur = dir.parent();
    }
    None
}

fn collect_local_roots(
    source_disk_path: Option<&Path>,
    extra_include_dirs: &[PathBuf],
    testlib: Option<&ResolvedTestlib>,
    extra_roots: &[&Path],
) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut push_root = |p: PathBuf| {
        let canon = canonical_or_self(&p);
        if !roots.contains(&canon) {
            roots.push(canon);
        }
    };

    if let Some(src) = source_disk_path {
        if let Some(ws_root) = find_ancestor_containing(src, "workspace.toml") {
            push_root(ws_root);
        }
        if let Some(prob_root) = find_ancestor_containing(src, "problem.toml") {
            push_root(prob_root);
        }
        if let Some(parent) = src.parent() {
            push_root(parent.to_path_buf());
        }
    }
    for dir in extra_include_dirs {
        push_root(dir.clone());
    }
    if let Some(ResolvedTestlib::UserFile { include_dir, .. }) = testlib {
        push_root(include_dir.clone());
    }
    for root in extra_roots {
        if let Some(ws_root) = find_ancestor_containing(root, "workspace.toml") {
            push_root(ws_root);
        }
        push_root((*root).to_path_buf());
    }
    roots
}

fn build_deps_manifest(
    raw_dep_paths: &[String],
    cwd: Option<&Path>,
    local_roots: &[PathBuf],
    cache_root: &Path,
    exclude_primary: &[PathBuf],
) -> Option<CompiledDepsManifest> {
    let canon_cache_root = canonical_or_self(cache_root);
    let canon_primary: HashSet<PathBuf> = exclude_primary
        .iter()
        .map(|p| canonical_or_self(p))
        .collect();

    let mut by_path: BTreeMap<String, String> = BTreeMap::new();
    for raw in raw_dep_paths {
        let candidate = Path::new(raw);
        let resolved = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else if let Some(base) = cwd {
            base.join(candidate)
        } else {
            candidate.to_path_buf()
        };
        let Ok(canon) = fs::canonicalize(&resolved) else {
            return None;
        };
        if canon_primary.contains(&canon) || canon.starts_with(&canon_cache_root) {
            continue;
        }
        if !local_roots.iter().any(|root| canon.starts_with(root)) {
            // Exclude system headers outside the workspace/problem directory.
            continue;
        }
        let (_, sha256) = file_sha256_hex_cached(&canon).ok()?;
        let key_str = xcpc_storage::strip_verbatim_prefix(&canon)
            .to_string_lossy()
            .into_owned();
        by_path.insert(key_str, sha256);
    }

    let deps = by_path
        .into_iter()
        .map(|(path, sha256)| CompiledDepEntry { path, sha256 })
        .collect();
    Some(CompiledDepsManifest {
        version: CompiledDepsManifest::VERSION,
        deps,
    })
}

/// Active scope roots used to normalize and validate persisted `compiled_deps` paths.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CompiledDepsScope<'a> {
    pub problem_dir: Option<&'a Path>,
    pub testlib_root: Option<&'a Path>,
    pub workspace_root: &'a Path,
}

fn portable_rel_forward_slash(rel: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            std::path::Component::Normal(seg) => {
                let s = seg.to_str()?;
                if s.is_empty() || s == "." || s == ".." || s.contains('/') || s.contains('\\') {
                    return None;
                }
                parts.push(s);
            }
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn is_valid_portable_rel(rel: &str) -> bool {
    if rel.is_empty() || rel.starts_with('/') || rel.contains('\\') {
        return false;
    }
    if Path::new(rel).is_absolute() {
        return false;
    }
    let mut saw_segment = false;
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return false;
        }
        saw_segment = true;
    }
    if !saw_segment {
        return false;
    }
    Path::new(rel)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// Normalizes a canonical filesystem dependency path into a portable forward-slash scope key:
/// - `problem:<rel>` for files under `scope.problem_dir`
/// - `testlib:testlib.h` for `testlib.h` directly under `scope.testlib_root`
/// - `workspace:<rel>` for other files under `scope.workspace_root`
pub(crate) fn normalize_compiled_dep_path(
    raw_path: &str,
    scope: CompiledDepsScope<'_>,
) -> Option<String> {
    let canon_path = xcpc_storage::strip_verbatim_prefix(&canonical_or_self(Path::new(raw_path)));

    if let Some(prob_dir) = scope.problem_dir {
        let canon_prob = xcpc_storage::strip_verbatim_prefix(&canonical_or_self(prob_dir));
        if let Ok(rel) = canon_path.strip_prefix(&canon_prob) {
            return Some(format!("problem:{}", portable_rel_forward_slash(rel)?));
        }
    }

    if let Some(tl_root) = scope.testlib_root {
        let canon_tl =
            xcpc_storage::strip_verbatim_prefix(&canonical_or_self(&tl_root.join("testlib.h")));
        if canon_path == canon_tl {
            return Some("testlib:testlib.h".to_owned());
        }
    }

    let canon_ws = xcpc_storage::strip_verbatim_prefix(&canonical_or_self(scope.workspace_root));
    if let Ok(rel) = canon_path.strip_prefix(&canon_ws) {
        return Some(format!("workspace:{}", portable_rel_forward_slash(rel)?));
    }

    None
}

fn resolve_scoped_compiled_dep_path(key: &str, scope: CompiledDepsScope<'_>) -> Option<PathBuf> {
    if let Some(rel) = key.strip_prefix("problem:") {
        let prob_dir = scope.problem_dir?;
        if !is_valid_portable_rel(rel) {
            return None;
        }
        return Some(prob_dir.join(rel));
    }
    if key == "testlib:testlib.h" {
        let tl_root = scope.testlib_root?;
        return Some(tl_root.join("testlib.h"));
    }
    if let Some(rel) = key.strip_prefix("workspace:") {
        if !is_valid_portable_rel(rel) {
            return None;
        }
        return Some(scope.workspace_root.join(rel));
    }
    None
}

pub(crate) fn validate_scoped_compiled_dep_pairs<'a>(
    deps: impl IntoIterator<Item = (&'a str, &'a str)>,
    scope: CompiledDepsScope<'_>,
) -> bool {
    for (key, expected_sha) in deps {
        let Some(resolved) = resolve_scoped_compiled_dep_path(key, scope) else {
            return false;
        };
        let Ok((_, current_sha)) = file_sha256_hex_cached(&resolved) else {
            return false;
        };
        if current_sha != expected_sha {
            return false;
        }
    }
    true
}

pub(crate) fn validate_scoped_compiled_deps(
    deps: &[CompiledDepEntry],
    scope: CompiledDepsScope<'_>,
) -> bool {
    validate_scoped_compiled_dep_pairs(
        deps.iter().map(|d| (d.path.as_str(), d.sha256.as_str())),
        scope,
    )
}

pub(crate) fn validate_compiled_dep_pairs<'a>(
    deps: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> bool {
    for (path, expected_sha) in deps {
        let Ok((_, current_sha)) = file_sha256_hex_cached(Path::new(path)) else {
            return false;
        };
        if current_sha != expected_sha {
            return false;
        }
    }
    true
}

pub(crate) fn validate_compiled_deps(deps: &[CompiledDepEntry]) -> bool {
    validate_compiled_dep_pairs(deps.iter().map(|d| (d.path.as_str(), d.sha256.as_str())))
}

fn validate_deps_manifest(manifest: &CompiledDepsManifest) -> bool {
    if manifest.version != CompiledDepsManifest::VERSION {
        return false;
    }
    validate_compiled_deps(&manifest.deps)
}

fn effective_binary_hash(base_key: &str, manifest: &CompiledDepsManifest) -> String {
    if manifest.deps.is_empty() {
        return base_key.to_owned();
    }
    let mut hasher = Sha256::new();
    hasher.update(b"xcpc-judge-bin-deps-v1\0");
    hasher.update(base_key.as_bytes());
    hasher.update(b"\0");
    for dep in &manifest.deps {
        hasher.update(dep.path.as_bytes());
        hasher.update(b"\0");
        hasher.update(dep.sha256.as_bytes());
        hasher.update(b"\0");
    }
    format!("{:x}", hasher.finalize())
}

#[allow(clippy::too_many_arguments)]
fn compile_cached_inner(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    flags: &[String],
    namespace: &[u8],
    use_sanitizer_dir: bool,
    target_label: &str,
    source_path_for_display: &str,
    source_bytes: &[u8],
    source_disk_path: Option<&Path>,
    testlib: &ResolvedTestlib,
    extra_include_dirs: &[PathBuf],
    extra_hash_salt: &[u8],
) -> std::result::Result<CompileResult, CompileFailure> {
    let has_sibling_testlib = source_disk_path
        .and_then(Path::parent)
        .is_some_and(|dir| dir.join("testlib.h").is_file());
    let path_independent = extra_include_dirs.is_empty()
        && !has_sibling_testlib
        && !has_local_quoted_include_outside(source_bytes, &["testlib.h"]);

    let mut hasher = Sha256::new();
    hasher.update(namespace);
    hasher.update(compiler.path.as_bytes());
    hasher.update(b"\0");
    hasher.update(compiler.version.as_bytes());
    hasher.update(b"\0");
    hasher.update(compiler.target.as_bytes());
    hasher.update(b"\0");
    for f in flags {
        hasher.update(f.as_bytes());
        hasher.update(b"\0");
    }
    hasher.update(testlib.content_hash().as_bytes());
    hasher.update(b"\0");
    if !path_independent {
        if let Some(p) = source_disk_path {
            let canon = canonical_or_self(p);
            hasher.update(canon.to_string_lossy().as_bytes());
        }
        hasher.update(b"\0");
        for dir in extra_include_dirs {
            let canon = canonical_or_self(dir);
            hasher.update(canon.to_string_lossy().as_bytes());
            hasher.update(b"\0");
        }
    } else {
        hasher.update(b"\0");
    }
    if !extra_hash_salt.is_empty() {
        hasher.update(extra_hash_salt);
        hasher.update(b"\0");
    }
    hasher.update(source_bytes);
    let key = format!("{:x}", hasher.finalize());

    let bin_path = if use_sanitizer_dir {
        cache.sanitizer_binary_path(&key)
    } else {
        cache.binary_path(&key)
    };
    if bin_path.is_file()
        && let Some(manifest) = cache.get_binary_deps(&key, use_sanitizer_dir)
        && validate_deps_manifest(&manifest)
    {
        let binary_hash = effective_binary_hash(&key, &manifest);
        return Ok(CompileResult {
            binary_path: bin_path,
            binary_hash,
            cache_hit: true,
            stderr: String::new(),
            compiled_deps: Some(manifest.deps),
        });
    }

    let inc_dir = match testlib {
        ResolvedTestlib::UserFile { include_dir, .. } => include_dir.clone(),
        ResolvedTestlib::Bundled { .. } => {
            cache
                .ensure_bundled_testlib_dir()
                .map_err(|e| CompileFailure {
                    target: target_label.to_owned(),
                    source_path: source_path_for_display.to_owned(),
                    stderr: e.to_string(),
                    diagnostics: vec![],
                })?
        }
    };

    // If source is in-memory (e.g. bundled standard checker), materialize it into a temp dir.
    let tmp_dir = tempfile::tempdir().map_err(|e| CompileFailure {
        target: target_label.to_owned(),
        source_path: source_path_for_display.to_owned(),
        stderr: format!("create temp dir: {e}"),
        diagnostics: vec![],
    })?;

    let src_to_compile = if let Some(p) = source_disk_path {
        p.to_path_buf()
    } else {
        let tmp_src = tmp_dir.path().join(format!("{target_label}.cpp"));
        fs::write(&tmp_src, source_bytes).map_err(|e| CompileFailure {
            target: target_label.to_owned(),
            source_path: source_path_for_display.to_owned(),
            stderr: format!("write temp source: {e}"),
            diagnostics: vec![],
        })?;
        tmp_src
    };

    let src_to_compile = xcpc_storage::strip_verbatim_prefix(&src_to_compile);
    let inc_dir = xcpc_storage::strip_verbatim_prefix(&inc_dir);
    let testlib_pch = if matches!(testlib, ResolvedTestlib::Bundled { .. }) {
        let eligible = match compiler.kind {
            CompilerKind::Gpp => source_mentions_testlib(source_bytes),
            CompilerKind::Clangpp => first_preprocessor_directive_is_testlib(source_bytes),
            CompilerKind::Other => false,
        };
        if eligible {
            ensure_bundled_testlib_pch(cache, compiler, flags, testlib.content_hash(), &inc_dir)
                .map(|pch| match pch {
                    BundledTestlibPch::GccIncludeDir(p) => {
                        BundledTestlibPch::GccIncludeDir(xcpc_storage::strip_verbatim_prefix(&p))
                    }
                    BundledTestlibPch::ClangPchFile(p) => {
                        BundledTestlibPch::ClangPchFile(xcpc_storage::strip_verbatim_prefix(&p))
                    }
                })
        } else {
            None
        }
    } else {
        None
    };
    let tmp_out = xcpc_storage::strip_verbatim_prefix(&bin_path.with_extension(unique_tmp_ext()));
    let dep_file = xcpc_storage::strip_verbatim_prefix(&tmp_dir.path().join("deps.d"));

    let build_cmd = |with_depfile: bool| {
        let mut cmd = Command::new(&compiler.path);
        crate::runner::configure_no_window(&mut cmd);
        for f in flags {
            cmd.arg(f);
        }
        if with_depfile {
            cmd.arg("-MMD").arg("-MF").arg(&dep_file);
        }
        match testlib_pch {
            Some(BundledTestlibPch::GccIncludeDir(ref pch_dir)) => {
                cmd.arg("-I").arg(pch_dir);
            }
            Some(BundledTestlibPch::ClangPchFile(ref pch_file)) => {
                cmd.arg("-include-pch").arg(pch_file);
            }
            None => {}
        }
        cmd.arg("-I").arg(&inc_dir);
        for dir in extra_include_dirs {
            cmd.arg("-I").arg(xcpc_storage::strip_verbatim_prefix(dir));
        }
        if let Some(parent) = src_to_compile.parent() {
            cmd.arg("-I").arg(parent);
        }
        cmd.arg(&src_to_compile).arg("-o").arg(&tmp_out);
        cmd
    };

    let mut used_depfile = true;
    let mut output = build_cmd(true).output().map_err(|e| CompileFailure {
        target: target_label.to_owned(),
        source_path: source_path_for_display.to_owned(),
        stderr: io_err(format!("spawn compiler {}", compiler.path), e).to_string(),
        diagnostics: vec![],
    })?;

    let mut stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() && stderr_suggests_depfile_unsupported(&stderr) {
        let _ = fs::remove_file(&tmp_out);
        let _ = fs::remove_file(&dep_file);
        used_depfile = false;
        output = build_cmd(false).output().map_err(|e| CompileFailure {
            target: target_label.to_owned(),
            source_path: source_path_for_display.to_owned(),
            stderr: io_err(format!("spawn compiler {}", compiler.path), e).to_string(),
            diagnostics: vec![],
        })?;
        stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    }

    if !output.status.success() {
        let _ = fs::remove_file(&tmp_out);
        let diagnostics = parse_compiler_diagnostics(&stderr);
        return Err(CompileFailure {
            target: target_label.to_owned(),
            source_path: source_path_for_display.to_owned(),
            stderr,
            diagnostics,
        });
    }

    let manifest = if used_depfile {
        let local_roots =
            collect_local_roots(source_disk_path, extra_include_dirs, Some(testlib), &[]);
        fs::read_to_string(&dep_file)
            .ok()
            .and_then(|raw| parse_depfile(&raw))
            .and_then(|tokens| {
                build_deps_manifest(
                    &tokens,
                    None,
                    &local_roots,
                    cache.root(),
                    std::slice::from_ref(&src_to_compile),
                )
            })
    } else {
        None
    };

    if let Err(e) = replace_binary_atomic(&tmp_out, &bin_path) {
        let _ = fs::remove_file(&tmp_out);
        return Err(CompileFailure {
            target: target_label.to_owned(),
            source_path: source_path_for_display.to_owned(),
            stderr: format!("cache binary rename failed: {e}"),
            diagnostics: vec![],
        });
    }

    let binary_hash = if let Some(ref m) = manifest
        && cache.put_binary_deps(&key, use_sanitizer_dir, m).is_ok()
    {
        effective_binary_hash(&key, m)
    } else {
        // Uncached fallback: ensure no stale manifest can cause a false hit on future lookups.
        cache.remove_binary_deps(&key, use_sanitizer_dir);
        file_sha256_hex_cached(&bin_path)
            .map(|(_, h)| h)
            .unwrap_or_else(|_| key.clone())
    };

    Ok(CompileResult {
        binary_path: bin_path,
        binary_hash,
        cache_hit: false,
        stderr,
        compiled_deps: manifest.map(|m| m.deps),
    })
}

/// Specification of a functional grader translation unit and its header directory
/// (`<problem>/grader/`) for multi-source linked compilation.
#[derive(Debug, Clone)]
pub struct GraderLinkSpec {
    pub problem_dir: PathBuf,
    pub grader_dir: PathBuf,
    pub grader_path: PathBuf,
    pub grader_rel: String,
    pub grader_language: SourceLanguage,
    pub grader_bytes: Vec<u8>,
    /// Lexicographically sorted `(rel_path, bytes)` for all `grader/*.{h,hpp}` headers.
    pub headers: Vec<(String, Vec<u8>)>,
}

impl GraderLinkSpec {
    /// Loads the formal judge grader (`grader/grader.{cpp,20.cpp,23.cpp,17.cpp}`) and all
    /// `grader/*.{h,hpp}` headers from `prob_dir`, returning `Ok(None)` if no grader exists.
    pub fn from_problem_dir(prob_dir: &Path) -> Result<Option<Self>> {
        let Some((grader_path, grader_rel, grader_language)) =
            crate::package::find_grader_source(prob_dir)
        else {
            return Ok(None);
        };
        Self::load(prob_dir, grader_path, grader_rel, grader_language).map(Some)
    }

    /// Loads the optional sample grader (`grader/sample_grader.{cpp,20.cpp,23.cpp,17.cpp}`)
    /// and all `grader/*.{h,hpp}` headers from `prob_dir`, returning `Ok(None)` if absent.
    pub fn from_sample_grader(prob_dir: &Path) -> Result<Option<Self>> {
        let Some((grader_path, grader_rel, grader_language)) =
            crate::package::find_sample_grader_source(prob_dir)
        else {
            return Ok(None);
        };
        Self::load(prob_dir, grader_path, grader_rel, grader_language).map(Some)
    }

    fn load(
        prob_dir: &Path,
        grader_path: PathBuf,
        grader_rel: String,
        grader_language: SourceLanguage,
    ) -> Result<Self> {
        let grader_bytes = fs::read(&grader_path)
            .map_err(|e| io_err(format!("read {}", grader_path.display()), e))?;
        let mut headers = Vec::new();
        for (abs, rel) in crate::package::find_grader_headers(prob_dir) {
            let bytes = fs::read(&abs).map_err(|e| io_err(format!("read {}", abs.display()), e))?;
            headers.push((rel, bytes));
        }
        Ok(Self {
            problem_dir: prob_dir.to_path_buf(),
            grader_dir: prob_dir.join("grader"),
            grader_path,
            grader_rel,
            grader_language,
            grader_bytes,
            headers,
        })
    }
}

/// Compiles `grader` + `solution` as two separate translation units linked into one binary
/// using the Level 1 content-hash cache.
///
/// Only `-I <problem>/grader` is passed as an include directory (never the problem root,
/// solution directory, or `testlib.h` directory). Uses `max(grader_std, solution_std)`.
#[allow(clippy::too_many_arguments)]
pub fn compile_linked_cached(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    grader: &GraderLinkSpec,
    solution_language: SourceLanguage,
    target_label: &str,
    solution_display_path: &str,
    solution_bytes: &[u8],
    solution_disk_path: &Path,
) -> std::result::Result<CompileResult, CompileFailure> {
    let negotiated = grader.grader_language.negotiate(solution_language);
    let flags = negotiated.compile_flags();
    compile_linked_cached_inner(
        cache,
        compiler,
        &flags,
        b"xcpc-judge-linked-v1\0",
        false,
        grader,
        target_label,
        solution_display_path,
        solution_bytes,
        solution_disk_path,
    )
}

/// Compiles `grader` + `solution` with ASan + UBSan into the isolated sanitizer cache
/// namespace (`<cache>/sanitize/bin/`).
#[allow(clippy::too_many_arguments)]
pub fn compile_linked_cached_sanitized(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    grader: &GraderLinkSpec,
    solution_language: SourceLanguage,
    target_label: &str,
    solution_display_path: &str,
    solution_bytes: &[u8],
    solution_disk_path: &Path,
) -> std::result::Result<CompileResult, CompileFailure> {
    let negotiated = grader.grader_language.negotiate(solution_language);
    let flags = negotiated.sanitizer_compile_flags();
    compile_linked_cached_inner(
        cache,
        compiler,
        &flags,
        b"xcpc-judge-linked-sanitize-v1\0",
        true,
        grader,
        target_label,
        solution_display_path,
        solution_bytes,
        solution_disk_path,
    )
}

/// Compiles `grader` + an external `solution_disk_path` directly into `output_binary_path`
/// without touching the shared judge cache (zero-pollution external tester runs).
///
/// Only `-I <problem>/grader` is passed as an include directory.
#[allow(clippy::too_many_arguments)]
pub fn compile_linked_to_path(
    compiler: &DetectedCompiler,
    grader: &GraderLinkSpec,
    solution_language: SourceLanguage,
    target_label: &str,
    solution_disk_path: &Path,
    output_binary_path: &Path,
) -> std::result::Result<String, CompileFailure> {
    let negotiated = grader.grader_language.negotiate(solution_language);
    let flags = negotiated.compile_flags();
    let display = solution_disk_path.to_string_lossy().into_owned();

    let grader_dir_arg = xcpc_storage::strip_verbatim_prefix(&grader.grader_dir);
    let grader_src_arg = xcpc_storage::strip_verbatim_prefix(&grader.grader_path);
    let sol_src_arg = xcpc_storage::strip_verbatim_prefix(solution_disk_path);
    let out_arg = xcpc_storage::strip_verbatim_prefix(output_binary_path);

    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    for f in &flags {
        cmd.arg(f);
    }
    cmd.arg("-I")
        .arg(&grader_dir_arg)
        .arg(&grader_src_arg)
        .arg(&sol_src_arg)
        .arg("-o")
        .arg(&out_arg);

    let output = cmd.output().map_err(|e| CompileFailure {
        target: target_label.to_owned(),
        source_path: display.clone(),
        stderr: io_err(format!("spawn compiler {}", compiler.path), e).to_string(),
        diagnostics: vec![],
    })?;

    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        let diagnostics = parse_compiler_diagnostics(&stderr);
        return Err(CompileFailure {
            target: target_label.to_owned(),
            source_path: display,
            stderr,
            diagnostics,
        });
    }
    Ok(stderr)
}

#[allow(clippy::too_many_arguments)]
fn compile_linked_cached_inner(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    flags: &[String],
    namespace: &[u8],
    use_sanitizer_dir: bool,
    grader: &GraderLinkSpec,
    target_label: &str,
    solution_display_path: &str,
    solution_bytes: &[u8],
    solution_disk_path: &Path,
) -> std::result::Result<CompileResult, CompileFailure> {
    let mut allowed_grader_headers: Vec<&str> = Vec::with_capacity(grader.headers.len() * 2);
    for (hdr_rel, _) in &grader.headers {
        allowed_grader_headers.push(hdr_rel.as_str());
        if let Some(stripped) = hdr_rel.strip_prefix("grader/") {
            allowed_grader_headers.push(stripped);
        }
    }
    let path_independent =
        !has_local_quoted_include_outside(solution_bytes, &allowed_grader_headers)
            && !has_local_quoted_include_outside(&grader.grader_bytes, &allowed_grader_headers);

    let mut hasher = Sha256::new();
    hasher.update(namespace);
    hasher.update(compiler.path.as_bytes());
    hasher.update(b"\0");
    hasher.update(compiler.version.as_bytes());
    hasher.update(b"\0");
    hasher.update(compiler.target.as_bytes());
    hasher.update(b"\0");
    for f in flags {
        hasher.update(f.as_bytes());
        hasher.update(b"\0");
    }
    if !path_independent {
        hasher.update(
            canonical_or_self(&grader.problem_dir)
                .to_string_lossy()
                .as_bytes(),
        );
    }
    hasher.update(b"\0");
    hasher.update(grader.grader_rel.as_bytes());
    hasher.update(b"\0");
    hasher.update((grader.grader_bytes.len() as u64).to_le_bytes());
    hasher.update(&grader.grader_bytes);
    hasher.update(b"\0");
    for (hdr_rel, hdr_bytes) in &grader.headers {
        hasher.update(hdr_rel.as_bytes());
        hasher.update(b"\0");
        hasher.update((hdr_bytes.len() as u64).to_le_bytes());
        hasher.update(hdr_bytes);
        hasher.update(b"\0");
    }
    if !path_independent {
        hasher.update(
            canonical_or_self(solution_disk_path)
                .to_string_lossy()
                .as_bytes(),
        );
    }
    hasher.update(b"\0");
    hasher.update((solution_bytes.len() as u64).to_le_bytes());
    hasher.update(solution_bytes);
    let key = format!("{:x}", hasher.finalize());

    let bin_path = if use_sanitizer_dir {
        cache.sanitizer_binary_path(&key)
    } else {
        cache.binary_path(&key)
    };
    if bin_path.is_file()
        && let Some(manifest) = cache.get_binary_deps(&key, use_sanitizer_dir)
        && validate_deps_manifest(&manifest)
    {
        let binary_hash = effective_binary_hash(&key, &manifest);
        return Ok(CompileResult {
            binary_path: bin_path,
            binary_hash,
            cache_hit: true,
            stderr: String::new(),
            compiled_deps: Some(manifest.deps),
        });
    }

    let tmp_dir = tempfile::tempdir().map_err(|e| CompileFailure {
        target: target_label.to_owned(),
        source_path: solution_display_path.to_owned(),
        stderr: format!("create temp dir: {e}"),
        diagnostics: vec![],
    })?;
    let tmp_out = xcpc_storage::strip_verbatim_prefix(&bin_path.with_extension(unique_tmp_ext()));
    let sol_dep_file = xcpc_storage::strip_verbatim_prefix(&tmp_dir.path().join("sol.d"));
    let grader_dep_file = xcpc_storage::strip_verbatim_prefix(&tmp_dir.path().join("grader.d"));

    // Run inside `problem_dir` with relative source paths whenever `solution_disk_path` is
    // inside `problem_dir`, so compiler diagnostics preserve clean relative paths like
    // `grader/grader.cpp`, `grader/<name>.h`, and `solutions/<name>.cpp`.
    let rel_sol = solution_disk_path
        .strip_prefix(&grader.problem_dir)
        .ok()
        .map(|p| p.to_path_buf());
    let run_cwd = rel_sol
        .as_ref()
        .map(|_| xcpc_storage::strip_verbatim_prefix(&grader.problem_dir));

    let build_cmd = |with_depfile: bool| {
        let mut cmd = Command::new(&compiler.path);
        crate::runner::configure_no_window(&mut cmd);
        for f in flags {
            cmd.arg(f);
        }
        if with_depfile {
            cmd.arg("-MMD").arg("-MF").arg(&sol_dep_file);
        }
        if let Some(ref rel_sol) = rel_sol {
            cmd.current_dir(xcpc_storage::strip_verbatim_prefix(&grader.problem_dir));
            cmd.arg("-I")
                .arg("grader")
                .arg(&grader.grader_rel)
                .arg(rel_sol)
                .arg("-o")
                .arg(&tmp_out);
        } else {
            let grader_dir_arg = xcpc_storage::strip_verbatim_prefix(&grader.grader_dir);
            let grader_src_arg = xcpc_storage::strip_verbatim_prefix(&grader.grader_path);
            let sol_src_arg = xcpc_storage::strip_verbatim_prefix(solution_disk_path);
            cmd.arg("-I")
                .arg(&grader_dir_arg)
                .arg(&grader_src_arg)
                .arg(&sol_src_arg)
                .arg("-o")
                .arg(&tmp_out);
        }
        cmd
    };

    let mut used_depfile = true;
    let mut output = build_cmd(true).output().map_err(|e| CompileFailure {
        target: target_label.to_owned(),
        source_path: solution_display_path.to_owned(),
        stderr: io_err(format!("spawn compiler {}", compiler.path), e).to_string(),
        diagnostics: vec![],
    })?;

    let mut stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() && stderr_suggests_depfile_unsupported(&stderr) {
        let _ = fs::remove_file(&tmp_out);
        let _ = fs::remove_file(&sol_dep_file);
        used_depfile = false;
        output = build_cmd(false).output().map_err(|e| CompileFailure {
            target: target_label.to_owned(),
            source_path: solution_display_path.to_owned(),
            stderr: io_err(format!("spawn compiler {}", compiler.path), e).to_string(),
            diagnostics: vec![],
        })?;
        stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    }

    if !output.status.success() {
        let _ = fs::remove_file(&tmp_out);
        let diagnostics = parse_compiler_diagnostics(&stderr);
        return Err(CompileFailure {
            target: target_label.to_owned(),
            source_path: solution_display_path.to_owned(),
            stderr,
            diagnostics,
        });
    }

    let manifest = if used_depfile {
        // Because GCC/Clang overwrite `-MF` with the last translation unit (`solution`),
        // also run preprocessor-only `-MM -MF` on `grader` so headers included only by
        // `grader.cpp` are tracked too.
        let mut grader_cmd = Command::new(&compiler.path);
        crate::runner::configure_no_window(&mut grader_cmd);
        for f in flags {
            grader_cmd.arg(f);
        }
        grader_cmd.arg("-MM").arg("-MF").arg(&grader_dep_file);
        if let Some(ref cwd) = run_cwd {
            grader_cmd.current_dir(cwd);
            grader_cmd.arg("-I").arg("grader").arg(&grader.grader_rel);
        } else {
            let grader_dir_arg = xcpc_storage::strip_verbatim_prefix(&grader.grader_dir);
            let grader_src_arg = xcpc_storage::strip_verbatim_prefix(&grader.grader_path);
            grader_cmd
                .arg("-I")
                .arg(&grader_dir_arg)
                .arg(&grader_src_arg);
        }
        let grader_ok = grader_cmd.output().is_ok_and(|o| o.status.success());

        let local_roots = collect_local_roots(
            Some(solution_disk_path),
            &[],
            None,
            &[grader.problem_dir.as_path(), grader.grader_dir.as_path()],
        );
        let sol_tokens = fs::read_to_string(&sol_dep_file)
            .ok()
            .and_then(|raw| parse_depfile(&raw));
        let grader_tokens = if grader_ok {
            fs::read_to_string(&grader_dep_file)
                .ok()
                .and_then(|raw| parse_depfile(&raw))
        } else {
            None
        };
        if let (Some(mut tokens), Some(g_tokens)) = (sol_tokens, grader_tokens) {
            tokens.extend(g_tokens);
            let mut exclude_primary =
                vec![grader.grader_path.clone(), solution_disk_path.to_path_buf()];
            // Grader headers are already content-hashed into the Level 1 key above; exclude
            // them from path-bound depfile validation so identical linked problems across
            // different directories share cache entries cleanly.
            for (hdr_rel, _) in &grader.headers {
                exclude_primary.push(grader.problem_dir.join(hdr_rel));
            }
            build_deps_manifest(
                &tokens,
                run_cwd.as_deref(),
                &local_roots,
                cache.root(),
                &exclude_primary,
            )
        } else {
            None
        }
    } else {
        None
    };

    if let Err(e) = replace_binary_atomic(&tmp_out, &bin_path) {
        let _ = fs::remove_file(&tmp_out);
        return Err(CompileFailure {
            target: target_label.to_owned(),
            source_path: solution_display_path.to_owned(),
            stderr: format!("cache binary rename failed: {e}"),
            diagnostics: vec![],
        });
    }

    let binary_hash = if let Some(ref m) = manifest
        && cache.put_binary_deps(&key, use_sanitizer_dir, m).is_ok()
    {
        effective_binary_hash(&key, m)
    } else {
        cache.remove_binary_deps(&key, use_sanitizer_dir);
        file_sha256_hex_cached(&bin_path)
            .map(|(_, h)| h)
            .unwrap_or_else(|_| key.clone())
    };

    Ok(CompileResult {
        binary_path: bin_path,
        binary_hash,
        cache_hit: false,
        stderr,
        compiled_deps: manifest.map(|m| m.deps),
    })
}

/// Parses GCC / Clang diagnostics of the form `<file>:<line>:<col>: <severity>: <message>`.
pub fn parse_compiler_diagnostics(stderr: &str) -> Vec<CompileDiagnostic> {
    let mut out = Vec::new();
    for line in stderr.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Match `<file>:<line>:<col>: <severity>: <msg>` or `<file>:<line>: <severity>: <msg>`
        for sev in ["fatal error", "error", "warning", "note"] {
            let marker = format!(": {sev}: ");
            if let Some((loc, msg)) = trimmed.split_once(&marker) {
                let parts: Vec<&str> = loc.rsplitn(3, ':').collect();
                let (file, line_no, col_no) = match parts.as_slice() {
                    [col_s, line_s, file_s]
                        if col_s.chars().all(|c| c.is_ascii_digit())
                            && line_s.chars().all(|c| c.is_ascii_digit()) =>
                    {
                        (
                            Some((*file_s).to_owned()),
                            line_s.parse::<u32>().ok(),
                            col_s.parse::<u32>().ok(),
                        )
                    }
                    [line_s, file_s] if line_s.chars().all(|c| c.is_ascii_digit()) => {
                        (Some((*file_s).to_owned()), line_s.parse::<u32>().ok(), None)
                    }
                    _ => (Some(loc.to_owned()), None, None),
                };
                out.push(CompileDiagnostic {
                    file,
                    line: line_no,
                    column: col_no,
                    severity: sev.to_owned(),
                    message: msg.trim().to_owned(),
                });
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod install_command_tests {
    use super::linux_install_commands;

    fn labels(os: &str, nix: bool) -> Vec<String> {
        linux_install_commands(Some(os), nix)
            .into_iter()
            .map(|c| c.label)
            .collect()
    }

    #[test]
    fn picks_the_distro_and_adds_nix_only_when_present() {
        assert_eq!(labels("ID=cachyos\nID_LIKE=arch\n", false), ["Arch Linux"]);
        assert_eq!(
            labels("ID=ubuntu\nID_LIKE=debian\n", true),
            ["Debian / Ubuntu", "Nix"]
        );
        assert_eq!(labels("ID=\"fedora\"\n", false), ["Fedora"]);
        assert_eq!(labels("ID=nixos\n", true), ["Nix"]);
        assert_eq!(linux_install_commands(None, false).len(), 3);
    }

    #[test]
    fn versioned_gpp_candidates_orders_newest_first_and_ignores_non_numeric() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "g++-12",
            "g++-15",
            "g++-14",
            "g++-foo",
            "g++-",
            "g++",
            "clang++-18",
        ] {
            std::fs::write(dir.path().join(name), b"").unwrap();
        }
        let found: Vec<String> = super::versioned_gpp_candidates(dir.path())
            .into_iter()
            .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_owned))
            .collect();
        assert_eq!(found, ["g++-15", "g++-14", "g++-12"]);
    }
}

#[cfg(test)]
mod depfile_tests {
    use super::*;

    #[test]
    fn parse_depfile_handles_posix_paths_and_multiline_continuations() {
        let dep = "/tmp/cache/bin/abc.tmp: /work/prob/solutions/std.cpp \\\n  /work/prob/solutions/helper.h \\\n  /work/prob/resources/defs.h\n";
        let parsed = parse_depfile(dep).expect("valid posix depfile");
        assert_eq!(
            parsed,
            vec![
                "/work/prob/solutions/std.cpp",
                "/work/prob/solutions/helper.h",
                "/work/prob/resources/defs.h",
            ]
        );
    }

    #[test]
    fn parse_depfile_handles_windows_drive_letters_and_crlf() {
        let dep = "C:\\Users\\Alice\\cache\\abc.exe: C:\\Users\\Alice\\prob\\std.cpp \\\r\n  C:\\Users\\Alice\\prob\\helper.h \\\r\n  D:/shared/inc/defs.h\r\n";
        let parsed = parse_depfile(dep).expect("valid windows depfile");
        assert_eq!(
            parsed,
            vec![
                "C:\\Users\\Alice\\prob\\std.cpp",
                "C:\\Users\\Alice\\prob\\helper.h",
                "D:/shared/inc/defs.h",
            ]
        );
    }

    #[test]
    fn parse_depfile_handles_escaped_spaces_and_special_chars() {
        let dep = "/tmp/my\\ dir/out: /tmp/my\\ dir/std.cpp /tmp/my\\ dir/my\\ helper.h C:\\My\\ Project\\inc\\a\\#1.h /tmp/$$var.h\n";
        let parsed = parse_depfile(dep).expect("valid escaped-space depfile");
        assert_eq!(
            parsed,
            vec![
                "/tmp/my dir/std.cpp",
                "/tmp/my dir/my helper.h",
                "C:\\My Project\\inc\\a#1.h",
                "/tmp/$var.h",
            ]
        );
    }

    #[test]
    fn parse_depfile_rejects_malformed_or_empty_input() {
        assert_eq!(parse_depfile(""), None);
        assert_eq!(parse_depfile("   \n# comment only\n"), None);
        assert_eq!(parse_depfile("no colon anywhere on this line"), None);
        assert_eq!(parse_depfile("C:\\drive\\only\\without\\rule"), None);
    }

    #[cfg(unix)]
    #[test]
    fn compile_cached_falls_back_to_uncached_when_mmd_unsupported() {
        use std::os::unix::fs::PermissionsExt;

        let Some(real_cc) = detect_toolchain(None).active else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let cache = JudgeCache::open(dir.path().join("cache")).unwrap();

        // Create a wrapper compiler script that rejects `-MMD` and delegates everything else.
        let wrapper = dir.path().join("no-mmd-cxx");
        let script = format!(
            "#!/bin/sh\nfor arg in \"$@\"; do\n  if [ \"$arg\" = \"-MMD\" ]; then\n    echo \"error: unrecognized command-line option '-MMD'\" >&2\n    exit 1\n  fi\ndone\nexec \"{}\" \"$@\"\n",
            real_cc.path
        );
        fs::write(&wrapper, script).unwrap();
        let mut perms = fs::metadata(&wrapper).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&wrapper, perms).unwrap();

        let fake_compiler = DetectedCompiler {
            name: "no-mmd-cxx".to_owned(),
            path: wrapper.to_string_lossy().into_owned(),
            version: format!("wrapper({})", real_cc.version),
            target: real_cc.target.clone(),
            kind: CompilerKind::Other,
        };

        let src_path = dir.path().join("main.cpp");
        let src_bytes = b"int main() { return 0; }\n";
        fs::write(&src_path, src_bytes).unwrap();
        let testlib = crate::assets::resolve_testlib(dir.path(), dir.path());

        let r1 = compile_cached(
            &cache,
            &fake_compiler,
            SourceLanguage::Cpp { std: CppStd::Cpp20 },
            "main",
            "main.cpp",
            src_bytes,
            Some(&src_path),
            &testlib,
        )
        .expect("fallback compile without -MMD should succeed");
        assert!(!r1.cache_hit);
        assert!(r1.binary_path.is_file());

        // Second call must NOT claim cache hit because no depfile manifest was written.
        let r2 = compile_cached(
            &cache,
            &fake_compiler,
            SourceLanguage::Cpp { std: CppStd::Cpp20 },
            "main",
            "main.cpp",
            src_bytes,
            Some(&src_path),
            &testlib,
        )
        .expect("second fallback compile should also succeed");
        assert!(!r2.cache_hit);
    }

    #[test]
    fn opt_flag_defaults_to_o2_and_honors_allowlisted_overrides() {
        assert_eq!(opt_flag_from_env_value(None), "-O2");
        assert_eq!(opt_flag_from_env_value(Some("")), "-O2");
        assert_eq!(opt_flag_from_env_value(Some("  ")), "-O2");
        assert_eq!(opt_flag_from_env_value(Some("invalid")), "-O2");
        assert_eq!(opt_flag_from_env_value(Some("0")), "-O0");
        assert_eq!(opt_flag_from_env_value(Some(" 0 ")), "-O0");
        assert_eq!(opt_flag_from_env_value(Some("1")), "-O1");
        assert_eq!(opt_flag_from_env_value(Some("2")), "-O2");
        assert_eq!(opt_flag_from_env_value(Some("3")), "-O3");
        assert_eq!(opt_flag_from_env_value(Some("s")), "-Os");
        assert_eq!(opt_flag_from_env_value(Some("z")), "-Oz");
    }

    #[test]
    fn compile_cached_inner_separates_o0_and_o2_cache_entries_and_reuses_testlib_pch() {
        let Some(compiler) = detect_toolchain(None).active else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let cache = JudgeCache::open(dir.path().join("cache")).unwrap();
        let testlib = crate::assets::resolve_testlib(dir.path(), dir.path());

        let src = br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerTestlibCmd(argc, argv);
    quitf(_ok, "ok");
}
"#;
        let flags_o0 = vec!["-O0".to_owned(), "-std=c++20".to_owned()];
        let flags_o2 = vec!["-O2".to_owned(), "-std=c++20".to_owned()];

        let r0 = compile_cached_inner(
            &cache,
            &compiler,
            &flags_o0,
            b"xcpc-judge-compile-v1\0",
            false,
            "chk",
            "chk.cpp",
            src,
            None,
            &testlib,
            &[],
            &[],
        )
        .expect("O0 testlib compile should succeed");
        let r2 = compile_cached_inner(
            &cache,
            &compiler,
            &flags_o2,
            b"xcpc-judge-compile-v1\0",
            false,
            "chk",
            "chk.cpp",
            src,
            None,
            &testlib,
            &[],
            &[],
        )
        .expect("O2 testlib compile should succeed");

        assert_ne!(
            r0.binary_path, r2.binary_path,
            "-O0 and -O2 binaries must never collide in cache"
        );
        assert_ne!(r0.binary_hash, r2.binary_hash);

        if compiler.kind == CompilerKind::Gpp {
            let pch_root = cache.root().join("pch-testlib");
            let gch_count = walkdir::WalkDir::new(&pch_root)
                .into_iter()
                .flatten()
                .filter(|e| e.file_name() == "testlib.h.gch")
                .count();
            assert_eq!(
                gch_count, 2,
                "expected distinct testlib.h.gch entries for -O0 and -O2"
            );
        }

        // Also confirm a source with another header before testlib.h still compiles cleanly.
        let src_late = br#"#include <iostream>
#include "testlib.h"
int main(int argc, char* argv[]) {
    registerTestlibCmd(argc, argv);
    quitf(_ok, "late");
}
"#;
        let r_late = compile_cached_inner(
            &cache,
            &compiler,
            &flags_o0,
            b"xcpc-judge-compile-v1\0",
            false,
            "chk_late",
            "chk_late.cpp",
            src_late,
            None,
            &testlib,
            &[],
            &[],
        )
        .expect("late testlib include should fall back cleanly");
        assert!(r_late.binary_path.is_file());
    }

    #[test]
    fn cpp_std_parse_and_roundtrip() {
        assert_eq!(CppStd::parse("c++17"), Some(CppStd::Cpp17));
        assert_eq!(CppStd::parse("CPP20"), Some(CppStd::Cpp20));
        assert_eq!(CppStd::parse(" 23 "), Some(CppStd::Cpp23));
        assert_eq!(CppStd::parse("c++14"), None);
        assert_eq!(CppStd::Cpp20.as_str(), "c++20");
    }

    #[test]
    fn extra_flags_tokenizer_and_validator_accepts_valid_and_rejects_metachars() {
        assert_eq!(
            parse_extra_flags("  -Wall   -Wextra\t-Wshadow -O0 -DFOO=1 -Wl,--stack,268435456  ")
                .unwrap(),
            vec![
                "-Wall",
                "-Wextra",
                "-Wshadow",
                "-O0",
                "-DFOO=1",
                "-Wl,--stack,268435456",
            ]
        );
        assert!(parse_extra_flags("   ").unwrap().is_empty());
        assert!(validate_extra_flags(&[" -Wall ".into(), "-O0".into()]).is_ok());

        // Reject empty tokens in slice validation and shell metacharacters.
        assert!(validate_extra_flags(&["".into()]).is_err());
        assert!(validate_extra_flags(&["   ".into()]).is_err());
        assert!(validate_extra_flags(&["-Wall -Wextra".into()]).is_err());
        for bad in [
            "-Wall;rm -rf /",
            "-Wall | cat",
            "-Wall && echo hi",
            "-DFOO=$(whoami)",
            "-DFOO=`id`",
            "-DFOO=\"bar\"",
            "-DFOO='bar'",
            "-Wall\n-Wextra",
            "-Wall > /tmp/x",
        ] {
            assert!(
                parse_extra_flags(bad).is_err(),
                "expected invalid flag string to be rejected: {bad}"
            );
        }
    }

    #[test]
    fn sanitizer_compile_flags_defaults_to_o1_and_honors_opt_level_override() {
        let lang = SourceLanguage::Cpp { std: CppStd::Cpp20 };
        let default_flags = lang.sanitizer_compile_flags_for_env(None);
        assert_eq!(default_flags[0], "-O1");
        assert!(
            default_flags
                .iter()
                .any(|f| f == "-fsanitize=address,undefined")
        );

        let o0_flags = lang.sanitizer_compile_flags_for_env(Some("0"));
        assert_eq!(o0_flags[0], "-O0");
        assert_eq!(&o0_flags[1..], &default_flags[1..]);

        assert_eq!(sanitizer_opt_flag_from_env_value(None), "-O1");
        assert_eq!(sanitizer_opt_flag_from_env_value(Some("")), "-O1");
        assert_eq!(sanitizer_opt_flag_from_env_value(Some("invalid")), "-O1");
        assert_eq!(sanitizer_opt_flag_from_env_value(Some("0")), "-O0");
        assert_eq!(sanitizer_opt_flag_from_env_value(Some("2")), "-O2");
    }

    #[test]
    fn header_and_testlib_first_directive_scanners_behave_conservatively() {
        assert!(!has_local_quoted_include_outside(
            b"#include <iostream>\n#include \"testlib.h\"\nint main() {}\n",
            &["testlib.h"],
        ));
        assert!(!has_local_quoted_include_outside(
            b"// #include \"fake.h\"\n/* #include \"also_fake.h\" */\n#include <vector>\n",
            &["testlib.h"],
        ));
        assert!(has_local_quoted_include_outside(
            b"#include \"helper.h\"\nint main() {}\n",
            &["testlib.h"],
        ));
        assert!(has_local_quoted_include_outside(
            b"#  include  \"subdir/defs.hpp\"\n",
            &["testlib.h"],
        ));
        assert!(has_local_quoted_include_outside(
            b"#include MACRO_HEADER\n",
            &["testlib.h"],
        ));

        assert!(first_preprocessor_directive_is_testlib(
            b"// leading comment\n/* block */\n#include \"testlib.h\"\nint main() {}\n"
        ));
        assert!(first_preprocessor_directive_is_testlib(
            b"#  include <testlib.h>\nint main() {}\n"
        ));
        assert!(!first_preprocessor_directive_is_testlib(
            b"#define FOO 1\n#include \"testlib.h\"\n"
        ));
        assert!(!first_preprocessor_directive_is_testlib(
            b"#include <iostream>\n#include \"testlib.h\"\n"
        ));
        assert!(!first_preprocessor_directive_is_testlib(
            b"int x = 1;\n#include \"testlib.h\"\n"
        ));
    }

    #[test]
    fn compile_cached_hits_across_tempdirs_for_standalone_and_isolates_local_headers() {
        let Some(compiler) = detect_toolchain(None).active else {
            return;
        };
        let cache_tmp = tempfile::tempdir().unwrap();
        let cache = JudgeCache::open(cache_tmp.path().join("cache")).unwrap();

        // 1. Identical standalone C++ sources in two distinct TempDirs must hit Level 1 cache.
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        let src_bytes =
            b"#include <iostream>\nint main() { std::cout << 42 << '\\n'; return 0; }\n";
        let src_a = dir_a.path().join("sol.cpp");
        let src_b = dir_b.path().join("sol.cpp");
        fs::write(&src_a, src_bytes).unwrap();
        fs::write(&src_b, src_bytes).unwrap();
        let testlib_a = crate::assets::resolve_testlib(dir_a.path(), dir_a.path());
        let testlib_b = crate::assets::resolve_testlib(dir_b.path(), dir_b.path());

        let r_a = compile_cached(
            &cache,
            &compiler,
            SourceLanguage::Cpp { std: CppStd::Cpp20 },
            "sol",
            "sol.cpp",
            src_bytes,
            Some(&src_a),
            &testlib_a,
        )
        .expect("compile in dir_a");
        assert!(!r_a.cache_hit);

        let r_b = compile_cached(
            &cache,
            &compiler,
            SourceLanguage::Cpp { std: CppStd::Cpp20 },
            "sol",
            "sol.cpp",
            src_bytes,
            Some(&src_b),
            &testlib_b,
        )
        .expect("compile in dir_b");
        assert!(
            r_b.cache_hit,
            "identical standalone source in different TempDir should hit Level 1 cache"
        );
        assert_eq!(r_a.binary_path, r_b.binary_path);

        // 2. Identical sources that `#include "helper.h"` with different helper.h must NOT collide.
        let h_src = b"#include \"helper.h\"\nint main() { return VAL; }\n";
        let h_a = dir_a.path().join("uses_helper.cpp");
        let h_b = dir_b.path().join("uses_helper.cpp");
        fs::write(&h_a, h_src).unwrap();
        fs::write(&h_b, h_src).unwrap();
        fs::write(dir_a.path().join("helper.h"), b"#define VAL 0\n").unwrap();
        fs::write(dir_b.path().join("helper.h"), b"#define VAL 7\n").unwrap();

        let rh_a = compile_cached(
            &cache,
            &compiler,
            SourceLanguage::Cpp { std: CppStd::Cpp20 },
            "uses_helper",
            "uses_helper.cpp",
            h_src,
            Some(&h_a),
            &testlib_a,
        )
        .expect("compile with helper.h in dir_a");
        let rh_b = compile_cached(
            &cache,
            &compiler,
            SourceLanguage::Cpp { std: CppStd::Cpp20 },
            "uses_helper",
            "uses_helper.cpp",
            h_src,
            Some(&h_b),
            &testlib_b,
        )
        .expect("compile with helper.h in dir_b");

        assert!(
            !rh_b.cache_hit,
            "sources with local quoted #include \"helper.h\" must stay path-scoped"
        );
        assert_ne!(rh_a.binary_path, rh_b.binary_path);
        let out_a = Command::new(&rh_a.binary_path).status().unwrap();
        let out_b = Command::new(&rh_b.binary_path).status().unwrap();
        assert_eq!(out_a.code(), Some(0));
        assert_eq!(out_b.code(), Some(7));
    }

    #[test]
    fn compile_linked_cached_hits_across_tempdirs_when_only_grader_headers_included() {
        let Some(compiler) = detect_toolchain(None).active else {
            return;
        };
        let cache_tmp = tempfile::tempdir().unwrap();
        let cache = JudgeCache::open(cache_tmp.path().join("cache")).unwrap();

        let make_problem = |dir: &Path| {
            let grader_dir = dir.join("grader");
            let sol_dir = dir.join("solutions");
            fs::create_dir_all(&grader_dir).unwrap();
            fs::create_dir_all(&sol_dir).unwrap();
            fs::write(grader_dir.join("solve.h"), b"int add_two(int a, int b);\n").unwrap();
            fs::write(
                grader_dir.join("grader.cpp"),
                b"#include \"solve.h\"\nint main() { return add_two(2, 3) == 5 ? 0 : 1; }\n",
            )
            .unwrap();
            let sol_path = sol_dir.join("std.cpp");
            let sol_bytes = b"#include \"solve.h\"\nint add_two(int a, int b) { return a + b; }\n";
            fs::write(&sol_path, sol_bytes).unwrap();
            let spec = GraderLinkSpec::from_problem_dir(dir).unwrap().unwrap();
            (spec, sol_path, sol_bytes.to_vec())
        };

        let dir_a = tempfile::tempdir().unwrap();
        let (spec_a, sol_a, bytes_a) = make_problem(dir_a.path());
        let r_a = compile_linked_cached(
            &cache,
            &compiler,
            &spec_a,
            SourceLanguage::Cpp { std: CppStd::Cpp20 },
            "std",
            "solutions/std.cpp",
            &bytes_a,
            &sol_a,
        )
        .expect("linked compile in dir_a");
        assert!(!r_a.cache_hit);

        // Drop dir_a before compiling dir_b to prove no stale path dep invalidates the cache hit.
        drop(dir_a);

        let dir_b = tempfile::tempdir().unwrap();
        let (spec_b, sol_b, bytes_b) = make_problem(dir_b.path());
        let r_b = compile_linked_cached(
            &cache,
            &compiler,
            &spec_b,
            SourceLanguage::Cpp { std: CppStd::Cpp20 },
            "std",
            "solutions/std.cpp",
            &bytes_b,
            &sol_b,
        )
        .expect("linked compile in dir_b");
        assert!(
            r_b.cache_hit,
            "identical linked grader+solution across different TempDirs should hit cache"
        );
        assert_eq!(r_a.binary_path, r_b.binary_path);
    }

    #[test]
    fn clang_bundled_testlib_pch_builds_and_falls_back_on_late_include() {
        let tc = detect_toolchain(None);
        let Some(clang) = tc
            .compilers
            .into_iter()
            .find(|c| c.kind == CompilerKind::Clangpp)
        else {
            return;
        };

        let dir = tempfile::tempdir().unwrap();
        let cache = JudgeCache::open(dir.path().join("cache")).unwrap();
        let testlib = crate::assets::resolve_testlib(dir.path(), dir.path());
        let flags = vec!["-O0".to_owned(), "-std=c++20".to_owned()];

        let src_first = br#"// comment before testlib
#include "testlib.h"
int main(int argc, char* argv[]) {
    registerTestlibCmd(argc, argv);
    quitf(_ok, "clang pch ok");
}
"#;
        let r1 = compile_cached_inner(
            &cache,
            &clang,
            &flags,
            b"xcpc-judge-compile-v1\0",
            false,
            "chk_clang",
            "chk_clang.cpp",
            src_first,
            None,
            &testlib,
            &[],
            &[],
        )
        .expect("Clang compile with bundled testlib.h PCH should succeed");
        assert!(r1.binary_path.is_file());

        let pch_root = cache.root().join("pch-testlib");
        let pch_count = walkdir::WalkDir::new(&pch_root)
            .into_iter()
            .flatten()
            .filter(|e| e.file_name() == "testlib.h.pch")
            .count();
        assert_eq!(
            pch_count, 1,
            "expected testlib.h.pch artifact under pch-testlib/"
        );

        // Late include (macro or other header before testlib.h) must fall back cleanly to `-I`.
        let src_late = br#"#define XCPC_BEFORE_TESTLIB 1
#include <iostream>
#include "testlib.h"
int main(int argc, char* argv[]) {
    registerTestlibCmd(argc, argv);
    quitf(_ok, "clang late ok");
}
"#;
        let r_late = compile_cached_inner(
            &cache,
            &clang,
            &flags,
            b"xcpc-judge-compile-v1\0",
            false,
            "chk_clang_late",
            "chk_clang_late.cpp",
            src_late,
            None,
            &testlib,
            &[],
            &[],
        )
        .expect("Clang compile with late testlib.h include should fall back cleanly");
        assert!(r_late.binary_path.is_file());
    }

    #[cfg(unix)]
    #[test]
    fn probe_sanitizer_support_memoizes_in_process_and_persists_positive_markers_only() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let count_file = dir.path().join("invocations.log");

        // Wrapper that records every invocation and produces a trivial exit-0 executable.
        let ok_wrapper = dir.path().join("fake-ok-cxx");
        let ok_script = format!(
            "#!/bin/sh\necho x >> \"{}\"\nout=\"\"\nprev=\"\"\nfor arg in \"$@\"; do\n  if [ \"$prev\" = \"-o\" ]; then out=\"$arg\"; fi\n  prev=\"$arg\"\ndone\nprintf '#!/bin/sh\\nexit 0\\n' > \"$out\"\nchmod +x \"$out\"\n",
            count_file.display()
        );
        fs::write(&ok_wrapper, ok_script).unwrap();
        let mut perms = fs::metadata(&ok_wrapper).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&ok_wrapper, perms).unwrap();

        let ok_compiler = DetectedCompiler {
            name: "fake-ok-cxx".to_owned(),
            path: ok_wrapper.to_string_lossy().into_owned(),
            version: "fake-ok 1.0".to_owned(),
            target: "x86_64-unknown-linux-gnu".to_owned(),
            kind: CompilerKind::Other,
        };

        let cache1 = JudgeCache::open(dir.path().join("cache")).unwrap();
        assert!(probe_sanitizer_support_cached(&cache1, &ok_compiler).is_ok());
        assert!(probe_sanitizer_support_cached(&cache1, &ok_compiler).is_ok());
        assert!(probe_sanitizer_support(&ok_compiler).is_ok());

        let invocations = fs::read_to_string(&count_file).unwrap().lines().count();
        assert_eq!(
            invocations, 1,
            "expected in-process memoization to run compiler at most once"
        );

        // Positive marker must be persisted under `<cache>/sanitize/`.
        let key = SanitizerProbeKey::from_compiler(&ok_compiler);
        let marker = sanitizer_probe_marker_path(&cache1, &key);
        assert!(
            marker.is_file(),
            "expected positive sanitizer probe marker at {}",
            marker.display()
        );

        // Simulate a fresh process by removing the in-process entry and opening a new JudgeCache
        // pointing to the same directory: on-disk marker must satisfy the probe without invoking
        // the compiler again.
        sanitizer_probe_cache().lock().unwrap().remove(&key);
        let cache2 = JudgeCache::open(dir.path().join("cache")).unwrap();
        assert!(probe_sanitizer_support_cached(&cache2, &ok_compiler).is_ok());
        let invocations_after = fs::read_to_string(&count_file).unwrap().lines().count();
        assert_eq!(
            invocations_after, 1,
            "expected on-disk marker to be reused across JudgeCache instances without re-running compiler"
        );

        // Negative probes must NOT write an on-disk marker.
        let fail_wrapper = dir.path().join("fake-fail-cxx");
        fs::write(&fail_wrapper, "#!/bin/sh\necho 'no libasan' >&2\nexit 1\n").unwrap();
        let mut fperms = fs::metadata(&fail_wrapper).unwrap().permissions();
        fperms.set_mode(0o755);
        fs::set_permissions(&fail_wrapper, fperms).unwrap();

        let fail_compiler = DetectedCompiler {
            name: "fake-fail-cxx".to_owned(),
            path: fail_wrapper.to_string_lossy().into_owned(),
            version: "fake-fail 1.0".to_owned(),
            target: "x86_64-unknown-linux-gnu".to_owned(),
            kind: CompilerKind::Other,
        };
        assert!(probe_sanitizer_support_cached(&cache2, &fail_compiler).is_err());
        let fail_key = SanitizerProbeKey::from_compiler(&fail_compiler);
        assert!(
            !sanitizer_probe_marker_path(&cache2, &fail_key).exists(),
            "negative sanitizer probe must never be persisted on disk"
        );
    }

    #[test]
    fn scoped_compiled_deps_normalize_validate_and_reject_unsafe_or_legacy_paths() {
        let dir = tempfile::tempdir().unwrap();
        let ws_root = dir.path().join("ws");
        let prob_dir = ws_root.join("problems/p1");
        let inc_dir = prob_dir.join("include");
        let shared_dir = ws_root.join("shared");
        let snap_root = ws_root.join("contests/c1/snapshot");
        let snap_prob = snap_root.join("A");
        fs::create_dir_all(&inc_dir).unwrap();
        fs::create_dir_all(&shared_dir).unwrap();
        fs::create_dir_all(snap_prob.join("include")).unwrap();

        let local_hdr = inc_dir.join("local.hpp");
        let ws_testlib = ws_root.join("testlib.h");
        let shared_hdr = shared_dir.join("common.hpp");
        fs::write(&local_hdr, b"// local v1\n").unwrap();
        fs::write(&ws_testlib, b"// testlib v1\n").unwrap();
        fs::write(&shared_hdr, b"// shared v1\n").unwrap();

        let live_scope = CompiledDepsScope {
            problem_dir: Some(&prob_dir),
            testlib_root: Some(&ws_root),
            workspace_root: &ws_root,
        };

        assert_eq!(
            normalize_compiled_dep_path(&local_hdr.to_string_lossy(), live_scope).as_deref(),
            Some("problem:include/local.hpp")
        );
        assert_eq!(
            normalize_compiled_dep_path(&ws_testlib.to_string_lossy(), live_scope).as_deref(),
            Some("testlib:testlib.h")
        );
        assert_eq!(
            normalize_compiled_dep_path(&shared_hdr.to_string_lossy(), live_scope).as_deref(),
            Some("workspace:shared/common.hpp")
        );

        let (_, local_sha) = file_sha256_hex_cached(&local_hdr).unwrap();
        let (_, tl_sha) = file_sha256_hex_cached(&ws_testlib).unwrap();
        let (_, shared_sha) = file_sha256_hex_cached(&shared_hdr).unwrap();

        assert!(validate_scoped_compiled_dep_pairs(
            [
                ("problem:include/local.hpp", local_sha.as_str()),
                ("testlib:testlib.h", tl_sha.as_str()),
                ("workspace:shared/common.hpp", shared_sha.as_str()),
            ],
            live_scope,
        ));

        // Copy into frozen snapshot and mutate live files -> frozen scope stays valid.
        fs::copy(&local_hdr, snap_prob.join("include/local.hpp")).unwrap();
        fs::copy(&ws_testlib, snap_root.join("testlib.h")).unwrap();
        fs::write(&local_hdr, b"// local v2\n").unwrap();
        fs::write(&ws_testlib, b"// testlib v2\n").unwrap();

        let frozen_scope = CompiledDepsScope {
            problem_dir: Some(&snap_prob),
            testlib_root: Some(&snap_root),
            workspace_root: &ws_root,
        };
        assert!(validate_scoped_compiled_dep_pairs(
            [
                ("problem:include/local.hpp", local_sha.as_str()),
                ("testlib:testlib.h", tl_sha.as_str()),
            ],
            frozen_scope,
        ));

        // Legacy absolute paths, unprefixed paths, traversal, and backslashes must be rejected.
        let abs_str = local_hdr.to_string_lossy().into_owned();
        for bad in [
            abs_str.as_str(),
            "include/local.hpp",
            "problem:../local.hpp",
            "problem:/etc/passwd",
            "problem:include\\local.hpp",
            "workspace:../outside.hpp",
            "testlib:other.h",
        ] {
            assert!(
                !validate_scoped_compiled_dep_pairs([(bad, local_sha.as_str())], live_scope),
                "expected invalid dep key {bad:?} to be rejected"
            );
        }
    }
}

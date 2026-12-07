//! Competitor C++ environment assistant (`xcpc env`):
//! - Precompiled header (`bits/stdc++.h.gch`) cache management
//! - Lossless external editor configuration generation (VS Code / Cursor & `clangd`)
//! - Structured environment diagnostics (`run_env_doctor`)
//!
//! Strictly read/detect/configure around host-installed toolchains; never downloads or
//! manages compiler/debugger binaries or creates `PATH` shims.

pub mod doctor;
pub mod editor;
pub mod pch;
pub mod snippets_pch;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::toolchain::{InstallCommand, LinuxDistro, detect_linux_distro, resolve_in_path};

pub use doctor::{
    DEFAULT_COMPANION_PORT, EnvCheckItem, EnvCheckStatus, EnvDoctorOptions, EnvDoctorReport,
    EnvFixAction, run_env_doctor,
};
pub use editor::{
    EditorFileReport, EditorFileStatus, EditorSetupOptions, EditorSetupReport, EditorTarget,
    setup_editor_configs,
};
pub use pch::{
    PchBuildResult, PchCleanResult, PchEntry, PchMeta, PchOptions, PchSpec, PchStatusReport,
    build_pch, clean_pch, default_pch_root, locate_stdc_header, pch_compile_flags, pch_fingerprint,
    pch_status, resolve_pch_include_dir,
};
pub use snippets_pch::{
    SNIPPETS_HEADER, SyncSnippetsHeaderResult, ensure_snippets_pch, fallback_snippets_dir,
    starts_with_snippets_header, sync_snippets_header_checked,
};

/// One detected auxiliary host tool (e.g. `gdb`, `clangd`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedTool {
    pub name: String,
    pub path: String,
    pub version: String,
}

/// Probes `gdb` on `PATH`.
pub fn detect_gdb() -> Option<DetectedTool> {
    let names: &[&str] = if cfg!(windows) {
        &["gdb.exe", "gdb"]
    } else {
        &["gdb"]
    };
    probe_tool(names)
}

/// Probes `clangd` on `PATH`.
pub fn detect_clangd() -> Option<DetectedTool> {
    let names: &[&str] = if cfg!(windows) {
        &["clangd.exe", "clangd"]
    } else {
        &["clangd"]
    };
    probe_tool(names)
}

fn probe_tool(names: &[&str]) -> Option<DetectedTool> {
    for name in names {
        let Some(path) = resolve_in_path(Path::new(name)) else {
            continue;
        };
        let mut cmd = Command::new(&path);
        cmd.arg("--version");
        crate::runner::configure_no_window(&mut cmd);
        let Ok(output) = cmd.output() else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let first_line = stdout.lines().next().unwrap_or("").trim().to_owned();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(name)
            .to_owned();
        return Some(DetectedTool {
            name: file_name,
            path: path.to_string_lossy().into_owned(),
            version: first_line,
        });
    }
    None
}

/// Copyable platform/distro install commands for `gdb`.
pub fn gdb_install_commands() -> Vec<InstallCommand> {
    if cfg!(target_os = "macos") {
        return vec![InstallCommand {
            label: "Homebrew".to_owned(),
            command: "brew install gdb".to_owned(),
        }];
    }
    if cfg!(windows) {
        return vec![InstallCommand {
            label: "MSYS2".to_owned(),
            command: "pacman -S mingw-w64-ucrt-x86_64-gdb".to_owned(),
        }];
    }
    let os_release = fs::read_to_string("/etc/os-release").ok();
    let has_nix = Path::new("/nix/store").is_dir();
    linux_tool_install_commands(os_release.as_deref(), has_nix, ToolPkg::Gdb)
}

/// Copyable platform/distro install commands for `clangd`.
pub fn clangd_install_commands() -> Vec<InstallCommand> {
    if cfg!(target_os = "macos") {
        return vec![InstallCommand {
            label: "Homebrew".to_owned(),
            command: "brew install llvm".to_owned(),
        }];
    }
    if cfg!(windows) {
        return vec![InstallCommand {
            label: "MSYS2".to_owned(),
            command: "pacman -S mingw-w64-ucrt-x86_64-clang-tools-extra".to_owned(),
        }];
    }
    let os_release = fs::read_to_string("/etc/os-release").ok();
    let has_nix = Path::new("/nix/store").is_dir();
    linux_tool_install_commands(os_release.as_deref(), has_nix, ToolPkg::Clangd)
}

#[derive(Debug, Clone, Copy)]
enum ToolPkg {
    Gdb,
    Clangd,
}

fn linux_tool_install_commands(
    os_release: Option<&str>,
    has_nix: bool,
    pkg: ToolPkg,
) -> Vec<InstallCommand> {
    let cmd = |label: &str, command: &str| InstallCommand {
        label: label.to_owned(),
        command: command.to_owned(),
    };
    let (nix_pkg, arch, debian, fedora, suse, alpine) = match pkg {
        ToolPkg::Gdb => (
            "nixpkgs#gdb",
            "sudo pacman -S gdb",
            "sudo apt install gdb",
            "sudo dnf install gdb",
            "sudo zypper install gdb",
            "sudo apk add gdb",
        ),
        ToolPkg::Clangd => (
            "nixpkgs#clang-tools",
            "sudo pacman -S clang",
            "sudo apt install clangd",
            "sudo dnf install clang-tools-extra",
            "sudo zypper install clang-tools",
            "sudo apk add clang-extra-tools",
        ),
    };
    let nix = cmd("Nix", &format!("nix profile install {nix_pkg}"));
    let distro = match detect_linux_distro(os_release) {
        LinuxDistro::NixOs => return vec![nix],
        LinuxDistro::Arch => Some(cmd("Arch Linux", arch)),
        LinuxDistro::Debian => Some(cmd("Debian / Ubuntu", debian)),
        LinuxDistro::Fedora => Some(cmd("Fedora", fedora)),
        LinuxDistro::OpenSuse => Some(cmd("openSUSE", suse)),
        LinuxDistro::Alpine => Some(cmd("Alpine", alpine)),
        LinuxDistro::Unknown => None,
    };
    let mut out = match distro {
        Some(d) => vec![d],
        None => vec![
            cmd("Debian / Ubuntu", debian),
            cmd("Arch Linux", arch),
            cmd("Fedora", fedora),
        ],
    };
    if has_nix {
        out.push(nix);
    }
    out
}

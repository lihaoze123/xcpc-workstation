//! Structured C++ environment diagnostics (`xcpc env doctor`).
//!
//! Covers all 10 competitor environment checks:
//! 1. C++ compiler path & version
//! 2. C++20 / C++23 standard support
//! 3. `<bits/stdc++.h>` availability
//! 4. PCH cache status
//! 5. ASan / UBSan sanitizer availability
//! 6. System / linker stack size
//! 7. `gdb` debugger availability
//! 8. `clangd` language server availability
//! 9. Editor configuration sync status (`.vscode/` and `clangd`)
//! 10. Competitive Companion local port availability (`127.0.0.1:<port>`)

use std::fs;
use std::io::ErrorKind;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::env::editor::inspect_editor_configs;
use crate::env::pch::{PchOptions, PchSpec, locate_stdc_header, pch_status};
use crate::env::{clangd_install_commands, detect_clangd, detect_gdb, gdb_install_commands};
use crate::toolchain::{
    CppStd, DetectedCompiler, InstallCommand, detect_toolchain, probe_sanitizer_support,
};

/// Default Competitive Companion HTTP receiver port.
pub const DEFAULT_COMPANION_PORT: u16 = 10043;

/// Severity status of one environment check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnvCheckStatus {
    Ok,
    Warn,
    Missing,
}

/// Optional one-click remediation action exposed to CLI/UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvFixAction {
    BuildPch,
    SetupEditor,
    ConfigureCompiler,
}

/// One diagnostic row in `EnvDoctorReport`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvCheckItem {
    pub id: String,
    pub title: String,
    pub status: EnvCheckStatus,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default)]
    pub install_commands: Vec<InstallCommand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix_action: Option<EnvFixAction>,
}

/// Complete structured report returned by `run_env_doctor`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvDoctorReport {
    pub overall: EnvCheckStatus,
    pub ok_count: usize,
    pub warn_count: usize,
    pub missing_count: usize,
    pub checks: Vec<EnvCheckItem>,
}

/// Options for `run_env_doctor`.
#[derive(Debug, Clone)]
pub struct EnvDoctorOptions {
    /// Optional explicit compiler path override.
    pub cxx_override: Option<PathBuf>,
    /// Optional custom cache root (defaults to `<cache_dir>/xcpc`).
    pub cache_root: Option<PathBuf>,
    /// Optional directory to inspect for `.vscode/` and `clangd` configuration files.
    pub target_dir: Option<PathBuf>,
    /// Competitive Companion port to probe on `127.0.0.1` (default `10043`).
    pub companion_port: u16,
    /// This process's own receiver is listening on `companion_port`: report it as receiving
    /// rather than occupied.
    pub companion_listening: bool,
    /// PCH specification to check readiness against (default C++20 + `-DLOCAL`).
    pub pch_spec: PchSpec,
}

impl Default for EnvDoctorOptions {
    fn default() -> Self {
        Self {
            cxx_override: None,
            cache_root: None,
            target_dir: None,
            companion_port: DEFAULT_COMPANION_PORT,
            companion_listening: false,
            pch_spec: PchSpec::default(),
        }
    }
}

/// Runs all 10 competitor environment checks and returns a structured report.
pub fn run_env_doctor(opts: &EnvDoctorOptions) -> EnvDoctorReport {
    let tc = detect_toolchain(opts.cxx_override.as_deref());
    let active = tc.active.as_ref();

    let checks = vec![
        // 1. C++ compiler
        check_compiler(active, &tc.install_commands),
        // 2. C++20 / C++23 support
        check_cpp_standards(active),
        // 3. <bits/stdc++.h>
        check_stdc_header(active, opts.pch_spec.std, &tc.install_commands),
        // 4. PCH cache status
        check_pch_cache(opts, active.is_some()),
        // 5. ASan / UBSan
        check_sanitizer(active),
        // 6. System / linker stack size
        check_stack_size(),
        // 7. gdb
        check_gdb(),
        // 8. clangd
        check_clangd(),
        // 9. Editor config sync status
        check_editor_configs(opts.target_dir.as_deref()),
        // 10. Competitive Companion local port
        check_companion_port(opts.companion_port, opts.companion_listening),
    ];

    let ok_count = checks
        .iter()
        .filter(|c| c.status == EnvCheckStatus::Ok)
        .count();
    let warn_count = checks
        .iter()
        .filter(|c| c.status == EnvCheckStatus::Warn)
        .count();
    let missing_count = checks
        .iter()
        .filter(|c| c.status == EnvCheckStatus::Missing)
        .count();

    let overall = if missing_count > 0 {
        EnvCheckStatus::Missing
    } else if warn_count > 0 {
        EnvCheckStatus::Warn
    } else {
        EnvCheckStatus::Ok
    };

    EnvDoctorReport {
        overall,
        ok_count,
        warn_count,
        missing_count,
        checks,
    }
}

fn check_compiler(
    active: Option<&DetectedCompiler>,
    install_commands: &[InstallCommand],
) -> EnvCheckItem {
    match active {
        Some(c) => EnvCheckItem {
            id: "compiler".to_owned(),
            title: "C++ 编译器".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: c.version.clone(),
            detail: Some(c.path.clone()),
            install_commands: Vec::new(),
            fix_action: None,
        },
        None => EnvCheckItem {
            id: "compiler".to_owned(),
            title: "C++ 编译器".to_owned(),
            status: EnvCheckStatus::Missing,
            summary: "未检测到可用的 g++ 或 clang++".to_owned(),
            detail: Some("请安装本机 C++ 编译器，或在设置中手动指定编译器路径。".to_owned()),
            install_commands: install_commands.to_vec(),
            fix_action: Some(EnvFixAction::ConfigureCompiler),
        },
    }
}

fn check_cpp_standards(active: Option<&DetectedCompiler>) -> EnvCheckItem {
    let Some(compiler) = active else {
        return EnvCheckItem {
            id: "cpp_std".to_owned(),
            title: "C++20 / C++23 支持".to_owned(),
            status: EnvCheckStatus::Missing,
            summary: "需要先安装 C++ 编译器".to_owned(),
            detail: None,
            install_commands: Vec::new(),
            fix_action: None,
        };
    };

    let cpp20 = probe_cpp_std(compiler, CppStd::Cpp20);
    let cpp23 = probe_cpp_std(compiler, CppStd::Cpp23);

    match (cpp20, cpp23) {
        (Ok(()), Ok(())) => EnvCheckItem {
            id: "cpp_std".to_owned(),
            title: "C++20 / C++23 支持".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: "支持 C++20 与 C++23".to_owned(),
            detail: None,
            install_commands: Vec::new(),
            fix_action: None,
        },
        (Ok(()), Err(err23)) => EnvCheckItem {
            id: "cpp_std".to_owned(),
            title: "C++20 / C++23 支持".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: "支持 C++20（不支持 C++23）".to_owned(),
            detail: Some(err23),
            install_commands: Vec::new(),
            fix_action: None,
        },
        (Err(err20), _) => EnvCheckItem {
            id: "cpp_std".to_owned(),
            title: "C++20 / C++23 支持".to_owned(),
            status: EnvCheckStatus::Warn,
            summary: "当前编译器不支持 C++20".to_owned(),
            detail: Some(err20),
            install_commands: Vec::new(),
            fix_action: None,
        },
    }
}

fn probe_cpp_std(compiler: &DetectedCompiler, std: CppStd) -> Result<(), String> {
    let tmp = tempfile::tempdir().map_err(|e| format!("创建临时目录失败：{e}"))?;
    let src = xcpc_storage::strip_verbatim_prefix(&tmp.path().join("probe_std.cpp"));
    let obj = xcpc_storage::strip_verbatim_prefix(&tmp.path().join("probe_std.o"));
    fs::write(&src, "int main() { return 0; }\n").map_err(|e| format!("写入探针源码失败：{e}"))?;

    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    cmd.arg("-fsyntax-only")
        .arg(std.flag())
        .arg(&src)
        .arg("-o")
        .arg(&obj);
    let output = cmd.output().map_err(|e| format!("调用编译器失败：{e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first = stderr
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("compile failed");
        Err(first.to_owned())
    }
}

fn check_stdc_header(
    active: Option<&DetectedCompiler>,
    std: CppStd,
    install_commands: &[InstallCommand],
) -> EnvCheckItem {
    let Some(compiler) = active else {
        return EnvCheckItem {
            id: "stdc_header".to_owned(),
            title: "<bits/stdc++.h> 头文件".to_owned(),
            status: EnvCheckStatus::Missing,
            summary: "需要先安装 C++ 编译器".to_owned(),
            detail: None,
            install_commands: Vec::new(),
            fix_action: None,
        };
    };

    match locate_stdc_header(compiler, std) {
        Ok(path) => EnvCheckItem {
            id: "stdc_header".to_owned(),
            title: "<bits/stdc++.h> 头文件".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: "可用".to_owned(),
            detail: Some(path.to_string_lossy().into_owned()),
            install_commands: Vec::new(),
            fix_action: None,
        },
        Err(err) => EnvCheckItem {
            id: "stdc_header".to_owned(),
            title: "<bits/stdc++.h> 头文件".to_owned(),
            status: EnvCheckStatus::Missing,
            summary: "当前编译器缺少 <bits/stdc++.h>".to_owned(),
            detail: Some(err.to_string()),
            install_commands: install_commands.to_vec(),
            fix_action: Some(EnvFixAction::ConfigureCompiler),
        },
    }
}

fn check_pch_cache(opts: &EnvDoctorOptions, has_compiler: bool) -> EnvCheckItem {
    if !has_compiler {
        return EnvCheckItem {
            id: "pch_cache".to_owned(),
            title: "预编译头（PCH）缓存".to_owned(),
            status: EnvCheckStatus::Warn,
            summary: "未检测到编译器，暂不可构建 PCH".to_owned(),
            detail: None,
            install_commands: Vec::new(),
            fix_action: None,
        };
    }

    let pch_opts = PchOptions {
        cxx_override: opts.cxx_override.clone(),
        cache_root: opts.cache_root.clone(),
        spec: opts.pch_spec.clone(),
        force: false,
    };
    let status = pch_status(&pch_opts);
    if status.ready
        && let Some(entry) = status.active_entry
    {
        EnvCheckItem {
            id: "pch_cache".to_owned(),
            title: "预编译头（PCH）缓存".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: format!("已就绪（{}）", format_bytes(entry.size_bytes)),
            detail: Some(entry.gch_path),
            install_commands: Vec::new(),
            fix_action: None,
        }
    } else {
        EnvCheckItem {
            id: "pch_cache".to_owned(),
            title: "预编译头（PCH）缓存".to_owned(),
            status: EnvCheckStatus::Warn,
            summary: "尚未为当前编译器构建 PCH".to_owned(),
            detail: Some(format!("缓存目录：{}", status.cache_dir)),
            install_commands: Vec::new(),
            fix_action: Some(EnvFixAction::BuildPch),
        }
    }
}

fn check_sanitizer(active: Option<&DetectedCompiler>) -> EnvCheckItem {
    let Some(compiler) = active else {
        return EnvCheckItem {
            id: "sanitizer".to_owned(),
            title: "ASan / UBSan 运行时".to_owned(),
            status: EnvCheckStatus::Warn,
            summary: "需要先安装 C++ 编译器".to_owned(),
            detail: None,
            install_commands: Vec::new(),
            fix_action: None,
        };
    };

    match probe_sanitizer_support(compiler) {
        Ok(()) => EnvCheckItem {
            id: "sanitizer".to_owned(),
            title: "ASan / UBSan 运行时".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: "支持 ASan 与 UBSan 编译运行".to_owned(),
            detail: None,
            install_commands: Vec::new(),
            fix_action: None,
        },
        Err(reason) => EnvCheckItem {
            id: "sanitizer".to_owned(),
            title: "ASan / UBSan 运行时".to_owned(),
            status: EnvCheckStatus::Warn,
            summary: "当前工具链不支持 ASan/UBSan".to_owned(),
            detail: Some(reason),
            install_commands: Vec::new(),
            fix_action: None,
        },
    }
}

fn check_stack_size() -> EnvCheckItem {
    #[cfg(unix)]
    {
        let mut rlim = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        let rc = unsafe { libc::getrlimit(libc::RLIMIT_STACK, &mut rlim) };
        if rc != 0 {
            return EnvCheckItem {
                id: "stack_size".to_owned(),
                title: "系统栈大小".to_owned(),
                status: EnvCheckStatus::Warn,
                summary: "无法读取系统栈限制".to_owned(),
                detail: None,
                install_commands: Vec::new(),
                fix_action: None,
            };
        }
        if rlim.rlim_cur == libc::RLIM_INFINITY {
            return EnvCheckItem {
                id: "stack_size".to_owned(),
                title: "系统栈大小".to_owned(),
                status: EnvCheckStatus::Ok,
                summary: "无限制（unlimited）".to_owned(),
                detail: None,
                install_commands: Vec::new(),
                fix_action: None,
            };
        }
        let mib = rlim.rlim_cur / (1024 * 1024);
        if mib >= 256 {
            EnvCheckItem {
                id: "stack_size".to_owned(),
                title: "系统栈大小".to_owned(),
                status: EnvCheckStatus::Ok,
                summary: format!("{mib} MiB"),
                detail: None,
                install_commands: Vec::new(),
                fix_action: None,
            }
        } else {
            EnvCheckItem {
                id: "stack_size".to_owned(),
                title: "系统栈大小".to_owned(),
                status: EnvCheckStatus::Warn,
                summary: format!("当前仅 {mib} MiB，深层递归可能爆栈"),
                detail: Some(
                    "工作站本地运行会自动放宽子进程栈限制；在终端手动运行时可执行 `ulimit -s unlimited`。"
                        .to_owned(),
                ),
                install_commands: Vec::new(),
                fix_action: None,
            }
        }
    }

    #[cfg(windows)]
    {
        EnvCheckItem {
            id: "stack_size".to_owned(),
            title: "链接器栈大小".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: "Windows 默认栈为 1 MiB，编译时自动注入 256 MiB 大栈".to_owned(),
            detail: Some(
                "手动在外部终端编译深层递归程序时建议附加 `-Wl,--stack,268435456`。".to_owned(),
            ),
            install_commands: Vec::new(),
            fix_action: None,
        }
    }
}

fn check_gdb() -> EnvCheckItem {
    match detect_gdb() {
        Some(tool) => EnvCheckItem {
            id: "gdb".to_owned(),
            title: "GDB 调试器".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: tool.version,
            detail: Some(tool.path),
            install_commands: Vec::new(),
            fix_action: None,
        },
        None => EnvCheckItem {
            id: "gdb".to_owned(),
            title: "GDB 调试器".to_owned(),
            status: EnvCheckStatus::Missing,
            summary: "未检测到 gdb（影响 VS Code 单步调试）".to_owned(),
            detail: Some("安装本机 gdb 后即可使用 VS Code 一键单步调试。".to_owned()),
            install_commands: gdb_install_commands(),
            fix_action: None,
        },
    }
}

fn check_clangd() -> EnvCheckItem {
    match detect_clangd() {
        Some(tool) => EnvCheckItem {
            id: "clangd".to_owned(),
            title: "clangd 语言服务".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: tool.version,
            detail: Some(tool.path),
            install_commands: Vec::new(),
            fix_action: None,
        },
        None => EnvCheckItem {
            id: "clangd".to_owned(),
            title: "clangd 语言服务".to_owned(),
            status: EnvCheckStatus::Missing,
            summary: "未检测到 clangd（Neovim / Zed / VS Code 补全依赖）".to_owned(),
            detail: Some("安装 clangd 后配合生成的 `.clangd` 可获得完整补全与诊断。".to_owned()),
            install_commands: clangd_install_commands(),
            fix_action: None,
        },
    }
}

fn check_editor_configs(target_dir: Option<&Path>) -> EnvCheckItem {
    let Some(dir) = target_dir else {
        return EnvCheckItem {
            id: "editor_config".to_owned(),
            title: "编辑器配置".to_owned(),
            status: EnvCheckStatus::Warn,
            summary: "未指定工作目录，尚未检查编辑器配置".to_owned(),
            detail: Some(
                "打开工作区或指定目标目录后可一键生成 VS Code 与 clangd 配置。".to_owned(),
            ),
            install_commands: Vec::new(),
            fix_action: Some(EnvFixAction::SetupEditor),
        };
    };

    let info = inspect_editor_configs(dir);
    let vscode_ready = info.vscode_present == info.vscode_total;
    let clangd_ready = info.clangd_present == info.clangd_total;

    if vscode_ready && clangd_ready {
        EnvCheckItem {
            id: "editor_config".to_owned(),
            title: "编辑器配置".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: "VS Code 与 clangd 配置已就绪".to_owned(),
            detail: Some(dir.to_string_lossy().into_owned()),
            install_commands: Vec::new(),
            fix_action: None,
        }
    } else if vscode_ready || clangd_ready {
        let ready_name = if vscode_ready { "VS Code" } else { "clangd" };
        EnvCheckItem {
            id: "editor_config".to_owned(),
            title: "编辑器配置".to_owned(),
            status: EnvCheckStatus::Warn,
            summary: format!("仅 {ready_name} 配置已就绪，部分配置文件缺失"),
            detail: Some(format!("缺少：{}", info.missing_files.join("、"))),
            install_commands: Vec::new(),
            fix_action: Some(EnvFixAction::SetupEditor),
        }
    } else {
        EnvCheckItem {
            id: "editor_config".to_owned(),
            title: "编辑器配置".to_owned(),
            status: EnvCheckStatus::Warn,
            summary: "尚未生成编辑器配置文件".to_owned(),
            detail: Some(format!("目标目录：{}", dir.display())),
            install_commands: Vec::new(),
            fix_action: Some(EnvFixAction::SetupEditor),
        }
    }
}

fn check_companion_port(port: u16, own_listener: bool) -> EnvCheckItem {
    if own_listener {
        return EnvCheckItem {
            id: "companion_port".to_owned(),
            title: "Competitive Companion 端口".to_owned(),
            status: EnvCheckStatus::Ok,
            summary: format!("127.0.0.1:{port} 接收中"),
            detail: None,
            install_commands: Vec::new(),
            fix_action: None,
        };
    }
    let addr = ("127.0.0.1", port);
    match TcpListener::bind(addr) {
        Ok(listener) => {
            drop(listener);
            EnvCheckItem {
                id: "companion_port".to_owned(),
                title: "Competitive Companion 端口".to_owned(),
                status: EnvCheckStatus::Ok,
                summary: format!("127.0.0.1:{port} 空闲可用"),
                detail: None,
                install_commands: Vec::new(),
                fix_action: None,
            }
        }
        Err(e) if e.kind() == ErrorKind::AddrInUse => EnvCheckItem {
            id: "companion_port".to_owned(),
            title: "Competitive Companion 端口".to_owned(),
            status: EnvCheckStatus::Warn,
            summary: format!("127.0.0.1:{port} 已被占用"),
            detail: Some(
                "可能有其他接题插件（如 CPH 或已启动的监听进程）正在占用该端口。".to_owned(),
            ),
            install_commands: Vec::new(),
            fix_action: None,
        },
        Err(e) => EnvCheckItem {
            id: "companion_port".to_owned(),
            title: "Competitive Companion 端口".to_owned(),
            status: EnvCheckStatus::Warn,
            summary: format!("无法探测 127.0.0.1:{port}"),
            detail: Some(e.to_string()),
            install_commands: Vec::new(),
            fix_action: None,
        },
    }
}

fn format_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const KIB: f64 = 1024.0;
    if bytes as f64 >= MIB {
        format!("{:.1} MiB", bytes as f64 / MIB)
    } else if bytes as f64 >= KIB {
        format!("{:.1} KiB", bytes as f64 / KIB)
    } else {
        format!("{bytes} B")
    }
}

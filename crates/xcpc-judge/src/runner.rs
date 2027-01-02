//! Lightweight native process runner with resource limits and usage measurement.
//!
//! - Linux/Unix: `rlimit` (`RLIMIT_AS`, `RLIMIT_STACK`, `RLIMIT_FSIZE`, `RLIMIT_CPU`) +
//!   `wait4` `rusage` (CPU time ms + peak RSS KiB) + wall-clock watchdog kill.
//! - Windows: Job Object memory limit + `GetProcessTimes` + wall-clock watchdog kill.
//!
//! No OS security sandbox is applied (local trusted author code only).

use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::{JudgeError, Result, io_err};
use crate::report::{InteractionTranscript, TranscriptDirection, TranscriptEntry};

/// Standard XCPC judging verdicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    AC,
    WA,
    PE,
    TLE,
    MLE,
    ILE,
    RE,
    CE,
    JE,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::AC => "AC",
            Verdict::WA => "WA",
            Verdict::PE => "PE",
            Verdict::TLE => "TLE",
            Verdict::MLE => "MLE",
            Verdict::ILE => "ILE",
            Verdict::RE => "RE",
            Verdict::CE => "CE",
            Verdict::JE => "JE",
        }
    }

    pub fn is_ok(self) -> bool {
        self == Verdict::AC
    }
}

impl std::fmt::Display for Verdict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Resource limits for running a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunLimits {
    /// CPU time limit in milliseconds.
    pub time_limit_ms: u64,
    /// Memory limit in KiB (RSS). `0` disables RSS MLE enforcement.
    pub memory_limit_kib: u64,
    /// Output file size cap in bytes (default 256 MiB).
    pub fsize_limit_bytes: u64,
    /// Wall-clock watchdog kill timeout in milliseconds.
    pub wall_limit_ms: u64,
    /// When `true`, skips `RLIMIT_AS` (required for ASan shadow memory reservation) and
    /// applies sanitizer runtime env options (`ASAN_OPTIONS`, `UBSAN_OPTIONS`).
    #[serde(default)]
    pub disable_as_limit: bool,
}

/// Computes the default wall-clock watchdog limit from a CPU time limit.
///
/// On Windows (AV scanning) and macOS (`syspolicyd` / XProtect cold-start scan on freshly
/// compiled Mach-O binaries), add extra wall-clock headroom while keeping CPU limits strict.
fn default_wall_limit_ms(time_limit_ms: u64) -> u64 {
    if cfg!(any(windows, target_os = "macos")) {
        time_limit_ms
            .saturating_mul(2)
            .saturating_add(4000)
            .max(6000)
    } else {
        time_limit_ms
            .saturating_mul(2)
            .saturating_add(2000)
            .max(3000)
    }
}

/// Computes the interactive idleness timeout (strictly above `time_limit_ms` so legitimate
/// CPU-bound work hits `TLE` instead of being misclassified as `ILE`, with extra cold-start
/// headroom on macOS/Windows).
fn interactive_idle_limit_ms(limits: &RunLimits) -> u64 {
    let pad_ms = if cfg!(any(windows, target_os = "macos")) {
        3500
    } else {
        1500
    };
    limits
        .time_limit_ms
        .saturating_add(pad_ms)
        .min(limits.wall_limit_ms)
}

impl RunLimits {
    /// Builds limits from `problem.toml`'s `time` and `memory` strings (defaults: 1s, 256MB).
    pub fn from_problem_limits(time: Option<&str>, memory: Option<&str>) -> Result<Self> {
        let time_limit_ms = match time.map(str::trim).filter(|s| !s.is_empty()) {
            Some(t) => parse_time_limit_ms(t)?,
            None => 1000,
        };
        let memory_limit_kib = match memory.map(str::trim).filter(|s| !s.is_empty()) {
            Some(m) => parse_memory_limit_kib(m)?,
            None => 256 * 1024,
        };
        let wall_limit_ms = default_wall_limit_ms(time_limit_ms);
        Ok(Self {
            time_limit_ms,
            memory_limit_kib,
            fsize_limit_bytes: 256 * 1024 * 1024,
            wall_limit_ms,
            disable_as_limit: false,
        })
    }

    /// Generous limits for running tools (generators, validators, checkers).
    pub fn tool_defaults() -> Self {
        Self {
            time_limit_ms: 30_000,
            memory_limit_kib: 1024 * 1024, // 1 GiB
            fsize_limit_bytes: 512 * 1024 * 1024,
            wall_limit_ms: 60_000,
            disable_as_limit: false,
        }
    }

    /// Relaxed limits for ASan/UBSan execution: `max(5 * TL, 5000ms)`, no `RLIMIT_AS`,
    /// and disabled RSS MLE cap to accommodate sanitizer shadow/quarantine overhead.
    pub fn for_sanitizer(base: Self) -> Self {
        let time_limit_ms = base.time_limit_ms.saturating_mul(5).max(5_000);
        let wall_limit_ms = time_limit_ms
            .saturating_mul(2)
            .saturating_add(5_000)
            .max(15_000);
        Self {
            time_limit_ms,
            memory_limit_kib: 0,
            fsize_limit_bytes: base.fsize_limit_bytes.max(512 * 1024 * 1024),
            wall_limit_ms,
            disable_as_limit: true,
        }
    }

    /// Generous limits for running sanitizer-instrumented tools (generators, validators, checkers).
    pub fn sanitizer_tool_defaults() -> Self {
        Self {
            time_limit_ms: 60_000,
            memory_limit_kib: 0,
            fsize_limit_bytes: 512 * 1024 * 1024,
            wall_limit_ms: 120_000,
            disable_as_limit: true,
        }
    }
}

/// Parses a human-readable time limit such as `"1s"`, `"2.5s"`, `"500ms"` into milliseconds.
pub fn parse_time_limit_ms(raw: &str) -> Result<u64> {
    let s = raw.trim().to_ascii_lowercase().replace(' ', "");
    if let Some(num) = s.strip_suffix("ms").or_else(|| s.strip_suffix("毫秒")) {
        let v: f64 = num.parse().map_err(|_| JudgeError::InvalidLimit {
            kind: "time",
            value: raw.to_owned(),
        })?;
        if v <= 0.0 || !v.is_finite() {
            return Err(JudgeError::InvalidLimit {
                kind: "time",
                value: raw.to_owned(),
            });
        }
        return Ok(v.ceil() as u64);
    }
    let num = s
        .strip_suffix("seconds")
        .or_else(|| s.strip_suffix("second"))
        .or_else(|| s.strip_suffix("sec"))
        .or_else(|| s.strip_suffix('s'))
        .or_else(|| s.strip_suffix('秒'))
        .unwrap_or(&s);
    let v: f64 = num.parse().map_err(|_| JudgeError::InvalidLimit {
        kind: "time",
        value: raw.to_owned(),
    })?;
    if v <= 0.0 || !v.is_finite() {
        return Err(JudgeError::InvalidLimit {
            kind: "time",
            value: raw.to_owned(),
        });
    }
    Ok((v * 1000.0).ceil() as u64)
}

/// Parses a human-readable memory limit such as `"256MB"`, `"512MiB"`, `"1GB"`, `"65536KB"` into KiB.
pub fn parse_memory_limit_kib(raw: &str) -> Result<u64> {
    let s = raw.trim().to_ascii_lowercase().replace(' ', "");
    let (num, mult_kib): (&str, f64) = if let Some(n) = s.strip_suffix("gib") {
        (n, 1024.0 * 1024.0)
    } else if let Some(n) = s.strip_suffix("gb").or_else(|| s.strip_suffix('g')) {
        (n, 1024.0 * 1024.0)
    } else if let Some(n) = s.strip_suffix("mib") {
        (n, 1024.0)
    } else if let Some(n) = s.strip_suffix("mb").or_else(|| s.strip_suffix('m')) {
        (n, 1024.0)
    } else if let Some(n) = s.strip_suffix("kib") {
        (n, 1.0)
    } else if let Some(n) = s.strip_suffix("kb").or_else(|| s.strip_suffix('k')) {
        (n, 1.0)
    } else if let Some(n) = s.strip_suffix('b') {
        (n, 1.0 / 1024.0)
    } else {
        // Bare number treated as MiB (standard OJ convention).
        (s.as_str(), 1024.0)
    };
    let v: f64 = num.parse().map_err(|_| JudgeError::InvalidLimit {
        kind: "memory",
        value: raw.to_owned(),
    })?;
    if v <= 0.0 || !v.is_finite() {
        return Err(JudgeError::InvalidLimit {
            kind: "memory",
            value: raw.to_owned(),
        });
    }
    Ok((v * mult_kib).ceil() as u64)
}

/// Outcome of executing a process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOutcome {
    pub verdict: Verdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<i32>,
    pub cpu_time_ms: u64,
    pub wall_time_ms: u64,
    pub peak_memory_kib: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stderr: String,
}

/// Suppresses spawning visible console / Windows Terminal windows when invoking
/// CLI tools (`g++`, validators, generators, solutions, checkers) from a Windows GUI host.
pub(crate) fn configure_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// Normalizes a filesystem path before passing it as a CLI argument on Windows
/// (strips `\\?\` verbatim prefixes and converts forward slashes to backslashes).
fn normalize_cli_path(path: &Path) -> PathBuf {
    let stripped = xcpc_storage::strip_verbatim_prefix(path);
    #[cfg(windows)]
    {
        if let Some(s) = stripped.to_str()
            && s.contains('/')
        {
            return PathBuf::from(s.replace('/', "\\"));
        }
    }
    stripped
}

/// Normalizes Windows CRT text-mode CRLF (`\r\n`) output files to canonical Unix LF (`\n`).
///
/// On Windows, C++ solutions/generators that write to redirected `stdout` without calling
/// `_setmode(_O_BINARY)` emit `\r\n`, which mismatches canonical LF test data and `-DFOR_LINUX`
/// `testlib.h` validators/checkers. No-op if the file does not contain `\r`.
#[cfg(any(windows, test))]
fn normalize_windows_crlf_file(path: &Path) {
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    if !bytes.contains(&b'\r') {
        return;
    }
    let mut normalized = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
            i += 1;
            continue;
        }
        normalized.push(bytes[i]);
        i += 1;
    }
    let _ = std::fs::write(path, normalized);
}

/// Runs an executable with optional stdin/stdout files and resource limits.
pub fn run_process(
    binary: &Path,
    args: &[String],
    stdin_path: Option<&Path>,
    stdout_path: Option<&Path>,
    limits: RunLimits,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<RunOutcome> {
    if let Some(flag) = cancel
        && flag.load(Ordering::Relaxed)
    {
        return Err(JudgeError::Cancelled);
    }

    #[cfg(unix)]
    {
        run_process_unix(binary, args, stdin_path, stdout_path, limits, cancel)
    }
    #[cfg(windows)]
    {
        run_process_windows(binary, args, stdin_path, stdout_path, limits, cancel)
    }
}

/// Result of running a testlib checker or interactor, including `quitp` partial score ratio.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckerOutcome {
    pub verdict: Verdict,
    /// Score ratio in `[0.0, 1.0]` (`1.0` for `_ok`, parsed ratio for `quitp`, `0.0` otherwise).
    pub score_ratio: f64,
    pub message: String,
}

/// Strips ANSI escape sequences (e.g. `\x1b[1;33m`) that testlib may emit to stderr.
fn strip_ansi_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for nc in chars.by_ref() {
                if ('@'..='~').contains(&nc) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parses a `testlib.h` exit code and stderr into `(Verdict, score_ratio, clean_message)`.
///
/// Testlib exit codes:
/// - `0` -> `AC` (1.0)
/// - `1` -> `WA` (0.0)
/// - `2` -> `PE` (0.0)
/// - `3` -> `JE` (0.0, `_fail`)
/// - `7` -> `quitp` partial score (`points <ratio> [msg]`): ratio in `[0.0, 1.0]`; `AC` if `> 0.0`, `WA` if `0.0`
/// - `8` -> `_unexpected_eof` -> `WA` (0.0)
/// - anything else -> `JE` (0.0)
pub fn parse_testlib_verdict(exit_code: Option<i32>, stderr: &str) -> CheckerOutcome {
    let clean = strip_ansi_codes(stderr).trim().to_owned();
    match exit_code {
        Some(0) => CheckerOutcome {
            verdict: Verdict::AC,
            score_ratio: 1.0,
            message: clean,
        },
        Some(1) | Some(8) => CheckerOutcome {
            verdict: Verdict::WA,
            score_ratio: 0.0,
            message: clean,
        },
        Some(2) => CheckerOutcome {
            verdict: Verdict::PE,
            score_ratio: 0.0,
            message: clean,
        },
        Some(7) => {
            // Testlib prints `points <number> [message]`.
            let rest = clean
                .strip_prefix("points ")
                .or_else(|| clean.strip_prefix("Points "))
                .or_else(|| clean.strip_prefix("POINTS "))
                .unwrap_or(&clean)
                .trim_start();
            let first_tok = rest.split_whitespace().next().unwrap_or("");
            if let Ok(val) = first_tok.parse::<f64>()
                && val.is_finite()
            {
                let ratio = val.clamp(0.0, 1.0);
                let verdict = if ratio > 0.0 {
                    Verdict::AC
                } else {
                    Verdict::WA
                };
                CheckerOutcome {
                    verdict,
                    score_ratio: ratio,
                    message: clean,
                }
            } else {
                CheckerOutcome {
                    verdict: Verdict::JE,
                    score_ratio: 0.0,
                    message: clean,
                }
            }
        }
        _ => CheckerOutcome {
            verdict: Verdict::JE,
            score_ratio: 0.0,
            message: clean,
        },
    }
}

fn checker_outcome_from_run(outcome: &RunOutcome) -> CheckerOutcome {
    match outcome.verdict {
        Verdict::TLE => {
            let clean = strip_ansi_codes(&outcome.stderr).trim().to_owned();
            let reason = format!(
                "checker exceeded time limit (cpu {}ms, wall {}ms)",
                outcome.cpu_time_ms, outcome.wall_time_ms
            );
            let message = if clean.is_empty() {
                reason
            } else {
                format!("{reason}: {clean}")
            };
            CheckerOutcome {
                verdict: Verdict::JE,
                score_ratio: 0.0,
                message,
            }
        }
        Verdict::MLE => {
            let clean = strip_ansi_codes(&outcome.stderr).trim().to_owned();
            let reason = format!(
                "checker exceeded memory limit ({} KiB)",
                outcome.peak_memory_kib
            );
            let message = if clean.is_empty() {
                reason
            } else {
                format!("{reason}: {clean}")
            };
            CheckerOutcome {
                verdict: Verdict::JE,
                score_ratio: 0.0,
                message,
            }
        }
        _ => parse_testlib_verdict(outcome.exit_code, &outcome.stderr),
    }
}

/// Runs a testlib checker `<checker> <in> <out> <ans>` with custom resource limits.
pub fn run_checker_with_score_and_limits(
    checker_bin: &Path,
    input_path: &Path,
    output_path: &Path,
    answer_path: &Path,
    limits: RunLimits,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<CheckerOutcome> {
    let args = vec![
        normalize_cli_path(input_path)
            .to_string_lossy()
            .into_owned(),
        normalize_cli_path(output_path)
            .to_string_lossy()
            .into_owned(),
        normalize_cli_path(answer_path)
            .to_string_lossy()
            .into_owned(),
    ];
    let outcome = run_process(checker_bin, &args, None, None, limits, cancel)?;
    Ok(checker_outcome_from_run(&outcome))
}

/// Runs a testlib checker `<checker> <in> <out> <ans>` and returns verdict, `quitp` ratio, and message.
pub fn run_checker_with_score(
    checker_bin: &Path,
    input_path: &Path,
    output_path: &Path,
    answer_path: &Path,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<CheckerOutcome> {
    run_checker_with_score_and_limits(
        checker_bin,
        input_path,
        output_path,
        answer_path,
        RunLimits::tool_defaults(),
        cancel,
    )
}

/// Runs a testlib checker `<checker> <in> <out> <ans>` and maps its exit code to a [`Verdict`].
pub fn run_checker(
    checker_bin: &Path,
    input_path: &Path,
    output_path: &Path,
    answer_path: &Path,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<(Verdict, String)> {
    let res = run_checker_with_score(checker_bin, input_path, output_path, answer_path, cancel)?;
    Ok((res.verdict, res.message))
}

fn validator_result_from_run(outcome: &RunOutcome) -> std::result::Result<(), String> {
    if outcome.verdict == Verdict::AC && outcome.exit_code == Some(0) && outcome.signal.is_none() {
        return Ok(());
    }
    let clean = strip_ansi_codes(&outcome.stderr).trim().to_owned();
    let msg = match outcome.verdict {
        Verdict::TLE => {
            let reason = format!(
                "validator exceeded time limit (cpu {}ms, wall {}ms)",
                outcome.cpu_time_ms, outcome.wall_time_ms
            );
            if clean.is_empty() {
                reason
            } else {
                format!("{reason}: {clean}")
            }
        }
        Verdict::MLE => {
            let reason = format!(
                "validator exceeded memory limit ({} KiB)",
                outcome.peak_memory_kib
            );
            if clean.is_empty() {
                reason
            } else {
                format!("{reason}: {clean}")
            }
        }
        _ => {
            if clean.is_empty() {
                format!(
                    "validator exited with code {:?}, signal {:?}",
                    outcome.exit_code, outcome.signal
                )
            } else {
                clean
            }
        }
    };
    Err(msg)
}

/// Runs a testlib validator with custom resource limits and optional `--group <id>`.
pub fn run_validator_with_group_and_limits(
    validator_bin: &Path,
    input_path: &Path,
    group: Option<&str>,
    limits: RunLimits,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<std::result::Result<(), String>> {
    let args: Vec<String> = match group.map(str::trim).filter(|s| !s.is_empty()) {
        Some(g) => vec!["--group".to_owned(), g.to_owned()],
        None => Vec::new(),
    };
    let outcome = run_process(validator_bin, &args, Some(input_path), None, limits, cancel)?;
    Ok(validator_result_from_run(&outcome))
}

/// Runs a testlib validator with `input_path` on stdin, optionally passing `--group <id>`.
/// Returns `Ok(())` if exit code is 0, or `Err(diagnostic_message)` if invalid.
pub fn run_validator_with_group(
    validator_bin: &Path,
    input_path: &Path,
    group: Option<&str>,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<std::result::Result<(), String>> {
    run_validator_with_group_and_limits(
        validator_bin,
        input_path,
        group,
        RunLimits::tool_defaults(),
        cancel,
    )
}

/// Runs a testlib validator with `input_path` on stdin (no `--group`).
/// Returns `Ok(())` if exit code is 0, or `Err(diagnostic_message)` if invalid.
pub fn run_validator(
    validator_bin: &Path,
    input_path: &Path,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<std::result::Result<(), String>> {
    run_validator_with_group(validator_bin, input_path, None, cancel)
}

#[cfg(target_os = "linux")]
const LINUX_RUNNER_HELPER_CPP: &str = r#"
#include <cerrno>
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>

static volatile sig_atomic_t g_child_pid = 0;

static void on_term(int) {
    pid_t p = static_cast<pid_t>(g_child_pid);
    if (p > 0) {
        kill(-p, SIGKILL);
        kill(p, SIGKILL);
    }
}

static void set_lim(int resource, unsigned long long soft, unsigned long long hard) {
    struct rlimit lim;
    lim.rlim_cur = static_cast<rlim_t>(soft);
    lim.rlim_max = static_cast<rlim_t>(hard);
    setrlimit(resource, &lim);
}

int main(int argc, char* argv[]) {
    // Usage: helper <meta_path> <as_bytes> <fsize_bytes> <cpu_secs> <mem_bytes> <binary> [args...]
    if (argc < 7) return 2;
    const char* meta_path = argv[1];
    unsigned long long as_bytes = std::strtoull(argv[2], nullptr, 10);
    unsigned long long fsize_bytes = std::strtoull(argv[3], nullptr, 10);
    unsigned long long cpu_secs = std::strtoull(argv[4], nullptr, 10);
    unsigned long long mem_bytes = std::strtoull(argv[5], nullptr, 10);

    struct sigaction sa;
    std::memset(&sa, 0, sizeof(sa));
    sa.sa_handler = on_term;
    sigemptyset(&sa.sa_mask);
    sigaction(SIGTERM, &sa, nullptr);

    pid_t pid = fork();
    if (pid < 0) return 3;
    if (pid == 0) {
        prctl(PR_SET_PDEATHSIG, SIGKILL);
        setpgid(0, 0);
        if (as_bytes > 0) set_lim(RLIMIT_AS, as_bytes, as_bytes);
        if (fsize_bytes > 0) set_lim(RLIMIT_FSIZE, fsize_bytes, fsize_bytes);
        if (cpu_secs > 0) set_lim(RLIMIT_CPU, cpu_secs, cpu_secs + 1);
        struct rlimit cur_stack;
        if (getrlimit(RLIMIT_STACK, &cur_stack) == 0) {
            rlim_t desired = mem_bytes > 0 ? static_cast<rlim_t>(mem_bytes) : cur_stack.rlim_max;
            rlim_t new_soft = (cur_stack.rlim_max == RLIM_INFINITY)
                ? desired
                : (desired < cur_stack.rlim_max ? desired : cur_stack.rlim_max);
            if (new_soft > cur_stack.rlim_cur) {
                struct rlimit lim = { new_soft, cur_stack.rlim_max };
                setrlimit(RLIMIT_STACK, &lim);
            }
        }
        execv(argv[6], &argv[6]);
        _exit(127);
    }

    g_child_pid = pid;

    int status = 0;
    struct rusage ru;
    std::memset(&ru, 0, sizeof(ru));
    while (wait4(pid, &status, 0, &ru) < 0) {
        if (errno == EINTR) continue;
        return 4;
    }

    int exit_code = -1;
    int sig = 0;
    if (WIFEXITED(status)) {
        exit_code = WEXITSTATUS(status);
    } else if (WIFSIGNALED(status)) {
        sig = WTERMSIG(status);
    }

    unsigned long long user_us =
        static_cast<unsigned long long>(ru.ru_utime.tv_sec) * 1000000ULL +
        static_cast<unsigned long long>(ru.ru_utime.tv_usec);
    unsigned long long sys_us =
        static_cast<unsigned long long>(ru.ru_stime.tv_sec) * 1000000ULL +
        static_cast<unsigned long long>(ru.ru_stime.tv_usec);
    unsigned long long maxrss_kib = static_cast<unsigned long long>(ru.ru_maxrss);

    FILE* f = std::fopen(meta_path, "w");
    if (!f) return 5;
    std::fprintf(f, "%d %d %llu %llu %llu\n", exit_code, sig, user_us, sys_us, maxrss_kib);
    std::fclose(f);
    return 0;
}
"#;

#[cfg(target_os = "linux")]
type LinuxHelperKey = (Option<PathBuf>, Option<PathBuf>);

#[cfg(target_os = "linux")]
std::thread_local! {
    static LINUX_HELPER_CTX: std::cell::RefCell<LinuxHelperKey> = const {
        std::cell::RefCell::new((None, None))
    };
}

/// RAII guard restoring the thread-local Linux runner helper `(cxx_override, cache_dir)` context.
pub(crate) struct LinuxHelperContextGuard {
    #[cfg(target_os = "linux")]
    prev: LinuxHelperKey,
}

impl Drop for LinuxHelperContextGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        {
            let prev = std::mem::take(&mut self.prev);
            LINUX_HELPER_CTX.with(|cell| {
                *cell.borrow_mut() = prev;
            });
        }
    }
}

/// Sets the active `(cxx_override, cache_dir)` context for Linux runner helper resolution on the
/// current thread (and eagerly resolves/caches the helper once on Linux). No-op on non-Linux.
pub(crate) fn enter_linux_helper_context(
    cxx_override: Option<&Path>,
    cache_dir: Option<&Path>,
) -> LinuxHelperContextGuard {
    #[cfg(target_os = "linux")]
    {
        let next = (
            cxx_override.map(Path::to_path_buf),
            cache_dir.map(Path::to_path_buf),
        );
        let prev = LINUX_HELPER_CTX.with(|cell| std::mem::replace(&mut *cell.borrow_mut(), next));
        let _ = ensure_linux_runner_helper(cxx_override, cache_dir);
        LinuxHelperContextGuard { prev }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (cxx_override, cache_dir);
        LinuxHelperContextGuard {}
    }
}

/// Propagates `(cxx_override, cache_dir)` Linux helper context to worker threads of a private
/// rayon thread pool. No-op on non-Linux.
pub(crate) fn configure_pool_linux_helper_context(
    builder: rayon::ThreadPoolBuilder,
    cxx_override: Option<&Path>,
    cache_dir: Option<&Path>,
) -> rayon::ThreadPoolBuilder {
    #[cfg(target_os = "linux")]
    {
        let key: LinuxHelperKey = (
            cxx_override.map(Path::to_path_buf),
            cache_dir.map(Path::to_path_buf),
        );
        builder.start_handler(move |_| {
            LINUX_HELPER_CTX.with(|cell| {
                *cell.borrow_mut() = key.clone();
            });
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (cxx_override, cache_dir);
        builder
    }
}

#[cfg(target_os = "linux")]
fn get_or_build_linux_helper(
    cache: &Mutex<std::collections::HashMap<LinuxHelperKey, Option<PathBuf>>>,
    key: LinuxHelperKey,
    builder: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = guard.get(&key) {
        match entry {
            Some(path) if path.exists() => return Some(path.clone()),
            None => return None,
            Some(_) => {}
        }
    }
    let built = builder();
    guard.insert(key, built.clone());
    built
}

#[cfg(target_os = "linux")]
pub(crate) fn ensure_linux_runner_helper(
    cxx_override: Option<&Path>,
    cache_dir: Option<&Path>,
) -> Option<std::path::PathBuf> {
    static HELPER: std::sync::LazyLock<
        Mutex<std::collections::HashMap<LinuxHelperKey, Option<std::path::PathBuf>>>,
    > = std::sync::LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));
    let key = (
        cxx_override.map(Path::to_path_buf),
        cache_dir.map(Path::to_path_buf),
    );
    get_or_build_linux_helper(&HELPER, key, || {
        let compiler = crate::toolchain::resolve_active_compiler(cxx_override).ok()?;
        let cache = match cache_dir {
            Some(dir) => crate::cache::JudgeCache::open(dir).ok()?,
            None => crate::cache::JudgeCache::open_default().ok()?,
        };
        let testlib = crate::assets::ResolvedTestlib::Bundled {
            content_hash: String::new(),
        };
        let res = crate::toolchain::compile_cached(
            &cache,
            &compiler,
            crate::toolchain::SourceLanguage::Cpp {
                std: crate::toolchain::CppStd::Cpp20,
            },
            "xcpc-runner-helper",
            "<builtin:runner-helper>",
            LINUX_RUNNER_HELPER_CPP.as_bytes(),
            None,
            &testlib,
        )
        .ok()?;
        Some(res.binary_path)
    })
}

#[cfg(target_os = "linux")]
fn ensure_linux_runner_helper_for_current_context() -> Option<std::path::PathBuf> {
    let (cxx_override, cache_dir) = LINUX_HELPER_CTX.with(|cell| cell.borrow().clone());
    ensure_linux_runner_helper(cxx_override.as_deref(), cache_dir.as_deref())
}

#[cfg(any(unix, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UnixRlimits {
    mem_bytes: u64,
    as_limit_bytes: u64,
    fsize_bytes: u64,
    cpu_secs: u64,
}

#[cfg(any(unix, test))]
fn compute_unix_rlimits(limits: &RunLimits, is_macos: bool) -> UnixRlimits {
    // Virtual address space (RLIMIT_AS) gets headroom over RSS limit so C++ runtime
    // mappings don't cause false MLE, while ru_maxrss enforces the exact memory limit.
    // On macOS (especially Apple Silicon), `dyld` shared cache and virtual memory
    // reservations cause `RLIMIT_AS` to fail or abort normal programs; rely on `ru_maxrss`.
    // When `memory_limit_kib == 0`, disable `RLIMIT_AS` enforcement completely.
    let mem_bytes = limits.memory_limit_kib.saturating_mul(1024);
    let as_limit_bytes = if limits.memory_limit_kib == 0 || limits.disable_as_limit || is_macos {
        0
    } else {
        mem_bytes
            .saturating_mul(2)
            .max(mem_bytes.saturating_add(256 * 1024 * 1024))
    };
    let fsize_bytes = limits.fsize_limit_bytes;
    let cpu_secs = (limits.time_limit_ms / 1000).saturating_add(2);
    UnixRlimits {
        mem_bytes,
        as_limit_bytes,
        fsize_bytes,
        cpu_secs,
    }
}

#[cfg(unix)]
fn configure_unix_pre_exec(cmd: &mut Command, rlimits: UnixRlimits) {
    use std::os::unix::process::CommandExt;

    // SAFETY: setpgid, getrlimit, and setrlimit are async-signal-safe syscalls,
    // and all captured values are precomputed Copy integers.
    unsafe {
        cmd.pre_exec(move || {
            // Put child in its own process group so watchdog kill cleans up any grandchildren.
            let _ = libc::setpgid(0, 0);

            let set_lim = |resource, soft: u64, hard: u64| {
                let lim = libc::rlimit {
                    rlim_cur: soft as libc::rlim_t,
                    rlim_max: hard as libc::rlim_t,
                };
                let _ = libc::setrlimit(resource, &lim);
            };

            if rlimits.as_limit_bytes > 0 {
                set_lim(
                    libc::RLIMIT_AS,
                    rlimits.as_limit_bytes,
                    rlimits.as_limit_bytes,
                );
            }
            if rlimits.fsize_bytes > 0 {
                set_lim(libc::RLIMIT_FSIZE, rlimits.fsize_bytes, rlimits.fsize_bytes);
            }
            if rlimits.cpu_secs > 0 {
                set_lim(
                    libc::RLIMIT_CPU,
                    rlimits.cpu_secs,
                    rlimits.cpu_secs.saturating_add(1),
                );
            }
            // Raise stack soft limit up to hard limit (or memory limit) to avoid DFS stack overflow.
            let mut cur_stack = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            if libc::getrlimit(libc::RLIMIT_STACK, &mut cur_stack) == 0 {
                let desired = if rlimits.mem_bytes > 0 {
                    rlimits.mem_bytes as libc::rlim_t
                } else {
                    cur_stack.rlim_max
                };
                let new_soft = if cur_stack.rlim_max == libc::RLIM_INFINITY {
                    desired
                } else {
                    desired.min(cur_stack.rlim_max)
                };
                if new_soft > cur_stack.rlim_cur {
                    let lim = libc::rlimit {
                        rlim_cur: new_soft,
                        rlim_max: cur_stack.rlim_max,
                    };
                    let _ = libc::setrlimit(libc::RLIMIT_STACK, &lim);
                }
            }
            Ok(())
        });
    }
}

#[cfg(unix)]
fn run_process_unix(
    binary: &Path,
    args: &[String],
    stdin_path: Option<&Path>,
    stdout_path: Option<&Path>,
    limits: RunLimits,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<RunOutcome> {
    use std::io::Read;

    let rlimits = compute_unix_rlimits(&limits, cfg!(target_os = "macos"));

    // On Linux, spawning a child directly from a large parent (e.g. Desktop GUI with ~166 MB
    // RSS) leaks the parent's `mm->hiwater_rss` into the child's `wait4` `ru_maxrss` even
    // under `posix_spawn` (`CLONE_VM | CLONE_VFORK`). Running through a tiny ~2 MB helper
    // binary gives the target a clean `mm` before `execv` and accurate `ru_maxrss` + exact
    // pre-exec `setrlimit`.
    #[cfg(target_os = "linux")]
    let (mut cmd, meta_file) =
        if let Some(helper_bin) = ensure_linux_runner_helper_for_current_context() {
            let meta =
                tempfile::NamedTempFile::new().map_err(|e| io_err("create runner meta file", e))?;
            let mut c = Command::new(&helper_bin);
            c.arg(meta.path())
                .arg(rlimits.as_limit_bytes.to_string())
                .arg(rlimits.fsize_bytes.to_string())
                .arg(rlimits.cpu_secs.to_string())
                .arg(rlimits.mem_bytes.to_string())
                .arg(binary)
                .args(args);
            (c, Some(meta))
        } else {
            let mut c = Command::new(binary);
            c.args(args);
            configure_unix_pre_exec(&mut c, rlimits);
            (c, None)
        };

    #[cfg(not(target_os = "linux"))]
    let mut cmd = {
        let mut c = Command::new(binary);
        c.args(args);
        configure_unix_pre_exec(&mut c, rlimits);
        c
    };

    #[cfg(target_os = "linux")]
    let uses_linux_helper = meta_file.is_some();
    #[cfg(not(target_os = "linux"))]
    let uses_linux_helper = false;

    match stdin_path {
        Some(p) => {
            let f = File::open(p).map_err(|e| io_err(format!("open stdin {}", p.display()), e))?;
            cmd.stdin(Stdio::from(f));
        }
        None => {
            cmd.stdin(Stdio::null());
        }
    }

    match stdout_path {
        Some(p) => {
            let f =
                File::create(p).map_err(|e| io_err(format!("create stdout {}", p.display()), e))?;
            cmd.stdout(Stdio::from(f));
        }
        None => {
            cmd.stdout(Stdio::null());
        }
    }

    cmd.stderr(Stdio::piped());
    if limits.disable_as_limit {
        cmd.env(
            "ASAN_OPTIONS",
            "detect_leaks=0:halt_on_error=1:abort_on_error=0",
        )
        .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1");
    }

    let start = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| io_err(format!("spawn {}", binary.display()), e))?;
    // Drop `cmd` immediately so parent stdin/stdout `File` handles close on Windows
    // before the child finishes and before post-run CRLF normalization or checkers read it.
    drop(cmd);
    let pid = child.id() as libc::pid_t;

    // Drain stderr on a helper thread so the child never blocks on a full stderr pipe.
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut limited = (&mut pipe).take(64 * 1024);
            let _ = limited.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    // Watchdog thread to kill child on wall-clock timeout or cancellation.
    let finished = Arc::new(AtomicBool::new(false));
    let killed_by_wall = Arc::new(AtomicBool::new(false));
    let killed_by_cancel = Arc::new(AtomicBool::new(false));

    let wd_finished = Arc::clone(&finished);
    let wd_wall = Arc::clone(&killed_by_wall);
    let wd_cancel_hit = Arc::clone(&killed_by_cancel);
    let wd_cancel = cancel.cloned();
    let wall_limit = Duration::from_millis(limits.wall_limit_ms);

    let watchdog = std::thread::spawn(move || {
        let terminate_child = || unsafe {
            if uses_linux_helper {
                // SIGTERM tells helper's `on_term` to SIGKILL `-p` (child process group),
                // reap child rusage, and write `meta_file`. Escalate to SIGKILL after 200ms.
                let _ = libc::kill(pid, libc::SIGTERM);
                let term_start = Instant::now();
                while !wd_finished.load(Ordering::Acquire)
                    && term_start.elapsed() < Duration::from_millis(200)
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                if !wd_finished.load(Ordering::Acquire) {
                    let _ = libc::kill(pid, libc::SIGKILL);
                }
            } else {
                let _ = libc::kill(-pid, libc::SIGKILL);
                let _ = libc::kill(pid, libc::SIGKILL);
            }
        };
        while !wd_finished.load(Ordering::Acquire) {
            if let Some(ref c) = wd_cancel
                && c.load(Ordering::Relaxed)
            {
                wd_cancel_hit.store(true, Ordering::Release);
                terminate_child();
                return;
            }
            if start.elapsed() >= wall_limit {
                wd_wall.store(true, Ordering::Release);
                terminate_child();
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });

    // Reap child with wait4 to obtain exact rusage (CPU time + peak RSS).
    let mut status: libc::c_int = 0;
    let mut rusage: libc::rusage = unsafe { std::mem::zeroed() };
    let wait_ret = loop {
        let r = unsafe { libc::wait4(pid, &mut status, 0, &mut rusage) };
        if r == -1 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            finished.store(true, Ordering::Release);
            let _ = watchdog.join();
            return Err(io_err("wait4", err));
        }
        break r;
    };
    let _ = wait_ret;
    let wall_time_ms = start.elapsed().as_millis() as u64;
    finished.store(true, Ordering::Release);
    let _ = watchdog.join();

    // Forget child handle since we already reaped its PID via wait4.
    std::mem::forget(child);

    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if killed_by_cancel.load(Ordering::Acquire) {
        return Err(JudgeError::Cancelled);
    }

    // Parse isolated child metrics from helper meta file on Linux if available.
    #[cfg(target_os = "linux")]
    let helper_metrics: Option<(Option<i32>, Option<i32>, u64, u64)> =
        meta_file.as_ref().and_then(|mf| {
            let text = std::fs::read_to_string(mf.path()).ok()?;
            let mut parts = text.split_whitespace();
            let code: i32 = parts.next()?.parse().ok()?;
            let sig: i32 = parts.next()?.parse().ok()?;
            let user_us: u64 = parts.next()?.parse().ok()?;
            let sys_us: u64 = parts.next()?.parse().ok()?;
            let maxrss_kib: u64 = parts.next()?.parse().ok()?;
            let exit_code = (code >= 0).then_some(code);
            let signal = (sig > 0).then_some(sig);
            let cpu_ms = user_us.saturating_add(sys_us) / 1000;
            Some((exit_code, signal, cpu_ms, maxrss_kib))
        });
    #[cfg(not(target_os = "linux"))]
    let helper_metrics: Option<(Option<i32>, Option<i32>, u64, u64)> = None;

    let (exit_code, signal, cpu_time_ms, peak_memory_kib) = if let Some(m) = helper_metrics {
        m
    } else {
        let user_ms = (rusage.ru_utime.tv_sec as u64)
            .saturating_mul(1000)
            .saturating_add((rusage.ru_utime.tv_usec as u64) / 1000);
        let sys_ms = (rusage.ru_stime.tv_sec as u64)
            .saturating_mul(1000)
            .saturating_add((rusage.ru_stime.tv_usec as u64) / 1000);
        let cpu_ms = user_ms.saturating_add(sys_ms);

        // On Linux ru_maxrss is in KiB; on macOS it is in bytes.
        #[cfg(target_os = "macos")]
        let peak_kib = (rusage.ru_maxrss as u64) / 1024;
        #[cfg(not(target_os = "macos"))]
        let peak_kib = rusage.ru_maxrss as u64;

        let (ec, sig) = if libc::WIFEXITED(status) {
            (Some(libc::WEXITSTATUS(status)), None)
        } else if libc::WIFSIGNALED(status) {
            (None, Some(libc::WTERMSIG(status)))
        } else {
            (None, None)
        };
        (ec, sig, cpu_ms, peak_kib)
    };

    let is_bad_alloc = stderr.contains("std::bad_alloc") || stderr.contains("bad_alloc");

    let verdict = if killed_by_wall.load(Ordering::Acquire)
        || signal == Some(libc::SIGXCPU)
        || cpu_time_ms > limits.time_limit_ms
    {
        Verdict::TLE
    } else if (limits.memory_limit_kib > 0 && peak_memory_kib > limits.memory_limit_kib)
        || ((signal.is_some() || exit_code != Some(0)) && is_bad_alloc)
    {
        Verdict::MLE
    } else if signal.is_some() || exit_code != Some(0) {
        Verdict::RE
    } else {
        Verdict::AC
    };

    Ok(RunOutcome {
        verdict,
        exit_code,
        signal,
        cpu_time_ms,
        wall_time_ms,
        peak_memory_kib,
        stderr,
    })
}

#[cfg(windows)]
fn query_windows_peak_memory_kib(
    process_handle: windows_sys::Win32::Foundation::HANDLE,
    job_handle: windows_sys::Win32::Foundation::HANDLE,
) -> u64 {
    use windows_sys::Win32::System::JobObjects::{
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        QueryInformationJobObject,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };

    let mut peak_bytes: u64 = 0;
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(process_handle, &raw mut pmc, pmc.cb) != 0 {
            peak_bytes = peak_bytes.max(pmc.PeakWorkingSetSize as u64);
        }
        if !job_handle.is_null() {
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            let mut returned: u32 = 0;
            if QueryInformationJobObject(
                job_handle,
                JobObjectExtendedLimitInformation,
                (&raw mut info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                &raw mut returned,
            ) != 0
            {
                peak_bytes = peak_bytes.max(info.PeakProcessMemoryUsed as u64);
            }
        }
    }
    peak_bytes / 1024
}

#[cfg(windows)]
fn run_process_windows(
    binary: &Path,
    args: &[String],
    stdin_path: Option<&Path>,
    stdout_path: Option<&Path>,
    limits: RunLimits,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<RunOutcome> {
    use std::io::Read;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetProcessTimes;

    let binary_arg = normalize_cli_path(binary);
    let mut cmd = Command::new(&binary_arg);
    configure_no_window(&mut cmd);
    for arg in args {
        cmd.arg(xcpc_storage::strip_verbatim_prefix(Path::new(arg)));
    }

    match stdin_path {
        Some(p) => {
            let f = File::open(p).map_err(|e| io_err(format!("open stdin {}", p.display()), e))?;
            cmd.stdin(Stdio::from(f));
        }
        None => {
            cmd.stdin(Stdio::null());
        }
    }
    match stdout_path {
        Some(p) => {
            let f =
                File::create(p).map_err(|e| io_err(format!("create stdout {}", p.display()), e))?;
            cmd.stdout(Stdio::from(f));
        }
        None => {
            cmd.stdout(Stdio::null());
        }
    }
    cmd.stderr(Stdio::piped());
    if limits.disable_as_limit {
        cmd.env(
            "ASAN_OPTIONS",
            "detect_leaks=0:halt_on_error=1:abort_on_error=0",
        )
        .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1");
    }

    let start = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| io_err(format!("spawn {}", binary.display()), e))?;
    // Drop `cmd` immediately so parent stdin/stdout `File` handles close on Windows
    // before the child finishes and before post-run CRLF normalization or checkers read it.
    drop(cmd);

    // Attach to a Job Object (RAII) to enforce process-tree cleanup and memory limit.
    let job = WindowsJobObject::create(limits.memory_limit_kib)
        .filter(|j| j.assign(child.as_raw_handle() as _));

    let stderr_handle = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut limited = (&mut pipe).take(64 * 1024);
            let _ = limited.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    let wall_limit = Duration::from_millis(limits.wall_limit_ms);
    let mut killed_by_wall = false;
    let mut killed_by_cancel = false;

    let status = loop {
        if let Some(flag) = cancel
            && flag.load(Ordering::Relaxed)
        {
            let _ = child.kill();
            killed_by_cancel = true;
            break child.wait().map_err(|e| io_err("wait", e))?;
        }
        if let Some(s) = child.try_wait().map_err(|e| io_err("try_wait", e))? {
            break s;
        }
        if start.elapsed() >= wall_limit {
            let _ = child.kill();
            killed_by_wall = true;
            break child.wait().map_err(|e| io_err("wait", e))?;
        }
        std::thread::sleep(Duration::from_millis(10));
    };

    let wall_time_ms = start.elapsed().as_millis() as u64;

    let mut creation: FILETIME = unsafe { std::mem::zeroed() };
    let mut exit_ft: FILETIME = unsafe { std::mem::zeroed() };
    let mut kernel: FILETIME = unsafe { std::mem::zeroed() };
    let mut user: FILETIME = unsafe { std::mem::zeroed() };
    let cpu_time_ms = unsafe {
        if GetProcessTimes(
            child.as_raw_handle() as _,
            &mut creation,
            &mut exit_ft,
            &mut kernel,
            &mut user,
        ) != 0
        {
            let ft_to_ms = |ft: FILETIME| -> u64 {
                let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
                ticks / 10_000
            };
            ft_to_ms(kernel).saturating_add(ft_to_ms(user))
        } else {
            wall_time_ms
        }
    };

    let peak_memory_kib = query_windows_peak_memory_kib(
        child.as_raw_handle() as _,
        job.as_ref()
            .map_or(std::ptr::null_mut(), WindowsJobObject::raw),
    );
    drop(job);

    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if killed_by_cancel {
        return Err(JudgeError::Cancelled);
    }

    if let Some(out_path) = stdout_path {
        normalize_windows_crlf_file(out_path);
    }

    let exit_code = status.code();
    let is_bad_alloc = stderr.contains("std::bad_alloc") || stderr.contains("bad_alloc");
    // Windows NTSTATUS STATUS_NO_MEMORY (0xC0000017) when Job Object denies allocation.
    let is_win_oom = exit_code == Some(0xC000_0017_u32 as i32);
    let verdict = if killed_by_wall || cpu_time_ms > limits.time_limit_ms {
        Verdict::TLE
    } else if (limits.memory_limit_kib > 0 && peak_memory_kib > limits.memory_limit_kib)
        || (exit_code != Some(0) && (is_bad_alloc || is_win_oom))
    {
        Verdict::MLE
    } else if exit_code != Some(0) {
        Verdict::RE
    } else {
        Verdict::AC
    };

    Ok(RunOutcome {
        verdict,
        exit_code,
        signal: None,
        cpu_time_ms,
        wall_time_ms,
        peak_memory_kib,
        stderr,
    })
}

/// Outcome of an interactive (or multi-run interactive) execution.
#[derive(Debug, Clone, PartialEq)]
pub struct InteractiveOutcome {
    pub verdict: Verdict,
    pub score_ratio: f64,
    pub cpu_time_ms: u64,
    pub wall_time_ms: u64,
    pub peak_memory_kib: u64,
    pub checker_message: String,
    pub stderr: String,
    pub transcript: InteractionTranscript,
}

const TRANSCRIPT_HEAD_LIMIT: usize = 30;
const TRANSCRIPT_TAIL_LIMIT: usize = 30;
const TRANSCRIPT_MAX_ENTRY_CHARS: usize = 512;

#[derive(Debug, Default)]
struct TranscriptRecorder {
    head: Vec<TranscriptEntry>,
    tail: VecDeque<TranscriptEntry>,
    omitted_entries: usize,
    total_entries: usize,
    total_bytes_i2s: u64,
    total_bytes_s2i: u64,
    truncated: bool,
}

impl TranscriptRecorder {
    fn add_bytes(&mut self, dir: TranscriptDirection, n: u64) {
        match dir {
            TranscriptDirection::InteractorToSolution => {
                self.total_bytes_i2s = self.total_bytes_i2s.saturating_add(n);
            }
            TranscriptDirection::SolutionToInteractor => {
                self.total_bytes_s2i = self.total_bytes_s2i.saturating_add(n);
            }
        }
    }

    fn push_line(&mut self, dir: TranscriptDirection, raw: &str, run: Option<u32>) {
        let trimmed_cr = raw.strip_suffix('\r').unwrap_or(raw);
        let text = if trimmed_cr.chars().count() > TRANSCRIPT_MAX_ENTRY_CHARS {
            self.truncated = true;
            let prefix: String = trimmed_cr
                .chars()
                .take(TRANSCRIPT_MAX_ENTRY_CHARS)
                .collect();
            let extra = trimmed_cr.chars().count() - TRANSCRIPT_MAX_ENTRY_CHARS;
            format!("{prefix}… (+{extra} chars)")
        } else {
            trimmed_cr.to_owned()
        };
        self.total_entries += 1;
        let entry = TranscriptEntry {
            direction: dir,
            text,
            run,
        };
        if self.head.len() < TRANSCRIPT_HEAD_LIMIT {
            self.head.push(entry);
        } else {
            if self.tail.len() >= TRANSCRIPT_TAIL_LIMIT {
                self.tail.pop_front();
                self.omitted_entries += 1;
                self.truncated = true;
            }
            self.tail.push_back(entry);
        }
    }

    fn merge_from(&mut self, other: &InteractionTranscript) {
        self.total_bytes_i2s = self.total_bytes_i2s.saturating_add(other.total_bytes_i2s);
        self.total_bytes_s2i = self.total_bytes_s2i.saturating_add(other.total_bytes_s2i);
        if other.truncated {
            self.truncated = true;
        }
        for e in &other.head {
            self.push_entry(e.clone());
        }
        self.omitted_entries += other.omitted_entries;
        self.total_entries += other.omitted_entries;
        if other.omitted_entries > 0 {
            self.truncated = true;
        }
        for e in &other.tail {
            self.push_entry(e.clone());
        }
    }

    fn push_entry(&mut self, entry: TranscriptEntry) {
        self.total_entries += 1;
        if self.head.len() < TRANSCRIPT_HEAD_LIMIT {
            self.head.push(entry);
        } else {
            if self.tail.len() >= TRANSCRIPT_TAIL_LIMIT {
                self.tail.pop_front();
                self.omitted_entries += 1;
                self.truncated = true;
            }
            self.tail.push_back(entry);
        }
    }

    fn finish(self, interactor_message: String) -> InteractionTranscript {
        InteractionTranscript {
            head: self.head,
            tail: self.tail.into_iter().collect(),
            omitted_entries: self.omitted_entries,
            total_entries: self.total_entries,
            total_bytes_i2s: self.total_bytes_i2s,
            total_bytes_s2i: self.total_bytes_s2i,
            truncated: self.truncated,
            interactor_message,
        }
    }
}

fn spawn_pipe_proxy<R, W>(
    mut reader: R,
    mut writer: W,
    direction: TranscriptDirection,
    run: Option<u32>,
    recorder: Arc<Mutex<TranscriptRecorder>>,
    start: Instant,
    last_activity_ms: Arc<AtomicU64>,
) -> std::thread::JoinHandle<()>
where
    R: Read + Send + 'static,
    W: Write + Send + 'static,
{
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        let mut line_buf: Vec<u8> = Vec::new();
        let mut peer_closed = false;

        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => break,
            };
            let chunk = &buf[..n];
            if !peer_closed {
                if writer.write_all(chunk).is_err() || writer.flush().is_err() {
                    peer_closed = true;
                } else {
                    let elapsed = start.elapsed().as_millis() as u64;
                    last_activity_ms.store(elapsed, Ordering::Relaxed);
                }
            }

            if let Ok(mut rec) = recorder.lock() {
                rec.add_bytes(direction, n as u64);
                for &b in chunk {
                    if b == b'\n' {
                        let s = String::from_utf8_lossy(&line_buf);
                        rec.push_line(direction, &s, run);
                        line_buf.clear();
                    } else if line_buf.len() < TRANSCRIPT_MAX_ENTRY_CHARS * 4 {
                        line_buf.push(b);
                    }
                }
            }
        }

        if !line_buf.is_empty()
            && let Ok(mut rec) = recorder.lock()
        {
            let s = String::from_utf8_lossy(&line_buf);
            rec.push_line(direction, &s, run);
        }
        drop(writer);
    })
}

/// Runs a single interactive pass connecting `interactor_bin <input_path> <tout_path>` and
/// `solution_bin` via two controlled proxy pipes, recording a bounded transcript and
/// distinguishing CPU `TLE` from deadlock/idleness `ILE`.
pub fn run_interactive(
    interactor_bin: &Path,
    solution_bin: &Path,
    input_path: &Path,
    tout_path: &Path,
    limits: RunLimits,
    run_index: Option<u32>,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<InteractiveOutcome> {
    if let Some(flag) = cancel
        && flag.load(Ordering::Relaxed)
    {
        return Err(JudgeError::Cancelled);
    }

    #[cfg(unix)]
    {
        run_interactive_unix(
            interactor_bin,
            solution_bin,
            input_path,
            tout_path,
            limits,
            run_index,
            cancel,
        )
    }
    #[cfg(windows)]
    {
        run_interactive_windows(
            interactor_bin,
            solution_bin,
            input_path,
            tout_path,
            limits,
            run_index,
            cancel,
        )
    }
}

#[cfg(unix)]
fn run_interactive_unix(
    interactor_bin: &Path,
    solution_bin: &Path,
    input_path: &Path,
    tout_path: &Path,
    limits: RunLimits,
    run_index: Option<u32>,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<InteractiveOutcome> {
    let rlimits = compute_unix_rlimits(&limits, cfg!(target_os = "macos"));

    // Spawn interactor: `interactor <input_path> <tout_path>`.
    let mut inter_cmd = Command::new(interactor_bin);
    inter_cmd
        .arg(input_path)
        .arg(tout_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if limits.disable_as_limit {
        inter_cmd
            .env(
                "ASAN_OPTIONS",
                "detect_leaks=0:halt_on_error=1:abort_on_error=0",
            )
            .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1");
    }

    // Spawn solution (via Linux runner helper when available for exact rusage + rlimits).
    #[cfg(target_os = "linux")]
    let (mut sol_cmd, meta_file) =
        if let Some(helper_bin) = ensure_linux_runner_helper_for_current_context() {
            let meta =
                tempfile::NamedTempFile::new().map_err(|e| io_err("create runner meta file", e))?;
            let mut c = Command::new(&helper_bin);
            c.arg(meta.path())
                .arg(rlimits.as_limit_bytes.to_string())
                .arg(rlimits.fsize_bytes.to_string())
                .arg(rlimits.cpu_secs.to_string())
                .arg(rlimits.mem_bytes.to_string())
                .arg(solution_bin);
            (c, Some(meta))
        } else {
            let mut c = Command::new(solution_bin);
            configure_unix_pre_exec(&mut c, rlimits);
            (c, None)
        };
    #[cfg(not(target_os = "linux"))]
    let mut sol_cmd = {
        let mut c = Command::new(solution_bin);
        configure_unix_pre_exec(&mut c, rlimits);
        c
    };

    #[cfg(target_os = "linux")]
    let uses_linux_helper = meta_file.is_some();
    #[cfg(not(target_os = "linux"))]
    let uses_linux_helper = false;

    sol_cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if limits.disable_as_limit {
        sol_cmd
            .env(
                "ASAN_OPTIONS",
                "detect_leaks=0:halt_on_error=1:abort_on_error=0",
            )
            .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1");
    }

    let start = Instant::now();
    let mut inter_child = inter_cmd
        .spawn()
        .map_err(|e| io_err(format!("spawn interactor {}", interactor_bin.display()), e))?;
    let mut sol_child = sol_cmd
        .spawn()
        .map_err(|e| io_err(format!("spawn solution {}", solution_bin.display()), e))?;

    let inter_pid = inter_child.id() as libc::pid_t;
    let sol_pid = sol_child.id() as libc::pid_t;

    let inter_stdin = inter_child.stdin.take().unwrap();
    let inter_stdout = inter_child.stdout.take().unwrap();
    let inter_stderr = inter_child.stderr.take().unwrap();

    let sol_stdin = sol_child.stdin.take().unwrap();
    let sol_stdout = sol_child.stdout.take().unwrap();
    let sol_stderr = sol_child.stderr.take().unwrap();

    let recorder = Arc::new(Mutex::new(TranscriptRecorder::default()));
    let last_activity_ms = Arc::new(AtomicU64::new(0));

    let i2s_handle = spawn_pipe_proxy(
        inter_stdout,
        sol_stdin,
        TranscriptDirection::InteractorToSolution,
        run_index,
        Arc::clone(&recorder),
        start,
        Arc::clone(&last_activity_ms),
    );
    let s2i_handle = spawn_pipe_proxy(
        sol_stdout,
        inter_stdin,
        TranscriptDirection::SolutionToInteractor,
        run_index,
        Arc::clone(&recorder),
        start,
        Arc::clone(&last_activity_ms),
    );

    let sol_stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = sol_stderr.take(64 * 1024);
        let _ = limited.read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });
    let inter_stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = inter_stderr.take(64 * 1024);
        let _ = limited.read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });

    let idle_limit_ms = interactive_idle_limit_ms(&limits);
    let wall_limit_ms = limits.wall_limit_ms;

    let terminate_sol = |pid: libc::pid_t| unsafe {
        if uses_linux_helper {
            // SIGTERM tells helper to SIGKILL child, reap rusage, write meta_file, and exit.
            let _ = libc::kill(pid, libc::SIGTERM);
        } else {
            let _ = libc::kill(-pid, libc::SIGKILL);
            let _ = libc::kill(pid, libc::SIGKILL);
        }
    };
    let force_kill_sol = |pid: libc::pid_t| unsafe {
        if !uses_linux_helper {
            let _ = libc::kill(-pid, libc::SIGKILL);
        }
        let _ = libc::kill(pid, libc::SIGKILL);
    };
    let force_kill = |pid: libc::pid_t| unsafe {
        let _ = libc::kill(pid, libc::SIGKILL);
    };

    let mut sol_exited: Option<(libc::c_int, libc::rusage)> = None;
    let mut inter_exited: Option<libc::c_int> = None;
    let mut inter_exited_at: Option<Instant> = None;
    let mut sol_exited_at: Option<Instant> = None;
    let mut killed_by_cancel = false;
    let mut killed_by_timeout = false;
    let mut killed_sol_after_inter = false;
    let mut term_sent_at: Option<Instant> = None;

    loop {
        // Non-blocking reap of solution.
        if sol_exited.is_none() {
            let mut st: libc::c_int = 0;
            let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
            let r = unsafe { libc::wait4(sol_pid, &mut st, libc::WNOHANG, &mut ru) };
            if r == sol_pid {
                sol_exited = Some((st, ru));
                sol_exited_at = Some(Instant::now());
            }
        }
        // Non-blocking reap of interactor.
        if inter_exited.is_none() {
            let mut st: libc::c_int = 0;
            let r = unsafe { libc::waitpid(inter_pid, &mut st, libc::WNOHANG) };
            if r == inter_pid {
                inter_exited = Some(st);
                inter_exited_at = Some(Instant::now());
            }
        }

        if sol_exited.is_some() && inter_exited.is_some() {
            break;
        }

        // Check cancellation.
        if !killed_by_cancel
            && let Some(flag) = cancel
            && flag.load(Ordering::Relaxed)
        {
            killed_by_cancel = true;
            if sol_exited.is_none() {
                terminate_sol(sol_pid);
            }
            if inter_exited.is_none() {
                force_kill(inter_pid);
            }
            term_sent_at = Some(Instant::now());
        }

        // Check wall-clock / idleness limit only while both processes are still running;
        // once either exits, the bounded EOF grace periods below take over without setting ILE.
        let elapsed_ms = start.elapsed().as_millis() as u64;
        let idle_ms = elapsed_ms.saturating_sub(last_activity_ms.load(Ordering::Relaxed));
        if !killed_by_timeout
            && !killed_by_cancel
            && sol_exited.is_none()
            && inter_exited.is_none()
            && (elapsed_ms >= wall_limit_ms || idle_ms >= idle_limit_ms)
        {
            killed_by_timeout = true;
            if sol_exited.is_none() {
                terminate_sol(sol_pid);
            }
            if inter_exited.is_none() {
                force_kill(inter_pid);
            }
            term_sent_at = Some(Instant::now());
        }

        // If interactor finished first, give solution a brief grace period to observe EOF and exit.
        if let Some(t_inter) = inter_exited_at
            && sol_exited.is_none()
            && !killed_sol_after_inter
            && t_inter.elapsed() >= Duration::from_millis(500)
        {
            killed_sol_after_inter = true;
            terminate_sol(sol_pid);
            term_sent_at = Some(Instant::now());
        }

        // If solution finished first, give interactor a brief grace period to observe EOF and exit.
        if let Some(t_sol) = sol_exited_at
            && inter_exited.is_none()
            && t_sol.elapsed() >= Duration::from_millis(1000)
        {
            force_kill(inter_pid);
        }

        // Escalate SIGTERM -> SIGKILL if helper did not exit within 200ms.
        if let Some(t_term) = term_sent_at
            && t_term.elapsed() >= Duration::from_millis(200)
        {
            if sol_exited.is_none() {
                force_kill_sol(sol_pid);
            }
            if inter_exited.is_none() {
                force_kill(inter_pid);
            }
        }

        std::thread::sleep(Duration::from_millis(5));
    }

    let wall_time_ms = start.elapsed().as_millis() as u64;
    // Forget Child handles since we already reaped both PIDs via wait4/waitpid.
    std::mem::forget(sol_child);
    std::mem::forget(inter_child);

    let _ = i2s_handle.join();
    let _ = s2i_handle.join();
    let sol_stderr = sol_stderr_handle.join().unwrap_or_default();
    let inter_stderr = inter_stderr_handle.join().unwrap_or_default();

    if killed_by_cancel {
        return Err(JudgeError::Cancelled);
    }

    let (sol_status, sol_rusage) = sol_exited.unwrap();
    let inter_status = inter_exited.unwrap();

    #[cfg(target_os = "linux")]
    let helper_metrics: Option<(Option<i32>, Option<i32>, u64, u64)> =
        meta_file.as_ref().and_then(|mf| {
            let text = std::fs::read_to_string(mf.path()).ok()?;
            let mut parts = text.split_whitespace();
            let code: i32 = parts.next()?.parse().ok()?;
            let sig: i32 = parts.next()?.parse().ok()?;
            let user_us: u64 = parts.next()?.parse().ok()?;
            let sys_us: u64 = parts.next()?.parse().ok()?;
            let maxrss_kib: u64 = parts.next()?.parse().ok()?;
            let exit_code = (code >= 0).then_some(code);
            let signal = (sig > 0).then_some(sig);
            let cpu_ms = user_us.saturating_add(sys_us) / 1000;
            Some((exit_code, signal, cpu_ms, maxrss_kib))
        });
    #[cfg(not(target_os = "linux"))]
    let helper_metrics: Option<(Option<i32>, Option<i32>, u64, u64)> = None;

    let (sol_exit, sol_signal, cpu_time_ms, peak_memory_kib) = if let Some(m) = helper_metrics {
        m
    } else {
        let user_ms = (sol_rusage.ru_utime.tv_sec as u64)
            .saturating_mul(1000)
            .saturating_add((sol_rusage.ru_utime.tv_usec as u64) / 1000);
        let sys_ms = (sol_rusage.ru_stime.tv_sec as u64)
            .saturating_mul(1000)
            .saturating_add((sol_rusage.ru_stime.tv_usec as u64) / 1000);
        #[cfg(target_os = "macos")]
        let peak_kib = (sol_rusage.ru_maxrss as u64) / 1024;
        #[cfg(not(target_os = "macos"))]
        let peak_kib = sol_rusage.ru_maxrss as u64;
        let (ec, sig) = if libc::WIFEXITED(sol_status) {
            (Some(libc::WEXITSTATUS(sol_status)), None)
        } else if libc::WIFSIGNALED(sol_status) {
            (None, Some(libc::WTERMSIG(sol_status)))
        } else {
            (None, None)
        };
        (ec, sig, user_ms.saturating_add(sys_ms), peak_kib)
    };

    let inter_exit = if libc::WIFEXITED(inter_status) {
        Some(libc::WEXITSTATUS(inter_status))
    } else {
        None
    };

    let inter_outcome = parse_testlib_verdict(inter_exit, &inter_stderr);
    let is_bad_alloc = sol_stderr.contains("std::bad_alloc") || sol_stderr.contains("bad_alloc");

    let (verdict, score_ratio, checker_message) = if sol_signal == Some(libc::SIGXCPU)
        || cpu_time_ms > limits.time_limit_ms
    {
        (
            Verdict::TLE,
            0.0,
            format!(
                "CPU 用时 {}ms，超过时限 {}ms",
                cpu_time_ms, limits.time_limit_ms
            ),
        )
    } else if killed_by_timeout {
        (
            Verdict::ILE,
            0.0,
            format!(
                "卡住了：CPU 只用了 {}ms，等待了 {}ms。检查是否刷新了输出，或双方是否都在等对方",
                cpu_time_ms, wall_time_ms
            ),
        )
    } else if (limits.memory_limit_kib > 0 && peak_memory_kib > limits.memory_limit_kib)
        || ((sol_signal.is_some() || sol_exit != Some(0)) && is_bad_alloc)
    {
        (Verdict::MLE, 0.0, "内存超过限制".to_owned())
    } else {
        let sol_crashed = !killed_sol_after_inter
            && sol_signal != Some(libc::SIGPIPE)
            && (sol_signal.is_some() || sol_exit != Some(0));
        if sol_crashed && inter_outcome.verdict == Verdict::AC {
            (Verdict::RE, 0.0, "解法异常退出".to_owned())
        } else if sol_crashed
            && matches!(inter_outcome.verdict, Verdict::WA | Verdict::PE)
            && sol_signal.is_some()
        {
            // Solution crashed with a fatal signal (e.g. SIGSEGV/SIGABRT) causing EOF in interactor.
            (
                Verdict::RE,
                0.0,
                format!("解法崩溃（信号 {:?}）", sol_signal),
            )
        } else {
            (
                inter_outcome.verdict,
                inter_outcome.score_ratio,
                inter_outcome.message,
            )
        }
    };

    let transcript = Arc::try_unwrap(recorder)
        .ok()
        .and_then(|m| m.into_inner().ok())
        .unwrap_or_default()
        .finish(checker_message.clone());

    Ok(InteractiveOutcome {
        verdict,
        score_ratio,
        cpu_time_ms,
        wall_time_ms,
        peak_memory_kib,
        checker_message,
        stderr: sol_stderr,
        transcript,
    })
}

#[cfg(any(windows, test))]
fn is_windows_fatal_ntstatus(exit_code: Option<i32>) -> bool {
    let Some(code) = exit_code else {
        return false;
    };
    let u = code as u32;
    (u & 0xF000_0000) == 0xC000_0000 || u == 0x8000_0003
}

#[cfg(any(windows, test))]
#[allow(clippy::too_many_arguments)]
fn classify_windows_interactive_verdict(
    sol_exit: Option<i32>,
    cpu_time_ms: u64,
    peak_memory_kib: u64,
    limits: &RunLimits,
    killed_by_timeout: bool,
    killed_sol_after_inter: bool,
    sol_stderr: &str,
    inter_outcome: CheckerOutcome,
) -> (Verdict, f64, String) {
    let is_bad_alloc = sol_stderr.contains("std::bad_alloc") || sol_stderr.contains("bad_alloc");
    let is_win_oom = sol_exit == Some(0xC000_0017_u32 as i32);

    if cpu_time_ms > limits.time_limit_ms {
        (Verdict::TLE, 0.0, "超过时限".to_owned())
    } else if (limits.memory_limit_kib > 0 && peak_memory_kib > limits.memory_limit_kib)
        || (sol_exit != Some(0) && (is_bad_alloc || is_win_oom))
    {
        (Verdict::MLE, 0.0, "超出空间限制".to_owned())
    } else if killed_by_timeout {
        (
            Verdict::ILE,
            0.0,
            "卡住了：等待超时，检查是否刷新了输出".to_owned(),
        )
    } else {
        let sol_crashed = !killed_sol_after_inter && sol_exit != Some(0);
        if sol_crashed && inter_outcome.verdict == Verdict::AC {
            (Verdict::RE, 0.0, "解法异常退出".to_owned())
        } else if sol_crashed
            && matches!(inter_outcome.verdict, Verdict::WA | Verdict::PE)
            && is_windows_fatal_ntstatus(sol_exit)
        {
            let code = sol_exit.unwrap_or_default() as u32;
            (Verdict::RE, 0.0, format!("解法崩溃（异常码 0x{code:08X}）"))
        } else {
            (
                inter_outcome.verdict,
                inter_outcome.score_ratio,
                inter_outcome.message,
            )
        }
    }
}

#[cfg(windows)]
struct WindowsJobObject(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl WindowsJobObject {
    fn create(memory_limit_kib: u64) -> Option<Self> {
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };

        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return None;
        }
        let job = Self(handle);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if memory_limit_kib > 0 {
            let mem_bytes = (memory_limit_kib as usize).saturating_mul(1024);
            let hard_cap = mem_bytes
                .saturating_mul(2)
                .max(mem_bytes.saturating_add(256 * 1024 * 1024));
            info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PROCESS_MEMORY;
            info.ProcessMemoryLimit = hard_cap;
        }
        let ok = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return None;
        }
        Some(job)
    }

    fn assign(&self, process_handle: windows_sys::Win32::Foundation::HANDLE) -> bool {
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        unsafe { AssignProcessToJobObject(self.0, process_handle) != 0 }
    }

    fn raw(&self) -> windows_sys::Win32::Foundation::HANDLE {
        self.0
    }
}

#[cfg(windows)]
impl Drop for WindowsJobObject {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
            self.0 = std::ptr::null_mut();
        }
    }
}

#[cfg(windows)]
fn run_interactive_windows(
    interactor_bin: &Path,
    solution_bin: &Path,
    input_path: &Path,
    tout_path: &Path,
    limits: RunLimits,
    run_index: Option<u32>,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<InteractiveOutcome> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetProcessTimes;

    let interactor_arg = normalize_cli_path(interactor_bin);
    let input_arg = normalize_cli_path(input_path);
    let tout_arg = normalize_cli_path(tout_path);
    let mut inter_cmd = Command::new(&interactor_arg);
    configure_no_window(&mut inter_cmd);
    inter_cmd
        .arg(&input_arg)
        .arg(&tout_arg)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if limits.disable_as_limit {
        inter_cmd
            .env(
                "ASAN_OPTIONS",
                "detect_leaks=0:halt_on_error=1:abort_on_error=0",
            )
            .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1");
    }

    let solution_arg = normalize_cli_path(solution_bin);
    let mut sol_cmd = Command::new(&solution_arg);
    configure_no_window(&mut sol_cmd);
    sol_cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if limits.disable_as_limit {
        sol_cmd
            .env(
                "ASAN_OPTIONS",
                "detect_leaks=0:halt_on_error=1:abort_on_error=0",
            )
            .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1");
    }

    let start = Instant::now();
    let mut inter_child = inter_cmd
        .spawn()
        .map_err(|e| io_err(format!("spawn interactor {}", interactor_bin.display()), e))?;
    let inter_job =
        WindowsJobObject::create(0).filter(|job| job.assign(inter_child.as_raw_handle() as _));

    let mut sol_child = sol_cmd
        .spawn()
        .map_err(|e| io_err(format!("spawn solution {}", solution_bin.display()), e))?;
    let sol_job = WindowsJobObject::create(limits.memory_limit_kib)
        .filter(|job| job.assign(sol_child.as_raw_handle() as _));

    let inter_stdin = inter_child.stdin.take().unwrap();
    let inter_stdout = inter_child.stdout.take().unwrap();
    let inter_stderr = inter_child.stderr.take().unwrap();

    let sol_stdin = sol_child.stdin.take().unwrap();
    let sol_stdout = sol_child.stdout.take().unwrap();
    let sol_stderr = sol_child.stderr.take().unwrap();

    let recorder = Arc::new(Mutex::new(TranscriptRecorder::default()));
    let last_activity_ms = Arc::new(AtomicU64::new(0));

    let i2s_handle = spawn_pipe_proxy(
        inter_stdout,
        sol_stdin,
        TranscriptDirection::InteractorToSolution,
        run_index,
        Arc::clone(&recorder),
        start,
        Arc::clone(&last_activity_ms),
    );
    let s2i_handle = spawn_pipe_proxy(
        sol_stdout,
        inter_stdin,
        TranscriptDirection::SolutionToInteractor,
        run_index,
        Arc::clone(&recorder),
        start,
        Arc::clone(&last_activity_ms),
    );
    let sol_stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = sol_stderr.take(64 * 1024);
        let _ = limited.read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });
    let inter_stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = inter_stderr.take(64 * 1024);
        let _ = limited.read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });

    let idle_limit_ms = interactive_idle_limit_ms(&limits);
    let wall_limit_ms = limits.wall_limit_ms;

    let mut sol_status = None;
    let mut inter_status = None;
    let mut inter_exited_at: Option<Instant> = None;
    let mut sol_exited_at: Option<Instant> = None;
    let mut killed_by_cancel = false;
    let mut killed_by_timeout = false;
    let mut killed_sol_after_inter = false;
    let mut killed_inter_after_sol = false;

    loop {
        if sol_status.is_none() {
            sol_status = sol_child
                .try_wait()
                .map_err(|e| io_err("try_wait sol", e))?;
            if sol_status.is_some() {
                sol_exited_at = Some(Instant::now());
            }
        }
        if inter_status.is_none() {
            inter_status = inter_child
                .try_wait()
                .map_err(|e| io_err("try_wait interactor", e))?;
            if inter_status.is_some() {
                inter_exited_at = Some(Instant::now());
            }
        }
        if sol_status.is_some() && inter_status.is_some() {
            break;
        }
        if !killed_by_cancel
            && let Some(flag) = cancel
            && flag.load(Ordering::Relaxed)
        {
            killed_by_cancel = true;
            let _ = sol_child.kill();
            let _ = inter_child.kill();
            break;
        }
        // Check wall-clock / idleness limit only while both processes are still running;
        // once either exits, the bounded EOF grace periods below take over without setting ILE.
        let elapsed_ms = start.elapsed().as_millis() as u64;
        let idle_ms = elapsed_ms.saturating_sub(last_activity_ms.load(Ordering::Relaxed));
        if !killed_by_timeout
            && !killed_by_cancel
            && sol_status.is_none()
            && inter_status.is_none()
            && (elapsed_ms >= wall_limit_ms || idle_ms >= idle_limit_ms)
        {
            killed_by_timeout = true;
            let _ = sol_child.kill();
            let _ = inter_child.kill();
            break;
        }

        // If interactor finished first, give solution a brief grace period to observe EOF and exit.
        if let Some(t_inter) = inter_exited_at
            && sol_status.is_none()
            && !killed_sol_after_inter
            && t_inter.elapsed() >= Duration::from_millis(500)
        {
            killed_sol_after_inter = true;
            let _ = sol_child.kill();
        }

        // If solution finished first, give interactor a brief grace period to observe EOF and exit.
        if let Some(t_sol) = sol_exited_at
            && inter_status.is_none()
            && !killed_inter_after_sol
            && t_sol.elapsed() >= Duration::from_millis(1000)
        {
            killed_inter_after_sol = true;
            let _ = inter_child.kill();
        }

        std::thread::sleep(Duration::from_millis(10));
    }

    let sol_status = match sol_status {
        Some(s) => s,
        None => sol_child.wait().map_err(|e| io_err("wait sol", e))?,
    };
    let inter_status = match inter_status {
        Some(s) => s,
        None => inter_child
            .wait()
            .map_err(|e| io_err("wait interactor", e))?,
    };
    let wall_time_ms = start.elapsed().as_millis() as u64;

    let mut creation: FILETIME = unsafe { std::mem::zeroed() };
    let mut exit_ft: FILETIME = unsafe { std::mem::zeroed() };
    let mut kernel: FILETIME = unsafe { std::mem::zeroed() };
    let mut user: FILETIME = unsafe { std::mem::zeroed() };
    let cpu_time_ms = unsafe {
        if GetProcessTimes(
            sol_child.as_raw_handle() as _,
            &mut creation,
            &mut exit_ft,
            &mut kernel,
            &mut user,
        ) != 0
        {
            let ft_to_ms = |ft: FILETIME| -> u64 {
                let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
                ticks / 10_000
            };
            ft_to_ms(kernel).saturating_add(ft_to_ms(user))
        } else {
            0
        }
    };

    let sol_job_raw = sol_job
        .as_ref()
        .map_or(std::ptr::null_mut(), WindowsJobObject::raw);
    let peak_memory_kib =
        query_windows_peak_memory_kib(sol_child.as_raw_handle() as _, sol_job_raw);
    // Close both Job Objects before joining pipe/stderr threads so any leaked child processes
    // are terminated and inherited pipe handles close cleanly.
    drop(sol_job);
    drop(inter_job);

    let _ = i2s_handle.join();
    let _ = s2i_handle.join();
    let sol_stderr = sol_stderr_handle.join().unwrap_or_default();
    let inter_stderr = inter_stderr_handle.join().unwrap_or_default();

    if killed_by_cancel {
        return Err(JudgeError::Cancelled);
    }

    normalize_windows_crlf_file(tout_path);

    let inter_outcome = parse_testlib_verdict(inter_status.code(), &inter_stderr);
    let (verdict, score_ratio, checker_message) = classify_windows_interactive_verdict(
        sol_status.code(),
        cpu_time_ms,
        peak_memory_kib,
        &limits,
        killed_by_timeout,
        killed_sol_after_inter,
        &sol_stderr,
        inter_outcome,
    );

    let transcript = Arc::try_unwrap(recorder)
        .ok()
        .and_then(|m| m.into_inner().ok())
        .unwrap_or_default()
        .finish(checker_message.clone());

    Ok(InteractiveOutcome {
        verdict,
        score_ratio,
        cpu_time_ms,
        wall_time_ms,
        peak_memory_kib,
        checker_message,
        stderr: sol_stderr,
        transcript,
    })
}

/// Runs `runs` (`>= 1`) sequential interactive passes where pass `k-1`'s `tout` becomes
/// pass `k`'s `inf`. Cumulative CPU time is checked against `limits.time_limit_ms`; memory
/// limit is checked per run; aborts remaining passes on first non-AC verdict.
#[allow(clippy::too_many_arguments)]
pub fn run_multi_run_interactive(
    interactor_bin: &Path,
    solution_bin: &Path,
    input_path: &Path,
    final_tout_path: &Path,
    runs: u32,
    limits: RunLimits,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<InteractiveOutcome> {
    let runs = runs.max(1);
    if runs == 1 {
        return run_interactive(
            interactor_bin,
            solution_bin,
            input_path,
            final_tout_path,
            limits,
            None,
            cancel,
        );
    }

    let tmp_dir = tempfile::tempdir().map_err(|e| io_err("create multi-run temp dir", e))?;
    let mut total_cpu_ms = 0u64;
    let mut total_wall_ms = 0u64;
    let mut max_mem_kib = 0u64;
    let mut min_ratio = 1.0f64;
    let mut last_msg = String::new();
    let mut combined_stderr = String::new();
    let mut merged_transcript = TranscriptRecorder::default();

    let mut current_in = input_path.to_path_buf();
    for pass in 1..=runs {
        let pass_out = if pass == runs {
            final_tout_path.to_path_buf()
        } else {
            tmp_dir.path().join(format!("pass_{pass}.out"))
        };
        let rem_cpu = limits.time_limit_ms.saturating_sub(total_cpu_ms).max(1);
        let pass_limits = RunLimits {
            time_limit_ms: rem_cpu,
            memory_limit_kib: limits.memory_limit_kib,
            fsize_limit_bytes: limits.fsize_limit_bytes,
            wall_limit_ms: default_wall_limit_ms(rem_cpu),
            disable_as_limit: limits.disable_as_limit,
        };
        let res = run_interactive(
            interactor_bin,
            solution_bin,
            &current_in,
            &pass_out,
            pass_limits,
            Some(pass),
            cancel,
        )?;
        total_cpu_ms = total_cpu_ms.saturating_add(res.cpu_time_ms);
        total_wall_ms = total_wall_ms.saturating_add(res.wall_time_ms);
        max_mem_kib = max_mem_kib.max(res.peak_memory_kib);
        merged_transcript.merge_from(&res.transcript);
        if !res.stderr.is_empty() {
            if !combined_stderr.is_empty() {
                combined_stderr.push('\n');
            }
            combined_stderr.push_str(&format!("[run {pass}] {}", res.stderr));
        }

        if total_cpu_ms > limits.time_limit_ms {
            let msg = format!(
                "cumulative time limit exceeded on run {pass}/{runs} (cpu {total_cpu_ms}ms > {}ms)",
                limits.time_limit_ms
            );
            return Ok(InteractiveOutcome {
                verdict: Verdict::TLE,
                score_ratio: 0.0,
                cpu_time_ms: total_cpu_ms,
                wall_time_ms: total_wall_ms,
                peak_memory_kib: max_mem_kib,
                checker_message: msg.clone(),
                stderr: combined_stderr,
                transcript: merged_transcript.finish(msg),
            });
        }

        if res.verdict != Verdict::AC {
            let msg = if res.checker_message.is_empty() {
                format!("第 {pass} 轮（共 {runs} 轮）：{}", res.verdict)
            } else {
                format!("第 {pass} 轮（共 {runs} 轮）：{}", res.checker_message)
            };
            return Ok(InteractiveOutcome {
                verdict: res.verdict,
                score_ratio: res.score_ratio,
                cpu_time_ms: total_cpu_ms,
                wall_time_ms: total_wall_ms,
                peak_memory_kib: max_mem_kib,
                checker_message: msg.clone(),
                stderr: combined_stderr,
                transcript: merged_transcript.finish(msg),
            });
        }

        min_ratio = min_ratio.min(res.score_ratio);
        last_msg = res.checker_message;
        current_in = pass_out;
    }

    Ok(InteractiveOutcome {
        verdict: Verdict::AC,
        score_ratio: min_ratio,
        cpu_time_ms: total_cpu_ms,
        wall_time_ms: total_wall_ms,
        peak_memory_kib: max_mem_kib,
        checker_message: last_msg.clone(),
        stderr: combined_stderr,
        transcript: merged_transcript.finish(last_msg),
    })
}

/// Runs `runs` (`>= 1`) sequential non-interactive passes where pass `k-1`'s stdout becomes
/// pass `k`'s stdin. Cumulative CPU time is checked against `limits.time_limit_ms`; memory
/// limit is checked per run; aborts remaining passes on first non-AC verdict.
pub fn run_multi_run_process(
    solution_bin: &Path,
    input_path: &Path,
    final_stdout_path: &Path,
    runs: u32,
    limits: RunLimits,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<RunOutcome> {
    let runs = runs.max(1);
    if runs == 1 {
        return run_process(
            solution_bin,
            &[],
            Some(input_path),
            Some(final_stdout_path),
            limits,
            cancel,
        );
    }

    let tmp_dir = tempfile::tempdir().map_err(|e| io_err("create multi-run temp dir", e))?;
    let mut total_cpu_ms = 0u64;
    let mut total_wall_ms = 0u64;
    let mut max_mem_kib = 0u64;
    let mut combined_stderr = String::new();
    let mut last_exit = Some(0);
    let mut last_signal = None;

    let mut current_in = input_path.to_path_buf();
    for pass in 1..=runs {
        let pass_out = if pass == runs {
            final_stdout_path.to_path_buf()
        } else {
            tmp_dir.path().join(format!("pass_{pass}.out"))
        };
        let rem_cpu = limits.time_limit_ms.saturating_sub(total_cpu_ms).max(1);
        let pass_limits = RunLimits {
            time_limit_ms: rem_cpu,
            memory_limit_kib: limits.memory_limit_kib,
            fsize_limit_bytes: limits.fsize_limit_bytes,
            wall_limit_ms: default_wall_limit_ms(rem_cpu),
            disable_as_limit: limits.disable_as_limit,
        };
        let res = run_process(
            solution_bin,
            &[],
            Some(&current_in),
            Some(&pass_out),
            pass_limits,
            cancel,
        )?;
        total_cpu_ms = total_cpu_ms.saturating_add(res.cpu_time_ms);
        total_wall_ms = total_wall_ms.saturating_add(res.wall_time_ms);
        max_mem_kib = max_mem_kib.max(res.peak_memory_kib);
        last_exit = res.exit_code;
        last_signal = res.signal;
        if !res.stderr.is_empty() {
            if !combined_stderr.is_empty() {
                combined_stderr.push('\n');
            }
            combined_stderr.push_str(&format!("[run {pass}] {}", res.stderr));
        }

        if total_cpu_ms > limits.time_limit_ms {
            return Ok(RunOutcome {
                verdict: Verdict::TLE,
                exit_code: last_exit,
                signal: last_signal,
                cpu_time_ms: total_cpu_ms,
                wall_time_ms: total_wall_ms,
                peak_memory_kib: max_mem_kib,
                stderr: combined_stderr,
            });
        }
        if res.verdict != Verdict::AC {
            return Ok(RunOutcome {
                verdict: res.verdict,
                exit_code: last_exit,
                signal: last_signal,
                cpu_time_ms: total_cpu_ms,
                wall_time_ms: total_wall_ms,
                peak_memory_kib: max_mem_kib,
                stderr: combined_stderr,
            });
        }
        current_in = pass_out;
    }

    Ok(RunOutcome {
        verdict: Verdict::AC,
        exit_code: last_exit,
        signal: last_signal,
        cpu_time_ms: total_cpu_ms,
        wall_time_ms: total_wall_ms,
        peak_memory_kib: max_mem_kib,
        stderr: combined_stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_outcome(verdict: Verdict, exit_code: Option<i32>, stderr: &str) -> RunOutcome {
        RunOutcome {
            verdict,
            exit_code,
            signal: None,
            cpu_time_ms: 120,
            wall_time_ms: 150,
            peak_memory_kib: 4096,
            stderr: stderr.to_owned(),
        }
    }

    #[test]
    fn parse_testlib_verdict_handles_standard_and_partial_codes() {
        let ok = parse_testlib_verdict(Some(0), "\x1b[1;32mok 42\x1b[0m\n");
        assert_eq!(ok.verdict, Verdict::AC);
        assert!((ok.score_ratio - 1.0).abs() < f64::EPSILON);
        assert_eq!(ok.message, "ok 42");

        let wa = parse_testlib_verdict(Some(1), "wrong answer expected 1, found 2");
        assert_eq!(wa.verdict, Verdict::WA);
        assert_eq!(wa.score_ratio, 0.0);

        let pe = parse_testlib_verdict(Some(2), "presentation error");
        assert_eq!(pe.verdict, Verdict::PE);
        assert_eq!(pe.score_ratio, 0.0);

        let fail = parse_testlib_verdict(Some(3), "FAIL invalid answer file");
        assert_eq!(fail.verdict, Verdict::JE);
        assert_eq!(fail.score_ratio, 0.0);

        let partial = parse_testlib_verdict(Some(7), "points 0.75 good enough");
        assert_eq!(partial.verdict, Verdict::AC);
        assert!((partial.score_ratio - 0.75).abs() < f64::EPSILON);

        let zero_partial = parse_testlib_verdict(Some(7), "Points 0.0 nothing");
        assert_eq!(zero_partial.verdict, Verdict::WA);
        assert_eq!(zero_partial.score_ratio, 0.0);

        let clamped_partial = parse_testlib_verdict(Some(7), "POINTS 2.5 bonus");
        assert_eq!(clamped_partial.verdict, Verdict::AC);
        assert!((clamped_partial.score_ratio - 1.0).abs() < f64::EPSILON);

        let bad_partial = parse_testlib_verdict(Some(7), "points NaN");
        assert_eq!(bad_partial.verdict, Verdict::JE);

        let eof = parse_testlib_verdict(Some(8), "unexpected eof");
        assert_eq!(eof.verdict, Verdict::WA);

        let killed = parse_testlib_verdict(None, "terminated");
        assert_eq!(killed.verdict, Verdict::JE);
    }

    #[test]
    fn checker_outcome_flags_tle_and_mle_as_je_while_preserving_testlib_re() {
        // Windows timeout kills checker with exit code 1 and Verdict::TLE — must be JE, not WA.
        let win_tle = sample_outcome(Verdict::TLE, Some(1), "");
        let res = checker_outcome_from_run(&win_tle);
        assert_eq!(res.verdict, Verdict::JE);
        assert_eq!(res.score_ratio, 0.0);
        assert!(res.message.contains("time limit"));

        // TLE with stderr preserves cleaned stderr alongside limit diagnostic.
        let tle_with_err = sample_outcome(Verdict::TLE, Some(0), "\x1b[31mstill checking\x1b[0m");
        let res = checker_outcome_from_run(&tle_with_err);
        assert_eq!(res.verdict, Verdict::JE);
        assert!(res.message.contains("time limit"));
        assert!(res.message.contains("still checking"));

        // MLE (even with exit code 0) must be JE, not AC.
        let mle = sample_outcome(Verdict::MLE, Some(0), "std::bad_alloc");
        let res = checker_outcome_from_run(&mle);
        assert_eq!(res.verdict, Verdict::JE);
        assert_eq!(res.score_ratio, 0.0);
        assert!(res.message.contains("memory limit"));
        assert!(res.message.contains("std::bad_alloc"));

        // Normal testlib exits (Verdict::RE from non-zero exit) still map through parse_testlib_verdict.
        assert_eq!(
            checker_outcome_from_run(&sample_outcome(Verdict::AC, Some(0), "ok")).verdict,
            Verdict::AC
        );
        assert_eq!(
            checker_outcome_from_run(&sample_outcome(Verdict::RE, Some(1), "wrong")).verdict,
            Verdict::WA
        );
        assert_eq!(
            checker_outcome_from_run(&sample_outcome(Verdict::RE, Some(2), "pe")).verdict,
            Verdict::PE
        );
        let partial =
            checker_outcome_from_run(&sample_outcome(Verdict::RE, Some(7), "points 0.4 ok"));
        assert_eq!(partial.verdict, Verdict::AC);
        assert!((partial.score_ratio - 0.4).abs() < f64::EPSILON);
        assert_eq!(
            checker_outcome_from_run(&sample_outcome(Verdict::RE, Some(8), "eof")).verdict,
            Verdict::WA
        );
    }

    #[test]
    fn validator_result_rejects_tle_and_mle_even_with_exit_code_zero() {
        let ok = sample_outcome(Verdict::AC, Some(0), "");
        assert!(validator_result_from_run(&ok).is_ok());

        let tle_zero = sample_outcome(Verdict::TLE, Some(0), "");
        let err = validator_result_from_run(&tle_zero).unwrap_err();
        assert!(err.contains("time limit"));

        let mle_zero = sample_outcome(Verdict::MLE, Some(0), "too much memory");
        let err = validator_result_from_run(&mle_zero).unwrap_err();
        assert!(err.contains("memory limit"));
        assert!(err.contains("too much memory"));

        let re = sample_outcome(Verdict::RE, Some(3), "FAIL n out of range");
        assert_eq!(
            validator_result_from_run(&re).unwrap_err(),
            "FAIL n out of range"
        );

        let mut signaled = sample_outcome(Verdict::AC, Some(0), "");
        signaled.signal = Some(11);
        assert!(validator_result_from_run(&signaled).is_err());
    }

    #[test]
    fn compute_unix_rlimits_disables_as_limit_for_zero_memory_sanitizer_or_macos() {
        let base = RunLimits {
            time_limit_ms: 1500,
            memory_limit_kib: 0,
            fsize_limit_bytes: 64 * 1024 * 1024,
            wall_limit_ms: 5000,
            disable_as_limit: false,
        };
        let zero_mem = compute_unix_rlimits(&base, false);
        assert_eq!(zero_mem.mem_bytes, 0);
        assert_eq!(zero_mem.as_limit_bytes, 0);
        assert_eq!(zero_mem.cpu_secs, 3);
        assert_eq!(zero_mem.fsize_bytes, 64 * 1024 * 1024);

        let small_mem = RunLimits {
            memory_limit_kib: 64 * 1024, // 64 MiB
            ..base
        };
        let linux_small = compute_unix_rlimits(&small_mem, false);
        assert_eq!(linux_small.as_limit_bytes, (64 + 256) * 1024 * 1024);

        let large_mem = RunLimits {
            memory_limit_kib: 512 * 1024, // 512 MiB
            ..base
        };
        let linux_large = compute_unix_rlimits(&large_mem, false);
        assert_eq!(linux_large.as_limit_bytes, 1024 * 1024 * 1024);

        let san = RunLimits {
            disable_as_limit: true,
            ..large_mem
        };
        assert_eq!(compute_unix_rlimits(&san, false).as_limit_bytes, 0);
        assert_eq!(compute_unix_rlimits(&large_mem, true).as_limit_bytes, 0);
    }

    #[test]
    fn spawn_pipe_proxy_stops_updating_activity_after_peer_closed() {
        use std::sync::mpsc;

        struct ChannelReader {
            rx: mpsc::Receiver<Vec<u8>>,
        }
        impl Read for ChannelReader {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                match self.rx.recv() {
                    Ok(chunk) => {
                        let n = chunk.len().min(buf.len());
                        buf[..n].copy_from_slice(&chunk[..n]);
                        Ok(n)
                    }
                    Err(_) => Ok(0),
                }
            }
        }

        struct FailAfterOneWrite {
            writes: usize,
        }
        impl Write for FailAfterOneWrite {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.writes += 1;
                if self.writes == 1 {
                    Ok(buf.len())
                } else {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::BrokenPipe,
                        "peer closed",
                    ))
                }
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let (tx, rx) = mpsc::channel();
        let recorder = Arc::new(Mutex::new(TranscriptRecorder::default()));
        let start = Instant::now();
        let last_activity_ms = Arc::new(AtomicU64::new(0));

        let handle = spawn_pipe_proxy(
            ChannelReader { rx },
            FailAfterOneWrite { writes: 0 },
            TranscriptDirection::SolutionToInteractor,
            None,
            Arc::clone(&recorder),
            start,
            Arc::clone(&last_activity_ms),
        );

        std::thread::sleep(Duration::from_millis(25));
        tx.send(b"hello\n".to_vec()).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let after_first = last_activity_ms.load(Ordering::Relaxed);
        assert!(
            after_first >= 20,
            "expected initial activity timestamp >= 20ms, got {after_first}"
        );

        // Second chunk hits BrokenPipe -> peer_closed = true, must NOT advance last_activity_ms.
        tx.send(b"after-close-1\n".to_vec()).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        // Third chunk while peer_closed == true -> must also NOT advance last_activity_ms.
        tx.send(b"after-close-2\n".to_vec()).unwrap();
        drop(tx);
        handle.join().unwrap();

        assert_eq!(last_activity_ms.load(Ordering::Relaxed), after_first);
        let transcript = Arc::try_unwrap(recorder)
            .unwrap()
            .into_inner()
            .unwrap()
            .finish(String::new());
        assert_eq!(transcript.total_entries, 3);
    }

    #[test]
    fn classify_windows_interactive_verdict_handles_grace_crash_oom_and_ile() {
        let limits = RunLimits {
            time_limit_ms: 1000,
            memory_limit_kib: 256 * 1024,
            fsize_limit_bytes: 64 * 1024 * 1024,
            wall_limit_ms: 4000,
            disable_as_limit: false,
        };
        let wa_outcome = CheckerOutcome {
            verdict: Verdict::WA,
            score_ratio: 0.0,
            message: "wrong answer".to_owned(),
        };
        let pe_outcome = CheckerOutcome {
            verdict: Verdict::PE,
            score_ratio: 0.0,
            message: "bad format".to_owned(),
        };
        let ac_outcome = CheckerOutcome {
            verdict: Verdict::AC,
            score_ratio: 1.0,
            message: "ok".to_owned(),
        };

        // Early interactor WA + solution killed after grace period -> WA (not ILE or RE).
        let (v, _, msg) = classify_windows_interactive_verdict(
            Some(1),
            10,
            1024,
            &limits,
            false,
            true,
            "",
            wa_outcome.clone(),
        );
        assert_eq!(v, Verdict::WA);
        assert_eq!(msg, "wrong answer");

        // Fatal NTSTATUS (STATUS_ACCESS_VIOLATION) elevates over interactor WA and PE -> RE.
        let (v, _, _) = classify_windows_interactive_verdict(
            Some(0xC000_0005_u32 as i32),
            10,
            1024,
            &limits,
            false,
            false,
            "",
            wa_outcome.clone(),
        );
        assert_eq!(v, Verdict::RE);

        let (v, _, _) = classify_windows_interactive_verdict(
            Some(0xC000_00FD_u32 as i32),
            10,
            1024,
            &limits,
            false,
            false,
            "",
            pe_outcome,
        );
        assert_eq!(v, Verdict::RE);

        // STATUS_NO_MEMORY (0xC0000017) still takes MLE precedence over fatal NTSTATUS RE.
        let (v, _, _) = classify_windows_interactive_verdict(
            Some(0xC000_0017_u32 as i32),
            10,
            1024,
            &limits,
            false,
            false,
            "",
            wa_outcome.clone(),
        );
        assert_eq!(v, Verdict::MLE);

        // Non-fatal non-zero exit with interactor AC -> RE; with interactor WA -> WA.
        let (v, _, _) = classify_windows_interactive_verdict(
            Some(1),
            10,
            1024,
            &limits,
            false,
            false,
            "",
            ac_outcome,
        );
        assert_eq!(v, Verdict::RE);

        let (v, _, _) = classify_windows_interactive_verdict(
            Some(1),
            10,
            1024,
            &limits,
            false,
            false,
            "",
            wa_outcome.clone(),
        );
        assert_eq!(v, Verdict::WA);

        // Timeout without exceeding CPU limit -> ILE; exceeding CPU limit -> TLE.
        let (v, _, _) = classify_windows_interactive_verdict(
            Some(1),
            10,
            1024,
            &limits,
            true,
            false,
            "",
            wa_outcome.clone(),
        );
        assert_eq!(v, Verdict::ILE);

        let (v, _, _) = classify_windows_interactive_verdict(
            Some(1),
            1500,
            1024,
            &limits,
            true,
            false,
            "",
            wa_outcome,
        );
        assert_eq!(v, Verdict::TLE);
    }

    #[test]
    fn normalize_windows_crlf_file_converts_crlf_and_preserves_lone_cr() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("out.txt");

        std::fs::write(&p, b"a\r\nb\r\nc\rd\n").unwrap();
        normalize_windows_crlf_file(&p);
        assert_eq!(std::fs::read(&p).unwrap(), b"a\nb\nc\rd\n");

        // LF-only file is untouched.
        std::fs::write(&p, b"plain\nlines\n").unwrap();
        normalize_windows_crlf_file(&p);
        assert_eq!(std::fs::read(&p).unwrap(), b"plain\nlines\n");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_helper_cache_keys_by_context_and_caches_failures_and_existing_paths() {
        let dir = tempfile::tempdir().unwrap();
        let fake_helper = dir.path().join("helper-bin");
        std::fs::write(&fake_helper, b"bin").unwrap();

        let cache: Mutex<std::collections::HashMap<LinuxHelperKey, Option<PathBuf>>> =
            Mutex::new(std::collections::HashMap::new());
        let mut attempts = 0usize;

        let bad_key: LinuxHelperKey = (
            Some(PathBuf::from("/nonexistent/cxx")),
            Some(dir.path().join("cache-a")),
        );
        let good_key: LinuxHelperKey = (
            Some(PathBuf::from("/usr/bin/g++")),
            Some(dir.path().join("cache-b")),
        );

        // First failed attempt for bad_key caches None and does NOT re-probe on repeat calls.
        let first = get_or_build_linux_helper(&cache, bad_key.clone(), || {
            attempts += 1;
            None
        });
        assert!(first.is_none());
        assert_eq!(attempts, 1);

        let repeat_fail = get_or_build_linux_helper(&cache, bad_key, || {
            attempts += 1;
            Some(fake_helper.clone())
        });
        assert!(repeat_fail.is_none());
        assert_eq!(attempts, 1);

        // Different (cxx_override, cache_dir) key probes independently and caches Some(path).
        let second = get_or_build_linux_helper(&cache, good_key.clone(), || {
            attempts += 1;
            Some(fake_helper.clone())
        });
        assert_eq!(second.as_deref(), Some(fake_helper.as_path()));
        assert_eq!(attempts, 2);

        // Third call for good_key hits cache without invoking builder again.
        let third = get_or_build_linux_helper(&cache, good_key.clone(), || {
            attempts += 1;
            None
        });
        assert_eq!(third.as_deref(), Some(fake_helper.as_path()));
        assert_eq!(attempts, 2);

        // If the cached binary disappears from disk, builder is invoked to rebuild it.
        std::fs::remove_file(&fake_helper).unwrap();
        let rebuilt = dir.path().join("helper-bin-rebuilt");
        std::fs::write(&rebuilt, b"bin2").unwrap();
        let fourth = get_or_build_linux_helper(&cache, good_key, || {
            attempts += 1;
            Some(rebuilt.clone())
        });
        assert_eq!(fourth.as_deref(), Some(rebuilt.as_path()));
        assert_eq!(attempts, 3);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn ensure_linux_runner_helper_respects_custom_cache_dir_and_bad_cxx_override() {
        let dir = tempfile::tempdir().unwrap();
        let bad_cxx = dir.path().join("definitely-missing-g++");
        let custom_cache = dir.path().join("custom-helper-cache");
        assert!(
            ensure_linux_runner_helper(Some(&bad_cxx), Some(&custom_cache)).is_none(),
            "missing cxx_override must fail helper resolution cleanly"
        );
        if let Ok(compiler) = crate::toolchain::resolve_active_compiler(None) {
            let helper =
                ensure_linux_runner_helper(Some(Path::new(&compiler.path)), Some(&custom_cache))
                    .expect("valid cxx_override + custom cache_dir must build helper");
            assert!(
                helper.starts_with(&custom_cache),
                "helper binary {} should live under custom cache_dir {}",
                helper.display(),
                custom_cache.display()
            );
            assert!(helper.is_file());
        }
    }

    #[cfg(unix)]
    #[test]
    fn interactive_eof_grace_period_preserves_wa_and_ac_near_wall_limit() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let input_path = dir.path().join("in.txt");
        let tout_path = dir.path().join("tout.txt");
        std::fs::write(&input_path, b"1\n").unwrap();

        let write_script = |name: &str, body: &str| {
            let p = dir.path().join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            let mut perms = std::fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&p, perms).unwrap();
            p
        };

        // Case 1: Interactor exits WA just before wall_limit_ms (200ms) while solution finishes
        // during the 500ms EOF grace period (~320ms). Verdict must stay WA, not ILE.
        let inter_wa = write_script(
            "inter_wa.sh",
            "sleep 0.12\necho 'wrong answer expected 42' >&2\nexit 1",
        );
        let sol_slow_eof = write_script("sol_slow_eof.sh", "sleep 0.32\nexit 0");
        let limits = RunLimits {
            time_limit_ms: 1000,
            memory_limit_kib: 0,
            fsize_limit_bytes: 16 * 1024 * 1024,
            wall_limit_ms: 200,
            disable_as_limit: false,
        };
        let out_wa = run_interactive(
            &inter_wa,
            &sol_slow_eof,
            &input_path,
            &tout_path,
            limits,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            out_wa.verdict,
            Verdict::WA,
            "grace period after interactor exit must not overwrite WA with ILE: {out_wa:?}"
        );

        // Case 2: Solution exits early just before wall_limit_ms (200ms) while interactor finishes
        // during the 1000ms EOF grace period (~320ms) with AC. Verdict must stay AC, not ILE.
        let inter_slow_ac = write_script(
            "inter_slow_ac.sh",
            "sleep 0.32\necho 'ok answer accepted' >&2\nexit 0",
        );
        let sol_fast = write_script("sol_fast.sh", "sleep 0.12\nexit 0");
        let out_ac = run_interactive(
            &inter_slow_ac,
            &sol_fast,
            &input_path,
            &tout_path,
            limits,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            out_ac.verdict,
            Verdict::AC,
            "grace period after solution exit must not overwrite AC with ILE: {out_ac:?}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_watchdog_terminates_grandchild_process_group_on_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("grandchild.pid");
        let script = format!("sleep 30 & echo $! > '{}' ; wait", pid_file.display());
        let limits = RunLimits {
            time_limit_ms: 500,
            memory_limit_kib: 0,
            fsize_limit_bytes: 16 * 1024 * 1024,
            wall_limit_ms: 250,
            disable_as_limit: false,
        };
        let outcome = run_process(
            Path::new("/bin/sh"),
            &["-c".to_owned(), script],
            None,
            None,
            limits,
            None,
        )
        .unwrap();
        assert_eq!(outcome.verdict, Verdict::TLE);

        let grandchild_pid: libc::pid_t = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        // Give the kernel a brief moment to reap the killed grandchild.
        let mut alive = true;
        for _ in 0..20 {
            let rc = unsafe { libc::kill(grandchild_pid, 0) };
            if rc == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
                alive = false;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            !alive,
            "grandchild process {grandchild_pid} leaked after watchdog timeout"
        );
    }
}

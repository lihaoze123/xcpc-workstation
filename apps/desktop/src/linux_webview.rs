//! Linux WebKitGTK bubblewrap sandbox pre-flight probe.
//!
//! On Ubuntu 24.04+ (`kernel.apparmor_restrict_unprivileged_userns=1`), WebKitGTK's
//! bubblewrap (`bwrap`) sandbox fails to configure `uid_map` with `Permission denied`
//! unless the process is allowed to create unprivileged user namespaces (e.g. via an
//! installed AppArmor profile). WebKitGTK treats the resulting `xdg-dbus-proxy` failure
//! as fatal (`g_error`), immediately aborting the entire desktop process.
//!
//! Probing `bwrap --unshare-user --ro-bind / / -- true` before mounting any `<WebView>`
//! lets the UI surface a clear bilingual prompt instead of crashing silently.

use crate::types::WebviewSandboxStatusJs;

#[cfg(target_os = "linux")]
use std::io::ErrorKind;
#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "linux")]
const APPARMOR_USERNS_SYSCTL: &str = "/proc/sys/kernel/apparmor_restrict_unprivileged_userns";

#[cfg(target_os = "linux")]
const REASON_APPARMOR_USERNS: &str = "apparmor_userns";

#[cfg(target_os = "linux")]
const REASON_USERNS_RESTRICTED: &str = "userns_restricted";

#[cfg(target_os = "linux")]
static SANDBOX_VERIFIED_OK: AtomicBool = AtomicBool::new(false);

fn available_status() -> WebviewSandboxStatusJs {
    WebviewSandboxStatusJs {
        available: true,
        reason: String::new(),
        detail: String::new(),
    }
}

#[cfg(target_os = "linux")]
fn is_webkit_sandbox_disabled_by_env(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1"))
}

#[cfg(target_os = "linux")]
fn is_apparmor_userns_restricted() -> bool {
    xcpc_app::file_transfer::read_optional_trimmed_file(std::path::Path::new(
        APPARMOR_USERNS_SYSCTL,
    ))
    .as_deref()
        == Some("1")
}

#[cfg(target_os = "linux")]
fn classify_bwrap_failure(
    stderr: &str,
    exit_code: Option<i32>,
    apparmor_restricted: bool,
) -> WebviewSandboxStatusJs {
    let detail = stderr.trim();
    let detail = if detail.is_empty() {
        match exit_code {
            Some(code) => format!("bwrap exited with code {code}"),
            None => "bwrap terminated unexpectedly".to_owned(),
        }
    } else {
        detail.to_owned()
    };

    let reason = if apparmor_restricted {
        REASON_APPARMOR_USERNS
    } else {
        REASON_USERNS_RESTRICTED
    };

    WebviewSandboxStatusJs {
        available: false,
        reason: reason.to_owned(),
        detail,
    }
}

/// Probes whether the platform WebView sandbox can launch safely without aborting
/// the host process.
#[cfg(target_os = "linux")]
pub(crate) fn webview_sandbox_status() -> WebviewSandboxStatusJs {
    if SANDBOX_VERIFIED_OK.load(Ordering::Relaxed) {
        return available_status();
    }

    let env_val = std::env::var("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS").ok();
    if is_webkit_sandbox_disabled_by_env(env_val.as_deref()) {
        SANDBOX_VERIFIED_OK.store(true, Ordering::Relaxed);
        return available_status();
    }

    let output = Command::new("bwrap")
        .args(["--unshare-user", "--ro-bind", "/", "/", "--", "true"])
        .stdin(Stdio::null())
        .output();

    match output {
        Ok(out) if out.status.success() => {
            SANDBOX_VERIFIED_OK.store(true, Ordering::Relaxed);
            available_status()
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            classify_bwrap_failure(&stderr, out.status.code(), is_apparmor_userns_restricted())
        }
        Err(err) if err.kind() == ErrorKind::NotFound => {
            // `bwrap` is not installed (e.g. headless test container without bubblewrap);
            // do not falsely block mock/non-WebKitGTK WebView flows.
            available_status()
        }
        Err(err) => classify_bwrap_failure(&err.to_string(), None, is_apparmor_userns_restricted()),
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn webview_sandbox_status() -> WebviewSandboxStatusJs {
    available_status()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::{
        REASON_APPARMOR_USERNS, REASON_USERNS_RESTRICTED, classify_bwrap_failure,
        is_webkit_sandbox_disabled_by_env,
    };

    #[test]
    fn recognizes_webkit_disable_sandbox_env_var() {
        assert!(is_webkit_sandbox_disabled_by_env(Some("1")));
        assert!(is_webkit_sandbox_disabled_by_env(Some(" 1 \n")));
        assert!(!is_webkit_sandbox_disabled_by_env(Some("0")));
        assert!(!is_webkit_sandbox_disabled_by_env(Some("")));
        assert!(!is_webkit_sandbox_disabled_by_env(None));
    }

    #[test]
    fn classifies_apparmor_userns_failure() {
        let status = classify_bwrap_failure(
            "bwrap: setting up uid map: Permission denied\n",
            Some(1),
            true,
        );
        assert!(!status.available);
        assert_eq!(status.reason, REASON_APPARMOR_USERNS);
        assert_eq!(
            status.detail,
            "bwrap: setting up uid map: Permission denied"
        );
    }

    #[test]
    fn classifies_generic_userns_restriction_and_empty_stderr() {
        let status = classify_bwrap_failure("", Some(1), false);
        assert!(!status.available);
        assert_eq!(status.reason, REASON_USERNS_RESTRICTED);
        assert_eq!(status.detail, "bwrap exited with code 1");
    }
}

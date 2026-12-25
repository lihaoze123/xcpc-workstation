//! 3-tier API key management (env var -> OS keyring -> 0600 credentials.json fallback) and redaction.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::config::ai_dir;

/// OS keyring service name for XCPC Workstation AI provider credentials.
pub const KEYRING_SERVICE: &str = "xcpc-workstation";

/// Fallback persistent credential file name under `<dataDir>/ai/`.
pub const FALLBACK_CREDENTIALS_FILE: &str = "credentials.json";

pub use xcpc_domain::{REDACTED_PLACEHOLDER, redact_secrets};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error("invalid provider id {0:?}")]
    InvalidProviderId(String),
    #[error("failed to read or write credentials at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse fallback credentials file {path}: {source}")]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },
}

/// Where an API key was resolved from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "env", rename_all = "kebab-case")]
pub enum CredentialSource {
    /// Read from the provider's configured `api_key_env` environment variable.
    EnvVar(String),
    /// Read from the OS keyring (`service = "xcpc-workstation"`).
    Keyring,
    /// Read from the persistent `0600` `<dataDir>/ai/credentials.json` fallback file.
    FallbackFile,
    /// No API key configured for this provider.
    None,
}

/// Which persistent backend stored an API key on `set_api_key`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CredentialBackend {
    /// Stored in the OS keyring.
    Keyring,
    /// OS keyring was unavailable; stored in `<dataDir>/ai/credentials.json` (`0600`).
    FallbackFile,
}

/// Result of resolving a provider's API key across all 3 tiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCredential {
    pub api_key: Option<String>,
    pub source: CredentialSource,
    /// `true` when the OS keyring probe returned a backend error (e.g. headless Linux
    /// without `org.freedesktop.secrets`), allowing the UI to display a non-blocking notice.
    pub keyring_unavailable: bool,
}

/// Returns the OS keyring username (`ai-provider:<provider_id>`).
pub fn keyring_account(provider_id: &str) -> String {
    format!("ai-provider:{provider_id}")
}

/// Returns `<dataDir>/ai/credentials.json`.
pub fn fallback_credentials_path(data_dir: &Path) -> PathBuf {
    ai_dir(data_dir).join(FALLBACK_CREDENTIALS_FILE)
}

/// Abstraction over the OS keyring backend so unit tests can run deterministically
/// without mutating the host machine's keychain.
pub trait KeyringBackend: Send + Sync {
    fn get(&self, service: &str, user: &str) -> Result<Option<String>, String>;
    fn set(&self, service: &str, user: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, service: &str, user: &str) -> Result<(), String>;
}

/// Production keyring backend backed by the `keyring` crate.
#[derive(Debug, Default)]
pub struct OsKeyringBackend;

impl KeyringBackend for OsKeyringBackend {
    fn get(&self, service: &str, user: &str) -> Result<Option<String>, String> {
        let entry = keyring::Entry::new(service, user).map_err(|e| e.to_string())?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn set(&self, service: &str, user: &str, secret: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(service, user).map_err(|e| e.to_string())?;
        entry.set_password(secret).map_err(|e| e.to_string())
    }

    fn delete(&self, service: &str, user: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(service, user).map_err(|e| e.to_string())?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// 3-tier AI provider credential store:
/// 1. Process environment variable (`ProviderConfig::api_key_env`)
/// 2. OS keyring (`service = "xcpc-workstation"`, `user = "ai-provider:<provider_id>"`)
/// 3. Persistent `<dataDir>/ai/credentials.json` with Unix `0600` permissions (atomic write)
pub struct AiCredentialStore {
    data_dir: PathBuf,
    keyring: Box<dyn KeyringBackend>,
}

impl AiCredentialStore {
    /// Creates a store backed by the host OS keyring with `<dataDir>/ai/credentials.json` fallback.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            keyring: Box::new(OsKeyringBackend),
        }
    }

    /// Creates a store with a custom [`KeyringBackend`] (useful for deterministic tests).
    pub fn with_backend(data_dir: impl Into<PathBuf>, keyring: Box<dyn KeyringBackend>) -> Self {
        Self {
            data_dir: data_dir.into(),
            keyring,
        }
    }

    /// Returns the path of the fallback `credentials.json` file.
    pub fn fallback_path(&self) -> PathBuf {
        fallback_credentials_path(&self.data_dir)
    }

    /// Resolves the API key for `provider_id` across all 3 tiers.
    pub fn resolve_api_key(
        &self,
        provider_id: &str,
        api_key_env: Option<&str>,
    ) -> Result<ResolvedCredential, CredentialError> {
        self.resolve_api_key_with_env(provider_id, api_key_env, |name| std::env::var(name).ok())
    }

    /// Resolves the API key using a custom environment lookup function.
    pub fn resolve_api_key_with_env<F>(
        &self,
        provider_id: &str,
        api_key_env: Option<&str>,
        env_lookup: F,
    ) -> Result<ResolvedCredential, CredentialError>
    where
        F: Fn(&str) -> Option<String>,
    {
        validate_provider_id(provider_id)?;

        // Tier 1: explicit `api_key_env` environment variable.
        if let Some(env_name) = api_key_env.map(str::trim).filter(|s| !s.is_empty())
            && let Some(val) = env_lookup(env_name)
            && !val.trim().is_empty()
        {
            return Ok(ResolvedCredential {
                api_key: Some(val),
                source: CredentialSource::EnvVar(env_name.to_owned()),
                keyring_unavailable: false,
            });
        }

        // Tier 2: OS keyring.
        let account = keyring_account(provider_id);
        let keyring_unavailable = match self.keyring.get(KEYRING_SERVICE, &account) {
            Ok(Some(secret)) if !secret.is_empty() => {
                return Ok(ResolvedCredential {
                    api_key: Some(secret),
                    source: CredentialSource::Keyring,
                    keyring_unavailable: false,
                });
            }
            Ok(_) => false,
            Err(_) => true,
        };

        // Tier 3: persistent 0600 fallback file.
        let fallback_map = self.read_fallback_map()?;
        if let Some(secret) = fallback_map.get(provider_id)
            && !secret.is_empty()
        {
            return Ok(ResolvedCredential {
                api_key: Some(secret.clone()),
                source: CredentialSource::FallbackFile,
                keyring_unavailable,
            });
        }

        Ok(ResolvedCredential {
            api_key: None,
            source: CredentialSource::None,
            keyring_unavailable,
        })
    }

    /// Returns `true` if a non-empty API key is available from any tier.
    pub fn has_api_key(&self, provider_id: &str, api_key_env: Option<&str>) -> bool {
        self.resolve_api_key(provider_id, api_key_env)
            .map(|r| r.api_key.is_some())
            .unwrap_or(false)
    }

    /// Stores an API key for `provider_id`.
    ///
    /// Attempts the OS keyring first; if unavailable, falls back to atomically writing
    /// `<dataDir>/ai/credentials.json` with `0600` permissions on Unix and returns
    /// [`CredentialBackend::FallbackFile`] so the UI can show a non-blocking notice.
    ///
    /// Passing an empty `secret` deletes the stored key instead.
    pub fn set_api_key(
        &self,
        provider_id: &str,
        secret: &str,
    ) -> Result<CredentialBackend, CredentialError> {
        validate_provider_id(provider_id)?;

        if secret.is_empty() {
            self.delete_api_key(provider_id)?;
            return Ok(CredentialBackend::Keyring);
        }

        let account = keyring_account(provider_id);
        if self.keyring.set(KEYRING_SERVICE, &account, secret).is_ok() {
            // Clean up any stale fallback entry so keyring remains the single source of truth.
            let _ = self.remove_from_fallback(provider_id);
            return Ok(CredentialBackend::Keyring);
        }

        let mut map = self.read_fallback_map()?;
        map.insert(provider_id.to_owned(), secret.to_owned());
        self.write_fallback_map(&map)?;
        Ok(CredentialBackend::FallbackFile)
    }

    /// Deletes any stored API key for `provider_id` from both OS keyring and fallback file.
    pub fn delete_api_key(&self, provider_id: &str) -> Result<(), CredentialError> {
        validate_provider_id(provider_id)?;
        let account = keyring_account(provider_id);
        let _ = self.keyring.delete(KEYRING_SERVICE, &account);
        self.remove_from_fallback(provider_id)
    }

    fn read_fallback_map(&self) -> Result<BTreeMap<String, String>, CredentialError> {
        let path = self.fallback_path();
        match fs::read_to_string(&path) {
            Ok(raw) => {
                if raw.trim().is_empty() {
                    return Ok(BTreeMap::new());
                }
                serde_json::from_str(&raw).map_err(|source| CredentialError::Json {
                    path: path.display().to_string(),
                    source,
                })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(source) => Err(CredentialError::Io {
                path: path.display().to_string(),
                source,
            }),
        }
    }

    fn write_fallback_map(&self, map: &BTreeMap<String, String>) -> Result<(), CredentialError> {
        let path = self.fallback_path();
        if map.is_empty() {
            match fs::remove_file(&path) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(source) => {
                    return Err(CredentialError::Io {
                        path: path.display().to_string(),
                        source,
                    });
                }
            }
        }
        let json = serde_json::to_string_pretty(map).map_err(|source| CredentialError::Json {
            path: path.display().to_string(),
            source,
        })?;
        write_atomic_secret(&path, json.as_bytes()).map_err(|source| CredentialError::Io {
            path: path.display().to_string(),
            source,
        })
    }

    fn remove_from_fallback(&self, provider_id: &str) -> Result<(), CredentialError> {
        let path = self.fallback_path();
        if !path.exists() {
            return Ok(());
        }
        let mut map = self.read_fallback_map()?;
        if map.remove(provider_id).is_some() {
            self.write_fallback_map(&map)?;
        }
        Ok(())
    }
}

fn validate_provider_id(provider_id: &str) -> Result<(), CredentialError> {
    let trimmed = provider_id.trim();
    if trimmed.is_empty() || trimmed.contains('/') || trimmed.contains('\\') {
        return Err(CredentialError::InvalidProviderId(provider_id.to_owned()));
    }
    Ok(())
}

/// Atomically writes `bytes` to `path` with `0600` permissions on Unix from file creation.
fn write_atomic_secret(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let pid = std::process::id();
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("credentials.json");
    let tmp_path = parent.join(format!(".{file_name}.{pid}.{seq}.tmp"));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let write_res = (|| -> std::io::Result<()> {
        let mut file = opts.open(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct MockKeyring {
        available: bool,
        entries: Mutex<HashMap<(String, String), String>>,
    }

    impl MockKeyring {
        fn working() -> Self {
            Self {
                available: true,
                entries: Mutex::new(HashMap::new()),
            }
        }

        fn unavailable() -> Self {
            Self {
                available: false,
                entries: Mutex::new(HashMap::new()),
            }
        }
    }

    impl KeyringBackend for MockKeyring {
        fn get(&self, service: &str, user: &str) -> Result<Option<String>, String> {
            if !self.available {
                return Err("no secret service daemon".to_owned());
            }
            let map = self.entries.lock().unwrap();
            Ok(map.get(&(service.to_owned(), user.to_owned())).cloned())
        }

        fn set(&self, service: &str, user: &str, secret: &str) -> Result<(), String> {
            if !self.available {
                return Err("no secret service daemon".to_owned());
            }
            let mut map = self.entries.lock().unwrap();
            map.insert((service.to_owned(), user.to_owned()), secret.to_owned());
            Ok(())
        }

        fn delete(&self, service: &str, user: &str) -> Result<(), String> {
            if !self.available {
                return Err("no secret service daemon".to_owned());
            }
            let mut map = self.entries.lock().unwrap();
            map.remove(&(service.to_owned(), user.to_owned()));
            Ok(())
        }
    }

    #[test]
    fn tier1_env_var_takes_precedence_over_keyring_and_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let store = AiCredentialStore::with_backend(dir.path(), Box::new(MockKeyring::working()));
        store.set_api_key("deepseek", "sk-from-keyring").unwrap();

        let resolved = store
            .resolve_api_key_with_env("deepseek", Some("DEEPSEEK_API_KEY"), |name| {
                (name == "DEEPSEEK_API_KEY").then(|| "sk-from-env".to_owned())
            })
            .unwrap();
        assert_eq!(resolved.api_key.as_deref(), Some("sk-from-env"));
        assert_eq!(
            resolved.source,
            CredentialSource::EnvVar("DEEPSEEK_API_KEY".to_owned())
        );
        assert!(!resolved.keyring_unavailable);

        // When env var is absent or blank, falls through to Tier 2 keyring.
        let resolved2 = store
            .resolve_api_key_with_env("deepseek", Some("DEEPSEEK_API_KEY"), |_| Some("  ".into()))
            .unwrap();
        assert_eq!(resolved2.api_key.as_deref(), Some("sk-from-keyring"));
        assert_eq!(resolved2.source, CredentialSource::Keyring);
    }

    #[test]
    fn tier2_keyring_stores_under_expected_service_and_user() {
        let dir = tempfile::tempdir().unwrap();
        let store = AiCredentialStore::with_backend(dir.path(), Box::new(MockKeyring::working()));

        let backend = store.set_api_key("openai", "sk-openai-123").unwrap();
        assert_eq!(backend, CredentialBackend::Keyring);
        assert!(!store.fallback_path().exists());

        let resolved = store
            .resolve_api_key_with_env("openai", None, |_| None)
            .unwrap();
        assert_eq!(resolved.api_key.as_deref(), Some("sk-openai-123"));
        assert_eq!(resolved.source, CredentialSource::Keyring);
        assert_eq!(keyring_account("openai"), "ai-provider:openai");

        store.delete_api_key("openai").unwrap();
        let after_del = store
            .resolve_api_key_with_env("openai", None, |_| None)
            .unwrap();
        assert!(after_del.api_key.is_none());
        assert_eq!(after_del.source, CredentialSource::None);
    }

    #[test]
    fn tier3_fallback_file_persists_with_0600_permissions_when_keyring_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let store =
            AiCredentialStore::with_backend(dir.path(), Box::new(MockKeyring::unavailable()));

        let backend = store.set_api_key("deepseek", "sk-fallback-secret").unwrap();
        assert_eq!(backend, CredentialBackend::FallbackFile);

        let fb_path = store.fallback_path();
        assert!(fb_path.is_file());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&fb_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "credentials.json must have 0600 permissions");
        }

        let resolved = store
            .resolve_api_key_with_env("deepseek", None, |_| None)
            .unwrap();
        assert_eq!(resolved.api_key.as_deref(), Some("sk-fallback-secret"));
        assert_eq!(resolved.source, CredentialSource::FallbackFile);
        assert!(resolved.keyring_unavailable);

        // Deleting removes the key and cleans up the empty file.
        store.delete_api_key("deepseek").unwrap();
        assert!(!fb_path.exists());
    }

    #[test]
    fn fallback_file_save_overwrite_and_partial_delete() {
        let dir = tempfile::tempdir().unwrap();
        let store =
            AiCredentialStore::with_backend(dir.path(), Box::new(MockKeyring::unavailable()));
        let fb_path = store.fallback_path();

        // Save initial key, overwrite it, and save a second provider.
        assert_eq!(
            store.set_api_key("deepseek", "sk-first").unwrap(),
            CredentialBackend::FallbackFile
        );
        assert_eq!(
            store.set_api_key("deepseek", "sk-updated").unwrap(),
            CredentialBackend::FallbackFile
        );
        assert_eq!(
            store.set_api_key("openai", "sk-openai-fallback").unwrap(),
            CredentialBackend::FallbackFile
        );

        let deepseek = store
            .resolve_api_key_with_env("deepseek", None, |_| None)
            .unwrap();
        assert_eq!(deepseek.api_key.as_deref(), Some("sk-updated"));
        assert_eq!(deepseek.source, CredentialSource::FallbackFile);

        let openai = store
            .resolve_api_key_with_env("openai", None, |_| None)
            .unwrap();
        assert_eq!(openai.api_key.as_deref(), Some("sk-openai-fallback"));
        assert_eq!(openai.source, CredentialSource::FallbackFile);

        // Partial delete rewrites credentials.json atomically and preserves the remaining provider.
        store.delete_api_key("deepseek").unwrap();
        assert!(fb_path.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&fb_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(
                mode, 0o600,
                "rewritten credentials.json must keep 0600 permissions"
            );
        }
        assert!(
            store
                .resolve_api_key_with_env("deepseek", None, |_| None)
                .unwrap()
                .api_key
                .is_none()
        );
        assert_eq!(
            store
                .resolve_api_key_with_env("openai", None, |_| None)
                .unwrap()
                .api_key
                .as_deref(),
            Some("sk-openai-fallback")
        );

        // Deleting the last key removes credentials.json and leaves no stray temp files.
        store.delete_api_key("openai").unwrap();
        assert!(!fb_path.exists());
        let remaining: Vec<_> = fs::read_dir(fb_path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert!(
            remaining.is_empty(),
            "expected no stray temp files in ai/, found: {remaining:?}"
        );
    }

    #[test]
    fn redact_secrets_scrubs_api_keys_and_proxy_credentials() {
        let msg = "POST via http://alice:s3cr3t@127.0.0.1:7890 failed with Bearer sk-live-1234567890 and proxy socks5://bob:hunter2@proxy.local:1080/test";
        let cleaned = redact_secrets(msg, &["sk-live-1234567890", "sk-live"]);
        assert!(!cleaned.contains("sk-live-1234567890"));
        assert!(!cleaned.contains("alice"));
        assert!(!cleaned.contains("s3cr3t"));
        assert!(!cleaned.contains("bob"));
        assert!(!cleaned.contains("hunter2"));
        assert!(cleaned.contains("http://[REDACTED]@127.0.0.1:7890"));
        assert!(cleaned.contains("socks5://[REDACTED]@proxy.local:1080/test"));
        assert!(cleaned.contains("Bearer [REDACTED]"));
    }

    #[test]
    fn redact_secrets_preserves_urls_without_credentials() {
        let msg = "GET https://api.openai.com/v1/models returned 200";
        assert_eq!(redact_secrets(msg, &[]), msg);
    }
}

//! Desktop Settings UI orchestration for the built-in AI assistant (Phase 12B).
//!
//! Lives in `xcpc-agent` (Core) so `apps/desktop` remains a thin shell. Network probes
//! (`test_provider_connection`, `fetch_provider_models`) are gated under `feature = "client"`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use xcpc_app::JsonReportResultJs;

#[cfg(feature = "client")]
use crate::config::infer_vision_support;
use crate::config::{
    AiConfig, DEFAULT_MAX_TOOL_STEPS, ProviderPreset, ai_config_path, ensure_ai_config_file,
    load_ai_config, provider_presets, save_ai_config,
};
use crate::credentials::{
    AiCredentialStore, CredentialBackend, CredentialSource, fallback_credentials_path,
};

/// Per-provider credential status returned to the Settings UI (never contains raw keys).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCredentialStatus {
    pub has_api_key: bool,
    /// `"env"` | `"keyring"` | `"fallback_file"` | `"none"`.
    pub source: String,
}

/// Snapshot returned by [`get_settings`] and [`save_settings`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettingsSnapshot {
    pub config: AiConfig,
    pub config_path: String,
    pub credentials: BTreeMap<String, ProviderCredentialStatus>,
    pub fallback_credentials_path: String,
    pub using_fallback_credentials: bool,
    pub presets: Vec<ProviderPreset>,
}

/// Result returned after saving or clearing a provider API key.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSetApiKeyResponse {
    pub provider_id: String,
    pub has_api_key: bool,
    /// `"keyring"` | `"fallback_file"` | `"none"`.
    pub backend: String,
    pub fallback_path: Option<String>,
}

/// Request payload for testing a provider connection or listing its models.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProbeRequest {
    pub provider_id: String,
    pub protocol: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key_override: Option<String>,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

/// Model entry enriched with vision heuristic for the desktop picker modal.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiFetchedModel {
    pub id: String,
    pub name: String,
    pub owned_by: Option<String>,
    pub vision: bool,
}

/// Response payload for [`test_provider_connection`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConnectionTestResponse {
    pub ok: bool,
    pub status: Option<u16>,
    pub latency_ms: u64,
    pub model_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub error: Option<String>,
}

/// Response payload for [`fetch_provider_models`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiFetchModelsResponse {
    pub models: Vec<AiFetchedModel>,
}

fn require_data_dir(data_dir: Option<&Path>) -> Result<&Path, String> {
    data_dir.ok_or_else(|| "application data directory is unavailable".to_owned())
}

fn source_label(source: &CredentialSource) -> &'static str {
    match source {
        CredentialSource::EnvVar(_) => "env",
        CredentialSource::Keyring => "keyring",
        CredentialSource::FallbackFile => "fallback_file",
        CredentialSource::None => "none",
    }
}

fn build_settings_snapshot(data_dir: &Path, config: AiConfig) -> AiSettingsSnapshot {
    let store = AiCredentialStore::new(data_dir);
    let mut credentials = BTreeMap::new();
    let mut using_fallback = false;

    for provider in &config.providers {
        let resolved = store.resolve_api_key(&provider.id, provider.api_key_env.as_deref());
        let status = match resolved {
            Ok(cred) => {
                if cred.source == CredentialSource::FallbackFile {
                    using_fallback = true;
                }
                ProviderCredentialStatus {
                    has_api_key: cred.api_key.is_some(),
                    source: source_label(&cred.source).to_owned(),
                }
            }
            Err(_) => ProviderCredentialStatus {
                has_api_key: false,
                source: "none".to_owned(),
            },
        };
        credentials.insert(provider.id.clone(), status);
    }

    AiSettingsSnapshot {
        config,
        config_path: ai_config_path(data_dir).display().to_string(),
        credentials,
        fallback_credentials_path: fallback_credentials_path(data_dir).display().to_string(),
        using_fallback_credentials: using_fallback,
        presets: provider_presets(),
    }
}

/// Loads `<dataDir>/ai/ai.toml` and per-provider credential status (no raw keys returned).
pub fn get_settings(data_dir: Option<&Path>) -> JsonReportResultJs {
    let dir = match require_data_dir(data_dir) {
        Ok(d) => d,
        Err(e) => return JsonReportResultJs::err("io", e),
    };
    let config = match load_ai_config(dir) {
        Ok(cfg) => cfg,
        Err(e) => return JsonReportResultJs::err("config", format!("读取 ai.toml 失败：{e}")),
    };
    let snapshot = build_settings_snapshot(dir, config);
    match serde_json::to_string(&snapshot) {
        Ok(json) => JsonReportResultJs::ok(Some(json), None),
        Err(e) => JsonReportResultJs::err("io", format!("序列化 AI 配置失败：{e}")),
    }
}

/// Validates and atomically persists `<dataDir>/ai/ai.toml` via `toml_edit`.
pub fn save_settings(data_dir: Option<&Path>, config_json: &str) -> JsonReportResultJs {
    let dir = match require_data_dir(data_dir) {
        Ok(d) => d,
        Err(e) => return JsonReportResultJs::err("io", e),
    };
    let mut config: AiConfig = match serde_json::from_str(config_json) {
        Ok(cfg) => cfg,
        Err(e) => return JsonReportResultJs::err("invalid_input", format!("无效的 AI 配置：{e}")),
    };
    if config.max_tool_steps == 0 {
        config.max_tool_steps = DEFAULT_MAX_TOOL_STEPS;
    } else {
        config.max_tool_steps = config.max_tool_steps.clamp(1, 200);
    }
    config.proxy = config
        .proxy
        .take()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    for provider in &mut config.providers {
        provider.id = provider.id.trim().to_owned();
        provider.name = provider.name.trim().to_owned();
        provider.base_url = provider.base_url.trim().trim_end_matches('/').to_owned();
        provider.api_key_env = provider
            .api_key_env
            .take()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        for model in &mut provider.models {
            model.id = model.id.trim().to_owned();
            model.name = model.name.trim().to_owned();
            if model.name.is_empty() {
                model.name = model.id.clone();
            }
        }
    }

    if let Err(e) = save_ai_config(dir, &config) {
        return JsonReportResultJs::err("io", format!("保存 ai.toml 失败：{e}"));
    }
    let snapshot = build_settings_snapshot(dir, config);
    match serde_json::to_string(&snapshot) {
        Ok(json) => JsonReportResultJs::ok(Some(json), None),
        Err(e) => JsonReportResultJs::err("io", format!("序列化 AI 配置失败：{e}")),
    }
}

/// Stores (or clears, when empty) a provider's API key via OS keyring with `0600` file fallback.
pub fn set_provider_api_key(
    data_dir: Option<&Path>,
    provider_id: &str,
    api_key: &str,
) -> JsonReportResultJs {
    let dir = match require_data_dir(data_dir) {
        Ok(d) => d,
        Err(e) => return JsonReportResultJs::err("io", e),
    };
    let pid = provider_id.trim();
    if pid.is_empty() {
        return JsonReportResultJs::err("invalid_input", "服务商 ID 不能为空");
    }
    let store = AiCredentialStore::new(dir);
    let trimmed = api_key.trim();
    let resp = if trimmed.is_empty() {
        if let Err(e) = store.delete_api_key(pid) {
            return JsonReportResultJs::err("io", format!("清除 API Key 失败：{e}"));
        }
        AiSetApiKeyResponse {
            provider_id: pid.to_owned(),
            has_api_key: false,
            backend: "none".to_owned(),
            fallback_path: None,
        }
    } else {
        match store.set_api_key(pid, trimmed) {
            Ok(CredentialBackend::Keyring) => AiSetApiKeyResponse {
                provider_id: pid.to_owned(),
                has_api_key: true,
                backend: "keyring".to_owned(),
                fallback_path: None,
            },
            Ok(CredentialBackend::FallbackFile) => AiSetApiKeyResponse {
                provider_id: pid.to_owned(),
                has_api_key: true,
                backend: "fallback_file".to_owned(),
                fallback_path: Some(store.fallback_path().display().to_string()),
            },
            Err(e) => return JsonReportResultJs::err("io", format!("保存 API Key 失败：{e}")),
        }
    };
    match serde_json::to_string(&resp) {
        Ok(json) => JsonReportResultJs::ok(Some(json), None),
        Err(e) => JsonReportResultJs::err("io", format!("序列化响应失败：{e}")),
    }
}

/// Ensures `<dataDir>/ai/ai.toml` exists on disk and returns its path for opening in editor/FM.
pub fn ensure_config_file(data_dir: Option<&Path>) -> Result<PathBuf, String> {
    let dir = require_data_dir(data_dir)?;
    ensure_ai_config_file(dir).map_err(|e| format!("初始化 ai.toml 失败：{e}"))
}

#[cfg(feature = "client")]
struct SharedKeyringBackend(std::sync::Arc<dyn crate::credentials::KeyringBackend>);

#[cfg(feature = "client")]
impl crate::credentials::KeyringBackend for SharedKeyringBackend {
    fn get(&self, service: &str, user: &str) -> Result<Option<String>, String> {
        self.0.get(service, user)
    }

    fn set(&self, service: &str, user: &str, secret: &str) -> Result<(), String> {
        self.0.set(service, user, secret)
    }

    fn delete(&self, service: &str, user: &str) -> Result<(), String> {
        self.0.delete(service, user)
    }
}

#[cfg(feature = "client")]
fn build_probe_client_config(
    data_dir: Option<&Path>,
    req: &AiProbeRequest,
    keyring_backend: Option<std::sync::Arc<dyn crate::credentials::KeyringBackend>>,
) -> Result<crate::client::ClientConfig, String> {
    let protocol = match req.protocol.trim() {
        "responses" => crate::client::ClientProtocol::Responses,
        _ => crate::client::ClientProtocol::ChatCompletions,
    };
    let mut cfg = crate::client::ClientConfig::new(protocol, req.base_url.trim(), "probe");

    let override_key = req
        .api_key_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(key) = override_key {
        cfg.api_key = Some(key);
    } else if let Some(dir) = data_dir {
        let store = match keyring_backend {
            Some(backend) => {
                AiCredentialStore::with_backend(dir, Box::new(SharedKeyringBackend(backend)))
            }
            None => AiCredentialStore::new(dir),
        };
        if let Ok(resolved) =
            store.resolve_api_key(req.provider_id.trim(), req.api_key_env.as_deref())
        {
            cfg.api_key = resolved.api_key;
        }
    }

    let explicit_proxy = req
        .proxy
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(p) = explicit_proxy {
        cfg.proxy = Some(p);
    } else if let Some(dir) = data_dir
        && let Ok(saved) = load_ai_config(dir)
    {
        cfg.proxy = saved.proxy;
    }

    cfg.headers = req.headers.clone();
    Ok(cfg)
}

#[cfg(feature = "client")]
pub(crate) async fn test_provider_connection_with_keyring(
    data_dir: Option<PathBuf>,
    req_json: String,
    keyring_backend: Option<std::sync::Arc<dyn crate::credentials::KeyringBackend>>,
) -> JsonReportResultJs {
    let req: AiProbeRequest = match serde_json::from_str(&req_json) {
        Ok(r) => r,
        Err(e) => return JsonReportResultJs::err("invalid_input", format!("无效的探测参数：{e}")),
    };
    let cfg = match tokio::task::spawn_blocking(move || {
        build_probe_client_config(data_dir.as_deref(), &req, keyring_backend)
    })
    .await
    {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return JsonReportResultJs::err("config", e),
        Err(e) => return JsonReportResultJs::err("io", format!("准备探测配置失败：{e}")),
    };
    let res = crate::client::test_connection(&cfg, None).await;
    let payload = AiConnectionTestResponse {
        ok: res.ok,
        status: res.status,
        latency_ms: res.latency_ms,
        model_count: res.model_count,
        error_code: res.error_code,
        error: res.error,
    };
    match serde_json::to_string(&payload) {
        Ok(json) => JsonReportResultJs::ok(Some(json), None),
        Err(e) => JsonReportResultJs::err("io", format!("序列化探测结果失败：{e}")),
    }
}

/// Probes connectivity to `{base_url}/models` asynchronously and returns latency + status.
#[cfg(feature = "client")]
pub async fn test_provider_connection(
    data_dir: Option<PathBuf>,
    req_json: String,
) -> JsonReportResultJs {
    test_provider_connection_with_keyring(data_dir, req_json, None).await
}

#[cfg(feature = "client")]
pub(crate) async fn fetch_provider_models_with_keyring(
    data_dir: Option<PathBuf>,
    req_json: String,
    keyring_backend: Option<std::sync::Arc<dyn crate::credentials::KeyringBackend>>,
) -> JsonReportResultJs {
    let req: AiProbeRequest = match serde_json::from_str(&req_json) {
        Ok(r) => r,
        Err(e) => return JsonReportResultJs::err("invalid_input", format!("无效的请求参数：{e}")),
    };
    let cfg = match tokio::task::spawn_blocking(move || {
        build_probe_client_config(data_dir.as_deref(), &req, keyring_backend)
    })
    .await
    {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return JsonReportResultJs::err("config", e),
        Err(e) => return JsonReportResultJs::err("io", format!("准备探测配置失败：{e}")),
    };
    match crate::client::fetch_models(&cfg, None).await {
        Ok(list) => {
            let models = list
                .into_iter()
                .map(|m| {
                    let vision = infer_vision_support(&m.id);
                    AiFetchedModel {
                        name: m.id.clone(),
                        id: m.id,
                        owned_by: m.owned_by,
                        vision,
                    }
                })
                .collect();
            let payload = AiFetchModelsResponse { models };
            match serde_json::to_string(&payload) {
                Ok(json) => JsonReportResultJs::ok(Some(json), None),
                Err(e) => JsonReportResultJs::err("io", format!("序列化模型列表失败：{e}")),
            }
        }
        Err(e) => JsonReportResultJs::err(e.error_code(), e.to_string()),
    }
}

/// Fetches `{base_url}/models` asynchronously and enriches each model with vision heuristic.
#[cfg(feature = "client")]
pub async fn fetch_provider_models(
    data_dir: Option<PathBuf>,
    req_json: String,
) -> JsonReportResultJs {
    fetch_provider_models_with_keyring(data_dir, req_json, None).await
}

#[cfg(all(test, feature = "client"))]
pub(crate) fn build_probe_client_config_for_test(
    data_dir: Option<&Path>,
    req: &AiProbeRequest,
    keyring_backend: Option<std::sync::Arc<dyn crate::credentials::KeyringBackend>>,
) -> Result<crate::client::ClientConfig, String> {
    build_probe_client_config(data_dir, req, keyring_backend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ModelConfig, ProviderConfig, ReasoningEffort, WireProtocol};

    #[test]
    fn settings_round_trip_and_sanitization() {
        let dir = tempfile::tempdir().unwrap();
        let initial = get_settings(Some(dir.path()));
        assert!(initial.ok);
        let raw_val: serde_json::Value =
            serde_json::from_str(initial.report_json.as_deref().unwrap()).unwrap();
        assert!(
            raw_val["config"]["providers"].is_array(),
            "empty providers must serialize as [] for JS consumers"
        );
        let snap: AiSettingsSnapshot =
            serde_json::from_str(initial.report_json.as_deref().unwrap()).unwrap();
        assert_eq!(snap.config.max_tool_steps, DEFAULT_MAX_TOOL_STEPS);
        assert_eq!(snap.presets.len(), 6);

        let cfg = AiConfig {
            default_provider: Some("deepseek".into()),
            default_model: Some("deepseek-chat".into()),
            max_tool_steps: 30,
            proxy: Some("  http://127.0.0.1:7890  ".into()),
            providers: vec![ProviderConfig {
                id: " deepseek ".into(),
                name: " DeepSeek ".into(),
                protocol: WireProtocol::ChatCompletions,
                base_url: "https://api.deepseek.com/v1/".into(),
                api_key_env: None,
                headers: BTreeMap::new(),
                temperature: None,
                models: vec![ModelConfig {
                    id: "deepseek-chat".into(),
                    name: String::new(),
                    vision: false,
                    reasoning_effort: ReasoningEffort::Default,
                }],
            }],
        };
        let saved = save_settings(Some(dir.path()), &serde_json::to_string(&cfg).unwrap());
        assert!(saved.ok, "{:?}", saved.error);
        let saved_snap: AiSettingsSnapshot =
            serde_json::from_str(saved.report_json.as_deref().unwrap()).unwrap();
        assert_eq!(
            saved_snap.config.proxy.as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(saved_snap.config.providers[0].id, "deepseek");
        assert_eq!(
            saved_snap.config.providers[0].base_url,
            "https://api.deepseek.com/v1"
        );
        assert_eq!(
            saved_snap.config.providers[0].models[0].name,
            "deepseek-chat"
        );
    }
}

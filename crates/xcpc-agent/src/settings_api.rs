//! Desktop Settings UI orchestration for the built-in AI assistant (Phase 12B).
//!
//! Lives in `xcpc-agent` (Core) so `apps/desktop` remains a thin shell. Network probes
//! (`test_provider_connection`, `fetch_provider_models`) are gated under `feature = "client"`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use xcpc_app::{
    AiConfigJs, AiModelConfigJs, AiProviderConfigJs, AiProviderCredentialStatusJs,
    AiProviderPresetJs, AiSetApiKeyResponseJs, AiSetApiKeyResultJs, AiSettingsResultJs,
    AiSettingsSnapshotJs,
};
#[cfg(feature = "client")]
use xcpc_app::{
    AiConnectionTestResponseJs, AiConnectionTestResultJs, AiFetchModelsResultJs, AiFetchedModelJs,
    AiProbeRequestJs,
};

#[cfg(feature = "client")]
use crate::config::infer_vision_support;
use crate::config::{
    AiConfig, DEFAULT_MAX_TOOL_STEPS, ModelConfig, ProviderConfig, ProviderPreset, ReasoningEffort,
    WireProtocol, ai_config_path, ensure_ai_config_file, load_ai_config, provider_presets,
    save_ai_config,
};
use crate::credentials::{
    AiCredentialStore, CredentialBackend, CredentialSource, fallback_credentials_path,
};

fn parse_wire_protocol(raw: &str) -> WireProtocol {
    match raw.trim() {
        "responses" => WireProtocol::Responses,
        _ => WireProtocol::ChatCompletions,
    }
}

fn parse_reasoning_effort(raw: Option<&str>) -> ReasoningEffort {
    match raw.map(str::trim) {
        Some("none") => ReasoningEffort::None,
        Some("low") => ReasoningEffort::Low,
        Some("medium") => ReasoningEffort::Medium,
        Some("high") => ReasoningEffort::High,
        _ => ReasoningEffort::Default,
    }
}

fn model_to_js(m: ModelConfig) -> AiModelConfigJs {
    let reasoning_effort = match m.reasoning_effort {
        ReasoningEffort::Default => None,
        other => Some(other.as_str().to_owned()),
    };
    AiModelConfigJs {
        id: m.id,
        name: m.name,
        vision: m.vision,
        reasoning_effort,
    }
}

fn model_from_js(m: AiModelConfigJs) -> ModelConfig {
    ModelConfig {
        id: m.id,
        name: m.name,
        vision: m.vision,
        reasoning_effort: parse_reasoning_effort(m.reasoning_effort.as_deref()),
    }
}

fn provider_to_js(p: ProviderConfig) -> AiProviderConfigJs {
    AiProviderConfigJs {
        id: p.id,
        name: p.name,
        protocol: p.protocol.as_str().to_owned(),
        base_url: p.base_url,
        api_key_env: p.api_key_env,
        headers: if p.headers.is_empty() {
            None
        } else {
            Some(p.headers)
        },
        temperature: p.temperature.map(f64::from),
        models: p.models.into_iter().map(model_to_js).collect(),
    }
}

fn provider_from_js(p: AiProviderConfigJs) -> ProviderConfig {
    ProviderConfig {
        id: p.id,
        name: p.name,
        protocol: parse_wire_protocol(&p.protocol),
        base_url: p.base_url,
        api_key_env: p.api_key_env,
        headers: p.headers.unwrap_or_default(),
        temperature: p.temperature.map(|t| t as f32),
        models: p.models.into_iter().map(model_from_js).collect(),
    }
}

fn config_to_js(c: AiConfig) -> AiConfigJs {
    AiConfigJs {
        default_provider: c.default_provider,
        default_model: c.default_model,
        max_tool_steps: u32::try_from(c.max_tool_steps).unwrap_or(u32::MAX),
        proxy: c.proxy,
        providers: c.providers.into_iter().map(provider_to_js).collect(),
    }
}

fn config_from_js(c: AiConfigJs) -> AiConfig {
    AiConfig {
        default_provider: c.default_provider,
        default_model: c.default_model,
        max_tool_steps: c.max_tool_steps as usize,
        proxy: c.proxy,
        providers: c.providers.into_iter().map(provider_from_js).collect(),
    }
}

fn preset_to_js(p: ProviderPreset) -> AiProviderPresetJs {
    AiProviderPresetJs {
        id: p.id.to_owned(),
        name: p.name.to_owned(),
        protocol: p.protocol.as_str().to_owned(),
        base_url: p.base_url.to_owned(),
        requires_api_key: p.requires_api_key,
    }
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

fn build_settings_snapshot(data_dir: &Path, config: AiConfig) -> AiSettingsSnapshotJs {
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
                AiProviderCredentialStatusJs {
                    has_api_key: cred.api_key.is_some(),
                    source: source_label(&cred.source).to_owned(),
                }
            }
            Err(_) => AiProviderCredentialStatusJs {
                has_api_key: false,
                source: "none".to_owned(),
            },
        };
        credentials.insert(provider.id.clone(), status);
    }

    AiSettingsSnapshotJs {
        config: config_to_js(config),
        config_path: ai_config_path(data_dir).display().to_string(),
        credentials,
        fallback_credentials_path: fallback_credentials_path(data_dir).display().to_string(),
        using_fallback_credentials: using_fallback,
        presets: provider_presets().into_iter().map(preset_to_js).collect(),
    }
}

/// Loads `<dataDir>/ai/ai.toml` and per-provider credential status (no raw keys returned).
pub fn get_settings(data_dir: Option<&Path>) -> AiSettingsResultJs {
    let dir = match require_data_dir(data_dir) {
        Ok(d) => d,
        Err(e) => return AiSettingsResultJs::err("io", e),
    };
    let config = match load_ai_config(dir) {
        Ok(cfg) => cfg,
        Err(e) => return AiSettingsResultJs::err("config", format!("读取 ai.toml 失败：{e}")),
    };
    AiSettingsResultJs::ok(build_settings_snapshot(dir, config))
}

/// Validates and atomically persists `<dataDir>/ai/ai.toml` via `toml_edit`.
pub fn save_settings(data_dir: Option<&Path>, config_js: AiConfigJs) -> AiSettingsResultJs {
    let dir = match require_data_dir(data_dir) {
        Ok(d) => d,
        Err(e) => return AiSettingsResultJs::err("io", e),
    };
    let mut config = config_from_js(config_js);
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
        return AiSettingsResultJs::err("io", format!("保存 ai.toml 失败：{e}"));
    }
    AiSettingsResultJs::ok(build_settings_snapshot(dir, config))
}

/// Stores (or clears, when empty) a provider's API key via OS keyring with `0600` file fallback.
pub fn set_provider_api_key(
    data_dir: Option<&Path>,
    provider_id: &str,
    api_key: &str,
) -> AiSetApiKeyResultJs {
    let dir = match require_data_dir(data_dir) {
        Ok(d) => d,
        Err(e) => return AiSetApiKeyResultJs::err("io", e),
    };
    let pid = provider_id.trim();
    if pid.is_empty() {
        return AiSetApiKeyResultJs::err("invalid_input", "服务商 ID 不能为空");
    }
    let store = AiCredentialStore::new(dir);
    let trimmed = api_key.trim();
    let resp = if trimmed.is_empty() {
        if let Err(e) = store.delete_api_key(pid) {
            return AiSetApiKeyResultJs::err("io", format!("清除 API Key 失败：{e}"));
        }
        AiSetApiKeyResponseJs {
            provider_id: pid.to_owned(),
            has_api_key: false,
            backend: "none".to_owned(),
            fallback_path: None,
        }
    } else {
        match store.set_api_key(pid, trimmed) {
            Ok(CredentialBackend::Keyring) => AiSetApiKeyResponseJs {
                provider_id: pid.to_owned(),
                has_api_key: true,
                backend: "keyring".to_owned(),
                fallback_path: None,
            },
            Ok(CredentialBackend::FallbackFile) => AiSetApiKeyResponseJs {
                provider_id: pid.to_owned(),
                has_api_key: true,
                backend: "fallback_file".to_owned(),
                fallback_path: Some(store.fallback_path().display().to_string()),
            },
            Err(e) => return AiSetApiKeyResultJs::err("io", format!("保存 API Key 失败：{e}")),
        }
    };
    AiSetApiKeyResultJs::ok(resp)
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
    req: &AiProbeRequestJs,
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

    cfg.headers = req.headers.clone().unwrap_or_default();
    Ok(cfg)
}

#[cfg(feature = "client")]
pub(crate) async fn test_provider_connection_with_keyring(
    data_dir: Option<PathBuf>,
    req: AiProbeRequestJs,
    keyring_backend: Option<std::sync::Arc<dyn crate::credentials::KeyringBackend>>,
) -> AiConnectionTestResultJs {
    let cfg = match tokio::task::spawn_blocking(move || {
        build_probe_client_config(data_dir.as_deref(), &req, keyring_backend)
    })
    .await
    {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return AiConnectionTestResultJs::err("config", e),
        Err(e) => return AiConnectionTestResultJs::err("io", format!("准备探测配置失败：{e}")),
    };
    let res = crate::client::test_connection(&cfg, None).await;
    AiConnectionTestResultJs::ok(AiConnectionTestResponseJs {
        ok: res.ok,
        status: res.status.map(u32::from),
        latency_ms: res.latency_ms as f64,
        model_count: res
            .model_count
            .map(|c| u32::try_from(c).unwrap_or(u32::MAX)),
        error_code: res.error_code,
        error: res.error,
    })
}

/// Probes connectivity to `{base_url}/models` asynchronously and returns latency + status.
#[cfg(feature = "client")]
pub async fn test_provider_connection(
    data_dir: Option<PathBuf>,
    req: AiProbeRequestJs,
) -> AiConnectionTestResultJs {
    test_provider_connection_with_keyring(data_dir, req, None).await
}

#[cfg(feature = "client")]
pub(crate) async fn fetch_provider_models_with_keyring(
    data_dir: Option<PathBuf>,
    req: AiProbeRequestJs,
    keyring_backend: Option<std::sync::Arc<dyn crate::credentials::KeyringBackend>>,
) -> AiFetchModelsResultJs {
    let cfg = match tokio::task::spawn_blocking(move || {
        build_probe_client_config(data_dir.as_deref(), &req, keyring_backend)
    })
    .await
    {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return AiFetchModelsResultJs::err("config", e),
        Err(e) => return AiFetchModelsResultJs::err("io", format!("准备探测配置失败：{e}")),
    };
    match crate::client::fetch_models(&cfg, None).await {
        Ok(list) => {
            let models = list
                .into_iter()
                .map(|m| {
                    let vision = infer_vision_support(&m.id);
                    AiFetchedModelJs {
                        name: m.id.clone(),
                        id: m.id,
                        owned_by: m.owned_by,
                        vision,
                    }
                })
                .collect();
            AiFetchModelsResultJs::ok(models)
        }
        Err(e) => AiFetchModelsResultJs::err(e.error_code(), e.to_string()),
    }
}

/// Fetches `{base_url}/models` asynchronously and enriches each model with vision heuristic.
#[cfg(feature = "client")]
pub async fn fetch_provider_models(
    data_dir: Option<PathBuf>,
    req: AiProbeRequestJs,
) -> AiFetchModelsResultJs {
    fetch_provider_models_with_keyring(data_dir, req, None).await
}

#[cfg(all(test, feature = "client"))]
pub(crate) fn build_probe_client_config_for_test(
    data_dir: Option<&Path>,
    req: &AiProbeRequestJs,
    keyring_backend: Option<std::sync::Arc<dyn crate::credentials::KeyringBackend>>,
) -> Result<crate::client::ClientConfig, String> {
    build_probe_client_config(data_dir, req, keyring_backend)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_sanitization() {
        let dir = tempfile::tempdir().unwrap();
        let initial = get_settings(Some(dir.path()));
        assert!(initial.ok);
        let snap = initial.snapshot.unwrap();
        assert!(snap.config.providers.is_empty());
        assert_eq!(snap.config.max_tool_steps as usize, DEFAULT_MAX_TOOL_STEPS);
        assert_eq!(snap.presets.len(), 6);

        let cfg = AiConfigJs {
            default_provider: Some("deepseek".into()),
            default_model: Some("deepseek-chat".into()),
            max_tool_steps: 30,
            proxy: Some("  http://127.0.0.1:7890  ".into()),
            providers: vec![AiProviderConfigJs {
                id: " deepseek ".into(),
                name: " DeepSeek ".into(),
                protocol: "chat-completions".into(),
                base_url: "https://api.deepseek.com/v1/".into(),
                api_key_env: None,
                headers: None,
                temperature: None,
                models: vec![AiModelConfigJs {
                    id: "deepseek-chat".into(),
                    name: String::new(),
                    vision: false,
                    reasoning_effort: None,
                }],
            }],
        };
        let saved = save_settings(Some(dir.path()), cfg);
        assert!(saved.ok, "{:?}", saved.error);
        let saved_snap = saved.snapshot.unwrap();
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

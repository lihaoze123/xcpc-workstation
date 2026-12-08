//! Global AI configuration (`<dataDir>/ai/ai.toml`) with `toml_edit` round-trip preservation.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use toml_edit::{ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value, value};

/// Default maximum consecutive tool-calling steps per user turn.
pub const DEFAULT_MAX_TOOL_STEPS: usize = 25;

/// Directory name under `<dataDir>` for all AI agent state.
pub const AI_DIR_NAME: &str = "ai";

/// File name of the global AI configuration file under `<dataDir>/ai/`.
pub const AI_CONFIG_FILE_NAME: &str = "ai.toml";

const STARTER_AI_TOML: &str = "\
# 内置 AI 助手配置（API Key 托管于系统钥匙串或环境变量，不在此文件落盘）
# proxy = \"http://127.0.0.1:7890\"  # 可选：显式 HTTP/HTTPS/SOCKS5 代理，缺省自动遵循系统环境变量
";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("failed to read or write {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid ai.toml syntax: {0}")]
    TomlEdit(#[from] toml_edit::TomlError),
    #[error("invalid ai.toml schema: {0}")]
    TomlDe(#[from] toml::de::Error),
}

/// Wire protocol spoken by an AI provider endpoint.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WireProtocol {
    #[default]
    ChatCompletions,
    Responses,
}

impl WireProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            WireProtocol::ChatCompletions => "chat-completions",
            WireProtocol::Responses => "responses",
        }
    }
}

impl fmt::Display for WireProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for WireProtocol {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "chat-completions" | "chat_completions" => Ok(WireProtocol::ChatCompletions),
            "responses" => Ok(WireProtocol::Responses),
            other => Err(format!("unknown wire protocol: {other:?}")),
        }
    }
}

/// Reasoning effort level for thinking/reasoning models.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReasoningEffort {
    /// Omit reasoning effort parameter from API requests.
    #[default]
    Default,
    None,
    Low,
    Medium,
    High,
}

impl ReasoningEffort {
    pub fn as_str(self) -> &'static str {
        match self {
            ReasoningEffort::Default => "default",
            ReasoningEffort::None => "none",
            ReasoningEffort::Low => "low",
            ReasoningEffort::Medium => "medium",
            ReasoningEffort::High => "high",
        }
    }

    pub fn is_default(&self) -> bool {
        matches!(self, ReasoningEffort::Default)
    }
}

impl fmt::Display for ReasoningEffort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ReasoningEffort {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "default" | "" => Ok(ReasoningEffort::Default),
            "none" => Ok(ReasoningEffort::None),
            "low" => Ok(ReasoningEffort::Low),
            "medium" => Ok(ReasoningEffort::Medium),
            "high" => Ok(ReasoningEffort::High),
            other => Err(format!("unknown reasoning effort: {other:?}")),
        }
    }
}

/// Per-model configuration under `[[providers.models]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelConfig {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub vision: bool,
    #[serde(default, skip_serializing_if = "ReasoningEffort::is_default")]
    pub reasoning_effort: ReasoningEffort,
}

impl ModelConfig {
    /// Creates a new model entry with heuristic vision support detection.
    pub fn with_inferred_vision(id: impl Into<String>, name: impl Into<String>) -> Self {
        let id = id.into();
        let vision = infer_vision_support(&id);
        Self {
            id,
            name: name.into(),
            vision,
            reasoning_effort: ReasoningEffort::Default,
        }
    }
}

/// Provider configuration under `[[providers]]`.
///
/// Note: API keys are NEVER stored in `ProviderConfig` or `ai.toml`; they are resolved
/// via `credentials::AiCredentialStore` (`api_key_env` -> OS keyring -> 0600 fallback file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub protocol: WireProtocol,
    #[serde(default)]
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelConfig>,
}

fn default_max_tool_steps() -> usize {
    DEFAULT_MAX_TOOL_STEPS
}

/// Top-level schema of `<dataDir>/ai/ai.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(default = "default_max_tool_steps")]
    pub max_tool_steps: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<ProviderConfig>,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            default_provider: None,
            default_model: None,
            max_tool_steps: DEFAULT_MAX_TOOL_STEPS,
            proxy: None,
            providers: Vec::new(),
        }
    }
}

impl AiConfig {
    /// Finds a provider by its `id`.
    pub fn find_provider(&self, provider_id: &str) -> Option<&ProviderConfig> {
        self.providers.iter().find(|p| p.id == provider_id)
    }

    /// Finds a `(provider, model)` pair by their IDs.
    pub fn find_model(
        &self,
        provider_id: &str,
        model_id: &str,
    ) -> Option<(&ProviderConfig, &ModelConfig)> {
        let provider = self.find_provider(provider_id)?;
        let model = provider.models.iter().find(|m| m.id == model_id)?;
        Some((provider, model))
    }

    /// Resolves the configured default `(provider, model)`, falling back to the first
    /// available model if defaults are unset or stale.
    pub fn resolve_default(&self) -> Option<(&ProviderConfig, &ModelConfig)> {
        if let (Some(pid), Some(mid)) = (&self.default_provider, &self.default_model)
            && let Some(found) = self.find_model(pid, mid)
        {
            return Some(found);
        }
        if let Some(pid) = &self.default_provider
            && let Some(provider) = self.find_provider(pid)
            && let Some(model) = provider.models.first()
        {
            return Some((provider, model));
        }
        for provider in &self.providers {
            if let Some(model) = provider.models.first() {
                return Some((provider, model));
            }
        }
        None
    }
}

/// Returns `<dataDir>/ai`.
pub fn ai_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(AI_DIR_NAME)
}

/// Returns `<dataDir>/ai/ai.toml`.
pub fn ai_config_path(data_dir: &Path) -> PathBuf {
    ai_dir(data_dir).join(AI_CONFIG_FILE_NAME)
}

/// Parses an `ai.toml` document string into [`AiConfig`].
pub fn parse_ai_config(raw: &str) -> Result<AiConfig, ConfigError> {
    let mut cfg: AiConfig = toml::from_str(raw)?;
    if cfg.max_tool_steps == 0 {
        cfg.max_tool_steps = DEFAULT_MAX_TOOL_STEPS;
    }
    normalize_empty_options(&mut cfg);
    Ok(cfg)
}

fn normalize_empty_options(cfg: &mut AiConfig) {
    if cfg
        .default_provider
        .as_deref()
        .is_some_and(|s| s.trim().is_empty())
    {
        cfg.default_provider = None;
    }
    if cfg
        .default_model
        .as_deref()
        .is_some_and(|s| s.trim().is_empty())
    {
        cfg.default_model = None;
    }
    if cfg.proxy.as_deref().is_some_and(|s| s.trim().is_empty()) {
        cfg.proxy = None;
    }
    for provider in &mut cfg.providers {
        if provider
            .api_key_env
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            provider.api_key_env = None;
        }
    }
}

/// Loads `<dataDir>/ai/ai.toml`, returning [`AiConfig::default`] if the file does not exist yet.
pub fn load_ai_config(data_dir: &Path) -> Result<AiConfig, ConfigError> {
    load_ai_config_from_path(&ai_config_path(data_dir))
}

/// Loads an `ai.toml` file from an explicit path, returning [`AiConfig::default`] if absent.
pub fn load_ai_config_from_path(path: &Path) -> Result<AiConfig, ConfigError> {
    match fs::read_to_string(path) {
        Ok(raw) => parse_ai_config(&raw),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AiConfig::default()),
        Err(e) => Err(ConfigError::Io {
            path: path.display().to_string(),
            source: e,
        }),
    }
}

/// Ensures `<dataDir>/ai/ai.toml` exists on disk (creating a starter file if absent)
/// and returns its path.
pub fn ensure_ai_config_file(data_dir: &Path) -> Result<PathBuf, ConfigError> {
    let path = ai_config_path(data_dir);
    if !path.is_file() {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| ConfigError::Io {
                path: parent.display().to_string(),
                source: e,
            })?;
        }
        let starter = format!("{STARTER_AI_TOML}max_tool_steps = {DEFAULT_MAX_TOOL_STEPS}\n");
        xcpc_storage::write_atomic(&path, starter.as_bytes()).map_err(|e| ConfigError::Io {
            path: path.display().to_string(),
            source: e,
        })?;
    }
    Ok(path)
}

/// Atomically saves `config` to `<dataDir>/ai/ai.toml` using `toml_edit`, preserving
/// existing comments, key ordering, and unknown/advanced fields.
pub fn save_ai_config(data_dir: &Path, config: &AiConfig) -> Result<PathBuf, ConfigError> {
    let path = ai_config_path(data_dir);
    save_ai_config_to_path(&path, config)?;
    Ok(path)
}

/// Atomically saves `config` to an explicit `ai.toml` path using `toml_edit`.
pub fn save_ai_config_to_path(path: &Path, config: &AiConfig) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| ConfigError::Io {
            path: parent.display().to_string(),
            source: e,
        })?;
    }

    let existing = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => STARTER_AI_TOML.to_owned(),
        Err(e) => {
            return Err(ConfigError::Io {
                path: path.display().to_string(),
                source: e,
            });
        }
    };

    let updated = apply_ai_config_toml_edit(&existing, config)?;
    xcpc_storage::write_atomic(path, updated.as_bytes()).map_err(|e| ConfigError::Io {
        path: path.display().to_string(),
        source: e,
    })
}

/// Merges `config` into an existing `ai.toml` string via `toml_edit`, preserving
/// comments, key ordering, and unknown fields at root, provider, and model levels.
pub fn apply_ai_config_toml_edit(existing: &str, config: &AiConfig) -> Result<String, ConfigError> {
    let mut doc: DocumentMut = existing.parse()?;
    let root = doc.as_table_mut();

    set_or_remove_opt_str(root, "default_provider", config.default_provider.as_deref());
    set_or_remove_opt_str(root, "default_model", config.default_model.as_deref());
    let steps = if config.max_tool_steps == 0 {
        DEFAULT_MAX_TOOL_STEPS
    } else {
        config.max_tool_steps
    };
    set_int_preserving_decor(root, "max_tool_steps", steps as i64);
    set_or_remove_opt_str(root, "proxy", config.proxy.as_deref());

    // Index existing [[providers]] tables by their `id` so we can preserve comments,
    // key ordering, and unknown fields when saving.
    let mut existing_providers: BTreeMap<String, Table> = BTreeMap::new();
    if let Some(Item::ArrayOfTables(aot)) = root.get("providers") {
        for tbl in aot.iter() {
            if let Some(id) = tbl.get("id").and_then(Item::as_str) {
                existing_providers.insert(id.to_owned(), tbl.clone());
            }
        }
    }

    if config.providers.is_empty() {
        root.remove("providers");
    } else {
        let mut new_providers = ArrayOfTables::new();
        for provider in &config.providers {
            let mut tbl = existing_providers.remove(&provider.id).unwrap_or_default();
            apply_provider_table(&mut tbl, provider);
            new_providers.push(tbl);
        }
        root.insert("providers", Item::ArrayOfTables(new_providers));
    }

    Ok(doc.to_string())
}

fn apply_provider_table(tbl: &mut Table, provider: &ProviderConfig) {
    set_str_preserving_decor(tbl, "id", &provider.id);
    set_str_preserving_decor(tbl, "name", &provider.name);
    set_str_preserving_decor(tbl, "protocol", provider.protocol.as_str());
    set_str_preserving_decor(tbl, "base_url", &provider.base_url);
    set_or_remove_opt_str(tbl, "api_key_env", provider.api_key_env.as_deref());
    set_or_remove_headers(tbl, &provider.headers);
    set_or_remove_opt_f32(tbl, "temperature", provider.temperature);

    // Explicitly never allow `api_key` to be written into `ai.toml`.
    // (Leave unknown keys untouched otherwise.)

    let mut existing_models: BTreeMap<String, Table> = BTreeMap::new();
    if let Some(Item::ArrayOfTables(aot)) = tbl.get("models") {
        for mtbl in aot.iter() {
            if let Some(id) = mtbl.get("id").and_then(Item::as_str) {
                existing_models.insert(id.to_owned(), mtbl.clone());
            }
        }
    }

    if provider.models.is_empty() {
        tbl.remove("models");
    } else {
        let mut new_models = ArrayOfTables::new();
        for model in &provider.models {
            let mut mtbl = existing_models.remove(&model.id).unwrap_or_default();
            apply_model_table(&mut mtbl, model);
            new_models.push(mtbl);
        }
        tbl.insert("models", Item::ArrayOfTables(new_models));
    }
}

fn apply_model_table(tbl: &mut Table, model: &ModelConfig) {
    set_str_preserving_decor(tbl, "id", &model.id);
    set_str_preserving_decor(tbl, "name", &model.name);
    set_bool_preserving_decor(tbl, "vision", model.vision);
    if model.reasoning_effort.is_default() {
        tbl.remove("reasoning_effort");
    } else {
        set_str_preserving_decor(tbl, "reasoning_effort", model.reasoning_effort.as_str());
    }
}

fn replace_value_preserving_decor(tbl: &mut Table, key: &str, new_val: Value) {
    if let Some(existing_item) = tbl.get_mut(key)
        && let Some(existing_val) = existing_item.as_value_mut()
    {
        let decor = existing_val.decor().clone();
        *existing_val = new_val;
        *existing_val.decor_mut() = decor;
        return;
    }
    tbl.insert(key, value(new_val));
}

fn set_str_preserving_decor(tbl: &mut Table, key: &str, val: &str) {
    replace_value_preserving_decor(tbl, key, Value::from(val));
}

fn set_int_preserving_decor(tbl: &mut Table, key: &str, val: i64) {
    replace_value_preserving_decor(tbl, key, Value::from(val));
}

fn set_bool_preserving_decor(tbl: &mut Table, key: &str, val: bool) {
    replace_value_preserving_decor(tbl, key, Value::from(val));
}

fn set_or_remove_opt_str(tbl: &mut Table, key: &str, val: Option<&str>) {
    match val.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => set_str_preserving_decor(tbl, key, v),
        None => {
            tbl.remove(key);
        }
    }
}

fn set_or_remove_opt_f32(tbl: &mut Table, key: &str, val: Option<f32>) {
    match val {
        Some(v) => {
            // Round to 6 decimal places to avoid f32->f64 noise like 0.20000000298023224.
            let clean = ((v as f64) * 1_000_000.0).round() / 1_000_000.0;
            replace_value_preserving_decor(tbl, key, Value::from(clean));
        }
        None => {
            tbl.remove(key);
        }
    }
}

fn set_or_remove_headers(tbl: &mut Table, headers: &BTreeMap<String, String>) {
    if headers.is_empty() {
        tbl.remove("headers");
        return;
    }
    if let Some(existing) = tbl.get_mut("headers") {
        if let Some(inline) = existing.as_inline_table_mut() {
            let keys_to_remove: Vec<String> = inline
                .iter()
                .map(|(k, _)| k.to_owned())
                .filter(|k| !headers.contains_key(k))
                .collect();
            for k in keys_to_remove {
                inline.remove(&k);
            }
            for (k, v) in headers {
                inline.insert(k, Value::from(v.as_str()));
            }
            return;
        }
        if let Some(sub) = existing.as_table_mut() {
            let keys_to_remove: Vec<String> = sub
                .iter()
                .map(|(k, _)| k.to_owned())
                .filter(|k| !headers.contains_key(k))
                .collect();
            for k in keys_to_remove {
                sub.remove(&k);
            }
            for (k, v) in headers {
                set_str_preserving_decor(sub, k, v);
            }
            return;
        }
    }
    let mut inline = InlineTable::new();
    for (k, v) in headers {
        inline.insert(k, Value::from(v.as_str()));
    }
    tbl.insert("headers", Item::Value(Value::InlineTable(inline)));
}

/// Heuristically infers whether a model ID supports multimodal image input.
///
/// Users can always override this boolean per model in Settings -> AI.
pub fn infer_vision_support(model_id: &str) -> bool {
    let lower = model_id.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    let short = lower.rsplit('/').next().unwrap_or(&lower);

    // Explicit non-vision exclusions first.
    const NON_VISION_PATTERNS: &[&str] = &[
        "embedding",
        "whisper",
        "tts",
        "rerank",
        "moderation",
        "gpt-3.5",
        "o1-mini",
        "o1-preview",
        "o3-mini",
        "deepseek-chat",
        "deepseek-reasoner",
        "deepseek-coder",
        "deepseek-r1",
        "deepseek-v3",
        "deepseek-v2",
        "codestral",
        "qwen-coder",
        "qwen2.5-coder",
        "qwen3-coder",
    ];
    if NON_VISION_PATTERNS.iter().any(|pat| short.contains(pat)) {
        return false;
    }

    // Known vision-capable model families & markers.
    const VISION_PREFIXES: &[&str] = &[
        "gpt-4o",
        "gpt-4-turbo",
        "gpt-4-vision",
        "gpt-4.1",
        "gpt-4.5",
        "gpt-5",
        "chatgpt-4o",
        "o1",
        "o3",
        "o4-mini",
        "claude-3",
        "claude-4",
        "claude-sonnet-4",
        "claude-opus-4",
        "claude-haiku-4",
        "gemini-1.5",
        "gemini-2",
        "gemini-3",
        "gemini-pro-vision",
        "qwen-vl",
        "qwen2-vl",
        "qwen2.5-vl",
        "qwen3-vl",
        "qvq",
        "glm-4v",
        "glm-4.5v",
        "glm-4.6v",
        "kimi-vl",
        "kimi-k2.5",
        "llava",
        "pixtral",
        "internvl",
        "minicpm-v",
        "llama-4",
        "grok-2-vision",
        "grok-3",
        "grok-4",
    ];
    if VISION_PREFIXES
        .iter()
        .any(|prefix| short.starts_with(prefix))
    {
        return true;
    }

    const VISION_MARKERS: &[&str] = &["vision", "-vl", "_vl", "vl-"];
    VISION_MARKERS.iter().any(|marker| short.contains(marker))
}

/// Built-in provider preset seed for quick setup in Settings -> AI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderPreset {
    pub id: String,
    pub name: String,
    pub protocol: WireProtocol,
    pub base_url: String,
    pub requires_api_key: bool,
    pub default_models: Vec<ModelConfig>,
}

impl ProviderPreset {
    /// Converts this preset into an editable [`ProviderConfig`].
    pub fn to_provider_config(&self) -> ProviderConfig {
        ProviderConfig {
            id: self.id.clone(),
            name: self.name.clone(),
            protocol: self.protocol,
            base_url: self.base_url.clone(),
            api_key_env: None,
            headers: BTreeMap::new(),
            temperature: None,
            models: self.default_models.clone(),
        }
    }
}

/// Returns all built-in provider preset seeds (`openai`, `deepseek`, `openrouter`,
/// `siliconflow`, `ollama`, `custom`).
pub fn provider_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            id: "openai".to_owned(),
            name: "OpenAI".to_owned(),
            protocol: WireProtocol::Responses,
            base_url: "https://api.openai.com/v1".to_owned(),
            requires_api_key: true,
            default_models: vec![
                ModelConfig {
                    id: "gpt-5".to_owned(),
                    name: "GPT-5".to_owned(),
                    vision: true,
                    reasoning_effort: ReasoningEffort::Medium,
                },
                ModelConfig {
                    id: "gpt-4.1".to_owned(),
                    name: "GPT-4.1".to_owned(),
                    vision: true,
                    reasoning_effort: ReasoningEffort::Default,
                },
            ],
        },
        ProviderPreset {
            id: "deepseek".to_owned(),
            name: "DeepSeek".to_owned(),
            protocol: WireProtocol::ChatCompletions,
            base_url: "https://api.deepseek.com/v1".to_owned(),
            requires_api_key: true,
            default_models: vec![
                ModelConfig {
                    id: "deepseek-chat".to_owned(),
                    name: "DeepSeek V3".to_owned(),
                    vision: false,
                    reasoning_effort: ReasoningEffort::Default,
                },
                ModelConfig {
                    id: "deepseek-reasoner".to_owned(),
                    name: "DeepSeek R1".to_owned(),
                    vision: false,
                    reasoning_effort: ReasoningEffort::Medium,
                },
            ],
        },
        ProviderPreset {
            id: "openrouter".to_owned(),
            name: "OpenRouter".to_owned(),
            protocol: WireProtocol::ChatCompletions,
            base_url: "https://openrouter.ai/api/v1".to_owned(),
            requires_api_key: true,
            default_models: vec![
                ModelConfig {
                    id: "anthropic/claude-sonnet-4".to_owned(),
                    name: "Claude Sonnet 4".to_owned(),
                    vision: true,
                    reasoning_effort: ReasoningEffort::Default,
                },
                ModelConfig {
                    id: "google/gemini-2.5-pro".to_owned(),
                    name: "Gemini 2.5 Pro".to_owned(),
                    vision: true,
                    reasoning_effort: ReasoningEffort::Default,
                },
            ],
        },
        ProviderPreset {
            id: "siliconflow".to_owned(),
            name: "SiliconFlow".to_owned(),
            protocol: WireProtocol::ChatCompletions,
            base_url: "https://api.siliconflow.cn/v1".to_owned(),
            requires_api_key: true,
            default_models: vec![
                ModelConfig {
                    id: "deepseek-ai/DeepSeek-V3".to_owned(),
                    name: "DeepSeek V3".to_owned(),
                    vision: false,
                    reasoning_effort: ReasoningEffort::Default,
                },
                ModelConfig {
                    id: "deepseek-ai/DeepSeek-R1".to_owned(),
                    name: "DeepSeek R1".to_owned(),
                    vision: false,
                    reasoning_effort: ReasoningEffort::Medium,
                },
            ],
        },
        ProviderPreset {
            id: "ollama".to_owned(),
            name: "Ollama".to_owned(),
            protocol: WireProtocol::ChatCompletions,
            base_url: "http://127.0.0.1:11434/v1".to_owned(),
            requires_api_key: false,
            default_models: Vec::new(),
        },
        ProviderPreset {
            id: "custom".to_owned(),
            name: "Custom".to_owned(),
            protocol: WireProtocol::ChatCompletions,
            base_url: String::new(),
            requires_api_key: true,
            default_models: Vec::new(),
        },
    ]
}

/// Looks up a built-in provider preset by ID.
pub fn provider_preset(id: &str) -> Option<ProviderPreset> {
    let needle = id.trim().to_ascii_lowercase();
    provider_presets().into_iter().find(|p| p.id == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_missing_returns_default() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = load_ai_config(dir.path()).unwrap();
        assert_eq!(cfg.max_tool_steps, DEFAULT_MAX_TOOL_STEPS);
        assert!(cfg.default_provider.is_none());
        assert!(cfg.default_model.is_none());
        assert!(cfg.proxy.is_none());
        assert!(cfg.providers.is_empty());
    }

    #[test]
    fn toml_edit_round_trip_preserves_comments_order_and_unknown_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = ai_config_path(dir.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();

        let original = r#"# Top comment that must stay
default_provider = "deepseek" # inline comment on provider
default_model = "deepseek-chat"
max_tool_steps = 25
# proxy = "http://127.0.0.1:7890"
custom_top_flag = true

[experimental]
feature_x = "keep-me"

[[providers]]
# Provider comment
id = "deepseek"
name = "DeepSeek"
protocol = "chat-completions" # keep protocol comment
base_url = "https://api.deepseek.com/v1"
api_key_env = "DEEPSEEK_API_KEY"
headers = { "X-Custom" = "v1" }
temperature = 0.2
unknown_provider_key = "preserve-provider-extra"

[[providers.models]]
id = "deepseek-chat"
name = "DeepSeek V3"
vision = false
unknown_model_key = 42

[[providers.models]]
id = "deepseek-reasoner"
name = "DeepSeek R1"
vision = false
reasoning_effort = "medium"
"#;
        fs::write(&path, original).unwrap();

        let mut cfg = load_ai_config(dir.path()).unwrap();
        assert_eq!(cfg.default_provider.as_deref(), Some("deepseek"));
        assert_eq!(cfg.providers.len(), 1);
        assert_eq!(
            cfg.providers[0].api_key_env.as_deref(),
            Some("DEEPSEEK_API_KEY")
        );
        assert_eq!(
            cfg.providers[0].headers.get("X-Custom").map(String::as_str),
            Some("v1")
        );
        assert_eq!(cfg.providers[0].temperature, Some(0.2));

        // Mutate a few fields and add a second provider.
        cfg.max_tool_steps = 40;
        cfg.proxy = Some("socks5://127.0.0.1:1080".to_owned());
        cfg.providers[0].name = "DeepSeek Official".to_owned();
        cfg.providers[0]
            .headers
            .insert("X-Second".to_owned(), "v2".to_owned());
        cfg.providers[0].models[0].vision = true;
        cfg.providers
            .push(provider_preset("openai").unwrap().to_provider_config());

        save_ai_config(dir.path(), &cfg).unwrap();

        let saved_raw = fs::read_to_string(&path).unwrap();
        assert!(saved_raw.contains("# Top comment that must stay"));
        assert!(saved_raw.contains("# inline comment on provider"));
        assert!(saved_raw.contains("# keep protocol comment"));
        assert!(saved_raw.contains("custom_top_flag = true"));
        assert!(saved_raw.contains("[experimental]"));
        assert!(saved_raw.contains("feature_x = \"keep-me\""));
        assert!(saved_raw.contains("unknown_provider_key = \"preserve-provider-extra\""));
        assert!(saved_raw.contains("unknown_model_key = 42"));
        assert!(saved_raw.contains("max_tool_steps = 40"));
        assert!(saved_raw.contains("proxy = \"socks5://127.0.0.1:1080\""));

        // Verify key order of default_provider before default_model before max_tool_steps.
        let p_dp = saved_raw.find("default_provider =").unwrap();
        let p_dm = saved_raw.find("default_model =").unwrap();
        let p_ms = saved_raw.find("max_tool_steps =").unwrap();
        assert!(p_dp < p_dm && p_dm < p_ms);

        // Reload and verify semantic equality.
        let reloaded = load_ai_config(dir.path()).unwrap();
        assert_eq!(reloaded.max_tool_steps, 40);
        assert_eq!(reloaded.proxy.as_deref(), Some("socks5://127.0.0.1:1080"));
        assert_eq!(reloaded.providers.len(), 2);
        assert_eq!(reloaded.providers[0].name, "DeepSeek Official");
        assert!(reloaded.providers[0].models[0].vision);
        assert_eq!(
            reloaded.providers[0]
                .headers
                .get("X-Second")
                .map(String::as_str),
            Some("v2")
        );
        assert_eq!(reloaded.providers[1].id, "openai");
        assert_eq!(reloaded.providers[1].protocol, WireProtocol::Responses);
    }

    #[test]
    fn clearing_optional_fields_removes_them_cleanly() {
        let mut cfg = AiConfig {
            default_provider: Some("openai".to_owned()),
            default_model: Some("gpt-5".to_owned()),
            max_tool_steps: 25,
            proxy: Some("http://127.0.0.1:7890".to_owned()),
            providers: vec![provider_preset("openai").unwrap().to_provider_config()],
        };
        let dir = tempfile::tempdir().unwrap();
        save_ai_config(dir.path(), &cfg).unwrap();

        cfg.proxy = None;
        cfg.providers[0].models[0].reasoning_effort = ReasoningEffort::Default;
        save_ai_config(dir.path(), &cfg).unwrap();

        let reloaded = load_ai_config(dir.path()).unwrap();
        assert!(reloaded.proxy.is_none());
        assert_eq!(
            reloaded.providers[0].models[0].reasoning_effort,
            ReasoningEffort::Default
        );
    }

    #[test]
    fn infer_vision_support_heuristics() {
        assert!(infer_vision_support("gpt-5"));
        assert!(infer_vision_support("gpt-4o-mini"));
        assert!(infer_vision_support("openai/gpt-4.1"));
        assert!(infer_vision_support("anthropic/claude-sonnet-4"));
        assert!(infer_vision_support("google/gemini-2.5-pro"));
        assert!(infer_vision_support("Qwen/Qwen2.5-VL-72B-Instruct"));
        assert!(infer_vision_support("llava:13b"));

        assert!(!infer_vision_support("deepseek-chat"));
        assert!(!infer_vision_support("deepseek-reasoner"));
        assert!(!infer_vision_support("deepseek-ai/DeepSeek-V3"));
        assert!(!infer_vision_support("o3-mini"));
        assert!(!infer_vision_support("text-embedding-3-large"));
        assert!(!infer_vision_support("qwen2.5-coder:32b"));
        assert!(!infer_vision_support(""));
    }

    #[test]
    fn provider_presets_cover_all_six_seeds() {
        let presets = provider_presets();
        let ids: Vec<&str> = presets.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "openai",
                "deepseek",
                "openrouter",
                "siliconflow",
                "ollama",
                "custom"
            ]
        );
        assert_eq!(
            provider_preset("openai").unwrap().protocol,
            WireProtocol::Responses
        );
        assert_eq!(
            provider_preset("deepseek").unwrap().protocol,
            WireProtocol::ChatCompletions
        );
        assert!(!provider_preset("ollama").unwrap().requires_api_key);
    }
}

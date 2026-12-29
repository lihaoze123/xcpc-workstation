use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A user-editable configuration file that failed to parse or validate, with the
/// 1-based position of the problem when known (GUI shows it next to an "Open file" action).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigFileIssue {
    /// Workspace-relative path (e.g. `training/skill-states.toml`).
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    pub message: String,
}

impl ConfigFileIssue {
    /// Builds an issue from a TOML parse error, resolving its byte span to line/column.
    pub fn from_toml(file: &str, raw: &str, err: &toml::de::Error) -> Self {
        let (line, column) = err
            .span()
            .map(|span| {
                let start = span.start.min(raw.len());
                let before = &raw[..start];
                let line = before.matches('\n').count() + 1;
                let line_start = before.rfind('\n').map_or(0, |i| i + 1);
                let column = raw[line_start..start].chars().count() + 1;
                (Some(line), Some(column))
            })
            .unwrap_or((None, None));
        Self {
            file: file.to_owned(),
            line,
            column,
            message: err.message().trim().to_owned(),
        }
    }

    /// Builds an issue without a known position (e.g. a semantic validation failure).
    pub fn new(file: &str, message: impl Into<String>) -> Self {
        Self {
            file: file.to_owned(),
            line: None,
            column: None,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ConfigFileIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.line, self.column) {
            (Some(l), Some(c)) => write!(
                f,
                "invalid {} (line {l}, column {c}): {}",
                self.file, self.message
            ),
            (Some(l), None) => write!(f, "invalid {} (line {l}): {}", self.file, self.message),
            _ => write!(f, "invalid {}: {}", self.file, self.message),
        }
    }
}

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("plugin error: {0}")]
    Plugin(#[from] xcpc_plugin::PluginError),

    #[error("storage error: {0}")]
    Storage(#[from] xcpc_storage::Error),

    #[error("platform not found or disabled: {0}")]
    PlatformNotFound(String),

    #[error("invalid data directory: {0}")]
    InvalidDataDir(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("{0}")]
    ConfigFile(ConfigFileIssue),

    #[error("progression validation error: {0}")]
    ProgressionValidation(#[from] xcpc_domain::ProgressionValidationError),
}

impl SyncError {
    /// Machine-readable error code shared across CLI and desktop.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Plugin(p) => p.code(),
            Self::Storage(s) => s.code(),
            Self::PlatformNotFound(_) => "platform_not_found",
            Self::InvalidDataDir(_) => "invalid_data_dir",
            Self::InvalidInput(_) => "invalid_input",
            Self::Io(_) => "io",
            Self::Json(_) => "json",
            Self::Sqlite(_) => "sqlite",
            Self::ProgressionValidation(_) => "invalid_progression",
            Self::ConfigFile(_) => "invalid_config",
        }
    }

    /// Concise error message preserving underlying error text without redundant prefixes.
    pub fn detail_message(&self) -> String {
        match self {
            Self::Plugin(p) => p.to_string(),
            Self::Storage(s) => s.to_string(),
            Self::PlatformNotFound(msg) => format!("platform not found or disabled: {msg}"),
            Self::InvalidDataDir(msg) => format!("invalid data directory: {msg}"),
            Self::InvalidInput(msg) => msg.clone(),
            Self::Io(err) => err.to_string(),
            Self::Json(err) => err.to_string(),
            Self::Sqlite(err) => err.to_string(),
            Self::ProgressionValidation(err) => err.to_string(),
            Self::ConfigFile(issue) => issue.to_string(),
        }
    }

    /// Optional localized user-facing error message shared across CLI and desktop.
    pub fn human_message(&self) -> Option<String> {
        match self {
            Self::Storage(s) => Some(s.human_message()),
            Self::PlatformNotFound(msg) => Some(format!("找不到或未启用平台「{msg}」。")),
            Self::InvalidDataDir(msg) => Some(format!("无法定位全局数据目录：{msg}")),
            Self::ConfigFile(issue) => Some(match issue.line {
                Some(line) => format!(
                    "配置文件 {} 第 {line} 行有误：{}",
                    issue.file, issue.message
                ),
                None => format!("配置文件 {} 有误：{}", issue.file, issue.message),
            }),
            Self::Plugin(_)
            | Self::InvalidInput(_)
            | Self::Io(_)
            | Self::Json(_)
            | Self::Sqlite(_)
            | Self::ProgressionValidation(_) => None,
        }
    }
}

pub type Result<T> = std::result::Result<T, SyncError>;

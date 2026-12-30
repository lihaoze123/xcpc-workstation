//! Typed JavaScript-facing DTOs (`#[derive(JsObject)]`) for fixed-schema Plugin
//! listing endpoints (`plugin_list_tools`, `plugin_list_commands`, `plugin_list_importers`,
//! `plugin_list_exporters`).

#[cfg(feature = "nsh")]
use nsh_core::element::{JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, TsTypes};
use xcpc_plugin::{
    CommandContext, CommandSpec, ExporterSpec, ImporterSpec, PluginToolGroup, RegisteredExporter,
    RegisteredImporter, RegisteredPluginCommand, ToolInputSpec, ToolSpec,
};

/// Primitive default value for a plugin tool input field (`boolean | number | string`).
#[derive(Debug, Clone, PartialEq)]
pub enum ToolInputDefaultJs {
    Bool(bool),
    Number(f64),
    String(String),
}

impl ToolInputDefaultJs {
    pub fn from_json_value(v: serde_json::Value) -> Option<Self> {
        match v {
            serde_json::Value::Bool(b) => Some(Self::Bool(b)),
            serde_json::Value::Number(n) => n.as_f64().map(Self::Number),
            serde_json::Value::String(s) => Some(Self::String(s)),
            serde_json::Value::Null => None,
            other => Some(Self::String(other.to_string())),
        }
    }
}

#[cfg(feature = "nsh")]
impl JsValue for ToolInputDefaultJs {
    fn ts_type(_types: &mut TsTypes) -> String {
        "boolean | number | string".into()
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        match value.kind() {
            JsKind::Bool => bool::from_js(value).map(Self::Bool),
            JsKind::Number => f64::from_js(value).map(Self::Number),
            JsKind::String => String::from_js(value).map(Self::String),
            _ => Err(value.expected("a boolean, number, or string")),
        }
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        match self {
            Self::Bool(b) => b.to_js(host),
            Self::Number(n) => n.to_js(host),
            Self::String(s) => s.to_js(host),
        }
    }
}

/// One input parameter declared by a headless plugin tool.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ToolInputSpecJs {
    pub name: String,
    pub label: String,
    pub kind: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub default: Option<ToolInputDefaultJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub options: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub required: bool,
}

impl From<ToolInputSpec> for ToolInputSpecJs {
    fn from(spec: ToolInputSpec) -> Self {
        Self {
            name: spec.name,
            label: spec.label,
            kind: spec.kind,
            default: spec.default.and_then(ToolInputDefaultJs::from_json_value),
            options: spec.options,
            required: spec.required,
        }
    }
}

/// One headless tool declared by a plugin.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ToolSpecJs {
    pub id: String,
    pub name: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub description: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub inputs: Vec<ToolInputSpecJs>,
}

impl From<ToolSpec> for ToolSpecJs {
    fn from(spec: ToolSpec) -> Self {
        Self {
            id: spec.id,
            name: spec.name,
            description: spec.description,
            inputs: spec.inputs.into_iter().map(ToolInputSpecJs::from).collect(),
        }
    }
}

/// Grouped tools (and optional UI entry) for one enabled `tool` plugin.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginToolGroupJs {
    pub plugin_id: String,
    pub plugin_name: String,
    pub plugin_description: String,
    pub has_ui: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ui_entry: Option<String>,
    pub tools: Vec<ToolSpecJs>,
    pub is_builtin: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub is_linked: bool,
}

impl From<PluginToolGroup> for PluginToolGroupJs {
    fn from(g: PluginToolGroup) -> Self {
        Self {
            plugin_id: g.plugin_id,
            plugin_name: g.plugin_name,
            plugin_description: g.plugin_description,
            has_ui: g.has_ui,
            ui_entry: g.ui_entry,
            tools: g.tools.into_iter().map(ToolSpecJs::from).collect(),
            is_builtin: g.is_builtin,
            is_linked: g.is_linked,
        }
    }
}

/// Result of `plugin_list_tools`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginToolsListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub groups: Vec<PluginToolGroupJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PluginToolsListResultJs {
    pub fn ok(groups: Vec<PluginToolGroupJs>) -> Self {
        Self {
            ok: true,
            groups,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            groups: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Command palette entry declared by a plugin.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CommandSpecJs {
    pub id: String,
    pub title: String,
    /// `"global" | "problem" | "contest"`.
    pub context: String,
}

impl From<CommandSpec> for CommandSpecJs {
    fn from(c: CommandSpec) -> Self {
        let context = match c.context {
            CommandContext::Global => "global",
            CommandContext::Problem => "problem",
            CommandContext::Contest => "contest",
        };
        Self {
            id: c.id,
            title: c.title,
            context: context.to_owned(),
        }
    }
}

/// Registered plugin command with owning plugin identity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RegisteredPluginCommandJs {
    pub plugin_id: String,
    pub plugin_name: String,
    pub command: CommandSpecJs,
}

impl From<RegisteredPluginCommand> for RegisteredPluginCommandJs {
    fn from(r: RegisteredPluginCommand) -> Self {
        Self {
            plugin_id: r.plugin_id,
            plugin_name: r.plugin_name,
            command: CommandSpecJs::from(r.command),
        }
    }
}

/// Result of `plugin_list_commands`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginCommandsListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub commands: Vec<RegisteredPluginCommandJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PluginCommandsListResultJs {
    pub fn ok(commands: Vec<RegisteredPluginCommandJs>) -> Self {
        Self {
            ok: true,
            commands,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            commands: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Importer specification declared by a plugin.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ImporterSpecJs {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
}

impl From<ImporterSpec> for ImporterSpecJs {
    fn from(spec: ImporterSpec) -> Self {
        Self {
            id: spec.id,
            name: spec.name,
            extensions: spec.extensions,
        }
    }
}

/// Registered plugin importer with owning plugin identity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RegisteredImporterJs {
    pub plugin_id: String,
    pub plugin_name: String,
    pub importer: ImporterSpecJs,
}

impl From<RegisteredImporter> for RegisteredImporterJs {
    fn from(r: RegisteredImporter) -> Self {
        Self {
            plugin_id: r.plugin_id,
            plugin_name: r.plugin_name,
            importer: ImporterSpecJs::from(r.importer),
        }
    }
}

/// Result of `plugin_list_importers`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginImportersListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub importers: Vec<RegisteredImporterJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PluginImportersListResultJs {
    pub fn ok(importers: Vec<RegisteredImporterJs>) -> Self {
        Self {
            ok: true,
            importers,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            importers: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Exporter specification declared by a plugin.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExporterSpecJs {
    pub id: String,
    pub name: String,
    pub extension: String,
}

impl From<ExporterSpec> for ExporterSpecJs {
    fn from(spec: ExporterSpec) -> Self {
        Self {
            id: spec.id,
            name: spec.name,
            extension: spec.extension,
        }
    }
}

/// Registered plugin exporter with owning plugin identity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RegisteredExporterJs {
    pub plugin_id: String,
    pub plugin_name: String,
    pub exporter: ExporterSpecJs,
}

impl From<RegisteredExporter> for RegisteredExporterJs {
    fn from(r: RegisteredExporter) -> Self {
        Self {
            plugin_id: r.plugin_id,
            plugin_name: r.plugin_name,
            exporter: ExporterSpecJs::from(r.exporter),
        }
    }
}

/// Result of `plugin_list_exporters`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginExportersListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub exporters: Vec<RegisteredExporterJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PluginExportersListResultJs {
    pub fn ok(exporters: Vec<RegisteredExporterJs>) -> Self {
        Self {
            ok: true,
            exporters,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            exporters: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

//! Integration bridge wiring `dispatcher::ToolDispatcher`, `primitives`, `skills`, `config`,
//! and (under `feature = "client"`) `client::AgentRunner`.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use crate::dispatcher::{self, ToolCallOutcome, ToolDispatcher};
use crate::primitives::{PrimitiveImage, PrimitiveResult, XcpcGateway};

impl XcpcGateway for ToolDispatcher {
    fn list_action_groups(&self) -> String {
        dispatcher::tool_group_index()
    }

    fn action_group_schema(&self, group: &str) -> Option<Value> {
        let schemas = dispatcher::tool_schemas_for_group(group);
        if schemas.is_empty() {
            None
        } else {
            Some(Value::Array(schemas))
        }
    }

    fn read_guide(&self, uri: &str) -> Option<String> {
        dispatcher::guides::read_guide_text(uri).map(str::to_owned)
    }

    fn is_read_only(&self, action: &str) -> bool {
        dispatcher::is_tool_read_only(action)
    }

    fn is_allowed_for_agent(&self, action: &str) -> bool {
        dispatcher::is_tool_allowed_for_agent(action)
    }

    fn execute(
        &mut self,
        action: &str,
        args: &Value,
        read_only: bool,
        cancel: Option<Arc<AtomicBool>>,
    ) -> PrimitiveResult {
        match self.call_tool(action, args, read_only, cancel) {
            ToolCallOutcome::Success {
                structured,
                image: Some(img),
                is_error,
            } => {
                let text = if img.caption.is_empty() {
                    serde_json::to_string_pretty(&structured).unwrap_or_default()
                } else {
                    img.caption
                };
                PrimitiveResult {
                    text,
                    is_error,
                    image: Some(PrimitiveImage {
                        media_type: img.mime_type,
                        base64: img.base64_data,
                        width: None,
                        height: None,
                    }),
                }
            }
            ToolCallOutcome::Success {
                structured,
                image: None,
                is_error,
            } => PrimitiveResult {
                text: serde_json::to_string_pretty(&structured).unwrap_or_default(),
                is_error,
                image: None,
            },
            ToolCallOutcome::ToolError { code, message } => {
                let payload = json!({ "code": code, "message": message });
                PrimitiveResult::error(payload.to_string())
            }
            ToolCallOutcome::UnknownTool { name } => {
                PrimitiveResult::error(format!("unknown xcpc action `{name}`"))
            }
        }
    }
}

#[cfg(feature = "client")]
pub mod runner_bridge {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    use serde_json::Value;

    use crate::client::{
        ClientProtocol, ClientReasoningEffort, ImageAttachment, ToolDefinition as ClientToolDef,
        ToolExecOutput, ToolExecutor,
    };
    use crate::config::{ReasoningEffort, WireProtocol};
    use crate::dispatcher::ToolDispatcher;
    use crate::primitives::{
        AgentMode, SandboxConfig, ToolDefinition as PrimitiveToolDef, execute_primitive,
        fixed_tool_definitions,
    };
    use crate::skills::SkillRegistry;

    impl From<WireProtocol> for ClientProtocol {
        fn from(value: WireProtocol) -> Self {
            match value {
                WireProtocol::ChatCompletions => ClientProtocol::ChatCompletions,
                WireProtocol::Responses => ClientProtocol::Responses,
            }
        }
    }

    impl From<ReasoningEffort> for ClientReasoningEffort {
        fn from(value: ReasoningEffort) -> Self {
            match value {
                ReasoningEffort::Default => ClientReasoningEffort::Default,
                ReasoningEffort::None => ClientReasoningEffort::None,
                ReasoningEffort::Low => ClientReasoningEffort::Low,
                ReasoningEffort::Medium => ClientReasoningEffort::Medium,
                ReasoningEffort::High => ClientReasoningEffort::High,
            }
        }
    }

    impl From<PrimitiveToolDef> for ClientToolDef {
        fn from(value: PrimitiveToolDef) -> Self {
            Self {
                name: value.name,
                description: value.description,
                parameters: value.parameters,
            }
        }
    }

    /// Returns the 6 fixed primitive tool definitions converted to [`ClientToolDef`].
    pub fn fixed_client_tool_definitions() -> Vec<ClientToolDef> {
        fixed_tool_definitions()
            .into_iter()
            .map(ClientToolDef::from)
            .collect()
    }

    /// Concrete [`ToolExecutor`] bridging `AgentRunner` to the 6 fixed primitive tools and
    /// an optional workspace-bound [`ToolDispatcher`].
    pub struct WorkspaceToolExecutor {
        mode: AgentMode,
        sandbox: SandboxConfig,
        skills: SkillRegistry,
        dispatcher: Mutex<Option<ToolDispatcher>>,
    }

    impl WorkspaceToolExecutor {
        pub fn new(
            mode: AgentMode,
            sandbox: SandboxConfig,
            skills: SkillRegistry,
            dispatcher: Option<ToolDispatcher>,
        ) -> Self {
            Self {
                mode,
                sandbox,
                skills,
                dispatcher: Mutex::new(dispatcher),
            }
        }
    }

    impl ToolExecutor for WorkspaceToolExecutor {
        fn execute(&self, name: &str, args: Value, cancel: Arc<AtomicBool>) -> ToolExecOutput {
            let mut guard = self
                .dispatcher
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let gateway = guard
                .as_mut()
                .map(|d| d as &mut dyn crate::primitives::XcpcGateway);
            let res = execute_primitive(
                name,
                &args,
                self.mode,
                &self.sandbox,
                &self.skills,
                gateway,
                Some(cancel),
            );
            if res.is_error {
                return ToolExecOutput::err(res.text);
            }
            if let Some(img) = res.image {
                if self.sandbox.vision_enabled {
                    return ToolExecOutput::ok_with_images(
                        res.text,
                        vec![ImageAttachment {
                            mime_type: img.media_type,
                            data_base64: img.base64,
                        }],
                    );
                }
                let text = format!(
                    "{}\n[image omitted: vision is disabled on the active model]",
                    res.text
                );
                return ToolExecOutput::ok(text);
            }
            ToolExecOutput::ok(res.text)
        }
    }
}

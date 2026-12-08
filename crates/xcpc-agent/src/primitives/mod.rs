//! Fixed 6 primitive tools (`read`, `write`, `edit`, `list`, `load_skill`, `xcpc`) and path sandbox.

pub mod fs_tools;
pub mod sandbox;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::primitives::fs_tools::{exec_edit, exec_list, exec_read, exec_write};
use crate::skills::SkillRegistry;

pub use crate::primitives::fs_tools::{DEFAULT_READ_MAX_LINES, MAX_IMAGE_BYTES, MAX_READ_BYTES};
pub use crate::primitives::sandbox::{ResolvedPath, SandboxConfig, SandboxError};

/// Agent execution permission mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentMode {
    /// Strictly read-only: allows `read`, `list`, `load_skill`, and read-only `xcpc` actions.
    Ask,
    /// Read-write within sandbox: allows `write`, `edit`, and all agent-permitted `xcpc` actions.
    #[default]
    Agent,
}

/// Optional base64 image block attached to a tool result (e.g. `read` image or `render_page_png`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrimitiveImage {
    pub media_type: String,
    pub base64: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

/// Unified result returned by executing any of the 6 primitive tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrimitiveResult {
    pub text: String,
    pub is_error: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<PrimitiveImage>,
}

impl PrimitiveResult {
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
            image: None,
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            text: message.into(),
            is_error: true,
            image: None,
        }
    }
}

/// JSON Schema definition for one of the 6 fixed tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// Abstraction over the shared XCPC domain tool dispatcher so `primitives` compiles and tests
/// independently of `dispatcher::ToolDispatcher`.
pub trait XcpcGateway: Send {
    /// Compact text index of all `xcpc` action groups (for system prompt / `load_skill`).
    fn list_action_groups(&self) -> String;

    /// Full JSON schemas for all actions in a named group (for `load_skill`).
    fn action_group_schema(&self, group: &str) -> Option<Value>;

    /// Reads a built-in guide URI such as `xcpc://guides/statement-format`.
    fn read_guide(&self, uri: &str) -> Option<String>;

    /// Whether the given `xcpc` action is read-only (allowed in `Ask` mode).
    fn is_read_only(&self, action: &str) -> bool;

    /// Whether the given `xcpc` action is allowed for the built-in AI Agent
    /// (excludes unfreeze, delete problem/contest, plugin install/trust/uninstall, external sync).
    fn is_allowed_for_agent(&self, action: &str) -> bool;

    /// Executes an `xcpc` domain action.
    fn execute(
        &mut self,
        action: &str,
        args: &Value,
        read_only: bool,
        cancel: Option<Arc<AtomicBool>>,
    ) -> PrimitiveResult;
}

/// Returns the fixed 6 tool definitions sent to the LLM on every request (for KV Prompt Cache stability).
pub fn fixed_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "read".to_owned(),
            description: "Read a file inside the workspace or practice root. Text files support 1-based offset & limit (max 500 lines / 64 KiB). Images (.png/.jpg/.webp) attach visual data when vision is enabled.".to_owned(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative workspace path (or `@practice/...`)."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "1-based starting line number (default 1)."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 500,
                        "description": "Max lines to read (default 500)."
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "write".to_owned(),
            description: "Atomically create or overwrite a UTF-8 text file inside the workspace or practice root. Blocked in Ask mode, `.git/`, and frozen/archived contests or TRDs.".to_owned(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Target file path."
                    },
                    "content": {
                        "type": "string",
                        "description": "Full UTF-8 file content."
                    }
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "edit".to_owned(),
            description: "Replace one exact unique occurrence of `old_text` with `new_text` in an existing UTF-8 file and write atomically. Blocked in Ask mode, `.git/`, and frozen/archived contests or TRDs.".to_owned(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Existing file path."
                    },
                    "old_text": {
                        "type": "string",
                        "description": "Exact substring to replace (must match uniquely)."
                    },
                    "new_text": {
                        "type": "string",
                        "description": "Replacement text."
                    }
                },
                "required": ["path", "old_text", "new_text"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "list".to_owned(),
            description: "List a directory, find files by glob pattern, or search text lines by case-insensitive keyword (auto-skips `.git/`, `build/`, `target/`, binaries, and huge lines).".to_owned(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Starting directory (default `.`)."
                    },
                    "glob": {
                        "type": "string",
                        "description": "Optional glob pattern (e.g. `*.cpp`, `problems/**/statement*.md`)."
                    },
                    "query": {
                        "type": "string",
                        "description": "Optional case-insensitive keyword to search across text file lines."
                    },
                    "max_results": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 500,
                        "description": "Max entries or matches to return (default 100)."
                    }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "load_skill".to_owned(),
            description: "Load an official/custom skill (`SKILL.md` or sibling reference doc), a built-in guide (`xcpc://guides/<slug>`), or full JSON parameter schemas for an `xcpc` action group.".to_owned(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Skill name (e.g. `xcpc-problem-creator`), guide URI (`xcpc://guides/statement-format`), or `xcpc-groups`."
                    },
                    "reference": {
                        "type": "string",
                        "description": "Optional sibling reference path inside a skill (e.g. `mistake-taxonomy.md`, `wrong-gen/SKILL.md`)."
                    },
                    "xcpc_group": {
                        "type": "string",
                        "description": "Optional `xcpc` gateway action group name to retrieve full JSON schemas."
                    }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "xcpc".to_owned(),
            description: "Invoke an in-process XCPC Workstation domain action (compile/diagnose, render_page_png, package build/stress, practice run/stress, training, notes, snippets/TRD, wiki/info).".to_owned(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "description": "Domain action name (call `load_skill` with `xcpc_group` if unsure of parameters)."
                    },
                    "arguments": {
                        "type": "object",
                        "description": "JSON arguments object for the action."
                    }
                },
                "required": ["action"],
                "additionalProperties": false
            }),
        },
    ]
}

/// Executes one of the 6 fixed primitive tools (`read`, `write`, `edit`, `list`, `load_skill`, `xcpc`).
pub fn execute_primitive(
    tool_name: &str,
    args: &Value,
    mode: AgentMode,
    sandbox: &SandboxConfig,
    skills: &SkillRegistry,
    gateway: Option<&mut dyn XcpcGateway>,
    cancel: Option<Arc<AtomicBool>>,
) -> PrimitiveResult {
    match tool_name {
        "read" => {
            let Some(path) = args.get("path").and_then(Value::as_str) else {
                return PrimitiveResult::error("missing required string parameter `path`");
            };
            let offset = args
                .get("offset")
                .and_then(Value::as_u64)
                .map(|v| v as usize);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .map(|v| v as usize);
            exec_read(sandbox, path, offset, limit)
        }
        "write" => {
            if mode == AgentMode::Ask {
                return PrimitiveResult::error(
                    "blocked in Ask (read-only) mode: `write` requires Agent mode",
                );
            }
            let Some(path) = args.get("path").and_then(Value::as_str) else {
                return PrimitiveResult::error("missing required string parameter `path`");
            };
            let Some(content) = args.get("content").and_then(Value::as_str) else {
                return PrimitiveResult::error("missing required string parameter `content`");
            };
            exec_write(sandbox, path, content)
        }
        "edit" => {
            if mode == AgentMode::Ask {
                return PrimitiveResult::error(
                    "blocked in Ask (read-only) mode: `edit` requires Agent mode",
                );
            }
            let Some(path) = args.get("path").and_then(Value::as_str) else {
                return PrimitiveResult::error("missing required string parameter `path`");
            };
            let Some(old_text) = args.get("old_text").and_then(Value::as_str) else {
                return PrimitiveResult::error("missing required string parameter `old_text`");
            };
            let Some(new_text) = args.get("new_text").and_then(Value::as_str) else {
                return PrimitiveResult::error("missing required string parameter `new_text`");
            };
            exec_edit(sandbox, path, old_text, new_text)
        }
        "list" => {
            let path = args.get("path").and_then(Value::as_str);
            let glob = args.get("glob").and_then(Value::as_str);
            let query = args.get("query").and_then(Value::as_str);
            let max_results = args
                .get("max_results")
                .and_then(Value::as_u64)
                .map(|v| v as usize);
            exec_list(sandbox, path, glob, query, max_results)
        }
        "load_skill" => exec_load_skill(args, skills, gateway),
        "xcpc" => exec_xcpc(args, mode, sandbox, gateway, cancel),
        other => PrimitiveResult::error(format!("unknown primitive tool `{other}`")),
    }
}

fn exec_load_skill(
    args: &Value,
    skills: &SkillRegistry,
    gateway: Option<&mut dyn XcpcGateway>,
) -> PrimitiveResult {
    // 1. Explicit `xcpc_group` query.
    if let Some(group) = args
        .get("xcpc_group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let Some(gw) = gateway else {
            return PrimitiveResult::error("`xcpc` gateway is unavailable in this context");
        };
        return match gw.action_group_schema(group) {
            Some(schema) => PrimitiveResult::ok(
                serde_json::to_string_pretty(&schema).unwrap_or_else(|_| schema.to_string()),
            ),
            None => PrimitiveResult::error(format!(
                "unknown `xcpc` action group `{group}`. Available groups:\n{}",
                gw.list_action_groups()
            )),
        };
    }

    let Some(name) = args
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return PrimitiveResult::error(
            "provide either `name` (skill name or `xcpc://guides/<slug>`) or `xcpc_group`",
        );
    };

    // 2. `xcpc-groups` index shortcut.
    if name == "xcpc-groups" {
        let Some(gw) = gateway else {
            return PrimitiveResult::error("`xcpc` gateway is unavailable in this context");
        };
        return PrimitiveResult::ok(gw.list_action_groups());
    }

    // 3. Built-in guide URI (`xcpc://guides/...` or `guide:<slug>`).
    if name.starts_with("xcpc://guides/") || name.starts_with("guide:") {
        let uri = if let Some(slug) = name.strip_prefix("guide:") {
            format!("xcpc://guides/{}", slug.trim())
        } else {
            name.to_owned()
        };
        let Some(gw) = gateway else {
            return PrimitiveResult::error("`xcpc` gateway is unavailable to read guides");
        };
        return match gw.read_guide(&uri) {
            Some(content) => PrimitiveResult::ok(content),
            None => PrimitiveResult::error(format!(
                "guide `{uri}` not found. Available guides: statement-format, problem-toml, package-workflow, contest-and-templates, training-and-vp"
            )),
        };
    }

    // 4. Skill or sibling reference document from 3-tier SkillRegistry.
    let reference = args
        .get("reference")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match skills.load_skill(name, reference) {
        Ok(loaded) => {
            let mut out = String::new();
            if let Some(ref_path) = &loaded.reference {
                out.push_str(&format!(
                    "# Skill `{}` — Reference `{}`\n\n",
                    loaded.name, ref_path
                ));
            } else if !loaded.available_references.is_empty() {
                out.push_str(&format!(
                    "[Available sibling references for `{}`: {}]\n\n",
                    loaded.name,
                    loaded.available_references.join(", ")
                ));
            }
            out.push_str(&loaded.content);
            PrimitiveResult::ok(out)
        }
        Err(e) => PrimitiveResult::error(e.to_string()),
    }
}

fn exec_xcpc(
    args: &Value,
    mode: AgentMode,
    sandbox: &SandboxConfig,
    gateway: Option<&mut dyn XcpcGateway>,
    cancel: Option<Arc<AtomicBool>>,
) -> PrimitiveResult {
    let Some(action) = args
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return PrimitiveResult::error("missing required string parameter `action`");
    };

    let Some(gw) = gateway else {
        return PrimitiveResult::error("`xcpc` gateway is unavailable (no workspace/dispatcher)");
    };

    if !gw.is_allowed_for_agent(action) {
        return PrimitiveResult::error(format!(
            "action `{action}` is not permitted for the built-in AI assistant"
        ));
    }

    let read_only = mode == AgentMode::Ask;
    if read_only && !gw.is_read_only(action) {
        return PrimitiveResult::error(format!(
            "blocked in Ask (read-only) mode: `xcpc` action `{action}` is mutating and requires Agent mode"
        ));
    }

    let action_args = args.get("arguments").cloned().unwrap_or_else(|| json!({}));

    let mut result = gw.execute(action, &action_args, read_only, cancel);

    // Strip image payload when vision is disabled for the active model.
    if !sandbox.vision_enabled && result.image.is_some() {
        result.image = None;
        result.text.push_str(
            "\n(Vision is disabled for the current model; rendered image bytes were omitted.)",
        );
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    struct MockGateway {
        last_action: Option<String>,
        return_image: bool,
    }

    impl MockGateway {
        fn new() -> Self {
            Self {
                last_action: None,
                return_image: false,
            }
        }
    }

    impl XcpcGateway for MockGateway {
        fn list_action_groups(&self) -> String {
            "- problems: get_problem, write_problem\n- render: render_page_png".to_owned()
        }

        fn action_group_schema(&self, group: &str) -> Option<Value> {
            match group {
                "problems" => Some(json!([{"name": "get_problem"}, {"name": "write_problem"}])),
                _ => None,
            }
        }

        fn read_guide(&self, uri: &str) -> Option<String> {
            match uri {
                "xcpc://guides/statement-format" => {
                    Some("# Statement Format Guide\nNo H1.".to_owned())
                }
                _ => None,
            }
        }

        fn is_read_only(&self, action: &str) -> bool {
            matches!(action, "get_problem" | "render_page_png")
        }

        fn is_allowed_for_agent(&self, action: &str) -> bool {
            !matches!(action, "unfreeze_contest" | "delete_problem")
        }

        fn execute(
            &mut self,
            action: &str,
            args: &Value,
            _read_only: bool,
            _cancel: Option<Arc<AtomicBool>>,
        ) -> PrimitiveResult {
            self.last_action = Some(action.to_owned());
            if self.return_image {
                return PrimitiveResult {
                    text: format!("rendered {action} with {args}"),
                    is_error: false,
                    image: Some(PrimitiveImage {
                        media_type: "image/png".to_owned(),
                        base64: "iVBORw0KGgo=".to_owned(),
                        width: Some(100),
                        height: Some(200),
                    }),
                };
            }
            PrimitiveResult::ok(format!("executed {action}: {args}"))
        }
    }

    fn minimal_png_bytes() -> Vec<u8> {
        // Valid 8-byte PNG signature + IHDR chunk (width=32, height=16)
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&32u32.to_be_bytes());
        bytes.extend_from_slice(&16u32.to_be_bytes());
        bytes.extend_from_slice(&[8, 2, 0, 0, 0]);
        bytes
    }

    #[test]
    fn fixed_tool_definitions_returns_exact_six_tools() {
        let defs = fixed_tool_definitions();
        let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["read", "write", "edit", "list", "load_skill", "xcpc"]
        );
    }

    #[test]
    fn sandbox_blocks_dotdot_and_symlink_escape() {
        let outer = tempdir().unwrap();
        let ws = outer.path().join("workspace");
        let outside = outer.path().join("secret.txt");
        fs::create_dir_all(&ws).unwrap();
        fs::write(&outside, "top-secret").unwrap();

        let sandbox = SandboxConfig {
            workspace_root: Some(ws.clone()),
            practice_root: None,
            vision_enabled: false,
        };
        let skills = SkillRegistry::builtin_only();

        // `..` traversal blocked on read and write
        let r = execute_primitive(
            "read",
            &json!({"path": "../secret.txt"}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(r.is_error);
        assert!(r.text.contains("escapes"));

        let w = execute_primitive(
            "write",
            &json!({"path": "../pwn.txt", "content": "x"}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(w.is_error);
        assert!(w.text.contains("escapes"));

        // Symlink pointing outside workspace blocked on read and write
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, ws.join("escape-link.txt")).unwrap();
            let r_link = execute_primitive(
                "read",
                &json!({"path": "escape-link.txt"}),
                AgentMode::Agent,
                &sandbox,
                &skills,
                None,
                None,
            );
            assert!(r_link.is_error);
            assert!(r_link.text.contains("escapes"));

            let w_link = execute_primitive(
                "write",
                &json!({"path": "escape-link.txt", "content": "hijack"}),
                AgentMode::Agent,
                &sandbox,
                &skills,
                None,
                None,
            );
            assert!(w_link.is_error);
            assert!(w_link.text.contains("escapes"));

            // Dangling symlink pointing outside workspace blocked on write
            std::os::unix::fs::symlink(
                outer.path().join("nonexistent-outside.txt"),
                ws.join("dangling-escape.txt"),
            )
            .unwrap();
            let w_dangling = execute_primitive(
                "write",
                &json!({"path": "dangling-escape.txt", "content": "hijack"}),
                AgentMode::Agent,
                &sandbox,
                &skills,
                None,
                None,
            );
            assert!(w_dangling.is_error);
            assert!(w_dangling.text.contains("escapes"));
        }
    }

    #[test]
    fn sandbox_blocks_git_and_frozen_or_archived_contest_writes() {
        let ws = tempdir().unwrap();
        fs::create_dir_all(ws.path().join(".git")).unwrap();
        fs::write(ws.path().join(".git/config"), "[core]\n").unwrap();

        // Frozen contest
        fs::create_dir_all(ws.path().join("contests/c-frozen/snapshot")).unwrap();
        fs::write(
            ws.path().join("contests/c-frozen/contest.toml"),
            "title = \"Frozen\"\nfrozen = true\n",
        )
        .unwrap();

        // Archived contest
        fs::create_dir_all(ws.path().join("contests/c-arch")).unwrap();
        fs::write(
            ws.path().join("contests/c-arch/contest.toml"),
            "title = \"Archived\"\narchived = true\n",
        )
        .unwrap();

        // Mutable contest
        fs::create_dir_all(ws.path().join("contests/c-live")).unwrap();
        fs::write(
            ws.path().join("contests/c-live/contest.toml"),
            "title = \"Live\"\nfrozen = false\n",
        )
        .unwrap();

        let sandbox = SandboxConfig {
            workspace_root: Some(ws.path().to_path_buf()),
            practice_root: None,
            vision_enabled: false,
        };
        let skills = SkillRegistry::builtin_only();

        // `.git/` write blocked
        let g = execute_primitive(
            "write",
            &json!({"path": ".git/config", "content": "bad"}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(g.is_error);
        assert!(g.text.contains(".git/"));

        // Frozen contest write & edit blocked
        let f_write = execute_primitive(
            "write",
            &json!({"path": "contests/c-frozen/snapshot/hack.txt", "content": "x"}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(f_write.is_error);
        assert!(f_write.text.contains("frozen"));

        let f_edit = execute_primitive(
            "edit",
            &json!({"path": "contests/c-frozen/contest.toml", "old_text": "Frozen", "new_text": "Hack"}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(f_edit.is_error);
        assert!(f_edit.text.contains("frozen"));

        // Archived contest write blocked
        let a_write = execute_primitive(
            "write",
            &json!({"path": "contests/c-arch/notes.md", "content": "x"}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(a_write.is_error);
        assert!(a_write.text.contains("archived"));

        // Mutable contest write succeeds
        let ok = execute_primitive(
            "write",
            &json!({"path": "contests/c-live/notes.md", "content": "ok\n"}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(!ok.is_error, "unexpected error: {}", ok.text);
    }

    #[test]
    fn ask_mode_blocks_writes_and_mutating_xcpc_actions() {
        let ws = tempdir().unwrap();
        fs::write(ws.path().join("a.txt"), "hello\n").unwrap();
        let sandbox = SandboxConfig {
            workspace_root: Some(ws.path().to_path_buf()),
            practice_root: None,
            vision_enabled: false,
        };
        let skills = SkillRegistry::builtin_only();
        let mut gw = MockGateway::new();

        // write & edit blocked in Ask mode
        let w = execute_primitive(
            "write",
            &json!({"path": "b.txt", "content": "x"}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            Some(&mut gw),
            None,
        );
        assert!(w.is_error);
        assert!(w.text.contains("Ask"));

        let e = execute_primitive(
            "edit",
            &json!({"path": "a.txt", "old_text": "hello", "new_text": "world"}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            Some(&mut gw),
            None,
        );
        assert!(e.is_error);
        assert!(e.text.contains("Ask"));

        // Mutating xcpc action blocked in Ask mode
        let x_mut = execute_primitive(
            "xcpc",
            &json!({"action": "write_problem", "arguments": {}}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            Some(&mut gw),
            None,
        );
        assert!(x_mut.is_error);
        assert!(x_mut.text.contains("Ask"));

        // Read-only xcpc action allowed in Ask mode
        let x_ro = execute_primitive(
            "xcpc",
            &json!({"action": "get_problem", "arguments": {"id": "p1"}}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            Some(&mut gw),
            None,
        );
        assert!(!x_ro.is_error);

        // Forbidden xcpc action blocked even in Agent mode
        let x_forbid = execute_primitive(
            "xcpc",
            &json!({"action": "unfreeze_contest", "arguments": {"id": "c1"}}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            Some(&mut gw),
            None,
        );
        assert!(x_forbid.is_error);
        assert!(x_forbid.text.contains("not permitted"));
    }

    #[test]
    fn read_pagination_64kib_cap_and_image_vision_toggle() {
        let ws = tempdir().unwrap();

        // 600-line file for pagination test
        let lines: String = (1..=600).map(|i| format!("line {i}\n")).collect();
        fs::write(ws.path().join("many.txt"), &lines).unwrap();

        // > 64 KiB file (100 lines x 1000 bytes = ~100 KiB)
        let wide_line = "x".repeat(1000);
        let big_lines: String = (1..=100).map(|_| format!("{wide_line}\n")).collect();
        fs::write(ws.path().join("wide.txt"), &big_lines).unwrap();

        // PNG image
        fs::write(ws.path().join("fig.png"), minimal_png_bytes()).unwrap();

        let skills = SkillRegistry::builtin_only();
        let sandbox_vision_on = SandboxConfig {
            workspace_root: Some(ws.path().to_path_buf()),
            practice_root: None,
            vision_enabled: true,
        };
        let sandbox_vision_off = SandboxConfig {
            workspace_root: Some(ws.path().to_path_buf()),
            practice_root: None,
            vision_enabled: false,
        };

        // Default 500-line pagination + remaining hint
        let page1 = execute_primitive(
            "read",
            &json!({"path": "many.txt"}),
            AgentMode::Ask,
            &sandbox_vision_off,
            &skills,
            None,
            None,
        );
        assert!(!page1.is_error);
        assert!(page1.text.contains("1: line 1"));
        assert!(page1.text.contains("500: line 500"));
        assert!(page1.text.contains("100 more lines remaining"));
        assert!(page1.text.contains("offset=501"));

        // Page 2 with offset=501
        let page2 = execute_primitive(
            "read",
            &json!({"path": "many.txt", "offset": 501, "limit": 200}),
            AgentMode::Ask,
            &sandbox_vision_off,
            &skills,
            None,
            None,
        );
        assert!(!page2.is_error);
        assert!(page2.text.contains("501: line 501"));
        assert!(page2.text.contains("600: line 600"));
        assert!(!page2.text.contains("more lines remaining"));

        // 64 KiB byte cap
        let capped = execute_primitive(
            "read",
            &json!({"path": "wide.txt"}),
            AgentMode::Ask,
            &sandbox_vision_off,
            &skills,
            None,
            None,
        );
        assert!(!capped.is_error);
        assert!(capped.text.len() <= MAX_READ_BYTES + 512);
        assert!(capped.text.contains("64 KiB limit reached"));

        // Image with vision_enabled = true
        let img_on = execute_primitive(
            "read",
            &json!({"path": "fig.png"}),
            AgentMode::Ask,
            &sandbox_vision_on,
            &skills,
            None,
            None,
        );
        assert!(!img_on.is_error);
        let img = img_on.image.expect("image block expected when vision=true");
        assert_eq!(img.media_type, "image/png");
        assert_eq!(img.width, Some(32));
        assert_eq!(img.height, Some(16));
        assert!(!img.base64.is_empty());

        // Image with vision_enabled = false
        let img_off = execute_primitive(
            "read",
            &json!({"path": "fig.png"}),
            AgentMode::Ask,
            &sandbox_vision_off,
            &skills,
            None,
            None,
        );
        assert!(!img_off.is_error);
        assert!(img_off.image.is_none());
        assert!(img_off.text.contains("Vision is disabled"));

        // Gateway image stripped when vision_enabled = false
        let mut gw = MockGateway::new();
        gw.return_image = true;
        let rendered_off = execute_primitive(
            "xcpc",
            &json!({"action": "render_page_png"}),
            AgentMode::Ask,
            &sandbox_vision_off,
            &skills,
            Some(&mut gw),
            None,
        );
        assert!(!rendered_off.is_error);
        assert!(rendered_off.image.is_none());
        assert!(rendered_off.text.contains("Vision is disabled"));
    }

    #[test]
    fn edit_unique_ambiguous_and_missing() {
        let ws = tempdir().unwrap();
        fs::write(ws.path().join("doc.md"), "alpha\nbeta\nalpha\n").unwrap();
        let sandbox = SandboxConfig {
            workspace_root: Some(ws.path().to_path_buf()),
            practice_root: None,
            vision_enabled: false,
        };
        let skills = SkillRegistry::builtin_only();

        // Missing -> error
        let missing = execute_primitive(
            "edit",
            &json!({"path": "doc.md", "old_text": "gamma", "new_text": "delta"}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(missing.is_error);
        assert!(missing.text.contains("0 matches"));

        // Ambiguous (2 matches) -> error
        let ambig = execute_primitive(
            "edit",
            &json!({"path": "doc.md", "old_text": "alpha", "new_text": "ALPHA"}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(ambig.is_error);
        assert!(ambig.text.contains("2 times"));

        // Unique match -> succeeds atomically
        let ok = execute_primitive(
            "edit",
            &json!({"path": "doc.md", "old_text": "beta", "new_text": "BETA"}),
            AgentMode::Agent,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(!ok.is_error);
        assert_eq!(
            fs::read_to_string(ws.path().join("doc.md")).unwrap(),
            "alpha\nBETA\nalpha\n"
        );
    }

    #[test]
    fn list_directory_glob_and_grep_skips_ignored_dirs_and_binaries() {
        let ws = tempdir().unwrap();
        fs::create_dir_all(ws.path().join("problems/a-plus-b")).unwrap();
        fs::create_dir_all(ws.path().join(".git")).unwrap();
        fs::create_dir_all(ws.path().join("build")).unwrap();

        fs::write(
            ws.path().join("problems/a-plus-b/statement.md"),
            "Given two integers $a$ and $b$.\nOutput their sum.\n",
        )
        .unwrap();
        fs::write(
            ws.path().join("problems/a-plus-b/std.cpp"),
            "int main() { /* sum */ }\n",
        )
        .unwrap();
        fs::write(ws.path().join(".git/HEAD"), "sum should be skipped\n").unwrap();
        fs::write(ws.path().join("build/out.txt"), "sum should be skipped\n").unwrap();
        fs::write(ws.path().join("binary.dat"), b"sum\0binary\0data").unwrap();

        let sandbox = SandboxConfig {
            workspace_root: Some(ws.path().to_path_buf()),
            practice_root: None,
            vision_enabled: false,
        };
        let skills = SkillRegistry::builtin_only();

        // Directory listing skips .git and build
        let dir = execute_primitive(
            "list",
            &json!({}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(!dir.is_error);
        assert!(dir.text.contains("problems/"));
        assert!(!dir.text.contains(".git"));
        assert!(!dir.text.contains("build"));

        // Glob search
        let glob = execute_primitive(
            "list",
            &json!({"glob": "problems/**/statement*.md"}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(!glob.is_error);
        assert_eq!(glob.text.trim(), "problems/a-plus-b/statement.md");

        // Keyword grep skips .git, build, and binary files
        let grep = execute_primitive(
            "list",
            &json!({"query": "SUM"}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(!grep.is_error);
        assert!(grep.text.contains("problems/a-plus-b/statement.md:2:"));
        assert!(grep.text.contains("problems/a-plus-b/std.cpp:1:"));
        assert!(!grep.text.contains(".git"));
        assert!(!grep.text.contains("build"));
        assert!(!grep.text.contains("binary.dat"));
    }

    #[test]
    fn load_skill_supports_skills_references_guides_and_xcpc_groups() {
        let ws = tempdir().unwrap();
        let sandbox = SandboxConfig {
            workspace_root: Some(ws.path().to_path_buf()),
            practice_root: None,
            vision_enabled: false,
        };
        let skills = SkillRegistry::builtin_only();
        let mut gw = MockGateway::new();

        // Skill + reference
        let s = execute_primitive(
            "load_skill",
            &json!({"name": "xcpc-problem-creator", "reference": "mistake-taxonomy.md"}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            Some(&mut gw),
            None,
        );
        assert!(!s.is_error);
        assert!(s.text.contains("Reference `mistake-taxonomy.md`"));

        // Built-in guide URI
        let g = execute_primitive(
            "load_skill",
            &json!({"name": "xcpc://guides/statement-format"}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            Some(&mut gw),
            None,
        );
        assert!(!g.is_error);
        assert!(g.text.contains("Statement Format Guide"));

        // xcpc action group schema
        let grp = execute_primitive(
            "load_skill",
            &json!({"xcpc_group": "problems"}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            Some(&mut gw),
            None,
        );
        assert!(!grp.is_error);
        assert!(grp.text.contains("get_problem"));
    }

    #[test]
    fn practice_root_accessible_via_prefix_and_absolute_path() {
        let ws = tempdir().unwrap();
        let pr = tempdir().unwrap();
        fs::write(pr.path().join("main.cpp"), "int main() {}\n").unwrap();

        let sandbox = SandboxConfig {
            workspace_root: Some(ws.path().to_path_buf()),
            practice_root: Some(pr.path().to_path_buf()),
            vision_enabled: false,
        };
        let skills = SkillRegistry::builtin_only();

        let r1 = execute_primitive(
            "read",
            &json!({"path": "@practice/main.cpp"}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(!r1.is_error);
        assert!(r1.text.contains("int main()"));

        let abs = pr.path().join("main.cpp").display().to_string();
        let r2 = execute_primitive(
            "read",
            &json!({"path": abs}),
            AgentMode::Ask,
            &sandbox,
            &skills,
            None,
            None,
        );
        assert!(!r2.is_error);
        assert!(r2.text.contains("int main()"));
    }
}

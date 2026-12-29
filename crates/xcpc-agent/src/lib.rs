//! XCPC Workstation built-in AI Agent core (Phase 12A).
//!
//! - Default features: synchronous shared tool dispatcher (used by `xcpc mcp` and the
//!   in-process `xcpc` gateway), 6 fixed primitive tools, 3-tier Skills & `AGENTS.md` loader,
//!   `ai.toml` + 3-tier credentials store, and bucketed JSONL session persistence.
//! - `client` feature: async `tokio` + `reqwest` dual-protocol (OpenAI Chat Completions &
//!   Responses API) SSE streaming client and cancellable Agent Runner loop.

pub mod bridge;
pub mod config;
pub mod credentials;
pub mod dispatcher;
pub mod primitives;
pub mod session;
pub mod settings_api;
pub mod skills;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "client")]
pub mod desktop_runtime;
#[cfg(feature = "client")]
pub use desktop_runtime::DesktopAgentHandle;

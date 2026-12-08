//! End-to-end integration test exercising Mock SSE -> AgentRunner -> WorkspaceToolExecutor ->
//! 6 fixed primitive tools -> ToolDispatcher against a real temporary workspace.

#![cfg(feature = "client")]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use xcpc_agent::bridge::runner_bridge::{WorkspaceToolExecutor, fixed_client_tool_definitions};
use xcpc_agent::client::{
    AgentRunner, AgentTurnRequest, CancelToken, ClientConfig, ClientProtocol, Message,
};
use xcpc_agent::dispatcher::{ToolDispatcher, tool_group_index};
use xcpc_agent::primitives::{AgentMode, SandboxConfig};
use xcpc_agent::skills::{SkillRegistry, SystemPromptOptions, build_system_prompt};
use xcpc_engine::FontOptions;

#[tokio::test]
async fn end_to_end_agent_turn_reads_writes_and_calls_xcpc_gateway() {
    let dir = tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
    let dispatcher = ToolDispatcher::with_fonts(ws, &FontOptions::default());

    let skills = SkillRegistry::discover(Some(dir.path()), None);
    let system_prompt = build_system_prompt(
        &skills,
        &SystemPromptOptions {
            workspace_open: true,
            workspace_label: Some("e2e-ws".to_owned()),
            practice_root_enabled: false,
            read_only: false,
            xcpc_group_index: tool_group_index(),
            workspace_agents_md: None,
        },
    );
    assert!(system_prompt.contains("xcpc-problem-creator"));
    assert!(system_prompt.contains("publish"));

    let executor = Arc::new(WorkspaceToolExecutor::new(
        AgentMode::Agent,
        SandboxConfig {
            workspace_root: Some(dir.path().to_path_buf()),
            practice_root: None,
            vision_enabled: false,
        },
        skills,
        Some(dispatcher),
    ));

    // Mock OpenAI Chat Completions server:
    // Turn 1: calls `write` to create `hello.txt` and `xcpc` (`search_problems`).
    // Turn 2: verifies tool outputs and returns final text.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let req_count = Arc::new(AtomicUsize::new(0));
    let req_count_srv = req_count.clone();

    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let n = sock.read(&mut buf).await.unwrap();
            let req_text = String::from_utf8_lossy(&buf[..n]).to_string();
            let idx = req_count_srv.fetch_add(1, Ordering::SeqCst);

            let body = if idx == 0 {
                concat!(
                    "data: {\"id\":\"cmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"tool_calls\":[",
                    "{\"index\":0,\"id\":\"call_w\",\"type\":\"function\",\"function\":{\"name\":\"write\",\"arguments\":\"{\\\"path\\\":\\\"hello.txt\\\",\\\"content\\\":\\\"hi from agent\\\"}\"}},",
                    "{\"index\":1,\"id\":\"call_x\",\"type\":\"function\",\"function\":{\"name\":\"xcpc\",\"arguments\":\"{\\\"action\\\":\\\"search_problems\\\",\\\"arguments\\\":{}}\"}}",
                    "]},\"finish_reason\":\"tool_calls\"}]}\n\n",
                    "data: {\"id\":\"cmpl-1\",\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":25}}\n\n",
                    "data: [DONE]\n\n"
                )
            } else {
                assert!(req_text.contains("call_w"));
                assert!(req_text.contains("call_x"));
                concat!(
                    "data: {\"id\":\"cmpl-2\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"All done!\"},\"finish_reason\":\"stop\"}]}\n\n",
                    "data: {\"id\":\"cmpl-2\",\"choices\":[],\"usage\":{\"prompt_tokens\":150,\"completion_tokens\":10}}\n\n",
                    "data: [DONE]\n\n"
                )
            };

            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).await.unwrap();
        }
    });

    let runner = AgentRunner::new();
    let config = ClientConfig::new(
        ClientProtocol::ChatCompletions,
        format!("http://{addr}/v1"),
        "test-model",
    );
    let mut req = AgentTurnRequest::new(
        config,
        vec![Message::user("Create hello.txt and search problems")],
    );
    req.system_prompt = Some(system_prompt);
    req.tools = fixed_client_tool_definitions();

    let mut events = Vec::new();
    let cancel = CancelToken::new();
    let result = runner
        .run_turn(req, executor, cancel, |ev| events.push(ev))
        .await
        .unwrap();

    server.await.unwrap();

    assert!(!result.cancelled);
    assert!(!result.paused_at_step_limit);
    assert_eq!(result.steps_executed, 1);
    assert_eq!(
        result
            .final_assistant_message
            .as_ref()
            .unwrap()
            .text_content(),
        "All done!"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("hello.txt")).unwrap(),
        "hi from agent"
    );
    assert_eq!(req_count.load(Ordering::SeqCst), 2);
}

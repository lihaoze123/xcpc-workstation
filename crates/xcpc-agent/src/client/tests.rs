//! Offline mock HTTP/SSE server unit tests for `xcpc_agent::client`.
//!
//! All tests bind `tokio::net::TcpListener::bind("127.0.0.1:0")` locally and make
//! zero external network requests.

use super::*;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream};

/// Recorded HTTP request captured by the mock server.
#[derive(Debug, Clone)]
struct RecordedRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl RecordedRequest {
    fn json_body(&self) -> Value {
        serde_json::from_str(&self.body).expect("request body should be valid JSON")
    }
}

/// Scripted mock HTTP response.
enum MockResponse {
    /// Immediate complete response (`status`, `content_type`, `body`).
    Immediate {
        status: u16,
        content_type: String,
        body: String,
    },
    /// Chunked SSE response sent chunk-by-chunk with optional per-chunk delay.
    StreamChunks {
        status: u16,
        content_type: String,
        chunks: Vec<(Duration, Vec<u8>)>,
    },
    /// Sends HTTP 200 SSE headers and then stalls silently until the client disconnects
    /// or `hold_for` elapses (used to test 0ms cancellation during silent reasoning).
    SilentStall { hold_for: Duration },
}

struct MockServer {
    base_url: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    _handle: tokio::task::JoinHandle<()>,
}

impl MockServer {
    async fn start(responses: Vec<MockResponse>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().unwrap();
        let queue = Arc::new(Mutex::new(VecDeque::from(responses)));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let req_store = Arc::clone(&requests);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let queue = Arc::clone(&queue);
                let req_store = Arc::clone(&req_store);
                tokio::spawn(async move {
                    let Some(req) = read_http_request(&mut stream).await else {
                        return;
                    };
                    req_store.lock().unwrap().push(req);

                    let next_resp = queue.lock().unwrap().pop_front();
                    let Some(resp) = next_resp else {
                        let _ = write_all(
                            &mut stream,
                            b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 17\r\nConnection: close\r\n\r\nno mock responses",
                        )
                        .await;
                        return;
                    };

                    match resp {
                        MockResponse::Immediate {
                            status,
                            content_type,
                            body,
                        } => {
                            let header = format!(
                                "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = write_all(&mut stream, header.as_bytes()).await;
                            let _ = write_all(&mut stream, body.as_bytes()).await;
                        }
                        MockResponse::StreamChunks {
                            status,
                            content_type,
                            chunks,
                        } => {
                            let header = format!(
                                "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
                            );
                            if write_all(&mut stream, header.as_bytes()).await.is_err() {
                                return;
                            }
                            for (delay, bytes) in chunks {
                                if !delay.is_zero() {
                                    tokio::time::sleep(delay).await;
                                }
                                let frame = format!("{:x}\r\n", bytes.len());
                                if write_all(&mut stream, frame.as_bytes()).await.is_err()
                                    || write_all(&mut stream, &bytes).await.is_err()
                                    || write_all(&mut stream, b"\r\n").await.is_err()
                                {
                                    return;
                                }
                            }
                            let _ = write_all(&mut stream, b"0\r\n\r\n").await;
                        }
                        MockResponse::SilentStall { hold_for } => {
                            let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                            if write_all(&mut stream, header.as_bytes()).await.is_err() {
                                return;
                            }
                            tokio::time::sleep(hold_for).await;
                        }
                    }
                });
            }
        });

        Self {
            base_url: format!("http://{addr}/v1"),
            requests,
            _handle: handle,
        }
    }

    fn recorded(&self) -> Vec<RecordedRequest> {
        self.requests.lock().unwrap().clone()
    }
}

async fn write_all(stream: &mut TcpStream, mut data: &[u8]) -> std::io::Result<()> {
    while !data.is_empty() {
        stream.writable().await?;
        match stream.try_write(data) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    ErrorKind::WriteZero,
                    "write zero bytes",
                ));
            }
            Ok(n) => data = &data[n..],
            Err(ref e) if e.kind() == ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

async fn read_http_request(stream: &mut TcpStream) -> Option<RecordedRequest> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;

    loop {
        stream.readable().await.ok()?;
        match stream.try_read(&mut tmp) {
            Ok(0) => return None,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
            }
            Err(ref e) if e.kind() == ErrorKind::WouldBlock => continue,
            Err(_) => return None,
        }
    }

    let header_str = String::from_utf8_lossy(&buf[..header_end - 4]);
    let mut lines = header_str.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();

    let mut headers = Vec::new();
    let mut content_length: usize = 0;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let k_trim = k.trim().to_string();
            let v_trim = v.trim().to_string();
            if k_trim.eq_ignore_ascii_case("content-length") {
                content_length = v_trim.parse().unwrap_or(0);
            }
            headers.push((k_trim, v_trim));
        }
    }

    while buf.len() < header_end + content_length {
        stream.readable().await.ok()?;
        match stream.try_read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(ref e) if e.kind() == ErrorKind::WouldBlock => continue,
            Err(_) => break,
        }
    }

    let body_end = (header_end + content_length).min(buf.len());
    let body = String::from_utf8_lossy(&buf[header_end..body_end]).to_string();

    Some(RecordedRequest {
        method,
        path,
        headers,
        body,
    })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[tokio::test]
async fn chat_completions_sse_reasoning_tool_calls_extra_content_and_usage() {
    let sse_chunks = vec![
        (
            Duration::ZERO,
            b"data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Let me check \"}}]}\n\n"
                .to_vec(),
        ),
        (
            Duration::ZERO,
            b"data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"the file.\"}}]}\n\n".to_vec(),
        ),
        (
            Duration::ZERO,
            b"data: {\"choices\":[{\"delta\":{\"content\":\"Checking \"}}]}\n\n".to_vec(),
        ),
        (
            Duration::ZERO,
            br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_gem_1","type":"function","extra_content":{"google":{"thought_signature":"sig_xyz_123"}},"function":{"name":"read","arguments":"{\"path\":"}}]}}]}"#
                .iter()
                .copied()
                .chain(b"\n\n".iter().copied())
                .collect(),
        ),
        (
            Duration::ZERO,
            br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.cpp\"}"}}]},"finish_reason":"tool_calls"}]}"#
                .iter()
                .copied()
                .chain(b"\n\n".iter().copied())
                .collect(),
        ),
        (
            Duration::ZERO,
            b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":120,\"completion_tokens\":45,\"total_tokens\":165,\"completion_tokens_details\":{\"reasoning_tokens\":20}}}\n\n"
                .to_vec(),
        ),
        (Duration::ZERO, b"data: [DONE]\n\n".to_vec()),
    ];

    let server = MockServer::start(vec![
        MockResponse::StreamChunks {
            status: 200,
            content_type: "text/event-stream".into(),
            chunks: sse_chunks,
        },
        MockResponse::Immediate {
            status: 200,
            content_type: "application/json".into(),
            body: json!({
                "choices": [{
                    "finish_reason": "stop",
                    "message": {
                        "role": "assistant",
                        "reasoning_content": "Done thinking",
                        "content": "All good!"
                    }
                }],
                "usage": { "prompt_tokens": 200, "completion_tokens": 10, "total_tokens": 210 }
            })
            .to_string(),
        },
    ])
    .await;

    let mut config = ClientConfig::new(
        ClientProtocol::ChatCompletions,
        &server.base_url,
        "deepseek-reasoner",
    );
    config.api_key = Some("sk-test-key".into());
    config.reasoning_effort = ClientReasoningEffort::Medium;

    let cancel = CancelToken::new();
    let mut events = Vec::new();
    let resp1 = stream_chat_completions(
        &config,
        Some("You are helpful."),
        &[Message::user("Read a.cpp")],
        &[ToolDefinition {
            name: "read".into(),
            description: "Read file".into(),
            parameters: json!({ "type": "object" }),
        }],
        &cancel,
        |ev| events.push(ev),
    )
    .await
    .expect("first stream should succeed");

    assert_eq!(resp1.message.text_content(), "Checking ");
    assert_eq!(
        resp1
            .message
            .reasoning
            .as_ref()
            .and_then(|r| r.summary.as_deref()),
        Some("Let me check the file.")
    );
    assert_eq!(resp1.message.tool_calls.len(), 1);
    assert_eq!(resp1.message.tool_calls[0].id, "call_gem_1");
    assert_eq!(resp1.message.tool_calls[0].name, "read");
    assert_eq!(
        resp1.message.tool_calls[0].arguments_json,
        "{\"path\":\"a.cpp\"}"
    );
    assert_eq!(
        resp1.message.tool_calls[0].extra_content,
        Some(json!({ "google": { "thought_signature": "sig_xyz_123" } }))
    );
    assert_eq!(resp1.usage.input_tokens, 120);
    assert_eq!(resp1.usage.output_tokens, 45);
    assert_eq!(resp1.usage.reasoning_tokens, Some(20));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AgentStreamEvent::ThinkingDelta { .. }))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AgentStreamEvent::ToolCallStart { id, name } if id == "call_gem_1" && name == "read"))
    );

    // Round-trip `resp1.message` (with `extra_content` + `reasoning_content`) in a second request
    // and also test non-streaming JSON fallback response with `reasoning_content`.
    let history = vec![
        Message::user("Read a.cpp"),
        resp1.message.clone(),
        Message::tool_result("call_gem_1", Some("read".into()), "int main() {}", vec![]),
    ];
    let resp2 = stream_chat_completions(
        &config,
        Some("You are helpful."),
        &history,
        &[],
        &cancel,
        |_| {},
    )
    .await
    .expect("second (non-streaming JSON) response should succeed");
    assert_eq!(resp2.message.text_content(), "All good!");
    assert_eq!(
        resp2
            .message
            .reasoning
            .as_ref()
            .and_then(|r| r.summary.as_deref()),
        Some("Done thinking")
    );

    let recorded = server.recorded();
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[0].method, "POST");
    assert_eq!(recorded[0].path, "/v1/chat/completions");
    assert!(
        recorded[0]
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("authorization") && v == "Bearer sk-test-key")
    );
    let req1_json = recorded[0].json_body();
    assert_eq!(req1_json["reasoning_effort"], "medium");
    assert_eq!(req1_json["stream_options"]["include_usage"], true);

    let req2_json = recorded[1].json_body();
    let assistant_wire = &req2_json["messages"][2];
    assert_eq!(
        assistant_wire["reasoning_content"],
        "Let me check the file."
    );
    assert_eq!(
        assistant_wire["tool_calls"][0]["extra_content"]["google"]["thought_signature"],
        "sig_xyz_123"
    );
}

#[tokio::test]
async fn chat_completions_400_stream_options_fallback() {
    let server = MockServer::start(vec![
        MockResponse::Immediate {
            status: 400,
            content_type: "application/json".into(),
            body: json!({ "error": { "message": "unknown field: stream_options" } }).to_string(),
        },
        MockResponse::StreamChunks {
            status: 200,
            content_type: "text/event-stream".into(),
            chunks: vec![
                (
                    Duration::ZERO,
                    b"data: {\"choices\":[{\"delta\":{\"content\":\"Fallback OK\"}}]}\n\n".to_vec(),
                ),
                (Duration::ZERO, b"data: [DONE]\n\n".to_vec()),
            ],
        },
    ])
    .await;

    let config = ClientConfig::new(
        ClientProtocol::ChatCompletions,
        &server.base_url,
        "local-ollama",
    );
    let cancel = CancelToken::new();
    let resp = stream_chat_completions(&config, None, &[Message::user("hi")], &[], &cancel, |_| {})
        .await
        .expect("should succeed after 400 fallback");

    assert_eq!(resp.message.text_content(), "Fallback OK");

    let recorded = server.recorded();
    assert_eq!(recorded.len(), 2);
    assert!(recorded[0].json_body().get("stream_options").is_some());
    assert!(recorded[1].json_body().get("stream_options").is_none());
    // Default reasoning_effort should be omitted.
    assert!(recorded[0].json_body().get("reasoning_effort").is_none());
}

#[tokio::test]
async fn chat_completions_vision_image_injection_after_tool_output() {
    let server = MockServer::start(vec![
        MockResponse::StreamChunks {
            status: 200,
            content_type: "text/event-stream".into(),
            chunks: vec![
                (
                    Duration::ZERO,
                    b"data: {\"choices\":[{\"delta\":{\"content\":\"Layout looks clean.\"}}]}\n\n"
                        .to_vec(),
                ),
                (Duration::ZERO, b"data: [DONE]\n\n".to_vec()),
            ],
        },
        MockResponse::StreamChunks {
            status: 200,
            content_type: "text/event-stream".into(),
            chunks: vec![
                (
                    Duration::ZERO,
                    b"data: {\"choices\":[{\"delta\":{\"content\":\"No vision.\"}}]}\n\n".to_vec(),
                ),
                (Duration::ZERO, b"data: [DONE]\n\n".to_vec()),
            ],
        },
    ])
    .await;

    let tool_msg = Message::tool_result(
        "call_render_1",
        Some("xcpc".into()),
        "Rendered page 1 (1240x1754)",
        vec![ImageAttachment::new(
            "image/png",
            "iVBORw0KGgoAAAANSUhEUg==",
        )],
    );
    let history = vec![Message::user("Check page 1"), tool_msg];
    let cancel = CancelToken::new();

    // Case 1: vision = true -> role: "tool" followed immediately by role: "user" image_url.
    let mut cfg_vision =
        ClientConfig::new(ClientProtocol::ChatCompletions, &server.base_url, "gpt-4o");
    cfg_vision.vision = true;
    stream_chat_completions(&cfg_vision, None, &history, &[], &cancel, |_| {})
        .await
        .unwrap();

    // Case 2: vision = false -> only role: "tool", NO follow-up image_url message.
    let mut cfg_no_vision = ClientConfig::new(
        ClientProtocol::ChatCompletions,
        &server.base_url,
        "deepseek-chat",
    );
    cfg_no_vision.vision = false;
    stream_chat_completions(&cfg_no_vision, None, &history, &[], &cancel, |_| {})
        .await
        .unwrap();

    let recorded = server.recorded();
    assert_eq!(recorded.len(), 2);

    let msgs_vision = recorded[0].json_body()["messages"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(msgs_vision.len(), 3);
    assert_eq!(msgs_vision[1]["role"], "tool");
    assert_eq!(msgs_vision[1]["content"], "Rendered page 1 (1240x1754)");
    assert_eq!(msgs_vision[2]["role"], "user");
    assert_eq!(
        msgs_vision[2]["content"][1]["image_url"]["url"],
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUg=="
    );

    let msgs_no_vision = recorded[1].json_body()["messages"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(msgs_no_vision.len(), 2);
    assert_eq!(msgs_no_vision[1]["role"], "tool");
}

#[tokio::test]
async fn responses_api_sse_store_false_encrypted_reasoning_function_call_and_input_image() {
    let sse_chunks = vec![
        (
            Duration::ZERO,
            b"event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_01\",\"summary\":[]}}\n\n"
                .to_vec(),
        ),
        (
            Duration::ZERO,
            b"event: response.reasoning_summary_text.delta\ndata: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"Inspecting layout\"}\n\n"
                .to_vec(),
        ),
        (
            Duration::ZERO,
            b"event: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_01\",\"encrypted_content\":\"enc_blob_abc987\"}}\n\n"
                .to_vec(),
        ),
        (
            Duration::ZERO,
            b"event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Rendering now.\"}\n\n"
                .to_vec(),
        ),
        (
            Duration::ZERO,
            b"event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"id\":\"fc_01\",\"call_id\":\"call_resp_1\",\"name\":\"xcpc\",\"arguments\":\"\"}}\n\n"
                .to_vec(),
        ),
        (
            Duration::ZERO,
            br#"event: response.function_call_arguments.delta
data: {"type":"response.function_call_arguments.delta","item_id":"fc_01","output_index":1,"delta":"{\"action\":\"render_page_png\"}"}

"#
                .to_vec(),
        ),
        (
            Duration::ZERO,
            b"event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":300,\"output_tokens\":80,\"total_tokens\":380,\"output_tokens_details\":{\"reasoning_tokens\":50}}}}\n\n"
                .to_vec(),
        ),
    ];

    let server = MockServer::start(vec![
        MockResponse::StreamChunks {
            status: 200,
            content_type: "text/event-stream".into(),
            chunks: sse_chunks,
        },
        MockResponse::StreamChunks {
            status: 200,
            content_type: "text/event-stream".into(),
            chunks: vec![
                (
                    Duration::ZERO,
                    b"event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Looks great!\"}\n\n"
                        .to_vec(),
                ),
                (
                    Duration::ZERO,
                    b"event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":400,\"output_tokens\":20,\"total_tokens\":420}}}\n\n"
                        .to_vec(),
                ),
            ],
        },
    ])
    .await;

    let mut config = ClientConfig::new(ClientProtocol::Responses, &server.base_url, "gpt-5");
    config.vision = true;
    config.reasoning_effort = ClientReasoningEffort::High;

    let cancel = CancelToken::new();
    let mut events = Vec::new();
    let user_msg = Message::user_parts(vec![
        ContentPart::text("Inspect this screenshot"),
        ContentPart::image_base64("image/png", "QUJD"),
    ]);

    let resp1 = stream_responses(
        &config,
        Some("System instructions here."),
        std::slice::from_ref(&user_msg),
        &[ToolDefinition {
            name: "xcpc".into(),
            description: "XCPC gateway".into(),
            parameters: json!({ "type": "object" }),
        }],
        &cancel,
        |ev| events.push(ev),
    )
    .await
    .expect("responses stream 1 should succeed");

    assert_eq!(resp1.message.text_content(), "Rendering now.");
    let reasoning = resp1.message.reasoning.as_ref().expect("reasoning blob");
    assert_eq!(reasoning.id.as_deref(), Some("rs_01"));
    assert_eq!(reasoning.summary.as_deref(), Some("Inspecting layout"));
    assert_eq!(
        reasoning.encrypted_content.as_deref(),
        Some("enc_blob_abc987")
    );
    assert_eq!(resp1.message.tool_calls.len(), 1);
    assert_eq!(resp1.message.tool_calls[0].id, "call_resp_1");
    assert_eq!(resp1.message.tool_calls[0].name, "xcpc");
    assert_eq!(resp1.usage.input_tokens, 300);
    assert_eq!(resp1.usage.reasoning_tokens, Some(50));

    // Round-trip assistant message (with encrypted_content) + tool result (with image) back.
    let tool_msg = Message::tool_result(
        "call_resp_1",
        Some("xcpc".into()),
        "Page 1 rendered",
        vec![ImageAttachment::new("image/png", "UE5H")],
    );
    let resp2 = stream_responses(
        &config,
        Some("System instructions here."),
        &[user_msg, resp1.message.clone(), tool_msg],
        &[],
        &cancel,
        |_| {},
    )
    .await
    .expect("responses stream 2 should succeed");
    assert_eq!(resp2.message.text_content(), "Looks great!");

    let recorded = server.recorded();
    assert_eq!(recorded.len(), 2);

    let req1 = recorded[0].json_body();
    assert_eq!(req1["store"], false);
    assert_eq!(req1["instructions"], "System instructions here.");
    assert_eq!(req1["reasoning"]["effort"], "high");
    assert_eq!(req1["reasoning"]["summary"], "auto");
    assert_eq!(req1["input"][0]["content"][1]["type"], "input_image");
    assert_eq!(
        req1["input"][0]["content"][1]["image_url"],
        "data:image/png;base64,QUJD"
    );

    let req2 = recorded[1].json_body();
    let input2 = req2["input"].as_array().unwrap();
    // Expect: user message, reasoning (encrypted_content), assistant message, function_call,
    // function_call_output, and follow-up user message with input_image.
    assert!(input2.iter().any(|item| {
        item["type"] == "reasoning" && item["encrypted_content"] == "enc_blob_abc987"
    }));
    assert!(
        input2
            .iter()
            .any(|item| { item["type"] == "function_call" && item["call_id"] == "call_resp_1" })
    );
    assert!(input2.iter().any(|item| {
        item["type"] == "function_call_output" && item["call_id"] == "call_resp_1"
    }));
    assert!(input2.iter().any(|item| {
        item["type"] == "message"
            && item["role"] == "user"
            && item["content"]
                .as_array()
                .map(|arr| {
                    arr.iter().any(|p| {
                        p["type"] == "input_image" && p["image_url"] == "data:image/png;base64,UE5H"
                    })
                })
                .unwrap_or(false)
    }));
}

#[tokio::test]
async fn non_json_502_html_truncation_and_secret_redaction() {
    let huge_html = format!(
        "<html><body><h1>502 Bad Gateway</h1><p>leaked key sk-super-secret-9999 and proxy http://alice:topsecretpw@proxy.local:7890</p>{}</body></html>",
        "X".repeat(1200)
    );
    let server = MockServer::start(vec![MockResponse::Immediate {
        status: 502,
        content_type: "text/html".into(),
        body: huge_html,
    }])
    .await;

    let mut config = ClientConfig::new(ClientProtocol::ChatCompletions, &server.base_url, "gpt-4o");
    config.api_key = Some("sk-super-secret-9999".into());
    // Direct loopback server; we test proxy credential redaction via secrets_to_redact + redact_secrets.
    let cancel = CancelToken::new();
    let err = stream_chat_completions(
        &config,
        None,
        &[Message::user("hello")],
        &[],
        &cancel,
        |_| {},
    )
    .await
    .expect_err("502 should return error");

    let msg = err.to_string();
    assert!(msg.contains("HTTP 502"), "msg was: {msg}");
    assert!(
        msg.contains("[truncated]"),
        "msg should be truncated: {msg}"
    );
    assert!(
        !msg.contains("sk-super-secret-9999"),
        "API key must be redacted: {msg}"
    );
    assert!(
        !msg.contains("alice:topsecretpw"),
        "URL credentials must be redacted: {msg}"
    );
    assert!(msg.contains("[REDACTED]"));
    // Verify body portion was capped around MAX_ERROR_BODY_CHARS.
    assert!(msg.chars().count() < MAX_ERROR_BODY_CHARS + 64);

    // Also verify proxy credential redaction helper directly.
    let mut proxy_cfg = config.clone();
    proxy_cfg.proxy = Some("socks5://bob:hunter2@127.0.0.1:1080".into());
    let scrubbed = redact_secrets(
        "connect failed via socks5://bob:hunter2@127.0.0.1:1080 with token sk-super-secret-9999",
        &proxy_cfg.secrets_to_redact(),
    );
    assert!(!scrubbed.contains("hunter2"));
    assert!(!scrubbed.contains("bob"));
    assert!(!scrubbed.contains("sk-super-secret-9999"));
    assert!(scrubbed.contains("socks5://[REDACTED]@127.0.0.1:1080"));
}

#[tokio::test]
async fn fetch_models_and_test_connection() {
    let server = MockServer::start(vec![
        MockResponse::Immediate {
            status: 200,
            content_type: "application/json".into(),
            body: json!({
                "data": [
                    { "id": "gpt-5", "owned_by": "openai" },
                    { "id": "deepseek-chat", "owned_by": "deepseek" }
                ]
            })
            .to_string(),
        },
        MockResponse::Immediate {
            status: 200,
            content_type: "application/json".into(),
            body: json!({
                "data": [
                    { "id": "gpt-5" },
                    { "id": "deepseek-chat" }
                ]
            })
            .to_string(),
        },
        MockResponse::Immediate {
            status: 401,
            content_type: "application/json".into(),
            body: json!({
                "error": { "message": "Invalid API key sk-leak-check-777" }
            })
            .to_string(),
        },
    ])
    .await;

    let mut config = ClientConfig::new(
        ClientProtocol::ChatCompletions,
        &server.base_url,
        "deepseek-chat",
    );
    config.api_key = Some("sk-leak-check-777".into());

    let models = fetch_models(&config, None).await.expect("fetch_models ok");
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "deepseek-chat");
    assert_eq!(models[1].id, "gpt-5");

    let ok_res = test_connection(&config, None).await;
    assert!(ok_res.ok);
    assert_eq!(ok_res.status, Some(200));
    assert_eq!(ok_res.model_count, Some(2));
    assert!(ok_res.error.is_none());

    let fail_res = test_connection(&config, None).await;
    assert!(!fail_res.ok);
    assert_eq!(fail_res.status, Some(401));
    let err_text = fail_res.error.expect("error message");
    assert!(!err_text.contains("sk-leak-check-777"));
    assert!(err_text.contains("[REDACTED]"));
}

#[tokio::test]
async fn zero_ms_cancellation_during_stalled_silent_sse_stream() {
    let server = MockServer::start(vec![MockResponse::SilentStall {
        hold_for: Duration::from_secs(30),
    }])
    .await;

    let config = ClientConfig::new(
        ClientProtocol::ChatCompletions,
        &server.base_url,
        "deepseek-reasoner",
    );
    let cancel = CancelToken::new();
    let cancel_trigger = cancel.clone();

    // Cancel after 25ms while the server is completely silent.
    let cancel_time = Arc::new(Mutex::new(None::<Instant>));
    let cancel_time_writer = Arc::clone(&cancel_time);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(25)).await;
        *cancel_time_writer.lock().unwrap() = Some(Instant::now());
        cancel_trigger.cancel();
    });

    let err = stream_chat_completions(
        &config,
        None,
        &[Message::user("think")],
        &[],
        &cancel,
        |_| {},
    )
    .await
    .expect_err("stalled stream should abort on cancel");

    assert!(matches!(err, ClientError::Cancelled));
    let elapsed_after_cancel = cancel_time
        .lock()
        .unwrap()
        .expect("cancel was triggered")
        .elapsed();
    assert!(
        elapsed_after_cancel < Duration::from_millis(100),
        "cancellation took {:?}, expected < 100ms",
        elapsed_after_cancel
    );
}

#[tokio::test]
async fn zero_ms_cancellation_during_stalled_silent_responses_sse_stream() {
    let server = MockServer::start(vec![MockResponse::SilentStall {
        hold_for: Duration::from_secs(30),
    }])
    .await;

    let config = ClientConfig::new(ClientProtocol::Responses, &server.base_url, "gpt-5");
    let cancel = CancelToken::new();
    let cancel_trigger = cancel.clone();

    let cancel_time = Arc::new(Mutex::new(None::<Instant>));
    let cancel_time_writer = Arc::clone(&cancel_time);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(25)).await;
        *cancel_time_writer.lock().unwrap() = Some(Instant::now());
        cancel_trigger.cancel();
    });

    let err = stream_responses(
        &config,
        None,
        &[Message::user("think")],
        &[],
        &cancel,
        |_| {},
    )
    .await
    .expect_err("stalled responses stream should abort on cancel");

    assert!(matches!(err, ClientError::Cancelled));
    let elapsed_after_cancel = cancel_time
        .lock()
        .unwrap()
        .expect("cancel was triggered")
        .elapsed();
    assert!(
        elapsed_after_cancel < Duration::from_millis(100),
        "cancellation took {:?}, expected < 100ms",
        elapsed_after_cancel
    );
}

#[tokio::test]
async fn stall_timeout_during_silent_responses_sse_stream() {
    let server = MockServer::start(vec![MockResponse::SilentStall {
        hold_for: Duration::from_secs(30),
    }])
    .await;

    let mut config = ClientConfig::new(ClientProtocol::Responses, &server.base_url, "gpt-5");
    config.stall_timeout_secs = 0; // Clamped to 1s sleep while keeping 0s in error message.
    let cancel = CancelToken::new();

    let err = stream_responses(
        &config,
        None,
        &[Message::user("think")],
        &[],
        &cancel,
        |_| {},
    )
    .await
    .expect_err("stalled responses stream should time out");

    match err {
        ClientError::Timeout(msg) => assert!(
            msg.contains("no SSE data received for 0s"),
            "unexpected timeout message: {msg}"
        ),
        other => panic!("expected ClientError::Timeout, got {other:?}"),
    }
}

struct MockExecutor {
    calls: AtomicUsize,
}

impl ToolExecutor for MockExecutor {
    fn execute(&self, name: &str, args: Value, _cancel: Arc<AtomicBool>) -> ToolExecOutput {
        let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        ToolExecOutput::ok(format!("tool={name} call={n} args={args}"))
    }
}

#[tokio::test]
async fn agent_runner_multi_step_loop_and_compact_conversation() {
    let tool_call_sse = vec![
        (
            Duration::ZERO,
            br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"read","arguments":"{\"path\":\"a.md\"}"}}]},"finish_reason":"tool_calls"}]}"#
                .iter()
                .copied()
                .chain(b"\n\n".iter().copied())
                .collect(),
        ),
        (
            Duration::ZERO,
            b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":50,\"completion_tokens\":10,\"total_tokens\":60}}\n\n"
                .to_vec(),
        ),
        (Duration::ZERO, b"data: [DONE]\n\n".to_vec()),
    ];

    let final_sse = vec![
        (
            Duration::ZERO,
            b"data: {\"choices\":[{\"delta\":{\"content\":\"Finished reading a.md.\"},\"finish_reason\":\"stop\"}]}\n\n"
                .to_vec(),
        ),
        (
            Duration::ZERO,
            b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":80,\"completion_tokens\":15,\"total_tokens\":95}}\n\n"
                .to_vec(),
        ),
        (Duration::ZERO, b"data: [DONE]\n\n".to_vec()),
    ];

    let compact_sse = vec![
        (
            Duration::ZERO,
            b"data: {\"choices\":[{\"delta\":{\"content\":\"Checkpoint: read a.md successfully.\"},\"finish_reason\":\"stop\"}]}\n\n"
                .to_vec(),
        ),
        (
            Duration::ZERO,
            b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":40,\"completion_tokens\":8,\"total_tokens\":48}}\n\n"
                .to_vec(),
        ),
        (Duration::ZERO, b"data: [DONE]\n\n".to_vec()),
    ];

    let server = MockServer::start(vec![
        MockResponse::StreamChunks {
            status: 200,
            content_type: "text/event-stream".into(),
            chunks: tool_call_sse,
        },
        MockResponse::StreamChunks {
            status: 200,
            content_type: "text/event-stream".into(),
            chunks: final_sse,
        },
        MockResponse::StreamChunks {
            status: 200,
            content_type: "text/event-stream".into(),
            chunks: compact_sse,
        },
    ])
    .await;

    let config = ClientConfig::new(
        ClientProtocol::ChatCompletions,
        &server.base_url,
        "deepseek-chat",
    );
    let runner = AgentRunner::new();
    let executor = Arc::new(MockExecutor {
        calls: AtomicUsize::new(0),
    });

    let req = AgentTurnRequest::new(config.clone(), vec![Message::user("Read a.md")]);
    let mut events = Vec::new();
    let res = runner
        .run_turn(req, executor, CancelToken::new(), |ev| events.push(ev))
        .await
        .expect("turn should complete");

    assert_eq!(res.steps_executed, 1);
    assert!(!res.paused_at_step_limit);
    assert!(!res.cancelled);
    assert_eq!(res.new_messages.len(), 3); // assistant(tool_call), tool(result), assistant(final)
    assert_eq!(
        res.final_assistant_message.as_ref().unwrap().text_content(),
        "Finished reading a.md."
    );
    assert_eq!(res.total_usage.total_tokens, 155);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AgentStreamEvent::ToolExecStart { name, .. } if name == "read"))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AgentStreamEvent::ToolExecFinish { ok: true, .. }))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        AgentStreamEvent::TurnComplete {
            paused_at_step_limit: false,
            ..
        }
    )));

    // Verify `compact_conversation`.
    let mut full_history = vec![Message::user("Read a.md")];
    full_history.extend(res.new_messages);
    let (summary, compact_usage) =
        compact_conversation(&config, &full_history, &CancelToken::new())
            .await
            .expect("compact should succeed");
    assert_eq!(summary, "Checkpoint: read a.md successfully.");
    assert_eq!(compact_usage.total_tokens, 48);
}

#[tokio::test]
async fn agent_runner_max_tool_steps_pause_and_single_active_turn_guard() {
    let make_tool_sse = |id: &str| {
        MockResponse::StreamChunks {
        status: 200,
        content_type: "text/event-stream".into(),
        chunks: vec![
            (
                Duration::ZERO,
                format!(
                    "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":0,\"id\":\"{id}\",\"type\":\"function\",\"function\":{{\"name\":\"list\",\"arguments\":\"{{}}\"}}}}]}}}}]}}\n\n"
                )
                .into_bytes(),
            ),
            (Duration::ZERO, b"data: [DONE]\n\n".to_vec()),
        ],
    }
    };

    let server = MockServer::start(vec![
        make_tool_sse("call_s1"),
        make_tool_sse("call_s2"),
        // Third response is a slow stall to test concurrent turn rejection.
        MockResponse::SilentStall {
            hold_for: Duration::from_secs(10),
        },
    ])
    .await;

    let config = ClientConfig::new(
        ClientProtocol::ChatCompletions,
        &server.base_url,
        "deepseek-chat",
    );
    let runner = AgentRunner::new();
    let executor = Arc::new(MockExecutor {
        calls: AtomicUsize::new(0),
    });

    // Limit to 2 tool steps: should execute 2 steps and pause cleanly.
    let mut req = AgentTurnRequest::new(config.clone(), vec![Message::user("loop")]);
    req.max_tool_steps = 2;
    let res = runner
        .run_turn(req, executor.clone(), CancelToken::new(), |_| {})
        .await
        .expect("should pause cleanly");
    assert!(res.paused_at_step_limit);
    assert_eq!(res.steps_executed, 2);
    assert_eq!(res.new_messages.len(), 4); // 2 * (assistant + tool)
    assert!(!runner.is_busy());

    // Single active turn guard: launch one stalled turn and verify a second returns Busy.
    let runner_clone = runner.clone();
    let cancel_first = CancelToken::new();
    let cancel_first_bg = cancel_first.clone();
    let req_stall = AgentTurnRequest::new(config.clone(), vec![Message::user("stall")]);
    let exec_bg = executor.clone();
    let bg = tokio::spawn(async move {
        runner_clone
            .run_turn(req_stall, exec_bg, cancel_first_bg, |_| {})
            .await
    });

    // Wait briefly until `runner` marks itself busy.
    for _ in 0..50 {
        if runner.is_busy() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(runner.is_busy());

    let second = runner
        .run_turn(
            AgentTurnRequest::new(config, vec![Message::user("concurrent")]),
            executor,
            CancelToken::new(),
            |_| {},
        )
        .await;
    assert!(matches!(second, Err(ClientError::Busy)));

    // Cleanly cancel the background turn and confirm guard releases.
    cancel_first.cancel();
    let bg_res = bg.await.unwrap().expect("cancelled turn returns Ok");
    assert!(bg_res.cancelled);
    assert!(!runner.is_busy());
}

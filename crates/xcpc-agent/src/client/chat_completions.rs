//! OpenAI Chat Completions (`POST {base_url}/chat/completions`) streaming adapter.
//!
//! Supports:
//! - `stream: true` + `stream_options: { include_usage: true }` with automatic HTTP 400 fallback
//!   retrying without `stream_options`
//! - DeepSeek `reasoning_content` (both streaming and non-streaming JSON responses)
//! - Gemini `tool_calls[*].extra_content` preservation and round-tripping
//! - Optional `reasoning_effort` (omitted when `Default`)
//! - Multimodal vision image injection (both user messages and `role: "tool"` -> follow-up
//!   `role: "user"` `image_url` messages when `config.vision == true`)
//! - 0ms `CancelToken` abort and per-chunk stall timeout via `tokio::select!`

use super::http::{
    build_headers, build_http_client, format_error_body, normalize_base_url, read_text_with_cancel,
    redact_secrets, send_with_cancel,
};
use super::sse::{SseEvent, SseParser};
use super::types::{
    AgentStreamEvent, CancelToken, ClientConfig, ClientError, ContentPart, Message, MessageRole,
    ReasoningBlob, StreamResponse, ToolCall, ToolDefinition, Usage,
};
use futures_util::StreamExt;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::time::Duration;

/// Builds the JSON request body for `POST {base_url}/chat/completions`.
pub(crate) fn build_request_body(
    config: &ClientConfig,
    system_prompt: Option<&str>,
    messages: &[Message],
    tools: &[ToolDefinition],
    include_stream_options: bool,
) -> Value {
    let mut body = Map::new();
    body.insert("model".into(), Value::String(config.model.clone()));
    body.insert("stream".into(), Value::Bool(true));

    if include_stream_options {
        body.insert("stream_options".into(), json!({ "include_usage": true }));
    }

    if let Some(temp) = config.temperature {
        body.insert("temperature".into(), json!(temp));
    }

    if let Some(effort) = config.reasoning_effort.as_api_str() {
        body.insert("reasoning_effort".into(), Value::String(effort.to_string()));
    }

    let mut wire_messages = Vec::new();
    if let Some(sys) = system_prompt.map(str::trim).filter(|s| !s.is_empty()) {
        wire_messages.push(json!({
            "role": "system",
            "content": sys,
        }));
    }

    for msg in messages {
        match msg.role {
            MessageRole::System => {
                wire_messages.push(json!({
                    "role": "system",
                    "content": msg.text_content(),
                }));
            }
            MessageRole::User => {
                let images = msg.images();
                if config.vision && !images.is_empty() {
                    let mut parts = Vec::new();
                    for part in &msg.content {
                        match part {
                            ContentPart::Text { text } if !text.is_empty() => {
                                parts.push(json!({
                                    "type": "text",
                                    "text": text,
                                }));
                            }
                            ContentPart::ImageBase64 { mime_type, data } => {
                                parts.push(json!({
                                    "type": "image_url",
                                    "image_url": {
                                        "url": format!("data:{mime_type};base64,{data}"),
                                    },
                                }));
                            }
                            _ => {}
                        }
                    }
                    wire_messages.push(json!({
                        "role": "user",
                        "content": parts,
                    }));
                } else {
                    wire_messages.push(json!({
                        "role": "user",
                        "content": msg.text_content(),
                    }));
                }
            }
            MessageRole::Assistant => {
                let mut obj = Map::new();
                obj.insert("role".into(), Value::String("assistant".into()));
                let text = msg.text_content();
                if text.is_empty() && !msg.tool_calls.is_empty() {
                    obj.insert("content".into(), Value::Null);
                } else {
                    obj.insert("content".into(), Value::String(text));
                }

                if let Some(reasoning) = &msg.reasoning
                    && let Some(summary) = reasoning.summary.as_deref()
                    && !summary.is_empty()
                {
                    obj.insert(
                        "reasoning_content".into(),
                        Value::String(summary.to_string()),
                    );
                }

                if !msg.tool_calls.is_empty() {
                    let tc_values: Vec<Value> = msg
                        .tool_calls
                        .iter()
                        .map(|tc| {
                            let mut tc_obj = Map::new();
                            tc_obj.insert("id".into(), Value::String(tc.id.clone()));
                            tc_obj.insert("type".into(), Value::String("function".into()));
                            tc_obj.insert(
                                "function".into(),
                                json!({
                                    "name": tc.name,
                                    "arguments": tc.arguments_json,
                                }),
                            );
                            if let Some(extra) = &tc.extra_content {
                                tc_obj.insert("extra_content".into(), extra.clone());
                            }
                            Value::Object(tc_obj)
                        })
                        .collect();
                    obj.insert("tool_calls".into(), Value::Array(tc_values));
                }

                wire_messages.push(Value::Object(obj));
            }
            MessageRole::Tool => {
                let mut tool_obj = Map::new();
                tool_obj.insert("role".into(), Value::String("tool".into()));
                if let Some(id) = &msg.tool_call_id {
                    tool_obj.insert("tool_call_id".into(), Value::String(id.clone()));
                }
                if let Some(name) = &msg.tool_name {
                    tool_obj.insert("name".into(), Value::String(name.clone()));
                }
                tool_obj.insert("content".into(), Value::String(msg.text_content()));
                wire_messages.push(Value::Object(tool_obj));

                // Vision image injection: emit a follow-up user multimodal message when
                // the tool returned image(s) and the configured model supports vision.
                let images = msg.images();
                if config.vision && !images.is_empty() {
                    let mut parts = Vec::with_capacity(images.len() + 1);
                    parts.push(json!({
                        "type": "text",
                        "text": "Attached image output from the previous tool result:",
                    }));
                    for img in images {
                        parts.push(json!({
                            "type": "image_url",
                            "image_url": {
                                "url": img.data_url(),
                            },
                        }));
                    }
                    wire_messages.push(json!({
                        "role": "user",
                        "content": parts,
                    }));
                }
            }
        }
    }

    body.insert("messages".into(), Value::Array(wire_messages));

    if !tools.is_empty() {
        let tool_values: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    },
                })
            })
            .collect();
        body.insert("tools".into(), Value::Array(tool_values));
    }

    Value::Object(body)
}

#[derive(Debug, Default)]
struct PartialToolCall {
    id: String,
    name: String,
    arguments_json: String,
    extra_content: Option<Value>,
    started_emitted: bool,
}

/// Executes a streaming Chat Completions request.
pub async fn stream_chat_completions<F>(
    config: &ClientConfig,
    system_prompt: Option<&str>,
    messages: &[Message],
    tools: &[ToolDefinition],
    cancel: &CancelToken,
    mut on_event: F,
) -> Result<StreamResponse, ClientError>
where
    F: FnMut(AgentStreamEvent),
{
    let base_url = normalize_base_url(&config.base_url)?;
    let client = build_http_client(config)?;
    let headers = build_headers(config)?;
    let secrets = config.secrets_to_redact();
    let url = format!("{base_url}/chat/completions");

    // Attempt 1: with `stream_options: { include_usage: true }`.
    let body_with_opts = build_request_body(config, system_prompt, messages, tools, true);
    let req1 = client
        .post(&url)
        .headers(headers.clone())
        .json(&body_with_opts);
    let mut response = send_with_cancel(req1, Some(cancel), &secrets).await?;

    // Automatic 400 fallback retrying without `stream_options`.
    if response.status().as_u16() == 400 {
        let _err_body = read_text_with_cancel(response, Some(cancel), &secrets).await;
        let body_no_opts = build_request_body(config, system_prompt, messages, tools, false);
        let req2 = client.post(&url).headers(headers).json(&body_no_opts);
        response = send_with_cancel(req2, Some(cancel), &secrets).await?;
    }

    let status = response.status();
    if !status.is_success() {
        let body = read_text_with_cancel(response, Some(cancel), &secrets).await?;
        return Err(ClientError::Http {
            status: status.as_u16(),
            message: format_error_body(status.as_u16(), &body, &secrets),
        });
    }

    // Handle gateways that return non-streaming `application/json` despite `stream: true`.
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if content_type.contains("application/json") {
        let text = read_text_with_cancel(response, Some(cancel), &secrets).await?;
        return parse_non_streaming_response(&text, &secrets, &mut on_event);
    }

    let stall_timeout = Duration::from_secs(config.stall_timeout_secs.max(1));
    let mut byte_stream = response.bytes_stream();
    let mut parser = SseParser::new();
    let mut acc = ChatStreamAccumulator::default();

    loop {
        let next_chunk = tokio::select! {
            biased;
            _ = cancel.notified() => return Err(ClientError::Cancelled),
            _ = tokio::time::sleep(stall_timeout) => {
                return Err(ClientError::Timeout(format!(
                    "no SSE data received for {}s",
                    config.stall_timeout_secs
                )));
            }
            chunk = byte_stream.next() => chunk,
        };

        match next_chunk {
            Some(Ok(bytes)) => {
                for ev in parser.push_bytes(&bytes) {
                    if acc.process_sse_event(&ev, &secrets, &mut on_event)? {
                        return Ok(acc.into_response());
                    }
                }
            }
            Some(Err(e)) => {
                return Err(ClientError::Network(redact_secrets(
                    &e.to_string(),
                    &secrets,
                )));
            }
            None => {
                for ev in parser.finish() {
                    if acc.process_sse_event(&ev, &secrets, &mut on_event)? {
                        break;
                    }
                }
                break;
            }
        }
    }

    Ok(acc.into_response())
}

#[derive(Debug, Default)]
struct ChatStreamAccumulator {
    text: String,
    reasoning: String,
    tool_calls: BTreeMap<usize, PartialToolCall>,
    usage: Usage,
    finish_reason: Option<String>,
}

impl ChatStreamAccumulator {
    /// Returns `Ok(true)` when `[DONE]` sentinel is reached.
    fn process_sse_event<F>(
        &mut self,
        ev: &SseEvent,
        secrets: &[String],
        on_event: &mut F,
    ) -> Result<bool, ClientError>
    where
        F: FnMut(AgentStreamEvent),
    {
        if ev.is_done() {
            return Ok(true);
        }
        let data = ev.data.trim();
        if data.is_empty() {
            return Ok(false);
        }

        let val: Value = serde_json::from_str(data).map_err(|e| {
            ClientError::Protocol(redact_secrets(
                &format!("invalid Chat Completions SSE JSON: {e}"),
                secrets,
            ))
        })?;

        if let Some(err) = val.get("error")
            && !err.is_null()
        {
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| err.to_string());
            return Err(ClientError::Protocol(redact_secrets(&msg, secrets)));
        }

        if let Some(usage_val) = val.get("usage")
            && !usage_val.is_null()
        {
            let usage = parse_chat_usage(usage_val);
            self.usage = usage.clone();
            on_event(AgentStreamEvent::Usage { usage });
        }

        let Some(choice) = val
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
        else {
            return Ok(false);
        };

        if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finish_reason = Some(fr.to_string());
        }

        let Some(delta) = choice.get("delta") else {
            return Ok(false);
        };

        // DeepSeek / OpenRouter / vLLM reasoning delta.
        let reasoning_delta = delta
            .get("reasoning_content")
            .and_then(Value::as_str)
            .or_else(|| delta.get("reasoning").and_then(Value::as_str));
        if let Some(r) = reasoning_delta
            && !r.is_empty()
        {
            self.reasoning.push_str(r);
            on_event(AgentStreamEvent::ThinkingDelta {
                text: r.to_string(),
            });
        }

        if let Some(content) = delta.get("content").and_then(Value::as_str)
            && !content.is_empty()
        {
            self.text.push_str(content);
            on_event(AgentStreamEvent::TextDelta {
                text: content.to_string(),
            });
        }

        if let Some(tc_array) = delta.get("tool_calls").and_then(Value::as_array) {
            for (pos, tc_delta) in tc_array.iter().enumerate() {
                let idx = tc_delta
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize)
                    .unwrap_or(pos);
                let entry = self.tool_calls.entry(idx).or_default();

                if let Some(id) = tc_delta.get("id").and_then(Value::as_str)
                    && !id.is_empty()
                {
                    entry.id = id.to_string();
                }

                if let Some(extra) = tc_delta.get("extra_content")
                    && !extra.is_null()
                {
                    entry.extra_content = Some(extra.clone());
                }

                if let Some(func) = tc_delta.get("function") {
                    if let Some(name) = func.get("name").and_then(Value::as_str)
                        && !name.is_empty()
                    {
                        entry.name.push_str(name);
                    }
                    if !entry.started_emitted && !entry.name.is_empty() {
                        if entry.id.is_empty() {
                            entry.id = format!("call_{idx}");
                        }
                        entry.started_emitted = true;
                        on_event(AgentStreamEvent::ToolCallStart {
                            id: entry.id.clone(),
                            name: entry.name.clone(),
                        });
                    }
                    if let Some(args_delta) = func.get("arguments").and_then(Value::as_str)
                        && !args_delta.is_empty()
                    {
                        if entry.id.is_empty() {
                            entry.id = format!("call_{idx}");
                        }
                        entry.arguments_json.push_str(args_delta);
                        on_event(AgentStreamEvent::ToolCallArgsDelta {
                            id: entry.id.clone(),
                            delta: args_delta.to_string(),
                        });
                    }
                }
            }
        }

        Ok(false)
    }

    fn into_response(self) -> StreamResponse {
        let mut msg = Message::assistant(self.text);
        if !self.reasoning.is_empty() {
            msg.reasoning = Some(ReasoningBlob {
                id: None,
                summary: Some(self.reasoning),
                encrypted_content: None,
            });
        }
        msg.tool_calls = self
            .tool_calls
            .into_values()
            .map(|tc| ToolCall {
                id: tc.id,
                name: tc.name,
                arguments_json: tc.arguments_json,
                extra_content: tc.extra_content,
            })
            .collect();

        StreamResponse {
            message: msg,
            usage: self.usage,
            finish_reason: self.finish_reason,
        }
    }
}

fn parse_non_streaming_response<F>(
    body: &str,
    secrets: &[String],
    on_event: &mut F,
) -> Result<StreamResponse, ClientError>
where
    F: FnMut(AgentStreamEvent),
{
    let val: Value = serde_json::from_str(body).map_err(|e| {
        ClientError::Protocol(redact_secrets(
            &format!("invalid non-streaming Chat Completions JSON: {e}"),
            secrets,
        ))
    })?;

    let usage = val
        .get("usage")
        .filter(|v| !v.is_null())
        .map(parse_chat_usage)
        .unwrap_or_default();
    if usage.total_tokens > 0 || usage.input_tokens > 0 || usage.output_tokens > 0 {
        on_event(AgentStreamEvent::Usage {
            usage: usage.clone(),
        });
    }

    let choice = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .ok_or_else(|| ClientError::Protocol("missing choices[0] in response".into()))?;

    let finish_reason = choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .map(str::to_string);
    let message_val = choice
        .get("message")
        .ok_or_else(|| ClientError::Protocol("missing choices[0].message".into()))?;

    let reasoning_text = message_val
        .get("reasoning_content")
        .and_then(Value::as_str)
        .or_else(|| message_val.get("reasoning").and_then(Value::as_str))
        .unwrap_or("");
    if !reasoning_text.is_empty() {
        on_event(AgentStreamEvent::ThinkingDelta {
            text: reasoning_text.to_string(),
        });
    }

    let content_text = message_val
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !content_text.is_empty() {
        on_event(AgentStreamEvent::TextDelta {
            text: content_text.to_string(),
        });
    }

    let mut tool_calls = Vec::new();
    if let Some(arr) = message_val.get("tool_calls").and_then(Value::as_array) {
        for (idx, tc) in arr.iter().enumerate() {
            let id = tc
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("call_{idx}"));
            let name = tc
                .get("function")
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let arguments_json = tc
                .get("function")
                .and_then(|f| f.get("arguments"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let extra_content = tc.get("extra_content").filter(|v| !v.is_null()).cloned();

            on_event(AgentStreamEvent::ToolCallStart {
                id: id.clone(),
                name: name.clone(),
            });
            if !arguments_json.is_empty() {
                on_event(AgentStreamEvent::ToolCallArgsDelta {
                    id: id.clone(),
                    delta: arguments_json.clone(),
                });
            }

            tool_calls.push(ToolCall {
                id,
                name,
                arguments_json,
                extra_content,
            });
        }
    }

    let mut msg = Message::assistant(content_text);
    if !reasoning_text.is_empty() {
        msg.reasoning = Some(ReasoningBlob {
            id: None,
            summary: Some(reasoning_text.to_string()),
            encrypted_content: None,
        });
    }
    msg.tool_calls = tool_calls;

    Ok(StreamResponse {
        message: msg,
        usage,
        finish_reason,
    })
}

fn parse_chat_usage(val: &Value) -> Usage {
    let input_tokens = val
        .get("prompt_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output_tokens = val
        .get("completion_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total_tokens = val
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(input_tokens.saturating_add(output_tokens));
    let reasoning_tokens = val
        .get("completion_tokens_details")
        .and_then(|d| d.get("reasoning_tokens"))
        .and_then(Value::as_u64);
    let cached_input_tokens = val
        .get("prompt_tokens_details")
        .and_then(|d| d.get("cached_tokens"))
        .and_then(Value::as_u64);
    Usage {
        input_tokens,
        output_tokens,
        total_tokens,
        reasoning_tokens,
        cached_input_tokens,
    }
}

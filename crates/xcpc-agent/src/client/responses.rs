//! OpenAI Responses API (`POST {base_url}/responses`) streaming adapter.
//!
//! Supports:
//! - Stateless local history replay (`store: false`), never relying on `previous_response_id`
//! - `instructions` and structured `input` (`message`, `function_call`, `function_call_output`,
//!   `input_image`, and `reasoning` items with preserved `encrypted_content`)
//! - `reasoning: { effort, summary: "auto" }` when `reasoning_effort != Default`
//! - Streaming SSE events (`response.output_text.delta`, `response.reasoning_summary_text.delta`,
//!   `response.function_call_arguments.delta`, `response.output_item.added/done`,
//!   `response.completed`, `response.failed`)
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

/// Builds the JSON request body for `POST {base_url}/responses`.
pub(crate) fn build_request_body(
    config: &ClientConfig,
    system_prompt: Option<&str>,
    messages: &[Message],
    tools: &[ToolDefinition],
) -> Value {
    let mut body = Map::new();
    body.insert("model".into(), Value::String(config.model.clone()));
    body.insert("stream".into(), Value::Bool(true));
    body.insert("store".into(), Value::Bool(false));

    if let Some(sys) = system_prompt.map(str::trim).filter(|s| !s.is_empty()) {
        body.insert("instructions".into(), Value::String(sys.to_string()));
    }

    if let Some(temp) = config.temperature {
        body.insert("temperature".into(), json!(temp));
    }

    if let Some(effort) = config.reasoning_effort.as_api_str() {
        body.insert(
            "reasoning".into(),
            json!({
                "effort": effort,
                "summary": "auto",
            }),
        );
        body.insert("include".into(), json!(["reasoning.encrypted_content"]));
    }

    let mut input_items = Vec::new();
    for msg in messages {
        match msg.role {
            MessageRole::System => {
                input_items.push(json!({
                    "type": "message",
                    "role": "developer",
                    "content": [{
                        "type": "input_text",
                        "text": msg.text_content(),
                    }],
                }));
            }
            MessageRole::User => {
                let mut parts = Vec::new();
                for part in &msg.content {
                    match part {
                        ContentPart::Text { text } if !text.is_empty() => {
                            parts.push(json!({
                                "type": "input_text",
                                "text": text,
                            }));
                        }
                        ContentPart::ImageBase64 { mime_type, data } if config.vision => {
                            parts.push(json!({
                                "type": "input_image",
                                "image_url": format!("data:{mime_type};base64,{data}"),
                            }));
                        }
                        _ => {}
                    }
                }
                if parts.is_empty() {
                    parts.push(json!({
                        "type": "input_text",
                        "text": "",
                    }));
                }
                input_items.push(json!({
                    "type": "message",
                    "role": "user",
                    "content": parts,
                }));
            }
            MessageRole::Assistant => {
                // Round-trip reasoning item with `encrypted_content` when present.
                if let Some(reasoning) = &msg.reasoning
                    && (reasoning.encrypted_content.is_some() || reasoning.id.is_some())
                {
                    let mut r_obj = Map::new();
                    r_obj.insert("type".into(), Value::String("reasoning".into()));
                    if let Some(id) = &reasoning.id {
                        r_obj.insert("id".into(), Value::String(id.clone()));
                    }
                    let summary_arr = match reasoning.summary.as_deref() {
                        Some(s) if !s.is_empty() => {
                            vec![json!({ "type": "summary_text", "text": s })]
                        }
                        _ => Vec::new(),
                    };
                    r_obj.insert("summary".into(), Value::Array(summary_arr));
                    if let Some(enc) = &reasoning.encrypted_content {
                        r_obj.insert("encrypted_content".into(), Value::String(enc.clone()));
                    }
                    input_items.push(Value::Object(r_obj));
                }

                let text = msg.text_content();
                if !text.is_empty() {
                    input_items.push(json!({
                        "type": "message",
                        "role": "assistant",
                        "content": [{
                            "type": "output_text",
                            "text": text,
                        }],
                    }));
                }

                for tc in &msg.tool_calls {
                    input_items.push(json!({
                        "type": "function_call",
                        "call_id": tc.id,
                        "name": tc.name,
                        "arguments": tc.arguments_json,
                    }));
                }
            }
            MessageRole::Tool => {
                let call_id = msg.tool_call_id.as_deref().unwrap_or("");
                input_items.push(json!({
                    "type": "function_call_output",
                    "call_id": call_id,
                    "output": msg.text_content(),
                }));

                // When the tool returned images and vision is enabled, inject a follow-up
                // user message containing `input_image` parts.
                let images = msg.images();
                if config.vision && !images.is_empty() {
                    let mut parts = Vec::with_capacity(images.len() + 1);
                    parts.push(json!({
                        "type": "input_text",
                        "text": "Attached image output from the previous tool result:",
                    }));
                    for img in images {
                        parts.push(json!({
                            "type": "input_image",
                            "image_url": img.data_url(),
                        }));
                    }
                    input_items.push(json!({
                        "type": "message",
                        "role": "user",
                        "content": parts,
                    }));
                }
            }
        }
    }

    body.insert("input".into(), Value::Array(input_items));

    if !tools.is_empty() {
        let tool_values: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                })
            })
            .collect();
        body.insert("tools".into(), Value::Array(tool_values));
    }

    Value::Object(body)
}

#[derive(Debug, Default)]
struct PartialFunctionCall {
    item_id: String,
    call_id: String,
    name: String,
    arguments_json: String,
    started_emitted: bool,
}

/// Executes a streaming OpenAI Responses API request.
pub async fn stream_responses<F>(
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
    let url = format!("{base_url}/responses");

    let body = build_request_body(config, system_prompt, messages, tools);
    let req = client.post(&url).headers(headers).json(&body);
    let response = send_with_cancel(req, Some(cancel), &secrets).await?;

    let status = response.status();
    if !status.is_success() {
        let err_body = read_text_with_cancel(response, Some(cancel), &secrets).await?;
        return Err(ClientError::Http {
            status: status.as_u16(),
            message: format_error_body(status.as_u16(), &err_body, &secrets),
        });
    }

    let stall_timeout = Duration::from_secs(config.stall_timeout_secs.max(1));
    let mut byte_stream = response.bytes_stream();
    let mut parser = SseParser::new();
    let mut acc = ResponsesStreamAccumulator::default();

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
struct ResponsesStreamAccumulator {
    text: String,
    reasoning_id: Option<String>,
    reasoning_summary: String,
    encrypted_content: Option<String>,
    /// Keyed by `output_index` (or insertion order fallback).
    function_calls: BTreeMap<usize, PartialFunctionCall>,
    /// Maps `item_id` -> `output_index` for `response.function_call_arguments.delta`.
    item_id_to_index: BTreeMap<String, usize>,
    next_fallback_index: usize,
    usage: Usage,
    finish_reason: Option<String>,
}

impl ResponsesStreamAccumulator {
    fn resolve_index(&mut self, output_index: Option<usize>, item_id: Option<&str>) -> usize {
        if let Some(id) = item_id
            && let Some(&idx) = self.item_id_to_index.get(id)
        {
            return idx;
        }
        let idx = output_index.unwrap_or_else(|| {
            let i = self.next_fallback_index;
            self.next_fallback_index += 1;
            i
        });
        if let Some(id) = item_id {
            self.item_id_to_index.insert(id.to_string(), idx);
        }
        idx
    }

    /// Returns `Ok(true)` when stream is logically finished.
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
                &format!("invalid Responses API SSE JSON: {e}"),
                secrets,
            ))
        })?;

        let event_type = val
            .get("type")
            .and_then(Value::as_str)
            .or(ev.event.as_deref())
            .unwrap_or("");

        match event_type {
            "response.output_text.delta" => {
                if let Some(delta) = val.get("delta").and_then(Value::as_str)
                    && !delta.is_empty()
                {
                    self.text.push_str(delta);
                    on_event(AgentStreamEvent::TextDelta {
                        text: delta.to_string(),
                    });
                }
            }
            "response.reasoning_summary_text.delta" => {
                if let Some(delta) = val.get("delta").and_then(Value::as_str)
                    && !delta.is_empty()
                {
                    self.reasoning_summary.push_str(delta);
                    on_event(AgentStreamEvent::ThinkingDelta {
                        text: delta.to_string(),
                    });
                }
            }
            "response.output_item.added" => {
                let output_index = val
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize);
                if let Some(item) = val.get("item") {
                    self.handle_output_item_added(output_index, item, on_event);
                }
            }
            "response.function_call_arguments.delta" => {
                let output_index = val
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize);
                let item_id = val.get("item_id").and_then(Value::as_str);
                let idx = self.resolve_index(output_index, item_id);
                let entry = self.function_calls.entry(idx).or_default();
                if let Some(delta) = val.get("delta").and_then(Value::as_str)
                    && !delta.is_empty()
                {
                    if entry.call_id.is_empty() {
                        entry.call_id = item_id
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("call_{idx}"));
                    }
                    entry.arguments_json.push_str(delta);
                    on_event(AgentStreamEvent::ToolCallArgsDelta {
                        id: entry.call_id.clone(),
                        delta: delta.to_string(),
                    });
                }
            }
            "response.function_call_arguments.done" => {
                let output_index = val
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize);
                let item_id = val.get("item_id").and_then(Value::as_str);
                let idx = self.resolve_index(output_index, item_id);
                if let Some(args) = val.get("arguments").and_then(Value::as_str) {
                    let entry = self.function_calls.entry(idx).or_default();
                    if entry.arguments_json.is_empty() && !args.is_empty() {
                        entry.arguments_json = args.to_string();
                    }
                }
            }
            "response.output_item.done" => {
                let output_index = val
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize);
                if let Some(item) = val.get("item") {
                    self.handle_output_item_done(output_index, item, on_event);
                }
            }
            "response.completed" | "response.incomplete" => {
                if let Some(resp) = val.get("response") {
                    if let Some(status) = resp.get("status").and_then(Value::as_str) {
                        self.finish_reason = Some(status.to_string());
                    }
                    if let Some(usage_val) = resp.get("usage")
                        && !usage_val.is_null()
                    {
                        let usage = parse_responses_usage(usage_val);
                        self.usage = usage.clone();
                        on_event(AgentStreamEvent::Usage { usage });
                    }
                    // Capture any reasoning `encrypted_content` present in final output array.
                    if let Some(outputs) = resp.get("output").and_then(Value::as_array) {
                        for item in outputs {
                            if item.get("type").and_then(Value::as_str) == Some("reasoning") {
                                self.capture_reasoning_item(item);
                            }
                        }
                    }
                }
                return Ok(true);
            }
            "response.failed" => {
                let msg = val
                    .get("response")
                    .and_then(|r| r.get("error"))
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str)
                    .or_else(|| {
                        val.get("error")
                            .and_then(|e| e.get("message"))
                            .and_then(Value::as_str)
                    })
                    .unwrap_or("response failed");
                return Err(ClientError::Protocol(redact_secrets(msg, secrets)));
            }
            "error" => {
                let msg = val
                    .get("message")
                    .and_then(Value::as_str)
                    .or_else(|| {
                        val.get("error")
                            .and_then(|e| e.get("message"))
                            .and_then(Value::as_str)
                    })
                    .unwrap_or("stream error");
                return Err(ClientError::Protocol(redact_secrets(msg, secrets)));
            }
            _ => {}
        }

        Ok(false)
    }

    fn handle_output_item_added<F>(
        &mut self,
        output_index: Option<usize>,
        item: &Value,
        on_event: &mut F,
    ) where
        F: FnMut(AgentStreamEvent),
    {
        match item.get("type").and_then(Value::as_str) {
            Some("function_call") => {
                let item_id = item.get("id").and_then(Value::as_str);
                let idx = self.resolve_index(output_index, item_id);
                let entry = self.function_calls.entry(idx).or_default();
                if let Some(id) = item_id {
                    entry.item_id = id.to_string();
                }
                let call_id = item
                    .get("call_id")
                    .and_then(Value::as_str)
                    .or(item_id)
                    .unwrap_or("");
                if !call_id.is_empty() {
                    entry.call_id = call_id.to_string();
                } else if entry.call_id.is_empty() {
                    entry.call_id = format!("call_{idx}");
                }
                if let Some(name) = item.get("name").and_then(Value::as_str)
                    && !name.is_empty()
                {
                    entry.name = name.to_string();
                }
                if !entry.started_emitted && !entry.name.is_empty() {
                    entry.started_emitted = true;
                    on_event(AgentStreamEvent::ToolCallStart {
                        id: entry.call_id.clone(),
                        name: entry.name.clone(),
                    });
                }
                if let Some(args) = item.get("arguments").and_then(Value::as_str)
                    && !args.is_empty()
                {
                    entry.arguments_json.push_str(args);
                    on_event(AgentStreamEvent::ToolCallArgsDelta {
                        id: entry.call_id.clone(),
                        delta: args.to_string(),
                    });
                }
            }
            Some("reasoning") => {
                self.capture_reasoning_item(item);
            }
            _ => {}
        }
    }

    fn handle_output_item_done<F>(
        &mut self,
        output_index: Option<usize>,
        item: &Value,
        on_event: &mut F,
    ) where
        F: FnMut(AgentStreamEvent),
    {
        match item.get("type").and_then(Value::as_str) {
            Some("function_call") => {
                let item_id = item.get("id").and_then(Value::as_str);
                let idx = self.resolve_index(output_index, item_id);
                let entry = self.function_calls.entry(idx).or_default();
                if let Some(id) = item_id {
                    entry.item_id = id.to_string();
                }
                if let Some(call_id) = item.get("call_id").and_then(Value::as_str)
                    && !call_id.is_empty()
                {
                    entry.call_id = call_id.to_string();
                } else if entry.call_id.is_empty() {
                    entry.call_id = item_id
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("call_{idx}"));
                }
                if let Some(name) = item.get("name").and_then(Value::as_str)
                    && !name.is_empty()
                {
                    entry.name = name.to_string();
                }
                if !entry.started_emitted && !entry.name.is_empty() {
                    entry.started_emitted = true;
                    on_event(AgentStreamEvent::ToolCallStart {
                        id: entry.call_id.clone(),
                        name: entry.name.clone(),
                    });
                }
                if let Some(args) = item.get("arguments").and_then(Value::as_str)
                    && entry.arguments_json.is_empty()
                    && !args.is_empty()
                {
                    entry.arguments_json = args.to_string();
                    on_event(AgentStreamEvent::ToolCallArgsDelta {
                        id: entry.call_id.clone(),
                        delta: args.to_string(),
                    });
                }
            }
            Some("reasoning") => {
                self.capture_reasoning_item(item);
            }
            Some("message") => {
                // Fallback if a gateway sent full text only in `output_item.done`.
                if self.text.is_empty()
                    && let Some(content) = item.get("content").and_then(Value::as_array)
                {
                    for part in content {
                        if let Some(t) = part.get("text").and_then(Value::as_str)
                            && !t.is_empty()
                        {
                            self.text.push_str(t);
                            on_event(AgentStreamEvent::TextDelta {
                                text: t.to_string(),
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn capture_reasoning_item(&mut self, item: &Value) {
        if let Some(id) = item.get("id").and_then(Value::as_str)
            && !id.is_empty()
        {
            self.reasoning_id = Some(id.to_string());
        }
        if let Some(enc) = item.get("encrypted_content").and_then(Value::as_str)
            && !enc.is_empty()
        {
            self.encrypted_content = Some(enc.to_string());
        }
        if self.reasoning_summary.is_empty()
            && let Some(summaries) = item.get("summary").and_then(Value::as_array)
        {
            for s in summaries {
                if let Some(text) = s.get("text").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    if !self.reasoning_summary.is_empty() {
                        self.reasoning_summary.push('\n');
                    }
                    self.reasoning_summary.push_str(text);
                }
            }
        }
    }

    fn into_response(self) -> StreamResponse {
        let mut msg = Message::assistant(self.text);
        let blob = ReasoningBlob {
            id: self.reasoning_id,
            summary: if self.reasoning_summary.is_empty() {
                None
            } else {
                Some(self.reasoning_summary)
            },
            encrypted_content: self.encrypted_content,
        };
        if !blob.is_empty() {
            msg.reasoning = Some(blob);
        }
        msg.tool_calls = self
            .function_calls
            .into_values()
            .map(|fc| ToolCall {
                id: fc.call_id,
                name: fc.name,
                arguments_json: fc.arguments_json,
                extra_content: None,
            })
            .collect();

        StreamResponse {
            message: msg,
            usage: self.usage,
            finish_reason: self.finish_reason,
        }
    }
}

fn parse_responses_usage(val: &Value) -> Usage {
    let input_tokens = val.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
    let output_tokens = val
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total_tokens = val
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(input_tokens.saturating_add(output_tokens));
    let reasoning_tokens = val
        .get("output_tokens_details")
        .and_then(|d| d.get("reasoning_tokens"))
        .and_then(Value::as_u64);
    let cached_input_tokens = val
        .get("input_tokens_details")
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

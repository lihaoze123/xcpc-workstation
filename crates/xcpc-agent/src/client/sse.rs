//! Incremental Server-Sent Events (SSE) parser.
//!
//! Handles `\r\n` and `\n` line endings, multi-line `data:` fields, `event:` and
//! `id:` fields, `[DONE]` sentinels, and arbitrary TCP/UTF-8 chunk splits.

/// A single parsed SSE event frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
    pub id: Option<String>,
}

impl SseEvent {
    /// Returns `true` if this event is the OpenAI-style `[DONE]` stream sentinel.
    pub fn is_done(&self) -> bool {
        self.data.trim() == "[DONE]"
    }
}

/// Incremental byte-level SSE parser.
#[derive(Debug, Default)]
pub struct SseParser {
    /// Unprocessed bytes awaiting a `\n` terminator.
    line_buf: Vec<u8>,
    event_type: Option<String>,
    data_lines: Vec<String>,
    last_event_id: Option<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds an arbitrary chunk of bytes from the HTTP response body and returns
    /// any complete SSE events decoded from it.
    pub fn push_bytes(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.line_buf.extend_from_slice(chunk);
        let mut events = Vec::new();

        let mut start = 0;
        while let Some(rel_nl) = self.line_buf[start..].iter().position(|&b| b == b'\n') {
            let nl_idx = start + rel_nl;
            let mut line_end = nl_idx;
            if line_end > start && self.line_buf[line_end - 1] == b'\r' {
                line_end -= 1;
            }
            let line = String::from_utf8_lossy(&self.line_buf[start..line_end]).into_owned();
            if let Some(ev) = self.process_line(&line) {
                events.push(ev);
            }
            start = nl_idx + 1;
        }

        if start > 0 {
            self.line_buf.drain(..start);
        }

        events
    }

    /// Flushes any trailing buffered line/event when the underlying stream ends
    /// without a final blank line.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut events = Vec::new();
        if !self.line_buf.is_empty() {
            let mut end = self.line_buf.len();
            if end > 0 && self.line_buf[end - 1] == b'\r' {
                end -= 1;
            }
            let line = String::from_utf8_lossy(&self.line_buf[..end]).into_owned();
            self.line_buf.clear();
            if let Some(ev) = self.process_line(&line) {
                events.push(ev);
            }
        }
        if let Some(ev) = self.dispatch_event() {
            events.push(ev);
        }
        events
    }

    fn process_line(&mut self, line: &str) -> Option<SseEvent> {
        if line.is_empty() {
            return self.dispatch_event();
        }
        // Comment line (e.g. `: keep-alive` or `: OPENROUTER PROCESSING`).
        if line.starts_with(':') {
            return None;
        }

        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };

        match field {
            "event" => {
                self.event_type = Some(value.to_string());
            }
            "data" => {
                self.data_lines.push(value.to_string());
            }
            "id" if !value.contains('\0') => {
                self.last_event_id = Some(value.to_string());
            }
            _ => {
                // Ignore `retry` and unknown fields per SSE spec.
            }
        }

        None
    }

    fn dispatch_event(&mut self) -> Option<SseEvent> {
        if self.data_lines.is_empty() && self.event_type.is_none() {
            return None;
        }
        let data = self.data_lines.join("\n");
        self.data_lines.clear();
        let event = self.event_type.take();
        Some(SseEvent {
            event,
            data,
            id: self.last_event_id.clone(),
        })
    }
}

use super::http::redact_secrets;
use super::types::{CancelToken, ClientError};
use futures_util::StreamExt;
use std::time::Duration;

/// Drives a streaming SSE `reqwest::Response`, applying cancellation, per-chunk stall timeout,
/// secret redaction on transport errors, and final `SseParser::finish` flushing.
///
/// The `on_event` callback returns `Ok(true)` to stop reading early (e.g., on `[DONE]` or
/// `response.completed`).
pub(crate) async fn drive_sse_stream<F>(
    response: reqwest::Response,
    stall_timeout_secs: u64,
    cancel: &CancelToken,
    secrets: &[String],
    mut on_event: F,
) -> Result<(), ClientError>
where
    F: FnMut(&SseEvent) -> Result<bool, ClientError>,
{
    let stall_timeout = Duration::from_secs(stall_timeout_secs.max(1));
    let mut byte_stream = response.bytes_stream();
    let mut parser = SseParser::new();

    loop {
        let next_chunk = tokio::select! {
            biased;
            _ = cancel.notified() => return Err(ClientError::Cancelled),
            _ = tokio::time::sleep(stall_timeout) => {
                return Err(ClientError::Timeout(format!(
                    "no SSE data received for {stall_timeout_secs}s"
                )));
            }
            chunk = byte_stream.next() => chunk,
        };

        match next_chunk {
            Some(Ok(bytes)) => {
                for ev in parser.push_bytes(&bytes) {
                    if on_event(&ev)? {
                        return Ok(());
                    }
                }
            }
            Some(Err(e)) => {
                return Err(ClientError::Network(redact_secrets(
                    &e.to_string(),
                    secrets,
                )));
            }
            None => {
                for ev in parser.finish() {
                    if on_event(&ev)? {
                        break;
                    }
                }
                break;
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_crlf_and_lf_and_multiline_data() {
        let mut parser = SseParser::new();
        let raw =
            b": keepalive\r\nevent: message\r\ndata: line1\r\ndata: line2\r\n\r\ndata: [DONE]\n\n";
        let events = parser.push_bytes(raw);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(events[0].data, "line1\nline2");
        assert!(!events[0].is_done());
        assert!(events[1].is_done());
    }

    #[test]
    fn handles_arbitrary_byte_splits_including_utf8() {
        let mut parser = SseParser::new();
        let payload = "event: delta\ndata: 你好世界\n\n".as_bytes();
        let mut collected = Vec::new();
        // Feed 1 byte at a time to stress-test multi-byte UTF-8 boundary splits.
        for b in payload {
            collected.extend(parser.push_bytes(&[*b]));
        }
        collected.extend(parser.finish());
        assert_eq!(collected.len(), 1);
        assert_eq!(collected[0].event.as_deref(), Some("delta"));
        assert_eq!(collected[0].data, "你好世界");
    }
}

//! HTTP client factory, proxy/auth setup, secret redaction, error truncation,
//! `/models` discovery, and connection testing.

use super::types::{CancelToken, ClientConfig, ClientError, ConnectionTestResult, ModelInfo};
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;
use std::time::{Duration, Instant};

/// Maximum number of characters retained from a raw/non-JSON upstream error body
/// (e.g. a 502/504 HTML gateway error page).
pub const MAX_ERROR_BODY_CHARS: usize = 512;

/// Normalizes and validates the provider base URL (trims whitespace and trailing `/`).
pub fn normalize_base_url(base_url: &str) -> Result<String, ClientError> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(ClientError::InvalidConfig("base_url is empty".into()));
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|e| ClientError::InvalidConfig(format!("invalid base_url: {e}")))?;
    match parsed.scheme() {
        "http" | "https" => Ok(trimmed.to_string()),
        other => Err(ClientError::InvalidConfig(format!(
            "unsupported base_url scheme '{other}' (expected http or https)"
        ))),
    }
}

/// Builds a `reqwest::Client` configured with connect timeout and either an explicit
/// proxy (`http://`, `https://`, `socks5://`) or system environment proxies by default.
pub fn build_http_client(config: &ClientConfig) -> Result<reqwest::Client, ClientError> {
    let secrets = config.secrets_to_redact();
    let connect_timeout = Duration::from_secs(config.connect_timeout_secs.max(1));

    let mut builder = reqwest::Client::builder().connect_timeout(connect_timeout);

    if let Some(proxy_raw) = config
        .proxy
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let proxy = reqwest::Proxy::all(proxy_raw).map_err(|e| {
            ClientError::InvalidConfig(redact_secrets(&format!("invalid proxy: {e}"), &secrets))
        })?;
        builder = builder.proxy(proxy);
    }

    builder.build().map_err(|e| {
        ClientError::Network(redact_secrets(
            &format!("failed to build HTTP client: {e}"),
            &secrets,
        ))
    })
}

/// Builds default request headers (Bearer token + user-configured custom headers).
pub fn build_headers(config: &ClientConfig) -> Result<HeaderMap, ClientError> {
    let secrets = config.secrets_to_redact();
    let mut map = HeaderMap::new();

    if let Some(key) = config
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let val = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|e| {
            ClientError::InvalidConfig(redact_secrets(
                &format!("invalid api_key header value: {e}"),
                &secrets,
            ))
        })?;
        map.insert(AUTHORIZATION, val);
    }

    for (name, value) in &config.headers {
        let header_name = HeaderName::from_bytes(name.trim().as_bytes()).map_err(|e| {
            ClientError::InvalidConfig(format!("invalid custom header name '{name}': {e}"))
        })?;
        let header_val = HeaderValue::from_str(value.trim()).map_err(|e| {
            ClientError::InvalidConfig(redact_secrets(
                &format!("invalid custom header value for '{name}': {e}"),
                &secrets,
            ))
        })?;
        map.insert(header_name, header_val);
    }

    Ok(map)
}

/// Scrubs API keys, proxy credentials, and URL userinfo (`scheme://user:pass@host`)
/// from an error message or log string.
pub fn redact_secrets(input: &str, secrets: &[String]) -> String {
    let mut out = redact_url_userinfo(input);
    for secret in secrets {
        let s = secret.trim();
        if !s.is_empty() {
            out = out.replace(s, "[REDACTED]");
        }
    }
    out
}

/// Replaces `://user:pass@` or `://user@` credentials inside URLs with `://[REDACTED]@`.
fn redact_url_userinfo(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(scheme_pos) = rest.find("://") {
        let after_scheme_idx = scheme_pos + 3;
        result.push_str(&rest[..after_scheme_idx]);
        rest = &rest[after_scheme_idx..];

        // Authority ends at the first `/`, `?`, `#`, whitespace, quote, or closing bracket.
        let authority_end = rest
            .find(|c: char| {
                c == '/'
                    || c == '?'
                    || c == '#'
                    || c.is_whitespace()
                    || c == '"'
                    || c == '\''
                    || c == ')'
                    || c == '>'
            })
            .unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if let Some(at_pos) = authority.rfind('@') {
            result.push_str("[REDACTED]@");
            result.push_str(&authority[at_pos + 1..]);
            rest = &rest[authority_end..];
        }
    }

    result.push_str(rest);
    result
}

/// Truncates a string safely on a UTF-8 character boundary to at most `max_chars` characters.
pub fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}… [truncated]")
    } else {
        prefix
    }
}

/// Formats an HTTP error response body: extracts structured JSON error messages when
/// available, truncates raw/non-JSON bodies (such as 502/504 HTML pages) to
/// `MAX_ERROR_BODY_CHARS`, and redacts all secrets.
pub fn format_error_body(status: u16, body: &str, secrets: &[String]) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return format!("empty response body (HTTP {status})");
    }

    let extracted = serde_json::from_str::<Value>(trimmed)
        .ok()
        .and_then(|val| extract_json_error_message(&val));

    let raw_msg = extracted.unwrap_or_else(|| trimmed.to_string());
    let truncated = truncate_chars(&raw_msg, MAX_ERROR_BODY_CHARS);
    redact_secrets(&truncated, secrets)
}

fn extract_json_error_message(val: &Value) -> Option<String> {
    if let Some(err) = val.get("error") {
        if let Some(msg) = err.get("message").and_then(Value::as_str)
            && !msg.trim().is_empty()
        {
            return Some(msg.trim().to_string());
        }
        if let Some(msg) = err.as_str()
            && !msg.trim().is_empty()
        {
            return Some(msg.trim().to_string());
        }
    }
    if let Some(msg) = val.get("message").and_then(Value::as_str)
        && !msg.trim().is_empty()
    {
        return Some(msg.trim().to_string());
    }
    if let Some(msg) = val.get("detail").and_then(Value::as_str)
        && !msg.trim().is_empty()
    {
        return Some(msg.trim().to_string());
    }
    None
}

/// Fetches the model list via `GET {base_url}/models`.
pub async fn fetch_models(
    config: &ClientConfig,
    cancel: Option<&CancelToken>,
) -> Result<Vec<ModelInfo>, ClientError> {
    let base_url = normalize_base_url(&config.base_url)?;
    let client = build_http_client(config)?;
    let headers = build_headers(config)?;
    let secrets = config.secrets_to_redact();
    let url = format!("{base_url}/models");
    let total_timeout = Duration::from_secs(config.connect_timeout_secs.max(15));

    let req = client.get(&url).headers(headers).timeout(total_timeout);
    let response = send_with_cancel(req, cancel, &secrets).await?;
    let response = ensure_success_response(response, cancel, &secrets).await?;
    let body = read_text_with_cancel(response, cancel, &secrets).await?;

    let parsed: Value = serde_json::from_str(&body).map_err(|e| {
        ClientError::Protocol(redact_secrets(
            &format!(
                "invalid /models JSON response ({e}): {}",
                truncate_chars(body.trim(), MAX_ERROR_BODY_CHARS)
            ),
            &secrets,
        ))
    })?;

    let items = parsed
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| parsed.as_array())
        .ok_or_else(|| ClientError::Protocol("missing 'data' array in /models response".into()))?;

    let mut models = Vec::with_capacity(items.len());
    for item in items {
        if let Some(id) = item.get("id").and_then(Value::as_str)
            && !id.trim().is_empty()
        {
            let owned_by = item
                .get("owned_by")
                .and_then(Value::as_str)
                .map(|s| s.to_string());
            models.push(ModelInfo {
                id: id.to_string(),
                owned_by,
            });
        }
    }
    models.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(models)
}

/// Probes connectivity to `{base_url}/models` and returns latency + status or a redacted error.
pub async fn test_connection(
    config: &ClientConfig,
    cancel: Option<&CancelToken>,
) -> ConnectionTestResult {
    let started = Instant::now();
    let base_url = match normalize_base_url(&config.base_url) {
        Ok(u) => u,
        Err(e) => {
            return ConnectionTestResult {
                ok: false,
                status: None,
                latency_ms: started.elapsed().as_millis() as u64,
                model_count: None,
                error_code: Some(e.error_code().to_owned()),
                error: Some(e.to_string()),
            };
        }
    };
    let client = match build_http_client(config) {
        Ok(c) => c,
        Err(e) => {
            return ConnectionTestResult {
                ok: false,
                status: None,
                latency_ms: started.elapsed().as_millis() as u64,
                model_count: None,
                error_code: Some(e.error_code().to_owned()),
                error: Some(e.to_string()),
            };
        }
    };
    let headers = match build_headers(config) {
        Ok(h) => h,
        Err(e) => {
            return ConnectionTestResult {
                ok: false,
                status: None,
                latency_ms: started.elapsed().as_millis() as u64,
                model_count: None,
                error_code: Some(e.error_code().to_owned()),
                error: Some(e.to_string()),
            };
        }
    };
    let secrets = config.secrets_to_redact();
    let url = format!("{base_url}/models");
    let total_timeout = Duration::from_secs(config.connect_timeout_secs.max(15));

    let req = client.get(&url).headers(headers).timeout(total_timeout);
    let response = match send_with_cancel(req, cancel, &secrets).await {
        Ok(resp) => resp,
        Err(e) => {
            return ConnectionTestResult {
                ok: false,
                status: None,
                latency_ms: started.elapsed().as_millis() as u64,
                model_count: None,
                error_code: Some(e.error_code().to_owned()),
                error: Some(e.to_string()),
            };
        }
    };

    let status_code = response.status().as_u16();
    let is_ok = response.status().is_success();
    let body = match read_text_with_cancel(response, cancel, &secrets).await {
        Ok(b) => b,
        Err(e) => {
            return ConnectionTestResult {
                ok: false,
                status: Some(status_code),
                latency_ms: started.elapsed().as_millis() as u64,
                model_count: None,
                error_code: Some(e.error_code().to_owned()),
                error: Some(e.to_string()),
            };
        }
    };
    let latency_ms = started.elapsed().as_millis() as u64;

    if is_ok {
        let model_count = serde_json::from_str::<Value>(&body).ok().and_then(|v| {
            v.get("data")
                .and_then(Value::as_array)
                .or_else(|| v.as_array())
                .map(Vec::len)
        });
        ConnectionTestResult {
            ok: true,
            status: Some(status_code),
            latency_ms,
            model_count,
            error_code: None,
            error: None,
        }
    } else {
        let formatted = format_error_body(status_code, &body, &secrets);
        let code = ClientError::Http {
            status: status_code,
            message: String::new(),
        }
        .error_code()
        .to_owned();
        ConnectionTestResult {
            ok: false,
            status: Some(status_code),
            latency_ms,
            model_count: None,
            error_code: Some(code),
            error: Some(formatted),
        }
    }
}

fn map_reqwest_error(e: reqwest::Error, secrets: &[String]) -> ClientError {
    let msg = redact_secrets(&e.to_string(), secrets);
    if e.is_timeout() {
        ClientError::Timeout(msg)
    } else {
        ClientError::Network(msg)
    }
}

/// Sends a `reqwest::RequestBuilder` while honoring an optional `CancelToken`.
pub(crate) async fn send_with_cancel(
    req: reqwest::RequestBuilder,
    cancel: Option<&CancelToken>,
    secrets: &[String],
) -> Result<reqwest::Response, ClientError> {
    if let Some(tok) = cancel {
        if tok.is_cancelled() {
            return Err(ClientError::Cancelled);
        }
        tokio::select! {
            biased;
            _ = tok.notified() => Err(ClientError::Cancelled),
            res = req.send() => res.map_err(|e| map_reqwest_error(e, secrets)),
        }
    } else {
        req.send().await.map_err(|e| map_reqwest_error(e, secrets))
    }
}

/// Ensures an HTTP response has a 2xx status; otherwise reads and formats the error body.
pub(crate) async fn ensure_success_response(
    response: reqwest::Response,
    cancel: Option<&CancelToken>,
    secrets: &[String],
) -> Result<reqwest::Response, ClientError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = read_text_with_cancel(response, cancel, secrets).await?;
    Err(ClientError::Http {
        status: status.as_u16(),
        message: format_error_body(status.as_u16(), &body, secrets),
    })
}

/// Reads a response body as text while honoring an optional `CancelToken`.
pub(crate) async fn read_text_with_cancel(
    response: reqwest::Response,
    cancel: Option<&CancelToken>,
    secrets: &[String],
) -> Result<String, ClientError> {
    if let Some(tok) = cancel {
        if tok.is_cancelled() {
            return Err(ClientError::Cancelled);
        }
        tokio::select! {
            biased;
            _ = tok.notified() => Err(ClientError::Cancelled),
            res = response.text() => res.map_err(|e| map_reqwest_error(e, secrets)),
        }
    } else {
        response
            .text()
            .await
            .map_err(|e| map_reqwest_error(e, secrets))
    }
}

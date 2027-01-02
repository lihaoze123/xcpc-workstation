use std::collections::BTreeMap;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::error::{PluginError, Result};

const DEFAULT_HTTP_TIMEOUT_MS: u64 = 15_000;
const MAX_HTTP_TIMEOUT_MS: u64 = 60_000;
const MAX_BINARY_BODY_BYTES: u64 = 5 * 1024 * 1024;
/// Maximum decoded byte size allowed for `body_base64` and `multipart` HTTP uploads (20 MiB).
pub const MAX_HTTP_UPLOAD_BYTES: usize = crate::archive::MAX_ARCHIVE_INPUT_BYTES;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultipartPart {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(
        default,
        alias = "contentType",
        skip_serializing_if = "Option::is_none"
    )]
    pub content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(
        default,
        alias = "contentBase64",
        alias = "bodyBase64",
        alias = "base64",
        skip_serializing_if = "Option::is_none"
    )]
    pub content_base64: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HttpResponseType {
    #[default]
    Text,
    Base64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpRequest {
    pub url: String,
    #[serde(default = "default_method")]
    pub method: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default, alias = "bodyBase64", skip_serializing_if = "Option::is_none")]
    pub body_base64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multipart: Option<Vec<MultipartPart>>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub response_type: HttpResponseType,
}

fn default_method() -> String {
    "GET".to_string()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_base64: Option<String>,
}

pub trait HttpClient: Send + Sync {
    fn send(&self, req: &HttpRequest) -> Result<HttpResponse>;

    /// Downloads raw response bytes from a URL (used for `.zip` plugin packages).
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>> {
        let resp = self.send(&HttpRequest {
            url: url.to_string(),
            method: "GET".to_string(),
            headers: BTreeMap::new(),
            body: None,
            body_base64: None,
            multipart: None,
            timeout_ms: Some(DEFAULT_HTTP_TIMEOUT_MS),
            response_type: HttpResponseType::Text,
        })?;
        if !(200..300).contains(&resp.status) {
            return Err(PluginError::Http(format!(
                "HTTP {} downloading {url}",
                resp.status
            )));
        }
        Ok(resp.body.into_bytes())
    }
}

/// Real synchronous HTTP client backed by `ureq`.
#[derive(Debug, Default)]
pub struct UreqHttpClient;

impl UreqHttpClient {
    pub fn new() -> Self {
        Self
    }
}

impl HttpClient for UreqHttpClient {
    fn send(&self, req: &HttpRequest) -> Result<HttpResponse> {
        let timeout_ms = req
            .timeout_ms
            .unwrap_or(DEFAULT_HTTP_TIMEOUT_MS)
            .clamp(500, MAX_HTTP_TIMEOUT_MS);
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_millis(timeout_ms)))
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent(concat!("XCPC-Workstation/", env!("CARGO_PKG_VERSION")))
            .build();
        let agent = ureq::Agent::new_with_config(config);

        let encoded_body = encode_http_request_body(req)?;

        let method = ureq::http::Method::from_bytes(req.method.to_ascii_uppercase().as_bytes())
            .map_err(|e| PluginError::Http(e.to_string()))?;
        let mut builder = ureq::http::Request::builder().method(method).uri(&req.url);
        let has_content_type = req
            .headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("content-type"));
        for (k, v) in &req.headers {
            builder = builder.header(k.as_str(), v.as_str());
        }

        let response = if let Some((body_bytes, auto_content_type)) = encoded_body {
            if let Some(ct) = auto_content_type
                && !has_content_type
            {
                builder = builder.header("Content-Type", ct.as_str());
            }
            let request = builder
                .body(body_bytes)
                .map_err(|e| PluginError::Http(e.to_string()))?;
            agent.run(request)
        } else {
            let request = builder
                .body(())
                .map_err(|e| PluginError::Http(e.to_string()))?;
            agent.run(request)
        };

        let resp = response.map_err(|t| PluginError::Http(t.to_string()))?;

        let status = resp.status().as_u16();
        let mut headers = BTreeMap::new();
        for (name, val) in resp.headers() {
            if let Ok(val) = val.to_str() {
                headers
                    .entry(name.as_str().to_ascii_lowercase())
                    .or_insert_with(|| val.to_string());
            }
        }
        let (body, body_base64) = match req.response_type {
            HttpResponseType::Text => {
                let text = resp
                    .into_body()
                    .read_to_string()
                    .map_err(|e| PluginError::Http(format!("failed to read response body: {e}")))?;
                (text, None)
            }
            HttpResponseType::Base64 => {
                let mut buf = Vec::new();
                resp.into_body()
                    .into_reader()
                    .take(MAX_BINARY_BODY_BYTES + 1)
                    .read_to_end(&mut buf)
                    .map_err(|e| {
                        PluginError::Http(format!("failed to read binary response body: {e}"))
                    })?;
                if buf.len() as u64 > MAX_BINARY_BODY_BYTES {
                    return Err(PluginError::Http(format!(
                        "binary response exceeds {} bytes limit",
                        MAX_BINARY_BODY_BYTES
                    )));
                }
                let b64 = base64::engine::general_purpose::STANDARD.encode(&buf);
                (String::new(), Some(b64))
            }
        };

        Ok(HttpResponse {
            status,
            headers,
            body,
            body_base64,
        })
    }

    fn get_bytes(&self, url: &str) -> Result<Vec<u8>> {
        const MAX_REDIRECTS: usize = 5;
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_millis(DEFAULT_HTTP_TIMEOUT_MS)))
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent(concat!("XCPC-Workstation/", env!("CARGO_PKG_VERSION")))
            .build();
        let agent = ureq::Agent::new_with_config(config);

        let mut current_url = url.to_string();
        for hop in 0..=MAX_REDIRECTS {
            validate_repo_url(&current_url)?;
            let resp = agent
                .get(&current_url)
                .call()
                .map_err(|t| PluginError::Http(t.to_string()))?;

            let status = resp.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let Some(loc) = resp
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .filter(|s| !s.trim().is_empty())
                else {
                    return Err(PluginError::Http(format!(
                        "HTTP {status} redirect without Location downloading {current_url}"
                    )));
                };
                if hop == MAX_REDIRECTS {
                    return Err(PluginError::Http(format!(
                        "too many redirects downloading {url}"
                    )));
                }
                let base = url::Url::parse(&current_url).map_err(|e| {
                    PluginError::Http(format!("invalid download url '{current_url}': {e}"))
                })?;
                let next = base.join(loc.trim()).map_err(|e| {
                    PluginError::Http(format!("invalid redirect location '{loc}': {e}"))
                })?;
                current_url = next.to_string();
                continue;
            }

            if !(200..300).contains(&status) {
                return Err(PluginError::Http(format!(
                    "HTTP {status} downloading {current_url}"
                )));
            }

            let mut buf = Vec::new();
            resp.into_body()
                .into_reader()
                .take(64 * 1024 * 1024)
                .read_to_end(&mut buf)
                .map_err(|e| PluginError::Http(format!("failed to read binary body: {e}")))?;
            return Ok(buf);
        }

        Err(PluginError::Http(format!(
            "too many redirects downloading {url}"
        )))
    }
}

type MockHandler = Arc<dyn Fn(&HttpRequest) -> Result<HttpResponse> + Send + Sync>;
type MockBytesHandler = Arc<dyn Fn(&str) -> Result<Vec<u8>> + Send + Sync>;

/// Injectable mock HTTP client for deterministic tests.
#[derive(Clone)]
pub struct MockHttpClient {
    handler: MockHandler,
    bytes_handler: Option<MockBytesHandler>,
    recorded: Arc<Mutex<Vec<HttpRequest>>>,
}

impl MockHttpClient {
    pub fn new<F>(handler: F) -> Self
    where
        F: Fn(&HttpRequest) -> Result<HttpResponse> + Send + Sync + 'static,
    {
        Self {
            handler: Arc::new(handler),
            bytes_handler: None,
            recorded: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn with_bytes_handler<F>(mut self, handler: F) -> Self
    where
        F: Fn(&str) -> Result<Vec<u8>> + Send + Sync + 'static,
    {
        self.bytes_handler = Some(Arc::new(handler));
        self
    }

    pub fn recorded_requests(&self) -> Vec<HttpRequest> {
        self.recorded.lock().unwrap().clone()
    }
}

impl HttpClient for MockHttpClient {
    fn send(&self, req: &HttpRequest) -> Result<HttpResponse> {
        self.recorded.lock().unwrap().push(req.clone());
        (self.handler)(req)
    }

    fn get_bytes(&self, url: &str) -> Result<Vec<u8>> {
        if let Some(ref bh) = self.bytes_handler {
            return bh(url);
        }
        let resp = self.send(&HttpRequest {
            url: url.to_string(),
            method: "GET".to_string(),
            headers: BTreeMap::new(),
            body: None,
            body_base64: None,
            multipart: None,
            timeout_ms: Some(DEFAULT_HTTP_TIMEOUT_MS),
            response_type: HttpResponseType::Text,
        })?;
        if !(200..300).contains(&resp.status) {
            return Err(PluginError::Http(format!(
                "HTTP {} downloading {url}",
                resp.status
            )));
        }
        Ok(resp.body.into_bytes())
    }
}

/// Optional desktop host bridge that proxies same-origin plugin HTTP fetches through an
/// authenticated WebView session (preserving `HttpOnly` and anti-bot cookies transparently).
pub trait WebSessionProxy: Send + Sync {
    /// Returns `true` when `plugin_id` has an active WebView login session on this host.
    fn is_logged_in(&self, plugin_id: &str) -> bool;

    /// Executes `req` inside the WebView session for `plugin_id`.
    /// Returns `Ok(None)` when the proxy declines to handle the request and the runtime
    /// should fall back to its standard `HttpClient`.
    fn try_fetch(&self, plugin_id: &str, req: &HttpRequest) -> Result<Option<HttpResponse>>;
}

fn web_session_proxy_slot() -> &'static RwLock<Option<Arc<dyn WebSessionProxy>>> {
    static SLOT: OnceLock<RwLock<Option<Arc<dyn WebSessionProxy>>>> = OnceLock::new();
    SLOT.get_or_init(|| RwLock::new(None))
}

/// Installs or clears the process-wide desktop `WebSessionProxy`.
pub fn set_web_session_proxy(proxy: Option<Arc<dyn WebSessionProxy>>) {
    if let Ok(mut guard) = web_session_proxy_slot().write() {
        *guard = proxy;
    }
}

/// Returns `true` when a desktop `WebSessionProxy` is active and reports `plugin_id` as logged in.
pub fn web_session_is_logged_in(plugin_id: &str) -> bool {
    let proxy = web_session_proxy_slot().read().ok().and_then(|g| g.clone());
    proxy.is_some_and(|p| p.is_logged_in(plugin_id))
}

/// Attempts to execute `req` through the active desktop `WebSessionProxy`.
pub fn try_web_session_fetch(plugin_id: &str, req: &HttpRequest) -> Result<Option<HttpResponse>> {
    let proxy = web_session_proxy_slot().read().ok().and_then(|g| g.clone());
    match proxy {
        Some(p) if p.is_logged_in(plugin_id) => p.try_fetch(plugin_id, req),
        _ => Ok(None),
    }
}

/// Validates that a plugin repository or download URL uses HTTPS,
/// allowing plaintext HTTP only for loopback hosts (`localhost`, `127.0.0.1`, `[::1]`).
pub fn validate_repo_url(raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PluginError::InvalidPackage(
            "repo URL cannot be empty".into(),
        ));
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|e| PluginError::InvalidPackage(format!("invalid repo URL '{trimmed}': {e}")))?;
    match parsed.scheme() {
        "https" => Ok(()),
        "http" => {
            let is_loopback = match parsed.host() {
                Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
                Some(url::Host::Ipv4(ip)) => ip == std::net::Ipv4Addr::LOCALHOST,
                Some(url::Host::Ipv6(ip)) => ip == std::net::Ipv6Addr::LOCALHOST,
                None => false,
            };
            if is_loopback {
                Ok(())
            } else {
                Err(PluginError::HttpNotAllowed(trimmed.to_string()))
            }
        }
        other => Err(PluginError::InvalidPackage(format!(
            "unsupported repo URL scheme '{other}' (expected https://)"
        ))),
    }
}

fn decode_bounded_upload_base64(raw: &str, max_bytes: usize, label: &str) -> Result<Vec<u8>> {
    // Reject overly large base64 strings before allocating the decoded buffer.
    let max_b64 = (max_bytes / 3 + 2) * 4 + 1024;
    if raw.len() > max_b64 {
        return Err(PluginError::InvalidArgument(format!(
            "{label} exceeds maximum upload size of {MAX_HTTP_UPLOAD_BYTES} bytes"
        )));
    }
    let cleaned: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(cleaned)
        .map_err(|e| PluginError::InvalidArgument(format!("invalid base64 in {label}: {e}")))?;
    if bytes.len() > max_bytes {
        return Err(PluginError::InvalidArgument(format!(
            "{label} exceeds maximum upload size of {MAX_HTTP_UPLOAD_BYTES} bytes"
        )));
    }
    Ok(bytes)
}

fn validate_multipart_header_value(value: &str, field: &str) -> Result<()> {
    if value.contains('\r') || value.contains('\n') || value.contains('\0') {
        return Err(PluginError::InvalidArgument(format!(
            "multipart {field} must not contain CR, LF, or NUL characters"
        )));
    }
    Ok(())
}

fn escape_multipart_quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn generate_multipart_boundary(part_payloads: &[Vec<u8>]) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut boundary = format!("----xcpc-boundary-{nanos:x}-{seq:x}");
    while part_payloads
        .iter()
        .any(|p| p.windows(boundary.len()).any(|w| w == boundary.as_bytes()))
    {
        boundary.push('x');
    }
    boundary
}

/// Validates mutually exclusive HTTP request payload fields (`body`, `body_base64`, `multipart`)
/// and encodes the payload bytes (plus an automatic `Content-Type` header for `multipart`).
pub(crate) fn encode_http_request_body(
    req: &HttpRequest,
) -> Result<Option<(Vec<u8>, Option<String>)>> {
    let payload_count = usize::from(req.body.is_some())
        + usize::from(req.body_base64.is_some())
        + usize::from(req.multipart.is_some());
    if payload_count > 1 {
        return Err(PluginError::InvalidArgument(
            "HTTP request may specify at most one of 'body', 'bodyBase64', or 'multipart'".into(),
        ));
    }
    if let Some(ref body) = req.body {
        return Ok(Some((body.as_bytes().to_vec(), None)));
    }
    if let Some(ref b64) = req.body_base64 {
        let bytes = decode_bounded_upload_base64(b64, MAX_HTTP_UPLOAD_BYTES, "bodyBase64")?;
        return Ok(Some((bytes, None)));
    }
    if let Some(ref parts) = req.multipart {
        let mut decoded_parts: Vec<(&MultipartPart, Vec<u8>)> = Vec::with_capacity(parts.len());
        let mut total_bytes = 0usize;
        for (idx, part) in parts.iter().enumerate() {
            if part.name.is_empty() {
                return Err(PluginError::InvalidArgument(format!(
                    "multipart part {idx} has an empty name"
                )));
            }
            validate_multipart_header_value(&part.name, "name")?;
            if let Some(ref filename) = part.filename {
                validate_multipart_header_value(filename, "filename")?;
            }
            if let Some(ref ct) = part.content_type {
                validate_multipart_header_value(ct, "content_type")?;
            }
            if part.text.is_some() && part.content_base64.is_some() {
                return Err(PluginError::InvalidArgument(format!(
                    "multipart part '{}' cannot specify both 'text' and 'content_base64'",
                    part.name
                )));
            }
            let remaining = MAX_HTTP_UPLOAD_BYTES.saturating_sub(total_bytes);
            let bytes = if let Some(ref b64) = part.content_base64 {
                decode_bounded_upload_base64(
                    b64,
                    remaining,
                    &format!("multipart part '{}'", part.name),
                )?
            } else if let Some(ref text) = part.text {
                if text.len() > remaining {
                    return Err(PluginError::InvalidArgument(format!(
                        "multipart payload exceeds maximum upload size of {MAX_HTTP_UPLOAD_BYTES} bytes"
                    )));
                }
                text.as_bytes().to_vec()
            } else {
                Vec::new()
            };
            total_bytes = total_bytes.saturating_add(bytes.len());
            if total_bytes > MAX_HTTP_UPLOAD_BYTES {
                return Err(PluginError::InvalidArgument(format!(
                    "multipart payload exceeds maximum upload size of {MAX_HTTP_UPLOAD_BYTES} bytes"
                )));
            }
            decoded_parts.push((part, bytes));
        }

        let payloads_only: Vec<Vec<u8>> = decoded_parts.iter().map(|(_, b)| b.clone()).collect();
        let boundary = generate_multipart_boundary(&payloads_only);
        let mut out = Vec::with_capacity(total_bytes + parts.len() * 128 + 64);
        for (part, bytes) in decoded_parts {
            out.extend_from_slice(b"--");
            out.extend_from_slice(boundary.as_bytes());
            out.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"");
            out.extend_from_slice(escape_multipart_quoted(&part.name).as_bytes());
            out.push(b'"');
            if let Some(ref filename) = part.filename {
                out.extend_from_slice(b"; filename=\"");
                out.extend_from_slice(escape_multipart_quoted(filename).as_bytes());
                out.push(b'"');
            }
            out.extend_from_slice(b"\r\n");
            if let Some(ref ct) = part.content_type {
                out.extend_from_slice(b"Content-Type: ");
                out.extend_from_slice(ct.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            out.extend_from_slice(b"\r\n");
            out.extend_from_slice(&bytes);
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(b"--");
        out.extend_from_slice(boundary.as_bytes());
        out.extend_from_slice(b"--\r\n");
        return Ok(Some((
            out,
            Some(format!("multipart/form-data; boundary={boundary}")),
        )));
    }
    Ok(None)
}

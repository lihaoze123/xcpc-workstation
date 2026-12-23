use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::error::{PluginError, Result};

const DEFAULT_HTTP_TIMEOUT_MS: u64 = 15_000;
const MAX_HTTP_TIMEOUT_MS: u64 = 60_000;
const MAX_BINARY_BODY_BYTES: u64 = 5 * 1024 * 1024;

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

        let method = ureq::http::Method::from_bytes(req.method.to_ascii_uppercase().as_bytes())
            .map_err(|e| PluginError::Http(e.to_string()))?;
        let mut builder = ureq::http::Request::builder().method(method).uri(&req.url);
        for (k, v) in &req.headers {
            builder = builder.header(k.as_str(), v.as_str());
        }

        let response = if let Some(ref body) = req.body {
            let request = builder
                .body(body.as_str())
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
            crate::manager::validate_repo_url(&current_url)?;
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

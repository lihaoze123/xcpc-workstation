//! Desktop WebView session proxy bridge for `xcpc-plugin::WebSessionProxy`.
//!
//! When enabled by the desktop shell, same-origin plugin HTTP fetches without an explicit
//! manual `Cookie` header are queued for execution inside the desktop's hidden WebView
//! (inheriting `HttpOnly`, session, and anti-bot cookies transparently).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::Duration;

use xcpc_plugin::{
    HttpRequest, HttpResponse, HttpResponseType, PluginError, PluginManager, WebSessionProxy,
};

/// Pending WebView fetch request handed off to the desktop UI thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WebFetchRequestJs {
    pub id: String,
    pub plugin_id: String,
    pub url: String,
    pub method: String,
    pub headers_json: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub body: Option<String>,
    pub timeout_ms: u32,
    pub response_type: String,
}

type FetchResult = std::result::Result<HttpResponse, String>;

/// Process-wide desktop bridge backing `xcpc_plugin::WebSessionProxy`.
pub struct DesktopWebSessionBridge {
    logged_in: RwLock<HashSet<String>>,
    next_id: AtomicU64,
    queue: Mutex<VecDeque<WebFetchRequestJs>>,
    queue_cv: Condvar,
    waiters: Mutex<HashMap<String, SyncSender<FetchResult>>>,
}

impl DesktopWebSessionBridge {
    fn new() -> Self {
        Self {
            logged_in: RwLock::new(HashSet::new()),
            next_id: AtomicU64::new(1),
            queue: Mutex::new(VecDeque::new()),
            queue_cv: Condvar::new(),
            waiters: Mutex::new(HashMap::new()),
        }
    }

    pub fn global() -> &'static Arc<Self> {
        static INSTANCE: OnceLock<Arc<DesktopWebSessionBridge>> = OnceLock::new();
        INSTANCE.get_or_init(|| Arc::new(DesktopWebSessionBridge::new()))
    }

    /// Installs the global bridge into `xcpc-plugin` and synchronizes initial `web_logged_in`
    /// flags from `PluginManager`.
    pub fn install_and_sync(pm: &PluginManager) {
        let bridge = Self::global();
        if let Ok(plugins) = pm.list_plugins()
            && let Ok(mut guard) = bridge.logged_in.write()
        {
            guard.clear();
            for p in plugins {
                if p.web_logged_in {
                    guard.insert(p.manifest.id);
                }
            }
        }
        xcpc_plugin::set_web_session_proxy(Some(Arc::clone(bridge) as Arc<dyn WebSessionProxy>));
    }

    pub fn set_logged_in(&self, plugin_id: &str, logged_in: bool) {
        if let Ok(mut guard) = self.logged_in.write() {
            if logged_in {
                guard.insert(plugin_id.to_owned());
            } else {
                guard.remove(plugin_id);
            }
        }
    }

    /// Blocks up to `timeout_ms` waiting for the next queued WebView fetch request.
    pub fn wait_next_request(&self, timeout_ms: u64) -> Option<WebFetchRequestJs> {
        let mut q = self.queue.lock().ok()?;
        if let Some(req) = q.pop_front() {
            return Some(req);
        }
        let (mut q, _) = self
            .queue_cv
            .wait_timeout(q, Duration::from_millis(timeout_ms))
            .ok()?;
        q.pop_front()
    }

    /// Completes a pending WebView fetch request from the desktop UI.
    #[allow(clippy::too_many_arguments)]
    pub fn resolve_request(
        &self,
        id: &str,
        ok: bool,
        status: u16,
        headers_json: &str,
        body: String,
        body_base64: Option<String>,
        error: Option<String>,
    ) {
        let sender = self.waiters.lock().ok().and_then(|mut m| m.remove(id));
        let Some(tx) = sender else {
            return;
        };
        let res = if ok {
            let headers: BTreeMap<String, String> =
                serde_json::from_str(headers_json).unwrap_or_default();
            Ok(HttpResponse {
                status,
                headers,
                body,
                body_base64,
            })
        } else {
            Err(error.unwrap_or_else(|| "WebView fetch failed".to_owned()))
        };
        let _ = tx.send(res);
    }
}

impl WebSessionProxy for DesktopWebSessionBridge {
    fn is_logged_in(&self, plugin_id: &str) -> bool {
        self.logged_in
            .read()
            .ok()
            .is_some_and(|g| g.contains(plugin_id))
    }

    fn try_fetch(
        &self,
        plugin_id: &str,
        req: &HttpRequest,
    ) -> xcpc_plugin::Result<Option<HttpResponse>> {
        if !self.is_logged_in(plugin_id) {
            return Ok(None);
        }
        // WebView fetch proxy only supports UTF-8 text request bodies; binary (`body_base64`)
        // and `multipart/form-data` uploads fall back to the host HTTP client.
        if req.body_base64.is_some() || req.multipart.is_some() {
            return Ok(None);
        }
        let seq = self.next_id.fetch_add(1, Ordering::Relaxed);
        let id = format!("wf-{seq}");
        let timeout_ms = req.timeout_ms.unwrap_or(15_000).clamp(1_000, 60_000);
        let headers_json = serde_json::to_string(&req.headers).unwrap_or_else(|_| "{}".to_owned());
        let response_type = match req.response_type {
            HttpResponseType::Text => "text".to_owned(),
            HttpResponseType::Base64 => "base64".to_owned(),
        };
        let (tx, rx) = mpsc::sync_channel(1);
        {
            let mut waiters = self
                .waiters
                .lock()
                .map_err(|_| PluginError::Http("web session waiter lock poisoned".into()))?;
            waiters.insert(id.clone(), tx);
        }
        {
            let mut q = self
                .queue
                .lock()
                .map_err(|_| PluginError::Http("web session queue lock poisoned".into()))?;
            q.push_back(WebFetchRequestJs {
                id: id.clone(),
                plugin_id: plugin_id.to_owned(),
                url: req.url.clone(),
                method: req.method.clone(),
                headers_json,
                body: req.body.clone(),
                timeout_ms: timeout_ms as u32,
                response_type,
            });
            self.queue_cv.notify_one();
        }
        match rx.recv_timeout(Duration::from_millis(timeout_ms + 8_000)) {
            Ok(Ok(resp)) => Ok(Some(resp)),
            Ok(Err(msg)) => Err(PluginError::Http(msg)),
            Err(_) => {
                if let Ok(mut waiters) = self.waiters.lock() {
                    waiters.remove(&id);
                }
                Err(PluginError::Http(format!(
                    "WebView fetch timed out after {timeout_ms}ms for {}",
                    req.url
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_web_session_bridge_declines_binary_and_multipart_requests() {
        let bridge = DesktopWebSessionBridge::new();
        bridge.set_logged_in("demo-plugin", true);

        let bin_req = HttpRequest {
            url: "https://example.com/upload".into(),
            method: "POST".into(),
            headers: BTreeMap::new(),
            body: None,
            body_base64: Some("AQID".into()),
            multipart: None,
            timeout_ms: Some(1_000),
            response_type: HttpResponseType::Text,
        };
        assert!(
            bridge.try_fetch("demo-plugin", &bin_req).unwrap().is_none(),
            "binary body_base64 request must fall back to host HTTP client"
        );

        let mp_req = HttpRequest {
            url: "https://example.com/upload".into(),
            method: "POST".into(),
            headers: BTreeMap::new(),
            body: None,
            body_base64: None,
            multipart: Some(vec![xcpc_plugin::MultipartPart {
                name: "file".into(),
                filename: Some("a.bin".into()),
                content_type: None,
                text: None,
                content_base64: Some("AQID".into()),
            }]),
            timeout_ms: Some(1_000),
            response_type: HttpResponseType::Text,
        };
        assert!(
            bridge.try_fetch("demo-plugin", &mp_req).unwrap().is_none(),
            "multipart request must fall back to host HTTP client"
        );
    }
}

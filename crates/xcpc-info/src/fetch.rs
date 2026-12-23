use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

use url::Url;

use crate::error::{InfoError, Result};
use crate::security::{MAX_REDIRECT_HOPS, sha256_hex, validate_source_url};

pub const CONNECT_TIMEOUT_SECS: u64 = 10;
pub const READ_TIMEOUT_SECS: u64 = 30;
pub const MAX_IDLE_CONNECTIONS_PER_HOST: usize = 8;

static SHARED_AGENT: OnceLock<ureq::Agent> = OnceLock::new();

fn build_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(CONNECT_TIMEOUT_SECS)))
        .timeout_per_read(Some(Duration::from_secs(READ_TIMEOUT_SECS)))
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent(concat!("XCPC-Workstation/", env!("CARGO_PKG_VERSION")))
        .max_idle_connections_per_host(MAX_IDLE_CONNECTIONS_PER_HOST)
        .build();
    ureq::Agent::new_with_config(config)
}

fn shared_agent() -> &'static ureq::Agent {
    SHARED_AGENT.get_or_init(build_agent)
}

/// Options for conditional HTTP GET with size cap.
#[derive(Debug, Clone)]
pub struct FetchOptions {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub max_bytes: usize,
}

/// Outcome of an HTTP GET request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchOutcome {
    NotModified {
        etag: Option<String>,
        last_modified: Option<String>,
    },
    Ok {
        body: Vec<u8>,
        body_hash: String,
        content_type: Option<String>,
        etag: Option<String>,
        last_modified: Option<String>,
        final_url: String,
    },
}

/// Abstraction over HTTP fetching for testability.
pub trait Fetcher: Send + Sync {
    fn fetch(&self, url: &str, opts: &FetchOptions) -> Result<FetchOutcome>;
}

/// Production HTTP fetcher using a pooled `ureq::Agent` with strict §7 security guardrails:
/// - HTTPS-only (loopback `127.0.0.1`, `localhost`, `::1` exempt)
/// - Manual hop-by-hop redirect validation (max 5 hops)
/// - 10s connect / 30s read timeout
/// - Hard body size cap (4 MiB feed / 2 MiB nav & declarative / 16 MiB board)
/// - Conditional GET (`If-None-Match` / `If-Modified-Since`), never sends `Referer`.
#[derive(Debug, Clone)]
pub struct HttpFetcher {
    agent: ureq::Agent,
}

impl Default for HttpFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpFetcher {
    /// Returns an `HttpFetcher` backed by the shared process-wide pooled `ureq::Agent`.
    pub fn new() -> Self {
        Self {
            agent: shared_agent().clone(),
        }
    }

    /// Returns an `HttpFetcher` backed by the shared process-wide pooled `ureq::Agent`.
    pub fn shared() -> Self {
        Self::new()
    }

    /// Constructs an `HttpFetcher` with an isolated connection pool for deterministic tests.
    #[cfg(test)]
    pub(crate) fn with_fresh_pool() -> Self {
        Self {
            agent: build_agent(),
        }
    }
}

impl Fetcher for HttpFetcher {
    fn fetch(&self, url: &str, opts: &FetchOptions) -> Result<FetchOutcome> {
        let mut current = validate_source_url(url)?;

        for hop in 0..=MAX_REDIRECT_HOPS {
            let mut req = self.agent.get(current.as_str());
            if let Some(ref etag) = opts.etag {
                req = req.header("If-None-Match", etag);
            }
            if let Some(ref lm) = opts.last_modified {
                req = req.header("If-Modified-Since", lm);
            }
            // Explicitly never send Referer.

            let resp = req
                .call()
                .map_err(|t| InfoError::Http(format!("request failed for {current}: {t}")))?;

            let status = resp.status().as_u16();

            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if hop == MAX_REDIRECT_HOPS {
                    return Err(InfoError::Http(format!(
                        "too many redirects (max {MAX_REDIRECT_HOPS}) for {url}"
                    )));
                }
                let loc = resp
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| {
                        InfoError::Http(format!(
                            "HTTP {status} redirect without Location header from {current}"
                        ))
                    })?;
                let next_url = resolve_redirect_url(&current, loc)?;
                current = validate_source_url(next_url.as_str())?;
                continue;
            }

            let etag = resp
                .headers()
                .get("etag")
                .and_then(|v| v.to_str().ok())
                .map(ToOwned::to_owned);
            let last_modified = resp
                .headers()
                .get("last-modified")
                .and_then(|v| v.to_str().ok())
                .map(ToOwned::to_owned);

            if status == 304 {
                return Ok(FetchOutcome::NotModified {
                    etag: etag.or_else(|| opts.etag.clone()),
                    last_modified: last_modified.or_else(|| opts.last_modified.clone()),
                });
            }

            if !(200..300).contains(&status) {
                return Err(InfoError::Http(format!("HTTP {status} for {current}")));
            }

            let content_type = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .map(ToOwned::to_owned);
            let mut body = Vec::new();
            let cap = opts.max_bytes.saturating_add(1) as u64;
            resp.into_body()
                .into_reader()
                .take(cap)
                .read_to_end(&mut body)
                .map_err(|e| InfoError::Http(format!("failed reading body from {current}: {e}")))?;

            if body.len() > opts.max_bytes {
                return Err(InfoError::PayloadTooLarge {
                    limit: opts.max_bytes,
                    actual: body.len(),
                });
            }

            let body_hash = sha256_hex(&body);
            return Ok(FetchOutcome::Ok {
                body,
                body_hash,
                content_type,
                etag,
                last_modified,
                final_url: current.to_string(),
            });
        }

        Err(InfoError::Http(format!(
            "too many redirects (max {MAX_REDIRECT_HOPS}) for {url}"
        )))
    }
}

fn resolve_redirect_url(current: &Url, location: &str) -> Result<Url> {
    let trimmed = location.trim();
    if trimmed.is_empty() {
        return Err(InfoError::InvalidUrl(
            "empty redirect Location header".to_string(),
        ));
    }
    Url::parse(trimmed)
        .or_else(|_| current.join(trimmed))
        .map_err(|e| InfoError::InvalidUrl(format!("invalid redirect target '{trimmed}': {e}")))
}

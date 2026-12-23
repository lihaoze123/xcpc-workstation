//! Shared URL and secret redaction helpers used across `xcpc-domain`, `xcpc-app`, and `xcpc-agent`.

use serde_json::Value;

/// Replacement token used when redacting secrets.
pub const REDACTED_PLACEHOLDER: &str = "[REDACTED]";

/// Redacts all supplied secret strings as well as embedded URL/proxy credentials
/// (`scheme://user:pass@host` or `scheme://token@host`) from `input`.
pub fn redact_secrets(input: &str, secrets: &[&str]) -> String {
    let mut out = redact_url_credentials(input);

    // Sort longest-first so shorter substrings cannot leave fragments of longer secrets.
    let mut ordered: Vec<&str> = secrets.iter().copied().filter(|s| !s.is_empty()).collect();
    ordered.sort_by_key(|b| std::cmp::Reverse(b.len()));
    ordered.dedup();

    for secret in ordered {
        if out.contains(secret) {
            out = out.replace(secret, REDACTED_PLACEHOLDER);
        }
    }
    out
}

/// Scrubs `userinfo@` segments from URLs like `http://user:pass@127.0.0.1:7890`
/// or `socks5://token@proxy.local:1080`.
pub fn redact_url_credentials(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel_idx) = input[cursor..].find("://") {
        let scheme_end = cursor + rel_idx + 3; // byte index right after "://"
        result.push_str(&input[cursor..scheme_end]);

        let rest = &input[scheme_end..];
        // Find end of the authority section (before '/', '?', '#', whitespace, or delimiters).
        let authority_end = rest
            .find(|c: char| {
                c.is_whitespace()
                    || matches!(c, '/' | '?' | '#' | '"' | '\'' | '<' | '>' | ')' | ']')
            })
            .unwrap_or(rest.len());
        let authority = &rest[..authority_end];

        if let Some(at_pos) = authority.rfind('@') {
            if at_pos > 0 {
                result.push_str(REDACTED_PLACEHOLDER);
                result.push_str(&authority[at_pos..]);
            } else {
                result.push_str(authority);
            }
        } else {
            result.push_str(authority);
        }

        cursor = scheme_end + authority_end;
    }

    result.push_str(&input[cursor..]);
    result
}

/// Scrubs both embedded `userinfo@` credentials and sensitive query parameter values
/// (e.g. `token`, `api_key`, `secret`, `password`, `auth`) from a URL string while
/// preserving non-secret query parameters and URL structure.
pub fn redact_url(url: &str) -> String {
    let scrubbed = redact_url_credentials(url);
    let Some(q_idx) = scrubbed.find('?') else {
        return scrubbed;
    };
    let (before_query, query_and_frag) = scrubbed.split_at(q_idx);
    let query_rest = &query_and_frag[1..]; // skip '?'
    let (query, fragment) = match query_rest.find('#') {
        Some(f_idx) => (&query_rest[..f_idx], &query_rest[f_idx..]),
        None => (query_rest, ""),
    };

    if query.is_empty() {
        return scrubbed;
    }

    let mut out = String::with_capacity(scrubbed.len());
    out.push_str(before_query);
    out.push('?');

    for (idx, pair) in query.split('&').enumerate() {
        if idx > 0 {
            out.push('&');
        }
        if let Some((k, v)) = pair.split_once('=') {
            if !v.is_empty() && is_sensitive_key(k) {
                out.push_str(k);
                out.push('=');
                out.push_str(REDACTED_PLACEHOLDER);
            } else {
                out.push_str(pair);
            }
        } else {
            out.push_str(pair);
        }
    }

    out.push_str(fragment);
    out
}

/// Returns `true` if a URL query parameter or JSON key name looks like it carries a secret.
pub fn is_sensitive_key(key: &str) -> bool {
    let norm = key.trim().to_ascii_lowercase().replace('-', "_");
    if norm.is_empty() {
        return false;
    }
    matches!(
        norm.as_str(),
        "token"
            | "key"
            | "api_key"
            | "apikey"
            | "access_key"
            | "access_token"
            | "refresh_token"
            | "id_token"
            | "auth_token"
            | "bearer"
            | "bearer_token"
            | "secret"
            | "client_secret"
            | "api_secret"
            | "signing_secret"
            | "private_key"
            | "password"
            | "passwd"
            | "pwd"
            | "pass"
            | "auth"
            | "authorization"
            | "cookie"
            | "cookies"
            | "credential"
            | "credentials"
            | "session"
            | "session_id"
            | "session_key"
            | "session_token"
            | "signature"
            | "sig"
            | "jwt"
            | "pat"
            | "x_api_key"
            | "x_auth_token"
    ) || norm.ends_with("_token")
        || norm.ends_with("_secret")
        || norm.ends_with("_password")
        || norm.ends_with("_passwd")
        || norm.ends_with("_api_key")
        || norm.ends_with("_apikey")
        || norm.ends_with("_private_key")
        || norm.ends_with("_access_key")
        || norm.ends_with("_auth")
        || norm.ends_with("_cookie")
        || norm.ends_with("_credential")
        || norm.ends_with("_credentials")
        || norm.starts_with("secret_")
        || norm.starts_with("api_key_")
}

/// Recursively redacts sensitive keys and embedded URL credentials/query secrets inside a JSON value.
pub fn redact_json_secrets(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if is_sensitive_key(k) {
                    redact_sensitive_value(v);
                } else {
                    redact_json_secrets(v);
                }
            }
        }
        Value::Array(arr) => {
            for item in arr.iter_mut() {
                redact_json_secrets(item);
            }
        }
        Value::String(s) => {
            if s.contains("://") {
                *s = redact_url(s);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn redact_sensitive_value(value: &mut Value) {
    match value {
        Value::Null => {}
        Value::String(s) => {
            if !s.is_empty() {
                *s = REDACTED_PLACEHOLDER.to_owned();
            }
        }
        Value::Number(_) | Value::Bool(_) => {
            *value = Value::String(REDACTED_PLACEHOLDER.to_owned());
        }
        Value::Array(arr) => {
            for item in arr.iter_mut() {
                redact_sensitive_value(item);
            }
        }
        Value::Object(map) => {
            for (_, v) in map.iter_mut() {
                redact_sensitive_value(v);
            }
        }
    }
}

/// Parses a JSON string, redacts sensitive keys and embedded URL secrets, and re-serializes it.
/// If `raw` is not valid JSON, falls back to URL redaction on the raw string.
pub fn redact_json_str(raw: &str) -> String {
    match serde_json::from_str::<Value>(raw) {
        Ok(mut val) => {
            redact_json_secrets(&mut val);
            serde_json::to_string(&val).unwrap_or_else(|_| redact_url(raw))
        }
        Err(_) => redact_url(raw),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redact_secrets_scrubs_api_keys_and_proxy_credentials() {
        let msg = "POST via http://alice:s3cr3t@127.0.0.1:7890 failed with Bearer sk-live-1234567890 and proxy socks5://bob:hunter2@proxy.local:1080/test";
        let cleaned = redact_secrets(msg, &["sk-live-1234567890", "sk-live"]);
        assert!(!cleaned.contains("sk-live-1234567890"));
        assert!(!cleaned.contains("alice"));
        assert!(!cleaned.contains("s3cr3t"));
        assert!(!cleaned.contains("bob"));
        assert!(!cleaned.contains("hunter2"));
        assert!(cleaned.contains("http://[REDACTED]@127.0.0.1:7890"));
        assert!(cleaned.contains("socks5://[REDACTED]@proxy.local:1080/test"));
        assert!(cleaned.contains("Bearer [REDACTED]"));
    }

    #[test]
    fn redact_url_scrubs_userinfo_and_secret_query_params_but_preserves_safe_params() {
        let url = "https://user:pass123@feeds.example.com/rss?category=icpc&token=tok_abc&page=2&api_key=k_999&lang=zh#top";
        let cleaned = redact_url(url);
        assert_eq!(
            cleaned,
            "https://[REDACTED]@feeds.example.com/rss?category=icpc&token=[REDACTED]&page=2&api_key=[REDACTED]&lang=zh#top"
        );
    }

    #[test]
    fn redact_url_preserves_clean_urls() {
        let url = "https://codeforces.com/api/contest.list?gym=false";
        assert_eq!(redact_url(url), url);
    }

    #[test]
    fn redact_json_secrets_scrubs_sensitive_keys_and_nested_urls_while_preserving_settings() {
        let mut val = json!({
            "selector": ".post-item",
            "limit": 20,
            "headers": {
                "Authorization": "Bearer super-secret-jwt",
                "X-API-Key": "secret-key-1",
                "User-Agent": "xcpc-workstation/1.0"
            },
            "proxy": "http://alice:hunter2@127.0.0.1:7890",
            "endpoint": "https://example.com/feed?format=json&access_token=abc123&page=1",
            "cookie": "sid=xyz",
            "nested": {
                "webhook_secret": "whsec_999",
                "timeout_ms": 5000
            }
        });
        redact_json_secrets(&mut val);
        assert_eq!(val["selector"], ".post-item");
        assert_eq!(val["limit"], 20);
        assert_eq!(val["headers"]["Authorization"], REDACTED_PLACEHOLDER);
        assert_eq!(val["headers"]["X-API-Key"], REDACTED_PLACEHOLDER);
        assert_eq!(val["headers"]["User-Agent"], "xcpc-workstation/1.0");
        assert_eq!(val["proxy"], "http://[REDACTED]@127.0.0.1:7890");
        assert_eq!(
            val["endpoint"],
            "https://example.com/feed?format=json&access_token=[REDACTED]&page=1"
        );
        assert_eq!(val["cookie"], REDACTED_PLACEHOLDER);
        assert_eq!(val["nested"]["webhook_secret"], REDACTED_PLACEHOLDER);
        assert_eq!(val["nested"]["timeout_ms"], 5000);
    }
}

use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::date::parse_timestamp;
use crate::encoding::decode_bytes;
use crate::error::{InfoError, Result};
use crate::model::{ContentFormat, DEFAULT_TTL_SECONDS, FeedItemInput, LocalizedText};
use crate::security::{
    MAX_DECLARATIVE_RESPONSE_BYTES, check_payload_size, resolve_and_validate_external_url,
    validate_source_url,
};

pub const MAX_DECLARATIVE_ITEMS: usize = 100;

/// Extraction mode for Tier-2 declarative feed descriptors (§5.1 C).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeclarativeMode {
    Html,
    Json,
}

/// Declarative field extraction rules (no Turing-complete scripts or regex).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclarativeExtractSpec {
    pub item_selector: String,
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// Tier-2 declarative feed descriptor (TOML / JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclarativeFeedSpec {
    pub schema_version: u32,
    pub id: String,
    pub name: LocalizedText,
    pub url: String,
    pub mode: DeclarativeMode,
    #[serde(default = "default_ttl")]
    pub ttl_seconds: i64,
    pub extract: DeclarativeExtractSpec,
}

fn default_ttl() -> i64 {
    DEFAULT_TTL_SECONDS
}

/// Validate all static guardrails on a declarative feed descriptor.
pub fn validate_declarative_spec(spec: &DeclarativeFeedSpec) -> Result<()> {
    if spec.schema_version != 1 {
        return Err(InfoError::Validation(format!(
            "unsupported declarative feed schema_version: {} (expected 1)",
            spec.schema_version
        )));
    }
    if spec.id.trim().is_empty() {
        return Err(InfoError::Validation(
            "declarative feed id must not be empty".to_string(),
        ));
    }
    validate_source_url(&spec.url)?;

    if spec.extract.title.trim().is_empty() {
        return Err(InfoError::Validation(
            "declarative feed extract.title must not be empty".to_string(),
        ));
    }
    if spec.extract.url.trim().is_empty() {
        return Err(InfoError::Validation(
            "declarative feed extract.url must not be empty".to_string(),
        ));
    }

    if spec.mode == DeclarativeMode::Html {
        if spec.extract.item_selector.trim().is_empty() {
            return Err(InfoError::Validation(
                "HTML declarative feed extract.item_selector must not be empty".to_string(),
            ));
        }
        parse_css_selector(&spec.extract.item_selector)?;
        validate_html_field_expr(&spec.extract.title)?;
        validate_html_field_expr(&spec.extract.url)?;
        if let Some(ref pub_at) = spec.extract.published_at {
            validate_html_field_expr(pub_at)?;
        }
        if let Some(ref summary) = spec.extract.summary {
            validate_html_field_expr(summary)?;
        }
    }

    Ok(())
}

/// Extract up to 100 feed items from a fetched response body using a validated declarative spec.
pub fn extract_declarative_items(
    spec: &DeclarativeFeedSpec,
    response_bytes: &[u8],
    content_type: Option<&str>,
) -> Result<(Vec<FeedItemInput>, Vec<String>)> {
    check_payload_size(response_bytes.len(), MAX_DECLARATIVE_RESPONSE_BYTES)?;
    validate_declarative_spec(spec)?;

    let text = decode_bytes(response_bytes, content_type);
    let base_url = Url::parse(&spec.url).ok();

    match spec.mode {
        DeclarativeMode::Html => extract_html_items(spec, &text, base_url.as_ref()),
        DeclarativeMode::Json => extract_json_items(spec, &text, base_url.as_ref()),
    }
}

fn extract_html_items(
    spec: &DeclarativeFeedSpec,
    html: &str,
    base_url: Option<&Url>,
) -> Result<(Vec<FeedItemInput>, Vec<String>)> {
    let doc = Html::parse_document(html);
    let item_sel = parse_css_selector(&spec.extract.item_selector)?;

    let mut items = Vec::new();
    let mut warnings = Vec::new();

    for (idx, el) in doc
        .select(&item_sel)
        .take(MAX_DECLARATIVE_ITEMS)
        .enumerate()
    {
        let Some(title) = eval_html_field(el, &spec.extract.title)?
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            warnings.push(format!("declarative html item #{idx} skipped: empty title"));
            continue;
        };

        let raw_url = eval_html_field(el, &spec.extract.url)?.unwrap_or_default();
        let Some(url) = resolve_and_validate_external_url(&raw_url, base_url) else {
            warnings.push(format!(
                "declarative html item #{idx} skipped: invalid URL '{raw_url}'"
            ));
            continue;
        };

        let published_at = match spec.extract.published_at.as_deref() {
            Some(expr) => eval_html_field(el, expr)?
                .as_deref()
                .and_then(parse_timestamp),
            None => None,
        };

        let summary = match spec.extract.summary.as_deref() {
            Some(expr) => eval_html_field(el, expr)?
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            None => None,
        };

        items.push(FeedItemInput {
            id: None,
            title,
            url,
            author: None,
            published_at,
            summary: summary.clone(),
            content: summary,
            content_format: ContentFormat::Text,
            tags: Vec::new(),
        });
    }

    Ok((items, warnings))
}

fn extract_json_items(
    spec: &DeclarativeFeedSpec,
    text: &str,
    base_url: Option<&Url>,
) -> Result<(Vec<FeedItemInput>, Vec<String>)> {
    let root: Value = serde_json::from_str(text)?;
    let list_val = json_dot_lookup(&root, &spec.extract.item_selector).ok_or_else(|| {
        InfoError::Parse(format!(
            "JSON path '{}' not found in response",
            spec.extract.item_selector
        ))
    })?;

    let arr = list_val.as_array().ok_or_else(|| {
        InfoError::Parse(format!(
            "JSON path '{}' did not resolve to an array",
            spec.extract.item_selector
        ))
    })?;

    let mut items = Vec::new();
    let mut warnings = Vec::new();

    for (idx, entry) in arr.iter().take(MAX_DECLARATIVE_ITEMS).enumerate() {
        let Some(title) = json_dot_lookup(entry, &spec.extract.title)
            .and_then(json_value_to_string)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            warnings.push(format!("declarative json item #{idx} skipped: empty title"));
            continue;
        };

        let raw_url = json_dot_lookup(entry, &spec.extract.url)
            .and_then(json_value_to_string)
            .unwrap_or_default();
        let Some(url) = resolve_and_validate_external_url(&raw_url, base_url) else {
            warnings.push(format!(
                "declarative json item #{idx} skipped: invalid URL '{raw_url}'"
            ));
            continue;
        };

        let published_at = spec
            .extract
            .published_at
            .as_deref()
            .and_then(|path| json_dot_lookup(entry, path))
            .and_then(|v| {
                if let Some(n) = v.as_i64() {
                    Some(if n >= 1_000_000_000_000 { n / 1000 } else { n })
                } else {
                    json_value_to_string(v).as_deref().and_then(parse_timestamp)
                }
            });

        let summary = spec
            .extract
            .summary
            .as_deref()
            .and_then(|path| json_dot_lookup(entry, path))
            .and_then(json_value_to_string)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        items.push(FeedItemInput {
            id: None,
            title,
            url,
            author: None,
            published_at,
            summary: summary.clone(),
            content: summary,
            content_format: ContentFormat::Text,
            tags: Vec::new(),
        });
    }

    Ok((items, warnings))
}

fn split_html_field_expr(expr: &str) -> (&str, Option<&str>) {
    if let Some((sel, attr)) = expr.rsplit_once('@') {
        (sel.trim(), Some(attr.trim()))
    } else {
        (expr.trim(), None)
    }
}

fn validate_html_field_expr(expr: &str) -> Result<()> {
    let (sel, attr) = split_html_field_expr(expr);
    if let Some(a) = attr
        && a.is_empty()
    {
        return Err(InfoError::Validation(format!(
            "empty attribute name in selector '{expr}'"
        )));
    }
    if !sel.is_empty() {
        parse_css_selector(sel)?;
    }
    Ok(())
}

fn parse_css_selector(sel: &str) -> Result<Selector> {
    Selector::parse(sel)
        .map_err(|e| InfoError::Validation(format!("invalid CSS selector '{sel}': {e:?}")))
}

fn eval_html_field(item: ElementRef<'_>, expr: &str) -> Result<Option<String>> {
    let (sel_str, attr) = split_html_field_expr(expr);
    let target = if sel_str.is_empty() {
        Some(item)
    } else {
        let sel = parse_css_selector(sel_str)?;
        item.select(&sel).next()
    };

    let Some(el) = target else {
        return Ok(None);
    };

    if let Some(attr_name) = attr {
        Ok(el.value().attr(attr_name).map(|s| s.trim().to_string()))
    } else {
        let text: String = el.text().collect::<Vec<_>>().join(" ");
        let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
        Ok(Some(collapsed))
    }
}

fn json_dot_lookup<'a>(val: &'a Value, path: &str) -> Option<&'a Value> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "." {
        return Some(val);
    }
    let mut cur = val;
    for segment in trimmed.split('.') {
        if segment.is_empty() {
            continue;
        }
        if let Some(obj) = cur.as_object() {
            cur = obj.get(segment)?;
        } else if let Some(arr) = cur.as_array()
            && let Ok(idx) = segment.parse::<usize>()
        {
            cur = arr.get(idx)?;
        } else {
            return None;
        }
    }
    Some(cur)
}

fn json_value_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

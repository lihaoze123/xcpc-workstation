//! Argument parsing, patch decoding, error mapping, and response helpers for the shared
//! XCPC tool dispatcher.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use xcpc_convert::publish::{Kind, Target};
use xcpc_domain::{Difficulty, Language, Patch, TemplateOptionValue, TemplateOptionsPatch};

use super::ToolCallOutcome;

pub(crate) type ToolErr = Option<(String, String)>;

pub(crate) fn fail(code: &str, message: impl Into<String>) -> ToolErr {
    Some((code.to_owned(), message.into()))
}

pub(crate) fn mcp_data_dir() -> Result<PathBuf, ToolErr> {
    xcpc_sync::default_data_dir().ok_or_else(|| {
        fail(
            "invalid_data_dir",
            "could not determine XCPC data directory; set XCPC_DATA_DIR",
        )
    })
}

pub(crate) fn sync_err(e: xcpc_sync::SyncError) -> ToolErr {
    match e {
        xcpc_sync::SyncError::Storage(se) => fail(se.code(), se.to_string()),
        xcpc_sync::SyncError::Plugin(pe) => fail(pe.code(), pe.to_string()),
        xcpc_sync::SyncError::PlatformNotFound(m) => fail(
            "platform_not_found",
            format!("platform not found or disabled: {m}"),
        ),
        xcpc_sync::SyncError::InvalidDataDir(m) => {
            fail("invalid_data_dir", format!("invalid data directory: {m}"))
        }
        xcpc_sync::SyncError::InvalidInput(m) => fail("invalid_arguments", m),
        xcpc_sync::SyncError::Io(err) => fail("io", err.to_string()),
        xcpc_sync::SyncError::Json(err) => fail("json", err.to_string()),
        xcpc_sync::SyncError::Sqlite(err) => fail("sqlite", err.to_string()),
        xcpc_sync::SyncError::ProgressionValidation(err) => {
            fail("invalid_progression", err.to_string())
        }
        xcpc_sync::SyncError::ConfigFile(issue) => fail("invalid_config", issue.to_string()),
    }
}

pub(crate) fn training_err(e: xcpc_app::training::TrainingError) -> ToolErr {
    match e {
        xcpc_app::training::TrainingError::Storage(se) => fail(se.code(), se.to_string()),
        xcpc_app::training::TrainingError::Sync(se) => sync_err(se),
        xcpc_app::training::TrainingError::Invalid(m) => fail("invalid_arguments", m),
        xcpc_app::training::TrainingError::NotFound(m) => fail("not_found", m),
    }
}

pub(crate) fn is_supported_source_path(raw: &str) -> bool {
    if raw.ends_with('/') || raw.ends_with('\\') {
        return false;
    }
    Path::new(raw)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("cpp")
                || ext.eq_ignore_ascii_case("cc")
                || ext.eq_ignore_ascii_case("cxx")
                || ext.eq_ignore_ascii_case("c")
        })
}

pub(crate) fn parse_option_value(v: &Value) -> Result<TemplateOptionValue, String> {
    match v {
        Value::Bool(b) => Ok(TemplateOptionValue::Bool(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(TemplateOptionValue::Int(i))
            } else if let Some(f) = n.as_f64() {
                Ok(TemplateOptionValue::Float(f))
            } else {
                Err("invalid numeric template option value".into())
            }
        }
        Value::String(s) => Ok(TemplateOptionValue::String(s.clone())),
        Value::Array(arr) => {
            let mut lines = Vec::with_capacity(arr.len());
            for item in arr {
                let s = item.as_str().ok_or_else(|| {
                    "array template option values must contain strings".to_owned()
                })?;
                lines.push(s.to_owned());
            }
            Ok(TemplateOptionValue::Lines(lines))
        }
        _ => Err(
            "template option value must be a boolean, number, string, array of strings, or null"
                .into(),
        ),
    }
}

pub(crate) fn parse_namespaced_options_patch(
    outer: &Map<String, Value>,
) -> Result<BTreeMap<String, TemplateOptionsPatch>, String> {
    let mut out = BTreeMap::new();
    for (tpl, val) in outer {
        let Some(inner) = val.as_object() else {
            return Err(format!("`options[{tpl:?}]` must be an object"));
        };
        let mut fields = TemplateOptionsPatch::new();
        for (key, fv) in inner {
            if fv.is_null() {
                fields.insert(key.clone(), Patch::Clear);
            } else {
                fields.insert(key.clone(), Patch::Set(parse_option_value(fv)?));
            }
        }
        out.insert(tpl.clone(), fields);
    }
    Ok(out)
}

/// A result carrying `value` as structured content.
pub(crate) fn structured(value: Value) -> ToolCallOutcome {
    let is_error = value.get("ok") == Some(&json!(false));
    ToolCallOutcome::Success {
        structured: value,
        image: None,
        is_error,
    }
}

pub(crate) fn reject_unknown_keys(
    obj: &Map<String, Value>,
    allowed: &[&str],
    context: &str,
) -> Result<(), String> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown field {key:?} in {context}"));
        }
    }
    Ok(())
}

pub(crate) fn req_str(obj: &Map<String, Value>, key: &str) -> Result<String, String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("`{key}` is required and must be a string"))
}

pub(crate) fn opt_str(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

pub(crate) fn opt_bool(obj: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("`{key}` must be a boolean")),
    }
}

pub(crate) fn opt_u32(obj: &Map<String, Value>, key: &str) -> Result<Option<u32>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_u64()
                .ok_or_else(|| format!("`{key}` must be a non-negative integer"))?;
            u32::try_from(n)
                .map(Some)
                .map_err(|_| format!("`{key}` is out of range"))
        }
    }
}

fn opt_i64(obj: &Map<String, Value>, key: &str) -> Result<Option<i64>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be an integer")),
    }
}

pub(crate) fn opt_i32(obj: &Map<String, Value>, key: &str) -> Result<Option<i32>, String> {
    match opt_i64(obj, key)? {
        None => Ok(None),
        Some(n) => i32::try_from(n)
            .map(Some)
            .map_err(|_| format!("`{key}` is out of range")),
    }
}

pub(crate) fn opt_str_vec_present(
    obj: &Map<String, Value>,
    key: &str,
) -> Result<Option<Vec<String>>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("`{key}` must be an array of strings"))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(format!("`{key}` must be an array of strings")),
    }
}

pub(crate) fn opt_difficulty(
    obj: &Map<String, Value>,
    key: &str,
) -> Result<Option<Difficulty>, String> {
    match opt_u32(obj, key)? {
        None => Ok(None),
        Some(n) => Difficulty::from_level(i64::from(n))
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be 1..=5")),
    }
}

pub(crate) fn patch_difficulty(
    obj: &Map<String, Value>,
    key: &str,
) -> Result<Patch<Difficulty>, String> {
    match obj.get(key) {
        None => Ok(Patch::Keep),
        Some(Value::Null) => Ok(Patch::Clear),
        Some(_) => opt_difficulty(obj, key).map(|d| d.map_or(Patch::Keep, Patch::Set)),
    }
}

pub(crate) fn opt_bool_alias(
    obj: &Map<String, Value>,
    primary: &str,
    alias: &str,
) -> Result<Option<bool>, String> {
    let p = obj.get(primary);
    let a = obj.get(alias);
    if p.is_some() && a.is_some() {
        return Err(format!("specify only one of `{primary}` or `{alias}`"));
    }
    match p.or(a) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("`{primary}` must be a boolean")),
    }
}

pub(crate) fn patch_str(obj: &Map<String, Value>, key: &str) -> Result<Patch<String>, String> {
    match obj.get(key) {
        None => Ok(Patch::Keep),
        Some(Value::Null) => Ok(Patch::Clear),
        Some(Value::String(s)) => Ok(Patch::Set(s.clone())),
        Some(_) => Err(format!("`{key}` must be a string or null")),
    }
}

pub(crate) fn patch_bool(obj: &Map<String, Value>, key: &str) -> Result<Patch<bool>, String> {
    match obj.get(key) {
        None => Ok(Patch::Keep),
        Some(Value::Null) => Ok(Patch::Clear),
        Some(Value::Bool(b)) => Ok(Patch::Set(*b)),
        Some(_) => Err(format!("`{key}` must be a boolean or null")),
    }
}

pub(crate) fn patch_bool_alias(
    obj: &Map<String, Value>,
    primary: &str,
    alias: &str,
) -> Result<Patch<bool>, String> {
    let p = obj.get(primary);
    let a = obj.get(alias);
    if p.is_some() && a.is_some() {
        return Err(format!("specify only one of `{primary}` or `{alias}`"));
    }
    match p.or(a) {
        None => Ok(Patch::Keep),
        Some(Value::Null) => Ok(Patch::Clear),
        Some(Value::Bool(b)) => Ok(Patch::Set(*b)),
        Some(_) => Err(format!("`{primary}` must be a boolean or null")),
    }
}

pub(crate) fn opt_str_vec(obj: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("`{key}` must be an array of strings"))
            })
            .collect(),
        Some(_) => Err(format!("`{key}` must be an array of strings")),
    }
}

pub(crate) fn req_str_vec(obj: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    let arr = obj
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("`{key}` is required and must be an array of strings"))?;
    arr.iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("`{key}` must be an array of strings"))
        })
        .collect()
}

pub(crate) enum McpTarget {
    Publish(Target),
    Trd(String),
}

pub(crate) struct What {
    pub(crate) target: McpTarget,
    pub(crate) kind: Kind,
    pub(crate) language: Option<Language>,
}

impl What {
    pub(crate) fn parse(args: &Map<String, Value>) -> Result<Self, String> {
        let id = req_str(args, "id")?;
        let target = match args.get("target").and_then(Value::as_str) {
            Some("problem") => McpTarget::Publish(Target::Problem(id)),
            Some("contest") => McpTarget::Publish(Target::Contest(id)),
            Some("trd") => McpTarget::Trd(id),
            _ => return Err("`target` must be \"problem\", \"contest\", or \"trd\"".into()),
        };
        let kind = match opt_str(args, "book")?.as_deref() {
            None | Some("statements") => Kind::Statements,
            Some("editorial") => Kind::Editorial,
            Some(other) => return Err(format!("unknown book {other:?}")),
        };
        let language = match opt_str(args, "language")?.as_deref() {
            None => None,
            Some(l) => Some(Language::parse(l).ok_or_else(|| format!("unknown language {l:?}"))?),
        };
        Ok(Self {
            target,
            kind,
            language,
        })
    }
}

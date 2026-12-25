use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use chrono::{DateTime, Datelike, TimeZone, Utc};
use serde::Deserialize;
use serde_json::Value;
use url::Url;

use crate::board_model::{
    BoardContestData, BoardContestMeta, BoardMedalConfig, BoardRun, BoardRunStatus, BoardTeam,
    DEFAULT_BOARD_DURATION_SECONDS, DEFAULT_BOARD_FROZEN_SECONDS, DEFAULT_BOARD_PENALTY_MINUTES,
    default_problem_label,
};
use crate::error::{InfoError, Result};
use crate::fetch::{FetchOptions, FetchOutcome, Fetcher};
use crate::security::{
    MAX_BOARD_BYTES, MAX_BOARD_ZIP_ENTRIES, MAX_BOARD_ZIP_UNCOMPRESSED_BYTES, check_payload_size,
    short_hash, validate_source_url,
};

// ============================================================================
// Shared Lenient Helpers
// ============================================================================

/// String that may appear as a plain string or an I18N object (`{ fallback, text, zh, zh_CN, en, en_US }`).
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum FlexString {
    Plain(String),
    Obj(BTreeMap<String, Value>),
}

impl FlexString {
    fn into_string(self) -> String {
        match self {
            Self::Plain(s) => s.trim().to_string(),
            Self::Obj(map) => {
                // XCPCIO 2025+ localized text format:
                // { "fallback_lang": "zh-CN", "texts": { "zh-CN": "...", "en": "..." } }
                if let Some(texts) = map.get("texts").and_then(Value::as_object) {
                    if let Some(fb) = map.get("fallback_lang").and_then(Value::as_str)
                        && let Some(s) = texts.get(fb).and_then(Value::as_str)
                    {
                        let t = s.trim();
                        if !t.is_empty() {
                            return t.to_string();
                        }
                    }
                    for nested in ["zh-CN", "zh_CN", "zh", "en-US", "en_US", "en", "fallback"] {
                        if let Some(s) = texts.get(nested).and_then(Value::as_str) {
                            let t = s.trim();
                            if !t.is_empty() {
                                return t.to_string();
                            }
                        }
                    }
                    if let Some(s) = texts
                        .values()
                        .find_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                    {
                        return s.to_string();
                    }
                }
                for key in [
                    "zh-CN", "zh_CN", "zh", "text", "fallback", "en-US", "en_US", "en", "name",
                ] {
                    if let Some(val) = map.get(key) {
                        if let Some(s) = val.as_str() {
                            let t = s.trim();
                            if !t.is_empty() {
                                return t.to_string();
                            }
                        } else if let Some(obj) = val.as_object() {
                            for nested in
                                ["zh-CN", "zh_CN", "zh", "en-US", "en_US", "en", "fallback"]
                            {
                                if let Some(s) = obj.get(nested).and_then(Value::as_str) {
                                    let t = s.trim();
                                    if !t.is_empty() {
                                        return t.to_string();
                                    }
                                }
                            }
                        }
                    }
                }
                map.iter()
                    .filter(|(k, _)| k.as_str() != "fallback_lang")
                    .find_map(|(_, v)| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                    .unwrap_or("")
                    .to_string()
            }
        }
    }
}

/// Time value that may be a number (seconds/ms/ns), an ISO-8601 string, or a `[value, unit]` tuple.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum FlexTimeValue {
    Tuple(f64, String),
    Int(i64),
    Float(f64),
    Str(String),
}

/// Normalize an epoch timestamp (seconds, milliseconds, nanoseconds, or ISO-8601) to unix seconds.
pub fn normalize_epoch_seconds(val: &Value) -> Option<i64> {
    match val {
        Value::Number(n) => {
            let raw = n.as_i64().or_else(|| n.as_f64().map(|f| f as i64))?;
            Some(normalize_epoch_int(raw))
        }
        Value::String(s) => parse_iso_or_numeric_epoch(s),
        _ => None,
    }
}

fn normalize_epoch_int(raw: i64) -> i64 {
    let abs = raw.unsigned_abs();
    if abs >= 1_000_000_000_000_000 {
        raw / 1_000_000_000
    } else if abs >= 1_000_000_000_000 {
        raw / 1_000
    } else {
        raw
    }
}

fn parse_iso_or_numeric_epoch(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(n) = trimmed.parse::<i64>() {
        return Some(normalize_epoch_int(n));
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp());
    }
    // Fallback for ISO strings without timezone suffix (e.g. "2024-11-10T09:00:00")
    if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S") {
        return Some(ndt.and_utc().timestamp());
    }
    if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return Some(ndt.and_utc().timestamp());
    }
    None
}

/// Parse a duration value into seconds (handles `[value, unit]`, seconds, ms, ns, or `H:MM:SS`).
fn parse_duration_seconds(val: &FlexTimeValue, default_unit_is_minutes: bool) -> Option<u64> {
    match val {
        FlexTimeValue::Tuple(n, unit) => {
            if *n < 0.0 {
                return Some(0);
            }
            let mult = match unit.trim().to_ascii_lowercase().as_str() {
                "h" | "hr" | "hour" | "hours" => 3600.0,
                "m" | "min" | "minute" | "minutes" => 60.0,
                "s" | "sec" | "second" | "seconds" => 1.0,
                "ms" | "millisecond" | "milliseconds" => 0.001,
                "ns" | "nanosecond" | "nanoseconds" => 1e-9,
                _ => 1.0,
            };
            Some((n * mult).round() as u64)
        }
        FlexTimeValue::Int(n) => {
            if *n <= 0 {
                return Some(0);
            }
            let u = *n as u64;
            if default_unit_is_minutes {
                Some(u * 60)
            } else {
                Some(normalize_duration_u64(u))
            }
        }
        FlexTimeValue::Float(f) => {
            if *f <= 0.0 {
                return Some(0);
            }
            if default_unit_is_minutes {
                Some((*f * 60.0).round() as u64)
            } else {
                Some(normalize_duration_u64(f.round() as u64))
            }
        }
        FlexTimeValue::Str(s) => parse_hms_seconds(s).or_else(|| {
            s.trim().parse::<u64>().ok().map(|u| {
                if default_unit_is_minutes {
                    u * 60
                } else {
                    normalize_duration_u64(u)
                }
            })
        }),
    }
}

fn normalize_duration_u64(raw: u64) -> u64 {
    if raw >= 1_000_000_000_000 {
        raw / 1_000_000_000
    } else if raw >= 1_000_000 {
        raw / 1_000
    } else {
        raw
    }
}

/// Parse CLICS-style relative time (`"H:MM:SS.sss"`, `"-0:05:00"`, `"120:00"`).
fn parse_hms_seconds(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.starts_with('-') {
        return Some(0);
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    match parts.len() {
        3 => {
            let h: u64 = parts[0].trim().parse().ok()?;
            let m: u64 = parts[1].trim().parse().ok()?;
            let s: f64 = parts[2].trim().parse().ok()?;
            Some(h * 3600 + m * 60 + s.max(0.0).floor() as u64)
        }
        2 => {
            let m: u64 = parts[0].trim().parse().ok()?;
            let s: f64 = parts[1].trim().parse().ok()?;
            Some(m * 60 + s.max(0.0).floor() as u64)
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RelativeTimestampUnit {
    Seconds,
    Milliseconds,
    Nanoseconds,
}

fn try_normalize_absolute_epoch(
    raw: i64,
    contest_start_secs: Option<i64>,
    duration_seconds: u64,
) -> Option<u64> {
    if raw <= 0 {
        return None;
    }
    let u = raw as u64;
    // Absolute epoch nanoseconds (>= 1e18, i.e. 2001+)
    if u >= 1_000_000_000_000_000_000 {
        let abs_secs = (u / 1_000_000_000) as i64;
        return Some(
            contest_start_secs
                .map(|st| (abs_secs - st).max(0) as u64)
                .unwrap_or(0),
        );
    }
    if let Some(st) = contest_start_secs {
        let window = (duration_seconds as i64).saturating_mul(4).max(86_400);
        // Absolute epoch milliseconds (e.g. 1_700_000_000_000)
        if u >= 1_000_000_000_000 {
            let as_epoch_secs = (u / 1_000) as i64;
            if (as_epoch_secs - st).abs() <= window {
                return Some((as_epoch_secs - st).max(0) as u64);
            }
        }
        // Absolute epoch seconds (e.g. 1_700_000_000)
        if (1_000_000_000..1_000_000_000_000).contains(&u) {
            let diff = raw - st;
            if diff >= -86_400 && diff <= window {
                return Some(diff.max(0) as u64);
            }
        }
    }
    None
}

fn infer_relative_timestamp_unit(
    raw_timestamps: &[i64],
    contest_start_secs: Option<i64>,
    duration_seconds: u64,
) -> RelativeTimestampUnit {
    let dur = if duration_seconds == 0 {
        DEFAULT_BOARD_DURATION_SECONDS
    } else {
        duration_seconds
    };
    let max_rel = raw_timestamps
        .iter()
        .copied()
        .filter(|&raw| {
            raw > 0 && try_normalize_absolute_epoch(raw, contest_start_secs, dur).is_none()
        })
        .map(|raw| raw as u64)
        .max()
        .unwrap_or(0);

    if max_rel >= 1_000_000_000 && max_rel > dur.saturating_mul(2_000) {
        RelativeTimestampUnit::Nanoseconds
    } else if max_rel > dur.saturating_mul(2) {
        RelativeTimestampUnit::Milliseconds
    } else {
        RelativeTimestampUnit::Seconds
    }
}

fn normalize_run_timestamp_with_unit(
    raw: i64,
    contest_start_secs: Option<i64>,
    duration_seconds: u64,
    unit: RelativeTimestampUnit,
) -> u64 {
    if raw <= 0 {
        return 0;
    }
    let dur = if duration_seconds == 0 {
        DEFAULT_BOARD_DURATION_SECONDS
    } else {
        duration_seconds
    };
    if let Some(secs) = try_normalize_absolute_epoch(raw, contest_start_secs, dur) {
        return secs;
    }
    let u = raw as u64;
    match unit {
        RelativeTimestampUnit::Seconds => u,
        RelativeTimestampUnit::Milliseconds => u / 1_000,
        RelativeTimestampUnit::Nanoseconds => u / 1_000_000_000,
    }
}

/// Heuristic normalization of an XCPCIO run timestamp to seconds since contest start.
pub fn normalize_run_timestamp_seconds(
    raw: i64,
    contest_start_secs: Option<i64>,
    duration_seconds: u64,
) -> u64 {
    let unit = infer_relative_timestamp_unit(&[raw], contest_start_secs, duration_seconds);
    normalize_run_timestamp_with_unit(raw, contest_start_secs, duration_seconds, unit)
}

fn infer_year(start_time: Option<i64>, title: &str, key_hint: &str) -> Option<i32> {
    if let Some(ts) = start_time
        && let Some(dt) = Utc.timestamp_opt(ts, 0).single()
    {
        let y = dt.year();
        if (2000..=2100).contains(&y) {
            return Some(y);
        }
    }
    for hay in [title, key_hint] {
        for token in hay.split(|c: char| !c.is_ascii_digit()) {
            if token.len() == 4
                && let Ok(y) = token.parse::<i32>()
                && (2000..=2100).contains(&y)
            {
                return Some(y);
            }
        }
    }
    None
}

// ============================================================================
// 1. RankLand (.srk.json v0.3.14) Parser
// ============================================================================

#[derive(Debug, Deserialize)]
struct SrkDocument {
    #[serde(rename = "type", default)]
    doc_type: Option<String>,
    #[serde(default)]
    version: Option<String>,
    contest: SrkContest,
    #[serde(default)]
    problems: Vec<SrkProblem>,
    #[serde(default)]
    series: Vec<SrkSeries>,
    #[serde(default)]
    markers: Vec<SrkMarker>,
    #[serde(default)]
    rows: Vec<SrkRow>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SrkContest {
    title: FlexString,
    #[serde(default)]
    start_at: Option<Value>,
    #[serde(default)]
    duration: Option<FlexTimeValue>,
    #[serde(default)]
    frozen_duration: Option<FlexTimeValue>,
    #[serde(default)]
    ref_links: Option<Value>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
struct SrkProblem {
    #[serde(default)]
    alias: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    title: Option<FlexString>,
}

#[derive(Debug, Deserialize)]
struct SrkSeries {
    #[serde(default)]
    segments: Vec<SrkSegment>,
    #[serde(default)]
    rule: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct SrkSegment {
    #[serde(default)]
    count: Option<usize>,
    #[serde(default)]
    style: Option<String>,
    #[serde(default)]
    title: Option<FlexString>,
}

#[derive(Debug, Deserialize)]
struct SrkMarker {
    id: String,
    #[serde(default)]
    label: Option<FlexString>,
}

#[derive(Debug, Deserialize)]
struct SrkRow {
    user: SrkUser,
    #[serde(default)]
    statuses: Vec<Option<SrkCellStatus>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SrkUser {
    id: Value,
    name: FlexString,
    #[serde(default)]
    organization: Option<FlexString>,
    #[serde(default)]
    team_members: Vec<SrkMember>,
    #[serde(default)]
    markers: Vec<String>,
    #[serde(default)]
    official: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct SrkMember {
    name: FlexString,
}

#[derive(Debug, Deserialize)]
struct SrkCellStatus {
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    tries: Option<u32>,
    #[serde(default)]
    time: Option<FlexTimeValue>,
    #[serde(default)]
    solutions: Option<Vec<SrkSolution>>,
}

#[derive(Debug, Deserialize)]
struct SrkSolution {
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    time: Option<FlexTimeValue>,
}

/// Parse a RankLand `.srk.json` (v0.3.14) payload into unified `BoardContestData`.
///
/// Unknown top-level and contest extension fields are preserved in `meta.extra`.
/// Synthetic `BoardRun`s are reconstructed from `rows[].statuses` (or `solutions` if present)
/// so VP playback, freeze simulation, first-blood, and medal lines work seamlessly.
pub fn parse_srk_bytes(
    bytes: &[u8],
    source_id: &str,
    contest_key: Option<&str>,
) -> Result<BoardContestData> {
    check_payload_size(bytes.len(), MAX_BOARD_BYTES)?;
    let doc: SrkDocument = serde_json::from_slice(bytes)
        .map_err(|e| InfoError::Parse(format!("invalid .srk.json: {e}")))?;

    let title = doc.contest.title.into_string();
    if title.is_empty() {
        return Err(InfoError::Parse(
            ".srk.json contest.title must not be empty".to_string(),
        ));
    }

    let start_time = doc
        .contest
        .start_at
        .as_ref()
        .and_then(normalize_epoch_seconds);
    let duration_seconds = doc
        .contest
        .duration
        .as_ref()
        .and_then(|d| parse_duration_seconds(d, false))
        .filter(|&d| d > 0)
        .unwrap_or(DEFAULT_BOARD_DURATION_SECONDS);
    let frozen_seconds = doc
        .contest
        .frozen_duration
        .as_ref()
        .and_then(|d| parse_duration_seconds(d, false))
        .unwrap_or(DEFAULT_BOARD_FROZEN_SECONDS);

    let problem_labels: Vec<String> = doc
        .problems
        .iter()
        .enumerate()
        .map(|(i, p)| {
            p.alias
                .as_deref()
                .or(p.label.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .or_else(|| {
                    p.title
                        .clone()
                        .map(FlexString::into_string)
                        .filter(|s| !s.is_empty() && s.len() <= 8)
                })
                .unwrap_or_else(|| default_problem_label(i))
        })
        .collect();
    let problem_count = problem_labels.len();

    let mut groups: BTreeMap<String, String> = BTreeMap::new();
    for m in &doc.markers {
        let label = m
            .label
            .clone()
            .map(FlexString::into_string)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| m.id.clone());
        groups.insert(m.id.clone(), label);
    }

    let medals = extract_srk_medals(&doc.series);

    let key = contest_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("srk-{}", short_hash(&title)));
    let id = if key.contains("::") {
        key.clone()
    } else {
        format!("{source_id}::{key}")
    };

    let mut extra = doc.extra;
    if let Some(t) = doc.doc_type {
        extra.insert("srk_type".to_string(), Value::String(t));
    }
    if let Some(v) = doc.version {
        extra.insert("srk_version".to_string(), Value::String(v));
    }
    if let Some(rl) = doc.contest.ref_links {
        extra.insert("refLinks".to_string(), rl);
    }
    for (k, v) in doc.contest.extra {
        extra.insert(format!("contest.{k}"), v);
    }

    let mut meta = BoardContestMeta {
        id,
        source_id: source_id.to_string(),
        title: title.clone(),
        year: infer_year(start_time, &title, &key),
        group: Vec::new(),
        short_title: None,
        index_order: None,
        start_time,
        duration_seconds,
        frozen_seconds,
        problem_count,
        problem_labels,
        penalty_minutes: DEFAULT_BOARD_PENALTY_MINUTES,
        medals,
        groups,
        data_url: None,
        extra,
    };
    meta.ensure_problem_labels();

    let mut teams = Vec::with_capacity(doc.rows.len());
    let mut runs = Vec::new();
    let mut run_seq = 0usize;

    for (row_idx, row) in doc.rows.into_iter().enumerate() {
        let team_id = value_to_id(&row.user.id).unwrap_or_else(|| format!("team-{row_idx}"));
        let team_name = row.user.name.into_string();
        let org = row
            .user
            .organization
            .map(FlexString::into_string)
            .filter(|s| !s.is_empty());
        let members: Vec<String> = row
            .user
            .team_members
            .into_iter()
            .map(|m| m.name.into_string())
            .filter(|s| !s.is_empty())
            .collect();
        let mut team_groups = row.user.markers;
        if let Some(official) = row.user.official {
            let tag = if official { "official" } else { "unofficial" };
            if !team_groups.iter().any(|g| g.eq_ignore_ascii_case(tag)) {
                team_groups.push(tag.to_string());
            }
        }

        teams.push(BoardTeam {
            team_id: team_id.clone(),
            name: if team_name.is_empty() {
                team_id.clone()
            } else {
                team_name
            },
            organization: org,
            members,
            groups: team_groups,
        });

        for (prob_idx, cell_opt) in row.statuses.into_iter().enumerate() {
            let Some(cell) = cell_opt else {
                continue;
            };

            if let Some(solutions) = cell.solutions
                && !solutions.is_empty()
            {
                for sol in solutions {
                    let Some(res) = sol.result.as_deref() else {
                        continue;
                    };
                    let status = BoardRunStatus::parse_lenient(res);
                    let ts = sol
                        .time
                        .as_ref()
                        .and_then(|t| parse_duration_seconds(t, true))
                        .unwrap_or(0)
                        .min(duration_seconds);
                    run_seq += 1;
                    runs.push(BoardRun {
                        run_id: format!("srk-{run_seq}"),
                        team_id: team_id.clone(),
                        problem_index: prob_idx,
                        timestamp_seconds: ts,
                        status,
                    });
                }
                continue;
            }

            let Some(res_str) = cell
                .result
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let upper = res_str.to_ascii_uppercase();
            if upper == "U" || upper == "UNTRIED" {
                continue;
            }

            let status = BoardRunStatus::parse_lenient(&upper);
            if status.is_accepted() {
                let ac_secs = cell
                    .time
                    .as_ref()
                    .and_then(|t| parse_duration_seconds(t, true))
                    .unwrap_or(0)
                    .min(duration_seconds);
                let wrong_before = cell.tries.unwrap_or(1).saturating_sub(1);
                for w in 0..wrong_before {
                    // Place synthetic wrong attempts strictly before AC timestamp
                    let offset = u64::from(wrong_before - w) * 60;
                    let ts = ac_secs.saturating_sub(offset).max(1).min(ac_secs);
                    run_seq += 1;
                    runs.push(BoardRun {
                        run_id: format!("srk-{run_seq}"),
                        team_id: team_id.clone(),
                        problem_index: prob_idx,
                        timestamp_seconds: ts,
                        status: BoardRunStatus::Rejected,
                    });
                }
                run_seq += 1;
                runs.push(BoardRun {
                    run_id: format!("srk-{run_seq}"),
                    team_id: team_id.clone(),
                    problem_index: prob_idx,
                    timestamp_seconds: ac_secs,
                    status: BoardRunStatus::Ac,
                });
            } else if status.is_pending() {
                let pending_count = cell.tries.unwrap_or(1).max(1);
                let default_ts = duration_seconds.saturating_sub(frozen_seconds / 2);
                let ts = cell
                    .time
                    .as_ref()
                    .and_then(|t| parse_duration_seconds(t, true))
                    .unwrap_or(default_ts)
                    .min(duration_seconds);
                for _ in 0..pending_count {
                    run_seq += 1;
                    runs.push(BoardRun {
                        run_id: format!("srk-{run_seq}"),
                        team_id: team_id.clone(),
                        problem_index: prob_idx,
                        timestamp_seconds: ts,
                        status: BoardRunStatus::Pending,
                    });
                }
            } else {
                let wrong_count = cell.tries.unwrap_or(1).max(1);
                let base_ts = cell
                    .time
                    .as_ref()
                    .and_then(|t| parse_duration_seconds(t, true))
                    .unwrap_or_else(|| duration_seconds.saturating_sub(60))
                    .min(duration_seconds);
                for w in 0..wrong_count {
                    let offset = u64::from(wrong_count - 1 - w) * 60;
                    let ts = base_ts.saturating_sub(offset);
                    run_seq += 1;
                    runs.push(BoardRun {
                        run_id: format!("srk-{run_seq}"),
                        team_id: team_id.clone(),
                        problem_index: prob_idx,
                        timestamp_seconds: ts,
                        status,
                    });
                }
            }
        }
    }

    runs.sort_by_key(|r| r.timestamp_seconds);

    Ok(BoardContestData { meta, teams, runs })
}

fn extract_srk_medals(series: &[SrkSeries]) -> Option<BoardMedalConfig> {
    for s in series {
        let mut gold = 0usize;
        let mut silver = 0usize;
        let mut bronze = 0usize;
        let mut found = false;

        for seg in &s.segments {
            let Some(cnt) = seg.count else {
                continue;
            };
            let style = seg.style.as_deref().unwrap_or("").to_ascii_lowercase();
            let title = seg
                .title
                .clone()
                .map(FlexString::into_string)
                .unwrap_or_default()
                .to_ascii_lowercase();
            if style == "gold" || title.contains("gold") || title.contains("金") {
                gold += cnt;
                found = true;
            } else if style == "silver" || title.contains("silver") || title.contains("银") {
                silver += cnt;
                found = true;
            } else if style == "bronze" || title.contains("bronze") || title.contains("铜") {
                bronze += cnt;
                found = true;
            }
        }
        if found {
            return Some(BoardMedalConfig::Count {
                gold,
                silver,
                bronze,
            });
        }

        if let Some(rule) = &s.rule
            && let Some(vals) = rule
                .pointer("/options/count/value")
                .and_then(Value::as_array)
            && vals.len() >= 3
        {
            let g = vals[0].as_u64().unwrap_or(0) as usize;
            let sv = vals[1].as_u64().unwrap_or(0) as usize;
            let b = vals[2].as_u64().unwrap_or(0) as usize;
            if g + sv + b > 0 {
                return Some(BoardMedalConfig::Count {
                    gold: g,
                    silver: sv,
                    bronze: b,
                });
            }
        }
    }
    None
}

fn value_to_id(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

// ============================================================================
// 2. XCPCIO Static Protocol Parser
// ============================================================================

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum XcpcioMedalField {
    Preset(String),
    Bool(bool),
    Array(Vec<f64>),
    Map(BTreeMap<String, Value>),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum XcpcioFrozenField {
    Num(i64),
    Float(f64),
    Str(String),
}

#[derive(Debug, Deserialize)]
struct XcpcioProblemEntry {
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    id: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct XcpcioConfig {
    #[serde(default)]
    contest_name: Option<FlexString>,
    #[serde(default)]
    start_time: Option<Value>,
    #[serde(default)]
    end_time: Option<Value>,
    #[serde(default)]
    frozen_time: Option<XcpcioFrozenField>,
    #[serde(default)]
    frozen_seconds: Option<XcpcioFrozenField>,
    #[serde(default)]
    thaw_time: Option<Value>,
    #[serde(default)]
    penalty: Option<u64>,
    #[serde(default)]
    problem_quantity: Option<usize>,
    #[serde(default)]
    problem_id: Option<Vec<String>>,
    #[serde(default)]
    problems: Option<Vec<XcpcioProblemEntry>>,
    #[serde(default)]
    group: Option<BTreeMap<String, Value>>,
    #[serde(default)]
    medal: Option<XcpcioMedalField>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum XcpcioTeamCollection {
    Map(BTreeMap<String, XcpcioTeamEntry>),
    List(Vec<XcpcioTeamEntry>),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum XcpcioMembersField {
    List(Vec<String>),
    Single(String),
    /// XCPCIO 2026+: `[{ "name": <localized text> }]`.
    Objects(Vec<XcpcioPerson>),
}

#[derive(Debug, Deserialize)]
struct XcpcioPerson {
    #[serde(default)]
    name: Option<FlexString>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum XcpcioGroupField {
    List(Vec<String>),
    Single(String),
}

#[derive(Debug, Deserialize)]
struct XcpcioTeamEntry {
    #[serde(default)]
    team_id: Option<Value>,
    #[serde(default)]
    id: Option<Value>,
    #[serde(default)]
    name: Option<FlexString>,
    #[serde(default)]
    organization: Option<FlexString>,
    #[serde(default)]
    members: Option<XcpcioMembersField>,
    #[serde(default)]
    group: Option<XcpcioGroupField>,
    #[serde(default)]
    official: Option<Value>,
    #[serde(default)]
    unofficial: Option<Value>,
    #[serde(default)]
    girl: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct XcpcioRunEntry {
    #[serde(default)]
    submission_id: Option<Value>,
    #[serde(default)]
    run_id: Option<Value>,
    #[serde(default)]
    id: Option<Value>,
    team_id: Value,
    problem_id: Value,
    timestamp: Value,
    status: Value,
}

/// Parse an XCPCIO `contest_list.json` (nested tree or flat array) into indexed `BoardContestMeta` entries.
pub fn parse_xcpcio_contest_list(
    bytes: &[u8],
    source_id: &str,
    index_base_url: Option<&str>,
) -> Result<Vec<BoardContestMeta>> {
    check_payload_size(bytes.len(), MAX_BOARD_BYTES)?;
    let root: Value = serde_json::from_slice(bytes)
        .map_err(|e| InfoError::Parse(format!("invalid XCPCIO contest_list.json: {e}")))?;

    let base_url = index_base_url.and_then(|u| Url::parse(u).ok());
    let mut out = Vec::new();
    let mut path_segments = Vec::new();

    collect_xcpcio_index_nodes(
        &root,
        &mut path_segments,
        source_id,
        base_url.as_ref(),
        &mut out,
    );
    Ok(out)
}

fn collect_xcpcio_index_nodes(
    node: &Value,
    path: &mut Vec<String>,
    source_id: &str,
    base_url: Option<&Url>,
    out: &mut Vec<BoardContestMeta>,
) {
    match node {
        Value::Array(arr) => {
            for (i, item) in arr.iter().enumerate() {
                path.push(i.to_string());
                collect_xcpcio_index_nodes(item, path, source_id, base_url, out);
                path.pop();
            }
        }
        Value::Object(map) => {
            // Leaf contest node: has `config` object OR (`contest_name` + `board_link`)
            let cfg_val = map.get("config").filter(|v| v.is_object());
            let is_leaf = cfg_val.is_some()
                || (map.contains_key("contest_name")
                    && (map.contains_key("board_link") || map.contains_key("start_time")));

            if is_leaf {
                let target = cfg_val.unwrap_or(node);
                let title = target
                    .get("contest_name")
                    .and_then(|v| serde_json::from_value::<FlexString>(v.clone()).ok())
                    .map(FlexString::into_string)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| path.join(" / "));

                let board_link = map
                    .get("board_link")
                    .or_else(|| target.get("board_link"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());

                let contest_key = board_link
                    .map(|l| l.trim_matches('/').to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        if path.is_empty() {
                            short_hash(&title)
                        } else {
                            path.join("/")
                        }
                    });

                let start_time = target.get("start_time").and_then(normalize_epoch_seconds);
                let end_time = target.get("end_time").and_then(normalize_epoch_seconds);
                let duration_seconds = match (start_time, end_time) {
                    (Some(st), Some(et)) if et > st => (et - st) as u64,
                    _ => DEFAULT_BOARD_DURATION_SECONDS,
                };
                let frozen_seconds = target
                    .get("frozen_time")
                    .and_then(|v| serde_json::from_value::<XcpcioFrozenField>(v.clone()).ok())
                    .and_then(|f| parse_xcpcio_frozen(&f, end_time))
                    .unwrap_or(DEFAULT_BOARD_FROZEN_SECONDS);

                let data_url = resolve_xcpcio_data_url(base_url, board_link, &contest_key);
                let path_hint = path.join("/");
                let mut meta = BoardContestMeta {
                    id: format!("{source_id}::{contest_key}"),
                    source_id: source_id.to_string(),
                    title: title.clone(),
                    year: infer_year(start_time, &title, &path_hint),
                    group: Vec::new(),
                    short_title: None,
                    index_order: None,
                    start_time,
                    duration_seconds,
                    frozen_seconds,
                    problem_count: target
                        .get("problem_quantity")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize,
                    problem_labels: Vec::new(),
                    penalty_minutes: DEFAULT_BOARD_PENALTY_MINUTES,
                    medals: None,
                    groups: BTreeMap::new(),
                    data_url,
                    extra: BTreeMap::new(),
                };
                meta.ensure_problem_labels();
                out.push(meta);
                return;
            }

            for (k, v) in map {
                path.push(k.clone());
                collect_xcpcio_index_nodes(v, path, source_id, base_url, out);
                path.pop();
            }
        }
        _ => {}
    }
}

/// Target discovered from an XCPCIO SPA web page (which embeds `window.DATA_HOST` and
/// optional `window.BASE_URL` in its HTML bootstrap script).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XcpcioHtmlTarget {
    /// Root board page (e.g. `https://xcpcio.com/board/` or `https://board.xcpcio.com/`):
    /// fetch `<data_root>index/contest_list.json`.
    Index { index_url: String },
    /// Single-contest page (e.g. `https://xcpcio.com/board/ccpc/12th/vocational`):
    /// fetch `<data_base_url>/{config,team,run}.json`.
    SingleContest {
        contest_key: String,
        data_base_url: String,
    },
}

/// Inspect an XCPCIO web page's HTML bootstrap script (`window.DATA_HOST` / `window.BASE_URL`)
/// and resolve the underlying JSON data endpoint without hardcoding any domain.
pub fn extract_xcpcio_html_config(html: &str, page_url: &str) -> Option<XcpcioHtmlTarget> {
    if !html.contains("DATA_HOST") {
        return None;
    }
    let parsed_page = Url::parse(page_url).ok()?;
    let data_host = extract_js_var_string(html, "window.DATA_HOST")?;
    let base_url_path = extract_js_var_string(html, "window.BASE_URL").unwrap_or_default();

    let mut data_root = if data_host.starts_with("https://") || data_host.starts_with("http://") {
        Url::parse(&data_host).ok()?
    } else {
        parsed_page.join(&data_host).ok()?
    };
    if !data_root.path().ends_with('/') {
        let p = format!("{}/", data_root.path());
        data_root.set_path(&p);
    }

    let base_trimmed = base_url_path.trim_matches('/');
    let page_path = parsed_page.path().trim_matches('/');
    let rel = if !base_trimmed.is_empty() {
        if page_path == base_trimmed {
            ""
        } else if let Some(rest) = page_path.strip_prefix(&format!("{base_trimmed}/")) {
            rest.trim_matches('/')
        } else {
            page_path
        }
    } else {
        page_path
    };

    if rel.is_empty() || rel.eq_ignore_ascii_case("index.html") {
        let index_url = data_root.join("index/contest_list.json").ok()?.to_string();
        Some(XcpcioHtmlTarget::Index { index_url })
    } else {
        let data_base_url = data_root
            .join(rel)
            .ok()?
            .to_string()
            .trim_end_matches('/')
            .to_string();
        Some(XcpcioHtmlTarget::SingleContest {
            contest_key: rel.to_string(),
            data_base_url,
        })
    }
}

/// Extract the string literal assigned to a window variable in XCPCIO's inline bootstrap script,
/// handling both `let _="<val>";...<var>=_` and direct `<var>="<val>"`.
fn extract_js_var_string(html: &str, var_name: &str) -> Option<String> {
    let mut search_from = 0usize;
    while let Some(rel_pos) = html[search_from..].find(var_name) {
        let pos = search_from + rel_pos;
        search_from = pos + var_name.len();

        // Case 1: direct assignment `window.DATA_HOST="/data/"` or `window.DATA_HOST = '...'`
        let after = html[pos + var_name.len()..].trim_start();
        if let Some(after_eq) = after.strip_prefix('=') {
            let rhs = after_eq.trim_start();
            if let Some(lit) = take_js_string_literal(rhs)
                && !lit.is_empty()
            {
                return Some(lit);
            }
        }

        // Case 2: XCPCIO Astro/Vite inline try block:
        // `try{let _="/board/data/";_=normalizePath(_),window.DATA_HOST=_}`
        let window_start = pos.saturating_sub(160);
        let prefix = &html[window_start..pos];
        if let Some(let_pos) = prefix.rfind("let _=") {
            let rhs = prefix[let_pos + "let _=".len()..].trim_start();
            if let Some(lit) = take_js_string_literal(rhs)
                && !lit.is_empty()
            {
                return Some(lit);
            }
        }
    }
    None
}

fn take_js_string_literal(s: &str) -> Option<String> {
    let quote = s.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &s[quote.len_utf8()..];
    let mut out = String::new();
    let mut escaped = false;
    for ch in rest.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == quote {
            return Some(out);
        }
        out.push(ch);
    }
    None
}

/// Detect whether a JSON payload is a single XCPCIO `config.json` (as opposed to `contest_list.json`).
pub fn is_xcpcio_single_contest_config(bytes: &[u8]) -> bool {
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    map.contains_key("contest_name")
        && !map.contains_key("board_link")
        && (map.contains_key("problem_quantity")
            || map.contains_key("problems")
            || map.contains_key("problem_id")
            || map.contains_key("penalty"))
}

fn resolve_xcpcio_data_url(
    base_url: Option<&Url>,
    board_link: Option<&str>,
    contest_key: &str,
) -> Option<String> {
    if let Some(link) = board_link
        && (link.starts_with("https://") || link.starts_with("http://"))
    {
        return Some(link.trim_end_matches('/').to_string());
    }
    let base = base_url?;
    // If index URL is `https://host/data/index/contest_list.json`, data root is `https://host/data/`
    let mut root = base.clone();
    let p = root.path().to_string();
    if let Some(idx) = p.rfind("/index/") {
        root.set_path(&format!("{}/", &p[..idx]));
    } else if let Some(idx) = p.rfind('/') {
        root.set_path(&format!("{}/", &p[..idx]));
    }
    let rel = board_link.unwrap_or(contest_key).trim_start_matches('/');
    root.join(rel)
        .ok()
        .map(|u| u.to_string().trim_end_matches('/').to_string())
}

/// Parse single-contest XCPCIO `config.json`, `team.json`, and `run.json` payloads.
pub fn parse_xcpcio_contest(
    config_bytes: &[u8],
    team_bytes: &[u8],
    run_bytes: &[u8],
    source_id: &str,
    contest_key: &str,
) -> Result<BoardContestData> {
    check_payload_size(config_bytes.len(), MAX_BOARD_BYTES)?;
    check_payload_size(team_bytes.len(), MAX_BOARD_BYTES)?;
    check_payload_size(run_bytes.len(), MAX_BOARD_BYTES)?;

    let cfg: XcpcioConfig = serde_json::from_slice(config_bytes)
        .map_err(|e| InfoError::Parse(format!("invalid XCPCIO config.json: {e}")))?;

    let title = cfg
        .contest_name
        .map(FlexString::into_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| contest_key.to_string());

    let start_time = cfg.start_time.as_ref().and_then(normalize_epoch_seconds);
    let end_time = cfg.end_time.as_ref().and_then(normalize_epoch_seconds);
    let duration_seconds = match (start_time, end_time) {
        (Some(st), Some(et)) if et > st => (et - st) as u64,
        _ => DEFAULT_BOARD_DURATION_SECONDS,
    };

    let frozen_seconds = cfg
        .frozen_seconds
        .as_ref()
        .or(cfg.frozen_time.as_ref())
        .and_then(|f| parse_xcpcio_frozen(f, end_time))
        .unwrap_or(DEFAULT_BOARD_FROZEN_SECONDS);

    let penalty_minutes = match cfg.penalty {
        Some(p) if p >= 300 => p / 60, // seconds (e.g. 1200 -> 20m)
        Some(p) if p > 0 => p,
        _ => DEFAULT_BOARD_PENALTY_MINUTES,
    };

    let problem_labels = cfg.problem_id.unwrap_or_else(|| {
        cfg.problems
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                p.label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .or_else(|| p.id.as_ref().and_then(value_to_id))
                    .unwrap_or_else(|| default_problem_label(i))
            })
            .collect()
    });
    let problem_count = cfg
        .problem_quantity
        .unwrap_or(problem_labels.len())
        .max(problem_labels.len());

    let mut groups = BTreeMap::new();
    if let Some(gmap) = cfg.group {
        for (k, v) in gmap {
            let label = match v {
                Value::String(s) => s,
                Value::Object(ref o) => o
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&k)
                    .to_string(),
                _ => k.clone(),
            };
            groups.insert(k, label);
        }
    }

    let medals = cfg.medal.as_ref().and_then(parse_xcpcio_medals);
    let mut extra = cfg.extra;
    if let Some(thaw) = cfg.thaw_time {
        extra.insert("thaw_time".to_string(), thaw);
    }

    let id = if contest_key.contains("::") {
        contest_key.to_string()
    } else {
        format!("{source_id}::{contest_key}")
    };

    let mut meta = BoardContestMeta {
        id,
        source_id: source_id.to_string(),
        title: title.clone(),
        year: infer_year(start_time, &title, contest_key),
        group: Vec::new(),
        short_title: None,
        index_order: None,
        start_time,
        duration_seconds,
        frozen_seconds,
        problem_count,
        problem_labels,
        penalty_minutes,
        medals,
        groups,
        data_url: None,
        extra,
    };
    meta.ensure_problem_labels();

    // Parse team.json (map or array)
    let team_coll: XcpcioTeamCollection = serde_json::from_slice(team_bytes)
        .map_err(|e| InfoError::Parse(format!("invalid XCPCIO team.json: {e}")))?;

    let mut teams = Vec::new();
    match team_coll {
        XcpcioTeamCollection::Map(map) => {
            for (k, entry) in map {
                teams.push(normalize_xcpcio_team(Some(k), entry));
            }
        }
        XcpcioTeamCollection::List(list) => {
            for (i, entry) in list.into_iter().enumerate() {
                teams.push(normalize_xcpcio_team(Some(format!("team-{i}")), entry));
            }
        }
    }

    // Parse run.json
    let raw_runs: Vec<XcpcioRunEntry> = serde_json::from_slice(run_bytes)
        .map_err(|e| InfoError::Parse(format!("invalid XCPCIO run.json: {e}")))?;

    let extract_raw_ts = |val: &Value| -> i64 {
        match val {
            Value::Number(n) => n
                .as_i64()
                .or_else(|| n.as_f64().map(|f| f as i64))
                .unwrap_or(0),
            Value::String(s) => s.trim().parse::<i64>().unwrap_or(0),
            _ => 0,
        }
    };
    let raw_timestamps: Vec<i64> = raw_runs
        .iter()
        .map(|r| extract_raw_ts(&r.timestamp))
        .collect();
    let ts_unit = infer_relative_timestamp_unit(&raw_timestamps, start_time, duration_seconds);

    let mut runs = Vec::with_capacity(raw_runs.len());
    for (idx, (r, raw_ts)) in raw_runs.into_iter().zip(raw_timestamps).enumerate() {
        let Some(team_id) = value_to_id(&r.team_id) else {
            continue;
        };
        let Some(problem_index) = resolve_xcpcio_problem_index(&r.problem_id, &meta) else {
            continue;
        };
        let timestamp_seconds =
            normalize_run_timestamp_with_unit(raw_ts, start_time, duration_seconds, ts_unit);
        let status = parse_xcpcio_status(&r.status);
        let run_id = r
            .submission_id
            .as_ref()
            .or(r.run_id.as_ref())
            .or(r.id.as_ref())
            .and_then(value_to_id)
            .unwrap_or_else(|| format!("run-{idx}"));

        runs.push(BoardRun {
            run_id,
            team_id,
            problem_index,
            timestamp_seconds,
            status,
        });
    }

    // Ensure problem_count covers any problem index observed in runs.
    if let Some(max_p) = runs.iter().map(|r| r.problem_index + 1).max()
        && max_p > meta.problem_count
    {
        meta.problem_count = max_p;
        meta.ensure_problem_labels();
    }

    Ok(BoardContestData { meta, teams, runs })
}

fn parse_xcpcio_frozen(field: &XcpcioFrozenField, end_time: Option<i64>) -> Option<u64> {
    let raw = match field {
        XcpcioFrozenField::Num(n) => *n,
        XcpcioFrozenField::Float(f) => f.round() as i64,
        XcpcioFrozenField::Str(s) => {
            if let Some(secs) = parse_hms_seconds(s) {
                return Some(secs);
            }
            parse_iso_or_numeric_epoch(s)?
        }
    };
    if raw <= 0 {
        return Some(0);
    }
    let u = raw as u64;
    // Check if it's an absolute unix timestamp near end_time
    if u >= 1_000_000_000
        && let Some(et) = end_time
    {
        let abs = normalize_epoch_int(raw);
        if et >= abs && (et - abs) <= 86_400 {
            return Some((et - abs) as u64);
        }
    }
    Some(normalize_duration_u64(u))
}

fn parse_xcpcio_medals(field: &XcpcioMedalField) -> Option<BoardMedalConfig> {
    match field {
        XcpcioMedalField::Bool(false) => None,
        XcpcioMedalField::Bool(true) => Some(BoardMedalConfig::Ratio {
            gold: 0.1,
            silver: 0.2,
            bronze: 0.3,
        }),
        XcpcioMedalField::Preset(s) => match s.trim().to_ascii_lowercase().as_str() {
            "icpc" | "ccpc" | "default" => Some(BoardMedalConfig::Ratio {
                gold: 0.1,
                silver: 0.2,
                bronze: 0.3,
            }),
            _ => None,
        },
        XcpcioMedalField::Array(arr) if arr.len() >= 3 => {
            classify_medal_triple(arr[0], arr[1], arr[2])
        }
        XcpcioMedalField::Map(map) => {
            // Check `{ official: { gold, silver, bronze } }` or direct `{ gold, silver, bronze }`
            let target = map.get("official").and_then(Value::as_object).or_else(|| {
                if map.contains_key("gold") || map.contains_key("silver") {
                    None
                } else {
                    map.values().find_map(Value::as_object)
                }
            });
            if let Some(obj) = target {
                let g = obj.get("gold").and_then(Value::as_f64).unwrap_or(0.0);
                let s = obj.get("silver").and_then(Value::as_f64).unwrap_or(0.0);
                let b = obj.get("bronze").and_then(Value::as_f64).unwrap_or(0.0);
                return classify_medal_triple(g, s, b);
            }
            if map.contains_key("gold") || map.contains_key("silver") || map.contains_key("bronze")
            {
                let g = map.get("gold").and_then(Value::as_f64).unwrap_or(0.0);
                let s = map.get("silver").and_then(Value::as_f64).unwrap_or(0.0);
                let b = map.get("bronze").and_then(Value::as_f64).unwrap_or(0.0);
                return classify_medal_triple(g, s, b);
            }
            None
        }
        _ => None,
    }
}

fn classify_medal_triple(g: f64, s: f64, b: f64) -> Option<BoardMedalConfig> {
    if g <= 0.0 && s <= 0.0 && b <= 0.0 {
        return None;
    }
    if g <= 1.0 && s <= 1.0 && b <= 1.0 && (g < 1.0 || s < 1.0 || b < 1.0) {
        Some(BoardMedalConfig::Ratio {
            gold: g,
            silver: s,
            bronze: b,
        })
    } else {
        Some(BoardMedalConfig::Count {
            gold: g.round() as usize,
            silver: s.round() as usize,
            bronze: b.round() as usize,
        })
    }
}

fn normalize_xcpcio_team(fallback_id: Option<String>, entry: XcpcioTeamEntry) -> BoardTeam {
    let team_id = entry
        .team_id
        .as_ref()
        .or(entry.id.as_ref())
        .and_then(value_to_id)
        .or(fallback_id)
        .unwrap_or_default();
    let name = entry
        .name
        .map(FlexString::into_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| team_id.clone());
    let organization = entry
        .organization
        .map(FlexString::into_string)
        .filter(|s| !s.is_empty());
    let members = match entry.members {
        Some(XcpcioMembersField::List(v)) => v
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        Some(XcpcioMembersField::Single(s)) => s
            .split([',', '、', ';'])
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect(),
        Some(XcpcioMembersField::Objects(v)) => v
            .into_iter()
            .filter_map(|p| p.name.map(FlexString::into_string))
            .filter(|s| !s.is_empty())
            .collect(),
        None => Vec::new(),
    };

    let mut groups: Vec<String> = match entry.group {
        Some(XcpcioGroupField::List(v)) => v,
        Some(XcpcioGroupField::Single(s)) => vec![s],
        None => Vec::new(),
    };
    let truthy = |v: &Option<Value>| -> bool {
        match v {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
            Some(Value::String(s)) => {
                matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes")
            }
            _ => false,
        }
    };
    let falsy = |v: &Option<Value>| -> bool {
        match v {
            Some(Value::Bool(b)) => !*b,
            Some(Value::Number(n)) => n.as_i64().is_some_and(|i| i == 0),
            Some(Value::String(s)) => {
                matches!(s.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no")
            }
            _ => false,
        }
    };
    if truthy(&entry.official) && !groups.iter().any(|g| g.eq_ignore_ascii_case("official")) {
        groups.push("official".to_string());
    }
    if (truthy(&entry.unofficial) || falsy(&entry.official))
        && !groups.iter().any(|g| g.eq_ignore_ascii_case("unofficial"))
    {
        groups.push("unofficial".to_string());
    }
    if truthy(&entry.girl) && !groups.iter().any(|g| g.eq_ignore_ascii_case("girl")) {
        groups.push("girl".to_string());
    }

    BoardTeam {
        team_id,
        name,
        organization,
        members,
        groups,
    }
}

fn resolve_xcpcio_problem_index(val: &Value, meta: &BoardContestMeta) -> Option<usize> {
    match val {
        Value::Number(n) => n.as_u64().map(|u| u as usize),
        Value::String(s) => meta.resolve_problem_index(s).or_else(|| {
            let trimmed = s.trim();
            if trimmed.len() == 1 {
                let b = trimmed.as_bytes()[0].to_ascii_uppercase();
                if b.is_ascii_uppercase() {
                    return Some((b - b'A') as usize);
                }
            }
            trimmed.parse::<usize>().ok()
        }),
        _ => None,
    }
}

fn parse_xcpcio_status(val: &Value) -> BoardRunStatus {
    match val {
        Value::String(s) => BoardRunStatus::parse_lenient(s),
        Value::Object(map) => map
            .get("status")
            .or_else(|| map.get("result"))
            .and_then(Value::as_str)
            .map(BoardRunStatus::parse_lenient)
            .unwrap_or(BoardRunStatus::Rejected),
        _ => BoardRunStatus::Rejected,
    }
}

/// Fetch a single XCPCIO contest (`config.json`, `team.json`, `run.json`) from a remote HTTPS base URL.
pub fn fetch_xcpcio_contest_remote(
    fetcher: &dyn Fetcher,
    contest_base_url: &str,
    source_id: &str,
    contest_key: &str,
) -> Result<BoardContestData> {
    let base = validate_source_url(contest_base_url)?;
    let base_str = base.as_str().trim_end_matches('/');
    let config_url = format!("{base_str}/config.json");
    let team_url = format!("{base_str}/team.json");
    let run_url = format!("{base_str}/run.json");
    let endpoints = [
        (config_url.as_str(), true),
        (team_url.as_str(), true),
        (run_url.as_str(), true),
    ];
    let mut fetched = fetch_endpoints_bounded(fetcher, &endpoints, MAX_BOARD_FETCH_CONCURRENCY)?;
    let run_bytes = fetched.pop().flatten().unwrap_or_default();
    let team_bytes = fetched.pop().flatten().unwrap_or_default();
    let config_bytes = fetched.pop().flatten().unwrap_or_default();
    let mut data = parse_xcpcio_contest(
        &config_bytes,
        &team_bytes,
        &run_bytes,
        source_id,
        contest_key,
    )?;
    data.meta.data_url = Some(base_str.to_string());
    Ok(data)
}

// ============================================================================
// 3. CLICS Contest API (DOMjudge /api/v4 + Local Contest Package / NDJSON)
// ============================================================================

#[derive(Debug, Deserialize)]
struct ClicsContest {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    formal_name: Option<String>,
    #[serde(default)]
    start_time: Option<Value>,
    #[serde(default)]
    duration: Option<FlexTimeValue>,
    #[serde(default)]
    scoreboard_freeze_duration: Option<FlexTimeValue>,
    #[serde(default)]
    penalty_time: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct ClicsProblem {
    id: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    ordinal: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct ClicsGroup {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    hidden: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct ClicsOrganization {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    formal_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ClicsTeam {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    organization_id: Option<String>,
    #[serde(default)]
    group_ids: Vec<String>,
    #[serde(default)]
    hidden: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct ClicsSubmission {
    id: String,
    team_id: String,
    problem_id: String,
    #[serde(default)]
    contest_time: Option<String>,
    #[serde(default)]
    time: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct ClicsJudgement {
    #[serde(default)]
    id: Option<String>,
    submission_id: String,
    #[serde(default)]
    judgement_type_id: Option<String>,
    #[serde(default)]
    valid: Option<bool>,
    #[serde(default)]
    start_time: Option<Value>,
    #[serde(default)]
    start_contest_time: Option<String>,
    #[serde(default)]
    end_time: Option<Value>,
    #[serde(default)]
    end_contest_time: Option<String>,
}

/// Parse CLICS `GET /api/v4/contests` JSON list into indexed `BoardContestMeta` entries.
pub fn parse_clics_contests_list(
    bytes: &[u8],
    source_id: &str,
    api_base_url: Option<&str>,
) -> Result<Vec<BoardContestMeta>> {
    check_payload_size(bytes.len(), MAX_BOARD_BYTES)?;
    let contests: Vec<ClicsContest> = serde_json::from_slice(bytes)
        .map_err(|e| InfoError::Parse(format!("invalid CLICS contests list: {e}")))?;

    let base = api_base_url.map(|u| u.trim_end_matches('/'));
    let mut out = Vec::with_capacity(contests.len());
    for c in contests {
        let mut meta = clics_contest_to_meta(&c, source_id);
        if let Some(b) = base {
            meta.data_url = Some(format!("{b}/contests/{}", c.id));
        }
        out.push(meta);
    }
    Ok(out)
}

fn clics_contest_to_meta(c: &ClicsContest, source_id: &str) -> BoardContestMeta {
    let title = c
        .formal_name
        .as_deref()
        .or(c.name.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&c.id)
        .to_string();
    let start_time = c.start_time.as_ref().and_then(normalize_epoch_seconds);
    let duration_seconds = c
        .duration
        .as_ref()
        .and_then(|d| parse_duration_seconds(d, false))
        .filter(|&d| d > 0)
        .unwrap_or(DEFAULT_BOARD_DURATION_SECONDS);
    let frozen_seconds = c
        .scoreboard_freeze_duration
        .as_ref()
        .and_then(|d| parse_duration_seconds(d, false))
        .unwrap_or(DEFAULT_BOARD_FROZEN_SECONDS);
    let penalty_minutes = c
        .penalty_time
        .filter(|&p| p > 0)
        .unwrap_or(DEFAULT_BOARD_PENALTY_MINUTES);

    BoardContestMeta {
        id: format!("{source_id}::{}", c.id),
        source_id: source_id.to_string(),
        title: title.clone(),
        year: infer_year(start_time, &title, &c.id),
        group: Vec::new(),
        short_title: None,
        index_order: None,
        start_time,
        duration_seconds,
        frozen_seconds,
        problem_count: 0,
        problem_labels: Vec::new(),
        penalty_minutes,
        medals: None,
        groups: BTreeMap::new(),
        data_url: None,
        extra: BTreeMap::new(),
    }
}

fn is_clics_unofficial_group_name(name: &str) -> bool {
    let l = name.trim().to_ascii_lowercase();
    l.contains("observer")
        || l.contains("unofficial")
        || l == "star"
        || l.contains("打星")
        || l.contains("非正式")
}

fn clics_judgement_timestamp_ms(j: &ClicsJudgement) -> Option<i64> {
    let parse_iso_ms = |val: &Value| -> Option<i64> {
        match val {
            Value::Number(n) => n.as_i64().map(|v| {
                if v.abs() >= 1_000_000_000_000 {
                    v
                } else {
                    v.saturating_mul(1_000)
                }
            }),
            Value::String(s) => {
                let trimmed = s.trim();
                if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
                    return Some(dt.timestamp_millis());
                }
                parse_iso_or_numeric_epoch(trimmed).map(|sec| sec.saturating_mul(1_000))
            }
            _ => None,
        }
    };
    let parse_hms_ms = |raw: &str| -> Option<i64> {
        let trimmed = raw.trim();
        let neg = trimmed.starts_with('-');
        let body = trimmed.strip_prefix('-').unwrap_or(trimmed);
        let parts: Vec<&str> = body.split(':').collect();
        let secs = match parts.len() {
            3 => {
                let h: f64 = parts[0].trim().parse().ok()?;
                let m: f64 = parts[1].trim().parse().ok()?;
                let s: f64 = parts[2].trim().parse().ok()?;
                h * 3600.0 + m * 60.0 + s
            }
            2 => {
                let m: f64 = parts[0].trim().parse().ok()?;
                let s: f64 = parts[1].trim().parse().ok()?;
                m * 60.0 + s
            }
            _ => return None,
        };
        let ms = (secs * 1000.0).round() as i64;
        Some(if neg { -ms } else { ms })
    };

    j.start_time
        .as_ref()
        .and_then(parse_iso_ms)
        .or_else(|| j.end_time.as_ref().and_then(parse_iso_ms))
        .or_else(|| j.start_contest_time.as_deref().and_then(parse_hms_ms))
        .or_else(|| j.end_contest_time.as_deref().and_then(parse_hms_ms))
}

fn clics_judgement_numeric_id(j: &ClicsJudgement) -> Option<u64> {
    j.id.as_deref().and_then(|s| s.trim().parse::<u64>().ok())
}

#[allow(clippy::too_many_arguments)]
fn assemble_clics_contest(
    contest: ClicsContest,
    mut problems: Vec<ClicsProblem>,
    groups: Vec<ClicsGroup>,
    organizations: Vec<ClicsOrganization>,
    teams_raw: Vec<ClicsTeam>,
    submissions: Vec<ClicsSubmission>,
    judgements: Vec<ClicsJudgement>,
    source_id: &str,
    preserve_judgement_order: bool,
) -> BoardContestData {
    let mut meta = clics_contest_to_meta(&contest, source_id);

    problems.sort_by_key(|p| p.ordinal.unwrap_or(usize::MAX));
    let mut prob_id_to_idx: HashMap<String, usize> = HashMap::new();
    let mut labels = Vec::with_capacity(problems.len());
    for (idx, p) in problems.into_iter().enumerate() {
        let label = p
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| default_problem_label(idx));
        prob_id_to_idx.insert(p.id, idx);
        labels.push(label);
    }
    meta.problem_count = labels.len();
    meta.problem_labels = labels;
    meta.ensure_problem_labels();

    let mut group_info: HashMap<String, (String, bool)> = HashMap::with_capacity(groups.len());
    for g in groups {
        let label = g
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| g.id.clone());
        let is_hidden = g.hidden == Some(true);
        meta.groups.insert(g.id.clone(), label.clone());
        group_info.insert(g.id, (label, is_hidden));
    }

    let org_map: HashMap<String, String> = organizations
        .into_iter()
        .map(|o| {
            let name = o.formal_name.or(o.name).unwrap_or_else(|| o.id.clone());
            (o.id, name)
        })
        .collect();

    let teams: Vec<BoardTeam> = teams_raw
        .into_iter()
        .map(|t| {
            let name = t
                .display_name
                .or(t.name)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| t.id.clone());
            let organization = t
                .organization_id
                .as_ref()
                .and_then(|oid| org_map.get(oid).cloned());
            let mut resolved_groups: Vec<String> = Vec::with_capacity(t.group_ids.len() + 1);
            let mut is_unofficial = t.hidden == Some(true);
            for gid in t.group_ids {
                if let Some((label, hidden)) = group_info.get(&gid) {
                    if *hidden || is_clics_unofficial_group_name(label) {
                        is_unofficial = true;
                    }
                    if !resolved_groups
                        .iter()
                        .any(|g| g.eq_ignore_ascii_case(label))
                    {
                        resolved_groups.push(label.clone());
                    }
                } else {
                    if is_clics_unofficial_group_name(&gid) {
                        is_unofficial = true;
                    }
                    if !resolved_groups.iter().any(|g| g.eq_ignore_ascii_case(&gid)) {
                        resolved_groups.push(gid);
                    }
                }
            }
            if is_unofficial {
                resolved_groups.retain(|g| {
                    let l = g.trim().to_ascii_lowercase();
                    l != "official" && l != "正式" && l != "正式队伍"
                });
                if !resolved_groups
                    .iter()
                    .any(|g| g.eq_ignore_ascii_case("unofficial"))
                {
                    resolved_groups.push("unofficial".to_string());
                }
            }
            BoardTeam {
                team_id: t.id,
                name,
                organization,
                members: Vec::new(),
                groups: resolved_groups,
            }
        })
        .collect();

    // Map submission_id -> latest valid judgement status.
    // Event-feed judgements already arrive in chronological order; REST judgements
    // are ordered by timestamp, then numeric judgement ID, then original slice order.
    let ordered_judgements: Vec<ClicsJudgement> = if preserve_judgement_order {
        judgements
    } else {
        let mut indexed: Vec<(usize, ClicsJudgement)> =
            judgements.into_iter().enumerate().collect();
        indexed.sort_by_key(|(idx, j)| {
            (
                clics_judgement_timestamp_ms(j),
                clics_judgement_numeric_id(j),
                *idx,
            )
        });
        indexed.into_iter().map(|(_, j)| j).collect()
    };

    let mut judgement_by_sub: HashMap<String, BoardRunStatus> = HashMap::new();
    for j in ordered_judgements {
        if j.valid == Some(false) {
            continue;
        }
        let status = j
            .judgement_type_id
            .as_deref()
            .map(BoardRunStatus::parse_lenient)
            .unwrap_or(BoardRunStatus::Pending);
        let _ = j.id;
        judgement_by_sub.insert(j.submission_id, status);
    }

    let mut runs = Vec::with_capacity(submissions.len());
    for s in submissions {
        let Some(&problem_index) = prob_id_to_idx.get(&s.problem_id) else {
            continue;
        };
        let timestamp_seconds = s
            .contest_time
            .as_deref()
            .and_then(parse_hms_seconds)
            .or_else(|| {
                let abs = s.time.as_ref().and_then(normalize_epoch_seconds)?;
                meta.start_time.map(|st| (abs - st).max(0) as u64)
            })
            .unwrap_or(0);
        let status = judgement_by_sub
            .get(&s.id)
            .copied()
            .unwrap_or(BoardRunStatus::Pending);

        runs.push(BoardRun {
            run_id: s.id,
            team_id: s.team_id,
            problem_index,
            timestamp_seconds,
            status,
        });
    }

    runs.sort_by_key(|r| r.timestamp_seconds);
    BoardContestData { meta, teams, runs }
}

/// Parse CLICS Contest Package from individual JSON payloads.
#[allow(clippy::too_many_arguments)]
pub fn parse_clics_contest_json(
    contest_bytes: &[u8],
    problems_bytes: &[u8],
    groups_bytes: Option<&[u8]>,
    orgs_bytes: Option<&[u8]>,
    teams_bytes: &[u8],
    submissions_bytes: &[u8],
    judgements_bytes: Option<&[u8]>,
    source_id: &str,
) -> Result<BoardContestData> {
    check_payload_size(contest_bytes.len(), MAX_BOARD_BYTES)?;
    check_payload_size(problems_bytes.len(), MAX_BOARD_BYTES)?;
    check_payload_size(teams_bytes.len(), MAX_BOARD_BYTES)?;
    check_payload_size(submissions_bytes.len(), MAX_BOARD_BYTES)?;

    let contest: ClicsContest = serde_json::from_slice(contest_bytes)
        .map_err(|e| InfoError::Parse(format!("invalid CLICS contest.json: {e}")))?;
    let problems: Vec<ClicsProblem> = serde_json::from_slice(problems_bytes)
        .map_err(|e| InfoError::Parse(format!("invalid CLICS problems.json: {e}")))?;
    let groups: Vec<ClicsGroup> = match groups_bytes {
        Some(b) => serde_json::from_slice(b).unwrap_or_default(),
        None => Vec::new(),
    };
    let orgs: Vec<ClicsOrganization> = match orgs_bytes {
        Some(b) => serde_json::from_slice(b).unwrap_or_default(),
        None => Vec::new(),
    };
    let teams: Vec<ClicsTeam> = serde_json::from_slice(teams_bytes)
        .map_err(|e| InfoError::Parse(format!("invalid CLICS teams.json: {e}")))?;
    let submissions: Vec<ClicsSubmission> = serde_json::from_slice(submissions_bytes)
        .map_err(|e| InfoError::Parse(format!("invalid CLICS submissions.json: {e}")))?;
    let judgements: Vec<ClicsJudgement> = match judgements_bytes {
        Some(b) => serde_json::from_slice(b).unwrap_or_default(),
        None => Vec::new(),
    };

    Ok(assemble_clics_contest(
        contest,
        problems,
        groups,
        orgs,
        teams,
        submissions,
        judgements,
        source_id,
        false,
    ))
}

/// Parse a CLICS NDJSON `event-feed` into unified `BoardContestData`.
pub fn parse_clics_event_feed(bytes: &[u8], source_id: &str) -> Result<BoardContestData> {
    check_payload_size(bytes.len(), MAX_BOARD_BYTES)?;
    let text = std::str::from_utf8(bytes)
        .map_err(|e| InfoError::Parse(format!("invalid UTF-8 in CLICS event-feed: {e}")))?;

    let mut contest: Option<ClicsContest> = None;
    let mut problems: BTreeMap<String, ClicsProblem> = BTreeMap::new();
    let mut groups: BTreeMap<String, ClicsGroup> = BTreeMap::new();
    let mut orgs: BTreeMap<String, ClicsOrganization> = BTreeMap::new();
    let mut teams: BTreeMap<String, ClicsTeam> = BTreeMap::new();
    let mut submissions: BTreeMap<String, ClicsSubmission> = BTreeMap::new();
    let mut judgements: HashMap<String, (usize, ClicsJudgement)> = HashMap::new();
    let mut judgement_seq: usize = 0;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(ev) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(ev_type) = ev.get("type").and_then(Value::as_str) else {
            continue;
        };
        let is_delete = ev
            .get("op")
            .and_then(Value::as_str)
            .is_some_and(|op| op.eq_ignore_ascii_case("delete"))
            || ev.get("data").is_some_and(Value::is_null);
        let ev_id = ev
            .get("id")
            .and_then(value_to_id)
            .or_else(|| ev.pointer("/data/id").and_then(value_to_id))
            .unwrap_or_default();

        if is_delete {
            match ev_type {
                "problems" => {
                    problems.remove(&ev_id);
                }
                "groups" => {
                    groups.remove(&ev_id);
                }
                "organizations" => {
                    orgs.remove(&ev_id);
                }
                "teams" => {
                    teams.remove(&ev_id);
                }
                "submissions" => {
                    submissions.remove(&ev_id);
                }
                "judgements" => {
                    judgements.remove(&ev_id);
                }
                _ => {}
            }
            continue;
        }

        let Some(data) = ev.get("data") else {
            continue;
        };

        match ev_type {
            "contest" | "contests" => {
                if let Ok(c) = serde_json::from_value::<ClicsContest>(data.clone()) {
                    contest = Some(c);
                }
            }
            "problems" => {
                if let Ok(p) = serde_json::from_value::<ClicsProblem>(data.clone()) {
                    problems.insert(p.id.clone(), p);
                }
            }
            "groups" => {
                if let Ok(g) = serde_json::from_value::<ClicsGroup>(data.clone()) {
                    groups.insert(g.id.clone(), g);
                }
            }
            "organizations" => {
                if let Ok(o) = serde_json::from_value::<ClicsOrganization>(data.clone()) {
                    orgs.insert(o.id.clone(), o);
                }
            }
            "teams" => {
                if let Ok(t) = serde_json::from_value::<ClicsTeam>(data.clone()) {
                    teams.insert(t.id.clone(), t);
                }
            }
            "submissions" => {
                if let Ok(s) = serde_json::from_value::<ClicsSubmission>(data.clone()) {
                    submissions.insert(s.id.clone(), s);
                }
            }
            "judgements" => {
                if let Ok(j) = serde_json::from_value::<ClicsJudgement>(data.clone()) {
                    let key =
                        j.id.clone()
                            .filter(|s| !s.is_empty())
                            .or_else(|| (!ev_id.is_empty()).then(|| ev_id.clone()))
                            .unwrap_or_else(|| j.submission_id.clone());
                    judgement_seq += 1;
                    judgements.insert(key, (judgement_seq, j));
                }
            }
            _ => {}
        }
    }

    let contest = contest.ok_or_else(|| {
        InfoError::Parse("CLICS event-feed missing 'contest' / 'contests' event".to_string())
    })?;

    let mut ordered_judgements: Vec<(usize, ClicsJudgement)> = judgements.into_values().collect();
    ordered_judgements.sort_by_key(|(seq, _)| *seq);
    let judgements: Vec<ClicsJudgement> = ordered_judgements.into_iter().map(|(_, j)| j).collect();

    Ok(assemble_clics_contest(
        contest,
        problems.into_values().collect(),
        groups.into_values().collect(),
        orgs.into_values().collect(),
        teams.into_values().collect(),
        submissions.into_values().collect(),
        judgements,
        source_id,
        true,
    ))
}

/// Default bounded worker concurrency for multi-endpoint remote board fetches.
const MAX_BOARD_FETCH_CONCURRENCY: usize = crate::service::MAX_SYNC_CONCURRENCY;

/// Fetch a single CLICS contest via DOMjudge `/api/v4/contests/{id}` REST endpoints.
pub fn fetch_clics_contest_remote(
    fetcher: &dyn Fetcher,
    contest_api_url: &str,
    source_id: &str,
) -> Result<BoardContestData> {
    let base = validate_source_url(contest_api_url)?;
    let base_str = base.as_str().trim_end_matches('/');

    let problems_url = format!("{base_str}/problems");
    let groups_url = format!("{base_str}/groups");
    let orgs_url = format!("{base_str}/organizations");
    let teams_url = format!("{base_str}/teams");
    let submissions_url = format!("{base_str}/submissions");
    let judgements_url = format!("{base_str}/judgements");

    let endpoints = [
        (base_str, true),
        (problems_url.as_str(), true),
        (groups_url.as_str(), false),
        (orgs_url.as_str(), false),
        (teams_url.as_str(), true),
        (submissions_url.as_str(), true),
        (judgements_url.as_str(), false),
    ];

    let mut fetched = fetch_endpoints_bounded(fetcher, &endpoints, MAX_BOARD_FETCH_CONCURRENCY)?;
    let judgements_bytes = fetched.pop().flatten();
    let submissions_bytes = fetched.pop().flatten().unwrap_or_default();
    let teams_bytes = fetched.pop().flatten().unwrap_or_default();
    let orgs_bytes = fetched.pop().flatten();
    let groups_bytes = fetched.pop().flatten();
    let problems_bytes = fetched.pop().flatten().unwrap_or_default();
    let contest_bytes = fetched.pop().flatten().unwrap_or_default();

    let mut data = parse_clics_contest_json(
        &contest_bytes,
        &problems_bytes,
        groups_bytes.as_deref(),
        orgs_bytes.as_deref(),
        &teams_bytes,
        &submissions_bytes,
        judgements_bytes.as_deref(),
        source_id,
    )?;
    data.meta.data_url = Some(base_str.to_string());
    Ok(data)
}

/// Fetch `(url, required)` endpoints in bounded `std::thread::scope` waves while preserving
/// original endpoint order and deterministic error precedence for required endpoints.
fn fetch_endpoints_bounded(
    fetcher: &dyn Fetcher,
    endpoints: &[(&str, bool)],
    max_concurrency: usize,
) -> Result<Vec<Option<Vec<u8>>>> {
    let chunk_size = max_concurrency.max(1);
    let mut results = Vec::with_capacity(endpoints.len());

    for chunk in endpoints.chunks(chunk_size) {
        let wave: Vec<(bool, Result<Vec<u8>>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|&(url, required)| {
                    scope.spawn(move || (required, fetch_required_bytes(fetcher, url)))
                })
                .collect();
            handles
                .into_iter()
                .zip(chunk.iter())
                .map(|(handle, &(url, required))| {
                    handle.join().unwrap_or_else(|_| {
                        (
                            required,
                            Err(InfoError::Http(format!(
                                "board fetch worker thread panicked for {url}"
                            ))),
                        )
                    })
                })
                .collect()
        });

        for (required, outcome) in wave {
            match outcome {
                Ok(bytes) => results.push(Some(bytes)),
                Err(err) if required => return Err(err),
                Err(_) => results.push(None),
            }
        }
    }

    Ok(results)
}

fn fetch_required_bytes(fetcher: &dyn Fetcher, url: &str) -> Result<Vec<u8>> {
    let opts = FetchOptions {
        etag: None,
        last_modified: None,
        max_bytes: MAX_BOARD_BYTES,
    };
    match fetcher.fetch(url, &opts)? {
        FetchOutcome::Ok { body, .. } => Ok(body),
        FetchOutcome::NotModified { .. } => Err(InfoError::Http(format!(
            "unexpected 304 Not Modified without conditional headers for {url}"
        ))),
    }
}

// ============================================================================
// 4. Local Import (Auto-detect .srk.json, XCPCIO dir/ZIP, CLICS dir/ZIP)
// ============================================================================

/// Import a local board file (`.srk.json`, `.zip`) or directory (XCPCIO or CLICS Contest Package).
///
/// Enforces strict Zip Slip protection and decompression size caps for ZIP archives.
pub fn import_local_board_from_path(path: &Path, source_id: &str) -> Result<BoardContestData> {
    if !path.exists() {
        return Err(InfoError::NotFound(format!(
            "board path does not exist: {}",
            path.display()
        )));
    }

    let key_hint = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim_end_matches(".srk"))
        .filter(|s| !s.is_empty())
        .unwrap_or("local-contest");

    if path.is_file() {
        let lower_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if lower_name.ends_with(".zip") {
            return import_local_board_zip(path, source_id, key_hint);
        }
        let bytes = read_file_capped(path, MAX_BOARD_BYTES)?;
        if lower_name.ends_with(".ndjson") {
            return parse_clics_event_feed(&bytes, source_id);
        }
        return parse_srk_bytes(&bytes, source_id, Some(key_hint));
    }

    if path.is_dir() {
        return import_local_board_dir(path, source_id, key_hint);
    }

    Err(InfoError::Validation(format!(
        "unsupported board path: {}",
        path.display()
    )))
}

fn read_file_capped(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let meta = fs::metadata(path)?;
    if meta.len() as usize > limit {
        return Err(InfoError::PayloadTooLarge {
            limit,
            actual: meta.len() as usize,
        });
    }
    let bytes = fs::read(path)?;
    check_payload_size(bytes.len(), limit)?;
    Ok(bytes)
}

fn import_local_board_dir(dir: &Path, source_id: &str, key_hint: &str) -> Result<BoardContestData> {
    // 1. XCPCIO directory: config.json + team.json + run.json
    let cfg = dir.join("config.json");
    let team = dir.join("team.json");
    let run = dir.join("run.json");
    if cfg.is_file() && team.is_file() && run.is_file() {
        let cfg_b = read_file_capped(&cfg, MAX_BOARD_BYTES)?;
        let team_b = read_file_capped(&team, MAX_BOARD_BYTES)?;
        let run_b = read_file_capped(&run, MAX_BOARD_BYTES)?;
        return parse_xcpcio_contest(&cfg_b, &team_b, &run_b, source_id, key_hint);
    }

    // 2. CLICS Contest Package directory (JSON files or event-feed.ndjson)
    let contest = dir.join("contest.json");
    let problems = dir.join("problems.json");
    let teams = dir.join("teams.json");
    let submissions = dir.join("submissions.json");
    if contest.is_file() && problems.is_file() && teams.is_file() && submissions.is_file() {
        let contest_b = read_file_capped(&contest, MAX_BOARD_BYTES)?;
        let problems_b = read_file_capped(&problems, MAX_BOARD_BYTES)?;
        let groups_b = dir
            .join("groups.json")
            .is_file()
            .then(|| read_file_capped(&dir.join("groups.json"), MAX_BOARD_BYTES))
            .transpose()?;
        let orgs_b = dir
            .join("organizations.json")
            .is_file()
            .then(|| read_file_capped(&dir.join("organizations.json"), MAX_BOARD_BYTES))
            .transpose()?;
        let teams_b = read_file_capped(&teams, MAX_BOARD_BYTES)?;
        let subs_b = read_file_capped(&submissions, MAX_BOARD_BYTES)?;
        let judge_b = dir
            .join("judgements.json")
            .is_file()
            .then(|| read_file_capped(&dir.join("judgements.json"), MAX_BOARD_BYTES))
            .transpose()?;
        return parse_clics_contest_json(
            &contest_b,
            &problems_b,
            groups_b.as_deref(),
            orgs_b.as_deref(),
            &teams_b,
            &subs_b,
            judge_b.as_deref(),
            source_id,
        );
    }

    for feed_name in ["event-feed.ndjson", "event-feed.json"] {
        let feed_path = dir.join(feed_name);
        if feed_path.is_file() {
            let bytes = read_file_capped(&feed_path, MAX_BOARD_BYTES)?;
            return parse_clics_event_feed(&bytes, source_id);
        }
    }

    // 3. Single .srk.json inside directory
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        if p.is_file()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().ends_with(".srk.json"))
        {
            let bytes = read_file_capped(&p, MAX_BOARD_BYTES)?;
            return parse_srk_bytes(&bytes, source_id, Some(key_hint));
        }
    }

    Err(InfoError::Parse(format!(
        "unrecognized board directory layout in '{}': expected XCPCIO (config/team/run.json), CLICS (contest/problems/teams/submissions.json or event-feed.ndjson), or .srk.json",
        dir.display()
    )))
}

fn import_local_board_zip(
    zip_path: &Path,
    source_id: &str,
    key_hint: &str,
) -> Result<BoardContestData> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| InfoError::Parse(format!("invalid ZIP archive: {e}")))?;

    if archive.len() > MAX_BOARD_ZIP_ENTRIES {
        return Err(InfoError::Validation(format!(
            "ZIP archive has too many entries ({} > {})",
            archive.len(),
            MAX_BOARD_ZIP_ENTRIES
        )));
    }

    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    let mut total_uncompressed: usize = 0;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| InfoError::Parse(format!("failed to read ZIP entry {i}: {e}")))?;

        let raw_name = entry.name().to_string();
        // Strict Zip Slip protection: reject absolute paths, backslashes, or `..` traversal
        if raw_name.starts_with('/')
            || raw_name.starts_with('\\')
            || raw_name.contains("..")
            || entry.enclosed_name().is_none()
        {
            return Err(InfoError::Validation(format!(
                "ZIP archive contains unsafe path (Zip Slip rejected): '{raw_name}'"
            )));
        }

        if entry.is_dir() {
            continue;
        }

        let remaining = MAX_BOARD_ZIP_UNCOMPRESSED_BYTES.saturating_sub(total_uncompressed);
        let file_cap = remaining.min(MAX_BOARD_BYTES);
        let mut buf = Vec::new();
        entry
            .by_ref()
            .take((file_cap + 1) as u64)
            .read_to_end(&mut buf)?;

        if buf.len() > MAX_BOARD_BYTES {
            return Err(InfoError::PayloadTooLarge {
                limit: MAX_BOARD_BYTES,
                actual: buf.len(),
            });
        }
        total_uncompressed = total_uncompressed.saturating_add(buf.len());
        if total_uncompressed > MAX_BOARD_ZIP_UNCOMPRESSED_BYTES {
            return Err(InfoError::PayloadTooLarge {
                limit: MAX_BOARD_ZIP_UNCOMPRESSED_BYTES,
                actual: total_uncompressed,
            });
        }

        // Normalize path: strip optional leading single wrapper directory
        let clean = raw_name.trim_start_matches("./").to_string();
        let basename = Path::new(&clean)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&clean)
            .to_ascii_lowercase();
        files.insert(basename, buf);
    }

    // 1. XCPCIO inside ZIP
    if let (Some(cfg), Some(team), Some(run)) = (
        files.get("config.json"),
        files.get("team.json"),
        files.get("run.json"),
    ) {
        return parse_xcpcio_contest(cfg, team, run, source_id, key_hint);
    }

    // 2. CLICS JSON package inside ZIP
    if let (Some(contest), Some(problems), Some(teams), Some(submissions)) = (
        files.get("contest.json"),
        files.get("problems.json"),
        files.get("teams.json"),
        files.get("submissions.json"),
    ) {
        return parse_clics_contest_json(
            contest,
            problems,
            files.get("groups.json").map(Vec::as_slice),
            files.get("organizations.json").map(Vec::as_slice),
            teams,
            submissions,
            files.get("judgements.json").map(Vec::as_slice),
            source_id,
        );
    }

    // 3. CLICS NDJSON event-feed inside ZIP
    if let Some(feed) = files
        .get("event-feed.ndjson")
        .or_else(|| files.get("event-feed.json"))
    {
        return parse_clics_event_feed(feed, source_id);
    }

    // 4. RankLand .srk.json inside ZIP
    if let Some((_, srk_bytes)) = files.iter().find(|(name, _)| name.ends_with(".srk.json")) {
        return parse_srk_bytes(srk_bytes, source_id, Some(key_hint));
    }

    Err(InfoError::Parse(format!(
        "unrecognized board ZIP layout in '{}': expected XCPCIO, CLICS, or .srk.json",
        zip_path.display()
    )))
}

//! Phase 11B: Personal practice problem directory layout, grouping rules, skeleton templates,
//! and Competitive Companion local ingestion.
//!
//! Layout (`docs/specs/phase-11-practice-companion-and-ai-coach.md` §3 & §4.1):
//!
//! ```text
//! practice/
//! ├── cf/1999/A/
//! │   ├── meta.toml     # Title, source URL, limits, checker, problem_key, elapsed_seconds
//! │   ├── main.cpp      # Generated from skeleton template (never overwritten once present)
//! │   ├── samples/      # 01.in / 01.ans ...
//! │   └── stress/       # Optional brute.cpp / gen.cpp
//! ├── atc/abc350/A/
//! ├── luogu/P1001/
//! └── vp/icpc-2025-shanghai/A/
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result, WORKSPACE_FILE, canonicalize_clean, clean_sample_text, io, write_atomic,
};

/// Metadata file marking one self-contained practice problem directory.
pub const PRACTICE_META_FILE: &str = "meta.toml";

/// Default Competitive Companion local listen port.
pub const DEFAULT_COMPANION_PORT: u16 = 10043;

/// Default time limit in milliseconds when unspecified.
pub const DEFAULT_PRACTICE_TIME_LIMIT_MS: u32 = 2000;

/// Default memory limit in megabytes when unspecified.
pub const DEFAULT_PRACTICE_MEMORY_LIMIT_MB: u32 = 256;

/// Default standard checker name.
pub const DEFAULT_PRACTICE_CHECKER: &str = "wcmp";

/// Maximum request body size accepted by the local Competitive Companion listener (16 MiB).
const MAX_COMPANION_BODY_BYTES: usize = 16 * 1024 * 1024;

/// Default pure-C++ competitive programming skeleton template.
pub const DEFAULT_PRACTICE_SKELETON: &str = r#"// {{title}}
// {{url}}
// {{platform}} / {{id}} ({{date}})

#include <bits/stdc++.h>
using namespace std;

void solve() {
    
}

int main() {
    ios::sync_with_stdio(false);
    cin.tie(nullptr);

    int t = 1;
    // cin >> t;
    while (t--) {
        solve();
    }
    return 0;
}
"#;

fn default_path_template_contest() -> String {
    "{platform}/{contest}/{index}".to_owned()
}

fn default_path_template_single() -> String {
    "{platform}/{id}".to_owned()
}

fn default_path_template_vp() -> String {
    "vp/{contest}/{index}".to_owned()
}

fn default_platform_aliases() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("codeforces".to_owned(), "cf".to_owned()),
        ("atcoder".to_owned(), "atc".to_owned()),
        ("luogu".to_owned(), "luogu".to_owned()),
        ("nowcoder".to_owned(), "nc".to_owned()),
    ])
}

fn default_skeleton() -> String {
    DEFAULT_PRACTICE_SKELETON.to_owned()
}

fn default_time_limit_ms() -> u32 {
    DEFAULT_PRACTICE_TIME_LIMIT_MS
}

fn default_memory_limit_mb() -> u32 {
    DEFAULT_PRACTICE_MEMORY_LIMIT_MB
}

fn default_checker() -> String {
    DEFAULT_PRACTICE_CHECKER.to_owned()
}

/// User-configurable practice directory layout, platform aliases, and C++ skeleton templates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PracticeConfig {
    /// Optional external practice root directory (e.g. `~/cp`, supports leading `~`).
    /// When `None`, defaults to `<workspace>/practice`.
    pub root_dir: Option<String>,
    /// Path template for contest-scoped platform problems (default `"{platform}/{contest}/{index}"`).
    pub path_template_contest: String,
    /// Path template for standalone problems (default `"{platform}/{id}"`).
    pub path_template_single: String,
    /// Path template for local virtual participation problems (default `"vp/{contest}/{index}"`).
    pub path_template_vp: String,
    /// Platform canonical name -> short directory name mapping.
    pub platform_aliases: BTreeMap<String, String>,
    /// Global default C++ skeleton template supporting `{{title}}`, `{{url}}`,
    /// `{{platform}}`, `{{id}}`, and `{{date}}`.
    pub skeleton_default: String,
    /// Per-platform C++ skeleton template overrides (keyed by platform name or alias).
    pub skeleton_by_platform: BTreeMap<String, String>,
    /// Whether the desktop Competitive Companion receiver runs (off by default).
    pub companion_enabled: bool,
    /// Ports the receiver listens on, all on `127.0.0.1` (default `[10043]`).
    pub companion_ports: Vec<u16>,
    /// What the desktop does after receiving one problem: `"notify"`, `"open"` (switch to
    /// the workbench) or `"editor"` (open `main.cpp` in the external editor).
    pub companion_action: String,
    /// External editor preset: `"vscode"`, `"cursor"`, `"nvim"`, `"clion"` or `"custom"`.
    pub editor_preset: String,
    /// Custom editor command template with `{file}` / `{dir}` placeholders (`"custom"` preset).
    pub editor_command: String,
}

impl Default for PracticeConfig {
    fn default() -> Self {
        Self {
            root_dir: None,
            path_template_contest: default_path_template_contest(),
            path_template_single: default_path_template_single(),
            path_template_vp: default_path_template_vp(),
            platform_aliases: default_platform_aliases(),
            skeleton_default: default_skeleton(),
            skeleton_by_platform: BTreeMap::new(),
            companion_enabled: false,
            companion_ports: vec![DEFAULT_COMPANION_PORT],
            companion_action: "notify".to_owned(),
            editor_preset: "vscode".to_owned(),
            editor_command: String::new(),
        }
    }
}

impl PracticeConfig {
    /// Resolves the effective practice root directory:
    /// - `root_dir` (with leading `~` expanded) when configured and non-empty;
    /// - `<workspace_root>/practice` when a workspace is open;
    /// - `./practice` otherwise.
    pub fn resolve_root_dir(&self, workspace_root: Option<&Path>) -> PathBuf {
        if let Some(raw) = self
            .root_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return expand_tilde(raw);
        }
        match workspace_root {
            Some(ws) => ws.join("practice"),
            None => PathBuf::from("practice"),
        }
    }

    /// The receiver's ports: configured ones deduplicated in order, `[10043]` when none.
    pub fn effective_companion_ports(&self) -> Vec<u16> {
        let mut out: Vec<u16> = Vec::new();
        for &p in &self.companion_ports {
            if p != 0 && !out.contains(&p) {
                out.push(p);
            }
        }
        if out.is_empty() {
            out.push(DEFAULT_COMPANION_PORT);
        }
        out
    }

    /// Maps a canonical platform name (e.g. `"codeforces"`) to its configured short directory
    /// name (e.g. `"cf"`), falling back to the lowercase platform name.
    pub fn platform_dir_name(&self, platform: &str) -> String {
        let key = platform.trim().to_ascii_lowercase();
        if let Some(alias) = self.platform_aliases.get(&key) {
            let trimmed = alias.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
        key
    }

    /// Selects the C++ skeleton template for `platform`, checking both canonical platform name
    /// and configured alias before falling back to [`Self::skeleton_default`].
    pub fn skeleton_for_platform(&self, platform: &str) -> &str {
        let canonical = platform.trim().to_ascii_lowercase();
        if let Some(tpl) = self.skeleton_by_platform.get(&canonical) {
            return tpl.as_str();
        }
        let alias = self.platform_dir_name(&canonical);
        if let Some(tpl) = self.skeleton_by_platform.get(&alias) {
            return tpl.as_str();
        }
        self.skeleton_default.as_str()
    }

    /// Renders the C++ skeleton template for `platform` with standard placeholders substituted.
    pub fn render_skeleton(
        &self,
        platform: &str,
        title: &str,
        url: &str,
        id: &str,
        date: &str,
    ) -> String {
        self.skeleton_for_platform(platform)
            .replace("{{title}}", title)
            .replace("{{url}}", url)
            .replace("{{platform}}", platform)
            .replace("{{id}}", id)
            .replace("{{date}}", date)
    }
}

/// Expands a leading `~` or `~/` (or `~\` on Windows) using `HOME` / `USERPROFILE`.
pub fn expand_tilde(raw: &str) -> PathBuf {
    let home = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        .map(PathBuf::from);
    let Some(home) = home else {
        return PathBuf::from(raw);
    };
    if raw == "~" {
        return home;
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

/// Persisted metadata stored in `<problem_dir>/meta.toml`.
///
/// Unknown fields are preserved verbatim via [`Self::extra`] on read/write round-trips.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PracticeMeta {
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub platform: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<String>,
    #[serde(default)]
    pub problem_key: String,
    #[serde(default = "default_time_limit_ms")]
    pub time_limit_ms: u32,
    #[serde(default = "default_memory_limit_mb")]
    pub memory_limit_mb: u32,
    #[serde(default = "default_checker")]
    pub checker: String,
    #[serde(default)]
    pub elapsed_seconds: u64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, toml::Value>,
}

impl Default for PracticeMeta {
    fn default() -> Self {
        Self {
            title: String::new(),
            url: None,
            platform: String::new(),
            contest: None,
            index: None,
            problem_key: String::new(),
            time_limit_ms: default_time_limit_ms(),
            memory_limit_mb: default_memory_limit_mb(),
            checker: default_checker(),
            elapsed_seconds: 0,
            created_at: String::new(),
            updated_at: String::new(),
            extra: BTreeMap::new(),
        }
    }
}

/// Reads `<problem_dir>/meta.toml`.
pub fn read_practice_meta(problem_dir: &Path) -> Result<PracticeMeta> {
    let path = problem_dir.join(PRACTICE_META_FILE);
    let text = fs::read_to_string(&path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Error::NotFound(path.display().to_string())
        } else {
            io(path.display(), e)
        }
    })?;
    toml::from_str(&text).map_err(|e| Error::Invalid {
        path: path.display().to_string(),
        message: e.to_string().trim_end().to_owned(),
    })
}

/// Atomically writes `<problem_dir>/meta.toml` (temp file + rename).
pub fn write_practice_meta(problem_dir: &Path, meta: &PracticeMeta) -> Result<()> {
    fs::create_dir_all(problem_dir).map_err(|e| io(problem_dir.display(), e))?;
    let path = problem_dir.join(PRACTICE_META_FILE);
    let mut text = toml::to_string_pretty(meta).map_err(|e| Error::Invalid {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    write_atomic(&path, text.as_bytes()).map_err(|e| io(path.display(), e))
}

/// Classification of a parsed practice target determining which path template applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PracticeTargetKind {
    Contest,
    Single,
    Vp,
}

/// Result of parsing a practice URL, short key, VP target, or custom slug.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedPracticeTarget {
    pub kind: PracticeTargetKind,
    /// Canonical platform name (e.g. `"codeforces"`, `"atcoder"`, `"luogu"`, `"nowcoder"`, `"vp"`, `"custom"`).
    pub platform: String,
    /// Contest identifier when `kind` is `Contest` or `Vp`.
    pub contest: Option<String>,
    /// Problem index within a contest (e.g. `"A"`, `"D1"`).
    pub index: Option<String>,
    /// Problem identifier (e.g. `"1999A"`, `"abc350_a"`, `"P1001"`, `"two-sum"`).
    pub id: String,
    /// Canonical cross-feature identity key (e.g. `"codeforces:1999A"`, `"atcoder:abc350_a"`,
    /// `"luogu:P1001"`, `"vp:icpc-2025-shanghai/A"`).
    pub problem_key: String,
    /// Original URL if the input was an HTTP(S) URL.
    pub url: Option<String>,
}

/// Parses an OJ problem URL, short key (`codeforces:1999A`, `cf:1999/A`, `atcoder:abc350_a`,
/// `luogu:P1001`), VP target (`vp:<contest>/<index>`), or custom slug into a normalized
/// [`ParsedPracticeTarget`].
pub fn parse_practice_target(input: &str) -> ParsedPracticeTarget {
    let trimmed = input.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return parse_url_target(trimmed);
    }

    if let Some(rest) = trimmed
        .strip_prefix("vp:")
        .or_else(|| trimmed.strip_prefix("VP:"))
    {
        return parse_vp_target(rest);
    }

    // Handle `<platform>:<rest>` short keys (avoiding Windows drive prefixes like `C:\...`).
    if let Some((raw_platform, rest)) = trimmed.split_once(':')
        && raw_platform.len() >= 2
        && raw_platform
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !rest.is_empty()
    {
        return parse_prefixed_key(raw_platform, rest);
    }

    // Plain custom slug.
    let id = trimmed.to_owned();
    ParsedPracticeTarget {
        kind: PracticeTargetKind::Single,
        platform: "custom".to_owned(),
        contest: None,
        index: None,
        problem_key: format!("custom:{id}"),
        id,
        url: None,
    }
}

fn canonical_platform_alias(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cf" | "codeforces" => "codeforces".to_owned(),
        "atc" | "at" | "atcoder" => "atcoder".to_owned(),
        "lg" | "luogu" => "luogu".to_owned(),
        "nc" | "nowcoder" => "nowcoder".to_owned(),
        other => other.to_owned(),
    }
}

fn parse_vp_target(rest: &str) -> ParsedPracticeTarget {
    let rest = rest.trim();
    if let Some((contest_raw, index_raw)) = rest.rsplit_once('/') {
        let contest = contest_raw.trim().to_owned();
        let index = index_raw.trim().to_ascii_uppercase();
        let id = format!("{contest}/{index}");
        ParsedPracticeTarget {
            kind: PracticeTargetKind::Vp,
            platform: "vp".to_owned(),
            contest: Some(contest),
            index: Some(index),
            problem_key: format!("vp:{id}"),
            id,
            url: None,
        }
    } else {
        let id = rest.to_owned();
        ParsedPracticeTarget {
            kind: PracticeTargetKind::Single,
            platform: "vp".to_owned(),
            contest: None,
            index: None,
            problem_key: format!("vp:{id}"),
            id,
            url: None,
        }
    }
}

fn parse_prefixed_key(raw_platform: &str, rest: &str) -> ParsedPracticeTarget {
    let platform = canonical_platform_alias(raw_platform);
    let rest = rest.trim();
    match platform.as_str() {
        "codeforces" => {
            if let Some((contest, index)) = split_cf_contest_and_index(rest) {
                let id = format!("{contest}{index}");
                return ParsedPracticeTarget {
                    kind: PracticeTargetKind::Contest,
                    platform,
                    contest: Some(contest),
                    index: Some(index),
                    problem_key: format!("codeforces:{id}"),
                    id,
                    url: None,
                };
            }
            ParsedPracticeTarget {
                kind: PracticeTargetKind::Single,
                platform,
                contest: None,
                index: None,
                problem_key: format!("codeforces:{rest}"),
                id: rest.to_owned(),
                url: None,
            }
        }
        "atcoder" => {
            if let Some((contest, index, id)) = split_atcoder_key(rest) {
                return ParsedPracticeTarget {
                    kind: PracticeTargetKind::Contest,
                    platform,
                    contest: Some(contest),
                    index: Some(index),
                    problem_key: format!("atcoder:{id}"),
                    id,
                    url: None,
                };
            }
            ParsedPracticeTarget {
                kind: PracticeTargetKind::Single,
                platform,
                contest: None,
                index: None,
                problem_key: format!("atcoder:{rest}"),
                id: rest.to_owned(),
                url: None,
            }
        }
        "luogu" => {
            let id = rest.to_owned();
            ParsedPracticeTarget {
                kind: PracticeTargetKind::Single,
                platform,
                contest: None,
                index: None,
                problem_key: format!("luogu:{id}"),
                id,
                url: None,
            }
        }
        "nowcoder" => {
            if let Some((contest_raw, index_raw)) = rest.split_once('/') {
                let contest = contest_raw.trim().to_owned();
                let index = index_raw.trim().to_ascii_uppercase();
                let id = format!("{contest}/{index}");
                return ParsedPracticeTarget {
                    kind: PracticeTargetKind::Contest,
                    platform,
                    contest: Some(contest),
                    index: Some(index),
                    problem_key: format!("nowcoder:{id}"),
                    id,
                    url: None,
                };
            }
            ParsedPracticeTarget {
                kind: PracticeTargetKind::Single,
                platform,
                contest: None,
                index: None,
                problem_key: format!("nowcoder:{rest}"),
                id: rest.to_owned(),
                url: None,
            }
        }
        _ => {
            if platform != "custom"
                && let Some((contest_raw, index_raw)) = rest.split_once('/')
            {
                let contest = contest_raw.trim().to_owned();
                let index = index_raw.trim().to_owned();
                let id = format!("{contest}/{index}");
                return ParsedPracticeTarget {
                    kind: PracticeTargetKind::Contest,
                    problem_key: format!("{platform}:{id}"),
                    platform,
                    contest: Some(contest),
                    index: Some(index),
                    id,
                    url: None,
                };
            }
            let id = rest.to_owned();
            ParsedPracticeTarget {
                kind: PracticeTargetKind::Single,
                problem_key: format!("{platform}:{id}"),
                platform,
                contest: None,
                index: None,
                id,
                url: None,
            }
        }
    }
}

fn split_cf_contest_and_index(raw: &str) -> Option<(String, String)> {
    if let Some((contest_raw, index_raw)) = raw.split_once('/') {
        let contest = contest_raw.trim();
        let index = index_raw.trim();
        if !contest.is_empty() && !index.is_empty() {
            return Some((contest.to_owned(), index.to_ascii_uppercase()));
        }
        return None;
    }
    let digit_end = raw.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_end == 0 || digit_end >= raw.len() {
        return None;
    }
    let contest = &raw[..digit_end];
    let index = &raw[digit_end..];
    if index.chars().all(|c| c.is_ascii_alphanumeric()) {
        Some((contest.to_owned(), index.to_ascii_uppercase()))
    } else {
        None
    }
}

fn split_atcoder_key(raw: &str) -> Option<(String, String, String)> {
    if let Some((contest_raw, index_raw)) = raw.split_once('/') {
        let contest = contest_raw.trim().to_ascii_lowercase();
        let index_lower = index_raw.trim().to_ascii_lowercase();
        if !contest.is_empty() && !index_lower.is_empty() {
            let id = format!("{contest}_{index_lower}");
            return Some((contest, index_lower.to_ascii_uppercase(), id));
        }
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    let (contest, suffix) = lower.rsplit_once('_')?;
    if contest.is_empty() || suffix.is_empty() {
        return None;
    }
    Some((contest.to_owned(), suffix.to_ascii_uppercase(), lower))
}

fn parse_url_target(raw_url: &str) -> ParsedPracticeTarget {
    let without_scheme = raw_url
        .strip_prefix("https://")
        .or_else(|| raw_url.strip_prefix("http://"))
        .unwrap_or(raw_url);
    let without_frag = without_scheme
        .split_once('#')
        .map_or(without_scheme, |(h, _)| h);
    let without_query = without_frag
        .split_once('?')
        .map_or(without_frag, |(h, _)| h);
    let (host_raw, path_raw) = without_query.split_once('/').unwrap_or((without_query, ""));
    let host = host_raw
        .split_once(':')
        .map_or(host_raw, |(h, _)| h)
        .to_ascii_lowercase();
    let segments: Vec<&str> = path_raw.split('/').filter(|s| !s.is_empty()).collect();

    // Codeforces:
    // - /contest/1999/problem/A
    // - /gym/100001/problem/C
    // - /problemset/problem/1999/A
    // - /group/<gid>/contest/1999/problem/A
    if host == "codeforces.com"
        || host.ends_with(".codeforces.com")
        || host == "codeforces.ml"
        || host.ends_with(".codeforces.ml")
    {
        let cf_pair = match segments.as_slice() {
            ["contest" | "gym", contest, "problem", index, ..] => Some((*contest, *index)),
            ["problemset", "problem", contest, index, ..] => Some((*contest, *index)),
            ["group", _, "contest" | "gym", contest, "problem", index, ..] => {
                Some((*contest, *index))
            }
            _ => None,
        };
        if let Some((contest, index)) = cf_pair {
            let contest = contest.to_owned();
            let index = index.to_ascii_uppercase();
            let id = format!("{contest}{index}");
            return ParsedPracticeTarget {
                kind: PracticeTargetKind::Contest,
                platform: "codeforces".to_owned(),
                contest: Some(contest),
                index: Some(index),
                problem_key: format!("codeforces:{id}"),
                id,
                url: Some(raw_url.to_owned()),
            };
        }
    }

    // AtCoder:
    // - /contests/abc350/tasks/abc350_a
    if (host == "atcoder.jp" || host.ends_with(".atcoder.jp"))
        && let ["contests", contest, "tasks", task_id, ..] = segments.as_slice()
    {
        let contest_lower = contest.to_ascii_lowercase();
        let task_lower = task_id.to_ascii_lowercase();
        let index = task_lower
            .strip_prefix(&format!("{contest_lower}_"))
            .or_else(|| task_lower.rsplit_once('_').map(|(_, s)| s))
            .unwrap_or(&task_lower)
            .to_ascii_uppercase();
        return ParsedPracticeTarget {
            kind: PracticeTargetKind::Contest,
            platform: "atcoder".to_owned(),
            contest: Some(contest_lower),
            index: Some(index),
            problem_key: format!("atcoder:{task_lower}"),
            id: task_lower,
            url: Some(raw_url.to_owned()),
        };
    }

    // Luogu:
    // - /problem/P1001
    if (host == "luogu.com.cn" || host.ends_with(".luogu.com.cn") || host == "luogu.org")
        && let ["problem", id, ..] = segments.as_slice()
    {
        let id = (*id).to_owned();
        return ParsedPracticeTarget {
            kind: PracticeTargetKind::Single,
            platform: "luogu".to_owned(),
            contest: None,
            index: None,
            problem_key: format!("luogu:{id}"),
            id,
            url: Some(raw_url.to_owned()),
        };
    }

    // NowCoder:
    // - /acm/contest/12345/A
    // - /acm/problem/12345
    if host == "nowcoder.com" || host.ends_with(".nowcoder.com") {
        match segments.as_slice() {
            ["acm", "contest", contest, index, ..] => {
                let contest = (*contest).to_owned();
                let index = index.to_ascii_uppercase();
                let id = format!("{contest}/{index}");
                return ParsedPracticeTarget {
                    kind: PracticeTargetKind::Contest,
                    platform: "nowcoder".to_owned(),
                    contest: Some(contest),
                    index: Some(index),
                    problem_key: format!("nowcoder:{id}"),
                    id,
                    url: Some(raw_url.to_owned()),
                };
            }
            ["acm", "problem", id, ..] => {
                let id = (*id).to_owned();
                return ParsedPracticeTarget {
                    kind: PracticeTargetKind::Single,
                    platform: "nowcoder".to_owned(),
                    contest: None,
                    index: None,
                    problem_key: format!("nowcoder:{id}"),
                    id,
                    url: Some(raw_url.to_owned()),
                };
            }
            _ => {}
        }
    }

    // Fallback for other OJ URLs.
    let platform = derive_platform_from_host(&host);
    let id = segments
        .last()
        .map(|s| sanitize_slug_segment(s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "problem".to_owned());
    ParsedPracticeTarget {
        kind: PracticeTargetKind::Single,
        problem_key: format!("{platform}:{id}"),
        platform,
        contest: None,
        index: None,
        id,
        url: Some(raw_url.to_owned()),
    }
}

fn derive_platform_from_host(host: &str) -> String {
    let trimmed = host.strip_prefix("www.").unwrap_or(host);
    let parts: Vec<&str> = trimmed.split('.').filter(|s| !s.is_empty()).collect();
    let candidate = match parts.as_slice() {
        [single] => *single,
        [first, second]
            if *second == "com"
                || *second == "org"
                || *second == "net"
                || *second == "ac"
                || *second == "jp"
                || *second == "cn" =>
        {
            *first
        }
        [.., base, tld1, tld2]
            if (*tld1 == "com" || *tld1 == "edu" || *tld1 == "co") && tld2.len() == 2 =>
        {
            *base
        }
        [.., base, _] => *base,
        [] => "custom",
    };
    let clean = sanitize_slug_segment(candidate).to_ascii_lowercase();
    if clean.is_empty() {
        "custom".to_owned()
    } else {
        clean
    }
}

fn sanitize_slug_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

/// Validates a single path segment or substituted template value against traversal,
/// absolute paths, and control/reserved characters.
fn validate_template_value(raw: &str, allow_slash: bool) -> Result<()> {
    if raw.is_empty() {
        return Err(Error::PathEscape(raw.to_owned()));
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err(Error::PathEscape(raw.to_owned()));
    }
    if raw.contains('\\') || raw.contains(':') || raw.chars().any(|c| c.is_control()) {
        return Err(Error::PathEscape(raw.to_owned()));
    }
    if !allow_slash && raw.contains('/') {
        return Err(Error::PathEscape(raw.to_owned()));
    }
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(Error::PathEscape(raw.to_owned()));
        }
    }
    Ok(())
}

/// Renders a relative problem directory path under the practice root according to `config`
/// and `target`, enforcing strict path traversal protection.
pub fn render_practice_rel_path(
    config: &PracticeConfig,
    target: &ParsedPracticeTarget,
) -> Result<PathBuf> {
    let template = match target.kind {
        PracticeTargetKind::Contest => config.path_template_contest.as_str(),
        PracticeTargetKind::Single => config.path_template_single.as_str(),
        PracticeTargetKind::Vp => config.path_template_vp.as_str(),
    };
    let template = template.trim();
    if template.is_empty()
        || template.starts_with('/')
        || template.starts_with('\\')
        || template.contains('\\')
        || template.contains(':')
        || template.chars().any(|c| c.is_control())
    {
        return Err(Error::PathEscape(template.to_owned()));
    }

    let platform_dir = config.platform_dir_name(&target.platform);
    validate_template_value(&platform_dir, false)?;

    let mut rendered = template.replace("{platform}", &platform_dir);
    if rendered.contains("{contest}") {
        let contest = target
            .contest
            .as_deref()
            .ok_or_else(|| Error::PathEscape(template.to_owned()))?;
        validate_template_value(contest, false)?;
        rendered = rendered.replace("{contest}", contest);
    }
    if rendered.contains("{index}") {
        let index = target
            .index
            .as_deref()
            .ok_or_else(|| Error::PathEscape(template.to_owned()))?;
        validate_template_value(index, false)?;
        rendered = rendered.replace("{index}", index);
    }
    if rendered.contains("{id}") {
        validate_template_value(&target.id, false)?;
        rendered = rendered.replace("{id}", &target.id);
    }

    validate_safe_rel_path(&rendered)
}

fn validate_safe_rel_path(rendered: &str) -> Result<PathBuf> {
    if rendered.is_empty()
        || rendered.starts_with('/')
        || rendered.starts_with('\\')
        || rendered.contains('\\')
        || rendered.contains(':')
        || rendered.chars().any(|c| c.is_control())
    {
        return Err(Error::PathEscape(rendered.to_owned()));
    }

    let mut rel = PathBuf::new();
    for seg in rendered.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(Error::PathEscape(rendered.to_owned()));
        }
        rel.push(seg);
    }

    let mut normal_count = 0usize;
    for comp in rel.components() {
        match comp {
            Component::Normal(_) => normal_count += 1,
            Component::CurDir
            | Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_) => {
                return Err(Error::PathEscape(rendered.to_owned()));
            }
        }
    }
    if normal_count == 0 {
        return Err(Error::PathEscape(rendered.to_owned()));
    }
    Ok(rel)
}

fn verify_contained_in_root(root: &Path, candidate: &Path) -> Result<()> {
    let root_canon = canonicalize_clean(root).map_err(|e| io(root.display(), e))?;
    // Walk up until we find an existing ancestor to check symlinks against root_canon.
    let mut existing = candidate;
    while !existing.exists() {
        match existing.parent() {
            Some(p) => existing = p,
            None => return Err(Error::PathEscape(candidate.display().to_string())),
        }
    }
    let existing_canon = canonicalize_clean(existing).map_err(|e| io(existing.display(), e))?;
    if !existing_canon.starts_with(&root_canon) {
        return Err(Error::PathEscape(candidate.display().to_string()));
    }
    Ok(())
}

/// Input specification for [`open_or_create_practice_problem`].
#[derive(Debug, Clone, Default)]
pub struct PracticeProblemSpec {
    /// Raw OJ URL, short key (e.g. `"codeforces:1999A"`), VP target (`"vp:c/A"`), or custom slug.
    pub target: String,
    /// Optional human-readable problem title (falls back to parsed `id`).
    pub title: Option<String>,
    /// Optional explicit URL override.
    pub url: Option<String>,
    /// Optional time limit in milliseconds (default 2000).
    pub time_limit_ms: Option<u32>,
    /// Optional memory limit in megabytes (default 256).
    pub memory_limit_mb: Option<u32>,
    /// Optional checker name (default `"wcmp"`).
    pub checker: Option<String>,
    /// Optional initial sample `(input, output)` pairs to write to `samples/01.in`, `01.ans`, ...
    pub samples: Vec<(String, String)>,
}

/// One discovered or freshly opened practice problem directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PracticeProblemEntry {
    /// Absolute or root-joined path to the problem directory.
    pub dir: PathBuf,
    /// Forward-slash relative path under the practice root (e.g. `"cf/1999/A"`).
    pub rel_path: String,
    /// Top-level grouping directory (e.g. `"cf"`, `"atc"`, `"luogu"`, `"vp"`).
    pub group: String,
    /// Loaded `meta.toml` metadata.
    pub meta: PracticeMeta,
    /// Number of `*.in` sample files in `samples/`.
    pub sample_count: usize,
    /// Whether `main.cpp` exists in `dir`.
    pub has_main_cpp: bool,
    /// Whether `main.cpp` was freshly created during this operation (`false` when scanning).
    pub main_cpp_created: bool,
    /// Whether `stress/` directory exists in `dir`.
    pub has_stress: bool,
}

/// Creates or opens a practice problem directory under `root`:
/// - renders the relative path from `config` + `spec.target` (with path-traversal checks);
/// - atomically writes/updates `meta.toml` (preserving `elapsed_seconds`, `created_at`, and unknown fields);
/// - ensures `samples/` exists and atomically writes any provided initial samples;
/// - generates `main.cpp` from the configured C++ skeleton **only if `main.cpp` does not exist**
///   (never overwrites an existing `main.cpp`).
pub fn open_or_create_practice_problem(
    root: &Path,
    config: &PracticeConfig,
    spec: &PracticeProblemSpec,
) -> Result<PracticeProblemEntry> {
    let parsed = parse_practice_target(&spec.target);
    open_or_create_from_parsed(root, config, &parsed, spec)
}

fn open_or_create_from_parsed(
    root: &Path,
    config: &PracticeConfig,
    parsed: &ParsedPracticeTarget,
    spec: &PracticeProblemSpec,
) -> Result<PracticeProblemEntry> {
    let rel_path = render_practice_rel_path(config, parsed)?;
    fs::create_dir_all(root).map_err(|e| io(root.display(), e))?;

    let problem_dir = root.join(&rel_path);
    verify_contained_in_root(root, &problem_dir)?;

    let samples_dir = problem_dir.join("samples");
    fs::create_dir_all(&samples_dir).map_err(|e| io(samples_dir.display(), e))?;
    verify_contained_in_root(root, &problem_dir)?;

    let now = Utc::now();
    let now_iso = now.to_rfc3339();
    let today = now.format("%Y-%m-%d").to_string();

    let mut meta = match read_practice_meta(&problem_dir) {
        Ok(existing) => existing,
        Err(Error::NotFound(_)) => PracticeMeta {
            created_at: now_iso.clone(),
            ..PracticeMeta::default()
        },
        Err(e) => return Err(e),
    };

    if let Some(title) = spec
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        meta.title = title.to_owned();
    } else if meta.title.trim().is_empty() {
        meta.title = parsed.id.clone();
    }

    if let Some(url) = spec
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(parsed.url.as_deref())
    {
        meta.url = Some(url.to_owned());
    }

    meta.platform = parsed.platform.clone();
    meta.contest = parsed.contest.clone();
    meta.index = parsed.index.clone();
    meta.problem_key = parsed.problem_key.clone();

    if let Some(tl) = spec.time_limit_ms.filter(|&v| v > 0) {
        meta.time_limit_ms = tl;
    }
    if let Some(ml) = spec.memory_limit_mb.filter(|&v| v > 0) {
        meta.memory_limit_mb = ml;
    }
    if let Some(checker) = spec
        .checker
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        meta.checker = checker.to_owned();
    }
    if meta.created_at.trim().is_empty() {
        meta.created_at = now_iso.clone();
    }
    meta.updated_at = now_iso;

    write_practice_meta(&problem_dir, &meta)?;

    for (idx, (sample_in, sample_out)) in spec.samples.iter().enumerate() {
        let stem = format!("{:02}", idx + 1);
        let in_path = samples_dir.join(format!("{stem}.in"));
        let ans_path = samples_dir.join(format!("{stem}.ans"));
        let cleaned_in = clean_sample_text(sample_in);
        let cleaned_out = clean_sample_text(sample_out);
        write_atomic(&in_path, cleaned_in.as_bytes()).map_err(|e| io(in_path.display(), e))?;
        write_atomic(&ans_path, cleaned_out.as_bytes()).map_err(|e| io(ans_path.display(), e))?;
    }

    let main_cpp = problem_dir.join("main.cpp");
    let main_cpp_created = if fs::symlink_metadata(&main_cpp).is_err() {
        let rendered = config.render_skeleton(
            &meta.platform,
            &meta.title,
            meta.url.as_deref().unwrap_or(""),
            &parsed.id,
            &today,
        );
        write_atomic(&main_cpp, rendered.as_bytes()).map_err(|e| io(main_cpp.display(), e))?;
        true
    } else {
        false
    };

    let rel_str = path_to_forward_slashes(&rel_path);
    let group = rel_str.split('/').next().unwrap_or("").to_owned();
    let sample_count = count_sample_inputs(&samples_dir);
    let has_stress = problem_dir.join("stress").is_dir();

    Ok(PracticeProblemEntry {
        dir: problem_dir,
        rel_path: rel_str,
        group,
        meta,
        sample_count,
        has_main_cpp: main_cpp.is_file(),
        main_cpp_created,
        has_stress,
    })
}

/// Recursively scans `root` for practice problem directories containing `meta.toml`.
///
/// Skips `.git`, `target`, and `node_modules`. Returns entries sorted by `rel_path`.
pub fn scan_practice_problems(root: &Path) -> Result<Vec<PracticeProblemEntry>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    scan_practice_recursive(root, root, &mut out)?;
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(out)
}

fn scan_practice_recursive(
    root: &Path,
    dir: &Path,
    out: &mut Vec<PracticeProblemEntry>,
) -> Result<()> {
    let entries = fs::read_dir(dir).map_err(|e| io(dir.display(), e))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| io(dir.display(), e))?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|e| io(path.display(), e))?;
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(name_str.as_ref(), ".git" | "target" | "node_modules") {
            continue;
        }

        if path.join(PRACTICE_META_FILE).is_file() {
            let meta = read_practice_meta(&path)?;
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let rel_path = path_to_forward_slashes(rel);
            let group = rel_path.split('/').next().unwrap_or("").to_owned();
            let sample_count = count_sample_inputs(&path.join("samples"));
            let has_main_cpp = path.join("main.cpp").is_file();
            let has_stress = path.join("stress").is_dir();
            out.push(PracticeProblemEntry {
                dir: path,
                rel_path,
                group,
                meta,
                sample_count,
                has_main_cpp,
                main_cpp_created: false,
                has_stress,
            });
            continue;
        }

        scan_practice_recursive(root, &path, out)?;
    }
    Ok(())
}

/// Walks upward from `start_dir` (at most 3 parent levels, never crossing above a workspace
/// root containing `workspace.toml`) to locate the nearest practice problem directory
/// containing `meta.toml`.
pub fn detect_practice_dir(start_dir: &Path) -> Option<PathBuf> {
    let base = if start_dir.is_file() {
        start_dir.parent()?
    } else {
        start_dir
    };
    let start = canonicalize_clean(base).unwrap_or_else(|_| base.to_path_buf());
    let mut cur: Option<&Path> = Some(start.as_path());
    for _depth in 0..=3 {
        let dir = cur?;
        if dir.join(PRACTICE_META_FILE).is_file() {
            return Some(dir.to_path_buf());
        }
        if dir.join(WORKSPACE_FILE).is_file() {
            // Stop at workspace boundary; never cross above workspace root.
            return None;
        }
        cur = dir.parent();
    }
    None
}

/// Scans `<problem_dir>/samples/` for existing numbered sample files (`NN.in` / `NN.ans`),
/// allocates the next two-digit index (`01`, `02`, ...), and atomically writes the
/// counterexample pair `NN.in` + `NN.ans`.
pub fn save_hack_to_samples(
    problem_dir: &Path,
    input: &str,
    expected: &str,
) -> Result<(PathBuf, PathBuf)> {
    let samples_dir = problem_dir.join("samples");
    fs::create_dir_all(&samples_dir).map_err(|e| io(samples_dir.display(), e))?;

    let mut max_idx = 0u32;
    let entries = fs::read_dir(&samples_dir).map_err(|e| io(samples_dir.display(), e))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| io(samples_dir.display(), e))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str());
        if !matches!(ext, Some("in" | "ans")) {
            continue;
        }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            && let Ok(num) = stem.parse::<u32>()
        {
            max_idx = max_idx.max(num);
        }
    }

    let next_idx = max_idx.saturating_add(1);
    let stem = format!("{next_idx:02}");
    let in_path = samples_dir.join(format!("{stem}.in"));
    let ans_path = samples_dir.join(format!("{stem}.ans"));

    let cleaned_in = clean_sample_text(input);
    let cleaned_expected = clean_sample_text(expected);
    write_atomic(&in_path, cleaned_in.as_bytes()).map_err(|e| io(in_path.display(), e))?;
    write_atomic(&ans_path, cleaned_expected.as_bytes()).map_err(|e| io(ans_path.display(), e))?;

    Ok((in_path, ans_path))
}

fn count_sample_inputs(samples_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(samples_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            let p = e.path();
            p.is_file() && p.extension().and_then(|ext| ext.to_str()) == Some("in")
        })
        .count()
}

fn path_to_forward_slashes(path: &Path) -> String {
    let mut parts = Vec::new();
    for comp in path.components() {
        if let Component::Normal(seg) = comp {
            parts.push(seg.to_string_lossy().into_owned());
        }
    }
    parts.join("/")
}

// ---- Competitive Companion JSON protocol & local TCP/HTTP 1.1 receiver -----------------

/// One sample test case from Competitive Companion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionTest {
    pub input: String,
    pub output: String,
}

/// Optional contest batch metadata from Competitive Companion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionBatch {
    pub id: String,
    pub size: usize,
}

/// Competitive Companion JSON payload sent via `POST /` to `127.0.0.1:<port>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionTask {
    pub name: String,
    #[serde(default)]
    pub group: String,
    pub url: String,
    #[serde(default = "default_time_limit_ms")]
    pub time_limit: u32,
    #[serde(default = "default_memory_limit_mb")]
    pub memory_limit: u32,
    #[serde(default)]
    pub tests: Vec<CompanionTest>,
    #[serde(default)]
    pub batch: Option<CompanionBatch>,
}

/// Parses a Competitive Companion task (URL + optional `group` fallback), creates or opens
/// the problem directory under `root`, and atomically writes `meta.toml`, `samples/01.in`..`NN.ans`,
/// and `main.cpp` (never overwriting an existing `main.cpp`).
pub fn ingest_companion_task(
    root: &Path,
    config: &PracticeConfig,
    task: &CompanionTask,
) -> Result<PracticeProblemEntry> {
    let mut parsed = if !task.url.trim().is_empty() {
        parse_practice_target(&task.url)
    } else {
        parse_practice_target(&sanitize_slug_segment(&task.name))
    };

    // When a generic/unknown OJ sends a contest `group` without a recognized contest URL,
    // use the sanitized `group` + problem `name` so batch problems stay grouped together.
    if parsed.kind == PracticeTargetKind::Single
        && !matches!(
            parsed.platform.as_str(),
            "codeforces" | "atcoder" | "luogu" | "nowcoder"
        )
        && !task.group.trim().is_empty()
    {
        let group_slug = sanitize_slug_segment(&task.group).to_ascii_lowercase();
        let name_slug = sanitize_slug_segment(&task.name);
        if !group_slug.is_empty() && !name_slug.is_empty() {
            parsed.kind = PracticeTargetKind::Contest;
            parsed.contest = Some(group_slug.clone());
            parsed.index = Some(name_slug.clone());
            parsed.id = format!("{group_slug}/{name_slug}");
            parsed.problem_key = format!("{}:{}/{}", parsed.platform, group_slug, name_slug);
        }
    }

    let spec = PracticeProblemSpec {
        target: task.url.clone(),
        title: (!task.name.trim().is_empty()).then(|| task.name.trim().to_owned()),
        url: (!task.url.trim().is_empty()).then(|| task.url.trim().to_owned()),
        time_limit_ms: (task.time_limit > 0).then_some(task.time_limit),
        memory_limit_mb: (task.memory_limit > 0).then_some(task.memory_limit),
        checker: None,
        samples: task
            .tests
            .iter()
            .map(|t| (t.input.clone(), t.output.clone()))
            .collect(),
    };

    open_or_create_from_parsed(root, config, &parsed, &spec)
}

/// Lightweight synchronous TCP/HTTP 1.1 listener strictly bound to `127.0.0.1:<port>`
/// for receiving Competitive Companion `POST /` JSON payloads.
pub struct CompanionListener {
    listener: TcpListener,
}

impl CompanionListener {
    /// Binds to `127.0.0.1:<port>` (pass `0` to let the OS choose an ephemeral port).
    pub fn bind(port: u16) -> Result<Self> {
        let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let listener = TcpListener::bind(addr).map_err(|e| io(format!("127.0.0.1:{port}"), e))?;
        Ok(Self { listener })
    }

    /// Returns the bound local TCP port.
    pub fn local_port(&self) -> u16 {
        self.listener.local_addr().map(|a| a.port()).unwrap_or(0)
    }

    /// Accepts a single HTTP `POST` request, parses its JSON body as [`CompanionTask`],
    /// and writes an `HTTP/1.1 200 OK` response.
    pub fn accept_one(&self) -> Result<CompanionTask> {
        let (stream, _) = self
            .listener
            .accept()
            .map_err(|e| io("companion listener", e))?;
        handle_companion_connection(stream)
    }

    /// Continuously accepts Competitive Companion payloads and invokes `on_task`.
    /// Stops cleanly when `on_task` returns `false`. Malformed HTTP requests receive a `400`
    /// response without terminating the loop.
    pub fn serve_loop<F>(&self, mut on_task: F) -> Result<()>
    where
        F: FnMut(CompanionTask) -> bool,
    {
        loop {
            let (stream, _) = self
                .listener
                .accept()
                .map_err(|e| io("companion listener", e))?;
            match handle_companion_connection(stream) {
                Ok(task) => {
                    if !on_task(task) {
                        return Ok(());
                    }
                }
                Err(Error::Invalid { .. }) => continue,
                Err(e) => return Err(e),
            }
        }
    }

    /// Serves Competitive Companion payloads until `stop` becomes `true` or `on_task` returns `false`.
    /// Uses non-blocking polling so background threads can shut down promptly.
    pub fn serve_until<F>(&self, stop: &AtomicBool, mut on_task: F) -> Result<()>
    where
        F: FnMut(CompanionTask) -> bool,
    {
        self.listener
            .set_nonblocking(true)
            .map_err(|e| io("companion listener", e))?;
        while !stop.load(Ordering::Acquire) {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    match handle_companion_connection(stream) {
                        Ok(task) => {
                            if !on_task(task) {
                                return Ok(());
                            }
                        }
                        Err(Error::Invalid { .. }) => continue,
                        Err(e) => return Err(e),
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(io("companion listener", e)),
            }
        }
        Ok(())
    }
}

/// Convenience helper: binds `127.0.0.1:<port>`, receives a single Competitive Companion task,
/// responds with `200 OK`, and closes the listener.
pub fn listen_companion_once(port: u16) -> Result<CompanionTask> {
    let listener = CompanionListener::bind(port)?;
    listener.accept_one()
}

/// Convenience helper: binds `127.0.0.1:<port>` and delivers tasks to `on_task` until it returns `false`.
pub fn listen_companion_with_callback<F>(port: u16, on_task: F) -> Result<()>
where
    F: FnMut(CompanionTask) -> bool,
{
    let listener = CompanionListener::bind(port)?;
    listener.serve_loop(on_task)
}

fn handle_companion_connection(mut stream: TcpStream) -> Result<CompanionTask> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let body = match read_http_post_body(&stream) {
        Ok(b) => b,
        Err((status, msg)) => {
            let _ = write_http_response(&mut stream, status, &msg);
            return Err(Error::Invalid {
                path: "companion-http".to_owned(),
                message: msg,
            });
        }
    };

    match serde_json::from_slice::<CompanionTask>(&body) {
        Ok(task) => {
            let _ = write_http_response(&mut stream, "200 OK", "OK");
            Ok(task)
        }
        Err(e) => {
            let msg = format!("invalid companion JSON: {e}");
            let _ = write_http_response(&mut stream, "400 Bad Request", &msg);
            Err(Error::Invalid {
                path: "companion-http".to_owned(),
                message: msg,
            })
        }
    }
}

fn read_http_post_body(stream: &TcpStream) -> std::result::Result<Vec<u8>, (&'static str, String)> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line).map_err(|e| {
        (
            "400 Bad Request",
            format!("failed to read request line: {e}"),
        )
    })?;
    if n == 0 {
        return Err(("400 Bad Request", "empty HTTP request".to_owned()));
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    if !method.eq_ignore_ascii_case("POST") {
        return Err((
            "405 Method Not Allowed",
            format!("expected POST, got {method:?}"),
        ));
    }

    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;
    loop {
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| ("400 Bad Request", format!("failed to read header: {e}")))?;
        if read == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, val)) = line.split_once(':') {
            let name_lower = name.trim().to_ascii_lowercase();
            let val_trimmed = val.trim();
            if name_lower == "content-length" {
                let len = val_trimmed.parse::<usize>().map_err(|_| {
                    (
                        "400 Bad Request",
                        format!("invalid Content-Length: {val_trimmed:?}"),
                    )
                })?;
                if len > MAX_COMPANION_BODY_BYTES {
                    return Err((
                        "413 Payload Too Large",
                        "companion payload exceeds limit".to_owned(),
                    ));
                }
                content_length = Some(len);
            } else if name_lower == "transfer-encoding"
                && val_trimmed.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
        }
    }

    if is_chunked {
        return read_chunked_body(&mut reader);
    }

    if let Some(len) = content_length {
        let mut buf = vec![0u8; len];
        reader
            .read_exact(&mut buf)
            .map_err(|e| ("400 Bad Request", format!("incomplete request body: {e}")))?;
        return Ok(buf);
    }

    let mut buf = Vec::new();
    let mut limited = reader.take((MAX_COMPANION_BODY_BYTES + 1) as u64);
    limited
        .read_to_end(&mut buf)
        .map_err(|e| ("400 Bad Request", format!("failed to read body: {e}")))?;
    if buf.len() > MAX_COMPANION_BODY_BYTES {
        return Err((
            "413 Payload Too Large",
            "companion payload exceeds limit".to_owned(),
        ));
    }
    Ok(buf)
}

fn read_chunked_body<R: BufRead>(
    reader: &mut R,
) -> std::result::Result<Vec<u8>, (&'static str, String)> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        let n = reader
            .read_line(&mut size_line)
            .map_err(|e| ("400 Bad Request", format!("failed to read chunk size: {e}")))?;
        if n == 0 {
            break;
        }
        let hex = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex, 16)
            .map_err(|_| ("400 Bad Request", format!("invalid chunk size: {hex:?}")))?;
        if size == 0 {
            // Drain trailing CRLF.
            let mut trailer = String::new();
            let _ = reader.read_line(&mut trailer);
            break;
        }
        if out.len().saturating_add(size) > MAX_COMPANION_BODY_BYTES {
            return Err((
                "413 Payload Too Large",
                "companion payload exceeds limit".to_owned(),
            ));
        }
        let mut chunk = vec![0u8; size];
        reader
            .read_exact(&mut chunk)
            .map_err(|e| ("400 Bad Request", format!("incomplete chunk body: {e}")))?;
        out.extend_from_slice(&chunk);
        // Consume CRLF after chunk.
        let mut crlf = String::new();
        let _ = reader.read_line(&mut crlf);
    }
    Ok(out)
}

fn write_http_response(stream: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parse_urls_and_short_keys_canonically() {
        let cf1 = parse_practice_target("https://codeforces.com/contest/1999/problem/A");
        assert_eq!(cf1.kind, PracticeTargetKind::Contest);
        assert_eq!(cf1.platform, "codeforces");
        assert_eq!(cf1.contest.as_deref(), Some("1999"));
        assert_eq!(cf1.index.as_deref(), Some("A"));
        assert_eq!(cf1.id, "1999A");
        assert_eq!(cf1.problem_key, "codeforces:1999A");
        assert_eq!(
            cf1.url.as_deref(),
            Some("https://codeforces.com/contest/1999/problem/A")
        );

        let cf2 = parse_practice_target("https://codeforces.com/problemset/problem/1999/b1");
        assert_eq!(cf2.kind, PracticeTargetKind::Contest);
        assert_eq!(cf2.contest.as_deref(), Some("1999"));
        assert_eq!(cf2.index.as_deref(), Some("B1"));
        assert_eq!(cf2.problem_key, "codeforces:1999B1");

        let cf3 = parse_practice_target("codeforces:1999A");
        assert_eq!(cf3.kind, PracticeTargetKind::Contest);
        assert_eq!(cf3.contest.as_deref(), Some("1999"));
        assert_eq!(cf3.index.as_deref(), Some("A"));
        assert_eq!(cf3.problem_key, "codeforces:1999A");

        let cf4 = parse_practice_target("cf:1999/a");
        assert_eq!(cf4.kind, PracticeTargetKind::Contest);
        assert_eq!(cf4.platform, "codeforces");
        assert_eq!(cf4.contest.as_deref(), Some("1999"));
        assert_eq!(cf4.index.as_deref(), Some("A"));
        assert_eq!(cf4.problem_key, "codeforces:1999A");

        let atc1 = parse_practice_target("https://atcoder.jp/contests/abc350/tasks/abc350_a");
        assert_eq!(atc1.kind, PracticeTargetKind::Contest);
        assert_eq!(atc1.platform, "atcoder");
        assert_eq!(atc1.contest.as_deref(), Some("abc350"));
        assert_eq!(atc1.index.as_deref(), Some("A"));
        assert_eq!(atc1.id, "abc350_a");
        assert_eq!(atc1.problem_key, "atcoder:abc350_a");

        let atc2 = parse_practice_target("atcoder:abc350_a");
        assert_eq!(atc2.kind, PracticeTargetKind::Contest);
        assert_eq!(atc2.contest.as_deref(), Some("abc350"));
        assert_eq!(atc2.index.as_deref(), Some("A"));
        assert_eq!(atc2.problem_key, "atcoder:abc350_a");

        let lg1 = parse_practice_target("https://www.luogu.com.cn/problem/P1001");
        assert_eq!(lg1.kind, PracticeTargetKind::Single);
        assert_eq!(lg1.platform, "luogu");
        assert_eq!(lg1.id, "P1001");
        assert_eq!(lg1.problem_key, "luogu:P1001");

        let lg2 = parse_practice_target("luogu:P1001");
        assert_eq!(lg2.kind, PracticeTargetKind::Single);
        assert_eq!(lg2.problem_key, "luogu:P1001");

        let vp = parse_practice_target("vp:icpc-2025-shanghai/a");
        assert_eq!(vp.kind, PracticeTargetKind::Vp);
        assert_eq!(vp.platform, "vp");
        assert_eq!(vp.contest.as_deref(), Some("icpc-2025-shanghai"));
        assert_eq!(vp.index.as_deref(), Some("A"));
        assert_eq!(vp.problem_key, "vp:icpc-2025-shanghai/A");

        let custom = parse_practice_target("tree-dp-demo");
        assert_eq!(custom.kind, PracticeTargetKind::Single);
        assert_eq!(custom.platform, "custom");
        assert_eq!(custom.id, "tree-dp-demo");
        assert_eq!(custom.problem_key, "custom:tree-dp-demo");
    }

    #[test]
    fn path_templates_and_platform_aliases_render_expected_paths() {
        let cfg = PracticeConfig::default();

        assert_eq!(
            render_practice_rel_path(&cfg, &parse_practice_target("cf:1999/A")).unwrap(),
            PathBuf::from("cf/1999/A")
        );
        assert_eq!(
            render_practice_rel_path(&cfg, &parse_practice_target("atcoder:abc350_a")).unwrap(),
            PathBuf::from("atc/abc350/A")
        );
        assert_eq!(
            render_practice_rel_path(&cfg, &parse_practice_target("luogu:P1001")).unwrap(),
            PathBuf::from("luogu/P1001")
        );
        assert_eq!(
            render_practice_rel_path(&cfg, &parse_practice_target("vp:icpc-2025-shanghai/A"))
                .unwrap(),
            PathBuf::from("vp/icpc-2025-shanghai/A")
        );
        assert_eq!(
            render_practice_rel_path(&cfg, &parse_practice_target("my-task")).unwrap(),
            PathBuf::from("custom/my-task")
        );

        // Custom alias and custom template.
        let mut custom_cfg = PracticeConfig::default();
        custom_cfg
            .platform_aliases
            .insert("codeforces".to_owned(), "codeforces-dir".to_owned());
        custom_cfg.path_template_contest = "{platform}/round-{contest}/{index}".to_owned();
        assert_eq!(
            render_practice_rel_path(&custom_cfg, &parse_practice_target("cf:1999A")).unwrap(),
            PathBuf::from("codeforces-dir/round-1999/A")
        );
    }

    #[test]
    fn path_traversal_and_absolute_injection_are_rejected() {
        let cfg = PracticeConfig::default();

        // Traversal via target slug / key.
        assert!(matches!(
            render_practice_rel_path(&cfg, &parse_practice_target("../../etc/passwd")),
            Err(Error::PathEscape(_))
        ));
        assert!(matches!(
            render_practice_rel_path(&cfg, &parse_practice_target("/etc/passwd")),
            Err(Error::PathEscape(_))
        ));
        assert!(matches!(
            render_practice_rel_path(&cfg, &parse_practice_target("vp:../escape/A")),
            Err(Error::PathEscape(_))
        ));
        assert!(matches!(
            render_practice_rel_path(&cfg, &parse_practice_target("luogu:../secret")),
            Err(Error::PathEscape(_))
        ));

        // Traversal via template.
        let bad_tpl = PracticeConfig {
            path_template_contest: "../{platform}/{contest}/{index}".to_owned(),
            ..Default::default()
        };
        assert!(matches!(
            render_practice_rel_path(&bad_tpl, &parse_practice_target("cf:1999A")),
            Err(Error::PathEscape(_))
        ));

        let abs_tpl = PracticeConfig {
            path_template_single: "/tmp/{platform}/{id}".to_owned(),
            ..Default::default()
        };
        assert!(matches!(
            render_practice_rel_path(&abs_tpl, &parse_practice_target("luogu:P1001")),
            Err(Error::PathEscape(_))
        ));

        // Traversal via platform alias.
        let mut bad_alias = PracticeConfig::default();
        bad_alias
            .platform_aliases
            .insert("codeforces".to_owned(), "../cf".to_owned());
        assert!(matches!(
            render_practice_rel_path(&bad_alias, &parse_practice_target("cf:1999A")),
            Err(Error::PathEscape(_))
        ));
    }

    #[test]
    fn open_or_create_never_overwrites_main_cpp_and_preserves_unknown_meta_fields() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("practice");
        let mut cfg = PracticeConfig::default();
        cfg.skeleton_by_platform.insert(
            "codeforces".to_owned(),
            "// CF {{title}} {{url}} {{platform}} {{id}} {{date}}\nint main() {}\n".to_owned(),
        );

        let entry1 = open_or_create_practice_problem(
            &root,
            &cfg,
            &PracticeProblemSpec {
                target: "https://codeforces.com/contest/1999/problem/A".to_owned(),
                title: Some("A+B Again?".to_owned()),
                samples: vec![("2\n77\n21\n".to_owned(), "14\n3\n".to_owned())],
                ..Default::default()
            },
        )
        .unwrap();

        assert!(entry1.main_cpp_created);
        assert!(entry1.has_main_cpp);
        assert_eq!(entry1.rel_path, "cf/1999/A");
        assert_eq!(entry1.group, "cf");
        assert_eq!(entry1.sample_count, 1);
        let main_text = fs::read_to_string(entry1.dir.join("main.cpp")).unwrap();
        assert!(main_text.contains("// CF A+B Again?"));
        assert!(main_text.contains("codeforces"));
        assert!(main_text.contains("1999A"));

        // Edit main.cpp and inject an unknown field + elapsed_seconds into meta.toml.
        let user_code = "// user custom solution\nint main() { return 42; }\n";
        fs::write(entry1.dir.join("main.cpp"), user_code).unwrap();
        let mut meta = read_practice_meta(&entry1.dir).unwrap();
        meta.elapsed_seconds = 321;
        meta.extra.insert(
            "custom_note".to_owned(),
            toml::Value::String("keep me".to_owned()),
        );
        write_practice_meta(&entry1.dir, &meta).unwrap();

        // Re-open the same problem: main.cpp MUST NOT be overwritten, and extra/elapsed_seconds persist.
        let entry2 = open_or_create_practice_problem(
            &root,
            &cfg,
            &PracticeProblemSpec {
                target: "cf:1999/A".to_owned(),
                time_limit_ms: Some(1500),
                ..Default::default()
            },
        )
        .unwrap();

        assert!(!entry2.main_cpp_created);
        assert_eq!(
            fs::read_to_string(entry2.dir.join("main.cpp")).unwrap(),
            user_code
        );
        assert_eq!(entry2.meta.elapsed_seconds, 321);
        assert_eq!(entry2.meta.time_limit_ms, 1500);
        assert_eq!(
            entry2
                .meta
                .extra
                .get("custom_note")
                .and_then(toml::Value::as_str),
            Some("keep me")
        );
    }

    #[test]
    fn scan_practice_problems_skips_ignored_dirs_and_detects_stress() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("practice");
        let cfg = PracticeConfig::default();

        let p1 = open_or_create_practice_problem(
            &root,
            &cfg,
            &PracticeProblemSpec {
                target: "cf:1999/A".to_owned(),
                samples: vec![("1\n".to_owned(), "2\n".to_owned())],
                ..Default::default()
            },
        )
        .unwrap();
        fs::create_dir_all(p1.dir.join("stress")).unwrap();

        let _p2 = open_or_create_practice_problem(
            &root,
            &cfg,
            &PracticeProblemSpec {
                target: "luogu:P1001".to_owned(),
                ..Default::default()
            },
        )
        .unwrap();

        // Ignored directories with stray meta.toml must be skipped.
        for ignored in [".git", "target", "node_modules"] {
            let stray = root.join(ignored).join("fake");
            fs::create_dir_all(&stray).unwrap();
            write_practice_meta(&stray, &PracticeMeta::default()).unwrap();
        }

        let scanned = scan_practice_problems(&root).unwrap();
        assert_eq!(scanned.len(), 2);
        assert_eq!(scanned[0].rel_path, "cf/1999/A");
        assert_eq!(scanned[0].group, "cf");
        assert_eq!(scanned[0].sample_count, 1);
        assert!(scanned[0].has_stress);
        assert!(!scanned[0].main_cpp_created);

        assert_eq!(scanned[1].rel_path, "luogu/P1001");
        assert_eq!(scanned[1].group, "luogu");
        assert!(!scanned[1].has_stress);
    }

    #[test]
    fn detect_practice_dir_respects_depth_and_workspace_boundary() {
        let tmp = TempDir::new().unwrap();
        let ws = tmp.path().join("ws");
        fs::create_dir_all(&ws).unwrap();
        fs::write(ws.join(WORKSPACE_FILE), "").unwrap();

        let problem_dir = ws.join("practice").join("cf").join("1999").join("A");
        fs::create_dir_all(
            problem_dir
                .join("stress")
                .join("sub")
                .join("deep")
                .join("too_deep"),
        )
        .unwrap();
        write_practice_meta(&problem_dir, &PracticeMeta::default()).unwrap();

        let canon_problem = canonicalize_clean(&problem_dir).unwrap();
        assert_eq!(
            detect_practice_dir(&problem_dir),
            Some(canon_problem.clone())
        );
        assert_eq!(
            detect_practice_dir(&problem_dir.join("stress")),
            Some(canon_problem.clone())
        );
        assert_eq!(
            detect_practice_dir(&problem_dir.join("stress").join("sub").join("deep")),
            Some(canon_problem)
        );
        // 4 levels deep exceeds max 3 levels upward.
        assert_eq!(
            detect_practice_dir(
                &problem_dir
                    .join("stress")
                    .join("sub")
                    .join("deep")
                    .join("too_deep")
            ),
            None
        );

        // Must not cross above workspace.toml even if an outer directory has meta.toml.
        write_practice_meta(tmp.path(), &PracticeMeta::default()).unwrap();
        assert_eq!(detect_practice_dir(&ws), None);
    }

    #[test]
    fn save_hack_to_samples_assigns_sequential_two_digit_indices() {
        let tmp = TempDir::new().unwrap();
        let pdir = tmp.path().join("prob");
        fs::create_dir_all(pdir.join("samples")).unwrap();

        let (in1, ans1) = save_hack_to_samples(&pdir, "1 2\r\n", "3\r\n").unwrap();
        assert_eq!(in1.file_name().unwrap(), "01.in");
        assert_eq!(ans1.file_name().unwrap(), "01.ans");
        assert_eq!(fs::read_to_string(&in1).unwrap(), "1 2\n");
        assert_eq!(fs::read_to_string(&ans1).unwrap(), "3\n");

        // Create a gap (09.in) -> next must be 10.in / 10.ans.
        fs::write(pdir.join("samples/09.in"), "x\n").unwrap();
        let (in2, ans2) = save_hack_to_samples(&pdir, "4 5\n", "9\n").unwrap();
        assert_eq!(in2.file_name().unwrap(), "10.in");
        assert_eq!(ans2.file_name().unwrap(), "10.ans");
    }

    #[test]
    fn companion_ingest_and_loopback_http_listener_end_to_end() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("practice");
        let cfg = PracticeConfig::default();

        let listener = CompanionListener::bind(0).unwrap();
        let port = listener.local_port();
        assert!(port > 0);

        let payload = serde_json::json!({
            "name": "A. A+B Again?",
            "group": "Codeforces - Codeforces Round 964 (Div. 4)",
            "url": "https://codeforces.com/contest/1999/problem/A",
            "timeLimit": 1000,
            "memoryLimit": 256,
            "tests": [
                { "input": "2\n77\n21\n", "output": "14\n3\n" },
                { "input": "1\n99\n", "output": "18\n" }
            ],
            "batch": { "id": "batch-1", "size": 7 }
        })
        .to_string();

        let client_handle = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let req = format!(
                "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            );
            stream.write_all(req.as_bytes()).unwrap();
            stream.flush().unwrap();
            let mut resp = String::new();
            stream.read_to_string(&mut resp).unwrap();
            resp
        });

        let task = listener.accept_one().unwrap();
        let resp = client_handle.join().unwrap();
        assert!(
            resp.starts_with("HTTP/1.1 200 OK"),
            "unexpected response: {resp}"
        );
        assert_eq!(task.name, "A. A+B Again?");
        assert_eq!(task.tests.len(), 2);
        assert_eq!(task.batch.as_ref().map(|b| b.size), Some(7));

        let entry = ingest_companion_task(&root, &cfg, &task).unwrap();
        assert_eq!(entry.rel_path, "cf/1999/A");
        assert_eq!(entry.meta.title, "A. A+B Again?");
        assert_eq!(entry.meta.time_limit_ms, 1000);
        assert_eq!(entry.meta.memory_limit_mb, 256);
        assert_eq!(entry.sample_count, 2);
        assert!(entry.main_cpp_created);
        assert_eq!(
            fs::read_to_string(entry.dir.join("samples/02.ans")).unwrap(),
            "18\n"
        );
    }
}

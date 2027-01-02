//! Platform display table, problem-ID deduplication, and title-to-slug helpers.
//!
//! Single source of truth for:
//! - Full platform names (identity surfaces: accounts, extensions, contest calendar, platform filter)
//! - Short platform prefixes (problem-ID surfaces: practice rows, mini window, sheets, palette)
//! - Stripping redundant problem-ID prefixes from problem titles
//! - Auto-generating ASCII slugs from Chinese/English titles via `pinyin`

use pinyin::ToPinyin;
use serde::Serialize;

/// Display metadata for a known OJ / problem platform.
#[derive(Debug, Clone, Serialize)]
pub struct PlatformDisplayInfo {
    /// Canonical lowercase platform id (e.g. `"luogu"`, `"codeforces"`, `"atcoder"`).
    pub id: String,
    /// Full name for identity surfaces (Chinese UI), e.g. `"洛谷"`, `"Codeforces"`.
    pub full_name: String,
    /// Full name for identity surfaces (English UI), e.g. `"Luogu"`, `"Codeforces"`.
    pub full_name_en: String,
    /// Short name for problem-ID surfaces (Chinese UI), e.g. `"洛谷"`, `"CF"`, `"AtCoder"`.
    pub short_name: String,
    /// Short name for problem-ID surfaces (English UI), e.g. `"Luogu"`, `"CF"`, `"AtCoder"`.
    pub short_name_en: String,
}

struct StaticPlatformEntry {
    id: &'static str,
    aliases: &'static [&'static str],
    full_name: &'static str,
    full_name_en: &'static str,
    short_name: &'static str,
    short_name_en: &'static str,
}

const PLATFORM_TABLE: &[StaticPlatformEntry] = &[
    StaticPlatformEntry {
        id: "luogu",
        aliases: &["lg", "洛谷"],
        full_name: "洛谷",
        full_name_en: "Luogu",
        short_name: "洛谷",
        short_name_en: "Luogu",
    },
    StaticPlatformEntry {
        id: "codeforces",
        aliases: &["cf"],
        full_name: "Codeforces",
        full_name_en: "Codeforces",
        short_name: "CF",
        short_name_en: "CF",
    },
    StaticPlatformEntry {
        id: "atcoder",
        aliases: &["at", "ac", "atc"],
        full_name: "AtCoder",
        full_name_en: "AtCoder",
        short_name: "AtCoder",
        short_name_en: "AtCoder",
    },
    StaticPlatformEntry {
        id: "qoj",
        aliases: &[],
        full_name: "QOJ",
        full_name_en: "QOJ",
        short_name: "QOJ",
        short_name_en: "QOJ",
    },
    StaticPlatformEntry {
        id: "nowcoder",
        aliases: &["nc", "牛客"],
        full_name: "牛客",
        full_name_en: "NowCoder",
        short_name: "牛客",
        short_name_en: "NowCoder",
    },
    StaticPlatformEntry {
        id: "vjudge",
        aliases: &["vj"],
        full_name: "VJudge",
        full_name_en: "VJudge",
        short_name: "VJudge",
        short_name_en: "VJudge",
    },
    StaticPlatformEntry {
        id: "uoj",
        aliases: &[],
        full_name: "UOJ",
        full_name_en: "UOJ",
        short_name: "UOJ",
        short_name_en: "UOJ",
    },
    StaticPlatformEntry {
        id: "loj",
        aliases: &["libreoj"],
        full_name: "LibreOJ",
        full_name_en: "LibreOJ",
        short_name: "LOJ",
        short_name_en: "LOJ",
    },
    StaticPlatformEntry {
        id: "hdu",
        aliases: &["hdoj"],
        full_name: "HDU",
        full_name_en: "HDU",
        short_name: "HDU",
        short_name_en: "HDU",
    },
    StaticPlatformEntry {
        id: "poj",
        aliases: &[],
        full_name: "POJ",
        full_name_en: "POJ",
        short_name: "POJ",
        short_name_en: "POJ",
    },
    StaticPlatformEntry {
        id: "leetcode",
        aliases: &["lc", "力扣"],
        full_name: "力扣",
        full_name_en: "LeetCode",
        short_name: "LC",
        short_name_en: "LC",
    },
    StaticPlatformEntry {
        id: "acwing",
        aliases: &[],
        full_name: "AcWing",
        full_name_en: "AcWing",
        short_name: "AcWing",
        short_name_en: "AcWing",
    },
    StaticPlatformEntry {
        id: "pta",
        aliases: &["pintia"],
        full_name: "PTA",
        full_name_en: "PTA",
        short_name: "PTA",
        short_name_en: "PTA",
    },
    StaticPlatformEntry {
        id: "codechef",
        aliases: &["cc"],
        full_name: "CodeChef",
        full_name_en: "CodeChef",
        short_name: "CodeChef",
        short_name_en: "CodeChef",
    },
    StaticPlatformEntry {
        id: "spoj",
        aliases: &[],
        full_name: "SPOJ",
        full_name_en: "SPOJ",
        short_name: "SPOJ",
        short_name_en: "SPOJ",
    },
    StaticPlatformEntry {
        id: "kattis",
        aliases: &[],
        full_name: "Kattis",
        full_name_en: "Kattis",
        short_name: "Kattis",
        short_name_en: "Kattis",
    },
    StaticPlatformEntry {
        id: "gym",
        aliases: &["cfgym", "cf-gym"],
        full_name: "CF Gym",
        full_name_en: "CF Gym",
        short_name: "CF Gym",
        short_name_en: "CF Gym",
    },
];

fn lookup_platform(platform: &str) -> Option<&'static StaticPlatformEntry> {
    let raw = platform.trim();
    if raw.is_empty() {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    PLATFORM_TABLE
        .iter()
        .find(|e| e.id == lower || e.aliases.iter().any(|&a| a == lower || a == raw))
}

/// Returns the full platform display table for frontend consumption.
pub fn platform_display_table() -> Vec<PlatformDisplayInfo> {
    PLATFORM_TABLE
        .iter()
        .map(|e| PlatformDisplayInfo {
            id: e.id.to_owned(),
            full_name: e.full_name.to_owned(),
            full_name_en: e.full_name_en.to_owned(),
            short_name: e.short_name.to_owned(),
            short_name_en: e.short_name_en.to_owned(),
        })
        .collect()
}

/// Canonical lowercase platform id if known, else trimmed lowercase input.
pub fn normalize_platform_id(platform: &str) -> String {
    if let Some(entry) = lookup_platform(platform) {
        entry.id.to_owned()
    } else {
        platform.trim().to_ascii_lowercase()
    }
}

/// Full platform name for identity surfaces (accounts, extensions, calendar, filter menus).
pub fn platform_full_name(platform: &str, english: bool) -> String {
    if let Some(entry) = lookup_platform(platform) {
        return if english {
            entry.full_name_en.to_owned()
        } else {
            entry.full_name.to_owned()
        };
    }
    let trimmed = platform.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.len() <= 4 && trimmed.chars().all(|c| c.is_ascii_alphanumeric()) {
        trimmed.to_ascii_uppercase()
    } else {
        let mut chars = trimmed.chars();
        match chars.next() {
            Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
            None => String::new(),
        }
    }
}

/// Short platform prefix for problem-ID surfaces (practice rows, mini window, sheets, palette).
///
/// Luogu is always `"洛谷"` (or `"Luogu"` in English), never `"LG"`.
pub fn platform_short_name(platform: &str, english: bool) -> String {
    if let Some(entry) = lookup_platform(platform) {
        return if english {
            entry.short_name_en.to_owned()
        } else {
            entry.short_name.to_owned()
        };
    }
    platform_full_name(platform, english)
}

/// Formats a problem key for display (e.g. `abc300_a` → `ABC300 A`, `p1000` → `P1000`).
pub fn format_problem_key_body(platform: &str, problem_key: &str) -> String {
    let key = problem_key.trim();
    if key.is_empty() {
        return String::new();
    }
    let norm = normalize_platform_id(platform);
    if norm == "atcoder"
        && let Some((contest, idx)) = key.rsplit_once('_')
        && !contest.is_empty()
        && !idx.is_empty()
    {
        return format!(
            "{} {}",
            contest.to_ascii_uppercase(),
            idx.to_ascii_uppercase()
        );
    }
    key.to_owned()
}

/// Formats a platform + problem key for problem-ID surfaces, e.g. `洛谷 P1000`, `CF 1900A`,
/// `AtCoder ABC300 A`, `QOJ 1234`.
pub fn format_platform_problem_key(platform: &str, problem_key: &str) -> String {
    format_platform_problem_key_localized(platform, problem_key, false)
}

/// Locale-aware variant of [`format_platform_problem_key`].
pub fn format_platform_problem_key_localized(
    platform: &str,
    problem_key: &str,
    english: bool,
) -> String {
    let body = format_problem_key_body(platform, problem_key);
    let norm = normalize_platform_id(platform);
    if norm.is_empty() || norm == "local" || norm == "manual" || norm == "board" {
        return body;
    }
    let prefix = platform_short_name(&norm, english);
    if body.is_empty() {
        return prefix;
    }
    // Avoid duplicating when `body` already starts with the platform prefix (e.g. `CF1900A` or `CF 1900A`).
    let body_lower = body.to_ascii_lowercase();
    let prefix_lower = prefix.to_ascii_lowercase();
    if body_lower.starts_with(&prefix_lower) {
        let rest = &body[prefix.len()..];
        if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('-') {
            return body;
        }
        if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            return format!("{prefix} {rest}");
        }
    }
    format!("{prefix} {body}")
}

/// Strips redundant platform/problem-ID prefixes from a problem title.
///
/// Examples:
/// - `("P1000 超级玛丽游戏", "P1000", Some("luogu"))` → `"超级玛丽游戏"`
/// - `("洛谷 P1000 超级玛丽游戏", "P1000", Some("luogu"))` → `"超级玛丽游戏"`
/// - `("CF1900A Cover in Water", "1900A", Some("codeforces"))` → `"Cover in Water"`
/// - `("1900A. Cover in Water", "1900A", Some("codeforces"))` → `"Cover in Water"`
/// - `("A - Cover in Water", "1900A", Some("codeforces"))` → `"Cover in Water"`
/// - `("P1000", "P1000", Some("luogu"))` → `""`
pub fn strip_problem_id_prefix(title: &str, problem_key: &str, platform: Option<&str>) -> String {
    let mut cur = title.trim();
    if cur.is_empty() {
        return String::new();
    }
    let key = problem_key.trim();
    if key.is_empty() {
        return cur.to_owned();
    }

    let mut prefixes: Vec<String> = Vec::new();
    if let Some(p) = platform {
        let norm = normalize_platform_id(p);
        if norm == "local" || norm == "manual" || norm == "board" {
            return cur.to_owned();
        }
        if !norm.is_empty() {
            let short_zh = platform_short_name(&norm, false);
            let short_en = platform_short_name(&norm, true);
            let full_zh = platform_full_name(&norm, false);
            let full_en = platform_full_name(&norm, true);
            let formatted = format_platform_problem_key_localized(&norm, key, false);
            let formatted_en = format_platform_problem_key_localized(&norm, key, true);
            prefixes.push(formatted);
            prefixes.push(formatted_en);
            for pref in [&short_zh, &short_en, &full_zh, &full_en] {
                prefixes.push(format!("{pref} {key}"));
                prefixes.push(format!("{pref}{key}"));
            }
            if let Some(entry) = lookup_platform(&norm) {
                for &alias in entry.aliases {
                    prefixes.push(format!("{alias} {key}"));
                    prefixes.push(format!("{alias}{key}"));
                }
            }
        }
    }
    let body = platform
        .map(|p| format_problem_key_body(p, key))
        .unwrap_or_else(|| key.to_owned());
    if !body.is_empty() && body != key {
        prefixes.push(body);
    }
    prefixes.push(key.to_owned());

    // Also allow stripping standalone letter label like `A.` or `A - ` when key ends with it
    // (e.g. Codeforces `1900A` with title `A. Cover in Water`, AtCoder `abc300_a` with `A - ...`).
    if let Some(p) = platform {
        let norm = normalize_platform_id(p);
        if norm == "codeforces" {
            let suffix: String = key.chars().skip_while(char::is_ascii_digit).collect();
            if !suffix.is_empty() && suffix.len() <= 2 {
                prefixes.push(suffix);
            }
        } else if norm == "atcoder"
            && let Some((_, idx)) = key.rsplit_once('_')
            && !idx.is_empty()
            && idx.len() <= 2
        {
            prefixes.push(idx.to_owned());
        }
    }

    // Sort longest first so `洛谷 P1000` is tried before `P1000`.
    prefixes.sort_by_key(|b| std::cmp::Reverse(b.len()));
    prefixes.dedup();

    // Run up to two passes so `洛谷 P1000 P1000 超级玛丽游戏` cleans both duplicates.
    for _ in 0..2 {
        let mut stripped = false;
        for pref in &prefixes {
            if pref.is_empty() {
                continue;
            }
            if let Some(rest) = strip_prefix_case_insensitive_with_boundary(cur, pref) {
                cur = rest;
                stripped = true;
                break;
            }
        }
        if !stripped || cur.is_empty() {
            break;
        }
    }

    cur.to_owned()
}

fn strip_prefix_case_insensitive_with_boundary<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let s_chars: Vec<(usize, char)> = s.char_indices().collect();
    let p_chars: Vec<char> = prefix.chars().collect();
    if p_chars.is_empty() || s_chars.len() < p_chars.len() {
        return None;
    }
    for (i, &pc) in p_chars.iter().enumerate() {
        let sc = s_chars[i].1;
        if !sc.eq_ignore_ascii_case(&pc) {
            return None;
        }
    }
    let next_byte = if s_chars.len() == p_chars.len() {
        s.len()
    } else {
        s_chars[p_chars.len()].0
    };
    let rest = &s[next_byte..];
    if rest.is_empty() {
        return Some("");
    }
    // Must be followed by a separator (whitespace, '.', ':', '-', '—', '–', '：', '、', '·').
    // Avoid stripping `P100` from `P1000 ...`.
    let first = rest.chars().next()?;
    if first.is_ascii_alphanumeric() {
        return None;
    }
    if !(first.is_whitespace()
        || matches!(first, '.' | ':' | '-' | '—' | '–' | '：' | '、' | '·' | '/'))
    {
        return None;
    }
    let trimmed = rest.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, '.' | ':' | '-' | '—' | '–' | '：' | '、' | '·' | '/')
    });
    Some(trimmed)
}

/// Converts a Chinese/English title into a lowercase kebab-case ASCII slug (`[a-z0-9-]`).
///
/// Chinese characters are transliterated to tone-less pinyin via `pinyin`. Returns an empty string
/// when the title has no transliterable characters.
pub fn slugify_title(title: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut ascii_buf = String::new();

    let flush_ascii = |buf: &mut String, out: &mut Vec<String>| {
        if !buf.is_empty() {
            out.push(std::mem::take(buf));
        }
    };

    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            ascii_buf.push(ch.to_ascii_lowercase());
        } else if let Some(py) = ch.to_pinyin() {
            flush_ascii(&mut ascii_buf, &mut parts);
            let plain = py.plain();
            if !plain.is_empty() {
                parts.push(plain.to_ascii_lowercase());
            }
        } else {
            flush_ascii(&mut ascii_buf, &mut parts);
        }
    }
    flush_ascii(&mut ascii_buf, &mut parts);

    let mut slug = parts.join("-");
    if slug.len() > 48 {
        slug.truncate(48);
        while slug.ends_with('-') {
            slug.pop();
        }
    }
    slug
}

/// Generates a unique slug from `title`.
///
/// - If `slugify_title(title)` is non-empty, returns `base`, or `base-2`, `base-3`, ... on collision.
/// - If `slugify_title(title)` is empty, falls back to `{fallback_prefix}-1`, `{fallback_prefix}-2`, ...
pub fn generate_unique_slug<F>(title: &str, fallback_prefix: &str, mut exists: F) -> String
where
    F: FnMut(&str) -> bool,
{
    let base = slugify_title(title);
    if !base.is_empty() {
        if !exists(&base) {
            return base;
        }
        for n in 2..=9999 {
            let candidate = format!("{base}-{n}");
            if !exists(&candidate) {
                return candidate;
            }
        }
    }
    let prefix = if fallback_prefix.trim().is_empty() {
        "item"
    } else {
        fallback_prefix.trim()
    };
    for n in 1..=9999 {
        let candidate = format!("{prefix}-{n}");
        if !exists(&candidate) {
            return candidate;
        }
    }
    format!("{prefix}-new")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_names_follow_two_tier_convention() {
        assert_eq!(platform_full_name("luogu", false), "洛谷");
        assert_eq!(platform_short_name("luogu", false), "洛谷");
        assert_eq!(platform_full_name("luogu", true), "Luogu");
        assert_eq!(platform_short_name("luogu", true), "Luogu");

        assert_eq!(platform_full_name("codeforces", false), "Codeforces");
        assert_eq!(platform_short_name("codeforces", false), "CF");
        assert_eq!(platform_short_name("cf", false), "CF");

        assert_eq!(platform_full_name("atcoder", false), "AtCoder");
        assert_eq!(platform_short_name("atcoder", false), "AtCoder");

        assert_eq!(platform_full_name("nowcoder", false), "牛客");
        assert_eq!(platform_short_name("nowcoder", false), "牛客");
    }

    #[test]
    fn format_platform_problem_key_examples() {
        assert_eq!(format_platform_problem_key("luogu", "P1000"), "洛谷 P1000");
        assert_eq!(
            format_platform_problem_key("codeforces", "1900A"),
            "CF 1900A"
        );
        assert_eq!(
            format_platform_problem_key("atcoder", "abc300_a"),
            "AtCoder ABC300 A"
        );
        assert_eq!(format_platform_problem_key("qoj", "1234"), "QOJ 1234");
        assert_eq!(
            format_platform_problem_key("codeforces", "CF1900A"),
            "CF 1900A"
        );
    }

    #[test]
    fn strip_problem_id_prefix_deduplicates_common_forms() {
        assert_eq!(
            strip_problem_id_prefix("P1000 超级玛丽游戏", "P1000", Some("luogu")),
            "超级玛丽游戏"
        );
        assert_eq!(
            strip_problem_id_prefix("洛谷 P1000 P1000 超级玛丽游戏", "P1000", Some("luogu")),
            "超级玛丽游戏"
        );
        assert_eq!(
            strip_problem_id_prefix("CF1900A Cover in Water", "1900A", Some("codeforces")),
            "Cover in Water"
        );
        assert_eq!(
            strip_problem_id_prefix("A. Cover in Water", "1900A", Some("codeforces")),
            "Cover in Water"
        );
        assert_eq!(strip_problem_id_prefix("P1000", "P1000", Some("luogu")), "");
        // Should not strip P100 from P1000.
        assert_eq!(
            strip_problem_id_prefix("P1000 超级玛丽游戏", "P100", Some("luogu")),
            "P1000 超级玛丽游戏"
        );
    }

    #[test]
    fn slugify_title_handles_chinese_english_and_fallback() {
        assert_eq!(slugify_title("线段树"), "xian-duan-shu");
        assert_eq!(slugify_title("Segment Tree"), "segment-tree");
        assert_eq!(
            slugify_title("树状数组 Fenwick"),
            "shu-zhuang-shu-zu-fenwick"
        );
        assert_eq!(slugify_title("!!!"), "");

        let existing = ["xian-duan-shu", "snippet-1"];
        assert_eq!(
            generate_unique_slug("线段树", "snippet", |s| existing.contains(&s)),
            "xian-duan-shu-2"
        );
        assert_eq!(
            generate_unique_slug("???", "snippet", |s| existing.contains(&s)),
            "snippet-2"
        );
    }

    #[test]
    fn normalize_platform_id_covers_all_17_platforms_and_aliases() {
        assert_eq!(PLATFORM_TABLE.len(), 17);
        for (raw, expected) in [
            ("cf", "codeforces"),
            ("Codeforces", "codeforces"),
            ("at", "atcoder"),
            ("ac", "atcoder"),
            ("atc", "atcoder"),
            ("atcoder", "atcoder"),
            ("lg", "luogu"),
            ("洛谷", "luogu"),
            ("nc", "nowcoder"),
            ("牛客", "nowcoder"),
            ("vj", "vjudge"),
            ("libreoj", "loj"),
            ("hdoj", "hdu"),
            ("lc", "leetcode"),
            ("力扣", "leetcode"),
            ("pintia", "pta"),
            ("cc", "codechef"),
            ("cfgym", "gym"),
            ("cf-gym", "gym"),
            ("qoj", "qoj"),
            ("uoj", "uoj"),
            ("poj", "poj"),
            ("acwing", "acwing"),
            ("spoj", "spoj"),
            ("kattis", "kattis"),
        ] {
            assert_eq!(normalize_platform_id(raw), expected, "raw={raw}");
        }
        assert_eq!(normalize_platform_id("  MyCustomOJ  "), "mycustomoj");
    }
}

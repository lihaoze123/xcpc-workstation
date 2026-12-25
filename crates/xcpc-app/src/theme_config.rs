//! User-global (`<dataDir>/theme.toml`) theme override loading and starter file generation.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Allowed built-in theme preset IDs (matching the desktop 3x3 preset grid order).
pub const ALLOWED_THEME_PRESETS: &[&str] = &[
    "default",
    "sage-green",
    "baby-blue",
    "lavender-mist",
    "mint-breeze",
    "rose-blush",
    "sage-meadow",
    "indigo-dusk",
    "amber-glow",
];

/// Starter template written when the user clicks "打开 theme.toml" and no file exists yet.
pub const STARTER_THEME_TOML: &str = r##"# XCPC Workstation 主题定制（所有字段均可选，保存后自动生效）
# 可选内置配色预设（preset）：
#   default | sage-green | baby-blue | lavender-mist | mint-breeze
#   rose-blush | sage-meadow | indigo-dusk | amber-glow

# [colors.light]
# primary = "#0B6989"
# background = "#FAFAFA"
# card = "#FFFFFF"
# sidebar = "#E4E4E7"

# [colors.dark]
# primary = "#0E7FA6"
# background = "#09090B"
# card = "#111113"
# sidebar = "#141417"

# [editor]
# font_family = "JetBrains Mono"
# font_size = 14
# line_height = 22

# [radius]
# base = 8
"##;

/// Allowed CSS token keys in `[colors.light]` and `[colors.dark]`.
const ALLOWED_COLOR_KEYS: &[&str] = &[
    "background",
    "foreground",
    "card",
    "card-foreground",
    "popover",
    "popover-foreground",
    "muted",
    "muted-foreground",
    "border",
    "input",
    "primary",
    "primary-foreground",
    "accent",
    "accent-foreground",
    "secondary",
    "secondary-foreground",
    "sidebar",
    "sidebar-primary",
    "chart-4",
    "chart-5",
    "ring",
    "destructive",
];

#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ThemeColorEntryJs {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ThemeOverridesJs {
    pub preset: Option<String>,
    pub light_colors: Vec<ThemeColorEntryJs>,
    pub dark_colors: Vec<ThemeColorEntryJs>,
    pub radius: Option<f64>,
    pub editor_font_family: Option<String>,
    pub editor_font_size: Option<f64>,
    pub editor_line_height: Option<f64>,
    /// Absolute path of the active global `theme.toml`, if present.
    pub active_path: Option<String>,
}

/// Normalizes a raw preset string (`trim()` + ASCII lowercase) and checks it against
/// [`ALLOWED_THEME_PRESETS`].
pub fn normalize_theme_preset(raw: &str) -> Option<&'static str> {
    let lowered = raw.trim().to_ascii_lowercase();
    ALLOWED_THEME_PRESETS
        .iter()
        .copied()
        .find(|&p| p == lowered)
}

/// Returns `true` when `raw` (after `trim()` + ASCII lowercase) is one of [`ALLOWED_THEME_PRESETS`].
pub fn is_valid_theme_preset(raw: &str) -> bool {
    normalize_theme_preset(raw).is_some()
}

/// Loads user-global `<dataDir>/theme.toml` if present.
pub fn load_theme_overrides(data_dir: Option<&Path>) -> ThemeOverridesJs {
    load_theme_overrides_layered(data_dir, None, None)
}

#[derive(Default)]
struct ThemeAccumulator {
    preset: Option<String>,
    light: HashMap<String, String>,
    dark: HashMap<String, String>,
    radius: Option<f64>,
    editor_font_family: Option<String>,
    editor_font_size: Option<f64>,
    editor_line_height: Option<f64>,
    active_path: Option<PathBuf>,
}

impl ThemeAccumulator {
    fn apply_file(&mut self, path: PathBuf) {
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return;
        };
        self.active_path = Some(path);
        let Ok(table) = toml::from_str::<toml::Table>(&raw) else {
            return;
        };
        if let Some(p) = table
            .get("preset")
            .and_then(toml::Value::as_str)
            .and_then(normalize_theme_preset)
        {
            self.preset = Some(p.to_owned());
        }
        if let Some(colors) = table.get("colors").and_then(toml::Value::as_table) {
            if let Some(tbl) = colors.get("light").and_then(toml::Value::as_table) {
                merge_colors(&mut self.light, tbl);
            }
            if let Some(tbl) = colors.get("dark").and_then(toml::Value::as_table) {
                merge_colors(&mut self.dark, tbl);
            }
        }
        if let Some(rad) = table.get("radius").and_then(toml::Value::as_table) {
            let v = rad.get("base").or_else(|| rad.get("md")).and_then(as_f64);
            if let Some(r) = v
                && r.is_finite()
                && (0.0..=20.0).contains(&r)
            {
                self.radius = Some(r);
            }
        }
        if let Some(ed) = table.get("editor").and_then(toml::Value::as_table) {
            if let Some(fam) = ed
                .get("font_family")
                .or_else(|| ed.get("font-family"))
                .and_then(toml::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                self.editor_font_family = Some(fam.to_owned());
            }
            if let Some(sz) = ed
                .get("font_size")
                .or_else(|| ed.get("font-size"))
                .and_then(as_f64)
                && sz.is_finite()
                && (11.0..=22.0).contains(&sz)
            {
                self.editor_font_size = Some(sz);
            }
            if let Some(lh) = ed
                .get("line_height")
                .or_else(|| ed.get("line-height"))
                .and_then(as_f64)
                && lh.is_finite()
                && (16.0..=36.0).contains(&lh)
            {
                self.editor_line_height = Some(lh);
            }
        }
    }
}

/// Loads layered theme overrides in precedence order (spec §2.4):
///
/// 1. Built-in default
/// 2. `theme_preset`: `profile_theme_preset` (from `.xcpc/profile.toml`) overrides `<dataDir>/theme.toml`
/// 3. `<dataDir>/theme.toml` (`[colors.*]`, `[editor]`, `[radius]`)
/// 4. `<workspace>/.xcpc/theme.toml` (when present, overrides preset, colors, editor, radius)
pub fn load_theme_overrides_layered(
    data_dir: Option<&Path>,
    workspace_root: Option<&Path>,
    profile_theme_preset: Option<&str>,
) -> ThemeOverridesJs {
    let mut acc = ThemeAccumulator::default();

    // Layer 1: global <dataDir>/theme.toml
    if let Some(path) = data_dir.map(|d| d.join("theme.toml")) {
        acc.apply_file(path);
    }

    // Layer 2: .xcpc/profile.toml `appearance.theme_preset` overrides global theme.toml preset
    if let Some(p) = profile_theme_preset.and_then(normalize_theme_preset) {
        acc.preset = Some(p.to_owned());
    }

    // Layer 3: <workspace>/.xcpc/theme.toml overrides everything above when present
    if let Some(path) = workspace_root.map(|ws| ws.join(xcpc_storage::WORKSPACE_THEME_REL_PATH)) {
        acc.apply_file(path);
    }

    let to_sorted = |map: HashMap<String, String>| {
        let mut out: Vec<ThemeColorEntryJs> = map
            .into_iter()
            .map(|(key, value)| ThemeColorEntryJs { key, value })
            .collect();
        out.sort_by(|a, b| a.key.cmp(&b.key));
        out
    };

    ThemeOverridesJs {
        preset: acc.preset,
        light_colors: to_sorted(acc.light),
        dark_colors: to_sorted(acc.dark),
        radius: acc.radius,
        editor_font_family: acc.editor_font_family,
        editor_font_size: acc.editor_font_size,
        editor_line_height: acc.editor_line_height,
        active_path: acc.active_path.map(|p| p.display().to_string()),
    }
}

/// Ensures `<dataDir>/theme.toml` exists and returns its absolute path.
pub fn ensure_theme_file(data_dir: Option<&Path>) -> Result<PathBuf, String> {
    let dir =
        data_dir.ok_or_else(|| "当前环境未配置应用数据目录，无法创建 theme.toml".to_owned())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("无法创建配置目录：{e}"))?;
    let path = dir.join("theme.toml");
    if !path.is_file() {
        xcpc_storage::write_atomic(&path, STARTER_THEME_TOML.as_bytes())
            .map_err(|e| format!("无法写入 theme.toml：{e}"))?;
    }
    Ok(path)
}

/// Atomically updates the top-level `preset = "<id>"` entry in `<dataDir>/theme.toml`,
/// preserving existing comments, formatting, and all other sections (`[editor]`, `[radius]`,
/// `[colors.*]`).
pub fn set_theme_preset(data_dir: Option<&Path>, preset: &str) -> Result<ThemeOverridesJs, String> {
    let normalized = normalize_theme_preset(preset).ok_or_else(|| {
        format!(
            "未知的主题预设 \"{}\"，可选值：{}",
            preset.trim(),
            ALLOWED_THEME_PRESETS.join(", ")
        )
    })?;

    let dir =
        data_dir.ok_or_else(|| "当前环境未配置应用数据目录，无法保存 theme.toml".to_owned())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("无法创建配置目录：{e}"))?;
    let path = dir.join("theme.toml");

    let base_content = if path.is_file() {
        std::fs::read_to_string(&path).map_err(|e| format!("无法读取 theme.toml：{e}"))?
    } else {
        STARTER_THEME_TOML.to_owned()
    };

    let updated = upsert_top_level_preset(&base_content, normalized);
    xcpc_storage::write_atomic(&path, updated.as_bytes())
        .map_err(|e| format!("无法写入 theme.toml：{e}"))?;

    Ok(load_theme_overrides(Some(dir)))
}

/// Inserts or replaces the top-level `preset = "<preset>"` line before the first `[table]`
/// header, preserving comments, blank lines, line endings, and all other sections verbatim.
fn upsert_top_level_preset(raw: &str, preset: &str) -> String {
    let (bom, content) = match raw.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", raw),
    };
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let mut lines: Vec<String> = content.split_inclusive('\n').map(str::to_owned).collect();
    let first_table = lines
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .unwrap_or(lines.len());

    // 1. Replace existing uncommented top-level `preset = ...` assignment in place.
    for line in &mut lines[..first_table] {
        if is_preset_assignment_line(line) {
            *line = replace_preset_line(line, preset);
            return format!("{bom}{}", lines.concat());
        }
    }

    // 2. Otherwise insert right after the leading comment block (and before `first_table`).
    let mut insert_at = 0;
    while insert_at < first_table && lines[insert_at].trim().is_empty() {
        insert_at += 1;
    }
    while insert_at < first_table && lines[insert_at].trim_start().starts_with('#') {
        insert_at += 1;
    }

    if insert_at > 0 && !lines[insert_at - 1].ends_with('\n') {
        lines[insert_at - 1].push_str(eol);
    }

    let next_is_table = insert_at < lines.len() && lines[insert_at].trim_start().starts_with('[');
    let inserted = if next_is_table {
        format!("preset = \"{preset}\"{eol}{eol}")
    } else {
        format!("preset = \"{preset}\"{eol}")
    };
    lines.insert(insert_at, inserted);
    format!("{bom}{}", lines.concat())
}

fn is_preset_assignment_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return false;
    }
    let Some(rest) = trimmed.strip_prefix("preset") else {
        return false;
    };
    rest.trim_start_matches([' ', '\t']).starts_with('=')
}

fn replace_preset_line(line: &str, preset: &str) -> String {
    let (body, eol) = split_eol(line);
    let indent_len = body.len() - body.trim_start().len();
    let indent = &body[..indent_len];
    match extract_inline_comment(&body[indent_len..]) {
        Some(comment) => format!("{indent}preset = \"{preset}\"{comment}{eol}"),
        None => format!("{indent}preset = \"{preset}\"{eol}"),
    }
}

fn split_eol(line: &str) -> (&str, &str) {
    if let Some(body) = line.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = line.strip_suffix('\n') {
        (body, "\n")
    } else {
        (line, "")
    }
}

fn extract_inline_comment(trimmed_line: &str) -> Option<&str> {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    let mut last_non_ws_end = 0;

    for (idx, ch) in trimmed_line.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
                last_non_ws_end = idx + ch.len_utf8();
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
                last_non_ws_end = idx + ch.len_utf8();
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '#' => return Some(&trimmed_line[last_non_ws_end..]),
            c if !c.is_whitespace() => last_non_ws_end = idx + c.len_utf8(),
            _ => {}
        }
    }
    None
}

fn merge_colors(dest: &mut HashMap<String, String>, tbl: &toml::Table) {
    for (k, v) in tbl {
        let key = k.trim();
        if !ALLOWED_COLOR_KEYS.contains(&key) {
            continue;
        }
        if let Some(val) = v.as_str().map(str::trim)
            && is_valid_hex_color(val)
        {
            dest.insert(key.to_owned(), val.to_owned());
        }
    }
}

fn is_valid_hex_color(s: &str) -> bool {
    let Some(hex) = s.strip_prefix('#') else {
        return false;
    };
    matches!(hex.len(), 3 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn as_f64(v: &toml::Value) -> Option<f64> {
    v.as_float().or_else(|| v.as_integer().map(|i| i as f64))
}

use nsh_core::JsonValue;
use nsh_core::element::{JsValue, TsTypes};
use xcpc_domain::Patch;

use xcpc_app::{ContestMetaPatchJs, OverridePatchJs, ProblemMetaPatchJs};

#[test]
fn tristate_patch_types_declare_valid_ts_interfaces_and_decode_keep_clear_set() {
    let mut types = TsTypes::default();
    assert_eq!(
        ProblemMetaPatchJs::ts_type(&mut types),
        "ProblemMetaPatchJs"
    );
    assert_eq!(
        ContestMetaPatchJs::ts_type(&mut types),
        "ContestMetaPatchJs"
    );
    assert_eq!(OverridePatchJs::ts_type(&mut types), "OverridePatchJs");

    // Verify tri-state decoding via nsh_core's JsonHost: omitted -> Keep, null -> Clear, value -> Set.
    let ov_json: JsonValue = r#"{"title":"New Title","time":null,"showMetadata":false}"#
        .parse()
        .unwrap();
    let ov: OverridePatchJs = nsh_core::element::from_json(&ov_json).unwrap();
    assert_eq!(ov.title, Patch::Set("New Title".into()));
    assert_eq!(ov.time, Patch::Clear);
    assert_eq!(ov.memory, Patch::Keep);
    assert_eq!(ov.input, Patch::Keep);
    assert_eq!(ov.output, Patch::Keep);
    assert_eq!(ov.show_metadata, Patch::Set(false));

    let pm_json: JsonValue = r#"{"title":"T","difficulty":null,"author":"Bob","memory":"512MB"}"#
        .parse()
        .unwrap();
    let pm: ProblemMetaPatchJs = nsh_core::element::from_json(&pm_json).unwrap();
    assert_eq!(pm.title.as_deref(), Some("T"));
    assert_eq!(pm.difficulty, Patch::Clear);
    assert_eq!(pm.author, Patch::Set("Bob".into()));
    assert_eq!(pm.time, Patch::Keep);
    assert_eq!(pm.memory, Patch::Set("512MB".into()));

    let cm_json: JsonValue = r#"{"location":null,"cover":true,"blankPages":false}"#
        .parse()
        .unwrap();
    let cm: ContestMetaPatchJs = nsh_core::element::from_json(&cm_json).unwrap();
    assert_eq!(cm.name, None);
    assert_eq!(cm.location, Patch::Clear);
    assert_eq!(cm.date, Patch::Keep);
    assert_eq!(cm.cover, Patch::Set(true));
    assert_eq!(cm.blank_pages, Some(false));
}

fn scan_design_token_violations(rel: &str, text: &str) -> Vec<String> {
    const STYLE_PROPS: &[&str] = &[
        "fontSize",
        "fontWeight",
        "gap",
        "columnGap",
        "rowGap",
        "padding",
        "paddingTop",
        "paddingBottom",
        "paddingLeft",
        "paddingRight",
        "paddingHorizontal",
        "paddingVertical",
        "margin",
        "marginTop",
        "marginBottom",
        "marginLeft",
        "marginRight",
        "marginHorizontal",
        "marginVertical",
        "borderRadius",
        "borderTopLeftRadius",
        "borderTopRightRadius",
        "borderBottomLeftRadius",
        "borderBottomRightRadius",
    ];

    const SELECTION_COND_IDENTS: &[&str] = &[
        "isActive",
        "active",
        "isSelected",
        "selected",
        "isCurrent",
        "current",
        "isSel",
        "scopeMatches",
        "hovered",
        "focused",
    ];

    fn is_ident_char(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
    }

    fn exemption_status(line: &str, prev: Option<&str>) -> Option<bool> {
        for candidate in [Some(line), prev].into_iter().flatten() {
            if let Some(pos) = candidate.find("token-exempt:") {
                let reason = candidate[pos + "token-exempt:".len()..]
                    .trim()
                    .trim_end_matches("*/}")
                    .trim_end_matches("*/")
                    .trim();
                return Some(!reason.is_empty());
            }
        }
        None
    }

    fn parse_numeric_after_colon(s: &str) -> Option<&str> {
        let rest = s.trim_start();
        let rest = rest.strip_prefix(':')?.trim_start();
        let bytes = rest.as_bytes();
        let mut idx = 0;
        if idx < bytes.len() && bytes[idx] == b'-' {
            idx += 1;
        }
        let digit_start = idx;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            idx += 1;
        }
        if idx == digit_start {
            return None;
        }
        if idx < bytes.len() && bytes[idx] == b'.' {
            idx += 1;
            let frac_start = idx;
            while idx < bytes.len() && bytes[idx].is_ascii_digit() {
                idx += 1;
            }
            if idx == frac_start {
                return None;
            }
        }
        if idx < bytes.len() && is_ident_char(bytes[idx]) {
            return None;
        }
        Some(&rest[..idx])
    }

    fn has_brand_tinted_class(line: &str) -> Option<&'static str> {
        for prefix in ["bg-primary/", "border-primary/"] {
            let mut offset = 0;
            while let Some(pos) = line[offset..].find(prefix) {
                let abs = offset + pos;
                offset = abs + prefix.len();
                let before_ok = abs == 0
                    || matches!(
                        line.as_bytes()[abs - 1],
                        b' ' | b'\t' | b'"' | b'\'' | b'`' | b':'
                    );
                if before_ok
                    && line[offset..]
                        .bytes()
                        .next()
                        .is_some_and(|b| b.is_ascii_digit())
                {
                    return Some(prefix);
                }
            }
        }
        None
    }

    fn has_solid_bg(line: &str) -> bool {
        let bytes = line.as_bytes();
        for needle in ["bg-primary", "bg-destructive"] {
            let mut offset = 0;
            while let Some(pos) = line[offset..].find(needle) {
                let abs = offset + pos;
                offset = abs + needle.len();
                let before_ok =
                    abs == 0 || matches!(bytes[abs - 1], b' ' | b'\t' | b'"' | b'\'' | b'`');
                let after_ok = offset >= bytes.len()
                    || matches!(bytes[offset], b' ' | b'\t' | b'"' | b'\'' | b'`');
                if before_ok && after_ok {
                    return true;
                }
            }
        }
        false
    }

    fn has_non_solid_focus_ring(line: &str) -> bool {
        if line.contains("SOLID_FOCUS_RING") {
            return false;
        }
        if line.contains("focus-visible:ring-ring") {
            return true;
        }
        let bytes = line.as_bytes();
        let mut offset = 0;
        while let Some(pos) = line[offset..].find("FOCUS_RING") {
            let abs = offset + pos;
            offset = abs + "FOCUS_RING".len();
            let before_ok = abs == 0 || !is_ident_char(bytes[abs - 1]);
            let after_ok = offset >= bytes.len() || !is_ident_char(bytes[offset]);
            if before_ok && after_ok {
                return true;
            }
        }
        false
    }

    fn has_selection_weight_jitter(line: &str) -> bool {
        let Some(q_pos) = line.find('?') else {
            return false;
        };
        let after_q = &line[q_pos + 1..];
        let toggles_weight = (after_q.contains("FONT_WEIGHT.semibold")
            && after_q.contains("FONT_WEIGHT.regular"))
            && after_q.contains(':');
        if !toggles_weight {
            return false;
        }
        let before_q = &line[..q_pos];
        let bytes = before_q.as_bytes();
        for &ident in SELECTION_COND_IDENTS {
            let mut offset = 0;
            while let Some(pos) = before_q[offset..].find(ident) {
                let abs = offset + pos;
                offset = abs + ident.len();
                let before_ok = abs == 0 || !is_ident_char(bytes[abs - 1]);
                let after_ok = offset >= bytes.len() || !is_ident_char(bytes[offset]);
                if before_ok && after_ok {
                    return true;
                }
            }
        }
        false
    }

    // BuildConsole.tsx handled in parallel P1 PR
    let skip_build_console_craft = rel.ends_with("src/ui/studio/BuildConsole.tsx");
    let is_editor_theme = rel.ends_with("src/ui/editor/SourceEditor.tsx")
        || rel.ends_with("src/ui/editor/RichMarkdownEditor.tsx");

    let mut violations = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    for (i, &line) in lines.iter().enumerate() {
        let prev = if i > 0 { Some(lines[i - 1]) } else { None };
        match exemption_status(line, prev) {
            Some(true) => continue,
            Some(false) => {
                violations.push(format!("{rel}:{}: empty token-exempt reason", i + 1));
                continue;
            }
            None => {}
        }

        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with('*') {
            continue;
        }

        let bytes = line.as_bytes();
        // 1. Raw style property numeric literals
        for &prop in STYLE_PROPS {
            let mut offset = 0;
            while let Some(pos) = line[offset..].find(prop) {
                let abs = offset + pos;
                offset = abs + prop.len();
                if abs > 0 && is_ident_char(bytes[abs - 1]) {
                    continue;
                }
                if let Some(num) = parse_numeric_after_colon(&line[offset..]) {
                    violations.push(format!("{rel}:{}: raw {prop}: {num}", i + 1));
                }
            }
        }

        // 2. Raw control heights (18..=40)
        let mut offset = 0;
        while let Some(pos) = line[offset..].find("height") {
            let abs = offset + pos;
            offset = abs + "height".len();
            if abs > 0 && is_ident_char(bytes[abs - 1]) {
                continue;
            }
            if let Some(num) = parse_numeric_after_colon(&line[offset..])
                && let Ok(v) = num.parse::<u32>()
                && (18..=40).contains(&v)
            {
                violations.push(format!("{rel}:{}: raw control height: {num}", i + 1));
            }
        }

        // 3. Raw <Icon size={number}> or strokeWidth=
        if let Some(icon_pos) = line.find("<Icon") {
            let tag = &line[icon_pos..];
            if let Some(sz_pos) = tag.find("size={") {
                let inner = tag[sz_pos + "size={".len()..].trim_start();
                if inner.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
                    violations.push(format!("{rel}:{}: raw numeric <Icon size={{...}}>", i + 1));
                }
            }
            if tag.contains("strokeWidth=") {
                violations.push(format!("{rel}:{}: caller <Icon strokeWidth=...>", i + 1));
            }
        }

        // 4. Brand-tinted surface/border classes (`bg-primary/*`, `border-primary/*`)
        if !is_editor_theme
            && !line.contains("handleClass=")
            && let Some(prefix) = has_brand_tinted_class(line)
        {
            violations.push(format!(
                "{rel}:{}: brand-tinted `{prefix}*` class violates neutral surface color budget",
                i + 1
            ));
        }

        // 5. Solid `bg-primary` / `bg-destructive` paired with `FOCUS_RING` instead of `SOLID_FOCUS_RING`
        if !skip_build_console_craft && has_solid_bg(line) && has_non_solid_focus_ring(line) {
            violations.push(format!(
                "{rel}:{}: solid bg-primary/bg-destructive control must use SOLID_FOCUS_RING, not FOCUS_RING",
                i + 1
            ));
        }

        // 6. Selection-state fontWeight jitter toggles
        if !skip_build_console_craft && has_selection_weight_jitter(line) {
            violations.push(format!(
                "{rel}:{}: selection-state fontWeight ternary causes horizontal text jitter (keep constant weight)",
                i + 1
            ));
        }
    }
    violations
}

#[test]
fn static_ui_design_token_guardrail() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![manifest.join("App.tsx")];
    let mut stack = vec![manifest.join("src/ui")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path.file_name().and_then(|s| s.to_str());
                if dir_name == Some("tokens") || dir_name == Some(".nsh") {
                    continue;
                }
                stack.push(path);
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !name.ends_with(".tsx") || name.ends_with(".test.tsx") || name == "BrandIcon.tsx" {
                continue;
            }
            files.push(path);
        }
    }

    let mut violations = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(manifest)
            .unwrap_or(&path)
            .display()
            .to_string();
        let text = std::fs::read_to_string(&path).unwrap();
        violations.extend(scan_design_token_violations(&rel, &text));
    }

    assert!(
        violations.is_empty(),
        "Phase 6D §2.4 design token & UI craft guardrail violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn static_ui_design_token_guardrail_rejects_ui_craft_violations() {
    let bad = r#"
        <View class="bg-primary/10 border border-primary/40" />
        <Pressable class={`bg-primary text-primary-foreground ${FOCUS_RING}`} />
        <Pressable class="bg-destructive text-destructive-foreground focus-visible:ring-ring" />
        <Text style={{ fontWeight: isActive() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular }}>Tab</Text>
    "#;
    let found = scan_design_token_violations("fixture.tsx", bad);
    assert_eq!(found.len(), 4, "expected 4 violations, got: {found:#?}");

    let good = r#"
        <Pressable class={`bg-primary text-primary-foreground ${SOLID_FOCUS_RING}`} />
        <Pressable class={`hover:bg-destructive/15 ${FOCUS_RING}`} />
        <ResizablePanelGroup handleClass="w-px bg-border group-hover:bg-primary/50" />
        <Text style={{ fontWeight: isHeader ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular }}>Header</Text>
        <Text style={{ fontWeight: row().isRead ? FONT_WEIGHT.regular : FONT_WEIGHT.semibold }}>Feed</Text>
        <View class="bg-primary/20" /> // token-exempt: explicit resize indicator
    "#;
    let clean = scan_design_token_violations("fixture.tsx", good);
    assert!(clean.is_empty(), "expected 0 violations, got: {clean:#?}");
}

#[test]
fn static_ui_i18n_no_inline_helper_guardrail() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    let mut stack = vec![manifest.join("src/ui")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path.file_name().and_then(|s| s.to_str());
                if dir_name == Some(".nsh") {
                    continue;
                }
                stack.push(path);
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !name.ends_with(".tsx") || name.ends_with(".test.tsx") {
                continue;
            }
            files.push(path);
        }
    }

    fn is_ident_char(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
    }

    const BANNED_HELPERS: &[&str] = &["zhEn(", "edText("];
    let mut violations = Vec::new();
    for path in files {
        let rel = path.strip_prefix(manifest).unwrap_or(&path).display();
        let text = std::fs::read_to_string(&path).unwrap();
        for (i, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") || trimmed.starts_with('*') {
                continue;
            }
            let bytes = line.as_bytes();
            for &needle in BANNED_HELPERS {
                let mut offset = 0;
                while let Some(pos) = line[offset..].find(needle) {
                    let abs = offset + pos;
                    offset = abs + needle.len();
                    if abs > 0 && is_ident_char(bytes[abs - 1]) {
                        continue;
                    }
                    violations.push(format!(
                        "{rel}:{}: banned inline i18n helper `{needle}` (use centralized `t()` keys in src/ui/i18n/)",
                        i + 1
                    ));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "i18n inline copy helper guardrail violations:\n{}",
        violations.join("\n")
    );
}

/// Phase 9D G-6 (7): business UI code may not use the monospace stack for dates, times or
/// counters (body font + `tabular-nums` instead; monospace is for code, paths and logs), hand-roll a
/// 52pt page header (`Toolbar` / `DetailHeader` own it), write corner radii as Tailwind arbitrary
/// pixel classes (`rounded-[6px]`), or size a left column with a bare number (`SIDEBAR` tokens).
/// Checks run per JSX opening tag; `token-exempt: <reason>` inside the tag or on the line before it
/// exempts that tag.
#[test]
fn static_ui_convergence_guardrail() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![manifest.join("App.tsx")];
    let mut stack = vec![manifest.join("src/ui")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path.file_name().and_then(|s| s.to_str());
                if dir_name == Some("tokens") || dir_name == Some(".nsh") {
                    continue;
                }
                stack.push(path);
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !name.ends_with(".tsx") || name.ends_with(".test.tsx") || name.contains("Harness") {
                continue;
            }
            files.push(path);
        }
    }

    /// The JSX opening tags of `text`: (start byte offset, tag text through its closing `>`).
    fn opening_tags(text: &str) -> Vec<(usize, &str)> {
        let bytes = text.as_bytes();
        let mut tags = Vec::new();
        let mut i = 0;
        while i + 1 < bytes.len() {
            if bytes[i] == b'<' && bytes[i + 1].is_ascii_uppercase() {
                let start = i;
                let mut depth = 0i32;
                let mut quote: Option<u8> = None;
                let mut j = i + 1;
                while j < bytes.len() {
                    let b = bytes[j];
                    if let Some(q) = quote {
                        if b == q {
                            quote = None;
                        }
                    } else if depth == 0 && b == b'"' {
                        quote = Some(b);
                    } else if b == b'{' {
                        depth += 1;
                    } else if b == b'}' {
                        depth -= 1;
                    } else if b == b'>' && depth == 0 {
                        break;
                    }
                    j += 1;
                }
                let end = (j + 1).min(bytes.len());
                tags.push((start, &text[start..end]));
                i = start + 1;
            } else {
                i += 1;
            }
        }
        tags
    }

    fn has_bare_number_after(hay: &str, key: &str) -> bool {
        let bytes = hay.as_bytes();
        let mut offset = 0;
        while let Some(pos) = hay[offset..].find(key) {
            let abs = offset + pos;
            offset = abs + key.len();
            if abs > 0 && (bytes[abs - 1].is_ascii_alphanumeric() || bytes[abs - 1] == b'_') {
                continue;
            }
            if hay[offset..]
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_digit())
            {
                return true;
            }
        }
        false
    }

    fn exempt(text: &str, start: usize, tag: &str) -> bool {
        let line_start = text[..start].rfind('\n').map_or(0, |p| p + 1);
        let prev_start = text[..line_start.saturating_sub(1)]
            .rfind('\n')
            .map_or(0, |p| p + 1);
        let before = &text[prev_start..start];
        tag.contains("token-exempt:") || before.contains("token-exempt:")
    }

    let mut violations = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(manifest)
            .unwrap_or(&path)
            .display()
            .to_string();
        let text = std::fs::read_to_string(&path).unwrap();
        let line_of = |offset: usize| text[..offset].matches('\n').count() + 1;
        let is_layout = rel.ends_with("src/ui/layout.tsx");

        for (start, full_tag) in opening_tags(&text) {
            if exempt(&text, start, full_tag) {
                continue;
            }
            // Only the tag's own attributes: stop at JSX nested in an attribute (`else={<View …>}`).
            let own_end = full_tag
                .as_bytes()
                .windows(2)
                .skip(1)
                .position(|w| w[0] == b'<' && w[1].is_ascii_uppercase())
                .map_or(full_tag.len(), |p| p + 1);
            let tag = &full_tag[..own_end];
            let line = line_of(start);
            let mono = tag.contains("MONO") || tag.contains("monoFont(");
            if mono && tag.contains("tabular-nums") {
                violations.push(format!(
                    "{rel}:{line}: monospace for numbers (dates / times / counters use the body font + tabular-nums)"
                ));
            }
            if !is_layout
                && tag.contains("height: TOOLBAR")
                && (tag.contains("borderBottomWidth")
                    || tag.contains("border-b ")
                    || tag.contains("border-b\""))
            {
                violations.push(format!(
                    "{rel}:{line}: hand-built 52pt page header (use Toolbar / DetailHeader / SpaceTabs)"
                ));
            }
            if has_bare_number_after(tag, "width: ")
                && (tag.contains("borderRightWidth")
                    || tag.contains("border-r ")
                    || tag.contains("border-r\""))
            {
                violations.push(format!(
                    "{rel}:{line}: bare left-column width (use SIDEBAR tokens)"
                ));
            }
        }
        let mut offset = 0;
        while let Some(pos) = text[offset..].find("rounded-[") {
            let abs = offset + pos;
            offset = abs + "rounded-[".len();
            if text[offset..]
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_digit())
            {
                violations.push(format!(
                    "{rel}:{}: arbitrary pixel radius class (use RADIUS tokens)",
                    line_of(abs)
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Phase 9D G-6 convergence guardrail violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn static_ui_motion_guardrail() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![manifest.join("App.tsx")];
    let mut stack = vec![manifest.join("src/ui")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path.file_name().and_then(|s| s.to_str());
                if dir_name == Some("tokens") || dir_name == Some(".nsh") {
                    continue;
                }
                stack.push(path);
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if (!name.ends_with(".ts") && !name.ends_with(".tsx"))
                || name.ends_with(".test.ts")
                || name.ends_with(".test.tsx")
            {
                continue;
            }
            // Documented motion exceptions (design-system.md §8):
            // - Brand intro animation (EXPO curve): BrandIcon.tsx, NoWorkspaceView.tsx
            // - Preview canvas crossfade (90ms) & wheel zoom damping (~120ms): studio/PreviewCanvas.tsx
            if name == "BrandIcon.tsx"
                || name == "NoWorkspaceView.tsx"
                || name == "PreviewCanvas.tsx"
            {
                continue;
            }
            files.push(path);
        }
    }

    let mut violations = Vec::new();
    for path in files {
        let rel = path.strip_prefix(manifest).unwrap_or(&path).display();
        let text = std::fs::read_to_string(&path).unwrap();
        for (i, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") || trimmed.starts_with("*") {
                continue;
            }
            if line.contains("transitionDuration") && line.contains("ms(") {
                violations.push(format!("{rel}:{}: raw transitionDuration: ms(...)", i + 1));
            }
            if line.contains("\"spring(") || line.contains("'spring(") || line.contains("`spring(")
            {
                violations.push(format!("{rel}:{}: inline spring(...) string", i + 1));
            }
            if line.contains("reduceMotion(") {
                violations.push(format!(
                    "{rel}:{}: direct reduceMotion() call (use tokens/motion.ts)",
                    i + 1
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Phase 6G §4 motion guardrail violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn static_ui_metadata_no_muted_guardrail() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));

    // v0.12 V2 guardrail (design-system.md §3.1): metadata slots (problem IDs, limits,
    // timestamps, sources/platforms, setting/section descriptions) must use
    // `text-secondary-foreground`, never `text-muted-foreground` (reserved for placeholders,
    // disabled states, shortcut hints, and counts).
    let metadata_slots: &[(&str, &str, &str)] = &[
        (
            "src/ui/layout.tsx",
            "Section description",
            "{props.description}",
        ),
        (
            "src/ui/training/OverviewSection.tsx",
            "SectionTitle summary",
            "{props.summary!}",
        ),
        (
            "src/ui/training/OverviewSection.tsx",
            "SubTitle",
            "{props.title}",
        ),
        (
            "src/ui/training/ProblemRow.tsx",
            "ProblemRow key",
            "{keyLabel()}",
        ),
        (
            "src/ui/training/ProblemRow.tsx",
            "ProblemRow note",
            "{noteText()}",
        ),
        (
            "src/ui/training/PracticeTab.tsx",
            "PracticeRow code",
            "{props.code}",
        ),
        (
            "src/ui/training/PracticeTab.tsx",
            "SectionHeader platform",
            "platformDisplayName(props.section.platform",
        ),
        (
            "src/ui/training/PracticeDetailPane.tsx",
            "PropRow label",
            "{props.label}",
        ),
        (
            "src/ui/training/PracticeDetailPane.tsx",
            "detail code",
            "{codeText()}",
        ),
        (
            "src/ui/training/PracticeDetailPane.tsx",
            "detail limits",
            "{limitsLabel()}",
        ),
        (
            "src/ui/training/PracticeDetailPane.tsx",
            "submission language",
            "{s().language ?? \"\"}",
        ),
        (
            "src/ui/training/PracticeDetailPane.tsx",
            "submission time",
            "formatRelUnix(s().submittedAt",
        ),
        (
            "src/ui/info/ScheduleView.tsx",
            "schedule timestamp",
            "formatScheduleDateTime(item().startTime",
        ),
        (
            "src/ui/info/ScheduleView.tsx",
            "schedule duration",
            "formatDuration(item().durationSec",
        ),
        (
            "src/ui/info/ScheduleView.tsx",
            "schedule countdown",
            "formatScheduleCountdown(item().startTime",
        ),
        ("src/ui/info/FeedView.tsx", "feed source", "{sourceLabel()}"),
        ("src/ui/info/FeedView.tsx", "feed timestamp", "{ts()}"),
        ("src/ui/info/FeedView.tsx", "feed author", "{item().author}"),
        (
            "src/ui/info/FeedView.tsx",
            "feed absolute time",
            "{absTime()}",
        ),
        (
            "src/ui/info/BoardView.tsx",
            "board row date",
            "boardRowDate(c, p.sectionLabel)",
        ),
        (
            "src/ui/info/BoardView.tsx",
            "board VP clock",
            "remaining: formatVpRemainingHm(",
        ),
        (
            "src/ui/info/BoardView.tsx",
            "board run timestamp",
            "formatRunTimestamp(entry.timestampSeconds)",
        ),
        (
            "src/ui/library/cells.tsx",
            "library problem id",
            "{props.row.id}",
        ),
        ("src/ui/library/cells.tsx", "library tags", "{tagText()}"),
        (
            "src/ui/notes/NotesView.tsx",
            "note timestamp",
            "formatRelativeTime(created(), locale())",
        ),
        (
            "src/ui/practice/PracticeSettings.tsx",
            "PracticeSettings hint",
            "{props.hint ?? \"\"}",
        ),
        (
            "src/ui/ai/AiSettingsPane.tsx",
            "AiSettingsPane hint",
            "{props.hint ?? \"\"}",
        ),
    ];

    let mut violations = Vec::new();
    for &(rel, slot_name, needle) in metadata_slots {
        let path = manifest.join(rel);
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {rel}: {e}"));
        let lines: Vec<&str> = text.lines().collect();
        let mut matched = false;
        for (idx, line) in lines.iter().enumerate() {
            if !line.contains(needle) {
                continue;
            }
            matched = true;
            // Walk back up to 8 lines to the enclosing <Text / <TruncText opening tag.
            let start = idx.saturating_sub(8);
            for j in (start..=idx).rev() {
                let candidate = lines[j];
                if candidate.contains("text-muted-foreground")
                    && !candidate.contains("placeholder:text-muted-foreground")
                    && !candidate.contains("// muted-exempt:")
                {
                    violations.push(format!(
                        "{rel}:{}: metadata slot `{slot_name}` uses `text-muted-foreground` (use `text-secondary-foreground`)",
                        j + 1
                    ));
                }
                if candidate.contains("<Text") || candidate.contains("<TruncText") {
                    break;
                }
            }
        }
        if !matched {
            violations.push(format!(
                "{rel}: metadata guardrail needle `{needle}` for `{slot_name}` not found (update guardrail if refactored)"
            ));
        }
    }

    // v0.12 V3 guardrail: ScheduleView must not render platform color dots.
    let schedule_text =
        std::fs::read_to_string(manifest.join("src/ui/info/ScheduleView.tsx")).unwrap();
    if schedule_text.contains("backgroundColor: plat().color") {
        violations.push(
            "src/ui/info/ScheduleView.tsx: platform color dot forbidden by v0.12 V3 (use plain secondary-foreground short label)".to_string(),
        );
    }

    assert!(
        violations.is_empty(),
        "v0.12 V2/V3 metadata & platform-dot guardrail violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn static_ui_color_budget_guardrail() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut violations = Vec::new();

    // R3: TitleBar must not render a running-VP pill.
    let titlebar = std::fs::read_to_string(manifest.join("src/ui/TitleBar.tsx")).unwrap();
    if titlebar.contains("titlebar-vp-pill") || titlebar.contains("hasRunningVp") {
        violations.push(
            "src/ui/TitleBar.tsx: VP pill is forbidden by v0.12 R3 (remove titlebar-vp-pill / hasRunningVp)".to_string(),
        );
    }

    // R2: DifficultyCard must use uniform neutral gray 6pt bars (no tier colors).
    let diff_card =
        std::fs::read_to_string(manifest.join("src/ui/training/DifficultyCard.tsx")).unwrap();
    if diff_card.contains("difficultyColor") {
        violations.push(
            "src/ui/training/DifficultyCard.tsx: tier-colored bars are forbidden by v0.12 R2 (use neutral gray)"
                .to_string(),
        );
    }
    if diff_card.contains("height: SPACE[8]") {
        violations.push(
            "src/ui/training/DifficultyCard.tsx: distribution bar height must be 6pt (SPACE[6]), not SPACE[8] (v0.12 R2)"
                .to_string(),
        );
    }

    // R2 & R5: PracticeTab list rows must not render DifficultyDot or red `x` for attempted status.
    let practice_tab =
        std::fs::read_to_string(manifest.join("src/ui/training/PracticeTab.tsx")).unwrap();
    if practice_tab.contains("-diff-dot") {
        violations.push(
            "src/ui/training/PracticeTab.tsx: problem list rows must not render difficulty color dots (v0.12 R2)"
                .to_string(),
        );
    }
    if let Some(start) = practice_tab.find("function StatusMark")
        && let Some(end) = practice_tab[start..].find("function PracticeRow")
    {
        let status_mark = &practice_tab[start..start + end];
        if status_mark.contains("name=\"x\"") || status_mark.contains("tone=\"destructive\"") {
            violations.push(
                "src/ui/training/PracticeTab.tsx: StatusMark must not use red x for attempted status (v0.12 R5: use circleDashed + secondary-foreground)".to_string(),
            );
        }
        if !status_mark.contains("circleDashed") {
            violations.push(
                "src/ui/training/PracticeTab.tsx: StatusMark must use circleDashed for attempted status (v0.12 R5)"
                    .to_string(),
            );
        }
    }

    // R2 & R7: PracticeDetailPane difficulty value must be a plain-text dropdown (no bg-muted pill),
    // and narrow detail section headings must not use TYPE.heading.
    let detail_pane =
        std::fs::read_to_string(manifest.join("src/ui/training/PracticeDetailPane.tsx")).unwrap();
    if let Some(pos) = detail_pane.find("practice-detail-diff-pill") {
        let snippet = &detail_pane[pos..detail_pane.len().min(pos + 200)];
        if snippet.contains("`bg-muted ") || snippet.contains("\"bg-muted ") {
            violations.push(
                "src/ui/training/PracticeDetailPane.tsx: difficulty trigger must be plain-text dropdown without bg-muted pill (v0.12 R2)".to_string(),
            );
        }
    }
    if detail_pane.contains("TYPE.heading") {
        violations.push(
            "src/ui/training/PracticeDetailPane.tsx: narrow detail section titles must use TYPE.caption semibold secondary-foreground, not TYPE.heading (v0.12 R7)".to_string(),
        );
    }

    // R5: miniWindow must use circleDashed + secondary-foreground for attempted status, never red x.
    let mini_win =
        std::fs::read_to_string(manifest.join("src/ui/practice/miniWindow.tsx")).unwrap();
    if let Some(pos) = mini_win.find("const statusIconName") {
        let snippet = &mini_win[pos..mini_win.len().min(pos + 500)];
        if snippet.contains("\"x\"") || snippet.contains("\"destructive\"") {
            violations.push(
                "src/ui/practice/miniWindow.tsx: statusIconName/statusIconTone must not use red x for attempted status (v0.12 R5)".to_string(),
            );
        }
        if !snippet.contains("circleDashed") {
            violations.push(
                "src/ui/practice/miniWindow.tsx: statusIconName must return circleDashed for attempted status (v0.12 R5)"
                    .to_string(),
            );
        }
    }

    // P5: OverviewTab must not render a running-VP line; NextContestLine sits above stats.
    let overview_tab =
        std::fs::read_to_string(manifest.join("src/ui/training/OverviewTab.tsx")).unwrap();
    if overview_tab.contains("training-live-vp-line")
        || overview_tab.contains("function LiveVpLine")
    {
        violations.push(
            "src/ui/training/OverviewTab.tsx: LiveVpLine / training-live-vp-line is forbidden by v0.12 P5"
                .to_string(),
        );
    }
    if let (Some(next_pos), Some(band_pos)) = (
        overview_tab.find("<NextContestLine"),
        overview_tab.find("testID=\"training-overview-band\""),
    ) && next_pos > band_pos
    {
        violations.push(
            "src/ui/training/OverviewTab.tsx: NextContestLine must appear above training-overview-band (v0.12 P5)"
                .to_string(),
        );
    }

    // R1 / P4: Single-view brand-solid primary button budget (<= 1 per sub-page across every space).
    let count_primary = |slice: &str| -> usize {
        slice.matches("variant=\"primary\"").count()
            + slice.matches("variant={").filter(|_| false).count()
    };
    let count_primary_expr = |slice: &str| -> usize {
        let literal = slice.matches("variant=\"primary\"").count();
        let ternary = slice
            .match_indices("variant={")
            .filter(|&(idx, _)| {
                let tail = &slice[idx..slice.len().min(idx + 120)];
                let end = tail.find('}').unwrap_or(tail.len());
                tail[..end].contains("\"primary\"")
            })
            .count();
        literal + ternary
    };

    // 1. Training space sub-pages
    if count_primary_expr(&overview_tab) > 0 {
        violations.push(
            "R1 (Training → Overview): OverviewTab must have 0 primary solid buttons".to_string(),
        );
    }
    let skill_tree =
        std::fs::read_to_string(manifest.join("src/ui/training/SkillTreePane.tsx")).unwrap();
    if count_primary_expr(&skill_tree) > 0 {
        violations.push(
            "R1 (Training → Skill Tree): SkillTreePane must have 0 primary solid buttons"
                .to_string(),
        );
    }
    let achievements =
        std::fs::read_to_string(manifest.join("src/ui/training/AchievementsPane.tsx")).unwrap();
    if count_primary_expr(&achievements) > 0 {
        violations.push(
            "R1 (Training → Achievements): AchievementsPane must have 0 primary solid buttons"
                .to_string(),
        );
    }
    if count_primary_expr(&detail_pane) > 1 {
        violations.push(
            "R1 (Training → Practice Detail): PracticeDetailPane must have <= 1 primary solid button"
                .to_string(),
        );
    }

    // 2. Notes space sub-pages
    let notes_view = std::fs::read_to_string(manifest.join("src/ui/notes/NotesView.tsx")).unwrap();
    if count_primary_expr(&notes_view) > 1 {
        violations
            .push("R1 (Notes → Stream): NotesView must have <= 1 primary solid button".to_string());
    }
    let notes_full =
        std::fs::read_to_string(manifest.join("src/ui/notes/NoteFullscreenView.tsx")).unwrap();
    if count_primary_expr(&notes_full) > 1 {
        violations.push(
            "R1 (Notes → Fullscreen): NoteFullscreenView must have <= 1 primary solid button"
                .to_string(),
        );
    }

    // 3. Info space sub-pages
    let schedule_view =
        std::fs::read_to_string(manifest.join("src/ui/info/ScheduleView.tsx")).unwrap();
    if count_primary_expr(&schedule_view) > 0 {
        violations.push(
            "R1 (Info → Schedule): ScheduleView must have 0 primary solid buttons".to_string(),
        );
    }
    let feed_view = std::fs::read_to_string(manifest.join("src/ui/info/FeedView.tsx")).unwrap();
    if count_primary_expr(&feed_view) > 1 {
        violations
            .push("R1 (Info → Feed): FeedView must have <= 1 primary solid button".to_string());
    }
    let wiki_view = std::fs::read_to_string(manifest.join("src/ui/info/WikiView.tsx")).unwrap();
    if count_primary_expr(&wiki_view) > 1 {
        violations
            .push("R1 (Info → Wiki): WikiView must have <= 1 primary solid button".to_string());
    }

    // 4. Snippets space sub-pages (P4: explicitly cover both Snippets and TRD detail panes)
    let snippets_view =
        std::fs::read_to_string(manifest.join("src/ui/snippets/SnippetsView.tsx")).unwrap();
    let snippet_pane_start = snippets_view
        .find("function SnippetDetailPane(")
        .expect("SnippetDetailPane not found in SnippetsView.tsx");
    let trd_pane_start = snippets_view
        .find("function TrdDetailPane(")
        .expect("TrdDetailPane not found in SnippetsView.tsx");
    let snippet_pane = &snippets_view[snippet_pane_start..trd_pane_start];
    let trd_pane = &snippets_view[trd_pane_start..];
    if count_primary_expr(snippet_pane) != 1 {
        violations.push(format!(
            "R1/P4 (Snippets → Templates): SnippetDetailPane must have exactly 1 primary solid button (Edit), found {}",
            count_primary_expr(snippet_pane)
        ));
    }
    if let Some(copy_pos) = snippet_pane.find("testID=\"snippet-copy-single-file-btn\"") {
        let copy_tag = &snippet_pane[copy_pos..snippet_pane.len().min(copy_pos + 220)];
        if !copy_tag.contains("variant=\"outline\"") {
            violations.push(
                "P4 (Snippets → Templates): snippet-copy-single-file-btn must be variant=\"outline\""
                    .to_string(),
            );
        }
    } else {
        violations
            .push("P4 (Snippets → Templates): snippet-copy-single-file-btn not found".to_string());
    }
    if let Some(edit_pos) = snippet_pane.find("testID=\"snippet-edit-btn\"") {
        let edit_tag = &snippet_pane[edit_pos..snippet_pane.len().min(edit_pos + 160)];
        if !edit_tag.contains("variant=\"primary\"") {
            violations.push(
                "P4 (Snippets → Templates): snippet-edit-btn must be variant=\"primary\""
                    .to_string(),
            );
        }
    } else {
        violations.push("P4 (Snippets → Templates): snippet-edit-btn not found".to_string());
    }
    if count_primary_expr(trd_pane) != 1 {
        violations.push(format!(
            "R1/P4 (Snippets → TRD): TrdDetailPane must have exactly 1 primary solid button (Edit), found {}",
            count_primary_expr(trd_pane)
        ));
    }

    // 5. Authoring space sub-pages (detail headers)
    let library_view = std::fs::read_to_string(manifest.join("src/ui/LibraryView.tsx")).unwrap();
    if let Some(hdr) = library_view.find("<DetailHeader") {
        let slice = &library_view[hdr..library_view.len().min(hdr + 2600)];
        if count_primary(slice) > 1 {
            violations.push(
                "R1 (Authoring → Problems): LibraryView DetailHeader must have <= 1 primary solid button"
                    .to_string(),
            );
        }
    }
    let contests_view = std::fs::read_to_string(manifest.join("src/ui/ContestsView.tsx")).unwrap();
    if let Some(hdr) = contests_view.find("<DetailHeader") {
        let slice = &contests_view[hdr..contests_view.len().min(hdr + 2600)];
        if count_primary_expr(slice) > 1 {
            violations.push(
                "R1 (Authoring → Contests): ContestsView DetailHeader must have <= 1 primary solid button"
                    .to_string(),
            );
        }
    }

    // 6. Tools space
    let tools_view = std::fs::read_to_string(manifest.join("src/ui/ToolsView.tsx")).unwrap();
    if count_primary_expr(&tools_view) > 1 {
        violations.push("R1 (Tools): ToolsView must have <= 1 primary solid button".to_string());
    }

    assert!(
        violations.is_empty(),
        "v0.12 R1/R2/R3/R5/R7/P4/P5 color budget guardrail violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn static_ui_primary_action_position_guardrail() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut violations = Vec::new();

    // P1: Inside any <Toolbar>...</Toolbar> across UI files, a solid primary button
    // (`variant="primary"`) may only be followed by a `⋯` menu (`<AppMenu` / `MoreTrigger` /
    // `icon="ellipsis"`) or the end of the toolbar/branch — never another action button.
    let mut stack = vec![manifest.join("src/ui")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !name.ends_with(".tsx") || name.ends_with(".test.tsx") || name.contains("Harness") {
                continue;
            }
            let rel = path.strip_prefix(manifest).unwrap_or(&path).display();
            let text = std::fs::read_to_string(&path).unwrap();
            let mut offset = 0;
            while let Some(open_pos) = text[offset..].find("<Toolbar") {
                let abs_open = offset + open_pos;
                let Some(close_rel) = text[abs_open..].find("</Toolbar>") else {
                    break;
                };
                let toolbar_body = &text[abs_open..abs_open + close_rel];
                offset = abs_open + close_rel + "</Toolbar>".len();

                // Check each `variant="primary"` occurrence inside this Toolbar.
                let mut p_off = 0;
                while let Some(vp) = toolbar_body[p_off..].find("variant=\"primary\"") {
                    let abs_vp = p_off + vp;
                    p_off = abs_vp + "variant=\"primary\"".len();
                    // Advance past the closing `/>` of this <Btn ... />
                    let Some(btn_end_rel) = toolbar_body[abs_vp..].find("/>") else {
                        continue;
                    };
                    let after_btn = &toolbar_body[abs_vp + btn_end_rel + 2..];
                    // Stop at the end of the current JSX fragment / <If> branch / `else={...}` prop.
                    let branch_end = [
                        after_btn.find("</>"),
                        after_btn.find("</If>"),
                        after_btn.find("</View>"),
                        after_btn.find('}'),
                    ]
                    .into_iter()
                    .flatten()
                    .min()
                    .unwrap_or(after_btn.len());
                    let trailing = after_btn[..branch_end].trim();
                    if trailing.is_empty() {
                        continue;
                    }
                    // Trailing elements after primary button in a Toolbar may only be a `⋯` menu.
                    let is_more_menu = trailing.starts_with("<AppMenu")
                        && (trailing.contains("MoreTrigger")
                            || trailing.contains("icon=\"ellipsis\""));
                    if !is_more_menu {
                        let line = text[..abs_open + abs_vp].matches('\n').count() + 1;
                        violations.push(format!(
                            "{rel}:{line}: P1 violation — Toolbar primary button is followed by non-`⋯` element"
                        ));
                    }
                }
            }
        }
    }

    // P1 & P2: PracticeTab toolbar puts companion receiver toggle to the left of primary `+`,
    // and uses a top-right `bg-secondary-foreground` dot (no green `bg-chart-2` or brand `bg-primary`).
    let practice_tab =
        std::fs::read_to_string(manifest.join("src/ui/training/PracticeTab.tsx")).unwrap();
    if let Some(tb_start) = practice_tab.find("testID=\"practice-toolbar\"") {
        let tb_end = practice_tab[tb_start..]
            .find("</Toolbar>")
            .map_or(practice_tab.len(), |e| tb_start + e);
        let tb = &practice_tab[tb_start..tb_end];
        if let (Some(comp_pos), Some(add_pos)) = (
            tb.find("testID=\"practice-companion-toggle\""),
            tb.find("testID=\"training-manual-log-btn\""),
        ) {
            if comp_pos > add_pos {
                violations.push(
                    "src/ui/training/PracticeTab.tsx: P1/P2 violation — practice-companion-toggle must be placed to the left of training-manual-log-btn (`+`)".to_string(),
                );
            }
        } else {
            violations.push(
                "src/ui/training/PracticeTab.tsx: P1/P2 guardrail missing practice-companion-toggle or training-manual-log-btn in practice-toolbar".to_string(),
            );
        }
        if let Some(dot_pos) = tb.find("testID=\"practice-companion-dot\"") {
            let dot_slice = &tb[dot_pos..tb.len().min(dot_pos + 520)];
            if dot_slice.contains("bg-chart-2") || dot_slice.contains("bg-primary") {
                violations.push(
                    "src/ui/training/PracticeTab.tsx: P2 violation — practice-companion-dot must use secondary-foreground, not chart-2 or primary".to_string(),
                );
            }
            if !dot_slice.contains("bg-secondary-foreground") || !dot_slice.contains("top: 4") {
                violations.push(
                    "src/ui/training/PracticeTab.tsx: P2 violation — practice-companion-dot must be bg-secondary-foreground at top-right (top: 4)".to_string(),
                );
            }
        }
    }

    // P1 & P4: SnippetsView DetailHeader (Templates & TRD) puts primary Edit at the right corner,
    // followed only by `⋯` (MoreTrigger).
    let snippets_view =
        std::fs::read_to_string(manifest.join("src/ui/snippets/SnippetsView.tsx")).unwrap();
    if let (Some(copy_pos), Some(edit_pos), Some(more_pos)) = (
        snippets_view.find("testID=\"snippet-copy-single-file-btn\""),
        snippets_view.find("testID=\"snippet-edit-btn\""),
        snippets_view.find("trigger={<MoreTrigger />}"),
    ) && !(copy_pos < edit_pos && edit_pos < more_pos)
    {
        violations.push(
            "src/ui/snippets/SnippetsView.tsx: P1/P4 violation — SnippetDetailPane action order must be [Copy (outline)] [Edit (primary)] [⋯]".to_string(),
        );
    }

    assert!(
        violations.is_empty(),
        "v0.12 P1/P2/P4 primary action position guardrail violations:\n{}",
        violations.join("\n")
    );
}

fn scan_error_toast_violations(rel: &str, text: &str) -> Vec<String> {
    fn is_ident_char(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
    }

    fn has_prop_access(hay: &str, prop: &str) -> bool {
        let bytes = hay.as_bytes();
        let needle = format!(".{prop}");
        let mut offset = 0;
        while let Some(pos) = hay[offset..].find(&needle) {
            let abs = offset + pos;
            offset = abs + needle.len();
            let after_ok = offset >= bytes.len() || !is_ident_char(bytes[offset]);
            if after_ok {
                return true;
            }
        }
        false
    }

    fn extract_text_expr(call: &str) -> Option<&str> {
        let bytes = call.as_bytes();
        let mut offset = 0;
        while let Some(pos) = call[offset..].find("text") {
            let abs = offset + pos;
            offset = abs + "text".len();
            if abs > 0 && is_ident_char(bytes[abs - 1]) {
                continue;
            }
            if offset < bytes.len() && is_ident_char(bytes[offset]) {
                continue;
            }
            let after = call[offset..].trim_start();
            if let Some(rest) = after.strip_prefix(':') {
                return Some(rest.trim_start());
            }
            // Shorthand `{ tone: "issues", text }` — passes a variable directly.
            if after.starts_with(',') || after.starts_with('}') {
                return Some("text");
            }
        }
        None
    }

    let bytes = text.as_bytes();
    let mut violations = Vec::new();
    let mut offset = 0;
    while let Some(pos) = text[offset..].find("showToast") {
        let abs = offset + pos;
        offset = abs + "showToast".len();
        if abs > 0 && is_ident_char(bytes[abs - 1]) {
            continue;
        }
        if offset < bytes.len() && is_ident_char(bytes[offset]) {
            continue;
        }
        let after = &text[offset..];
        let ws = after.len() - after.trim_start().len();
        if !after[ws..].starts_with('(') {
            continue;
        }
        let open_paren = offset + ws;
        let mut depth = 0i32;
        let mut quote: Option<u8> = None;
        let mut escaped = false;
        let mut i = open_paren;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = quote {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == q {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' || b == b'`' {
                quote = Some(b);
            } else if b == b'(' {
                depth += 1;
            } else if b == b')' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            i += 1;
        }
        let call = &text[abs..=(i.min(bytes.len().saturating_sub(1)))];
        let is_issues = call.contains("\"issues\"") || call.contains("'issues'");
        if !is_issues {
            continue;
        }
        let line = text[..abs].matches('\n').count() + 1;
        let mut reason: Option<&str> = None;
        if has_prop_access(call, "error") {
            reason = Some("passes raw `.error` to showToast(issues) — use showErrorToast(...)");
        } else if has_prop_access(call, "message") {
            reason = Some("passes raw `.message` to showToast(issues) — use showErrorToast(...)");
        } else if call.contains("String(") || call.contains("instanceof Error") {
            reason =
                Some("passes raw Error/String(...) to showToast(issues) — use showErrorToast(...)");
        } else if call.contains("formatPluginError(") || call.contains("errorCopy(") {
            reason = Some("bypasses showErrorToast (no Copy Details) — use showErrorToast(...)");
        } else if let Some(expr) = extract_text_expr(call)
            && !expr.starts_with("t(")
            && !expr.starts_with("zhEn(")
        {
            reason = Some(
                "passes non-localized text expression to showToast(issues) — use showErrorToast(...) or t(...)",
            );
        }
        if let Some(msg) = reason {
            violations.push(format!("{rel}:{line}: {msg}"));
        }
    }
    violations
}

/// Design-system §7.3 error-toast guardrail: non-test UI files must route Core/plugin/caught
/// errors through `showErrorToast` (which translates via `errorCopy` and attaches `Copy Details`),
/// never passing raw `.error`, `.message`, `String(...)`, or unlocalized variables to `showToast`
/// with `tone: "issues"`.
#[test]
fn static_ui_error_toast_guardrail() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![manifest.join("App.tsx")];
    let mut stack = vec![manifest.join("src/ui")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path.file_name().and_then(|s| s.to_str());
                if dir_name == Some("tokens") || dir_name == Some(".nsh") {
                    continue;
                }
                stack.push(path);
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if (!name.ends_with(".ts") && !name.ends_with(".tsx"))
                || name.ends_with(".test.ts")
                || name.ends_with(".test.tsx")
                || name == "Toast.tsx"
            {
                continue;
            }
            files.push(path);
        }
    }

    let mut violations = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(manifest)
            .unwrap_or(&path)
            .display()
            .to_string();
        let text = std::fs::read_to_string(&path).unwrap();
        violations.extend(scan_error_toast_violations(&rel, &text));
    }

    assert!(
        violations.is_empty(),
        "Design-system §7.3 error-toast guardrail violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn static_ui_error_toast_guardrail_rejects_raw_errors() {
    let bad = r#"
        showToast({ tone: "issues", text: res.error });
        showToast({ tone: "issues", text: err instanceof Error ? err.message : String(err) });
        showToast({ tone: "issues", text: formatPluginError(res.error) });
        showToast({ tone: "issues", text: rawErr });
        showToast({ tone: "issues", text });
    "#;
    let found = scan_error_toast_violations("fixture.tsx", bad);
    assert_eq!(found.len(), 5, "expected 5 violations, got: {found:#?}");

    let good = r#"
        showErrorToast(res);
        showErrorToast(err, { fallbackKey: "notes.saveFailed" });
        showToast({ tone: "success", text: res.message });
        showToast({ tone: "issues", text: t("toast.problemCheckIssues") });
        showToast({ tone: "issues", text: zhEn("中文", "English") });
    "#;
    let clean = scan_error_toast_violations("fixture.tsx", good);
    assert!(clean.is_empty(), "expected 0 violations, got: {clean:#?}");
}

fn scan_inline_error_violations(rel: &str, text: &str) -> Vec<String> {
    fn is_ident_char(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
    }

    fn has_prop_access(hay: &str, prop: &str) -> bool {
        let bytes = hay.as_bytes();
        let needle = format!(".{prop}");
        let mut offset = 0;
        while let Some(pos) = hay[offset..].find(&needle) {
            let abs = offset + pos;
            offset = abs + needle.len();
            let after_ok = offset >= bytes.len() || !is_ident_char(bytes[offset]);
            if after_ok {
                return true;
            }
        }
        false
    }

    fn has_raw_error_string_cast(hay: &str) -> bool {
        let mut offset = 0;
        while let Some(pos) = hay[offset..].find("String(") {
            let abs = offset + pos;
            offset = abs + "String(".len();
            let arg = hay[offset..].trim_start();
            if arg.starts_with("err")
                || arg.starts_with("error")
                || arg.starts_with("e)")
                || arg.starts_with("e,")
                || arg.starts_with("ex")
            {
                return true;
            }
        }
        false
    }

    let bytes = text.as_bytes();
    let mut violations = Vec::new();
    let mut offset = 0;
    while let Some(pos) = text[offset..].find("<Text") {
        let abs = offset + pos;
        offset = abs + "<Text".len();
        if offset < bytes.len() && is_ident_char(bytes[offset]) {
            continue;
        }
        // Walk opening tag until matching `>` at brace depth 0
        let mut depth = 0i32;
        let mut quote: Option<u8> = None;
        let mut i = offset;
        let mut self_closing = false;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
            } else if depth == 0 && (b == b'"' || b == b'\'') {
                quote = Some(b);
            } else if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
            } else if b == b'>' && depth == 0 {
                if i > 0 && bytes[i - 1] == b'/' {
                    self_closing = true;
                }
                break;
            }
            i += 1;
        }
        if self_closing || i >= bytes.len() {
            continue;
        }
        let open_tag = &text[abs..=i];
        if !open_tag.contains("text-destructive") {
            continue;
        }
        let Some(close_rel) = text[i + 1..].find("</Text>") else {
            continue;
        };
        let body = &text[i + 1..i + 1 + close_rel];
        offset = i + 1 + close_rel + "</Text>".len();

        // Check token-exempt on preceding line, opening tag, or body
        let line_start = text[..abs].rfind('\n').map_or(0, |p| p + 1);
        let prev_start = text[..line_start.saturating_sub(1)]
            .rfind('\n')
            .map_or(0, |p| p + 1);
        let before = &text[prev_start..abs];
        if before.contains("token-exempt:")
            || open_tag.contains("token-exempt:")
            || body.contains("token-exempt:")
        {
            continue;
        }

        let line = text[..abs].matches('\n').count() + 1;
        let mut reason: Option<&str> = None;
        if has_prop_access(body, "error") {
            reason =
                Some("renders raw `.error` inside text-destructive <Text> — use <ErrorDisplay>");
        } else if has_prop_access(body, "message") {
            reason =
                Some("renders raw `.message` inside text-destructive <Text> — use <ErrorDisplay>");
        } else if body.contains("instanceof Error") || has_raw_error_string_cast(body) {
            reason = Some(
                "renders raw Error/String(err) inside text-destructive <Text> — use <ErrorDisplay>",
            );
        } else if body.contains("formatPluginError(") || body.contains("errorCopy(") {
            reason =
                Some("bypasses <ErrorDisplay> (no Copy Details) inside text-destructive <Text>");
        }
        if let Some(msg) = reason {
            violations.push(format!("{rel}:{line}: {msg}"));
        }
    }
    violations
}

/// Design-system §7.3 inline-error guardrail: non-test UI files must render Core/plugin/caught
/// inline errors via `<ErrorDisplay>` (which translates via `errorCopy` and attaches `Copy Details`),
/// never rendering raw `.error`, `.message`, `instanceof Error`, `String(err)`, or `formatPluginError`
/// directly inside a `text-destructive` `<Text>` block.
#[test]
fn static_ui_inline_error_guardrail() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![manifest.join("App.tsx")];
    let mut stack = vec![manifest.join("src/ui")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path.file_name().and_then(|s| s.to_str());
                if dir_name == Some("tokens") || dir_name == Some(".nsh") {
                    continue;
                }
                stack.push(path);
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !name.ends_with(".tsx")
                || name.ends_with(".test.tsx")
                || name.contains("Harness")
                || name == "ErrorDisplay.tsx"
                || name == "Toast.tsx"
                || name == "Dialogs.tsx"
            {
                continue;
            }
            files.push(path);
        }
    }

    let mut violations = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(manifest)
            .unwrap_or(&path)
            .display()
            .to_string();
        let text = std::fs::read_to_string(&path).unwrap();
        violations.extend(scan_inline_error_violations(&rel, &text));
    }

    assert!(
        violations.is_empty(),
        "Design-system §7.3 inline-error guardrail violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn static_ui_inline_error_guardrail_rejects_raw_errors() {
    let bad = r#"
        <Text class="text-destructive">{res.error}</Text>
        <Text class="text-destructive">{err instanceof Error ? err.message : String(err)}</Text>
        <Text class="text-destructive">{String(err)}</Text>
        <Text class="text-destructive">{formatPluginError(res.error)}</Text>
        <Text class="text-destructive">{errorCopy(res.code)}</Text>
    "#;
    let found = scan_inline_error_violations("fixture.tsx", bad);
    assert_eq!(found.len(), 5, "expected 5 violations, got: {found:#?}");

    let good = r#"
        <ErrorDisplay error={err()} fallbackKey="tools.runFailed" />
        <Text class="text-destructive">{t("settings.env.doctorMissingCount", { count: String(n) })}</Text>
        <Text class={delta >= 0 ? "text-chart-2" : "text-destructive"}>{String(delta)}</Text>
        {/* token-exempt: structured diagnostic */}
        <Text class="text-destructive">{diag().message}</Text>
    "#;
    let clean = scan_inline_error_violations("fixture.tsx", good);
    assert!(clean.is_empty(), "expected 0 violations, got: {clean:#?}");
}

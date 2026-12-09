use nsh_core::JsonValue;
use nsh_core::element::{JsValue, TsTypes};
use xcpc_domain::Patch;

use crate::types::{ContestMetaPatchJs, OverridePatchJs, ProblemMetaPatchJs};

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

#[test]
fn static_ui_ipc_ban_no_sync_heavy_calls() {
    let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
    let banned = ["preview.inspectPackage(", "preview.exportStatus("];
    let mut violations = Vec::new();
    let mut stack = vec![ui_dir];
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
            if (!name.ends_with(".ts") && !name.ends_with(".tsx"))
                || name.ends_with(".test.ts")
                || name.ends_with(".test.tsx")
                || name == "store.ts"
            {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for needle in banned {
                if text.contains(needle) {
                    violations.push(format!("{}: {needle}", path.display()));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "banned synchronous heavy IPC calls found in UI code: {violations:#?}"
    );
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
                if path.file_name().and_then(|s| s.to_str()) == Some("tokens") {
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

    let mut violations = Vec::new();
    for path in files {
        let rel = path.strip_prefix(manifest).unwrap_or(&path).display();
        let text = std::fs::read_to_string(&path).unwrap();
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
                        violations
                            .push(format!("{rel}:{}: raw numeric <Icon size={{...}}>", i + 1));
                    }
                }
                if tag.contains("strokeWidth=") {
                    violations.push(format!("{rel}:{}: caller <Icon strokeWidth=...>", i + 1));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Phase 6D §2.4 design token guardrail violations:\n{}",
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
                if path.file_name().and_then(|s| s.to_str()) == Some("tokens") {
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
                if path.file_name().and_then(|s| s.to_str()) == Some("tokens") {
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
            "formatRelUnix(s().submitted_at",
        ),
        (
            "src/ui/info/ScheduleView.tsx",
            "schedule timestamp",
            "formatScheduleDateTime(item().start_time",
        ),
        (
            "src/ui/info/ScheduleView.tsx",
            "schedule duration",
            "formatDuration(item().duration_sec",
        ),
        (
            "src/ui/info/ScheduleView.tsx",
            "schedule countdown",
            "formatScheduleCountdown(item().start_time",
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
            "formatRunTimestamp(entry.timestamp_seconds)",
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

    assert!(
        violations.is_empty(),
        "v0.12 R1/R2/R3/R5/R7 color budget guardrail violations:\n{}",
        violations.join("\n")
    );
}

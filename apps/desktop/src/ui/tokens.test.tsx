// Design token invariants and static guardrail scanner tests (Phase 6D §2.4).
// The full-repo filesystem scan also runs under `nsh test` via `apps/desktop/src/tests.rs`
// (`static_ui_design_token_guardrail`) so `nsh.json` does not need `capabilities.fs`.

import { describe, expect, test } from "nsh/test";
import { FOCUS_RING, SOLID_FOCUS_RING } from "./kit";
import { hexToOklch, withAlpha } from "./oklch";
import { computeDropDeltaY, computeReleaseVelocity } from "./studio/reorder";
import {
  activeThemePalette,
  activeThemePreset,
  applyThemeOverrides,
  BASE_DARK_THEME,
  BASE_LIGHT_THEME,
  hasCustomColorOverrides,
  hexTierPalette,
  MONO,
  normalizeThemePresetId,
  SANS,
  setWindowActiveForTest,
  skillTreePalette,
  THEME_PRESETS,
  windowActive,
} from "./theme";
import { buildThemeCssVars } from "./tools/PluginWebView";
import { heatmapLevelColor } from "./training/types";
import {
  anchorOrigin,
  colorTransition,
  CONTROL,
  DURATION,
  FONT_SIZE,
  FONT_WEIGHT,
  GUTTER,
  ICON_SIZE,
  ICON_STROKE_PX,
  iconStrokeWidth,
  indicatorTransition,
  inner,
  layoutSpringConfig,
  LINE_HEIGHT,
  overlayCloseMs,
  overlayTransform,
  overlayTransition,
  popupEndingStyle,
  popupStartingStyle,
  pressActiveStyle,
  pressTransition,
  RADIUS,
  ROW,
  scaledDuration,
  scaledSpring,
  setMotionSlowFactorForTest,
  setReducedMotionForTest,
  SPACE,
  SPRING,
  springCss,
  structuralFadeMs,
  studioTransform,
  studioTransition,
  TOOLBAR,
  TYPE,
} from "./tokens";

export interface TokenViolation {
  file: string;
  line: number;
  rule: string;
  snippet: string;
}

const RAW_STYLE_PROP_RE =
  /\b(fontSize|fontWeight|gap|columnGap|rowGap|padding|paddingTop|paddingBottom|paddingLeft|paddingRight|paddingHorizontal|paddingVertical|margin|marginTop|marginBottom|marginLeft|marginRight|marginHorizontal|marginVertical|borderRadius|borderTopLeftRadius|borderTopRightRadius|borderBottomLeftRadius|borderBottomRightRadius)\s*:\s*(-?\d+(?:\.\d+)?)\b/g;

const RAW_CONTROL_HEIGHT_RE =
  /\bheight\s*:\s*(18|19|20|21|22|23|24|25|26|27|28|29|30|31|32|33|34|35|36|37|38|39|40)\b/g;

const RAW_ICON_SIZE_RE = /<Icon\b[^>]*?\bsize=\{\s*\d+(?:\.\d+)?\s*\}/g;
const RAW_ICON_STROKE_RE = /<Icon\b[^>]*?\bstrokeWidth=/g;
const BRAND_TINTED_RE = /\b(?:bg-primary|border-primary)\/\d+\b/g;
const SOLID_BG_RE = /(?:^|[\s"'`])bg-(?:primary|destructive)(?=[\s"'`]|$)/;
const NON_SOLID_FOCUS_RING_RE = /\bFOCUS_RING\b|focus-visible:ring-ring\b/;
const SELECTION_WEIGHT_JITTER_RE =
  /\b(?:isActive|active|isSelected|selected|isCurrent|current|isSel|scopeMatches|hovered|focused)\b[^?\n]*\?\s*FONT_WEIGHT\.(?:semibold|regular)\s*:\s*FONT_WEIGHT\.(?:regular|semibold)/g;
const EXEMPT_RE = /token-exempt:(.*)$/;

function hasValidExemption(line: string, prevLine: string | undefined): "valid" | "empty" | "none" {
  for (const candidate of [line, prevLine ?? ""]) {
    const m = EXEMPT_RE.exec(candidate);
    if (m) {
      const reason = m[1].replace(/\*\/\}?\s*$/, "").trim();
      return reason.length > 0 ? "valid" : "empty";
    }
  }
  return "none";
}

/**
 * Scans a TSX source file for raw design-token literals and non-enum `<Icon>` usage.
 * Honors single-line `// token-exempt: <reason>` or `{/* token-exempt: <reason> *\/}` on the
 * same line or immediately preceding line; an empty reason is itself a violation.
 */
export function scanSourceForTokenViolations(file: string, source: string): TokenViolation[] {
  const violations: TokenViolation[] = [];
  const lines = source.split(/\r?\n/);

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    const prev = i > 0 ? lines[i - 1] : undefined;
    const exempt = hasValidExemption(line, prev);

    if (exempt === "empty") {
      violations.push({
        file,
        line: i + 1,
        rule: "token-exempt-empty-reason",
        snippet: line.trim(),
      });
      continue;
    }
    if (exempt === "valid") continue;

    for (const m of line.matchAll(RAW_STYLE_PROP_RE)) {
      violations.push({
        file,
        line: i + 1,
        rule: `raw-${m[1]}`,
        snippet: `${m[1]}: ${m[2]}`,
      });
    }
    for (const m of line.matchAll(RAW_CONTROL_HEIGHT_RE)) {
      violations.push({
        file,
        line: i + 1,
        rule: "raw-control-height",
        snippet: `height: ${m[1]}`,
      });
    }
    for (const m of line.matchAll(RAW_ICON_SIZE_RE)) {
      violations.push({
        file,
        line: i + 1,
        rule: "raw-icon-size",
        snippet: m[0],
      });
    }
    for (const m of line.matchAll(RAW_ICON_STROKE_RE)) {
      violations.push({
        file,
        line: i + 1,
        rule: "raw-icon-stroke",
        snippet: m[0],
      });
    }
    if (!line.includes("handleClass=")) {
      for (const m of line.matchAll(BRAND_TINTED_RE)) {
        violations.push({
          file,
          line: i + 1,
          rule: "brand-tinted-class",
          snippet: m[0],
        });
      }
    }
    if (SOLID_BG_RE.test(line) && NON_SOLID_FOCUS_RING_RE.test(line) && !line.includes("SOLID_FOCUS_RING")) {
      violations.push({
        file,
        line: i + 1,
        rule: "solid-focus-ring",
        snippet: line.trim(),
      });
    }
    for (const m of line.matchAll(SELECTION_WEIGHT_JITTER_RE)) {
      violations.push({
        file,
        line: i + 1,
        rule: "selection-weight-jitter",
        snippet: m[0],
      });
    }
  }
  return violations;
}

describe("Design tokens (Phase 6D §2)", () => {
  test("typography scale matches §5 exact values and restricts weights to 400 & 600", () => {
    expect(Object.values(FONT_WEIGHT).sort()).toEqual([400, 600]);
    expect(FONT_SIZE).toEqual({
      micro: 11,
      caption: 12,
      body: 13,
      strong: 14,
      heading: 16,
      title: 20,
      display: 32,
    });
    expect(LINE_HEIGHT).toEqual({
      micro: 14,
      caption: 16,
      body: 19,
      strong: 20,
      heading: 22,
      title: 26,
      display: 36,
    });
    expect(TYPE.micro).toEqual({ fontSize: 11, lineHeight: 14, fontWeight: 600 });
    expect(TYPE.caption).toEqual({ fontSize: 12, lineHeight: 16, fontWeight: 400 });
    expect(TYPE.body).toEqual({ fontSize: 13, lineHeight: 19, fontWeight: 400 });
    expect(TYPE.strong).toEqual({ fontSize: 14, lineHeight: 20, fontWeight: 600 });
    expect(TYPE.heading).toEqual({ fontSize: 16, lineHeight: 22, fontWeight: 600, letterSpacing: -0.15 });
    expect(TYPE.title).toEqual({ fontSize: 20, lineHeight: 26, fontWeight: 600, letterSpacing: -0.35 });
    expect(TYPE.display).toEqual({
      fontSize: 32,
      lineHeight: 36,
      fontWeight: 600,
      letterSpacing: -0.7,
      fontVariant: ["tabular-nums"],
    });
  });

  test("tracking and font stacks match Phase 6E §1 & §3 and v0.12 V2", () => {
    expect(TYPE.heading.letterSpacing).toBe(-0.15);
    expect(TYPE.title.letterSpacing).toBe(-0.35);
    expect(TYPE.display.letterSpacing).toBe(-0.7);
    expect(TYPE.micro.letterSpacing).toBeUndefined();
    expect(TYPE.caption.letterSpacing).toBeUndefined();
    expect(TYPE.body.letterSpacing).toBeUndefined();
    expect(TYPE.strong.letterSpacing).toBeUndefined();

    const expectedCjk = `"Noto Sans CJK SC", "Source Han Sans SC", "Microsoft YaHei UI", "Microsoft YaHei"`;
    expect(SANS).toBe(`Inter, ${expectedCjk}, sans-serif`);
    expect(MONO).toBe(`"JetBrains Mono", ${expectedCjk}, monospace`);
    expect(SANS).not.toContain("Maple Mono");
    expect(MONO).not.toContain("Maple Mono");
  });

  test("spacing, radii, concentric inner(), control heights, and row heights match §2.2", () => {
    expect(Object.values(SPACE).sort((a, b) => a - b)).toEqual([0, 2, 4, 6, 8, 12, 16, 20, 24, 32, 48]);
    expect(GUTTER).toBe(20);
    expect(RADIUS).toEqual({ none: 0, xs: 4, sm: 6, md: 8, lg: 12, full: 9999 });
    expect(inner(RADIUS.md, SPACE[2])).toBe(6);
    expect(inner(RADIUS.lg, SPACE[4])).toBe(8);
    expect(inner(RADIUS.xs, SPACE[8])).toBe(0);
    expect(CONTROL).toEqual({ sm: 24, md: 28, lg: 32 });
    expect(ROW).toEqual({ list: 40, table: 36, menu: 32 });
    expect(TOOLBAR).toBe(52);
  });

  test("icon sizes and constant 1.5px visual stroke width match §2.3", () => {
    expect(ICON_SIZE).toEqual({ sm: 14, md: 16, lg: 20 });
    expect(ICON_STROKE_PX).toBe(1.5);
    expect(iconStrokeWidth("sm")).toBe(2.57);
    expect(iconStrokeWidth("md")).toBe(2.25);
    expect(iconStrokeWidth("lg")).toBe(1.8);
  });
});

describe("Token guardrail scanner (§2.4)", () => {
  test("accepts tokenized styles and valid token-exempt comments", () => {
    const ok = `
      <View style={{ height: CONTROL.md, gap: SPACE[6], paddingLeft: SPACE[12], borderRadius: RADIUS.sm }}>
        <Icon name="search" size="sm" />
        <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.regular }}>ok</Text>
        <View style={{ height: 18 }} /> // token-exempt: compact inline badge height
        {/* token-exempt: heatmap cell corner radius */}
        <View style={{ borderRadius: 2.5 }} />
      </View>
    `;
    expect(scanSourceForTokenViolations("Sample.tsx", ok)).toEqual([]);
  });

  test("flags raw style literals, control heights, numeric Icon size, strokeWidth, and empty exemptions", () => {
    const bad = [
      `<Text style={{ fontSize: 12.5, fontWeight: 500 }}>bad</Text>`,
      `<View style={{ gap: 10, paddingLeft: 14, borderRadius: 5, height: 26 }} />`,
      `<Icon name="plus" size={14} strokeWidth={2} />`,
      `<View style={{ height: 20 }} /> // token-exempt:`,
    ].join("\n");
    const violations = scanSourceForTokenViolations("Bad.tsx", bad);
    const rules = violations.map((v) => v.rule);
    expect(rules).toContain("raw-fontSize");
    expect(rules).toContain("raw-fontWeight");
    expect(rules).toContain("raw-gap");
    expect(rules).toContain("raw-paddingLeft");
    expect(rules).toContain("raw-borderRadius");
    expect(rules).toContain("raw-control-height");
    expect(rules).toContain("raw-icon-size");
    expect(rules).toContain("raw-icon-stroke");
    expect(rules).toContain("token-exempt-empty-reason");
  });

  test("flags brand-tinted surfaces, solid controls with FOCUS_RING, and selection fontWeight jitter while allowing valid patterns", () => {
    const bad = [
      `<View class="bg-primary/10 border border-primary/40" />`,
      `<Pressable class={\`bg-primary text-primary-foreground \${FOCUS_RING}\`} />`,
      `<Pressable class="bg-destructive text-destructive-foreground focus-visible:ring-ring" />`,
      `<Text style={{ fontWeight: isActive() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular }}>Tab</Text>`,
    ].join("\n");
    const violations = scanSourceForTokenViolations("CraftBad.tsx", bad);
    const rules = violations.map((v) => v.rule);
    expect(rules.filter((r) => r === "brand-tinted-class").length).toBe(2);
    expect(rules.filter((r) => r === "solid-focus-ring").length).toBe(2);
    expect(rules.filter((r) => r === "selection-weight-jitter").length).toBe(1);

    const ok = [
      `<Pressable class={\`bg-primary text-primary-foreground \${SOLID_FOCUS_RING}\`} />`,
      `<Pressable class={\`hover:bg-destructive/15 \${FOCUS_RING}\`} />`,
      `<ResizablePanelGroup handleClass="w-px bg-border group-hover:bg-primary/50" />`,
      `<Text style={{ fontWeight: isHeader ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular }}>Header</Text>`,
      `<Text style={{ fontWeight: row().isRead ? FONT_WEIGHT.regular : FONT_WEIGHT.semibold }}>Feed</Text>`,
      `<View class="bg-primary/20" /> // token-exempt: explicit resize indicator`,
    ].join("\n");
    expect(scanSourceForTokenViolations("CraftOk.tsx", ok)).toEqual([]);
  });
});

describe("State completeness primitives (Phase 6F)", () => {
  test("windowActive defaults active and reacts to focus/blur override", () => {
    setWindowActiveForTest(undefined);
    expect(windowActive()).toBe(true);
    setWindowActiveForTest(false);
    expect(windowActive()).toBe(false);
    setWindowActiveForTest(true);
    expect(windowActive()).toBe(true);
    setWindowActiveForTest(undefined);
  });

  test("FOCUS_RING uses zero-layout-shift 1px inset ring and SOLID_FOCUS_RING uses high-contrast 2px inset ring", () => {
    expect(FOCUS_RING).toBe("focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-ring");
    expect(SOLID_FOCUS_RING).toBe("focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-primary-foreground/85");
  });
});

function parseHexRgb(hex: string): [number, number, number] {
  const m = /^#([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) throw new Error(`invalid hex color: ${hex}`);
  const n = Number.parseInt(m[1], 16);
  return [(n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff];
}

function blendRgb(fg: [number, number, number], alpha: number, bg: [number, number, number]): [number, number, number] {
  return [
    fg[0] * alpha + bg[0] * (1 - alpha),
    fg[1] * alpha + bg[1] * (1 - alpha),
    fg[2] * alpha + bg[2] * (1 - alpha),
  ];
}

function relativeLuminance([r, g, b]: [number, number, number]): number {
  const lin = (c: number) => {
    const s = c / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

function contrastRatio(fg: string | [number, number, number], bg: string | [number, number, number]): number {
  const l1 = relativeLuminance(typeof fg === "string" ? parseHexRgb(fg) : fg);
  const l2 = relativeLuminance(typeof bg === "string" ? parseHexRgb(bg) : bg);
  const hi = Math.max(l1, l2);
  const lo = Math.min(l1, l2);
  return (hi + 0.05) / (lo + 0.05);
}

describe("Dark mode WCAG contrast invariants (dark-mode-ui-polish §3)", () => {
  const darkSurfaces = [
    BASE_DARK_THEME.background,
    BASE_DARK_THEME.card,
    BASE_DARK_THEME.popover,
    BASE_DARK_THEME.accent,
    BASE_DARK_THEME["sidebar-accent"],
  ];
  const lightSurfaces = [
    BASE_LIGHT_THEME.background,
    BASE_LIGHT_THEME.card,
    BASE_LIGHT_THEME.popover,
    BASE_LIGHT_THEME.accent,
    BASE_LIGHT_THEME["sidebar-accent"],
  ];

  test("default shell/panel/selected-shell tokens match v0.12 V1 spec", () => {
    expect(BASE_LIGHT_THEME.background).toBe("#F4F4F5");
    expect(BASE_LIGHT_THEME.card).toBe("#FFFFFF");
    expect(BASE_LIGHT_THEME.accent).toBe("#EBEBED");
    expect(BASE_LIGHT_THEME["sidebar-accent"]).toBe("#E4E4E7");
    expect(BASE_DARK_THEME.background).toBe("#09090B");
    expect(BASE_DARK_THEME.card).toBe("#141416");
    expect(BASE_DARK_THEME.accent).toBe("#232327");
    expect(BASE_DARK_THEME["sidebar-accent"]).toBe("#232327");
  });

  test("dark foreground, muted-foreground, and text accent (ring) meet WCAG AA >= 4.5:1 across all surfaces", () => {
    for (const bg of darkSurfaces) {
      expect(contrastRatio(BASE_DARK_THEME.foreground, bg)).toBeGreaterThanOrEqual(4.5);
      expect(contrastRatio(BASE_DARK_THEME["muted-foreground"], bg)).toBeGreaterThanOrEqual(4.5);
      expect(contrastRatio(BASE_DARK_THEME.ring, bg)).toBeGreaterThanOrEqual(4.5);
    }
    for (const bg of lightSurfaces) {
      expect(contrastRatio(BASE_LIGHT_THEME.ring, bg)).toBeGreaterThanOrEqual(4.5);
    }
  });

  test("dark primary, primary hover (sidebar-primary), and danger (chart-5) buttons keep white text >= 4.5:1", () => {
    const white = BASE_DARK_THEME["primary-foreground"];
    expect(contrastRatio(white, BASE_DARK_THEME.primary)).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(white, BASE_DARK_THEME["sidebar-primary"])).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(white, BASE_DARK_THEME["chart-5"])).toBeGreaterThanOrEqual(4.5);
  });

  test("SOLID_FOCUS_RING (primary-foreground/85) meets WCAG 1.4.11 >= 3.0:1 on solid primary and danger buttons", () => {
    const ringFg = parseHexRgb(BASE_DARK_THEME["primary-foreground"]);
    for (const fill of [BASE_DARK_THEME.primary, BASE_DARK_THEME["sidebar-primary"], BASE_DARK_THEME["chart-5"]]) {
      const bg = parseHexRgb(fill);
      const blended = blendRgb(ringFg, 0.85, bg);
      expect(contrastRatio(blended, bg)).toBeGreaterThanOrEqual(3.0);
    }
  });
});

describe("Theme presets WCAG AA guardrails & brand-color linkage (theme-presets §3, §5, §7.2)", () => {
  test("all 9 presets × 2 modes (18 palettes) satisfy WCAG AA contrast invariants", () => {
    expect(THEME_PRESETS.map((p) => p.id)).toEqual([
      "default",
      "sage-green",
      "baby-blue",
      "lavender-mist",
      "mint-breeze",
      "rose-blush",
      "sage-meadow",
      "indigo-dusk",
      "amber-glow",
    ]);

    for (const preset of THEME_PRESETS) {
      const light = { ...BASE_LIGHT_THEME, ...preset.light };
      const dark = { ...BASE_DARK_THEME, ...preset.dark };

      expect(light.secondary).toBe(light.muted);
      expect(dark.secondary).toBe(dark.muted);
      expect(dark.popover).toBe(dark.muted);
      expect(dark["sidebar-accent"]).toBe(dark.accent);

      // V1 shell/panel/shell-selected separation invariants in OKLCH
      const lightCardOklch = hexToOklch(light.card)!;
      const lightBgOklch = hexToOklch(light.background)!;
      const lightShellSelOklch = hexToOklch(light["sidebar-accent"])!;
      expect(lightCardOklch.l - lightBgOklch.l).toBeGreaterThanOrEqual(0.025);
      expect(lightBgOklch.c).toBeLessThanOrEqual(0.0085);
      expect(lightBgOklch.l - lightShellSelOklch.l).toBeGreaterThanOrEqual(0.04);

      const darkBgOklch = hexToOklch(dark.background)!;
      const darkCardOklch = hexToOklch(dark.card)!;
      expect(darkCardOklch.l - darkBgOklch.l).toBeGreaterThanOrEqual(0.045);

      // White text (#FFFFFF) on primary & sidebar-primary >= 4.5:1 in both modes
      for (const palette of [light, dark]) {
        expect(contrastRatio("#FFFFFF", palette.primary)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio("#FFFFFF", palette["sidebar-primary"])).toBeGreaterThanOrEqual(4.5);
      }

      // foreground and ring (text accent / focus ring) on card, popover, accent, sidebar-accent >= 4.5:1 in both modes
      for (const palette of [light, dark]) {
        for (const surface of [palette.card, palette.popover, palette.accent, palette["sidebar-accent"]]) {
          expect(contrastRatio(palette.foreground, surface)).toBeGreaterThanOrEqual(4.5);
          expect(contrastRatio(palette.ring, surface)).toBeGreaterThanOrEqual(4.5);
        }
      }

      // Dark mode muted-foreground on card, popover, accent, sidebar-accent >= 4.5:1
      for (const surface of [dark.card, dark.popover, dark.accent, dark["sidebar-accent"]]) {
        expect(contrastRatio(dark["muted-foreground"], surface)).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  test("all 9 presets × 2 modes heatmap palettes separate level 0 from canvas/card and level 0 from level 1 (v0.12 V3)", () => {
    try {
      for (const preset of THEME_PRESETS) {
        applyThemeOverrides({ preset: preset.id, lightColors: [], darkColors: [] });
        const pal = activeThemePalette();

        // Light mode: level 0 separated from both white card and --bg-canvas; level 0 -> level 1 sharp perceptual step
        const lLevels = [0, 1, 2, 3, 4].map((lv) => hexToOklch(heatmapLevelColor(lv, false))!);
        const lCard = hexToOklch(pal.light.card)!;
        const lCanvas = hexToOklch(pal.light.background)!;
        expect(lCard.l - lLevels[0].l).toBeGreaterThanOrEqual(0.05);
        expect(Math.abs(lCanvas.l - lLevels[0].l)).toBeGreaterThanOrEqual(0.025);
        expect(lLevels[0].l - lLevels[1].l).toBeGreaterThanOrEqual(0.1);
        for (let i = 1; i < 4; i++) {
          expect(lLevels[i].l).toBeGreaterThan(lLevels[i + 1].l);
        }

        // Dark mode: level 0 separated from both --bg-canvas and card; level 0 -> level 1 sharp perceptual step
        const dLevels = [0, 1, 2, 3, 4].map((lv) => hexToOklch(heatmapLevelColor(lv, true))!);
        const dCanvas = hexToOklch(pal.dark.background)!;
        const dCard = hexToOklch(pal.dark.card)!;
        expect(dLevels[0].l - dCanvas.l).toBeGreaterThanOrEqual(0.09);
        expect(dLevels[0].l - dCard.l).toBeGreaterThanOrEqual(0.05);
        expect(dLevels[1].l - dLevels[0].l).toBeGreaterThanOrEqual(0.11);
        for (let i = 1; i < 4; i++) {
          expect(dLevels[i + 1].l).toBeGreaterThan(dLevels[i].l);
        }
      }
    } finally {
      applyThemeOverrides({ preset: "default", lightColors: [], darkColors: [] });
    }
  });

  test("normalizeThemePresetId normalizes case/whitespace and falls back to default", () => {
    expect(normalizeThemePresetId("  Sage-Green  ")).toBe("sage-green");
    expect(normalizeThemePresetId("AMBER-GLOW")).toBe("amber-glow");
    expect(normalizeThemePresetId("unknown-preset")).toBe("default");
    expect(normalizeThemePresetId(null)).toBe("default");
    expect(normalizeThemePresetId(undefined)).toBe("default");
  });

  test("switching presets dynamically updates heatmap, skill tree, tier IV badge, WebView vars, and layers custom overrides", () => {
    try {
      applyThemeOverrides({ preset: "default", lightColors: [], darkColors: [] });
      expect(activeThemePreset()).toBe("default");
      expect(hasCustomColorOverrides()).toBe(false);

      const defaultHeatmapLight = heatmapLevelColor(4, false);
      const defaultHeatmapDark = heatmapLevelColor(4, true);
      const defaultSkillLight = skillTreePalette(false);
      const defaultSkillDark = skillTreePalette(true);
      const defaultBadgeLight = hexTierPalette(4, true, false);
      const defaultVarsLight = buildThemeCssVars("light");
      const defaultVarsDark = buildThemeCssVars("dark");

      expect(defaultHeatmapLight).toBe("#0B6989");
      expect(defaultVarsLight["--xcpc-primary"]).toBe("#0B6989");
      expect(defaultVarsDark["--xcpc-primary"]).toBe("#0E7FA6");

      // Switch to rose-blush preset
      applyThemeOverrides({ preset: "rose-blush", lightColors: [], darkColors: [] });
      expect(activeThemePreset()).toBe("rose-blush");
      expect(hasCustomColorOverrides()).toBe(false);
      expect(activeThemePalette().light.primary).toBe("#96425A");
      expect(activeThemePalette().light.sidebar).toBe("#E4E4E7");
      expect(activeThemePalette().dark.sidebar).toBe("#141417");
      expect(activeThemePalette().dark.ring).toBe("#E38EA3");

      expect(heatmapLevelColor(4, false)).toBe("#96425A");
      expect(heatmapLevelColor(4, false)).not.toBe(defaultHeatmapLight);
      expect(heatmapLevelColor(4, true)).not.toBe(defaultHeatmapDark);
      expect(heatmapLevelColor(0, false)).toBe("#ECE8E9");
      expect(heatmapLevelColor(0, true)).toBe("#272021");

      const roseSkillLight = skillTreePalette(false);
      const roseSkillDark = skillTreePalette(true);
      expect(roseSkillLight.tealDeep).toBe("#81354C");
      expect(roseSkillLight.tealSoft).not.toBe(defaultSkillLight.tealSoft);
      expect(roseSkillDark.tealDeep).toBe("#E38EA3");
      expect(roseSkillDark.tealSoft).not.toBe(defaultSkillDark.tealSoft);

      const roseBadgeLight = hexTierPalette(4, true, false);
      expect(roseBadgeLight.doubleRing).toBe(true);
      expect(roseBadgeLight.stroke).not.toBe(defaultBadgeLight.stroke);

      const roseVarsLight = buildThemeCssVars("light");
      const roseVarsDark = buildThemeCssVars("dark");
      expect(roseVarsLight["--xcpc-primary"]).toBe("#96425A");
      expect(roseVarsLight["--xcpc-bg"]).toBe("#F8F3F4");
      expect(roseVarsDark["--xcpc-primary"]).toBe("#A04761");
      expect(roseVarsDark["--xcpc-bg"]).toBe("#0B0809");

      // User [colors.light] / [colors.dark] overrides sit on top of the selected preset
      applyThemeOverrides({
        preset: "rose-blush",
        lightColors: [{ key: "primary", value: "#123456" }],
        darkColors: [{ key: "ring", value: "#ABCDEF" }],
      });
      expect(activeThemePreset()).toBe("rose-blush");
      expect(hasCustomColorOverrides()).toBe(true);
      expect(activeThemePalette().light.primary).toBe("#123456");
      expect(activeThemePalette().light.background).toBe("#F8F3F4");
      expect(activeThemePalette().dark.ring).toBe("#ABCDEF");
      expect(buildThemeCssVars("light")["--xcpc-primary"]).toBe("#123456");
      expect(heatmapLevelColor(4, false)).toBe("#123456");
      expect(skillTreePalette(true).tealDeep).toBe("#ABCDEF");
    } finally {
      applyThemeOverrides({ preset: "default", lightColors: [], darkColors: [] });
    }
  });
});

describe("Motion tokens, slow-motion scaling, and reduced-motion tiers (Phase 6G §4, §6, §7)", () => {
  test("SPRING and DURATION match exact spec values", () => {
    expect(SPRING.quick).toEqual({ stiffness: 500, damping: 39, mass: 1 });
    expect(SPRING.standard).toEqual({ stiffness: 400, damping: 35, mass: 1 });
    expect(SPRING.smooth).toEqual({ stiffness: 300, damping: 31, mass: 1 });
    expect(DURATION).toEqual({ fast: 100, base: 120 });
  });

  test("XCPC_MOTION_SLOW scales durations by f and springs by k/f², c/f while preserving ζ", () => {
    try {
      setMotionSlowFactorForTest(10);
      expect(scaledDuration(DURATION.fast)).toBe(1000);
      expect(scaledDuration(DURATION.base)).toBe(1200);
      const s = scaledSpring(SPRING.standard);
      expect(s.stiffness).toBe(4);
      expect(s.damping).toBe(3.5);
      expect(s.mass).toBe(1);
      const zetaOrig = SPRING.standard.damping / (2 * Math.sqrt(SPRING.standard.stiffness));
      const zetaScaled = s.damping! / (2 * Math.sqrt(s.stiffness! * s.mass!));
      expect(Math.abs(zetaScaled - zetaOrig)).toBeLessThan(1e-6);
      expect(springCss(SPRING.standard)).toBe("spring(4, 3.5)");
    } finally {
      setMotionSlowFactorForTest(undefined);
    }
  });

  test("reduced-motion degrades spatial/structural motion while preserving color feedback", () => {
    try {
      setReducedMotionForTest(false);
      expect(studioTransform(false)).toBe("translateX(14px)");
      expect(overlayTransform(false)).toBe("scale(0.96)");
      expect(pressActiveStyle(false)).toEqual({ transform: "scale(0.97)" });
      expect(overlayTransition(true).transitionTimingFunction).toBe("spring(400, 35)");
      expect(overlayTransition(false).transitionProperty).toBe("opacity");
      expect(overlayTransition(false).transitionDuration).toBe(DURATION.fast);
      expect(structuralFadeMs()).toBe(DURATION.base);
      expect(layoutSpringConfig()?.type).toBe("spring");

      setReducedMotionForTest(true);
      // Spatial motion: no translation/scale; studio & overlay become DURATION.base opacity fade; indicator snaps
      expect(studioTransform(false)).toBeUndefined();
      expect(studioTransition().transitionProperty).toBe("opacity");
      expect(studioTransition().transitionDuration).toBe(DURATION.base);
      expect(overlayTransform(false)).toBeUndefined();
      expect(overlayTransition(true).transitionProperty).toBe("opacity");
      expect(overlayTransition(true).transitionDuration).toBe(DURATION.base);
      expect(overlayCloseMs()).toBe(DURATION.base);
      expect(indicatorTransition().transitionDuration).toBe(0);
      expect(pressActiveStyle(false)).toBeUndefined();
      expect(pressTransition().transitionProperty).toBe("colors");
      // Structural changes: instant, no delete fade
      expect(structuralFadeMs()).toBe(0);
      expect(layoutSpringConfig()).toBeUndefined();
      // Color feedback: preserved
      expect(colorTransition().transitionDuration).toBe(DURATION.base);
    } finally {
      setReducedMotionForTest(undefined);
    }
  });

  test("anchorOrigin and popup ending style grow from trigger corner and fade out without scaling (Phase 6G §3)", () => {
    expect(anchorOrigin("bottom", "start")).toBe("top left");
    expect(anchorOrigin("bottom", "end")).toBe("top right");
    expect(anchorOrigin("top", "start")).toBe("bottom left");
    expect(anchorOrigin("top", "center")).toBe("bottom center");
    expect(popupStartingStyle()).toEqual({ opacity: 0, transform: "scale(0.96)" });
    const end = popupEndingStyle();
    expect(end.opacity).toBe(0);
    expect(end.transform).toBeUndefined();
    expect(end.transitionProperty).toBe("opacity");
    expect(end.transitionDuration).toBe(DURATION.fast);
  });

  test("drag reorder drop delta preserves exact screen position and velocity over trailing 50ms (Phase 6G §5)", () => {
    // Variable-height cards (e.g. Samples): row 0 (100px), row 1 (200px), gap 12px.
    const slots = [
      { top: 0, height: 100 },
      { top: 112, height: 200 },
      { top: 324, height: 80 },
    ];
    // Moving row 0 down to index 1 while dragged 180px:
    // visualTop = 0 + 180 = 180; newSlotTop = 112 + 200 - 100 = 212 -> deltaY = -32
    expect(computeDropDeltaY(slots, 0, 1, 180)).toBe(-32);
    // Moving row 2 up to index 0 while dragged -300px:
    // visualTop = 324 - 300 = 24; newSlotTop = 0 -> deltaY = 24
    expect(computeDropDeltaY(slots, 2, 0, -300)).toBe(24);
    // Dropping on same index returns raw offset
    expect(computeDropDeltaY(slots, 1, 1, 15)).toBe(15);

    // Trailing 50ms velocity
    const samples = [
      { t: 100, y: 0 },
      { t: 180, y: 10 },
      { t: 200, y: 20 },
      { t: 220, y: 40 },
    ];
    // Window [170..220]: oldest inside/at cutoff is t=180 (y=10) -> (40-10)/40ms = 750 pt/s
    expect(computeReleaseVelocity(samples, 220)).toBe(750);
  });

  test("withAlpha and hexToOklch parse NSH 8-digit #rrggbbaa and 4-digit #rgba tokens", () => {
    expect(withAlpha("#ffffffff", 0)).toBe("rgba(255, 255, 255, 0)");
    expect(withAlpha("#141416ff", 0)).toBe("rgba(20, 20, 22, 0)");
    expect(withAlpha("#0B6989ff", 0.25)).toBe("rgba(11, 105, 137, 0.25)");
    expect(withAlpha("#fff8", 0.5)).toBe("rgba(255, 255, 255, 0.5)");
    expect(hexToOklch("#0B6989ff")).toEqual(hexToOklch("#0B6989"));
  });
});

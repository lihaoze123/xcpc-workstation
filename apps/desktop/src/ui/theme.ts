import { batch, colorScheme, computed, lifecycle, setColorScheme, setTheme, signal, token } from "nsh";
import { hexToOklch, oklchToHex, readableGraphicColor, withAlpha } from "./oklch";
export { token };

// The design tokens of docs/design-system.md §3 on shadcn's names, which the classes
// know at build time (`nsh.json`'s theme names them; the app's own names would not
// compile): --bg-canvas `background`, --bg-surface `card`, --bg-elevated `muted`,
// --bg-paper-stage `sidebar`, --border-subtle `border`, --border-strong `input`,
// --text-secondary `secondary-foreground`, --text-muted `muted-foreground`,
// --accent-primary `primary`, --accent-hover `sidebar-primary`, the selected state's
// light gray `accent` (one step above the `muted` hover),
// a warning's amber `chart-4`, solid danger button fill `chart-5` (split from
// `destructive` text so dark-mode white-on-red buttons keep ≥4.5:1 contrast).
export const BASE_LIGHT_THEME: Record<string, string> = {
  background: "#FAFAFA",
  foreground: "#09090B",
  card: "#FFFFFF",
  "card-foreground": "#09090B",
  popover: "#FFFFFF",
  "popover-foreground": "#09090B",
  muted: "#F4F4F5",
  "muted-foreground": "#A1A1AA",
  border: "#E4E4E7",
  input: "#D4D4D8",
  primary: "#0B6989",
  "primary-foreground": "#FFFFFF",
  accent: "#EBEBED",
  "accent-foreground": "#09090B",
  secondary: "#F4F4F5",
  "secondary-foreground": "#52525B",
  sidebar: "#E4E4E7",
  "sidebar-primary": "#09546D",
  "chart-2": "#15803D",
  "chart-4": "#B45309",
  "chart-5": "#B91C1C",
  ring: "#0B6989",
  destructive: "#B91C1C",
};

export const BASE_DARK_THEME: Record<string, string> = {
  background: "#09090B",
  foreground: "#FAFAFA",
  card: "#111113",
  "card-foreground": "#FAFAFA",
  popover: "#18181B",
  "popover-foreground": "#FAFAFA",
  muted: "#18181B",
  "muted-foreground": "#8B8B94",
  border: "#27272A",
  input: "#3F3F46",
  primary: "#0E7FA6",
  "primary-foreground": "#FFFFFF",
  accent: "#232327",
  "accent-foreground": "#FAFAFA",
  secondary: "#18181B",
  "secondary-foreground": "#A1A1AA",
  sidebar: "#141417",
  "sidebar-primary": "#0C6F91",
  "chart-2": "#4ADE80",
  "chart-4": "#FBBF24",
  "chart-5": "#DC2626",
  ring: "#249AC2",
  destructive: "#F87171",
};

/** Theme-aware link & text accent class (`#0B6989` light / `#249AC2` dark, ≥4.5:1 across all surfaces). */
export const TEXT_ACCENT = "text-ring";

/** Cross-platform CJK system UI font fallback chain (Phase 6E §1). */
const CJK = `"Noto Sans CJK SC", "Source Han Sans SC", "Microsoft YaHei UI", "Microsoft YaHei"`;

/** The UI sans-serif font stack (Phase 6E §1). */
export const SANS = `Inter, ${CJK}, sans-serif`;

/** The monospaced family of code, paths, and logs (Phase 6E §1). */
export const MONO = `"JetBrains Mono", ${CJK}, monospace`;

/** The monospaced family for the Markdown/code editor with cross-platform monospaced CJK fallback (§5). */
export const EDITOR_MONO = "'JetBrains Mono', 'Noto Sans Mono CJK SC', 'Source Han Sans HW SC', 'Sarasa Mono SC', 'NSimSun', monospace";

/** Recorded UI font registration status, updated at startup before first mount (Phase 6E §4). */
export const uiFontSource = signal<string>("system fallback");

/** Test-only override for `windowActive()` (`undefined` follows NSH's reactive `lifecycle()`). */
const windowActiveOverride = signal<boolean | undefined>(undefined);

/** Whether the application window is currently active/focused (`lifecycle() === "active"`, Phase 6F §2). */
export const windowActive = computed<boolean>(() => {
  const override = windowActiveOverride();
  if (override !== undefined) return override;
  try {
    return lifecycle() === "active";
  } catch {
    return true;
  }
});

/** @internal Test helper to simulate window focus / blur in headless tests. */
export function setWindowActiveForTest(active: boolean | undefined): void {
  windowActiveOverride.set(active);
}

export type ThemePresetId =
  | "default"
  | "sage-green"
  | "baby-blue"
  | "lavender-mist"
  | "mint-breeze"
  | "rose-blush"
  | "sage-meadow"
  | "indigo-dusk"
  | "amber-glow";

export type ThemePresetNameKey =
  | "settings.appearance.preset.default"
  | "settings.appearance.preset.sageGreen"
  | "settings.appearance.preset.babyBlue"
  | "settings.appearance.preset.lavenderMist"
  | "settings.appearance.preset.mintBreeze"
  | "settings.appearance.preset.roseBlush"
  | "settings.appearance.preset.sageMeadow"
  | "settings.appearance.preset.indigoDusk"
  | "settings.appearance.preset.amberGlow";

export interface ThemePresetMeta {
  id: ThemePresetId;
  nameKey: ThemePresetNameKey;
  swatchBg: string;
  swatchAccent: string;
  light: Record<string, string>;
  dark: Record<string, string>;
}

/** Built-in soft-tint + accent color presets (docs/specs/theme-presets.md §3). */
export const THEME_PRESETS: readonly ThemePresetMeta[] = [
  {
    id: "default",
    nameKey: "settings.appearance.preset.default",
    swatchBg: "#E4E4E7",
    swatchAccent: "#0B6989",
    light: {
      background: "#FAFAFA",
      muted: "#F4F4F5",
      secondary: "#F4F4F5",
      accent: "#EBEBED",
      border: "#E4E4E7",
      input: "#D4D4D8",
      sidebar: "#E4E4E7",
      primary: "#0B6989",
      "sidebar-primary": "#09546D",
      ring: "#0B6989",
    },
    dark: {
      background: "#09090B",
      card: "#111113",
      popover: "#18181B",
      muted: "#18181B",
      secondary: "#18181B",
      accent: "#232327",
      border: "#27272A",
      input: "#3F3F46",
      sidebar: "#141417",
      primary: "#0E7FA6",
      "sidebar-primary": "#0C6F91",
      ring: "#249AC2",
    },
  },
  {
    id: "sage-green",
    nameKey: "settings.appearance.preset.sageGreen",
    swatchBg: "#D8E8DD",
    swatchAccent: "#396F4F",
    light: {
      background: "#F8FBF9",
      muted: "#F1F5F2",
      secondary: "#F1F5F2",
      accent: "#E6EEE8",
      border: "#E0E5E1",
      input: "#D0D5D1",
      sidebar: "#E4E4E7",
      primary: "#396F4F",
      "sidebar-primary": "#2C5F41",
      ring: "#396F4F",
    },
    dark: {
      background: "#080A08",
      card: "#0F1210",
      popover: "#161917",
      muted: "#161917",
      secondary: "#161917",
      accent: "#1E2420",
      border: "#252926",
      input: "#3C413D",
      sidebar: "#141417",
      primary: "#3C7653",
      "sidebar-primary": "#316647",
      ring: "#7EBB94",
    },
  },
  {
    id: "baby-blue",
    nameKey: "settings.appearance.preset.babyBlue",
    swatchBg: "#D7E5F1",
    swatchAccent: "#1A6AA1",
    light: {
      background: "#F8FAFD",
      muted: "#F1F5F8",
      secondary: "#F1F5F8",
      accent: "#E5EDF4",
      border: "#DFE4E8",
      input: "#CFD4D9",
      sidebar: "#E4E4E7",
      primary: "#1A6AA1",
      "sidebar-primary": "#0B5A8D",
      ring: "#1A6AA1",
    },
    dark: {
      background: "#08090B",
      card: "#0F1113",
      popover: "#16191B",
      muted: "#16191B",
      secondary: "#16191B",
      accent: "#1E2327",
      border: "#25282B",
      input: "#3B4044",
      sidebar: "#141417",
      primary: "#1E71AC",
      "sidebar-primary": "#126298",
      ring: "#6FB2E9",
    },
  },
  {
    id: "lavender-mist",
    nameKey: "settings.appearance.preset.lavenderMist",
    swatchBg: "#E3E1F1",
    swatchAccent: "#64549B",
    light: {
      background: "#FAFAFD",
      muted: "#F4F3F8",
      secondary: "#F4F3F8",
      accent: "#ECEAF3",
      border: "#E3E2E8",
      input: "#D3D3D8",
      sidebar: "#E4E4E7",
      primary: "#64549B",
      "sidebar-primary": "#544686",
      ring: "#64549B",
    },
    dark: {
      background: "#09090B",
      card: "#111113",
      popover: "#18181B",
      muted: "#18181B",
      secondary: "#18181B",
      accent: "#222127",
      border: "#28272B",
      input: "#3F3E44",
      sidebar: "#141417",
      primary: "#6B5BA5",
      "sidebar-primary": "#5D4E92",
      ring: "#AC9FE8",
    },
  },
  {
    id: "mint-breeze",
    nameKey: "settings.appearance.preset.mintBreeze",
    swatchBg: "#D5E8E1",
    swatchAccent: "#1F7059",
    light: {
      background: "#F8FBFA",
      muted: "#F0F5F3",
      secondary: "#F0F5F3",
      accent: "#E4EFEA",
      border: "#DFE5E2",
      input: "#CFD5D3",
      sidebar: "#E4E4E7",
      primary: "#1F7059",
      "sidebar-primary": "#115F4A",
      ring: "#1F7059",
    },
    dark: {
      background: "#080A09",
      card: "#0F1211",
      popover: "#161918",
      muted: "#161918",
      secondary: "#161918",
      accent: "#1D2421",
      border: "#252927",
      input: "#3B413E",
      sidebar: "#141417",
      primary: "#21785F",
      "sidebar-primary": "#156852",
      ring: "#6BC2A5",
    },
  },
  {
    id: "rose-blush",
    nameKey: "settings.appearance.preset.roseBlush",
    swatchBg: "#F1DDE1",
    swatchAccent: "#96425A",
    light: {
      background: "#FDF9FA",
      muted: "#F8F2F3",
      secondary: "#F8F2F3",
      accent: "#F3E9EB",
      border: "#E8E1E3",
      input: "#D8D1D3",
      sidebar: "#E4E4E7",
      primary: "#96425A",
      "sidebar-primary": "#81354C",
      ring: "#96425A",
    },
    dark: {
      background: "#0B0809",
      card: "#131011",
      popover: "#1B1718",
      muted: "#1B1718",
      secondary: "#1B1718",
      accent: "#272021",
      border: "#2B2627",
      input: "#443D3F",
      sidebar: "#141417",
      primary: "#A04761",
      "sidebar-primary": "#8D3C53",
      ring: "#E38EA3",
    },
  },
  {
    id: "sage-meadow",
    nameKey: "settings.appearance.preset.sageMeadow",
    swatchBg: "#DFE6D6",
    swatchAccent: "#58693C",
    light: {
      background: "#F9FBF8",
      muted: "#F3F5F1",
      secondary: "#F3F5F1",
      accent: "#EAEDE5",
      border: "#E2E4DF",
      input: "#D2D4CF",
      sidebar: "#E4E4E7",
      primary: "#58693C",
      "sidebar-primary": "#495930",
      ring: "#58693C",
    },
    dark: {
      background: "#090908",
      card: "#11120F",
      popover: "#181916",
      muted: "#181916",
      secondary: "#181916",
      accent: "#21231D",
      border: "#272925",
      input: "#3E403B",
      sidebar: "#141417",
      primary: "#5D6F3F",
      "sidebar-primary": "#506034",
      ring: "#A2B781",
    },
  },
  {
    id: "indigo-dusk",
    nameKey: "settings.appearance.preset.indigoDusk",
    swatchBg: "#DCE3F2",
    swatchAccent: "#435AA0",
    light: {
      background: "#F9FAFD",
      muted: "#F2F4F8",
      secondary: "#F2F4F8",
      accent: "#E8ECF4",
      border: "#E1E3E8",
      input: "#D1D3D9",
      sidebar: "#E4E4E7",
      primary: "#435AA0",
      "sidebar-primary": "#364B8B",
      ring: "#435AA0",
    },
    dark: {
      background: "#08090B",
      card: "#101113",
      popover: "#17181B",
      muted: "#17181B",
      secondary: "#17181B",
      accent: "#202228",
      border: "#26282B",
      input: "#3D3F44",
      sidebar: "#141417",
      primary: "#4A63AC",
      "sidebar-primary": "#3E5598",
      ring: "#8AA5ED",
    },
  },
  {
    id: "amber-glow",
    nameKey: "settings.appearance.preset.amberGlow",
    swatchBg: "#F0DFD7",
    swatchAccent: "#9F4D1A",
    light: {
      background: "#FCF9F8",
      muted: "#F8F3F1",
      secondary: "#F8F3F1",
      accent: "#F3EAE5",
      border: "#E7E2DF",
      input: "#D8D2CF",
      sidebar: "#E4E4E7",
      primary: "#9F4D1A",
      "sidebar-primary": "#8B3F0E",
      ring: "#9F4D1A",
    },
    dark: {
      background: "#0B0908",
      card: "#13110F",
      popover: "#1B1816",
      muted: "#1B1816",
      secondary: "#1B1816",
      accent: "#27211E",
      border: "#2B2725",
      input: "#433E3B",
      sidebar: "#141417",
      primary: "#A8511C",
      "sidebar-primary": "#944512",
      ring: "#ED9A6F",
    },
  },
];

const THEME_PRESET_BY_ID: Record<ThemePresetId, ThemePresetMeta> = Object.fromEntries(
  THEME_PRESETS.map((p) => [p.id, p]),
) as Record<ThemePresetId, ThemePresetMeta>;

/** Normalizes any raw preset string (from `theme.toml` or IPC) into a valid built-in preset ID. */
export function normalizeThemePresetId(raw?: string | null): ThemePresetId {
  const key = (raw ?? "").trim().toLowerCase();
  if (key in THEME_PRESET_BY_ID) {
    return key as ThemePresetId;
  }
  return "default";
}

/** Active built-in theme preset ID. */
export const activeThemePreset = signal<ThemePresetId>("default");

/** Active full light & dark token maps (base → preset → `theme.toml` custom overrides). */
export const activeThemePalette = signal<{
  light: Record<string, string>;
  dark: Record<string, string>;
}>({
  light: { ...BASE_LIGHT_THEME },
  dark: { ...BASE_DARK_THEME },
});

/** Whether `<dataDir>/theme.toml` currently defines custom `[colors.light]` or `[colors.dark]` overrides. */
export const hasCustomColorOverrides = signal<boolean>(false);

setTheme({
  cssVars: {
    theme: { radius: "8px", "font-sans": SANS, "font-mono": MONO },
    light: BASE_LIGHT_THEME,
    dark: BASE_DARK_THEME,
  },
});

const customEditorFontFamily = signal<string | undefined>(undefined);

export interface ThemeOverridesInput {
  preset?: string | null;
  lightColors?: readonly { key: string; value: string }[];
  darkColors?: readonly { key: string; value: string }[];
  radius?: number | null;
  editorFontFamily?: string | null;
  editorFontSize?: number | null;
  editorLineHeight?: number | null;
}

/** Applies global `<dataDir>/theme.toml` overrides (base → preset → custom `[colors.*]`). */
export function applyThemeOverrides(overrides?: ThemeOverridesInput | null): void {
  const presetId = normalizeThemePresetId(overrides?.preset);
  const preset = THEME_PRESET_BY_ID[presetId];
  const lightColors = overrides?.lightColors ?? [];
  const darkColors = overrides?.darkColors ?? [];

  const light: Record<string, string> = { ...BASE_LIGHT_THEME, ...preset.light };
  const dark: Record<string, string> = { ...BASE_DARK_THEME, ...preset.dark };
  for (const { key, value } of lightColors) light[key] = value;
  for (const { key, value } of darkColors) dark[key] = value;

  const radiusPx =
    overrides?.radius != null && Number.isFinite(overrides.radius) ? `${Math.round(overrides.radius)}px` : "8px";

  setTheme({
    cssVars: {
      theme: { radius: radiusPx, "font-sans": SANS, "font-mono": MONO },
      light,
      dark,
    },
  });

  batch(() => {
    activeThemePreset.set(presetId);
    activeThemePalette.set({ light, dark });
    hasCustomColorOverrides.set(lightColors.length > 0 || darkColors.length > 0);
    customEditorFontFamily.set(overrides?.editorFontFamily?.trim() || undefined);
    if (overrides?.editorFontSize != null && Number.isFinite(overrides.editorFontSize)) {
      setEditorFontSize(overrides.editorFontSize);
    }
    if (overrides?.editorLineHeight != null && Number.isFinite(overrides.editorLineHeight)) {
      const ratio =
        overrides.editorLineHeight > 3 ? overrides.editorLineHeight / editorFontSize() : overrides.editorLineHeight;
      setEditorLineHeight(ratio);
    }
  });
}

/** §3.3: the 7 Codeforces / AtCoder tiers and `unrated`, as the Core names them. */
export const TIERS = ["newbie", "pupil", "specialist", "expert", "candidate_master", "master", "grandmaster", "unrated"] as const;
export type Tier = (typeof TIERS)[number];

// Codeforces native tier colors; tuned in OKLCH for non-text graphics (Phase 8F-Refine G-1).
const TIER_NATIVE: Record<Tier, string> = {
  newbie: "#808080",
  pupil: "#008000",
  specialist: "#03A89E",
  expert: "#0000FF",
  candidate_master: "#AA00AA",
  master: "#FF8C00",
  grandmaster: "#FF0000",
  unrated: "#A1A1AA",
};

/** The tier's graphic color (dots, bars, bands) in the appearance shown; never a text color. */
export function tierColor(tier: Tier): string {
  return readableGraphicColor(TIER_NATIVE[tier], colorScheme() === "dark");
}

/** Flipped to `true` after `registerFont` finishes loading extra editor JetBrains Mono faces. */
export const fontsReady = signal(false);

/** Reactive editor font family: switches to `EDITOR_MONO` (or `theme.toml` override) after `registerFont` completes. */
export const editorMono = computed(() => {
  const custom = customEditorFontFamily();
  if (custom) return `'${custom}', 'Noto Sans Mono CJK SC', 'Source Han Sans HW SC', 'Sarasa Mono SC', 'NSimSun', monospace`;
  return fontsReady() ? EDITOR_MONO : "monospace";
});

/** Reactive monospace font family for read-only code views. */
export const monoFont = computed(() => (fontsReady() ? MONO : "monospace"));

/**
 * Paper-and-ink semantic highlight classes for `MarkdownEditor`, reactive to `colorScheme()`.
 * Kept restrained on light/dark ink palettes so math commands and fenced code stay legible
 * without turning the statement source into a neon IDE theme.
 */
export interface EditorInk {
  readonly mathCommand: string;
  readonly mathOperator: string;
  readonly mathDelimiterMatch: string;
  readonly codeKeyword: string;
  readonly codeComment: string;
  readonly codeString: string;
  readonly codeNumber: string;
}

const EDITOR_INK_LIGHT: EditorInk = {
  mathCommand: "text-[#7C5338]",
  mathOperator: "text-[#9A7456]",
  mathDelimiterMatch: "font-semibold text-[#7C5338] bg-[#7C5338]/12",
  codeKeyword: "text-[#1D5A73]",
  codeComment: "italic text-[#8A8A93]",
  codeString: "text-[#2B6648]",
  codeNumber: "text-[#8C5328]",
};

export const EDITOR_INK_DARK: EditorInk = {
  mathCommand: "text-[#D4A373]",
  mathOperator: "text-[#B8936A]",
  mathDelimiterMatch: "font-semibold text-[#D4A373] bg-[#D4A373]/18",
  codeKeyword: "text-[#76B5CE]",
  codeComment: "italic text-[#82828C]",
  codeString: "text-[#74B894]",
  codeNumber: "text-[#D69F6E]",
};

/** Returns the active appearance's paper-and-ink editor syntax classes (reactive). */
export function editorInk(): EditorInk {
  return colorScheme() === "dark" ? EDITOR_INK_DARK : EDITOR_INK_LIGHT;
}

/** Inline code on paper (editor and reader): a muted fill, a hairline rim and a warm ink, a quiet
 *  layer off the prose. */
export const INLINE_CODE_CLASS = "bg-muted border border-border/60 rounded-md text-[#7A4E33] dark:text-[#D9B48F]";

/** Solid danger button fill (split from `destructive` text for ≥4.5:1 white-on-red contrast in dark mode). */
export function dangerSolid(): string {
  return colorScheme() === "dark" ? "#DC2626" : "#B91C1C";
}

/** A bottom fade into the dialog surface (`card`), so a scrolled list never shows half a row.
 *  The clear end is `card` at zero alpha, so the fade blends rather than passing through grey. */
export function cardFadeImage(): string {
  void colorScheme();
  const card = token("card");
  return `linear-gradient(to bottom, ${withAlpha(card, 0)}, ${card})`;
}

/** The dark appearance's 1px brightened inner rim of floating layers (§4); none in light. */
export function rim(): string {
  return colorScheme() === "dark" ? "rgba(255,255,255,0.12)" : "rgba(0,0,0,0)";
}

/** The dark appearance's subtle inner highlight rim for the inset workspace sheet (§3); none in light. */
export function sheetRim(): string {
  return colorScheme() === "dark" ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0)";
}

/** Ambient shadow (light) + `sheet-rim` inner highlight (dark) for the inset workspace panel (§3). */
export function panelShadow(): string {
  return colorScheme() === "dark"
    ? `0 1px 2px rgba(0,0,0,0.28), inset 0 0 0 1px ${sheetRim()}`
    : "0 1px 2px rgba(0,0,0,0.035)";
}

/** Modal backdrop scrim color: deeper in dark mode for clear layer separation. */
export function modalBackdrop(): string {
  return colorScheme() === "dark" ? "rgba(0,0,0,0.48)" : "rgba(9,9,11,0.12)";
}

/** Shadow + dark inner rim for modal dialogs and the command palette (§4).
 *  Kept single-layer with a tight blur radius so GTK4 HiDPI paints stay within 120Hz budget. */
export function modalShadow(): string {
  return colorScheme() === "dark"
    ? `0 8px 18px rgba(0,0,0,0.44), inset 0 0 0 1px ${rim()}`
    : "0 6px 14px rgba(0,0,0,0.14)";
}

/** Shadow + dark inner rim for menus, popovers, tooltips, and floating panels (§4). */
export function popoverShadow(): string {
  return colorScheme() === "dark"
    ? `0 6px 14px rgba(0,0,0,0.38), inset 0 0 0 1px ${rim()}`
    : "0 4px 12px rgba(0,0,0,0.11)";
}

/** Subtle ambient shadow for ordinary cards (§4). */
export function cardShadow(): string {
  return colorScheme() === "dark" ? "0 1px 2px rgba(0,0,0,0.24)" : "0 1px 2px rgba(0,0,0,0.035)";
}

// ── Phase 8B: Training Progression palettes (HexBadge tiers & Blueprint DAG) ─

export interface HexTierColors {
  readonly stroke: string;
  readonly fill: string;
  readonly text: string;
  readonly doubleRing: boolean;
}

/** Light & dark theme-aware palette for achievement hexagon tiers 0..4 (Spec §6.4, theme-presets §5.4). */
export function hexTierPalette(tier: number, unlocked: boolean, dark = colorScheme() === "dark"): HexTierColors {
  if (!unlocked || tier <= 0) {
    return {
      stroke: dark ? "#3F3F46" : "#D4D4D8",
      fill: "transparent",
      text: dark ? "#71717A" : "#A1A1AA",
      doubleRing: false,
    };
  }
  const clamped = Math.min(4, Math.max(1, tier)) as 1 | 2 | 3 | 4;
  const metal = ACHIEVEMENT_METALS[clamped];
  let hue: number = metal.h;
  if (clamped === 4) {
    const pal = activeThemePalette();
    const primaryHex = (dark ? pal.dark.primary : pal.light.primary) ?? BASE_LIGHT_THEME.primary;
    const primaryOklch = hexToOklch(primaryHex);
    if (primaryOklch && primaryOklch.c > 0.01) {
      hue = primaryOklch.h;
    }
  }
  const stroke = oklchToHex({ l: dark ? METAL_L_DARK : METAL_L_LIGHT, c: metal.c, h: hue });
  return { stroke, fill: withAlpha(stroke, dark ? 0.12 : 0.08), text: stroke, doubleRing: tier >= 4 };
}

// Achievement metals (Phase 8F-Refine P-2): bronze / silver / amber gold / active brand hue, tuned in
// OKLCH at one shared lightness per appearance so no tier reads louder than another. Gold takes
// an amber hue (≈ 75°), away from the greenish mustard zone.
const METAL_L_LIGHT = 0.56;
const METAL_L_DARK = 0.8;
const ACHIEVEMENT_METALS = {
  1: { h: 50, c: 0.075 }, // bronze I
  2: { h: 250, c: 0.025 }, // silver II
  3: { h: 75, c: 0.13 }, // gold III
  4: { h: 222, c: 0.1 }, // max IV: active theme primary hue (fallback 222°), double ring
} as const;

export interface SkillTreePalette {
  readonly tealSoft: string;
  readonly tealLight: string;
  readonly tealDeep: string;
  readonly tealInner: string;
  readonly untouchedBg: string;
  readonly mutedEdge: string;
  readonly recommendedEdge: string;
  readonly dotGrid: string;
}

/** Reactive theme-aware palette for the Skill Tree Blueprint DAG (Spec §6.2–6.3, theme-presets §5.2). */
export function skillTreePalette(dark = colorScheme() === "dark"): SkillTreePalette {
  const pal = activeThemePalette();
  if (dark) {
    const accent = pal.dark.ring ?? BASE_DARK_THEME.ring;
    return {
      tealSoft: withAlpha(accent, 0.52),
      tealLight: withAlpha(accent, 0.42),
      tealDeep: accent,
      tealInner: withAlpha(accent, 0.22),
      untouchedBg: pal.dark.muted ?? BASE_DARK_THEME.muted,
      mutedEdge: "rgba(161,161,170,0.34)",
      recommendedEdge: withAlpha(accent, 0.62),
      dotGrid: "rgba(255,255,255,0.08)",
    };
  }
  const accent = pal.light.primary ?? BASE_LIGHT_THEME.primary;
  const deep = pal.light["sidebar-primary"] ?? accent;
  return {
    tealSoft: withAlpha(accent, 0.48),
    tealLight: withAlpha(accent, 0.38),
    tealDeep: deep,
    tealInner: withAlpha(accent, 0.16),
    untouchedBg: pal.light.background ?? BASE_LIGHT_THEME.background,
    mutedEdge: "rgba(113,113,122,0.34)",
    recommendedEdge: withAlpha(accent, 0.58),
    dotGrid: "rgba(9,9,11,0.10)",
  };
}

// ── Appearance & editor typography preferences (Phase 2.5) ───────────────────

export type AppearanceMode = "system" | "light" | "dark";

export const DEFAULT_EDITOR_FONT_SIZE = 13.5;
export const DEFAULT_EDITOR_LINE_HEIGHT = 1.55;
export const DEFAULT_EDITOR_LIGATURES = true;
export const DEFAULT_EDITOR_VIM_MODE = false;

/** User-selected appearance mode: `"system"`, `"light"`, or `"dark"`. */
export const appearanceMode = signal<AppearanceMode>("system");

/** Editor font size in points (clamped to 11..20). */
export const editorFontSize = signal<number>(DEFAULT_EDITOR_FONT_SIZE);

/** Editor line-height multiplier (clamped to 1.25..2.0). */
export const editorLineHeight = signal<number>(DEFAULT_EDITOR_LINE_HEIGHT);

/** Whether programming ligatures are enabled in the code/statement editor. */
export const editorLigatures = signal<boolean>(DEFAULT_EDITOR_LIGATURES);

/** Whether practical-subset Vim mode is enabled in the Markdown editor (default off). */
export const editorVimMode = signal<boolean>(DEFAULT_EDITOR_VIM_MODE);

/** Switches the app's appearance immediately via NSH's native `setColorScheme`. */
export function setAppearanceMode(mode: AppearanceMode): void {
  const next: AppearanceMode = mode === "light" || mode === "dark" ? mode : "system";
  appearanceMode.set(next);
  try {
    setColorScheme(next);
  } catch {
    // Headless test environments may not expose a window appearance host.
  }
}

/** Updates the editor font size (clamped to 11..20 pt). */
export function setEditorFontSize(size: number): void {
  if (!Number.isFinite(size)) return;
  editorFontSize.set(Math.min(20, Math.max(11, Math.round(size * 2) / 2)));
}

/** Updates the editor line-height multiplier (clamped to 1.25..2.0). */
export function setEditorLineHeight(lineHeight: number): void {
  if (!Number.isFinite(lineHeight)) return;
  editorLineHeight.set(Math.min(2.0, Math.max(1.25, Math.round(lineHeight * 20) / 20)));
}

/** Toggles ligatures in the editor. */
export function setEditorLigatures(enabled: boolean): void {
  editorLigatures.set(Boolean(enabled));
}

/** Toggles Vim practical-subset mode in the editor. */
export function setEditorVimMode(enabled: boolean): void {
  editorVimMode.set(Boolean(enabled));
}

export interface AppearancePrefs {
  appearance?: AppearanceMode;
  editorFontSize?: number;
  editorLineHeight?: number;
  editorLigatures?: boolean;
  editorVimMode?: boolean;
}

/** Applies a batch of persisted appearance & editor typography preferences. */
export function applyAppearancePrefs(prefs: AppearancePrefs): void {
  batch(() => {
    if (prefs.appearance !== undefined) setAppearanceMode(prefs.appearance);
    if (prefs.editorFontSize !== undefined) setEditorFontSize(prefs.editorFontSize);
    if (prefs.editorLineHeight !== undefined) setEditorLineHeight(prefs.editorLineHeight);
    if (prefs.editorLigatures !== undefined) setEditorLigatures(prefs.editorLigatures);
    if (prefs.editorVimMode !== undefined) setEditorVimMode(prefs.editorVimMode);
  });
}

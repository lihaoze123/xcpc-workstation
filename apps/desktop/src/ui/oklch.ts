// OKLCH color helpers (Phase 8F-Refine G-1). Pure TypeScript, free of `nsh` imports.
//
// OJ native colors are tuned in OKLCH: keep the hue, clamp only the perceptual lightness `L`
// so the color reaches >= 3:1 contrast against the surface it sits on (WCAG non-text
// graphics), and lower chroma only as far as needed to stay inside sRGB. Darkening in HSL
// collapses yellows/oranges into mustard brown; OKLCH keeps them amber.

export interface Oklch {
  l: number;
  c: number;
  h: number;
}

/** Surface colors the tuned graphics sit on (`--bg-surface` light / dark). */
const SURFACE_LIGHT = "#FFFFFF";
const SURFACE_DARK = "#111113";

/** WCAG minimum contrast for non-text graphics (dots, bars, bands). */
const MIN_GRAPHIC_CONTRAST = 3.05; // small margin over 3:1 so hex rounding never dips below

function parseHex(hex: string): [number, number, number] | null {
  const clean = hex.trim().replace(/^#/, "");
  if (/^[0-9a-fA-F]{3}$/.test(clean) || /^[0-9a-fA-F]{4}$/.test(clean)) {
    return [0, 1, 2].map((i) => parseInt(clean[i] + clean[i], 16) / 255) as [number, number, number];
  }
  if (/^[0-9a-fA-F]{6}$/.test(clean) || /^[0-9a-fA-F]{8}$/.test(clean)) {
    return [0, 2, 4].map((i) => parseInt(clean.slice(i, i + 2), 16) / 255) as [number, number, number];
  }
  return null;
}

const toLinear = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const toGamma = (v: number) => (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055);

function linearToOklab(r: number, g: number, b: number): [number, number, number] {
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}

function oklabToLinear(L: number, a: number, b: number): [number, number, number] {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ];
}

function oklchToLinear(c: Oklch): [number, number, number] {
  const rad = (c.h * Math.PI) / 180;
  return oklabToLinear(c.l, c.c * Math.cos(rad), c.c * Math.sin(rad));
}

const inGamut = (rgb: readonly number[]) => rgb.every((v) => v >= -1e-4 && v <= 1 + 1e-4);

/** Parses `#RGB` / `#RRGGBB` into OKLCH; `null` for anything else. */
export function hexToOklch(hex: string): Oklch | null {
  const rgb = parseHex(hex);
  if (!rgb) return null;
  const [L, a, b] = linearToOklab(toLinear(rgb[0]), toLinear(rgb[1]), toLinear(rgb[2]));
  const c = Math.hypot(a, b);
  let h = (Math.atan2(b, a) * 180) / Math.PI;
  if (h < 0) h += 360;
  return { l: L, c, h };
}

/** Reduces chroma (keeping L and h) until the color fits sRGB. */
function gamutMap(c: Oklch): Oklch {
  if (inGamut(oklchToLinear(c))) return c;
  let lo = 0;
  let hi = c.c;
  for (let i = 0; i < 24; i++) {
    const mid = (lo + hi) / 2;
    if (inGamut(oklchToLinear({ ...c, c: mid }))) lo = mid;
    else hi = mid;
  }
  return { ...c, c: lo };
}

/** Formats an OKLCH color as `#RRGGBB`, lowering chroma as needed to fit sRGB. */
export function oklchToHex(color: Oklch): string {
  const fitted = gamutMap({ l: Math.max(0, Math.min(1, color.l)), c: Math.max(0, color.c), h: color.h });
  const lin = oklchToLinear(fitted);
  const hex = (v: number) =>
    Math.round(Math.max(0, Math.min(1, toGamma(Math.max(0, Math.min(1, v))))) * 255)
      .toString(16)
      .padStart(2, "0");
  return `#${hex(lin[0])}${hex(lin[1])}${hex(lin[2])}`.toUpperCase();
}

function luminanceOfLinear(rgb: readonly number[]): number {
  const [r, g, b] = rgb.map((v) => Math.max(0, Math.min(1, v)));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** WCAG relative luminance of a hex color (0 for unparsable input). */
export function relativeLuminance(hex: string): number {
  const rgb = parseHex(hex);
  if (!rgb) return 0;
  return luminanceOfLinear(rgb.map(toLinear));
}

/** WCAG contrast ratio between two hex colors. */
export function contrastRatio(a: string, b: string): number {
  const la = relativeLuminance(a);
  const lb = relativeLuminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

/**
 * Tunes an OJ native color for non-text graphics on the light / dark surface: same hue,
 * lightness clamped to reach >= 3:1 contrast, chroma lowered only to stay in gamut.
 * Colors that already pass are returned unchanged (normalized to `#RRGGBB`).
 */
export function readableGraphicColor(hex: string, dark: boolean): string {
  const key = `${hex}|${dark ? 1 : 0}`;
  const hit = graphicCache.get(key);
  if (hit) return hit;
  const out = computeGraphicColor(hex, dark);
  graphicCache.set(key, out);
  return out;
}

const graphicCache = new Map<string, string>();

function computeGraphicColor(hex: string, dark: boolean): string {
  const base = hexToOklch(hex);
  if (!base) return hex;
  const surfaceY = relativeLuminance(dark ? SURFACE_DARK : SURFACE_LIGHT);
  const passes = (c: Oklch) => {
    const y = luminanceOfLinear(oklchToLinear(gamutMap(c)));
    const ratio = (Math.max(y, surfaceY) + 0.05) / (Math.min(y, surfaceY) + 0.05);
    return ratio >= MIN_GRAPHIC_CONTRAST;
  };
  if (passes(base)) return oklchToHex(base);
  // Light surface: darken; dark surface: lighten. Binary-search the closest passing L.
  let lo = dark ? base.l : 0;
  let hi = dark ? 1 : base.l;
  for (let i = 0; i < 24; i++) {
    const mid = (lo + hi) / 2;
    const ok = passes({ ...base, l: mid });
    if (dark) {
      if (ok) hi = mid;
      else lo = mid;
    } else if (ok) lo = mid;
    else hi = mid;
  }
  return oklchToHex({ ...base, l: dark ? hi : lo });
}

/** `hex` at `alpha` as an `rgba()` string (for low-opacity bands). */
export function withAlpha(hex: string, alpha: number): string {
  const rgb = parseHex(hex);
  if (!rgb) return hex;
  const [r, g, b] = rgb.map((v) => Math.round(v * 255));
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

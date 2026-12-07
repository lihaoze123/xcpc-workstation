// Pure TypeScript types & helpers for declarative OJ native difficulty and rating scales
// (Phase 8E), with OKLCH-tuned native colors for graphics (Phase 8F-Refine G-1). Free of `nsh` runtime imports for headless tests.

import { ratingTier } from "../logic";
import { readableGraphicColor } from "../oklch";

export type DifficultyKind = "rating" | "tiers";

export interface DifficultyTierSpec {
  min?: number | null;
  value?: number | null;
  label: string;
  label_en?: string | null;
  color: string;
  priority?: number | null;
}

export interface DifficultySpec {
  kind: DifficultyKind;
  tiers: DifficultyTierSpec[];
}

export interface RatingTierSpec {
  min: number;
  label: string;
  label_en?: string | null;
  color: string;
}

export interface RatingSpec {
  tiers: RatingTierSpec[];
}

export interface OjWebLoginSpec {
  login_url: string;
  origin?: string | null;
  check_js?: string | null;
  extract_handle_js?: string | null;
}

export interface OjMetaSpec {
  short_name?: string | null;
  handle_placeholder?: string | null;
  handle_placeholder_en?: string | null;
  slug_prefix?: string | null;
  web_login?: OjWebLoginSpec | null;
}

export interface OjPlatformMetadata {
  plugin_id: string;
  name: string;
  enabled: boolean;
  pending_trust?: boolean;
  difficulty?: DifficultySpec | null;
  rating?: RatingSpec | null;
  oj?: OjMetaSpec | null;
}

export interface ResolvedDifficultyBadge {
  text: string;
  color: string;
  /** True when the color is a raw CSS hex string (from plugin manifest) rather than a CF tier token. */
  isNativeColor: boolean;
}

/** Parses the JSON returned by `preview.ojPlatformsMetadata().reportJson`. */
export function parseOjPlatformsMetadata(json: string | null | undefined): OjPlatformMetadata[] {
  if (!json) return [];
  try {
    const parsed = JSON.parse(json) as { platforms?: unknown };
    if (!parsed || !Array.isArray(parsed.platforms)) return [];
    return parsed.platforms.filter(
      (item): item is OjPlatformMetadata =>
        !!item && typeof item === "object" && typeof (item as { plugin_id?: unknown }).plugin_id === "string",
    );
  } catch {
    return [];
  }
}

/** Builds a lowercase `plugin_id -> OjPlatformMetadata` lookup map. */
export function indexOjPlatformsMetadata(list: readonly OjPlatformMetadata[]): Map<string, OjPlatformMetadata> {
  const map = new Map<string, OjPlatformMetadata>();
  for (const item of list) {
    map.set(item.plugin_id.trim().toLowerCase(), item);
  }
  return map;
}

/** Parses an optional JSON string from `PluginSummaryJs` (`difficultyJson` / `ratingJson` / `ojJson`). */
export function parseJsonOpt<T>(raw: string | null | undefined): T | null {
  if (!raw) return null;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return null;
  }
}

/** Matches a problem's native `raw_rating` against a platform's `[difficulty]` spec. */
export function matchDifficultyTier(spec: DifficultySpec | null | undefined, rawRating: number): DifficultyTierSpec | null {
  if (!spec || !Array.isArray(spec.tiers) || spec.tiers.length === 0) return null;
  if (spec.kind === "tiers") {
    return spec.tiers.find((t) => t.value != null && t.value === rawRating) ?? null;
  }
  let matched = spec.tiers[0];
  for (const tier of spec.tiers) {
    if (tier.min != null && rawRating >= tier.min) {
      matched = tier;
    }
  }
  return matched;
}

/** Matches an account/contest numeric `rating` against a platform's `[rating]` spec. */
export function matchRatingTier(spec: RatingSpec | null | undefined, rating: number): RatingTierSpec | null {
  if (!spec || !Array.isArray(spec.tiers) || spec.tiers.length === 0) return null;
  let matched = spec.tiers[0];
  for (const tier of spec.tiers) {
    if (rating >= tier.min) {
      matched = tier;
    }
  }
  return matched;
}

/** Picks the localized tier label (`label_en` in English when provided, else `label`). */
export function localizedTierLabel(
  tier: { label: string; label_en?: string | null },
  isEn: boolean,
): string {
  if (isEn && tier.label_en && tier.label_en.trim() !== "") return tier.label_en;
  return tier.label;
}

/**
 * Tunes an OJ native color for non-text graphics (dots, bars, bands) on the current surface
 * (Phase 8F-Refine G-1): tuned in OKLCH — hue kept, lightness clamped to >= 3:1 contrast,
 * chroma lowered only to stay in gamut. Never use the result as a text color.
 */
export function readableNativeColor(hex: string, dark: boolean): string {
  return readableGraphicColor(hex, dark);
}

/**
 * Resolves native display label & color for a problem's difficulty.
 *
 * Rules (Phase 8E §3.1 / §3.5):
 * 1. If pre-resolved `label` and `color` from Core (`difficulty_label`/`difficulty_color`) are present,
 *    use them directly (respecting `tiers` vs `rating`: for `rating` platforms the numeric rating is shown
 *    when `rating` is provided and `kind === "rating"`, whereas `tiers` shows the tier label).
 * 2. Otherwise look up the platform's `[difficulty]` metadata.
 * 3. NEVER fall back to Codeforces `ratingTier` for non-Codeforces platforms!
 *    Only pure-local problems without a platform (or explicit `"codeforces"` when metadata is not yet loaded)
 *    may use the default CF tier scale.
 */
export function resolveNativeDifficulty(params: {
  rating?: number | null;
  platform?: string | null;
  label?: string | null;
  labelEn?: string | null;
  color?: string | null;
  metadataByPlatform?: ReadonlyMap<string, OjPlatformMetadata>;
  isEn?: boolean;
}): ResolvedDifficultyBadge | null {
  const { rating, platform, label, labelEn, color, metadataByPlatform, isEn = false } = params;
  const platKey = platform?.trim().toLowerCase() ?? "";
  const meta = platKey ? metadataByPlatform?.get(platKey) : undefined;
  const spec = meta?.difficulty ?? null;

  // 1. Pre-resolved label & color from backend (SubmissionViewRow / MatchedProblemRef / HeatmapCell)
  if (color && (label || rating != null)) {
    const resolvedLabel = isEn && labelEn && labelEn.trim() !== "" ? labelEn : label;
    const text =
      spec?.kind === "rating" && rating != null
        ? String(rating)
        : resolvedLabel && resolvedLabel.trim() !== ""
          ? resolvedLabel
          : rating != null
            ? String(rating)
            : "";
    if (text) {
      return { text, color, isNativeColor: true };
    }
  }

  if (rating == null) return null;

  // 2. Platform metadata `[difficulty]`
  if (spec) {
    const tier = matchDifficultyTier(spec, rating);
    if (spec.kind === "tiers") {
      if (tier) {
        return {
          text: localizedTierLabel(tier, isEn),
          color: tier.color,
          isNativeColor: true,
        };
      }
      // Unmatched discrete tier value: show raw value in neutral color, never CF scale.
      return { text: String(rating), color: "#71717A", isNativeColor: true };
    }
    // kind === "rating"
    return {
      text: String(rating),
      color: tier?.color ?? "#71717A",
      isNativeColor: true,
    };
  }

  // 3. Explicit non-CF platform without loaded metadata: neutral display, NEVER CF ratingTier.
  if (platKey && platKey !== "codeforces" && platKey !== "local") {
    return { text: String(rating), color: "#71717A", isNativeColor: true };
  }

  // 4. Local problem without platform (or CF before metadata loads): use default numeric scale.
  return {
    text: String(rating),
    color: ratingTier(rating),
    isNativeColor: false,
  };
}

/**
 * Resolves native display label & color from a `[[source]].difficulty` string (Phase 8E B-7).
 * Numeric strings (e.g. `"1900"`) delegate to `resolveNativeDifficulty`; tier labels (e.g. `"入门"`)
 * match the platform's `[difficulty]` tiers to recover the native color and localized label.
 */
export function resolveSourceDifficulty(params: {
  difficulty?: string | null;
  platform?: string | null;
  metadataByPlatform?: ReadonlyMap<string, OjPlatformMetadata>;
  isEn?: boolean;
}): ResolvedDifficultyBadge | null {
  const raw = params.difficulty?.trim() ?? "";
  if (!raw) return null;
  if (/^-?\d+$/.test(raw)) {
    return resolveNativeDifficulty({
      rating: Number.parseInt(raw, 10),
      platform: params.platform,
      metadataByPlatform: params.metadataByPlatform,
      isEn: params.isEn,
    });
  }
  const platKey = params.platform?.trim().toLowerCase() ?? "";
  const spec = platKey ? params.metadataByPlatform?.get(platKey)?.difficulty ?? null : null;
  if (spec && spec.tiers.length > 0) {
    const lower = raw.toLowerCase();
    const matched = spec.tiers.find(
      (t) =>
        t.label.trim().toLowerCase() === lower ||
        (t.label_en != null && t.label_en.trim().toLowerCase() === lower),
    );
    if (matched) {
      return {
        text: localizedTierLabel(matched, params.isEn ?? false),
        color: matched.color,
        isNativeColor: true,
      };
    }
  }
  return { text: raw, color: "#71717A", isNativeColor: true };
}

/**
 * Resolves the native account/contest rating color for `platform` using its effective `[rating]` spec.
 * Never falls back to Codeforces `ratingTier` for non-CF platforms.
 */
export function resolveAccountRatingColor(
  platform: string | null | undefined,
  rating: number | null | undefined,
  metadataByPlatform?: ReadonlyMap<string, OjPlatformMetadata>,
): string | null {
  if (rating == null) return null;
  const platKey = platform?.trim().toLowerCase() ?? "";
  const meta = platKey ? metadataByPlatform?.get(platKey) : undefined;
  const ratingSpec = meta?.rating ?? null;
  if (ratingSpec) {
    const tier = matchRatingTier(ratingSpec, rating);
    return tier?.color ?? null;
  }
  return null;
}

/**
 * Builds the Rating chart's background tier bands from a platform's `[rating]` spec
 * (Phase 8F-Refine O-6): each band spans `[min, nextMin)` and carries the tuned tier color.
 * Empty when the platform declares no tiers (the chart then falls back to a plain grid).
 */
export function buildPlatformRatingBands(
  spec: RatingSpec | null | undefined,
  dark: boolean,
): { min: number; max: number; color: string }[] {
  if (!spec || spec.tiers.length === 0) return [];
  const sorted = [...spec.tiers].sort((a, b) => a.min - b.min);
  return sorted.map((tier, idx) => ({
    min: idx === 0 ? Number.NEGATIVE_INFINITY : tier.min,
    max: idx + 1 < sorted.length ? sorted[idx + 1].min : Number.POSITIVE_INFINITY,
    color: readableGraphicColor(tier.color, dark),
  }));
}

/** Returns the localized handle placeholder from `[oj]` metadata, or `fallback` when absent. */
export function resolveHandlePlaceholder(
  oj: OjMetaSpec | null | undefined,
  isEn: boolean,
  fallback: string,
): string {
  if (!oj) return fallback;
  if (isEn) {
    return oj.handle_placeholder_en?.trim() || oj.handle_placeholder?.trim() || fallback;
  }
  return oj.handle_placeholder?.trim() || oj.handle_placeholder_en?.trim() || fallback;
}

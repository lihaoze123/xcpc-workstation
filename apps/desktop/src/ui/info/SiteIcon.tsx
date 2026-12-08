// Site identity for directory entries and feed sources (`docs/specs/info/9a-polish.md` §4 S-1).
//
// A fixed-size slot that never changes size: a monogram placeholder (hue hashed from the site)
// shows at once, and the cached or freshly fetched favicon fades in over it in place — zero
// layout shift. Icons come from the Rust core as `data:` URIs (fetched straight from each site,
// cached under `<dataDir>/favicons/`), so the UI never talks to the network itself.

import { colorScheme, Image, signal, Text, View } from "nsh";
import { Icon, type IconName } from "../Icon";
import { oklchToHex } from "../oklch";
import { preview } from "../store";
import { FONT_WEIGHT, inner, opacityTransition, RADIUS } from "../tokens";
import { monogramGlyph, monogramHue, parseInfoReport } from "./infoLogic";

/** Resolved icons by key (`https://host/` or `img:<url>`), shared by every view. */
const icons = signal<Record<string, string>>({});
const requested = new Set<string>();

function merge(found: Record<string, string> | undefined) {
  if (!found || Object.keys(found).length === 0) return;
  icons.set({ ...icons(), ...found });
}

/**
 * Makes `keys` available: cached icons are read synchronously (first paint already has them),
 * missing or stale ones are fetched on a background thread and fade in when they arrive.
 */
export function requestSiteIcons(keys: readonly (string | null | undefined)[]) {
  const fresh = [...new Set(keys.filter((k): k is string => Boolean(k)))].filter((k) => !requested.has(k));
  if (fresh.length === 0) return;
  for (const k of fresh) requested.add(k);
  const cached = parseInfoReport<{ icons?: Record<string, string>; pending?: string[] }>(
    preview.infoIconsCached(fresh),
    {},
  );
  merge(cached.icons);
  const pending = cached.pending ?? [];
  if (pending.length === 0) return;
  void preview
    .infoIconsResolveAsync(pending)
    .then((res) => merge(parseInfoReport<{ icons?: Record<string, string> }>(res, {}).icons))
    .catch(() => {});
}

/** The icon `data:` URI for a key, once known. */
export function siteIcon(key: string | null | undefined): string | undefined {
  return key ? icons()[key] : undefined;
}

/**
 * The 32pt identity slot. `inline` is an icon already in hand (`data:` URI bundled with a pack);
 * otherwise `iconKey` names the cached site icon. `seed` picks the monogram hue.
 */
export function SiteIcon(props: {
  title: string;
  seed: string;
  iconKey?: string | null;
  inline?: string | null;
  size?: number;
  /** Corner radius of the container this slot sits in, for a concentric corner. */
  outerRadius?: number;
  /** Padding between that container's edge and this slot. */
  outerPadding?: number;
  /** Neutral icon to show instead of a colored monogram when no favicon is available (Q5). */
  fallbackIcon?: IconName;
}) {
  const size = () => props.size ?? 32;
  const glyph = size() >= 24 ? Math.round(size() * 0.625) : Math.round(size() * 0.75);
  const radius = () =>
    props.outerRadius !== undefined
      ? Math.max(RADIUS.xs, inner(props.outerRadius, props.outerPadding ?? 0))
      : size() >= 24
        ? RADIUS.sm
        : RADIUS.xs;
  const src = () => props.inline || siteIcon(props.iconKey);
  const loaded = signal(false);
  const hue = () => monogramHue(props.seed || props.title);
  const dark = () => colorScheme() === "dark";
  const tint = () => oklchToHex({ l: dark() ? 0.3 : 0.94, c: dark() ? 0.035 : 0.03, h: hue() });
  const ink = () => oklchToHex({ l: dark() ? 0.82 : 0.42, c: 0.07, h: hue() });

  return (
    <View
      style={{
        width: size(),
        height: size(),
        flexShrink: 0,
        borderRadius: radius(),
        overflow: "hidden",
        alignItems: "center",
        justifyContent: "center",
        position: "relative",
      }}
      class="bg-muted"
    >
      {/* Fallback: neutral icon when `fallbackIcon` is set (Q5), otherwise colored monogram. */}
      <View
        style={{
          position: "absolute",
          top: 0,
          right: 0,
          bottom: 0,
          left: 0,
          alignItems: "center",
          justifyContent: "center",
          backgroundColor: props.fallbackIcon ? undefined : tint(),
          opacity: src() && loaded() ? 0 : 1,
          ...opacityTransition("base"),
        }}
      >
        {props.fallbackIcon ? (
          <Icon name={props.fallbackIcon} size="sm" tone="muted-foreground" />
        ) : (
          <Text
            style={{
              fontSize: Math.round(size() * 0.44),
              lineHeight: Math.round(size() * 0.5),
              fontWeight: FONT_WEIGHT.semibold,
              color: ink(),
            }}
          >
            {monogramGlyph(props.title)}
          </Text>
        )}
      </View>
      {src() ? (
        <Image
          src={src()!}
          onLoad={() => loaded.set(true)}
          style={{
            width: glyph,
            height: glyph,
            opacity: loaded() ? 1 : 0,
            ...opacityTransition("base"),
          }}
        />
      ) : null}
    </View>
  );
}

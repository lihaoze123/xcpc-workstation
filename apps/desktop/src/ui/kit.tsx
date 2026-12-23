// Small building blocks shared by the views: buttons with color press feedback and
// focus-visible ring (§8.3), keycaps, tooltips that name their shortcut, rating badges,
// the freeze lock and a segmented control with a sliding indicator. All of them on `nsh` views.

import {
  cleanup,
  colorScheme,
  effect,
  keymap,
  signal,
  Text,
  View,
  type InputRef,
  type JSX,
  type KeyEvent,
  type StyleProp,
  type TextStyle,
  type ViewStyle,
} from "nsh";
import { Input, Tooltip } from "nsh/base";
import { colorTransition, indicatorTransition, opacityTransition, pressActiveStyle, pressTransition } from "./tokens";
import { cardShadow, popoverShadow, tierColor, windowActive } from "./theme";
import { asDifficulty, DIFFICULTY_TIER, difficultyLabel, type DifficultyLevel, type TierName } from "./logic";
import { locale, t } from "./i18n";
import {
  readableNativeColor,
  resolveNativeDifficulty,
  resolveSourceDifficulty,
  type OjPlatformMetadata,
} from "./training/difficulty";
import { ojPlatformsMetadataMap } from "./training/difficultyState";
import { Icon, type IconName, type IconSize, type IconTone } from "./Icon";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, inner, RADIUS, SPACE, type ControlSize } from "./tokens";

export type TooltipSide = "top" | "bottom" | "left" | "right";

/** A keystroke as the platform writes it (`Ctrl+K`). */
export function keyLabel(keystroke: string): string {
  try {
    return keymap.label(keystroke);
  } catch {
    return keystroke;
  }
}

/** A keycap. */
export function Kbd(props: { keys: string; faint?: boolean; onPopover?: boolean }) {
  return (
    <View
      style={{
        height: 18, // token-exempt: compact inline keycap height
        paddingLeft: SPACE[4],
        paddingRight: SPACE[4],
        borderRadius: RADIUS.xs,
        borderWidth: 1,
        justifyContent: "center",
        flexShrink: 0,
      }}
      class={props.faint ? "border-border" : props.onPopover ? "border-border bg-accent" : "border-border bg-muted"}
    >
      <Text
        style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
        class="text-muted-foreground"
      >
        {keyLabel(props.keys)}
      </Text>
    </View>
  );
}

/** A tooltip (600 ms) with optional shortcut keycap on its right (§9.6). Auto-sizes for multi-line labels. */
export function tip(label: string, keys?: string, side?: TooltipSide): JSX.Element {
  const multiline = label.includes("\n");
  return (
    <Tooltip
      delay={600}
      placement={side ?? "top"}
      style={
        multiline
          ? {
              maxWidth: 360,
              paddingLeft: SPACE[8],
              paddingRight: SPACE[8],
              paddingTop: SPACE[6],
              paddingBottom: SPACE[6],
              borderRadius: RADIUS.sm,
              borderWidth: 1,
              boxShadow: popoverShadow(),
            }
          : {
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[8],
              paddingLeft: SPACE[8],
              paddingRight: SPACE[6],
              height: CONTROL.sm,
              borderRadius: RADIUS.sm,
              borderWidth: 1,
              boxShadow: popoverShadow(),
            }
      }
      class="bg-popover border-border"
    >
      <Text style={{ fontSize: FONT_SIZE.caption }} class="text-foreground">
        {label}
      </Text>
      {!multiline && keys && <Kbd keys={keys} onPopover />}
    </Tooltip>
  );
}

/** A tooltip with the full text of a truncated label (Phase 6F §1): `tip()`'s delay and side, up to 360pt wide and 4 lines. */
export function truncTip(label: string): JSX.Element {
  return (
    <Tooltip
      delay={600}
      placement="top"
      style={{
        maxWidth: 360,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        paddingTop: SPACE[4],
        paddingBottom: SPACE[4],
        borderRadius: RADIUS.sm,
        borderWidth: 1,
        boxShadow: popoverShadow(),
      }}
      class="bg-popover border-border"
    >
      <Text style={{ fontSize: FONT_SIZE.caption, numberOfLines: 4, textOverflow: "ellipsis" }} class="text-foreground">
        {label}
      </Text>
    </Tooltip>
  );
}

function flattenTextStyle(style: StyleProp<TextStyle>): TextStyle {
  if (!style) return {};
  if (Array.isArray(style)) return Object.assign({}, ...style.map((s) => flattenTextStyle(s as StyleProp<TextStyle>)));
  return style as TextStyle;
}

const NON_COLOR_TEXT_CLASSES = new Set([
  "text-xs",
  "text-sm",
  "text-base",
  "text-lg",
  "text-xl",
  "text-2xl",
  "text-3xl",
  "text-4xl",
  "text-5xl",
  "text-6xl",
  "text-7xl",
  "text-8xl",
  "text-9xl",
  "text-left",
  "text-center",
  "text-right",
  "text-justify",
  "text-start",
  "text-end",
  "text-ellipsis",
  "text-clip",
  "text-wrap",
  "text-nowrap",
  "text-balance",
  "text-pretty",
]);

function isTextColorToken(token: string): boolean {
  // Variant-prefixed classes (e.g. `hover:text-foreground`) do not set the base color.
  if (token.includes(":") || !token.startsWith("text-")) return false;
  if (NON_COLOR_TEXT_CLASSES.has(token)) return false;
  // Arbitrary font-size values like `text-[13px]` or `text-[0.875rem]` are not colors.
  if (/^text-\[(?:\d|\.|length:)/.test(token)) return false;
  return token.length > "text-".length;
}

/**
 * Resolve the class string for `<TruncText>`: if neither `cls` (base text color utility) nor
 * `style` (`color`) sets an explicit foreground color, default to `text-foreground` so NSH's
 * `<Text>` never falls back to `#000000` in dark mode.
 */
export function resolveTruncTextClass(cls?: string, style?: StyleProp<TextStyle>): string {
  const inlineColor = flattenTextStyle(style).color;
  if (typeof inlineColor === "string" && inlineColor.trim().length > 0) {
    return cls ?? "";
  }
  const tokens = cls ? cls.trim().split(/\s+/).filter(Boolean) : [];
  if (tokens.some(isTextColorToken)) {
    return cls ?? "";
  }
  return tokens.length > 0 ? `${cls!.trim()} text-foreground` : "text-foreground";
}

/**
 * A `<Text>` with `numberOfLines` + `textOverflow: "ellipsis"` that shows its full text in a
 * tooltip only when it is actually cut off (Phase 6F §1).
 *
 * `onTextLayout` cannot tell on its own: an ellipsized line reports the box's width, which a
 * text sized to its content reports too, and headless engines report the box for every line.
 * So an invisible, zero-height, clipped probe lays out the same text unconstrained and its own
 * frame is compared with the visible one: one line at `max-content` width against the box's
 * width; several lines at the box's width, without a line limit, against the box's height.
 * An explicit `tooltip` always wins.
 */
export function TruncText(props: {
  style?: StyleProp<TextStyle>;
  class?: string;
  tooltip?: JSX.Element;
  testID?: string;
  onPress?: () => void;
  /** Tooltip text when the children are not a plain string. */
  label?: string;
  /** Told whenever the text starts or stops being cut off. */
  onTruncatedChange?: (truncated: boolean) => void;
  children?: JSX.Element;
}) {
  const box = signal({ width: 0, height: 0 });
  const probe = signal({ width: 0, height: 0 });
  const multiLine = () => {
    const n = flattenTextStyle(props.style).numberOfLines;
    return typeof n === "number" && n > 1;
  };
  const label = () => {
    if (props.label !== undefined) return props.label;
    const c = props.children as unknown;
    return typeof c === "string" || typeof c === "number" ? String(c) : "";
  };
  const truncated = () => {
    const b = box();
    const p = probe();
    if (b.width <= 0 || p.width <= 0 || !label()) return false;
    return multiLine() ? p.height > b.height + 0.5 : p.width > b.width + 0.5;
  };
  const textClass = () => resolveTruncTextClass(props.class, props.style);
  effect(() => {
    const cut = truncated();
    props.onTruncatedChange?.(cut);
  });
  return (
    <>
      <Text
        style={props.style}
        class={textClass()}
        testID={props.testID}
        onPress={props.onPress}
        onLayout={(e) => box.set({ width: e.bounds.size.width, height: e.bounds.size.height })}
        tooltip={props.tooltip ?? (truncated() ? truncTip(label()) : undefined)}
      >
        {props.children}
      </Text>
      <View
        accessibilityElementsHidden
        importantForAccessibility="no-hide-descendants"
        style={{
          position: "absolute",
          left: 0,
          top: 0,
          width: multiLine() ? Math.max(1, box().width) : "max-content",
          height: 0,
          overflow: "hidden",
          opacity: 0,
          alignItems: "flex-start",
          pointerEvents: "none",
        }}
      >
        <Text
          style={[
            props.style,
            {
              position: "relative",
              flexGrow: 0,
              flexShrink: 0,
              flexBasis: "auto",
              minWidth: 0,
              width: multiLine() ? "100%" : "max-content",
              numberOfLines: multiLine() ? 0 : 1,
            },
          ]}
          onLayout={(e) => probe.set({ width: e.bounds.size.width, height: e.bounds.size.height })}
        >
          {label()}
        </Text>
      </View>
    </>
  );
}

type Variant = "primary" | "outline" | "ghost" | "danger";

export const FOCUS_RING = "focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-ring";
export const SOLID_FOCUS_RING = "focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-primary-foreground/85";

const VARIANT: Record<Variant, { box: string; disabledBox: string; text: string }> = {
  primary: {
    box: `bg-primary hover:bg-sidebar-primary active:opacity-90 ${SOLID_FOCUS_RING}`,
    disabledBox: "bg-primary",
    text: "text-primary-foreground",
  },
  outline: {
    box: `border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`,
    disabledBox: "border border-border bg-card",
    text: "text-foreground",
  },
  ghost: {
    box: `hover:bg-muted active:bg-accent ${FOCUS_RING}`,
    disabledBox: "",
    text: "text-foreground",
  },
  danger: {
    box: `bg-chart-5 hover:opacity-90 active:opacity-80 ${SOLID_FOCUS_RING}`,
    disabledBox: "bg-chart-5",
    text: "text-primary-foreground",
  },
};

const VARIANT_TONE: Record<Variant, IconTone> = {
  primary: "primary-foreground",
  outline: "foreground",
  ghost: "secondary-foreground",
  danger: "primary-foreground",
};

const BTN_PAD_X: Record<ControlSize, number> = {
  sm: 10, // token-exempt: compact outline button horizontal padding between SPACE[8] and SPACE[12]
  md: SPACE[12],
  lg: SPACE[16],
};

const BTN_ICON_PAD_LEFT: Record<ControlSize, number> = {
  sm: SPACE[8],
  md: 10, // token-exempt: icon+label optical left padding between SPACE[8] and SPACE[12]
  lg: SPACE[12],
};

/** A button: `sm` (24), `md` (28, default), or `lg` (32) points tall, radius 6, color feedback on hover/press (§8.3). */
export function Btn(props: {
  label?: string;
  icon?: IconName;
  children?: JSX.Element;
  variant?: Variant;
  size?: ControlSize;
  disabled?: boolean;
  onPress?: () => void;
  tooltip?: JSX.Element;
  style?: StyleProp<ViewStyle>;
  textStyle?: StyleProp<TextStyle>;
  testID?: string;
}) {
  const variant = props.variant ?? "outline";
  const v = VARIANT[variant];
  const isPrimary = variant === "primary";
  const size = props.size ?? "md";
  const height = CONTROL[size];
  // Reactive: a label that appears later (e.g. a toolbar widening) must widen the button too.
  const iconOnly = () => props.label === undefined && !props.children;
  const padLeft = props.icon ? BTN_ICON_PAD_LEFT[size] : BTN_PAD_X[size];
  const padRight = BTN_PAD_X[size];
  return (
    <View
      testID={props.testID}
      disabled={props.disabled}
      onPress={() => {
        if (!props.disabled) props.onPress?.();
      }}
      tooltip={props.tooltip}
      class={props.disabled ? v.disabledBox : v.box}
      activeStyle={isPrimary ? pressActiveStyle(props.disabled) : undefined}
      style={[
        {
          height,
          flexShrink: 0,
          // An icon alone makes a square.
          ...(iconOnly() ? { width: height } : { paddingLeft: padLeft, paddingRight: padRight }),
          borderRadius: RADIUS.sm,
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "center",
          gap: SPACE[6],
          opacity: props.disabled ? 0.6 : 1,
          ...(isPrimary ? { transform: "scale(1)", ...pressTransition() } : colorTransition()),
        },
        props.style,
      ]}
    >
      {props.icon && <Icon name={props.icon} size={size === "sm" ? "sm" : "md"} tone={VARIANT_TONE[variant]} />}
      {props.label !== undefined && (
        <Text
          class={v.text}
          style={[{ fontSize: size === "sm" ? FONT_SIZE.caption : FONT_SIZE.body, numberOfLines: 1, textOverflow: "ellipsis" }, props.textStyle]}
        >
          {props.label}
        </Text>
      )}
      {props.children}
    </View>
  );
}

/** A square icon button with color feedback on hover/press (§8.3). */
export function IconBtn(props: {
  icon: IconName;
  tone?: IconTone;
  iconSize?: IconSize;
  onPress?: () => void;
  /** Required hover tooltip describing the icon action; pass `false` only for explicitly decorative opt-outs. */
  tooltip: JSX.Element | false;
  disabled?: boolean;
  size?: ControlSize;
  style?: StyleProp<ViewStyle>;
  testID?: string;
}) {
  const size = props.size ?? "md";
  const px = CONTROL[size];
  return (
    <View
      testID={props.testID}
      disabled={props.disabled}
      onPress={() => {
        if (!props.disabled) props.onPress?.();
      }}
      tooltip={props.tooltip || undefined}
      class={props.disabled ? "" : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={[
        {
          width: px,
          height: px,
          flexShrink: 0,
          borderRadius: RADIUS.sm,
          alignItems: "center",
          justifyContent: "center",
          opacity: props.disabled ? 0.4 : 1,
          ...colorTransition(),
        },
        props.style,
      ]}
    >
      <Icon name={props.icon} size={props.iconSize ?? (size === "sm" ? "sm" : "md")} tone={props.tone} />
    </View>
  );
}

/** §3.3's desaturated tier colors (Light / Dark) for the tiers the 5 levels borrow. */
const DIFFICULTY_TIER_TONE: Partial<Record<TierName, [string, string]>> = {
  newbie: ["#52525B", "#A1A1AA"],
  pupil: ["#15803D", "#4ADE80"],
  expert: ["#1D4ED8", "#60A5FA"],
  candidate_master: ["#7E22CE", "#C084FC"],
  grandmaster: ["#B91C1C", "#F87171"],
};

/** A level's dot color: its borrowed tier's §3.3 desaturated tone, OKLCH-tuned for graphics; never a text color. */
export function difficultyColor(level: DifficultyLevel): string {
  const dark = colorScheme() === "dark";
  const [light, darkTone] = DIFFICULTY_TIER_TONE[DIFFICULTY_TIER[level]]!;
  return readableNativeColor(dark ? darkTone : light, dark);
}

/** The `6pt` tier dot of a self-rated level (§3.3), the same shape as the OJ native dot. */
export function DifficultyDot(props: { level: DifficultyLevel }) {
  return (
    <View
      style={{
        width: 6, // token-exempt: 6pt tier dot (§3.3)
        height: 6,
        borderRadius: RADIUS.full,
        backgroundColor: difficultyColor(props.level),
        flexShrink: 0,
      }}
    />
  );
}

/**
 * Self-rated difficulty (Phase 11E, §3.3): a tier dot + neutral secondary text (`● 很简单` .. `● 很难`)
 * in a fixed, start-aligned slot wide enough for the longest level, so the dots form one column;
 * an unrated problem keeps the slot, empty.
 */
export function DifficultyText(props: { level?: number | null }) {
  const level = () => asDifficulty(props.level);
  return (
    <View
      style={{
        height: 18, // token-exempt: compact inline difficulty slot height
        width: locale() === "en" ? 68 : 48, // token-exempt: dot + gap + the longest level name (Very easy / 很简单) at caption
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[6],
        flexShrink: 0,
      }}
    >
      <If when={level()}>
        <DifficultyDot level={level()!} />
        <Text class="text-secondary-foreground" style={{ flexShrink: 1, minWidth: 0, fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.regular, numberOfLines: 1, textOverflow: "ellipsis" }}>
          {difficultyLabel(level())}
        </Text>
      </If>
    </View>
  );
}

export type RatingBadgeTone = "neutral" | "oj";

/**
 * A difficulty / rating display (§3.3 / Phase 8E-Craft D-5), `tabular-nums`; an unrated problem keeps the slot, empty.
 * - `tone="neutral"` (default): neutral secondary-foreground number without tier color (library, contests, studio).
 * - `tone="oj"`: 6pt native-colored dot + foreground number (training; G-1: text never takes the native color).
 */
export function RatingBadge(props: {
  rating?: number | null;
  platform?: string | null;
  label?: string | null;
  labelEn?: string | null;
  color?: string | null;
  sourceDifficulty?: string | null;
  metadataByPlatform?: ReadonlyMap<string, OjPlatformMetadata>;
  tone?: RatingBadgeTone;
}) {
  const isDark = () => colorScheme() === "dark";
  const isEn = () => locale() === "en";
  const isOj = () => props.tone === "oj";
  const resolved = () => {
    const metaMap = props.metadataByPlatform ?? ojPlatformsMetadataMap();
    const direct = resolveNativeDifficulty({
      rating: props.rating,
      platform: props.platform,
      label: props.label,
      labelEn: props.labelEn,
      color: props.color,
      metadataByPlatform: metaMap,
      isEn: isEn(),
    });
    if (direct) return direct;
    if (props.sourceDifficulty) {
      return resolveSourceDifficulty({
        difficulty: props.sourceDifficulty,
        platform: props.platform,
        metadataByPlatform: metaMap,
        isEn: isEn(),
      });
    }
    return null;
  };
  const fg = () => {
    const r = resolved();
    if (!r) return tierColor("unrated");
    return r.isNativeColor ? readableNativeColor(r.color, isDark()) : tierColor(r.color as TierName);
  };
  return (
    <View
      style={{
        height: 18, // token-exempt: compact inline rating slot height
        minWidth: 38,
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "flex-end",
        gap: SPACE[6],
        flexShrink: 0,
      }}
    >
      <If when={isOj() && !!resolved()}>
        <View
          style={{
            width: 6, // token-exempt: 6pt OJ tier indicator dot (§3.3)
            height: 6,
            borderRadius: RADIUS.full,
            backgroundColor: fg(),
            flexShrink: 0,
          }}
        />
      </If>
      <Text
        class={isOj() ? "text-foreground" : "text-secondary-foreground"}
        style={{
          fontSize: FONT_SIZE.caption,
          fontWeight: FONT_WEIGHT.regular,
          fontVariant: ["tabular-nums"],
        }}
      >
        {resolved()?.text ?? ""}
      </Text>
    </View>
  );
}

/** A tag chip. */
export function Chip(props: { label: string; active?: boolean; onPress?: () => void; maxWidth?: ViewStyle["maxWidth"]; tooltip?: JSX.Element; testID?: string }) {
  const interactive = !!props.onPress;
  const cls = props.active
    ? interactive
      ? `bg-accent active:opacity-90 ${FOCUS_RING}`
      : "bg-accent"
    : interactive
      ? `bg-muted hover:bg-accent active:bg-accent ${FOCUS_RING}`
      : "bg-muted";
  return (
    <View
      testID={props.testID}
      onPress={props.onPress ? () => props.onPress!() : undefined}
      tooltip={props.tooltip}
      class={cls}
      style={{
        height: 20, // token-exempt: compact inline tag chip height
        maxWidth: props.maxWidth ?? "100%",
        minWidth: 0,
        overflow: "hidden",
        paddingLeft: SPACE[6],
        paddingRight: SPACE[6],
        borderRadius: RADIUS.xs,
        flexDirection: "row",
        alignItems: "center",
        ...colorTransition(),
      }}
    >
      <If
        when={!!props.tooltip}
        else={
          <TruncText
            style={{ fontSize: FONT_SIZE.caption, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
            class={props.active ? "text-foreground" : "text-secondary-foreground"}
          >
            {props.label}
          </TruncText>
        }
      >
        <Text
          style={{ fontSize: FONT_SIZE.caption, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
          class={props.active ? "text-foreground" : "text-secondary-foreground"}
        >
          {props.label}
        </Text>
      </If>
    </View>
  );
}

/** The finalized lock (§6.5): the same line lock as everywhere, fading in when `closed` turns true. */
export function Lock(props: { closed: boolean; size?: IconSize }) {
  return (
    <Icon
      name="lock"
      size={props.size ?? "sm"}
      tone="muted-foreground"
      style={{ opacity: props.closed ? 1 : 0, ...opacityTransition() }}
    />
  );
}

/**
 * A segmented control of equal-width items with a sliding indicator (150 ms, §8):
 * the active item changes in the frame of the press.
 */
function estimateSegmentedItemWidth(label: string): number {
  let textPx = 0;
  for (const ch of label) {
    const code = ch.codePointAt(0) ?? 0;
    if (code >= 0x2e80) {
      textPx += 13;
    } else if (code >= 65 && code <= 90) {
      textPx += 8.6;
    } else {
      textPx += 7.4;
    }
  }
  return Math.max(48, Math.ceil(textPx) + SPACE[20]);
}

export type SegmentedSize = "sm" | "md";

/** The indicator and slot hover radius, concentric with the track: padding 2 + border 1 inside `RADIUS.md` (Phase 9D G-5). */
export const SEGMENT_RADIUS = inner(RADIUS.md, SPACE[2] + 1);

export function Segmented<T extends string>(props: {
  items: readonly { value: T; label: string; keys?: string; tooltip?: string; testID?: string; dot?: boolean }[];
  value: T;
  onChange: (value: T) => void;
  /** Visual height: `"md"` (28pt toolbar, default) or `"sm"` (24pt section header). */
  size?: SegmentedSize;
  itemWidth?: number;
  /** Size each segment to its label width instead of forcing a uniform fixed slot width. */
  autoWidth?: boolean;
  /** Stretch to fill parent container width, dividing space equally across items. */
  fullWidth?: boolean;
  underline?: boolean;
  centered?: boolean;
  disabled?: boolean;
}) {
  const size = props.size ?? "md";
  const fixedW = props.itemWidth ?? 56;
  const trackWidth = signal(0);
  const measuredSlots = signal<Record<string, { x: number; width: number }>>({});
  const itemWidths = () =>
    props.autoWidth ? props.items.map((i) => estimateSegmentedItemWidth(i.label)) : props.items.map(() => fixedW);
  const index = () => Math.max(0, props.items.findIndex((i) => i.value === props.value));
  const activeKey = () => props.items[index()]?.value;
  const fullSlotW = () => {
    const count = Math.max(1, props.items.length);
    const innerW = Math.max(0, trackWidth() - (props.underline ? 0 : SPACE[2] * 2 + 2));
    return innerW > 0 ? innerW / count : fixedW;
  };
  const indicatorOffset = () => {
    const key = activeKey();
    if (props.autoWidth && key && measuredSlots()[key]) {
      const slot = measuredSlots()[key];
      // Subtract track padding (SPACE[2]) + 1px borderWidth so the indicator aligns with the slot inside the border box.
      return props.underline ? slot.x : Math.max(0, slot.x - SPACE[2] - 1);
    }
    if (props.fullWidth) {
      return index() * fullSlotW();
    }
    const widths = itemWidths();
    const idx = index();
    let offset = 0;
    for (let i = 0; i < idx && i < widths.length; i++) offset += widths[i];
    return offset;
  };
  const indicatorWidth = () => {
    const key = activeKey();
    if (props.autoWidth && key && measuredSlots()[key]) {
      return measuredSlots()[key].width;
    }
    if (props.fullWidth) {
      return fullSlotW();
    }
    const widths = itemWidths();
    return widths[index()] ?? fixedW;
  };
  const totalWidth = () => itemWidths().reduce((acc, v) => acc + v, 0);
  const trackStyle = (): ViewStyle =>
    props.underline
      ? {
          flexDirection: "row",
          alignSelf: "stretch",
          alignItems: "stretch",
          ...(props.fullWidth ? { width: "100%" } : {}),
          opacity: props.disabled ? 0.5 : 1,
        }
      : {
          flexDirection: "row",
          ...(props.fullWidth
            ? { width: "100%" }
            : props.autoWidth
              ? { flexShrink: 0 }
              : { width: totalWidth() + SPACE[2] * 2 + 2, flexShrink: 0 }),
          ...(props.centered ? { alignSelf: "center" } : {}),
          height: CONTROL[size],
          padding: SPACE[2],
          borderRadius: RADIUS.md,
          borderWidth: 1,
          overflow: "hidden",
          alignItems: "stretch",
          opacity: props.disabled ? 0.5 : 1,
        };
  const slotPadX = size === "sm" ? SPACE[8] : SPACE[12];
  const dark = () => colorScheme() === "dark";
  return (
    <View
      onLayout={(e) => {
        if (props.fullWidth && e.bounds.size.width > 0 && Math.abs(e.bounds.size.width - trackWidth()) > 0.5) {
          trackWidth.set(e.bounds.size.width);
        }
      }}
      style={trackStyle()}
      class={props.underline ? undefined : dark() ? "bg-background border-border" : "bg-muted border-border"}
    >
      <View
        style={{
          position: "absolute",
          width: indicatorWidth(),
          ...(props.underline
            ? { left: 0, bottom: 0, height: 2, borderRadius: 1 } // token-exempt: 2px underline tab indicator
            : { left: SPACE[2], top: SPACE[2], bottom: SPACE[2], borderRadius: SEGMENT_RADIUS, boxShadow: cardShadow() }),
          transform: `translateX(${indicatorOffset()}px)`,
          ...indicatorTransition(),
        }}
        class={
          props.underline
            ? windowActive()
              ? "bg-primary"
              : "bg-muted-foreground"
            : dark()
              ? "bg-accent border border-border"
              : "bg-card"
        }
      />
      <Each of={props.items} key={(i) => i.value}>
        {(item) => {
          const active = () => item().value === props.value;
          const slotWidth = () => (props.autoWidth ? undefined : fixedW);
          return (
            <View
              testID={item().testID}
              disabled={props.disabled}
              onLayout={(e) => {
                if (!props.autoWidth) return;
                const val = item().value;
                const prev = measuredSlots()[val];
                const nx = e.bounds.origin.x;
                const nw = e.bounds.size.width;
                if (nw > 0 && (!prev || Math.abs(prev.x - nx) > 0.5 || Math.abs(prev.width - nw) > 0.5)) {
                  measuredSlots.set({ ...measuredSlots(), [val]: { x: nx, width: nw } });
                }
              }}
              onPress={() => {
                if (!props.disabled) props.onChange(item().value);
              }}
              tooltip={item().tooltip ? tip(item().tooltip!) : item().keys ? tip(item().label, item().keys) : undefined}
              class={
                props.disabled
                  ? ""
                  : active()
                    ? FOCUS_RING
                    : props.underline
                      ? `hover:bg-muted/60 active:bg-accent/60 ${FOCUS_RING}`
                      : dark()
                        ? `hover:bg-muted/80 active:bg-accent/70 ${FOCUS_RING}`
                        : `hover:bg-background/60 active:bg-accent/60 ${FOCUS_RING}`
              }
              style={{
                ...(props.fullWidth
                  ? { flex: 1, minWidth: 0 }
                  : props.autoWidth
                    ? { paddingLeft: slotPadX, paddingRight: slotPadX, flexShrink: 0 }
                    : { width: slotWidth() }),
                ...(props.underline ? { marginTop: SPACE[6], marginBottom: SPACE[6] } : {}),
                alignItems: "center",
                justifyContent: "center",
                borderRadius: SEGMENT_RADIUS,
                ...colorTransition(),
              }}
            >
              <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "center", gap: SPACE[4], maxWidth: "100%" }}>
                <Text
                  style={{
                    fontSize: size === "sm" ? FONT_SIZE.caption : FONT_SIZE.body,
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                    minWidth: 0,
                    flexShrink: 1,
                    ...colorTransition(),
                  }}
                  class={active() ? "text-foreground" : props.disabled ? "text-secondary-foreground" : "text-secondary-foreground hover:text-foreground"}
                >
                  {item().label}
                </Text>
                <If when={item().dot}>
                  <View
                    testID={item().testID ? `${item().testID}-dot` : undefined}
                    style={{
                      width: 5,
                      height: 5,
                      borderRadius: RADIUS.full,
                      flexShrink: 0,
                    }}
                    class="bg-primary"
                  />
                </If>
              </View>
            </View>
          );
        }}
      </Each>
    </View>
  );
}

/** A spinner that shows only after 150 ms (§9.4): faster work never blinks it. */
export function DelayedSpinner(props: { active: boolean; size?: number; class?: string }) {
  const shown = signal(false);
  let timer: number | undefined;
  effect(() => {
    const active = props.active;
    clearTimeout(timer);
    if (!active) shown.set(false);
    else timer = setTimeout(() => shown.set(true), 150);
  });
  cleanup(() => clearTimeout(timer));
  const size = props.size ?? 12;
  return (
    <View
      style={{
        width: size,
        height: size,
        borderRadius: size / 2,
        borderWidth: 1.5,
        borderTopColor: "transparent",
        opacity: shown() ? 1 : 0,
        animationName: "spin",
        animationDuration: 700,
        animationIterationCount: "infinite",
        animationTimingFunction: "linear",
        animationFrameRate: 30,
      }}
      class={props.class ?? "border-secondary-foreground"}
    />
  );
}

/** A field label above a control in the inspector and dialogs. */
export function FieldLabel(props: { label: string }) {
  return (
    <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
      {props.label}
    </Text>
  );
}

/** A small downward chevron. */
export function Chevron(props: { size?: IconSize; tone?: IconTone }) {
  return <Icon name="chevronDown" size={props.size ?? "sm"} tone={props.tone ?? "muted-foreground"} />;
}

/**
 * Shared search input with leading search icon, reserved clear-button slot (zero layout shift),
 * focus-within ring, and Escape-to-clear when non-empty.
 */
export function SearchInput(props: {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  testID?: string;
  inputRef?: (r: InputRef) => void;
  style?: StyleProp<ViewStyle>;
  captureKeys?: readonly string[];
  onKeyDown?: (e: KeyEvent) => void;
  onSubmit?: () => void;
  autoFocus?: boolean;
}) {
  let innerRef: InputRef | undefined;
  const hasValue = () => props.value.length > 0;
  const captureKeys = () => {
    const base = props.captureKeys ? [...props.captureKeys] : [];
    if (hasValue() && !base.includes("escape")) base.push("escape");
    return base.length > 0 ? base : undefined;
  };
  return (
    <View
      style={[
        {
          height: CONTROL.md,
          borderRadius: RADIUS.sm,
          paddingLeft: SPACE[8],
          paddingRight: SPACE[4],
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[6],
        },
        props.style,
      ]}
      class="bg-card border border-border focus-within:border-primary focus-within:ring-1 focus-within:ring-inset focus-within:ring-ring transition-colors"
      captureKeys={captureKeys()}
      onKeyDown={(e) => {
        if (e.key === "Escape" && props.value.length > 0) {
          props.onChange("");
        }
        props.onKeyDown?.(e);
      }}
    >
      <Icon name="search" size="sm" tone="muted-foreground" />
      <Input
        ref={(r) => {
          innerRef = r;
          props.inputRef?.(r);
        }}
        testID={props.testID}
        value={props.value}
        placeholder={props.placeholder}
        autoFocus={props.autoFocus}
        autoCapitalize="none"
        autoCorrect={false}
        onChange={(e) => props.onChange(e.value)}
        onSubmit={props.onSubmit}
        style={{ flex: 1, minWidth: 0, height: CONTROL.sm, fontSize: FONT_SIZE.body }}
        class="bg-transparent text-foreground placeholder:text-muted-foreground"
      />
      <View style={{ width: CONTROL.sm, height: CONTROL.sm, flexShrink: 0, alignItems: "center", justifyContent: "center" }}>
        <If when={hasValue()}>
          <IconBtn
            testID={props.testID ? `${props.testID}-clear` : undefined}
            size="sm"
            icon="x"
            tone="muted-foreground"
            tooltip={tip(t("library.clearSearch"), "escape")}
            onPress={() => {
              props.onChange("");
              innerRef?.focus();
            }}
          />
        </If>
      </View>
    </View>
  );
}

/**
 * Reusable in-place transient flag (`design-system.md` §6.5): flips to `true` for
 * `durationMs` and automatically clears its timer on unmount via `cleanup()`.
 */
export function createTransientFlag(durationMs = 1600): {
  active: () => boolean;
  trigger: (msOverride?: number) => void;
  clear: () => void;
} {
  const state = signal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const clear = () => {
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
    state.set(false);
  };
  const trigger = (msOverride?: number) => {
    if (timer !== undefined) clearTimeout(timer);
    state.set(true);
    timer = setTimeout(() => {
      timer = undefined;
      state.set(false);
    }, msOverride ?? durationMs);
  };
  cleanup(() => {
    if (timer !== undefined) clearTimeout(timer);
  });
  return { active: () => state(), trigger, clear };
}

/**
 * Reusable in-place transient value (`design-system.md` §6.5): holds a value `T` for
 * `durationMs`, then resets to `undefined`, cleaning up its timer automatically on unmount.
 */
export function createTransientValue<T>(durationMs = 1600): {
  value: () => T | undefined;
  trigger: (val: T, msOverride?: number) => void;
  clear: () => void;
} {
  const state = signal<T | undefined>(undefined);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const clear = () => {
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
    state.set(undefined);
  };
  const trigger = (val: T, msOverride?: number) => {
    if (timer !== undefined) clearTimeout(timer);
    state.set(val);
    timer = setTimeout(() => {
      timer = undefined;
      state.set(undefined);
    }, msOverride ?? durationMs);
  };
  cleanup(() => {
    if (timer !== undefined) clearTimeout(timer);
  });
  return { value: () => state(), trigger, clear };
}

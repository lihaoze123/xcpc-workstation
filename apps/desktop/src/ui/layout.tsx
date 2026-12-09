// The page structure every space shares, so the same thing sits in the same place:
// a list column whose 52-point toolbar ends with its 新建 action, and a detail column
// whose head puts the title and its facts on the left and the actions on the right,
// top-aligned with the title. Empty states are an icon, one sentence and one way on.

import { cleanup, createAnimatedValue, effect, signal, Text, untracked, View, type ContextMenuEvent, type JSX, type StyleProp, type ViewRef, type ViewStyle } from "nsh";
import { t } from "./i18n";
import { Icon, type IconName } from "./Icon";
import { DelayedSpinner, FOCUS_RING, IconBtn, Segmented, tip, TruncText } from "./kit";
import { aiPanelRightInset } from "./store";
import { panelShadow, popoverShadow } from "./theme";
import {
  animateLayoutStandard,
  colorTransition,
  CONTROL,
  DURATION,
  FONT_SIZE,
  GUTTER,
  LINE_HEIGHT,
  opacityTransition,
  RADIUS,
  SIDEBAR,
  SPACE,
  SPRING,
  insertFadeDelayMs,
  isReducedMotion,
  scaledDuration,
  sidebarSpring,
  springSettleMs,
  structuralFadeMs,
  TOOLBAR,
  TYPE,
} from "./tokens";

export { GUTTER, TOOLBAR };

/** Floating `--bg-surface` inset panel on `--bg-canvas` (Phase 6D §3). */
export function InsetPanel(props: {
  flushLeft?: boolean;
  direction?: "row" | "column";
  testID?: string;
  children?: JSX.Element;
}) {
  const rightInset = () => {
    const aiW = aiPanelRightInset();
    return aiW > 0 ? SPACE[4] + aiW : SPACE[8];
  };
  return (
    <View
      testID={props.testID}
      class="bg-card border border-border"
      style={{
        flex: 1,
        minWidth: 0,
        minHeight: 0,
        flexDirection: props.direction ?? "column",
        marginTop: SPACE[8],
        marginRight: rightInset(),
        marginBottom: SPACE[8],
        marginLeft: props.flushLeft ? SPACE[0] : SPACE[8],
        borderRadius: RADIUS.lg,
        overflow: "hidden",
        boxShadow: panelShadow(),
      }}
    >
      {props.children}
    </View>
  );
}

/** The list column's toolbar: search and filters on the left, 新建 at the right end. */
export function Toolbar(props: { children?: JSX.Element; style?: StyleProp<ViewStyle>; testID?: string }) {
  return (
    <View
      testID={props.testID}
      style={[
        {
          height: TOOLBAR,
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[6],
          paddingLeft: SPACE[12],
          paddingRight: SPACE[12],
          borderBottomWidth: 1,
          flexShrink: 0,
        },
        props.style,
      ]}
      class="border-border"
    >
      {props.children}
    </View>
  );
}

/**
 * A collapsible left sidebar beside its main column (Phase 8F-Refine G-3, Phase 9D G-4): fully
 * hidden when collapsed (no rail), `standard` 240 / `wide` 280 / `list` 340.
 * - Docked (non-float): an always-mounted clipping slot transitions `width: 0 <-> W` via NSH's
 *   native UI-thread `ViewRef.animateLayout(SPRING.smooth)` with the full-width sidebar anchored
 *   to its right edge (`alignItems: "flex-end"`), so the sidebar, main column, right-aligned
 *   actions, and centered empty states all interpolate together in one spring with zero frame-0
 *   or settle-time jumps.
 * - Float (narrow windows): the sidebar slides over a stationary main column via a native
 *   `AnimatedValue` `translateX` with `popoverShadow()`.
 * - Reduced motion: docks immediately and fades opacity over `DURATION.base`.
 */
export function WithSidebar(props: {
  open: boolean;
  width?: keyof typeof SIDEBAR;
  float?: boolean;
  sidebar: JSX.Element;
  footer?: JSX.Element;
  testID?: string;
  children?: JSX.Element;
}) {
  const width = () => SIDEBAR[props.width ?? "standard"];
  const initialWidth = untracked(width);
  const initiallyOpen = untracked(() => props.open);
  const initiallyFloat = untracked(() => props.float ?? false);
  const floatSlide = createAnimatedValue(initiallyOpen && initiallyFloat ? 0 : -initialWidth);
  const fade = createAnimatedValue(1);
  /** The sidebar content is rendered (open, or still animating out). */
  const mounted = signal(initiallyOpen);
  /** The sidebar slot takes its width in the row (open and non-float). */
  const docked = signal(initiallyOpen && !initiallyFloat);
  let slotRef: ViewRef | undefined;
  let generation = 0;
  let initialized = false;
  /** Until the frame after the first layout, a change (a width-driven auto-collapse) lands at once. */
  let settled = false;
  let settleRaf: number | undefined;
  let unmountTimer: ReturnType<typeof setTimeout> | undefined;

  function clearUnmountTimer() {
    if (unmountTimer !== undefined) {
      clearTimeout(unmountTimer);
      unmountTimer = undefined;
    }
  }

  effect(() => {
    const open = props.open;
    const float = props.float ?? false;
    if (!initialized) {
      initialized = true;
      return;
    }
    untracked(() => {
      const gen = ++generation;
      const w = width();
      clearUnmountTimer();
      if (!settled) {
        void floatSlide.stop();
        void fade.stop();
        floatSlide.set(open && float ? 0 : -w);
        fade.set(1);
        mounted.set(open);
        docked.set(open && !float);
        return;
      }
      if (float) {
        docked.set(false);
        if (open) {
          mounted.set(true);
          if (isReducedMotion()) {
            floatSlide.set(0);
            fade.set(0);
            void fade.timing(1, { duration: scaledDuration(DURATION.base) });
          } else {
            fade.set(1);
            void floatSlide.spring(0, sidebarSpring());
          }
          return;
        }
        const finishFloatClose = () => {
          if (gen !== generation) return;
          floatSlide.set(-w);
          mounted.set(false);
        };
        if (isReducedMotion()) void fade.timing(0, { duration: scaledDuration(DURATION.base) }).then(finishFloatClose);
        else void floatSlide.spring(-w, sidebarSpring()).then(finishFloatClose);
        return;
      }

      // Docked (non-float): animate the slot width natively via `slotRef.animateLayout`.
      void floatSlide.stop();
      floatSlide.set(-w);
      if (open) {
        mounted.set(true);
        if (isReducedMotion()) {
          docked.set(true);
          fade.set(0);
          void fade.timing(1, { duration: scaledDuration(DURATION.base) });
        } else {
          fade.set(1);
          if (!docked()) {
            slotRef?.animateLayout({ type: "spring", ...sidebarSpring() });
            docked.set(true);
          }
        }
        return;
      }
      if (isReducedMotion()) {
        const finishReducedClose = () => {
          if (gen !== generation) return;
          docked.set(false);
          mounted.set(false);
          fade.set(1);
        };
        void fade.timing(0, { duration: scaledDuration(DURATION.base) }).then(finishReducedClose);
        return;
      }
      if (docked()) {
        slotRef?.animateLayout({ type: "spring", ...sidebarSpring() });
        docked.set(false);
      }
      unmountTimer = setTimeout(() => {
        unmountTimer = undefined;
        if (gen !== generation) return;
        mounted.set(false);
      }, springSettleMs(SPRING.smooth) + 40);
    });
  });
  cleanup(() => {
    generation++;
    clearUnmountTimer();
    if (settleRaf !== undefined) cancelAnimationFrame(settleRaf);
    void floatSlide.stop();
    void fade.stop();
  });

  const floating = () => (props.float ?? false) && mounted();
  const renderSidebarBody = () => (
    <>
      <View style={{ flex: 1, minHeight: 0 }}>{props.sidebar}</View>
      {props.footer && (
        <View
          class="border-border"
          style={{ flexShrink: 0, borderTopWidth: 1, padding: SPACE[8], flexDirection: "row", alignItems: "center", gap: SPACE[4] }}
        >
          {props.footer}
        </View>
      )}
    </>
  );

  return (
    <View
      style={{ flex: 1, minWidth: 0, minHeight: 0, flexDirection: "row", overflow: "hidden" }}
      onLayout={() => {
        if (settled || settleRaf !== undefined) return;
        settleRaf = requestAnimationFrame(() => {
          settleRaf = undefined;
          settled = true;
        });
      }}
    >
      <View
        ref={(r) => (slotRef = r)}
        style={{
          width: docked() ? width() : 0,
          flexShrink: 0,
          overflow: "hidden",
          alignItems: "flex-end",
          flexDirection: "row",
          justifyContent: "flex-end",
          minHeight: 0,
        }}
      >
        <If when={mounted() && !(props.float ?? false)}>
          <View
            testID={props.testID}
            class="bg-card border-border"
            style={{
              width: width(),
              flexShrink: 0,
              alignSelf: "stretch",
              borderRightWidth: 1,
              flexDirection: "column",
              minHeight: 0,
              opacity: fade,
            }}
          >
            {renderSidebarBody()}
          </View>
        </If>
      </View>
      <If when={floating()}>
        <View
          testID={props.testID}
          class="bg-card border-border"
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            bottom: 0,
            width: width(),
            borderRightWidth: 1,
            flexDirection: "column",
            minHeight: 0,
            zIndex: 1,
            boxShadow: popoverShadow(),
            opacity: fade,
            transform: [{ translateX: floatSlide }],
          }}
        >
          {renderSidebarBody()}
        </View>
      </If>
      <View style={{ flex: 1, minWidth: 0, minHeight: 0, flexDirection: "row" }}>{props.children}</View>
    </View>
  );
}

/** The sidebar collapse toggle, always the first item of the content toolbar (G-3). */
export function SidebarToggle(props: { open: boolean; onToggle: () => void; testID?: string }) {
  return (
    <IconBtn
      testID={props.testID}
      icon="panelLeft"
      tone={props.open ? "foreground" : "muted-foreground"}
      tooltip={tip(props.open ? t("sidebar.collapse") : t("sidebar.expand"))}
      onPress={props.onToggle}
    />
  );
}

/** A sidebar list row: optional icon, one-line label and a count; `indent` nests it under a heading. */
export function SidebarRow(props: {
  indent?: number;
  icon?: IconName;
  label: string;
  /** Omitted when there is nothing to count (no 「置顶 0」). */
  count?: number;
  active: boolean;
  onPress: () => void;
  onContextMenu?: (e: ContextMenuEvent) => void;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      onContextMenu={props.onContextMenu}
      class={
        props.active
          ? `bg-accent ${FOCUS_RING}`
          : `hover:bg-muted active:bg-accent ${FOCUS_RING}`
      }
      style={{
        height: CONTROL.md,
        paddingLeft: SPACE[8] + (props.indent ?? 0),
        paddingRight: SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        minWidth: 0,
        ...colorTransition(),
      }}
    >
      {props.icon && (
        <Icon
          name={props.icon}
          size="sm"
          tone={props.active ? "foreground" : "muted-foreground"}
        />
      )}
      <TruncText
        style={{
          flex: 1,
          minWidth: 0,
          fontSize: FONT_SIZE.body,
          lineHeight: LINE_HEIGHT.body,
          numberOfLines: 1,
          textOverflow: "ellipsis",
        }}
        class={props.active ? "text-foreground" : "text-secondary-foreground"}
      >
        {props.label}
      </TruncText>
      {props.count !== undefined ? (
        <Text
          style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], flexShrink: 0 }}
          class={props.active ? "text-foreground" : "text-muted-foreground"}
        >
          {String(props.count)}
        </Text>
      ) : null}
    </View>
  );
}

/** A text action in a sidebar's bottom row (G-4), e.g. 「+ 新建分组」. */
export function SidebarAction(props: {
  label?: string;
  icon?: IconName;
  trailingIcon?: IconName;
  /** Omitted when the action is a menu trigger. */
  onPress?: () => void;
  disabled?: boolean;
  tooltip?: JSX.Element;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      disabled={props.disabled}
      tooltip={props.tooltip}
      onPress={
        props.onPress
          ? () => {
              if (!props.disabled) props.onPress!();
            }
          : undefined
      }
      class={props.disabled ? "" : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={{
        height: CONTROL.md,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[6],
        opacity: props.disabled ? 0.4 : 1,
        ...colorTransition(),
      }}
    >
      {props.icon && <Icon name={props.icon} size="sm" tone="secondary-foreground" />}
      {props.label && (
        <Text
          style={{
            fontSize: FONT_SIZE.body,
            lineHeight: LINE_HEIGHT.body,
            numberOfLines: 1,
            textOverflow: "ellipsis",
            minWidth: 0,
          }}
          class="text-secondary-foreground"
        >
          {props.label}
        </Text>
      )}
      {props.trailingIcon && <Icon name={props.trailingIcon} size="sm" tone="muted-foreground" />}
    </View>
  );
}

/**
 * Second-level navigation (Phase 8F-Refine G-5): one row of smaller text labels at the top of
 * the content area, left-aligned under the toolbar's underline tabs. The active label differs
 * by color only (no weight change, so nothing shifts); `trailing` holds that view's controls.
 */
export function SubTabs<T extends string>(props: {
  items: readonly { value: T; label: string; testID?: string; dot?: boolean }[];
  value: T;
  onChange: (value: T) => void;
  trailing?: JSX.Element;
  /** The trailing element fills the rest of the row (it places its own spacer). */
  trailingFills?: boolean;
  bordered?: boolean;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      class={props.bordered ? "border-border" : undefined}
      style={{
        height: CONTROL.lg + SPACE[8],
        flexShrink: 0,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[4],
        paddingLeft: GUTTER - SPACE[8],
        paddingRight: GUTTER,
        ...(props.bordered ? { borderBottomWidth: 1 } : {}),
      }}
    >
      <Each of={props.items} key={(it) => it.value}>
        {(it) => {
          const active = () => it().value === props.value;
          return (
            <View
              testID={it().testID}
              onPress={() => props.onChange(it().value)}
              class={active() ? FOCUS_RING : `hover:bg-muted ${FOCUS_RING}`}
              style={{
                height: CONTROL.md,
                paddingLeft: SPACE[8],
                paddingRight: SPACE[8],
                borderRadius: RADIUS.sm,
                flexDirection: "row",
                alignItems: "center",
                gap: SPACE[4],
                ...colorTransition(),
              }}
            >
              <Text
                style={{
                  fontSize: FONT_SIZE.body,
                  lineHeight: LINE_HEIGHT.body,
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                  minWidth: 0,
                }}
                class={active() ? "text-foreground" : "text-muted-foreground"}
              >
                {it().label}
              </Text>
              {it().dot && (
                <View
                  testID={it().testID ? `${it().testID}-dot` : undefined}
                  style={{ width: SPACE[6], height: SPACE[6], borderRadius: RADIUS.full, flexShrink: 0 }}
                  class="bg-primary"
                />
              )}
            </View>
          );
        }}
      </Each>
      <If when={!props.trailingFills}>
        <View style={{ flex: 1 }} />
      </If>
      {props.trailing}
    </View>
  );
}

/**
 * A first-level space's sub-page switcher (Phase 9D G-1): the 52pt `Toolbar` with
 * navigation-level underline tabs on the left and that page's actions (`trailing`) on the
 * right. Every space with sub-pages uses it, so tabs and divider sit at the same height
 * everywhere; pills stay for parameters and `SubTabs` for second-level navigation.
 */
export function SpaceTabs<T extends string>(props: {
  items: readonly { value: T; label: string; testID?: string; keys?: string; dot?: boolean }[];
  value: T;
  onChange: (value: T) => void;
  trailing?: JSX.Element;
  testID?: string;
}) {
  return (
    <Toolbar testID={props.testID} style={{ paddingLeft: GUTTER, paddingRight: GUTTER }}>
      <Segmented items={props.items} value={props.value} onChange={props.onChange} autoWidth underline />
      <Spacer />
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flexShrink: 0 }}>{props.trailing}</View>
    </Toolbar>
  );
}

/** A flexible gap in a row. */
export function Spacer() {
  return <View style={{ flex: 1 }} />;
}

/** A detail column's head: title (one line) with its badge and actions on the right,
 * centered on the list toolbar's center line. When `second` is omitted, the header
 * stays `TOOLBAR` (52pt) tall and vertically centered so its bottom edge aligns with
 * the left toolbar without a blank metadata row. When `second` is present, tags/facts
 * wrap cleanly rather than being sliced mid-chip. */
export function DetailHeader(props: {
  /** Leading control before the title (the sidebar toggle, G-3). */
  leading?: JSX.Element;
  title: string;
  badge?: JSX.Element;
  second?: JSX.Element;
  actions?: JSX.Element;
  size?: "md" | "lg";
  bordered?: boolean;
}) {
  const hasSecond = () => props.second !== undefined && props.second !== null && props.second !== false;
  const hasLeading = () => props.leading !== undefined && props.leading !== null && props.leading !== false;
  const padLeft = () => (hasLeading() ? SPACE[12] : GUTTER);
  return (
    <View
      class={props.bordered ? "border-border" : undefined}
      style={[
        hasSecond()
          ? {
              paddingTop: (TOOLBAR - CONTROL.md) / 2,
              paddingBottom: SPACE[12],
              paddingLeft: padLeft(),
              paddingRight: GUTTER,
              gap: SPACE[8],
            }
          : { height: TOOLBAR, justifyContent: "center", paddingLeft: padLeft(), paddingRight: GUTTER },
        props.bordered ? { borderBottomWidth: 1, flexShrink: 0 } : { flexShrink: 0 },
      ]}
    >
      <View style={{ height: CONTROL.md, flexDirection: "row", alignItems: "center", gap: SPACE[8], overflow: "hidden" }}>
        {props.leading && <View style={{ flexShrink: 0 }}>{props.leading}</View>}
        <TruncText style={{ numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1, minWidth: 0, ...TYPE.title }} class="text-foreground">
          {props.title}
        </TruncText>
        {props.badge && <View style={{ flexShrink: 0 }}>{props.badge}</View>}
        <View style={{ flex: 1 }} />
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}>{props.actions}</View>
      </View>
      <If when={hasSecond()}>
        <View style={{ minHeight: 22, flexDirection: "row", flexWrap: "wrap", alignItems: "center", columnGap: SPACE[4], rowGap: SPACE[4] }}>
          {props.second}
        </View>
      </If>
    </View>
  );
}

/** Where an empty state's icon top sits, as a share of the whole inset panel's height (Phase 9D G-2). */
export const EMPTY_ANCHOR = 0.38;

/**
 * The space above a panel-anchored block (Phase 9D G-2 / G-3), first child of a column that
 * fills the rest of the panel below `inset` points of chrome: the next sibling's top lands at
 * `EMPTY_ANCHOR` of the whole panel. With panel height P = h + inset that is
 * EMPTY_ANCHOR·h − (1 − EMPTY_ANCHOR)·inset from the column's top: a percentage spacer pulled
 * up by a fixed lift, floored so a short column keeps a little air above.
 */
export function PanelAnchorSpacer(props: { inset?: number }) {
  const lift = () => (props.inset ?? 0) * (1 - EMPTY_ANCHOR);
  return <View style={{ height: `${EMPTY_ANCHOR * 100}%`, minHeight: SPACE[24] + lift(), marginBottom: -lift(), flexShrink: 0 }} />;
}

/**
 * An empty state anchored to the inset panel (Phase 9D G-2): the icon's top sits at
 * `EMPTY_ANCHOR` of the panel's height whatever chrome sits above it, so switching between
 * spaces or sub-pages never moves the icon or the title; extra lines only grow downward.
 * `inset` is the height of the chrome between the panel's top and this view (a 52pt
 * `Toolbar` / `SpaceTabs` → `TOOLBAR`). One sentence of hint (one line, ≤ ~400pt), one solid
 * primary action and at most one outline `secondary`, both the same size and with icons.
 */
export function EmptyState(props: {
  icon: IconName;
  title: string;
  hint?: string;
  action?: JSX.Element;
  secondary?: JSX.Element;
  inset?: number;
  testID?: string;
  style?: StyleProp<ViewStyle>;
}) {
  return (
    <View
      testID={props.testID}
      style={[{ flex: 1, alignSelf: "stretch", minHeight: 0, alignItems: "center", paddingHorizontal: GUTTER, overflow: "hidden" }, props.style]}
    >
      <PanelAnchorSpacer inset={props.inset} />
      <View style={{ alignItems: "center", flexShrink: 0 }}>
        <View testID={props.testID ? `${props.testID}-icon` : undefined} style={{ marginBottom: SPACE[16] }}>
          <Icon name={props.icon} size="lg" tone="muted-foreground" />
        </View>
        <View style={{ alignItems: "center", gap: SPACE[8], maxWidth: 400 }}>
          <Text style={{ ...TYPE.strong, textAlign: "center" }} class="text-foreground">
            {props.title}
          </Text>
          {props.hint && (
            <Text style={{ ...TYPE.caption, textAlign: "center" }} class="text-secondary-foreground">
              {props.hint}
            </Text>
          )}
        </View>
        {(props.action || props.secondary) && (
          <View style={{ marginTop: SPACE[20], flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            {props.action}
            {props.secondary}
          </View>
        )}
      </View>
    </View>
  );
}

/** Filter-yielded empty state (Phase 6F §3): no icon, one quiet sentence + text button to clear filters. */
export function FilterEmpty(props: {
  message: string;
  onClear?: () => void;
  clearLabel?: string;
  style?: StyleProp<ViewStyle>;
}) {
  return (
    <View
      style={[
        {
          flex: 1,
          flexDirection: "row",
          flexWrap: "wrap",
          alignItems: "center",
          justifyContent: "center",
          gap: SPACE[8],
          paddingHorizontal: SPACE[16],
          paddingVertical: SPACE[24],
        },
        props.style,
      ]}
    >
      <Text style={TYPE.caption} class="text-secondary-foreground">
        {props.message}
      </Text>
      {props.onClear && (
        <View
          onPress={() => props.onClear!()}
          class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
          style={{
            paddingHorizontal: SPACE[6],
            paddingVertical: SPACE[2],
            borderRadius: RADIUS.xs,
          }}
        >
          <Text style={TYPE.caption} class="text-ring">
            {props.clearLabel ?? t("library.filter.clear")}
          </Text>
        </View>
      )}
    </View>
  );
}

/** Block / card / panel-level empty state (Phase 6F §3): a single muted line, no icon. */
export function SectionEmpty(props: { message: string; align?: "center" | "start"; style?: StyleProp<ViewStyle> }) {
  const isStart = () => props.align === "start";
  return (
    <View style={[{ paddingHorizontal: SPACE[16], paddingVertical: SPACE[20], alignItems: isStart() ? "flex-start" : "center", justifyContent: isStart() ? "flex-start" : "center" }, props.style]}>
      <Text style={[TYPE.caption, { textAlign: isStart() ? "left" : "center" }]} class="text-muted-foreground">
        {props.message}
      </Text>
    </View>
  );
}

/** Page-level loading state (Phase 6F §3): centered `DelayedSpinner` (appears only after 150ms). */
export function PageLoading(props: { active: boolean; size?: number; style?: StyleProp<ViewStyle> }) {
  return (
    <View style={[{ flex: 1, alignItems: "center", justifyContent: "center" }, props.style]}>
      <DelayedSpinner active={props.active} size={props.size ?? 18} />
    </View>
  );
}

/** A flat titled group (Phase 8E-Craft D-1 & D-8, v0.12 V2): `heading` title, optional description, no outer card frame.
 *  Uses whitespace (`gap: SPACE[16]`) rather than row dividers by default; pass `divided` only for dense lists. */
export function Section(props: {
  title?: string;
  description?: string;
  trailing?: JSX.Element;
  divided?: boolean;
  separated?: boolean;
  children?: JSX.Element;
  style?: StyleProp<ViewStyle>;
}) {
  return (
    <View
      class={props.separated ? "border-t border-border" : undefined}
      style={[{ gap: SPACE[16], paddingTop: props.separated ? SPACE[24] : undefined }, props.style]}
    >
      {(props.title || props.description || props.trailing) && (
        <View style={{ flexDirection: "row", alignItems: "flex-end", gap: SPACE[8] }}>
          <View style={{ flex: 1, gap: SPACE[2] }}>
            {props.title && (
              <Text style={TYPE.heading} class="text-foreground">
                {props.title}
              </Text>
            )}
            {props.description && (
              <Text style={TYPE.caption} class="text-secondary-foreground">
                {props.description}
              </Text>
            )}
          </View>
          {props.trailing}
        </View>
      )}
      <View style={{ gap: props.divided ? SPACE[0] : SPACE[16] }}>{props.children}</View>
    </View>
  );
}

/** A flat row inside a `Section`: content on the left, an action on the right.
 *  Borderless by default (spaced by parent `gap`); pass `divided` only for dense lists that need a hairline. */
export function SectionRow(props: {
  children?: JSX.Element;
  trailing?: JSX.Element;
  first?: boolean;
  divided?: boolean;
  wrap?: boolean;
  style?: StyleProp<ViewStyle>;
}) {
  const showBorder = () => Boolean(props.divided) && !props.first;
  return (
    <View
      style={[
        {
          minHeight: props.divided ? TOOLBAR : CONTROL.lg,
          paddingLeft: SPACE[0],
          paddingRight: SPACE[0],
          paddingTop: props.divided ? SPACE[12] : SPACE[2],
          paddingBottom: props.divided ? SPACE[12] : SPACE[2],
          flexDirection: "row",
          flexWrap: props.wrap ? "wrap" : undefined,
          alignItems: "center",
          gap: SPACE[12],
          borderTopWidth: showBorder() ? 1 : 0,
        },
        props.style,
      ]}
      class={showBorder() ? "border-border" : undefined}
    >
      <View style={{ flex: 1, minWidth: props.wrap ? 180 : 0 }}>{props.children}</View>
      {props.trailing}
    </View>
  );
}

/**
 * Runs `fn` after the frame that mounts a transparent view has been painted: two
 * animation frames, so the opacity transition starts from the painted `0` instead of
 * being collapsed into the mount frame. `onReschedule` receives the second frame's id
 * so callers can still cancel it.
 */
function afterFirstPaint(fn: () => void, onReschedule?: (id: number) => void): number {
  return requestAnimationFrame(() => {
    const id = requestAnimationFrame(fn);
    onReschedule?.(id);
  });
}

/**
 * Collapsible disclosure body backed by scoped `ViewRef.animateLayout(SPRING.standard)` (Phase 6G §2).
 * Only animates this region and pushed siblings; clips with `overflow: "hidden"` and fades content.
 * Under reduced motion, expands/collapses instantaneously.
 */
export function Collapsible(props: { open: boolean; children?: JSX.Element; style?: ViewStyle }) {
  const mounted = signal(props.open);
  const shown = signal(props.open);
  let boxRef: ViewRef | undefined;
  let initialized = false;
  let raf: number | undefined;
  let closeTimer: ReturnType<typeof setTimeout> | undefined;

  function cancelPending() {
    if (raf !== undefined) {
      cancelAnimationFrame(raf);
      raf = undefined;
    }
    if (closeTimer !== undefined) {
      clearTimeout(closeTimer);
      closeTimer = undefined;
    }
  }

  effect(() => {
    const isOpen = props.open;
    const first = !initialized;
    initialized = true;
    cancelPending();
    if (first) {
      mounted.set(isOpen);
      shown.set(isOpen);
      return;
    }
    const fadeMs = structuralFadeMs();
    if (isOpen) {
      const wasMounted = untracked(mounted);
      if (!wasMounted) animateLayoutStandard(boxRef);
      mounted.set(true);
      if (fadeMs === 0 || wasMounted) {
        // Reopening mid-fade-out resumes the opacity transition from where it is.
        shown.set(true);
      } else {
        shown.set(false);
        raf = afterFirstPaint(
          () => {
            raf = undefined;
            shown.set(true);
          },
          (next) => (raf = next),
        );
      }
    } else if (fadeMs === 0) {
      shown.set(false);
      mounted.set(false);
    } else {
      // Fade the content out in place first, then collapse the height (Phase 6G §2).
      shown.set(false);
      closeTimer = setTimeout(() => {
        closeTimer = undefined;
        animateLayoutStandard(boxRef);
        mounted.set(false);
      }, fadeMs);
    }
  });

  cleanup(cancelPending);

  return (
    <View
      ref={(r) => {
        boxRef = r;
      }}
      style={[{ overflow: "hidden" }, props.style]}
    >
      <If when={mounted()}>
        <View
          style={{
            opacity: shown() ? 1 : 0,
            ...opacityTransition(),
          }}
        >
          {props.children}
        </View>
      </If>
    </View>
  );
}

/**
 * Scoped structural animation helper for non-virtual lists (Phase 6G §2):
 * - `insert`: mounts the new row transparent, calls `animateLayout(SPRING.standard)` to shift siblings down, then fades in.
 * - `remove`: fades the deleted row out over `DURATION.base`, then removes + `animateLayout(SPRING.standard)` shifts siblings up.
 * - `watchKeys`: reacts to external store-driven insertions/removals with `animateLayout(SPRING.standard)` + new-row fade-in.
 * Under reduced motion (`structuralFadeMs() === 0`), all mutations happen instantaneously without fade.
 */
export function createListMotion() {
  const entering = signal<ReadonlySet<string>>(new Set());
  const exiting = signal<ReadonlySet<string>>(new Set());
  let container: ViewRef | undefined;
  const timers = new Set<ReturnType<typeof setTimeout>>();
  const rafs = new Set<number>();

  cleanup(() => {
    for (const t of timers) clearTimeout(t);
    timers.clear();
    for (const r of rafs) cancelAnimationFrame(r);
    rafs.clear();
  });

  /** Fades inserted rows in once the siblings they push have settled (Phase 6G §2). */
  function fadeInAfterSettle(keys: readonly string[]) {
    const timer = setTimeout(() => {
      timers.delete(timer);
      trackFrame(() => clearEntering(keys));
    }, insertFadeDelayMs());
    timers.add(timer);
  }

  /** Runs `fn` once the transparent first frame has been painted (see `afterFirstPaint`). */
  function trackFrame(fn: () => void) {
    let id = 0;
    id = afterFirstPaint(() => {
      rafs.delete(id);
      fn();
    }, (next) => {
      rafs.delete(id);
      id = next;
      rafs.add(id);
    });
    rafs.add(id);
  }

  function clearEntering(keys: readonly string[]) {
    const next = new Set(entering());
    let changed = false;
    for (const k of keys) {
      if (next.delete(k)) changed = true;
    }
    if (changed) entering.set(next);
  }

  return {
    containerRef(r: ViewRef) {
      container = r;
    },
    rowOpacity(key: string): number {
      return entering().has(key) || exiting().has(key) ? 0 : 1;
    },
    rowStyle(key: string): ViewStyle {
      return {
        opacity: entering().has(key) || exiting().has(key) ? 0 : 1,
        ...opacityTransition(),
      };
    },
    insert(key: string, commit: () => void) {
      if (structuralFadeMs() === 0) {
        commit();
        return;
      }
      const next = new Set(entering());
      next.add(key);
      entering.set(next);
      animateLayoutStandard(container);
      commit();
      fadeInAfterSettle([key]);
    },
    remove(key: string, commit: () => void) {
      const fadeMs = structuralFadeMs();
      if (fadeMs === 0) {
        commit();
        return;
      }
      if (exiting().has(key)) return;
      const next = new Set(exiting());
      next.add(key);
      exiting.set(next);
      const timer = setTimeout(() => {
        timers.delete(timer);
        animateLayoutStandard(container);
        commit();
        const after = new Set(exiting());
        after.delete(key);
        exiting.set(after);
      }, fadeMs);
      timers.add(timer);
    },
    watchKeys(getKeys: () => readonly string[]) {
      let prev: string[] | undefined;
      effect(() => {
        const cur = [...getKeys()];
        if (prev === undefined) {
          prev = cur;
          return;
        }
        if (cur.length === prev.length && cur.every((k, i) => k === prev![i])) {
          return;
        }
        const prevSet = new Set(prev);
        const added = cur.filter((k) => !prevSet.has(k));
        prev = cur;
        if (structuralFadeMs() === 0) return;
        animateLayoutStandard(container);
        if (added.length > 0 && added.length <= 3) {
          const next = new Set(entering());
          for (const k of added) next.add(k);
          entering.set(next);
          fadeInAfterSettle(added);
        }
      });
    },
  };
}

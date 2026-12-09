// The 44-point title bar the app draws (`nsh.json` `titleBar: hidden, 44`): backed by
// `nsh/base`'s `TitleBar` for window-control safe areas and drag/double-click, while
// keeping the window's title in sync with what is open (§6.4).

import { colorScheme, effect, signal, Text, View, type JSX } from "nsh";
import { TitleBar as BaseTitleBar } from "nsh/base";
import { currentWindow, titleBar } from "nsh/desktop";
import { Preview } from "xcpc-workstation/native";
import { formatClockHms } from "./info/infoLogic";
import { FOCUS_RING, tip } from "./kit";
import { activeVpSessionId, focusPracticeContest } from "./store";
import { colorTransition, CONTROL, RADIUS, SPACE, TYPE } from "./tokens";
import { hasRunningVp, runningVpRemaining, runningVpSession } from "./training/vpSessionStore";

export const TITLE_BAR = 44;

/** Measured bounds of the primary window's TitleBar `center` slot (e.g. search pill),
 *  used by `CommandPalette` to expand in-place without floating a second box (D-12). */
export const titleBarCenterBounds = signal<{ x: number; y: number; width: number; height: number } | undefined>(undefined);

function readSecondaryTitleBarArea() {
  try {
    return titleBar();
  } catch {
    return { height: 0, left: 0, right: 0 };
  }
}

function isSecondaryWindow(): boolean {
  try {
    return currentWindow().id !== "main";
  } catch {
    return false;
  }
}

/** Keeps the window's title at `title()`. Call while rendering (it takes `currentWindow()`). */
export function useWindowTitle(title: () => string) {
  let win: ReturnType<typeof currentWindow> | undefined;
  try {
    win = currentWindow();
  } catch {
    win = undefined; // headless tests, off desktops
  }
  let last = "";
  effect(() => {
    const t = title();
    if (t === last) return;
    last = t;
    win?.set({ title: t });
  });
}

export function TitleBar(props: {
  leading?: JSX.Element;
  center?: JSX.Element;
  trailing?: JSX.Element;
  inset?: number;
  borderless?: boolean;
  /** Makes the bar a hover `group`, so trailing controls can show only while the bar is hovered. */
  hoverGroup?: boolean;
}) {
  const pad = props.inset ?? 12;
  const secondary = isSecondaryWindow();
  if (!secondary) {
    effect(() => {
      try {
        Preview.setWindowChromeDark(colorScheme() === "dark");
      } catch {
        // Headless test environments or non-Linux hosts ignore chrome sync.
      }
    });
  }
  const content = (
    <>
      <View class={props.hoverGroup ? "group" : undefined} style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[8], paddingLeft: pad, paddingRight: pad }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 1, minWidth: 0, overflow: "hidden" }}>{props.leading}</View>
        <View style={{ flex: 1, minWidth: 4 }} />
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}>{props.trailing}</View>
      </View>
      {/* The center is centered on the window, not between the sides, so the command
          palette (centered on the window too) opens right over it. Rendered after the
          flex row so hit-testing reaches the center trigger above the middle spacer;
          `box-none` on wrappers keeps empty areas draggable.
          S10: persistent running-VP pill sits immediately to the left of the search pill. */}
      <View style={{ position: "absolute", left: 0, right: 0, top: 0, bottom: 0, flexDirection: "row", alignItems: "center", pointerEvents: "box-none" }}>
        <View style={{ flex: 1, flexDirection: "row", alignItems: "center", justifyContent: "flex-end", paddingRight: SPACE[8], pointerEvents: "box-none" }}>
          <If when={!secondary && props.center && hasRunningVp()}>
            {() => {
              const session = () => runningVpSession();
              return (
                <View
                  testID="titlebar-vp-pill"
                  desktop={{ windowDrag: false }}
                  tooltip={tip(session()?.contest_title || session()?.contest_id || "VP")}
                  onPress={() => {
                    const s = session();
                    if (!s) return;
                    activeVpSessionId.set(null);
                    focusPracticeContest(s.contest_id);
                  }}
                  class={`bg-muted hover:bg-accent border border-border ${FOCUS_RING}`}
                  style={{
                    height: CONTROL.sm,
                    paddingHorizontal: SPACE[8],
                    borderRadius: RADIUS.full,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[6],
                    flexShrink: 0,
                    ...colorTransition(),
                  }}
                >
                  <View class="bg-primary" style={{ width: 6, height: 6, borderRadius: RADIUS.full, flexShrink: 0 }} />
                  <Text
                    testID="titlebar-vp-pill-text"
                    style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }}
                    class="text-foreground"
                  >
                    {`VP ${formatClockHms(runningVpRemaining())}`}
                  </Text>
                </View>
              );
            }}
          </If>
        </View>
        {props.center ? (
          <View
            style={{ pointerEvents: "box-none" }}
            onLayout={(e) => {
              if (!secondary && e.bounds.size.width > 0 && e.bounds.size.height > 0) {
                titleBarCenterBounds.set({
                  x: e.bounds.origin.x,
                  y: e.bounds.origin.y,
                  width: e.bounds.size.width,
                  height: e.bounds.size.height,
                });
              }
            }}
          >
            {props.center}
          </View>
        ) : null}
        <View style={{ flex: 1, pointerEvents: "box-none" }} />
      </View>
    </>
  );

  // `nsh/base` TitleBar calculates right-edge insets using the main window's width,
  // which drops the Windows caption-button safe area to 0 on narrower secondary windows.
  // Full-width secondary windows reserve `titleBar().left/right` directly.
  if (secondary) {
    const area = () => readSecondaryTitleBarArea();
    return (
      <View
        desktop={{ windowDrag: true }}
        style={{
          flexDirection: "row",
          alignItems: "center",
          flexShrink: 0,
          height: TITLE_BAR,
          minHeight: area().height,
          paddingLeft: area().left,
          paddingRight: area().right,
          borderBottomWidth: props.borderless ? 0 : 1,
        }}
        class={props.borderless ? "bg-background" : "border-border bg-background"}
      >
        {content}
      </View>
    );
  }

  return (
    <BaseTitleBar
      style={{
        height: TITLE_BAR,
        borderBottomWidth: props.borderless ? 0 : 1,
      }}
      class={props.borderless ? "bg-background" : "border-border bg-background"}
    >
      {content}
    </BaseTitleBar>
  );
}

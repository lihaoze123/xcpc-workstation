// The nav rail (Phase 10 §1.2): the user's ordered top spaces, then 设置 pinned at the bottom,
// each an icon over its name with a dynamic `mod+N` shortcut. The top indicator glides smoothly
// between top-group items; entering or leaving 设置 cross-fades in place (120ms opacity) rather
// than sweeping across the full rail height. Right-clicking a hideable space offers only
// 「在侧栏隐藏」; order and visibility otherwise live in Settings → 侧栏. The rail folds away in
// the studio.

import { effect, signal, Text, View } from "nsh";
import { Menu as DesktopMenu } from "nsh/desktop";
import { t } from "./i18n";
import { Icon, type IconName } from "./Icon";
import { tip } from "./kit";
import { isPinnedSpace, isTopSpace, shortcutForSpace, spaceName, visibleSpaces, type NavOpts, type Space, type TopSpace } from "./logic";
import { colorTransition, indicatorTransition, opacityTransition } from "./tokens";

import { FONT_SIZE, LINE_HEIGHT, RADIUS, SPACE } from "./tokens";
export const RAIL_WIDTH = 68;
const ITEM_SIZE = 52;
const ITEM_GAP = 4;

/** Nav icon of each space (shared with Settings → 侧栏). */
export const SPACE_ICON: Record<Space, IconName> = {
  training: "activity",
  notes: "notebookPen",
  info: "compass",
  snippets: "codeXml",
  authoring: "pencilRuler",
  tools: "wrench",
  settings: "settings",
};

function Item(props: {
  space: Space;
  keys: string;
  current: Space;
  onChange: (s: Space) => void;
  onHide?: (s: TopSpace) => void;
  canHide?: (s: TopSpace) => boolean;
}) {
  const on = () => props.current === props.space;
  return (
    <View
      testID={`nav-${props.space}`}
      onPress={() => props.onChange(props.space)}
      onContextMenu={(e) => {
        const s = props.space;
        if (!props.onHide || isPinnedSpace(s) || !isTopSpace(s)) return;
        const hide = props.onHide;
        void DesktopMenu.popup(
          [{ label: t("nav.hide"), disabled: props.canHide ? !props.canHide(s) : false, onSelect: () => hide(s) }],
          e.pagePosition,
        );
      }}
      tooltip={tip(spaceName(props.space), props.keys, "right")}
      style={{
        width: ITEM_SIZE,
        height: ITEM_SIZE,
        borderRadius: RADIUS.md,
        alignItems: "center",
        justifyContent: "center",
        gap: SPACE[4],
        ...colorTransition(),
      }}
      class={
        on()
          ? "focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-ring"
          : "hover:bg-sidebar-accent/55 active:bg-sidebar-accent/80 focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-ring"
      }
    >
      <Icon name={SPACE_ICON[props.space]} size="lg" tone={on() ? "foreground" : "secondary-foreground"} />
      <Text
        style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro, numberOfLines: 1, textOverflow: "ellipsis" }}
        class={on() ? "text-foreground" : "text-secondary-foreground"}
      >
        {spaceName(props.space)}
      </Text>
    </View>
  );
}

export function NavRail(props: {
  space: Space;
  opts: NavOpts;
  onChange: (space: Space) => void;
  onHide?: (space: TopSpace) => void;
  canHide?: (space: TopSpace) => boolean;
}) {
  const topList = () => visibleSpaces(props.opts).filter(isTopSpace);
  const lastTopSpace = signal<TopSpace>(isTopSpace(props.space) ? props.space : (topList()[0] ?? "tools"));
  const slideTop = signal(false);
  let prevSpace: Space = props.space;

  effect(() => {
    const cur = props.space;
    if (isTopSpace(cur)) {
      // Glide smoothly between top-group items; returning from settings fades in at target.
      slideTop.set(isTopSpace(prevSpace));
      lastTopSpace.set(cur);
    } else {
      slideTop.set(false);
    }
    prevSpace = cur;
  });

  const inTopGroup = () => isTopSpace(props.space);
  const topIndicatorY = () => {
    const cur = lastTopSpace();
    const idx = topList().indexOf(cur);
    return (idx >= 0 ? idx : 0) * (ITEM_SIZE + ITEM_GAP);
  };

  const item = (space: Space) => (
    <Item
      space={space}
      keys={shortcutForSpace(space, props.opts) ?? ""}
      current={props.space}
      onChange={props.onChange}
      onHide={props.onHide}
      canHide={props.canHide}
    />
  );
  return (
    <View
      style={{ width: RAIL_WIDTH, flexShrink: 0, paddingTop: SPACE[8], paddingBottom: SPACE[8], alignItems: "center" }}
      class="bg-background"
    >
      <View style={{ flex: 1, width: ITEM_SIZE, gap: ITEM_GAP }}>
        <View
          testID="nav-indicator"
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            width: ITEM_SIZE,
            height: ITEM_SIZE,
            borderRadius: RADIUS.md,
            opacity: inTopGroup() ? 1 : 0,
            transform: `translateY(${topIndicatorY()}px)`,
            ...(slideTop() ? indicatorTransition() : opacityTransition()),
          }}
          class="bg-sidebar-accent"
        />
        <View
          testID="nav-indicator-settings"
          style={{
            position: "absolute",
            left: 0,
            bottom: 0,
            width: ITEM_SIZE,
            height: ITEM_SIZE,
            borderRadius: RADIUS.md,
            opacity: props.space === "settings" ? 1 : 0,
            ...opacityTransition(),
          }}
          class="bg-sidebar-accent"
        />
        <Each of={topList()} key={(sp) => sp}>
          {(sp) => item(sp())}
        </Each>
        <View style={{ flex: 1 }} />
        {item("settings")}
      </View>
    </View>
  );
}

// Settings → 侧栏 (Phase 10 §1.2): the one place that orders and shows/hides nav rail spaces.
// Each row is grip + icon + name + switch; rows drag with the shared zero-reflow reorder
// (compositor-only `translateY`, one atomic commit on drop). 工具 and 设置 are always shown, and
// the last visible hideable space cannot be switched off. `mod+N` follows the order shown.

import { computed, signal, Text, View } from "nsh";
import { Switch } from "nsh/base";
import { t } from "./i18n";
import { Icon } from "./Icon";
import { FOCUS_RING, Kbd, tip } from "./kit";
import { isPinnedSpace, moveItem, orderedTopSpaces, shortcutForSpace, spaceName, type TopSpace } from "./logic";
import { SPACE_ICON } from "./NavRail";
import { canHideSpace, navHidden, navOpts, navOrder, setNavOrder, setSpaceHidden } from "./store";
import { createReorder } from "./studio/reorder";
import { popoverShadow } from "./theme";
import { colorTransition, opacityTransition, RADIUS, ROW, SPACE, TYPE } from "./tokens";

const SWITCH_TRACK = "w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]";
const SWITCH_THUMB =
  "size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]";

export function NavLayoutPane() {
  const order = computed(() => orderedTopSpaces(navOrder()));
  const hovered = signal<TopSpace | undefined>(undefined);
  const reorder = createReorder((from, to) => setNavOrder(moveItem(order(), from, to)));

  return (
    <View
      testID="settings-nav-layout"
      onMouseMove={(e) => reorder.move(e)}
      onMouseUp={(e) => reorder.end(e)}
      onMouseLeave={(e) => {
        reorder.leave(e);
        hovered.set(undefined);
      }}
    >
      <View ref={(v) => reorder.container(v)}>
        <Each of={order()} key={(s) => s}>
          {(sp, index) => {
            const dragging = () => reorder.drag()?.from === index();
            const pinned = () => isPinnedSpace(sp());
            const shown = () => pinned() || !navHidden().includes(sp());
            const locked = () => pinned() || (shown() && !canHideSpace(sp()));
            const keys = () => shortcutForSpace(sp(), navOpts());
            return (
              <View
                testID={`settings-nav-row-${sp()}`}
                ref={reorder.bindRow(index)}
                onMouseEnter={() => hovered.set(sp())}
                onPressDown={(e) => reorder.pressDown(index(), e, order().length)}
                class={
                  dragging()
                    ? "bg-card border border-border"
                    : `hover:bg-muted ${FOCUS_RING}`
                }
                style={{
                  height: ROW.list,
                  paddingLeft: SPACE[8],
                  paddingRight: SPACE[8],
                  flexDirection: "row",
                  alignItems: "center",
                  gap: SPACE[12],
                  borderRadius: RADIUS.sm,
                  zIndex: reorder.isElevated(index()) ? 2 : 0,
                  transform: reorder.rowTransform(index()),
                  boxShadow: reorder.isElevated(index()) ? popoverShadow() : "none",
                  cursor: dragging() ? "grabbing" : "grab",
                  ...colorTransition(),
                }}
              >
                <View
                  style={{
                    width: 16,
                    alignItems: "center",
                    justifyContent: "center",
                    opacity: hovered() === sp() || dragging() ? 1 : 0.45,
                    ...opacityTransition(),
                  }}
                >
                  <Icon name="gripVertical" size="sm" tone="muted-foreground" />
                </View>
                <Icon name={SPACE_ICON[sp()]} size="md" tone={shown() ? "foreground" : "muted-foreground"} />
                <Text
                  style={{ ...TYPE.body, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                  class={shown() ? "text-foreground" : "text-muted-foreground"}
                >
                  {spaceName(sp())}
                </Text>
                <If when={keys()}>{(k) => <Kbd keys={k()} faint />}</If>
                <View style={{ width: 36, alignItems: "flex-end", justifyContent: "center", flexShrink: 0 }}>
                  <If
                    when={pinned()}
                    else={
                      <View
                        tooltip={locked() ? tip(t("settings.navLayout.lastOne")) : undefined}
                      >
                        <Switch
                          testID={`settings-nav-switch-${sp()}`}
                          checked={shown()}
                          disabled={locked()}
                          onChange={(e) => setSpaceHidden(sp() as TopSpace, !e.checked)}
                          trackClass={SWITCH_TRACK}
                          thumbClass={SWITCH_THUMB}
                        />
                      </View>
                    }
                  >
                    <Text
                      testID={`settings-nav-pinned-${sp()}`}
                      style={[TYPE.caption, { numberOfLines: 1 }]}
                      class="text-muted-foreground"
                    >
                      {t("settings.navLayout.pinnedShort")}
                    </Text>
                  </If>
                </View>
              </View>
            );
          }}
        </Each>
      </View>
    </View>
  );
}

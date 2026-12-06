// Row/column context menu for `<RichEditor>` tables (NSH 0.8.1 `onTableMenu`).
// Opens anchored to the pressed row or column grip handle after NSH selects that row/column.

import { cleanup, Overlay, signal, Text, View } from "nsh";
import {
  addColumnAfter,
  addColumnBefore,
  addRowAfter,
  addRowBefore,
  deleteColumn,
  deleteRow,
  deleteTable,
  toggleHeaderColumn,
  toggleHeaderRow,
  type RichCommand,
  type RichEditorSession,
  type RichEditorTableMenu,
} from "nsh/base";
import { Icon, type IconName } from "../Icon";
import { FOCUS_RING } from "../kit";
import { popoverShadow } from "../theme";
import {
  anchorOrigin,
  colorTransition,
  CONTROL,
  FONT_SIZE,
  inner,
  LINE_HEIGHT,
  overlayTransform,
  overlayTransition,
  RADIUS,
  SPACE,
  type AnchorPlacement,
} from "../tokens";
import { edText } from "./types";

type TableMenuAction =
  | {
      id: string;
      labelZh: string;
      labelEn: string;
      icon: IconName;
      destructive?: boolean;
      command: () => RichCommand;
    }
  | { separator: true; id: string };

const ROW_ACTIONS: readonly TableMenuAction[] = [
  { id: "row-before", labelZh: "在上方插入行", labelEn: "Insert row above", icon: "chevronUp", command: addRowBefore },
  { id: "row-after", labelZh: "在下方插入行", labelEn: "Insert row below", icon: "chevronDown", command: addRowAfter },
  { id: "header-row", labelZh: "切换表头行", labelEn: "Toggle header row", icon: "heading", command: toggleHeaderRow },
  { separator: true, id: "sep-row" },
  { id: "delete-row", labelZh: "删除此行", labelEn: "Delete row", icon: "trash", destructive: true, command: deleteRow },
  { id: "delete-table", labelZh: "删除表格", labelEn: "Delete table", icon: "trash", destructive: true, command: deleteTable },
];

const COL_ACTIONS: readonly TableMenuAction[] = [
  { id: "col-before", labelZh: "在左侧插入列", labelEn: "Insert column left", icon: "arrowLeft", command: addColumnBefore },
  { id: "col-after", labelZh: "在右侧插入列", labelEn: "Insert column right", icon: "arrowRight", command: addColumnAfter },
  { id: "header-col", labelZh: "切换表头列", labelEn: "Toggle header column", icon: "heading", command: toggleHeaderColumn },
  { separator: true, id: "sep-col" },
  { id: "delete-col", labelZh: "删除此列", labelEn: "Delete column", icon: "trash", destructive: true, command: deleteColumn },
  { id: "delete-table", labelZh: "删除表格", labelEn: "Delete table", icon: "trash", destructive: true, command: deleteTable },
];

const MENU_MIN_WIDTH = 176;

export function TableMenu(props: {
  menu: RichEditorTableMenu;
  session: RichEditorSession;
  onClose: () => void;
}) {
  const isRow = () => props.menu.row != null;
  const actions = () => (isRow() ? ROW_ACTIONS : COL_ACTIONS);
  const defaultPlacement = (): AnchorPlacement => (isRow() ? "right" : "bottom");
  const placement = signal<AnchorPlacement>(defaultPlacement());
  const shown = signal(false);

  const raf = requestAnimationFrame(() => shown.set(true));
  cleanup(() => cancelAnimationFrame(raf));

  function runAction(command: () => RichCommand) {
    props.onClose();
    props.session.run(command());
    props.session.focus();
  }

  return (
    <Overlay
      anchor={props.menu.bounds}
      placement={defaultPlacement()}
      align="start"
      offset={SPACE[4]}
      margin={SPACE[8]}
      onPosition={(e) => placement.set(e.placement)}
      onPressOutside={props.onClose}
      onCancel={props.onClose}
    >
      <View
        testID="rich-table-menu"
        class="bg-popover border border-border"
        style={{
          minWidth: MENU_MIN_WIDTH,
          padding: SPACE[4],
          borderRadius: RADIUS.lg,
          boxShadow: popoverShadow(),
          transformOrigin: anchorOrigin(placement(), "start"),
          opacity: shown() ? 1 : 0,
          transform: overlayTransform(shown()),
          ...overlayTransition(shown()),
        }}
      >
        <Each of={actions()} key={(a) => a.id}>
          {(entry) => {
            if ("separator" in entry()) {
              return (
                <View
                  class="bg-border"
                  style={{
                    height: 1,
                    marginVertical: SPACE[4],
                    marginHorizontal: SPACE[4],
                  }}
                />
              );
            }
            const item = () => entry() as Exclude<TableMenuAction, { separator: true }>;
            return (
              <View
                testID={`rich-table-menu-${item().id}`}
                onPress={() => runAction(item().command)}
                class={`hover:bg-accent active:bg-accent ${FOCUS_RING}`}
                style={{
                  height: CONTROL.lg,
                  paddingHorizontal: SPACE[8],
                  borderRadius: inner(RADIUS.lg, SPACE[4]),
                  flexDirection: "row",
                  alignItems: "center",
                  gap: SPACE[8],
                  ...colorTransition(),
                }}
              >
                <Icon
                  name={item().icon}
                  size="sm"
                  tone={item().destructive ? "destructive" : "muted-foreground"}
                />
                <Text
                  style={{
                    fontSize: FONT_SIZE.body,
                    lineHeight: LINE_HEIGHT.body,
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                  }}
                  class={item().destructive ? "text-destructive" : "text-foreground"}
                >
                  {edText(item().labelZh, item().labelEn)}
                </Text>
              </View>
            );
          }}
        </Each>
      </View>
    </Overlay>
  );
}

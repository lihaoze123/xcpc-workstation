// Library group sidebar on the shared `WithSidebar` (Phase 8F-Refine G-3 / G-4, Phase 9D G-4): no
// top toolbar, the list starts at the top, and 「+ 新建分组」 sits in the fixed bottom action row.
// The library's main column is passed as `children` so it slides with the sidebar.

import { Scroll, View, type JSX } from "nsh";
import { Menu as DesktopMenu } from "nsh/desktop";
import type { GroupSummaryJs } from "xcpc-workstation/native";
import { t } from "../i18n";
import { tip } from "../kit";
import { createListMotion, SidebarAction, SidebarRow, WithSidebar } from "../layout";
import type { SidebarGroupSelection } from "../logic";
import { SPACE } from "../tokens";

export function GroupSidebar(props: {
  open: boolean;
  selection: SidebarGroupSelection;
  onSelect: (sel: SidebarGroupSelection) => void;
  totalCount: number;
  ungroupedCount: number;
  groups: readonly GroupSummaryJs[];
  readOnly: boolean;
  onNewGroup: () => void;
  onNewProblemInGroup?: (name: string) => void;
  onRenameGroup: (name: string) => void;
  onDeleteGroup: (name: string) => void;
  children?: JSX.Element;
}) {
  const groupListMotion = createListMotion();
  groupListMotion.watchKeys(() => props.groups.map((g) => g.name));

  const openGroupMenu = (name: string, x: number, y: number) => {
    const ro = props.readOnly;
    void DesktopMenu.popup(
      [
        ...(props.onNewProblemInGroup
          ? [
              {
                label: t("library.sidebar.newProblemInGroup"),
                disabled: ro,
                onSelect: () => props.onNewProblemInGroup?.(name),
              },
              { type: "separator" as const },
            ]
          : []),
        {
          label: t("library.sidebar.renameGroup"),
          disabled: ro,
          onSelect: () => props.onRenameGroup(name),
        },
        {
          label: t("library.sidebar.deleteGroup"),
          disabled: ro,
          destructive: true,
          onSelect: () => props.onDeleteGroup(name),
        },
      ],
      { x, y },
    );
  };

  return (
    <WithSidebar
      open={props.open}
      testID="library-group-sidebar"
      footer={
        <SidebarAction
          testID="group-sidebar-new"
          icon="plus"
          label={t("library.sidebar.newGroup")}
          disabled={props.readOnly}
          tooltip={props.readOnly ? tip(t("library.readOnlyCannotCreate")) : undefined}
          onPress={props.onNewGroup}
        />
      }
      sidebar={
      <View style={{ flex: 1, minHeight: 0, padding: SPACE[8], gap: SPACE[2] }}>
        <SidebarRow
          testID="group-item-all"
          icon="libraryBig"
          label={t("library.sidebar.all")}
          count={props.totalCount}
          active={props.selection.kind === "all"}
          onPress={() => props.onSelect({ kind: "all" })}
        />
        <SidebarRow
          testID="group-item-ungrouped"
          icon="folder"
          label={t("library.sidebar.ungrouped")}
          count={props.ungroupedCount}
          active={props.selection.kind === "ungrouped"}
          onPress={() => props.onSelect({ kind: "ungrouped" })}
        />
        <View style={{ height: SPACE[12] }} />
        <Scroll style={{ flex: 1 }}>
          <View ref={(r) => groupListMotion.containerRef(r)} style={{ gap: SPACE[2] }}>
            <Each of={props.groups} key={(g) => g.name}>
              {(g) => (
                <View style={groupListMotion.rowStyle(g().name)}>
                  <SidebarRow
                    label={g().name}
                    count={g().count}
                    active={props.selection.kind === "named" && props.selection.name === g().name}
                    onPress={() => props.onSelect({ kind: "named", name: g().name })}
                    onContextMenu={(e) => openGroupMenu(g().name, e.pagePosition.x, e.pagePosition.y)}
                  />
                </View>
              )}
            </Each>
          </View>
        </Scroll>
      </View>
      }
    >
      {props.children}
    </WithSidebar>
  );
}

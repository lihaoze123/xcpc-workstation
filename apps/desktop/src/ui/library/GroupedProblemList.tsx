// Grouped folding list view for LibraryView (Phase 6D §8.1):
// Virtualized headerless list rendering collapsible GroupHeader (32pt) & LibraryListRow (40pt) sections.

import { computed, List, signal, Text, View, type JSX } from "nsh";
import { Icon } from "../Icon";
import { DifficultyDot, FOCUS_RING, TruncText } from "../kit";
import { headerCheckboxState, sectionDifficulty, type ProblemGroupSection } from "../logic";
import { chevronTransition, colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, SPACE } from "../tokens";
import { LibraryListRow, TriCheckbox, type LibraryRow } from "./cells";

type FlatGroupedItem =
  | { kind: "header"; id: string; section: ProblemGroupSection<LibraryRow> }
  | { kind: "row"; id: string; row: LibraryRow };

function GroupHeaderRow(props: {
  section: ProblemGroupSection<LibraryRow>;
  collapsed: boolean;
  selectedIds: ReadonlySet<string>;
  onToggleCollapse: () => void;
  onToggleGroupSelect: (ids: readonly string[]) => void;
}) {
  const hovered = signal(false);
  const rowIds = () => props.section.rows.map((r) => r.id);
  const groupTri = () => headerCheckboxState(props.selectedIds, rowIds());

  return (
    <View
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
      style={{
        height: CONTROL.lg,
        paddingLeft: SPACE[12],
        flexDirection: "row",
        alignItems: "center",
        borderBottomWidth: 1,
      }}
      class="bg-muted/70 border-border"
    >
      <If when={hovered() || groupTri() !== "none" || props.selectedIds.size > 0}>
        <View
          class={FOCUS_RING}
          style={{ width: 20, height: CONTROL.lg, alignItems: "center", justifyContent: "center", flexShrink: 0 }}
          onPress={() => props.onToggleGroupSelect(rowIds())}
        >
          <TriCheckbox state={groupTri()} visible={true} />
        </View>
      </If>
      <View
        onPress={props.onToggleCollapse}
        class={`hover:bg-muted/70 ${FOCUS_RING}`}
        style={{
          flex: 1,
          height: CONTROL.lg,
          paddingLeft: SPACE[4],
          paddingRight: SPACE[12],
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[6],
          minWidth: 0,
          ...colorTransition(),
        }}
      >
        <Icon
          name="chevronRight"
          size="sm"
          tone="muted-foreground"
          style={{
            transform: props.collapsed ? "rotate(0deg)" : "rotate(90deg)",
            ...chevronTransition(),
          }}
        />
        <If when={sectionDifficulty(props.section.key)}>
          <DifficultyDot level={sectionDifficulty(props.section.key)!} />
        </If>
        <TruncText
          style={{
            fontSize: FONT_SIZE.caption,
            fontWeight: FONT_WEIGHT.semibold,
            flexShrink: 1,
            minWidth: 0,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class="text-foreground"
        >
          {props.section.label}
        </TruncText>
        <Text
          style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], flexShrink: 0 }}
          class="text-muted-foreground"
        >
          {String(props.section.rows.length)}
        </Text>
      </View>
    </View>
  );
}

export function GroupedProblemList(props: {
  sections: readonly ProblemGroupSection<LibraryRow>[];
  showDifficultyCol: boolean;
  showStatusCol: boolean;
  selectedIds: ReadonlySet<string>;
  focusedId: string | undefined;
  onRowClick: (id: string, opts: { shift: boolean; mod: boolean; checkbox: boolean }) => void;
  onRowDoubleClick: (id: string) => void;
  onToggleGroupSelect: (ids: readonly string[]) => void;
  onRowContextMenu: (row: LibraryRow, x: number, y: number) => void;
  empty: JSX.Element;
}) {
  const collapsed = signal<ReadonlySet<string>>(new Set());

  const toggleCollapse = (key: string) => {
    const next = new Set(collapsed());
    if (next.has(key)) next.delete(key);
    else next.add(key);
    collapsed.set(next);
  };

  const flatItems = computed<FlatGroupedItem[]>(() => {
    const hide = collapsed();
    const out: FlatGroupedItem[] = [];
    for (const section of props.sections) {
      out.push({ kind: "header", id: `h:${section.key}`, section });
      if (!hide.has(section.key)) {
        for (const row of section.rows) {
          out.push({ kind: "row", id: `r:${row.id}`, row });
        }
      }
    }
    return out;
  });

  return (
    <View style={{ flex: 1, minWidth: 0 }} class="bg-card">
      <If when={props.sections.length > 0} else={<View style={{ flex: 1 }}>{props.empty}</View>}>
        <List
          each={flatItems()}
          keyExtractor={(it) => it.id}
          style={{ flex: 1, minHeight: 0 }}
          contentStyle={{
            paddingBottom: 72, // token-exempt: clearance above batch floating bar
            gap: SPACE[2],
          }}
        >
          {(item) => (
            <If
              when={item().kind === "header"}
              else={
                <LibraryListRow
                  row={(item() as Extract<FlatGroupedItem, { kind: "row" }>).row}
                  showDifficultyCol={props.showDifficultyCol}
                  showStatusCol={props.showStatusCol}
                  selected={props.selectedIds.has((item() as Extract<FlatGroupedItem, { kind: "row" }>).row.id)}
                  anySelected={props.selectedIds.size > 0}
                  focused={
                    props.focusedId === (item() as Extract<FlatGroupedItem, { kind: "row" }>).row.id &&
                    props.selectedIds.size === 0
                  }
                  onRowClick={props.onRowClick}
                  onRowDoubleClick={props.onRowDoubleClick}
                  onRowContextMenu={props.onRowContextMenu}
                />
              }
            >
              <GroupHeaderRow
                section={(item() as Extract<FlatGroupedItem, { kind: "header" }>).section}
                collapsed={collapsed().has((item() as Extract<FlatGroupedItem, { kind: "header" }>).section.key)}
                selectedIds={props.selectedIds}
                onToggleCollapse={() =>
                  toggleCollapse((item() as Extract<FlatGroupedItem, { kind: "header" }>).section.key)
                }
                onToggleGroupSelect={props.onToggleGroupSelect}
              />
            </If>
          )}
        </List>
      </If>
    </View>
  );
}

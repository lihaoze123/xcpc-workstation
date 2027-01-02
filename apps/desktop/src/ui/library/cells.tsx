// Shared library list row, tri-state checkbox, and pure list helpers (Phase 6D §6, §8.1).
// Reused verbatim by both flat list and grouped <GroupedProblemList>.

import { signal, View } from "nsh";
import type { ProblemSummaryJs } from "xcpc-workstation/native";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { DifficultyText, FOCUS_RING, SOLID_FOCUS_RING, tip, TruncText } from "../kit";
import type { CheckboxTriState } from "../logic";
import { colorTransition } from "../tokens";
import { StatusMark } from "../studio/StatusSlot";
import { markForPackageStatus } from "../studio/statusLogic";
import { MONO } from "../theme";
import { RADIUS, ROW, SPACE, TYPE } from "../tokens";

export type LibraryRow = ProblemSummaryJs & {
  difficultyText: string;
  tagsText: string;
  source: string;
  status: string;
  updatedAt?: string | number | null;
};

export type LibrarySortKey = "title" | "difficulty" | "recent";
export const DEFAULT_LIBRARY_SORT: LibrarySortKey = "title";

/** Formats up to `maxVisible` tags as compact secondary text with `+N` overflow (§8.1, D-10: no `·` separator). */
export function formatRowTags(tags: readonly string[], maxVisible = 2): string {
  if (tags.length === 0) return "";
  const shown = tags.slice(0, maxVisible);
  const overflow = tags.length - shown.length;
  return overflow > 0 ? `${shown.join("  ")} +${overflow}` : shown.join("  ");
}

/** Sorts library rows by title (default), difficulty (unrated last), or recent modification/visit. */
export function sortLibraryRows<
  T extends Pick<ProblemSummaryJs, "id" | "title" | "difficulty"> & { updatedAt?: string | number | null },
>(
  rows: readonly T[],
  sortKey: LibrarySortKey,
  loc: string,
  recentRank?: ReadonlyMap<string, number>,
): T[] {
  const list = [...rows];
  if (sortKey === "difficulty") {
    list.sort((a, b) => {
      if (a.difficulty == null && b.difficulty == null) return a.title.localeCompare(b.title, loc) || a.id.localeCompare(b.id);
      if (a.difficulty == null) return 1;
      if (b.difficulty == null) return -1;
      return a.difficulty - b.difficulty || a.title.localeCompare(b.title, loc) || a.id.localeCompare(b.id);
    });
    return list;
  }
  if (sortKey === "recent") {
    list.sort((a, b) => {
      const aTime = a.updatedAt != null ? (typeof a.updatedAt === "number" ? a.updatedAt : Date.parse(a.updatedAt)) : NaN;
      const bTime = b.updatedAt != null ? (typeof b.updatedAt === "number" ? b.updatedAt : Date.parse(b.updatedAt)) : NaN;
      if (!Number.isNaN(aTime) || !Number.isNaN(bTime)) {
        if (Number.isNaN(aTime)) return 1;
        if (Number.isNaN(bTime)) return -1;
        if (bTime !== aTime) return bTime - aTime;
      }
      if (recentRank && recentRank.size > 0) {
        const ra = recentRank.get(a.id);
        const rb = recentRank.get(b.id);
        if (ra !== undefined || rb !== undefined) {
          if (ra === undefined) return 1;
          if (rb === undefined) return -1;
          if (ra !== rb) return ra - rb;
        }
      }
      return b.id.localeCompare(a.id);
    });
    return list;
  }
  list.sort((a, b) => a.title.localeCompare(b.title, loc) || a.id.localeCompare(b.id));
  return list;
}

/** Compact 16x16 tri-state checkbox matching the design system's 4px radius & primary fill. */
export function TriCheckbox(props: {
  state: CheckboxTriState;
  visible?: boolean | (() => boolean);
  onPress?: () => void;
  testID?: string;
}) {
  const checked = () => props.state !== "none";
  const shown = () => (typeof props.visible === "function" ? props.visible() : (props.visible ?? true));
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      class={
        checked()
          ? `bg-primary border border-primary hover:opacity-90${props.onPress ? ` ${SOLID_FOCUS_RING}` : ""}`
          : `bg-card border border-border hover:border-foreground/40${props.onPress ? ` ${FOCUS_RING}` : ""}`
      }
      style={{
        width: 16,
        height: 16,
        borderRadius: RADIUS.xs,
        alignItems: "center",
        justifyContent: "center",
        flexShrink: 0,
        opacity: shown() ? 1 : 0,
        ...colorTransition(),
      }}
    >
      {props.state === "all" && <Icon name="check" size="sm" tone="primary-foreground" />}
      {props.state === "partial" && <Icon name="minus" size="sm" tone="primary-foreground" />}
    </View>
  );
}

/** Fixed 16pt status slot (G-6): only conclusions — failed (red, hover says why) or passed (faint ✓). */
function LibraryStatusIcon(props: { row: LibraryRow }) {
  const st = props.row.packageStatus;
  return (
    <View style={{ width: 16, height: 16, alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
      <StatusMark kind={markForPackageStatus(st)} tooltip={st === "failed" ? tip(t("library.status.failed")) : undefined} />
    </View>
  );
}

/** 40pt single-line problem list row (§8.1, D-10, B7): inset rounded capsule, hover-only checkbox, mono ID, title, tags, rating, status. */
export function LibraryListRow(props: {
  row: LibraryRow;
  showDifficultyCol: boolean;
  showStatusCol: boolean;
  selected: boolean;
  anySelected: boolean;
  focused: boolean;
  onRowClick: (id: string, opts: { shift: boolean; mod: boolean; checkbox: boolean }) => void;
  onRowDoubleClick: (id: string) => void;
  onRowContextMenu: (row: LibraryRow, x: number, y: number) => void;
}) {
  const hovered = signal(false);
  const tagText = () => formatRowTags(props.row.tags, 2);
  const showCheckbox = () => hovered() || props.selected || props.anySelected;

  return (
    <View
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
      onPress={(e) => {
        const mod = e.modifiers.control || e.modifiers.platform;
        const shift = e.modifiers.shift;
        const isCheckboxSlot = showCheckbox() && e.position.x <= 36;
        if (e.clickCount >= 2 && !isCheckboxSlot && !mod && !shift) {
          props.onRowDoubleClick(props.row.id);
          return;
        }
        props.onRowClick(props.row.id, { shift, mod, checkbox: isCheckboxSlot });
      }}
      onContextMenu={(e) => props.onRowContextMenu(props.row, e.pagePosition.x, e.pagePosition.y)}
      class={props.selected || props.focused ? `bg-accent ${FOCUS_RING}` : `bg-card hover:bg-muted ${FOCUS_RING}`}
      style={{
        height: ROW.list,
        marginLeft: SPACE[8],
        marginRight: SPACE[8],
        paddingLeft: SPACE[12],
        paddingRight: SPACE[12],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        flexShrink: 0,
        ...colorTransition(),
      }}
    >
      {/* Hover / multi-select checkbox (B7): rendered only when hovered or in multi-select mode; never reserves blank gutter width. */}
      <If when={showCheckbox()}>
        <View style={{ width: 16, height: 16, alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
          <TriCheckbox
            state={props.selected ? "all" : "none"}
            visible={true}
          />
        </View>
      </If>

      {/* Problem ID (mono, secondary text, matching Practice list rows) */}
      <TruncText
        style={{
          ...TYPE.caption,
          fontFamily: MONO,
          flexShrink: 0,
          maxWidth: 120,
          numberOfLines: 1,
          textOverflow: "ellipsis",
        }}
        class="text-secondary-foreground"
      >
        {props.row.id}
      </TruncText>

      {/* Title (TYPE.body, flex width, single-line ellipsis) */}
      <TruncText
        style={{
          ...TYPE.body,
          flexGrow: 1,
          flexShrink: 1,
          minWidth: 96,
          numberOfLines: 1,
          textOverflow: "ellipsis",
        }}
        class="text-foreground"
      >
        {props.row.title}
      </TruncText>

      {/* Tags (TYPE.caption, secondary color, max 2 + `+N`, shrinks/truncates first when tight) */}
      <If when={tagText().length > 0}>
        <TruncText
          style={{
            ...TYPE.caption,
            flexShrink: 3,
            minWidth: 0,
            maxWidth: 132,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class="text-secondary-foreground"
        >
          {tagText()}
        </TruncText>
      </If>

      {/* Difficulty badge slot (D-5 neutral, hidden workspace-wide if all problems unrated) */}
      <If when={props.showDifficultyCol}>
        <View style={{ minWidth: 44, maxWidth: 96, alignItems: "flex-end", justifyContent: "center", flexShrink: 0 }}>
          <DifficultyText level={props.row.difficulty} />
        </View>
      </If>

      {/* Status icon slot (fixed 16pt, hidden workspace-wide if no actionable failed/stale status) */}
      <If when={props.showStatusCol}>
        <LibraryStatusIcon row={props.row} />
      </If>
    </View>
  );
}

// The one scoreboard of the board space (`docs/specs/info/board-vp.md` §2): final standings,
// a live VP and its review all render this table.
// - One rank column `#`: the official rank; star teams show `*` (「仅正式队」, on by default,
//   hides them).
// - Medal tiers show as the 3px bar at the row start and a thin cutoff line under the last
//   medalist of each tier; rank numbers stay uncolored.
// - Problem headers: label and solved count only (no balloon colors); a review can mark its
//   upsolve order with a small numbered badge.
// - The pinned VP row is the scoring surface: each cell opens a popover (never pushes layout).
// - Cells say their state by text color alone (accepted green, rejected red, pending after the
//   freeze muted); only a first blood keeps a solid fill.
// - Rank and team stay pinned on the left while the problem columns scroll sideways: the left
//   block follows the horizontal offset on the compositor (`translateX`), and its card backing
//   fades in only once scrolled, so at rest it never covers the row's hover or zebra tint.
// - `tabular-nums` for every figure; one-line fixed-height text always ellipsizes.

import { colorScheme, computed, createAnimatedValue, List, Scroll, signal, Text, View, type AnimatedNode, type JSX } from "nsh";
import { Input, Popover, Switch } from "nsh/base";
import { t } from "../i18n";
import { DelayedSpinner, FOCUS_RING, SearchInput, tip, TruncText } from "../kit";
import { oklchToHex, withAlpha } from "../oklch";
import { popoverShadow } from "../theme";
import {
  anchorOrigin,
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  GUTTER,
  LINE_HEIGHT,
  overlayTransform,
  overlayTransition,
  popupEndingStyle,
  popupStartingStyle,
  RADIUS,
  SPACE,
  TYPE,
  type AnchorPlacement,
} from "../tokens";
import type {
  BoardMedalJs,
  BoardMedalLineJs,
  BoardProblemCellJs,
  BoardRowJs,
  BoardStandingsJs,
} from "xcpc-workstation/native";
import { filterStandingsRows, formatBoardCellCompact } from "./infoLogic";

const COL_RANK_W = 48;
const COL_TEAM_W = 232;
const COL_SOLVED_W = 46;
const COL_PENALTY_W = 54;
const COL_PROB_W = 54;
const SEARCH_W = 220;
const ROW_MIN_H = 44;
/** The medal / VP accent bar at the start of each row. */
const ACCENT_W = 3;
const HEADER_H = 44;
const FILTER_BAR_H = CONTROL.lg + SPACE[8];
const MEDAL_TIERS = ["gold", "silver", "bronze"] as const;

export function medalLabel(medal: BoardMedalJs | null | undefined): string {
  switch (medal) {
    case "gold":
      return t("info.board.medal.gold");
    case "silver":
      return t("info.board.medal.silver");
    case "bronze":
      return t("info.board.medal.bronze");
    case "honorable":
      return t("info.board.medal.honorable");
    default:
      return "";
  }
}

/** Gold, silver or bronze: the medals worth naming in a summary (not 「优胜」). */
export function isPodiumMedal(medal: BoardMedalJs | null | undefined): boolean {
  return medal === "gold" || medal === "silver" || medal === "bronze";
}

export function medalAccentStyle(
  medal: BoardMedalJs | null | undefined,
  dark = colorScheme() === "dark",
): { bg: string; fg: string; bar: string } | null {
  switch (medal) {
    case "gold": {
      const bar = oklchToHex({ l: dark ? 0.78 : 0.68, c: 0.13, h: 82 });
      const fg = oklchToHex({ l: dark ? 0.84 : 0.46, c: 0.12, h: 78 });
      return { bg: withAlpha(bar, dark ? 0.18 : 0.15), fg, bar };
    }
    case "silver": {
      const bar = oklchToHex({ l: dark ? 0.74 : 0.62, c: 0.025, h: 250 });
      const fg = oklchToHex({ l: dark ? 0.82 : 0.44, c: 0.025, h: 250 });
      return { bg: withAlpha(bar, dark ? 0.2 : 0.16), fg, bar };
    }
    case "bronze": {
      const bar = oklchToHex({ l: dark ? 0.68 : 0.58, c: 0.10, h: 48 });
      const fg = oklchToHex({ l: dark ? 0.78 : 0.44, c: 0.10, h: 46 });
      return { bg: withAlpha(bar, dark ? 0.18 : 0.15), fg, bar };
    }
    default:
      return null;
  }
}

interface CellPalette {
  bg?: string;
  fg?: string;
  bold?: boolean;
  /** Muted text (pending after the freeze). */
  muted?: boolean;
}

/** Text color per cell state (light and dark); only a first blood has a fill. */
export function standingsCellPalette(cell: BoardProblemCellJs, dark: boolean): CellPalette {
  switch (cell.status) {
    case "first_blood": {
      const bg = oklchToHex({ l: dark ? 0.46 : 0.48, c: 0.12, h: 158 });
      const fg = oklchToHex({ l: 0.98, c: 0.008, h: 158 });
      return { bg, fg, bold: true };
    }
    case "accepted":
      return { fg: oklchToHex({ l: dark ? 0.78 : 0.48, c: 0.13, h: 152 }), bold: true };
    case "attempted":
      return { fg: oklchToHex({ l: dark ? 0.72 : 0.54, c: 0.16, h: 25 }) };
    case "frozen":
      return { muted: true };
    default:
      return {};
  }
}

/** The `#` column: `*` for a star team, else the official rank (the overall one when absent). */
export function displayRank(row: BoardRowJs): string {
  if (row.isUnofficial && !row.isVirtual) return "*";
  const r = row.officialRank ?? row.rank;
  return r != null ? String(r) : "—";
}

/** Index of the last official medalist of each tier in `rows` (where its cutoff line goes). */
export function medalCutoffIndices(rows: readonly BoardRowJs[]): Map<number, BoardMedalJs> {
  const out = new Map<number, BoardMedalJs>();
  for (const tier of MEDAL_TIERS) {
    let last = -1;
    rows.forEach((r, i) => {
      if (r.medal === tier && !r.isUnofficial && !r.isVirtual) last = i;
    });
    if (last >= 0) out.set(last, tier);
  }
  return out;
}

/** The pinned VP row: the team's own status and its scoring popovers. */
export interface PinnedRowConfig {
  row: BoardRowJs;
  /** Muted second line under the team name (the medal gap). */
  subtitle?: string;
  onRename?: (name: string) => void;
  /** The problem whose popover is open. */
  openIndex: number | null;
  onOpenIndexChange: (index: number | null) => void;
  /** The scoring popover of a cell; absent in the review (cells are read-only). */
  renderPopover?: (index: number) => JSX.Element;
}

function ProblemCell(props: { cell: BoardProblemCellJs | undefined; dark: boolean; placeholder?: boolean; hoverable?: boolean }) {
  const palette = () => (props.cell ? standingsCellPalette(props.cell, props.dark) : {});
  const text = () => (props.cell ? formatBoardCellCompact(props.cell) : "");
  const empty = () => !text();
  return (
    <View
      class={
        props.placeholder && empty()
          ? `border border-border ${props.hoverable ? "hover:bg-muted" : ""}`
          : props.hoverable
            ? "hover:opacity-85"
            : undefined
      }
      style={{
        width: COL_PROB_W,
        height: CONTROL.md,
        borderRadius: RADIUS.xs,
        backgroundColor: palette().bg,
        borderStyle: props.placeholder && empty() ? "dashed" : undefined,
        alignItems: "center",
        justifyContent: "center",
        padding: SPACE[2],
        flexShrink: 0,
        ...colorTransition(),
      }}
    >
      {text() ? (
        <Text
          style={{
            fontSize: FONT_SIZE.micro,
            lineHeight: LINE_HEIGHT.micro,
            fontWeight: palette().bold ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
            fontVariant: ["tabular-nums"],
            color: palette().fg,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class={palette().fg ? undefined : palette().muted ? "text-muted-foreground" : "text-foreground"}
        >
          {text()}
        </Text>
      ) : null}
    </View>
  );
}

function CellPopover(props: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  trigger: JSX.Element;
  children: JSX.Element;
}) {
  const placement = signal<AnchorPlacement>("bottom");
  return (
    <Popover
      open={props.open}
      onOpenChange={(e) => props.onOpenChange(e.open)}
      placement="bottom"
      align="center"
      offset={4}
      onPosition={(e) => placement.set(e.placement)}
      onClose={() => placement.set("bottom")}
      trigger={props.trigger}
      popupClass="bg-popover border border-border"
      popupStyle={{
        width: 232,
        padding: SPACE[8],
        borderRadius: RADIUS.lg,
        boxShadow: popoverShadow(),
        transformOrigin: anchorOrigin(placement(), "start"),
        opacity: 1,
        transform: overlayTransform(true),
        ...overlayTransition(true),
      }}
      popupStartingStyle={popupStartingStyle()}
      popupEndingStyle={popupEndingStyle()}
    >
      {props.children}
    </Popover>
  );
}

function TeamCell(props: { row: BoardRowJs; pinned?: PinnedRowConfig | null }) {
  const editing = signal(false);
  const draft = signal("");
  const commit = () => {
    if (!editing()) return;
    editing.set(false);
    const next = draft().trim();
    if (next && next !== props.row.teamName) props.pinned?.onRename?.(next);
  };
  const subtitle = () => props.pinned?.subtitle ?? props.row.organization ?? "";
  return (
    <View style={{ width: COL_TEAM_W, minWidth: COL_TEAM_W, flexShrink: 0, gap: SPACE[2], paddingRight: SPACE[8], justifyContent: "center" }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], minWidth: 0, height: LINE_HEIGHT.caption }}>
        <If
          when={editing()}
          else={
            <TruncText
              testID={props.pinned ? "vp-pinned-team-name" : undefined}
              onPress={
                props.pinned?.onRename
                  ? () => {
                      draft.set(props.row.teamName);
                      editing.set(true);
                    }
                  : undefined
              }
              style={{
                fontSize: FONT_SIZE.caption,
                lineHeight: LINE_HEIGHT.caption,
                fontWeight: FONT_WEIGHT.semibold,
                flexShrink: 1,
                numberOfLines: 1,
                textOverflow: "ellipsis",
              }}
              class="text-foreground"
            >
              {props.row.teamName}
            </TruncText>
          }
        >
          <Input
            testID="vp-pinned-team-input"
            autoFocus
            value={draft()}
            onChange={(e) => draft.set(e.value)}
            onSubmit={commit}
            onBlur={commit}
            class={`bg-card border border-primary text-foreground ${FOCUS_RING}`}
            style={{ flex: 1, height: LINE_HEIGHT.caption + SPACE[4], fontSize: FONT_SIZE.caption, borderRadius: RADIUS.xs, paddingHorizontal: SPACE[4] }}
          />
        </If>
      </View>
      {subtitle() ? (
        <TruncText
          style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro, numberOfLines: 1, textOverflow: "ellipsis" }}
          class="text-muted-foreground"
        >
          {subtitle()}
        </TruncText>
      ) : null}
    </View>
  );
}

/** How the left block follows the table's sideways scroll (offset, and the backing's opacity). */
interface StickLeft {
  x: AnimatedNode;
  backing: AnimatedNode;
}

/**
 * Accent bar, rank and team: pinned at the left edge while the problem columns scroll sideways.
 * `tint` repeats the row's own background on the backing so a scrolled row keeps its look.
 */
function LeftBlock(props: { stick?: StickLeft; tint?: string; padded?: boolean; children: JSX.Element }) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        alignSelf: "stretch",
        gap: SPACE[4],
        flexShrink: 0,
        paddingVertical: props.padded ? SPACE[4] : 0,
        zIndex: 1,
        transform: props.stick ? [{ translateX: props.stick.x }] : undefined,
      }}
    >
      {props.stick ? (
        <View class="bg-card border-r border-border" style={{ position: "absolute", top: 0, bottom: 0, left: 0, right: 0, opacity: props.stick.backing }}>
          {props.tint ? <View class={props.tint} style={{ flex: 1 }} /> : null}
        </View>
      ) : null}
      {props.children}
    </View>
  );
}

function StandingsRowView(props: {
  row: BoardRowJs;
  rowIndex: number;
  dark: boolean;
  stick?: StickLeft;
  pinned?: PinnedRowConfig | null;
  selected?: boolean;
  onSelectTeam?: (row: BoardRowJs) => void;
}) {
  const row = () => props.row;
  const medalBar = () => (!row().isUnofficial && !row().isVirtual ? medalAccentStyle(row().medal, props.dark)?.bar : undefined);
  const clickable = () => Boolean(props.onSelectTeam && !row().isVirtual);
  const zebra = () => !props.pinned && !props.selected && !row().isVirtual && props.rowIndex % 2 === 1;
  const tint = () => (props.pinned || row().isVirtual ? "bg-accent" : props.selected ? "bg-accent" : zebra() ? "bg-muted/25" : undefined);

  return (
    <View
      testID={props.pinned ? "vp-pinned-row" : `board-row-${row().teamId}`}
      class={tint() ? `${tint()} border-b border-border` : "border-b border-border hover:bg-muted/45"}
      style={{
        flexDirection: "row",
        alignItems: "center",
        minHeight: ROW_MIN_H,
        paddingRight: SPACE[8],
        gap: SPACE[4],
      }}
      onPress={clickable() ? () => props.onSelectTeam?.(row()) : undefined}
    >
      <LeftBlock stick={props.stick} tint={tint()} padded>
        <View
          class={row().isVirtual || props.pinned ? "bg-primary" : undefined}
          style={{
            width: ACCENT_W,
            alignSelf: "stretch",
            borderTopRightRadius: RADIUS.xs,
            borderBottomRightRadius: RADIUS.xs,
            backgroundColor: row().isVirtual || props.pinned ? undefined : medalBar(),
            flexShrink: 0,
          }}
        />

        <View style={{ width: COL_RANK_W, alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
          <Text
            style={{
              fontSize: FONT_SIZE.caption,
              fontWeight: row().isVirtual || props.pinned ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
              fontVariant: ["tabular-nums"],
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
            class={row().isUnofficial && !row().isVirtual ? "text-muted-foreground" : "text-foreground"}
          >
            {displayRank(row())}
          </Text>
        </View>

        <TeamCell row={row()} pinned={props.pinned} />
      </LeftBlock>

      <View style={{ width: COL_SOLVED_W, alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
        <Text
          style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }}
          class="text-foreground"
        >
          {String(row().solved)}
        </Text>
      </View>

      <View style={{ width: COL_PENALTY_W, alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
        <Text
          style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }}
          class="text-muted-foreground"
        >
          {String(row().penaltyMinutes)}
        </Text>
      </View>

      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
        <Each of={row().cells} key={(_, idx) => String(idx)}>
          {(cell, idx) =>
            props.pinned?.renderPopover ? (
              <CellPopover
                open={props.pinned.openIndex === idx()}
                onOpenChange={(open) => props.pinned!.onOpenIndexChange(open ? idx() : null)}
                trigger={
                  <View testID={`vp-cell-${idx()}`}>
                    <ProblemCell cell={cell()} dark={props.dark} placeholder hoverable />
                  </View>
                }
              >
                {props.pinned.renderPopover!(idx())}
              </CellPopover>
            ) : (
              <ProblemCell cell={cell()} dark={props.dark} />
            )
          }
        </Each>
      </View>
    </View>
  );
}

function MedalCutoffLine(props: { tier: BoardMedalJs; line: BoardMedalLineJs | null | undefined; dark: boolean }) {
  const style = () => medalAccentStyle(props.tier, props.dark);
  return (
    <View
      testID={`board-medal-line-${props.tier}`}
      style={{ flexDirection: "row", alignItems: "center", paddingVertical: SPACE[2], gap: SPACE[8], paddingLeft: ACCENT_W + SPACE[4] + COL_RANK_W + SPACE[4] }}
    >
      <Text
        style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro, fontWeight: FONT_WEIGHT.semibold, color: style()?.fg, numberOfLines: 1 }}
      >
        {t("info.board.medalLine", { medal: medalLabel(props.tier) })}
      </Text>
      {props.line ? (
        <Text
          style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro, fontVariant: ["tabular-nums"], color: style()?.fg, numberOfLines: 1 }}
        >
          {t("info.board.medalLineDetail", { solved: props.line.solved, penalty: props.line.penaltyMinutes })}
        </Text>
      ) : null}
      <View style={{ flex: 1, height: 1, backgroundColor: style()?.bar, opacity: 0.6 }} />
    </View>
  );
}

export function StandingsTable(props: {
  standings: BoardStandingsJs;
  officialOnly: boolean;
  onOfficialOnlyChange: (next: boolean) => void;
  teamQuery: string;
  onTeamQueryChange: (next: string) => void;
  loading?: boolean;
  selectedTeamId?: string | null;
  onSelectTeam?: (row: BoardRowJs) => void;
  pinned?: PinnedRowConfig | null;
  /** Optional map of problem label -> bound external OJ URL (Phase 10.5 §1.2). */
  problemUrls?: Readonly<Record<string, string>>;
  onOpenProblemUrl?: (url: string, label: string) => void;
  /** Controls at the right end of the filter bar. */
  trailing?: JSX.Element;
}) {
  const dark = () => colorScheme() === "dark";
  const scrollX = createAnimatedValue(0);
  const stick: StickLeft = { x: scrollX, backing: scrollX.interpolate({ inputRange: [0, 1], outputRange: [0, 1] }) };
  const listItems = computed(() => {
    const filtered = filterStandingsRows(props.standings.rows, props.officialOnly, props.teamQuery).filter(
      (r) => !(props.pinned && r.isVirtual),
    );
    const hasQuery = props.teamQuery.trim().length > 0;
    const cutoffs = hasQuery ? new Map<number, BoardMedalJs>() : medalCutoffIndices(filtered);
    return filtered.map((row, index) => ({ row, cutoffTier: cutoffs.get(index) ?? null }));
  });
  const minTableWidth = () =>
    ACCENT_W + COL_RANK_W + COL_TEAM_W + COL_SOLVED_W + COL_PENALTY_W + props.standings.problemStats.length * (COL_PROB_W + SPACE[4]) + SPACE[48];

  return (
    <View style={{ flex: 1, minHeight: 0 }} testID="board-standings-table">
      {/* Filter bar */}
      <View
        class="border-b border-border"
        style={{ height: FILTER_BAR_H, flexShrink: 0, flexDirection: "row", alignItems: "center", gap: SPACE[12], paddingHorizontal: GUTTER }}
      >
        <SearchInput
          testID="board-team-search"
          value={props.teamQuery}
          placeholder={t("info.board.teamSearchPlaceholder")}
          onChange={(v) => props.onTeamQueryChange(v)}
          style={{ width: SEARCH_W }}
        />
        <View
          class={FOCUS_RING}
          style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], borderRadius: RADIUS.xs }}
          onPress={() => props.onOfficialOnlyChange(!props.officialOnly)}
        >
          <Switch
            testID="board-official-only-toggle"
            checked={props.officialOnly}
            onChange={(e) => props.onOfficialOnlyChange(e.checked)}
            trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
            thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
          />
          <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
            {t("info.board.officialOnly")}
          </Text>
        </View>
        <DelayedSpinner active={Boolean(props.loading)} size={14} />
        <View style={{ flex: 1 }} />
        {props.trailing}
      </View>

      <Scroll horizontal scrollValue={scrollX} style={{ flex: 1, minHeight: 0 }}>
        <View style={{ minWidth: minTableWidth(), flex: 1, minHeight: 0, flexDirection: "column" }}>
          {/* Column header */}
          <View
            class="bg-muted/50 border-b border-border"
            style={{ flexDirection: "row", alignItems: "center", height: HEADER_H, paddingRight: SPACE[8], gap: SPACE[4], flexShrink: 0 }}
          >
            <LeftBlock stick={stick} tint="bg-muted/50">
              <View style={{ width: ACCENT_W, flexShrink: 0 }} />
              <View style={{ width: COL_RANK_W, alignItems: "center", flexShrink: 0 }} testID="board-col-rank">
                <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-muted-foreground">
                  {t("info.board.col.rank")}
                </Text>
              </View>
              <View style={{ width: COL_TEAM_W, minWidth: COL_TEAM_W, flexShrink: 0 }}>
                <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-muted-foreground">
                  {t("info.board.col.team")}
                </Text>
              </View>
            </LeftBlock>
            <View style={{ width: COL_SOLVED_W, alignItems: "center", flexShrink: 0 }}>
              <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-muted-foreground">
                {t("info.board.col.solved")}
              </Text>
            </View>
            <View style={{ width: COL_PENALTY_W, alignItems: "center", flexShrink: 0 }}>
              <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-muted-foreground">
                {t("info.board.col.penalty")}
              </Text>
            </View>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
              {props.standings.problemStats.map((stat) => {
                const url = props.problemUrls?.[stat.label];
                const canOpen = Boolean(url && props.onOpenProblemUrl);
                return (
                  <View
                    testID={`board-col-problem-${stat.label}`}
                    onPress={canOpen ? () => props.onOpenProblemUrl?.(url!, stat.label) : undefined}
                    tooltip={canOpen ? tip(t("info.vp.openProblemTooltip", { label: stat.label })) : undefined}
                    class={canOpen ? `hover:bg-accent ${FOCUS_RING}` : undefined}
                    style={{
                      width: COL_PROB_W,
                      height: HEADER_H - SPACE[6],
                      borderRadius: RADIUS.xs,
                      alignItems: "center",
                      justifyContent: "center",
                      flexShrink: 0,
                      cursor: canOpen ? "pointer" : undefined,
                      ...colorTransition(),
                    }}
                  >
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
                      <Text
                        style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.micro, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }}
                        class={canOpen ? "text-ring" : "text-foreground"}
                      >
                        {stat.label}
                      </Text>
                    </View>
                    <Text
                      style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
                      class="text-muted-foreground"
                    >
                      {String(stat.solvedCount)}
                    </Text>
                  </View>
                );
              })}
            </View>
          </View>

          {props.pinned ? (
            <StandingsRowView row={props.pinned.row} rowIndex={0} dark={dark()} stick={stick} pinned={props.pinned} />
          ) : null}

          <List each={listItems()} keyExtractor={(it) => it.row.teamId} style={{ flex: 1, minHeight: 0 }}>
            {(item, idx) => (
              <View style={{ flexDirection: "column" }}>
                <StandingsRowView
                  row={item().row}
                  rowIndex={idx()}
                  dark={dark()}
                  stick={stick}
                  selected={props.selectedTeamId === item().row.teamId}
                  onSelectTeam={props.onSelectTeam}
                />
                <If when={item().cutoffTier !== null}>
                  <MedalCutoffLine
                    tier={item().cutoffTier!}
                    line={props.standings.medalLines[item().cutoffTier as "gold" | "silver" | "bronze"]}
                    dark={dark()}
                  />
                </If>
              </View>
            )}
          </List>
        </View>
      </Scroll>
    </View>
  );
}

// 训练 → 做题 → 题目 (Phase 10 §2.3; Phase 11C 第六轮 2026-12-07 收敛): one list of what is being
// done and what is done.
// - The status filter (待做 / 已完成 / 全部) and 「分组方式」 sit on the sub-tab row (TrainingView),
//   next to search and 「添加」. Default: no groups, newest activity first (practiceGroups.ts);
//   分组 / 来源 / 比赛 / 难度 give collapsible sections with a whole-section checkbox, as 题库.
// - Rows: code, title (a quiet note mark when it has notes), hover 「在编辑器里打开」 and
//   「打开题目网页」, difficulty, a status mark (尝试中 ✗, 已过 ✓, 已补 ✓ 补; 待补 nothing).
//   Everything else is on the right-click menu: status, group, link, notes, standings, removal.
// - Multi-select like 题库: a checkbox on hover, Ctrl / Shift + click; with anything selected a
//   press toggles instead of opening, and a floating bar changes the status, moves to a group, sets
//   the difficulty (Phase 11E) or removes from 做题. Esc clears.

import { cleanup, computed, effect, keymap, List, Scroll, signal, Text, untracked, View, type JSX, type ListRef, type ViewRef } from "nsh";
import { Menu as DesktopMenu } from "nsh/desktop";
import { Icon as NshIcon } from "nsh-icon";
import { RadioReceiver } from "nsh-icon-lucide";
import {
  Preview,
  type BindContestResultJs,
  type BindProblemResultJs,
  type ManualLogRequestJs,
  type PracticeGroupsEditJs,
  type PracticeGroupsResultJs,
} from "xcpc-workstation/native";
import { activePracticeSelection } from "../ai/activeObjectStore";
import { ErrorDisplay } from "../ErrorDisplay";
import { resolveLocalized, t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, Chevron, DifficultyDot, FOCUS_RING, IconBtn, SearchInput, Segmented, tip, TruncText } from "../kit";
import { EmptyState, FilterEmpty, PageLoading, SectionEmpty, Toolbar, WithSidebar } from "../layout";
import { TriCheckbox } from "../library/cells";
import { headerCheckboxState, sectionDifficulty, type CheckboxTriState } from "../logic";
import { AppMenu, type MenuEntry } from "../Menu";
import { ConfirmDeleteModal, DialogHeader, Modal } from "../Modal";
import { formatClockHms, vpRemainingSeconds } from "../info/infoLogic";
import { noteCount } from "../notes/notesBridge";
import { companionStatus, loadPracticeSettings, practiceSettings, savePracticeConfig } from "../practice/companionStore";
import { notesEnabled, openNotes } from "../notes/notesStore";
import { preview } from "../store/bridge";
import { goSettings } from "../store/navigation";
import { showErrorToast, showToast } from "../Toast";
import { chevronTransition, colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, ICON_SIZE, iconStrokeWidth, RADIUS, ROW, SIDEBAR, SPACE, TYPE } from "../tokens";
import { BindUrlModal, type BindTarget } from "./BindUrlModal";
import { isEn } from "./locale";
import {
  filterEntries,
  groupEntries,
  practiceEntries,
  PRACTICE_GROUP_BY,
  type PracticeEntry,
  type PracticeFilter,
  type PracticeGroupBy,
  type PracticeSection,
} from "./practiceGroups";
import { problemIdentity } from "./problemIdentity";
import type { ProblemSheetState } from "./progressionLogic";
import { isPracticeDone, platformDisplayName, practiceMatches, type AsyncData, type PracticeStatus, type PracticeView } from "./types";
import { GroupNameModal, PracticeBatchBar } from "./PracticeGroupsUi";
import { PracticeDetailPane, type VpGroupDetailContext } from "./PracticeDetailPane";
import { difficultyDesktopItems } from "../difficultyMenu";
import { runningVpRemaining, runningVpSession } from "./vpSessionStore";

export type { PracticeFilter } from "./practiceGroups";

type SetStatus = (key: string, status: PracticeStatus | "clear") => void;

const STATUS_ORDER: readonly Exclude<PracticeStatus, "none">[] = ["todo", "attempted", "ac"];
const PRACTICE_LIST_MIN_W = 300;
const PRACTICE_DETAIL_MIN_W = 320;
/** Auto-collapse the group sidebar when main width cannot comfortably fit sidebar + list + detail (D1 / D3). */
const PRACTICE_SIDEBAR_COLLAPSE_W = SIDEBAR.standard + PRACTICE_LIST_MIN_W + PRACTICE_DETAIL_MIN_W;
/** Collapse the center toolbar search box into an icon button below this width (B21). */
const PRACTICE_SEARCH_COLLAPSE_W = 500;
/** Fold secondary toolbar controls into `⋯` below this width so primary `+` never clips (B29). */
export const PRACTICE_TOOLBAR_COMPACT_W = 370;
export function isPracticeToolbarCompact(width: number): boolean {
  return width > 0 && width < PRACTICE_TOOLBAR_COMPACT_W;
}
const COMPANION_EXT_URL = "https://github.com/jmerle/competitive-companion#readme";

export function practiceStatusLabel(status: PracticeStatus): string {
  return status === "none" ? t("training.practice.status.todo") : t(`training.practice.status.${status}`);
}

function openExternal(url: string | null | undefined) {
  if (!url) return;
  const res = Preview.openExternalUrl(url);
  if (!res.ok && res.error) showErrorToast(res);
}

/** The quiet status mark at a row's leading edge (R5): 尝试中 circle-dashed, 已过 check (0.7); 待做 nothing. */
function StatusMark(props: { status: PracticeStatus; testID: string }) {
  return (
    <View
      testID={props.testID}
      tooltip={props.status === "none" || props.status === "todo" ? undefined : tip(practiceStatusLabel(props.status))}
      style={{ width: 16, flexShrink: 0, flexDirection: "row", alignItems: "center", justifyContent: "center" }}
    >
      <If when={props.status === "attempted"}>
        <View testID={`${props.testID}-attempted`}>
          <Icon name="circleDashed" size="sm" tone="secondary-foreground" />
        </View>
      </If>
      <If when={isPracticeDone(props.status)}>
        <View testID={`${props.testID}-ac`} style={{ opacity: 0.7 }}>
          <Icon name="check" size="sm" tone="chart-2" />
        </View>
      </If>
    </View>
  );
}

/** One 40pt problem row: click selects for right pane, double-click opens mini window (§2.6, R2/R5/B28). */
function PracticeRow(props: {
  entry: PracticeEntry;
  /** What the code column shows in this grouping. */
  code: string;
  codeWidth: number;
  testID: string;
  rowRef?: (r: ViewRef) => void;
  active: boolean;
  onActivate: () => void;
  onOpen?: () => void;
  onOpenInEditor?: () => void;
  selected: boolean;
  anySelected: boolean;
  onSelect?: (opts: { shift: boolean }) => void;
  onContextMenu?: (x: number, y: number) => void;
}) {
  const e = () => props.entry;
  const openAction = () => (props.onOpen ? props.onOpen : e().url ? () => openExternal(e().url) : undefined);
  const hovered = signal(false);
  const focusWithin = signal(false);
  let lastClickAt = 0;
  const notes = () => (notesEnabled() ? noteCount(`problems:${e().key}`) : 0);
  const displayTitle = () => e().title || (props.code ? "" : e().code || e().key);
  const actionsVisible = () => hovered() || focusWithin();
  return (
    <View
      testID={props.testID}
      ref={props.rowRef}
      onFocusIn={() => focusWithin.set(true)}
      onFocusOut={() => focusWithin.set(false)}
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
      onPress={(ev) => {
        const shift = ev.modifiers.shift;
        const select = shift || ev.modifiers.control || ev.modifiers.platform || ev.position.x <= SPACE[8] + 24 || props.anySelected;
        if (select && props.onSelect) {
          props.onSelect({ shift });
          return;
        }
        const now = Date.now();
        if (props.active && now - lastClickAt <= 350) {
          lastClickAt = 0;
          openAction()?.();
        } else {
          lastClickAt = now;
          props.onActivate();
        }
      }}
      onContextMenu={props.onContextMenu ? (ev) => props.onContextMenu?.(ev.pagePosition.x, ev.pagePosition.y) : undefined}
      class={`group ${props.selected || props.active ? "bg-accent" : "hover:bg-muted"} ${FOCUS_RING}`}
      style={{
        height: ROW.list,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        position: "relative",
        cursor: "pointer",
        ...colorTransition(),
      }}
    >
      {/* The checkbox slot (as 题库): shown on hover, when selected, or while anything is selected. */}
      <View style={{ width: 20, marginRight: -SPACE[4], alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
        <If when={props.onSelect}>
          <TriCheckbox testID={`${props.testID}-check`} state={props.selected ? "all" : "none"} visible={() => hovered() || props.selected || props.anySelected} />
        </If>
      </View>
      {/* R5: status icon at leading edge, left of code/title. */}
      <StatusMark testID={`${props.testID}-status`} status={e().status} />
      {/* B28/B37: only render code column when this row has a code; never cap at 96px when title is empty. */}
      <If when={Boolean(props.code) && Boolean(displayTitle())}>
        <Text
          testID={`${props.testID}-code`}
          style={{
            ...TYPE.caption,
            fontVariant: ["tabular-nums"],
            width: props.codeWidth > 0 && props.codeWidth <= 40 ? props.codeWidth : undefined,
            maxWidth: 140,
            flexShrink: 0,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class="text-secondary-foreground"
        >
          {props.code}
        </Text>
      </If>
      <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
        <TruncText
          testID={`${props.testID}-title`}
          tooltip={e().isManual && e().slug && e().slug !== displayTitle() ? tip(e().slug!) : undefined}
          style={{ ...TYPE.body, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
          class="text-foreground"
        >
          {displayTitle() || props.code}
        </TruncText>
        <If when={e().optional}>
          <View
            testID={`${props.testID}-optional`}
            class="bg-muted"
            style={{
              paddingVertical: SPACE[2],
              paddingHorizontal: SPACE[6],
              borderRadius: RADIUS.xs,
              alignItems: "center",
              justifyContent: "center",
              flexShrink: 0,
            }}
          >
            <Text style={{ ...TYPE.micro, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
              {t("training.practice.optional")}
            </Text>
          </View>
        </If>
        <If when={notes() > 0}>
          <View
            testID={`${props.testID}-notes`}
            onPress={() => openNotes({ link: `problems:${e().key}` })}
            tooltip={tip(t("notes.entry.count", { count: notes() }))}
            class={`hover:bg-accent ${FOCUS_RING}`}
            style={{ width: CONTROL.sm, height: CONTROL.sm, borderRadius: RADIUS.xs, alignItems: "center", justifyContent: "center", flexShrink: 0, ...colorTransition() }}
          >
            <Icon name="notebookPen" size="sm" tone="muted-foreground" />
          </View>
        </If>
      </View>

      {/* R5 / B28: hover-only trailing actions as zero-width-cost overlay so title gets full width. */}
      <If when={props.onOpenInEditor || (props.onOpen && e().url)}>
        <View
          class={actionsVisible() ? (props.selected || props.active ? "bg-accent" : "bg-muted") : "opacity-0 group-hover:opacity-100"}
          style={{
            position: "absolute",
            right: SPACE[6],
            top: 0,
            bottom: 0,
            paddingLeft: SPACE[8],
            flexDirection: "row",
            alignItems: "center",
            gap: SPACE[4],
            pointerEvents: actionsVisible() ? "auto" : "none",
            ...colorTransition(),
          }}
        >
          <If when={props.onOpenInEditor}>
            <IconBtn testID={`${props.testID}-editor`} icon="squareCode" size="sm" tone="muted-foreground" tooltip={tip(t("bench.openEditor"))} onPress={() => props.onOpenInEditor?.()} />
          </If>
          <If when={props.onOpen && e().url}>
            <IconBtn testID={`${props.testID}-page`} icon="externalLink" size="sm" tone="muted-foreground" tooltip={tip(t("bench.openPage"))} onPress={() => openExternal(e().url)} />
          </If>
        </View>
      </If>
    </View>
  );
}

/** A section heading (as 题库): whole-section checkbox, chevron, title, platform, count. */
function SectionHeader(props: {
  section: PracticeSection;
  testID: string;
  collapsed: boolean;
  onToggle: () => void;
  tri: CheckboxTriState;
  anySelected: boolean;
  onToggleSelect?: () => void;
  onContextMenu?: (x: number, y: number) => void;
}) {
  const hovered = signal(false);
  return (
    <View
      testID={props.testID}
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
      onContextMenu={props.onContextMenu ? (ev) => props.onContextMenu?.(ev.pagePosition.x, ev.pagePosition.y) : undefined}
      style={{ height: CONTROL.lg, paddingLeft: SPACE[8], flexDirection: "row", alignItems: "center" }}
    >
      <View
        testID={`${props.testID}-check`}
        class={props.onToggleSelect ? FOCUS_RING : undefined}
        onPress={props.onToggleSelect}
        style={{ width: 24, height: CONTROL.lg, marginRight: -SPACE[4], alignItems: "center", justifyContent: "center", flexShrink: 0 }}
      >
        <If when={props.onToggleSelect}>
          <TriCheckbox state={props.tri} visible={() => hovered() || props.tri !== "none" || props.anySelected} />
        </If>
      </View>
      <View
        testID={`${props.testID}-toggle`}
        onPress={props.onToggle}
        class={`hover:bg-muted ${FOCUS_RING}`}
        style={{
          flex: 1,
          minWidth: 0,
          height: CONTROL.lg,
          paddingLeft: SPACE[12],
          paddingRight: SPACE[12],
          borderRadius: RADIUS.sm,
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[8],
          ...colorTransition(),
        }}
      >
        <Icon
          name="chevronRight"
          size="sm"
          tone="muted-foreground"
          style={{ transform: props.collapsed ? "rotate(0deg)" : "rotate(90deg)", ...chevronTransition() }}
        />
        <If when={sectionDifficulty(props.section.key)}>
          <DifficultyDot level={sectionDifficulty(props.section.key)!} />
        </If>
        <TruncText style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
          {props.section.title}
        </TruncText>
        <If when={props.section.platform}>
          <Text style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1 }} class="text-secondary-foreground">
            {platformDisplayName(props.section.platform ?? "", isEn())}
          </Text>
        </If>
        <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
          {String(props.section.entries.length)}
        </Text>
      </View>
    </View>
  );
}

const groupByLabel = (mode: PracticeGroupBy) => (mode === "difficulty" ? t("difficulty.title") : t(`library.groupBy.${mode}`));

/** Status capsule + 「筛选」 menu (group-by folded into filter menu bottom, S3). */
export function PracticeListControls(props: {
  filter: PracticeFilter;
  onFilter: (f: PracticeFilter) => void;
  groupBy: PracticeGroupBy;
  onGroupBy: (g: PracticeGroupBy) => void;
}) {
  const entries = computed<MenuEntry[]>(() => [
    { header: true, id: "group-by-header", label: t("library.groupBy.label") },
    ...PRACTICE_GROUP_BY.map((m) => ({ id: m, label: groupByLabel(m), checked: props.groupBy === m })),
  ]);
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flexShrink: 0 }}>
      <Segmented
        size="sm"
        autoWidth
        items={[
          { value: "todo" as const, label: t("training.practice.filter.todo"), testID: "practice-filter-todo" },
          { value: "done" as const, label: t("training.practice.filter.done"), testID: "practice-filter-done" },
          { value: "all" as const, label: t("training.practice.filter.all"), testID: "practice-filter-all" },
        ]}
        value={props.filter}
        onChange={props.onFilter}
      />
      <AppMenu
        entries={entries()}
        align="end"
        minWidth={160}
        onSelect={(id) => props.onGroupBy(id as PracticeGroupBy)}
        trigger={
          <View
            testID="practice-group-by"
            class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
            style={{ height: CONTROL.sm, paddingLeft: SPACE[8], paddingRight: SPACE[6], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[4], ...colorTransition() }}
          >
            <Icon name="slidersHorizontal" size="sm" tone={props.groupBy !== "none" ? "primary" : "muted-foreground"} />
            <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class={props.groupBy !== "none" ? "text-foreground" : "text-muted-foreground"}>
              {t("library.filter.more")}
            </Text>
            <Chevron />
          </View>
        }
      />
    </View>
  );
}

type SidebarScope =
  | { kind: "all" }
  | { kind: "ungrouped" }
  | { kind: "contest"; key: string }
  | { kind: "custom"; name: string }
  | { kind: "sheet"; sheetId: string };

function sheetItemsToEntries(
  sheet: ProblemSheetState,
  existingByKey: ReadonlyMap<string, PracticeEntry>,
  english: boolean,
): PracticeEntry[] {
  const sheetTitle = resolveLocalized(sheet.name) || sheet.id;
  const out: PracticeEntry[] = [];
  let order = 0;
  for (const section of sheet.sections) {
    const secTitle = resolveLocalized(section.name) || section.id;
    for (const item of section.items) {
      const plat = item.platform?.trim().toLowerCase() || null;
      const pk = (item.problemKey ?? item.problemId)?.trim() || null;
      const key =
        plat && pk
          ? `${plat}:${pk}`
          : item.libraryProblemId
            ? `local:${item.libraryProblemId}`
            : `local:title:${item.title.trim().toLowerCase()}`;
      const existing = existingByKey.get(key.toLowerCase());
      const id = problemIdentity({
        platform: plat,
        problemKey: pk,
        title: item.title,
        slug: pk || key,
        isEn: english,
      });
      const status: PracticeStatus = item.solved
        ? "ac"
        : existing
          ? existing.status
          : "todo";
      out.push({
        key: existing?.key ?? key,
        status,
        title: id.title || item.title || null,
        url: item.url ?? existing?.url ?? null,
        platform: id.isManual ? null : plat,
        problemKey: id.isManual ? null : pk,
        difficulty: existing?.difficulty ?? null,
        libraryProblemId: item.libraryProblemId ?? existing?.libraryProblemId ?? null,
        activity: existing?.activity ?? (1_000_000 - order),
        code: id.code,
        bareCode: id.bareCode,
        index: id.bareCode || String(order + 1),
        isManual: id.isManual,
        slug: id.slug,
        sheet: sheetTitle,
        optional: !item.required,
        upsolve: false,
        openTarget: item.url || (plat && pk ? `${plat}:${pk}` : `local:${item.title}`),
        contest: sheet.sections.length > 1 ? { key: `sheetsec:${section.id}`, title: secTitle, platform: "" } : undefined,
      });
      order += 1;
    }
  }
  return out;
}

const PLATFORM_CANON: Record<string, string> = {
  cf: "codeforces",
  codeforces: "codeforces",
  at: "atcoder",
  ac: "atcoder",
  atc: "atcoder",
  atcoder: "atcoder",
  lg: "luogu",
  luogu: "luogu",
  nc: "nowcoder",
  nowcoder: "nowcoder",
};

function canonicalPlatform(p: string | null | undefined): string {
  const k = (p ?? "").trim().toLowerCase();
  return PLATFORM_CANON[k] ?? k;
}

/**
 * B37: Normalizes entries where a trailing title was accidentally stored inside `problemKey` / `code`
 * (e.g. `code: "CF 2025D Attribute Checks"`, `title: ""`), and deduplicates duplicate rows for the
 * same problem (same canonical OJ key or a manual/custom shadow row like `"2025D Attribute Checks"`
 * duplicating `CF 2025D` `"Attribute Checks"`).
 */
export function dedupeAndNormalizePracticeEntries(entries: readonly PracticeEntry[]): PracticeEntry[] {
  // 1. Normalize entries whose bareCode/code contains `<problem_id> <title>`.
  const normalized: PracticeEntry[] = entries.map((e) => {
    if (e.isManual || !e.bareCode) return e;
    const m = /^([A-Za-z]*\d+[A-Za-z0-9_-]*)\s+(.+)$/.exec(e.bareCode.trim());
    if (!m) return e;
    const idPart = m[1]!;
    const rest = m[2]!.trim();
    // Preserve AtCoder formatted bare codes like `ABC350 A` / `ARC180 F` / `ABC350 Ex`.
    if (/^[A-Za-z]\d?$|^Ex$/i.test(rest)) return e;
    const nextTitle = e.title?.trim() ? e.title : rest;
    const suffixIdx = e.code.toLowerCase().lastIndexOf(rest.toLowerCase());
    const nextCode =
      suffixIdx > 0 ? e.code.slice(0, suffixIdx).trim() : e.code.replace(e.bareCode, idPart).trim();
    return {
      ...e,
      bareCode: idPart,
      code: nextCode || idPart,
      title: nextTitle,
      problemKey: e.problemKey === e.bareCode ? idPart : e.problemKey,
    };
  });

  // 2. Deduplicate by exact key and canonical OJ `(platform, bareCode)`.
  const statusRank = (s: PracticeStatus) => (isPracticeDone(s) ? 3 : s === "attempted" ? 2 : s === "todo" ? 1 : 0);
  const mergePair = (a: PracticeEntry, b: PracticeEntry): PracticeEntry => {
    // Prefer entry with VP/contest context, then non-empty title, then higher status/activity.
    const score = (x: PracticeEntry) =>
      (x.vp ? 8 : 0) + (x.contest ? 4 : 0) + (x.title ? 2 : 0) + (x.url ? 1 : 0);
    const primary = score(b) > score(a) ? b : a;
    const secondary = primary === a ? b : a;
    const bestStatus = statusRank(b.status) > statusRank(a.status) ? b.status : a.status;
    return {
      ...primary,
      status: bestStatus,
      title: primary.title || secondary.title,
      url: primary.url || secondary.url,
      difficulty: primary.difficulty ?? secondary.difficulty,
      libraryProblemId: primary.libraryProblemId ?? secondary.libraryProblemId,
      activity: Math.max(a.activity, b.activity),
      sheet: primary.sheet ?? secondary.sheet,
    };
  };

  const byKey = new Map<string, PracticeEntry>();
  const byOj = new Map<string, string>(); // canonical `platform:bareCode` -> map key in `byKey`
  const order: string[] = [];

  for (const e of normalized) {
    const lk = e.key.trim().toLowerCase();
    const plat = canonicalPlatform(e.platform);
    const normCode = e.bareCode.trim().toLowerCase().replace(/\s+/g, "");
    const ojKey = !e.isManual && plat && normCode ? `${plat}:${normCode}` : "";

    const existingKey = byKey.has(lk) ? lk : ojKey ? byOj.get(ojKey) : undefined;
    if (existingKey && byKey.has(existingKey)) {
      const merged = mergePair(byKey.get(existingKey)!, e);
      byKey.set(existingKey, merged);
      if (ojKey) byOj.set(ojKey, existingKey);
    } else {
      byKey.set(lk, e);
      order.push(lk);
      if (ojKey) byOj.set(ojKey, lk);
    }
  }

  // 3. Drop manual/custom shadow rows that duplicate an existing canonical OJ entry
  //    (e.g. manual `"2025D Attribute Checks"` / slug `"cf-2025d"` alongside `CF 2025D` `"Attribute Checks"`).
  const ojEntries = order
    .map((k) => ({ mapKey: k, entry: byKey.get(k)! }))
    .filter(({ entry }) => !entry.isManual && Boolean(entry.bareCode));

  const dropped = new Set<string>();
  for (const mapKey of order) {
    const e = byKey.get(mapKey)!;
    if (!e.isManual) continue;
    const rawTitle = (e.title ?? "").trim().toLowerCase();
    const rawSlug = (e.slug ?? e.key).trim().toLowerCase().replace(/[^a-z0-9]+/g, "");
    if (!rawTitle && !rawSlug) continue;
    const match = ojEntries.find(({ entry: oj }) => {
      const bare = oj.bareCode.trim().toLowerCase();
      const bareCompact = bare.replace(/\s+/g, "");
      const codeLower = oj.code.trim().toLowerCase();
      const ojTitle = (oj.title ?? "").trim().toLowerCase();
      if (!bare) return false;
      const titleMatches =
        rawTitle === `${bare} ${ojTitle}`.trim() ||
        rawTitle === `${codeLower} ${ojTitle}`.trim() ||
        (Boolean(ojTitle) && rawTitle.startsWith(bare) && rawTitle.endsWith(ojTitle));
      const slugMatches =
        Boolean(rawSlug) &&
        Boolean(bareCompact) &&
        rawSlug.endsWith(bareCompact) &&
        (!ojTitle || !rawTitle || rawTitle.includes(ojTitle) || rawTitle.includes(bare));
      return titleMatches || slugMatches;
    });
    if (match) {
      dropped.add(mapKey);
      byKey.set(match.mapKey, mergePair(match.entry, e));
    }
  }

  return order.filter((k) => !dropped.has(k)).map((k) => byKey.get(k)!);
}

export function PracticeTab(props: {
  active?: boolean;
  data: AsyncData<PracticeView>;
  onRetry?: () => void;
  /** S1: Problem sheets merged into Practice left sidebar. */
  sheets?: readonly ProblemSheetState[];
  query: string;
  onQueryChange?: (q: string) => void;
  readOnly: boolean;
  /** 待做 (default) / 已过 / 全部 */
  filter?: PracticeFilter;
  onFilterChange?: (f: PracticeFilter) => void;
  groupBy?: PracticeGroupBy;
  onGroupByChange?: (g: PracticeGroupBy) => void;
  /** The sheet a loose problem was added from, by its key. */
  sheetOf?: (key: string) => string | undefined;
  /** A VP round, sheet, or problem key to focus/select. */
  focus?: { contestId?: string; problemKey?: string; sheetId?: string; sectionId?: string; seq: number };
  onSetStatus: SetStatus;
  /** Several status changes at once (the floating bar). */
  onSetStatusMany: (changes: readonly { key: string; status: PracticeStatus | "clear" }[]) => void;
  onOpenVp: (sessionId: string) => void;
  /** S10: finish the currently active VP from its VP group detail. */
  onFinishVp?: (sessionId: string) => void;
  onOpenLibrary: (problemId: string) => void;
  onAdd: () => void;
  onBrowseBoards?: () => void;
  onClearQuery: () => void;
  onChanged: () => void;
  bindContest?: (contestId: string, url: string) => BindContestResultJs;
  bindProblem?: (contestId: string, label: string, url: string) => BindProblemResultJs;
  /** Opens a row in the practice window (Phase 11C). */
  onOpenBench?: (req: BenchOpenRequest) => void;
  /** Opens a row in the external editor and the practice window. */
  onOpenInEditor?: (req: BenchOpenRequest) => void;
  /** Test seam for `setTrainingDifficulty` (Phase 11E). */
  setDifficulty?: (keys: string[], level: number | null) => { ok: boolean; error?: string | null };
  /** Test seam for `trainingPracticeGroupsEdit`. */
  editGroups?: (req: PracticeGroupsEditJs) => PracticeGroupsResultJs;
}) {
  const filter = () => props.filter ?? "todo";
  const groupBy = () => props.groupBy ?? "none";
  const containerWidth = signal(1200);
  const listPaneWidth = signal(640);
  const searchExpanded = signal(false);
  const userSidebarOpen = signal<boolean | null>(null);
  const tightDrawerOpen = signal(false);
  const sidebarScope = signal<SidebarScope>({ kind: "all" });
  const activeKey = signal<string | null>(null);
  const bindTarget = signal<BindTarget | null>(null);
  const collapsed = signal<ReadonlySet<string>>(new Set());
  let listRef: ListRef | undefined;
  const searching = () => Boolean(props.query.trim());

  const practiceData = () => props.data.data;
  const isInitialLoading = () => props.data.status === "loading" && props.data.data === undefined;
  const initialError = () => (props.data.status === "error" && props.data.data === undefined ? props.data.error : undefined);

  const sheetsList = computed(() => props.sheets ?? []);
  const customGroups = computed(() => practiceData()?.customGroups ?? []);
  const groupNames = computed(() => customGroups().map((g) => g.name));
  const groupOfKey = computed(() => {
    const m = new Map<string, string>();
    for (const g of customGroups()) for (const k of g.keys) m.set(k.toLowerCase(), g.name);
    return m;
  });

  const all = computed(() => dedupeAndNormalizePracticeEntries(practiceEntries(practiceData(), { sheetOf: props.sheetOf, isEn: isEn() })));
  const allByKey = computed(() => {
    const m = new Map<string, PracticeEntry>();
    for (const e of all()) m.set(e.key.toLowerCase(), e);
    return m;
  });
  const filteredAll = computed(() => filterEntries(all(), filter()));

  // S5: shared companion receiver state with Settings → Practice (silent in-place toggle).
  const companionEnabled = computed(() => Boolean(practiceSettings()?.config.companionEnabled));
  const companionConflictPorts = computed(() =>
    companionStatus().ports.filter((p) => !p.ok).map((p) => p.port),
  );
  const companionActivePorts = computed(() => {
    const st = companionStatus();
    if (st.ports.length > 0) return st.ports.map((p) => p.port);
    return practiceSettings()?.config.companionPorts ?? [10043];
  });
  const toggleCompanionSilent = (nextEnabled: boolean) => {
    const cur = untracked(practiceSettings) ?? loadPracticeSettings();
    if (!cur) return;
    savePracticeConfig({ ...cur.config, companionEnabled: nextEnabled });
  };
  const companionTooltip = computed(() => {
    if (!companionEnabled()) return t("training.practice.companion.off");
    const conflicts = companionConflictPorts();
    if (conflicts.length > 0) {
      return t("training.practice.companion.conflict", { ports: conflicts.join(", ") });
    }
    return t("training.practice.companion.on", { ports: companionActivePorts().join(", ") });
  });

  // Contest groups for left sidebar (demoted to normal groups with trophy icon + filtered count, §2.4 & B2).
  const sidebarContests = computed(() => {
    const list = filteredAll();
    const countFor = (key: string) =>
      list.filter((e) => e.contest?.key === key || (e.vp && `board:${e.vp.contestId}` === key)).length;
    const map = new Map<
      string,
      { key: string; title: string; count: number; sessionId?: string; contestId?: string; bindingUrl?: string | null; active?: boolean }
    >();
    for (const g of practiceData()?.vpGroups ?? []) {
      const key = `board:${g.contestId}`;
      map.set(key, {
        key,
        title: g.shortTitle || g.title,
        count: countFor(key),
        sessionId: g.session.id,
        contestId: g.contestId,
        bindingUrl: g.bindingUrl ?? null,
        active: g.active,
      });
    }
    for (const c of practiceData()?.contestGroups ?? []) {
      if (!map.has(c.key)) {
        map.set(c.key, { key: c.key, title: c.title, count: countFor(c.key) });
      }
    }
    return [...map.values()];
  });

  const customGroupCounts = computed(() => {
    const list = filteredAll();
    const m = new Map<string, number>();
    for (const g of customGroups()) {
      const set = new Set(g.keys.map((k) => k.toLowerCase()));
      m.set(g.name, list.filter((e) => set.has(e.key.toLowerCase())).length);
    }
    return m;
  });

  // S1 / D1: only auto-collapse single group when there are no contest groups, custom groups, OR sheets.
  const hasExtraGroups = computed(() => sidebarContests().length > 0 || customGroups().length > 0 || sheetsList().length > 0);
  const isTight = computed(() => containerWidth() > 0 && containerWidth() < PRACTICE_SIDEBAR_COLLAPSE_W);
  const sidebarOpen = computed(() => (isTight() ? tightDrawerOpen() : (userSidebarOpen() ?? hasExtraGroups())));
  effect(() => {
    if (!isTight()) tightDrawerOpen.set(false);
  });
  const toggleSidebar = () => {
    if (isTight()) tightDrawerOpen.set(!tightDrawerOpen());
    else userSidebarOpen.set(!sidebarOpen());
  };

  const ungroupedCount = computed(() => {
    const gMap = groupOfKey();
    return filteredAll().filter((e) => !e.contest && !gMap.has(e.key.toLowerCase())).length;
  });

  const selectedSheet = computed(() => {
    const scope = sidebarScope();
    if (scope.kind !== "sheet") return undefined;
    return sheetsList().find((s) => s.id === scope.sheetId);
  });

  const scopedEntries = computed(() => {
    const scope = sidebarScope();
    if (scope.kind === "sheet") {
      const sheet = selectedSheet();
      return sheet ? sheetItemsToEntries(sheet, allByKey(), isEn()) : [];
    }
    const list = all();
    if (scope.kind === "all") return list;
    if (scope.kind === "ungrouped") {
      const gMap = groupOfKey();
      return list.filter((e) => !e.contest && !gMap.has(e.key.toLowerCase()));
    }
    if (scope.kind === "contest") {
      return list.filter((e) => e.contest?.key === scope.key || (e.vp && `board:${e.vp.contestId}` === scope.key));
    }
    const targetName = scope.name;
    const grp = customGroups().find((g) => g.name === targetName);
    const set = new Set((grp?.keys ?? []).map((k) => k.toLowerCase()));
    return list.filter((e) => set.has(e.key.toLowerCase()));
  });

  const visible = computed(() =>
    filterEntries(scopedEntries(), filter()).filter((e) =>
      practiceMatches(props.query, e.title, e.code, e.problemKey, e.contest?.title, e.sheet),
    ),
  );
  const sections = computed(() => {
    const scope = sidebarScope();
    if (scope.kind === "sheet") {
      const sheet = selectedSheet();
      if (sheet && sheet.sections.length > 1) {
        const bySection = new Map<string, PracticeSection>();
        for (const sec of sheet.sections) {
          bySection.set(`sheetsec:${sec.id}`, {
            key: `sheetsec:${sec.id}`,
            title: resolveLocalized(sec.name) || sec.id,
            entries: [],
          });
        }
        for (const e of visible()) {
          const sk = e.contest?.key;
          if (sk && bySection.has(sk)) bySection.get(sk)!.entries.push(e);
        }
        return [...bySection.values()].filter((s) => s.entries.length > 0);
      }
      return visible().length > 0 ? [{ key: "sheet", title: "", entries: visible() }] : [];
    }
    return groupEntries(visible(), groupBy(), customGroups(), {
      ungrouped: t("library.groupBucket.ungrouped"),
      noContest: t("library.groupBucket.noContest"),
      unrated: t("library.groupBucket.unrated"),
      platformTitle: (p) => platformDisplayName(p, isEn()),
    });
  });
  const isEmpty = computed(() => all().length === 0 && sidebarScope().kind !== "sheet");
  const activeEntry = computed<PracticeEntry | null>(() => {
    const k = activeKey();
    if (!k) return null;
    return scopedEntries().find((e) => e.key === k) ?? all().find((e) => e.key === k) ?? null;
  });
  effect(() => {
    const entry = activeEntry();
    untracked(() => {
      activePracticeSelection.set(
        entry ? { key: entry.key, title: entry.title ?? undefined } : undefined,
      );
    });
  });
  cleanup(() => {
    activePracticeSelection.set(undefined);
  });

  // S10: VP group detail context for the currently selected VP group (or active VP entry).
  const activeVpGroupContext = computed<VpGroupDetailContext | null>(() => {
    const scope = sidebarScope();
    const curRun = runningVpSession();
    const entryVp = activeEntry()?.vp;
    let targetContestId: string | undefined;
    if (scope.kind === "contest" && scope.key.startsWith("board:")) {
      targetContestId = scope.key.slice("board:".length);
    } else if (entryVp) {
      targetContestId = entryVp.contestId;
    }
    if (!targetContestId) return null;
    const g = practiceData()?.vpGroups.find((x) => x.contestId === targetContestId);
    if (!g) return null;
    const isRunning = Boolean(g.active || (curRun && curRun.contestId === g.contestId && curRun.endedAt == null));
    const sessionId = isRunning && curRun?.contestId === g.contestId ? curRun.id : g.session.id;
    const remainingSec = isRunning
      ? curRun?.id === sessionId
        ? runningVpRemaining()
        : vpRemainingSeconds(g.session.elapsedSeconds, g.durationSeconds)
      : 0;
    return {
      sessionId,
      contestId: g.contestId,
      title: g.shortTitle || g.title,
      active: isRunning,
      remainingSec,
    };
  });
  /** In a round's section only its letters; under 来源 no platform; elsewhere the full code. */
  const lettersOnly = (s: PracticeSection) => groupBy() === "contest" && s.platform !== undefined;
  const codeOf = (e: PracticeEntry, s: PracticeSection) => (lettersOnly(s) ? e.index : groupBy() === "platform" ? e.bareCode : e.code);
  const hasAnyCode = computed(() => visible().some((e) => Boolean(e.code)));
  /** One width per list, so titles line up across sections (0 when all rows are manual problems). */
  const codeWidth = computed(() => (!hasAnyCode() ? 0 : groupBy() === "contest" && sections().every(lettersOnly) ? 40 : 104));

  /** Flattened virtualized rows (section headers + visible entries) for O(viewport) rendering. */
  type FlatPracticeItem =
    | { kind: "header"; id: string; section: PracticeSection; first: boolean }
    | { kind: "row"; id: string; entry: PracticeEntry; section: PracticeSection };

  const flatItems = computed<FlatPracticeItem[]>(() => {
    const secs = sections();
    const showHeaders = (groupBy() !== "none" || sidebarScope().kind === "sheet") && secs.length > 1;
    const col = collapsed();
    const out: FlatPracticeItem[] = [];
    for (let i = 0; i < secs.length; i++) {
      const s = secs[i]!;
      if (showHeaders) {
        out.push({ kind: "header", id: `h:${groupBy()}:${s.key}`, section: s, first: i === 0 });
      }
      if (!col.has(s.key)) {
        for (const e of s.entries) {
          out.push({ kind: "row", id: `r:${e.key}`, entry: e, section: s });
        }
      }
    }
    return out;
  });

  // ── Multi-select ───────────────────────────────────────────────────────────
  const selected = signal<ReadonlySet<string>>(new Set());
  let anchor: string | undefined;
  /** Visible rows top to bottom, for Shift ranges and for dropping hidden selections. */
  const orderedKeys = computed(() => sections().flatMap((s) => (collapsed().has(s.key) ? [] : s.entries.map((e) => e.key))));
  effect(() => {
    const shown = new Set(orderedKeys());
    const cur = selected();
    if ([...cur].some((k) => !shown.has(k))) selected.set(new Set([...cur].filter((k) => shown.has(k))));
  });
  const clearSelection = () => {
    selected.set(new Set());
    anchor = undefined;
  };
  const selectRow = (key: string, opts: { shift: boolean }) => {
    const next = new Set(selected());
    const order = orderedKeys();
    const from = anchor === undefined ? -1 : order.indexOf(anchor);
    const to = order.indexOf(key);
    if (opts.shift && from >= 0 && to >= 0) {
      for (let i = Math.min(from, to); i <= Math.max(from, to); i++) next.add(order[i]);
    } else {
      if (next.has(key)) next.delete(key);
      else next.add(key);
      anchor = key;
    }
    selected.set(next);
  };
  const toggleSection = (s: PracticeSection) => {
    const keys = s.entries.map((e) => e.key);
    const next = new Set(selected());
    if (headerCheckboxState(next, keys) === "all") for (const k of keys) next.delete(k);
    else for (const k of keys) next.add(k);
    selected.set(next);
  };
  const pendingDeleteGroup = signal<string | null>(null);
  const pendingRemoveKeys = signal<string[] | null>(null);
  const pendingFinishVp = signal<string | null>(null);
  /** The name prompt: `""` new, a name to rename, `undefined` closed; `pendingMove` joins a new group. */
  const nameTarget = signal<string | undefined>(undefined);
  let suppressConfirmEscape = false;
  let suppressConfirmEscapeTimer: ReturnType<typeof setTimeout> | undefined;
  const markConfirmDismissed = () => {
    suppressConfirmEscape = true;
    clearTimeout(suppressConfirmEscapeTimer);
    suppressConfirmEscapeTimer = setTimeout(() => {
      suppressConfirmEscape = false;
    }, 50);
  };
  const dismissDeleteGroupModal = () => {
    markConfirmDismissed();
    pendingDeleteGroup.set(null);
  };
  const dismissRemoveKeysModal = () => {
    markConfirmDismissed();
    pendingRemoveKeys.set(null);
  };
  const dismissFinishVpModal = () => {
    markConfirmDismissed();
    pendingFinishVp.set(null);
  };
  const resolveVpRemainingSec = (sessionId: string): number => {
    const curRun = runningVpSession();
    if (curRun && curRun.id === sessionId && curRun.endedAt == null) {
      return runningVpRemaining();
    }
    const g = practiceData()?.vpGroups.find((x) => x.session.id === sessionId);
    if (!g || !g.active) return 0;
    return vpRemainingSeconds(g.session.elapsedSeconds, g.durationSeconds);
  };
  const pendingFinishRemainingSec = computed(() => {
    const sid = pendingFinishVp();
    return sid ? resolveVpRemainingSec(sid) : 0;
  });
  const requestFinishVp = (sessionId: string) => {
    if (!props.onFinishVp) return;
    if (resolveVpRemainingSec(sessionId) > 0) {
      pendingFinishVp.set(sessionId);
    } else {
      props.onFinishVp(sessionId);
    }
  };
  const isActive = () => props.active !== false;
  const hasLocalModal = () =>
    Boolean(
      pendingDeleteGroup() ||
        pendingRemoveKeys() ||
        pendingFinishVp() ||
        bindTarget() ||
        nameTarget() !== undefined,
    );
  cleanup(() => clearTimeout(suppressConfirmEscapeTimer));
  keymap.bind(
    {
      escape: () => {
        if (!isActive() || hasLocalModal() || suppressConfirmEscape) return;
        if (tightDrawerOpen()) {
          tightDrawerOpen.set(false);
          return;
        }
        if (selected().size > 0) clearSelection();
      },
      enter: () => {
        if (!isActive() || hasLocalModal()) return;
        const e = activeEntry();
        if (e && props.onOpenBench) props.onOpenBench(request(e));
      },
    },
    { when: "notEditing" },
  );

  const toggleCollapse = (key: string) => {
    const next = new Set(collapsed());
    if (next.has(key)) next.delete(key);
    else next.add(key);
    collapsed.set(next);
  };

  // ── Groups ─────────────────────────────────────────────────────────────────
  let pendingMove: string[] = [];
  const editGroups = (req: PracticeGroupsEditJs): string | undefined => {
    const res = (props.editGroups ?? ((r: PracticeGroupsEditJs) => preview.trainingPracticeGroupsEdit(r)))(req);
    if (!res.ok) return res.error || t("training.practice.saveFailed");
    props.onChanged();
    return undefined;
  };
  const moveKeys = (keys: readonly string[], target: string | null) => {
    if (keys.length === 0) return;
    if (target === "__new__") {
      pendingMove = [...keys];
      nameTarget.set("");
      return;
    }
    const err = editGroups({ op: "move", keys: [...keys], name: target });
    if (err) showErrorToast(err);
    else {
      showToast({ tone: "success", text: target ? t("training.practice.movedToGroup", { name: target, count: keys.length }) : t("training.practice.leftGroup", { count: keys.length }) });
      clearSelection();
    }
  };
  const submitName = (name: string): string | undefined => {
    const old = nameTarget();
    if (old) return name === old ? undefined : editGroups({ op: "rename", name: old, to: name });
    const err = editGroups({ op: "create", name });
    if (err) return err;
    if (pendingMove.length > 0) {
      const keys = pendingMove;
      pendingMove = [];
      moveKeys(keys, name);
    }
    return undefined;
  };

  // ── Menus ──────────────────────────────────────────────────────────────────
  /** Right-click on a row (§2.6 / S4): status, difficulty, group, remove. */
  const rowMenu = (e: PracticeEntry, x: number, y: number) => {
    const keys = selected().has(e.key) ? [...selected()] : [e.key];
    const single = keys.length === 1;
    const current = single ? groupOfKey().get(e.key.toLowerCase()) : undefined;
    const ro = props.readOnly;
    type Item = Parameters<typeof DesktopMenu.popup>[0][number];
    const items: Item[] = [
      {
        label: t("training.practice.setStatus"),
        disabled: ro,
        submenu: [
          ...STATUS_ORDER.map((s) => ({
            label: t(`training.practice.status.${s}`),
            checked: single && e.status === s,
            onSelect: () => {
              props.onSetStatusMany(keys.map((key) => ({ key, status: s })));
              if (!single) clearSelection();
            },
          })),
        ],
      },
      {
        label: t("difficulty.set"),
        disabled: ro,
        submenu: difficultyDesktopItems(
          (d) => {
            applyDifficulty(keys, d);
            if (!single) clearSelection();
          },
          { current: single ? e.difficulty : undefined },
        ),
      },
      {
        label: t("library.batch.moveToGroup"),
        disabled: ro,
        submenu: [
          ...groupNames().map((name) => ({ label: name, checked: current === name, onSelect: () => moveKeys(keys, name) })),
          ...(groupNames().length > 0 ? [{ type: "separator" as const }] : []),
          { label: t("training.practice.newGroupAndMove"), onSelect: () => moveKeys(keys, "__new__") },
          { label: t("training.practice.leaveGroup"), disabled: keys.every((k) => !groupOfKey().has(k.toLowerCase())), onSelect: () => moveKeys(keys, null) },
        ],
      },
      { type: "separator" },
      {
        label: t("bench.removeFromPractice"),
        disabled: ro,
        destructive: true,
        onSelect: () => {
          if (keys.length > 0) pendingRemoveKeys.set([...keys]);
        },
      },
    ];
    void DesktopMenu.popup(items, { x, y });
  };
  /** Sets (or clears) the self-rated difficulty of `keys` (Phase 11E). */
  const applyDifficulty = (keys: readonly string[], d: number | null) => {
    if (keys.length === 0 || props.readOnly) return;
    const res = (props.setDifficulty ?? ((k: string[], lv: number | null) => preview.setTrainingDifficulty(k, lv)))([...keys], d);
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "training.practice.saveFailed" });
      return;
    }
    props.onChanged();
  };
  /** Right-click on a 分组 section: rename or delete the group (its problems stay). */
  const sectionMenu = (s: PracticeSection, x: number, y: number) => {
    const name = s.groupName;
    if (!name || props.readOnly) return;
    void DesktopMenu.popup(
      [
        { label: t("library.sidebar.renameGroup"), onSelect: () => nameTarget.set(name) },
        {
          label: t("training.practice.deleteGroup"),
          destructive: true,
          onSelect: () => pendingDeleteGroup.set(name),
        },
      ],
      { x, y },
    );
  };

  // ── Opening ────────────────────────────────────────────────────────────────
  const request = (e: PracticeEntry): BenchOpenRequest => ({
    target: e.openTarget,
    title: e.title ?? undefined,
    url: e.url ?? undefined,
    markKey: e.key,
    upsolve: e.upsolve,
  });

  let lastFocusSeq = 0;
  effect(() => {
    const focus = props.focus;
    if (!focus || focus.seq === lastFocusSeq) return;
    if (focus.sheetId) {
      const sheet = sheetsList().find((s) => s.id === focus.sheetId);
      if (sheet) {
        lastFocusSeq = focus.seq;
        sidebarScope.set({ kind: "sheet", sheetId: sheet.id });
        activeKey.set(null);
        return;
      }
    }
    if (!practiceData()) return;
    if (focus.problemKey) {
      const needle = focus.problemKey.trim().toLowerCase();
      const match = all().find(
        (e) =>
          e.key.toLowerCase() === needle ||
          (e.url && e.url.trim().toLowerCase() === needle) ||
          (e.platform && e.problemKey && `${e.platform}:${e.problemKey}`.toLowerCase() === needle),
      );
      if (match) {
        lastFocusSeq = focus.seq;
        if (sidebarScope().kind !== "all" && !scopedEntries().some((e) => e.key === match.key)) {
          sidebarScope.set({ kind: "all" });
        }
        if (filter() === "todo" && isPracticeDone(match.status)) {
          props.onFilterChange?.("all");
        } else if (filter() === "done" && !isPracticeDone(match.status)) {
          props.onFilterChange?.("all");
        }
        activeKey.set(match.key);
        const idx = flatItems().findIndex((it) => it.kind === "row" && it.entry.key === match.key);
        if (idx >= 0) listRef?.scrollToIndex({ index: idx, viewPosition: 0.5, animated: false });
        return;
      }
      // Wait for reload if the newly added problem hasn't landed in `all()` yet.
      return;
    }
    lastFocusSeq = focus.seq;
    if (focus.contestId) {
      sidebarScope.set({ kind: "contest", key: `board:${focus.contestId}` });
      const first = orderedKeys().find((k) => all().find((e) => e.key === k)?.vp?.contestId === focus.contestId);
      if (first) {
        activeKey.set(first);
        const idx = flatItems().findIndex((it) => it.kind === "row" && it.entry.key === first);
        if (idx >= 0) listRef?.scrollToIndex({ index: idx, viewPosition: 0, animated: false });
      } else {
        activeKey.set(null);
      }
    }
  });

  const Row = (q: { e: PracticeEntry; s: PracticeSection }) => (
    <PracticeRow
      entry={q.e}
      code={codeOf(q.e, q.s)}
      codeWidth={codeWidth()}
      testID={`practice-row-${q.e.key}`}
      active={activeKey() === q.e.key}
      onActivate={() => activeKey.set(q.e.key)}
      onOpen={props.onOpenBench ? () => props.onOpenBench?.(request(q.e)) : undefined}
      onOpenInEditor={props.onOpenInEditor ? () => props.onOpenInEditor?.(request(q.e)) : undefined}
      selected={selected().has(q.e.key)}
      anySelected={selected().size > 0}
      onSelect={props.readOnly ? undefined : (opts) => selectRow(q.e.key, opts)}
      onContextMenu={(x, y) => rowMenu(q.e, x, y)}
    />
  );

  const emptyMessage = () => (filter() === "done" ? t("training.practice.filter.doneEmpty") : t("training.practice.filter.todoEmpty"));

  const scopeMatches = (target: SidebarScope) => {
    const cur = sidebarScope();
    if (cur.kind !== target.kind) return false;
    if (cur.kind === "contest" && target.kind === "contest") return cur.key === target.key;
    if (cur.kind === "custom" && target.kind === "custom") return cur.name === target.name;
    if (cur.kind === "sheet" && target.kind === "sheet") return cur.sheetId === target.sheetId;
    return true;
  };

  // B22: unselected items use normal foreground; only 0-count groups are muted.
  const sidebarTextClass = (sel: boolean, count: number) =>
    sel ? "text-foreground" : count === 0 ? "text-muted-foreground" : "text-foreground";
  const sidebarIconTone = (sel: boolean, count: number) =>
    sel ? "foreground" : count === 0 ? "muted-foreground" : "secondary-foreground";

  const sidebarContent = (
    <Scroll smoothWheel style={{ flex: 1, minHeight: 0 }} contentStyle={{ padding: SPACE[8], gap: SPACE[2] }}>
      {/* All */}
      <View
        testID="practice-sidebar-all"
        onPress={() => sidebarScope.set({ kind: "all" })}
        class={`${scopeMatches({ kind: "all" }) ? "bg-accent" : "hover:bg-muted"} ${FOCUS_RING}`}
        style={{ height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
      >
        <Icon name="list" size="sm" tone={sidebarIconTone(scopeMatches({ kind: "all" }), filteredAll().length)} />
        <Text
          style={{
            ...TYPE.caption,
            fontWeight: scopeMatches({ kind: "all" }) ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
            flex: 1,
            minWidth: 0,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class={sidebarTextClass(scopeMatches({ kind: "all" }), filteredAll().length)}
        >
          {t("training.practice.allProblems")}
        </Text>
        <Text testID="practice-sidebar-all-count" style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
          {String(filteredAll().length)}
        </Text>
      </View>

      {/* Ungrouped (only meaningful when contest or custom groups exist) */}
      <If when={sidebarContests().length > 0 || customGroups().length > 0}>
        <View
          testID="practice-sidebar-ungrouped"
          onPress={() => sidebarScope.set({ kind: "ungrouped" })}
          class={`${scopeMatches({ kind: "ungrouped" }) ? "bg-accent" : "hover:bg-muted"} ${FOCUS_RING}`}
          style={{ height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
        >
          <Icon name="folder" size="sm" tone={sidebarIconTone(scopeMatches({ kind: "ungrouped" }), ungroupedCount())} />
          <Text
            style={{
              ...TYPE.caption,
              fontWeight: scopeMatches({ kind: "ungrouped" }) ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
              flex: 1,
              minWidth: 0,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
            class={sidebarTextClass(scopeMatches({ kind: "ungrouped" }), ungroupedCount())}
          >
            {t("training.practice.sidebar.ungrouped")}
          </Text>
          <Text testID="practice-sidebar-ungrouped-count" style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
            {String(ungroupedCount())}
          </Text>
        </View>
      </If>

      {/* Contest groups (trophy icon + name + filtered count, §2.4 & B2 & B22) */}
      <Each of={sidebarContests()} key={(c) => c.key}>
        {(c) => {
          const isSel = () => scopeMatches({ kind: "contest", key: c().key });
          const menuItems = (): MenuEntry[] => {
            const items: MenuEntry[] = [];
            if (c().sessionId) {
              items.push({ id: "view", label: t("training.practice.viewContest"), icon: "trophy" });
            }
            if (c().contestId && !props.readOnly) {
              items.push({ id: "bind", label: t("training.practice.bindContest"), icon: "link" });
            }
            if (c().active && c().sessionId && props.onFinishVp) {
              items.push({ id: "finish-vp", label: t("training.practice.vp.finish"), icon: "square" });
            }
            if (!props.readOnly) {
              if (items.length > 0) items.push({ separator: true, id: "sep" });
              items.push({ id: "remove-unsolved", label: t("training.practice.removeRest"), icon: "trash", destructive: true });
            }
            return items;
          };
          return (
            <View
              testID={`practice-sidebar-contest-${c().key}`}
              onPress={() => sidebarScope.set({ kind: "contest", key: c().key })}
              class={`group ${isSel() ? "bg-accent" : "hover:bg-muted"} ${FOCUS_RING}`}
              style={{ height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
            >
              <Icon name="trophy" size="sm" tone={sidebarIconTone(isSel(), c().count)} />
              <TruncText
                style={{
                  ...TYPE.caption,
                  fontWeight: isSel() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
                  flex: 1,
                  minWidth: 0,
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                }}
                class={sidebarTextClass(isSel(), c().count)}
              >
                {c().title}
              </TruncText>
              {/* B30: count shares trailing slot with hover `⋯` so counts align flush-right with all other rows. */}
              <View style={{ position: "relative", minWidth: CONTROL.sm, height: CONTROL.sm, alignItems: "flex-end", justifyContent: "center", flexShrink: 0 }}>
                <Text
                  testID={`practice-sidebar-contest-${c().key}-count`}
                  style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
                  class={menuItems().length > 0 ? "text-muted-foreground group-hover:opacity-0" : "text-muted-foreground"}
                >
                  {String(c().count)}
                </Text>
                <If when={menuItems().length > 0}>
                  <View
                    class="opacity-0 group-hover:opacity-100"
                    style={{ position: "absolute", right: -SPACE[4], top: 0, bottom: 0, justifyContent: "center", ...colorTransition() }}
                  >
                    <AppMenu
                      entries={menuItems()}
                      align="end"
                      minWidth={170}
                      onSelect={(id) => {
                        if (id === "view" && c().sessionId) props.onOpenVp(c().sessionId!);
                        else if (id === "finish-vp" && c().sessionId) requestFinishVp(c().sessionId!);
                        else if (id === "bind" && c().contestId) {
                          bindTarget.set({ kind: "contest", contestId: c().contestId!, label: "", current: c().bindingUrl ?? "" });
                        } else if (id === "remove-unsolved") {
                          const targets = all()
                            .filter((e) => (e.contest?.key === c().key || (e.vp && `board:${e.vp.contestId}` === c().key)) && !isPracticeDone(e.status))
                            .map((e) => ({ key: e.key, status: "clear" as const }));
                          if (targets.length > 0) props.onSetStatusMany(targets);
                        }
                      }}
                      trigger={<IconBtn icon="ellipsis" size="sm" tone="muted-foreground" tooltip={tip(t("bench.more"))} />}
                    />
                  </View>
                </If>
              </View>
            </View>
          );
        }}
      </Each>

      {/* Custom groups */}
      <Each of={customGroups()} key={(g) => g.name}>
        {(g) => {
          const isSel = () => scopeMatches({ kind: "custom", name: g().name });
          const cnt = () => customGroupCounts().get(g().name) ?? 0;
          return (
            <View
              testID={`practice-sidebar-group-${g().name}`}
              onPress={() => sidebarScope.set({ kind: "custom", name: g().name })}
              onContextMenu={
                props.readOnly
                  ? undefined
                  : (ev) =>
                      void DesktopMenu.popup(
                        [
                          { label: t("library.sidebar.renameGroup"), onSelect: () => nameTarget.set(g().name) },
                          {
                            label: t("training.practice.deleteGroup"),
                            destructive: true,
                            onSelect: () => pendingDeleteGroup.set(g().name),
                          },
                        ],
                        { x: ev.pagePosition.x, y: ev.pagePosition.y },
                      )
              }
              class={`${isSel() ? "bg-accent" : "hover:bg-muted"} ${FOCUS_RING}`}
              style={{ height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
            >
              <Icon name="folder" size="sm" tone={sidebarIconTone(isSel(), cnt())} />
              <TruncText
                style={{
                  ...TYPE.caption,
                  fontWeight: isSel() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
                  flex: 1,
                  minWidth: 0,
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                }}
                class={sidebarTextClass(isSel(), cnt())}
              >
                {g().name}
              </TruncText>
              <Text testID={`practice-sidebar-group-${g().name}-count`} style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
                {String(cnt())}
              </Text>
            </View>
          );
        }}
      </Each>

      {/* S1: Problem Sheets section */}
      <If when={sheetsList().length > 0}>
        <View style={{ paddingTop: SPACE[12], paddingHorizontal: SPACE[8], paddingBottom: SPACE[4] }}>
          <Text style={{ ...TYPE.micro, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
            {t("training.practice.sidebar.sheets")}
          </Text>
        </View>
        <Each of={sheetsList()} key={(s) => s.id}>
          {(s) => {
            const isSel = () => scopeMatches({ kind: "sheet", sheetId: s().id });
            const cnt = () => s().totalItems;
            return (
              <View
                testID={`practice-sidebar-sheet-${s().id}`}
                onPress={() => {
                  sidebarScope.set({ kind: "sheet", sheetId: s().id });
                  activeKey.set(null);
                }}
                class={`${isSel() ? "bg-accent" : "hover:bg-muted"} ${FOCUS_RING}`}
                style={{ height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
              >
                <Icon name="bookOpen" size="sm" tone={sidebarIconTone(isSel(), cnt())} />
                <TruncText
                  style={{
                    ...TYPE.caption,
                    fontWeight: isSel() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
                    flex: 1,
                    minWidth: 0,
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                  }}
                  class={sidebarTextClass(isSel(), cnt())}
                >
                  {resolveLocalized(s().name) || s().id}
                </TruncText>
                <Text
                  testID={`practice-sidebar-sheet-${s().id}-count`}
                  style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }}
                  class="text-muted-foreground"
                >
                  {String(cnt())}
                </Text>
              </View>
            );
          }}
        </Each>
      </If>
    </Scroll>
  );

  const sidebarFooter = !props.readOnly ? (
    <View
      testID="practice-sidebar-new-group"
      onPress={() => nameTarget.set("")}
      class={`hover:bg-muted ${FOCUS_RING}`}
      style={{ flex: 1, height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
    >
      <Icon name="plus" size="sm" tone="muted-foreground" />
      <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
        {t("training.practice.sidebar.newGroup")}
      </Text>
    </View>
  ) : undefined;

  // Browser settings are global. Only manual entry requires a writable workspace.
  const addManually = (variant: "primary" | "outline") => (
    <Btn testID="practice-empty-add" variant={variant} icon="plus" label={t("training.practice.emptyAddManual")} onPress={props.onAdd} />
  );
  const installExtension = (variant: "primary" | "outline") => (
    <Btn
      testID="practice-empty-ext-link"
      variant={variant}
      icon="externalLink"
      label={t("training.practice.installExtension")}
      onPress={() => openExternal(COMPANION_EXT_URL)}
    />
  );

  return (
    <View
      testID="training-practice"
      onLayout={(e) => {
        const w = e.bounds.size.width;
        if (w > 0 && Math.abs(w - containerWidth()) > 1) containerWidth.set(w);
      }}
      style={{ flex: 1, minHeight: 0, flexDirection: "column" }}
    >
      <If
        when={!isInitialLoading()}
        else={<PageLoading active testID="training-practice-loading" />}
      >
      <If
        when={!initialError()}
        else={
          <View
            testID="training-practice-error"
            style={{ flex: 1, alignItems: "center", justifyContent: "center", padding: SPACE[24], paddingBottom: SPACE[32], gap: SPACE[16] }}
          >
            <ErrorDisplay error={initialError()} align="center" />
            <If when={props.onRetry}>
              <Btn
                testID="training-practice-retry"
                label={t("training.progression.retry")}
                variant="primary"
                onPress={() => props.onRetry?.()}
              />
            </If>
          </View>
        }
      >
      <If
        when={!isEmpty()}
        else={
          <EmptyState
            testID="practice-empty"
            placement="tab"
            icon="flag"
            title={t("training.practice.emptyTitle")}
            hint={props.readOnly ? t("common.readOnlyWorkspaceHint") : t("training.practice.emptyHint")}
            action={
              !companionEnabled() ? (
                <Btn
                  testID="practice-empty-companion"
                  variant="primary"
                  icon="globe"
                  label={t("training.practice.enableCompanion")}
                  onPress={() => toggleCompanionSilent(true)}
                />
              ) : props.readOnly ? installExtension("primary") : addManually("primary")
            }
            secondary={props.readOnly ? undefined : companionEnabled() ? installExtension("outline") : addManually("outline")}
          />
        }
      >
        <WithSidebar open={sidebarOpen()} width="standard" float={isTight()} sidebar={sidebarContent} footer={sidebarFooter} testID="practice-with-sidebar">
          <View style={{ flex: 1, minWidth: 0, minHeight: 0, flexDirection: "row" }}>
            {/* Center pane: 52pt toolbar + aligned problem list (extra width goes here, D1) */}
            <View
              onLayout={(e) => {
                const w = e.bounds.size.width;
                if (w > 0 && Math.abs(w - listPaneWidth()) > 1) listPaneWidth.set(w);
              }}
              style={{ flex: 1, minWidth: PRACTICE_LIST_MIN_W, minHeight: 0, flexDirection: "column", position: "relative" }}
            >
              <Toolbar testID="practice-toolbar">
                <IconBtn
                  testID="practice-sidebar-toggle"
                  icon="panelLeft"
                  size="sm"
                  tone={sidebarOpen() ? "foreground" : "muted-foreground"}
                  tooltip={tip(t(sidebarOpen() ? "sidebar.collapse" : "sidebar.expand"))}
                  onPress={toggleSidebar}
                />
                <If
                  when={isPracticeToolbarCompact(listPaneWidth())}
                  else={
                    <>
                      <If when={props.onQueryChange}>
                        <If
                          when={listPaneWidth() < PRACTICE_SEARCH_COLLAPSE_W && !searchExpanded() && !props.query.trim()}
                          else={
                            <SearchInput
                              testID="practice-search"
                              value={props.query}
                              onChange={(v) => props.onQueryChange?.(v)}
                              placeholder={t("training.practice.search")}
                              style={{ width: listPaneWidth() < PRACTICE_SEARCH_COLLAPSE_W ? 120 : 180, flexShrink: 1, minWidth: 96 }}
                            />
                          }
                        >
                          <IconBtn
                            testID="practice-search-toggle"
                            icon="search"
                            size="sm"
                            tone="muted-foreground"
                            tooltip={tip(t("training.practice.search"))}
                            onPress={() => searchExpanded.set(true)}
                          />
                        </If>
                      </If>
                      <If when={props.onFilterChange && props.onGroupByChange}>
                        <PracticeListControls
                          filter={filter()}
                          onFilter={(f) => props.onFilterChange?.(f)}
                          groupBy={groupBy()}
                          onGroupBy={(g) => props.onGroupByChange?.(g)}
                        />
                      </If>
                      <View style={{ flex: 1 }} />
                      {/* P1 / P2: Competitive Companion receiver toggle sits to the left of primary `+`; solid icon + secondary-foreground top-right dot when on, muted without dot when off. */}
                      <View
                        testID="practice-companion-toggle"
                        tooltip={tip(companionTooltip())}
                        onPress={() => toggleCompanionSilent(!companionEnabled())}
                        onContextMenu={(ev) =>
                          void DesktopMenu.popup(
                            [
                              {
                                label: t("training.practice.companion.settings"),
                                onSelect: () => goSettings("practice"),
                              },
                            ],
                            { x: ev.pagePosition.x, y: ev.pagePosition.y },
                          )
                        }
                        class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                        style={{
                          width: CONTROL.md,
                          height: CONTROL.md,
                          borderRadius: RADIUS.sm,
                          alignItems: "center",
                          justifyContent: "center",
                          position: "relative",
                          flexShrink: 0,
                          ...colorTransition(),
                        }}
                      >
                        <NshIcon
                          icon={RadioReceiver}
                          size={ICON_SIZE.sm}
                          strokeWidth={iconStrokeWidth("sm")}
                          class={companionEnabled() ? "text-foreground" : "text-muted-foreground"}
                        />
                        <If when={companionEnabled()}>
                          <View
                            testID="practice-companion-dot"
                            class="bg-secondary-foreground"
                            style={{
                              width: 6,
                              height: 6,
                              borderRadius: RADIUS.full,
                              position: "absolute",
                              right: 4,
                              top: 4,
                            }}
                          />
                        </If>
                      </View>
                      <Btn
                        testID="training-manual-log-btn"
                        icon="plus"
                        variant="primary"
                        disabled={props.readOnly}
                        tooltip={tip(t("training.practice.add"))}
                        onPress={props.onAdd}
                      />
                    </>
                  }
                >
                  {/* B29: compact toolbar folds secondary controls into `⋯` so primary `+` never clips. */}
                  <If
                    when={props.onQueryChange && (searchExpanded() || Boolean(props.query.trim()))}
                    else={
                      <>
                        <If when={props.onFilterChange}>
                          <Segmented
                            size="sm"
                            autoWidth
                            items={[
                              { value: "todo" as const, label: t("training.practice.filter.todo"), testID: "practice-filter-todo" },
                              { value: "done" as const, label: t("training.practice.filter.done"), testID: "practice-filter-done" },
                              { value: "all" as const, label: t("training.practice.filter.all"), testID: "practice-filter-all" },
                            ]}
                            value={filter()}
                            onChange={(f) => props.onFilterChange?.(f)}
                          />
                        </If>
                        <View style={{ flex: 1 }} />
                        <AppMenu
                          entries={[
                            ...(props.onQueryChange
                              ? [{ id: "search", label: t("training.practice.search"), icon: "search" as const }]
                              : []),
                            ...(props.onGroupByChange
                              ? [
                                  { separator: true as const, id: "sep-gb" },
                                  { header: true as const, id: "gb-header", label: t("library.groupBy.label") },
                                  ...PRACTICE_GROUP_BY.map((m) => ({
                                    id: `gb:${m}`,
                                    label: groupByLabel(m),
                                    checked: groupBy() === m,
                                  })),
                                ]
                              : []),
                            { separator: true as const, id: "sep-comp" },
                            {
                              id: "companion-toggle",
                              label: companionTooltip(),
                              checked: companionEnabled(),
                            },
                            {
                              id: "companion-settings",
                              label: t("training.practice.companion.settings"),
                              icon: "settings" as const,
                            },
                          ]}
                          align="end"
                          minWidth={180}
                          onSelect={(id) => {
                            if (id === "search") searchExpanded.set(true);
                            else if (id.startsWith("gb:")) props.onGroupByChange?.(id.slice(3) as PracticeGroupBy);
                            else if (id === "companion-toggle") toggleCompanionSilent(!companionEnabled());
                            else if (id === "companion-settings") goSettings("practice");
                          }}
                          trigger={<IconBtn testID="practice-toolbar-more" icon="ellipsis" size="sm" tone="muted-foreground" tooltip={tip(t("bench.more"))} />}
                        />
                        <Btn
                          testID="training-manual-log-btn"
                          icon="plus"
                          variant="primary"
                          disabled={props.readOnly}
                          tooltip={tip(t("training.practice.add"))}
                          onPress={props.onAdd}
                        />
                      </>
                    }
                  >
                    <SearchInput
                      testID="practice-search"
                      value={props.query}
                      onChange={(v) => props.onQueryChange?.(v)}
                      placeholder={t("training.practice.search")}
                      style={{ flex: 1, minWidth: 80 }}
                    />
                    <IconBtn
                      testID="practice-search-close"
                      icon="x"
                      size="sm"
                      tone="muted-foreground"
                      tooltip={tip(t("common.close"))}
                      onPress={() => {
                        props.onQueryChange?.("");
                        searchExpanded.set(false);
                      }}
                    />
                    <Btn
                      testID="training-manual-log-btn"
                      icon="plus"
                      variant="primary"
                      disabled={props.readOnly}
                      tooltip={tip(t("training.practice.add"))}
                      onPress={props.onAdd}
                    />
                  </If>
                </If>
              </Toolbar>

              <List
                ref={(r: ListRef) => {
                  listRef = r;
                }}
                each={flatItems()}
                keyExtractor={(it) => it.id}
                smoothWheel
                testID="training-practice-scroll"
                style={{ flex: 1, minHeight: 0 }}
                contentStyle={{
                  paddingHorizontal: SPACE[4],
                  paddingTop: SPACE[8],
                  paddingBottom: SPACE[48] + 44,
                  gap: SPACE[2],
                }}
                empty={
                  <If when={searching()} else={<SectionEmpty message={emptyMessage()} />}>
                    <FilterEmpty message={t("training.practice.noMatches")} onClear={props.onClearQuery} />
                  </If>
                }
              >
                {(item) => (
                  <If
                    when={item().kind === "header"}
                    else={
                      <Row
                        e={(item() as Extract<FlatPracticeItem, { kind: "row" }>).entry}
                        s={(item() as Extract<FlatPracticeItem, { kind: "row" }>).section}
                      />
                    }
                  >
                    {(() => {
                      const h = () => item() as Extract<FlatPracticeItem, { kind: "header" }>;
                      return (
                        <View style={{ paddingTop: h().first ? 0 : SPACE[8] }}>
                          <SectionHeader
                            testID={`practice-section-header-${h().section.key}`}
                            section={h().section}
                            collapsed={collapsed().has(h().section.key)}
                            onToggle={() => toggleCollapse(h().section.key)}
                            tri={headerCheckboxState(selected(), h().section.entries.map((e) => e.key))}
                            anySelected={selected().size > 0}
                            onToggleSelect={props.readOnly ? undefined : () => toggleSection(h().section)}
                            onContextMenu={h().section.groupName ? (x, y) => sectionMenu(h().section, x, y) : undefined}
                          />
                        </View>
                      );
                    })()}
                  </If>
                )}
              </List>

              <If when={selected().size > 0}>
                <PracticeBatchBar
                  count={selected().size}
                  readOnly={props.readOnly}
                  groups={groupNames()}
                  onSetStatus={(status) => {
                    props.onSetStatusMany([...selected()].map((key) => ({ key, status })));
                    clearSelection();
                  }}
                  onMove={(target) => moveKeys([...selected()], target)}
                  onSetDifficulty={(d) => {
                    applyDifficulty([...selected()], d);
                    clearSelection();
                  }}
                  onRemove={() => {
                    const keys = [...selected()];
                    if (keys.length > 0) pendingRemoveKeys.set(keys);
                  }}
                  onClear={clearSelection}
                />
              </If>
            </View>

            {/* Right pane: detail inspector (S2 / S10) */}
            <PracticeDetailPane
              entry={activeEntry()}
              readOnly={props.readOnly}
              vpGroupContext={activeVpGroupContext()}
              onSetStatus={(key, status) => props.onSetStatus(key, status)}
              onSetDifficulty={(key, level) => applyDifficulty([key], level)}
              onOpenBench={props.onOpenBench ? (e) => props.onOpenBench?.(request(e)) : undefined}
              onOpenInEditor={props.onOpenInEditor ? (e) => props.onOpenInEditor?.(request(e)) : undefined}
              onBindContest={(contestId, currentUrl) =>
                bindTarget.set({ kind: "contest", contestId, label: "", current: currentUrl })
              }
              onOpenVp={props.onOpenVp}
              onFinishVp={props.onFinishVp ? requestFinishVp : undefined}
              onOpenLibrary={props.onOpenLibrary}
            />
          </View>
        </WithSidebar>
      </If>
      </If>
      </If>

      <Modal open={Boolean(pendingFinishVp())} onClose={dismissFinishVpModal} width={400} testID="vp-finish-confirm-modal">
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader
            icon="flag"
            title={t("info.vp.finishEarlyTitle")}
            description={t("info.vp.finishEarlyDesc", { remaining: formatClockHms(pendingFinishRemainingSec()) })}
          />
          <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn variant="outline" label={t("common.cancel")} onPress={dismissFinishVpModal} />
            <Btn
              testID="vp-finish-confirm-btn"
              variant="primary"
              label={t("info.vp.finish")}
              onPress={() => {
                const sid = pendingFinishVp();
                dismissFinishVpModal();
                if (sid) props.onFinishVp?.(sid);
              }}
            />
          </View>
        </View>
      </Modal>
      <BindUrlModal
        target={bindTarget()}
        onClose={() => bindTarget.set(null)}
        bindContest={props.bindContest}
        bindProblem={props.bindProblem}
        onSuccess={() => props.onChanged()}
      />
      <GroupNameModal
        target={nameTarget()}
        onClose={() => {
          nameTarget.set(undefined);
          pendingMove = [];
        }}
        onSubmit={submitName}
      />
      <ConfirmDeleteModal
        open={!props.readOnly && Boolean(pendingDeleteGroup())}
        onClose={dismissDeleteGroupModal}
        testID="practice-delete-group-modal"
        confirmTestID="practice-delete-group-confirm"
        cancelTestID="practice-delete-group-cancel"
        title={pendingDeleteGroup() ? t("training.practice.deleteGroupTitle", { name: pendingDeleteGroup()! }) : ""}
        description={t("training.practice.deleteGroupDesc")}
        onConfirm={() => {
          const name = pendingDeleteGroup();
          dismissDeleteGroupModal();
          if (!name) return;
          const err = editGroups({ op: "delete", name });
          if (err) showErrorToast(err);
          else if (scopeMatches({ kind: "custom", name })) sidebarScope.set({ kind: "all" });
        }}
      />
      <ConfirmDeleteModal
        open={!props.readOnly && Boolean(pendingRemoveKeys()?.length)}
        onClose={dismissRemoveKeysModal}
        testID="practice-remove-confirm-modal"
        confirmTestID="practice-remove-confirm-btn"
        cancelTestID="practice-remove-confirm-cancel"
        title={(() => {
          const count = pendingRemoveKeys()?.length ?? 0;
          return count === 1
            ? t("training.practice.removeTitleOne", { count })
            : t("training.practice.removeTitle", { count });
        })()}
        description={t("training.practice.removeDesc")}
        onConfirm={() => {
          const keys = pendingRemoveKeys();
          dismissRemoveKeysModal();
          if (!keys || keys.length === 0) return;
          props.onSetStatusMany(keys.map((key) => ({ key, status: "clear" as const })));
          clearSelection();
        }}
      />
    </View>
  );
}

/** What opening a 做题 row in the workbench needs (Phase 11C). */
export interface BenchOpenRequest {
  /** URL, `<platform>:<key>` or `vp:<contest>/<label>`. */
  target: string;
  title?: string;
  url?: string;
  /** The row's 做题 key: the practice window's status menu writes there. */
  markKey: string;
  /** It is being upsolved (a VP or contest group): 「已补」 comes first. */
  upsolve: boolean;
}

/** What 「加入做题」 needs from a row in 提交 / 题单 / 技能树. */
export interface PracticeAddRequest {
  url?: string | null;
  platform?: string | null;
  problemKey?: string | null;
  title?: string | null;
}

/**
 * 「加入做题」 (Phase 10 §2.2): records the problem as 待补 unless it already has a status, then
 * confirms with a toast. Returns whether it was saved.
 */
export function addToPractice(
  req: PracticeAddRequest,
  submit?: (req: ManualLogRequestJs) => { ok: boolean; error?: string | null },
): boolean {
  const payload: ManualLogRequestJs = { status: "todo", keepExisting: true };
  if (req.url) payload.url = req.url;
  if (req.platform) payload.platform = req.platform;
  if (req.problemKey) payload.problemKey = req.problemKey;
  if (req.title) payload.title = req.title;
  const res = (submit ?? ((r: ManualLogRequestJs) => preview.trainingLogRecord(r)))(payload);
  if (!res.ok) {
    showErrorToast(res, { fallbackKey: "training.practice.saveFailed" });
    return false;
  }
  showToast({ tone: "success", text: t("training.practice.addedToast") });
  return true;
}

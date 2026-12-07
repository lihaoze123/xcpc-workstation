// 训练 → 做题 → 题目 (Phase 10 §2.3; Phase 11C 2026-12-07 状态管理): one full-width column of groups.
// - A status filter on top: 待做 (default; 待补 + 尝试中), 已完成 (已过 + 已补), 全部.
// - Groups by source, as peers: each VP'd round, each contest (imported, received whole from the
//   browser, or two or more loose problems of one Codeforces / AtCoder round), each sheet, each
//   platform, and 「其他」 (titles typed by hand). The running VP on top, the rest by latest
//   activity; a group shows only the rows the filter keeps (Phase 11C 第五轮批 3, practiceGroups.ts).
// - A collapsible sidebar on the left (the library's): 「全部」 and the user's own groups; one
//   picked shows only its problems, still in their sections.
// - Multi-select like the library: a checkbox on hover, Ctrl / Shift + click; with anything
//   selected a press toggles instead of opening, and a floating bar changes the status, moves
//   to a group or removes from 做题. Esc clears.
// - Rows (40pt): label, title, platform, rating,
//   status pill. No algorithm tags (spoilers). Pressing a row opens it in the practice window
//   (creating its folder on first use); hovering shows 「在编辑器里打开」, 「打开题目网页」,
//   「笔记」 and, on VP problems, 「改链接」. The pill opens the four statuses and 「移出」. A row's note count and a
//   round's 「复盘笔记 N」 open 笔记 on the notes about it (Phase 10 §4.4).

import { computed, effect, keymap, Scroll, signal, Text, View, type JSX, type ViewRef } from "nsh";
import { Menu as DesktopMenu } from "nsh/desktop";
import { Input } from "nsh/base";
import { Preview } from "xcpc-workstation/native";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { formatClockHms, formatContestDate, vpRemainingSeconds } from "../info/infoLogic";
import { isPodiumMedal, medalAccentStyle, medalLabel } from "../info/StandingsTable";
import { Btn, FieldLabel, FOCUS_RING, IconBtn, RatingBadge, Segmented, tip, TruncText } from "../kit";
import { EmptyState, FilterEmpty, SectionEmpty, SidebarToggle } from "../layout";
import { TriCheckbox } from "../library/cells";
import { GroupSidebar } from "../library/GroupSidebar";
import type { SidebarGroupSelection } from "../logic";
import { AppMenu, type MenuEntry } from "../Menu";
import { DialogHeader, Modal } from "../Modal";
import { noteCount } from "../notes/notesBridge";
import { notesEnabled, openNotes, preview, setSidebarOpen, sidebarOpen } from "../store";
import { showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, RADIUS, ROW, SPACE, TOOLBAR, TYPE } from "../tokens";
import { isEn } from "./locale";
import {
  isPracticeDone,
  platformDisplayName,
  practiceMatches,
  type BindContestReport,
  type PracticeBoardProblem,
  type PracticeContestGroup,
  type PracticeLogItem,
  type PracticeStatus,
  type PracticeView,
  type PracticeVpGroup,
} from "./types";
import { groupLoose, sourceGroups as collectSources, type SourceGroup } from "./practiceGroups";
import { GroupNameModal, PracticeBatchBar } from "./PracticeGroupsUi";
import { runningVpRemaining, runningVpSession } from "./vpSessionStore";

type SetStatus = (key: string, status: PracticeStatus | "clear") => void;
type BindResult = { ok: boolean; error?: string | null; reportJson?: string | null };

const STATUS_ORDER: readonly Exclude<PracticeStatus, "none">[] = ["todo", "attempted", "ac", "upsolved"];

export function practiceStatusLabel(status: PracticeStatus): string {
  return status === "none" ? t("training.practice.status.todo") : t(`training.practice.status.${status}`);
}

function statusPillClass(status: PracticeStatus): { bg: string; fg: string } {
  switch (status) {
    case "ac":
    case "upsolved":
      return { bg: "bg-chart-2/15", fg: "text-chart-2" };
    case "attempted":
      return { bg: "bg-chart-4/15", fg: "text-chart-4" };
    default:
      return { bg: "bg-muted", fg: "text-secondary-foreground" };
  }
}

function openExternal(url: string | null | undefined) {
  if (!url) return;
  const res = Preview.openExternalUrl(url);
  if (!res.ok && res.error) showToast({ tone: "issues", text: res.error });
}

/** The status pill: a small menu of the four statuses plus 「移出」. */
function StatusPill(props: { status: PracticeStatus; readOnly: boolean; testID: string; onSet: (s: PracticeStatus | "clear") => void }) {
  const entries = computed<MenuEntry[]>(() => [
    ...STATUS_ORDER.map((s) => ({ id: s, label: t(`training.practice.status.${s}`), checked: props.status === s })),
    { separator: true as const, id: "sep" },
    { id: "clear", label: t("training.practice.remove"), icon: "x" as const },
  ]);
  const pill = (
    <View
      testID={props.testID}
      class={`${statusPillClass(props.status).bg} ${props.readOnly ? "" : FOCUS_RING}`}
      style={{ height: 20, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.xs, justifyContent: "center", flexShrink: 0 }} // token-exempt: compact status pill height
    >
      <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }} class={statusPillClass(props.status).fg}>
        {practiceStatusLabel(props.status)}
      </Text>
    </View>
  );
  return (
    <If when={!props.readOnly} else={pill}>
      {/* A press lands on the innermost view that hears presses: this wrapper takes the pill's,
          so it opens the menu only and never the row (which opens the practice window). */}
      <View onPress={() => {}}>
        <AppMenu entries={entries()} align="end" minWidth={140} onSelect={(id) => props.onSet(id as PracticeStatus | "clear")} trigger={pill} />
      </View>
    </If>
  );
}

/** One 40pt problem row. */
function PracticeRow(props: {
  testID: string;
  label: string;
  title?: string | null;
  platform?: string | null;
  rating?: number | null;
  difficultyLabel?: string | null;
  difficultyLabelEn?: string | null;
  difficultyColor?: string | null;
  status: PracticeStatus;
  url?: string | null;
  /** Weak trailing text (「来自 <题单名>」). */
  from?: string;
  libraryProblemId?: string | null;
  /** `problems:<key>`: the row's notes (count and 「笔记」). */
  noteKey?: string;
  readOnly: boolean;
  onSet: (s: PracticeStatus | "clear") => void;
  onEditLink?: () => void;
  onOpenLibrary?: (id: string) => void;
  /** Opens the row in the practice window; without it a press opens the page. */
  onOpen?: () => void;
  /** Opens the row in the external editor (and the practice window). */
  onOpenInEditor?: () => void;
  /** Multi-select: this row is selected / any row is. */
  selected?: boolean;
  anySelected?: boolean;
  /** A checkbox press, Ctrl / Shift + click, or any press while something is selected. */
  onSelect?: (opts: { shift: boolean }) => void;
  onContextMenu?: (x: number, y: number) => void;
}) {
  const done = () => isPracticeDone(props.status);
  const press = () => (props.onOpen ? props.onOpen : props.url ? () => openExternal(props.url) : undefined);
  const hovered = signal(false);
  const focusWithin = signal(false);
  const notes = () => (props.noteKey ? noteCount(props.noteKey) : 0);
  return (
    <View
      testID={props.testID}
      onFocusIn={() => focusWithin.set(true)}
      onFocusOut={() => focusWithin.set(false)}
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
      onPress={(e) => {
        const shift = e.modifiers.shift;
        const select = shift || e.modifiers.control || e.modifiers.platform || e.position.x <= SPACE[8] + 24 || props.anySelected;
        if (select && props.onSelect) props.onSelect({ shift });
        else press()?.();
      }}
      onContextMenu={props.onContextMenu ? (e) => props.onContextMenu?.(e.pagePosition.x, e.pagePosition.y) : undefined}
      class={`group ${props.selected ? "bg-accent" : "hover:bg-muted"} ${FOCUS_RING}`}
      style={{
        height: ROW.list,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[12],
        cursor: press() ? "pointer" : undefined,
        ...colorTransition(),
      }}
    >
      <If when={props.onSelect}>
        {/* The checkbox slot: shown on hover, when selected, or while anything is selected. */}
        <View style={{ width: 24, marginRight: -SPACE[4], alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
          <TriCheckbox testID={`${props.testID}-check`} state={props.selected ? "all" : "none"} visible={() => hovered() || Boolean(props.selected) || Boolean(props.anySelected)} />
        </View>
      </If>
      <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], width: 56, flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
        {props.label}
      </Text>
      <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
        <TruncText style={{ ...TYPE.body, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class={done() ? "text-muted-foreground" : "text-foreground"}>
          {props.title ?? ""}
        </TruncText>
        <If when={props.from}>
          <TruncText style={{ ...TYPE.caption, flexShrink: 2, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
            {t("training.practice.fromSheet", { name: props.from ?? "" })}
          </TruncText>
        </If>
      </View>

      {/* Hover actions */}
      <View class={focusWithin() ? "" : "opacity-0 group-hover:opacity-100"} style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0, ...colorTransition() }}>
        <If when={props.libraryProblemId && props.onOpenLibrary}>
          <Btn testID={`${props.testID}-library`} variant="ghost" size="sm" label={t("training.practice.openInAuthoring")} onPress={() => props.onOpenLibrary?.(props.libraryProblemId!)} />
        </If>
        <If when={props.onOpenInEditor}>
          <IconBtn testID={`${props.testID}-editor`} icon="squareCode" size="sm" tone="muted-foreground" tooltip={tip(t("bench.openEditor"))} onPress={() => props.onOpenInEditor?.()} />
        </If>
        <If when={props.onOpen && props.url}>
          <IconBtn testID={`${props.testID}-page`} icon="externalLink" size="sm" tone="muted-foreground" tooltip={tip(t("bench.openPage"))} onPress={() => openExternal(props.url)} />
        </If>
        <If when={!props.readOnly && props.onEditLink}>
          <IconBtn testID={`${props.testID}-link`} icon="link" size="sm" tone="muted-foreground" tooltip={tip(t("training.practice.editLink"))} onPress={() => props.onEditLink?.()} />
        </If>
        <If when={!props.readOnly && !done()}>
          <IconBtn testID={`${props.testID}-upsolve`} icon="check" size="sm" tone="muted-foreground" tooltip={tip(t("training.practice.markUpsolved"))} onPress={() => props.onSet("upsolved")} />
        </If>
        <If when={props.noteKey && notesEnabled()}>
          <IconBtn testID={`${props.testID}-notes`} icon="notebookPen" size="sm" tone="muted-foreground" tooltip={tip(t("notes.entry.empty"))} onPress={() => openNotes({ link: props.noteKey })} />
        </If>
      </View>

      {/* Note count: a fixed slot, empty at zero. */}
      <View style={{ width: 36, flexShrink: 0, alignItems: "flex-end" }}>
        <If when={notes() > 0}>
          <View
            testID={`${props.testID}-note-count`}
            onPress={() => openNotes({ link: props.noteKey })}
            tooltip={tip(t("notes.entry.count", { count: notes() }))}
            class={`hover:bg-accent ${FOCUS_RING}`}
            style={{ height: CONTROL.sm, paddingHorizontal: SPACE[4], borderRadius: RADIUS.xs, flexDirection: "row", alignItems: "center", gap: SPACE[2], ...colorTransition() }}
          >
            <Icon name="notebookPen" size="sm" tone="muted-foreground" />
            <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
              {String(notes())}
            </Text>
          </View>
        </If>
      </View>

      <Text style={{ ...TYPE.caption, width: 88, flexShrink: 0, textAlign: "right", numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
        {props.platform ? platformDisplayName(props.platform, isEn()) : ""}
      </Text>
      <View style={{ width: 56, flexShrink: 0, alignItems: "flex-end" }}>
        <If when={props.rating != null || Boolean(props.difficultyLabel)}>
          <RatingBadge
            tone="oj"
            rating={props.rating}
            platform={props.platform ?? undefined}
            label={props.difficultyLabel}
            labelEn={props.difficultyLabelEn}
            color={props.difficultyColor}
          />
        </If>
      </View>
      <View style={{ width: 64, flexShrink: 0, alignItems: "flex-end" }}>
        <StatusPill testID={`${props.testID}-status`} status={props.status} readOnly={props.readOnly} onSet={props.onSet} />
      </View>
    </View>
  );
}

/** A group's heading row: title on the left, facts and actions on the right. */
function GroupHeader(props: { testID: string; title: string; leading?: JSX.Element; meta?: JSX.Element; actions?: JSX.Element; collapsed?: boolean; onToggle?: () => void }) {
  return (
    <View
      testID={props.testID}
      onPress={props.onToggle}
      class={props.onToggle ? `hover:bg-muted ${FOCUS_RING}` : ""}
      style={{ height: CONTROL.lg, paddingLeft: SPACE[8], paddingRight: SPACE[4], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[12], ...colorTransition() }}
    >
      <If when={props.onToggle}>
        <Icon name={props.collapsed ? "chevronRight" : "chevronDown"} size="sm" tone="muted-foreground" />
      </If>
      {props.leading}
      <TruncText style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
        {props.title}
      </TruncText>
      <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>{props.meta}</View>
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>{props.actions}</View>
    </View>
  );
}

function progressText(done: number, total: number): string {
  return `${done}/${total}`;
}

/** The URL prompt for 「关联 OJ 比赛」 and 「改链接」. */
function BindUrlModal(props: {
  target: { kind: "contest" | "problem"; contestId: string; label?: string; current: string } | null;
  onClose: () => void;
  onSubmit: (url: string) => BindResult;
}) {
  const value = signal("");
  const error = signal("");
  effect(() => {
    const target = props.target;
    if (target) {
      value.set(target.current);
      error.set("");
    }
  });
  const submit = () => {
    const res = props.onSubmit(value().trim());
    if (!res.ok) {
      error.set(res.error || t("training.practice.bindFailed"));
      return;
    }
    props.onClose();
  };
  const isContest = () => props.target?.kind === "contest";
  return (
    <Modal open={Boolean(props.target)} onClose={props.onClose} width={480} testID="practice-bind-modal">
      <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
        <DialogHeader
          icon="link"
          title={isContest() ? t("training.practice.bindContest") : t("training.practice.editLinkOf", { label: props.target?.label ?? "" })}
          description={isContest() ? t("training.practice.bindContestDesc") : t("training.practice.editLinkDesc")}
        />
        <View style={{ gap: SPACE[6] }}>
          <FieldLabel label={t("training.practice.urlLabel")} />
          <View
            class="bg-background border border-border focus-within:border-input"
            style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], justifyContent: "center" }}
          >
            <Input
              testID="practice-bind-input"
              class="bg-transparent text-foreground placeholder:text-muted-foreground"
              style={{ height: CONTROL.sm, fontSize: FONT_SIZE.caption }}
              value={value()}
              placeholder="https://…"
              autoFocus
              autoCapitalize="none"
              autoCorrect={false}
              onChange={(e) => {
                value.set(e.value);
                error.set("");
              }}
              onSubmit={submit}
            />
          </View>
          <If when={error()}>
            <Text testID="practice-bind-error" style={{ fontSize: FONT_SIZE.caption }} class="text-destructive">
              {error()}
            </Text>
          </If>
        </View>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], paddingTop: SPACE[4] }}>
          <If when={props.target?.current}>
            <Btn testID="practice-bind-clear" variant="ghost" size="lg" label={t("training.practice.unbind")} onPress={() => {
              value.set("");
              submit();
            }} />
          </If>
          <View style={{ flex: 1 }} />
          <Btn testID="practice-bind-cancel" variant="ghost" size="lg" label={t("common.cancel")} onPress={props.onClose} />
          <Btn testID="practice-bind-save" variant="primary" size="lg" label={t("training.manualLog.save")} disabled={!value().trim()} onPress={submit} />
        </View>
      </View>
    </Modal>
  );
}

type Group =
  | { kind: "vp"; id: string; updated_at: number; g: PracticeVpGroup }
  | { kind: "contest"; id: string; updated_at: number; c: PracticeContestGroup }
  | { kind: "source"; id: string; updated_at: number; s: SourceGroup };

/** A quiet `⋯` trigger for group headers. */
function GroupMoreTrigger(props: { testID: string }) {
  return (
    <View
      testID={props.testID}
      class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={{ width: CONTROL.sm, height: CONTROL.sm, borderRadius: RADIUS.xs, alignItems: "center", justifyContent: "center", ...colorTransition() }}
    >
      <Icon name="ellipsis" size="sm" tone="muted-foreground" />
    </View>
  );
}

export function PracticeTab(props: {
  data: PracticeView | undefined;
  query: string;
  readOnly: boolean;
  /** The sheet a loose problem was added from, by its key. */
  sheetOf?: (key: string) => string | undefined;
  /** A group to scroll to (from a board VP record). */
  focus?: { contestId: string; seq: number };
  onSetStatus: SetStatus;
  /** Several status changes at once (「移出剩余未补的题」). */
  onSetStatusMany: (changes: readonly { key: string; status: PracticeStatus | "clear" }[]) => void;
  onOpenVp: (sessionId: string) => void;
  onOpenLibrary: (problemId: string) => void;
  onAdd: () => void;
  onBrowseBoards: () => void;
  onClearQuery: () => void;
  onChanged: () => void;
  bindContest?: (contestId: string, url: string) => BindResult;
  bindProblem?: (contestId: string, label: string, url: string) => BindResult;
  /** Opens a row in the practice window (Phase 11C). */
  onOpenBench?: (req: BenchOpenRequest) => void;
  /** Opens a row in the external editor and the practice window. */
  onOpenInEditor?: (req: BenchOpenRequest) => void;
  /** Test seam for `trainingPracticeGroupsEdit`. */
  editGroups?: (reqJson: string) => { ok: boolean; reportJson?: string | null; error?: string | null; code?: string | null };
}) {
  /** The status filter (Phase 11C): 待做 (default) / 已完成 / 全部. */
  const filter = signal<PracticeFilter>("todo");
  const expanded = signal<ReadonlySet<string>>(new Set());
  const inContestAcOpen = signal<ReadonlySet<string>>(new Set());
  const showRemoved = signal<ReadonlySet<string>>(new Set());
  const bindTarget = signal<{ kind: "contest" | "problem"; contestId: string; label?: string; current: string } | null>(null);
  const groupRefs = new Map<string, ViewRef>();
  const searching = () => Boolean(props.query.trim());

  // ── Custom groups (sidebar) ─────────────────────────────────────────────────
  const selection = signal<SidebarGroupSelection>({ kind: "all" });
  const customGroups = computed(() => props.data?.custom_groups ?? []);
  const groupNames = computed(() => customGroups().map((g) => g.name));
  /** The picked group's keys (lowercase), or nothing for 「全部」. */
  const pickedKeys = computed(() => {
    const sel = selection();
    if (sel.kind !== "named") return undefined;
    return new Set(customGroups().find((g) => g.name === sel.name)?.keys ?? []);
  });
  const named = () => pickedKeys() !== undefined;
  const inPicked = (key: string) => pickedKeys()?.has(key.toLowerCase()) ?? true;
  const groupOfKey = computed(() => {
    const m = new Map<string, string>();
    for (const g of customGroups()) for (const k of g.keys) m.set(k, g.name);
    return m;
  });
  // A picked group deleted elsewhere falls back to 「全部」.
  effect(() => {
    const sel = selection();
    if (sel.kind === "named" && props.data && !groupNames().includes(sel.name)) selection.set({ kind: "all" });
  });

  const vpGroups = computed(() => props.data?.vp_groups ?? []);
  /** Imported contests plus the loose problems of one round (practiceGroups.ts). */
  const grouping = computed(() =>
    groupLoose({
      items: [...(props.data?.loose ?? []), ...(props.data?.done ?? [])],
      contestGroups: props.data?.contest_groups ?? [],
      derived: props.data?.derived_contests ?? {},
      sheetOf: props.sheetOf ?? (() => undefined),
      platformTitle: (p) => platformDisplayName(p, isEn()),
      otherTitle: t("training.practice.other"),
    }),
  );
  const contestGroups = computed(() => grouping().contests);
  const isFinished = (g: PracticeVpGroup) => !g.active && g.done >= g.total;
  const isContestFinished = (c: PracticeContestGroup) => c.total > 0 && c.done >= c.total;
  const groupMatches = (g: PracticeVpGroup) => practiceMatches(props.query, g.title, g.short_title);
  const problemMatches = (g: PracticeVpGroup, p: PracticeBoardProblem) =>
    groupMatches(g) || practiceMatches(props.query, p.label, p.title, p.problem_key);
  const contestMatches = (c: PracticeContestGroup) => practiceMatches(props.query, c.title, c.platform, c.contest_id);
  const todo = () => filter() === "todo";
  /** Whether the filter keeps a row with `status`. */
  const keeps = (status: PracticeStatus) => filter() === "all" || (filter() === "done") === isPracticeDone(status);
  /** 待做: open rows only. 已完成 / 全部: the kept rows, solved-in-contest ones included. */
  const visibleProblems = (g: PracticeVpGroup) =>
    todo()
      ? g.problems.filter((p) => !isPracticeDone(p.status) && problemMatches(g, p) && inPicked(p.key))
      : [...g.problems, ...(g.in_contest_ac ?? [])].filter((p) => keeps(p.status) && problemMatches(g, p) && inPicked(p.key));
  const visibleInContestAc = (g: PracticeVpGroup) =>
    (g.in_contest_ac ?? []).filter((p) => problemMatches(g, p) && inPicked(p.key));
  const visibleRemoved = (g: PracticeVpGroup) =>
    showRemoved().has(g.contest_id) ? g.removed.filter((p) => problemMatches(g, p)) : [];
  const itemMatches = (it: PracticeLogItem) => practiceMatches(props.query, it.title, it.problem_key, props.sheetOf?.(it.key));
  const visibleContestProblems = (c: PracticeContestGroup) =>
    c.problems.filter((it) => keeps(it.status) && (contestMatches(c) || itemMatches(it)) && inPicked(it.key));
  const sourceGroups = computed(() => {
    const items = filter() === "todo" ? (props.data?.loose ?? []) : filter() === "done" ? (props.data?.done ?? []) : [...(props.data?.loose ?? []), ...(props.data?.done ?? [])];
    return collectSources(items.filter((it) => itemMatches(it) && inPicked(it.key)), grouping().sourceOf);
  });
  /** Active VP first, then every round, official contest, or source by latest activity; groups without kept rows drop out. */
  const openGroups = computed<Group[]>(() => {
    const out: Group[] = [];
    for (const g of vpGroups()) {
      if (todo() && isFinished(g)) continue;
      const empty = visibleProblems(g).length === 0 && (!todo() || visibleInContestAc(g).length === 0);
      if (empty && (named() || (!(todo() && g.active) && (searching() || !todo())))) continue;
      out.push({ kind: "vp", id: g.contest_id, updated_at: g.updated_at, g });
    }
    for (const c of contestGroups()) {
      if (todo() && isContestFinished(c)) continue;
      if ((searching() || !todo() || named()) && visibleContestProblems(c).length === 0) continue;
      out.push({ kind: "contest", id: c.key, updated_at: c.updated_at, c });
    }
    for (const s of sourceGroups()) out.push({ kind: "source", id: s.id, updated_at: s.updated_at, s });
    const rank = (x: Group) => (x.kind === "vp" && x.g.active ? 1 : 0);
    return out.sort((a, b) => rank(b) - rank(a) || b.updated_at - a.updated_at);
  });
  const isEmpty = computed(() => {
    const d = props.data;
    return !d || (d.vp_groups.length === 0 && (d.contest_groups?.length ?? 0) === 0 && d.loose.length === 0 && d.done.length === 0);
  });
  const noMatches = computed(() => openGroups().length === 0);

  /** Every problem key in 做题 once, for the sidebar's counts. */
  const allKeys = computed(() => {
    const d = props.data;
    const keys = new Set<string>();
    if (!d) return keys;
    for (const g of d.vp_groups) for (const p of [...g.problems, ...(g.in_contest_ac ?? [])]) keys.add(p.key.toLowerCase());
    for (const c of d.contest_groups ?? []) for (const p of c.problems) keys.add(p.key.toLowerCase());
    for (const it of [...d.loose, ...d.done]) keys.add(it.key.toLowerCase());
    return keys;
  });
  const sidebarGroups = computed(() => customGroups().map((g) => ({ name: g.name, count: g.keys.filter((k) => allKeys().has(k)).length })));

  // ── Multi-select ───────────────────────────────────────────────────────────
  const selected = signal<ReadonlySet<string>>(new Set());
  let anchor: string | undefined;
  /** Visible rows top to bottom, for Shift ranges and for dropping hidden selections. */
  const orderedKeys = computed(() => {
    const out: string[] = [];
    for (const g of openGroups()) {
      if (g.kind === "vp") {
        out.push(...visibleProblems(g.g).map((p) => p.key));
        if (todo() && inContestAcOpen().has(g.g.contest_id)) out.push(...visibleInContestAc(g.g).map((p) => p.key));
      } else if (g.kind === "contest") out.push(...visibleContestProblems(g.c).map((p) => p.key));
      else out.push(...g.s.items.map((it) => it.key));
    }
    return out;
  });
  effect(() => {
    const visible = new Set(orderedKeys());
    const cur = selected();
    if ([...cur].some((k) => !visible.has(k))) selected.set(new Set([...cur].filter((k) => visible.has(k))));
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
  keymap.bind({ escape: () => selected().size > 0 && clearSelection() });

  // ── Group edits ────────────────────────────────────────────────────────────
  /** The name prompt: `""` new, a name to rename, `undefined` closed; `pendingMove` joins a new group. */
  const nameTarget = signal<string | undefined>(undefined);
  let pendingMove: string[] = [];
  const editGroups = (req: Record<string, unknown>): string | undefined => {
    const res = (props.editGroups ?? ((json: string) => preview.trainingPracticeGroupsEdit(json)))(JSON.stringify(req));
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
    const err = editGroups({ op: "move", keys, name: target });
    if (err) showToast({ tone: "issues", text: err });
    else {
      showToast({ tone: "success", text: target ? t("training.practice.movedToGroup", { name: target, count: keys.length }) : t("training.practice.leftGroup", { count: keys.length }) });
      clearSelection();
    }
  };
  const submitName = (name: string): string | undefined => {
    const old = nameTarget();
    if (old) {
      const err = name === old ? undefined : editGroups({ op: "rename", name: old, to: name });
      if (!err && selection().kind === "named") selection.set({ kind: "named", name });
      return err;
    }
    const err = editGroups({ op: "create", name });
    if (err) return err;
    if (pendingMove.length > 0) {
      const keys = pendingMove;
      pendingMove = [];
      moveKeys(keys, name);
    }
    return undefined;
  };
  /** Right-click on a row: move it (or the selection it is part of) to a group. */
  const rowMenu = (key: string, x: number, y: number) => {
    if (props.readOnly) return;
    const keys = selected().has(key) ? [...selected()] : [key];
    const current = keys.length === 1 ? groupOfKey().get(key.toLowerCase()) : undefined;
    void DesktopMenu.popup(
      [
        {
          label: t("library.batch.moveToGroup"),
          submenu: [
            ...groupNames().map((name) => ({ label: name, checked: current === name, onSelect: () => moveKeys(keys, name) })),
            ...(groupNames().length > 0 ? [{ type: "separator" as const }] : []),
            { label: t("training.practice.newGroupAndMove"), onSelect: () => moveKeys(keys, "__new__") },
            { label: t("training.practice.leaveGroup"), disabled: keys.every((k) => !groupOfKey().has(k.toLowerCase())), onSelect: () => moveKeys(keys, null) },
          ],
        },
      ],
      { x, y },
    );
  };

  const toggleIn = (sig: typeof expanded, id: string) => {
    const next = new Set(sig());
    if (next.has(id)) next.delete(id);
    else next.add(id);
    sig.set(next);
  };

  let lastFocusSeq = 0;
  effect(() => {
    const focus = props.focus;
    if (!focus || focus.seq === lastFocusSeq || !props.data) return;
    lastFocusSeq = focus.seq;
    const g = vpGroups().find((x) => x.contest_id === focus.contestId);
    if (!g) return;
    if (isFinished(g) && !expanded().has(g.contest_id)) toggleIn(expanded, g.contest_id);
    groupRefs.get(g.contest_id)?.reveal({ vertical: "start", animated: false });
  });

  const bind = (url: string): BindResult => {
    const target = bindTarget();
    if (!target) return { ok: true };
    const res =
      target.kind === "contest"
        ? (props.bindContest ?? ((c, u) => preview.trainingBindContest(c, u)))(target.contestId, url)
        : (props.bindProblem ?? ((c, l, u) => preview.trainingBindProblem(c, l, u)))(target.contestId, target.label ?? "", url);
    if (res.ok) {
      if (target.kind === "contest" && url.trim() && res.reportJson) {
        try {
          const report = JSON.parse(res.reportJson) as BindContestReport;
          if (report.total > 0) {
            showToast({
              tone: report.matched >= report.total ? "success" : "info",
              text:
                report.matched >= report.total
                  ? t("training.practice.bindContestMatchedAll", { matched: report.matched, total: report.total })
                  : t("training.practice.bindContestMatchedPartial", { matched: report.matched, total: report.total }),
            });
          }
        } catch {
          // Ignore malformed report JSON in tests.
        }
      }
      props.onChanged();
    }
    return res;
  };

  const GroupMeta = (q: { g: PracticeVpGroup }) => (
    <>
      <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
        {formatContestDate(q.g.session.started_at)}
      </Text>
      <If when={isPodiumMedal(q.g.final_medal)} else={
        <If when={q.g.final_rank != null}>
          <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
            {`#${q.g.final_rank}`}
          </Text>
        </If>
      }>
        <Text style={{ ...TYPE.caption, color: medalAccentStyle(q.g.final_medal)?.fg, flexShrink: 0, numberOfLines: 1 }}>{medalLabel(q.g.final_medal)}</Text>
      </If>
      <Text testID={`practice-group-progress-${q.g.contest_id}`} style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
        {t("training.practice.progress", { progress: progressText(q.g.done, q.g.total) })}
      </Text>
    </>
  );

  const GroupActions = (q: { g: PracticeVpGroup }) => {
    const openKeys = () => q.g.problems.filter((p) => !isPracticeDone(p.status)).map((p) => p.key);
    const entries = computed<MenuEntry[]>(() => [
      { id: "bind", label: q.g.binding_url ? t("training.practice.editBinding") : t("training.practice.bindContest"), icon: "link" as const, disabled: props.readOnly },
      { id: "removeRest", label: t("training.practice.removeRest"), icon: "x" as const, disabled: props.readOnly || openKeys().length === 0 },
      ...(q.g.removed.length > 0
        ? [{ id: "showRemoved", label: t("training.practice.showRemoved"), checked: showRemoved().has(q.g.contest_id), note: String(q.g.removed.length) }]
        : []),
    ]);
    return (
      <>
        <Btn testID={`practice-group-standings-${q.g.contest_id}`} variant="ghost" size="sm" label={t("training.practice.standings")} onPress={() => props.onOpenVp(q.g.session.id)} />
        <If when={notesEnabled()}>
          <Btn
            testID={`practice-group-notes-${q.g.contest_id}`}
            variant="ghost"
            size="sm"
            label={noteCount(`contest:${q.g.contest_id}`) > 0 ? t("notes.entry.review", { count: noteCount(`contest:${q.g.contest_id}`) }) : t("notes.entry.reviewEmpty")}
            onPress={() => openNotes({ link: `contest:${q.g.contest_id}` })}
          />
        </If>
        <AppMenu
          entries={entries()}
          align="end"
          minWidth={200}
          onSelect={(id) => {
            if (id === "bind") bindTarget.set({ kind: "contest", contestId: q.g.contest_id, current: q.g.binding_url ?? "" });
            else if (id === "removeRest") props.onSetStatusMany(openKeys().map((key) => ({ key, status: "clear" as const })));
            else if (id === "showRemoved") toggleIn(showRemoved, q.g.contest_id);
          }}
          trigger={<GroupMoreTrigger testID={`practice-group-more-${q.g.contest_id}`} />}
        />
      </>
    );
  };

  const boardRequest = (g: PracticeVpGroup, p: PracticeBoardProblem): BenchOpenRequest => ({
    target: `vp:${g.contest_id}/${p.label}`,
    title: p.title ?? undefined,
    url: p.url ?? undefined,
    markKey: p.key,
    upsolve: true,
  });
  const looseRequest = (it: PracticeLogItem): BenchOpenRequest => ({
    target: it.url || `${it.platform}:${it.problem_key}`,
    title: it.title ?? undefined,
    url: it.url ?? undefined,
    markKey: it.key,
    upsolve: Boolean(it.contest_id),
  });

  const BoardRow = (q: { g: PracticeVpGroup; p: PracticeBoardProblem }) => (
    <PracticeRow
      testID={`practice-row-${q.g.contest_id}-${q.p.label}`}
      label={q.p.label}
      title={q.p.title ?? null}
      platform={q.p.platform}
      rating={q.p.rating ?? null}
      difficultyLabel={q.p.difficulty_label}
      difficultyLabelEn={q.p.difficulty_label_en}
      difficultyColor={q.p.difficulty_color}
      status={q.p.status}
      url={q.p.url}
      noteKey={`problems:${q.p.key}`}
      readOnly={props.readOnly}
      onSet={(s) => props.onSetStatus(q.p.key, s)}
      onEditLink={() => bindTarget.set({ kind: "problem", contestId: q.g.contest_id, label: q.p.label, current: q.p.manual_binding ? (q.p.url ?? "") : "" })}
      onOpen={props.onOpenBench ? () => props.onOpenBench?.(boardRequest(q.g, q.p)) : undefined}
      onOpenInEditor={props.onOpenInEditor ? () => props.onOpenInEditor?.(boardRequest(q.g, q.p)) : undefined}
      selected={selected().has(q.p.key)}
      anySelected={selected().size > 0}
      onSelect={props.readOnly ? undefined : (opts) => selectRow(q.p.key, opts)}
      onContextMenu={props.readOnly ? undefined : (x, y) => rowMenu(q.p.key, x, y)}
    />
  );

  /** A removed VP problem: weak, with 「恢复」 writing back what the VP runs say. */
  const RemovedRow = (q: { g: PracticeVpGroup; p: PracticeBoardProblem }) => (
    <View
      testID={`practice-removed-${q.g.contest_id}-${q.p.label}`}
      style={{ height: ROW.list, paddingLeft: SPACE[8], paddingRight: SPACE[8], flexDirection: "row", alignItems: "center", gap: SPACE[12] }}
    >
      <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], width: 56, flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
        {q.p.label}
      </Text>
      <Text style={{ ...TYPE.caption, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
        {t("training.practice.removed")}
      </Text>
      <If when={!props.readOnly}>
        <Btn testID={`practice-restore-${q.g.contest_id}-${q.p.label}`} variant="ghost" size="sm" label={t("training.practice.restore")} onPress={() => props.onSetStatus(q.p.key, q.p.vp_status)} />
      </If>
    </View>
  );

  const LooseRow = (q: { it: PracticeLogItem; inSheet?: boolean }) => (
    <PracticeRow
      testID={`practice-item-${q.it.key}`}
      label={q.it.problem_key}
      title={q.it.title}
      platform={q.it.platform === "local" ? null : q.it.platform}
      rating={q.it.rating}
      status={q.it.status}
      url={q.it.url}
      from={q.inSheet ? undefined : props.sheetOf?.(q.it.key)}
      libraryProblemId={q.it.library_problem_id}
      noteKey={`problems:${q.it.key}`}
      readOnly={props.readOnly}
      onSet={(s) => props.onSetStatus(q.it.key, s)}
      onOpenLibrary={props.onOpenLibrary}
      onOpen={props.onOpenBench ? () => props.onOpenBench?.(looseRequest(q.it)) : undefined}
      onOpenInEditor={props.onOpenInEditor ? () => props.onOpenInEditor?.(looseRequest(q.it)) : undefined}
      selected={selected().has(q.it.key)}
      anySelected={selected().size > 0}
      onSelect={props.readOnly ? undefined : (opts) => selectRow(q.it.key, opts)}
      onContextMenu={props.readOnly ? undefined : (x, y) => rowMenu(q.it.key, x, y)}
    />
  );

  const VpGroup = (q: { g: PracticeVpGroup }) => {
    const collapsed = () => false;
    const acList = () => visibleInContestAc(q.g);
    const acExpanded = () =>
      inContestAcOpen().has(q.g.contest_id) || (searching() && acList().length > 0 && visibleProblems(q.g).length === 0);
    const liveRemaining = () =>
      runningVpSession()?.id === q.g.session.id
        ? runningVpRemaining()
        : vpRemainingSeconds(q.g.session.elapsed_seconds, q.g.duration_seconds);
    return (
      <View
        testID={`practice-group-${q.g.contest_id}`}
        ref={(r: ViewRef) => groupRefs.set(q.g.contest_id, r)}
        style={{ gap: SPACE[2] }}
      >
        <If when={q.g.active}>
          <View
            testID={`practice-continue-vp-${q.g.contest_id}`}
            class={`hover:bg-muted ${FOCUS_RING}`}
            onPress={() => props.onOpenVp(q.g.session.id)}
            style={{ height: CONTROL.lg, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
          >
            <Icon name="play" size="sm" tone="primary" />
            <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, flexShrink: 0, numberOfLines: 1 }} class="text-primary">
              {t("info.board.resumeVp")}
            </Text>
            <TruncText style={{ ...TYPE.body, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
              {q.g.short_title || q.g.title}
            </TruncText>
            <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
              {t("training.practice.remaining", { time: formatClockHms(liveRemaining()) })}
            </Text>
          </View>
        </If>
        <If when={!q.g.active}>
          <GroupHeader
            testID={`practice-group-header-${q.g.contest_id}`}
            title={q.g.short_title || q.g.title}
            meta={
              <If when={!collapsed()} else={
                <Text style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
                  {t("training.practice.allUpsolved")}
                </Text>
              }>
                <GroupMeta g={q.g} />
              </If>
            }
            actions={<If when={!collapsed()}><GroupActions g={q.g} /></If>}
            collapsed={collapsed()}
            onToggle={undefined}
          />
          <If when={!collapsed()}>
            <Each of={visibleProblems(q.g)} key={(p) => p.key}>
              {(p) => <BoardRow g={q.g} p={p()} />}
            </Each>
            <If when={todo() && acList().length > 0}>
              <View style={{ gap: SPACE[2] }}>
                <View
                  testID={`practice-in-contest-ac-toggle-${q.g.contest_id}`}
                  onPress={() => toggleIn(inContestAcOpen, q.g.contest_id)}
                  class={`hover:bg-muted ${FOCUS_RING}`}
                  style={{
                    height: CONTROL.md,
                    paddingLeft: SPACE[8],
                    paddingRight: SPACE[8],
                    borderRadius: RADIUS.sm,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[6],
                    ...colorTransition(),
                  }}
                >
                  <Icon name={acExpanded() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
                  <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
                    {t("training.practice.inContestAc", { count: acList().length })}
                  </Text>
                </View>
                <If when={acExpanded()}>
                  <Each of={acList()} key={(p) => p.key}>
                    {(p) => <BoardRow g={q.g} p={p()} />}
                  </Each>
                </If>
              </View>
            </If>
            <Each of={visibleRemoved(q.g)} key={(p) => p.key}>
              {(p) => <RemovedRow g={q.g} p={p()} />}
            </Each>
          </If>
        </If>
      </View>
    );
  };

  const ContestGroup = (q: { c: PracticeContestGroup }) => {
    const collapsed = () => false;
    const openKeys = () => q.c.problems.filter((p) => !isPracticeDone(p.status)).map((p) => p.key);
    const menuEntries = computed<MenuEntry[]>(() => [
      { id: "removeRest", label: t("training.practice.removeRest"), icon: "x" as const, disabled: props.readOnly || openKeys().length === 0 },
    ]);
    return (
      <View
        testID={`practice-contest-${q.c.key}`}
        ref={(r: ViewRef) => groupRefs.set(q.c.key, r)}
        style={{ gap: SPACE[2] }}
      >
        <GroupHeader
          testID={`practice-contest-header-${q.c.key}`}
          title={q.c.title}
          meta={
            <If
              when={!collapsed()}
              else={
                <Text style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
                  {t("training.practice.allUpsolved")}
                </Text>
              }
            >
              <Text style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
                {platformDisplayName(q.c.platform, isEn())}
              </Text>
              <Text testID={`practice-contest-progress-${q.c.key}`} style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
                {t("training.practice.progress", { progress: progressText(q.c.done, q.c.total) })}
              </Text>
            </If>
          }
          actions={
            <If when={!collapsed()}>
              <If when={notesEnabled()}>
                <Btn
                  testID={`practice-contest-notes-${q.c.key}`}
                  variant="ghost"
                  size="sm"
                  label={noteCount(q.c.key) > 0 ? t("notes.entry.review", { count: noteCount(q.c.key) }) : t("notes.entry.reviewEmpty")}
                  onPress={() => openNotes({ link: q.c.key })}
                />
              </If>
              <AppMenu
                entries={menuEntries()}
                align="end"
                minWidth={200}
                onSelect={(id) => {
                  if (id === "removeRest") props.onSetStatusMany(openKeys().map((key) => ({ key, status: "clear" as const })));
                }}
                trigger={<GroupMoreTrigger testID={`practice-contest-more-${q.c.key}`} />}
              />
            </If>
          }
          collapsed={collapsed()}
          onToggle={undefined}
        />
        <If when={!collapsed()}>
          <Each of={visibleContestProblems(q.c)} key={(it) => it.key}>
            {(it) => <LooseRow it={it()} inSheet />}
          </Each>
        </If>
      </View>
    );
  };

  const SourceGroupView = (q: { s: SourceGroup }) => (
    <View testID={`practice-source-${q.s.id}`} style={{ gap: SPACE[2] }}>
      <GroupHeader testID={`practice-source-header-${q.s.id}`} title={q.s.title} />
      <Each of={q.s.items} key={(it) => it.key}>
        {(it) => <LooseRow it={it()} inSheet />}
      </Each>
    </View>
  );

  return (
    <View testID="training-practice" style={{ flex: 1, minHeight: 0 }}>
      <If
        when={!isEmpty()}
        else={
          <EmptyState
            testID="practice-empty"
            inset={TOOLBAR}
            icon="flag"
            title={t("training.practice.emptyTitle")}
            hint={t("training.practice.emptyHint")}
            action={<Btn testID="practice-empty-add" variant="primary" icon="plus" label={t("training.practice.add")} disabled={props.readOnly} onPress={props.onAdd} />}
            secondary={<Btn testID="practice-empty-boards" variant="outline" label={t("training.practice.browseBoards")} onPress={props.onBrowseBoards} />}
          />
        }
      >
        <GroupSidebar
          open={sidebarOpen("practice")}
          testID="practice-group-sidebar"
          allLabel={t("training.practice.allProblems")}
          allIcon="flag"
          selection={selection()}
          onSelect={(sel) => {
            selection.set(sel);
            clearSelection();
          }}
          totalCount={allKeys().size}
          groups={sidebarGroups()}
          readOnly={props.readOnly}
          onNewGroup={() => {
            pendingMove = [];
            nameTarget.set("");
          }}
          onRenameGroup={(name) => nameTarget.set(name)}
          onDeleteGroup={(name) => {
            const err = editGroups({ op: "delete", name });
            if (err) showToast({ tone: "issues", text: err });
          }}
        >
          <View style={{ flex: 1, minWidth: 0, position: "relative" }}>
              <Scroll
                smoothWheel
                testID="training-practice-scroll"
                style={{ flex: 1, minHeight: 0 }}
                contentStyle={{ alignItems: "center", padding: SPACE[20], paddingTop: SPACE[16], paddingBottom: SPACE[48] }}
              >
                <View style={{ width: "100%", maxWidth: 1120, gap: SPACE[24] }}>
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], marginBottom: -SPACE[8] }}>
                    <SidebarToggle testID="practice-sidebar-toggle" open={sidebarOpen("practice")} onToggle={() => setSidebarOpen("practice", !sidebarOpen("practice"))} />
                    <Segmented
                      size="sm"
                      autoWidth
                      items={[
                        { value: "todo" as const, label: t("training.practice.filter.todo"), testID: "practice-filter-todo" },
                        { value: "done" as const, label: t("training.practice.filter.done"), testID: "practice-filter-done" },
                        { value: "all" as const, label: t("training.practice.filter.all"), testID: "practice-filter-all" },
                      ]}
                      value={filter()}
                      onChange={(v) => filter.set(v)}
                    />
                  </View>
                  <If when={noMatches()}>
                    <If
                      when={searching()}
                      else={
                        <SectionEmpty
                          message={named() && (pickedKeys()?.size ?? 0) === 0 ? t("training.practice.groupEmpty") : filter() === "done" ? t("training.practice.filter.doneEmpty") : t("training.practice.filter.todoEmpty")}
                        />
                      }
                    >
                      <FilterEmpty message={t("training.practice.noMatches")} onClear={props.onClearQuery} />
                    </If>
                  </If>

                  <Each of={openGroups()} key={(g) => `${g.kind}:${g.id}`}>
                    {(g) => (
                      <If
                        when={g().kind === "vp"}
                        else={
                          <If
                            when={g().kind === "contest"}
                            else={<SourceGroupView s={(g() as Extract<Group, { kind: "source" }>).s} />}
                          >
                            <ContestGroup c={(g() as Extract<Group, { kind: "contest" }>).c} />
                          </If>
                        }
                      >
                        <VpGroup g={(g() as Extract<Group, { kind: "vp" }>).g} />
                      </If>
                    )}
                  </Each>

                </View>
              </Scroll>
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
                onRemove={() => {
                  props.onSetStatusMany([...selected()].map((key) => ({ key, status: "clear" as const })));
                  clearSelection();
                }}
                onClear={clearSelection}
              />
            </If>
          </View>
        </GroupSidebar>
      </If>

      <BindUrlModal target={bindTarget()} onClose={() => bindTarget.set(null)} onSubmit={bind} />
      <GroupNameModal
        target={nameTarget()}
        onClose={() => {
          nameTarget.set(undefined);
          pendingMove = [];
        }}
        onSubmit={submitName}
      />
    </View>
  );
}

/** What opening a 做题 row in the workbench needs (Phase 11C). */
export type PracticeFilter = "todo" | "done" | "all";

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
  rating?: number | null;
}

/**
 * 「加入做题」 (Phase 10 §2.2): records the problem as 待补 unless it already has a status, then
 * confirms with a toast. Returns whether it was saved.
 */
export function addToPractice(req: PracticeAddRequest, submit?: (reqJson: string) => { ok: boolean; error?: string | null }): boolean {
  const payload: Record<string, unknown> = { status: "todo", keep_existing: true };
  if (req.url) payload.url = req.url;
  if (req.platform) payload.platform = req.platform;
  if (req.problemKey) payload.problem_key = req.problemKey;
  if (req.title) payload.title = req.title;
  if (req.rating != null) payload.rating = Math.round(req.rating);
  const res = (submit ?? ((json: string) => preview.trainingLogRecord(json)))(JSON.stringify(payload));
  if (!res.ok) {
    showToast({ tone: "issues", text: res.error || t("training.practice.saveFailed") });
    return false;
  }
  showToast({ tone: "success", text: t("training.practice.addedToast") });
  return true;
}

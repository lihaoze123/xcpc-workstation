// The board space (`docs/specs/info/board-vp.md` §2, Phase 9D §4.1): three full-width levels.
// - Browse: the sources' own tree. Types on a `SubTabs` row (search on its right), the current
//   type's seasons / provinces as sections, contests in 1–3 columns by window width (short name,
//   `MM-DD`, my VP status). A warmup is folded under its contest. Search spans every type and
//   labels sections 「类型 › 分节」. A running VP adds a 「继续 VP」 row on top.
// - Contest (`boardOpenContestId`): spoiler-free facts only, 「开始 VP」 (options beside it) and
//   「查看终榜」 side by side, then my VPs of it. Standings load only after 「查看终榜」.
// - Standings: the shared table; pressing a team opens its submission timeline in a right drawer.
// - A VP opens over 训练 → 做题 (Phase 10 §2.4); my VPs of a contest jump to its group there.
//   Only with 训练 hidden does a VP (`activeVpSessionId`) cover this space instead.
// Each deeper level stacks over the one below, which stays mounted (hidden) so going back keeps
// its scroll position; every level has only a 「←」 at its top left.

import { colorScheme, computed, effect, Scroll, signal, Text, untracked, View, type JSX } from "nsh";
import {
  Preview,
  type BoardContestSummaryJs,
  type BoardRowJs,
  type BoardRuleSetJs,
  type BoardStandingsJs,
  type TeamTimelineEntryJs,
  type VpSessionJs,
} from "xcpc-workstation/native";
import { locale, t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, DelayedSpinner, FOCUS_RING, IconBtn, SearchInput, Segmented, tip, TruncText } from "../kit";
import { DetailHeader, EmptyState, FilterEmpty, Toolbar } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { ConfirmDeleteModal } from "../Modal";
import { activeVpSessionId, boardFocusContestId, boardOpenContestId, infoRevision } from "./infoStore";
import { preview } from "../store/bridge";
import { hasWorkspace, info as workspaceInfo } from "../store/workspace";
import { focusPracticeContest, openVp as openVpSession, vpInTraining } from "../training/trainingRouteStore";
import { showErrorToast, showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, GUTTER, LINE_HEIGHT, RADIUS, SPACE, TOOLBAR, TYPE } from "../tokens";
import {
  BindUrlModal,
  type BindTarget,
  type ContestBindingPayload,
  type ParsedBindContestReport,
} from "../training/BindUrlModal";
import { openProblemInPractice } from "../training/openInPractice";
import type { PracticeBoardProblem } from "../training/types";
import { runningVpRemaining, runningVpSession } from "../training/vpSessionStore";
import {
  BOARD_FALLBACK_SECTION_UNDATED,
  BOARD_FALLBACK_TYPE_OTHER,
  boardShortName,
  boardTypeDisplay,
  filterBoardContests,
  formatContestDate,
  formatContestDuration,
  boardRowDate,
  formatRunTimestamp,
  formatVpRemainingHm,
  isVpFinished,
  resolveProblemLabels,
  vpRemainingSeconds,
  type BoardListEntry,
  type BoardSection,
  type BoardTypeTab,
} from "./infoLogic";
import { isPodiumMedal, medalAccentStyle, medalLabel, StandingsTable, standingsCellPalette } from "./StandingsTable";
import { VpView } from "./VpView";

const TIMELINE_DRAWER_W = 280;
const DETAIL_MAX_W = 640;
const SEARCH_W = 240;
/** A browse column is never narrower than this; at most three of them. */
const COLUMN_MIN_W = 280;
const MAX_COLUMNS = 3;
const COLUMN_GAP = SPACE[16];

/** Fills its parent (each level of the board stacks over the one below). */
const LAYER = { position: "absolute", top: 0, right: 0, bottom: 0, left: 0, flexDirection: "column" } as const;

/** Columns that fit `width` (the browse body's inner width). */
export function boardColumnCount(width: number): number {
  const inner = width - GUTTER * 2;
  return Math.max(1, Math.min(MAX_COLUMNS, Math.floor((inner + COLUMN_GAP) / (COLUMN_MIN_W + COLUMN_GAP))));
}

export type BoardPlayedFilter = "all" | "unplayed";

/** Filters board list entries by played status (`entrySessions(e).length === 0`, including paired warmups). */
export function filterBoardEntriesByPlayed(
  entries: readonly BoardListEntry[],
  sessions: readonly Pick<VpSessionJs, "contestId">[],
  filter: BoardPlayedFilter,
): BoardListEntry[] {
  if (filter !== "unplayed" || sessions.length === 0) return [...entries];
  const played = new Set(sessions.map((s) => s.contestId));
  return entries.filter((e) => !played.has(e.contest.id) && !(e.warmup && played.has(e.warmup.id)));
}

/** Filters board sections by played status while preserving section order and dropping empty sections. */
export function filterBoardSectionsByPlayed(
  sections: readonly BoardSection[],
  sessions: readonly Pick<VpSessionJs, "contestId">[],
  filter: BoardPlayedFilter,
): BoardSection[] {
  if (filter !== "unplayed" || sessions.length === 0) return [...sections];
  const out: BoardSection[] = [];
  for (const sec of sections) {
    const kept = filterBoardEntriesByPlayed(sec.entries, sessions, filter);
    if (kept.length > 0) out.push({ ...sec, entries: kept });
  }
  return out;
}

/** Fixed pixel width of one column in the browse grid (B17: keeps odd last rows aligned). */
export function boardColumnWidth(containerWidth: number, cols: number): number | undefined {
  if (containerWidth <= 0 || cols <= 0) return undefined;
  const inner = Math.max(0, containerWidth - (GUTTER - SPACE[8]) * 2);
  if (inner <= 0) return undefined;
  return Math.floor((inner - COLUMN_GAP * (cols - 1)) / cols);
}

function Fact(props: { label: string; children: JSX.Element }) {
  return (
    <View style={{ gap: SPACE[2] }}>
      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-secondary-foreground">
        {props.label}
      </Text>
      {props.children}
    </View>
  );
}

function sessionRemainingSeconds(s: VpSessionJs, durationSeconds?: number): number {
  if (runningVpSession()?.id === s.id) return runningVpRemaining();
  return vpRemainingSeconds(s.elapsedSeconds, durationSeconds ?? 18000);
}

function sessionSummary(s: VpSessionJs, durationSeconds?: number): string {
  if (!isVpFinished(s)) {
    return t("info.vp.clockRemaining", { remaining: formatVpRemainingHm(sessionRemainingSeconds(s, durationSeconds)) });
  }
  const parts = [
    t("info.vp.review.solvedCount", { count: s.solvedCount }),
    t("info.vp.review.penaltyValue", { penalty: s.penaltyMinutes }),
    s.finalRank != null ? `#${s.finalRank}` : "",
  ];
  return parts.filter(Boolean).join("  ");
}

export function BoardView(props: { active: boolean; onOpenSourceManager: () => void; onBrowsePacks: () => void }) {
  const tabs = signal<BoardTypeTab[]>([]);
  const sessions = signal<VpSessionJs[]>([]);

  const query = signal("");
  const typeTab = signal<string | null>(null);
  const playedFilter = signal<BoardPlayedFilter>("all");
  const columns = signal(1);
  const gridWidth = signal(0);
  const showWarmup = signal(false);
  const boundProblems = signal<Record<string, PracticeBoardProblem>>({});
  const boundContestUrl = signal<string | null>(null);
  const bindTarget = signal<BindTarget | null>(null);
  const sessionBindings = new Map<string, ContestBindingPayload>();
  const hoveredProblem = signal<string | null>(null);
  const canBindContest = computed(() => hasWorkspace() && !workspaceInfo().readOnly);

  const applyFreeze = signal(true);
  const ruleSet = signal<BoardRuleSetJs>("original");
  const starting = signal(false);
  const pendingDeleteSession = signal<VpSessionJs | null>(null);

  // Standings (only after 「查看终榜」)
  const standingsOpen = signal(false);
  const standings = signal<BoardStandingsJs | null>(null);
  const loadingStandings = signal(false);
  const standingsError = signal<string | null>(null);
  const teamQuery = signal("");
  const officialOnly = signal(true);
  const timelineTeam = signal<BoardRowJs | null>(null);
  const timelineEntries = signal<TeamTimelineEntryJs[]>([]);
  let standingsSeq = 0;
  let timelineSeq = 0;

  function loadDirectory() {
    const dirRes = preview.infoListBoardDirectory(null, null, null, null, false, 2000, 0);
    tabs.set(dirRes.ok ? dirRes.tabs : []);
    const sessionsRes = preview.infoListVpSessions(null, 200);
    sessions.set(sessionsRes.ok ? sessionsRes.sessions : []);
  }

  effect(() => {
    if (!props.active) return;
    void infoRevision();
    untracked(() => loadDirectory());
  });

  // ── Browse ─────────────────────────────────────────────────────────────────
  const displayTypeKey = (key: string): string =>
    key === BOARD_FALLBACK_TYPE_OTHER ? t("info.board.other") : key;
  const displaySectionLabel = (label: string | null | undefined): string | null =>
    label == null ? null : label === BOARD_FALLBACK_SECTION_UNDATED ? t("info.board.undated") : label;

  const entries = computed<BoardListEntry[]>(() =>
    tabs().flatMap((tab) => tab.sections.flatMap((sec) => sec.entries)),
  );
  const contests = computed<BoardContestSummaryJs[]>(() =>
    entries().flatMap((e) => (e.warmup ? [e.contest, e.warmup] : [e.contest])),
  );
  const contestGroupById = computed(() => {
    const map = new Map<string, { typeKey: string; sectionLabel: string | null }>();
    for (const tab of tabs()) {
      for (const sec of tab.sections) {
        for (const e of sec.entries) {
          const info = { typeKey: tab.key, sectionLabel: sec.label ?? null };
          map.set(e.contest.id, info);
          if (e.warmup) map.set(e.warmup.id, info);
        }
      }
    }
    return map;
  });
  const currentType = computed(() => {
    const want = typeTab();
    return tabs().find((tab) => tab.key === want)?.key ?? tabs()[0]?.key ?? null;
  });
  const searching = computed(() => query().trim().length > 0);
  const effectivePlayedFilter = computed<BoardPlayedFilter>(() => (sessions().length === 0 ? "all" : playedFilter()));
  const sections = computed<BoardSection[]>(() => {
    const q = query().trim();
    const filter = effectivePlayedFilter();
    const sess = sessions();
    if (!q) {
      const tabSections = tabs().find((tab) => tab.key === currentType())?.sections ?? [];
      return filterBoardSectionsByPlayed(tabSections, sess, filter);
    }
    const hits = new Set(filterBoardContests(contests(), { query: q }).map((c) => c.id));
    const matchedSections: BoardSection[] = [];
    for (const tab of tabs()) {
      for (const sec of tab.sections) {
        const kept = filterBoardEntriesByPlayed(
          sec.entries.filter((e) => hits.has(e.contest.id) || (e.warmup && hits.has(e.warmup.id))),
          sess,
          filter,
        );
        if (kept.length > 0) matchedSections.push({ ...sec, entries: kept });
      }
    }
    return matchedSections;
  });
  const sectionLabel = (sec: BoardSection): string | null => {
    const lbl = displaySectionLabel(sec.label);
    if (!searching()) return lbl;
    const typeLbl = displayTypeKey(sec.boardType);
    return lbl ? `${typeLbl} › ${lbl}` : typeLbl;
  };

  /** Sessions by contest id, newest first (the list comes newest first). */
  const sessionsByContest = computed(() => {
    const map = new Map<string, VpSessionJs[]>();
    for (const s of sessions()) {
      const list = map.get(s.contestId);
      if (list) list.push(s);
      else map.set(s.contestId, [s]);
    }
    return map;
  });
  const entrySessions = (e: BoardListEntry): VpSessionJs[] => [
    ...(sessionsByContest().get(e.contest.id) ?? []),
    ...(e.warmup ? (sessionsByContest().get(e.warmup.id) ?? []) : []),
  ];
  const runningSession = computed(() => sessions().find((s) => !isVpFinished(s)) ?? null);
  const contestDurationById = (contestId: string): number =>
    contests().find((c) => c.id === contestId)?.durationSeconds ?? 18000;

  // ── Contest page ───────────────────────────────────────────────────────────
  const openEntry = computed(() => {
    const id = boardOpenContestId();
    return id ? (entries().find((e) => e.contest.id === id) ?? null) : null;
  });
  const openContest = computed(() => {
    const e = openEntry();
    if (!e) return null;
    return showWarmup() && e.warmup ? e.warmup : e.contest;
  });
  const contestSessions = computed(() => {
    const c = openContest();
    return c ? (sessionsByContest().get(c.id) ?? []) : [];
  });
  const runningForOpen = computed(() => contestSessions().find((s) => !isVpFinished(s)) ?? null);

  /** Opens the page of the contest (or warmup) `id`; returns whether it is listed. */
  function openContestPage(id: string): boolean {
    const hit = entries().find((e) => e.contest.id === id || e.warmup?.id === id);
    if (!hit) return false;
    if (boardOpenContestId() !== hit.contest.id || showWarmup() !== (hit.warmup?.id === id)) closeStandings();
    boardOpenContestId.set(hit.contest.id);
    showWarmup.set(hit.warmup?.id === id);
    return true;
  }

  function closeContestPage() {
    closeStandings();
    boardOpenContestId.set(null);
    showWarmup.set(false);
  }

  /** Opens a VP in 训练 → 做题 (or here, leaving it on its contest's page, with 训练 hidden). */
  function openVp(s: VpSessionJs) {
    if (!vpInTraining()) {
      openContestPage(s.contestId);
      closeStandings();
    }
    openVpSession(s.id);
  }

  /** A VP record: the running one reopens, a finished one jumps to its group in 做题. */
  function openSession(s: VpSessionJs) {
    if (vpInTraining() && isVpFinished(s)) focusPracticeContest(s.contestId);
    else openVp(s);
  }

  // A fresh local import opens its page.
  effect(() => {
    const focus = boardFocusContestId();
    if (!focus) return;
    untracked(() => {
      if (!openContestPage(focus)) return;
      const c = openEntry()?.contest;
      if (c) {
        const grp = contestGroupById().get(c.id);
        if (grp) typeTab.set(grp.typeKey);
      }
      query.set("");
      boardFocusContestId.set(null);
    });
  });

  // The open contest left the index (its source was removed): back to browsing.
  effect(() => {
    if (boardOpenContestId() && contests().length > 0 && !openEntry()) {
      untracked(() => closeContestPage());
    }
  });

  let bindingRequestSeq = 0;

  function loadBoundContestData(cid: string | undefined, immediateReport?: ParsedBindContestReport | null) {
    const seq = ++bindingRequestSeq;
    if (!cid) {
      boundProblems.set({});
      boundContestUrl.set(null);
      return;
    }
    const applyBindingPayload = (payload: ContestBindingPayload | null | undefined) => {
      if (!payload) {
        boundProblems.set({});
        boundContestUrl.set(null);
        return;
      }
      const map: Record<string, PracticeBoardProblem> = {};
      let idx = 0;
      for (const [label, entry] of Object.entries(payload.problems ?? {})) {
        map[label] = {
          key: `board:${cid}/${label}`,
          label,
          index: idx++,
          status: "none",
          url: entry.url,
          platform: entry.platform ?? null,
          problemKey: entry.id ?? null,
          manualBinding: Boolean(entry.manual),
          vpStatus: "none",
        };
      }
      boundProblems.set(map);
      boundContestUrl.set(payload.url?.trim() || null);
    };
    if (immediateReport !== undefined) {
      applyBindingPayload(immediateReport?.binding);
    } else if (sessionBindings.has(cid)) {
      applyBindingPayload(sessionBindings.get(cid));
    }
    if (typeof preview.trainingContestBindingAsync !== "function") {
      if (immediateReport === undefined && !sessionBindings.has(cid)) {
        applyBindingPayload(undefined);
      }
      return;
    }
    void preview
      .trainingContestBindingAsync(cid)
      .then((res) => {
        if (seq !== bindingRequestSeq) return;
        if (res.ok && res.binding) {
          const view = res.binding;
          const map: Record<string, PracticeBoardProblem> = {};
          view.problems.forEach((p, idx) => {
            if (!p.label) return;
            map[p.label] = {
              key: p.key,
              label: p.label,
              index: idx,
              status: "none",
              url: p.url ?? null,
              platform: p.platform ?? null,
              problemKey: p.problemKey ?? null,
              title: p.title ?? null,
              manualBinding: Boolean(p.manualBinding),
              vpStatus: "none",
            };
          });
          boundProblems.set(map);
          boundContestUrl.set(view.bindingUrl?.trim() || null);
          return;
        }
        if (immediateReport === undefined) {
          applyBindingPayload(sessionBindings.get(cid));
        }
      })
      .catch(() => {
        if (seq !== bindingRequestSeq) return;
        if (immediateReport === undefined) {
          applyBindingPayload(sessionBindings.get(cid));
        }
      });
  }

  // Load any bound OJ titles/URLs for the open contest's spoiler-free problem list (S12).
  effect(() => {
    const cid = openContest()?.id;
    void infoRevision();
    untracked(() => loadBoundContestData(cid));
  });

  function defaultTeamName(): string {
    return sessions()[0]?.teamName?.trim() || t("info.vp.defaultTeam");
  }

  function handleStartVp() {
    const contest = openContest();
    if (!contest || starting()) return;
    const running = runningForOpen();
    if (running) {
      openVp(running);
      return;
    }
    starting.set(true);
    try {
      const res = preview.infoStartVp({
        contestId: contest.id,
        teamName: defaultTeamName(),
        applyFreeze: applyFreeze(),
        ruleSet: ruleSet(),
      });
      const session = res.ok ? (res.session ?? null) : null;
      if (!session) {
        showErrorToast(res, { fallbackKey: "info.board.standingsError" });
        return;
      }
      loadDirectory();
      openVp(session);
    } finally {
      starting.set(false);
    }
  }

  function handleDeleteSession(id: string) {
    const res = preview.infoDeleteVpSession(id);
    if (!res.ok) {
      showErrorToast(res, { context: t("info.vp.deleteSession") });
      return;
    }
    loadDirectory();
  }

  const vpOptionEntries = computed((): MenuEntry[] => [
    { id: "freeze", label: t("info.board.freezeOption"), checked: applyFreeze() },
    { separator: true, id: "sep" },
    { id: "rule:original", label: t("info.board.rule.original"), checked: ruleSet() === "original" },
    { id: "rule:icpc", label: t("info.board.rule.icpcFull"), checked: ruleSet() === "icpc" },
    { id: "rule:ccpc2026", label: t("info.board.rule.ccpc2026"), checked: ruleSet() === "ccpc2026" },
  ]);

  // ── Standings ──────────────────────────────────────────────────────────────
  async function loadStandings(contestId: string) {
    const seq = ++standingsSeq;
    loadingStandings.set(true);
    standingsError.set(null);
    try {
      const res = await preview.infoGetBoardStandingsAsync(contestId, null, false, "original", null, null, null);
      if (seq !== standingsSeq) return;
      if (!res.ok) {
        standingsError.set(res.error ?? t("info.board.standingsError"));
        return;
      }
      standings.set(res.standings ?? null);
    } finally {
      if (seq === standingsSeq) loadingStandings.set(false);
    }
  }

  function closeStandings() {
    standingsSeq++;
    standingsOpen.set(false);
    standings.set(null);
    loadingStandings.set(false);
    standingsError.set(null);
    teamQuery.set("");
    timelineTeam.set(null);
    timelineEntries.set([]);
  }

  effect(() => {
    if (!props.active || !standingsOpen()) return;
    const cid = openContest()?.id;
    if (!cid) return;
    untracked(() => void loadStandings(cid));
  });

  async function toggleTimeline(row: BoardRowJs) {
    const cid = openContest()?.id;
    if (!cid) return;
    if (timelineTeam()?.teamId === row.teamId) {
      timelineTeam.set(null);
      timelineEntries.set([]);
      return;
    }
    timelineTeam.set(row);
    timelineEntries.set([]);
    const seq = ++timelineSeq;
    const res = await preview.infoGetBoardTeamTimelineAsync(cid, row.teamId, null, false);
    if (seq !== timelineSeq) return;
    timelineEntries.set(res.ok ? res.entries : []);
  }

  const firstBlood = () =>
    standingsCellPalette({ problemIndex: 0, status: "first_blood", attempts: 1, pendingAttempts: 0, isFirstBlood: true }, colorScheme() === "dark");

  // ── Browse views ───────────────────────────────────────────────────────────
  /** My VP status of a row: running (with its clock), else my best finished rank. */
  function VpStatus(p: { list: VpSessionJs[] }) {
    const running = () => p.list.find((s) => !isVpFinished(s)) ?? null;
    const best = () =>
      p.list
        .filter((s) => isVpFinished(s) && s.finalRank != null)
        .reduce<VpSessionJs | null>((acc, s) => (acc == null || (s.finalRank ?? Infinity) < (acc.finalRank ?? Infinity) ? s : acc), null);
    const label = () => (running() ? t("info.vp.status.running") : best() ? t("info.board.vpRank", { rank: best()!.finalRank ?? 0 }) : t("info.board.vpDone"));
    return (
      <Text
        style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }}
        class="text-secondary-foreground"
      >
        {label()}
      </Text>
    );
  }

  function ContestRow(p: { entry: BoardListEntry; sectionLabel: string | null; colWidth?: number }) {
    const c = p.entry.contest;
    const hasShort = Boolean(c.meta.shortTitle?.trim());
    const mine = () => entrySessions(p.entry);
    const textStyle = { flex: 1, minWidth: 0, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, numberOfLines: 1, textOverflow: "ellipsis" } as const;
    return (
      <View
        testID={`board-contest-${c.id}`}
        class={`hover:bg-muted ${FOCUS_RING}`}
        onPress={() => openContestPage(c.id)}
        tooltip={hasShort ? tip(c.title) : undefined}
        style={{
          ...(p.colWidth ? { width: p.colWidth, flexShrink: 0 } : { flex: 1, flexBasis: 0, minWidth: 0 }),
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[8],
          height: CONTROL.lg,
          paddingHorizontal: SPACE[8],
          borderRadius: RADIUS.sm,
          ...colorTransition(),
        }}
      >
        {hasShort ? (
          <Text style={textStyle} class="text-foreground">
            {boardShortName(c)}
          </Text>
        ) : (
          <TruncText label={c.title} style={textStyle} class="text-foreground">
            {boardShortName(c)}
          </TruncText>
        )}
        <If when={mine().length > 0}>
          <VpStatus list={mine()} />
        </If>
        <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-secondary-foreground">
          {boardRowDate(c, p.sectionLabel)}
        </Text>
      </View>
    );
  }

  function SectionGrid(p: { section: BoardSection }) {
    const colW = () => boardColumnWidth(gridWidth(), columns());
    const rows = () => {
      const n = columns();
      const out: BoardListEntry[][] = [];
      for (let i = 0; i < p.section.entries.length; i += n) out.push(p.section.entries.slice(i, i + n));
      return out;
    };
    return (
      <View testID={`board-section-${p.section.key}`} style={{ gap: SPACE[2] }}>
        <If when={Boolean(sectionLabel(p.section))}>
          <View style={{ height: CONTROL.md, justifyContent: "flex-end", paddingHorizontal: SPACE[8], paddingBottom: SPACE[4] }}>
            <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
              {sectionLabel(p.section) ?? ""}
            </Text>
          </View>
        </If>
        {rows().map((row) => (
          <View style={{ flexDirection: "row", gap: COLUMN_GAP }}>
            {Array.from({ length: columns() }, (_, i) =>
              row[i] ? (
                <ContestRow entry={row[i]} sectionLabel={displaySectionLabel(p.section.label)} colWidth={colW()} />
              ) : (
                <View style={colW() ? { width: colW()!, flexShrink: 0 } : { flex: 1, flexBasis: 0, minWidth: 0 }} />
              ),
            )}
          </View>
        ))}
      </View>
    );
  }

  const browse = (
    <View style={{ flex: 1, minHeight: 0 }} testID="board-browse">
      <Toolbar
        testID="board-type-tabs"
        style={{ gap: SPACE[12], paddingHorizontal: GUTTER }}
      >
        <If when={tabs().length > 0}>
          <Segmented
            size="md"
            autoWidth
            items={tabs().map((tab) => {
              const typeLbl = displayTypeKey(tab.key);
              const display = boardTypeDisplay(typeLbl);
              return {
                value: tab.key,
                label: display.label,
                tooltip: display.tooltip,
                testID: `board-type-${typeLbl}`,
              };
            })}
            value={searching() ? "" : (currentType() ?? "")}
            onChange={(v) => {
              query.set("");
              typeTab.set(v);
            }}
          />
        </If>
        <View style={{ flex: 1 }} />
        <If when={sessions().length > 0}>
          <Segmented
            size="sm"
            autoWidth
            items={[
              { value: "all" as const, label: t("info.board.filter.all"), testID: "board-filter-all" },
              { value: "unplayed" as const, label: t("info.board.filter.unplayed"), testID: "board-filter-unplayed" },
            ]}
            value={playedFilter()}
            onChange={(v) => playedFilter.set(v)}
          />
        </If>
        <SearchInput
          testID="board-search-input"
          value={query()}
          placeholder={t("info.board.searchPlaceholder")}
          onChange={(v) => query.set(v)}
          style={{ width: SEARCH_W, flexShrink: 1, minWidth: 120 }}
        />
      </Toolbar>

      <If when={Boolean(runningSession())}>
        <View style={{ paddingHorizontal: GUTTER - SPACE[8], paddingBottom: SPACE[4], flexShrink: 0 }}>
          <View
            testID="board-continue-vp"
            class={`hover:bg-muted ${FOCUS_RING}`}
            onPress={() => openVp(runningSession()!)}
            style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], height: CONTROL.lg, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, ...colorTransition() }}
          >
            <Icon name="play" size="sm" tone="secondary-foreground" />
            <Text style={{ fontSize: FONT_SIZE.body, numberOfLines: 1, flexShrink: 0 }} class="text-foreground">
              {t("info.board.resumeVp")}
            </Text>
            <TruncText style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.body, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
              {runningSession()?.contestTitle ?? ""}
            </TruncText>
            <Text testID="board-continue-vp-remaining" style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-secondary-foreground">
              {runningSession()
                ? t("info.vp.clockRemaining", {
                    remaining: formatVpRemainingHm(
                      sessionRemainingSeconds(runningSession()!, contestDurationById(runningSession()!.contestId)),
                    ),
                  })
                : ""}
            </Text>
          </View>
        </View>
      </If>

      <If
        when={sections().length > 0}
        else={
          <View style={{ flex: 1, padding: SPACE[24] }}>
            <FilterEmpty
              message={
                !searching() && effectivePlayedFilter() === "unplayed"
                  ? t("info.board.emptyUnplayed")
                  : t("info.board.emptyFilter")
              }
              onClear={() => {
                query.set("");
                playedFilter.set("all");
              }}
            />
          </View>
        }
      >
        <Scroll
          style={{ flex: 1, minHeight: 0 }}
          testID="board-contest-list"
          onLayout={(e) => {
            const w = e.bounds.size.width;
            if (w > 0) {
              gridWidth.set(w);
              columns.set(boardColumnCount(w));
            }
          }}
        >
          <View style={{ paddingLeft: GUTTER - SPACE[8], paddingRight: GUTTER - SPACE[8], paddingBottom: SPACE[24], gap: SPACE[12] }}>
            {sections().map((section) => (
              <SectionGrid section={section} />
            ))}
          </View>
        </Scroll>
      </If>
    </View>
  );

  // ── Contest page ───────────────────────────────────────────────────────────
  const contestBreadcrumb = () => {
    const c = openEntry()?.contest;
    if (!c) return t("info.vp.backToBoards");
    const grp = contestGroupById().get(c.id);
    const typeLbl = displayTypeKey(grp?.typeKey ?? BOARD_FALLBACK_TYPE_OTHER);
    const secLbl = displaySectionLabel(grp?.sectionLabel ?? null);
    if (secLbl) {
      if (secLbl.toLowerCase().startsWith(typeLbl.toLowerCase())) return secLbl;
      return `${typeLbl} ${secLbl}`;
    }
    return typeLbl;
  };

  const openContestProblems = computed(() => {
    const c = openContest();
    if (!c) return [];
    const labels = resolveProblemLabels(c.meta.problemLabels, c.problemCount);
    const bound = boundProblems();
    return labels.map((label) => {
      const b = bound[label];
      return {
        label,
        title: b?.title?.trim() || `${boardShortName(c)} ${label}`,
        url: b?.url?.trim() || null,
        slug: b?.key || `board:${c.id}/${label}`,
        platform: b?.platform ?? undefined,
        problemId: b?.problemKey ?? undefined,
      };
    });
  });

  const contestPage = (
    <View style={{ flex: 1, minHeight: 0 }} testID="board-contest-page">
      <View style={{ height: TOOLBAR, justifyContent: "center", paddingLeft: SPACE[12], paddingRight: GUTTER, flexShrink: 0 }}>
        <View
          testID="board-contest-back"
          onPress={closeContestPage}
          class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
          style={{
            alignSelf: "flex-start",
            maxWidth: "100%",
            height: CONTROL.md,
            paddingHorizontal: SPACE[8],
            borderRadius: RADIUS.sm,
            flexDirection: "row",
            alignItems: "center",
            gap: SPACE[6],
            ...colorTransition(),
          }}
        >
          <Icon name="arrowLeft" size="sm" tone="secondary-foreground" />
          <TruncText style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
            {contestBreadcrumb()}
          </TruncText>
        </View>
      </View>
      <Scroll style={{ flex: 1 }} testID="board-detail">
        <View style={{ paddingHorizontal: GUTTER, paddingTop: SPACE[8], paddingBottom: SPACE[24], gap: SPACE[20], maxWidth: DETAIL_MAX_W + GUTTER * 2 }}>
          <Text
            testID="board-detail-title"
            style={{ ...TYPE.title }}
            class="text-foreground"
            tooltip={openContest()?.meta.shortTitle?.trim() ? tip(openContest()!.title) : undefined}
          >
            {openContest() ? boardShortName(openContest()!) : ""}
          </Text>

          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[24] }}>
            <If when={Boolean(openContest()?.startTime)}>
              <Fact label={t("info.board.overview.date")}>
                <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"] }} class="text-foreground">
                  {formatContestDate(openContest()?.startTime)}
                </Text>
              </Fact>
            </If>
            <Fact label={t("info.board.overview.duration")}>
              <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"] }} class="text-foreground">
                {formatContestDuration(openContest()?.durationSeconds ?? 18000, locale())}
              </Text>
            </Fact>
            <If when={(openContest()?.problemCount ?? 0) > 0}>
              <Fact label={t("info.board.overview.problems")}>
                <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"] }} class="text-foreground">
                  {t("info.board.problemsCount", { count: openContest()?.problemCount ?? 0 })}
                </Text>
              </Fact>
            </If>
            <If when={Boolean(openEntry()?.warmup)}>
              <Fact label={t("info.board.overview.round")}>
                <Segmented
                  autoWidth
                  size="sm"
                  items={[
                    { value: "formal" as const, label: t("info.board.formal"), testID: "board-show-formal" },
                    { value: "warmup" as const, label: t("info.board.warmup"), testID: "board-show-warmup" },
                  ]}
                  value={showWarmup() ? "warmup" : "formal"}
                  onChange={(v) => {
                    showWarmup.set(v === "warmup");
                    closeStandings();
                  }}
                />
              </Fact>
            </If>
          </View>

          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <Btn
              testID="board-start-vp"
              variant="primary"
              icon="play"
              label={runningForOpen() ? t("info.board.resumeVp") : t("info.board.startVp")}
              disabled={starting()}
              onPress={handleStartVp}
            />
            <If when={!runningForOpen()}>
              <AppMenu
                entries={vpOptionEntries()}
                stayOpen
                minWidth={200}
                onSelect={(id) => {
                  if (id === "freeze") applyFreeze.set(!applyFreeze());
                  else if (id.startsWith("rule:")) ruleSet.set(id.slice(5) as BoardRuleSetJs);
                }}
                trigger={
                  <Btn testID="board-vp-options" variant="ghost" label={t("info.board.vpOptions")} style={{ paddingRight: SPACE[6] }} textStyle={{ numberOfLines: 1 }}>
                    <Icon name="chevronDown" size="sm" tone="muted-foreground" />
                  </Btn>
                }
              />
            </If>
            <Btn testID="board-view-standings" variant="outline" label={t("info.board.viewStandings")} onPress={() => standingsOpen.set(true)} />
          </View>

          <If when={contestSessions().length > 0}>
            <View style={{ gap: SPACE[4] }} testID="board-contest-sessions">
              <Text style={TYPE.heading} class="text-foreground">
                {t("info.board.mine")}
              </Text>
              {contestSessions().map((s) => (
                <View
                  testID={`board-session-${s.id}`}
                  class={`hover:bg-muted ${FOCUS_RING}`}
                  onPress={() => openSession(s)}
                  style={{
                    flexDirection: "row",
                    alignItems: "center",
                    alignSelf: "flex-start",
                    maxWidth: "100%",
                    gap: SPACE[12],
                    height: CONTROL.lg,
                    paddingLeft: SPACE[8],
                    paddingRight: SPACE[4],
                    marginLeft: -SPACE[8],
                    borderRadius: RADIUS.sm,
                    ...colorTransition(),
                  }}
                >
                  <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-secondary-foreground">
                    {formatContestDate(s.startedAt)}
                  </Text>
                  <TruncText style={{ flexShrink: 1, minWidth: 0, fontSize: FONT_SIZE.body, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                    {s.teamName}
                  </TruncText>
                  {isVpFinished(s) && isPodiumMedal(s.finalMedal) ? (
                    <Text style={{ ...TYPE.body, color: medalAccentStyle(s.finalMedal)?.fg, flexShrink: 0, numberOfLines: 1 }}>{medalLabel(s.finalMedal)}</Text>
                  ) : null}
                  <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-secondary-foreground">
                    {sessionSummary(s, openContest()?.durationSeconds)}
                  </Text>
                  <IconBtn
                    testID={`board-session-delete-${s.id}`}
                    size="sm"
                    icon="trash"
                    tone="muted-foreground"
                    tooltip={tip(t("info.vp.deleteSession"))}
                    onPress={() => pendingDeleteSession.set(s)}
                  />
                </View>
              ))}
            </View>
          </If>

          <If when={openContestProblems().length > 0}>
            <View style={{ gap: SPACE[6] }} testID="board-contest-problems">
              <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
                <Text style={TYPE.heading} class="text-foreground">
                  {t("info.board.problemsSection")}
                </Text>
                <If when={canBindContest()}>
                  <Btn
                    testID="board-bind-contest-btn"
                    size="sm"
                    variant="ghost"
                    icon="link"
                    label={boundContestUrl() ? t("training.practice.editContestLink") : t("training.practice.bindContest")}
                    tooltip={boundContestUrl() ? tip(boundContestUrl()!) : undefined}
                    textStyle={{ numberOfLines: 1, textOverflow: "ellipsis" }}
                    onPress={() => {
                      const c = openContest();
                      if (!c) return;
                      bindTarget.set({ kind: "contest", contestId: c.id, current: boundContestUrl() ?? "" });
                    }}
                  />
                </If>
              </View>
              {Array.from({ length: Math.ceil(openContestProblems().length / 2) }, (_, rowIdx) => {
                const list = openContestProblems();
                const left = list[rowIdx * 2];
                const right = list[rowIdx * 2 + 1];
                const renderItem = (item: (typeof list)[number]) => (
                  <View
                    testID={`board-problem-${item.label}`}
                    class={`hover:bg-muted ${FOCUS_RING}`}
                    onMouseEnter={() => hoveredProblem.set(item.label)}
                    onMouseLeave={() => {
                      if (hoveredProblem() === item.label) hoveredProblem.set(null);
                    }}
                    onPress={() =>
                      void openProblemInPractice({
                        slug: item.slug,
                        platform: item.platform,
                        problemId: item.problemId,
                        title: item.title,
                        url: item.url ?? undefined,
                      })
                    }
                    style={{
                      flex: 1,
                      flexBasis: 0,
                      minWidth: 0,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[8],
                      height: CONTROL.lg,
                      paddingHorizontal: SPACE[8],
                      borderRadius: RADIUS.sm,
                      ...colorTransition(),
                    }}
                  >
                    <Text
                      style={{
                        ...TYPE.body,
                        fontWeight: FONT_WEIGHT.semibold,
                        width: 22,
                        flexShrink: 0,
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class="text-secondary-foreground"
                    >
                      {item.label}
                    </Text>
                    <TruncText
                      style={{
                        flex: 1,
                        minWidth: 0,
                        fontSize: FONT_SIZE.body,
                        lineHeight: LINE_HEIGHT.body,
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class="text-foreground"
                    >
                      {item.title}
                    </TruncText>
                    {item.url && hoveredProblem() === item.label ? (
                      <IconBtn
                        testID={`board-problem-open-${item.label}`}
                        size="sm"
                        icon="externalLink"
                        tone="muted-foreground"
                        tooltip={tip(t("info.vp.openProblemTooltip", { label: item.label }))}
                        onPress={() => {
                          const res = Preview.openExternalUrl(item.url!);
                          if (!res.ok && res.error) showErrorToast(res);
                        }}
                      />
                    ) : null}
                  </View>
                );
                return (
                  <View style={{ flexDirection: "row", gap: COLUMN_GAP }}>
                    {renderItem(left)}
                    {right ? renderItem(right) : <View style={{ flex: 1, flexBasis: 0, minWidth: 0 }} />}
                  </View>
                );
              })}
            </View>
          </If>
        </View>
      </Scroll>
    </View>
  );

  // ── Standings page ─────────────────────────────────────────────────────────
  const standingsPage = (
    <View style={{ flex: 1, minWidth: 0, minHeight: 0 }} testID="board-standings">
      <DetailHeader
        bordered
        leading={<IconBtn testID="board-standings-back" icon="arrowLeft" tooltip={tip(t("info.vp.backToBoards"))} onPress={closeStandings} />}
        title={openContest()?.title ?? ""}
      />
      <View style={{ flex: 1, minHeight: 0, flexDirection: "row" }}>
        <View style={{ flex: 1, minWidth: 0, minHeight: 0 }}>
          <If
            when={Boolean(standings())}
            else={
              <View style={{ flex: 1, alignItems: "center", justifyContent: "center", gap: SPACE[8] }}>
                <If when={Boolean(standingsError())}>
                  <Text style={TYPE.body} class="text-destructive">
                    {standingsError()}
                  </Text>
                  <Btn
                    size="sm"
                    variant="outline"
                    label={t("info.board.retry")}
                    onPress={() => {
                      const cid = openContest()?.id;
                      if (cid) void loadStandings(cid);
                    }}
                  />
                </If>
                <If when={!standingsError()}>
                  <DelayedSpinner active={loadingStandings()} size={18} />
                </If>
              </View>
            }
          >
            <StandingsTable
              standings={standings()!}
              officialOnly={officialOnly()}
              onOfficialOnlyChange={(v) => officialOnly.set(v)}
              teamQuery={teamQuery()}
              onTeamQueryChange={(v) => teamQuery.set(v)}
              loading={loadingStandings()}
              selectedTeamId={timelineTeam()?.teamId}
              onSelectTeam={(row) => void toggleTimeline(row)}
            />
          </If>
        </View>

        <If when={Boolean(timelineTeam())}>
          <View testID="board-team-timeline-drawer" class="border-l border-border bg-card" style={{ width: TIMELINE_DRAWER_W, flexShrink: 0 }}>
            <View class="border-b border-border" style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], padding: SPACE[12] }}>
              <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                <TruncText style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                  {timelineTeam()?.teamName ?? ""}
                </TruncText>
                <TruncText style={{ fontSize: FONT_SIZE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
                  {timelineTeam()?.organization ?? ""}
                </TruncText>
              </View>
              <IconBtn
                size="sm"
                icon="x"
                tone="muted-foreground"
                tooltip={tip(t("common.close"))}
                onPress={() => {
                  timelineTeam.set(null);
                  timelineEntries.set([]);
                }}
              />
            </View>
            <Scroll style={{ flex: 1 }}>
              <View style={{ padding: SPACE[12], gap: SPACE[2] }}>
                {timelineEntries().map((entry) => (
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12], height: CONTROL.md }}>
                    <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], width: 40, textAlign: "right" }} class="text-secondary-foreground">
                      {formatRunTimestamp(entry.timestampSeconds)}
                    </Text>
                    <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, width: 24 }} class="text-foreground">
                      {entry.problemLabel}
                    </Text>
                    <Text
                      style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }}
                      class={entry.status === "AC" ? "text-ring" : entry.status === "PENDING" ? "text-secondary-foreground" : "text-destructive"}
                    >
                      {entry.status}
                    </Text>
                    {entry.isFirstBlood ? (
                      <View style={{ paddingHorizontal: SPACE[6], borderRadius: RADIUS.xs, backgroundColor: firstBlood().bg }}>
                        <Text style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro + SPACE[4], fontWeight: FONT_WEIGHT.semibold, color: firstBlood().fg, numberOfLines: 1 }}>
                          {t("info.board.firstBlood")}
                        </Text>
                      </View>
                    ) : null}
                  </View>
                ))}
              </View>
            </Scroll>
          </View>
        </If>
      </View>
    </View>
  );

  const contestOpen = () => Boolean(openEntry());
  const vpOpen = () => Boolean(activeVpSessionId()) && !vpInTraining();

  return (
    <View style={{ flex: 1, minHeight: 0, position: "relative" }} testID="info-board-view">
      <If
        when={contests().length > 0 || vpOpen()}
        else={
          <EmptyState
            testID="board-empty"
            placement="tab"
            icon="trophy"
            title={t("info.board.emptyTitle")}
            hint={t("info.board.emptyDesc")}
            action={<Btn testID="board-empty-browse" variant="primary" icon="download" label={t("info.board.emptyBrowse")} onPress={props.onBrowsePacks} />}
            secondary={<Btn testID="board-empty-add" variant="outline" icon="plus" label={t("info.action.addBoardSource")} onPress={props.onOpenSourceManager} />}
          />
        }
      >
        {/* Each level stays mounted under the next (hidden, so its scroll position survives). */}
        <View style={{ ...LAYER, visibility: contestOpen() || vpOpen() ? "hidden" : "visible", pointerEvents: contestOpen() || vpOpen() ? "none" : "auto" }}>
          {browse}
        </View>
        <If when={contestOpen()}>
          <View class="bg-card" style={{ ...LAYER, visibility: standingsOpen() || vpOpen() ? "hidden" : "visible", pointerEvents: standingsOpen() || vpOpen() ? "none" : "auto" }}>
            {contestPage}
          </View>
        </If>
        <If when={contestOpen() && standingsOpen() && !vpOpen()}>
          <View class="bg-card" style={LAYER}>
            {standingsPage}
          </View>
        </If>
        <If when={vpOpen()}>
          <View class="bg-card" style={LAYER}>
            <VpView
              sessionId={activeVpSessionId() ?? ""}
              active={props.active}
              onBack={() => {
                activeVpSessionId.set(null);
                loadDirectory();
              }}
            />
          </View>
        </If>
      </If>
      <BindUrlModal
        target={bindTarget()}
        onClose={() => bindTarget.set(null)}
        onSuccess={({ target, url, report }) => {
          if (report?.binding) sessionBindings.set(target.contestId, report.binding);
          else if (!url) sessionBindings.delete(target.contestId);
          loadBoundContestData(openContest()?.id, report);
        }}
      />
      <ConfirmDeleteModal
        open={Boolean(pendingDeleteSession())}
        onClose={() => pendingDeleteSession.set(null)}
        testID="board-delete-session-modal"
        confirmTestID="board-delete-session-confirm"
        cancelTestID="board-delete-session-cancel"
        title={pendingDeleteSession() ? t("info.vp.deleteSessionTitle", { team: pendingDeleteSession()!.teamName }) : ""}
        description={
          pendingDeleteSession()
            ? t("info.vp.deleteSessionDesc", { date: formatContestDate(pendingDeleteSession()!.startedAt) })
            : undefined
        }
        onConfirm={() => {
          const target = pendingDeleteSession();
          pendingDeleteSession.set(null);
          if (target) handleDeleteSession(target.id);
        }}
      />
    </View>
  );
}

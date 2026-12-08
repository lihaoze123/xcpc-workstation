// Training space shell (Phase 4B+ / Phase 6D §8.4 / Phase 10 §2):
// 52pt `SpaceTabs` (Phase 9D G-1) with underline tabs (Overview | Practice | Growth) on the left
// and the spinning Sync IconBtn (last-synced in tooltip only) on the right. 做题 has sub-tabs
// 补题 | 提交; on 补题 the topbar adds its search and primary 「+ 添加」. A VP opens over the
// whole space from 做题.

import { computed, effect, signal, Text, untracked, View } from "nsh";
import type { ResolvedProblemUrlJs } from "xcpc-workstation/native";
import { resolveLocalized, t } from "./i18n";
import { Icon } from "./Icon";
import { Btn, Chevron, FOCUS_RING, IconBtn, SearchInput, tip, TruncText } from "./kit";
import { SpaceTabs, SubTabs } from "./layout";
import { AppMenu, type MenuEntry } from "./Menu";
import { formatClockHms } from "./info/infoLogic";
import { VpView } from "./info/VpView";
import {
  activeVpSessionId,
  globalLastSyncedAt,
  goInfo,
  goInfoWiki,
  info,
  jumpToSnippet,
  openStudio,
  practiceRevision,
  pluginsRevision,
  preview,
  refresh,
  refreshPluginsOverview,
  practiceGroupBy,
  revision,
  setGlobalLastSyncedAt,
  setPracticeGroupBy,
  snippetsRevision,
  trainingRouteRequest,
  vpInTraining,
  workspaceVersion,
} from "./store";
import { showToast } from "./Toast";
import { AchievementsPane } from "./training/AchievementsPane";
import { isEn, zhEn } from "./training/locale";
import { loadContestCalendar } from "./info/ScheduleView";
import { ImportContestUpsolveModal } from "./training/ImportContestUpsolveModal";
import { ManualLogModal } from "./training/ManualLogModal";
import { NewProblemModal } from "./training/NewProblemModal";
import { parseJsonOpt, type OjMetaSpec } from "./training/difficulty";
import type { OnboardingOjSource } from "./training/OnboardingEmptyState";
import { OverviewTab } from "./training/OverviewTab";
import { addToPractice, PracticeListControls, PracticeTab, type BenchOpenRequest, type PracticeFilter } from "./training/PracticeTab";
import { benchDifficulties, benchStatuses, openInEditor, parseRes, type BenchDetail } from "./practice/benchStore";
import { companionStatus, practiceSettings, setCompanionEnabled } from "./practice/companionStore";
import { practiceLocalRevision } from "./practice/companionStore";
import { openProblem } from "./practice/miniWindow";
import { ProblemSheetsPane } from "./training/ProblemSheetsPane";
import {
  addWorkspaceProblemSheetItem,
  createWorkspaceProblemSheet,
  fetchTrainingProgression,
  markTrainingAchievementsSeen,
  ProgressionLoadError,
  setTrainingDomainSkillStatus,
  setTrainingSkillStatus,
  showNewlyUnlockedAchievementsToast,
  toggleProblemSheetItemAc,
  upsertWorkspaceProblemSheetSection,
  type AddSheetItemPayload,
  type CreateSheetPayload,
  type UpsertSheetSectionPayload,
} from "./training/progressionBridge";
import {
  applyOptimisticDomainSkillStatus,
  applyOptimisticSkillStatus,
  drilldownFromSkillNode,
  type ConfigFileIssue,
  type ProblemSheetItemState,
  type ProgressionSubTab,
  type SkillManualStatus,
  type SkillNodeState,
  type ToggleSheetItemAcRequest,
  type TrainingProgression,
} from "./training/progressionLogic";
import { ProgressionErrorState, ProgressionWarningBar } from "./training/ProgressionNotice";
import { SkillTreePane } from "./training/SkillTreePane";
import { SubmissionsTab } from "./training/SubmissionsTab";
import {
  collectInPracticeKeys,
  registerCorePlatformTable,
  registerPlatformDisplayNames,
  type CorePlatformDisplayInfo,
  DEFAULT_SUBMISSIONS_FILTER,
  drilldownFromLevel,
  drilldownFromTag,
  formatSyncTimestamp,
  formatTagLabel,
  type ContestCalendarItem,
  type HeatmapCell,
  type PracticeStatus,
  type PracticeView,
  type RecentOfficialContest,
  type SubmissionsFilter,
  type SubmissionsPage,
  type TimeWindow,
  type TrainingDashboardData,
  type TrainingTab,
} from "./training/types";
import {
  attachVpSession,
  hasRunningVp,
  runningVpRemaining,
  runningVpSession,
} from "./training/vpSessionStore";

import { colorTransition, CONTROL, FONT_WEIGHT, RADIUS, SPACE, TYPE } from "./tokens";
const PAGE_LIMIT = 50;

const EMPTY_SUBMISSIONS_PAGE: SubmissionsPage = {
  total: 0,
  offset: 0,
  limit: PAGE_LIMIT,
  items: [],
};

export interface TrainingViewProps {
  active: boolean;
  onOpenProblem?: (id: string, opts?: { initialTab?: "statement" | "editorial" }) => void;
  onOpenSnippet?: (slug: string) => void;
  submitManualLog?: (reqJson: string) => {
    ok: boolean;
    libraryProblemId?: string | null;
    error?: string | null;
  };
  /** Test seam for 「添加题目」 (`practiceNew`). */
  practiceNew?: (input: string) => { ok: boolean; reportJson?: string | null; error?: string | null; code?: string | null };
  fetchDashboard?: (
    window: TimeWindow,
    year: number | null,
    tagMinDifficulty: number | null,
  ) => TrainingDashboardData | undefined;
  fetchProgression?: (preset?: string | null) => TrainingProgression | Promise<TrainingProgression | undefined> | undefined;
  setSkillStatus?: (
    nodeId: string,
    status: SkillManualStatus,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  setDomainSkillStatus?: (
    domainId: string,
    status: SkillManualStatus,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  toggleSheetItemAc?: (
    req: ToggleSheetItemAcRequest,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  createWorkspaceSheet?: (
    req: CreateSheetPayload,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  upsertWorkspaceSheetSection?: (
    sheetId: string,
    sec: UpsertSheetSectionPayload,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  addWorkspaceSheetItem?: (
    sheetId: string,
    sectionId: string,
    item: AddSheetItemPayload,
  ) =>
    | { ok: boolean; data?: TrainingProgression; error?: string }
    | Promise<{ ok: boolean; data?: TrainingProgression; error?: string }>;
  markAchievementsSeen?: () => boolean | Promise<boolean>;
  fetchOjSources?: () => OnboardingOjSource[];
  fetchSubmissions?: (filter: SubmissionsFilter, offset: number) => SubmissionsPage;
  /** The contest calendar, for the overview's 「下一场」 line. */
  fetchContests?: (platform: string | null, includeFinished: boolean) => ContestCalendarItem[];
  fetchPractice?: () => PracticeView | undefined;
  setPracticeStatus?: (key: string, status: PracticeStatus | "clear") => { ok: boolean; error?: string | null };
  /** Test seam for the custom 做题 groups (`trainingPracticeGroupsEdit`). */
  editPracticeGroups?: (reqJson: string) => { ok: boolean; reportJson?: string | null; error?: string | null; code?: string | null };
  /** Test seam for `setTrainingDifficulty` (Phase 11E). */
  setTrainingDifficulty?: (keys: string[], level: number | null) => { ok: boolean; error?: string | null };
  bindContest?: (contestId: string, url: string) => { ok: boolean; error?: string | null; reportJson?: string | null };
  bindProblem?: (contestId: string, label: string, url: string) => { ok: boolean; error?: string | null };
  fetchRecentOfficialContests?: () => RecentOfficialContest[];
  importContestUpsolve?: (
    platform: string,
    contestId: string,
    contestName: string,
  ) => { ok: boolean; reportJson?: string | null; error?: string | null };
  resolveProblemUrl?: (url: string) => Promise<ResolvedProblemUrlJs>;
}

function mergeHeatmapCells(prev: readonly HeatmapCell[], current: readonly HeatmapCell[]): HeatmapCell[] {
  const byDate = new Map<string, HeatmapCell>();
  for (const c of prev) byDate.set(c.date, c);
  for (const c of current) byDate.set(c.date, c);
  return [...byDate.values()].sort((a, b) => a.date.localeCompare(b.date));
}

export function TrainingView(props: TrainingViewProps) {
  const tab = signal<TrainingTab>("overview");
  const windowVal = signal<TimeWindow>("all");


  const subFilter = signal<SubmissionsFilter>(DEFAULT_SUBMISSIONS_FILTER);
  const subOffset = signal<number>(0);


  const dashboard = signal<TrainingDashboardData | undefined>(undefined);
  const progression = signal<TrainingProgression | undefined>(undefined);
  const progressionError = signal<ProgressionLoadError | null>(null);
  const dismissedWarningKey = signal("");
  const progressionSubTab = signal<ProgressionSubTab>("skills");
  const selectedPreset = signal<string | null>(null);
  const selectedDomainId = signal<string>("");
  const selectedNodeId = signal<string | null>(null);
  const selectedSheetId = signal<string>("");
  const focusedSectionId = signal<string | null>(null);
  const submissions = signal<SubmissionsPage>(EMPTY_SUBMISSIONS_PAGE);
  const ojSources = signal<OnboardingOjSource[]>([]);

  const manualLogOpen = signal(false);
  /** 「添加题目」 on 题目: a link or a title, straight into the practice window. */
  const newProblemOpen = signal(false);
  const importContestOpen = signal(false);
  const practice = signal<PracticeView | undefined>(undefined);
  const practiceQuery = signal("");
  const practiceSubTab = signal<"upsolve" | "submissions">("upsolve");
  /** 题目's status filter (Phase 11C 第六轮: on the sub-tab row). */
  const practiceFilter = signal<PracticeFilter>("todo");
  const companionOn = () => Boolean(practiceSettings()?.config.companion_enabled);
  /** Why receiving is not working, next to the checked menu entry. */
  const companionNote = () => (companionOn() && !companionStatus().ports.some((p) => p.ok) ? t("companion.notListening") : undefined);
  const practiceFocus = signal<{ contestId: string; seq: number } | undefined>(undefined);
  const syncing = signal(false);
  const reloadTick = signal(0);
  const viewWidth = signal(1120);
  const isNarrowToolbar = computed(() => viewWidth() < 960);
  let progressionReqSeq = 0;
  let pendingNotifyNew = false;
  let lastHandledRouteSeq = 0;

  const loadOjSources = () => {
    try {
      if (props.fetchOjSources) {
        const sources = props.fetchOjSources();
        registerPlatformDisplayNames(sources);
        ojSources.set(sources);
        return;
      }
      const tableRes = typeof (preview as unknown as { platformDisplayTableJson?: () => { ok: boolean; reportJson?: string | null } }).platformDisplayTableJson === "function"
        ? (preview as unknown as { platformDisplayTableJson: () => { ok: boolean; reportJson?: string | null } }).platformDisplayTableJson()
        : null;
      if (tableRes?.ok && tableRes.reportJson) {
        registerCorePlatformTable(JSON.parse(tableRes.reportJson) as CorePlatformDisplayInfo[]);
      }
      const ov = refreshPluginsOverview(false);
      const sources: OnboardingOjSource[] = (ov.plugins ?? [])
        .filter((p) => p.enabled && p.capabilities.includes("oj_source"))
        .map((p) => {
          const oj = parseJsonOpt<OjMetaSpec>(p.ojJson);
          return {
            id: p.id,
            name: p.name,
            handle: (p.handle ?? "").trim(),
            handlePlaceholder: oj?.handle_placeholder ?? null,
            handlePlaceholderEn: oj?.handle_placeholder_en ?? null,
          };
        });
      registerPlatformDisplayNames(sources);
      ojSources.set(sources);
    } catch {
      // Ignore in headless tests without plugin overview.
    }
  };

  const dashboardCache = new Map<string, TrainingDashboardData>();
  let dashboardReqSeq = 0;

  const loadDashboard = () => {
    const win = windowVal();
    const tagMinDifficulty = null;
    const cacheKey = win;
    try {
      if (props.fetchDashboard) {
        const next = props.fetchDashboard(win, null, tagMinDifficulty);
        dashboard.set(next);
        if (next) {
          dashboardCache.set(cacheKey, next);
          setGlobalLastSyncedAt(next.last_synced_at);
        }
        return;
      }
      // Show cached snapshot immediately (stale-while-revalidate) so space switch never blocks.
      // Read `dashboard` untracked so the outer reload `effect` never subscribes to `dashboard`
      // and enters a self-triggering async refetch loop.
      const cached = dashboardCache.get(cacheKey);
      if (cached && untracked(dashboard) !== cached) {
        dashboard.set(cached);
      }
      if (typeof preview.trainingDashboardAsync === "function") {
        const seq = ++dashboardReqSeq;
        void preview
          .trainingDashboardAsync(win, null, tagMinDifficulty)
          .then((res) => {
            if (seq !== dashboardReqSeq) return;
            if (res.ok && res.reportJson) {
              const next = JSON.parse(res.reportJson) as TrainingDashboardData;
              dashboardCache.set(cacheKey, next);
              dashboard.set(next);
              setGlobalLastSyncedAt(next.last_synced_at);
              // Merge previous year's heatmap cells so the rolling 12-month window spans year boundaries.
              const prevYear = next.heatmap_year - 1;
              if (next.available_years.includes(prevYear)) {
                void preview
                  .trainingDashboardAsync(win, prevYear, tagMinDifficulty)
                  .then((prevRes) => {
                    if (seq !== dashboardReqSeq) return;
                    if (prevRes.ok && prevRes.reportJson) {
                      const prevData = JSON.parse(prevRes.reportJson) as TrainingDashboardData;
                      const merged: TrainingDashboardData = {
                        ...next,
                        heatmap: mergeHeatmapCells(prevData.heatmap, next.heatmap),
                      };
                      dashboardCache.set(cacheKey, merged);
                      dashboard.set(merged);
                    }
                  })
                  .catch(() => {});
              }
            }
          })
          .catch(() => {
            // Ignore in headless tests without a native sync DB.
          });
        return;
      }
      const res = preview.trainingDashboard(win, null, tagMinDifficulty);
      if (res.ok && res.reportJson) {
        let next = JSON.parse(res.reportJson) as TrainingDashboardData;
        const prevYear = next.heatmap_year - 1;
        if (next.available_years.includes(prevYear)) {
          const prevRes = preview.trainingDashboard(win, prevYear, tagMinDifficulty);
          if (prevRes.ok && prevRes.reportJson) {
            const prevData = JSON.parse(prevRes.reportJson) as TrainingDashboardData;
            next = {
              ...next,
              heatmap: mergeHeatmapCells(prevData.heatmap, next.heatmap),
            };
          }
        }
        dashboardCache.set(cacheKey, next);
        dashboard.set(next);
        setGlobalLastSyncedAt(next.last_synced_at);
      }
    } catch {
      // Ignore in headless tests without a native sync DB.
    }
  };

  const loadSubmissions = () => {
    try {
      const f = subFilter();
      if (props.fetchSubmissions) {
        submissions.set(props.fetchSubmissions(f, subOffset()));
        return;
      }
      const res = preview.trainingSubmissions({
        byProblem: false,
        platform: f.platform || null,
        verdict: f.verdict || null,
        unsolvedOnly: f.unsolvedOnly,
        minDifficulty: f.minDifficulty,
        maxDifficulty: f.maxDifficulty,
        tag: f.tag || null,
        search: f.search.trim() || null,
        limit: PAGE_LIMIT,
        offset: subOffset(),
      });
      if (res.ok && res.reportJson) {
        submissions.set(JSON.parse(res.reportJson) as SubmissionsPage);
      }
    } catch {
      // Ignore in headless tests.
    }
  };

  const applyProgressionData = (next: TrainingProgression | undefined) => {
    if (!next) return;
    progression.set(next);
    const curDom = untracked(selectedDomainId);
    if (!curDom || !next.domains.some((d) => d.id === curDom)) {
      // Open where the overall next problem lives, not blindly on the first domain (8D §2).
      const nextDomain = next.recommended_problems[0]?.domain_id;
      const fallback = next.domains.some((d) => d.id === nextDomain) ? nextDomain! : next.domains[0]?.id;
      selectedDomainId.set(fallback ?? "");
    }
    const curSheet = untracked(selectedSheetId);
    if (!curSheet || !next.sheets.some((s) => s.id === curSheet)) {
      selectedSheetId.set(next.sheets[0]?.id ?? "");
    }
  };

  const loadProgression = async (opts?: { notifyNew?: boolean }): Promise<{
    data?: TrainingProgression;
    toasted: boolean;
  }> => {
    if (opts?.notifyNew) {
      pendingNotifyNew = true;
    }
    const seq = ++progressionReqSeq;
    const preset = selectedPreset();
    try {
      const next = props.fetchProgression
        ? await Promise.resolve(props.fetchProgression(preset))
        : await fetchTrainingProgression(preset);
      if (seq !== progressionReqSeq) return { toasted: false };
      if (next) progressionError.set(null);
      applyProgressionData(next);
      const shouldNotify = pendingNotifyNew;
      pendingNotifyNew = false;
      let toasted = false;
      if (shouldNotify && next && next.newly_unlocked.length > 0) {
        toasted = showNewlyUnlockedAchievementsToast(next.newly_unlocked, () => {
          openAchievements();
        });
      }
      return { data: next, toasted };
    } catch (err) {
      if (seq === progressionReqSeq) {
        pendingNotifyNew = false;
        progressionError.set(
          err instanceof ProgressionLoadError
            ? err
            : new ProgressionLoadError(err instanceof Error ? err.message : String(err)),
        );
      }
      return { toasted: false };
    }
  };

  const handleSetSkillStatus = (nodeId: string, status: SkillManualStatus) => {
    const prev = progression();
    if (prev) {
      progression.set(applyOptimisticSkillStatus(prev, nodeId, status));
    }
    const run = props.setSkillStatus
      ? Promise.resolve(props.setSkillStatus(nodeId, status))
      : setTrainingSkillStatus(nodeId, status);
    void run.then((res) => {
      if (res.ok && res.data) {
        applyProgressionData(res.data);
      } else if (!res.ok) {
        if (prev) progression.set(prev);
        if (res.error) showToast({ tone: "issues", text: res.error });
      }
    });
  };

  const handleSetDomainSkillStatus = (domainId: string, status: SkillManualStatus) => {
    const prev = progression();
    if (prev) {
      progression.set(applyOptimisticDomainSkillStatus(prev, domainId, status));
    }
    const run = props.setDomainSkillStatus
      ? Promise.resolve(props.setDomainSkillStatus(domainId, status))
      : setTrainingDomainSkillStatus(domainId, status);
    void run.then((res) => {
      if (res.ok && res.data) {
        applyProgressionData(res.data);
      } else if (!res.ok) {
        if (prev) progression.set(prev);
        if (res.error) showToast({ tone: "issues", text: res.error });
      }
    });
  };

  const handleMarkAchievementsSeen = () => {
    const prev = progression();
    if (prev && prev.achievement_summary.unread_count > 0) {
      progression.set({
        ...prev,
        achievement_summary: {
          ...prev.achievement_summary,
          unread_count: 0,
        },
        achievements: prev.achievements.map((a) => (a.is_new ? { ...a, is_new: false } : a)),
        newly_unlocked: [],
      });
    }
    const run = props.markAchievementsSeen
      ? Promise.resolve(props.markAchievementsSeen())
      : markTrainingAchievementsSeen();
    void run;
  };

  const openSkillTree = (opts?: { domainId?: string; nodeId?: string }) => {
    if (opts?.domainId) selectedDomainId.set(opts.domainId);
    if (opts?.nodeId !== undefined) selectedNodeId.set(opts.nodeId);
    progressionSubTab.set("skills");
    tab.set("progression");
  };

  const openSheetSection = (sheetId: string, sectionId: string) => {
    selectedSheetId.set(sheetId);
    focusedSectionId.set(sectionId);
    progressionSubTab.set("sheets");
    tab.set("progression");
  };

  const jumpToSkillNodeFromSheet = (nodeId: string) => {
    const target = progression()?.nodes.find((n) => n.id === nodeId);
    if (target) {
      selectedDomainId.set(target.domain);
    }
    selectedNodeId.set(nodeId);
    progressionSubTab.set("skills");
    tab.set("progression");
  };

  const handleToggleSheetItemAc = (req: ToggleSheetItemAcRequest) => {
    const run = props.toggleSheetItemAc
      ? Promise.resolve(props.toggleSheetItemAc(req))
      : toggleProblemSheetItemAc(req);
    void run.then((res) => {
      if (res.ok && res.data) {
        applyProgressionData(res.data);
        reloadTick.set(reloadTick() + 1);
        if (res.data.newly_unlocked.length > 0) {
          showNewlyUnlockedAchievementsToast(res.data.newly_unlocked, () => {
            openAchievements();
          });
        }
      } else if (!res.ok && res.error) {
        showToast({ tone: "issues", text: res.error });
      }
    });
  };

  const handleAddSheetItemToPractice = (item: ProblemSheetItemState) => {
    if (
      addToPractice(
        {
          url: item.url,
          platform: item.platform,
          problemKey: item.problem_key,
          title: item.title,
        },
        props.submitManualLog,
      )
    ) {
      reloadTick.set(reloadTick() + 1);
    }
  };

  const handleCreateSheet = async (req: CreateSheetPayload): Promise<boolean> => {
    const res = props.createWorkspaceSheet
      ? await Promise.resolve(props.createWorkspaceSheet(req))
      : await createWorkspaceProblemSheet(req);
    if (res.ok && res.data) {
      applyProgressionData(res.data);
      return true;
    }
    if (res.error) showToast({ tone: "issues", text: res.error });
    return false;
  };

  const handleAddSheetSection = async (
    sheetId: string,
    sec: UpsertSheetSectionPayload,
  ): Promise<boolean> => {
    const res = props.upsertWorkspaceSheetSection
      ? await Promise.resolve(props.upsertWorkspaceSheetSection(sheetId, sec))
      : await upsertWorkspaceProblemSheetSection(sheetId, sec);
    if (res.ok && res.data) {
      applyProgressionData(res.data);
      return true;
    }
    if (res.error) showToast({ tone: "issues", text: res.error });
    return false;
  };

  const handleAddSheetItem = async (
    sheetId: string,
    sectionId: string,
    item: AddSheetItemPayload,
  ): Promise<boolean> => {
    const res = props.addWorkspaceSheetItem
      ? await Promise.resolve(props.addWorkspaceSheetItem(sheetId, sectionId, item))
      : await addWorkspaceProblemSheetItem(sheetId, sectionId, item);
    if (res.ok && res.data) {
      applyProgressionData(res.data);
      return true;
    }
    if (res.error) showToast({ tone: "issues", text: res.error });
    return false;
  };

  const openAchievements = () => {
    progressionSubTab.set("achievements");
    tab.set("progression");
  };

  // Honor external route requests (e.g. clicking "View" on achievement Toast from Snippets space).
  effect(() => {
    const req = trainingRouteRequest();
    if (!req || req.seq === lastHandledRouteSeq) return;
    lastHandledRouteSeq = req.seq;
    if (req.domainId) selectedDomainId.set(req.domainId);
    if (req.nodeId !== undefined) selectedNodeId.set(req.nodeId);
    if (req.sheetId) selectedSheetId.set(req.sheetId);
    if (req.sectionId !== undefined) focusedSectionId.set(req.sectionId);
    if (req.subTab) progressionSubTab.set(req.subTab);
    if (req.contestId) {
      practiceSubTab.set("upsolve");
      practiceFocus.set({ contestId: req.contestId, seq: req.seq });
    }
    tab.set(req.tab);
  });

  const loadPractice = () => {
    try {
      let next: PracticeView | undefined;
      if (props.fetchPractice) {
        next = props.fetchPractice();
        practice.set(next);
      } else {
        const res = preview.trainingPractice();
        if (res.ok && res.reportJson) {
          next = JSON.parse(res.reportJson) as PracticeView;
          practice.set(next);
        } else if (res.error) {
          showToast({ tone: "issues", text: res.error });
        }
      }
      const activeVp = next?.vp_groups.find((g) => g.active);
      if (activeVp) {
        attachVpSession(activeVp.session, activeVp.duration_seconds);
      }
    } catch {
      // Ignore in headless tests without a native workspace.
    }
  };

  const inPracticeKeys = computed(() => collectInPracticeKeys(practice()));

  // ── Phase 11C: the practice window ─────────────────────────────────────────
  /** 做题 status by lowercase key, shared with the practice window's status menu. */
  const practiceStatusByKey = computed(() => {
    const m = new Map<string, PracticeStatus>();
    const d = practice();
    if (!d) return m;
    for (const it of [...d.loose, ...d.done, ...(d.contest_groups ?? []).flatMap((c) => c.problems)]) m.set(it.key.toLowerCase(), it.status);
    for (const g of d.vp_groups) for (const p of [...g.problems, ...(g.in_contest_ac ?? [])]) m.set(p.key.toLowerCase(), p.status);
    return m;
  });
  effect(() => benchStatuses.set(practiceStatusByKey()));
  const practiceDifficultyByKey = computed(() => {
    const m = new Map<string, number>();
    const d = practice();
    if (!d) return m;
    for (const it of [...d.loose, ...d.done, ...(d.contest_groups ?? []).flatMap((c) => c.problems)]) {
      if (it.difficulty != null) m.set(it.key.toLowerCase(), it.difficulty);
    }
    for (const g of d.vp_groups) for (const p of g.problems) if (p.difficulty != null) m.set(p.key.toLowerCase(), p.difficulty);
    return m;
  });
  effect(() => benchDifficulties.set(practiceDifficultyByKey()));
  /** Opens (creating on first use) the row's practice folder; its directory or nothing. */
  const ensureFolder = (req: BenchOpenRequest): string | undefined => {
    const res = parseRes<BenchDetail>(preview.practiceOpen(JSON.stringify({ target: req.target, title: req.title, url: req.url })));
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error });
      return undefined;
    }
    practiceLocalRevision.set(practiceLocalRevision() + 1);
    return res.data.dir;
  };
  const openRow = (req: BenchOpenRequest) => {
    const dir = ensureFolder(req);
    if (dir) openProblem(dir, { key: req.markKey, upsolve: req.upsolve });
  };
  const openRowInEditor = (req: BenchOpenRequest) => {
    const dir = ensureFolder(req);
    if (!dir) return;
    openInEditor(dir);
    openProblem(dir, { key: req.markKey, upsolve: req.upsolve });
  };


  effect(() => {
    void revision();
    void workspaceVersion();
    void pluginsRevision();
    void reloadTick();
    void practiceRevision();
    void practiceLocalRevision();
    if (!props.active) return;
    loadPractice();
  });

  const setPracticeStatus = (key: string, status: PracticeStatus | "clear") => {
    const res = props.setPracticeStatus
      ? props.setPracticeStatus(key, status)
      : preview.trainingPracticeSetStatus(key, status);
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error || t("training.practice.saveFailed") });
      return;
    }
    reloadTick.set(reloadTick() + 1);
  };

  const setPracticeStatusMany = (changes: readonly { key: string; status: PracticeStatus | "clear" }[]) => {
    for (const c of changes) {
      const res = props.setPracticeStatus
        ? props.setPracticeStatus(c.key, c.status)
        : preview.trainingPracticeSetStatus(c.key, c.status);
      if (!res.ok) {
        showToast({ tone: "issues", text: res.error || t("training.practice.saveFailed") });
        break;
      }
    }
    reloadTick.set(reloadTick() + 1);
  };

  // A loose problem's sheet group: the first sheet that lists it.
  const sheetByKey = computed(() => {
    const map = new Map<string, string>();
    for (const sheet of progression()?.sheets ?? []) {
      const name = resolveLocalized(sheet.name);
      for (const sec of sheet.sections) {
        for (const item of sec.items) {
          if (!item.platform || !item.problem_key) continue;
          const key = `${item.platform}:${item.problem_key}`.trim().toLowerCase();
          if (!map.has(key)) map.set(key, name);
        }
      }
    }
    return map;
  });

  const vpOpen = () => Boolean(activeVpSessionId()) && vpInTraining() && tab() === "practice";

  // Reload active data when view is active or workspace/filter inputs change.
  effect(() => {
    void revision();
    void workspaceVersion();
    void pluginsRevision();
    void snippetsRevision();
    void reloadTick();
    void selectedPreset();
    if (!props.active) return;
    loadOjSources();
    loadDashboard();
    void loadProgression();
  });

  effect(() => {
    void revision();
    void workspaceVersion();
    void reloadTick();
    void subFilter();
    void subOffset();
    if (!props.active || tab() !== "practice" || practiceSubTab() !== "submissions") return;
    loadSubmissions();
  });

  // 「下一场」 on the overview (Phase 10 §1.1): the earliest upcoming contest, refreshed with the data.
  const nextContest = signal<ContestCalendarItem | undefined>(undefined);
  effect(() => {
    void revision();
    void pluginsRevision();
    void reloadTick();
    if (!props.active || tab() !== "overview") return;
    const now = Math.floor(Date.now() / 1000);
    const items = (props.fetchContests ?? loadContestCalendar)(null, false);
    const upcoming = items.filter((c) => c.start_time > now).sort((a, b) => a.start_time - b.start_time);
    nextContest.set(upcoming[0]);
  });

  const hasConfiguredAccounts = computed(() => {
    if ((dashboard()?.accounts.length ?? 0) > 0) return true;
    return ojSources().some((s) => s.handle.length > 0);
  });

  const hasAnyOverviewData = computed(() => {
    const cur = dashboard();
    if (!cur) return false;
    return (
      cur.accounts.length > 0 ||
      Boolean(cur.has_local_records) ||
      cur.kpi.total_ac > 0 ||
      cur.kpi.total_submissions > 0 ||
      cur.rating_series.length > 0
    );
  });

  const showingOnboarding = computed(() => tab() === "overview" && !hasAnyOverviewData());

  const knownSubmissionPlatforms = computed(() => {
    const set = new Set<string>();
    for (const s of ojSources()) {
      if (s.id) set.add(s.id);
    }
    for (const a of dashboard()?.accounts ?? []) {
      if (a.platform) set.add(a.platform);
    }
    for (const r of submissions().items) {
      if (r.platform) set.add(r.platform);
    }
    if (dashboard()?.has_local_records || submissions().items.some((r) => r.platform === "local")) {
      set.add("local");
    }
    if (subFilter().platform) set.add(subFilter().platform);
    return [...set].sort();
  });

  const runSync = async () => {
    if (syncing() || !hasConfiguredAccounts()) return;
    syncing.set(true);
    showToast({
      tone: "info",
      text: zhEn("正在同步…", "Syncing…"),
      durationMs: 60_000,
    });
    try {
      const report = await preview.syncOj(null, false);
      if (report.error) {
        showToast({ tone: "issues", text: report.error });
        return;
      }
      const platforms = report.platforms ?? [];
      const totalSubs = platforms.reduce((acc, p) => acc + p.submissionsSynced, 0);
      const failed = platforms.filter((p) => !p.ok);
      if (platforms.length === 0) {
        showToast({ tone: "info", text: zhEn("先填写账号", "Configure an account first") });
      } else if (failed.length > 0) {
        showToast({
          tone: "issues",
          text: t("settings.plugins.syncPartialFailure", {
            failed: failed.map((f) => f.platform).join(", "),
          }),
        });
      } else {
        const fallbackText =
          totalSubs > 0
            ? zhEn(`已同步，新增 ${totalSubs} 条提交`, `Synced, ${totalSubs} new submissions`)
            : zhEn("已是最新", "Already up to date");
        const progRes = await loadProgression({ notifyNew: true });
        if (!progRes.toasted) {
          showToast({ tone: "success", text: fallbackText });
        }
      }
      refresh();
      loadOjSources();
      reloadTick.set(reloadTick() + 1);
    } catch (err) {
      showToast({
        tone: "issues",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      syncing.set(false);
    }
  };

  const applyDrilldown = (nextFilter: SubmissionsFilter) => {
    subFilter.set(nextFilter);
    subOffset.set(0);
    practiceSubTab.set("submissions");
    tab.set("practice");
  };

  const handleDrilldownLevel = (level: number) => {
    applyDrilldown(drilldownFromLevel(level));
  };

  // P-1 / R2-4: OJ tags read through the built-in tag names first (generic tags: `math` -> 数学),
  // then the skill tree's aliases for specific ones (`segtree` -> 线段树), else as the OJ wrote them.
  const skillTagNames = computed(() => {
    const map = new Map<string, string>();
    for (const node of progression()?.nodes ?? []) {
      const name = resolveLocalized(node.name);
      if (!name) continue;
      for (const tag of node.tags) {
        const k = tag.trim().toLowerCase();
        if (k && !map.has(k)) map.set(k, name);
      }
    }
    return map;
  });
  const tagDisplayName = (tag: string): string | undefined => {
    const builtin = formatTagLabel(tag, isEn());
    if (builtin !== tag) return builtin;
    return isEn() ? undefined : skillTagNames().get(tag.trim().toLowerCase());
  };

  const handleDrilldownTag = (tag: string) => {
    applyDrilldown(drilldownFromTag(tag));
  };

  const handleDrilldownSkillNode = (node: SkillNodeState) => {
    applyDrilldown(drilldownFromSkillNode(node));
  };

  const openProblemEditorial = (problemId: string) => {
    if (props.onOpenProblem) {
      props.onOpenProblem(problemId, { initialTab: "editorial" });
    } else {
      openStudio({
        target: "problem",
        id: problemId,
        initialTab: "editorial",
      });
    }
  };

  const openSnippet = (slug: string) => {
    if (props.onOpenSnippet) {
      props.onOpenSnippet(slug);
    } else {
      jumpToSnippet(slug);
    }
  };

  const warningKey = (w: ConfigFileIssue) => `${w.file}:${w.line ?? ""}:${w.message}`;
  const activeWarning = computed<ConfigFileIssue | undefined>(() => {
    const w = progression()?.warnings?.[0];
    return w && warningKey(w) !== dismissedWarningKey() ? w : undefined;
  });

  const unreadAchievementsCount = computed(() => {
    const p = progression();
    if (!p) return 0;
    return Math.max(p.achievement_summary.unread_count, p.newly_unlocked.length);
  });

  const tabItems = computed(() => [
    { value: "overview" as const, label: t("training.tab.overview"), testID: "training-tab-overview" },
    { value: "practice" as const, label: t("training.tab.practice"), testID: "training-tab-practice" },
    {
      value: "progression" as const,
      label: t("training.tab.progression"),
      testID: "training-tab-progression",
      // One dot at a time (8D §9.3): on the tab until the user is inside Growth.
      dot: unreadAchievementsCount() > 0 && tab() !== "progression",
    },
  ]);

  const practiceSubItems = computed(() => [
    { value: "upsolve" as const, label: t("training.practice.sub.upsolve"), testID: "practice-subtab-upsolve" },
    { value: "submissions" as const, label: t("training.practice.sub.submissions"), testID: "practice-subtab-submissions" },
  ]);

  const progressionSubItems = computed(() => [
    { value: "skills" as const, label: t("training.progression.subSkills"), testID: "progression-subtab-skills" },
    { value: "sheets" as const, label: t("training.progression.subSheets"), testID: "progression-subtab-sheets" },
    {
      value: "achievements" as const,
      label: t("training.progression.subAchievements"),
      testID: "progression-subtab-achievements",
      dot: unreadAchievementsCount() > 0,
    },
  ]);

  const presetMenuEntries = computed<MenuEntry[]>(() => {
    const p = progression();
    if (!p) return [];
    return p.available_presets.map((opt) => ({
      id: opt.id,
      label: resolveLocalized(opt.name) || opt.id,
      checked: opt.id === p.active_preset_id,
    }));
  });

  const syncTooltipLabel = () =>
    `${t("training.sync")}　${t("settings.plugins.lastSyncedAt", {
      time: formatSyncTimestamp(
        globalLastSyncedAt() ?? dashboard()?.last_synced_at,
        t("settings.plugins.neverSynced"),
      ),
    })}`;

  const readOnly = () => info().readOnly;

  return (
    <View
      testID="training-view"
      onLayout={(e) => {
        if (e.bounds.size.width > 0 && Math.abs(e.bounds.size.width - viewWidth()) > 1) {
          viewWidth.set(e.bounds.size.width);
        }
      }}
      style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column", position: "relative" }}
      class="bg-card"
    >
      {/* The space's sub-pages (Phase 9D G-1): underline tabs left, page-level controls right */}
      <SpaceTabs
        testID="training-topbar"
        items={tabItems()}
        value={tab()}
        onChange={(next) => tab.set(next)}
        trailing={
          <>
              <If when={hasConfiguredAccounts()}>
                <IconBtn
                  testID="training-sync-btn"
                  icon="refreshCw"
                  disabled={syncing()}
                  tooltip={tip(syncTooltipLabel(), undefined, "bottom")}
                  style={
                    syncing()
                      ? {
                          animationName: "spin",
                          animationDuration: 700,
                          animationIterationCount: "infinite",
                          animationTimingFunction: "linear",
                          animationFrameRate: 30,
                        }
                      : undefined
                  }
                  onPress={() => void runSync()}
                />
              </If>

          </>
        }
      />

      {/* Active tab body: full-width Scroll (scrollbar flush right) with centered maxWidth 1120 content inside each tab */}
      <View
        testID="training-body"
        style={{ flex: 1, minHeight: 0, overflow: "hidden", flexDirection: "column" }}
      >
        <If when={tab() === "overview"}>
          <OverviewTab
            data={dashboard()}
            progression={progression()}
            practice={practice()}
            runningVp={hasRunningVp() ? runningVpSession() : null}
            ojSources={ojSources()}
            hasConfiguredAccounts={hasConfiguredAccounts()}
            window={windowVal()}
            onWindowChange={(w) => windowVal.set(w)}
            onDrilldownLevel={handleDrilldownLevel}
            onDrilldownTag={handleDrilldownTag}
            tagName={tagDisplayName}
            onOpenSkillTree={openSkillTree}
            onOpenAchievements={openAchievements}
            onOpenVp={(id) => {
              activeVpSessionId.set(id);
              practiceSubTab.set("upsolve");
              tab.set("practice");
            }}
            onOpenPractice={(contestId) => {
              practiceSubTab.set("upsolve");
              if (contestId) {
                practiceFocus.set({ contestId, seq: Date.now() });
              }
              tab.set("practice");
            }}
            onOpenManualLog={() => manualLogOpen.set(true)}
            nextContest={nextContest()}
            onOpenSchedule={() => goInfo("schedule")}
            onAccountConfigured={() => {
              loadOjSources();
              reloadTick.set(reloadTick() + 1);
              void runSync();
            }}
          />
        </If>

        <If when={tab() === "practice"}>
          <SubTabs
            testID="practice-subtabs"
            bordered
            items={practiceSubItems()}
            value={practiceSubTab()}
            onChange={(sub) => practiceSubTab.set(sub)}
            trailingFills={practiceSubTab() === "upsolve"}
            trailing={
              <If when={practiceSubTab() === "upsolve"}>
                <View style={{ width: SPACE[16] }} />
                <PracticeListControls filter={practiceFilter()} onFilter={(f) => practiceFilter.set(f)} groupBy={practiceGroupBy()} onGroupBy={setPracticeGroupBy} />
                <View style={{ flex: 1 }} />
                <SearchInput
                  testID="practice-search"
                  value={practiceQuery()}
                  onChange={(v) => practiceQuery.set(v)}
                  placeholder={t("training.practice.search")}
                  style={{ width: isNarrowToolbar() ? 140 : 220, flexShrink: 1, minWidth: 100 }}
                />
                <If
                  when={!readOnly()}
                  else={
                    <Btn
                      testID="training-manual-log-btn"
                      label={isNarrowToolbar() ? undefined : t("training.practice.add")}
                      tooltip={isNarrowToolbar() ? tip(t("training.practice.add"), undefined, "bottom") : undefined}
                      icon="plus"
                      variant="primary"
                      disabled
                      onPress={() => {}}
                    />
                  }
                >
                  <AppMenu
                    entries={[
                      { id: "manual", label: t("training.practice.addSingleProblem"), icon: "plus" },
                      { id: "import-contest", label: t("training.practice.importOfficialContest"), icon: "listPlus" },
                      { separator: true, id: "sep-companion" },
                      { id: "companion", label: t("training.practice.receiveFromBrowser"), checked: companionOn(), note: companionNote() },
                    ]}
                    align="end"
                    minWidth={220}
                    onSelect={(id) => {
                      if (id === "manual") newProblemOpen.set(true);
                      else if (id === "import-contest") importContestOpen.set(true);
                      else if (id === "companion") setCompanionEnabled(!companionOn());
                    }}
                    trigger={
                      <View
                        testID="training-manual-log-btn"
                        tooltip={isNarrowToolbar() ? tip(t("training.practice.add"), undefined, "bottom") : undefined}
                        class={`bg-primary hover:opacity-92 active:opacity-85 ${FOCUS_RING}`}
                        style={{
                          height: CONTROL.md,
                          paddingLeft: SPACE[8],
                          paddingRight: SPACE[8],
                          borderRadius: RADIUS.sm,
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[4],
                          flexShrink: 0,
                          ...colorTransition(),
                        }}
                      >
                        <Icon name="plus" size="sm" tone="primary-foreground" />
                        <If when={!isNarrowToolbar()}>
                          <Text
                            style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }}
                            class="text-primary-foreground"
                          >
                            {t("training.practice.add")}
                          </Text>
                        </If>
                        <Icon name="chevronDown" size="sm" tone="primary-foreground" />
                      </View>
                    }
                  />
                </If>
              </If>
            }
          />
          <If when={!vpOpen() && hasRunningVp()}>
            {() => {
              const s = runningVpSession()!;
              return (
                <View
                  testID="training-running-vp-bar"
                  class="bg-primary/8 border-b border-border"
                  style={{
                    height: CONTROL.lg + SPACE[4],
                    paddingLeft: SPACE[20],
                    paddingRight: SPACE[20],
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[12],
                    flexShrink: 0,
                  }}
                >
                  <Icon name="play" size="sm" tone="primary" />
                  <Text
                    style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                    class="text-primary"
                  >
                    {t("training.practice.runningVp")}
                  </Text>
                  <TruncText
                    style={{ ...TYPE.body, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                    class="text-foreground"
                  >
                    {s.contest_title || s.contest_id}
                  </TruncText>
                  <Text
                    testID="training-running-vp-remaining"
                    style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }}
                    class="text-muted-foreground"
                  >
                    {t("training.practice.remaining", { time: formatClockHms(runningVpRemaining()) })}
                  </Text>
                  <Btn
                    testID="training-running-vp-resume"
                    size="sm"
                    variant="primary"
                    label={t("info.board.resumeVp")}
                    onPress={() => activeVpSessionId.set(s.id)}
                  />
                </View>
              );
            }}
          </If>
        </If>

        <If when={tab() === "practice" && practiceSubTab() === "upsolve"}>
          <PracticeTab
            data={practice()}
            query={practiceQuery()}
            readOnly={readOnly()}
            filter={practiceFilter()}
            groupBy={practiceGroupBy()}
            sheetOf={(key) => sheetByKey().get(key.toLowerCase())}
            focus={practiceFocus()}
            onSetStatus={setPracticeStatus}
            onSetStatusMany={setPracticeStatusMany}
            onOpenVp={(id) => activeVpSessionId.set(id)}
            onOpenLibrary={(id) => openStudio({ target: "problem", id })}
            onAdd={() => newProblemOpen.set(true)}
            onBrowseBoards={() => goInfo("board")}
            onClearQuery={() => practiceQuery.set("")}
            onChanged={() => reloadTick.set(reloadTick() + 1)}
            bindContest={props.bindContest}
            bindProblem={props.bindProblem}
            onOpenBench={openRow}
            editGroups={props.editPracticeGroups}
            setDifficulty={props.setTrainingDifficulty}
            onOpenInEditor={openRowInEditor}
          />
        </If>

        <If when={tab() === "progression"}>
          <SubTabs
            testID="progression-subtabs"
            bordered
            items={progressionSubItems()}
            value={progressionSubTab()}
            onChange={(sub) => progressionSubTab.set(sub)}
            trailing={
              <If when={progressionSubTab() === "skills" && (progression()?.available_presets.length ?? 0) > 1}>
                <AppMenu
                  entries={presetMenuEntries()}
                  align="end"
                  minWidth={200}
                  onSelect={(presetId) => {
                    selectedPreset.set(presetId);
                    selectedNodeId.set(null);
                  }}
                  trigger={
                    <View
                      testID="progression-preset-menu"
                      class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                      style={{
                        height: CONTROL.md,
                        maxWidth: isNarrowToolbar() ? 120 : 180,
                        paddingLeft: SPACE[8],
                        paddingRight: SPACE[8],
                        borderRadius: RADIUS.sm,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[6],
                        ...colorTransition(),
                      }}
                    >
                      <TruncText
                        style={[TYPE.caption, { flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                        class="text-foreground"
                      >
                        {resolveLocalized(progression()?.active_preset_name) || progression()?.active_preset_id || ""}
                      </TruncText>
                      <Chevron />
                    </View>
                  }
                />
              </If>
            }
          />
        </If>

        <If when={tab() === "progression" && progressionError()}>
          <ProgressionErrorState
            error={progressionError()!}
            onRetry={() => void loadProgression()}
          />
        </If>

        <If when={tab() === "progression" && !progressionError() && activeWarning()}>
          <ProgressionWarningBar
            issue={activeWarning()!}
            onDismiss={() => dismissedWarningKey.set(warningKey(activeWarning()!))}
          />
        </If>

        <If when={tab() === "progression" && !progressionError()}>
          <If when={progressionSubTab() === "skills"}>
            <SkillTreePane
              progression={progression()}
              selectedDomainId={selectedDomainId()}
              selectedNodeId={selectedNodeId()}
              readOnly={readOnly()}
              inPracticeKeys={inPracticeKeys()}
              onSelectDomain={(domId) => selectedDomainId.set(domId)}
              onSelectNode={(nodeId) => selectedNodeId.set(nodeId)}
              onSetNodeStatus={handleSetSkillStatus}
              onSetDomainStatus={handleSetDomainSkillStatus}
              onToggleSheetItemAc={handleToggleSheetItemAc}
              onAddSheetItemToPractice={handleAddSheetItemToPractice}
              onOpenSheetSection={openSheetSection}
              onDrilldownNode={handleDrilldownSkillNode}
              onOpenSnippet={openSnippet}
              onOpenWiki={(target) => goInfoWiki(target)}
              onOpenProblemEditorial={openProblemEditorial}
            />
          </If>
          <If when={progressionSubTab() === "sheets"}>
            <ProblemSheetsPane
              progression={progression()}
              selectedSheetId={selectedSheetId()}
              focusedSectionId={focusedSectionId()}
              readOnly={readOnly()}
              inPracticeKeys={inPracticeKeys()}
              resolveProblemUrl={props.resolveProblemUrl}
              onSelectSheet={(sid) => selectedSheetId.set(sid)}
              onFocusSection={(secId) => focusedSectionId.set(secId)}
              onJumpToSkillNode={jumpToSkillNodeFromSheet}
              onToggleItemAc={handleToggleSheetItemAc}
              onAddItemToPractice={handleAddSheetItemToPractice}
              onOpenProblemEditorial={openProblemEditorial}
              onCreateSheet={handleCreateSheet}
              onAddSection={handleAddSheetSection}
              onAddItem={handleAddSheetItem}
            />
          </If>
          <If when={progressionSubTab() === "achievements"}>
            <AchievementsPane
              progression={progression()}
              active={props.active && tab() === "progression" && progressionSubTab() === "achievements"}
              onMarkSeen={handleMarkAchievementsSeen}
            />
          </If>
        </If>

        <If when={tab() === "practice" && practiceSubTab() === "submissions"}>
          <SubmissionsTab
            page={submissions()}
            platforms={knownSubmissionPlatforms()}
            filter={subFilter()}
            hasConfiguredAccounts={hasConfiguredAccounts()}
            inPracticeKeys={inPracticeKeys()}
            onOpenImportContest={() => importContestOpen.set(true)}
            submitRecord={props.submitManualLog}
            onFilterChange={(next) => {
              subFilter.set(next);
              subOffset.set(0);
            }}
            onPageChange={(nextOffset) => subOffset.set(nextOffset)}
            onReload={() => reloadTick.set(reloadTick() + 1)}
            tagName={tagDisplayName}
          />
        </If>

      </View>

      {/* A VP covers the whole space (Phase 10 §2.4); 「←」 returns to 做题. */}
      <If when={vpOpen()}>
        <View class="bg-card" style={{ position: "absolute", left: 0, top: 0, right: 0, bottom: 0 }}>
          <VpView
            sessionId={activeVpSessionId() ?? ""}
            active={props.active}
            onBack={() => {
              activeVpSessionId.set(null);
              reloadTick.set(reloadTick() + 1);
            }}
          />
        </View>
      </If>

      <NewProblemModal
        open={newProblemOpen()}
        onClose={() => newProblemOpen.set(false)}
        create={props.practiceNew}
        onCreated={(made) => {
          reloadTick.set(reloadTick() + 1);
          practiceLocalRevision.set(practiceLocalRevision() + 1);
          openProblem(made.dir, { key: made.log_key, upsolve: false });
        }}
      />

      <ManualLogModal
        open={manualLogOpen()}
        onClose={() => manualLogOpen.set(false)}
        submitRecord={props.submitManualLog}
        resolveProblemUrl={props.resolveProblemUrl}
        onSaved={() => {
          reloadTick.set(reloadTick() + 1);
          void loadProgression({ notifyNew: true }).then((progRes) => {
            if (!progRes.toasted) {
              showToast({
                tone: "success",
                text: t("training.manualLog.savedToast"),
              });
            }
          });
        }}
      />

      <ImportContestUpsolveModal
        open={importContestOpen()}
        onClose={() => importContestOpen.set(false)}
        fetchRecentContests={props.fetchRecentOfficialContests}
        importContest={props.importContestUpsolve}
        onImported={() => {
          practiceSubTab.set("upsolve");
          reloadTick.set(reloadTick() + 1);
        }}
      />
    </View>
  );
}

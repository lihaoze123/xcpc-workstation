// Headless test harness for all five Info & Training destructive confirmation flows
// (`BoardView`, `VpView`, `SourceManagerModal`, `PracticeTab` delete group & remove from practice).

import "./theme";
import { mount, signal, Storage, Text, View } from "nsh";
import { Menu as DesktopMenu, type MenuItem } from "nsh/desktop";
import type {
  BoardContestSummaryJs,
  BoardStandingsJs,
  InfoSourceJs,
  VpRunJs,
  VpSessionJs,
} from "xcpc-workstation/native";
import { languagePref } from "./i18n";
import { BoardView } from "./info/BoardView";
import { SourceManagerModal } from "./info/SourceManagerModal";
import { VpView } from "./info/VpView";
import { Btn } from "./kit";
import { boardOpenContestId } from "./info/infoStore";
import { preview } from "./store/bridge";
import { ToastHost } from "./Toast";
import { SPACE } from "./tokens";
import { PracticeTab } from "./training/PracticeTab";
import type { PracticeGroupBy } from "./training/practiceGroups";
import type { PracticeView } from "./training/types";

type HarnessMode = "board" | "vp" | "sources" | "practice";

const mode = signal<HarnessMode | null>(null);
languagePref.set("zh-CN");

// ── Fixtures ──────────────────────────────────────────────────────────────────

const BOARD_CONTEST: BoardContestSummaryJs = {
  id: "icpc-nanjing-2025",
  sourceId: "board-1",
  title: "2025 ICPC 南京站",
  year: 2025,
  startTime: 1_760_000_000,
  durationSeconds: 18000,
  frozenSeconds: 3600,
  problemCount: 2,
  meta: {
    id: "icpc-nanjing-2025",
    sourceId: "board-1",
    title: "2025 ICPC 南京站",
    year: 2025,
    group: ["ICPC", "2025"],
    shortTitle: "南京站",
    startTime: 1_760_000_000,
    durationSeconds: 18000,
    frozenSeconds: 3600,
    problemCount: 2,
    problemLabels: ["A", "B"],
    penaltyMinutes: 20,
  },
  isCached: true,
};

const INITIAL_BOARD_SESSIONS: VpSessionJs[] = [
  {
    id: "vp-1",
    contestId: "icpc-nanjing-2025",
    contestTitle: "2025 ICPC 南京站",
    teamName: "Alpha Team",
    startedAt: 1_760_000_000,
    endedAt: 1_760_018_000,
    elapsedSeconds: 18000,
    applyFreeze: true,
    ruleSet: "original",
    finalRank: 12,
    finalMedal: "gold",
    solvedCount: 2,
    penaltyMinutes: 120,
  },
];

const LIVE_VP_SESSION: VpSessionJs = {
  id: "vp-live-1",
  contestId: "icpc-nanjing-2025",
  contestTitle: "2025 ICPC 南京站",
  teamName: "Alpha Team",
  startedAt: 1_760_000_000,
  endedAt: null,
  elapsedSeconds: 600,
  applyFreeze: true,
  ruleSet: "original",
  finalRank: null,
  finalMedal: null,
  solvedCount: 1,
  penaltyMinutes: 2,
};

const INITIAL_VP_RUNS: VpRunJs[] = [
  {
    id: "run-1",
    sessionId: "vp-live-1",
    problemIndex: 0,
    timestampSeconds: 125,
    status: "AC",
    source: "manual",
  },
];

function makeLiveStandings(runs: readonly VpRunJs[]): BoardStandingsJs {
  const solvedA = runs.some((r) => r.problemIndex === 0 && r.status === "AC");
  return {
    contestId: "icpc-nanjing-2025",
    title: "2025 ICPC 南京站",
    cutoffSeconds: 600,
    durationSeconds: 18000,
    frozenSeconds: 3600,
    isFrozen: false,
    ruleSet: "original",
    totalTeams: 1,
    officialTeams: 1,
    unofficialTeams: 0,
    organizationCount: 1,
    rows: [],
    virtualRow: {
      rank: 1,
      officialRank: 1,
      schoolRank: 1,
      isUnofficial: false,
      teamId: "virtual",
      teamName: "Alpha Team",
      organization: null,
      isVirtual: true,
      solved: solvedA ? 1 : 0,
      penaltyMinutes: solvedA ? 2 : 0,
      lastAcSeconds: solvedA ? 125 : 0,
      medal: null,
      cells: [
        {
          problemIndex: 0,
          status: solvedA ? "accepted" : "untried",
          attempts: solvedA ? 1 : 0,
          pendingAttempts: 0,
          acTimeSeconds: solvedA ? 125 : undefined,
          acTimeMinutes: solvedA ? 2 : undefined,
          isFirstBlood: false,
        },
      ],
    },
    problemStats: [
      { problemIndex: 0, label: "A", solvedCount: solvedA ? 1 : 0, attemptedTeams: solvedA ? 1 : 0, totalSubmissions: runs.length, solveRate: solvedA ? 1 : 0 },
    ],
    medalLines: {},
    upsolveRecommendations: [],
  };
}

const INITIAL_SOURCES: InfoSourceJs[] = [
  {
    id: "feed-1",
    kind: "feed_url",
    name: "选手博客",
    url: "https://blog.example.com/feed.xml",
    enabled: true,
    ttlSeconds: 1800,
    consecutiveFailures: 0,
    createdAt: 1700000000,
  },
];

function makeInitialPractice(): PracticeView {
  return {
    vpGroups: [],
    loose: [
      {
        key: "codeforces:1900a",
        platform: "codeforces",
        problemKey: "1900A",
        title: "Cover in Water",
        url: "https://codeforces.com/problemset/problem/1900/A",
        difficulty: 1,
        status: "todo",
        addedAt: 1764460800,
        updatedAt: 1764460800,
      },
      {
        key: "luogu:p3374",
        platform: "luogu",
        problemKey: "P3374",
        title: "树状数组 1",
        url: "https://www.luogu.com.cn/problem/P3374",
        difficulty: 2,
        status: "todo",
        addedAt: 1764500000,
        updatedAt: 1764500000,
      },
      {
        key: "atcoder:abc350_a",
        platform: "atcoder",
        problemKey: "abc350_a",
        title: "Past ABCs",
        url: "https://atcoder.jp/contests/abc350/tasks/abc350_a",
        difficulty: 1,
        status: "todo",
        addedAt: 1764400000,
        updatedAt: 1764400000,
      },
    ],
    done: [],
    customGroups: [
      {
        name: "DP专题",
        keys: ["codeforces:1900a", "luogu:p3374"],
      },
    ],
  };
}

// ── Shared reactive test state & native stubs ─────────────────────────────────

const boardSessions = signal<VpSessionJs[]>([...INITIAL_BOARD_SESSIONS]);
const deletedSessionIds = signal<string[]>([]);

const vpRuns = signal<VpRunJs[]>([...INITIAL_VP_RUNS]);
const deletedRunIds = signal<string[]>([]);
const standingsCalls = signal(0);
const vpBackCalls = signal(0);

const sourcesList = signal<InfoSourceJs[]>([...INITIAL_SOURCES]);
const removedSourceIds = signal<string[]>([]);
const sourceChangedCalls = signal(0);
const sourceCloseCalls = signal(0);
const sourceModalOpen = signal(true);

const practiceData = signal<PracticeView>(makeInitialPractice());
const practiceGroupBy = signal<PracticeGroupBy>("group");
const deletedGroups = signal<string[]>([]);
const clearedStatusKeys = signal<string[]>([]);

interface CapturedItem {
  label: string;
  destructive: boolean;
  onSelect?: () => void;
}
const capturedMenu = signal<CapturedItem[]>([]);

function flattenMenuItems(items: readonly MenuItem[]): CapturedItem[] {
  const out: CapturedItem[] = [];
  for (const it of items) {
    if ("type" in it && it.type === "separator") continue;
    if ("label" in it && typeof it.label === "string") {
      out.push({
        label: it.label,
        destructive: Boolean("destructive" in it && it.destructive),
        onSelect: "onSelect" in it ? it.onSelect : undefined,
      });
    }
  }
  return out;
}

(DesktopMenu as unknown as { popup: (items: readonly MenuItem[]) => Promise<void> }).popup = async (items) => {
  capturedMenu.set(flattenMenuItems(items));
};

const p = preview as unknown as Record<string, (...args: unknown[]) => unknown>;
p.infoListBoards = () => ({ ok: true, contests: [BOARD_CONTEST], error: null, code: null });
p.infoListBoardDirectory = () => ({
  ok: true,
  tabs: [
    {
      key: "ICPC",
      count: 1,
      sections: [
        {
          key: "ICPC::2025",
          boardType: "ICPC",
          label: "2025",
          entries: [{ contest: BOARD_CONTEST, warmup: null }],
        },
      ],
    },
  ],
  error: null,
  code: null,
});
p.infoListVpSessions = () => ({ ok: true, sessions: boardSessions(), error: null, code: null });
p.infoDeleteVpSession = (id: unknown) => {
  const sid = String(id);
  deletedSessionIds.set([...deletedSessionIds(), sid]);
  boardSessions.set(boardSessions().filter((s) => s.id !== sid));
  return { ok: true, deleted: true, error: null, code: null };
};
p.infoGetVpSession = () => ({ ok: true, session: { ...LIVE_VP_SESSION }, error: null, code: null });
p.infoListVpRuns = () => ({ ok: true, runs: vpRuns(), error: null, code: null });
p.infoComputeVpStandingsAsync = async () => {
  standingsCalls.set(standingsCalls() + 1);
  return { ok: true, standings: makeLiveStandings(vpRuns()), error: null, code: null };
};
p.infoDeleteVpRun = (_sessionId: unknown, runId: unknown) => {
  const rid = String(runId);
  deletedRunIds.set([...deletedRunIds(), rid]);
  vpRuns.set(vpRuns().filter((r) => r.id !== rid));
  return { ok: true, deleted: true, error: null, code: null };
};
p.infoUpdateVpElapsed = () => ({ ok: true, session: { ...LIVE_VP_SESSION }, error: null, code: null });
p.infoRemoveSource = (id: unknown) => {
  const sid = String(id);
  removedSourceIds.set([...removedSourceIds(), sid]);
  sourcesList.set(sourcesList().filter((s) => s.id !== sid));
  return { ok: true, deleted: true, error: null, code: null };
};
p.trainingPractice = () => ({ ok: false, view: null, error: null, code: null });
p.trainingContestBindingAsync = async () => ({ ok: true, binding: null, error: null, code: null });

void Promise.all([Storage.getItem("mode"), Storage.getItem("lang")]).then(([m, lang]) => {
  languagePref.set(lang === "en" ? "en" : "zh-CN");
  const resolved = (m as HarnessMode | null) ?? "board";
  if (resolved === "board") boardOpenContestId.set(BOARD_CONTEST.id);
  mode.set(resolved);
});

function DeleteConfirmationHarness() {
  return (
    <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }} class="bg-card" testID="delete-confirm-harness">
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], padding: SPACE[6] }}>
        <Btn
          testID="harness-toggle-lang"
          size="sm"
          variant="outline"
          label={languagePref() === "en" ? "zh-CN" : "en"}
          onPress={() => languagePref.set(languagePref() === "en" ? "zh-CN" : "en")}
        />
        <If when={mode() === "board"}>
          <Text testID="harness-board-status">{`deleted-sessions:${deletedSessionIds().join(",")}`}</Text>
        </If>
        <If when={mode() === "vp"}>
          <Text testID="harness-vp-status">{`deleted-runs:${deletedRunIds().join(",")};standings:${standingsCalls()};back:${vpBackCalls()}`}</Text>
        </If>
        <If when={mode() === "sources"}>
          <Text testID="harness-sources-status">{`removed:${removedSourceIds().join(",")};changed:${sourceChangedCalls()};closed:${sourceCloseCalls()}`}</Text>
        </If>
        <If when={mode() === "practice"}>
          <Text testID="harness-practice-status">{`deleted-groups:${deletedGroups().join(",")};cleared:${clearedStatusKeys().join(",")}`}</Text>
        </If>
      </View>

      <If when={mode() === "practice" && capturedMenu().length > 0}>
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4], paddingHorizontal: SPACE[6] }} testID="harness-captured-menu">
          {capturedMenu().map((it, idx) => (
            <Btn
              testID={`harness-menu-item-${idx}`}
              size="sm"
              variant="outline"
              label={`${it.label}${it.destructive ? "[destructive]" : "[normal]"}`}
              onPress={() => {
                const fn = it.onSelect;
                capturedMenu.set([]);
                fn?.();
              }}
            />
          ))}
        </View>
      </If>

      <View style={{ flex: 1, minHeight: 0 }}>
        <If when={mode() === "board"}>
          <BoardView active onOpenSourceManager={() => {}} onBrowsePacks={() => {}} />
        </If>
        <If when={mode() === "vp"}>
          <VpView sessionId={LIVE_VP_SESSION.id} active onBack={() => vpBackCalls.set(vpBackCalls() + 1)} />
        </If>
        <If when={mode() === "sources"}>
          <SourceManagerModal
            open={sourceModalOpen()}
            initialMode="feed"
            onClose={() => {
              sourceCloseCalls.set(sourceCloseCalls() + 1);
              sourceModalOpen.set(false);
            }}
            sources={sourcesList()}
            onChanged={() => sourceChangedCalls.set(sourceChangedCalls() + 1)}
            onGetMore={() => {}}
          />
        </If>
        <If when={mode() === "practice"}>
          <PracticeTab
            data={{ status: "ready", data: practiceData() }}
            readOnly={false}
            filter="all"
            groupBy={practiceGroupBy()}
            query=""
            onFilterChange={() => {}}
            onGroupByChange={(g) => practiceGroupBy.set(g)}
            onQueryChange={() => {}}
            onClearQuery={() => {}}
            onRetry={() => {}}
            onAdd={() => {}}
            onChanged={() => {}}
            onOpenVp={() => {}}
            onOpenLibrary={() => {}}
            onSetStatus={() => {}}
            onSetStatusMany={(updates) => {
              const cleared = updates.filter((u) => u.status === "clear").map((u) => u.key);
              clearedStatusKeys.set([...clearedStatusKeys(), ...cleared]);
              const clearedSet = new Set(cleared);
              const cur = practiceData();
              practiceData.set({
                ...cur,
                loose: cur.loose.filter((item) => !clearedSet.has(item.key)),
                done: cur.done.filter((item) => !clearedSet.has(item.key)),
              });
            }}
            editGroups={(req) => {
              if (req.op === "delete" && req.name) {
                deletedGroups.set([...deletedGroups(), req.name]);
                const cur = practiceData();
                practiceData.set({
                  ...cur,
                  customGroups: (cur.customGroups ?? []).filter((g) => g.name !== req.name),
                });
              }
              return { ok: true, groups: [], error: null, code: null };
            }}
          />
        </If>
      </View>
      <ToastHost />
    </View>
  );
}

mount(DeleteConfirmationHarness);

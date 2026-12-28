// Headless test harness for all five Info & Training destructive confirmation flows
// (`BoardView`, `VpView`, `SourceManagerModal`, `PracticeTab` delete group & remove from practice).

import "./theme";
import { mount, signal, Storage, Text, View } from "nsh";
import { Menu as DesktopMenu, type MenuItem } from "nsh/desktop";
import { languagePref } from "./i18n";
import { BoardView } from "./info/BoardView";
import { SourceManagerModal } from "./info/SourceManagerModal";
import { VpView } from "./info/VpView";
import type { BoardContestSummary, BoardStandings, InfoSource, VpRun, VpSession } from "./info/types";
import { Btn } from "./kit";
import { boardOpenContestId, preview } from "./store";
import { ToastHost } from "./Toast";
import { SPACE } from "./tokens";
import { PracticeTab } from "./training/PracticeTab";
import type { PracticeGroupBy } from "./training/practiceGroups";
import type { PracticeView } from "./training/types";

type HarnessMode = "board" | "vp" | "sources" | "practice";

const mode = signal<HarnessMode | null>(null);
languagePref.set("zh-CN");

// ── Fixtures ──────────────────────────────────────────────────────────────────

const BOARD_CONTEST: BoardContestSummary = {
  id: "icpc-nanjing-2025",
  source_id: "board-1",
  title: "2025 ICPC 南京站",
  year: 2025,
  start_time: 1_760_000_000,
  duration_seconds: 18000,
  frozen_seconds: 3600,
  problem_count: 2,
  meta: {
    id: "icpc-nanjing-2025",
    source_id: "board-1",
    title: "2025 ICPC 南京站",
    year: 2025,
    group: ["ICPC", "2025"],
    short_title: "南京站",
    start_time: 1_760_000_000,
    duration_seconds: 18000,
    frozen_seconds: 3600,
    problem_count: 2,
    problem_labels: ["A", "B"],
    penalty_minutes: 20,
  },
  is_cached: true,
};

const INITIAL_BOARD_SESSIONS: VpSession[] = [
  {
    id: "vp-1",
    contest_id: "icpc-nanjing-2025",
    contest_title: "2025 ICPC 南京站",
    team_name: "Alpha Team",
    started_at: 1_760_000_000,
    ended_at: 1_760_018_000,
    elapsed_seconds: 18000,
    apply_freeze: true,
    rule_set: "original",
    final_rank: 12,
    final_medal: "gold",
    solved_count: 2,
    penalty_minutes: 120,
  },
];

const LIVE_VP_SESSION: VpSession = {
  id: "vp-live-1",
  contest_id: "icpc-nanjing-2025",
  contest_title: "2025 ICPC 南京站",
  team_name: "Alpha Team",
  started_at: 1_760_000_000,
  ended_at: null,
  elapsed_seconds: 600,
  apply_freeze: true,
  rule_set: "original",
  final_rank: null,
  final_medal: null,
  solved_count: 1,
  penalty_minutes: 2,
};

const INITIAL_VP_RUNS: VpRun[] = [
  {
    id: "run-1",
    session_id: "vp-live-1",
    problem_index: 0,
    timestamp_seconds: 125,
    status: "AC",
    source: "manual",
  },
];

function makeLiveStandings(runs: readonly VpRun[]): BoardStandings {
  const solvedA = runs.some((r) => r.problem_index === 0 && r.status === "AC");
  return {
    contest_id: "icpc-nanjing-2025",
    title: "2025 ICPC 南京站",
    cutoff_seconds: 600,
    duration_seconds: 18000,
    frozen_seconds: 3600,
    is_frozen: false,
    rule_set: "original",
    total_teams: 1,
    official_teams: 1,
    unofficial_teams: 0,
    organization_count: 1,
    rows: [],
    virtual_row: {
      rank: 1,
      official_rank: 1,
      school_rank: 1,
      is_unofficial: false,
      team_id: "virtual",
      team_name: "Alpha Team",
      organization: null,
      is_virtual: true,
      solved: solvedA ? 1 : 0,
      penalty_minutes: solvedA ? 2 : 0,
      last_ac_seconds: solvedA ? 125 : 0,
      medal: null,
      cells: [
        {
          problem_index: 0,
          status: solvedA ? "accepted" : "untried",
          attempts: solvedA ? 1 : 0,
          pending_attempts: 0,
          ac_time_seconds: solvedA ? 125 : undefined,
          ac_time_minutes: solvedA ? 2 : undefined,
          is_first_blood: false,
        },
      ],
    },
    problem_stats: [
      { problem_index: 0, label: "A", solved_count: solvedA ? 1 : 0, attempted_teams: solvedA ? 1 : 0, total_submissions: runs.length, solve_rate: solvedA ? 1 : 0 },
    ],
    medal_lines: {},
  };
}

const INITIAL_SOURCES: InfoSource[] = [
  {
    id: "feed-1",
    kind: "feed_url",
    name: "选手博客",
    url: "https://blog.example.com/feed.xml",
    enabled: true,
    ttl_seconds: 1800,
    consecutive_failures: 0,
    created_at: 1700000000,
  },
];

function makeInitialPractice(): PracticeView {
  return {
    vp_groups: [],
    loose: [
      {
        key: "codeforces:1900a",
        platform: "codeforces",
        problem_key: "1900A",
        title: "Cover in Water",
        url: "https://codeforces.com/problemset/problem/1900/A",
        difficulty: 1,
        status: "todo",
        added_at: 1764460800,
        updated_at: 1764460800,
      },
      {
        key: "luogu:p3374",
        platform: "luogu",
        problem_key: "P3374",
        title: "树状数组 1",
        url: "https://www.luogu.com.cn/problem/P3374",
        difficulty: 2,
        status: "todo",
        added_at: 1764500000,
        updated_at: 1764500000,
      },
      {
        key: "atcoder:abc350_a",
        platform: "atcoder",
        problem_key: "abc350_a",
        title: "Past ABCs",
        url: "https://atcoder.jp/contests/abc350/tasks/abc350_a",
        difficulty: 1,
        status: "todo",
        added_at: 1764400000,
        updated_at: 1764400000,
      },
    ],
    done: [],
    custom_groups: [
      {
        name: "DP专题",
        keys: ["codeforces:1900a", "luogu:p3374"],
      },
    ],
  };
}

// ── Shared reactive test state & native stubs ─────────────────────────────────

const boardSessions = signal<VpSession[]>([...INITIAL_BOARD_SESSIONS]);
const deletedSessionIds = signal<string[]>([]);

const vpRuns = signal<VpRun[]>([...INITIAL_VP_RUNS]);
const deletedRunIds = signal<string[]>([]);
const standingsCalls = signal(0);
const vpBackCalls = signal(0);

const sourcesList = signal<InfoSource[]>([...INITIAL_SOURCES]);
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
p.infoListBoards = () => ({ ok: true, reportJson: JSON.stringify([BOARD_CONTEST]), error: null, code: null });
p.infoListVpSessions = () => ({ ok: true, reportJson: JSON.stringify(boardSessions()), error: null, code: null });
p.infoDeleteVpSession = (id: unknown) => {
  const sid = String(id);
  deletedSessionIds.set([...deletedSessionIds(), sid]);
  boardSessions.set(boardSessions().filter((s) => s.id !== sid));
  return { ok: true, reportJson: "null", error: null, code: null };
};
p.infoGetVpSession = () => ({ ok: true, reportJson: JSON.stringify({ ...LIVE_VP_SESSION }), error: null, code: null });
p.infoListVpRuns = () => ({ ok: true, reportJson: JSON.stringify(vpRuns()), error: null, code: null });
p.infoComputeVpStandingsAsync = async () => {
  standingsCalls.set(standingsCalls() + 1);
  return { ok: true, reportJson: JSON.stringify(makeLiveStandings(vpRuns())), error: null, code: null };
};
p.infoDeleteVpRun = (_sessionId: unknown, runId: unknown) => {
  const rid = String(runId);
  deletedRunIds.set([...deletedRunIds(), rid]);
  vpRuns.set(vpRuns().filter((r) => r.id !== rid));
  return { ok: true, reportJson: "null", error: null, code: null };
};
p.infoUpdateVpElapsed = () => ({ ok: true, reportJson: JSON.stringify({ ...LIVE_VP_SESSION }), error: null, code: null });
p.infoRemoveSource = (id: unknown) => {
  const sid = String(id);
  removedSourceIds.set([...removedSourceIds(), sid]);
  sourcesList.set(sourcesList().filter((s) => s.id !== sid));
  return { ok: true, reportJson: "null", error: null, code: null };
};
p.trainingPractice = () => ({ ok: false, reportJson: null, error: null, code: null });
p.trainingContestBindingAsync = async () => ({ ok: true, reportJson: "null", error: null, code: null });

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
            editGroups={(json) => {
              const req = JSON.parse(json) as { op: string; name?: string };
              if (req.op === "delete" && req.name) {
                deletedGroups.set([...deletedGroups(), req.name]);
                const cur = practiceData();
                practiceData.set({
                  ...cur,
                  custom_groups: (cur.custom_groups ?? []).filter((g) => g.name !== req.name),
                });
              }
              return { ok: true, reportJson: "null", error: null, code: null };
            }}
          />
        </If>
      </View>
      <ToastHost />
    </View>
  );
}

mount(DeleteConfirmationHarness);

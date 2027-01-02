// Headless regression harness for Live VP (`VpView.tsx`): verifies that mounting a live
// unfinished VP session does NOT trigger an infinite reactive effect loop (100% CPU freeze).

import { mount, signal, Text, View } from "nsh";
import type { BoardStandingsJs, VpSessionJs } from "xcpc-workstation/native";
import { languagePref } from "./i18n";
import { VpView } from "./info/VpView";
import { preview } from "./store/bridge";

languagePref.set("zh-CN");

const liveSession: VpSessionJs = {
  id: "vp-live-regression",
  contestId: "icpc-shanghai-2026",
  contestTitle: "ICPC 2026 (51st) 上海站",
  teamName: "My Team",
  startedAt: 1_760_000_000,
  endedAt: null,
  elapsedSeconds: 120,
  applyFreeze: true,
  ruleSet: "original",
  finalRank: null,
  finalMedal: null,
  solvedCount: 0,
  penaltyMinutes: 0,
};

const liveStandings: BoardStandingsJs = {
  contestId: "icpc-shanghai-2026",
  title: "ICPC 2026 (51st) 上海站",
  cutoffSeconds: 120,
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
    teamName: "My Team",
    organization: null,
    isVirtual: true,
    solved: 0,
    penaltyMinutes: 0,
    lastAcSeconds: 0,
    medal: null,
    cells: [
      { problemIndex: 0, status: "untried", attempts: 0, pendingAttempts: 0, isFirstBlood: false },
    ],
  },
  problemStats: [
    { problemIndex: 0, label: "A", solvedCount: 0, attemptedTeams: 0, totalSubmissions: 0, solveRate: 0 },
  ],
  medalLines: {},
  upsolveRecommendations: [],
};

const sessionCalls = signal(0);
const standingsCalls = signal(0);

const p = preview as unknown as Record<string, (...args: unknown[]) => unknown>;
p.infoGetVpSession = () => {
  sessionCalls.set(sessionCalls() + 1);
  // Return a fresh object each time, matching real native FFI behavior.
  return { ok: true, session: { ...liveSession }, error: null, code: null };
};
p.infoListVpRuns = () => ({ ok: true, runs: [], error: null, code: null });
p.infoComputeVpStandingsAsync = async () => {
  standingsCalls.set(standingsCalls() + 1);
  return { ok: true, standings: { ...liveStandings }, error: null, code: null };
};
p.trainingPractice = () => ({ ok: false, view: null, error: null, code: null });
p.trainingContestBindingAsync = async () => ({ ok: true, binding: null, error: null, code: null });
p.infoUpdateVpElapsed = () => ({ ok: true, session: { ...liveSession }, error: null, code: null });

function InfoVpLiveTestHarness() {
  return (
    <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }} testID="vp-live-harness">
      <Text testID="vp-live-counts">{`calls:${sessionCalls()}/${standingsCalls()}`}</Text>
      <VpView sessionId="vp-live-regression" active onBack={() => {}} />
    </View>
  );
}

mount(InfoVpLiveTestHarness);

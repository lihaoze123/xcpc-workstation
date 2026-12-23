// Headless regression harness for Live VP (`VpView.tsx`): verifies that mounting a live
// unfinished VP session does NOT trigger an infinite reactive effect loop (100% CPU freeze).

import { mount, signal, Text, View } from "nsh";
import { languagePref } from "./i18n";
import { VpView } from "./info/VpView";
import type { BoardStandings, VpSession } from "./info/types";
import { preview } from "./store";

languagePref.set("zh-CN");

const liveSession: VpSession = {
  id: "vp-live-regression",
  contest_id: "icpc-shanghai-2026",
  contest_title: "ICPC 2026 (51st) 上海站",
  team_name: "My Team",
  started_at: 1_760_000_000,
  ended_at: null,
  elapsed_seconds: 120,
  apply_freeze: true,
  rule_set: "original",
  final_rank: null,
  final_medal: null,
  solved_count: 0,
  penalty_minutes: 0,
};

const liveStandings: BoardStandings = {
  contest_id: "icpc-shanghai-2026",
  title: "ICPC 2026 (51st) 上海站",
  cutoff_seconds: 120,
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
    team_name: "My Team",
    organization: null,
    is_virtual: true,
    solved: 0,
    penalty_minutes: 0,
    last_ac_seconds: 0,
    medal: null,
    cells: [
      { problem_index: 0, status: "untried", attempts: 0, pending_attempts: 0, is_first_blood: false },
    ],
  },
  problem_stats: [
    { problem_index: 0, label: "A", solved_count: 0, attempted_teams: 0, total_submissions: 0, solve_rate: 0 },
  ],
  medal_lines: {},
};

const sessionCalls = signal(0);
const standingsCalls = signal(0);

const p = preview as unknown as Record<string, (...args: unknown[]) => unknown>;
p.infoGetVpSession = () => {
  sessionCalls.set(sessionCalls() + 1);
  // Return a fresh JSON string each time, matching real native FFI behavior.
  return { ok: true, reportJson: JSON.stringify({ ...liveSession }), error: null, code: null };
};
p.infoListVpRuns = () => ({ ok: true, reportJson: "[]", error: null, code: null });
p.infoComputeVpStandingsAsync = async () => {
  standingsCalls.set(standingsCalls() + 1);
  return { ok: true, reportJson: JSON.stringify({ ...liveStandings }), error: null, code: null };
};
p.trainingPractice = () => ({ ok: false, reportJson: null, error: null, code: null });
p.trainingContestBindingAsync = async () => ({ ok: true, reportJson: "null", error: null, code: null });
p.infoUpdateVpElapsed = () => ({ ok: true, reportJson: JSON.stringify({ ...liveSession }), error: null, code: null });

function InfoVpLiveTestHarness() {
  return (
    <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }} testID="vp-live-harness">
      <Text testID="vp-live-counts">{`calls:${sessionCalls()}/${standingsCalls()}`}</Text>
      <VpView sessionId="vp-live-regression" active onBack={() => {}} />
    </View>
  );
}

mount(InfoVpLiveTestHarness);

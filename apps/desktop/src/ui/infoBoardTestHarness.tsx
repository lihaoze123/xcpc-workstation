// Minimal headless test harness for Phase 9B StandingsTable (one `#` column, 「打星」 tag,
// medal cutoff lines, official-only, tries/min cells) and reactive `<If>` VP session transition.

import { mount, signal, Text, View } from "nsh";
import type { BoardStandingsJs } from "xcpc-workstation/native";
import { languagePref } from "./i18n";
import { StandingsTable } from "./info/StandingsTable";
import { Btn } from "./kit";
import { SPACE, TYPE } from "./tokens";

languagePref.set("zh-CN");

const sampleStandings: BoardStandingsJs = {
  contestId: "icpc-nanjing-2025",
  title: "ICPC Nanjing 2025",
  cutoffSeconds: 18000,
  durationSeconds: 18000,
  frozenSeconds: 3600,
  isFrozen: false,
  ruleSet: "original",
  totalTeams: 3,
  officialTeams: 2,
  unofficialTeams: 1,
  organizationCount: 2,
  rows: [
    {
      rank: 1,
      officialRank: 1,
      schoolRank: 1,
      isUnofficial: false,
      teamId: "t1",
      teamName: "Alpha Official",
      organization: "Tsinghua University",
      isVirtual: false,
      solved: 2,
      penaltyMinutes: 123,
      lastAcSeconds: 6840,
      medal: "gold",
      cells: [
        { problemIndex: 0, status: "first_blood", attempts: 1, pendingAttempts: 0, acTimeSeconds: 540, acTimeMinutes: 9, isFirstBlood: true },
        { problemIndex: 1, status: "accepted", attempts: 2, pendingAttempts: 0, acTimeSeconds: 6840, acTimeMinutes: 114, isFirstBlood: false },
      ],
    },
    {
      rank: 2,
      officialRank: null,
      schoolRank: null,
      isUnofficial: true,
      teamId: "t2",
      teamName: "Star Observer",
      organization: "Guest Lab",
      isVirtual: false,
      solved: 1,
      penaltyMinutes: 45,
      lastAcSeconds: 2700,
      medal: null,
      cells: [
        { problemIndex: 0, status: "accepted", attempts: 1, pendingAttempts: 0, acTimeSeconds: 2700, acTimeMinutes: 45, isFirstBlood: false },
        { problemIndex: 1, status: "attempted", attempts: 2, pendingAttempts: 0, isFirstBlood: false },
      ],
    },
    {
      rank: 3,
      officialRank: 2,
      schoolRank: null,
      isUnofficial: false,
      teamId: "t3",
      teamName: "Beta Official",
      organization: "Tsinghua University",
      isVirtual: false,
      solved: 1,
      penaltyMinutes: 60,
      lastAcSeconds: 3600,
      medal: "silver",
      cells: [
        { problemIndex: 0, status: "accepted", attempts: 1, pendingAttempts: 0, acTimeSeconds: 3600, acTimeMinutes: 60, isFirstBlood: false },
        { problemIndex: 1, status: "frozen", attempts: 0, pendingAttempts: 1, isFirstBlood: false },
      ],
    },
  ],
  problemStats: [
    { problemIndex: 0, label: "A", solvedCount: 3, attemptedTeams: 3, totalSubmissions: 3, solveRate: 1 },
    { problemIndex: 1, label: "B", solvedCount: 1, attemptedTeams: 3, totalSubmissions: 5, solveRate: 0.33 },
  ],
  medalLines: { gold: { medal: "gold", cutoffRank: 1, solved: 2, penaltyMinutes: 123 } },
  upsolveRecommendations: [],
};

export default function InfoBoardTestHarness() {
  const activeVp = signal<string | null>(null);
  const officialOnly = signal(false);
  const teamQuery = signal("");
  const pickedTeam = signal<string | null>(null);

  return (
    <If
      when={Boolean(activeVp())}
      else={
        <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }} class="bg-card" testID="harness-board-root">
          <View style={{ flexDirection: "row", gap: SPACE[8], padding: SPACE[8] }}>
            <Btn
              testID="harness-start-vp"
              size="sm"
              variant="primary"
              label="开始 VP"
              onPress={() => activeVp.set("vp-session-1")}
            />
            <Btn
              testID="harness-toggle-official"
              size="sm"
              variant="outline"
              label="仅正式参赛"
              onPress={() => officialOnly.set(!officialOnly())}
            />
          </View>
          <StandingsTable
            standings={sampleStandings}
            officialOnly={officialOnly()}
            onOfficialOnlyChange={(v) => officialOnly.set(v)}
            teamQuery={teamQuery()}
            onTeamQueryChange={(v) => teamQuery.set(v)}
            selectedTeamId={pickedTeam()}
            onSelectTeam={(row) => pickedTeam.set(row.teamId)}
          />
          <Text style={TYPE.caption} class="text-foreground">
            {`Picked: ${pickedTeam() ?? ""}`}
          </Text>
        </View>
      }
    >
      <View style={{ flex: 1, padding: SPACE[16], gap: SPACE[8] }} class="bg-card" testID="harness-vp-mounted">
        <Text style={TYPE.body} class="text-foreground">
          {`VP Active: ${activeVp()}`}
        </Text>
        <Btn
          testID="harness-vp-back"
          size="sm"
          variant="outline"
          label="返回"
          onPress={() => activeVp.set(null)}
        />
      </View>
    </If>
  );
}

mount(InfoBoardTestHarness);

// Headless test harness for VP clock lifecycle, Practice early-finish modal, and PracticeTab shortcut gating.

import { mount, signal, Text, View } from "nsh";
import { languagePref } from "../i18n";
import "../theme";
import { ToastHost } from "../Toast";
import { FONT_SIZE, SPACE } from "../tokens";
import { PracticeTab } from "./PracticeTab";
import type { PracticeView } from "./types";
import { attachVpSession, clearRunningVp } from "./vpSessionStore";

languagePref.set("zh-CN");

function makePracticeView(): PracticeView {
  return {
    loose: [
      {
        key: "cf:1000a",
        problemKey: "1000A",
        title: "Codehorses T-shirts",
        platform: "codeforces",
        status: "todo",
        url: "https://codeforces.com/problemset/problem/1000/A",
        addedAt: 1700000000,
        updatedAt: 1700000000,
      },
    ],
    done: [],
    contestGroups: [],
    vpGroups: [
      {
        session: {
          id: "vp-attached",
          contestId: "contest-a",
          contestTitle: "ICPC Alpha",
          teamName: "Team A",
          startedAt: 1700000000,
          endedAt: null,
          elapsedSeconds: 600,
          applyFreeze: true,
          ruleSet: "icpc",
          solvedCount: 0,
          penaltyMinutes: 0,
        },
        contestId: "contest-a",
        title: "ICPC Alpha",
        shortTitle: "Alpha",
        active: true,
        durationSeconds: 18000,
        done: 0,
        total: 1,
        updatedAt: 1700000000,
        problems: [
          {
            key: "board:contest-a:A",
            label: "A",
            index: 0,
            title: "Alpha Problem A",
            platform: "board",
            status: "todo",
            manualBinding: false,
            vpStatus: "none",
          },
        ],
        inContestAc: [],
      },
      {
        session: {
          id: "vp-secondary",
          contestId: "contest-b",
          contestTitle: "ICPC Beta",
          teamName: "Team B",
          startedAt: 1700000000,
          endedAt: null,
          elapsedSeconds: 3600,
          applyFreeze: true,
          ruleSet: "icpc",
          solvedCount: 0,
          penaltyMinutes: 0,
        },
        contestId: "contest-b",
        title: "ICPC Beta",
        shortTitle: "Beta",
        active: true,
        durationSeconds: 7200,
        done: 0,
        total: 1,
        updatedAt: 1700000000,
        problems: [
          {
            key: "board:contest-b:A",
            label: "A",
            index: 0,
            title: "Beta Problem A",
            platform: "board",
            status: "todo",
            manualBinding: false,
            vpStatus: "none",
          },
        ],
        inContestAc: [],
      },
    ],
  };
}

export default function VpClockAndShortcutsHarness() {
  const active = signal(true);
  const benchOpens = signal(0);
  const finishedIds = signal<string[]>([]);
  const data = makePracticeView();

  // Attach only the primary VP session (vp-attached), leaving vp-secondary unattached.
  clearRunningVp();
  attachVpSession(data.vpGroups[0]!.session, data.vpGroups[0]!.durationSeconds);

  return (
    <View style={{ flex: 1, flexDirection: "column" }} class="bg-background">
      <View style={{ flexDirection: "row", gap: SPACE[8], padding: SPACE[8] }}>
        <View
          testID="harness-toggle-active"
          onPress={() => active.set(!active())}
          style={{ width: 12, height: 12 }}
        />
        <View
          testID="harness-clear-vp"
          onPress={() => clearRunningVp()}
          style={{ width: 12, height: 12 }}
        />
        <Text testID="harness-active-state" style={{ fontSize: FONT_SIZE.micro }}>
          {`active:${active() ? "1" : "0"}`}
        </Text>
        <Text testID="harness-bench-opens" style={{ fontSize: FONT_SIZE.micro }}>
          {`bench:${benchOpens()}`}
        </Text>
        <Text testID="harness-finished" style={{ fontSize: FONT_SIZE.micro }}>
          {`finished:${finishedIds().join(",")}`}
        </Text>
      </View>
      <View style={{ flex: 1, minHeight: 0 }}>
        <PracticeTab
          active={active()}
          data={{ status: "ready", data }}
          query=""
          readOnly={false}
          onSetStatus={() => {}}
          onSetStatusMany={() => {}}
          onOpenVp={() => {}}
          onFinishVp={(sid) => finishedIds.set([...finishedIds(), sid])}
          onOpenLibrary={() => {}}
          onAdd={() => {}}
          onClearQuery={() => {}}
          onChanged={() => {}}
          onOpenBench={() => benchOpens.set(benchOpens() + 1)}
        />
      </View>
      <ToastHost />
    </View>
  );
}

mount(() => <VpClockAndShortcutsHarness />);

// Headless test harness for `training.test.tsx` (mounted via `open()` from `nsh/test`).
// Exercises real NSH Yoga layout, scrolling at 960x980, empty & local-only states,
// ManualLogModal submission and SubmissionsTab interactions.

import "../theme";
import { cleanup, mount, signal, Storage, Text, View } from "nsh";
import type { TrainingDashboardResultJs, TrainingPracticeResultJs } from "xcpc-workstation/native";
import { languagePref } from "../i18n";
import { ScheduleView } from "../info/ScheduleView";
import { preview } from "../store/bridge";
import { practiceRevision } from "./trainingRouteStore";
import { currentToast, dismissToast } from "../Toast";
import { TrainingView } from "../TrainingView";
import { setOjPlatformsMetadata } from "./difficultyState";
import { DifficultyCard } from "./DifficultyCard";
import { OverviewTab } from "./OverviewTab";
import { ProgressionLoadError } from "./progressionBridge";
import {
  type SkillManualStatus,
  type TrainingProgression,
} from "./progressionLogic";
import {
  DEFAULT_SUBMISSIONS_FILTER,
  type SubmissionsFilter,
  type SubmissionsPage,
  type TimeWindow,
  type PracticeStatus,
  type PracticeView,
  type TrainingDashboardData,
} from "./types";

import { FONT_SIZE, SPACE } from "../tokens";
function makeSamplePractice(): PracticeView {
  const session = {
    id: "vp-1",
    contestId: "icpc-sy",
    contestTitle: "2025 ICPC 沈阳站",
    teamName: "我",
    startedAt: 1764460800,
    endedAt: 1764478800,
    elapsedSeconds: 18000,
    applyFreeze: true,
    ruleSet: "icpc" as const,
    finalRank: 42,
    finalMedal: "silver" as const,
    solvedCount: 2,
    penaltyMinutes: 300,
  };
  const p = (label: string, index: number, status: PracticeStatus, solved: number) => ({
    key: `board:icpc-sy/${label}`,
    label,
    index,
    status,
    solvedCount: solved,
    url: null,
    platform: null,
    manualBinding: false,
    vpStatus: status === "ac" ? "ac" : status === "attempted" ? "attempted" : "todo",
  });
  return {
    vpGroups: [
      {
        contestId: "icpc-sy",
        title: "2025 ICPC 沈阳站",
        shortTitle: "沈阳站",
        session,
        active: false,
        durationSeconds: 18000,
        finalRank: 42,
        finalMedal: "silver",
        done: 2,
        total: 4,
        bindingUrl: null,
        problems: [p("C", 2, "attempted", 120), p("D", 3, "todo", 30), p("A", 0, "ac", 300), p("B", 1, "ac", 250)],
        removed: [],
        updatedAt: 1764478800,
      },
      {
        contestId: "icpc-hz",
        title: "2024 ICPC 杭州站",
        shortTitle: "杭州站",
        session: { ...session, id: "vp-0", contestId: "icpc-hz", contestTitle: "2024 ICPC 杭州站" },
        active: false,
        durationSeconds: 18000,
        done: 1,
        total: 1,
        problems: [{ ...p("A", 0, "ac", 10), key: "board:icpc-hz/A" }],
        removed: [],
        updatedAt: 1764000000,
      },
    ],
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
        status: "todo",
        addedAt: 1764500000,
        updatedAt: 1764500000,
      },
    ],
    done: [
      {
        key: "codeforces:1899b",
        platform: "codeforces",
        problemKey: "1899B",
        title: "250 Thousand Tons of TNT",
        difficulty: 2,
        status: "ac",
        addedAt: 1764300000,
        updatedAt: 1764400000,
      },
    ],
  };
}

function applyPracticeStatus(view: PracticeView, key: string, status: PracticeStatus | "clear"): PracticeView {
  const next = status === "clear" ? "none" : status;
  return {
    ...view,
    vpGroups: view.vpGroups.map((g) => {
      const all = [...g.problems, ...(g.removed ?? [])].map((p) => (p.key === key ? { ...p, status: next } : p));
      const problems = all.filter((p) => p.status !== "none");
      const removed = all.filter((p) => p.status === "none");
      return {
        ...g,
        problems,
        removed,
        total: problems.length,
        done: problems.filter((p) => p.status === "ac").length,
      };
    }),
    loose: view.loose.filter((it) => it.key !== key || status === "todo" || status === "attempted"),
  };
}

function makeSampleDashboard(): TrainingDashboardData {
  return {
    window: "all",
    lastSyncedAt: "2026-11-24T12:00:00Z",
    hasLocalRecords: false,
    localSolvedCount: 0,
    accounts: [
      {
        platform: "codeforces",
        handle: "tourist",
        rating: 3769,
        maxRating: 4009,
        rank: "legendary grandmaster",
        solvedCount: 1500,
        submissionCount: 2400,
        updatedAt: "2026-11-24T12:00:00Z",
      },
      {
        platform: "luogu",
        handle: "1",
        rating: 0,
        maxRating: 0,
        rank: null,
        solvedCount: 0,
        submissionCount: 0,
        updatedAt: "2026-11-24T12:00:00Z",
      },
    ],
    kpi: {
      todayAc: 2,
      todaySubmissions: 3,
      weekAc: 14,
      weekSubmissions: 20,
      monthAc: 45,
      monthSubmissions: 70,
      windowAc: 1500,
      windowSubmissions: 2400,
      totalAc: 1500,
      totalSubmissions: 2400,
      streakDays: 7,
      longestStreakDays: 30,
      unsolvedAttemptedCount: 12,
      libraryTodoCount: 5,
      libraryAttemptedCount: 3,
    },
    availableYears: [2026, 2025, 2024],
    heatmapYear: 2026,
    heatmap: [{ date: "2026-11-24", acCount: 2, submissionCount: 3, topProblemPlatform: "codeforces", topProblemKey: "1999D", topDifficulty: 5 }],
    ratingSeries: [
      {
        platform: "codeforces",
        points: [
          { contestId: "1", contestName: "CF Round 1", ratingBefore: 1500, ratingAfter: 1800, delta: 300, rank: 10, at: 1700000000 },
          { contestId: "2", contestName: "CF Round 2", ratingBefore: 1800, ratingAfter: 3500, delta: 1700, rank: 1, at: 1730000000 },
        ],
      },
    ],
    difficultyDistribution: { levels: [0, 12, 40, 85, 7], unrated: 30 },
    tagDistribution: [
      { tag: "dp", acCount: 120 },
      { tag: "graphs", acCount: 95 },
    ],
    unsolvedProblems: [],
    workspaceBacklog: [],
  };
}

function makeSampleSubmissions(): SubmissionsPage {
  return {
    total: 2,
    offset: 0,
    limit: 50,
    items: [
      {
        platform: "codeforces",
        submissionId: "101",
        handle: "tourist",
        problemKey: "1900A",
        problemTitle: "Cover in Water",
        problemUrl: "https://codeforces.com/problemset/problem/1900/A",
        rawRating: 800,
        normalizedRating: 800,
        tags: ["greedy"],
        verdict: "WA",
        language: "C++23 (GCC 14)",
        submittedAt: 1730000000,
        attemptCount: 2,
        solved: false,
        libraryProblemId: "cf-1900a",
      },
      {
        platform: "local",
        submissionId: "manual:1",
        handle: "",
        problemKey: "tree-dp-note",
        problemTitle: "Tree DP Practice",
        problemUrl: null,
        rawRating: 1900,
        normalizedRating: 1900,
        tags: ["dp"],
        verdict: "ATTEMPTED",
        language: null,
        submittedAt: 1730003600,
        attemptCount: 1,
        solved: false,
        libraryProblemId: null,
      },
    ],
  };
}

function makeEmptyDashboard(): TrainingDashboardData {
  return {
    ...makeSampleDashboard(),
    lastSyncedAt: null,
    hasLocalRecords: false,
    localSolvedCount: 0,
    accounts: [],
    kpi: {
      todayAc: 0,
      todaySubmissions: 0,
      weekAc: 0,
      weekSubmissions: 0,
      monthAc: 0,
      monthSubmissions: 0,
      windowAc: 0,
      windowSubmissions: 0,
      totalAc: 0,
      totalSubmissions: 0,
      streakDays: 0,
      longestStreakDays: 0,
      unsolvedAttemptedCount: 0,
      libraryTodoCount: 0,
      libraryAttemptedCount: 0,
    },
    heatmap: [],
    ratingSeries: [],
    difficultyDistribution: { levels: [0, 0, 0, 0, 0], unrated: 0 },
    tagDistribution: [],
    unsolvedProblems: [],
    workspaceBacklog: [],
  };
}

function makeSampleProgression(): TrainingProgression {
  return {
    activePresetId: "builtin:xcpc-default",
    activePresetName: { zh: "XCPC 标准图谱", en: "XCPC Default" },
    availablePresets: [
      { id: "builtin:xcpc-default", name: { zh: "XCPC 标准图谱", en: "XCPC Default" } },
      { id: "plugin:oi-noip/noip", name: { zh: "OI / NOIP 精简图谱", en: "OI / NOIP Compact" } },
    ],
    fallbackNotice: null,
    treeSummary: {
      totalNodes: 4,
      litNodes: 2,
      proficientNodes: 1,
      familiarNodes: 1,
      noviceNodes: 0,
      learningNodes: 0,
      inferredNodes: 0,
      untouchedNodes: 2,
      verifiedSnippetsTotal: 1,
    },
    domains: [
      {
        id: "ds",
        name: { zh: "数据结构", en: "Data Structures" },
        order: 1,
        totalNodes: 3,
        litNodes: 2,
        proficientNodes: 1,
        verifiedSnippets: 1,
        hasRecommendedNext: true,
        uniqueSolves: 20,
      },
      {
        id: "graph",
        name: { zh: "图论", en: "Graph Theory" },
        order: 2,
        totalNodes: 1,
        litNodes: 0,
        proficientNodes: 0,
        verifiedSnippets: 0,
        hasRecommendedNext: true,
        uniqueSolves: 0,
      },
    ],
    nodes: [
      {
        id: "bit",
        domain: "ds",
        name: { zh: "树状数组", en: "Fenwick Tree" },
        layer: 0,
        prereqs: [],
        tags: ["bit", "fenwick"],
        level: "proficient",
        provenLevel: "proficient",
        manualStatus: "auto",
        selfAssessed: false,
        inferred: false,
        recommendedNext: false,
        proficiency: 100,
        proficiencySource: "sheet",
        solves: 14,
        maxDifficulty: 4,
        boundSections: [
          {
            sheetId: "builtin:sfoi-luogu",
            sheetName: { zh: "SFOI 洛谷综合题单", en: "SFOI Luogu Problem Sheet" },
            sectionId: "ds-bit",
            sectionName: { zh: "树状数组", en: "Fenwick Tree" },
            totalItems: 2,
            solvedItems: 1,
            requiredItems: 2,
            solvedRequiredItems: 1,
          },
        ],
        verifiedSnippets: [{ slug: "fenwick-tree", title: "Fenwick Tree", verifiedAt: 1732500000 }],
        recentProblems: [
          {
            platform: "codeforces",
            problemKey: "1900A",
            title: "Fenwick Range",
            url: null,
            rating: 2100,
            solvedAt: 1732500000,
            solvedDate: "2026-11-20",
            libraryProblemId: "cf-1900a",
            hasEditorial: true,
          },
        ],
        nextLevelGap: null,
      },
      {
        id: "segtree",
        domain: "ds",
        name: { zh: "线段树", en: "Segment Tree" },
        layer: 1,
        prereqs: ["bit"],
        tags: ["data structures", "segtree"],
        level: "familiar",
        provenLevel: "familiar",
        manualStatus: "auto",
        selfAssessed: false,
        inferred: false,
        recommendedNext: false,
        proficiency: 60,
        proficiencySource: "tags",
        solves: 6,
        maxDifficulty: 4,
        boundSections: [],
        verifiedSnippets: [],
        recentProblems: [],
        nextLevelGap: { targetLevel: "proficient", proficiencyNeeded: 25, requiredItemsRemaining: 0 },
      },
      {
        id: "hjt",
        domain: "ds",
        name: { zh: "主席树", en: "Persistent Segtree" },
        layer: 2,
        prereqs: ["segtree"],
        tags: ["hjt", "persistent-segtree"],
        level: "untouched",
        provenLevel: "untouched",
        manualStatus: "auto",
        selfAssessed: false,
        inferred: false,
        recommendedNext: true,
        proficiency: 0,
        proficiencySource: "none",
        solves: 0,
        maxDifficulty: null,
        boundSections: [],
        verifiedSnippets: [],
        recentProblems: [],
        nextLevelGap: { targetLevel: "novice", proficiencyNeeded: 1, requiredItemsRemaining: 1 },
      },
      {
        id: "graph-traversal",
        domain: "graph",
        name: { zh: "图的存储与遍历", en: "Graph Representation & Traversal" },
        layer: 0,
        prereqs: ["bit"],
        tags: ["graphs"],
        level: "untouched",
        provenLevel: "untouched",
        manualStatus: "auto",
        selfAssessed: false,
        inferred: false,
        recommendedNext: true,
        proficiency: 0,
        proficiencySource: "none",
        solves: 0,
        maxDifficulty: null,
        boundSections: [],
        verifiedSnippets: [],
        recentProblems: [],
        nextLevelGap: { targetLevel: "novice", proficiencyNeeded: 1, requiredItemsRemaining: 1 },
      },
    ],
    recommendedNextIds: ["hjt", "graph-traversal"],
    recommendedProblems: [
      {
        domainId: "ds",
        sheetId: "builtin:sfoi-luogu",
        sheetName: { zh: "SFOI 洛谷综合题单", en: "SFOI Luogu Problem Sheet" },
        sectionId: "ds-bit",
        sectionName: { zh: "树状数组", en: "Fenwick Tree" },
        nodeId: "bit",
        nodeName: { zh: "树状数组", en: "Fenwick Tree" },
        platform: "luogu",
        problemKey: "P3374",
        problemId: null,
        title: "树状数组 1",
        url: "https://www.luogu.com.cn/problem/P3374",
        required: true,
        note: { zh: "模板题", en: "Template problem" },
        reason: "in_progress",
        proficiency: 50,
      },
    ],
    sheets: [
      {
        id: "builtin:sfoi-luogu",
        name: { zh: "SFOI 洛谷综合题单", en: "SFOI Luogu Problem Sheet" },
        description: { zh: "改编自 StudyingFather 洛谷综合题单", en: "Adapted from StudyingFather Luogu Problem List" },
        source: "builtin",
        pluginId: null,
        editable: false,
        attribution: {
          author: "StudyingFather",
          license: "CC BY-SA 4.0 + SATA",
          sourceUrl: "https://github.com/SFOI-Team/luogu-problem-list",
          homepageUrl: "https://studyingfather.com/archives/841",
          notice: null,
        },
        sections: [
          {
            id: "ds-bit",
            name: { zh: "树状数组", en: "Fenwick Tree" },
            description: null,
            skillNodes: ["bit"],
            items: [
              {
                key: "luogu:P3374",
                platform: "luogu",
                problemKey: "P3374",
                problemId: null,
                title: "树状数组 1",
                url: "https://www.luogu.com.cn/problem/P3374",
                rating: null,
                required: true,
                note: { zh: "单点修改区间查询", en: "Point update, range sum" },
                solved: false,
                solvedByOj: false,
                solvedAt: null,
                solvedDate: null,
                libraryProblemId: null,
                hasEditorial: false,
              },
              {
                key: "luogu:P3368",
                platform: "luogu",
                problemKey: "P3368",
                problemId: null,
                title: "P3368 树状数组 2",
                url: "https://www.luogu.com.cn/problem/P3368",
                rating: null,
                required: true,
                note: null,
                solved: true,
                solvedByOj: true,
                solvedAt: 1732500000,
                solvedDate: "2026-11-20",
                libraryProblemId: null,
                hasEditorial: false,
              },
            ],
            totalItems: 2,
            solvedItems: 1,
            requiredItems: 2,
            solvedRequiredItems: 1,
            optionalItems: 0,
            solvedOptionalItems: 0,
            completed: false,
            proficiency: 50,
          },
        ],
        totalSections: 1,
        completedSections: 0,
        totalItems: 2,
        solvedItems: 1,
        requiredItems: 2,
        solvedRequiredItems: 1,
        completed: false,
      },
    ],
    achievementSummary: {
      totalCount: 3,
      unlockedCount: 1,
      earnedTiers: 2,
      totalTiers: 6,
      unreadCount: 1,
      latestUnlockedId: "ac-volume",
    },
    achievements: [
      {
        id: "ac-volume",
        title: { zh: "千题之路", en: "Road to 1000" },
        description: { zh: "累计做出 500 道题", en: "Solve 500 problems" },
        icon: "trophy",
        kind: "tiered",
        hiddenHint: "",
        unit: { zh: "题", en: "solved" },
        tiers: [50, 200, 500, 1000],
        displayTier: 2,
        currentTier: 2,
        maxTier: 4,
        unlocked: true,
        isNew: true,
        currentValue: 240,
        nextThreshold: 500,
        unlockedAt: 1732500000,
        unlockedDate: "2026-11-20",
        triggerLabel: null,
        tierUnlocks: [],
      },
      {
        id: "one-shot-2000",
        title: { zh: "一发入魂", en: "One-Shot 2000" },
        description: { zh: "单发直接 AC 一道 ≥2000 题", en: "First-try AC on a ≥2000 problem" },
        icon: "zap",
        kind: "highlight",
        hiddenHint: "",
        unit: "",
        tiers: [1],
        displayTier: 4,
        currentTier: 0,
        maxTier: 1,
        unlocked: false,
        isNew: false,
        currentValue: 0,
        nextThreshold: 1,
        unlockedAt: null,
        unlockedDate: null,
        triggerLabel: null,
        tierUnlocks: [],
      },
      {
        id: "midnight-ac",
        title: { zh: "深夜微光", en: "Midnight Glow" },
        description: { zh: "凌晨 01:00–05:00 AC 一道 ≥1800 题", en: "AC a ≥1800 problem between 01:00 and 05:00" },
        icon: "moon",
        kind: "hidden",
        hiddenHint: { zh: "在沉默的凌晨完成一次通过提交", en: "Complete an AC in the quiet hours" },
        unit: "",
        tiers: [1],
        displayTier: 4,
        currentTier: 0,
        maxTier: 1,
        unlocked: false,
        isNew: false,
        currentValue: 0,
        nextThreshold: 1,
        unlockedAt: null,
        unlockedDate: null,
        triggerLabel: null,
        tierUnlocks: [],
      },
    ],
    newlyUnlocked: [
      {
        id: "ac-volume",
        title: { zh: "千题之路", en: "Road to 1000" },
        tier: 2,
        displayTier: 2,
        kind: "tiered",
        triggerLabel: null,
      },
    ],
  };
}

function makeEmptyPractice(): PracticeView {
  return { vpGroups: [], contestGroups: [], loose: [], done: [] };
}

type Deferred<T> = {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
};

function createDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function AsyncStatesHarness() {
  const dashCalls = signal(0);
  const pracCalls = signal(0);
  const dashQueue: Deferred<TrainingDashboardResultJs>[] = [];
  const pracQueue: Deferred<TrainingPracticeResultJs>[] = [];

  const origDash = preview.trainingDashboardAsync;
  const origPrac = preview.trainingPracticeAsync;
  dismissToast();

  (preview as unknown as { trainingDashboardAsync: (win: unknown, year: unknown, minDiff: unknown) => Promise<TrainingDashboardResultJs> }).trainingDashboardAsync = (_win, year) => {
    if (year != null) {
      return Promise.resolve({ ok: true, dashboard: null });
    }
    const d = createDeferred<TrainingDashboardResultJs>();
    dashQueue.push(d);
    dashCalls.set(dashCalls() + 1);
    return d.promise;
  };
  (preview as unknown as { trainingPracticeAsync: (...args: unknown[]) => Promise<TrainingPracticeResultJs> }).trainingPracticeAsync = () => {
    const d = createDeferred<TrainingPracticeResultJs>();
    pracQueue.push(d);
    pracCalls.set(pracCalls() + 1);
    return d.promise;
  };

  cleanup(() => {
    (preview as unknown as { trainingDashboardAsync: typeof origDash }).trainingDashboardAsync = origDash;
    (preview as unknown as { trainingPracticeAsync: typeof origPrac }).trainingPracticeAsync = origPrac;
    dismissToast();
  });

  const latestDash = () => dashQueue[dashQueue.length - 1];
  const latestPrac = () => pracQueue[pracQueue.length - 1];

  return (
    <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4], padding: SPACE[4] }}>
        <Text testID="harness-dash-calls" style={{ fontSize: FONT_SIZE.micro }} class="text-foreground">
          {`dash:${dashCalls()}`}
        </Text>
        <Text testID="harness-prac-calls" style={{ fontSize: FONT_SIZE.micro }} class="text-foreground">
          {`prac:${pracCalls()}`}
        </Text>
        <Text testID="harness-toast-text" style={{ fontSize: FONT_SIZE.micro }} class="text-foreground">
          {currentToast()?.text ?? ""}
        </Text>
        <Text testID="harness-toast-details" style={{ fontSize: FONT_SIZE.micro }} class="text-foreground">
          {currentToast()?.details ?? ""}
        </Text>
        <View testID="harness-dash-resolve-populated" onPress={() => latestDash()?.resolve({ ok: true, dashboard: makeSampleDashboard() })}><Text style={{ fontSize: FONT_SIZE.micro }}>dp</Text></View>
        <View testID="harness-dash-resolve-777" onPress={() => {
          const d = makeSampleDashboard();
          latestDash()?.resolve({ ok: true, dashboard: { ...d, kpi: { ...d.kpi, totalAc: 777 } } });
        }}><Text style={{ fontSize: FONT_SIZE.micro }}>d777</Text></View>
        <View testID="harness-dash-resolve-first-111" onPress={() => {
          const d = makeSampleDashboard();
          dashQueue[dashQueue.length - 2]?.resolve({ ok: true, dashboard: { ...d, kpi: { ...d.kpi, totalAc: 111 } } });
        }}><Text style={{ fontSize: FONT_SIZE.micro }}>d111</Text></View>
        <View testID="harness-dash-reject-prev" onPress={() => dashQueue[dashQueue.length - 2]?.reject(new Error("stale failure"))}><Text style={{ fontSize: FONT_SIZE.micro }}>drp</Text></View>
        <View testID="harness-dash-resolve-empty" onPress={() => latestDash()?.resolve({ ok: true, dashboard: makeEmptyDashboard() })}><Text style={{ fontSize: FONT_SIZE.micro }}>de</Text></View>
        <View testID="harness-dash-fail-ok" onPress={() => latestDash()?.resolve({ ok: false, code: "io", error: "db locked" })}><Text style={{ fontSize: FONT_SIZE.micro }}>df</Text></View>
        <View testID="harness-dash-missing-json" onPress={() => latestDash()?.resolve({ ok: true, dashboard: null })}><Text style={{ fontSize: FONT_SIZE.micro }}>dm</Text></View>
        <View testID="harness-dash-reject" onPress={() => latestDash()?.reject(new Error("sync db timeout"))}><Text style={{ fontSize: FONT_SIZE.micro }}>dr</Text></View>
        <View testID="harness-prac-resolve-populated" onPress={() => latestPrac()?.resolve({ ok: true, view: makeSamplePractice() })}><Text style={{ fontSize: FONT_SIZE.micro }}>pp</Text></View>
        <View testID="harness-prac-resolve-empty" onPress={() => latestPrac()?.resolve({ ok: true, view: makeEmptyPractice() })}><Text style={{ fontSize: FONT_SIZE.micro }}>pe</Text></View>
        <View testID="harness-prac-fail-ok" onPress={() => latestPrac()?.resolve({ ok: false, error: "sync conflict" })}><Text style={{ fontSize: FONT_SIZE.micro }}>pf</Text></View>
        <View testID="harness-prac-missing-json" onPress={() => latestPrac()?.resolve({ ok: true, view: null })}><Text style={{ fontSize: FONT_SIZE.micro }}>pm</Text></View>
        <View testID="harness-prac-reject" onPress={() => latestPrac()?.reject(new Error("workspace unavailable"))}><Text style={{ fontSize: FONT_SIZE.micro }}>pr</Text></View>
        <View testID="harness-prac-reload" onPress={() => practiceRevision.set(practiceRevision() + 1)}><Text style={{ fontSize: FONT_SIZE.micro }}>prel</Text></View>
      </View>
      <TrainingView
        active
        fetchOjSources={() => [{ id: "codeforces", name: "Codeforces", handle: "" }]}
        fetchContests={() => []}
        fetchSubmissions={() => ({ total: 0, offset: 0, limit: 50, items: [] })}
        fetchProgression={() => makeSampleProgression()}
      />
    </View>
  );
}

function TrainingTestHarness() {
  languagePref.set("zh-CN");
  const mode = signal("");
  void Storage.getItem("mode").then((m) => mode.set(m ?? "overview"));
  const win = signal<TimeWindow>("all");
  const filter = signal<SubmissionsFilter>({ ...DEFAULT_SUBMISSIONS_FILTER });
  const openedRecord = signal("");
  const submittedManualLog = signal("");
  let liveProgression = makeSampleProgression();
  const markedSeenCount = signal(0);
  const livePractice = signal<PracticeView>(makeSamplePractice());
  const practiceCalls = signal<string[]>([]);
  const bridgeCalls = signal<string[]>([]);

  return (
    <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }} class="bg-background">
      <If when={mode() === "practice"}>
        <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}>
          <Text testID="harness-practice-calls" style={{ fontSize: FONT_SIZE.micro }} class="text-foreground">
            {practiceCalls().join(" ")}
          </Text>
          <TrainingView
            active
            fetchDashboard={() => makeSampleDashboard()}
            fetchProgression={() => liveProgression}
            fetchOjSources={() => [{ id: "codeforces", name: "Codeforces", handle: "tourist" }]}
            fetchContests={() => []}
            fetchSubmissions={() => ({ total: 0, offset: 0, limit: 50, items: [] })}
            fetchPractice={() => livePractice()}
            setPracticeStatus={(key, status) => {
              practiceCalls.set([...practiceCalls(), `${key}=${status}`]);
              livePractice.set(applyPracticeStatus(livePractice(), key, status));
              return { ok: true };
            }}
            setTrainingDifficulty={(keys, level) => {
              practiceCalls.set([...practiceCalls(), `difficulty:${keys.join(",")}=${level ?? "clear"}`]);
              const cur = livePractice();
              if (cur) {
                const lower = keys.map((k) => k.toLowerCase());
                const rate = <T extends { key: string }>(it: T): T => (lower.includes(it.key.toLowerCase()) ? { ...it, difficulty: level } : it);
                livePractice.set({
                  ...cur,
                  loose: cur.loose.map(rate),
                  done: cur.done.map(rate),
                  vpGroups: cur.vpGroups.map((g) => ({ ...g, problems: g.problems.map(rate) })),
                });
              }
              return { ok: true };
            }}
            editPracticeGroups={(req) => {
              practiceCalls.set([...practiceCalls(), `group:${req.op}:${req.name ?? ""}:${(req.keys ?? []).join(",")}`]);
              const cur = livePractice();
              let groups = [...(cur?.customGroups ?? [])];
              if (req.op === "create") groups = [...groups, { name: req.name ?? "", keys: [] }];
              if (req.op === "move") {
                const keys = (req.keys ?? []).map((k) => k.toLowerCase());
                groups = groups.map((g) => ({ ...g, keys: [...g.keys.filter((k) => !keys.includes(k)), ...(g.name === req.name ? keys : [])] }));
              }
              if (cur) livePractice.set({ ...cur, customGroups: groups });
              return { ok: true, groups };
            }}
            bindContest={(contestId, url) => {
              practiceCalls.set([...practiceCalls(), `bind:${contestId}=${url}`]);
              return { ok: true };
            }}
            bindProblem={(contestId, label, url) => {
              practiceCalls.set([...practiceCalls(), `bind:${contestId}/${label}=${url}`]);
              return { ok: true };
            }}
          />
        </View>
      </If>

      <If when={mode() === "shell"}>
        <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}>
          <Text testID="harness-manual-log-payload" style={{ fontSize: FONT_SIZE.micro }} class="text-foreground">
            {submittedManualLog()}
          </Text>
          <Text testID="harness-shell-opened" style={{ fontSize: FONT_SIZE.micro }} class="text-foreground">
            {openedRecord()}
          </Text>
          <TrainingView
            active
            onOpenProblem={(id, opts) => {
              openedRecord.set(`${id}:${opts?.initialTab ?? ""}`);
            }}
            submitManualLog={(req) => {
              submittedManualLog.set(JSON.stringify(req));
              return { ok: true, libraryProblemId: null, error: null };
            }}
            fetchDashboard={() => makeEmptyDashboard()}
            fetchOjSources={() => [
              { id: "codeforces", name: "Codeforces", handle: "" },
              { id: "atcoder", name: "AtCoder", handle: "" },
            ]}
            fetchContests={() => []}
            fetchSubmissions={() => ({ total: 0, offset: 0, limit: 50, items: [] })}
          />
        </View>
      </If>

      <If when={mode() === "bridge-async-multi-year"}>
        <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}>
          <Text testID="harness-bridge-calls" style={{ fontSize: FONT_SIZE.micro }} class="text-foreground">
            {`bridgeCalls:${bridgeCalls().join(",")}`}
          </Text>
          <TrainingView
            active
            dashboardBridge={{
              trainingDashboard: (w, y) => {
                bridgeCalls.set([...bridgeCalls(), `sync:${w ?? "null"}:${y ?? "null"}`]);
                return {
                  ok: true,
                  dashboard: {
                    ...makeSampleDashboard(),
                    window: (w as TimeWindow) ?? "all",
                  },
                };
              },
              trainingDashboardAsync: async (w, y) => {
                bridgeCalls.set([...bridgeCalls(), `async:${w ?? "null"}:${y ?? "null"}`]);
                return {
                  ok: true,
                  dashboard: {
                    ...makeSampleDashboard(),
                    window: (w as TimeWindow) ?? "all",
                  },
                };
              },
            }}
            fetchProgression={() => liveProgression}
            fetchOjSources={() => [{ id: "codeforces", name: "Codeforces", handle: "tourist" }]}
            fetchContests={() => []}
            fetchSubmissions={() => makeSampleSubmissions()}
          />
        </View>
      </If>

      <If when={mode() === "bridge-sync-multi-year"}>
        <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}>
          <Text testID="harness-bridge-calls" style={{ fontSize: FONT_SIZE.micro }} class="text-foreground">
            {`bridgeCalls:${bridgeCalls().join(",")}`}
          </Text>
          <TrainingView
            active
            dashboardBridge={{
              trainingDashboard: (w, y) => {
                bridgeCalls.set([...bridgeCalls(), `sync:${w ?? "null"}:${y ?? "null"}`]);
                return {
                  ok: true,
                  dashboard: {
                    ...makeSampleDashboard(),
                    window: (w as TimeWindow) ?? "all",
                  },
                };
              },
            }}
            fetchProgression={() => liveProgression}
            fetchOjSources={() => [{ id: "codeforces", name: "Codeforces", handle: "tourist" }]}
            fetchContests={() => []}
            fetchSubmissions={() => makeSampleSubmissions()}
          />
        </View>
      </If>

      <If when={mode() === "shell-populated"}>
        <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}>
          <Text testID="harness-marked-seen" style={{ fontSize: FONT_SIZE.micro }} class="text-foreground">
            {`seen:${markedSeenCount()}`}
          </Text>
          <TrainingView
            active
            practiceNew={(input) => ({ ok: false, error: `harness-new:${input}` })}
            fetchDashboard={(w) => ({
              ...makeSampleDashboard(),
              window: w,
            })}
            fetchPractice={() => makeEmptyPractice()}
            fetchProgression={() => liveProgression}
            setSkillStatus={(nodeId: string, status: SkillManualStatus) => {
              liveProgression = {
                ...liveProgression,
                nodes: liveProgression.nodes.map((n) =>
                  n.id === nodeId
                    ? {
                        ...n,
                        manualStatus: status,
                        level: status === "auto" ? n.provenLevel : status,
                        selfAssessed: status === "proficient",
                      }
                    : n,
                ),
              };
              return { ok: true, data: liveProgression };
            }}
            setDomainSkillStatus={(domainId: string, status: SkillManualStatus) => {
              liveProgression = {
                ...liveProgression,
                nodes: liveProgression.nodes.map((n) =>
                  n.domain === domainId
                    ? {
                        ...n,
                        manualStatus: status,
                        level: status === "auto" ? n.provenLevel : status,
                        selfAssessed: status === "proficient",
                      }
                    : n,
                ),
              };
              return { ok: true, data: liveProgression };
            }}
            markAchievementsSeen={() => {
              markedSeenCount.set(markedSeenCount() + 1);
              liveProgression = {
                ...liveProgression,
                achievementSummary: { ...liveProgression.achievementSummary, unreadCount: 0 },
                achievements: liveProgression.achievements.map((a) => ({ ...a, isNew: false })),
                newlyUnlocked: [],
              };
              return true;
            }}
            fetchOjSources={() => [
              { id: "codeforces", name: "Codeforces", handle: "tourist" },
              { id: "atcoder", name: "AtCoder", handle: "tourist" },
            ]}
            fetchContests={() => [
              {
                platform: "codeforces",
                contestId: "2077",
                name: "Codeforces Round 2077 (Div. 2)",
                startTime: Math.floor(Date.now() / 1000) + 86400,
                durationSec: 7200,
                endTime: Math.floor(Date.now() / 1000) + 86400 + 7200,
                status: "upcoming",
                url: null,
                updatedAt: "2026-12-03T00:00:00Z",
              },
            ]}
            fetchSubmissions={() => makeSampleSubmissions()}
          />
        </View>
      </If>

      <If when={mode() === "schedule-populated"}>
        <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}>
          <ScheduleView
            active
            fetchContests={() => [
              {
                platform: "codeforces",
                contestId: "2077",
                name: "Codeforces Round 2077 (Div. 2)",
                startTime: Math.floor(Date.now() / 1000) + 86400,
                durationSec: 7200,
                endTime: Math.floor(Date.now() / 1000) + 86400 + 7200,
                status: "upcoming",
                url: null,
                updatedAt: "2026-12-03T00:00:00Z",
              },
              {
                platform: "atcoder",
                contestId: "abc400",
                name: "AtCoder Beginner Contest 400",
                startTime: Math.floor(Date.now() / 1000) + 2 * 86400,
                durationSec: 6000,
                endTime: Math.floor(Date.now() / 1000) + 2 * 86400 + 6000,
                status: "upcoming",
                url: null,
                updatedAt: "2026-12-03T00:00:00Z",
              },
            ]}
          />
        </View>
      </If>

      <If when={mode() === "schedule-empty"}>
        <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}>
          <ScheduleView active fetchContests={() => []} />
        </View>
      </If>

      <If when={mode() === "progression-error"}>
        <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}>
          <TrainingView
            active
            fetchDashboard={(w) => ({ ...makeSampleDashboard(), window: w })}
            fetchProgression={() => {
              throw new ProgressionLoadError("invalid training/progression.toml", {
                file: "training/progression.toml",
                line: 3,
                column: 8,
                message: "unknown variant `mastered`",
              });
            }}
            fetchOjSources={() => [{ id: "codeforces", name: "Codeforces", handle: "tourist" }]}
            fetchContests={() => []}
            fetchSubmissions={() => makeSampleSubmissions()}
          />
        </View>
      </If>

      <If when={mode() === "overview"}>
        <OverviewTab
          data={{ status: "ready", data: makeSampleDashboard() }}
          window={win()}
          onDrilldownLevel={() => {}}
          onDrilldownTag={() => {}}
        />
      </If>

      <If when={mode() === "local-overview"}>
        <OverviewTab
          data={{
            status: "ready",
            data: {
              ...makeSampleDashboard(),
              hasLocalRecords: true,
              localSolvedCount: 3,
              accounts: [],
              ratingSeries: [],
              kpi: {
                ...makeSampleDashboard().kpi,
                totalAc: 3,
                totalSubmissions: 3,
                windowAc: 3,
                windowSubmissions: 3,
              },
            },
          }}
          hasConfiguredAccounts={false}
          window={win()}
          onDrilldownLevel={() => {}}
          onDrilldownTag={() => {}}
        />
      </If>

      <If when={mode() === "empty"}>
        <OverviewTab
          data={{
            status: "ready",
            data: {
              ...makeSampleDashboard(),
              hasLocalRecords: false,
              localSolvedCount: 0,
              accounts: [],
              kpi: {
                ...makeSampleDashboard().kpi,
                totalSubmissions: 0,
                totalAc: 0,
                windowAc: 0,
                windowSubmissions: 0,
              },
              ratingSeries: [],
            },
          }}
          ojSources={[
            { id: "codeforces", name: "Codeforces", handle: "" },
            { id: "atcoder", name: "AtCoder", handle: "" },
          ]}
          hasConfiguredAccounts={false}
          window={win()}
          onDrilldownLevel={() => {}}
          onDrilldownTag={() => {}}
          onOpenManualLog={() => openedRecord.set("manual-log-opened")}
        />
      </If>

      <If when={mode() === "async-states"}>
        <AsyncStatesHarness />
      </If>

      <If when={mode() === "native-difficulty"}>
        {(() => {
          setOjPlatformsMetadata([
            {
              pluginId: "luogu",
              name: "洛谷",
              enabled: true,
              difficulty: {
                kind: "tiers",
                tiers: [
                  { value: 1, label: "入门", labelEn: "Beginner", color: "#fe4c61" },
                  { value: 5, label: "提高+/省选-", labelEn: "Medium+/Provincial-", color: "#3498db" },
                ],
              },
              oj: {
                handlePlaceholder: "输入 UID、用户名或主页链接",
                handlePlaceholderEn: "Enter UID, username or profile URL",
              },
            },
          ]);
          return (
            <View style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column", gap: SPACE[8] }}>
              <DifficultyCard distribution={{ levels: [0, 0, 12, 5, 0], unrated: 0 }} />
            </View>
          );
        })()}
      </If>
    </View>
  );
}

mount(TrainingTestHarness);

import { describe, expect, open, test } from "nsh/test";
import type { ManualLogRequestJs } from "xcpc-workstation/native";
import { en, resolveLocalized, zhCN } from "./i18n";
import { resolveOverviewNextProblem } from "./training/OverviewTab";
import { dedupeAndNormalizePracticeEntries } from "./training/PracticeTab";
import type { PracticeEntry } from "./training/practiceGroups";
import { openProblemInPractice, resolveOpenInPracticeTarget } from "./training/openInPractice";
import {
  attachVpSession,
  clearRunningVp,
  clearRunningVpIfMatch,
  hasRunningVp,
  markVpFinished,
  runningVpElapsed,
  runningVpPaused,
  runningVpRemaining,
  setVpPaused,
} from "./training/vpSessionStore";
import { spaceName, windowTitle } from "./logic";
import { goSpace, setSpaceHidden, space } from "./store/navigation";
import { adoptNewWorkspace, info } from "./store/workspace";
import {
  applyOptimisticDomainSkillStatus,
  applyOptimisticSkillStatus,
  computeChainHighlight,
  computeFitTransform,
  countDagCrossings,
  drilldownFromSkillNode,
  filterAchievements,
  filterSheetSections,
  findInferredSourceNode,
  formatNewlyUnlockedToastText,
  groupSheetSections,
  isValidSheetSlug,
  layoutDomainDag,
  zoomAtPoint,
  type AchievementState,
  type ProblemSheetSectionState,
  type SkillNodeState,
  type TrainingProgression,
} from "./training/progressionLogic";
import {
  indexOjPlatformsMetadata,
  resolveAccountRatingColor,
  resolveHandlePlaceholder,
  resolveNativeDifficulty,
  resolveSourceDifficulty,
  type OjPlatformMetadata,
} from "./training/difficulty";
import { pickYearTicks } from "./training/RatingChartCard";
import {
  buildRollingHeatmapGrid,
  collectInPracticeKeys,
  DEFAULT_SUBMISSIONS_FILTER,
  drilldownFromLevel,
  drilldownFromTag,
  formatCountdown,
  formatDuration,
  formatSubmissionTitle,
  formatTagLabel,
  groupContestsByTime,
  hasActiveSubmissionsFilter,
  heatmapLevel,
  type PracticeView,
  heatmapLevelColor,
  heatmapThresholds,
  isHiddenInternalTag,
  niceRatingTicks,
  platformDisplayName,
  verdictDisplayLabel,
  verdictTone,
  type ContestCalendarItem,
} from "./training/types";

describe("Training space helpers & drill-down state", () => {
  test("drilldownFromLevel fills AC verdict and the self-rated level", () => {
    const f = drilldownFromLevel(4);
    expect(f.verdict).toBe("AC");
    expect(f.minDifficulty).toBe(4);
    expect(f.maxDifficulty).toBe(4);
    expect(f.tag).toBe("");
    expect(hasActiveSubmissionsFilter(f)).toBe(true);
    expect(hasActiveSubmissionsFilter(DEFAULT_SUBMISSIONS_FILTER)).toBe(false);
  });

  test("drilldownFromTag fills tag and AC verdict", () => {
    const f = drilldownFromTag("graphs");
    expect(f.verdict).toBe("AC");
    expect(f.tag).toBe("graphs");
    expect(f.minDifficulty).toBeNull();
    expect(f.maxDifficulty).toBeNull();
    expect(hasActiveSubmissionsFilter(f)).toBe(true);
  });

  test("buildRollingHeatmapGrid builds a 53-week Monday-start rolling 12-month grid and merges sparse cells", () => {
    const endDate = new Date(2026, 10, 26); // 2026-11-26 (Thu)
    const grid = buildRollingHeatmapGrid(
      [
        { date: "2025-12-15", acCount: 2, submissionCount: 4, topDifficulty: 3 },
        { date: "2026-11-26", acCount: 3, submissionCount: 5, topDifficulty: 4 },
        { date: "2020-01-01", acCount: 9, submissionCount: 9, topDifficulty: 5 },
      ],
      endDate,
    );
    expect(grid.weeks).toBe(53);
    expect(grid.days[0].dayOfWeek).toBe(0); // Monday-aligned start
    expect(new Date(`${grid.days[0].date}T00:00:00Z`).getUTCDay()).toBe(1);
    // 2026-11-26 is a Thursday -> row 3 (Mon = 0).
    expect(grid.days[grid.days.length - 1].dayOfWeek).toBe(3);
    expect(grid.days[grid.days.length - 1].date).toBe("2026-11-26");
    expect(grid.days.length).toBeGreaterThanOrEqual(365);
    expect(grid.days.length).toBeLessThanOrEqual(371);
    expect(grid.monthStarts.length).toBeGreaterThanOrEqual(12);

    const prevYearCell = grid.days.find((d) => d.date === "2025-12-15");
    expect(prevYearCell).toBeDefined();
    expect(prevYearCell!.acCount).toBe(2);
    expect(prevYearCell!.topDifficulty).toBe(3);

    const todayCell = grid.days.find((d) => d.date === "2026-11-26");
    expect(todayCell).toBeDefined();
    expect(todayCell!.acCount).toBe(3);
    expect(todayCell!.submissionCount).toBe(5);
    expect(todayCell!.topDifficulty).toBe(4);

    // Cells older than 12 months are excluded from the rolling grid
    expect(grid.days.find((d) => d.date === "2020-01-01")).toBeUndefined();

    // Leap day coverage when rolling window crosses Feb 29
    const leapGrid = buildRollingHeatmapGrid(
      [{ date: "2024-02-29", acCount: 4, submissionCount: 6 }],
      new Date(2024, 11, 31),
    );
    const leapDay = leapGrid.days.find((d) => d.date === "2024-02-29");
    expect(leapDay).toBeDefined();
    expect(leapDay!.acCount).toBe(4);
  });

  test("heatmap levels adapt to the person's own P25 / P50 / P75 over active days", () => {
    const days = [0, 1, 1, 2, 3, 4, 6, 10].map((acCount) => ({ acCount }));
    const th = heatmapThresholds(days);
    expect(th).toEqual([1, 3, 6]);
    expect(heatmapLevel(0, th)).toBe(0);
    expect(heatmapLevel(1, th)).toBe(1);
    expect(heatmapLevel(2, th)).toBe(2);
    expect(heatmapLevel(4, th)).toBe(3);
    expect(heatmapLevel(10, th)).toBe(4);
    expect(heatmapLevelColor(0, false)).not.toBe(heatmapLevelColor(4, false));
    // A flat rhythm still lights every active day at the first step.
    expect(heatmapLevel(2, heatmapThresholds([{ acCount: 2 }, { acCount: 2 }]))).toBe(1);
  });

  test("time, duration, rating ticks, local platform/verdict, and contest grouping helpers behave cleanly", () => {
    expect(platformDisplayName("codeforces")).toBe("Codeforces");
    expect(platformDisplayName("atcoder")).toBe("AtCoder");
    expect(platformDisplayName("local", false)).toBe("本地");
    expect(platformDisplayName("local", true)).toBe("Local");

    // Chinese defaults
    expect(formatDuration(7200)).toBe("2 小时");
    expect(formatDuration(8100)).toBe("2 小时 15 分");
    expect(formatDuration(2700)).toBe("45 分");
    expect(formatDuration(7 * 86_400)).toBe("7 天");
    expect(formatCountdown(100_000, 10_000)).toBe("1 天");
    expect(formatCountdown(13_600, 10_000)).toBe("1 小时");

    // English mode
    expect(formatDuration(7200, true)).toBe("2h");
    expect(formatDuration(5400, true)).toBe("1h 30m");
    expect(formatDuration(7 * 86_400, true)).toBe("7d");
    expect(formatCountdown(100_000, 10_000, true)).toBe("1d 1h");

    // Nice rating ticks cover 3000+ cleanly
    const highTicks = niceRatingTicks(1200, 4000);
    expect(highTicks.some((v) => v >= 3000)).toBe(true);
    expect(highTicks.some((v) => v >= 3500)).toBe(true);

    // Contest grouping into Today / This Week / Later / Finished
    const now = Math.floor(new Date(2026, 10, 24, 12, 0, 0).getTime() / 1000);
    const contests: ContestCalendarItem[] = [
      { platform: "codeforces", contestId: "1", name: "Today Round", startTime: now + 3600, durationSec: 7200, endTime: now + 10800, status: "upcoming", updatedAt: "" },
      { platform: "atcoder", contestId: "2", name: "Week Round", startTime: now + 3 * 86_400, durationSec: 6000, endTime: now + 3 * 86_400 + 6000, status: "upcoming", updatedAt: "" },
      { platform: "codeforces", contestId: "3", name: "Later Round", startTime: now + 12 * 86_400, durationSec: 7200, endTime: now + 12 * 86_400 + 7200, status: "upcoming", updatedAt: "" },
      { platform: "codeforces", contestId: "4", name: "Old Round", startTime: now - 86_400, durationSec: 7200, endTime: now - 79_200, status: "finished", updatedAt: "" },
    ];
    const groups = groupContestsByTime(contests, now);
    expect(groups.map((g) => g.group)).toEqual(["today", "thisWeek", "later", "finished"]);

    expect(verdictTone("AC")).toBe("ac");
    expect(verdictTone("WA")).toBe("wa");
    expect(verdictTone("TLE")).toBe("tle");
    expect(verdictTone("ATTEMPTED")).toBe("attempted");
    expect(verdictTone("TODO")).toBe("todo");
    expect(verdictDisplayLabel("ATTEMPTED", false)).toBe("尝试中");
    expect(verdictDisplayLabel("ATTEMPTED", true)).toBe("Attempted");
    expect(verdictDisplayLabel("TODO", false)).toBe("待做");
    expect(verdictDisplayLabel("TODO", true)).toBe("Todo");

    // Chinese tag localization & English / unknown fallback
    expect(formatTagLabel("dp")).toBe("动态规划");
    expect(formatTagLabel("graphs")).toBe("图论");
    expect(formatTagLabel("constructive algorithms")).toBe("构造");
    expect(formatTagLabel("dfs and similar")).toBe("搜索");
    expect(formatTagLabel("fft")).toBe("FFT");
    expect(formatTagLabel("custom-rare-tag")).toBe("custom-rare-tag");
    expect(formatTagLabel("dp", true)).toBe("dp");
  });

  test("hiding training from the rail sends goSpace('training') to the first visible space", () => {
    const prevInfo = info();
    const prevSpace = space();
    try {
      info.set({ ...prevInfo, root: "/tmp/ws" });
      setSpaceHidden("training", true);
      goSpace("training");
      expect(space()).toBe("notes");

      setSpaceHidden("training", false);
      goSpace("training");
      expect(space()).toBe("training");
      expect(windowTitle({ workspace: true, workspaceName: "ws", space: "training" })).toBe(
        `${spaceName("training")} — ws`,
      );
    } finally {
      setSpaceHidden("training", false);
      info.set(prevInfo);
      space.set(prevSpace);
    }
  });
});

describe("Training UI headless layout & interaction tests (960x980)", () => {
  test("Overview (8F O-1..O-6): unified header, heatmap, 难度与标签 with scoped window, OJ metric tabs", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "overview" },
    });

    expect(app.shows("id:training-overview-scroll")).toBe(true);
    expect(app.shows("id:training-overview-band")).toBe(true);
    expect(app.shows("id:training-kpi-total")).toBe(true);
    expect(app.shows("id:training-kpi-streak")).toBe(true);
    expect(app.shows("id:training-kpi-today")).toBe(true);
    expect(app.shows("id:training-heatmap-card")).toBe(true);

    const topTexts = app.texts();
    // O-2: fixed totals (not the window); 0 is never grayed out.
    expect(topTexts).toContain("1500");
    expect(topTexts).toContain("近 30 天 +45");
    expect(topTexts).toContain("最长 30 天");
    expect(topTexts).toContain("3 次提交");
    // O-4: the readout row always shows a day (today by default).
    expect(app.shows("id:training-heatmap-readout")).toBe(true);
    // O-5: window 近 90 天 / 近一年 / 全部 only; no tag thresholds, no 均难.
    expect(app.shows("id:training-window-30d")).toBe(false);
    expect(app.shows("id:training-window-90d")).toBe(true);
    expect(app.shows("id:training-window-year")).toBe(true);
    expect(app.shows("id:training-window-all")).toBe(true);
    expect(app.shows("id:training-tag-min-1600")).toBe(false);
    expect(topTexts).not.toContain("均难");
    expect(topTexts).toContain("难度与标签");
    // Phase 11E: 5 self-rated levels, unrated last; no platform switch.
    expect(topTexts).toContain("中等");
    expect(topTexts).toContain("未评定");
    // Without skill-tree aliases, tags show as the OJ wrote them (R2-4).
    expect(topTexts).toContain("dp");
    expect(app.shows("id:training-tags-card")).toBe(true);
    // O-6: only OJs with a Rating get a metric tab (luogu has none).
    expect(app.shows("id:training-rating-chart")).toBe(true);
    expect(app.shows("id:training-account-codeforces")).toBe(true);
    expect(app.shows("id:training-account-luogu")).toBe(false);
    expect(topTexts).toContain("3769");
  });

  test("TrainingView Toolbar shows time range ONLY on Overview and keeps last-synced out of permanent toolbar text", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "shell-populated" },
    });

    expect(app.shows("id:training-topbar")).toBe(true);
    expect(app.shows("id:training-window-90d")).toBe(true);
    expect(app.shows("id:training-window-year")).toBe(true);
    expect(app.shows("id:training-window-all")).toBe(true);
    expect(app.shows("id:training-sync-btn")).toBe(true);
    // 「+ 添加」 lives on 做题 only (Phase 10 §2.3)
    expect(app.shows("id:training-manual-log-btn")).toBe(false);
    // Last-synced timestamp lives only in the Sync IconBtn tooltip, never permanently in the toolbar
    expect(app.shows("id:training-last-synced")).toBe(false);
    expect(app.texts().some((s) => s.includes("上次同步"))).toBe(false);

    // The overview names the next upcoming contest and links to 信息 → 赛程
    expect(app.shows("id:training-next-contest")).toBe(true);
    expect(app.texts()).toContain("Codeforces Round 2077 (Div. 2)");

    // Empty 做题 shows anchored empty state with direct 「添加」 button (no split menu or sub-tabs, S1/S2)
    await app.press("id:training-tab-practice");
    expect(app.shows("id:training-window-90d")).toBe(false);
    expect(app.shows("id:practice-empty")).toBe(true);
    expect(app.shows("id:practice-subtab-submissions")).toBe(false);
    expect(app.shows("id:companion-toggle")).toBe(false);
    await app.press("id:practice-empty-add");
    await app.waitFor("id:practice-new-input");
    expect(app.shows("id:manual-log-modal")).toBe(false);
    await app.type("id:practice-new-input", "Div 2: A");
    await app.press("id:practice-new-save");
    await app.waitFor("id:practice-new-error");
    expect(app.texts()).toContain("harness-new:Div 2: A");
    await app.press("id:practice-new-cancel");
    await app.waitUntil(() => !app.shows("id:practice-new-input"));

    // Switching back to Overview restores the time-range selector
    await app.press("id:training-tab-overview");
    expect(app.shows("id:training-window-90d")).toBe(true);
    expect(app.shows("id:training-overview-band")).toBe(true);
  });

  test("Local-only user sees Overview dashboard (not onboarding) and hides empty Rating chart", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "local-overview" },
    });

    expect(app.shows("id:training-overview-empty")).toBe(false);
    expect(app.shows("id:training-kpi-total")).toBe(true);
    expect(app.shows("id:training-kpi-streak")).toBe(true);
    expect(app.shows("id:training-kpi-today")).toBe(true);
    expect(app.shows("id:training-rating-chart")).toBe(false);
    expect(app.shows("id:training-trend-chart")).toBe(true);
  });

  test("Overview renders single OJ-accounts onboarding card + manual-log link when unconfigured", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "empty" },
    });

    expect(app.shows("id:training-overview-empty")).toBe(true);
    expect(app.shows("id:training-onboarding-oj-card")).toBe(true);
    expect(app.shows("id:training-onboarding-manual-log-btn")).toBe(true);
    expect(app.shows("id:training-onboarding-manual-card")).toBe(false);
    expect(app.shows("id:training-kpi-total")).toBe(false);
  });

  test("TrainingView shell renders 4 flattened tabs (S1), hides Sync when unconfigured, and submits ManualLogModal", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "shell" },
    });

    expect(app.shows("id:training-view")).toBe(true);
    expect(app.shows("id:training-topbar")).toBe(true);
    expect(app.shows("id:training-tab-overview")).toBe(true);
    expect(app.shows("id:training-tab-practice")).toBe(true);
    expect(app.shows("id:training-tab-skills")).toBe(true);
    expect(app.shows("id:training-tab-achievements")).toBe(true);
    expect(app.shows("id:training-tab-submissions")).toBe(false);
    expect(app.shows("id:training-tab-progression")).toBe(false);
    expect(app.shows("id:training-tab-contests")).toBe(false);
    expect(app.shows("id:training-tab-editorials")).toBe(false);
    // No upcoming contest: no 下一场 line
    expect(app.shows("id:training-next-contest")).toBe(false);
    // On empty onboarding overview, avoid duplicate manual-log buttons (card CTA is the single entry)
    expect(app.shows("id:training-onboarding-manual-log-btn")).toBe(true);
    expect(app.shows("id:training-manual-log-btn")).toBe(false);
    // Sync button & last-synced label are hidden when no OJ accounts are configured
    expect(app.shows("id:training-sync-btn")).toBe(false);
    expect(app.shows("id:training-last-synced")).toBe(false);

    // Open ManualLogModal from the single onboarding entry, type a title, and submit
    await app.press("id:training-onboarding-manual-log-btn");
    expect(app.shows("id:manual-log-modal")).toBe(true);
    await app.type("id:manual-log-problem-input", "My Custom DP Problem");
    await app.press("id:manual-log-save");
    await new Promise((r) => setTimeout(r, 30));

    const payloadText = app.texts().find((s) => s.includes("My Custom DP Problem")) ?? "";
    expect(payloadText.length).toBeGreaterThan(0);
    const parsed = JSON.parse(payloadText) as Record<string, unknown>;
    expect(parsed.title).toBe("My Custom DP Problem");
    // 「添加题目」 defaults to 待补 (Phase 10 §2.2)
    expect(parsed.status).toBe("todo");
    expect("create_in_library" in parsed).toBe(false);
  });

  test("做题 is one flat list by activity until 「分组方式」 picks sections; status marks replace pills", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");

    // No groups by default: no section headers, no round progress
    expect(app.shows("id:practice-row-board:icpc-sy/C")).toBe(true);
    expect(app.shows("id:practice-row-board:icpc-sy/D")).toBe(true);
    expect(app.shows("id:practice-row-board:icpc-sy/A")).toBe(false);
    expect(app.texts().some((s) => s.startsWith("补题 "))).toBe(false);
    expect(app.shows("id:practice-section-header-board:icpc-sy")).toBe(false);
    // Contest groups appear in the left sidebar as normal groups with filtered counts (B2)
    const countAfter = (label: string) => {
      const xs = app.texts();
      const idx = xs.indexOf(label);
      return idx >= 0 ? xs[idx + 1] : undefined;
    };
    expect(app.shows("id:practice-sidebar-contest-board:icpc-sy")).toBe(true);
    expect(countAfter("全部")).toBe("4");
    expect(countAfter("杭州站")).toBe("0");
    // 待做 (default) leaves done problems out; 已完成 shows them and updates sidebar counts (B2)
    expect(app.shows("id:practice-row-codeforces:1899b")).toBe(false);
    await app.press("id:practice-filter-done");
    expect(app.shows("id:practice-row-board:icpc-hz/A")).toBe(true);
    expect(app.shows("id:practice-row-board:icpc-sy/C")).toBe(false);
    expect(countAfter("全部")).toBe("4");
    expect(countAfter("杭州站")).toBe("1");
    await app.press("id:practice-filter-all");
    expect(countAfter("全部")).toBe("8");
    await app.press("id:practice-filter-todo");
    // No algorithm tags anywhere
    expect(app.texts().some((s) => s.includes("greedy") || s.includes("dp"))).toBe(false);

    // 比赛: a round is a section, its problems by index
    await app.press("id:practice-group-by");
    await app.press("比赛");
    await app.waitFor("id:practice-section-header-board:icpc-sy");
    expect(app.texts()).toContain("沈阳站");
    expect(app.shows("id:practice-section-header-sheet:SFOI 洛谷综合题单")).toBe(true);
    const texts = app.texts();
    expect(texts.indexOf("C")).toBeLessThan(texts.indexOf("D"));

    // Status through the floating bar: 已过 leaves 待做
    await app.press("id:practice-row-board:icpc-sy/C-check");
    await app.waitFor("id:practice-batch-bar");
    await app.press("id:practice-batch-status");
    await app.press("已过 >> nth=1");
    expect(app.texts().join(" ")).toContain("board:icpc-sy/C=ac");
    await app.waitUntil(() => !app.shows("id:practice-row-board:icpc-sy/C"));

    // A collapsed section hides its rows
    await app.press("id:practice-section-header-sheet:SFOI 洛谷综合题单-toggle");
    await app.waitUntil(() => !app.shows("id:practice-row-luogu:p3374"));

    // Search under 全部 narrows by round title too (B21: expand search icon if collapsed in narrow center pane)
    await app.press("id:practice-filter-all");
    if (app.shows("id:practice-search-toggle")) {
      await app.press("id:practice-search-toggle");
    }
    await app.type("id:practice-search", "杭州");
    await app.waitUntil(() => !app.shows("id:practice-row-board:icpc-sy/D"));
    expect(app.shows("id:practice-row-board:icpc-hz/A")).toBe(true);
  });

  test("做题: multi-select moves problems into a new group, and 分组 shows it as a section", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");
    expect(app.shows("id:practice-group-sidebar")).toBe(false);
    expect(app.shows("id:practice-batch-bar")).toBe(false);
    // The checkbox slot starts a selection; then a plain press toggles instead of opening
    await app.press("id:practice-row-board:icpc-sy/C-check");
    await app.waitFor("id:practice-batch-bar");
    await app.press("id:practice-row-codeforces:1900a");
    expect(app.texts()).toContain("已选 2 题");
    // 移入分组 → 新建分组… names it and moves both
    await app.press("id:practice-batch-move");
    await app.press("新建分组…");
    await app.waitFor("id:practice-group-name");
    await app.type("id:practice-group-name", "数论专题");
    await app.press("id:practice-group-save");
    await app.waitUntil(() => app.texts().join(" ").includes("group:move:数论专题:board:icpc-sy/C,codeforces:1900a"));
    expect(app.texts().join(" ")).toContain("group:create:数论专题:");
    expect(app.shows("id:practice-batch-bar")).toBe(false);
    // 分组方式 → 分组: the group first, the rest in 未分组
    await app.press("id:practice-group-by");
    await app.press("text:分组");
    await app.waitFor("id:practice-section-header-group:数论专题");
    expect(app.shows("id:practice-section-header-group:")).toBe(true);
    const texts = app.texts();
    expect(texts.lastIndexOf("数论专题")).toBeLessThan(texts.lastIndexOf("未分组"));
    // The section checkbox selects its rows; ✕ clears
    await app.press("id:practice-section-header-group:数论专题-check");
    await app.waitFor("id:practice-batch-bar");
    expect(app.texts()).toContain("已选 2 题");
    await app.press("id:practice-batch-clear");
    await app.waitUntil(() => !app.shows("id:practice-batch-bar"));
  });

  test("做题: 设难度 from the floating bar writes the self-rated level and shows it on the rows", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");
    await app.press("id:practice-row-board:icpc-sy/C-check");
    await app.waitFor("id:practice-batch-bar");
    await app.press("id:practice-row-luogu:p3374");
    await app.press("id:practice-batch-difficulty");
    await app.press("难");
    await app.waitUntil(() => app.texts().join(" ").includes("difficulty:board:icpc-sy/C,luogu:p3374=4"));
    await app.waitUntil(() => !app.shows("id:practice-batch-bar"));
    // R2: list rows omit difficulty dots; difficulty is shown in detail inspector & difficulty grouping
    expect(app.shows("id:practice-row-luogu:p3374-diff-dot")).toBe(false);
    expect(app.shows("id:practice-row-board:icpc-sy/C-diff-dot")).toBe(false);
    // 分组方式 → 难度: the rated rows form 「难」, the rest 「未评定」
    await app.press("id:practice-group-by");
    await app.press("text:难度");
    await app.waitFor("id:practice-section-header-difficulty:4");
    expect(app.shows("id:practice-section-header-difficulty:")).toBe(true);
  });

  test("做题 3-pane: no Submissions sub-tab; clicking a row shows detail inspector", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 1120,
      height: 980,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");
    expect(app.shows("id:practice-subtab-submissions")).toBe(false);
    expect(app.shows("id:practice-detail-pane")).toBe(true);
    await app.press("id:practice-row-codeforces:1900a");
    await app.waitFor("id:practice-detail-title");
    expect(app.texts()).toContain("Cover in Water");
    expect(app.shows("id:practice-detail-solve")).toBe(true);
  });

  test("信息 → 赛程 renders platform dropdown filter defaulting to 全部平台 (D-7)", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "schedule-populated" },
    });

    expect(app.shows("id:training-contests-scroll")).toBe(true);
    expect(app.shows("id:contests-platform-bar")).toBe(true);
    expect(app.shows("id:contests-platform-menu")).toBe(true);
    expect(app.texts()).toContain("全部平台");
  });

  test("an empty calendar shows only the anchored empty state, no filter bar (Phase 9D G-3)", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "schedule-empty" },
    });

    expect(app.shows("id:training-contests-empty")).toBe(true);
    expect(app.shows("id:training-contests-scroll")).toBe(false);
    expect(app.shows("id:contests-platform-bar")).toBe(false);
    expect(app.shows("id:training-contests-empty-show-finished")).toBe(true);
  });

  test("Progression DAG layout, bidirectional chain highlight, zoom/fit, optimistic status, achievement filtering & toast formatting", () => {
    const nodes: SkillNodeState[] = [
      {
        id: "bit",
        domain: "ds",
        name: { zh: "树状数组", en: "Fenwick" },
        layer: 0,
        prereqs: [],
        tags: ["bit"],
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
        boundSections: [],
        verifiedSnippets: [],
        recentProblems: [],
        nextLevelGap: null,
      },
      {
        id: "segtree",
        domain: "ds",
        name: { zh: "线段树", en: "Segment Tree" },
        layer: 1,
        prereqs: ["bit"],
        tags: ["data structures"],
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
        nextLevelGap: null,
      },
      {
        id: "hjt",
        domain: "ds",
        name: { zh: "主席树", en: "Persistent" },
        layer: 2,
        prereqs: ["segtree"],
        tags: ["hjt"],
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
        nextLevelGap: null,
      },
      {
        id: "st",
        domain: "ds",
        name: { zh: "ST 表", en: "Sparse Table" },
        layer: 0,
        prereqs: [],
        tags: ["st"],
        level: "untouched",
        provenLevel: "untouched",
        manualStatus: "auto",
        selfAssessed: false,
        inferred: false,
        recommendedNext: false,
        proficiency: 0,
        proficiencySource: "none",
        solves: 0,
        maxDifficulty: null,
        boundSections: [],
        verifiedSnippets: [],
        recentProblems: [],
        nextLevelGap: null,
      },
    ];

    const layout = layoutDomainDag(nodes);
    expect(layout.nodes.length).toBe(4);
    expect(layout.columnCount).toBe(3);
    expect(layout.edges.length).toBe(2);
    expect(layout.edges.find((e) => e.fromId === "bit" && e.toId === "segtree")?.kind).toBe("lit");
    expect(layout.edges.find((e) => e.fromId === "segtree" && e.toId === "hjt")?.kind).toBe("recommended");

    // Hovering segtree highlights upstream (bit) and downstream (hjt), excluding unrelated (st)
    const chain = computeChainHighlight(nodes, "segtree");
    expect(chain.activeNodeIds.has("bit")).toBe(true);
    expect(chain.activeNodeIds.has("segtree")).toBe(true);
    expect(chain.activeNodeIds.has("hjt")).toBe(true);
    expect(chain.activeNodeIds.has("st")).toBe(false);
    expect(chain.activeEdgeKeys.has("bit->segtree")).toBe(true);
    expect(chain.activeEdgeKeys.has("segtree->hjt")).toBe(true);

    // Fit & focal-point zoom (including 18-node dense domain with cross-domain prereqs)
    const denseNodes: SkillNodeState[] = Array.from({ length: 18 }, (_, i) => ({
      ...nodes[0],
      id: `ds-${i}`,
      domain: "ds",
      layer: Math.min(3, Math.floor(i / 5)),
      prereqs: i === 0 ? ["external-prereq"] : i >= 5 ? [`ds-${i - 5}`] : [],
      level: i < 5 ? "novice" : "untouched",
      recommendedNext: i === 5,
    }));
    const denseLayout = layoutDomainDag(denseNodes);
    expect(denseLayout.nodes.length).toBe(18);
    expect(denseLayout.columnCount).toBe(4);
    // Cross-domain prereq ("external-prereq") must not produce a dangling edge in single-domain canvas
    expect(denseLayout.edges.every((e) => e.fromId !== "external-prereq")).toBe(true);
    const denseFit = computeFitTransform(denseLayout.width, denseLayout.height, 640, 480);
    // B11: auto-fit clamps scale >= 1 so node font size stays >= caption (preferring panning over shrinking text)
    expect(denseFit.scale).toBeGreaterThanOrEqual(1);
    expect(denseFit.scale).toBeLessThanOrEqual(1.6);

    const fit = computeFitTransform(layout.width, layout.height, 800, 500);
    expect(fit.scale).toBeGreaterThanOrEqual(1);
    expect(fit.scale).toBeLessThanOrEqual(1.6);
    const zoomed = zoomAtPoint(fit, fit.scale * 1.25, 400, 250);
    expect(zoomed.scale).toBeGreaterThan(fit.scale);

    // Drilldown filter from skill node
    const subFilter = drilldownFromSkillNode(nodes[1]);
    expect(subFilter.verdict).toBe("AC");
    expect(subFilter.tag).toBe("data structures");

    // Optimistic manual status update (self-assessed vs learning vs auto)
    const baseProg: TrainingProgression = {
      activePresetId: "builtin:xcpc-default",
      activePresetName: "Default",
      availablePresets: [],
      treeSummary: {
        totalNodes: 4,
        litNodes: 2,
        proficientNodes: 1,
        familiarNodes: 1,
        noviceNodes: 0,
        learningNodes: 0,
        inferredNodes: 0,
        untouchedNodes: 2,
        verifiedSnippetsTotal: 0,
      },
      domains: [
        {
          id: "ds",
          name: "DS",
          order: 1,
          totalNodes: 4,
          litNodes: 2,
          proficientNodes: 1,
          verifiedSnippets: 0,
          hasRecommendedNext: true,
          uniqueSolves: 20,
        },
      ],
      nodes,
      recommendedNextIds: ["hjt"],
      recommendedProblems: [],
      sheets: [],
      achievementSummary: {
        totalCount: 0,
        unlockedCount: 0,
        earnedTiers: 0,
        totalTiers: 0,
        unreadCount: 0,
      },
      achievements: [],
      newlyUnlocked: [],
    };
    const asProficient = applyOptimisticSkillStatus(baseProg, "hjt", "proficient");
    const hjtP = asProficient.nodes.find((n) => n.id === "hjt")!;
    expect(hjtP.level).toBe("proficient");
    expect(hjtP.selfAssessed).toBe(true);
    expect(asProficient.treeSummary.litNodes).toBe(3);

    const asLearning = applyOptimisticSkillStatus(asProficient, "hjt", "learning");
    expect(asLearning.nodes.find((n) => n.id === "hjt")!.level).toBe("learning");
    expect(asLearning.treeSummary.learningNodes).toBe(1);

    // Sheet filtering & ID slug validation (Phase 8C)
    expect(isValidSheetSlug("my-dp-sheet")).toBe(true);
    expect(isValidSheetSlug("Bad Sheet!")).toBe(false);
    const sampleSections: ProblemSheetSectionState[] = [
      {
        id: "ds-bit",
        name: { zh: "树状数组", en: "Fenwick" },
        skillNodes: ["bit"],
        items: [
          { platform: "luogu", problemKey: "P3374", title: "树状数组 1", required: true, solved: false, solvedByOj: false, hasEditorial: false },
          { platform: "luogu", problemKey: "P3368", title: "P3368 树状数组 2", required: false, solved: true, solvedByOj: true, hasEditorial: false },
        ],
        totalItems: 2,
        solvedItems: 1,
        requiredItems: 1,
        solvedRequiredItems: 0,
        optionalItems: 1,
        solvedOptionalItems: 1,
        completed: false,
        proficiency: 25,
      },
    ];
    expect(filterSheetSections(sampleSections, "unsolved", "", (lt) => resolveLocalized(lt, "zh-CN"))[0].items.map((i) => i.problemKey)).toEqual(["P3374"]);
    expect(filterSheetSections(sampleSections, "required", "", (lt) => resolveLocalized(lt, "zh-CN"))[0].items.map((i) => i.problemKey)).toEqual(["P3374"]);
    expect(filterSheetSections(sampleSections, "all", "P3368", (lt) => resolveLocalized(lt, "zh-CN"))[0].items.map((i) => i.problemKey)).toEqual(["P3368"]);

    // Achievement filtering & toast formatting
    const achs: AchievementState[] = [
      {
        id: "ac-volume",
        title: { zh: "千题之路", en: "Road to 1000" },
        description: "",
        icon: "trophy",
        kind: "tiered",
        hiddenHint: "",
        unit: "",
        tiers: [50, 200, 500, 1000],
        displayTier: 2,
        currentTier: 2,
        maxTier: 4,
        unlocked: true,
        isNew: true,
        currentValue: 220,
        tierUnlocks: [],
      },
      {
        id: "streak",
        title: { zh: "日拱一卒", en: "Daily Streak" },
        description: "",
        icon: "flame",
        kind: "tiered",
        hiddenHint: "",
        unit: "",
        tiers: [7, 14, 30, 100],
        displayTier: 0,
        currentTier: 0,
        maxTier: 4,
        unlocked: false,
        isNew: false,
        currentValue: 3,
        tierUnlocks: [],
      },
      {
        id: "midnight-ac",
        title: { zh: "深夜微光", en: "Midnight Glow" },
        description: "",
        icon: "moon",
        kind: "hidden",
        hiddenHint: "quiet hours",
        unit: "",
        tiers: [1],
        displayTier: 4,
        currentTier: 0,
        maxTier: 1,
        unlocked: false,
        isNew: false,
        currentValue: 0,
        tierUnlocks: [],
      },
    ];
    expect(filterAchievements(achs, "all").length).toBe(3);
    expect(filterAchievements(achs, "unlocked").map((a) => a.id)).toEqual(["ac-volume"]);
    expect(filterAchievements(achs, "in_progress").map((a) => a.id)).toEqual(["streak"]);
    expect(filterAchievements(achs, "easter_egg").map((a) => a.id)).toEqual(["midnight-ac"]);

    expect(
      formatNewlyUnlockedToastText(
        [{ id: "midnight-ac", title: { zh: "深夜微光", en: "Midnight Glow" }, tier: 1, displayTier: 4, kind: "hidden" }],
        (lt) => resolveLocalized(lt, "zh-CN"),
        {
          single: (title) => `解锁成就：${title}`,
          multiple: (count) => `新解锁 ${count} 项成就`,
        },
      ),
    ).toBe("解锁成就：深夜微光");
    expect(
      formatNewlyUnlockedToastText(
        [
          { id: "a", title: "A", tier: 1, displayTier: 1, kind: "tiered" },
          { id: "b", title: "B", tier: 1, displayTier: 1, kind: "tiered" },
        ],
        (lt) => resolveLocalized(lt, "en"),
        {
          single: (title) => `Achievement unlocked: ${title}`,
          multiple: (count) => `${count} achievements unlocked`,
        },
      ),
    ).toBe("2 achievements unlocked");
  });

  test("layoutDomainDag uses Core layers, routes long edges through lanes and removes avoidable crossings", () => {
    const mk = (id: string, layer: number, prereqs: string[]): SkillNodeState => ({
      id,
      domain: "d",
      name: id,
      layer,
      prereqs,
      tags: [],
      level: "untouched",
      provenLevel: "untouched",
      manualStatus: "auto",
      selfAssessed: false,
      inferred: false,
      recommendedNext: false,
      proficiency: 0,
      proficiencySource: "none",
      solves: 0,
      maxDifficulty: null,
      boundSections: [],
      verifiedSnippets: [],
      recentProblems: [],
      nextLevelGap: null,
    });
    // Declaration order deliberately crosses: a1->b2, a2->b1. Plus a long edge a1->c (layer 0 -> 2).
    const nodes = [
      mk("a1", 0, []),
      mk("a2", 0, []),
      mk("b1", 1, ["a2"]),
      mk("b2", 1, ["a1"]),
      mk("mid", 1, ["a2"]),
      mk("c", 2, ["a1", "b1"]),
    ];
    const lay = layoutDomainDag(nodes);
    expect(lay.columnCount).toBe(3);
    expect(countDagCrossings(lay)).toBe(0);

    // Every edge points strictly rightwards; no edge links two cards of the same column.
    const colOf = new Map(lay.nodes.map((n) => [n.node.id, n.col]));
    for (const e of lay.edges) expect(colOf.get(e.toId)!).toBeGreaterThan(colOf.get(e.fromId)!);

    // The long edge a1->c passes column 1 through a reserved lane that overlaps no card.
    const long = lay.edges.find((e) => e.key === "a1->c")!;
    expect(long.points.length).toBe(4);
    const laneY = long.points[1].y;
    for (const n of lay.nodes.filter((n) => n.col === 1)) {
      const inside = laneY >= n.y && laneY <= n.y + 44;
      expect(inside).toBe(false);
    }

    // Deterministic: same input, same layout.
    expect(JSON.stringify(layoutDomainDag(nodes))).toBe(JSON.stringify(lay));
  });

  test("groupSheetSections groups by domain order, counts problems (solvedItems/totalItems), and stays flat without domains", () => {
    const sec = (id: string, nodes: string[], completed = false, solved = 1, total = 3) =>
      ({ id, name: id, skillNodes: nodes, completed, solvedItems: solved, totalItems: total }) as unknown as ProblemSheetSectionState;
    const nodeById = new Map([
      ["n-dp", { domain: "dp" }],
      ["n-intro", { domain: "intro" }],
    ]);
    const domains = [
      { id: "intro", name: "入门", order: 0 },
      { id: "dp", name: "动态规划", order: 3 },
    ];
    const groups = groupSheetSections(
      [sec("s1", ["n-dp"], false, 1, 4), sec("s2", ["n-intro"], true, 2, 2), sec("s3", [], false, 0, 1), sec("s4", ["n-dp"], false, 2, 5)],
      nodeById,
      domains,
      "其他",
      (t) => (typeof t === "string" ? t : ""),
    );
    expect(groups.map((g) => g.id)).toEqual(["intro", "dp", "other"]);
    expect(groups[1].sections.map((s) => s.id)).toEqual(["s1", "s4"]);
    expect(groups[0].completed).toBe(1);
    expect(groups[0].solvedItems).toBe(2);
    expect(groups[0].totalItems).toBe(2);
    expect(groups[1].solvedItems).toBe(3);
    expect(groups[1].totalItems).toBe(9);

    const flat = groupSheetSections([sec("x", []), sec("y", ["unknown"])], nodeById, domains, "其他", () => "");
    expect(flat.length).toBe(1);
    expect(flat[0].id).toBe("");
  });

  test("TrainingView topbar, Overview progression strip, Skill Tree inspector & Achievements markSeen flow", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 1120,
      height: 820,
      storage: { mode: "shell-populated" },
    });
    await new Promise((r) => setTimeout(r, 40));

    // S1: Unread dot sits directly on the flattened Achievements tab; Overview strip shows unified Skills label (D9) and canonical Next Problem (D2)
    expect(app.shows("id:training-tab-achievements-dot")).toBe(true);
    expect(app.shows("id:training-progression-strip")).toBe(true);
    expect(app.shows("id:progression-strip-next-problem")).toBe(true);
    expect(app.texts()).toContain("技能");
    expect(app.texts()).not.toContain("点亮");
    expect(app.texts()).toContain("洛谷 P3374 树状数组 1");

    // 技能 jumps to the Skill Tree tab with the next node to light selected
    await app.press("id:progression-strip-skills");
    await new Promise((r) => setTimeout(r, 30));
    expect(app.shows("id:training-skill-tree-pane")).toBe(true);
    expect(app.shows("id:progression-preset-menu")).toBe(true);
    expect(app.shows("id:skill-inspector-node-detail")).toBe(true);
    // Unread dot remains on Achievements tab until user visits Achievements
    expect(app.shows("id:training-tab-achievements-dot")).toBe(true);
    // No top recommendation strip, no legend, no "required" tags (8D §2, §3.2, §5.1)
    expect(app.shows("id:skill-recommendations-strip")).toBe(false);
    expect(app.shows("id:skill-legend-capsule")).toBe(false);
    expect(app.texts()).not.toContain("必做");
    expect(app.shows("id:skill-node-bar-bit")).toBe(true);

    // Manual status lives in the ⋯ menu; a manual mark shows an undo line
    await app.press("id:skill-status-menu");
    await new Promise((r) => setTimeout(r, 20));
    await app.press("标记为学习中");
    await new Promise((r) => setTimeout(r, 30));
    expect(app.shows("id:skill-manual-note")).toBe(true);
    await app.press("id:skill-manual-undo");
    await new Promise((r) => setTimeout(r, 30));
    expect(app.shows("id:skill-manual-note")).toBe(false);

    // Escape back to the domain overview: up to 3 recommended problems for this domain
    await app.press("id:skill-inspector-close");
    await new Promise((r) => setTimeout(r, 20));
    expect(app.shows("id:skill-domain-recommendations")).toBe(true);
    expect(app.shows("id:skill-rec-problem-P3374")).toBe(true);

    // Graph domain -> node with cross-domain prereq -> prereq chip switches back to DS & selects "bit"
    await app.press("id:skill-domain-item-graph");
    await new Promise((r) => setTimeout(r, 20));
    await app.press("id:skill-node-graph-traversal");
    await new Promise((r) => setTimeout(r, 20));
    expect(app.shows("id:skill-prereq-pill-bit")).toBe(true);
    await app.press("id:skill-prereq-pill-bit");
    await new Promise((r) => setTimeout(r, 20));
    expect(app.shows("id:skill-node-bit")).toBe(true);
    expect(app.shows("id:skill-inspector-bound-sheets")).toBe(true);
    expect(app.shows("id:skill-snippet-card-fenwick-tree")).toBe(true);

    // S1: "Open sheet section" jumps to Practice tab with the sheet selected in the left sidebar
    await app.press("id:skill-open-sheet-section-ds-bit");
    await new Promise((r) => setTimeout(r, 40));
    expect(app.shows("id:training-practice")).toBe(true);
    expect(app.shows("id:practice-sidebar-sheet-builtin:sfoi-luogu")).toBe(true);
    expect(app.shows("id:practice-companion-toggle")).toBe(true);
    expect(app.texts()).toContain("树状数组 1");
    expect(app.texts()).not.toContain("luogu");

    // Achievements tab: hides preset menu, shows grid, hidden title ？？？, marks seen, dot cleared
    await app.press("id:training-tab-achievements");
    await new Promise((r) => setTimeout(r, 40));
    expect(app.shows("id:progression-preset-menu")).toBe(false);
    expect(app.shows("id:training-achievements-scroll")).toBe(true);
    expect(app.shows("id:achievement-card-ac-volume")).toBe(true);
    expect(app.shows("id:achievement-card-midnight-ac")).toBe(true);
    expect(app.texts()).toContain("？？？");
    expect(app.texts()).toContain("seen:1");
    expect(app.shows("id:training-tab-achievements-dot")).toBe(false);
  });

  test("Skill Tree shows a recoverable error state instead of spinning when Core reports a broken config", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 1120,
      height: 820,
      storage: { mode: "progression-error" },
    });
    await new Promise((r) => setTimeout(r, 40));
    await app.press("id:training-tab-skills");
    await new Promise((r) => setTimeout(r, 30));
    expect(app.shows("id:progression-error-state")).toBe(true);
    expect(app.texts()).toContain("training/progression.toml 第 3 行");
    expect(app.shows("id:progression-error-retry")).toBe(true);
    expect(app.shows("id:progression-error-reveal")).toBe(true);
    expect(app.shows("id:training-skill-tree-pane")).toBe(false);
  });

  test("Phase 8E: native difficulty resolution never falls back to CF scale for other platforms", () => {
    const luoguMeta: OjPlatformMetadata = {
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
        handlePlaceholder: "输入 UID",
        handlePlaceholderEn: "Enter UID",
      },
    };
    const nowcoderMeta: OjPlatformMetadata = {
      pluginId: "nowcoder",
      name: "牛客",
      enabled: true,
      difficulty: {
        kind: "tiers",
        tiers: [{ value: 3, label: "3星", labelEn: "3★", color: "#f59e0b" }],
      },
      rating: {
        tiers: [
          { min: 0, label: "灰名", color: "#808080" },
          { min: 1800, label: "黄名", color: "#eab308" },
        ],
      },
    };
    const map = indexOjPlatformsMetadata([luoguMeta, nowcoderMeta]);

    // Luogu discrete tier renders localized label + native color
    const lgZh = resolveNativeDifficulty({ rating: 5, platform: "luogu", metadataByPlatform: map, isEn: false });
    expect(lgZh?.text).toBe("提高+/省选-");
    expect(lgZh?.color).toBe("#3498db");
    expect(lgZh?.isNativeColor).toBe(true);

    const lgEn = resolveNativeDifficulty({ rating: 5, platform: "luogu", metadataByPlatform: map, isEn: true });
    expect(lgEn?.text).toBe("Medium+/Provincial-");

    // Unknown non-CF platform without metadata uses neutral native color, never CF tierToken
    const unknownPlat = resolveNativeDifficulty({ rating: 5, platform: "atcoder", metadataByPlatform: map, isEn: false });
    expect(unknownPlat?.text).toBe("5");
    expect(unknownPlat?.isNativeColor).toBe(true);
    expect(unknownPlat?.color).toBe("#71717A");

    // Account rating color uses [rating] spec on NowCoder, and returns null on Luogu (no [rating])
    expect(resolveAccountRatingColor("nowcoder", 1900, map)).toBe("#eab308");
    expect(resolveAccountRatingColor("luogu", 1900, map)).toBeNull();

    // Handle placeholder localization
    expect(resolveHandlePlaceholder(luoguMeta.oj, false, "fallback")).toBe("输入 UID");
    expect(resolveHandlePlaceholder(luoguMeta.oj, true, "fallback")).toBe("Enter UID");
    expect(resolveHandlePlaceholder(null, false, "fallback")).toBe("fallback");
  });

  test("Phase 8E: heatmap grid keeps the day's top problem for the readout", () => {
    const grid = buildRollingHeatmapGrid(
      [
        {
          date: "2026-11-24",
          acCount: 2,
          submissionCount: 4,
          topProblemPlatform: "luogu",
          topProblemKey: "P1001",
          topProblemTitle: "Blue Problem",
          topDifficulty: 4,
        },
      ],
      new Date(2026, 10, 24),
    );
    const cell = grid.days.find((d) => d.date === "2026-11-24")!;
    expect(cell.topProblemPlatform).toBe("luogu");
    expect(cell.topProblemKey).toBe("P1001");
    expect(cell.topDifficulty).toBe(4);
  });

  test("Phase 8E UI: native tier rendering, no priority override modal, and Phase 8E-UI pure helpers", async () => {
    // Pure helpers: title dedup (B-6), 400-pt buckets (B-2), source difficulty (B-7), hidden tags (§5), domain batch & inferred source (A-7/A-8)
    expect(formatSubmissionTitle({ problemKey: "165D", displayKey: "CF 165D", problemTitle: "CF 165D - Beard Graph" })).toEqual({
      key: "CF 165D",
      title: "Beard Graph",
    });
    expect(formatSubmissionTitle({ problemKey: "CF 165D - Beard Graph", displayKey: "CF 165D - Beard Graph", problemTitle: "CF 165D - Beard Graph" })).toEqual({
      key: "CF 165D",
      title: "Beard Graph",
    });
    expect(formatSubmissionTitle({ problemKey: "1900A", displayKey: "CF 1900A", problemTitle: "A. Cover in Water" })).toEqual({
      key: "CF 1900A",
      title: "Cover in Water",
    });

    expect(isHiddenInternalTag("*special")).toBe(true);
    expect(isHiddenInternalTag("dp")).toBe(false);

    const luoguMap = indexOjPlatformsMetadata([
      {
        pluginId: "luogu",
        name: "洛谷",
        enabled: true,
        difficulty: {
          kind: "tiers",
          tiers: [{ value: 1, label: "入门", labelEn: "Beginner", color: "#fe4c61" }],
        },
      },
    ]);
    expect(resolveSourceDifficulty({ difficulty: "入门", platform: "luogu", metadataByPlatform: luoguMap, isEn: false })?.color).toBe("#fe4c61");
    expect(resolveSourceDifficulty({ difficulty: "1900", platform: "codeforces", metadataByPlatform: luoguMap, isEn: false })?.text).toBe("1900");

    const sampleNodes: SkillNodeState[] = [
      {
        id: "base",
        domain: "ds",
        name: { zh: "基础", en: "Base" },
        layer: 0,
        prereqs: [],
        tags: [],
        level: "proficient",
        provenLevel: "untouched",
        manualStatus: "auto",
        selfAssessed: false,
        inferred: true,
        recommendedNext: false,
        proficiency: 0,
        proficiencySource: "none",
        solves: 0,
        maxDifficulty: null,
        boundSections: [],
        verifiedSnippets: [],
        recentProblems: [],
        nextLevelGap: null,
      },
      {
        id: "adv",
        domain: "ds",
        name: { zh: "线段树", en: "Segtree" },
        layer: 1,
        prereqs: ["base"],
        tags: [],
        level: "familiar",
        provenLevel: "familiar",
        manualStatus: "auto",
        selfAssessed: false,
        inferred: false,
        recommendedNext: false,
        proficiency: 65,
        proficiencySource: "tags",
        solves: 5,
        maxDifficulty: 4,
        boundSections: [],
        verifiedSnippets: [],
        recentProblems: [],
        nextLevelGap: null,
      },
    ];
    expect(findInferredSourceNode(sampleNodes, "base")?.id).toBe("adv");
    const domProg: TrainingProgression = {
      activePresetId: "p",
      activePresetName: "P",
      availablePresets: [],
      treeSummary: {
        totalNodes: 2,
        litNodes: 2,
        proficientNodes: 1,
        familiarNodes: 1,
        noviceNodes: 0,
        learningNodes: 0,
        inferredNodes: 1,
        untouchedNodes: 0,
        verifiedSnippetsTotal: 0,
      },
      domains: [
        {
          id: "ds",
          name: "DS",
          order: 0,
          totalNodes: 2,
          litNodes: 2,
          proficientNodes: 1,
          verifiedSnippets: 0,
          hasRecommendedNext: false,
          uniqueSolves: 5,
        },
      ],
      nodes: sampleNodes,
      recommendedNextIds: [],
      recommendedProblems: [],
      sheets: [],
      achievementSummary: { totalCount: 0, unlockedCount: 0, earnedTiers: 0, totalTiers: 0, unreadCount: 0 },
      achievements: [],
      newlyUnlocked: [],
    };
    const domProficient = applyOptimisticDomainSkillStatus(domProg, "ds", "proficient");
    expect(domProficient.treeSummary.proficientNodes).toBe(2);
    expect(domProficient.nodes.find((n) => n.id === "adv")?.manualStatus).toBe("proficient");

    const app = await open("./training/testHarness.tsx", {
      width: 1120,
      height: 1100,
      storage: { mode: "native-difficulty" },
    });
    await new Promise((r) => setTimeout(r, 40));

    // Self-rated distribution in DifficultyCard; no priority override modal exists
    expect(app.shows("id:training-buckets-card")).toBe(true);
    expect(app.shows("id:training-difficulty-4")).toBe(true);
    expect(app.shows("id:priority-override-modal")).toBe(false);
  });

  test("Phase 8E §5: at 960px width SkillTreePane opens overlay drawer and keeps zoom HUD inside visible canvas", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 900,
      height: 820,
      storage: { mode: "shell-populated" },
    });
    await new Promise((r) => setTimeout(r, 40));
    await app.press("id:progression-strip-skills");
    await new Promise((r) => setTimeout(r, 40));
    expect(app.shows("id:skill-inspector-drawer")).toBe(true);
    expect(app.shows("id:skill-zoom-hud")).toBe(true);
    expect(app.shows("id:skill-zoom-fit")).toBe(true);
  });

  test("Rating chart year ticks thin out on dense spans", () => {
    // Dense 56-year span in a 320px plot must thin to readable intervals instead of colliding.
    const wide = pickYearTicks(1970, 2026, 320);
    expect(wide.length).toBeGreaterThanOrEqual(2);
    expect(wide.length).toBeLessThanOrEqual(8);
    expect(wide.every((y) => y % 10 === 0)).toBe(true);

    // Short 4-year span in a 320px plot shows every whole year.
    expect(pickYearTicks(2022, 2026, 320)).toEqual([2023, 2024, 2025, 2026]);
  });

  test("Phase 10.5 Wave 2: vpSessionStore keeps background VP clock running without rewinding and stops on finish", () => {
    clearRunningVp();
    try {
      const liveSession = {
        id: "vp-bg-1",
        contestId: "icpc-2025",
        contestTitle: "ICPC 2025 Regional",
        teamName: "My Team",
        startedAt: 1700000000,
        endedAt: null,
        elapsedSeconds: 120,
        applyFreeze: true,
        ruleSet: "icpc" as const,
        solvedCount: 1,
        penaltyMinutes: 30,
      };
      attachVpSession(liveSession, 18000);
      expect(hasRunningVp()).toBe(true);
      expect(runningVpElapsed()).toBe(120);
      expect(runningVpRemaining()).toBe(17880);

      // Re-attaching with a stale lower elapsedSeconds must not rewind the clock.
      runningVpElapsed.set(200);
      attachVpSession({ ...liveSession, elapsedSeconds: 120 }, 18000);
      expect(runningVpElapsed()).toBe(200);

      setVpPaused(true);
      expect(runningVpPaused()).toBe(true);
      setVpPaused(false);
      expect(runningVpPaused()).toBe(false);

      markVpFinished({ ...liveSession, endedAt: 1700018000, elapsedSeconds: 18000 });
      expect(hasRunningVp()).toBe(false);
    } finally {
      clearRunningVp();
    }
  });

  test("Phase 10.5 Wave 2: resolveOverviewNextProblem prioritizes running VP > recent group > loose > skill tree", () => {
    const prog = {
      recommendedProblems: [
        {
          domainId: "dp",
          nodeId: "knapsack",
          nodeName: { zh: "背包", en: "Knapsack" },
          sheetId: "s1",
          sectionId: "sec1",
          platform: "codeforces",
          problemKey: "100A",
          title: "Skill Fallback",
          url: "https://codeforces.com/problemset/problem/100/A",
          required: true,
        },
      ],
    } as unknown as TrainingProgression;

    // 4. Fallback to skill tree when practice is empty
    const p4 = resolveOverviewNextProblem(undefined, null, prog);
    expect(p4?.kind).toBe("skill");
    expect(p4?.primary).toContain("100A");

    // 3. Loose unsolved queue beats skill tree
    const looseOnly: PracticeView = {
      vpGroups: [],
      contestGroups: [],
      loose: [
        {
          key: "codeforces:1999b",
          platform: "codeforces",
          problemKey: "1999B",
          title: "Loose Head",
          status: "todo",
          addedAt: 100,
          updatedAt: 100,
        },
      ],
      done: [],
    };
    const p3 = resolveOverviewNextProblem(looseOnly, null, prog);
    expect(p3?.kind).toBe("practice");
    expect(p3?.primary).toContain("1999B");

    // 2. Most recently updated unfinished official contest / VP group beats loose
    const withGroups: PracticeView = {
      ...looseOnly,
      contestGroups: [
        {
          key: "contest:codeforces:2000",
          platform: "codeforces",
          contestId: "2000",
          title: "CF Round 966",
          done: 1,
          total: 2,
          updatedAt: 500,
          problems: [
            {
              key: "codeforces:2000d",
              platform: "codeforces",
              problemKey: "2000D",
              title: "Right Left Wrong",
              status: "todo",
              addedAt: 500,
              updatedAt: 500,
            },
          ],
        },
      ],
    };
    const p2 = resolveOverviewNextProblem(withGroups, null, prog);
    expect(p2?.kind).toBe("practice");
    expect(p2?.primary).toContain("2000D");

    // S10: Next Problem slot only shows problems (never a running VP banner)
    const p1 = resolveOverviewNextProblem(
      withGroups,
      {
        id: "vp-live",
        contestId: "c1",
        contestTitle: "ICPC Xian",
        teamName: "Team",
        startedAt: 1700000000,
        endedAt: null,
        elapsedSeconds: 60,
        applyFreeze: true,
        ruleSet: "icpc",
        solvedCount: 0,
        penaltyMinutes: 0,
      },
      prog,
    );
    expect(p1?.kind).toBe("practice");
    expect(p1?.primary).toContain("2000D");
  });

  test("S8: openProblemInPractice resolves target, records todo with keep_existing, and focuses Practice without opening mini-window", async () => {
    const r1 = resolveOpenInPracticeTarget({ platform: "Codeforces", problemId: "2025D", title: "Attribute Checks" });
    expect(r1.focusKey).toBe("codeforces:2025D");
    const r2 = resolveOpenInPracticeTarget({ slug: "atcoder:abc350_a" });
    expect(r2.platform).toBe("atcoder");
    expect(r2.problemKey).toBe("abc350_a");
    expect(r2.focusKey).toBe("atcoder:abc350_a");

    const calls: ManualLogRequestJs[] = [];
    let bumped = 0;
    let focused = "";
    await openProblemInPractice(
      { platform: "codeforces", problemId: "2025D", title: "Attribute Checks", url: "https://codeforces.com/problemset/problem/2025/D" },
      {
        recordLog: (req) => {
          calls.push(req);
          return { ok: true };
        },
        bumpRevision: () => {
          bumped += 1;
        },
        focus: (k) => {
          focused = k;
        },
      },
    );
    expect(calls.length).toBe(1);
    const req = calls[0]!;
    expect(req.status).toBe("todo");
    expect(req.keepExisting).toBe(true);
    expect(req.platform).toBe("codeforces");
    expect(req.problemKey).toBe("2025D");
    expect(bumped).toBe(1);
    expect(focused).toBe("codeforces:2025D");
  });

  test("Phase 10.5 Wave 2: collectInPracticeKeys gathers open loose, contest_groups, and bound vp_groups keys only", () => {
    const view: PracticeView = {
      vpGroups: [
        {
          contestId: "c1",
          title: "Contest 1",
          session: {
            id: "s1",
            contestId: "c1",
            contestTitle: "Contest 1",
            teamName: "T",
            startedAt: 1,
            endedAt: 2,
            elapsedSeconds: 1,
            applyFreeze: true,
            ruleSet: "icpc",
            solvedCount: 1,
            penaltyMinutes: 10,
          },
          active: false,
          durationSeconds: 18000,
          done: 1,
          total: 2,
          problems: [
            {
              key: "board:c1/A",
              label: "A",
              index: 0,
              status: "ac",
              platform: "codeforces",
              problemKey: "1999A",
              manualBinding: false,
              vpStatus: "ac",
            },
            {
              key: "board:c1/B",
              label: "B",
              index: 1,
              status: "todo",
              platform: "codeforces",
              problemKey: "1999B",
              manualBinding: false,
              vpStatus: "todo",
            },
          ],
          removed: [],
          updatedAt: 2,
        },
      ],
      contestGroups: [
        {
          key: "contest:atcoder:abc350",
          platform: "atcoder",
          contestId: "abc350",
          title: "ABC 350",
          done: 0,
          total: 1,
          updatedAt: 3,
          problems: [
            {
              key: "atcoder:abc350_d",
              platform: "atcoder",
              problemKey: "abc350_d",
              status: "attempted",
              addedAt: 3,
              updatedAt: 3,
            },
          ],
        },
      ],
      loose: [
        {
          key: "luogu:P1001",
          platform: "luogu",
          problemKey: "P1001",
          status: "todo",
          addedAt: 4,
          updatedAt: 4,
        },
      ],
      done: [],
    };
    const keys = collectInPracticeKeys(view);
    expect(keys.has("codeforces:1999b")).toBe(true);
    expect(keys.has("codeforces:1999a")).toBe(false);
    expect(keys.has("atcoder:abc350_d")).toBe(true);
    expect(keys.has("luogu:p1001")).toBe(true);
  });

  test("Phase 10.5 Wave 2: bilingual training.practice.* and training.manualLog.* i18n keys have no · or | anti-patterns", () => {
    const keys = Object.keys(zhCN).filter(
      (k) => k.startsWith("training.practice.") || k.startsWith("training.manualLog."),
    );
    expect(keys.length).toBeGreaterThan(40);
    for (const k of keys) {
      const zhVal = zhCN[k as keyof typeof zhCN];
      const enVal = en[k as keyof typeof en];
      expect(zhVal).toBeTruthy();
      expect(enVal).toBeTruthy();
      expect(zhVal.includes("·")).toBe(false);
      expect(enVal.includes("·")).toBe(false);
      expect(zhVal.includes("|")).toBe(false);
      expect(enVal.includes("|")).toBe(false);
    }
  });

  test("B29: narrow practice toolbar folds secondary controls into overflow menu and keeps primary + unclipped", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 680,
      height: 820,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");
    await app.waitFor("id:practice-toolbar-more");
    expect(app.shows("id:training-manual-log-btn")).toBe(true);
    const bar = app.layout("id:practice-toolbar");
    const addBtn = app.layout("id:training-manual-log-btn");
    expect(bar).toBeTruthy();
    expect(addBtn).toBeTruthy();
    if (bar && addBtn) {
      expect(addBtn.x + addBtn.width).toBeLessThanOrEqual(bar.x + bar.width + 1);
      expect(addBtn.width).toBeGreaterThanOrEqual(24);
    }
  });

  test("B36: openVp preserves info space host when entered from 信息 → 榜单", async () => {
    const { activeVpHost, activeVpSessionId } = await import("./info/infoStore");
    const { space } = await import("./store/navigation");
    const { openVp, vpInTraining } = await import("./training/trainingRouteStore");
    const prevSpace = space();
    const prevVp = activeVpSessionId();
    const prevHost = activeVpHost();
    try {
      space.set("info");
      openVp("vp-info-test");
      expect(space()).toBe("info");
      expect(activeVpSessionId()).toBe("vp-info-test");
      expect(vpInTraining()).toBe(false);

      space.set("training");
      openVp("vp-training-test");
      expect(space()).toBe("training");
      expect(activeVpSessionId()).toBe("vp-training-test");
      expect(vpInTraining()).toBe(true);
    } finally {
      activeVpSessionId.set(prevVp);
      activeVpHost.set(prevHost);
      space.set(prevSpace);
    }
  });

  test("P1/P2: Practice toolbar places companion receiver toggle to the left of primary `+` at far-right corner", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 1120,
      height: 820,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");
    await app.waitFor("id:practice-companion-toggle");
    const bar = app.layout("id:practice-toolbar");
    const comp = app.layout("id:practice-companion-toggle");
    const addBtn = app.layout("id:training-manual-log-btn");
    expect(bar).toBeTruthy();
    expect(comp).toBeTruthy();
    expect(addBtn).toBeTruthy();
    if (bar && comp && addBtn) {
      // P1/P2: companion receiver sits to the left of primary `+`; `+` is at the far right corner.
      expect(comp.x + comp.width).toBeLessThanOrEqual(addBtn.x + 1);
      expect(addBtn.x + addBtn.width).toBeLessThanOrEqual(bar.x + bar.width + 1);
    }
  });

  test("P5: Overview puts NextContestLine above the uniform 3×2 stats grid and omits running-VP line", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "shell-populated" },
    });
    await new Promise((r) => setTimeout(r, 40));
    expect(app.shows("id:training-live-vp-line")).toBe(false);
    expect(app.shows("id:training-next-contest")).toBe(true);
    expect(app.shows("id:training-overview-band")).toBe(true);
    expect(app.shows("id:training-progression-strip")).toBe(true);
    const nextLine = app.layout("id:training-next-contest");
    const band = app.layout("id:training-overview-band");
    const strip = app.layout("id:training-progression-strip");
    expect(nextLine).toBeTruthy();
    expect(band).toBeTruthy();
    expect(strip).toBeTruthy();
    if (nextLine && band && strip) {
      // NextContestLine sits strictly above the first stats row.
      expect(nextLine.y + nextLine.height).toBeLessThanOrEqual(band.y + 1);
      // Both stats rows sit cleanly stacked with uniform 24pt gap (no middle slot).
      const gap = strip.y - (band.y + band.height);
      expect(gap).toBeGreaterThanOrEqual(20);
      expect(gap).toBeLessThanOrEqual(28);
    }
  });

  test("B37: dedupeAndNormalizePracticeEntries splits embedded title from code and deduplicates shadow 2025D rows", () => {
    const manualShadow: PracticeEntry = {
      key: "custom:cf-2025d",
      status: "attempted",
      title: "2025D Attribute Checks",
      url: null,
      platform: null,
      problemKey: null,
      difficulty: null,
      libraryProblemId: null,
      activity: 100,
      code: "",
      bareCode: "",
      index: "",
      isManual: true,
      slug: "cf-2025d",
      upsolve: false,
      openTarget: "local:2025D Attribute Checks",
    };
    const ojMalformed: PracticeEntry = {
      key: "codeforces:2025d attribute checks",
      status: "todo",
      title: null,
      url: "https://codeforces.com/problemset/problem/2025/D",
      platform: "codeforces",
      problemKey: "2025D Attribute Checks",
      difficulty: 3,
      libraryProblemId: null,
      activity: 200,
      code: "CF 2025D Attribute Checks",
      bareCode: "2025D Attribute Checks",
      index: "2025D Attribute Checks",
      isManual: false,
      slug: "2025D Attribute Checks",
      upsolve: false,
      openTarget: "https://codeforces.com/problemset/problem/2025/D",
    };
    const atcoderOk: PracticeEntry = {
      key: "atcoder:abc350_f",
      status: "todo",
      title: "Transpose",
      url: "https://atcoder.jp/contests/abc350/tasks/abc350_f",
      platform: "atcoder",
      problemKey: "abc350_f",
      difficulty: null,
      libraryProblemId: null,
      activity: 150,
      code: "AtCoder ABC350 F",
      bareCode: "ABC350 F",
      index: "F",
      isManual: false,
      slug: "abc350_f",
      upsolve: false,
      openTarget: "atcoder:abc350_f",
    };

    const res = dedupeAndNormalizePracticeEntries([manualShadow, ojMalformed, atcoderOk]);
    expect(res.length).toBe(2);
    const cf = res.find((e) => e.platform === "codeforces")!;
    expect(cf).toBeDefined();
    expect(cf.code).toBe("CF 2025D");
    expect(cf.bareCode).toBe("2025D");
    expect(cf.title).toBe("Attribute Checks");
    expect(cf.status).toBe("attempted");
    // AtCoder `ABC350 F` must not be mis-split.
    const atc = res.find((e) => e.platform === "atcoder")!;
    expect(atc.code).toBe("AtCoder ABC350 F");
    expect(atc.bareCode).toBe("ABC350 F");
    expect(atc.title).toBe("Transpose");
  });

  test("B41: PracticeDetailPane empty-state hint uses balanced semantic line break without orphan word", () => {
    const zhLines = zhCN["training.practice.detail.empty"].split("\n");
    const enLines = en["training.practice.detail.empty"].split("\n");
    expect(zhLines.length).toBe(2);
    expect(zhLines[0]!.length).toBeGreaterThanOrEqual(6);
    expect(zhLines[1]!.length).toBeGreaterThanOrEqual(8);
    expect(enLines.length).toBe(2);
  });

  test("AsyncData Overview: pending shows PageLoading without onboarding flash, ok:false shows ErrorDisplay, retry reloads and renders data", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 820,
      storage: { mode: "async-states" },
    });
    await app.waitFor("id:training-overview-loading");
    expect(app.shows("id:training-overview-onboarding")).toBe(false);
    expect(app.shows("id:training-overview-error")).toBe(false);
    expect(app.texts()).toContain("dash:1");

    // Simulate ok: false response on initial load
    await app.press("id:harness-dash-fail-ok");
    await app.waitFor("id:training-overview-error");
    expect(app.shows("id:training-overview-loading")).toBe(false);
    expect(app.shows("id:training-overview-onboarding")).toBe(false);
    expect(app.shows("id:training-overview-retry")).toBe(true);

    // Clicking retry transitions back to loading and bypasses stamp dedup
    await app.press("id:training-overview-retry");
    await app.waitFor("id:training-overview-loading");
    expect(app.shows("id:training-overview-error")).toBe(false);
    expect(app.texts()).toContain("dash:2");

    // Resolving retry renders populated dashboard
    await app.press("id:harness-dash-resolve-populated");
    await app.waitFor("id:training-overview-band");
    expect(app.shows("id:training-overview-loading")).toBe(false);
    expect(app.shows("id:training-overview-error")).toBe(false);
    expect(app.shows("id:training-overview-onboarding")).toBe(false);
  });

  test("AsyncData Overview: missing reportJson shows ErrorDisplay, stale-while-revalidate preserves view on window switch and background error toasts", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 820,
      storage: { mode: "async-states" },
    });
    await app.waitFor("id:training-overview-loading");

    // Missing reportJson triggers initial error state
    await app.press("id:harness-dash-missing-json");
    await app.waitFor("id:training-overview-error");
    expect(app.shows("id:training-overview-retry")).toBe(true);

    // Retry and resolve populated data
    await app.press("id:training-overview-retry");
    await app.waitFor("id:training-overview-loading");
    await app.press("id:harness-dash-resolve-populated");
    await app.waitFor("id:training-overview-band");

    // Switching time window keeps existing view visible without flashing PageLoading
    await app.press("id:training-window-90d");
    await app.waitUntil(() => app.texts().includes("dash:3"));
    expect(app.shows("id:training-overview-band")).toBe(true);
    expect(app.shows("id:training-overview-loading")).toBe(false);

    // Rejecting background refresh keeps visible data and surfaces a toast error
    await app.press("id:harness-dash-reject");
    await app.waitUntil(() => app.texts().some((s) => s.includes("sync db timeout")));
    expect(app.texts().some((s) => s.includes("总览"))).toBe(true);
    expect(app.shows("id:training-overview-band")).toBe(true);
    expect(app.shows("id:training-overview-error")).toBe(false);
  });

  test("AsyncData Overview: empty-ready renders onboarding only after query resolves", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 820,
      storage: { mode: "async-states" },
    });
    await app.waitFor("id:training-overview-loading");
    expect(app.shows("id:training-overview-onboarding")).toBe(false);

    await app.press("id:harness-dash-resolve-empty");
    await app.waitFor("id:training-overview-onboarding");
    expect(app.shows("id:training-overview-loading")).toBe(false);
    expect(app.shows("id:training-overview-error")).toBe(false);
  });

  test("AsyncData Overview: stale request sequence guard ignores older response/rejection", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 820,
      storage: { mode: "async-states" },
    });
    await app.waitFor("id:training-overview-loading");
    await app.press("id:harness-dash-resolve-populated");
    await app.waitFor("id:training-overview-band");

    // Fire request 2 (90d), then immediately fire request 3 (year) before 2 settles
    await app.press("id:training-window-90d");
    await app.waitUntil(() => app.texts().includes("dash:2"));
    await app.press("id:training-window-year");
    await app.waitUntil(() => app.texts().includes("dash:3"));

    // Resolve newer request 3 with total_ac: 777
    await app.press("id:harness-dash-resolve-777");
    await app.waitUntil(() => app.texts().includes("777"));

    // Now settle older request 2 with total_ac: 111 -> must be ignored
    await app.press("id:harness-dash-resolve-first-111");
    await new Promise((r) => setTimeout(r, 30));
    expect(app.texts()).toContain("777");
    expect(app.texts()).not.toContain("111");
  });

  test("AsyncData Practice: pending shows PageLoading, rejection shows ErrorDisplay with retry, SWR preserves view and toasts on background failure", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 820,
      storage: { mode: "async-states" },
    });
    await app.press("id:training-tab-practice");
    await app.waitFor("id:training-practice-loading");
    expect(app.shows("id:practice-empty")).toBe(false);
    expect(app.shows("id:training-practice-error")).toBe(false);
    expect(app.texts()).toContain("prac:1");

    // Reject initial practice query -> ErrorDisplay + retry button
    await app.press("id:harness-prac-reject");
    await app.waitFor("id:training-practice-error");
    expect(app.shows("id:practice-empty")).toBe(false);
    expect(app.shows("id:training-practice-loading")).toBe(false);
    expect(app.shows("id:training-practice-retry")).toBe(true);

    // Retry transitions back to loading and invokes loader again
    await app.press("id:training-practice-retry");
    await app.waitFor("id:training-practice-loading");
    expect(app.texts()).toContain("prac:2");

    // Resolve retry with populated practice items
    await app.press("id:harness-prac-resolve-populated");
    await app.waitFor("id:practice-toolbar");
    expect(app.shows("id:training-practice-loading")).toBe(false);
    expect(app.shows("id:training-practice-error")).toBe(false);

    // Background reload keeps existing view rendered without PageLoading flash
    await app.press("id:harness-prac-reload");
    await app.waitUntil(() => app.texts().includes("prac:3"));
    expect(app.shows("id:practice-toolbar")).toBe(true);
    expect(app.shows("id:training-practice-loading")).toBe(false);

    // Background ok: false failure preserves visible view and shows toast
    await app.press("id:harness-prac-fail-ok");
    await app.waitUntil(() => app.texts().some((s) => s.includes("sync conflict")));
    expect(app.texts().some((s) => s.includes("做题"))).toBe(true);
    expect(app.shows("id:practice-toolbar")).toBe(true);
    expect(app.shows("id:training-practice-error")).toBe(false);
  });

  test("AsyncData Practice: missing reportJson shows ErrorDisplay, retry resolving empty shows practice-empty", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 820,
      storage: { mode: "async-states" },
    });
    await app.press("id:training-tab-practice");
    await app.waitFor("id:training-practice-loading");
    expect(app.shows("id:practice-empty")).toBe(false);

    await app.press("id:harness-prac-missing-json");
    await app.waitFor("id:training-practice-error");
    expect(app.shows("id:practice-empty")).toBe(false);

    await app.press("id:training-practice-retry");
    await app.waitFor("id:training-practice-loading");
    await app.press("id:harness-prac-resolve-empty");
    await app.waitFor("id:practice-empty");
    expect(app.shows("id:training-practice-loading")).toBe(false);
    expect(app.shows("id:training-practice-error")).toBe(false);
  });

  test("TrainingView calls trainingDashboardAsync and trainingDashboard exactly once per load when available_years contains previous year", async () => {
    const asyncApp = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "bridge-async-multi-year" },
    });
    await asyncApp.waitFor("id:training-kpi-total");
    await new Promise((r) => setTimeout(r, 40));
    expect(asyncApp.texts()).toContain("bridgeCalls:async:all:null");

    // Switching time window issues exactly one additional async bridge call (no prevYear fetch).
    await asyncApp.press("id:training-window-90d");
    await new Promise((r) => setTimeout(r, 40));
    expect(asyncApp.texts()).toContain("bridgeCalls:async:all:null,async:90d:null");

    const syncApp = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "bridge-sync-multi-year" },
    });
    await syncApp.waitFor("id:training-kpi-total");
    await new Promise((r) => setTimeout(r, 40));
    expect(syncApp.texts()).toContain("bridgeCalls:sync:all:null");
  });

  test("vpSessionStore: clearRunningVpIfMatch and workspace switch stop running VP cleanly", () => {
    clearRunningVp();
    const prevInfo = info();
    try {
      attachVpSession(
        {
          id: "vp-match-1",
          contestId: "icpc-2026",
          contestTitle: "ICPC 2026",
          teamName: "Team",
          startedAt: 1700000000,
          endedAt: null,
          elapsedSeconds: 300,
          applyFreeze: true,
          ruleSet: "icpc",
          solvedCount: 0,
          penaltyMinutes: 0,
        },
        18000,
      );
      expect(hasRunningVp()).toBe(true);

      // Mismatched session id must not clear the running VP.
      clearRunningVpIfMatch("vp-other");
      expect(hasRunningVp()).toBe(true);

      // Matching session id clears it immediately.
      clearRunningVpIfMatch("vp-match-1");
      expect(hasRunningVp()).toBe(false);

      // Re-attach and verify workspace switch clears running VP via onWorkspaceReset.
      attachVpSession(
        {
          id: "vp-match-2",
          contestId: "icpc-2026",
          contestTitle: "ICPC 2026",
          teamName: "Team",
          startedAt: 1700000000,
          endedAt: null,
          elapsedSeconds: 600,
          applyFreeze: true,
          ruleSet: "icpc",
          solvedCount: 0,
          penaltyMinutes: 0,
        },
        18000,
      );
      expect(hasRunningVp()).toBe(true);
      const nextRoot = prevInfo.root === "/tmp/vp-ws-a" ? "/tmp/vp-ws-b" : "/tmp/vp-ws-a";
      adoptNewWorkspace({ ...prevInfo, root: nextRoot, error: undefined });
      expect(hasRunningVp()).toBe(false);
    } finally {
      clearRunningVp();
      info.set(prevInfo);
    }
  });

  test("PracticeTab shows exact session-scoped remaining time, confirms early finish, and gates Enter/Escape when inactive", async () => {
    const app = await open("./training/vpClockAndShortcutsHarness.tsx", {
      width: 1120,
      height: 760,
      platform: "linux",
    });

    await app.waitFor("id:practice-sidebar-contest-board:contest-b");
    // Select secondary (unattached) active VP contest: duration 7200s, elapsed 3600s -> 1:00:00 remaining (not 5:00:00 or Alpha's 4:50:00).
    await app.press("id:practice-sidebar-contest-board:contest-b");
    await app.waitFor("id:practice-vp-detail-finish");
    expect(app.texts().some((line) => line.includes("01:00:00"))).toBe(true);
    expect(app.texts().some((line) => line.includes("05:00:00"))).toBe(false);
    expect(app.texts().some((line) => line.includes("04:50:00"))).toBe(false);

    // Clicking Finish VP opens confirmation modal with remaining time; Cancel leaves session active.
    await app.press("id:practice-vp-detail-finish");
    await app.waitFor("id:vp-finish-confirm-modal");
    expect(app.texts().some((line) => line.includes("01:00:00"))).toBe(true);
    await app.press("取消");
    await app.waitUntil(() => !app.shows("id:vp-finish-confirm-modal"));
    expect(app.texts()).toContain("finished:");

    // Confirming finishes the exact secondary VP session.
    await app.press("id:practice-vp-detail-finish");
    await app.waitFor("id:vp-finish-confirm-modal");
    await app.press("id:vp-finish-confirm-btn");
    await app.waitUntil(() => app.texts().includes("finished:vp-secondary"));

    // Select a problem row and verify Enter opens bench only while PracticeTab is active.
    await app.press("id:practice-row-board:contest-b:A");
    await app.press("id:harness-toggle-active");
    await app.waitUntil(() => app.texts().includes("active:0"));
    await app.keyboard.press("Enter");
    await new Promise((r) => setTimeout(r, 40));
    expect(app.texts()).toContain("bench:0");

    // Re-activating PracticeTab restores Enter shortcut.
    await app.press("id:harness-toggle-active");
    await app.waitUntil(() => app.texts().includes("active:1"));
    await app.keyboard.press("Enter");
    await app.waitUntil(() => app.texts().includes("bench:1"));
  });
});

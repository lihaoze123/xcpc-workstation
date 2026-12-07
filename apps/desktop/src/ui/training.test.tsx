import { describe, expect, open, test } from "nsh/test";
import { en, resolveLocalized, zhCN } from "./i18n";
import { resolveOverviewNextProblem } from "./training/OverviewTab";
import {
  attachVpSession,
  clearRunningVp,
  hasRunningVp,
  markVpFinished,
  runningVpElapsed,
  runningVpPaused,
  runningVpRemaining,
  setVpPaused,
} from "./training/vpSessionStore";
import { spaceName, windowTitle } from "./logic";
import { goSpace, info, setSpaceHidden, space } from "./store";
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
import { computeTierAxisPadL, drawableTrend, MIN_TREND_SAMPLES, pickYearTicks } from "./training/DifficultyTrendCard";
import {
  buildRollingHeatmapGrid,
  collectInPracticeKeys,
  DEFAULT_SUBMISSIONS_FILTER,
  drilldownFromBucket,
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
  type DifficultyBucket,
} from "./training/types";

describe("Training space helpers & drill-down state", () => {
  test("drilldownFromBucket fills AC verdict, and rating bounds", () => {
    const bucket: DifficultyBucket = {
      label: "1900–2099",
      min_rating: 1900,
      max_rating: 2100,
      ac_count: 12,
    };
    const f = drilldownFromBucket(bucket);
    expect(f.verdict).toBe("AC");
    expect(f.minRating).toBe(1900);
    expect(f.maxRating).toBe(2100);
    expect(f.tag).toBe("");
    expect(hasActiveSubmissionsFilter(f)).toBe(true);
    expect(hasActiveSubmissionsFilter(DEFAULT_SUBMISSIONS_FILTER)).toBe(false);
  });

  test("drilldownFromTag fills tag and AC verdict", () => {
    const f = drilldownFromTag("graphs");
    expect(f.verdict).toBe("AC");
    expect(f.tag).toBe("graphs");
    expect(f.minRating).toBeNull();
    expect(f.maxRating).toBeNull();
    expect(hasActiveSubmissionsFilter(f)).toBe(true);
  });

  test("buildRollingHeatmapGrid builds a 53-week Monday-start rolling 12-month grid and merges sparse cells", () => {
    const endDate = new Date(2026, 10, 26); // 2026-11-26 (Thu)
    const grid = buildRollingHeatmapGrid(
      [
        { date: "2025-12-15", ac_count: 2, submission_count: 4, max_rating: 1900 },
        { date: "2026-11-26", ac_count: 3, submission_count: 5, max_rating: 2100 },
        { date: "2020-01-01", ac_count: 9, submission_count: 9, max_rating: 3000 },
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
    expect(prevYearCell!.maxRating).toBe(1900);

    const todayCell = grid.days.find((d) => d.date === "2026-11-26");
    expect(todayCell).toBeDefined();
    expect(todayCell!.acCount).toBe(3);
    expect(todayCell!.submissionCount).toBe(5);
    expect(todayCell!.maxRating).toBe(2100);

    // Cells older than 12 months are excluded from the rolling grid
    expect(grid.days.find((d) => d.date === "2020-01-01")).toBeUndefined();

    // Leap day coverage when rolling window crosses Feb 29
    const leapGrid = buildRollingHeatmapGrid(
      [{ date: "2024-02-29", ac_count: 4, submission_count: 6, max_rating: 2200 }],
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

  test("difficulty trend skips months with too few rated problems", () => {
    const pts = drawableTrend([
      { period: "2026-01", median: 1500, p25: 1400, p75: 1600, ac_count: 9, rated_ac_count: MIN_TREND_SAMPLES },
      { period: "2026-02", median: 1700, ac_count: 2, rated_ac_count: MIN_TREND_SAMPLES - 1 },
      { period: "2026-03", median: null, ac_count: 5, rated_ac_count: 0 },
      { period: "2026-04", median: 1800, p25: 1600, p75: 1900, ac_count: 6, rated_ac_count: 6 },
    ]);
    expect(pts.map((p) => p.period)).toEqual(["2026-01", "2026-04"]);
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
      { platform: "codeforces", contest_id: "1", name: "Today Round", start_time: now + 3600, duration_sec: 7200, end_time: now + 10800, status: "upcoming", updated_at: "" },
      { platform: "atcoder", contest_id: "2", name: "Week Round", start_time: now + 3 * 86_400, duration_sec: 6000, end_time: now + 3 * 86_400 + 6000, status: "upcoming", updated_at: "" },
      { platform: "codeforces", contest_id: "3", name: "Later Round", start_time: now + 12 * 86_400, duration_sec: 7200, end_time: now + 12 * 86_400 + 7200, status: "upcoming", updated_at: "" },
      { platform: "codeforces", contest_id: "4", name: "Old Round", start_time: now - 86_400, duration_sec: 7200, end_time: now - 79_200, status: "finished", updated_at: "" },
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
    expect(verdictDisplayLabel("TODO", false)).toBe("待补");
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
    expect(topTexts).toContain("1600–1999");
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

    // 做题 → 补题 has its search and 「+ 添加」; the time range is gone
    await app.press("id:training-tab-practice");
    expect(app.shows("id:training-window-90d")).toBe(false);
    expect(app.shows("id:practice-search")).toBe(true);
    expect(app.shows("id:training-manual-log-btn")).toBe(true);

    // The receiver toggle sits beside the search (Phase 11C)
    expect(app.shows("id:companion-toggle")).toBe(true);

    // 「添加题目」 is one input: a link or a title (Phase 11C 第五轮批 2)
    await app.press("id:training-manual-log-btn");
    await app.waitUntil(() => app.texts().includes("添加题目"));
    await app.press("text:添加题目");
    await app.waitFor("id:practice-new-input");
    expect(app.shows("id:manual-log-modal")).toBe(false);
    await app.type("id:practice-new-input", "Div 2: A");
    await app.press("id:practice-new-save");
    await app.waitFor("id:practice-new-error");
    expect(app.texts()).toContain("harness-new:Div 2: A");
    await app.press("id:practice-new-cancel");
    await app.waitUntil(() => !app.shows("id:practice-new-input"));

    // 做题 → 提交 (Phase 10: submissions live under 做题) drops them
    await app.press("id:practice-subtab-submissions");
    expect(app.shows("id:training-sync-btn")).toBe(true);
    expect(app.shows("id:practice-search")).toBe(false);
    expect(app.shows("id:training-manual-log-btn")).toBe(false);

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

  test("SubmissionsTab uses single-row toolbar, platform-gated native difficulty filter, and opens editorial", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "submissions" },
    });

    expect(app.shows("id:training-submissions-scroll")).toBe(true);
    // 「提交」 is the stream only: no 「按题目」 view (Phase 11C 第五轮).
    expect(app.shows("id:submissions-mode-raw")).toBe(false);
    expect(app.shows("id:submissions-mode-by-problem")).toBe(false);
    // Phase 8E B-6: removed unsolved-only mode & sort dropdown
    expect(app.shows("id:submissions-mode-unsolved")).toBe(false);
    expect(app.shows("id:submissions-sort-menu")).toBe(false);
    expect(app.shows("id:submissions-platform-menu")).toBe(true);
    expect(app.shows("id:submissions-verdict-menu")).toBe(true);
    // Difficulty filter hidden until a single platform is selected
    expect(app.shows("id:submissions-diff-menu")).toBe(false);
    // 「加入做题」 replaces 「加入题库」 (Phase 10 §3)
    expect(app.shows("id:submission-ingest-tree-dp-note")).toBe(false);

    const initialTexts = app.texts();
    // P-1: tags read through skill-tree aliases only; unmatched ones show as the OJ wrote them.
    expect(initialTexts).toContain("greedy");
    expect(initialTexts).toContain("尝试中");

    // Select "未通过" from the result dropdown
    await app.press("id:submissions-verdict-menu");
    await app.press("未通过");
    await new Promise((r) => setTimeout(r, 20));
    const afterFailed = app.texts().find((s) => s.startsWith("{")) ?? "{}";
    const parsedFailed = JSON.parse(afterFailed) as { unsolvedOnly: boolean; verdict: string; byProblem?: boolean };
    expect(parsedFailed.unsolvedOnly).toBe(true);
    expect(parsedFailed.byProblem).toBeUndefined();
    expect(parsedFailed.verdict).toBe("");

    // Select a single platform -> native difficulty dropdown appears
    await app.press("id:submissions-platform-menu");
    await app.press("Codeforces");
    await new Promise((r) => setTimeout(r, 20));
    expect(app.shows("id:submissions-diff-menu")).toBe(true);

    // Open compact difficulty dropdown chip and select the unified band 1600–1999 (G-2)
    await app.press("id:submissions-diff-menu");
    await app.press("1600–1999");
    await new Promise((r) => setTimeout(r, 20));
    const afterDiff = app.texts().find((s) => s.startsWith("{")) ?? "{}";
    const parsedDiff = JSON.parse(afterDiff) as { minRating: number | null; maxRating: number | null };
    expect(parsedDiff.minRating).toBe(1600);
    expect(parsedDiff.maxRating).toBe(1999);

    // A library problem only gets the weak 「在出题中打开」
    expect(app.shows("id:submission-open-1900A")).toBe(true);
  });

  test("TrainingView shell renders 3 tabs, hides Sync when unconfigured, and submits ManualLogModal", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "shell" },
    });

    expect(app.shows("id:training-view")).toBe(true);
    expect(app.shows("id:training-topbar")).toBe(true);
    expect(app.shows("id:training-tab-overview")).toBe(true);
    expect(app.shows("id:training-tab-practice")).toBe(true);
    expect(app.shows("id:training-tab-submissions")).toBe(false);
    expect(app.shows("id:training-tab-progression")).toBe(true);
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

  test("做题 groups by source (VP rounds, sheets, 其他) by activity, lists open VP problems only, and sets status", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");

    expect(app.shows("id:practice-group-icpc-sy")).toBe(true);
    expect(app.texts()).toContain("沈阳站");
    expect(app.texts()).toContain("补题 2/4");
    expect(app.texts()).toContain("银奖");
    // A round lists only problems left to upsolve, most solved on site first
    expect(app.shows("id:practice-row-icpc-sy-C")).toBe(true);
    expect(app.shows("id:practice-row-icpc-sy-D")).toBe(true);
    expect(app.shows("id:practice-row-icpc-sy-A")).toBe(false);
    // A sheet is a group of its own, and peers sort by latest activity (the sheet problem is newest)
    expect(app.shows("id:practice-source-sheet:SFOI 洛谷综合题单")).toBe(true);
    // Loose problems with a platform group by platform; 「其他」 is only for titles typed by hand
    expect(app.shows("id:practice-source-platform:codeforces")).toBe(true);
    expect(app.shows("id:practice-source-other")).toBe(false);
    const texts = app.texts();
    expect(texts.indexOf("SFOI 洛谷综合题单")).toBeLessThan(texts.indexOf("沈阳站"));
    // 待做 (default) leaves a fully upsolved round out; 已完成 shows its rows (Phase 11C)
    expect(app.shows("id:practice-group-icpc-hz")).toBe(false);
    expect(app.shows("id:practice-item-codeforces:1899b")).toBe(false);
    await app.press("id:practice-filter-done");
    expect(app.shows("id:practice-row-icpc-hz-A")).toBe(true);
    expect(app.shows("id:practice-row-icpc-sy-C")).toBe(false);
    await app.press("id:practice-filter-todo");
    expect(app.shows("id:practice-row-icpc-hz-A")).toBe(false);
    // No algorithm tags anywhere
    expect(app.texts().some((s) => s.includes("greedy") || s.includes("dp"))).toBe(false);

    // The status pill: pick 已补
    await app.press("id:practice-row-icpc-sy-C-status");
    await app.press("已补");
    expect(app.texts().join(" ")).toContain("board:icpc-sy/C=upsolved");
    expect(app.texts()).toContain("补题 3/4");
    expect(app.shows("id:practice-row-icpc-sy-C")).toBe(false);

    // 「移出」 a loose problem
    await app.press("id:practice-item-codeforces:1900a-status");
    await app.press("移出");
    expect(app.texts().join(" ")).toContain("codeforces:1900a=clear");
    expect(app.shows("id:practice-item-codeforces:1900a")).toBe(false);

    // Search narrows to matching rounds / problems (under 全部, finished rounds included)
    await app.press("id:practice-filter-all");
    await app.type("id:practice-search", "杭州");
    expect(app.shows("id:practice-group-icpc-sy")).toBe(false);
    expect(app.shows("id:practice-row-icpc-hz-A")).toBe(true);
  });

  test("做题: multi-select moves problems into a new group, and the sidebar narrows to it", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");
    expect(app.shows("id:practice-group-sidebar")).toBe(true);
    expect(app.shows("id:practice-batch-bar")).toBe(false);
    // The checkbox slot starts a selection; then a plain press toggles instead of opening
    await app.press("id:practice-row-icpc-sy-C-check");
    await app.waitFor("id:practice-batch-bar");
    await app.press("id:practice-item-codeforces:1900a");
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
    // The sidebar's group shows only its problems
    await app.waitFor("id:group-item-数论专题");
    await app.press("id:group-item-数论专题");
    await app.waitUntil(() => !app.shows("id:practice-row-icpc-sy-D"));
    expect(app.shows("id:practice-row-icpc-sy-C")).toBe(true);
    expect(app.shows("id:practice-item-codeforces:1900a")).toBe(true);
    expect(app.shows("id:practice-item-luogu:p3374")).toBe(false);
    // Esc-free clear: the ✕ empties a selection
    await app.press("id:practice-row-icpc-sy-C-check");
    await app.waitFor("id:practice-batch-bar");
    await app.press("id:practice-batch-clear");
    await app.waitUntil(() => !app.shows("id:practice-batch-bar"));
  });

  test("做题: removing the rest of a round shrinks it to 已补完, and removed problems come back", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");
    await app.press("id:practice-group-more-icpc-sy");
    await app.press("移出剩余未补的题");
    const calls = app.texts().join(" ");
    expect(calls).toContain("board:icpc-sy/C=clear");
    expect(calls).toContain("board:icpc-sy/D=clear");
    // 2/2: the round is done and leaves 待做; 全部 still shows it
    expect(app.shows("id:practice-group-icpc-sy")).toBe(false);
    await app.press("id:practice-filter-all");
    expect(app.texts()).toContain("补题 2/2");
    await app.press("id:practice-group-more-icpc-sy");
    await app.press("显示已移出的题");
    expect(app.shows("id:practice-removed-icpc-sy-C")).toBe(true);
    await app.press("id:practice-restore-icpc-sy-C");
    expect(app.texts().join(" ")).toContain("board:icpc-sy/C=attempted");
    expect(app.texts()).toContain("补题 2/3");
  });

  test("做题 → 提交 is where submissions live; overview drill-downs land there", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");
    await app.press("id:practice-subtab-submissions");
    expect(app.shows("id:training-practice")).toBe(false);
  });

  test("做题 binds a VP contest to an OJ contest URL", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 960,
      height: 980,
      storage: { mode: "practice" },
    });
    await app.press("id:training-tab-practice");
    await app.press("id:practice-group-more-icpc-sy");
    await app.press("关联 OJ 比赛");
    expect(app.shows("id:practice-bind-modal")).toBe(true);
    await app.type("id:practice-bind-input", "https://codeforces.com/gym/105578");
    await app.press("id:practice-bind-save");
    expect(app.texts().join(" ")).toContain("bind:icpc-sy=https://codeforces.com/gym/105578");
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
        proven_level: "proficient",
        manual_status: "auto",
        self_assessed: false,
        inferred: false,
        recommended_next: false,
        proficiency: 100,
        proficiency_source: "sheet",
        solves: 14,
        max_rating: 2200,
        bound_sections: [],
        verified_snippets: [],
        recent_problems: [],
        next_level_gap: null,
      },
      {
        id: "segtree",
        domain: "ds",
        name: { zh: "线段树", en: "Segment Tree" },
        layer: 1,
        prereqs: ["bit"],
        tags: ["data structures"],
        level: "familiar",
        proven_level: "familiar",
        manual_status: "auto",
        self_assessed: false,
        inferred: false,
        recommended_next: false,
        proficiency: 60,
        proficiency_source: "tags",
        solves: 6,
        max_rating: 2000,
        bound_sections: [],
        verified_snippets: [],
        recent_problems: [],
        next_level_gap: null,
      },
      {
        id: "hjt",
        domain: "ds",
        name: { zh: "主席树", en: "Persistent" },
        layer: 2,
        prereqs: ["segtree"],
        tags: ["hjt"],
        level: "untouched",
        proven_level: "untouched",
        manual_status: "auto",
        self_assessed: false,
        inferred: false,
        recommended_next: true,
        proficiency: 0,
        proficiency_source: "none",
        solves: 0,
        max_rating: null,
        bound_sections: [],
        verified_snippets: [],
        recent_problems: [],
        next_level_gap: null,
      },
      {
        id: "st",
        domain: "ds",
        name: { zh: "ST 表", en: "Sparse Table" },
        layer: 0,
        prereqs: [],
        tags: ["st"],
        level: "untouched",
        proven_level: "untouched",
        manual_status: "auto",
        self_assessed: false,
        inferred: false,
        recommended_next: false,
        proficiency: 0,
        proficiency_source: "none",
        solves: 0,
        max_rating: null,
        bound_sections: [],
        verified_snippets: [],
        recent_problems: [],
        next_level_gap: null,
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
      recommended_next: i === 5,
    }));
    const denseLayout = layoutDomainDag(denseNodes);
    expect(denseLayout.nodes.length).toBe(18);
    expect(denseLayout.columnCount).toBe(4);
    // Cross-domain prereq ("external-prereq") must not produce a dangling edge in single-domain canvas
    expect(denseLayout.edges.every((e) => e.fromId !== "external-prereq")).toBe(true);
    const denseFit = computeFitTransform(denseLayout.width, denseLayout.height, 640, 480);
    expect(denseFit.scale).toBeGreaterThanOrEqual(0.35);
    expect(denseFit.scale).toBeLessThanOrEqual(1.6);

    const fit = computeFitTransform(layout.width, layout.height, 800, 500);
    expect(fit.scale).toBeGreaterThanOrEqual(0.35);
    expect(fit.scale).toBeLessThanOrEqual(1.6);
    const zoomed = zoomAtPoint(fit, fit.scale * 1.25, 400, 250);
    expect(zoomed.scale).toBeGreaterThan(fit.scale);

    // Drilldown filter from skill node
    const subFilter = drilldownFromSkillNode(nodes[1]);
    expect(subFilter.verdict).toBe("AC");
    expect(subFilter.tag).toBe("data structures");

    // Optimistic manual status update (self-assessed vs learning vs auto)
    const baseProg: TrainingProgression = {
      active_preset_id: "builtin:xcpc-default",
      active_preset_name: "Default",
      available_presets: [],
      tree_summary: {
        total_nodes: 4,
        lit_nodes: 2,
        proficient_nodes: 1,
        familiar_nodes: 1,
        novice_nodes: 0,
        learning_nodes: 0,
        inferred_nodes: 0,
        untouched_nodes: 2,
        verified_snippets_total: 0,
      },
      domains: [
        {
          id: "ds",
          name: "DS",
          order: 1,
          total_nodes: 4,
          lit_nodes: 2,
          proficient_nodes: 1,
          verified_snippets: 0,
          has_recommended_next: true,
          unique_solves: 20,
        },
      ],
      nodes,
      recommended_next_ids: ["hjt"],
      recommended_problems: [],
      sheets: [],
      achievement_summary: {
        total_count: 0,
        unlocked_count: 0,
        earned_tiers: 0,
        total_tiers: 0,
        unread_count: 0,
      },
      achievements: [],
      newly_unlocked: [],
    };
    const asProficient = applyOptimisticSkillStatus(baseProg, "hjt", "proficient");
    const hjtP = asProficient.nodes.find((n) => n.id === "hjt")!;
    expect(hjtP.level).toBe("proficient");
    expect(hjtP.self_assessed).toBe(true);
    expect(asProficient.tree_summary.lit_nodes).toBe(3);

    const asLearning = applyOptimisticSkillStatus(asProficient, "hjt", "learning");
    expect(asLearning.nodes.find((n) => n.id === "hjt")!.level).toBe("learning");
    expect(asLearning.tree_summary.learning_nodes).toBe(1);

    // Sheet filtering & ID slug validation (Phase 8C)
    expect(isValidSheetSlug("my-dp-sheet")).toBe(true);
    expect(isValidSheetSlug("Bad Sheet!")).toBe(false);
    const sampleSections: ProblemSheetSectionState[] = [
      {
        id: "ds-bit",
        name: { zh: "树状数组", en: "Fenwick" },
        skill_nodes: ["bit"],
        items: [
          { platform: "luogu", problem_key: "P3374", title: "树状数组 1", required: true, solved: false, solved_by_oj: false, has_editorial: false },
          { platform: "luogu", problem_key: "P3368", title: "P3368 树状数组 2", required: false, solved: true, solved_by_oj: true, has_editorial: false },
        ],
        total_items: 2,
        solved_items: 1,
        required_items: 1,
        solved_required_items: 0,
        optional_items: 1,
        solved_optional_items: 1,
        completed: false,
        proficiency: 25,
      },
    ];
    expect(filterSheetSections(sampleSections, "unsolved", "", (lt) => resolveLocalized(lt, "zh-CN"))[0].items.map((i) => i.problem_key)).toEqual(["P3374"]);
    expect(filterSheetSections(sampleSections, "required", "", (lt) => resolveLocalized(lt, "zh-CN"))[0].items.map((i) => i.problem_key)).toEqual(["P3374"]);
    expect(filterSheetSections(sampleSections, "all", "P3368", (lt) => resolveLocalized(lt, "zh-CN"))[0].items.map((i) => i.problem_key)).toEqual(["P3368"]);

    // Achievement filtering & toast formatting
    const achs: AchievementState[] = [
      {
        id: "ac-volume",
        title: { zh: "千题之路", en: "Road to 1000" },
        description: "",
        icon: "trophy",
        kind: "tiered",
        hidden_hint: "",
        unit: "",
        tiers: [50, 200, 500, 1000],
        display_tier: 2,
        current_tier: 2,
        max_tier: 4,
        unlocked: true,
        is_new: true,
        current_value: 220,
        tier_unlocks: [],
      },
      {
        id: "streak",
        title: { zh: "日拱一卒", en: "Daily Streak" },
        description: "",
        icon: "flame",
        kind: "tiered",
        hidden_hint: "",
        unit: "",
        tiers: [7, 14, 30, 100],
        display_tier: 0,
        current_tier: 0,
        max_tier: 4,
        unlocked: false,
        is_new: false,
        current_value: 3,
        tier_unlocks: [],
      },
      {
        id: "midnight-ac",
        title: { zh: "深夜微光", en: "Midnight Glow" },
        description: "",
        icon: "moon",
        kind: "hidden",
        hidden_hint: "quiet hours",
        unit: "",
        tiers: [1],
        display_tier: 4,
        current_tier: 0,
        max_tier: 1,
        unlocked: false,
        is_new: false,
        current_value: 0,
        tier_unlocks: [],
      },
    ];
    expect(filterAchievements(achs, "all").length).toBe(3);
    expect(filterAchievements(achs, "unlocked").map((a) => a.id)).toEqual(["ac-volume"]);
    expect(filterAchievements(achs, "in_progress").map((a) => a.id)).toEqual(["streak"]);
    expect(filterAchievements(achs, "easter_egg").map((a) => a.id)).toEqual(["midnight-ac"]);

    expect(
      formatNewlyUnlockedToastText(
        [{ id: "midnight-ac", title: { zh: "深夜微光", en: "Midnight Glow" }, tier: 1, display_tier: 4, kind: "hidden" }],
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
          { id: "a", title: "A", tier: 1, display_tier: 1, kind: "tiered" },
          { id: "b", title: "B", tier: 1, display_tier: 1, kind: "tiered" },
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
      proven_level: "untouched",
      manual_status: "auto",
      self_assessed: false,
      inferred: false,
      recommended_next: false,
      proficiency: 0,
      proficiency_source: "none",
      solves: 0,
      max_rating: null,
      bound_sections: [],
      verified_snippets: [],
      recent_problems: [],
      next_level_gap: null,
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
      ({ id, name: id, skill_nodes: nodes, completed, solved_items: solved, total_items: total }) as unknown as ProblemSheetSectionState;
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

    // Unread dot on the Growth tab; Overview strip shows one concrete next problem (8D §8)
    expect(app.shows("id:training-tab-progression-dot")).toBe(true);
    expect(app.shows("id:training-progression-strip")).toBe(true);
    expect(app.shows("id:progression-strip-next-problem")).toBe(true);
    expect(app.texts()).toContain("P3374 树状数组 1");

    // 点亮 jumps to the Skill Tree with the next node to light selected
    await app.press("id:progression-strip-skills");
    await new Promise((r) => setTimeout(r, 30));
    expect(app.shows("id:training-skill-tree-pane")).toBe(true);
    expect(app.shows("id:progression-preset-menu")).toBe(true);
    expect(app.shows("id:skill-inspector-node-detail")).toBe(true);
    // Only one dot at a time: inside Growth it moves from the tab to the Achievements segment
    expect(app.shows("id:training-tab-progression-dot")).toBe(false);
    expect(app.shows("id:progression-subtab-achievements-dot")).toBe(true);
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

    // "Open sheet section" -> Sheets sub-tab with attribution; one progress, no duplicate skill chip
    await app.press("id:skill-open-sheet-section-ds-bit");
    await new Promise((r) => setTimeout(r, 30));
    expect(app.shows("id:training-sheets-pane")).toBe(true);
    expect(app.shows("id:sheets-switcher")).toBe(true);
    expect(app.shows("id:sheet-attribution-footer")).toBe(true);
    expect(app.texts()).toContain("致谢：StudyingFather");
    expect(app.shows("id:sheet-section-node-ds-bit-bit")).toBe(false);

    // Same-named section title jumps straight back to the skill tree
    await app.press("id:sheet-section-title-ds-bit");
    await new Promise((r) => setTimeout(r, 30));
    expect(app.shows("id:training-skill-tree-pane")).toBe(true);

    // Achievements: hides preset menu, shows grid, hidden title ？？？, marks seen, dot cleared
    await app.press("id:progression-subtab-achievements");
    await new Promise((r) => setTimeout(r, 40));
    expect(app.shows("id:progression-preset-menu")).toBe(false);
    expect(app.shows("id:training-achievements-scroll")).toBe(true);
    expect(app.shows("id:achievement-card-ac-volume")).toBe(true);
    expect(app.shows("id:achievement-card-midnight-ac")).toBe(true);
    expect(app.texts()).toContain("？？？");
    expect(app.texts()).toContain("seen:1");
    expect(app.shows("id:progression-subtab-achievements-dot")).toBe(false);
  });

  test("Growth shows a recoverable error state instead of spinning when Core reports a broken config", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 1120,
      height: 820,
      storage: { mode: "progression-error" },
    });
    await new Promise((r) => setTimeout(r, 40));
    await app.press("id:training-tab-progression");
    await new Promise((r) => setTimeout(r, 30));
    expect(app.shows("id:progression-error-state")).toBe(true);
    expect(app.texts()).toContain("training/progression.toml 第 3 行");
    expect(app.shows("id:progression-error-retry")).toBe(true);
    expect(app.shows("id:progression-error-reveal")).toBe(true);
    expect(app.shows("id:training-skill-tree-pane")).toBe(false);
  });

  test("Phase 8E: native difficulty resolution never falls back to CF scale for other platforms", () => {
    const luoguMeta: OjPlatformMetadata = {
      plugin_id: "luogu",
      name: "洛谷",
      enabled: true,
      difficulty: {
        kind: "tiers",
        tiers: [
          { value: 1, label: "入门", label_en: "Beginner", color: "#fe4c61", priority: 800 },
          { value: 5, label: "提高+/省选-", label_en: "Medium+/Provincial-", color: "#3498db", priority: 2000 },
        ],
      },
      oj: {
        handle_placeholder: "输入 UID",
        handle_placeholder_en: "Enter UID",
      },
    };
    const nowcoderMeta: OjPlatformMetadata = {
      plugin_id: "nowcoder",
      name: "牛客",
      enabled: true,
      difficulty: {
        kind: "tiers",
        tiers: [{ value: 3, label: "3星", label_en: "3★", color: "#f59e0b", priority: 1700 }],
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
          ac_count: 2,
          submission_count: 4,
          max_rating: 5,
          max_priority: 2000,
          top_problem_platform: "luogu",
          top_problem_key: "P1001",
          top_problem_title: "Blue Problem",
          top_problem_raw_rating: 5,
          top_problem_label: "提高+/省选-",
          top_problem_color: "#3498db",
        },
      ],
      new Date(2026, 10, 24),
    );
    const cell = grid.days.find((d) => d.date === "2026-11-24")!;
    expect(cell.topProblemPlatform).toBe("luogu");
    expect(cell.topProblemKey).toBe("P1001");
    expect(cell.topProblemLabel).toBe("提高+/省选-");
  });

  test("Phase 8E UI: native tier rendering, no priority override modal, and Phase 8E-UI pure helpers", async () => {
    // Pure helpers: title dedup (B-6), 400-pt buckets (B-2), source difficulty (B-7), hidden tags (§5), domain batch & inferred source (A-7/A-8)
    expect(formatSubmissionTitle({ problem_key: "165D", display_key: "CF 165D", problem_title: "CF 165D - Beard Graph" })).toEqual({
      key: "CF 165D",
      title: "Beard Graph",
    });
    expect(formatSubmissionTitle({ problem_key: "CF 165D - Beard Graph", display_key: "CF 165D - Beard Graph", problem_title: "CF 165D - Beard Graph" })).toEqual({
      key: "CF 165D",
      title: "Beard Graph",
    });
    expect(formatSubmissionTitle({ problem_key: "1900A", display_key: "CF 1900A", problem_title: "A. Cover in Water" })).toEqual({
      key: "CF 1900A",
      title: "Cover in Water",
    });

    expect(isHiddenInternalTag("*special")).toBe(true);
    expect(isHiddenInternalTag("dp")).toBe(false);

    const luoguMap = indexOjPlatformsMetadata([
      {
        plugin_id: "luogu",
        name: "洛谷",
        enabled: true,
        difficulty: {
          kind: "tiers",
          tiers: [{ value: 1, label: "入门", label_en: "Beginner", color: "#fe4c61", priority: 800 }],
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
        proven_level: "untouched",
        manual_status: "auto",
        self_assessed: false,
        inferred: true,
        recommended_next: false,
        proficiency: 0,
        proficiency_source: "none",
        solves: 0,
        max_rating: null,
        bound_sections: [],
        verified_snippets: [],
        recent_problems: [],
        next_level_gap: null,
      },
      {
        id: "adv",
        domain: "ds",
        name: { zh: "线段树", en: "Segtree" },
        layer: 1,
        prereqs: ["base"],
        tags: [],
        level: "familiar",
        proven_level: "familiar",
        manual_status: "auto",
        self_assessed: false,
        inferred: false,
        recommended_next: false,
        proficiency: 65,
        proficiency_source: "tags",
        solves: 5,
        max_rating: 2000,
        bound_sections: [],
        verified_snippets: [],
        recent_problems: [],
        next_level_gap: null,
      },
    ];
    expect(findInferredSourceNode(sampleNodes, "base")?.id).toBe("adv");
    const domProg: TrainingProgression = {
      active_preset_id: "p",
      active_preset_name: "P",
      available_presets: [],
      tree_summary: {
        total_nodes: 2,
        lit_nodes: 2,
        proficient_nodes: 1,
        familiar_nodes: 1,
        novice_nodes: 0,
        learning_nodes: 0,
        inferred_nodes: 1,
        untouched_nodes: 0,
        verified_snippets_total: 0,
      },
      domains: [
        {
          id: "ds",
          name: "DS",
          order: 0,
          total_nodes: 2,
          lit_nodes: 2,
          proficient_nodes: 1,
          verified_snippets: 0,
          has_recommended_next: false,
          unique_solves: 5,
        },
      ],
      nodes: sampleNodes,
      recommended_next_ids: [],
      recommended_problems: [],
      sheets: [],
      achievement_summary: { total_count: 0, unlocked_count: 0, earned_tiers: 0, total_tiers: 0, unread_count: 0 },
      achievements: [],
      newly_unlocked: [],
    };
    const domProficient = applyOptimisticDomainSkillStatus(domProg, "ds", "proficient");
    expect(domProficient.tree_summary.proficient_nodes).toBe(2);
    expect(domProficient.nodes.find((n) => n.id === "adv")?.manual_status).toBe("proficient");

    const app = await open("./training/testHarness.tsx", {
      width: 1120,
      height: 1100,
      storage: { mode: "native-difficulty" },
    });
    await new Promise((r) => setTimeout(r, 40));

    // Native tier distribution rendered in DifficultyTrendCard and native tier badge in SubmissionsTab
    expect(app.shows("id:training-buckets-card")).toBe(true);
    expect(app.shows("id:training-tier-bar-5")).toBe(true);
    expect(app.texts()).toContain("提高+/省选-");

    // Phase 8E B-1: difficulty badge is read-only and no priority override modal exists
    expect(app.shows("id:submission-diff-luogu-P1001")).toBe(true);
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

  test("DifficultyTrendCard axis helpers fit Luogu tier labels without truncation and thin dense year ticks", () => {
    const luoguLabels = ["入门", "普及-", "普及/提高-", "普及+/提高", "提高+/省选-", "省选/NOI-", "NOI/NOI+/CTSC"];
    const padL = computeTierAxisPadL(luoguLabels);
    expect(padL).toBeGreaterThanOrEqual(96);
    expect(padL).toBeLessThanOrEqual(148);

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
        contest_id: "icpc-2025",
        contest_title: "ICPC 2025 Regional",
        team_name: "My Team",
        started_at: 1700000000,
        ended_at: null,
        elapsed_seconds: 120,
        apply_freeze: true,
        rule_set: "icpc" as const,
        solved_count: 1,
        penalty_minutes: 30,
      };
      attachVpSession(liveSession, 18000);
      expect(hasRunningVp()).toBe(true);
      expect(runningVpElapsed()).toBe(120);
      expect(runningVpRemaining()).toBe(17880);

      // Re-attaching with a stale lower elapsed_seconds must not rewind the clock.
      runningVpElapsed.set(200);
      attachVpSession({ ...liveSession, elapsed_seconds: 120 }, 18000);
      expect(runningVpElapsed()).toBe(200);

      setVpPaused(true);
      expect(runningVpPaused()).toBe(true);
      setVpPaused(false);
      expect(runningVpPaused()).toBe(false);

      markVpFinished({ ...liveSession, ended_at: 1700018000, elapsed_seconds: 18000 });
      expect(hasRunningVp()).toBe(false);
    } finally {
      clearRunningVp();
    }
  });

  test("Phase 10.5 Wave 2: resolveOverviewNextProblem prioritizes running VP > recent group > loose > skill tree", () => {
    const prog = {
      recommended_problems: [
        {
          domain_id: "dp",
          node_id: "knapsack",
          node_name: { zh: "背包", en: "Knapsack" },
          sheet_id: "s1",
          section_id: "sec1",
          platform: "codeforces",
          problem_key: "100A",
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
      vp_groups: [],
      contest_groups: [],
      loose: [
        {
          key: "codeforces:1999b",
          platform: "codeforces",
          problem_key: "1999B",
          title: "Loose Head",
          status: "todo",
          added_at: 100,
          updated_at: 100,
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
      contest_groups: [
        {
          key: "contest:codeforces:2000",
          platform: "codeforces",
          contest_id: "2000",
          title: "CF Round 966",
          done: 1,
          total: 2,
          updated_at: 500,
          problems: [
            {
              key: "codeforces:2000d",
              platform: "codeforces",
              problem_key: "2000D",
              title: "Right Left Wrong",
              status: "todo",
              added_at: 500,
              updated_at: 500,
            },
          ],
        },
      ],
    };
    const p2 = resolveOverviewNextProblem(withGroups, null, prog);
    expect(p2?.kind).toBe("practice");
    expect(p2?.primary).toContain("2000D");

    // 1. Running VP beats everything
    const p1 = resolveOverviewNextProblem(
      withGroups,
      {
        id: "vp-live",
        contest_id: "c1",
        contest_title: "ICPC Xian",
        team_name: "Team",
        started_at: 1700000000,
        ended_at: null,
        elapsed_seconds: 60,
        apply_freeze: true,
        rule_set: "icpc",
        solved_count: 0,
        penalty_minutes: 0,
      },
      prog,
    );
    expect(p1?.kind).toBe("vp");
    expect(p1?.primary).toBe("ICPC Xian");
  });

  test("Phase 10.5 Wave 2: collectInPracticeKeys gathers open loose, contest_groups, and bound vp_groups keys only", () => {
    const view: PracticeView = {
      vp_groups: [
        {
          contest_id: "c1",
          title: "Contest 1",
          session: {
            id: "s1",
            contest_id: "c1",
            contest_title: "Contest 1",
            team_name: "T",
            started_at: 1,
            ended_at: 2,
            elapsed_seconds: 1,
            apply_freeze: true,
            rule_set: "icpc",
            solved_count: 1,
            penalty_minutes: 10,
          },
          active: false,
          duration_seconds: 18000,
          done: 1,
          total: 2,
          problems: [
            {
              key: "board:c1/A",
              label: "A",
              index: 0,
              status: "ac",
              platform: "codeforces",
              problem_key: "1999A",
              manual_binding: false,
              vp_status: "ac",
            },
            {
              key: "board:c1/B",
              label: "B",
              index: 1,
              status: "todo",
              platform: "codeforces",
              problem_key: "1999B",
              manual_binding: false,
              vp_status: "todo",
            },
          ],
          removed: [],
          updated_at: 2,
        },
      ],
      contest_groups: [
        {
          key: "contest:atcoder:abc350",
          platform: "atcoder",
          contest_id: "abc350",
          title: "ABC 350",
          done: 0,
          total: 1,
          updated_at: 3,
          problems: [
            {
              key: "atcoder:abc350_d",
              platform: "atcoder",
              problem_key: "abc350_d",
              status: "attempted",
              added_at: 3,
              updated_at: 3,
            },
          ],
        },
      ],
      loose: [
        {
          key: "luogu:P1001",
          platform: "luogu",
          problem_key: "P1001",
          status: "todo",
          added_at: 4,
          updated_at: 4,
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
});

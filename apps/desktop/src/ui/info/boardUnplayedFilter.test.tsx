// Unit tests for BoardView "unplayed only" filter logic (Phase 13 P2 §5.1).

import { describe, expect, test } from "nsh/test";
import type { BoardContestSummaryJs } from "xcpc-workstation/native";
import { filterBoardEntriesByPlayed, filterBoardSectionsByPlayed } from "./BoardView";
import { filterBoardContests, type BoardListEntry, type BoardSection } from "./infoLogic";

function makeContest(
  id: string,
  title: string,
  opts: { startTime?: number; group?: string[]; shortTitle?: string } = {},
): BoardContestSummaryJs {
  const startTime = opts.startTime ?? 1730000000;
  return {
    id,
    sourceId: "src:boards",
    title,
    startTime,
    durationSeconds: 18000,
    frozenSeconds: 3600,
    problemCount: 13,
    isCached: false,
    meta: {
      id,
      sourceId: "src:boards",
      title,
      startTime,
      durationSeconds: 18000,
      frozenSeconds: 3600,
      problemCount: 13,
      problemLabels: ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M"],
      penaltyMinutes: 20,
      group: opts.group ?? ["ICPC", "2025"],
      shortTitle: opts.shortTitle,
    },
  };
}

describe("BoardView unplayed filter", () => {
  const cShanghai = makeContest("srk:icpc-2025-shanghai", "2025 ICPC Shanghai Regional", {
    group: ["ICPC", "2025"],
  });
  const cShanghaiWarmup = makeContest("srk:icpc-2025-shanghai-warmup", "2025 ICPC Shanghai Regional Warmup", {
    group: ["ICPC", "2025"],
  });
  const cNanjing = makeContest("srk:icpc-2025-nanjing", "2025 ICPC Nanjing Regional", {
    group: ["ICPC", "2025"],
  });
  const cHarbin = makeContest("srk:ccpc-2024-harbin", "2024 CCPC Harbin", {
    group: ["CCPC", "2024"],
  });
  const contests = [cShanghai, cShanghaiWarmup, cNanjing, cHarbin];
  const entries: BoardListEntry[] = [
    { contest: cShanghai, warmup: cShanghaiWarmup },
    { contest: cNanjing, warmup: null },
    { contest: cHarbin, warmup: null },
  ];
  const icpcSections: BoardSection[] = [
    {
      key: "ICPC::2025",
      boardType: "ICPC",
      label: "2025",
      entries: [
        { contest: cShanghai, warmup: cShanghaiWarmup },
        { contest: cNanjing, warmup: null },
      ],
    },
  ];

  test("returns all entries when filter is 'all' or when there are no VP sessions", () => {
    expect(filterBoardEntriesByPlayed(entries, [{ contestId: cNanjing.id }], "all").length).toBe(entries.length);
    expect(filterBoardEntriesByPlayed(entries, [], "unplayed").length).toBe(entries.length);
  });

  test("filters out contests that have any VP session (running or finished)", () => {
    const kept = filterBoardEntriesByPlayed(entries, [{ contestId: cNanjing.id }], "unplayed");
    expect(kept.map((e) => e.contest.id)).toEqual([cShanghai.id, cHarbin.id]);
  });

  test("treats a contest as played when its paired warmup has a VP session", () => {
    const shanghaiEntry = entries.find((e) => e.contest.id === cShanghai.id);
    expect(shanghaiEntry?.warmup?.id).toBe(cShanghaiWarmup.id);

    const kept = filterBoardEntriesByPlayed(entries, [{ contestId: cShanghaiWarmup.id }], "unplayed");
    expect(kept.map((e) => e.contest.id)).toEqual([cNanjing.id, cHarbin.id]);
  });

  test("drops empty sections and composes orthogonally with type tabs and search", () => {
    // Mark both ICPC 2025 contests played -> ICPC tab becomes empty under unplayed filter.
    const allIcpcPlayed = [
      { contestId: cShanghai.id },
      { contestId: cNanjing.id },
    ];
    expect(filterBoardSectionsByPlayed(icpcSections, allIcpcPlayed, "unplayed")).toEqual([]);

    // Search for "2025" across all types + unplayed filter with only Nanjing played -> only Shanghai remains.
    const hits = new Set(filterBoardContests(contests, { query: "2025" }).map((c) => c.id));
    const searchMatched = filterBoardEntriesByPlayed(
      entries.filter((e) => hits.has(e.contest.id) || (e.warmup && hits.has(e.warmup.id))),
      [{ contestId: cNanjing.id }],
      "unplayed",
    );
    expect(searchMatched.map((e) => e.contest.id)).toEqual([cShanghai.id]);
  });
});

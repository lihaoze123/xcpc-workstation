// Unit tests for BoardView "unplayed only" filter logic (Phase 13 P2 §5.1).

import { describe, expect, test } from "nsh/test";
import { filterBoardEntriesByPlayed, filterBoardSectionsByPlayed } from "./BoardView";
import { buildBoardTree, filterBoardContests, pairBoardWarmups } from "./infoLogic";
import type { BoardContestSummary } from "./types";

function makeContest(
  id: string,
  title: string,
  opts: { start_time?: number; group?: string[]; short_title?: string } = {},
): BoardContestSummary {
  const startTime = opts.start_time ?? 1730000000;
  return {
    id,
    source_id: "src:boards",
    title,
    start_time: startTime,
    duration_seconds: 18000,
    frozen_seconds: 3600,
    problem_count: 13,
    is_cached: false,
    meta: {
      id,
      source_id: "src:boards",
      title,
      start_time: startTime,
      duration_seconds: 18000,
      frozen_seconds: 3600,
      problem_count: 13,
      problem_labels: ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M"],
      penalty_minutes: 20,
      group: opts.group ?? ["ICPC", "2025"],
      short_title: opts.short_title,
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
  const entries = pairBoardWarmups(contests);

  test("returns all entries when filter is 'all' or when there are no VP sessions", () => {
    expect(filterBoardEntriesByPlayed(entries, [{ contest_id: cNanjing.id }], "all").length).toBe(entries.length);
    expect(filterBoardEntriesByPlayed(entries, [], "unplayed").length).toBe(entries.length);
  });

  test("filters out contests that have any VP session (running or finished)", () => {
    const kept = filterBoardEntriesByPlayed(entries, [{ contest_id: cNanjing.id }], "unplayed");
    expect(kept.map((e) => e.contest.id)).toEqual([cShanghai.id, cHarbin.id]);
  });

  test("treats a contest as played when its paired warmup has a VP session", () => {
    const shanghaiEntry = entries.find((e) => e.contest.id === cShanghai.id);
    expect(shanghaiEntry?.warmup?.id).toBe(cShanghaiWarmup.id);

    const kept = filterBoardEntriesByPlayed(entries, [{ contest_id: cShanghaiWarmup.id }], "unplayed");
    expect(kept.map((e) => e.contest.id)).toEqual([cNanjing.id, cHarbin.id]);
  });

  test("drops empty sections and composes orthogonally with type tabs and search", () => {
    const tree = buildBoardTree(entries, "Other", "Undated");
    const icpcTab = tree.find((tab) => tab.key === "ICPC");
    expect(icpcTab).toBeTruthy();

    // Mark both ICPC 2025 contests played -> ICPC tab becomes empty under unplayed filter.
    const allIcpcPlayed = [
      { contest_id: cShanghai.id },
      { contest_id: cNanjing.id },
    ];
    expect(filterBoardSectionsByPlayed(icpcTab!.sections, allIcpcPlayed, "unplayed")).toEqual([]);

    // Search for "2025" across all types + unplayed filter with only Nanjing played -> only Shanghai remains.
    const hits = new Set(filterBoardContests(contests, { query: "2025" }).map((c) => c.id));
    const searchMatched = filterBoardEntriesByPlayed(
      entries.filter((e) => hits.has(e.contest.id) || (e.warmup && hits.has(e.warmup.id))),
      [{ contest_id: cNanjing.id }],
      "unplayed",
    );
    expect(searchMatched.map((e) => e.contest.id)).toEqual([cShanghai.id]);
  });
});

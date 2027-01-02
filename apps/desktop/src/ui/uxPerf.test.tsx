// Deterministic UI/UX quantitative regression gates (Phase 1):
// - Signal isolation & commit latency (re-render count = 0 for unrelated subscribers)
// - Spring physics compliance (ζ in [0.85, 0.92], low-overshoot warm feel)
// - Offline trace zero-overhead when disabled & INP span capture when enabled
// - Single-slot toast & non-stacking feedback compliance

import { batch, computed, signal } from "nsh";
import { describe, expect, test } from "nsh/test";
import { Preview } from "xcpc-workstation/native";
import { afterNextPaint } from "./frame";
import { BoardView } from "./info/BoardView";
import { bumpInfoRevision } from "./info/infoStore";
import { InfoView } from "./info/InfoView";
import { NavView } from "./info/NavView";
import { ScheduleView } from "./info/ScheduleView";
import { adaptiveCompileDelayMs, neighborPagesToPrewarm } from "./logic";
import { createTracedPreview, preview } from "./store/bridge";
import { pluginsRevision } from "./store/plugins";
import { activeRevision, activeStampedEffect, revision } from "./store/workspace";
import { matrixCellKey, type MatrixCellData } from "./studio/buildLogic";
import { createMatrixCellStore, stepMatrixSelection } from "./studio/matrixStore";
import { SPRING, studioTransform } from "./tokens";
import {
  getJsTraceEvents,
  isJank60,
  isMissedFrame,
  startTraceRecording,
  stopTraceRecording,
  traceInteraction,
  traceSpan,
} from "./trace";
import { TrainingView } from "./TrainingView";

function dampingRatio(s: { stiffness?: number; damping?: number; mass?: number }): number {
  const k = s.stiffness ?? 100;
  const c = s.damping ?? 10;
  const m = s.mass ?? 1;
  return c / (2 * Math.sqrt(k * m));
}

describe("UI/UX quantitative gates (Phase 1)", () => {
  test("all motion spring presets stay within warm low-overshoot damping band (0.85 <= ζ <= 0.92)", () => {
    const presets = [
      ["SPRING.quick", SPRING.quick],
      ["SPRING.standard", SPRING.standard],
      ["SPRING.smooth", SPRING.smooth],
    ] as const;

    for (const [, preset] of presets) {
      const zeta = dampingRatio(preset);
      expect(zeta).toBeGreaterThanOrEqual(0.85);
      expect(zeta).toBeLessThanOrEqual(0.92);
    }

    // Studio enter/exit uses pure GPU pixel translation (no scale FBO resampling).
    expect(studioTransform(false)).toBe("translateX(14px)");
    expect(studioTransform(true)).toBe("translateX(0px)");
  });

  test("fine-grained signal updates keep unrelated subscribers at 0 recomputes and commit < 2ms", () => {
    const activeCaseStatus = signal("pending");
    const unrelatedTree = signal(["a", "b", "c"]);
    let unrelatedRecomputes = 0;
    let activeRecomputes = 0;

    const treeSummary = computed(() => {
      unrelatedRecomputes += 1;
      return unrelatedTree().length;
    });
    const caseBadge = computed(() => {
      activeRecomputes += 1;
      return activeCaseStatus();
    });

    // Prime both computeds once.
    expect(treeSummary()).toBe(3);
    expect(caseBadge()).toBe("pending");
    unrelatedRecomputes = 0;
    activeRecomputes = 0;

    const t0 = performance.now();
    for (let i = 0; i < 100; i += 1) {
      batch(() => {
        activeCaseStatus.set(i % 2 === 0 ? "running" : "ac");
      });
      // Read both to verify dirty tracking.
      expect(treeSummary()).toBe(3);
      expect(caseBadge()).toBe(i % 2 === 0 ? "running" : "ac");
    }
    const elapsedMs = performance.now() - t0;
    const perCommitMs = elapsedMs / 100;

    expect(unrelatedRecomputes).toBe(0);
    expect(activeRecomputes).toBe(100);
    expect(perCommitMs).toBeLessThan(2.0);
  });

  test("offline trace records 0 events when disabled and captures INP + spans when enabled", async () => {
    stopTraceRecording();
    const beforeLen = getJsTraceEvents().length;
    const val = traceSpan("ui", "disabled_span", () => 42);
    const val2 = traceInteraction("disabled_click", () => 7);
    expect(val).toBe(42);
    expect(val2).toBe(7);
    expect(getJsTraceEvents().length).toBe(beforeLen);

    startTraceRecording();
    expect(traceSpan("ui", "enabled_span", () => "ok")).toBe("ok");
    expect(traceInteraction("tab_switch", () => "done")).toBe("done");
    // INP closes on the second frame after the interaction (or the headless fallback).
    const hasInp = () => getJsTraceEvents().some((e) => e.name === "ux.inp.tab_switch");
    for (let waited = 0; !hasInp() && waited < 1200; waited += 20) {
      await new Promise<void>((resolve) => setTimeout(resolve, 20));
    }
    stopTraceRecording();

    const events = getJsTraceEvents();
    expect(events.some((e) => e.cat === "ui" && e.name === "enabled_span")).toBe(true);
    expect(events.some((e) => e.cat === "ux.inp" && e.name === "ux.inp.tab_switch")).toBe(true);
  });

  test("frame watch flags missed refreshes relative to the measured vsync, not a fixed 8.33ms", () => {
    // 120Hz jitter (8.3-8.6ms) is a normal frame, not jank.
    expect(isMissedFrame(8.46, 8.33)).toBe(false);
    expect(isMissedFrame(10.9, 8.33)).toBe(false);
    // One refresh missed at 120Hz.
    expect(isMissedFrame(16.8, 8.33)).toBe(true);
    // At 60Hz a 20ms frame is jitter, a 33ms frame missed one refresh.
    expect(isMissedFrame(20, 16.67)).toBe(false);
    expect(isMissedFrame(33.4, 16.67)).toBe(true);
    // 60Hz jank is display independent: > 1.5 x 16.67ms.
    expect(isJank60(16.8)).toBe(false);
    expect(isJank60(25.1)).toBe(true);
  });

  test("afterNextPaint defers work past the current commit and runs it exactly once", async () => {
    let runs = 0;
    afterNextPaint(() => {
      runs += 1;
    }, 30);
    expect(runs).toBe(0);
    await new Promise<void>((resolve) => setTimeout(resolve, 80));
    expect(runs).toBe(1);
  });

  test("adaptive typing cadence fires fast on pause and coalesces cleanly during bursts", () => {
    // Pause / single edit fires rapidly (35ms problem, 65ms contest).
    expect(adaptiveCompileDelayMs(false, 260, 8)).toBe(35);
    expect(adaptiveCompileDelayMs(true, 260, 15)).toBe(65);

    // Rapid burst coalesces proportionally to last compile cost within bounds.
    expect(adaptiveCompileDelayMs(false, 50, 10)).toBe(55);
    expect(adaptiveCompileDelayMs(false, 50, 60)).toBe(90);
    expect(adaptiveCompileDelayMs(false, 50, 200)).toBe(110);
    expect(adaptiveCompileDelayMs(true, 50, 10)).toBe(90);
    expect(adaptiveCompileDelayMs(true, 50, 90)).toBe(135);
    expect(adaptiveCompileDelayMs(true, 50, 200)).toBe(160);
  });

  test("neighbor pre-warm picks [max+1, min-1, max+2] outside viewport within page bounds", () => {
    expect(neighborPagesToPrewarm([0], 5)).toEqual([1, 2]);
    expect(neighborPagesToPrewarm([2, 3], 6)).toEqual([4, 1, 5]);
    expect(neighborPagesToPrewarm([4], 5)).toEqual([3]);
    expect(neighborPagesToPrewarm([0], 1)).toEqual([]);
  });

  test("viewport-first compile + speculative prewarmNeighbors warms adjacent page for 0-render scroll hit", async () => {
    const p = new Preview(null);
    const info = await p.openWorkspace("../../tests/fixtures/olymp-ref/contest-zh/workspace", true);
    expect(info.error).toBeUndefined();
    const req = {
      target: "contest",
      id: "contest-zh",
      book: "statements",
      path: "",
      text: "",
    };
    // Use normal fit-to-width scale (<= BASE_SCALE = 1.5) where pages render as single base layers.
    const scale = 1.25;
    // Viewport only sees page 0.
    const first = await p.compile(req, scale, [{ page: 0, x: 0, y: 0, width: 595, height: 842 }]);
    expect(first.pages.length).toBeGreaterThanOrEqual(3);
    expect(first.pages[0].layers.length).toBeGreaterThan(0);

    // Pre-warm pages 1 and 2 in background.
    const warmed = await p.prewarmNeighbors(scale, [1, 2]);
    expect(warmed).toBeGreaterThanOrEqual(1);

    // Scrolling to page 1 now hits the warm PIXELS cache with 0 newly rasterized pages!
    const scrolled = await p.compile(req, scale, [{ page: 1, x: 0, y: 0, width: 595, height: 842 }]);
    expect(scrolled.rendered).toBe(0);
    expect(scrolled.pages[1].layers.length).toBeGreaterThan(0);
  });

  test("MatrixCellStore isolates 300-cell matrix updates: 0 recomputes on untouched cells, < 2ms per tick", () => {
    const store = createMatrixCellStore(50);
    const baseMap = new Map<string, MatrixCellData>();
    const sols = ["std", "bruteforce", "wa", "tle", "sub1", "sub2"];
    for (let r = 1; r <= 50; r += 1) {
      for (const s of sols) {
        baseMap.set(matrixCellKey(r, s), {
          test_index: r,
          test_name: String(r).padStart(2, "0"),
          solution: s,
          verdict: "AC",
          cpu_time_ms: 10,
          wall_time_ms: 12,
          peak_memory_kib: 1024,
          cache_hit: false,
        });
      }
    }
    store.reconcile(baseMap, false);

    let untouchedRecomputes = 0;
    let targetRecomputes = 0;
    const untouchedView = computed(() => {
      untouchedRecomputes += 1;
      return store.cell(1, "std")()?.verdict;
    });
    const targetView = computed(() => {
      targetRecomputes += 1;
      return store.cell(25, "wa")()?.verdict;
    });
    expect(untouchedView()).toBe("AC");
    expect(targetView()).toBe("AC");
    untouchedRecomputes = 0;
    targetRecomputes = 0;

    // Stream 50 ticks changing ONLY (25, "wa") while 299 other cells stay identical.
    const t0 = performance.now();
    for (let i = 0; i < 50; i += 1) {
      const next = new Map(baseMap);
      next.set(matrixCellKey(25, "wa"), {
        test_index: 25,
        test_name: "25",
        solution: "wa",
        verdict: i % 2 === 0 ? "WA" : "TLE",
        cpu_time_ms: 20 + i,
        wall_time_ms: 22 + i,
        peak_memory_kib: 1024,
        cache_hit: false,
      });
      const changed = store.reconcile(next, true);
      expect(changed).toBe(1);
      expect(untouchedView()).toBe("AC");
      expect(targetView()).toBe(i % 2 === 0 ? "WA" : "TLE");
    }
    const perTickMs = (performance.now() - t0) / 50;
    expect(untouchedRecomputes).toBe(0);
    expect(targetRecomputes).toBe(50);
    expect(perTickMs).toBeLessThan(2.0);
    expect(store.size()).toBe(300);
    store.dispose();
    expect(store.size()).toBe(0);
  });

  test("stepMatrixSelection navigates rows and solution columns cleanly with bounds clamping and empty-cell skip", () => {
    const rows = [1, 2, 5];
    const sols = ["std", "wa"];
    expect(stepMatrixSelection(undefined, rows, sols, "down")).toEqual({ testIndex: 1, solution: "std" });
    expect(stepMatrixSelection({ testIndex: 1, solution: "std" }, rows, sols, "down")).toEqual({
      testIndex: 2,
      solution: "std",
    });
    expect(stepMatrixSelection({ testIndex: 5, solution: "std" }, rows, sols, "down")).toEqual({
      testIndex: 5,
      solution: "std",
    });
    expect(stepMatrixSelection({ testIndex: 2, solution: "std" }, rows, sols, "right")).toEqual({
      testIndex: 2,
      solution: "wa",
    });
    expect(stepMatrixSelection({ testIndex: 2, solution: "wa" }, rows, sols, "up")).toEqual({
      testIndex: 1,
      solution: "wa",
    });
    // Skips empty cell (2, "std") to land on (5, "std").
    expect(
      stepMatrixSelection(
        { testIndex: 1, solution: "std" },
        rows,
        sols,
        "down",
        (ti, sol) => !(ti === 2 && sol === "std"),
      ),
    ).toEqual({ testIndex: 5, solution: "std" });
  });

  test("activeRevision latches while inactive (0 recomputes) and advances immediately on activation", () => {
    const active = signal(false);
    const rev = activeRevision(() => active());
    let runs = 0;
    const derived = computed(() => {
      runs += 1;
      return rev();
    });

    const initial = derived();
    expect(runs).toBe(1);

    // Bump global revision 5 times while view is hidden.
    for (let i = 0; i < 5; i += 1) {
      revision.set(revision() + 1);
      expect(derived()).toBe(initial);
    }
    expect(runs).toBe(1);

    // Activating catches up immediately in one recompute.
    active.set(true);
    expect(derived()).toBe(revision());
    expect(runs).toBe(2);

    // Deactivating does not trigger a recompute.
    active.set(false);
    expect(derived()).toBe(revision());
    expect(runs).toBe(2);
  });

  test("activeStampedEffect skips unchanged active toggles, reloads once on revision bump, and supports reset()", () => {
    const active = signal(false);
    const rev = signal(0);
    const untrackedDep = signal("a");
    let runs = 0;
    const seenStamps: number[] = [];

    const handle = activeStampedEffect(
      () => active(),
      () => rev(),
      (stamp) => {
        runs += 1;
        seenStamps.push(stamp);
        // Reads inside run() must stay untracked.
        void untrackedDep();
      },
    );

    // Inactive: zero runs even when stamp bumps.
    expect(runs).toBe(0);
    rev.set(1);
    rev.set(2);
    expect(runs).toBe(0);

    // First activation: runs once with latest stamp.
    active.set(true);
    expect(runs).toBe(1);
    expect(seenStamps).toEqual([2]);

    // Mutating a signal only read inside run() must not re-trigger.
    untrackedDep.set("b");
    expect(runs).toBe(1);

    // Unchanged active toggle (true -> false -> true): zero redundant runs.
    active.set(false);
    active.set(true);
    expect(runs).toBe(1);

    // Multiple bumps while inactive coalesce to exactly one run on next activation.
    active.set(false);
    rev.set(3);
    rev.set(4);
    expect(runs).toBe(1);
    active.set(true);
    expect(runs).toBe(2);
    expect(seenStamps).toEqual([2, 4]);

    // Bumping while active runs immediately.
    rev.set(5);
    expect(runs).toBe(3);
    expect(seenStamps).toEqual([2, 4, 5]);

    // Manual reset while active re-runs immediately.
    handle.reset();
    expect(runs).toBe(4);
    expect(seenStamps).toEqual([2, 4, 5, 5]);

    // Manual reset while inactive defers until next activation.
    active.set(false);
    handle.reset();
    expect(runs).toBe(4);
    active.set(true);
    expect(runs).toBe(5);
  });

  test("activeStampedEffect leaves stamp uncommitted on failed or superseded loads without clobbering newer runs", async () => {
    const active = signal(true);
    const rev = signal(1);
    let syncFail = true;
    let syncRuns = 0;

    activeStampedEffect(
      () => active(),
      () => rev(),
      () => {
        syncRuns += 1;
        return !syncFail;
      },
    );

    expect(syncRuns).toBe(1);
    // Sync failure did not commit the stamp, so next activation retries.
    active.set(false);
    syncFail = false;
    active.set(true);
    expect(syncRuns).toBe(2);
    // Now committed; subsequent unchanged toggle skips.
    active.set(false);
    active.set(true);
    expect(syncRuns).toBe(2);

    // Async rejection clears stamp when still latest, but superseded failure must not clobber newer stamp.
    const asyncActive = signal(true);
    const asyncRev = signal(1);
    const resolvers: Array<{ resolve: (v: boolean) => void; reject: (e: unknown) => void }> = [];
    let asyncRuns = 0;

    activeStampedEffect(
      () => asyncActive(),
      () => asyncRev(),
      () => {
        asyncRuns += 1;
        return new Promise<boolean>((resolve, reject) => {
          resolvers.push({ resolve, reject });
        });
      },
    );

    expect(asyncRuns).toBe(1);
    // Supersede run #1 with run #2.
    asyncRev.set(2);
    expect(asyncRuns).toBe(2);
    // Run #2 succeeds; then superseded run #1 fails later.
    resolvers[1]!.resolve(true);
    resolvers[0]!.reject(new Error("superseded"));
    await new Promise<void>((r) => setTimeout(r, 10));

    // Stamp for rev=2 must remain committed.
    asyncActive.set(false);
    asyncActive.set(true);
    expect(asyncRuns).toBe(2);

    // Now bump to rev=3 and fail it; next activation must retry.
    asyncRev.set(3);
    expect(asyncRuns).toBe(3);
    resolvers[2]!.resolve(false);
    await new Promise<void>((r) => setTimeout(r, 10));

    asyncActive.set(false);
    asyncActive.set(true);
    expect(asyncRuns).toBe(4);
    resolvers[3]!.resolve(true);
  });

  test("kept-mounted Info, Board, Nav, Schedule, and Training views skip redundant reloads on unchanged active toggles", () => {
    const countIpc = (name: string, startIdx: number) =>
      getJsTraceEvents()
        .slice(startIdx)
        .filter((e) => e.cat === "ipc" && e.name === name).length;

    startTraceRecording();
    try {
      // BoardView: infoListBoards + infoListVpSessions
      const boardActive = signal(true);
      const boardStart = getJsTraceEvents().length;
      BoardView({
        get active() {
          return boardActive();
        },
        onOpenSourceManager: () => {},
        onBrowsePacks: () => {},
      });
      expect(countIpc("infoListBoards", boardStart)).toBe(1);
      expect(countIpc("infoListVpSessions", boardStart)).toBe(1);

      boardActive.set(false);
      boardActive.set(true);
      expect(countIpc("infoListBoards", boardStart)).toBe(1);
      expect(countIpc("infoListVpSessions", boardStart)).toBe(1);

      boardActive.set(false);
      bumpInfoRevision();
      expect(countIpc("infoListBoards", boardStart)).toBe(1);
      boardActive.set(true);
      expect(countIpc("infoListBoards", boardStart)).toBe(2);
      expect(countIpc("infoListVpSessions", boardStart)).toBe(2);

      // InfoView: infoListSources
      const infoActive = signal(true);
      const infoStart = getJsTraceEvents().length;
      InfoView({
        get active() {
          return infoActive();
        },
      });
      expect(countIpc("infoListSources", infoStart)).toBe(1);
      infoActive.set(false);
      infoActive.set(true);
      expect(countIpc("infoListSources", infoStart)).toBe(1);
      infoActive.set(false);
      bumpInfoRevision();
      infoActive.set(true);
      expect(countIpc("infoListSources", infoStart)).toBe(2);

      // NavView: infoListNav
      const navActive = signal(true);
      const navStart = getJsTraceEvents().length;
      NavView({
        get active() {
          return navActive();
        },
        sources: [],
        addLinkOpen: false,
        onCloseAddLink: () => {},
        onOpenAddLink: () => {},
        onBrowsePacks: () => {},
      });
      expect(countIpc("infoListNav", navStart)).toBe(1);
      navActive.set(false);
      navActive.set(true);
      expect(countIpc("infoListNav", navStart)).toBe(1);
      navActive.set(false);
      bumpInfoRevision();
      navActive.set(true);
      expect(countIpc("infoListNav", navStart)).toBe(2);
    } finally {
      stopTraceRecording();
    }

    // ScheduleView: fetchContests
    const schedActive = signal(true);
    let schedFetches = 0;
    ScheduleView({
      get active() {
        return schedActive();
      },
      fetchContests: () => {
        schedFetches += 1;
        return [];
      },
      onSilentSync: () => {},
    });
    expect(schedFetches).toBe(1);
    schedActive.set(false);
    schedActive.set(true);
    expect(schedFetches).toBe(1);
    schedActive.set(false);
    pluginsRevision.set(pluginsRevision() + 1);
    expect(schedFetches).toBe(1);
    schedActive.set(true);
    expect(schedFetches).toBe(2);

    // TrainingView nextContest: skips unchanged toggle, reloads on revision bump, and refreshes when cached contest expired.
    const trainActive = signal(true);
    let contestFetches = 0;
    const origDateNow = Date.now;
    let fakeNowMs = 1_700_000_000_000;
    Date.now = () => fakeNowMs;
    try {
      const startSec = Math.floor(fakeNowMs / 1000) + 600;
      TrainingView({
        get active() {
          return trainActive();
        },
        fetchContests: () => {
          contestFetches += 1;
          return [
            {
              platform: "codeforces",
              contestId: "cf-1",
              name: "CF Round",
              startTime: startSec,
              endTime: startSec + 7200,
              durationSec: 7200,
              status: "upcoming",
              url: "https://codeforces.com/contests",
              updatedAt: "2027-01-01T00:00:00Z",
            },
          ];
        },
      });
      expect(contestFetches).toBe(1);

      // Unchanged active toggle while cached contest is still upcoming -> 0 redundant fetches.
      trainActive.set(false);
      trainActive.set(true);
      expect(contestFetches).toBe(1);

      // Revision bump while inactive -> 1 fetch on next activation.
      trainActive.set(false);
      revision.set(revision() + 1);
      expect(contestFetches).toBe(1);
      trainActive.set(true);
      expect(contestFetches).toBe(2);

      // Advance clock past cached contest startTime -> refreshes on next activation even without revision bump.
      trainActive.set(false);
      fakeNowMs = (startSec + 10) * 1000;
      trainActive.set(true);
      expect(contestFetches).toBe(3);

      // Now nextContest is undefined (no upcoming contests); unchanged toggle skips again.
      trainActive.set(false);
      trainActive.set(true);
      expect(contestFetches).toBe(3);
    } finally {
      Date.now = origDateNow;
    }
  });

  test("auto-traced preview Proxy records 0 events when disabled and captures sync + async ipc spans when enabled", async () => {
    const fake = createTracedPreview({
      syncOp(x: number) {
        return x * 2;
      },
      async asyncOp(x: number) {
        await new Promise<void>((r) => setTimeout(r, 5));
        return x + 1;
      },
    });

    stopTraceRecording();
    const before = getJsTraceEvents().length;
    expect(fake.syncOp(21)).toBe(42);
    expect(await fake.asyncOp(41)).toBe(42);
    preview.workspace();
    expect(getJsTraceEvents().length).toBe(before);

    startTraceRecording();
    expect(fake.syncOp(10)).toBe(20);
    expect(await fake.asyncOp(10)).toBe(11);
    preview.workspace();
    stopTraceRecording();

    const events = getJsTraceEvents();
    expect(events.some((e) => e.cat === "ipc" && e.name === "syncOp")).toBe(true);
    expect(events.some((e) => e.cat === "ipc" && e.name === "asyncOp")).toBe(true);
    expect(events.some((e) => e.cat === "ipc" && e.name === "workspace")).toBe(true);
  });
});

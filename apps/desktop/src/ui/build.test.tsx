import { describe, expect, test } from "nsh/test";
import {
  buildMatrixLookup,
  buildPackageModeBadges,
  canInlineEditTest,
  cellTimeMs,
  cellVisualStyle,
  compileFailureJumpTarget,
  computeOnboardingChecklist,
  countTestsInRule,
  customOverrideInputValue,
  dedupDetectedCompilers,
  formatAcVsTleMargin,
  formatBytesCompact,
  formatCellConclusion,
  formatMemoryKib,
  formatScoreExpect,
  formatScoreRatioPercent,
  formatScoreValue,
  formatSolutionConclusion,
  formatSolutionScoreSummary,
  formatStdTimeRatio,
  groupMatrixRowsBySubtask,
  groupTestRows,
  hasGraderEnabled,
  hasInvalidCxxOverride,
  humanizeCheckText,
  isCellVerdictAnomaly,
  isMissingCompilerError,
  isPackageIncomplete,
  isRowAnomalous,
  listGraderFileTabs,
  matchSelfTestResult,
  matrixCellKey,
  mergeLiveMatrixCells,
  middleTruncatePath,
  nextActionForCheck,
  normalizeCxxOverrideInput,
  parseScoreExpectInput,
  partitionGates,
  problemSlugFromDiagnosticFile,
  resolveActiveGraderFile,
  resolveEffectiveSafetyMargin,
  resolveSingleStatusBadge,
  resolveSolutionHeaderSpecs,
  selectMatrixCell,
  shouldShowBuildTab,
  solutionRole,
  toggleSubsetSelection,
  verdictBadgeStyle,
  type MatrixCellData,
} from "./studio/buildLogic";
import { shouldReserveInspectorInset } from "./studio/StudioView";

describe("Build tab visibility & package completeness", () => {
  test("shows Build tab only for single problems with a package", () => {
    expect(shouldShowBuildTab("problem", true)).toBe(true);
    expect(shouldShowBuildTab("problem", false)).toBe(false);
    expect(shouldShowBuildTab("contest", true)).toBe(false);
    expect(shouldShowBuildTab("contest", false)).toBe(false);
    expect(shouldShowBuildTab(undefined, true)).toBe(false);
  });

  test("detects incomplete package scaffolds", () => {
    expect(isPackageIncomplete(undefined)).toBe(true);
    expect(isPackageIncomplete({})).toBe(true);
    expect(
      isPackageIncomplete({
        validator: "validator.cpp",
        solutions: ["std.cpp"],
        validator_self_tests_valid: ["01.in"],
        validator_self_tests_invalid: [],
      }),
    ).toBe(true);
    expect(
      isPackageIncomplete({
        validator: "validator.cpp",
        solutions: ["std.cpp"],
        validator_self_tests_valid: ["01.in"],
        validator_self_tests_invalid: ["01.in"],
      }),
    ).toBe(false);
  });
});

describe("Safety margin formatting", () => {
  test("formats bytes, memory, std time ratio, and AC vs TLE margin", () => {
    expect(formatBytesCompact(0)).toBe("0 B");
    expect(formatBytesCompact(512)).toBe("512 B");
    expect(formatBytesCompact(2048)).toBe("2.0 KB");
    expect(formatBytesCompact(1_572_864)).toBe("1.50 MB");
    expect(formatMemoryKib(512)).toBe("512 KB");
    expect(formatMemoryKib(16_384)).toBe("16.0 MB");

    const margin = {
      max_input_bytes: 1_572_864,
      time_limit_ms: 2000,
      memory_limit_kib: 262_144,
      std_max_time_ms: 380,
      std_time_ratio: 0.19,
      std_max_memory_kib: 16_384,
      slowest_ac_solution: "std",
      slowest_ac_time_ms: 380,
      fastest_tle_solution: "brute",
      fastest_tle_time_ms: 2150,
    };
    expect(formatStdTimeRatio(margin)).toBe("0.38 s / 2.0 s (19%)");
    expect(formatStdTimeRatio({ ...margin, std_max_time_ms: 1, time_limit_ms: 1000, std_time_ratio: 0.001 })).toBe(
      "1 ms / 1.0 s (<1%)",
    );
    expect(formatAcVsTleMargin(margin)).toBe("0.38s vs 2.15s (5.7×)");
    expect(formatAcVsTleMargin({ ...margin, fastest_tle_time_ms: null })).toBeUndefined();
  });
});

describe("Matrix selection & subset filters", () => {
  const cells: MatrixCellData[] = [
    {
      test_index: 1,
      test_name: "sample-01",
      solution: "std",
      verdict: "AC",
      cpu_time_ms: 4,
      wall_time_ms: 8,
      peak_memory_kib: 3200,
      cache_hit: false,
      checker_message: "ok 1 token",
    },
    {
      test_index: 2,
      test_name: "max-01",
      solution: "greedy_wa",
      verdict: "WA",
      cpu_time_ms: 12,
      wall_time_ms: 15,
      peak_memory_kib: 4096,
      cache_hit: true,
      checker_message: "wrong answer expected 42, found 41",
      repro_cmd: "xcpc package build a --tests 2 --solutions greedy_wa",
    },
  ];

  test("indexes and selects matrix cells accurately", () => {
    const map = buildMatrixLookup(cells);
    expect(map.get(matrixCellKey(1, "std"))?.verdict).toBe("AC");
    expect(map.get(matrixCellKey(2, "greedy_wa"))?.verdict).toBe("WA");
    expect(map.get(matrixCellKey(2, "std"))).toBeUndefined();

    const picked = selectMatrixCell(cells, { testIndex: 2, solution: "greedy_wa" });
    expect(picked?.checker_message).toContain("expected 42");
    expect(selectMatrixCell(cells, undefined)).toBeUndefined();
  });

  test("toggles subset selection preserving order", () => {
    let sel: string[] = [];
    sel = toggleSubsetSelection(sel, "std");
    sel = toggleSubsetSelection(sel, "brute");
    expect(sel).toEqual(["std", "brute"]);
    sel = toggleSubsetSelection(sel, "std");
    expect(sel).toEqual(["brute"]);
  });

  test("verdict badge styles produce distinct light/dark colors", () => {
    const acLight = verdictBadgeStyle("AC", false);
    const acDark = verdictBadgeStyle("AC", true);
    const waLight = verdictBadgeStyle("WA", false);
    expect(acLight.fg).not.toBe(acDark.fg);
    expect(acLight.fg).not.toBe(waLight.fg);
  });
});

describe("Toolchain override state helpers", () => {
  test("normalizes whitespace and detects invalid overrides", () => {
    expect(normalizeCxxOverrideInput("   ")).toBeNull();
    expect(normalizeCxxOverrideInput("  /usr/bin/g++  ")).toBe("/usr/bin/g++");
    expect(hasInvalidCxxOverride({ overridePath: "/no/such/g++", active: null })).toBe(true);
    expect(
      hasInvalidCxxOverride({
        overridePath: "/usr/bin/g++",
        active: { name: "g++", path: "/usr/bin/g++", version: "g++ 16", kind: "gpp" },
      }),
    ).toBe(false);
    expect(hasInvalidCxxOverride({ overridePath: null, active: null })).toBe(false);
  });

  test("deduplicates compilers by name+version while preserving active override", () => {
    const wrapped = { name: "g++", path: "/nix/store/wrap/bin/g++", version: "g++ (GCC) 16.2.0", kind: "gpp" };
    const unwrapped = { name: "g++", path: "/nix/store/raw/bin/g++", version: "g++ (GCC) 16.2.0", kind: "gpp" };
    const clang = { name: "clang++", path: "/nix/store/clang/bin/clang++", version: "clang 20.1.0", kind: "clangpp" };

    expect(dedupDetectedCompilers([wrapped, unwrapped, clang], wrapped)).toEqual([wrapped, clang]);
    // Manual override pointing at the second duplicate path stays visible as active.
    expect(dedupDetectedCompilers([wrapped, unwrapped, clang], unwrapped)).toEqual([unwrapped, clang]);
  });
});

describe("Pre-build solution headers & restrained gate partitioning", () => {
  test("reads configured expect verdicts from inspection before first build", () => {
    const headers = resolveSolutionHeaderSpecs(
      {
        problem_id: "sum",
        has_package: true,
        package_hash: "abc",
        freshness: { status: "unverified" },
        checker: "wcmp",
        files: { solutions: ["std.cpp", "wrong_wa.cpp"] },
        solutions: [
          { name: "std", is_main: true, expected: ["AC"] },
          { name: "wrong_wa", is_main: false, expect: "WA" },
        ],
        expanded_tests: [],
      },
      undefined,
    );
    expect(headers).toEqual([
      { name: "std", source_rel: "solutions/std.cpp", is_main: true, expected: ["AC"], tags: null },
      { name: "wrong_wa", source_rel: "solutions/wrong_wa.cpp", is_main: false, expected: ["WA"], tags: null },
    ]);
    expect(solutionRole(headers[0])).toBe("main");
    expect(solutionRole(headers[1])).toBe("wrong");
    expect(solutionRole({ is_main: false, expected: ["AC"] })).toBe("alt");
  });

  test("partitions fail/warn/passed checks and maps actionable next steps", () => {
    const { failed, warn, attention, passed } = partitionGates([
      { id: "val", title: "Validator", status: "pass", message: "ok" },
      { id: "std", title: "Std Time", status: "warn", message: "60%" },
      { id: "wa", title: "Wrong Sol", status: "fail", message: "got AC" },
      { id: "chk", title: "Checker", status: "skip", message: "builtin" },
    ]);
    expect(failed.map((g) => g.id)).toEqual(["wa"]);
    expect(warn.map((g) => g.id)).toEqual(["std"]);
    // Attention is strictly ordered Failed -> Warn.
    expect(attention.map((g) => g.id)).toEqual(["wa", "std"]);
    expect(passed.map((g) => g.id)).toEqual(["val", "chk"]);

    expect(humanizeCheckText("validator 存在与自测", true)).toBe("校验器存在与自测");
    expect(humanizeCheckText("内置 checker", true)).toBe("内置评测器");
    expect(humanizeCheckText("使用内置标准校验器 wcmp", true)).toBe("使用内置标准评测器 wcmp");
    expect(humanizeCheckText("存在判定与 expect 不符的解法", true)).toBe("存在判定与预期不符的解法");
    expect(humanizeCheckText("valid 1 组、invalid 1 组全部通过", true)).toBe("有效 1 组、无效 1 组全部通过");
    expect(humanizeCheckText("validator.cpp missing", true)).toBe("validator.cpp missing");

    expect(
      nextActionForCheck(
        { id: "validator_all_tests", title: "Validator", status: "fail", message: "failed on test 2" },
        {
          problem_id: "p",
          package_hash: "h",
          mode: "verify",
          verified: false,
          ok: false,
          subset: false,
          built_at_epoch_secs: 0,
          checker: "wcmp",
          tests: [
            { index: 1, name: "01", is_sample: true, size_bytes: 10, validator_ok: true },
            { index: 2, name: "02", is_sample: false, size_bytes: 20, validator_ok: false },
          ],
          safety_margin: {
            max_input_bytes: 20,
            time_limit_ms: 1000,
            memory_limit_kib: 262_144,
            std_max_time_ms: 1,
            std_time_ratio: 0.001,
            std_max_memory_kib: 1024,
          },
        },
        { validator: "validator.cpp" },
      ),
    ).toEqual({ kind: "view_test", testIndex: 2 });

    expect(
      nextActionForCheck(
        { id: "alt_solution", title: "Alt", status: "warn", message: "missing" },
        undefined,
        { solutions: ["std.cpp"] },
      ),
    ).toEqual({ kind: "open_file", relPath: "solutions" });

    expect(
      nextActionForCheck(
        { id: "solutions_expect", title: "Solutions", status: "fail", message: "mismatch" },
        {
          problem_id: "p",
          package_hash: "h",
          mode: "verify",
          verified: false,
          ok: false,
          subset: false,
          built_at_epoch_secs: 0,
          checker: "wcmp",
          solutions: [
            {
              name: "std",
              is_main: true,
              expected: ["AC"],
              actual_verdict: "WA",
              matched: false,
              max_time_ms: 1,
              max_memory_kib: 1024,
              passed_tests: 0,
              total_tests: 1,
            },
          ],
          matrix: [
            {
              test_index: 1,
              test_name: "sample-01",
              solution: "std",
              verdict: "WA",
              cpu_time_ms: 1,
              wall_time_ms: 2,
              peak_memory_kib: 1024,
              cache_hit: false,
            },
          ],
          safety_margin: {
            max_input_bytes: 20,
            time_limit_ms: 1000,
            memory_limit_kib: 262_144,
            std_max_time_ms: 1,
            std_time_ratio: 0.001,
            std_max_memory_kib: 1024,
          },
        },
        { solutions: ["std.cpp"] },
      ),
    ).toEqual({ kind: "select_cell", testIndex: 1, solution: "std" });
  });

  test("detects expectation anomalies, missing compiler errors, diagnostic slugs, and custom override input", () => {
    expect(isCellVerdictAnomaly("AC", ["AC"], true)).toBe(false);
    expect(isCellVerdictAnomaly("WA", ["AC"], true)).toBe(true);
    expect(isCellVerdictAnomaly("WA", ["WA"], false, true)).toBe(false);
    expect(isCellVerdictAnomaly("RE", ["WA"], false, false)).toBe(true);
    expect(isCellVerdictAnomaly("AC", ["WA"], false, true)).toBe(false);
    expect(isCellVerdictAnomaly("AC", ["WA"], false, false)).toBe(true);

    expect(isMissingCompilerError("no C++ compiler found on PATH")).toBe(true);
    expect(isMissingCompilerError("validator rejected test 1")).toBe(false);

    expect(problemSlugFromDiagnosticFile("problems/a-plus-b/problem.toml")).toBe("a-plus-b");
    expect(problemSlugFromDiagnosticFile("contests/round-1/contest.toml")).toBeUndefined();

    const detected = [{ name: "g++", path: "/usr/bin/g++", version: "g++ 16", kind: "gpp" }];
    expect(customOverrideInputValue("/usr/bin/g++", detected)).toBe("");
    expect(customOverrideInputValue("/opt/custom/g++", detected)).toBe("/opt/custom/g++");
  });

  test("identifies anomalous test rows, inline-editable tests, and self-test results", () => {
    const cols = [
      { name: "std", is_main: true, expected: ["AC"] },
      { name: "brute_tle", is_main: false, expected: ["TLE"] },
    ];
    const unmatchedSummary = new Map([
      [
        "std",
        {
          name: "std",
          is_main: true,
          expected: ["AC"],
          actual_verdict: "WA",
          matched: false,
          max_time_ms: 10,
          max_memory_kib: 2048,
          passed_tests: 1,
          total_tests: 2,
        },
      ],
      [
        "brute_tle",
        {
          name: "brute_tle",
          is_main: false,
          expected: ["TLE"],
          actual_verdict: "AC",
          matched: false,
          max_time_ms: 3,
          max_memory_kib: 1024,
          passed_tests: 1,
          total_tests: 1,
        },
      ],
    ]);
    const matchedSummary = new Map([
      [
        "std",
        {
          name: "std",
          is_main: true,
          expected: ["AC"],
          actual_verdict: "AC",
          matched: true,
          max_time_ms: 2,
          max_memory_kib: 1024,
          passed_tests: 1,
          total_tests: 1,
        },
      ],
      [
        "brute_tle",
        {
          name: "brute_tle",
          is_main: false,
          expected: ["TLE"],
          actual_verdict: "TLE",
          matched: true,
          max_time_ms: 2100,
          max_memory_kib: 1024,
          passed_tests: 1,
          total_tests: 2,
        },
      ],
    ]);
    const lookup = buildMatrixLookup([
      {
        test_index: 1,
        test_name: "sample-01",
        solution: "std",
        verdict: "AC",
        cpu_time_ms: 2,
        wall_time_ms: 4,
        peak_memory_kib: 1024,
        cache_hit: false,
      },
      {
        test_index: 1,
        test_name: "sample-01",
        solution: "brute_tle",
        verdict: "AC",
        cpu_time_ms: 3,
        wall_time_ms: 5,
        peak_memory_kib: 1024,
        cache_hit: false,
      },
      {
        test_index: 2,
        test_name: "max-01",
        solution: "std",
        verdict: "WA",
        cpu_time_ms: 10,
        wall_time_ms: 12,
        peak_memory_kib: 2048,
        cache_hit: false,
      },
    ]);

    // Row 1: brute_tle is unmatched overall and got AC on row 1 -> anomalous.
    expect(isRowAnomalous({ index: 1, validator_ok: true }, cols, lookup, unmatchedSummary)).toBe(true);
    // If brute_tle matched overall (expected TLE and got TLE elsewhere), AC on sample is NOT anomalous.
    expect(isRowAnomalous({ index: 1, validator_ok: true }, cols, lookup, matchedSummary)).toBe(false);
    // Row 2: std got WA -> anomalous.
    expect(isRowAnomalous({ index: 2, validator_ok: true }, cols, lookup, unmatchedSummary)).toBe(true);
    // Validator failure makes a row anomalous even with no matrix cells.
    expect(isRowAnomalous({ index: 3, validator_ok: false }, cols, lookup, matchedSummary)).toBe(true);

    expect(canInlineEditTest({ ok: true, fileRel: "tests/hand/01.in", sizeBytes: 128 })).toBe(true);
    expect(canInlineEditTest({ ok: true, fileRel: "samples/01.in", sizeBytes: 64 })).toBe(true);
    expect(canInlineEditTest({ ok: true, fileRel: null, sizeBytes: 128 })).toBe(false);
    expect(canInlineEditTest({ ok: true, fileRel: "tests/hand/big.in", sizeBytes: 100_000 })).toBe(false);

    const selfTests = [
      { kind: "validator_valid", name: "01-min.in", expected: "accept", actual: "accept", passed: true, message: "ok" },
      {
        kind: "validator_invalid",
        name: "02-oob.in",
        expected: "reject",
        actual: "accept",
        passed: false,
        message: "unexpectedly accepted",
      },
    ];
    expect(matchSelfTestResult("tests/validator/valid/01-min.in", selfTests)?.passed).toBe(true);
    expect(matchSelfTestResult("tests/validator/invalid/02-oob.in", selfTests)?.passed).toBe(false);
    expect(matchSelfTestResult("tests/validator/valid/missing.in", selfTests)).toBeUndefined();
  });

  test("Phase 3B single state model, visual coding, live cell merge, onboarding, and path truncation", () => {
    // Middle-truncation keeps leading prefix and tail binary name.
    expect(middleTruncatePath("/usr/bin/g++", 40)).toBe("/usr/bin/g++");
    const nixPath = "/nix/store/abcdefghijklmno1234567890-gcc-wrapper-16.2.0/bin/g++";
    const trunc = middleTruncatePath(nixPath, 36);
    expect(trunc.length).toBeLessThanOrEqual(36);
    expect(trunc).toContain("…");
    expect(trunc.endsWith("bin/g++")).toBe(true);

    // Live cells override stale report cells while preserving untouched cells.
    const merged = mergeLiveMatrixCells(
      [
        {
          test_index: 1,
          test_name: "01",
          solution: "std",
          verdict: "WA",
          cpu_time_ms: 5,
          wall_time_ms: 6,
          peak_memory_kib: 1024,
          cache_hit: false,
          stale: true,
        },
        {
          test_index: 2,
          test_name: "02",
          solution: "std",
          verdict: "AC",
          cpu_time_ms: 4,
          wall_time_ms: 5,
          peak_memory_kib: 1024,
          cache_hit: false,
          stale: true,
        },
      ],
      [
        {
          test_index: 1,
          test_name: "01",
          solution: "std",
          verdict: "AC",
          cpu_time_ms: 3,
          wall_time_ms: 4,
          peak_memory_kib: 1024,
          cache_hit: false,
        },
      ],
    );
    expect(merged.get(matrixCellKey(1, "std"))?.verdict).toBe("AC");
    expect(merged.get(matrixCellKey(1, "std"))?.stale).toBe(false);
    expect(merged.get(matrixCellKey(2, "std"))?.stale).toBe(true);

    // §5.3: color only says 「不符合预期」 — rose tint + red text; expected cells have no fill.
    expect(cellVisualStyle("AC", false)).toEqual({ cellClass: "", textClass: "text-foreground" });
    expect(cellVisualStyle("WA", false)).toEqual({ cellClass: "", textClass: "text-secondary-foreground" });
    expect(cellVisualStyle("AC", true)).toEqual({ cellClass: "bg-destructive/12", textClass: "text-destructive" });
    expect(cellVisualStyle("WA", true).cellClass).toBe("bg-destructive/12");
    expect(cellTimeMs({ verdict: "TLE", cpu_time_ms: 990, wall_time_ms: 2000 })).toBe(2000);
    expect(cellTimeMs({ verdict: "AC", cpu_time_ms: 12, wall_time_ms: 30 })).toBe(12);

    // P1-3 Conclusion-first diagnostic headline.
    expect(formatCellConclusion("AC", ["WA"], true, true)).toEqual({ text: "应为 WA，实际通过", tone: "amber" });
    expect(formatCellConclusion("WA", ["AC"], true, true)).toEqual({ text: "应为 AC，实际 WA", tone: "red" });
    expect(formatCellConclusion("WA", ["WA"], false, true)).toEqual({ text: "符合预期（WA）", tone: "muted" });

    // P1-5 Human-readable solution conclusions + subset safety margin preservation.
    expect(formatSolutionConclusion(undefined, [], true, false).text).toBe("未运行");
    expect(formatSolutionConclusion(undefined, [], true, true).text).toBe("运行中");
    const prevStd = {
      name: "std",
      is_main: true,
      expected: ["AC"],
      actual_verdict: "AC",
      matched: true,
      max_time_ms: 12,
      max_memory_kib: 1024,
      passed_tests: 5,
      total_tests: 5,
    };
    const untouchedAfterSubset = formatSolutionConclusion(undefined, [], true, false, prevStd);
    expect(untouchedAfterSubset).toEqual({ text: "符合预期", tone: "ok", stale: true });
    expect(
      resolveEffectiveSafetyMargin(
        {
          problem_id: "p",
          package_hash: "h",
          mode: "debug",
          verified: false,
          ok: true,
          subset: true,
          built_at_epoch_secs: 2,
          checker: "wcmp",
          safety_margin: { max_input_bytes: 10, time_limit_ms: 1000, memory_limit_kib: 262144, std_max_time_ms: 0, std_time_ratio: 0, std_max_memory_kib: 0 },
        },
        { max_input_bytes: 500, time_limit_ms: 1000, memory_limit_kib: 262144, std_max_time_ms: 120, std_time_ratio: 0.12, std_max_memory_kib: 4096 },
      )?.std_max_time_ms,
    ).toBe(120);

    // Single status badge collapses freshness + issues cleanly.
    expect(resolveSingleStatusBadge("verified_fresh", 0, 0, true)).toEqual({ kind: "ready", issueCount: 0 });
    expect(resolveSingleStatusBadge("failed", 2, 1, true)).toEqual({ kind: "issues", issueCount: 3 });
    expect(resolveSingleStatusBadge("stale", 0, 0, true)).toEqual({ kind: "needs_reverify", issueCount: 0 });
    expect(resolveSingleStatusBadge("unverified", 0, 0, false)).toEqual({ kind: "unverified", issueCount: 0 });

    // Batch rule test counter & onboarding checklist.
    expect(
      countTestsInRule(
        [
          { index: 1, name: "s1", is_sample: true, rule_index: null },
          { index: 2, name: "g1", is_sample: false, rule_index: 0 },
          { index: 3, name: "g2", is_sample: false, rule_index: 0 },
        ],
        0,
      ),
    ).toBe(2);
    const checklist = computeOnboardingChecklist(
      {
        problem_id: "sum",
        has_package: true,
        package_hash: "h",
        freshness: { status: "unverified" },
        checker: "wcmp",
        files: { validator: "validator.cpp", solutions: ["std.cpp"] },
        expanded_tests: [],
      },
      undefined,
    );
    expect(checklist.show).toBe(true);
    expect(checklist.steps.length).toBe(4);

    // Logical test grouping: samples + single hand test + multi-test generator batch.
    const groups = groupTestRows(
      [
        { index: 1, name: "sample-01", is_sample: true, rule_index: null },
        { index: 2, name: "sample-02", is_sample: true, rule_index: null },
        { index: 3, name: "hand-01", is_sample: false, rule_index: 0 },
        { index: 4, name: "gen_random-1", is_sample: false, tag: "small", gen_cmd: "gen_random -n 100 1", rule_index: 1 },
        { index: 5, name: "gen_random-2", is_sample: false, tag: "small", gen_cmd: "gen_random -n 100 2", rule_index: 1 },
        { index: 6, name: "gen_random-3", is_sample: false, tag: "small", gen_cmd: "gen_random -n 100 3", rule_index: 1 },
      ],
      [
        { index: 1, name: "sample-01", is_sample: true, size_bytes: 10, validator_ok: true },
        { index: 2, name: "sample-02", is_sample: true, size_bytes: 12, validator_ok: false },
        { index: 3, name: "hand-01", is_sample: false, size_bytes: 8, validator_ok: true },
        { index: 4, name: "gen_random-1", tag: "small", is_sample: false, size_bytes: 20, validator_ok: true },
        { index: 5, name: "gen_random-2", tag: "small", is_sample: false, size_bytes: 22, validator_ok: true },
        { index: 6, name: "gen_random-3", tag: "small", is_sample: false, size_bytes: 24, validator_ok: true },
      ],
    );
    expect(groups.map((g) => ({ id: g.id, label: g.label, count: g.tests.length, fail: g.hasValidatorFail }))).toEqual([
      { id: "samples", label: "samples", count: 2, fail: true },
      { id: "rule:0", label: "hand-01", count: 1, fail: false },
      { id: "rule:1", label: "gen_random (small) ×3", count: 3, fail: false },
    ]);
  });
});

describe("Phase 3C interactive, multi-run, and OI subtask helpers", () => {
  test("builds compact mode badges only when features are active", () => {
    expect(buildPackageModeBadges({ interactive: false, runs: 1, subtasks: [], total_score: null }, undefined, true)).toEqual([]);
    expect(
      buildPackageModeBadges(
        {
          interactive: true,
          runs: 2,
          subtasks: [
            { id: "1", score: 30, scoring: "min", test_count: 2 },
            { id: "2", score: 70, scoring: "sum", depends: ["1"], test_count: 4 },
          ],
          total_score: 100,
        },
        undefined,
        true,
      ),
    ).toEqual([
      { id: "interactive", label: "交互题" },
      { id: "runs", label: "多轮通信（×2）" },
      { id: "subtasks", label: "OI 子任务（总分 100）" },
    ]);
    expect(
      buildPackageModeBadges({ interactive: true, runs: 3, subtasks: [{ id: "1", score: 100, scoring: "min", test_count: 1 }], total_score: 100 }, undefined, false),
    ).toEqual([
      { id: "interactive", label: "Interactive" },
      { id: "runs", label: "Multi-run (×3)" },
      { id: "subtasks", label: "OI Subtasks (100 pts)" },
    ]);
  });

  test("formats scores, quitp partial ratios, and parses score expectations", () => {
    expect(formatScoreValue(30)).toBe("30");
    expect(formatScoreValue(33.33)).toBe("33.3");
    expect(formatScoreRatioPercent(0.5)).toBe("50%");
    expect(formatScoreRatioPercent(1.0)).toBeUndefined();
    expect(formatScoreRatioPercent(0.0)).toBeUndefined();
    expect(formatScoreRatioPercent(1.0, true)).toBe("100%");
    expect(formatScoreExpect(30)).toBe("30");
    expect(formatScoreExpect([20, 40])).toBe("20–40");
    expect(formatScoreExpect(null)).toBeUndefined();
    expect(formatSolutionScoreSummary({ total_score: 30, max_score: 100 })).toBe("30 / 100");
    expect(formatSolutionScoreSummary({ total_score: null, max_score: null })).toBeUndefined();

    expect(parseScoreExpectInput("")).toEqual({ ok: true, value: null });
    expect(parseScoreExpectInput("30")).toEqual({ ok: true, value: 30 });
    expect(parseScoreExpectInput("20-40")).toEqual({ ok: true, value: [20, 40] });
    expect(parseScoreExpectInput("20..40")).toEqual({ ok: true, value: [20, 40] });
    expect(parseScoreExpectInput("50-20").ok).toBe(false);
    expect(parseScoreExpectInput("abc").ok).toBe(false);
  });

  test("groups matrix rows by subtask with trailing unassigned bucket", () => {
    const rows = [
      { index: 1, name: "s1", is_sample: false, size_bytes: 10, subtask: "1" },
      { index: 2, name: "s2", is_sample: false, size_bytes: 10, subtask: "2" },
      { index: 3, name: "s3", is_sample: false, size_bytes: 10, subtask: "1" },
      { index: 4, name: "orphan", is_sample: false, size_bytes: 10, subtask: null },
      { index: 5, name: "sample-01", is_sample: true, size_bytes: 4, subtask: null },
    ];
    const subtasks = [
      { id: "1", score: 30, scoring: "min" as const, test_count: 2 },
      { id: "2", score: 70, scoring: "sum" as const, test_count: 1 },
    ];
    const grouped = groupMatrixRowsBySubtask(rows, subtasks);
    expect(grouped.map((g) => ({ key: g.key, ids: g.rows.map((r) => r.index) }))).toEqual([
      { key: "__samples__", ids: [5] },
      { key: "subtask:1", ids: [1, 3] },
      { key: "subtask:2", ids: [2] },
      { key: "__unassigned__", ids: [4] },
    ]);
    expect(groupMatrixRowsBySubtask(rows, [])).toEqual([{ key: "__all__", subtaskId: null, rows }]);
  });

  test("supports ILE verdict badge and interactor/subtask check actions", () => {
    const ileDark = verdictBadgeStyle("ILE", true);
    const ileLight = verdictBadgeStyle("ILE", false);
    expect(ileDark.fg).not.toBe(verdictBadgeStyle("TLE", true).fg);
    expect(ileLight.fg).not.toBe(verdictBadgeStyle("WA", false).fg);

    expect(
      nextActionForCheck(
        { id: "subtask_coverage", title: "Subtask", status: "fail", message: "empty subtask" },
        undefined,
        undefined,
      ),
    ).toEqual({ kind: "open_subtasks" });
    expect(
      nextActionForCheck(
        { id: "interactor_compile", title: "Interactor", status: "fail", message: "compile failed" },
        undefined,
        { interactor: "interactor.cpp" },
      ),
    ).toEqual({ kind: "open_file", relPath: "interactor.cpp" });
  });

  test("grader file tabs, visibility, and jump-to-file for sample_grader_compile and linked compile failures", () => {
    expect(hasGraderEnabled(undefined)).toBe(false);
    expect(
      hasGraderEnabled({
        problem_id: "a",
        has_package: true,
        package_hash: "h",
        freshness: { status: "unverified" },
        checker: "wcmp",
        files: { validator: "validator.cpp" },
        expanded_tests: [],
      }),
    ).toBe(false);

    const ins = {
      problem_id: "guess",
      has_package: true,
      package_hash: "h",
      freshness: { status: "unverified" },
      checker: "wcmp",
      grader: "grader/grader.cpp",
      sample_grader: "grader/sample_grader.cpp",
      grader_headers: ["grader/guess.h", "grader/util.hpp"],
      files: {
        validator: "validator.cpp",
        grader: "grader/grader.cpp",
        sample_grader: "grader/sample_grader.cpp",
        grader_headers: ["grader/guess.h", "grader/util.hpp"],
      },
      expanded_tests: [],
    };
    expect(hasGraderEnabled(ins)).toBe(true);
    const tabs = listGraderFileTabs(ins);
    expect(tabs).toEqual([
      { relPath: "grader/grader.cpp", fileName: "grader.cpp", role: "judge_grader" },
      { relPath: "grader/guess.h", fileName: "guess.h", role: "header" },
      { relPath: "grader/util.hpp", fileName: "util.hpp", role: "header" },
      { relPath: "grader/sample_grader.cpp", fileName: "sample_grader.cpp", role: "sample_grader" },
    ]);
    expect(resolveActiveGraderFile(tabs, "grader/guess.h")).toBe("grader/guess.h");
    expect(resolveActiveGraderFile(tabs, "grader/missing.h")).toBe("grader/grader.cpp");

    expect(
      nextActionForCheck(
        {
          id: "sample_grader_compile",
          title: "样例交互库编译",
          status: "fail",
          message: "编译失败",
          file: "grader/sample_grader.cpp",
        },
        undefined,
        ins.files,
      ),
    ).toEqual({ kind: "open_file", relPath: "grader/sample_grader.cpp" });

    expect(
      nextActionForCheck(
        {
          id: "sample_grader_compile",
          title: "样例交互库编译",
          status: "fail",
          message: "编译失败",
          file: "grader/guess.h",
        },
        undefined,
        ins.files,
      ),
    ).toEqual({ kind: "open_file", relPath: "grader/guess.h" });

    expect(
      compileFailureJumpTarget({
        source_path: "solutions/std.cpp",
        diagnostics: [{ file: "grader/grader.cpp", line: 12, column: 5, severity: "error", message: "bad" }],
      }),
    ).toBe("grader/grader.cpp");
    expect(
      compileFailureJumpTarget({
        source_path: "solutions/std.cpp",
        diagnostics: [{ file: "grader/guess.h", line: 3, column: 1, severity: "error", message: "bad" }],
      }),
    ).toBe("grader/guess.h");
    expect(
      compileFailureJumpTarget({
        source_path: "solutions/std.cpp",
        diagnostics: [],
      }),
    ).toBe("solutions/std.cpp");
  });
});

describe("Studio Inspector right-inset reservation", () => {
  test("reserves inset in Authoring and preview-hidden Statement modes, falls back to overlay on narrow windows", () => {
    // Closed inspector or split-preview Statement mode never squeezes the left pane.
    expect(shouldReserveInspectorInset({ inspectorOpen: false, previewHidden: true, isAuthoring: true, containerWidth: 1400 })).toBe(false);
    expect(shouldReserveInspectorInset({ inspectorOpen: true, previewHidden: false, isAuthoring: false, containerWidth: 1400 })).toBe(false);

    // Authoring mode: requires 332 (inspector) + 228 (tree) + 420 (detail) = 980px.
    expect(shouldReserveInspectorInset({ inspectorOpen: true, previewHidden: true, isAuthoring: true, containerWidth: 980 })).toBe(true);
    expect(shouldReserveInspectorInset({ inspectorOpen: true, previewHidden: true, isAuthoring: true, containerWidth: 979 })).toBe(false);

    // Statement mode with preview hidden: requires 332 (inspector) + 420 (editor) = 752px.
    expect(shouldReserveInspectorInset({ inspectorOpen: true, previewHidden: true, isAuthoring: false, containerWidth: 752 })).toBe(true);
    expect(shouldReserveInspectorInset({ inspectorOpen: true, previewHidden: true, isAuthoring: false, containerWidth: 751 })).toBe(false);

    // Unmeasured initial layout (0) defaults to reserving inset so there is no initial flash.
    expect(shouldReserveInspectorInset({ inspectorOpen: true, previewHidden: true, isAuthoring: true, containerWidth: 0 })).toBe(true);
  });
});

describe("Contestant attachments inspection data", () => {
  test("parses attachment list and detects missing files cleanly", () => {
    const raw = JSON.stringify({
      problem_id: "guess",
      has_package: true,
      package_hash: "abc",
      freshness: { status: "verified_fresh" },
      checker: "wcmp",
      files: {},
      expanded_tests: [],
      attachments: [
        {
          file: "attachments/local_interactor.cpp",
          name: "interactor.cpp",
          export_name: "interactor.cpp",
          exists: true,
          size_bytes: 2048,
        },
        {
          file: "attachments/missing.py",
          name: null,
          export_name: "missing.py",
          exists: false,
          size_bytes: null,
        },
      ],
    });
    const parsed = JSON.parse(raw) as import("./studio/buildLogic").PackageInspectionData;
    expect(parsed.attachments?.length).toBe(2);
    expect(parsed.attachments?.[0]?.export_name).toBe("interactor.cpp");
    expect(formatBytesCompact(parsed.attachments?.[0]?.size_bytes ?? 0)).toBe("2.0 KB");
    expect(parsed.attachments?.some((a) => !a.exists)).toBe(true);
  });
});

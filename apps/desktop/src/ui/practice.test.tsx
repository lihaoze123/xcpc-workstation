import { describe, expect, open, test } from "nsh/test";
import { languagePref, systemLocale } from "./i18n";
import { formatStopwatch, verdictTone, type CaseResult } from "./practice/benchStore";
import {
  capsuleLine,
  countCompileWarnings,
  firstCompileError,
  formatLimits,
  headline,
  isStandardChecker,
  STANDARD_CHECKERS,
  summaryParts,
  verdictState,
} from "./practice/miniWindow";
import { firstDiffLine, splitLines } from "./practice/SampleList";
import { keyLabel } from "./kit";
import { detectLayoutPreset, LAYOUT_PRESETS, parsePorts } from "./practice/PracticeSettings";
import { filterEntries, groupEntries, indexInContest, practiceEntries, problemCode, type PracticeGroupBy } from "./training/practiceGroups";
import { isManualPlatform, problemIdentity } from "./training/problemIdentity";
import type { PracticeLogItem, PracticeView } from "./training/types";

describe("Phase 11C practice workbench helpers", () => {
  test("stopwatch, verdict tones and port parsing", () => {
    expect(formatStopwatch(0)).toBe("00:00");
    expect(formatStopwatch(125)).toBe("02:05");
    expect(formatStopwatch(3725)).toBe("1:02:05");
    expect(verdictTone("AC")).toBe("ok");
    expect(verdictTone("TLE")).toBe("warn");
    expect(verdictTone("NO_EXPECTED")).toBe("muted");
    expect(verdictTone("RE")).toBe("bad");
    expect(parsePorts("10043, 27121，10043")).toEqual([10043, 27121]);
    expect(parsePorts("")).toBeUndefined();
    expect(parsePorts("70000")).toBeUndefined();
    expect(parsePorts("abc")).toBeUndefined();
    for (const preset of LAYOUT_PRESETS) {
      expect(detectLayoutPreset(preset.contest, preset.single, preset.vp)).toBe(preset.id);
    }
    expect(detectLayoutPreset("{date:%Y%m%d}/{platform}/{contest}/{index}", "{platform}/{id}", "vp/{contest}/{index}")).toBe("custom");
  });

  test("mini window result area: headline, summary, limits and the first difference", () => {
    systemLocale.set("zh-CN");
    languagePref.set("system");
    expect(formatLimits(1000, 512)).toBe("1 s  512 MB");
    expect(formatLimits(1500, 256)).toBe("1500 ms  256 MB");
    expect(firstCompileError("main.cpp: In function 'int main()':\nmain.cpp:12:5: error: expected ';' before '}' token\n")).toBe("第 12 行  expected ';' before '}' token");
    expect(firstCompileError("ld: something odd\n")).toBe("ld: something odd");
    const mockCompiler = { name: "g++", kind: "gpp", path: "/usr/bin/g++", version: "g++ 13.2.0", supportsSanitizer: true };
    const base = {
      sourceFile: "main.cpp",
      compiler: mockCompiler,
      std: "c++20",
      defineLocal: true,
      sanitize: false,
      checker: "wcmp",
      ok: true,
      verdict: "AC",
      compileCacheHit: false,
      pchHit: false,
      compileTimeMs: 10,
      compileStderr: "",
      totalCases: 2,
      passedCases: 2,
      maxCpuTimeMs: 12,
      maxMemoryKib: 3072,
      cases: [] as CaseResult[],
    };
    expect(headline({ busy: false, done: 0, total: 3, runError: false })).toBe("未运行");
    expect(headline({ busy: false, done: 0, total: 0, runError: false })).toBe("还没有样例");
    expect(headline({ busy: true, done: 1, total: 3, runError: false })).toBe("评测中 1/3");
    expect(headline({ busy: false, done: 0, total: 3, runError: true })).toBe("无法评测");
    expect(headline({ busy: false, done: 0, total: 2, runError: false, report: base })).toBe("全部通过");
    const makeCe = (stderr: string) => ({ target: "solution", sourcePath: "main.cpp", stderr, diagnostics: [] });
    const ce = { ...base, ok: false, verdict: "CE", compileError: makeCe("x") };
    expect(headline({ busy: false, done: 0, total: 2, runError: false, report: ce })).toBe("编译错误");
    // §5.6 R3: the ring's states.
    expect(verdictState({ busy: false, runError: false })).toBe("idle");
    expect(verdictState({ busy: true, runError: false, report: base })).toBe("running");
    expect(verdictState({ busy: false, runError: true, report: base })).toBe("blocked");
    expect(verdictState({ busy: false, runError: false, report: base })).toBe("ok");
    expect(verdictState({ busy: false, runError: false, report: { ...base, verdict: "NO_EXPECTED" } })).toBe("idle");
    expect(verdictState({ busy: false, runError: false, report: ce })).toBe("ce");
    expect(verdictState({ busy: false, runError: false, report: { ...base, ok: false, verdict: "WA" } })).toBe("bad");
    expect(summaryParts(undefined, 3, false)).toEqual(["3 个样例", `${keyLabel("mod+enter")} 评测`]);
    expect(summaryParts(undefined, 0, false)).toEqual([]);
    expect(summaryParts(base, 2, false)).toEqual(["最慢 12ms", "峰值 3.0MB"]);
    const wa: CaseResult = { index: 2, name: "02", verdict: "WA", cpuTimeMs: 1, wallTimeMs: 1, peakMemoryKib: 1, input: "", expected: "1\n2\n3\n", stdout: "1\n5\n3\n", stderr: "", checkerMessage: "", diff: [] };
    expect(summaryParts({ ...base, ok: false, verdict: "WA", cases: [wa] }, 2, false)).toEqual(["样例 2 答案错误"]);
    expect(firstDiffLine(wa, splitLines(wa.expected), splitLines(wa.stdout))).toEqual({ expected: 1, actual: 1 });
    expect(firstDiffLine({ ...wa, diff: [{ kind: "changed", expectedLine: 3, actualLine: 3, expected: "", actual: "" }] }, [], [])).toEqual({ expected: 2, actual: 2 });

    // The capsule's one line: a failed sample is named at once; details stay muted.
    expect(capsuleLine({ busy: false, done: 0, total: 3, runError: false })).toEqual({ main: "未运行", sub: "3 个样例" });
    expect(capsuleLine({ busy: false, done: 0, total: 0, runError: false })).toEqual({ main: "还没有样例" });
    expect(capsuleLine({ busy: true, done: 1, total: 3, runError: false, report: base })).toEqual({ main: "评测中 1/3" });
    expect(capsuleLine({ busy: false, done: 0, total: 2, runError: false, report: base })).toEqual({ main: "全部通过", sub: "最慢 12ms" });
    expect(capsuleLine({ busy: false, done: 0, total: 2, runError: false, report: { ...base, ok: false, verdict: "WA", cases: [wa] } })).toEqual({ main: "样例 2 答案错误" });
    expect(capsuleLine({ busy: false, done: 0, total: 2, runError: false, report: { ...ce, compileError: makeCe("main.cpp:12:5: error: expected ';'\n") } })).toEqual({
      main: "编译错误",
      sub: "第 12 行  expected ';'",
    });
    expect(capsuleLine({ busy: false, done: 0, total: 2, runError: true, errorText: "找不到编译器" })).toEqual({ main: "无法评测", sub: "找不到编译器", error: true });

    // Compile-only run (0 samples, ok): clear completion state in ResultArea and CapsuleRow.
    const compileOnly = { ...base, ok: true, verdict: "NO_EXPECTED", totalCases: 0, passedCases: 0, maxCpuTimeMs: 0, maxMemoryKib: 0, cases: [] };
    expect(verdictState({ busy: false, runError: false, report: compileOnly })).toBe("ok");
    expect(headline({ busy: false, done: 0, total: 0, runError: false, report: compileOnly })).toBe("编译通过");
    expect(summaryParts(compileOnly, 0, false)).toEqual(["无样例"]);
    expect(capsuleLine({ busy: false, done: 0, total: 0, runError: false, report: compileOnly })).toEqual({ main: "编译通过", sub: "无样例" });

    // Warning counter & 9 standard checkers list.
    expect(countCompileWarnings("")).toBe(0);
    expect(countCompileWarnings("main.cpp:4:9: warning: unused variable 'x'\nmain.cpp:7:1: warning: control reaches end\n")).toBe(2);
    expect(countCompileWarnings("ld: warning: something\n")).toBe(1);
    expect(STANDARD_CHECKERS).toEqual(["wcmp", "ncmp", "fcmp", "lcmp", "rcmp4", "rcmp6", "rcmp9", "yesno", "nyesno"]);
    for (const c of STANDARD_CHECKERS) expect(isStandardChecker(c)).toBe(true);
    expect(isStandardChecker("checker.cpp")).toBe(false);

    // Stress testing states in the mini-window result header & capsule.
    const stressPass = {
      solution: "main.cpp",
      brute: "stress/brute.cpp",
      generator: "stress/gen.cpp",
      checker: "wcmp",
      compiler: mockCompiler,
      foundCounterexample: false,
      timedOut: false,
      iterationsRun: 100,
      maxIterations: 100,
      elapsedMs: 420,
      solutionPchHit: false,
      solutionCacheHit: false,
    };
    const stressHack = {
      ...stressPass,
      foundCounterexample: true,
      iterationsRun: 7,
      counterexample: {
        seed: 7,
        verdict: "WA",
        cpuTimeMs: 5,
        peakMemoryKib: 1024,
        input: "3 4\n",
        solutionStdout: "8\n",
        solutionStderr: "",
        bruteStdout: "7\n",
        checkerMessage: "wrong answer",
        diff: [],
      },
    };
    expect(verdictState({ busy: true, runError: false })).toBe("running");
    expect(verdictState({ busy: false, runError: false, stressReport: stressPass })).toBe("ok");
    expect(verdictState({ busy: false, runError: false, stressReport: stressHack })).toBe("bad");
    expect(verdictState({ busy: false, runError: false, stressReport: { ...stressPass, compileError: makeCe("err") } })).toBe("ce");
    expect(headline({ busy: true, busyMode: "stress", done: 12, total: 100, runError: false })).toBe("对拍中 12/100");
    expect(headline({ busy: false, done: 0, total: 2, runError: false, stressReport: stressPass })).toBe("对拍通过 100 组");
    expect(headline({ busy: false, done: 0, total: 2, runError: false, stressReport: stressHack })).toBe("第 7 组发现反例");
    expect(summaryParts(undefined, 2, false, stressPass)).toEqual(["420ms"]);
    expect(summaryParts(undefined, 2, false, stressHack)).toEqual(["答案错误", "5ms"]);
    expect(capsuleLine({ busy: true, busyMode: "stress", done: 12, total: 100, runError: false })).toEqual({ main: "对拍中 12/100" });
    expect(capsuleLine({ busy: false, done: 0, total: 2, runError: false, stressReport: stressHack })).toEqual({ main: "第 7 组发现反例", sub: "答案错误" });
  });

  test("problemIdentity (D2): platform code, manual/custom without prefix, and duplicate prefix stripping", () => {
    // (a) Platform problems -> canonical short name + code
    const cf = problemIdentity({ platform: "codeforces", problemKey: "2025D", title: "Attribute Checks" });
    expect(cf).toEqual({
      code: "CF 2025D",
      bareCode: "2025D",
      title: "Attribute Checks",
      display: "CF 2025D Attribute Checks",
      isManual: false,
      slug: "2025D",
    });

    const lgZh = problemIdentity({ platform: "luogu", problemKey: "P1000", title: "超级玛丽游戏", isEn: false });
    expect(lgZh.code).toBe("洛谷 P1000");
    expect(lgZh.display).toBe("洛谷 P1000 超级玛丽游戏");

    const lgEn = problemIdentity({ platform: "luogu", problemKey: "P1000", title: "A+B", isEn: true });
    expect(lgEn.code).toBe("Luogu P1000");

    const atc = problemIdentity({ platform: "atcoder", problemKey: "abc350_f", title: "Transpose" });
    expect(atc.code).toBe("AtCoder ABC350 F");
    expect(atc.bareCode).toBe("ABC350 F");

    const prefixedKey = problemIdentity({ platform: "codeforces", problemKey: "codeforces:2025D", title: "Attribute Checks" });
    expect(prefixedKey.code).toBe("CF 2025D");
    expect(prefixedKey.bareCode).toBe("2025D");

    // (b) Manual / custom / local problems -> NO platform prefix, title only, slug preserved
    for (const plat of ["custom", "manual", "local", "", null, undefined]) {
      expect(isManualPlatform(plat)).toBe(true);
      const res = problemIdentity({ platform: plat, problemKey: "cf-2025d-custom", title: "My DP Problem" });
      expect(res.isManual).toBe(true);
      expect(res.code).toBe("");
      expect(res.bareCode).toBe("");
      expect(res.title).toBe("My DP Problem");
      expect(res.display).toBe("My DP Problem");
      expect(res.slug).toBe("cf-2025d-custom");
      expect(res.display.toLowerCase()).not.toContain("custom");
    }
    const manualNoTitle = problemIdentity({ platform: "custom", problemKey: "my-slug", title: "" });
    expect(manualNoTitle.title).toBe("my-slug");
    expect(manualNoTitle.code).toBe("");

    // (c) Title already starting with the problem code -> strip duplicate prefix
    expect(problemIdentity({ platform: "codeforces", problemKey: "2025D", title: "CF 2025D Attribute Checks" }).title).toBe("Attribute Checks");
    expect(problemIdentity({ platform: "codeforces", problemKey: "2025D", title: "2025D. Attribute Checks" }).title).toBe("Attribute Checks");
    expect(problemIdentity({ platform: "codeforces", problemKey: "2025D", title: "Codeforces 2025D - Attribute Checks" }).title).toBe("Attribute Checks");
    expect(problemIdentity({ platform: "codeforces", problemKey: "2025D", title: "CF2025D: Attribute Checks" }).title).toBe("Attribute Checks");
    expect(problemIdentity({ platform: "codeforces", problemKey: "2025D", title: "CF 2025D" })).toMatchObject({
      code: "CF 2025D",
      title: "",
      display: "CF 2025D",
    });
  });

  test("做题 entries: flat by activity by default; grouped only by the chosen mode", () => {
    systemLocale.set("zh-CN");
    languagePref.set("system");
    const item = (key: string, platform: string, problemKey: string, at: number, status: PracticeLogItem["status"] = "todo"): PracticeLogItem => ({ key, platform, problemKey, status, addedAt: at, updatedAt: at });
    const view: PracticeView = {
      vpGroups: [],
      contestGroups: [
        {
          key: "contest:atcoder:abc350",
          platform: "atcoder",
          contestId: "abc350",
          title: "AtCoder ABC350",
          done: 0,
          total: 2,
          updatedAt: 5,
          problems: [item("atcoder:abc350_f", "atcoder", "abc350_f", 5), item("atcoder:abc350_e", "atcoder", "abc350_e", 5)],
        },
      ],
      loose: [item("codeforces:1999a", "codeforces", "1999A", 3), item("luogu:p3374", "luogu", "P3374", 4), item("local:title:a+b", "local", "A+B", 1)],
      done: [item("codeforces:1999b", "codeforces", "1999B", 2, "ac")],
      derivedContests: {
        "codeforces:1999a": { key: "contest:codeforces:1999", platform: "codeforces", contestId: "1999", title: "Codeforces Round 964" },
        "codeforces:1999b": { key: "contest:codeforces:1999", platform: "codeforces", contestId: "1999", title: "Codeforces Round 964" },
      },
      customGroups: [{ name: "数据结构", keys: ["luogu:p3374"] }],
    };
    const all = practiceEntries(view, { sheetOf: (k) => (k === "luogu:p3374" ? "SFOI" : undefined) });
    expect(problemCode("atcoder", "abc350_f").code).toBe("AtCoder ABC350 F");
    expect(problemCode("codeforces", "2025D").code).toBe("CF 2025D");
    expect(indexInContest("abc350_f", "abc350")).toBe("F");
    const labels = { ungrouped: "未分组", noContest: "未加入比赛", unrated: "未评定", platformTitle: (p: string) => p };
    const keys = (mode: PracticeGroupBy) => groupEntries(filterEntries(all, "todo"), mode, view.customGroups ?? [], labels).map((s) => [s.title, s.entries.map((e) => e.key)]);
    // One received batch shares a timestamp: it reads in code order (E before F).
    expect(keys("none")).toEqual([["", ["atcoder:abc350_e", "atcoder:abc350_f", "luogu:p3374", "codeforces:1999a", "local:title:a+b"]]]);
    expect(keys("contest")).toEqual([
      ["AtCoder ABC350", ["atcoder:abc350_e", "atcoder:abc350_f"]],
      ["SFOI", ["luogu:p3374"]],
      ["Codeforces Round 964", ["codeforces:1999a"]],
      ["未加入比赛", ["local:title:a+b"]],
    ]);
    expect(keys("group")).toEqual([
      ["数据结构", ["luogu:p3374"]],
      ["未分组", ["atcoder:abc350_e", "atcoder:abc350_f", "codeforces:1999a", "local:title:a+b"]],
    ]);
    expect(filterEntries(all, "done").map((e) => e.key)).toEqual(["codeforces:1999b"]);

    // Phase 11E: 难度 groups by the self-rated level, unrated last.
    const rated = practiceEntries({
      ...view,
      loose: [
        { ...item("codeforces:1999a", "codeforces", "1999A", 3), difficulty: 4 },
        { ...item("luogu:p3374", "luogu", "P3374", 4), difficulty: 2 },
        item("local:title:a+b", "local", "A+B", 1),
      ],
      contestGroups: [],
    });
    expect(groupEntries(rated, "difficulty", [], labels).map((sec) => [sec.title, sec.entries.map((e) => e.key)])).toEqual([
      ["简单", ["luogu:p3374"]],
      ["难", ["codeforces:1999a"]],
      ["未评定", ["codeforces:1999b", "local:title:a+b"]],
    ]);
  });
});

describe("Phase 11C practice window (headless)", () => {
  test("narrow layout: one-line title, verdict badge, judge button, failing sample open, icon bottom bar", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    const texts = app.texts();
    expect(texts).toContain("CF 1999A");
    expect(texts).toContain("Two Sums");
    expect(texts).toContain("2 s  256 MB");
    expect(texts).toContain("00:00");
    expect(app.texts()).toContain("bad");
    expect(texts).toContain("1/2 通过");
    expect(texts).toContain("样例 1");
    expect(texts).toContain("样例 2");
    expect(app.shows("id:bench-result")).toBe(true);
    expect(app.shows("id:bench-panel")).toBe(true);
    expect(texts).toContain("样例 2 答案错误");
    expect(texts).toContain("评测");
    expect(texts).not.toContain("复制代码");
    expect(app.shows("id:bench-run-menu")).toBe(false);
    for (const id of ["bench-copy", "bench-editor", "bench-more"]) expect(app.shows(`id:${id}`)).toBe(true);
    expect(texts).not.toContain("笔记");

    // Rows: number and a fixed result slot (plain words for a failure, time and memory for a pass).
    expect(texts).toContain("答案错误");
    expect(texts).toContain("15ms  3.0MB");
    expect(texts).not.toContain("通过");

    // The failing sample stays open with 期望 │ 实际 side by side; the pass folds; stderr stays folded.
    expect(app.shows("id:bench-sample-02-compare")).toBe(true);
    expect(app.shows("id:bench-sample-02-actual")).toBe(true);
    expect(texts).toContain("期望");
    expect(texts).toContain("实际");
    // Edit / delete float in on the row itself; deleting takes a second press.
    expect(app.shows("id:bench-sample-02-edit")).toBe(true);
    await app.press("id:bench-sample-02-delete");
    expect(app.shows("id:bench-sample-02-row")).toBe(true);
    expect(texts).not.toContain("expected 4, found 5");
    expect(app.shows("id:bench-sample-01-actual")).toBe(false);
    expect(texts).toContain("调试输出 2 行");
    await app.press("id:bench-sample-02-stderr-toggle");
    await app.waitFor("id:bench-sample-02-stderr");
    await app.press("id:bench-sample-01-row");
    await app.waitFor("id:bench-sample-01-expected");
    expect(app.shows("id:bench-sample-01-actual")).toBe(false);

    // Bottom bar: status menu (3 states: 待做 / 尝试中 / 已过) and notes.
    expect(texts).toContain("待做");
    await app.press("id:bench-status");
    await app.waitUntil(() => app.texts().includes("已过"));
    const after = app.texts();
    expect(after).toContain("尝试中");
    expect(after).not.toContain("已补");
  });

  test("a run that cannot happen says why in place, with a way to the toolchain", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    await app.press("id:harness-no-compiler");
    await app.waitFor("id:bench-error");
    expect(app.texts()).toContain("无法评测");
    expect(app.texts()).toContain("找不到编译器");
    expect(app.shows("id:bench-error-settings")).toBe(true);
    expect(app.enabled("id:bench-run")).toBe(false);
    expect(app.texts()).toContain("blocked");
  });

  test("before a run every sample is open; a compile error folds them and shows the compiler output", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    await app.press("id:harness-no-report");
    await app.waitFor("id:bench-sample-01-input");
    expect(app.shows("id:bench-sample-02-input")).toBe(true);
    expect(app.texts()).toContain("未运行");
    expect(app.texts()).toContain("2 个样例");

    await app.press("id:harness-compile-error");
    await app.waitFor("id:bench-compile-error");
    expect(app.texts()).toContain("编译错误");
    expect(app.texts()).toContain("第 12 行  expected ';' before '}' token");
    expect(app.shows("id:bench-sample-01-input")).toBe(false);
    expect(app.shows("id:bench-sample-02-input")).toBe(false);
  });

  test("judging shows progress and 停止 in the same place; the compile error goes at once", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    await app.press("id:harness-compile-error");
    await app.waitFor("id:bench-compile-error");
    await app.press("id:harness-running");
    await app.waitFor("id:bench-stop");
    expect(app.texts()).toContain("评测中 1/2");
    expect(app.texts()).toContain("running");
    expect(app.shows("id:bench-progress")).toBe(false);
    expect(app.shows("id:bench-run")).toBe(false);
    expect(app.shows("id:bench-compile-error")).toBe(false);
  });

  test("the capsule keeps one line with the ring, 评测 and 复制, and expands in place", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-compact");
    await app.press("id:harness-contest");
    await app.waitFor("id:bench-problems");
    await app.press("id:bench-compact");
    await app.waitFor("id:bench-capsule");
    for (const id of ["bench-panel", "bench-bar", "bench-problems", "bench-limits-trigger", "bench-stopwatch"]) expect(app.shows(`id:${id}`)).toBe(false);
    for (const id of ["bench-verdict", "bench-run", "bench-copy"]) expect(app.shows(`id:${id}`)).toBe(true);
    expect(app.texts()).toContain("样例 2 答案错误");
    expect(app.texts()).toContain("Two Sums");
    // Failures and judging only change the line, never the size.
    await app.press("id:harness-compile-error");
    await app.waitUntil(() => app.texts().includes("第 12 行  expected ';' before '}' token"));
    expect(app.shows("id:bench-panel")).toBe(false);
    await app.press("id:harness-running");
    await app.waitFor("id:bench-stop");
    expect(app.shows("id:bench-capsule")).toBe(true);
    expect(app.texts()).toContain("评测中 1/2");
    // Pressing the line expands it again.
    await app.press("id:bench-capsule-expand");
    await app.waitFor("id:bench-panel");
    expect(app.shows("id:bench-capsule")).toBe(false);
    expect(app.shows("id:bench-problems")).toBe(true);
    expect(app.shows("id:bench-limits-trigger")).toBe(true);
  });

  test("a runtime error shows stderr in the 实际 column", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    await app.press("id:harness-runtime-error");
    await app.waitFor("id:bench-sample-02-runtime");
    expect(app.texts()).toContain("Segmentation fault");
    expect(app.texts()).toContain("运行出错");
  });

  test("without samples: keeps 评测 enabled for compile-only runs and displays compile-only completion", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    await app.press("id:harness-no-samples");
    await app.waitFor("id:bench-samples-empty");
    expect(app.shows("id:bench-new-sample-input")).toBe(false);
    expect(app.texts()).toContain("还没有样例");
    expect(app.texts()).toContain("添加样例");
    expect(app.texts()).toContain("也可以用浏览器接题");
    expect(app.enabled("id:bench-run")).toBe(true);

    // Capsule mode also keeps 评测 enabled when no samples exist.
    await app.press("id:bench-compact");
    await app.waitFor("id:bench-capsule");
    expect(app.texts()).toContain("还没有样例");
    expect(app.enabled("id:bench-run")).toBe(true);

    // Compile-only completion state appears in both capsule and expanded modes.
    await app.press("id:harness-compile-only-ok");
    await app.waitUntil(() => app.texts().includes("编译通过"));
    expect(app.texts()).toContain("无样例");
    expect(app.texts()).toContain("ok");

    // Expanding shows the compile-only completion state and lets users add samples on demand.
    await app.press("id:bench-capsule-expand");
    await app.waitFor("id:bench-samples-empty");
    expect(app.texts()).toContain("编译通过");
    expect(app.texts()).toContain("无样例");
    await app.press("id:bench-add-sample");
    await app.waitFor("id:bench-new-sample-input");
  });

  test("passing build with compiler warnings shows collapsible warning block with relativized paths", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    // Clean build has no warning block.
    expect(app.shows("id:bench-compile-warnings")).toBe(false);

    // Passing build with warnings renders collapsed toggle with count.
    await app.press("id:harness-compile-warnings");
    await app.waitFor("id:bench-compile-warnings");
    expect(app.texts()).toContain("编译警告（2）");
    expect(app.shows("id:bench-compile-warnings-body")).toBe(false);

    // Expanding shows problem-relative warning lines.
    await app.press("id:bench-compile-warnings-toggle");
    await app.waitFor("id:bench-compile-warnings-body");
    const expandedTexts = app.texts();
    expect(expandedTexts.some((x) => x.includes("main.cpp:4:9: warning: unused variable"))).toBe(true);
    expect(expandedTexts.some((x) => x.includes("/tmp/practice/cf/1999/A/main.cpp"))).toBe(false);

    // Collapsing hides the body again.
    await app.press("id:bench-compile-warnings-toggle");
    await app.waitUntil(() => !app.shows("id:bench-compile-warnings-body"));

    // Compile error replaces warnings with compile error area.
    await app.press("id:harness-compile-error");
    await app.waitFor("id:bench-compile-error");
    expect(app.shows("id:bench-compile-warnings")).toBe(false);
  });

  test("the stopwatch counts and pauses in place, and the limits edit in place", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    expect(app.texts()).toContain("00:00");
    await app.press("id:harness-tick");
    await app.waitUntil(() => app.texts().includes("00:01"), { timeout: 3000 });

    await app.press("id:bench-limits-trigger");
    await app.waitFor("id:bench-limit-time");
    expect(app.shows("id:bench-limit-memory")).toBe(true);
  });

  test("a contest shows its problems under the title bar with their marks; a lone problem does not", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    expect(app.shows("id:bench-problems")).toBe(false);
    await app.press("id:harness-contest");
    await app.waitFor("id:bench-problems");
    for (const id of ["bench-problem-A", "bench-problem-B", "bench-problem-C", "bench-problem-B-ok", "bench-problem-C-attempted"]) expect(app.shows(`id:${id}`)).toBe(true);
    expect(app.shows("id:bench-problem-A-todo")).toBe(false);
    expect(app.shows("id:bench-problem-A-ok")).toBe(false);
  });

  test("a copy that had to expand every snippet says so under the result line", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    expect(app.shows("id:bench-note")).toBe(false);
    await app.press("id:harness-copied-all");
    await app.waitFor("id:bench-note");
    expect(app.texts()).toContain("已复制。没认全用到了哪些板子，所以展开了全部板子。");
  });

  test("the more menu holds sanitize, all 9 standard checkers, custom checker modal, auto-run and the problem page", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-more");
    await app.press("id:bench-more");
    await app.waitUntil(() => app.texts().includes("打开题目网页"));
    const texts = app.texts();
    expect(texts.some((x) => x.includes("查看展开后的代码"))).toBe(true);
    expect(texts.some((x) => x.includes("越界"))).toBe(true);
    expect(texts.some((x) => x.includes("自动"))).toBe(true);
    for (const checker of ["wcmp", "ncmp", "fcmp", "lcmp", "rcmp4", "rcmp6", "rcmp9", "yesno", "nyesno"]) {
      expect(texts.some((x) => x.includes(`(${checker})`))).toBe(true);
    }
    expect(texts).toContain("自定义评测器…");

    // Selecting Custom checker opens the modal; Reset button reflects whether a custom checker is active.
    await app.press("text:自定义评测器…");
    await app.waitFor("id:bench-custom-checker-modal");
    expect(app.shows("id:bench-custom-checker-input")).toBe(true);
    expect(app.enabled("id:bench-custom-checker-clear")).toBe(false);
    await app.press("id:bench-custom-checker-close");
    await app.waitUntil(() => !app.shows("id:bench-custom-checker-modal"));

    await app.press("id:harness-custom-checker");
    await app.press("id:bench-more");
    await app.waitUntil(() => app.texts().includes("自定义评测器…"));
    await app.press("text:自定义评测器…");
    await app.waitFor("id:bench-custom-checker-modal");
    expect(app.enabled("id:bench-custom-checker-clear")).toBe(true);
    await app.press("id:bench-custom-checker-close");
    await app.waitUntil(() => !app.shows("id:bench-custom-checker-modal"));
  });

  test("previewing expanded code shows lines, snippets and source in a modal", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-mini");
    expect(app.shows("id:bench-bundled-modal")).toBe(false);
    await app.press("id:harness-preview-bundled");
    await app.waitFor("id:bench-bundled-modal");
    const texts = app.texts();
    expect(texts).toContain("展开后的代码");
    expect(texts).toContain("3 行");
    expect(texts).toContain("已展开 dsu");
    expect(texts.some((x) => x.includes("struct DSU"))).toBe(true);
    expect(app.shows("id:bench-bundled-copy")).toBe(true);
    await app.press("id:bench-bundled-close");
    await app.waitUntil(() => !app.shows("id:bench-bundled-modal"));
  });

  test("adding a sample opens a stacked inline editor that cancels cleanly", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-add-sample");
    await app.press("id:bench-add-sample");
    await app.waitFor("id:bench-new-sample-input");
    expect(app.enabled("id:bench-new-sample-save")).toBe(false);
    await app.press("id:bench-new-sample-cancel");
    await app.waitFor("id:bench-add-sample");
  });

  test("bottom status bar icon tracks todo, attempted, and ac states (R5)", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-status");
    // R5: todo draws no icon.
    expect(app.shows("id:bench-status-icon-circle")).toBe(false);
    expect(app.shows("id:bench-status-icon-circleDashed")).toBe(false);
    expect(app.shows("id:bench-status-icon-check")).toBe(false);

    await app.press("id:harness-status-attempted");
    await app.waitFor("id:bench-status-icon-circleDashed");
    expect(app.texts()).toContain("尝试中");

    await app.press("id:harness-status-ac");
    await app.waitFor("id:bench-status-icon-check");
    expect(app.texts()).toContain("已过");
  });

  test("V4: inset panel hugs short content, exposes shell canvas below, keeps bottom bar anchored, and clamps with scroll on overflow", async () => {
    // Tall window: short content should NOT stretch bench-panel to fill the whole stage.
    const app = await open("./practiceBenchHarness.tsx", { width: 420, height: 900, platform: "linux" });
    await app.waitFor("id:bench-panel");

    const mini = app.layout("id:bench-mini")!;
    const stage = app.layout("id:bench-stage")!;
    const panelInitial = app.layout("id:bench-panel")!;
    const barInitial = app.layout("id:bench-bar")!;
    expect(mini).not.toBeNull();
    expect(stage).not.toBeNull();
    expect(panelInitial).not.toBeNull();
    expect(barInitial).not.toBeNull();

    // Panel hugs content and leaves shell canvas exposed below.
    expect(panelInitial.height).toBeGreaterThan(56);
    expect(panelInitial.height).toBeLessThan(stage.height - 50);
    // Bottom bar stays anchored to the bottom of the mini window.
    expect(Math.abs(barInitial.y + barInitial.height - (mini.y + mini.height))).toBeLessThanOrEqual(1);

    // Expanding sample 1 grows the panel; collapsing it shrinks the panel back.
    await app.press("id:bench-sample-01-row");
    await app.waitFor("id:bench-sample-01-expected");
    const panelExpanded = app.layout("id:bench-panel")!;
    expect(panelExpanded.height).toBeGreaterThan(panelInitial.height);
    expect(panelExpanded.height).toBeLessThan(stage.height);
    const barAfterExpand = app.layout("id:bench-bar")!;
    expect(barAfterExpand.y).toBe(barInitial.y);

    await app.press("id:bench-sample-01-row");
    await app.waitUntil(() => !app.shows("id:bench-sample-01-expected"));
    const panelCollapsed = app.layout("id:bench-panel")!;
    expect(panelCollapsed.height).toBeLessThan(panelExpanded.height);

    // Empty samples state hugs its compact empty prompt cleanly without filling the window.
    await app.press("id:harness-no-samples");
    await app.waitFor("id:bench-samples-empty");
    const panelEmpty = app.layout("id:bench-panel")!;
    expect(panelEmpty.height).toBeGreaterThan(56);
    expect(panelEmpty.height).toBeLessThan(panelInitial.height);

    // Opening the inline add-sample editor grows the panel.
    await app.press("id:bench-add-sample");
    await app.waitFor("id:bench-new-sample-input");
    const panelAdding = app.layout("id:bench-panel")!;
    expect(panelAdding.height).toBeGreaterThan(panelEmpty.height);

    // Short window where content exceeds available height: panel clamps to stage and bottom bar stays anchored.
    const shortApp = await open("./practiceBenchHarness.tsx", { width: 420, height: 420, platform: "linux" });
    await shortApp.waitFor("id:bench-panel");
    await shortApp.press("id:bench-sample-01-row");
    await shortApp.waitFor("id:bench-sample-01-expected");
    await shortApp.press("id:bench-add-sample");
    await shortApp.waitFor("id:bench-new-sample-input");

    const shortMini = shortApp.layout("id:bench-mini")!;
    const shortStage = shortApp.layout("id:bench-stage")!;
    const shortPanel = shortApp.layout("id:bench-panel")!;
    const shortBar = shortApp.layout("id:bench-bar")!;
    const shortScroll = shortApp.layout("id:bench-scroll")!;
    expect(Math.abs(shortPanel.height - shortStage.height)).toBeLessThanOrEqual(1);
    expect(shortScroll.height).toBeLessThan(shortPanel.height);
    expect(Math.abs(shortBar.y + shortBar.height - (shortMini.y + shortMini.height))).toBeLessThanOrEqual(1);
  });
});

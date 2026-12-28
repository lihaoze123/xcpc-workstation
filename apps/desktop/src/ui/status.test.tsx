import { describe, expect, open, test } from "nsh/test";
import { languagePref, systemLocale, t } from "./i18n";
import { DEFAULT_ISSUES_TOAST_MS, currentToast, dismissToast, showErrorToast, showToast } from "./Toast";
import { markForPackageStatus, problemStatusModel, problemTypeSummary, type ProblemStatusInput } from "./studio/statusLogic";
import { parseStressResult } from "./studio/readinessLogic";

function input(over: Partial<ProblemStatusInput> = {}): ProblemStatusInput {
  return {
    hasPackage: true,
    running: false,
    compilerMissing: false,
    status: { kind: "unverified", issueCount: 0 },
    failedGates: [],
    warnGates: [],
    compileFailures: [],
    isZh: true,
    ...over,
  };
}

function zh() {
  systemLocale.set("zh-CN");
  languagePref.set("system");
}

const noop = { goSettings: () => {} };

describe("Problem status slot (authoring-ui-refactor §3, §6)", () => {
  test("no compiler is said up front, with a way to Settings → Toolchain", () => {
    zh();
    let went = false;
    const m = problemStatusModel(input({ compilerMissing: true }), { goSettings: () => (went = true) });
    expect(m.mark).toBe("issues");
    expect(m.label).toBe("没有找到 C++ 编译器");
    expect(m.action?.label).toBe("去设置");
    m.action!.run();
    expect(went).toBe(true);
  });

  test("an action error shows the Core's words, never the generic line", () => {
    zh();
    const m = problemStatusModel(
      input({ error: { code: "no_main_solution", error: "题目「a」还没有标程。请在解法中把一份解法设为标程。" } }),
      noop,
    );
    expect(m.mark).toBe("issues");
    expect(m.label).toContain("还没有标程");
    expect(m.label).not.toBe(t("error.generic"));
    expect(m.details).toContain("code: no_main_solution");
  });

  test("a cancelled check is not an error", () => {
    zh();
    const m = problemStatusModel(input({ error: { code: "cancelled", error: "检查已取消。" } }), noop);
    expect(m.mark).toBe("unchecked");
  });

  test("issues list the concrete reasons; warnings only remind", () => {
    zh();
    const m = problemStatusModel(
      input({
        status: { kind: "issues", issueCount: 1 },
        failedGates: [{ id: "validator", title: "校验器与自测", status: "fail", message: "校验器缺少自测用例" }],
        warnGates: [{ id: "solutions", title: "参考解与错解", status: "warn", message: "没有错解" }],
      }),
      noop,
    );
    expect(m.label).toBe("1 处问题");
    expect(m.items.map((i) => i.text)).toEqual(["校验器缺少自测用例"]);
    expect(m.reminders.map((i) => i.text)).toEqual(["没有错解"]);
  });

  test("passed is quiet; running and not-checked use their marks", () => {
    zh();
    expect(problemStatusModel(input({ status: { kind: "ready", issueCount: 0 } }), noop)).toMatchObject({ mark: "passed", label: "已通过", items: [] });
    expect(problemStatusModel(input({ running: true, progress: { done: 2, total: 5 } }), noop).label).toBe("检查中 2/5");
    expect(problemStatusModel(input({ status: { kind: "needs_reverify", issueCount: 0 } }), noop).mark).toBe("unchecked");
    expect(problemStatusModel(input({ hasPackage: false }), noop).mark).toBe("none");
  });

  test("package status maps to the three marks", () => {
    expect(["verified_fresh", "failed", "stale", "unverified", null].map(markForPackageStatus)).toEqual([
      "passed",
      "issues",
      "unchecked",
      "unchecked",
      "none",
    ]);
  });

  test("stress test status uses dedicated stressing labels and parses StressResult", () => {
    zh();
    expect(problemStatusModel(input({ running: true, stressCheck: true, progress: { done: 14, total: 100 } }), noop).label).toBe("对拍验证 14/100");
    expect(problemStatusModel(input({ running: true, stressCheck: true }), noop).label).toBe("对拍验证中");

    const parsed = parseStressResult(
      JSON.stringify({
        problem_id: "stress-p",
        iterations_run: 5,
        found_counterexample: true,
        elapsed_ms: 120,
        failing_solution: "wa",
        verdict: "WA",
        seed: 5,
        saved_test_path: "tests/stress-5.in",
        checker_message: "wrong output",
      }),
    );
    expect(parsed).toMatchObject({
      iterations_run: 5,
      found_counterexample: true,
      failing_solution: "wa",
      verdict: "WA",
      seed: 5,
      saved_test_path: "tests/stress-5.in",
    });
    expect(parseStressResult("not json")).toBeUndefined();
  });
});

describe("题型 summary uses spacing, never `·` (design-system §1.4)", () => {
  test("joins parts with a full-width space", () => {
    systemLocale.set("zh-CN");
    languagePref.set("system");
    const s = problemTypeSummary({ interactive: true, runs: 2, subtaskScore: 100 });
    expect(s).toBe("交互　两轮　子任务 100 分");
    expect(s.includes("·")).toBe(false);
  });

  test("formats functional grader combinations in zh-CN and en without `·`", () => {
    systemLocale.set("zh-CN");
    languagePref.set("system");
    expect(problemTypeSummary({ interactive: false, grader: true, runs: 1, subtaskScore: null })).toBe("函数实现");
    expect(problemTypeSummary({ interactive: true, grader: true, runs: 1, subtaskScore: null })).toBe("函数实现　交互");
    expect(problemTypeSummary({ interactive: true, grader: true, runs: 2, subtaskScore: 100 })).toBe(
      "函数实现　交互　两轮　子任务 100 分",
    );

    languagePref.set("en");
    expect(problemTypeSummary({ interactive: false, grader: true, runs: 1, subtaskScore: null })).toBe("Function");
    expect(problemTypeSummary({ interactive: true, grader: true, runs: 1, subtaskScore: null })).toBe("Function  Interactive");
    expect(problemTypeSummary({ interactive: true, grader: true, runs: 2, subtaskScore: 100 })).toBe(
      "Function  Interactive  2 run(s)  Subtasks 100 pts",
    );
    languagePref.set("system");
  });

  test("sample_grader_compile gate and linked compile failures jump to exact grader/header/solution file", () => {
    zh();
    const opened: string[] = [];
    const m = problemStatusModel(
      input({
        status: { kind: "issues", issueCount: 2 },
        compileFailures: [
          {
            target: "sample_grader",
            source_path: "grader/sample_grader.cpp",
            diagnostics: [{ file: "grader/sample_grader.cpp", severity: "error", message: "undefined reference" }],
          },
          {
            target: "sol:std",
            source_path: "solutions/std.cpp",
            diagnostics: [{ file: "grader/game.h", severity: "error", message: "expected ';'" }],
          },
        ],
        failedGates: [
          {
            id: "sample_grader_compile",
            title: "样例交互库编译",
            status: "fail",
            message: "样例交互库 grader/sample_grader.cpp 与标程 std 联合编译失败：undefined reference",
            file: "grader/sample_grader.cpp",
          },
        ],
      }),
      {
        goSettings: () => {},
        openFile: (rel) => opened.push(rel),
        goForGate: (g) => (g.file ? () => opened.push(g.file!) : undefined),
      },
    );
    // Deduplicates raw sample_grader compile failure when sample_grader_compile gate is present.
    expect(m.items.length).toBe(2);
    expect(m.items[0]!.text).toContain("grader/game.h");
    expect(m.items[1]!.text).toContain("样例交互库");
    m.items[0]!.onGo?.();
    m.items[1]!.onGo?.();
    expect(opened).toEqual(["grader/game.h", "grader/sample_grader.cpp"]);
  });
});

describe("Single-slot Toast (design-system §6.5 tier 3)", () => {
  test("replaces previous toast without stacking and uses tone-specific durations", () => {
    dismissToast();
    expect(currentToast()).toBeUndefined();

    showToast({ tone: "success", text: "比赛检查通过，可以定稿" });
    const first = currentToast();
    expect(first?.tone).toBe("success");
    expect(first?.text).toBe("比赛检查通过，可以定稿");
    expect(first?.durationMs).toBe(3000);

    showToast({ tone: "issues", text: "检查完成：2 题有问题", action: { label: "查看", run: () => {} } });
    const second = currentToast();
    expect(second?.id).not.toBe(first?.id);
    expect(second?.tone).toBe("issues");
    expect(second?.durationMs).toBe(DEFAULT_ISSUES_TOAST_MS);
    expect(second?.durationMs).toBeGreaterThan(4500);
    expect(second?.action?.label).toBe("查看");

    dismissToast();
    expect(currentToast()).toBeUndefined();
  });

  test("showErrorToast translates known Core codes and attaches structured errorDetails", () => {
    const prevLang = languagePref();
    languagePref.set("zh-CN");
    dismissToast();
    try {
      showErrorToast({ ok: false, code: "contest_frozen", error: "contest is frozen" });
      const toast = currentToast();
      expect(toast?.tone).toBe("issues");
      expect(toast?.text).toBe(t("error.contestFrozen"));
      expect(toast?.details).toContain("code: contest_frozen");
      expect(toast?.details).toContain("error: contest is frozen");

      languagePref.set("en");
      showErrorToast({ ok: false, code: "contest_frozen", error: "contest is frozen" });
      const enToast = currentToast();
      expect(enToast?.text).toBe(t("error.contestFrozen"));
      expect(enToast?.details).toContain("code: contest_frozen");
    } finally {
      dismissToast();
      languagePref.set(prevLang);
    }
  });

  test("showErrorToast hides unknown raw English Core/plugin errors behind localized fallback and puts raw text in details", () => {
    const prevLang = languagePref();
    languagePref.set("zh-CN");
    dismissToast();
    try {
      showErrorToast({ ok: false, error: "SQLITE_BUSY: database is locked" });
      expect(currentToast()?.text).toBe(t("error.generic"));
      expect(currentToast()?.details).toBe("error: SQLITE_BUSY: database is locked");

      showErrorToast({ ok: false, error: "disk full (ENOSPC)" }, { fallbackKey: "notes.saveFailed" });
      expect(currentToast()?.text).toBe(t("notes.saveFailed"));
      expect(currentToast()?.details).toBe("error: disk full (ENOSPC)");

      showErrorToast("HTTP_ERROR: unexpected status 503", { plugin: true });
      expect(currentToast()?.text).toBe(t("tools.error.operationFailed"));
      expect(currentToast()?.details).toBe("error: HTTP_ERROR: unexpected status 503");

      showErrorToast("CHECKSUM_MISMATCH: expected sha256 abc", { plugin: true });
      expect(currentToast()?.text).toBe(t("tools.error.packageChecksumMismatchInstallCancelled"));
      expect(currentToast()?.details).toContain("CHECKSUM_MISMATCH");

      showErrorToast(new Error("ECONNREFUSED 127.0.0.1:9999"), { context: "同步" });
      expect(currentToast()?.text).toBe(t("error.contextJoin", { context: "同步", message: t("error.generic") }));
      expect(currentToast()?.details).toContain("同步");
      expect(currentToast()?.details).toContain("error: ECONNREFUSED 127.0.0.1:9999");
    } finally {
      dismissToast();
      languagePref.set(prevLang);
    }
  });

  test("ToastHost renders Copy Details alongside primary action, copies details, and supports quiet dismiss", async () => {
    const prevLang = languagePref();
    languagePref.set("zh-CN");
    try {
      const app = await open("./toastTestHarness.tsx", {
        width: 640,
        height: 320,
        platform: "linux",
      });

      // 1. Known Core code shows localized text, Copy Details, and quiet dismiss button
      await app.press("id:trigger-known-code");
      await app.waitFor("id:app-toast");
      await app.waitFor("id:app-toast-copy-details");
      await app.waitFor("id:app-toast-dismiss");
      expect(app.texts()).toContain(t("error.contestFrozen"));
      expect(app.texts()).toContain(t("common.copyDetails"));

      // Clicking Copy Details transitions to Copied
      await app.press("id:app-toast-copy-details");
      await app.waitUntil(() => app.texts().includes(t("common.copied")));

      // Clicking quiet dismiss closes the toast
      await app.press("id:app-toast-dismiss");
      await app.waitUntil(() => !app.texts().includes(t("error.contestFrozen")));

      // 2. Primary recovery action renders alongside Copy Details and invokes action
      await app.press("id:trigger-raw-with-action");
      await app.waitFor("id:app-toast-action");
      await app.waitFor("id:app-toast-copy-details");
      expect(app.texts()).toContain(t("snippets.verify.goSettings"));
      expect(app.texts()).toContain(t("common.copyDetails"));

      await app.press("id:app-toast-action");
      await app.waitUntil(() => app.texts().includes("action:1"));

      // 3. Unknown English plugin error shows localized fallback, not raw HTTP_ERROR string
      await app.press("id:trigger-unknown-english");
      await app.waitFor("id:app-toast");
      expect(app.texts()).toContain(t("tools.exportFailed"));
      expect(app.texts().join(" ")).not.toContain("unexpected status 503");
    } finally {
      dismissToast();
      languagePref.set(prevLang);
    }
  });
});

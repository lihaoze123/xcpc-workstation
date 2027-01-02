import { expect, test } from "nsh/test";
import type {
  ContestAuditReportJs,
  ExternalSubmissionResultJs,
  ProblemAuditRowJs,
} from "xcpc-workstation/native";
import { languagePref, systemLocale } from "./i18n";
import { idsToCheck, inferAdoptExpect } from "./studio/readinessLogic";
import { contestStatusModel, markForAuditRow } from "./studio/statusLogic";

function makeRow(overrides: Partial<ProblemAuditRowJs>): ProblemAuditRowJs {
  return {
    label: "A",
    problemId: "prob-a",
    title: "Problem A",
    verificationStatus: "fresh",
    interactive: false,
    hasSubtasks: false,
    testCount: 10,
    maxTestFileBytes: 1024,
    totalTestDataBytes: 8192,
    independentAcCount: 1,
    wrongSolutionCount: 1,
    validatorSelfTest: "passed",
    checkerSelfTest: "not_applicable",
    sanitizerStatus: "not_run",
    sanitizerFindingsCount: 0,
    lintErrorCount: 0,
    lintWarningCount: 0,
    riskFlags: [],
    ...overrides,
  };
}

function makeReport(problems: ProblemAuditRowJs[]): ContestAuditReportJs {
  return {
    contestId: "c",
    contestTitle: "C",
    frozen: false,
    auditedAtEpochSecs: 0,
    summary: {
      totalProblems: problems.length,
      freshCount: 0,
      staleCount: 0,
      failedCount: 0,
      unbuiltCount: 0,
      statementOnlyCount: 0,
      sanitizerPassedCount: 0,
      sanitizerFailedCount: 0,
      sanitizerNotRunCount: 0,
      errorRiskCount: 0,
      warningRiskCount: 0,
      readyForFreeze: false,
    },
    problems,
    policyResult: {
      failOn: "none",
      passed: true,
      violations: [],
    },
    riskFlags: [],
    nextSteps: [],
  };
}

const zh = () => {
  systemLocale.set("zh-CN");
  languagePref.set("system");
};
const noActions = { goProblem: () => {}, goSettings: () => {} };

test("outline marks follow the three states (§3.1)", () => {
  expect(markForAuditRow(makeRow({}))).toBe("passed");
  expect(markForAuditRow(makeRow({ verificationStatus: "stale" }))).toBe("unchecked");
  expect(markForAuditRow(makeRow({ verificationStatus: "unbuilt" }))).toBe("unchecked");
  expect(markForAuditRow(makeRow({ verificationStatus: "failed" }))).toBe("issues");
  expect(markForAuditRow(makeRow({ verificationStatus: "statement_only" }))).toBe("none");
  expect(
    markForAuditRow(makeRow({ riskFlags: [{ level: "error", code: "lint_errors", message: "x" }] })),
  ).toBe("issues");
  // 「还没检查」 is not an issue.
  expect(
    markForAuditRow(
      makeRow({ verificationStatus: "unbuilt", riskFlags: [{ level: "error", code: "package_unverified", message: "x" }] }),
    ),
  ).toBe("unchecked");
});

test("「检查」 runs unchecked and failing problems; 全部重新检查 runs all", () => {
  const report = makeReport([
    makeRow({ problemId: "a" }),
    makeRow({ problemId: "b", verificationStatus: "stale" }),
    makeRow({ problemId: "c", verificationStatus: "failed" }),
    makeRow({ problemId: "d", verificationStatus: "statement_only" }),
  ]);
  expect(idsToCheck(report, false)).toEqual(["b", "c"]);
  expect(idsToCheck(report, true)).toEqual(["a", "b", "c"]);
  expect(idsToCheck(undefined, true)).toEqual([]);
});

test("contest status slot: issues first, then not checked, else 可以定稿", () => {
  zh();
  const issues = contestStatusModel(
    {
      report: makeReport([
        makeRow({
          label: "B",
          problemId: "b",
          title: "区间求和",
          verificationStatus: "failed",
          riskFlags: [{ level: "error", code: "package_failed", message: "题目 B（b）有问题：校验器缺少自测用例" }],
        }),
        makeRow({ label: "C", problemId: "c", verificationStatus: "unbuilt" }),
      ]),
      compilerMissing: false,
      tester: new Map(),
    },
    noActions,
  );
  expect(issues.mark).toBe("issues");
  expect(issues.label).toBe("1 题有问题");
  expect(issues.items[0].text).toBe("校验器缺少自测用例");
  expect(issues.items[0].where).toBe("B　区间求和");

  const unchecked = contestStatusModel(
    { report: makeReport([makeRow({ verificationStatus: "stale" })]), compilerMissing: false, tester: new Map() },
    noActions,
  );
  expect(unchecked).toMatchObject({ mark: "unchecked", label: "1 题未检查" });

  const ready = contestStatusModel({ report: makeReport([makeRow({})]), compilerMissing: false, tester: new Map() }, noActions);
  expect(ready).toMatchObject({ mark: "passed", label: "可以定稿" });

  const running = contestStatusModel(
    { report: makeReport([makeRow({})]), running: { done: 2, total: 4 }, compilerMissing: false, tester: new Map() },
    noActions,
  );
  expect(running).toMatchObject({ mark: "running", label: "检查中 2/4" });
});

test("tester code that does not pass is summarized per tester", () => {
  zh();
  const sub = (tester: string, verdict: string): ExternalSubmissionResultJs => ({
    tester,
    problemId: "b",
    filePath: `/t/${tester}/B.cpp`,
    fileName: "B.cpp",
    verdict,
    passedTests: 0,
    totalTests: 1,
    maxTimeMs: 1,
    maxMemoryKib: 1,
  });
  const m = contestStatusModel(
    {
      report: makeReport([makeRow({ label: "B", problemId: "b" })]),
      compilerMissing: false,
      tester: new Map([["b", [sub("alice", "WA"), sub("bob", "AC")]]]),
    },
    noActions,
  );
  expect(m.reminders.map((r) => r.text)).toEqual(["alice 有 1 题未通过（B）"]);
});

test("inferAdoptExpect maps standard verdicts and falls back to AC", () => {
  expect(inferAdoptExpect("WA")).toEqual(["WA"]);
  expect(inferAdoptExpect(" tle ")).toEqual(["TLE"]);
  expect(inferAdoptExpect("ILE")).toEqual(["AC"]);
});

test("markForAuditRow respects failOn warning policy threshold", () => {
  const warningRow = makeRow({
    riskFlags: [{ level: "warning", code: "tight_margin", message: "AC/TLE 间隔偏小" }],
  });
  expect(markForAuditRow(warningRow)).toBe("passed");
  expect(markForAuditRow(warningRow, "none")).toBe("passed");
  expect(markForAuditRow(warningRow, "error")).toBe("passed");
  expect(markForAuditRow(warningRow, "warning")).toBe("issues");
});

test("contestStatusModel gates readiness on policyResult across none, error, and warning policies", () => {
  const en = () => {
    systemLocale.set("en");
    languagePref.set("system");
  };

  const warningRow = makeRow({
    label: "A",
    problemId: "prob-a",
    title: "Range Sum",
    riskFlags: [{ level: "warning", code: "tight_margin", message: "题目 A（prob-a）有问题：AC/TLE 间隔偏小" }],
  });

  // failOn = "none" with passed policy keeps warnings in reminders and reports ready.
  zh();
  const noneReport = makeReport([warningRow]);
  noneReport.summary.readyForFreeze = true;
  noneReport.policyResult = { failOn: "none", passed: true, violations: [] };
  const noneModel = contestStatusModel({ report: noneReport, compilerMissing: false, tester: new Map() }, noActions);
  expect(noneModel.mark).toBe("passed");
  expect(noneModel.label).toBe("可以定稿");
  expect(noneModel.items).toHaveLength(0);
  expect(noneModel.reminders).toHaveLength(1);

  // failOn = "warning" with failed policy elevates warnings into navigable items and blocks ready.
  const warnReport = makeReport([warningRow]);
  warnReport.summary.readyForFreeze = true;
  warnReport.policyResult = { failOn: "warning", passed: false, violations: ["A: tight_margin"] };
  const navigated: string[] = [];
  const warnModelZh = contestStatusModel(
    { report: warnReport, compilerMissing: false, tester: new Map() },
    { goProblem: (id) => navigated.push(id), goSettings: () => {} },
  );
  expect(warnModelZh.mark).toBe("issues");
  expect(warnModelZh.label).toBe("1 题有问题");
  expect(warnModelZh.reminders).toHaveLength(0);
  expect(warnModelZh.items).toHaveLength(1);
  expect(warnModelZh.items[0].where).toBe("A　Range Sum");
  warnModelZh.items[0].onGo?.();
  expect(navigated).toEqual(["prob-a"]);

  en();
  const warnModelEn = contestStatusModel({ report: warnReport, compilerMissing: false, tester: new Map() }, noActions);
  expect(warnModelEn.mark).toBe("issues");
  expect(warnModelEn.label).toBe("1 with issues");

  // policyResult.passed === false with no per-problem items maps policy violations and blocks ready.
  const policyOnlyReport = makeReport([makeRow({})]);
  policyOnlyReport.summary.readyForFreeze = true;
  policyOnlyReport.policyResult = {
    failOn: "error",
    passed: false,
    violations: ["Contest policy requires at least 2 problems"],
  };
  const policyEn = contestStatusModel(
    { report: policyOnlyReport, compilerMissing: false, tester: new Map() },
    noActions,
  );
  expect(policyEn.mark).toBe("issues");
  expect(policyEn.label).toBe("Blocked by error policy");
  expect(policyEn.items.map((it) => it.text)).toEqual(["Contest policy requires at least 2 problems"]);

  zh();
  const policyZh = contestStatusModel(
    { report: policyOnlyReport, compilerMissing: false, tester: new Map() },
    noActions,
  );
  expect(policyZh.mark).toBe("issues");
  expect(policyZh.label).toBe("未通过错误级策略检查");
  expect(policyZh.items.map((it) => it.text)).toEqual(["Contest policy requires at least 2 problems"]);
});

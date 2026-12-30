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

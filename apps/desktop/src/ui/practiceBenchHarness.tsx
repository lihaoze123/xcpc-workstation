// Headless harness for `practice.test.tsx` (Phase 11C practice window): seeds the shared state
// with a fixed problem and run report, so rendering and interactions never touch a compiler.

import { mount, Text, View } from "nsh";
import { languagePref } from "./i18n";
import {
  benchBundlePreview,
  benchBundlePreviewError,
  benchBundlePreviewLoading,
  benchBundlePreviewOpen,
  benchContext,
  benchDetail,
  benchError,
  benchBusy,
  benchNote,
  benchProgress,
  benchReport,
  benchStatuses,
  startStopwatch,
  pauseStopwatch,
  type BenchDetail,
  type RunReport,
} from "./practice/benchStore";
import { BenchMiniContent, benchVerdict } from "./practice/miniWindow";
import { setAppearanceMode } from "./theme";
import { SPACE } from "./tokens";
import { ToastHost } from "./Toast";

languagePref.set("zh-CN");

const detail: BenchDetail = {
  dir: "/tmp/practice/cf/1999/A",
  relPath: "cf/1999/A",
  group: "cf",
  meta: {
    title: "Two Sums",
    url: "https://codeforces.com/contest/1999/problem/A",
    platform: "codeforces",
    contest: "1999",
    index: "A",
    problemKey: "codeforces:1999A",
    timeLimitMs: 2000,
    memoryLimitMb: 256,
    checker: "wcmp",
    elapsedSeconds: 125,
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
  },
  sampleCount: 2,
  sourceFile: "main.cpp",
  hasMainCpp: true,
  mainCppCreated: false,
  hasStress: false,
  logKey: "codeforces:1999a",
  samples: [
    { name: "01", input: "1 2\n", expected: "3\n" },
    { name: "02", input: "2 2\n", expected: "4\n" },
  ],
  source: { text: "int main(){}\n", hash: "x" },
  hasBrute: false,
  hasGen: false,
  siblings: [],
};

const mockCompiler = {
  name: "g++",
  kind: "gpp",
  path: "/usr/bin/g++",
  version: "g++ 13.2.0",
  supportsSanitizer: true,
};

const report: RunReport = {
  sourceFile: "main.cpp",
  compiler: mockCompiler,
  std: "c++20",
  defineLocal: true,
  sanitize: false,
  checker: "wcmp",
  ok: false,
  verdict: "WA",
  compileCacheHit: false,
  pchHit: false,
  compileTimeMs: 42,
  compileStderr: "",
  totalCases: 2,
  passedCases: 1,
  maxCpuTimeMs: 18,
  maxMemoryKib: 3200,
  cases: [
    {
      index: 0,
      name: "01",
      verdict: "AC",
      cpuTimeMs: 15,
      wallTimeMs: 16,
      peakMemoryKib: 3100,
      input: "1 2\n",
      expected: "3\n",
      stdout: "3\n",
      stderr: "",
      checkerMessage: "",
      diff: [],
    },
    {
      index: 1,
      name: "02",
      verdict: "WA",
      cpuTimeMs: 18,
      wallTimeMs: 19,
      peakMemoryKib: 3200,
      input: "2 2\n",
      expected: "4\n",
      stdout: "5\n",
      stderr: "dbg: a=2\ndbg: b=2\n",
      checkerMessage: "expected 4, found 5",
      diff: [{ kind: "changed", expectedLine: 1, actualLine: 1, expected: "4", actual: "5" }],
    },
  ],
};

benchDetail.set(detail);
benchReport.set(report);
benchContext.set({ key: "codeforces:1999a", upsolve: true });
benchStatuses.set(new Map([["codeforces:1999a", "todo"]]));

export default function PracticeBenchHarness() {
  return (
    <View style={{ flex: 1 }} class="bg-card">
      <View style={{ flexDirection: "row", flexWrap: "wrap", columnGap: SPACE[6] }}>
      <Text testID="harness-verdict">{benchVerdict()}</Text>
      <View testID="harness-no-compiler" onPress={() => benchError.set({ text: "没有找到 C++ 编译器（g++ 或 clang++）。请安装后重试。", code: "no_compiler", run: true })}>
        <Text>no compiler</Text>
      </View>
      <View testID="harness-copied-all" onPress={() => benchNote.set("已复制。没认全用到了哪些板子，所以展开了全部板子。")}>
        <Text>copied all</Text>
      </View>
      <View testID="harness-status-attempted" onPress={() => benchStatuses.set(new Map([["codeforces:1999a", "attempted"]]))}>
        <Text>status attempted</Text>
      </View>
      <View testID="harness-status-ac" onPress={() => benchStatuses.set(new Map([["codeforces:1999a", "ac"]]))}>
        <Text>status ac</Text>
      </View>
      <View
        testID="harness-preview-bundled"
        onPress={() => {
          benchBundlePreviewLoading.set(false);
          benchBundlePreviewError.set(undefined);
          benchBundlePreview.set({
            code: "#include <bits/stdc++.h>\nstruct DSU { int n; };\nint main() { DSU d{3}; }\n",
            allSnippets: false,
            snippets: ["dsu"],
          });
          benchBundlePreviewOpen.set(true);
        }}
      >
        <Text>preview bundled</Text>
      </View>
      <View
        testID="harness-contest"
        onPress={() => {
          const d = benchDetail();
          if (!d) return;
          benchStatuses.set(new Map([["codeforces:1999a", "todo"], ["codeforces:1999b", "ac"], ["codeforces:1999c", "attempted"]]));
          benchDetail.set({
            ...d,
            siblings: ["A", "B", "C"].map((index) => ({ dir: `/tmp/practice/cf/1999/${index}`, index, title: `Problem ${index}`, logKey: `codeforces:1999${index.toLowerCase()}` })),
          });
        }}
      >
        <Text>contest</Text>
      </View>
      <View testID="harness-dark" onPress={() => setAppearanceMode("dark")}>
        <Text>dark</Text>
      </View>
      <View
        testID="harness-judge"
        onPress={() => {
          // A whole judge, slowed down: progress 0 → 1 → 2, then a fresh passing report.
          benchBusy.set("run");
          benchProgress.set(0);
          setTimeout(() => benchProgress.set(1), 400);
          setTimeout(() => benchProgress.set(2), 800);
          setTimeout(() => {
            benchReport.set({ ...report, ok: true, verdict: "AC", passedCases: 2, cases: report.cases.map((c) => ({ ...c, verdict: "AC", stdout: c.expected ?? "" })) });
            benchBusy.set(undefined);
            benchProgress.set(0);
          }, 1100);
        }}
      >
        <Text>judge</Text>
      </View>
      <View testID="harness-no-report" onPress={() => benchReport.set(undefined)}>
        <Text>no report</Text>
      </View>
      <View
        testID="harness-compile-error"
        onPress={() =>
          benchReport.set({
            ...report,
            verdict: "CE",
            passedCases: 0,
            cases: [],
            compileError: {
              target: "main",
              sourcePath: "main.cpp",
              stderr: "main.cpp: In function 'int main()':\nmain.cpp:12:5: error: expected ';' before '}' token\n",
              diagnostics: [],
            },
          })
        }
      >
        <Text>compile error</Text>
      </View>
      <View
        testID="harness-runtime-error"
        onPress={() =>
          benchReport.set({
            ...report,
            verdict: "RE",
            cases: [report.cases[0], { ...report.cases[1], verdict: "RE", stdout: "", stderr: "Segmentation fault\n", diff: [] }],
          })
        }
      >
        <Text>runtime error</Text>
      </View>
      <View
        testID="harness-running"
        onPress={() => {
          benchBusy.set("run");
          benchProgress.set(1);
        }}
      >
        <Text>running</Text>
      </View>
      <View
        testID="harness-no-samples"
        onPress={() => {
          const d = benchDetail();
          if (!d) return;
          benchReport.set(undefined);
          benchDetail.set({ ...d, samples: [], sampleCount: 0 });
        }}
      >
        <Text>no samples</Text>
      </View>
      <View
        testID="harness-compile-only-ok"
        onPress={() => {
          const d = benchDetail();
          if (!d) return;
          benchDetail.set({ ...d, samples: [], sampleCount: 0 });
          benchReport.set({
            sourceFile: "main.cpp",
            compiler: mockCompiler,
            std: "c++20",
            defineLocal: true,
            sanitize: false,
            checker: "wcmp",
            ok: true,
            verdict: "NO_EXPECTED",
            compileCacheHit: false,
            pchHit: false,
            compileTimeMs: 12,
            compileStderr: "",
            totalCases: 0,
            passedCases: 0,
            maxCpuTimeMs: 0,
            maxMemoryKib: 0,
            cases: [],
          });
        }}
      >
        <Text>compile only ok</Text>
      </View>
      <View
        testID="harness-compile-warnings"
        onPress={() =>
          benchReport.set({
            ...report,
            ok: true,
            verdict: "AC",
            passedCases: 2,
            compileError: null,
            compileStderr:
              "/tmp/practice/cf/1999/A/main.cpp:4:9: warning: unused variable 'x' [-Wunused-variable]\n/tmp/practice/cf/1999/A/main.cpp:6:5: warning: comparison of integer expressions [-Wsign-compare]\n",
            cases: report.cases.map((c) => ({ ...c, verdict: "AC", stdout: c.expected ?? "" })),
          })
        }
      >
        <Text>compile warnings</Text>
      </View>
      <View
        testID="harness-custom-checker"
        onPress={() => {
          const d = benchDetail();
          if (!d) return;
          benchDetail.set({ ...d, meta: { ...d.meta, checker: "checker.cpp" } });
        }}
      >
        <Text>custom checker</Text>
      </View>
      <View
        testID="harness-tick"
        onPress={() => {
          startStopwatch();
          setTimeout(pauseStopwatch, 1100);
        }}
      >
        <Text>tick</Text>
      </View>
      </View>
      <View style={{ flex: 1, width: 360 }}>
        <BenchMiniContent />
      </View>
      <ToastHost />
    </View>
  );
}

mount(PracticeBenchHarness);

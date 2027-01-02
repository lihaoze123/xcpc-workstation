// Headless test harness for `grader.test.tsx` (mounted via `open()` from `nsh/test`).
// Mounts the real `BuildConsole` backed by an in-memory virtual grader filesystem on `preview`.

import "../theme";
import { mount, signal, View } from "nsh";
import type {
  ActionResult,
  PackageBuildStatusJs,
  PackageCreateResultJs,
  PackageFileContentJs,
  PackageInitResultJs,
  PackageInspectionResultJs,
  SanitizerReportResultJs,
  SavePackageFileResultJs,
} from "xcpc-workstation/native";
import { languagePref, systemLocale } from "../i18n";
import { preview } from "../store/bridge";
import { BuildConsole } from "./BuildConsole";
import type { PackageInspectionData } from "./buildLogic";

systemLocale.set("zh-CN");
languagePref.set("system");

interface VirtualState {
  grader: string | null;
  sampleGrader: string | null;
  headers: string[];
  contents: Record<string, string>;
  withSampleGraderError: boolean;
}

const vstate: VirtualState = {
  grader: null,
  sampleGrader: null,
  headers: [],
  contents: {
    "validator.cpp": "// validator\n",
    "solutions/std.cpp": "// std\n",
  },
  withSampleGraderError: false,
};

function buildInspectionResult(): PackageInspectionResultJs {
  const sortedHeaders = [...vstate.headers].sort();
  const data: PackageInspectionData = {
    problem_id: "guess",
    has_package: true,
    package_hash: "hash-1",
    freshness: { status: vstate.withSampleGraderError ? "failed" : "unverified" },
    checker: "wcmp",
    interactive: false,
    grader: vstate.grader,
    sample_grader: vstate.sampleGrader,
    grader_headers: sortedHeaders,
    runs: 1,
    files: {
      validator: "validator.cpp",
      grader: vstate.grader,
      sample_grader: vstate.sampleGrader,
      grader_headers: sortedHeaders,
      solutions: ["std.cpp"],
      generators: [],
      samples: [],
      hand_tests: [],
      validator_self_tests_valid: ["01.in"],
      validator_self_tests_invalid: ["01.in"],
      self_test_files: [],
    },
    solutions: [{ name: "std", source_rel: "solutions/std.cpp", is_main: true, expected: ["AC"] }],
    expanded_tests: [],
    gates: vstate.withSampleGraderError
      ? [
          {
            id: "sample_grader_compile",
            title: "样例交互库编译",
            status: "fail",
            message: "样例交互库 grader/sample_grader.cpp 与标程 std 联合编译失败：undefined reference",
            file: "grader/sample_grader.cpp",
          },
        ]
      : [],
    last_report: vstate.withSampleGraderError
      ? {
          problem_id: "guess",
          package_hash: "hash-1",
          mode: "verify",
          verified: false,
          ok: false,
          subset: false,
          built_at_epoch_secs: 100,
          checker: "wcmp",
          grader: vstate.grader,
          sample_grader: vstate.sampleGrader,
          grader_headers: sortedHeaders,
          compile_failures: [
            {
              target: "sample_grader",
              source_path: "grader/sample_grader.cpp",
              stderr: "grader/sample_grader.cpp:10: error: undefined reference",
              diagnostics: [
                {
                  file: "grader/sample_grader.cpp",
                  line: 10,
                  column: 1,
                  severity: "error",
                  message: "undefined reference",
                },
              ],
            },
          ],
          gates: [
            {
              id: "sample_grader_compile",
              title: "样例交互库编译",
              status: "fail",
              message: "样例交互库 grader/sample_grader.cpp 与标程 std 联合编译失败：undefined reference",
              file: "grader/sample_grader.cpp",
            },
          ],
          safety_margin: {
            max_input_bytes: 0,
            time_limit_ms: 1000,
            memory_limit_kib: 262144,
            std_max_time_ms: 0,
            std_time_ratio: 0,
            std_max_memory_kib: 0,
          },
        }
      : null,
  };
  return {
    ok: true,
    hasPackage: true,
    freshnessStatus: data.freshness.status,
    inspectionJson: JSON.stringify(data),
  };
}

const inspectionSig = signal<PackageInspectionResultJs>(buildInspectionResult());

function refresh() {
  inspectionSig.set(buildInspectionResult());
}

// Stub native `preview` methods for isolated headless UI testing.
const p = preview as unknown as Record<string, unknown>;
p.packageBuildStatus = (): PackageBuildStatusJs => ({
  seq: 0,
  running: false,
  slug: "",
  mode: "verify",
  cancelled: false,
  phase: "",
  detail: "",
  completed: 0,
  total: 0,
});
p.loadSanitizerReport = (): SanitizerReportResultJs => ({ ok: false });
p.enableGraderMode = (): PackageInitResultJs => {
  vstate.grader = "grader/grader.cpp";
  if (!vstate.headers.includes("grader/guess.h")) {
    vstate.headers.push("grader/guess.h");
  }
  vstate.contents["grader/grader.cpp"] = "#include \"guess.h\"\nint main() { return 0; }\n";
  vstate.contents["grader/guess.h"] = "#pragma once\nint solve(int n);\n";
  return {
    ok: true,
    createdFiles: ["grader/grader.cpp", "grader/guess.h"],
    skippedFiles: [],
    updatedProblemToml: false,
  };
};
p.deleteGraderDir = (): ActionResult => {
  vstate.grader = null;
  vstate.sampleGrader = null;
  vstate.headers = [];
  vstate.withSampleGraderError = false;
  for (const k of Object.keys(vstate.contents)) {
    if (k.startsWith("grader/")) delete vstate.contents[k];
  }
  return { ok: true, referencingContests: [] };
};
p.createPackageSource = (_slug: string, kind: string, name: string): PackageCreateResultJs => {
  if (kind === "sample_grader") {
    vstate.sampleGrader = "grader/sample_grader.cpp";
    vstate.contents["grader/sample_grader.cpp"] = "#include \"guess.h\"\nint main() { return 0; }\n";
    return { ok: true, relPath: "grader/sample_grader.cpp" };
  }
  if (kind === "grader_header") {
    const fname = name.endsWith(".h") || name.endsWith(".hpp") ? name : `${name}.h`;
    const rel = `grader/${fname}`;
    if (!vstate.headers.includes(rel)) vstate.headers.push(rel);
    vstate.contents[rel] = "#pragma once\n";
    return { ok: true, relPath: rel };
  }
  return { ok: false, relPath: "", error: "unsupported" };
};
p.renameGraderHeader = (_slug: string, oldRel: string, newName: string): PackageCreateResultJs => {
  const fname = newName.endsWith(".h") || newName.endsWith(".hpp") ? newName : `${newName}.h`;
  const newRel = `grader/${fname}`;
  vstate.headers = vstate.headers.map((h) => (h === oldRel ? newRel : h));
  vstate.contents[newRel] = vstate.contents[oldRel] ?? "#pragma once\n";
  delete vstate.contents[oldRel];
  return { ok: true, relPath: newRel };
};
p.deletePackageSource = (_slug: string, rel: string): ActionResult => {
  if (rel === vstate.sampleGrader) {
    vstate.sampleGrader = null;
    vstate.withSampleGraderError = false;
  } else {
    vstate.headers = vstate.headers.filter((h) => h !== rel);
  }
  delete vstate.contents[rel];
  return { ok: true, referencingContests: [] };
};
p.readPackageFile = (_slug: string, rel: string): PackageFileContentJs => {
  const text = vstate.contents[rel];
  if (text === undefined) {
    return { ok: false, content: "", contentHash: "", sizeBytes: 0, tooLarge: false, error: "missing" };
  }
  return { ok: true, content: text, contentHash: "h1", sizeBytes: text.length, tooLarge: false };
};
p.savePackageFile = (_slug: string, rel: string, content: string): SavePackageFileResultJs => {
  vstate.contents[rel] = content;
  return { ok: true, conflict: false, contentHash: "h2" };
};

function Harness() {
  return (
    <View style={{ flex: 1 }}>
      {/* Hidden trigger to inject a sample_grader_compile failure for jump-to-file testing */}
      <View
        testID="inject-sample-grader-error"
        style={{ height: 1, width: 1 }}
        onPress={() => {
          vstate.withSampleGraderError = true;
          refresh();
        }}
      />
      <BuildConsole
        problemId="guess"
        readOnly={false}
        inspectionResult={inspectionSig()}
        onRefreshPackage={refresh}
      />
    </View>
  );
}

mount(() => <Harness />);

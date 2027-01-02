// Reactive NSH state store and IPC orchestration for BuildConsole.
// Keeps cleanup() registration bound to the calling BuildConsole component owner scope.

import { batch, cleanup, computed, effect, signal, untracked, type ViewRef } from "nsh";
import type {
  ExternalProblemReportJs,
  ExternalSubmissionResultJs,
  PackageBuildStatusJs,
  PackageInspectionResultJs,
  SanitizerReportJs,
  TestCasePreviewJs,
} from "xcpc-workstation/native";
import type { UiError } from "../../errors";
import { locale, t } from "../../i18n";
import { createTransientFlag } from "../../kit";
import { preview } from "../../store/bridge";
import { goSettings } from "../../store/navigation";
import { compilerMissing, ensureToolchainLoaded } from "../../store/plugins";
import { onExternalChange } from "../../store/workspace";
import { showToast } from "../../Toast";
import { traceSpan } from "../../trace";
import {
  formatScoreExpect,
  formatScoreValue,
  groupMatrixRowsBySubtask,
  groupTestRows,
  hasGraderEnabled,
  listGraderFileTabs,
  matrixCellKey,
  mergeLiveMatrixCells,
  nextActionForCheck,
  partitionGates,
  resolveEffectiveSafetyMargin,
  resolveSingleStatusBadge,
  resolveSolutionHeaderSpecs,
  type BuildReportData,
  type MatrixCellData,
  type PackageAttachmentData,
  type PackageGeneratorInfoData,
  type PackageInspectionData,
  type SafetyMarginData,
  type SolutionHeaderSpec,
  type SolutionSummaryData,
  type SubtaskSummaryData,
  type TestSummaryData,
} from "../buildLogic";
import { testerResults } from "../contestCheck";
import { createMatrixCellStore } from "../matrixStore";
import type { PendingDeleteTarget } from "../PackageModals";
import { inferAdoptExpect, parseStressResult, type StressResultData } from "../readinessLogic";
import { judgeModeOf, problemStatusModel, problemTypeSummary, type JudgeMode, type SubmissionMode } from "../statusLogic";
import type { StatusModel } from "../StatusSlot";

export interface BuildConsoleController {
  triggerPrimaryRun(): void;
  closePopovers(): boolean;
  startRun(mode: "debug" | "verify" | "sanitize"): void;
}

export interface StressLaunchOptions {
  generator: string;
  args: string;
  solutions: string[];
  maxIter: number;
  timeoutSecs: number;
}

export interface ToolbarCtrl {
  statusModel(): StatusModel;
  statusOpen(): boolean;
  setStatusOpen(open: boolean): void;
  selectionCount(): number;
  clearSelection(): void;
  running(): boolean;
  runningExternal(): boolean;
  quickRunDone(): boolean;
  startRun(mode: "debug" | "verify" | "sanitize"): void;
  stressPopoverOpen(): boolean;
  setStressPopoverOpen(open: boolean): void;
  availableGenerators(): string[];
  nonMainSolutions(): string[];
  startStress(opts: StressLaunchOptions): void;
  pickAndRunExternal(): void;
  cancelRun(): void;
}

export type TreeSelection =
  | { kind: "problemType" }
  | { kind: "results" }
  | { kind: "sanitizer" }
  | { kind: "stress" }
  | { kind: "external" }
  | { kind: "testGroup"; groupId: string; testIndex: number }
  | { kind: "selfTests"; relPath?: string }
  | { kind: "validator" }
  | { kind: "interactor" }
  | { kind: "grader"; activeFile?: string }
  | { kind: "checker" }
  | { kind: "subtasks" }
  | { kind: "attachments" }
  | { kind: "generator"; file: string }
  | { kind: "solution"; name: string };

export type TestPaneTab = "input" | "sample_ans" | "std_out";

export const COL_TEST_W = 200;

export interface BuildConsoleProps {
  problemId: string;
  /** Inside a contest: check under its overridden limits and show its tester code. */
  contestId?: string;
  readOnly: boolean;
  inspectionResult: PackageInspectionResultJs | undefined;
  /** Right inset reserved when Studio's Inspector drawer is open (0 when closed or narrow overlay). */
  inspectorInset?: number;
  onInitPackage?: () => void;
  /** `afterBuild`: a check just finished; nothing but the package and its status changed. */
  onRefreshPackage: (opts?: { afterBuild?: boolean }) => void;
  onSwitchToStatement?: () => void;
  onCollapseInspector?: () => void;
  controller?: (c: BuildConsoleController | undefined) => void;
}

export function createBuildConsoleState(props: BuildConsoleProps) {
  const isZh = () => locale() === "zh-CN";
  ensureToolchainLoaded();

  // ── Core live state (P0-2 Single State Model) ──────────────────────────────
  const selection = signal<TreeSelection>({ kind: "results" });
  const onlyAnomalyRows = signal(false);
  const statusOpen = signal(false);
  const filterSolutions = signal<string[]>([]);
  const filterTests = signal<string[]>([]);

  const selectedCell = signal<{ testIndex: number; solution: string } | undefined>(undefined);
  const testPaneTab = signal<TestPaneTab>("input");
  const testPreview = signal<TestCasePreviewJs | undefined>(undefined);
  const fileRefreshKey = signal(0);

  // Preserved full-run snapshots so subset runs never wipe untouched column summaries or footer metrics (P1-5)
  const lastFullSummaries = signal<Map<string, SolutionSummaryData>>(new Map());
  const lastFullMargin = signal<SafetyMarginData | undefined>(undefined);

  // Inline generator batch editor state (P1-4) + Tier 2/3 transient flags (§6.5)
  const batchEditRuleIdx = signal<number | undefined>(undefined);
  const batchEditGen = signal("");
  const batchEditArgs = signal("");
  const batchEditRepeat = signal("1");
  const batchEditTag = signal("");
  const batchSaved = createTransientFlag(1500);
  const quickRunDone = createTransientFlag(1400);

  // Modals & transient feedback
  const createModalKind = signal<"solution" | "generator" | undefined>(undefined);
  const graderHeaderModal = signal<
    { mode: "create" } | { mode: "rename"; oldRelPath: string; initialName: string } | undefined
  >(undefined);
  const addGenModalOpen = signal(false);
  const addGenInitial = signal<string | undefined>(undefined);
  const deleteRuleIndex = signal<number | undefined>(undefined);
  const pendingDelete = signal<PendingDeleteTarget | undefined>(undefined);
  const collapsedSubtasks = signal<Record<string, boolean>>({});
  const subtaskModalOpen = signal(false);
  const editingSubtask = signal<SubtaskSummaryData | undefined>(undefined);
  const scoringModalSolution = signal<string | undefined>(undefined);
  const dirtyUndoNotice = signal<number | undefined>(undefined);
  const addingAttachmentByPath = signal(false);
  const newAttachmentFile = signal("");
  const newAttachmentName = signal("");
  const renamingAttachmentIdx = signal<number | undefined>(undefined);
  const renamingAttachmentName = signal("");
  const notice = signal<UiError | undefined>(undefined);

  // Live build runner polling state
  const buildStatus = signal<PackageBuildStatusJs>(preview.packageBuildStatus());
  const finishedReport = signal<BuildReportData | undefined>(undefined);
  const liveCells = signal<MatrixCellData[]>([]);
  const cellStore = createMatrixCellStore();
  let lastLiveCellsJson = "";
  let matrixRef: ViewRef | undefined;

  // Phase 3D: Isolated Sanitizer (UB Check), Stress Testing & External Trial Run state
  const sanitizerReport = signal<SanitizerReportJs | undefined>(undefined);
  const stressReport = signal<StressResultData | undefined>(undefined);
  const stressPopoverOpen = signal(false);
  const externalReport = signal<ExternalProblemReportJs | undefined>(undefined);
  const externalMarkdown = signal<string | undefined>(undefined);
  const externalRunning = signal(false);
  const externalExported = createTransientFlag(1600);
  const adoptedExternalPaths = signal<Record<string, boolean>>({});

  /** This problem's own trial runs plus the contest's tester code (session only, §4.1). */
  const testerSubs = computed<ExternalSubmissionResultJs[]>(() => [
    ...(externalReport()?.submissions ?? []),
    ...(props.contestId ? (testerResults().get(props.problemId) ?? []) : []),
  ]);
  const showTesterColumn = computed(() => testerSubs().some((sub) => !!sub.tester));

  function refreshSanitizerReport(slug: string): SanitizerReportJs | undefined {
    const res = preview.loadSanitizerReport(slug);
    if (res.ok) {
      const report = res.report ?? undefined;
      sanitizerReport.set(report);
      return report;
    }
    return undefined;
  }

  // Reset per-problem state when switching problems
  let lastSlug = "";
  effect(() => {
    const slug = props.problemId;
    untracked(() => {
      if (slug !== lastSlug) {
        lastSlug = slug;
        selection.set({ kind: "results" });
        selectedCell.set(undefined);
        testPaneTab.set("input");
        filterSolutions.set([]);
        filterTests.set([]);
        onlyAnomalyRows.set(false);
        statusOpen.set(false);
        stressPopoverOpen.set(false);
        stressReport.set(undefined);
        dirtyUndoNotice.set(undefined);
        notice.set(undefined);
        finishedReport.set(undefined);
        liveCells.set([]);
        lastLiveCellsJson = "";
        cellStore.dispose();
        lastFullSummaries.set(new Map());
        lastFullMargin.set(undefined);
        batchEditRuleIdx.set(undefined);
        collapsedSubtasks.set({});
        subtaskModalOpen.set(false);
        editingSubtask.set(undefined);
        scoringModalSolution.set(undefined);
        graderHeaderModal.set(undefined);
        addingAttachmentByPath.set(false);
        newAttachmentFile.set("");
        newAttachmentName.set("");
        renamingAttachmentIdx.set(undefined);
        renamingAttachmentName.set("");
        externalReport.set(undefined);
        externalMarkdown.set(undefined);
        externalRunning.set(false);
        adoptedExternalPaths.set({});
        refreshSanitizerReport(slug);
      }
    });
  });

  // Subscribe to external filesystem changes (Fix A-2)
  const unsubWatch = onExternalChange((paths, rescan) => {
    const slug = untracked(() => props.problemId);
    const relevant =
      rescan ||
      paths.some(
        (p) =>
          p.startsWith(`problems/${slug}/`) ||
          p.startsWith(`build/problems/${slug}/`),
      );
    if (relevant) {
      finishedReport.set(undefined);
      fileRefreshKey.set(untracked(fileRefreshKey) + 1);
      refreshSanitizerReport(slug);
      props.onRefreshPackage();
    }
  });
  cleanup(unsubWatch);

  const inspection = computed<PackageInspectionData | undefined>(() => {
    const raw = props.inspectionResult?.inspectionJson;
    if (!raw) return undefined;
    try {
      return JSON.parse(raw) as PackageInspectionData;
    } catch {
      return undefined;
    }
  });

  const hasPackage = computed(() => Boolean(props.inspectionResult?.hasPackage || inspection()?.has_package));
  const freshness = computed(() => props.inspectionResult?.freshnessStatus ?? inspection()?.freshness?.status);

  const activeReport = computed<BuildReportData | undefined>(() => {
    const fin = finishedReport();
    const disk = inspection()?.last_report ?? undefined;
    if (fin && fin.problem_id === props.problemId) {
      if (!disk || fin.built_at_epoch_secs >= disk.built_at_epoch_secs) return fin;
    }
    return disk;
  });

  // Snapshot full-run summaries & safety margin whenever a non-subset (or std-bearing) report arrives (P1-5)
  effect(() => {
    const rep = activeReport();
    if (!rep) return;
    untracked(() => {
      // A partial run's summaries cover only the tests it ran: never let them judge a solution.
      if (!rep.subset && rep.solutions && rep.solutions.length > 0) {
        const next = new Map(lastFullSummaries());
        for (const s of rep.solutions) next.set(s.name, s);
        lastFullSummaries.set(next);
      }
      if (!rep.subset || rep.safety_margin.std_max_time_ms > 0) {
        lastFullMargin.set(rep.safety_margin);
      }
    });
  });

  const isRunningThis = computed(
    () => buildStatus().running && buildStatus().slug === props.problemId,
  );

  // Poll background build runner at 60ms while active, deduplicating unchanged JSON
  // snapshots so idle ticks cost ~0ms and only changed cells update via `cellStore`.
  let pollTimer: number | undefined;
  let lastSeenSeq = buildStatus().seq;
  function stopPolling() {
    if (pollTimer !== undefined) {
      clearInterval(pollTimer);
      pollTimer = undefined;
    }
  }
  function startPolling() {
    if (pollTimer !== undefined) return;
    pollTimer = setInterval(() => traceSpan("build", "poll_tick", () => {
      const next = traceSpan("build", "poll_ipc", () => preview.packageBuildStatus());
      const prev = untracked(buildStatus);
      // Skip signal writes on idle ticks where scalar progress did not change so
      // `statusModel` and footer text are not invalidated 16.7x/sec unnecessarily.
      if (
        prev.seq !== next.seq ||
        prev.running !== next.running ||
        prev.slug !== next.slug ||
        prev.mode !== next.mode ||
        prev.cancelled !== next.cancelled ||
        prev.phase !== next.phase ||
        prev.detail !== next.detail ||
        prev.completed !== next.completed ||
        prev.total !== next.total ||
        prev.error !== next.error
      ) {
        buildStatus.set(next);
      }
      if (next.liveCellsJson && next.slug === untracked(() => props.problemId)) {
        if (next.liveCellsJson !== lastLiveCellsJson) {
          lastLiveCellsJson = next.liveCellsJson;
          try {
            liveCells.set(JSON.parse(next.liveCellsJson) as MatrixCellData[]);
          } catch {
            // ignore
          }
        }
      }
      if (!next.running) {
        stopPolling();
        if (next.seq !== lastSeenSeq || next.reportJson || next.error) {
          lastSeenSeq = next.seq;
          lastLiveCellsJson = "";
          if (next.reportJson && next.slug === untracked(() => props.problemId)) {
            if (next.mode === "sanitize") {
              liveCells.set([]);
              const san = refreshSanitizerReport(untracked(() => props.problemId));
              if (san && !next.cancelled && !next.error) {
                if (san.status === "passed") {
                  showToast({ tone: "success", text: t("toast.memoryClean") });
                } else if (san.status === "failed") {
                  showToast({
                    tone: "issues",
                    text: t("toast.memoryIssues", { count: Math.max(1, san.findings.length) }),
                    action: { label: t("toast.view"), run: () => selection.set({ kind: "sanitizer" }) },
                  });
                }
              }
            } else if (next.mode === "stress") {
              liveCells.set([]);
              const sr = parseStressResult(next.reportJson);
              if (sr) {
                stressReport.set(sr);
                if (!next.cancelled && !next.error) {
                  if (sr.found_counterexample) {
                    showToast({
                      tone: "issues",
                      text: t("toast.stressFound", { seed: sr.seed ?? sr.iterations_run }),
                      action: { label: t("toast.view"), run: () => selection.set({ kind: "stress" }) },
                    });
                  } else {
                    showToast({ tone: "success", text: t("toast.stressClean", { count: sr.iterations_run }) });
                  }
                }
              }
            } else {
              try {
                const rep = JSON.parse(next.reportJson) as BuildReportData;
                // Commit finishedReport + clear liveCells atomically so cells reconcile
                // in-place without an empty-matrix flash.
                traceSpan("build", "report_apply", () =>
                  batch(() => {
                    finishedReport.set(rep);
                    liveCells.set([]);
                  }),
                );
                if (!next.cancelled && !next.error) {
                  if (rep.mode === "debug" || rep.subset) {
                    // Tier 2 (§6.5): brief in-place confirmation for partial / quick runs without claiming full verification.
                    quickRunDone.trigger();
                  } else if (rep.verified) {
                    showToast({ tone: "success", text: t("toast.problemCheckPassed") });
                  } else {
                    showToast({
                      tone: "issues",
                      text: t("toast.problemCheckIssues"),
                      action: { label: t("toast.view"), run: () => statusOpen.set(true) },
                    });
                  }
                }
              } catch {
                // ignore
              }
            }
          }
          if (next.error) {
            notice.set({ error: next.error, context: t("ctx.packageBuild") });
          } else {
            notice.set(undefined);
          }
          if (next.mode === "sanitize") {
            refreshSanitizerReport(untracked(() => props.problemId));
          } else {
            props.onRefreshPackage({ afterBuild: true });
          }
        }
      }
    }), 60) as unknown as number;
  }
  effect(() => {
    if (buildStatus().running) startPolling();
  });
  cleanup(() => {
    stopPolling();
    cellStore.dispose();
  });

  // ── P0-2 Single State Model derivations ────────────────────────────────────
  const solutionSpecs = computed(() => resolveSolutionHeaderSpecs(inspection(), activeReport()));

  const generatorInfos = computed<PackageGeneratorInfoData[]>(() => {
    const canonical = inspection()?.generators;
    if (canonical && canonical.length > 0) return canonical;
    return (inspection()?.files?.generators ?? []).map((f) => ({
      name: f,
      file_name: f,
      source_rel: `generators/${f}`,
    }));
  });
  const generatorNames = computed(() => generatorInfos().map((g) => g.name).filter(Boolean));
  const builtinCheckers = computed(() => inspection()?.builtin_checkers ?? []);

  const testRows = computed<TestSummaryData[]>(() => {
    const reportTests = new Map<number, TestSummaryData>();
    for (const rt of activeReport()?.tests ?? []) {
      reportTests.set(rt.index, rt);
    }
    const expanded = inspection()?.expanded_tests ?? [];
    if (expanded.length > 0) {
      return expanded.map((et) => {
        const rt = reportTests.get(et.index);
        return {
          index: et.index,
          name: et.name,
          tag: et.tag ?? rt?.tag ?? null,
          subtask: et.subtask ?? rt?.subtask ?? null,
          is_sample: et.is_sample,
          size_bytes: rt?.size_bytes ?? 0,
          gen_cmd: et.gen_cmd ?? rt?.gen_cmd ?? null,
          validator_ok: rt?.validator_ok ?? null,
          validator_message: rt?.validator_message ?? null,
          is_anomalous: rt?.is_anomalous ?? false,
        };
      });
    }
    return activeReport()?.tests ?? [];
  });

  const testTags = computed(() => {
    const set = new Set<string>();
    for (const r of testRows()) {
      if (r.tag && r.tag.trim()) set.add(r.tag.trim());
    }
    return Array.from(set).sort();
  });

  const testGroups = computed(() =>
    groupTestRows(inspection()?.expanded_tests, testRows(), inspection()?.test_rules),
  );
  const selfTestFiles = computed(() => inspection()?.files?.self_test_files ?? []);
  const hasSelfTestFailure = computed(() =>
    (activeReport()?.self_tests ?? []).some((s) => !s.passed),
  );

  const matrixLookup = computed(() =>
    mergeLiveMatrixCells(activeReport()?.matrix, isRunningThis() ? liveCells() : undefined),
  );

  // Reconcile the merged matrix into per-cell signals inside a single batch so each
  // `MatrixCellView` and `selectedCellData` only re-evaluates when its own cell changes.
  effect(() => {
    const map = matrixLookup();
    const streaming = untracked(isRunningThis);
    traceSpan("build", "matrix_reconcile", () => cellStore.reconcile(map, streaming), {
      cells: map.size,
      streaming,
    });
  });

  const summaryBySolution = computed(() => {
    const rep = activeReport();
    if (rep?.subset) return lastFullSummaries();
    const m = new Map<string, SolutionSummaryData>();
    for (const s of rep?.solutions ?? []) m.set(s.name, s);
    return m;
  });

  const effectiveSafetyMargin = computed(() =>
    resolveEffectiveSafetyMargin(activeReport(), lastFullMargin()),
  );

  const gates = computed(() => activeReport()?.gates ?? inspection()?.gates ?? []);
  const partitionedGates = computed(() => partitionGates(gates()));
  const compileFailures = computed(() => activeReport()?.compile_failures ?? []);
  const dirtyInputs = computed(() => {
    const ins = inspection();
    if (ins) return ins.dirty_inputs ?? [];
    return activeReport()?.dirty_inputs ?? [];
  });

  const singleStatus = computed(() =>
    resolveSingleStatusBadge(
      freshness(),
      partitionedGates().failed.length,
      compileFailures().length,
      Boolean(activeReport()),
    ),
  );

  const anomalousRowIndices = computed(() => {
    const set = new Set<number>();
    const cols = solutionSpecs();
    const lookup = matrixLookup();
    for (const row of testRows()) {
      let hasCell = false;
      let cellAnom = false;
      for (const col of cols) {
        const c = lookup.get(matrixCellKey(row.index, col.name));
        if (c) {
          hasCell = true;
          if (c.is_anomalous) {
            cellAnom = true;
            break;
          }
        }
      }
      if (row.validator_ok === false || cellAnom || (!hasCell && row.is_anomalous)) {
        set.add(row.index);
      }
    }
    return set;
  });

  const displayedTableRows = computed(() => {
    const rows = testRows();
    if (!onlyAnomalyRows()) return rows;
    const anom = anomalousRowIndices();
    return rows.filter((r) => anom.has(r.index));
  });

  const subtasks = computed<SubtaskSummaryData[]>(() => {
    const ins = inspection()?.subtasks;
    if (ins && ins.length > 0) return ins;
    return activeReport()?.subtasks ?? [];
  });

  const totalSubtaskScore = computed<number | null>(() => {
    if (inspection()?.total_score != null) return inspection()!.total_score!;
    if (activeReport()?.total_score != null) return activeReport()!.total_score!;
    const list = subtasks();
    return list.length > 0 ? list.reduce((acc, s) => acc + s.score, 0) : null;
  });

  // Problem type (§5.2): drives which objects the sidebar shows.
  const isInteractive = computed(() => Boolean(inspection()?.files?.interactor));
  const hasGrader = computed(() => hasGraderEnabled(inspection()));
  const graderTabs = computed(() => listGraderFileTabs(inspection()));
  const hasSampleGrader = computed(() =>
    Boolean(inspection()?.files?.sample_grader || inspection()?.sample_grader),
  );
  const isSubtaskProblem = computed(() => subtasks().length > 0);
  const attachments = computed<PackageAttachmentData[]>(() => inspection()?.attachments ?? []);
  const hasMissingAttachment = computed(() => attachments().some((a) => !a.exists));
  const judgeMode = computed(() => judgeModeOf(isInteractive(), inspection()?.checker));
  const hasCustomChecker = computed(
    () => inspection()?.checker === "checker.cpp" || !!inspection()?.files?.custom_checker,
  );
  const typeSummary = computed(() =>
    problemTypeSummary({
      interactive: isInteractive(),
      grader: hasGrader(),
      runs: inspection()?.runs ?? 1,
      subtaskScore: isSubtaskProblem() ? totalSubtaskScore() : null,
    }),
  );

  /** 「应 AC，实际 WA」 for a solution whose result does not match its expectation. */
  function solutionMismatchText(spec: SolutionHeaderSpec): string | undefined {
    const sum = summaryBySolution().get(spec.name) ?? lastFullSummaries().get(spec.name);
    if (!sum || sum.matched) return undefined;
    if (spec.score != null && sum.total_score != null) {
      return t("build.mismatch.score", { expected: formatScoreExpect(spec.score)!, actual: formatScoreValue(sum.total_score) });
    }
    const expected = (spec.expected.length > 0 ? spec.expected : ["AC"]).join("/");
    return t("build.mismatch.verdict", { expected, actual: sum.actual_verdict });
  }

  /** 「仅看异常」 counts the cells that do not match their solution's expectation (§5.3). */
  const anomalousCellCount = computed(() => {
    let n = 0;
    const lookup = matrixLookup();
    for (const spec of solutionSpecs()) {
      for (const row of testRows()) {
        const c = lookup.get(matrixCellKey(row.index, spec.name));
        if (c?.is_anomalous) n += 1;
      }
    }
    return n;
  });
  const matrixSubtaskGroups = computed(() => groupMatrixRowsBySubtask(displayedTableRows(), subtasks()));

  const selectedCellData = computed(() => {
    const sel = selectedCell();
    if (!sel) return undefined;
    return cellStore.cell(sel.testIndex, sel.solution)();
  });

  // Refresh test case preview & batch edit defaults whenever selection changes
  effect(() => {
    const sel = selection();
    const slug = props.problemId;
    void props.inspectionResult;
    void fileRefreshKey();
    untracked(() => {
      if (sel.kind !== "testGroup") {
        testPreview.set(undefined);
        batchEditRuleIdx.set(undefined);
        return;
      }
      const p = preview.inspectTestCase(slug, String(sel.testIndex), 40, 20);
      testPreview.set(p);
      const curTab = testPaneTab();
      if (curTab === "sample_ans" && (!p.ansAvailable || p.ansSource !== "manual_sample")) {
        testPaneTab.set("input");
      } else if (curTab === "std_out" && !p.stdOutputAvailable && !(p.ansAvailable && p.ansSource === "std")) {
        testPaneTab.set("input");
      }
      const grp = testGroups().find((g) => g.id === sel.groupId);
      if (grp && grp.kind === "rule" && (grp.ruleSpec?.gen || grp.genCmd) && grp.ruleIndex != null) {
        if (batchEditRuleIdx() !== grp.ruleIndex) {
          batchEditRuleIdx.set(grp.ruleIndex);
          if (grp.ruleSpec) {
            batchEditGen.set(grp.ruleSpec.gen ?? "");
            batchEditArgs.set(grp.ruleSpec.args ?? "");
            batchEditRepeat.set(String(grp.ruleSpec.repeat ?? Math.max(1, grp.tests.length)));
            batchEditTag.set(grp.ruleSpec.tag ?? "");
          } else {
            const parts = (grp.genCmd ?? "").trim().split(/\s+/);
            batchEditGen.set(parts[0] ?? "");
            batchEditArgs.set(parts.slice(1).join(" "));
            batchEditRepeat.set(String(grp.tests.length));
            batchEditTag.set(grp.tag ?? "");
          }
        }
      } else {
        batchEditRuleIdx.set(undefined);
      }
    });
  });

  // ── Actions ────────────────────────────────────────────────────────────────

  function selectTestByIndex(testIndex: number) {
    const grp = testGroups().find((g) => g.tests.some((t) => t.index === testIndex));
    const groupId = grp?.id ?? "samples";
    testPaneTab.set("input");
    statusOpen.set(false);
    selection.set({ kind: "testGroup", groupId, testIndex });
  }

  function startRun(mode: "debug" | "verify" | "sanitize") {
    if (props.readOnly || isRunningThis()) return;
    // No compiler: 「检查」 stays enabled and explains in the status popover (§6.1).
    if (compilerMissing()) {
      statusOpen.set(true);
      return;
    }
    notice.set(undefined);
    statusOpen.set(false);
    const hasFilter = mode !== "sanitize" && (filterTests().length > 0 || filterSolutions().length > 0);
    const effectiveMode = mode === "sanitize" ? "sanitize" : hasFilter ? "debug" : mode;
    const testsArg = hasFilter && filterTests().length > 0 ? filterTests() : null;
    const solsArg = hasFilter && filterSolutions().length > 0 ? filterSolutions() : null;
    if (mode === "sanitize") {
      selection.set({ kind: "sanitizer" });
    } else {
      liveCells.set([]);
    }
    const res = preview.startPackageBuild(props.problemId, effectiveMode, testsArg, solsArg, props.contestId ?? null);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.packageBuild") });
      return;
    }
    const next = preview.packageBuildStatus();
    lastSeenSeq = next.seq - 1;
    buildStatus.set(next);
    startPolling();
  }

  function startStress(opts: StressLaunchOptions) {
    if (props.readOnly || isRunningThis()) return;
    if (compilerMissing()) {
      stressPopoverOpen.set(false);
      statusOpen.set(true);
      return;
    }
    notice.set(undefined);
    statusOpen.set(false);
    stressPopoverOpen.set(false);
    selection.set({ kind: "stress" });
    const solsArg = opts.solutions.length > 0 ? opts.solutions : null;
    const res = preview.startPackageStress(
      props.problemId,
      opts.generator,
      opts.args,
      solsArg,
      opts.maxIter,
      opts.timeoutSecs,
    );
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("build.stress.title") });
      return;
    }
    const next = preview.packageBuildStatus();
    lastSeenSeq = next.seq - 1;
    buildStatus.set(next);
    startPolling();
  }

  async function pickAndRunExternal() {
    if (externalRunning()) return;
    notice.set(undefined);
    statusOpen.set(false);
    const picked = await preview.pickCppFiles({
      title: t("build.external.pickerTitle"),
      buttonLabel: t("build.external.pickerButton"),
      filterLabel: t("build.external.pickerFilter"),
    });
    if (picked.cancelled) return;
    if (picked.error) {
      notice.set({ error: picked.error, context: t("build.external.button") });
      return;
    }
    if (picked.paths.length === 0) return;
    selection.set({ kind: "external" });
    externalRunning.set(true);
    const slug = props.problemId;
    const res = await preview.runExternalProblemSolutions(slug, picked.paths, !props.readOnly);
    externalRunning.set(false);
    if (slug !== props.problemId) return;
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("build.external.button") });
      return;
    }
    const parsed = res.report ?? undefined;
    externalReport.set(parsed);
    externalMarkdown.set(res.markdown ?? undefined);
    const subs = parsed?.submissions ?? [];
    if (subs.length > 0) {
      const failed = subs.filter((s) => s.verdict !== "AC").length;
      if (failed > 0) {
        showToast({
          tone: "issues",
          text: t("toast.testerFailed", { count: failed }),
          action: { label: t("toast.view"), run: () => selection.set({ kind: "external" }) },
        });
      } else {
        showToast({ tone: "success", text: t("toast.testerAllPassed", { count: subs.length }) });
      }
    }
  }

  async function exportExternalMarkdown() {
    const md = externalMarkdown();
    if (!md) return;
    const res = await preview.saveMarkdownReport(`${props.problemId}-external-report.md`, md, {
      title: t("readiness.exportExternalDialogTitle"),
      buttonLabel: t("readiness.exportButton"),
      filterLabel: t("readiness.exportFilter"),
    });
    if (res.cancelled) return;
    if (!res.ok) {
      notice.set({ error: res.error, context: t("build.external.exportMd") });
      return;
    }
    externalExported.trigger();
  }

  function adoptExternal(sub: ExternalSubmissionResultJs) {
    if (props.readOnly) return;
    const res = preview.adoptExternalSolution(
      props.problemId,
      sub.filePath,
      null,
      inferAdoptExpect(sub.verdict),
      null,
      false,
    );
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("build.external.adopt") });
      return;
    }
    adoptedExternalPaths.set({ ...adoptedExternalPaths(), [sub.filePath]: true });
    props.onRefreshPackage();
  }

  function cancelRun() {
    preview.cancelPackageBuild();
    buildStatus.set(preview.packageBuildStatus());
  }

  function triggerPrimaryRun() {
    if (!hasPackage() || isRunningThis()) return;
    startRun("verify");
  }

  function closePopovers(): boolean {
    if (stressPopoverOpen()) {
      stressPopoverOpen.set(false);
      return true;
    }
    if (selectedCell()) {
      selectedCell.set(undefined);
      return true;
    }
    if (statusOpen()) {
      statusOpen.set(false);
      return true;
    }
    return false;
  }

  const activeFilterCount = computed(() => filterTests().length + filterSolutions().length);
  const progressRatio = computed(() => {
    if (!isRunningThis()) return 0;
    const tot = buildStatus().total;
    if (tot <= 0) return 0.18;
    return Math.max(0.06, Math.min(1, buildStatus().completed / tot));
  });

  const statusModel = computed<StatusModel>(() =>
    problemStatusModel(
      {
        hasPackage: hasPackage(),
        running: isRunningThis(),
        memoryCheck: buildStatus().mode === "sanitize",
        stressCheck: buildStatus().mode === "stress",
        progress: { done: buildStatus().completed, total: buildStatus().total },
        compilerMissing: compilerMissing(),
        status: singleStatus(),
        failedGates: partitionedGates().failed,
        warnGates: partitionedGates().warn,
        compileFailures: compileFailures(),
        error: notice(),
        isZh: isZh(),
      },
      {
        goForGate: (gate) => {
          const act = nextActionForCheck(gate, activeReport(), inspection()?.files);
          if (!act) return undefined;
          return () => {
            if (act.kind === "view_test") selectTestByIndex(act.testIndex);
            else if (act.kind === "select_cell") {
              selection.set({ kind: "results" });
              selectedCell.set({ testIndex: act.testIndex, solution: act.solution });
            } else if (act.kind === "open_subtasks") selection.set({ kind: "subtasks" });
            else if (act.kind === "open_file") openFileInTree(act.relPath);
          };
        },
        openFile: (rel) => openFileInTree(rel),
        goSettings: () => goSettings("toolchain"),
      },
    ),
  );

  props.controller?.({ triggerPrimaryRun, closePopovers, startRun });

  const toolbarCtrl: ToolbarCtrl = {
    statusModel: () => statusModel(),
    statusOpen: () => statusOpen(),
    setStatusOpen: (open: boolean) => {
      // An action's error has been read once the popover closes; the slot falls back to the state.
      if (!open && notice()) notice.set(undefined);
      statusOpen.set(open);
    },
    selectionCount: () => activeFilterCount(),
    clearSelection: () => {
      filterSolutions.set([]);
      filterTests.set([]);
    },
    running: () => isRunningThis(),
    runningExternal: () => externalRunning(),
    quickRunDone: () => quickRunDone.active(),
    startRun,
    stressPopoverOpen: () => stressPopoverOpen(),
    setStressPopoverOpen: (open: boolean) => stressPopoverOpen.set(open),
    availableGenerators: () => generatorNames(),
    nonMainSolutions: () => solutionSpecs().filter((sp) => !sp.is_main).map((sp) => sp.name),
    startStress,
    pickAndRunExternal: () => void pickAndRunExternal(),
    cancelRun,
  };
  cleanup(() => props.controller?.(undefined));

  function openExternal(relPath: string) {
    void preview.openPackageFile(props.problemId, relPath).then((res) => {
      if (!res.ok) notice.set({ code: res.code, error: res.error, context: t("ctx.openPackageFile") });
    });
  }

  function openFileInTree(relPath: string) {
    statusOpen.set(false);
    if (relPath === "validator.cpp" || relPath === inspection()?.files?.validator) {
      selection.set({ kind: "validator" });
      return;
    }
    if (relPath === "interactor.cpp" || relPath === inspection()?.files?.interactor) {
      selection.set({ kind: "interactor" });
      return;
    }
    if (relPath === "checker.cpp" || relPath === inspection()?.files?.custom_checker) {
      selection.set({ kind: "checker" });
      return;
    }
    if (relPath.startsWith("grader/")) {
      selection.set({ kind: "grader", activeFile: relPath });
      return;
    }
    if (relPath.startsWith("generators/")) {
      selection.set({ kind: "generator", file: relPath.slice("generators/".length) });
      return;
    }
    if (relPath.startsWith("solutions/")) {
      const matched = solutionSpecs().find((s) => s.source_rel === relPath);
      selection.set({ kind: "solution", name: matched?.name ?? relPath.slice("solutions/".length) });
      return;
    }
    if (relPath.startsWith("tests/validator/") || relPath.startsWith("tests/checker/")) {
      selection.set({ kind: "selfTests", relPath });
      return;
    }
    openExternal(relPath);
  }

  // Fix A-1: Immediately select the newly created hand test (directly editable via InlineFileEditor!)
  async function handleAddHandTest() {
    if (props.readOnly) return;
    const pid = props.problemId;
    const cid = props.contestId ?? null;
    const res = preview.addHandTest(pid, null, "hand", "");
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    finishedReport.set(undefined);
    props.onRefreshPackage();
    let targetIndex: number | undefined;
    try {
      const freshRaw = (await preview.inspectPackageAsync(pid, cid)).inspectionJson;
      if (freshRaw) {
        const fresh = JSON.parse(freshRaw) as PackageInspectionData;
        const found = fresh.expanded_tests.find((et) => et.rule_index === res.ruleIndex);
        if (found) targetIndex = found.index;
      }
    } catch {
      // fallback below
    }
    if (props.problemId !== pid) return;
    if (targetIndex == null) targetIndex = testRows().length + 1;
    testPaneTab.set("input");
    selection.set({ kind: "testGroup", groupId: `rule:${res.ruleIndex}`, testIndex: targetIndex });
  }

  function handleAddSelfTest(
    kind:
      | "validator_self_test_valid"
      | "validator_self_test_invalid"
      | "checker_self_test_ok"
      | "checker_self_test_wa",
  ) {
    if (props.readOnly) return;
    let stem: string;
    if (kind === "validator_self_test_valid" || kind === "validator_self_test_invalid") {
      const existing =
        kind === "validator_self_test_valid"
          ? (inspection()?.files?.validator_self_tests_valid ?? [])
          : (inspection()?.files?.validator_self_tests_invalid ?? []);
      const suffix = kind === "validator_self_test_valid" ? "valid" : "invalid";
      let n = existing.length + 1;
      while (existing.includes(`${String(n).padStart(2, "0")}-${suffix}.in`)) n += 1;
      stem = `${String(n).padStart(2, "0")}-${suffix}`;
    } else {
      const prefix = kind === "checker_self_test_ok" ? "ok-" : "wa-";
      const existing = (inspection()?.files?.checker_self_tests ?? []).filter((d) => d.startsWith(prefix));
      let n = existing.length + 1;
      while (existing.includes(`${prefix}${String(n).padStart(2, "0")}`)) n += 1;
      stem = `${prefix}${String(n).padStart(2, "0")}`;
    }
    const res = preview.createPackageSource(props.problemId, kind, stem);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    props.onRefreshPackage();
    selection.set({ kind: "selfTests", relPath: res.relPath });
  }

  function handleSaveBatchRule() {
    const rIdx = batchEditRuleIdx();
    if (rIdx == null || props.readOnly) return;
    const gen = batchEditGen().trim();
    if (!gen) return;
    const rep = Math.max(1, Math.min(200, Number.parseInt(batchEditRepeat().trim(), 10) || 1));
    const tg = batchEditTag().trim() || null;
    const existingName = inspection()?.test_rules?.[rIdx]?.name ?? null;
    const res = preview.updateGeneratorTest(props.problemId, rIdx, gen, batchEditArgs().trim(), rep, tg, existingName);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    finishedReport.set(undefined);
    batchSaved.trigger();
    props.onRefreshPackage();
  }

  function handleNormalizeDirty() {
    if (props.readOnly) return;
    const res = preview.normalizeDirtyInputs(props.problemId);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    dirtyUndoNotice.set(res.fixed.length);
    fileRefreshKey.set(fileRefreshKey() + 1);
    props.onRefreshPackage();
  }

  function handleUndoNormalizeDirty() {
    if (props.readOnly) return;
    const res = preview.undoNormalizeDirtyInputs(props.problemId);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    dirtyUndoNotice.set(undefined);
    fileRefreshKey.set(fileRefreshKey() + 1);
    props.onRefreshPackage();
  }

  function handleSetChecker(checker: string) {
    if (props.readOnly) return;
    if (checker === "checker.cpp" && !inspection()?.files?.custom_checker) {
      const created = preview.createPackageSource(props.problemId, "custom_checker", "checker");
      if (!created.ok) {
        notice.set({ code: created.code, error: created.error, context: t("ctx.updatePackage") });
        return;
      }
    }
    const res = preview.setPackageChecker(props.problemId, checker);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    finishedReport.set(undefined);
    props.onRefreshPackage();
  }

  function handleSolutionConfig(name: string, isMain: boolean | null, expect: string[] | null) {
    if (props.readOnly) return;
    const res = preview.setSolutionConfig(props.problemId, name, isMain, expect, null);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    finishedReport.set(undefined);
    props.onRefreshPackage();
  }

  function handleCreateInteractor(stay = false) {
    if (props.readOnly) return;
    const res = preview.createPackageSource(props.problemId, "interactor", "interactor");
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    finishedReport.set(undefined);
    props.onRefreshPackage();
    if (!stay) selection.set({ kind: "interactor" });
  }

  /** After the interactor is deleted, the judge mode the user picked on 题型 (§5.2). */
  let pendingJudgeMode: JudgeMode | undefined;

  function handleSetJudgeMode(mode: JudgeMode) {
    if (props.readOnly || mode === judgeMode()) return;
    if (mode === "interactive") {
      handleCreateInteractor(true);
      return;
    }
    if (isInteractive()) {
      // Leaving 交互 deletes interactor.cpp: confirm first, then finish the switch.
      pendingJudgeMode = mode;
      pendingDelete.set({ kind: "interactor" });
      return;
    }
    handleSetChecker(mode === "custom" ? "checker.cpp" : "wcmp");
  }

  function handleSetSubmissionMode(mode: SubmissionMode) {
    if (props.readOnly) return;
    if (mode === "function") {
      if (hasGrader()) return;
      const res = preview.enableGraderMode(props.problemId);
      if (!res.ok) {
        notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
        return;
      }
      finishedReport.set(undefined);
      props.onRefreshPackage();
      return;
    }
    if (hasGrader()) {
      pendingDelete.set({ kind: "graderDir" });
    }
  }

  function handleCreateSampleGrader() {
    if (props.readOnly) return;
    const res = preview.createPackageSource(props.problemId, "sample_grader", "sample_grader");
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    finishedReport.set(undefined);
    props.onRefreshPackage();
    selection.set({ kind: "grader", activeFile: res.relPath });
  }

  function handleSetScoring(bySubtask: boolean) {
    if (props.readOnly || bySubtask === isSubtaskProblem()) return;
    if (bySubtask) {
      editingSubtask.set(undefined);
      subtaskModalOpen.set(true);
    } else {
      selection.set({ kind: "subtasks" });
    }
  }

  function handleSetRuns(runs: number) {
    if (props.readOnly) return;
    const res = preview.setPackageRuns(props.problemId, runs >= 2 ? runs : null);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    finishedReport.set(undefined);
    props.onRefreshPackage();
  }

  function handleSetTestSubtask(ruleIndex: number, subtask: string | null) {
    if (props.readOnly) return;
    const res = preview.setTestSubtask(props.problemId, ruleIndex, subtask);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    finishedReport.set(undefined);
    props.onRefreshPackage();
  }

  async function handlePickAttachment() {
    if (props.readOnly) return;
    const res = await preview.pickPackageAttachmentDialog(
      props.problemId,
      t("build.attachments.pickerTitle"),
    );
    if (!res.ok) {
      if (res.code === "cancelled") return;
      notice.set({ code: res.code, error: res.error, context: t("build.attachments.title") });
      return;
    }
    props.onRefreshPackage();
    showToast({ tone: "success", text: t("build.attachments.addedToast") });
  }

  function handleAddAttachmentByPath() {
    if (props.readOnly) return;
    const file = newAttachmentFile().trim();
    if (!file) return;
    const name = newAttachmentName().trim();
    const res = preview.addPackageAttachment(props.problemId, file, name ? name : null);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("build.attachments.title") });
      return;
    }
    addingAttachmentByPath.set(false);
    newAttachmentFile.set("");
    newAttachmentName.set("");
    props.onRefreshPackage();
    showToast({ tone: "success", text: t("build.attachments.addedToast") });
  }

  function handleSaveAttachmentName(index: number) {
    if (props.readOnly) return;
    const raw = renamingAttachmentName().trim();
    const res = preview.updatePackageAttachmentName(props.problemId, index, raw ? raw : null);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("build.attachments.title") });
      return;
    }
    renamingAttachmentIdx.set(undefined);
    renamingAttachmentName.set("");
    props.onRefreshPackage();
    showToast({ tone: "success", text: t("build.attachments.renamedToast") });
  }

  function handleRemoveAttachment(index: number) {
    if (props.readOnly) return;
    const res = preview.removePackageAttachment(props.problemId, index);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("build.attachments.title") });
      return;
    }
    if (renamingAttachmentIdx() === index) {
      renamingAttachmentIdx.set(undefined);
      renamingAttachmentName.set("");
    }
    props.onRefreshPackage();
    showToast({ tone: "success", text: t("build.attachments.removedToast") });
  }

  function toggleSubtaskCollapsed(key: string) {
    const cur = collapsedSubtasks();
    collapsedSubtasks.set({ ...cur, [key]: !cur[key] });
  }

  function handleConfirmDeleteRule() {
    const idx = deleteRuleIndex();
    if (idx == null || props.readOnly) return;
    deleteRuleIndex.set(undefined);
    const res = preview.removeTestRule(props.problemId, idx);
    if (!res.ok) {
      notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
      return;
    }
    finishedReport.set(undefined);
    selection.set({ kind: "results" });
    props.onRefreshPackage();
  }

  function countReferencingBatches(genStem: string): number {
    return testGroups().filter(
      (g) => g.kind === "rule" && (g.ruleSpec?.gen ?? g.genCmd?.trim().split(/\s+/)[0]) === genStem,
    ).length;
  }

  function handleConfirmPackageDelete(target: PendingDeleteTarget) {
    pendingDelete.set(undefined);
    if (props.readOnly) return;
    if (target.kind === "solution") {
      const res = preview.deleteSolution(props.problemId, target.name);
      if (!res.ok) {
        notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
        return;
      }
      finishedReport.set(undefined);
      selection.set({ kind: "results" });
      props.onRefreshPackage();
    } else if (target.kind === "generator") {
      const res = preview.deleteGenerator(props.problemId, target.file, true);
      if (!res.ok) {
        notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
        return;
      }
      finishedReport.set(undefined);
      selection.set({ kind: "results" });
      props.onRefreshPackage();
    } else if (target.kind === "sample") {
      const res = preview.deleteSample(props.problemId, target.sampleIndex);
      if (!res.ok) {
        notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
        return;
      }
      finishedReport.set(undefined);
      const remainingSamples = Math.max(0, (testGroups().find((g) => g.kind === "samples")?.tests.length ?? 1) - 1);
      if (remainingSamples > 0) {
        selection.set({
          kind: "testGroup",
          groupId: "samples",
          testIndex: Math.min(target.sampleIndex, remainingSamples),
        });
      } else {
        selection.set({ kind: "results" });
      }
      props.onRefreshPackage();
    } else if (target.kind === "selfTest") {
      const remaining = selfTestFiles().filter((f) => f !== target.relPath);
      const res = preview.deleteSelfTest(props.problemId, target.relPath);
      if (!res.ok) {
        notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
        return;
      }
      finishedReport.set(undefined);
      selection.set({ kind: "selfTests", relPath: remaining[0] });
      props.onRefreshPackage();
    } else if (target.kind === "interactor") {
      const res = preview.deleteInteractor(props.problemId);
      if (!res.ok) {
        pendingJudgeMode = undefined;
        notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
        return;
      }
      finishedReport.set(undefined);
      const next = pendingJudgeMode;
      pendingJudgeMode = undefined;
      if (next === "custom" || next === "standard") handleSetChecker(next === "custom" ? "checker.cpp" : "wcmp");
      props.onRefreshPackage();
    } else if (target.kind === "graderDir") {
      const res = preview.deleteGraderDir(props.problemId);
      if (!res.ok) {
        notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
        return;
      }
      finishedReport.set(undefined);
      if (selection().kind === "grader") {
        selection.set({ kind: "problemType" });
      }
      props.onRefreshPackage();
    } else if (target.kind === "sampleGrader" || target.kind === "graderHeader") {
      const res = preview.deletePackageSource(props.problemId, target.relPath);
      if (!res.ok) {
        notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
        return;
      }
      finishedReport.set(undefined);
      const remaining = graderTabs().find((tab) => tab.relPath !== target.relPath)?.relPath;
      selection.set({ kind: "grader", activeFile: remaining });
      props.onRefreshPackage();
    } else if (target.kind === "subtask") {
      const res = preview.deleteSubtask(props.problemId, target.id, true);
      if (!res.ok) {
        notice.set({ code: res.code, error: res.error, context: t("ctx.updatePackage") });
        return;
      }
      finishedReport.set(undefined);
      props.onRefreshPackage();
    }
  }

  return {
    props,
    isZh,
    selection,
    onlyAnomalyRows,
    statusOpen,
    filterSolutions,
    filterTests,
    selectedCell,
    testPaneTab,
    testPreview,
    fileRefreshKey,
    lastFullSummaries,
    batchEditRuleIdx,
    batchEditGen,
    batchEditArgs,
    batchEditRepeat,
    batchEditTag,
    batchSaved,
    createModalKind,
    graderHeaderModal,
    addGenModalOpen,
    addGenInitial,
    deleteRuleIndex,
    pendingDelete,
    collapsedSubtasks,
    subtaskModalOpen,
    editingSubtask,
    scoringModalSolution,
    dirtyUndoNotice,
    addingAttachmentByPath,
    newAttachmentFile,
    newAttachmentName,
    renamingAttachmentIdx,
    renamingAttachmentName,
    notice,
    buildStatus,
    finishedReport,
    cellStore,
    getMatrixRef: () => matrixRef,
    setMatrixRef: (ref: ViewRef | undefined) => {
      matrixRef = ref;
    },
    sanitizerReport,
    stressReport,
    stressPopoverOpen,
    externalReport,
    externalMarkdown,
    externalRunning,
    externalExported,
    adoptedExternalPaths,
    testerSubs,
    showTesterColumn,
    inspection,
    hasPackage,
    activeReport,
    isRunningThis,
    solutionSpecs,
    generatorInfos,
    generatorNames,
    builtinCheckers,
    testRows,
    testTags,
    testGroups,
    selfTestFiles,
    hasSelfTestFailure,
    matrixLookup,
    summaryBySolution,
    effectiveSafetyMargin,
    compileFailures,
    dirtyInputs,
    displayedTableRows,
    subtasks,
    totalSubtaskScore,
    isInteractive,
    hasGrader,
    graderTabs,
    hasSampleGrader,
    isSubtaskProblem,
    attachments,
    hasMissingAttachment,
    judgeMode,
    hasCustomChecker,
    typeSummary,
    solutionMismatchText,
    anomalousRowIndices,
    anomalousCellCount,
    matrixSubtaskGroups,
    selectedCellData,
    progressRatio,
    toolbarCtrl,
    selectTestByIndex,
    startRun,
    startStress,
    pickAndRunExternal,
    exportExternalMarkdown,
    adoptExternal,
    openExternal,
    openFileInTree,
    handleAddHandTest,
    handleAddSelfTest,
    handleSaveBatchRule,
    handleNormalizeDirty,
    handleUndoNormalizeDirty,
    handleSetChecker,
    handleSolutionConfig,
    handleCreateInteractor,
    handleSetJudgeMode,
    handleSetSubmissionMode,
    handleCreateSampleGrader,
    handleSetScoring,
    handleSetRuns,
    handleSetTestSubtask,
    handlePickAttachment,
    handleAddAttachmentByPath,
    handleSaveAttachmentName,
    handleRemoveAttachment,
    toggleSubtaskCollapsed,
    handleConfirmDeleteRule,
    countReferencingBatches,
    handleConfirmPackageDelete,
  };
}

export type BuildConsoleState = ReturnType<typeof createBuildConsoleState>;

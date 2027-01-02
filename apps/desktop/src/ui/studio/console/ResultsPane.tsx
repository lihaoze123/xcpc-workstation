import { Scroll, Text, View, untracked } from "nsh";
import { Icon } from "../../Icon";
import { t } from "../../i18n";
import { Btn, FOCUS_RING, IconBtn, tip, TruncText } from "../../kit";
import { FilterEmpty, PageLoading, SectionEmpty } from "../../layout";
import { preview } from "../../store/bridge";
import { MONO } from "../../theme";
import { traceInteraction } from "../../trace";
import { CellDiagnosticDrawer } from "../BuildDetailPane";
import { MatrixCellView } from "../MatrixCell";
import { stepMatrixSelection } from "../matrixStore";
import {
  compileFailureJumpTarget,
  formatAcVsTleMargin,
  formatBytesCompact,
  formatScoreValue,
  formatSolutionScoreSummary,
  formatStdTimeRatio,
  toggleSubsetSelection,
} from "../buildLogic";
import { sanitizerTargetName, stdRatioWords, verdictWords } from "../statusLogic";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, ROW, SPACE, TYPE } from "../../tokens";
import type { BuildConsoleState } from "./consoleState";

const COL_TEST_W = 200;

/**
 * Right-pane check & run result views:
 * - Verdict Matrix (`results`) + CellDiagnosticDrawer
 * - Memory Check / Sanitizer (`sanitizer`)
 * - Stress Test (`stress`)
 * - External Tester Code (`external`)
 */
export function ResultsPane(props: { state: BuildConsoleState }) {
  const s = props.state;
  const {
    selection,
    onlyAnomalyRows,
    statusOpen,
    filterSolutions,
    filterTests,
    selectedCell,
    lastFullSummaries,
    dirtyUndoNotice,
    buildStatus,
    cellStore,
    sanitizerReport,
    stressReport,
    stressPopoverOpen,
    externalMarkdown,
    externalRunning,
    externalExported,
    adoptedExternalPaths,
    testerSubs,
    showTesterColumn,
    isRunningThis,
    solutionSpecs,
    testRows,
    summaryBySolution,
    effectiveSafetyMargin,
    compileFailures,
    dirtyInputs,
    displayedTableRows,
    subtasks,
    isSubtaskProblem,
    solutionMismatchText,
    anomalousRowIndices,
    anomalousCellCount,
    matrixSubtaskGroups,
    selectedCellData,
    collapsedSubtasks,
    toggleSubtaskCollapsed,
    selectTestByIndex,
    openFileInTree,
    handleNormalizeDirty,
    handleUndoNormalizeDirty,
    exportExternalMarkdown,
    adoptExternal,
  } = s;

  return (
    <>
      {/* A. Results Overview — starts immediately at top of right pane */}
      <If when={selection().kind === "results"}>
        <View style={{ flex: 1, minHeight: 0 }}>
          {/* Dirty inputs notice + Undo (only when dirty inputs exist or just fixed) */}
          <If when={dirtyInputs().length > 0}>
            <View
              testID="dirty-inputs-banner"
              style={{
                paddingLeft: SPACE[16],
                paddingRight: SPACE[12],
                paddingTop: SPACE[8],
                paddingBottom: SPACE[8],
                borderBottomWidth: 1,
                flexDirection: "row",
                alignItems: "center",
                justifyContent: "space-between",
                gap: SPACE[8],
              }}
              class="border-b-border bg-background/70"
            >
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flex: 1, minWidth: 0 }}>
                <Icon name="triangleAlert" size="sm" tone="chart-4" />
                <Text style={{ fontSize: FONT_SIZE.caption, flex: 1 }} class="text-foreground">
                  {t("build.dirtyInputs.banner", { count: dirtyInputs().length })}
                </Text>
              </View>
              <If when={!s.props.readOnly}>
                <Btn
                  testID="dirty-inputs-fix-btn"
                  label={t("build.dirtyInputs.fixAll")}
                  variant="outline"
                  onPress={handleNormalizeDirty}
                />
              </If>
            </View>
          </If>

          <If when={dirtyUndoNotice() != null && dirtyInputs().length === 0}>
            <View
              testID="dirty-inputs-undo-banner"
              style={{
                paddingLeft: SPACE[16],
                paddingRight: SPACE[12],
                paddingTop: SPACE[6],
                paddingBottom: SPACE[6],
                borderBottomWidth: 1,
                flexDirection: "row",
                alignItems: "center",
                justifyContent: "space-between",
                gap: SPACE[8],
              }}
              class="border-b-border bg-background/70"
            >
              <Text style={{ fontSize: FONT_SIZE.caption }} class="text-foreground">
                {t("build.dirtyInputs.fixedNotice", { count: dirtyUndoNotice()! })}
              </Text>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Btn
                  testID="dirty-inputs-undo-btn"
                  label={t("common.undo")}
                  icon="rotateCcw"
                  variant="ghost"
                  onPress={handleUndoNormalizeDirty}
                />
                <IconBtn icon="x" size="sm" tooltip={tip(t("common.close"))} onPress={() => dirtyUndoNotice.set(undefined)} />
              </View>
            </View>
          </If>

          {/* Compile failures (neutral clean row, no heavy box) */}
          <If when={compileFailures().length > 0}>
            <View style={{ borderBottomWidth: 1 }} class="border-border bg-background/70">
              <Each of={compileFailures()} key={(cf) => cf.target}>
                {(cf) => (
                  <View style={{ paddingLeft: SPACE[16], paddingRight: SPACE[12], paddingTop: SPACE[8], paddingBottom: SPACE[8], gap: SPACE[4] }}>
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                      <Icon name="circleAlert" size="sm" tone="destructive" />
                      <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-destructive">
                        {t("build.compileError.title", { target: compileFailureJumpTarget(cf()) })}
                      </Text>
                      <Text
                        onPress={() => openFileInTree(compileFailureJumpTarget(cf()))}
                        style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }}
                        class={`text-ring ${FOCUS_RING}`}
                      >
                        {t("build.compileError.openSource")}
                      </Text>
                    </View>
                    <TruncText
                      style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.caption, numberOfLines: 4, textOverflow: "ellipsis" }}
                      class="text-secondary-foreground"
                    >
                      {cf().stderr}
                    </TruncText>
                  </View>
                )}
              </Each>
            </View>
          </If>

          {/* P0-2 Quiet Results Table with P1-1 fluid column widths (min 120, max 180) */}
          <Scroll horizontal style={{ flex: 1, minHeight: 0 }} contentStyle={{ flexGrow: 1 }}>
            <View
              ref={(r) => s.setMatrixRef(r)}
              focusable
              captureKeys={["up", "down", "left", "right", "j", "k"]}
              onKeyDown={(e) => {
                const dir =
                  e.key === "ArrowDown" || e.key === "j"
                    ? "down"
                    : e.key === "ArrowUp" || e.key === "k"
                      ? "up"
                      : e.key === "ArrowLeft"
                        ? "left"
                        : e.key === "ArrowRight"
                          ? "right"
                          : undefined;
                if (!dir) return;
                const rows = displayedTableRows().map((r) => r.index);
                const sols = solutionSpecs().map((sp) => sp.name);
                const next = stepMatrixSelection(
                  selectedCell(),
                  rows,
                  sols,
                  dir,
                  (ti, sol) => Boolean(untracked(cellStore.cell(ti, sol))),
                );
                if (next) {
                  traceInteraction("build.select_cell", () => {
                    statusOpen.set(false);
                    selectedCell.set(next);
                  });
                }
              }}
              style={{ flex: 1, minHeight: 0, minWidth: COL_TEST_W + solutionSpecs().length * 120 + 32 }}
            >
              {/* Header: one column per solution. Its verdict lives here (red dot when it does not
                  match the expectation); subtask problems add the total score as a second line.
                  Pressing a header selects it for 「运行选中」 (§5.1, §5.3). */}
              <View
                style={{
                  height: isSubtaskProblem() ? 48 : 38,
                  paddingLeft: SPACE[16],
                  paddingRight: SPACE[16],
                  borderBottomWidth: 1,
                  flexDirection: "row",
                  alignItems: "center",
                }}
                class="border-border"
              >
                <View style={{ width: COL_TEST_W, flexShrink: 0 }}>
                  <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                    {t("build.table.testCase")}
                  </Text>
                </View>
                <Each of={solutionSpecs()} key={(sp) => sp.name}>
                  {(spec) => {
                    const sum = () => summaryBySolution().get(spec().name) ?? lastFullSummaries().get(spec().name);
                    const mismatch = () => solutionMismatchText(spec());
                    const picked = () => filterSolutions().includes(spec().name);
                    return (
                      <View
                        testID={`matrix-col-${spec().name}`}
                        onPress={() => filterSolutions.set(toggleSubsetSelection(filterSolutions(), spec().name))}
                        tooltip={mismatch() ? tip(mismatch()!) : undefined}
                        class={picked() ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted ${FOCUS_RING}`}
                        style={{
                          flex: 1,
                          minWidth: 120,
                          maxWidth: 180,
                          height: "100%",
                          marginRight: SPACE[4],
                          paddingLeft: SPACE[6],
                          paddingRight: SPACE[6],
                          borderRadius: RADIUS.sm,
                          justifyContent: "center",
                          gap: SPACE[2],
                        }}
                      >
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
                          <If when={spec().is_main}>
                            <Icon name="crown" size="sm" tone="secondary-foreground" />
                          </If>
                          <If
                            when={!!mismatch()}
                            else={
                              <TruncText
                                style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1, minWidth: 0 }}
                                class="text-foreground"
                              >
                                {spec().name}
                              </TruncText>
                            }
                          >
                            <Text
                              style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1, minWidth: 0 }}
                              class="text-foreground"
                            >
                              {spec().name}
                            </Text>
                          </If>
                          <If when={mismatch()}>
                            <View style={{ width: 6, height: 6, borderRadius: RADIUS.xs, flexShrink: 0 }} class="bg-destructive" />
                          </If>
                        </View>
                        <If when={isSubtaskProblem()}>
                          <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                            {formatSolutionScoreSummary(sum()) ?? "–"}
                          </Text>
                        </If>
                      </View>
                    );
                  }}
                </Each>
              </View>

              {/* Scrollable Compact Single-Line Test Rows (with optional collapsible OI subtask headers) */}
              <Scroll style={{ flex: 1, minHeight: 0 }}>
                <If
                  when={displayedTableRows().length > 0}
                  else={
                    <If
                      when={onlyAnomalyRows()}
                      else={<SectionEmpty message={t("build.tests.empty")} />}
                    >
                      <FilterEmpty
                        message={t("build.tests.filterEmpty")}
                        onClear={() => onlyAnomalyRows.set(false)}
                        clearLabel={t("build.filter.clear")}
                      />
                    </If>
                  }
                >
                  <Each of={matrixSubtaskGroups()} key={(g) => g.key}>
                    {(group) => {
                      const isGrouped = () => subtasks().length > 0;
                      const isCollapsed = () => isGrouped() && Boolean(collapsedSubtasks()[group().key]);
                      return (
                        <View>
                          <If when={isGrouped()}>
                            <View
                              testID={`matrix-subtask-header-${group().subtaskId ?? "unassigned"}`}
                              style={{
                                height: CONTROL.md,
                                paddingLeft: SPACE[16],
                                paddingRight: SPACE[16],
                                borderBottomWidth: 1,
                                flexDirection: "row",
                                alignItems: "center",
                              }}
                              class="border-border bg-muted"
                            >
                              <View
                                onPress={() => toggleSubtaskCollapsed(group().key)}
                                class={FOCUS_RING}
                                style={{
                                  width: COL_TEST_W,
                                  flexShrink: 0,
                                  flexDirection: "row",
                                  alignItems: "center",
                                  gap: SPACE[4],
                                  paddingRight: SPACE[12],
                                }}
                              >
                                <Icon
                                  name={isCollapsed() ? "chevronRight" : "chevronDown"}
                                  size="sm"
                                  tone="secondary-foreground"
                                />
                                <TruncText
                                  style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis", flex: 1, minWidth: 0 }}
                                  class="text-foreground"
                                >
                                  {group().subtaskId
                                    ? t("build.table.subtaskHeader", { id: group().subtaskId! })
                                    : group().samples
                                      ? t("build.tree.samples")
                                      : t("build.subtasks.unassigned")}
                                </TruncText>
                                <If when={group().summary}>
                                  {(sub) => (
                                    <Text
                                      style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], flexShrink: 0 }}
                                      class="text-muted-foreground"
                                    >
                                      {t("build.tree.subtasksPts", { score: sub().score })}
                                    </Text>
                                  )}
                                </If>
                              </View>

                              {/* Per-subtask score cells aligned with each solution column */}
                              <Each of={solutionSpecs()} key={(sp) => sp.name}>
                                {(spec) => {
                                  const subScore = () => {
                                    const sid = group().subtaskId;
                                    if (!sid) return undefined;
                                    const sum = summaryBySolution().get(spec().name) ?? lastFullSummaries().get(spec().name);
                                    return sum?.subtask_scores?.find((ss) => ss.subtask_id === sid);
                                  };
                                  return (
                                    <View
                                      style={{
                                        flex: 1,
                                        minWidth: 120,
                                        maxWidth: 180,
                                        paddingRight: SPACE[12],
                                        flexDirection: "row",
                                        alignItems: "center",
                                        gap: SPACE[6],
                                      }}
                                    >
                                      <If when={subScore()}>
                                        {(ss) => (
                                          <Text
                                            style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], paddingLeft: SPACE[6] }}
                                            class={ss().matched === false ? "text-destructive" : "text-secondary-foreground"}
                                          >
                                            {`${formatScoreValue(ss().score)} / ${ss().max_score}`}
                                          </Text>
                                        )}
                                      </If>
                                    </View>
                                  );
                                }}
                              </Each>
                            </View>
                          </If>

                          <If when={!isCollapsed()}>
                            <Each of={group().rows} key={(r) => String(r.index)}>
                              {(row) => (
                                <View
                                  style={{
                                    height: ROW.table,
                                    paddingLeft: SPACE[12],
                                    paddingRight: SPACE[16],
                                    borderBottomWidth: 1,
                                    flexDirection: "row",
                                    alignItems: "center",
                                  }}
                                  class="border-border"
                                >
                                  {/* Row header: pressing it selects the test for 「运行选中」 */}
                                  <View
                                    testID={`matrix-row-${row().index}`}
                                    onPress={() => filterTests.set(toggleSubsetSelection(filterTests(), String(row().index)))}
                                    class={filterTests().includes(String(row().index)) ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted ${FOCUS_RING}`}
                                    style={{
                                      width: COL_TEST_W - 6,
                                      height: CONTROL.md,
                                      marginRight: SPACE[6],
                                      flexShrink: 0,
                                      flexDirection: "row",
                                      alignItems: "center",
                                      gap: SPACE[6],
                                      borderRadius: RADIUS.sm,
                                      paddingLeft: isGrouped() ? SPACE[16] : SPACE[6],
                                      paddingRight: SPACE[8],
                                    }}
                                  >
                                    <Text
                                      style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], width: 20, flexShrink: 0 }}
                                      class="text-muted-foreground"
                                    >
                                      {String(row().index).padStart(2, "0")}
                                    </Text>
                                    <TruncText
                                      style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis", flex: 1, minWidth: 0 }}
                                      class="text-foreground"
                                    >
                                      {row().name}
                                    </TruncText>
                                    <If when={row().validator_ok === false}>
                                      <View tooltip={tip(row().validator_message || t("build.tests.validatorFailed"))}>
                                        <Icon name="triangleAlert" size="sm" tone="destructive" />
                                      </View>
                                    </If>
                                    <If when={row().size_bytes > 0}>
                                      <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], flexShrink: 0 }} class="text-muted-foreground">
                                        {formatBytesCompact(row().size_bytes)}
                                      </Text>
                                    </If>
                                  </View>

                                  {/* P0-2 Quiet Solution Verdict Cells (isolated per-cell signals via MatrixCellView) */}
                                  <Each of={solutionSpecs()} key={(sp) => sp.name}>
                                    {(spec) => (
                                      <MatrixCellView
                                        store={cellStore}
                                        testIndex={() => row().index}
                                        spec={spec}
                                        isPicked={() => {
                                          const sel = selectedCell();
                                          return sel?.testIndex === row().index && sel?.solution === spec().name;
                                        }}
                                        onPick={() => {
                                          s.getMatrixRef()?.focus();
                                          traceInteraction("build.select_cell", () => {
                                            statusOpen.set(false);
                                            selectedCell.set({ testIndex: row().index, solution: spec().name });
                                          });
                                        }}
                                      />
                                    )}
                                  </Each>
                                </View>
                              )}
                            </Each>
                          </If>
                        </View>
                      );
                    }}
                  </Each>
                </If>
              </Scroll>
            </View>
          </Scroll>

          {/* Quiet Footer Bar: Preserved Safety Margin metrics + Clean Progress Count (`32 / 396`) + Only Anomalies */}
          <If when={Boolean(effectiveSafetyMargin()) || anomalousRowIndices().size > 0 || isRunningThis()}>
            <View
              testID="results-quiet-footer"
              style={{
                height: CONTROL.lg,
                paddingLeft: SPACE[16],
                paddingRight: SPACE[12],
                borderTopWidth: 1,
                flexDirection: "row",
                alignItems: "center",
                justifyContent: "space-between",
                gap: SPACE[12],
              }}
              class="border-border bg-background/70"
            >
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12], flex: 1, minWidth: 0 }}>
                <If
                  when={!isRunningThis()}
                  else={
                    <Text
                      style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }}
                      class="text-secondary-foreground"
                    >
                      {buildStatus().total > 0
                        ? `${t("build.running.progress")} ${buildStatus().completed} / ${buildStatus().total}`
                        : t("build.running.preparing")}
                    </Text>
                  }
                >
                  <If when={effectiveSafetyMargin()}>
                    {(m) => (
                      <>
                        <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                          {`${t("build.margin.maxInput")} ${formatBytesCompact(m().max_input_bytes)}`}
                        </Text>
                        <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                          {`${t("build.margin.stdSlowest")} ${formatStdTimeRatio(m())}`}
                        </Text>
                        <If when={formatAcVsTleMargin(m())}>
                          {(gap) => (
                            <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                              {`${t("build.margin.acVsTle")} ${gap()}`}
                            </Text>
                          )}
                        </If>
                      </>
                    )}
                  </If>
                </If>
              </View>

              <If when={anomalousRowIndices().size > 0 || onlyAnomalyRows()}>
                <View
                  testID="only-anomaly-toggle"
                  onPress={() => onlyAnomalyRows.set(!onlyAnomalyRows())}
                  class={onlyAnomalyRows() ? `bg-muted border border-border ${FOCUS_RING}` : `border border-transparent hover:bg-muted/60 ${FOCUS_RING}`}
                  style={{
                    height: CONTROL.sm,
                    paddingLeft: SPACE[8],
                    paddingRight: SPACE[8],
                    borderRadius: RADIUS.xs,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[4],
                    flexShrink: 0,
                  }}
                >
                  <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                    {`${t("build.filter.onlyAnomaly")} (${anomalousCellCount()})`}
                  </Text>
                </View>
              </If>
            </View>
          </If>

          {/* P1-3 & P1-7 Conclusion-First Right-Overlay 3-Column Diagnostic Drawer */}
          <If when={selectedCellData()}>
            {(cell) => {
              const spec = () => solutionSpecs().find((sp) => sp.name === cell().solution);
              const rowMeta = () => testRows().find((r) => r.index === cell().test_index);
              return (
                <CellDiagnosticDrawer
                  problemId={s.props.problemId}
                  cell={cell()}
                  expected={spec()?.expected ?? ["AC"]}
                  isAnomaly={Boolean(cell().is_anomalous)}
                  genCmd={rowMeta()?.gen_cmd}
                  solutionRelPath={spec()?.source_rel}
                  onClose={() => selectedCell.set(undefined)}
                  onOpenSolution={(rel) => {
                    selectedCell.set(undefined);
                    openFileInTree(rel);
                  }}
                  onOpenTest={(idx) => {
                    selectedCell.set(undefined);
                    selectTestByIndex(idx);
                  }}
                />
              );
            }}
          </If>
        </View>
      </If>

      {/* 内存检查 (§5.6): one quiet line when clean; object-named findings when not */}
      <If when={selection().kind === "sanitizer"}>
        <View testID="build-sanitizer-view" style={{ flex: 1, minHeight: 0 }}>
          <View
            style={{ height: 46, paddingLeft: SPACE[20], paddingRight: SPACE[16], borderBottomWidth: 1, flexDirection: "row", alignItems: "center", flexShrink: 0 }}
            class="border-border"
          >
            <Text style={TYPE.heading} class="text-foreground">
              {t("build.tree.memoryCheck")}
            </Text>
          </View>
          <Scroll style={{ flex: 1 }} contentStyle={{ paddingTop: SPACE[16], paddingBottom: SPACE[24], paddingLeft: SPACE[20], paddingRight: SPACE[20], gap: SPACE[12] }}>
            <If
              when={sanitizerReport()}
              else={<PageLoading active={true} style={{ minHeight: 160 }} />}
            >
              {(rep) => {
                const mainName = () => solutionSpecs().find((sp) => sp.is_main)?.name;
                return (
                  <View style={{ gap: SPACE[12], maxWidth: 640 }}>
                    <If when={rep().status === "passed" && rep().findings.length === 0}>
                      <Text testID="sanitizer-clean" style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
                        {t("build.sanitize.noFindings")}
                      </Text>
                    </If>
                    <If when={rep().status === "unsupported"}>
                      <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                        {rep().unsupportedReason || t("build.sanitize.unsupported")}
                      </Text>
                    </If>
                    <Each of={rep().compileFailures} key={(cf) => `${cf.target}:${cf.sourcePath}`}>
                      {(cf) => (
                        <View style={{ gap: SPACE[6] }}>
                          <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-destructive">
                            {t("status.compileFailed", { file: sanitizerTargetName(cf().target, mainName()) })}
                          </Text>
                          <View style={{ padding: SPACE[8], borderRadius: RADIUS.sm }} class="bg-muted">
                            <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                              {cf().stderr.slice(0, 1200)}
                            </Text>
                          </View>
                        </View>
                      )}
                    </Each>
                    <Each of={rep().findings} key={(f, i) => `${f.target}:${f.testIndex ?? i}:${f.summary}`}>
                      {(f) => (
                        <View style={{ gap: SPACE[6], paddingBottom: SPACE[4] }}>
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flexWrap: "wrap" }}>
                            <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                              {sanitizerTargetName(f().target, mainName())}
                            </Text>
                            <If when={!!f().testName}>
                              <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                                {f().testName!}
                              </Text>
                            </If>
                          </View>
                          <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }} class="text-destructive">
                            {f().summary}
                          </Text>
                          <If when={f().stackSummary.length > 0}>
                            <View style={{ padding: SPACE[8], borderRadius: RADIUS.sm, gap: SPACE[2] }} class="bg-muted">
                              <Each of={f().stackSummary} key="index">
                                {(line) => (
                                  <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                                    {line()}
                                  </Text>
                                )}
                              </Each>
                            </View>
                          </If>
                        </View>
                      )}
                    </Each>
                  </View>
                );
              }}
            </If>
          </Scroll>
        </View>
      </If>

      {/* 对拍验证: live progress while running; clean summary or structured counterexample when done */}
      <If when={selection().kind === "stress"}>
        <View testID="build-stress-view" style={{ flex: 1, minHeight: 0 }}>
          <View
            style={{ height: 46, paddingLeft: SPACE[20], paddingRight: SPACE[16], borderBottomWidth: 1, flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8], flexShrink: 0 }}
            class="border-border"
          >
            <Text style={TYPE.heading} class="text-foreground">
              {t("build.tree.stressTest")}
            </Text>
            <If when={!isRunningThis() && !s.props.readOnly}>
              <Btn
                testID="build-stress-run-again"
                label={t("build.stress.runAgain")}
                icon="scale"
                variant="ghost"
                onPress={() => stressPopoverOpen.set(true)}
              />
            </If>
          </View>
          <Scroll style={{ flex: 1 }} contentStyle={{ paddingTop: SPACE[16], paddingBottom: SPACE[24], paddingLeft: SPACE[20], paddingRight: SPACE[20], gap: SPACE[12] }}>
            <If
              when={isRunningThis() && buildStatus().mode === "stress"}
              else={
                <If when={stressReport()}>
                  {(rep) => (
                    <View style={{ gap: SPACE[12], maxWidth: 640 }}>
                      <If
                        when={rep().found_counterexample}
                        else={
                          <Text testID="build-stress-clean" style={{ fontSize: FONT_SIZE.body, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                            {t("build.stress.cleanSummary", { count: rep().iterations_run, ms: rep().elapsed_ms })}
                          </Text>
                        }
                      >
                        <View testID="build-stress-counterexample" style={{ gap: SPACE[12] }}>
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12], flexWrap: "wrap" }}>
                            <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-destructive">
                              {rep().verdict ? verdictWords(rep().verdict!) : ""}
                            </Text>
                            <Text style={{ fontSize: FONT_SIZE.body, fontVariant: ["tabular-nums"] }} class="text-foreground">
                              {t("build.stress.foundSummary", { seed: rep().seed ?? rep().iterations_run })}
                            </Text>
                          </View>
                          <View style={{ gap: SPACE[6] }}>
                            <If when={!!rep().failing_solution}>
                              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                                <Text style={{ ...TYPE.caption, width: 96 }} class="text-secondary-foreground">
                                  {t("build.stress.failingSolution")}
                                </Text>
                                <Text style={{ ...TYPE.caption, fontFamily: MONO }} class="text-foreground">
                                  {rep().failing_solution ?? ""}
                                </Text>
                              </View>
                            </If>
                            <If when={rep().seed != null}>
                              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                                <Text style={{ ...TYPE.caption, width: 96 }} class="text-secondary-foreground">
                                  {t("build.stress.seed")}
                                </Text>
                                <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"] }} class="text-foreground">
                                  {String(rep().seed)}
                                </Text>
                              </View>
                            </If>
                            <If when={!!rep().gen_cmd}>
                              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                                <Text style={{ ...TYPE.caption, width: 96 }} class="text-secondary-foreground">
                                  {t("build.stress.genCmd")}
                                </Text>
                                <Text style={{ ...TYPE.caption, fontFamily: MONO, flexShrink: 1 }} class="text-foreground">
                                  {rep().gen_cmd ?? ""}
                                </Text>
                              </View>
                            </If>
                            <If when={!!rep().saved_test_path}>
                              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                                <Text style={{ ...TYPE.caption, width: 96 }} class="text-secondary-foreground">
                                  {t("build.stress.savedTest")}
                                </Text>
                                <Text testID="build-stress-saved-path" style={{ ...TYPE.caption, fontFamily: MONO }} class="text-foreground">
                                  {rep().saved_test_path ?? ""}
                                </Text>
                                <Btn
                                  testID="build-stress-open-saved"
                                  label={t("build.stress.openSavedTest")}
                                  variant="ghost"
                                  onPress={() => {
                                    const p = rep().saved_test_path;
                                    if (p) void preview.openPackageFile(s.props.problemId, p);
                                  }}
                                />
                              </View>
                            </If>
                          </View>
                          <If when={!!rep().checker_message}>
                            <View style={{ gap: SPACE[4] }}>
                              <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                                {t("build.stress.checkerMessage")}
                              </Text>
                              <View style={{ padding: SPACE[8], borderRadius: RADIUS.sm }} class="bg-muted">
                                <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
                                  {rep().checker_message ?? ""}
                                </Text>
                              </View>
                            </View>
                          </If>
                          <If when={!!rep().input_preview}>
                            <View style={{ gap: SPACE[4] }}>
                              <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                                {t("build.stress.inputPreview")}
                              </Text>
                              <View style={{ padding: SPACE[8], borderRadius: RADIUS.sm }} class="bg-muted">
                                <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
                                  {rep().input_preview ?? ""}
                                </Text>
                              </View>
                            </View>
                          </If>
                          <If when={!!rep().std_output_preview}>
                            <View style={{ gap: SPACE[4] }}>
                              <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                                {t("build.stress.stdOutput")}
                              </Text>
                              <View style={{ padding: SPACE[8], borderRadius: RADIUS.sm }} class="bg-muted">
                                <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
                                  {rep().std_output_preview ?? ""}
                                </Text>
                              </View>
                            </View>
                          </If>
                          <If when={!!rep().solution_output_preview}>
                            <View style={{ gap: SPACE[4] }}>
                              <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                                {t("build.stress.solOutput")}
                              </Text>
                              <View style={{ padding: SPACE[8], borderRadius: RADIUS.sm }} class="bg-muted">
                                <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
                                  {rep().solution_output_preview ?? ""}
                                </Text>
                              </View>
                            </View>
                          </If>
                          <If when={(rep().transcript?.entries?.length ?? 0) > 0}>
                            <View style={{ gap: SPACE[4] }}>
                              <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                                {t("build.stress.transcript")}
                              </Text>
                              <View style={{ padding: SPACE[8], borderRadius: RADIUS.sm, gap: SPACE[2] }} class="bg-muted">
                                <Each of={rep().transcript?.entries ?? []} key="index">
                                  {(entry) => (
                                    <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
                                      {`${entry().direction === "to_solution" ? "→" : "←"} ${entry().data}`}
                                    </Text>
                                  )}
                                </Each>
                              </View>
                            </View>
                          </If>
                        </View>
                      </If>
                    </View>
                  )}
                </If>
              }
            >
              <View style={{ gap: SPACE[8], alignItems: "flex-start" }}>
                <Text testID="build-stress-progress" style={{ fontSize: FONT_SIZE.body, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                  {buildStatus().total > 0
                    ? t("status.stressingProgress", { done: Math.min(buildStatus().completed, buildStatus().total), total: buildStatus().total })
                    : t("status.stressing")}
                </Text>
                <PageLoading active={true} style={{ minHeight: 120 }} />
              </View>
            </If>
          </Scroll>
        </View>
      </If>

      {/* 验题人代码 (§5.6): 判定 / 通过 / 最慢用时 / 与标程相比; 「加入解法」 on row hover */}
      <If when={selection().kind === "external"}>
        <View testID="build-external-view" style={{ flex: 1, minHeight: 0 }}>
          <View
            style={{ height: 46, paddingLeft: SPACE[20], paddingRight: SPACE[16], borderBottomWidth: 1, flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8], flexShrink: 0 }}
            class="border-border"
          >
            <Text style={TYPE.heading} class="text-foreground">
              {t("build.tree.testerCode", { count: testerSubs().length })}
            </Text>
            <If when={!!externalMarkdown()}>
              <Btn
                testID="build-external-export-md"
                label={externalExported.active() ? t("build.external.exported") : t("build.external.exportMd")}
                icon={externalExported.active() ? "check" : undefined}
                variant="ghost"
                onPress={() => void exportExternalMarkdown()}
              />
            </If>
          </View>

          <Scroll style={{ flex: 1 }} contentStyle={{ paddingTop: SPACE[8], paddingBottom: SPACE[24], paddingLeft: SPACE[12], paddingRight: SPACE[12] }}>
            <If
              when={testerSubs().length > 0}
              else={
                <If
                  when={externalRunning()}
                  else={<SectionEmpty message={t("build.external.empty")} />}
                >
                  <PageLoading active={true} style={{ minHeight: 160 }} />
                </If>
              }
            >
              <View style={{ height: CONTROL.lg, paddingLeft: SPACE[8], paddingRight: SPACE[8], flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
                <If when={showTesterColumn()}>
                  <Text style={{ width: 88, fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">{t("build.external.colTester")}</Text>
                </If>
                <Text style={{ flex: 1, fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">{t("build.external.colFile")}</Text>
                <Text style={{ width: 64, fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">{t("build.external.colVerdict")}</Text>
                <Text style={{ width: 72, fontSize: FONT_SIZE.caption, textAlign: "right" }} class="text-secondary-foreground">{t("build.external.colPassed")}</Text>
                <Text style={{ width: 80, fontSize: FONT_SIZE.caption, textAlign: "right" }} class="text-secondary-foreground">{t("build.external.colTime")}</Text>
                <Text style={{ width: 112, fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">{t("build.external.colRatio")}</Text>
                <View style={{ width: 28 }} />
              </View>
              <Each of={testerSubs()} key={(sub) => `${sub.tester ?? ""}:${sub.filePath}`}>
                {(sub, idx) => {
                  const adopted = () => !!adoptedExternalPaths()[sub().filePath];
                  const failText = () => {
                    if (sub().compileError) return t("build.sanitize.compileFailed");
                    const ff = sub().firstFailure;
                    if (!ff) return undefined;
                    return `${ff.testName}：${verdictWords(ff.verdict)}${ff.message ? `　${ff.message}` : ""}`;
                  };
                  return (
                    <View
                      class="group border-t border-border hover:bg-muted"
                      style={{ height: ROW.table, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[12] }}
                    >
                      <If when={showTesterColumn()}>
                        <TruncText style={{ width: 88, fontSize: FONT_SIZE.body, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
                          {sub().tester ?? ""}
                        </TruncText>
                      </If>
                      <TruncText style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.body, fontFamily: MONO, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                        {sub().fileName}
                      </TruncText>
                      <Text
                        tooltip={failText() ? tip(failText()!) : undefined}
                        style={{ width: 64, fontSize: FONT_SIZE.body, fontVariant: ["tabular-nums"] }}
                        class={sub().verdict === "AC" ? "text-foreground" : "text-secondary-foreground"}
                      >
                        {sub().compileError ? "CE" : sub().verdict}
                      </Text>
                      <Text style={{ width: 72, fontSize: FONT_SIZE.body, fontVariant: ["tabular-nums"], textAlign: "right" }} class="text-secondary-foreground">
                        {sub().maxScore != null ? `${sub().totalScore ?? 0} / ${sub().maxScore}` : `${sub().passedTests} / ${sub().totalTests}`}
                      </Text>
                      <Text style={{ width: 80, fontSize: FONT_SIZE.body, fontVariant: ["tabular-nums"], textAlign: "right" }} class="text-secondary-foreground">
                        {`${sub().maxTimeMs} ms`}
                      </Text>
                      <Text style={{ width: 112, fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
                        {stdRatioWords(sub().ratioVsStd)}
                      </Text>
                      <View style={{ width: 28, alignItems: "flex-end" }} class={adopted() ? "" : "opacity-0 group-hover:opacity-100"}>
                        <IconBtn
                          testID={`external-adopt-${idx()}`}
                          icon={adopted() ? "check" : "plus"}
                          size="sm"
                          tone="secondary-foreground"
                          disabled={s.props.readOnly || adopted()}
                          tooltip={tip(adopted() ? t("build.external.adopted") : t("build.external.adopt"))}
                          onPress={() => adoptExternal(sub())}
                        />
                      </View>
                    </View>
                  );
                }}
              </Each>
            </If>
          </Scroll>
        </View>
      </If>
    </>
  );
}

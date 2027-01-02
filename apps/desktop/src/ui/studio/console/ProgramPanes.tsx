import { Scroll, Text, View, type JSX } from "nsh";
import { Icon } from "../../Icon";
import { t } from "../../i18n";
import { Btn, FOCUS_RING, IconBtn, Segmented, tip } from "../../kit";
import { EmptyState, SectionEmpty } from "../../layout";
import { AppMenu } from "../../Menu";
import { MONO } from "../../theme";
import { InlineFileEditor } from "../BuildDetailPane";
import { resolveActiveGraderFile } from "../buildLogic";
import { runsLabel, type JudgeMode, type SubmissionMode } from "../statusLogic";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, ROW, SPACE } from "../../tokens";
import type { BuildConsoleState } from "./consoleState";

/**
 * Right-pane problem configuration & judge program views:
 * - Problem Type (`problemType`)
 * - Validator (`validator`)
 * - Interactor & Multi-run (`interactor`)
 * - Functional Grader (`grader`)
 * - Checker (`checker`)
 */
export function ProgramPanes(props: { state: BuildConsoleState }) {
  const s = props.state;
  const {
    isZh,
    selection,
    fileRefreshKey,
    graderHeaderModal,
    pendingDelete,
    finishedReport,
    inspection,
    builtinCheckers,
    totalSubtaskScore,
    hasGrader,
    graderTabs,
    hasSampleGrader,
    isSubtaskProblem,
    judgeMode,
    openExternal,
    handleSetChecker,
    handleCreateInteractor,
    handleSetJudgeMode,
    handleSetSubmissionMode,
    handleCreateSampleGrader,
    handleSetScoring,
    handleSetRuns,
  } = s;

  return (
    <>
      {/* 题型: judge mode, runs, scoring (§5.2) */}
      <If when={selection().kind === "problemType"}>
        <Scroll style={{ flex: 1, minHeight: 0 }}>
          <View testID="problem-type-page" style={{ paddingTop: SPACE[24], paddingBottom: SPACE[32], paddingLeft: SPACE[32], paddingRight: SPACE[32], maxWidth: 600, gap: SPACE[32] }}>
            <TypeSetting label={t("build.type.judge")} hint={judgeMode() === "interactive" ? t("build.type.judgeHintInteractive") : judgeMode() === "custom" ? t("build.type.judgeHintCustom") : t("build.type.judgeHintStandard")}>
              <Segmented
                items={[
                  { value: "standard", label: t("build.type.judgeStandard") },
                  { value: "custom", label: t("build.type.judgeCustom") },
                  { value: "interactive", label: t("build.type.judgeInteractive") },
                ]}
                value={judgeMode()}
                onChange={(m) => handleSetJudgeMode(m as JudgeMode)}
                itemWidth={isZh() ? 96 : 128}
                disabled={s.props.readOnly}
              />
            </TypeSetting>
            <TypeSetting
              label={t("build.type.submission")}
              hint={hasGrader() ? t("build.type.submissionHintFunction") : t("build.type.submissionHintStandalone")}
            >
              <Segmented
                items={[
                  { value: "standalone", label: t("build.type.submissionStandalone"), testID: "submission-mode-standalone" },
                  { value: "function", label: t("build.type.submissionFunction"), testID: "submission-mode-function" },
                ]}
                value={hasGrader() ? "function" : "standalone"}
                onChange={(m) => handleSetSubmissionMode(m as SubmissionMode)}
                itemWidth={isZh() ? 96 : 112}
                disabled={s.props.readOnly}
              />
            </TypeSetting>
            <TypeSetting
              label={t("build.type.runsLabel")}
              hint={(inspection()?.runs ?? 1) >= 2 ? t("build.type.runsHint") : undefined}
            >
              <Segmented
                items={["1", "2", "3", "4"].map((n) => ({ value: n, label: runsLabel(Number(n)) }))}
                value={String(Math.min(4, Math.max(1, inspection()?.runs ?? 1)))}
                onChange={(n) => handleSetRuns(Number(n))}
                itemWidth={64}
                disabled={s.props.readOnly}
              />
            </TypeSetting>
            <TypeSetting
              label={t("build.type.scoring")}
              hint={isSubtaskProblem() ? t("build.type.scoringSubtaskHint", { score: totalSubtaskScore() ?? 0 }) : undefined}
            >
              <Segmented
                items={[
                  { value: "whole", label: t("build.type.scoringWhole") },
                  { value: "subtasks", label: t("build.type.scoringSubtasks") },
                ]}
                value={isSubtaskProblem() ? "subtasks" : "whole"}
                onChange={(v) => handleSetScoring(v === "subtasks")}
                itemWidth={isZh() ? 112 : 132}
                disabled={s.props.readOnly}
              />
            </TypeSetting>
          </View>
        </Scroll>
      </If>

      {/* D. Validator Detail View (P1-4 unified header) */}
      <If when={selection().kind === "validator"}>
        <View style={{ flex: 1, minHeight: 0 }}>
          <If
            when={inspection()?.files?.validator}
            else={
              <SectionEmpty message={t("build.programs.validatorHint")} style={{ flex: 1 }} />
            }
          >
            {(rel) => (
              <InlineFileEditor
                problemId={s.props.problemId}
                relPath={rel()}
                readOnly={s.props.readOnly}
                refreshKey={fileRefreshKey()}
                title={t("build.tree.validator")}
                icon="shieldCheck"
                onSaved={() => {
                  finishedReport.set(undefined);
                  s.props.onRefreshPackage();
                }}
                onOpenExternal={openExternal}
              />
            )}
          </If>
        </View>
      </If>

      {/* D2. Interactor & Multi-run Detail View */}
      <If when={selection().kind === "interactor"}>
        {(() => {
          const currentRuns = () => inspection()?.runs ?? 1;
          const runsDropdown = () => (
            <AppMenu
              align="end"
              minWidth={160}
              entries={[1, 2, 3, 4].map((n) => ({
                id: String(n),
                label: n === 1 ? t("build.interactor.runsSingle") : t("build.interactor.runsMulti", { count: n }),
                checked: currentRuns() === n,
              }))}
              onSelect={(id) => handleSetRuns(Number.parseInt(id, 10) || 1)}
              trigger={
                <View
                  testID="interactor-runs-trigger"
                  class={`border border-border bg-card hover:bg-muted ${FOCUS_RING}`}
                  style={{
                    height: CONTROL.md,
                    paddingLeft: SPACE[8],
                    paddingRight: SPACE[8],
                    borderRadius: RADIUS.sm,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[4],
                  }}
                >
                  <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }} class="text-foreground">
                    {currentRuns() === 1
                      ? t("build.interactor.runsSingle")
                      : t("build.interactor.runsMulti", { count: currentRuns() })}
                  </Text>
                  <Icon name="chevronDown" size="sm" tone="muted-foreground" />
                </View>
              }
            />
          );

          return (
            <View style={{ flex: 1, minHeight: 0 }}>
              <If
                when={inspection()?.files?.interactor}
                else={
                  <View style={{ flex: 1, minHeight: 0 }}>
                    <View
                      style={{
                        minHeight: 52,
                        paddingLeft: SPACE[20],
                        paddingRight: SPACE[16],
                        paddingTop: SPACE[8],
                        paddingBottom: SPACE[8],
                        borderBottomWidth: 1,
                        flexDirection: "row",
                        alignItems: "center",
                        justifyContent: "space-between",
                        gap: SPACE[8],
                      }}
                      class="border-border bg-background/70"
                    >
                      <View style={{ gap: SPACE[2] }}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                          <Icon name="bot" size="sm" tone="secondary-foreground" />
                          <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                            {t("build.interactor.title")}
                          </Text>
                        </View>
                        <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                          {t("build.interactor.runsHint")}
                        </Text>
                      </View>
                      <If when={!s.props.readOnly}>{runsDropdown()}</If>
                    </View>
                    <EmptyState
                      placement="local"
                      icon="bot"
                      title={t("build.interactor.emptyTitle")}
                      hint={t("build.interactor.emptyHint")}
                      action={
                        !s.props.readOnly ? (
                          <Btn
                            testID="create-interactor-btn"
                            label={t("build.interactor.create")}
                            icon="plus"
                            variant="primary"
                            size="md"
                            onPress={() => handleCreateInteractor()}
                          />
                        ) : undefined
                      }
                    />
                  </View>
                }
              >
                {(rel) => (
                  <InlineFileEditor
                    problemId={s.props.problemId}
                    relPath={rel()}
                    readOnly={s.props.readOnly}
                    refreshKey={fileRefreshKey()}
                    title={t("build.tree.interactor")}
                    icon="bot"
                    extraActions={
                      !s.props.readOnly ? (
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                          {runsDropdown()}
                          <IconBtn
                            testID="interactor-delete-btn"
                            icon="trash"
                            tone="muted-foreground"
                            tooltip={tip(t("build.interactor.deleteTooltip"))}
                            onPress={() => pendingDelete.set({ kind: "interactor" })}
                          />
                        </View>
                      ) : undefined
                    }
                    onSaved={() => {
                      finishedReport.set(undefined);
                      s.props.onRefreshPackage();
                    }}
                    onOpenExternal={openExternal}
                  />
                )}
              </If>
            </View>
          );
        })()}
      </If>

      {/* D2b. Functional Grader Detail View (lightweight file tabs: grader.cpp, headers, optional sample_grader.cpp) */}
      <If when={selection().kind === "grader"}>
        {(() => {
          const activeRel = () => {
            const sel = selection();
            const preferred = sel.kind === "grader" ? sel.activeFile : undefined;
            return resolveActiveGraderFile(graderTabs(), preferred);
          };
          const activeTab = () => graderTabs().find((tab) => tab.relPath === activeRel());
          const roleLabel = () => {
            const role = activeTab()?.role;
            if (role === "judge_grader") return t("build.grader.judgeGrader");
            if (role === "sample_grader") return t("build.grader.sampleGrader");
            return t("build.grader.headers");
          };

          return (
            <View testID="grader-detail-view" style={{ flex: 1, minHeight: 0 }}>
              {/* Lightweight file tabs bar */}
              <View
                style={{
                  minHeight: ROW.table,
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
                class="border-border bg-background/70"
              >
                <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: SPACE[4] }}>
                  <Each of={graderTabs()} key={(tab) => tab.relPath}>
                    {(tab) => {
                      const isActive = () => tab().relPath === activeRel();
                      return (
                        <View
                          testID={`grader-tab-${tab().fileName}`}
                          onPress={() => selection.set({ kind: "grader", activeFile: tab().relPath })}
                          class={isActive() ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted ${FOCUS_RING}`}
                          style={{
                            height: CONTROL.sm,
                            paddingLeft: SPACE[8],
                            paddingRight: SPACE[8],
                            borderRadius: RADIUS.sm,
                            flexDirection: "row",
                            alignItems: "center",
                            gap: SPACE[4],
                          }}
                        >
                          <Text
                            style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, numberOfLines: 1, textOverflow: "ellipsis" }}
                            class={isActive() ? "text-foreground" : "text-secondary-foreground"}
                          >
                            {tab().fileName}
                          </Text>
                        </View>
                      );
                    }}
                  </Each>
                </View>

                <If when={!s.props.readOnly}>
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}>
                    <Btn
                      testID="grader-add-header-btn"
                      label={t("build.grader.addHeader")}
                      icon="plus"
                      variant="ghost"
                      onPress={() => graderHeaderModal.set({ mode: "create" })}
                    />
                    <If when={!hasSampleGrader()}>
                      <Btn
                        testID="grader-create-sample-btn"
                        label={t("build.grader.createSample")}
                        icon="plus"
                        variant="outline"
                        onPress={handleCreateSampleGrader}
                      />
                    </If>
                  </View>
                </If>
              </View>

              <If when={activeRel()}>
                {(rel) => (
                  <InlineFileEditor
                    problemId={s.props.problemId}
                    relPath={rel()}
                    readOnly={s.props.readOnly}
                    refreshKey={fileRefreshKey()}
                    title={activeTab()?.fileName ?? rel()}
                    badge={roleLabel()}
                    icon="fileCode2"
                    extraActions={
                      !s.props.readOnly && activeTab() ? (
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
                          <If when={activeTab()!.role === "header"}>
                            <IconBtn
                              testID="grader-rename-header-btn"
                              icon="pencil"
                              tone="muted-foreground"
                              tooltip={tip(t("build.grader.renameHeader"))}
                              onPress={() => {
                                const tab = activeTab();
                                if (!tab) return;
                                graderHeaderModal.set({
                                  mode: "rename",
                                  oldRelPath: tab.relPath,
                                  initialName: tab.fileName,
                                });
                              }}
                            />
                            <IconBtn
                              testID="grader-delete-header-btn"
                              icon="trash"
                              tone="muted-foreground"
                              tooltip={tip(t("build.grader.deleteHeaderTooltip"))}
                              onPress={() => {
                                const tab = activeTab();
                                if (!tab) return;
                                pendingDelete.set({
                                  kind: "graderHeader",
                                  relPath: tab.relPath,
                                  fileName: tab.fileName,
                                });
                              }}
                            />
                          </If>
                          <If when={activeTab()!.role === "sample_grader"}>
                            <IconBtn
                              testID="grader-delete-sample-btn"
                              icon="trash"
                              tone="muted-foreground"
                              tooltip={tip(t("build.grader.deleteSampleTooltip"))}
                              onPress={() => {
                                const tab = activeTab();
                                if (!tab) return;
                                pendingDelete.set({ kind: "sampleGrader", relPath: tab.relPath });
                              }}
                            />
                          </If>
                        </View>
                      ) : undefined
                    }
                    onSaved={() => {
                      finishedReport.set(undefined);
                      s.props.onRefreshPackage();
                    }}
                    onOpenExternal={openExternal}
                  />
                )}
              </If>
            </View>
          );
        })()}
      </If>

      {/* E. Checker Detail View (P1-4 unified header) */}
      <If when={selection().kind === "checker"}>
        {(() => {
          const checkerDropdown = () => (
            <AppMenu
              align="end"
              minWidth={200}
              entries={[
                ...builtinCheckers().map((c) => ({
                  id: c,
                  label: c,
                  checked: (inspection()?.checker || "wcmp") === c,
                })),
                {
                  id: "checker.cpp",
                  label: t("build.programs.customChecker"),
                  checked: inspection()?.checker === "checker.cpp",
                },
              ]}
              onSelect={(id) => handleSetChecker(id)}
              trigger={
                <View
                  testID="checker-select-trigger"
                  class={`border border-border bg-card hover:bg-muted ${FOCUS_RING}`}
                  style={{
                    height: CONTROL.md,
                    paddingLeft: SPACE[12],
                    paddingRight: SPACE[8],
                    borderRadius: RADIUS.sm,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[6],
                  }}
                >
                  <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {inspection()?.checker || "wcmp"}
                  </Text>
                  <Icon name="chevronDown" size="sm" tone="muted-foreground" />
                </View>
              }
            />
          );

          return (
            <View style={{ flex: 1, minHeight: 0 }}>
              <If
                when={inspection()?.checker === "checker.cpp" ? inspection()?.files?.custom_checker : undefined}
                else={
                  <View style={{ flex: 1, minHeight: 0 }}>
                    <View
                      style={{
                        minHeight: 52,
                        paddingLeft: SPACE[20],
                        paddingRight: SPACE[16],
                        paddingTop: SPACE[8],
                        paddingBottom: SPACE[8],
                        borderBottomWidth: 1,
                        flexDirection: "row",
                        alignItems: "center",
                        justifyContent: "space-between",
                        gap: SPACE[8],
                      }}
                      class="border-border bg-background/70"
                    >
                      <View style={{ gap: SPACE[2] }}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                          <Icon name="scale" size="sm" tone="secondary-foreground" />
                          <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                            {t("build.tree.checker")}
                          </Text>
                        </View>
                        <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                          {t("build.programs.builtinCheckerActive", { name: inspection()?.checker || "wcmp" })}
                        </Text>
                      </View>
                      {checkerDropdown()}
                    </View>
                    <View style={{ padding: SPACE[24], maxWidth: 560, gap: SPACE[8] }}>
                      <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                        {t("build.programs.builtinCheckerHint")}
                      </Text>
                    </View>
                  </View>
                }
              >
                {(rel) => (
                  <InlineFileEditor
                    problemId={s.props.problemId}
                    relPath={rel()}
                    readOnly={s.props.readOnly}
                    refreshKey={fileRefreshKey()}
                    title={t("build.tree.checker")}
                    icon="scale"
                    extraActions={checkerDropdown()}
                    onSaved={() => {
                      finishedReport.set(undefined);
                      s.props.onRefreshPackage();
                    }}
                    onOpenExternal={openExternal}
                  />
                )}
              </If>
            </View>
          );
        })()}
      </If>
    </>
  );
}

/** One setting on the 题型 page: a label, the control, an optional plain-language hint. */
function TypeSetting(props: { label: string; hint?: string; children?: JSX.Element }) {
  return (
    <View style={{ gap: SPACE[8] }}>
      <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
        {props.label}
      </Text>
      <View style={{ flexDirection: "row" }}>{props.children}</View>
      <If when={props.hint}>
        <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
          {props.hint}
        </Text>
      </If>
    </View>
  );
}

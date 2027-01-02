import { View } from "nsh";
import { t } from "../i18n";
import { Btn } from "../kit";
import { EmptyState } from "../layout";
import { countTestsInRule } from "./buildLogic";
import {
  AddGeneratorBatchModal,
  ConfirmDeleteRuleModal,
  ConfirmPackageDeleteModal,
  CreateSourceModal,
  GraderHeaderModal,
  SolutionScoringModal,
  SubtaskModal,
} from "./PackageModals";
import { AuthoringToolbar } from "./console/AuthoringToolbar";
import { createBuildConsoleState, type BuildConsoleController, type BuildConsoleProps } from "./console/consoleState";
import { ObjectTree } from "./console/ObjectTree";
import { ResultsPane } from "./console/ResultsPane";
import { TestGroupPane } from "./console/TestGroupPane";
import { ProgramPanes } from "./console/ProgramPanes";
import { PackageObjectPanes } from "./console/PackageObjectPanes";

export type { BuildConsoleController };

export function BuildConsole(props: BuildConsoleProps) {
  const s = createBuildConsoleState(props);

  return (
    <View style={{ flex: 1, minHeight: 0, position: "relative" }} class="bg-card" testID="build-console">
      <If
        when={s.hasPackage()}
        else={
          <View style={{ flex: 1, minHeight: 0, paddingRight: props.inspectorInset ?? 0 }}>
            <EmptyState
              placement="local"
              icon="database"
              title={t("build.empty.title")}
              hint={t("build.empty.desc")}
              action={
                !props.readOnly && props.onInitPackage ? (
                  <Btn
                    testID="authoring-init-package-btn"
                    label={t("build.empty.action")}
                    icon="plus"
                    variant="primary"
                    size="md"
                    onPress={props.onInitPackage}
                  />
                ) : undefined
              }
            />
          </View>
        }
      >
        <AuthoringToolbar ctrl={s.toolbarCtrl} readOnly={props.readOnly} />

        {/* ── Main Split: Left Object Tree (~228pt) + Right Content Area ── */}
        <View
          testID="build-console-body"
          style={{ flex: 1, minHeight: 0, flexDirection: "row", paddingRight: props.inspectorInset ?? 0 }}
        >
          <ObjectTree state={s} />

          {/* ── Right Content Area ──────────────────────────────────────────── */}
          <View style={{ flex: 1, minWidth: 0, minHeight: 0, position: "relative" }}>
            {/* Reserved 2px hairline progress bar at very top of right pane (zero layout jump) */}
            <View style={{ height: 2, width: "100%", overflow: "hidden" }}>
              <If when={s.isRunningThis()}>
                <View style={{ height: 2, width: `${Math.round(s.progressRatio() * 100)}%` }} class="bg-primary" />
              </If>
            </View>

            <ProgramPanes state={s} />
            <ResultsPane state={s} />
            <TestGroupPane state={s} />
            <PackageObjectPanes state={s} />
          </View>
        </View>

        {/* Modals */}
        <CreateSourceModal
          open={s.createModalKind() !== undefined}
          kind={s.createModalKind() ?? "solution"}
          problemId={props.problemId}
          onClose={() => s.createModalKind.set(undefined)}
          onCreated={(relPath) => {
            s.finishedReport.set(undefined);
            props.onRefreshPackage();
            s.openFileInTree(relPath);
          }}
        />
        <AddGeneratorBatchModal
          open={s.addGenModalOpen()}
          problemId={props.problemId}
          generators={s.generatorNames()}
          subtasks={s.subtasks()}
          initialGenerator={s.addGenInitial()}
          onClose={() => {
            s.addGenModalOpen.set(false);
            s.addGenInitial.set(undefined);
          }}
          onAdded={() => {
            s.finishedReport.set(undefined);
            props.onRefreshPackage();
          }}
        />
        <SubtaskModal
          open={s.subtaskModalOpen()}
          problemId={props.problemId}
          editing={s.editingSubtask()}
          existingSubtasks={s.subtasks()}
          onClose={() => {
            s.subtaskModalOpen.set(false);
            s.editingSubtask.set(undefined);
          }}
          onSaved={() => {
            s.finishedReport.set(undefined);
            props.onRefreshPackage();
          }}
        />
        <SolutionScoringModal
          open={s.scoringModalSolution() !== undefined}
          problemId={props.problemId}
          solutionName={s.scoringModalSolution() ?? ""}
          initialScore={s.solutionSpecs().find((sp) => sp.name === s.scoringModalSolution())?.score}
          initialSubtasks={s.solutionSpecs().find((sp) => sp.name === s.scoringModalSolution())?.subtasks}
          subtasks={s.subtasks()}
          onClose={() => s.scoringModalSolution.set(undefined)}
          onSaved={() => {
            s.finishedReport.set(undefined);
            props.onRefreshPackage();
          }}
        />
        <ConfirmDeleteRuleModal
          open={s.deleteRuleIndex() !== undefined}
          testCount={countTestsInRule(s.inspection()?.expanded_tests, s.deleteRuleIndex())}
          onClose={() => s.deleteRuleIndex.set(undefined)}
          onConfirm={s.handleConfirmDeleteRule}
        />
        <ConfirmPackageDeleteModal
          target={s.pendingDelete()}
          onClose={() => s.pendingDelete.set(undefined)}
          onConfirm={s.handleConfirmPackageDelete}
        />
        <GraderHeaderModal
          open={s.graderHeaderModal() !== undefined}
          mode={s.graderHeaderModal()?.mode ?? "create"}
          problemId={props.problemId}
          oldRelPath={s.graderHeaderModal()?.mode === "rename" ? (s.graderHeaderModal() as { mode: "rename"; oldRelPath: string }).oldRelPath : undefined}
          initialName={s.graderHeaderModal()?.mode === "rename" ? (s.graderHeaderModal() as { mode: "rename"; initialName: string }).initialName : undefined}
          onClose={() => s.graderHeaderModal.set(undefined)}
          onDone={(relPath) => {
            s.finishedReport.set(undefined);
            props.onRefreshPackage();
            s.selection.set({ kind: "grader", activeFile: relPath });
          }}
        />
      </If>
    </View>
  );
}

import { Scroll, Text, View, type ContextMenuEvent } from "nsh";
import { Menu as DesktopMenu } from "nsh/desktop";
import { Icon, type IconName } from "../../Icon";
import { t } from "../../i18n";
import { FOCUS_RING, IconBtn, tip, TruncText } from "../../kit";
import { AppMenu, type MenuEntry } from "../../Menu";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, RADIUS, SPACE } from "../../tokens";
import { solutionExpectLabel } from "../statusLogic";
import type { BuildConsoleState } from "./consoleState";

export function ObjectTree(props: { state: BuildConsoleState }) {
  const s = props.state;
  return (
    /* token-exempt: the studio object tree keeps StudioView's AUTHORING_TREE_WIDTH (228pt) */
    <Scroll
      testID="authoring-object-tree"
      style={{
        width: 228,
        flexShrink: 0,
        borderRightWidth: 1,
      }}
      contentStyle={{
        paddingTop: SPACE[8],
        paddingBottom: SPACE[16],
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        gap: SPACE[12],
      }}
      class="border-border bg-background/70"
    >
      {/* B25: 评测结果 at top; omit section header when it's a single-item section */}
      <View style={{ gap: SPACE[2] }}>
        <If when={Boolean(s.sanitizerReport()) || Boolean(s.stressReport()) || (s.isRunningThis() && s.buildStatus().mode === "stress") || s.testerSubs().length > 0 || s.externalRunning()}>
          <TreeSectionHeader label={t("build.tree.checkResults")} />
        </If>
        <TreeRow
          testID="tree-item-results"
          icon="table"
          label={t("build.tree.results")}
          active={s.selection().kind === "results"}
          onPress={() => s.selection.set({ kind: "results" })}
        />
        <If when={s.sanitizerReport()}>
          <TreeRow
            testID="tree-item-sanitizer"
            icon="shieldCheck"
            label={t("build.tree.memoryCheck")}
            active={s.selection().kind === "sanitizer"}
            statusDot={s.sanitizerReport()?.status === "failed" ? "fail" : undefined}
            onPress={() => s.selection.set({ kind: "sanitizer" })}
          />
        </If>
        <If when={Boolean(s.stressReport()) || (s.isRunningThis() && s.buildStatus().mode === "stress")}>
          <TreeRow
            testID="tree-item-stress"
            icon="scale"
            label={t("build.tree.stressTest")}
            active={s.selection().kind === "stress"}
            statusDot={s.stressReport()?.found_counterexample ? "fail" : undefined}
            onPress={() => s.selection.set({ kind: "stress" })}
          />
        </If>
        <If when={s.testerSubs().length > 0 || s.externalRunning()}>
          <TreeRow
            testID="tree-item-external"
            icon="folderOpen"
            label={t("build.tree.testerCode", { count: s.testerSubs().length })}
            active={s.selection().kind === "external"}
            onPress={() => s.selection.set({ kind: "external" })}
          />
        </If>
      </View>

      {/* 题型: how this problem is judged, run and scored (§5.2) */}
      <TreeRow
        testID="tree-item-type"
        icon="settings"
        label={t("build.tree.type")}
        sub={s.typeSummary()}
        active={s.selection().kind === "problemType"}
        onPress={() => s.selection.set({ kind: "problemType" })}
      />

      {/* 校验与评测: shown by problem type (no 评测器 for an interactive problem without its own checker) */}
      <View style={{ gap: SPACE[2] }}>
        <TreeSectionHeader label={t("build.tree.validation")} />
        <TreeRow
          testID="tree-item-validator"
          icon="shieldCheck"
          label={t("build.tree.validator")}
          sub={!s.inspection()?.files?.validator ? t("build.tree.missing") : undefined}
          active={s.selection().kind === "validator"}
          onPress={() => s.selection.set({ kind: "validator" })}
          onContextMenu={(e) => {
            const valFile = s.inspection()?.files?.validator;
            void DesktopMenu.popup(
              [
                { label: t("build.menu.openEdit"), onSelect: () => s.selection.set({ kind: "validator" }) },
                ...(valFile ? [{ label: t("build.quickEdit.openExternal"), onSelect: () => s.openExternal(valFile) }] : []),
              ],
              e.pagePosition,
            );
          }}
        />
        <If when={!s.isInteractive() || !!s.inspection()?.files?.custom_checker}>
          <TreeRow
            testID="tree-item-checker"
            icon="scale"
            label={t("build.tree.checker")}
            active={s.selection().kind === "checker"}
            onPress={() => s.selection.set({ kind: "checker" })}
            onContextMenu={(e) => {
              const chkFile = s.inspection()?.checker === "checker.cpp" ? s.inspection()?.files?.custom_checker : undefined;
              void DesktopMenu.popup(
                [
                  { label: t("build.menu.openEdit"), onSelect: () => s.selection.set({ kind: "checker" }) },
                  ...(chkFile ? [{ label: t("build.quickEdit.openExternal"), onSelect: () => s.openExternal(chkFile) }] : []),
                ],
                e.pagePosition,
              );
            }}
          />
        </If>
        <If when={s.isInteractive()}>
          <TreeRow
            testID="tree-item-interactor"
            icon="bot"
            label={t("build.tree.interactor")}
            active={s.selection().kind === "interactor"}
            onPress={() => s.selection.set({ kind: "interactor" })}
            onContextMenu={(e) => {
              const intFile = s.inspection()?.files?.interactor;
              void DesktopMenu.popup(
                [
                  { label: t("build.menu.openEdit"), onSelect: () => s.selection.set({ kind: "interactor" }) },
                  ...(intFile ? [{ label: t("build.quickEdit.openExternal"), onSelect: () => s.openExternal(intFile) }] : []),
                  ...(intFile && !s.props.readOnly
                    ? [
                        { type: "separator" as const },
                        {
                          label: t("build.interactor.deleteTooltip"),
                          destructive: true,
                          onSelect: () => s.pendingDelete.set({ kind: "interactor" }),
                        },
                      ]
                    : []),
                ],
                e.pagePosition,
              );
            }}
          />
        </If>
        <If when={s.hasGrader()}>
          <TreeRow
            testID="tree-item-grader"
            icon="fileCode2"
            label={t("build.tree.grader")}
            active={s.selection().kind === "grader"}
            onPress={() => s.selection.set({ kind: "grader", activeFile: s.graderTabs()[0]?.relPath })}
            onContextMenu={(e) => {
              void DesktopMenu.popup(
                [
                  {
                    label: t("build.menu.openEdit"),
                    onSelect: () => s.selection.set({ kind: "grader", activeFile: s.graderTabs()[0]?.relPath }),
                  },
                  { label: t("build.grader.openFolder"), onSelect: () => s.openExternal("grader") },
                  ...(!s.props.readOnly
                    ? [
                        { type: "separator" as const },
                        {
                          label: t("build.grader.deleteGraderTooltip"),
                          destructive: true,
                          onSelect: () => s.pendingDelete.set({ kind: "graderDir" }),
                        },
                      ]
                    : []),
                ],
                e.pagePosition,
              );
            }}
          />
        </If>
      </View>

      {/* 3. Solutions (uniform `预期 WA` labels, small semantic dot, no ✓) */}
      <View style={{ gap: SPACE[2] }}>
        <TreeSectionHeader
          label={t("build.tree.solutions")}
          action={
            !s.props.readOnly ? (
              <IconBtn
                testID="tree-add-solution-btn"
                icon="plus"
                size="sm"
                tooltip={tip(t("build.programs.createSolutionTitle"))}
                onPress={() => s.createModalKind.set("solution")}
              />
            ) : undefined
          }
        />
        <Each of={s.solutionSpecs()} key={(sp) => sp.name}>
          {(spec) => {
            const sum = () => s.summaryBySolution().get(spec().name) ?? s.lastFullSummaries().get(spec().name);
            return (
              <TreeRow
                testID={`tree-item-solution-${spec().name}`}
                icon={spec().role === "main" ? "crown" : "code"}
                label={spec().name}
                sub={solutionExpectLabel(spec())}
                active={s.selection().kind === "solution" && (s.selection() as { kind: "solution"; name: string }).name === spec().name}
                statusDot={sum() && !sum()!.matched ? "fail" : undefined}
                onPress={() => s.selection.set({ kind: "solution", name: spec().name })}
                onContextMenu={(e) => {
                  const sp = spec();
                  void DesktopMenu.popup(
                    [
                      { label: t("build.menu.openEdit"), onSelect: () => s.selection.set({ kind: "solution", name: sp.name }) },
                      ...(sp.source_rel
                        ? [{ label: t("build.quickEdit.openExternal"), onSelect: () => s.openExternal(sp.source_rel!) }]
                        : []),
                      ...(!sp.is_main && !s.props.readOnly
                        ? [{ label: t("build.programs.setMain"), onSelect: () => s.handleSolutionConfig(sp.name, true, ["AC"]) }]
                        : []),
                      { type: "separator" as const },
                      {
                        label: t("build.menu.deleteSolution"),
                        destructive: true,
                        disabled: s.props.readOnly,
                        onSelect: () => s.pendingDelete.set({ kind: "solution", name: sp.name }),
                      },
                    ],
                    e.pagePosition,
                  );
                }}
              />
            );
          }}
        </Each>
      </View>

      {/* 4. Generators */}
      <View style={{ gap: SPACE[2] }}>
        <TreeSectionHeader
          label={t("build.tree.generators")}
          action={
            !s.props.readOnly ? (
              <IconBtn
                testID="tree-add-generator-btn"
                icon="plus"
                size="sm"
                tooltip={tip(t("build.programs.createGeneratorTitle"))}
                onPress={() => s.createModalKind.set("generator")}
              />
            ) : undefined
          }
        />
        <Each of={s.generatorInfos()} key={(g) => g.file_name}>
          {(gen) => (
            <TreeRow
              testID={`tree-item-gen-${gen().file_name}`}
              icon="sparkles"
              label={gen().name}
              active={s.selection().kind === "generator" && (s.selection() as { kind: "generator"; file: string }).file === gen().file_name}
              onPress={() => s.selection.set({ kind: "generator", file: gen().file_name })}
              onContextMenu={(e) => {
                const g = gen();
                void DesktopMenu.popup(
                  [
                    { label: t("build.menu.openEdit"), onSelect: () => s.selection.set({ kind: "generator", file: g.file_name }) },
                    { label: t("build.quickEdit.openExternal"), onSelect: () => s.openExternal(g.source_rel) },
                    ...(!s.props.readOnly
                      ? [
                          {
                            label: t("build.menu.newBatchFromGen"),
                            onSelect: () => {
                              s.addGenInitial.set(g.name);
                              s.addGenModalOpen.set(true);
                            },
                          },
                        ]
                      : []),
                    { type: "separator" as const },
                    {
                      label: t("build.menu.deleteGenerator"),
                      destructive: true,
                      disabled: s.props.readOnly,
                      onSelect: () =>
                        s.pendingDelete.set({
                          kind: "generator",
                          file: g.file_name,
                          stem: g.name,
                          refBatchCount: s.countReferencingBatches(g.name),
                        }),
                    },
                  ],
                  e.pagePosition,
                );
              }}
            />
          )}
        </Each>
      </View>

      {/* 5. Test Data — logically grouped: Samples / Disambiguated Rules / Self-tests */}
      <View style={{ gap: SPACE[2] }}>
        <TreeSectionHeader
          label={`${t("build.tree.tests")} (${s.testRows().length})`}
          action={
            !s.props.readOnly ? (
              <AppMenu
                align="end"
                minWidth={172}
                entries={
                  [
                    { id: "hand", label: t("build.tests.addHand"), icon: "filePenLine" },
                    {
                      id: "gen",
                      label: t("build.tests.addGenerator"),
                      icon: "sparkles",
                      disabled: s.generatorInfos().length === 0,
                    },
                    { separator: true, id: "sep-self-tests" },
                    { id: "valid", label: t("build.tests.addValidSelfTest"), icon: "shieldCheck" },
                    { id: "invalid", label: t("build.tests.addInvalidSelfTest"), icon: "triangleAlert" },
                    ...(s.hasCustomChecker()
                      ? [
                          { id: "checker_ok", label: t("build.tests.addCheckerOkSelfTest"), icon: "scale" },
                          { id: "checker_wa", label: t("build.tests.addCheckerWaSelfTest"), icon: "circleAlert" },
                        ]
                      : []),
                  ] as MenuEntry[]
                }
                onSelect={(id) => {
                  if (id === "hand") void s.handleAddHandTest();
                  else if (id === "gen") {
                    s.addGenInitial.set(undefined);
                    s.addGenModalOpen.set(true);
                  } else if (id === "valid") s.handleAddSelfTest("validator_self_test_valid");
                  else if (id === "invalid") s.handleAddSelfTest("validator_self_test_invalid");
                  else if (id === "checker_ok") s.handleAddSelfTest("checker_self_test_ok");
                  else if (id === "checker_wa") s.handleAddSelfTest("checker_self_test_wa");
                }}
                trigger={
                  <IconBtn
                    testID="tree-add-test-btn"
                    icon="plus"
                    size="sm"
                    tooltip={tip(t("build.tests.add"))}
                  />
                }
              />
            ) : undefined
          }
        />

        <If when={s.isSubtaskProblem()}>
          <TreeRow
            testID="tree-item-subtasks"
            icon="listOrdered"
            label={t("build.tree.subtasks")}
            sub={
              s.totalSubtaskScore() != null
                ? t("build.tree.subtasksPts", { score: s.totalSubtaskScore()! })
                : undefined
            }
            active={s.selection().kind === "subtasks"}
            onPress={() => s.selection.set({ kind: "subtasks" })}
          />
        </If>

        <Each of={s.testGroups()} key={(g) => g.id}>
          {(grp) => {
            const isActive = () =>
              s.selection().kind === "testGroup" &&
              (s.selection() as { kind: "testGroup"; groupId: string }).groupId === grp().id;
            const displayLabel = () =>
              grp().kind === "samples"
                ? `${t("build.tree.samples")} (${grp().tests.length})`
                : grp().label;
            return (
              <TreeRow
                testID={`tree-item-group-${grp().id}`}
                icon={grp().kind === "samples" ? "fileText" : grp().tests.length > 1 ? "sparkles" : "database"}
                label={displayLabel()}
                active={isActive()}
                statusDot={grp().hasValidatorFail ? "fail" : undefined}
                onPress={() => {
                  const firstIdx = grp().tests[0]?.index ?? 1;
                  s.testPaneTab.set("input");
                  s.selection.set({ kind: "testGroup", groupId: grp().id, testIndex: firstIdx });
                }}
                onContextMenu={(e) => {
                  const g = grp();
                  const firstIdx = g.tests[0]?.index ?? 1;
                  if (g.kind === "samples") {
                    void DesktopMenu.popup(
                      [
                        {
                          label: t("build.menu.viewSamples"),
                          onSelect: () => {
                            s.testPaneTab.set("input");
                            s.selection.set({ kind: "testGroup", groupId: g.id, testIndex: firstIdx });
                          },
                        },
                        { label: t("build.menu.openSamplesDir"), onSelect: () => s.openExternal("samples") },
                      ],
                      e.pagePosition,
                    );
                  } else {
                    void DesktopMenu.popup(
                      [
                        {
                          label: t("build.menu.viewTests"),
                          onSelect: () => {
                            s.testPaneTab.set("input");
                            s.selection.set({ kind: "testGroup", groupId: g.id, testIndex: firstIdx });
                          },
                        },
                        { type: "separator" as const },
                        {
                          label: t("build.menu.deleteBatch"),
                          destructive: true,
                          disabled: s.props.readOnly || g.ruleIndex == null,
                          onSelect: () => {
                            if (g.ruleIndex != null) s.deleteRuleIndex.set(g.ruleIndex);
                          },
                        },
                      ],
                      e.pagePosition,
                    );
                  }
                }}
              />
            );
          }}
        </Each>

        <TreeRow
          testID="tree-item-self-tests"
          icon="shieldCheck"
          label={`${t("build.tree.selfTests")} (${s.selfTestFiles().length})`}
          active={s.selection().kind === "selfTests"}
          statusDot={s.hasSelfTestFailure() ? "fail" : undefined}
          onPress={() => s.selection.set({ kind: "selfTests", relPath: s.selfTestFiles()[0] })}
          onContextMenu={(e) => {
            void DesktopMenu.popup(
              [
                {
                  label: t("build.menu.viewSelfTests"),
                  onSelect: () => s.selection.set({ kind: "selfTests", relPath: s.selfTestFiles()[0] }),
                },
                ...(!s.props.readOnly
                  ? [
                      { type: "separator" as const },
                      {
                        label: t("build.tests.addValidSelfTest"),
                        onSelect: () => s.handleAddSelfTest("validator_self_test_valid"),
                      },
                      {
                        label: t("build.tests.addInvalidSelfTest"),
                        onSelect: () => s.handleAddSelfTest("validator_self_test_invalid"),
                      },
                      ...(s.hasCustomChecker()
                        ? [
                            {
                              label: t("build.tests.addCheckerOkSelfTest"),
                              onSelect: () => s.handleAddSelfTest("checker_self_test_ok"),
                            },
                            {
                              label: t("build.tests.addCheckerWaSelfTest"),
                              onSelect: () => s.handleAddSelfTest("checker_self_test_wa"),
                            },
                          ]
                        : []),
                    ]
                  : []),
              ],
              e.pagePosition,
            );
          }}
        />
      </View>

      {/* 5. Contestant Attachments (bundled into Hydro additional_file/) */}
      <View style={{ gap: SPACE[2] }}>
        <TreeRow
          testID="tree-item-attachments"
          icon="paperclip"
          label={t("build.tree.attachments")}
          sub={s.attachments().length > 0 ? String(s.attachments().length) : undefined}
          active={s.selection().kind === "attachments"}
          statusDot={s.hasMissingAttachment() ? "fail" : undefined}
          onPress={() => s.selection.set({ kind: "attachments" })}
        />
      </View>
    </Scroll>
  );
}

function TreeSectionHeader(props: { label: string; action?: ReturnType<typeof IconBtn> | ReturnType<typeof AppMenu> }) {
  return (
    <View
      style={{
        height: CONTROL.sm,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[2],
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "space-between",
      }}
    >
      {/* P2: 11px muted regular weight for clear hierarchy */}
      <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.regular, letterSpacing: 0.2 }} class="text-secondary-foreground">
        {props.label}
      </Text>
      {props.action}
    </View>
  );
}

function TreeRow(props: {
  icon: IconName;
  label: string;
  sub?: string;
  active: boolean;
  statusDot?: "fail";
  onPress: () => void;
  onContextMenu?: (e: ContextMenuEvent) => void;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      onContextMenu={props.onContextMenu}
      class={props.active ? `bg-muted ${FOCUS_RING}` : `hover:bg-muted/60 ${FOCUS_RING}`}
      style={{
        height: CONTROL.md,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
      }}
    >
      <Icon
        name={props.icon}
        size="sm"
        tone={props.active ? "foreground" : "secondary-foreground"}
      />
      <TruncText
        style={{
          flex: 1,
          fontSize: FONT_SIZE.body,
          fontWeight: props.active ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
          fontVariant: ["tabular-nums"],
          numberOfLines: 1,
          textOverflow: "ellipsis",
        }}
        class={props.active ? "text-foreground" : "text-secondary-foreground"}
      >
        {props.label}
      </TruncText>
      <If when={!!props.sub}>
        <Text style={{ fontSize: FONT_SIZE.caption, flexShrink: 0 }} class="text-muted-foreground">
          {props.sub!}
        </Text>
      </If>
      {/* P1-6: small semantic dot instead of checkmark ✓ */}
      <If when={props.statusDot === "fail"}>
        <View style={{ width: 6, height: 6, borderRadius: RADIUS.xs, flexShrink: 0 }} class="bg-destructive" />
      </If>
    </View>
  );
}

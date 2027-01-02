import { Scroll, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Icon, type IconName } from "../../Icon";
import { t } from "../../i18n";
import { Btn, FOCUS_RING, IconBtn, tip } from "../../kit";
import { EmptyState } from "../../layout";
import { AppMenu } from "../../Menu";
import { InlineFileEditor } from "../BuildDetailPane";
import { EXPECT_PRESETS, formatBytesCompact, formatScoreExpect } from "../buildLogic";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, RADIUS, SPACE } from "../../tokens";
import type { BuildConsoleState } from "./consoleState";

/**
 * Right-pane package object views:
 * - OI Subtasks (`subtasks`)
 * - Contestant Attachments (`attachments`)
 * - Generator Detail (`generator`)
 * - Solution Detail (`solution`)
 */
export function PackageObjectPanes(props: { state: BuildConsoleState }) {
  const s = props.state;
  const {
    isZh,
    selection,
    fileRefreshKey,
    pendingDelete,
    subtaskModalOpen,
    editingSubtask,
    scoringModalSolution,
    addingAttachmentByPath,
    newAttachmentFile,
    newAttachmentName,
    renamingAttachmentIdx,
    renamingAttachmentName,
    finishedReport,
    solutionSpecs,
    generatorInfos,
    subtasks,
    totalSubtaskScore,
    attachments,
    openExternal,
    handleSolutionConfig,
    handlePickAttachment,
    handleAddAttachmentByPath,
    handleSaveAttachmentName,
    handleRemoveAttachment,
    countReferencingBatches,
  } = s;

  return (
    <>
      {/* D3. OI Subtasks Management View */}
      <If when={selection().kind === "subtasks"}>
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
                <Icon name="listOrdered" size="sm" tone="secondary-foreground" />
                <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                  {t("build.subtasks.title")}
                </Text>
                <If when={totalSubtaskScore() != null}>
                  <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                    {t("build.subtasks.totalScore", { score: totalSubtaskScore()! })}
                  </Text>
                </If>
                <If when={totalSubtaskScore() != null && totalSubtaskScore() !== 100}>
                  <Text style={{ fontSize: FONT_SIZE.caption }} class="text-chart-4">
                    {t("build.subtasks.scoreNot100")}
                  </Text>
                </If>
              </View>
            </View>
            <If when={!s.props.readOnly && subtasks().length > 0}>
              <Btn
                testID="add-subtask-btn"
                label={t("build.subtasks.add")}
                icon="plus"
                variant="primary"
                onPress={() => {
                  editingSubtask.set(undefined);
                  subtaskModalOpen.set(true);
                }}
              />
            </If>
          </View>

          <If
            when={subtasks().length > 0}
            else={
              <EmptyState
                placement="local"
                icon="listOrdered"
                title={t("build.subtasks.emptyTitle")}
                hint={t("build.subtasks.emptyHint")}
                action={
                  !s.props.readOnly ? (
                    <Btn
                      testID="empty-add-subtask-btn"
                      label={t("build.subtasks.add")}
                      icon="plus"
                      variant="primary"
                      size="md"
                      onPress={() => {
                        editingSubtask.set(undefined);
                        subtaskModalOpen.set(true);
                      }}
                    />
                  ) : undefined
                }
              />
            }
          >
            <Scroll style={{ flex: 1 }} contentStyle={{ padding: SPACE[20], gap: SPACE[8] }}>
              <Each of={subtasks()} key={(sub) => sub.id}>
                {(sub) => (
                  <View
                    testID={`subtask-row-${sub().id}`}
                    style={{
                      paddingLeft: SPACE[12],
                      paddingRight: SPACE[12],
                      paddingTop: SPACE[12],
                      paddingBottom: SPACE[12],
                      borderRadius: RADIUS.md,
                      borderWidth: 1,
                      flexDirection: "row",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: SPACE[12],
                    }}
                    class="border-border bg-card"
                  >
                    <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                        <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }} class="text-foreground">
                          {t("build.table.subtaskHeader", { id: sub().id })}
                        </Text>
                        {/* token-exempt: compact subtask badge height */}
                        <View style={{ height: 20, paddingLeft: SPACE[6], paddingRight: SPACE[6], borderRadius: RADIUS.xs, justifyContent: "center" }} class="bg-muted">
                          <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }} class="text-foreground">
                            {t("build.tree.subtasksPts", { score: sub().score })}
                          </Text>
                        </View>
                        <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                          {sub().scoring === "sum" ? t("build.subtasks.scoringSum") : t("build.subtasks.scoringMin")}
                        </Text>
                      </View>
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                        <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                          {t("build.subtasks.testCount", { count: sub().test_count })}
                        </Text>
                        <If when={(sub().depends?.length ?? 0) > 0}>
                          <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                            {t("build.subtasks.dependsOn", { list: sub().depends!.map((d) => t("build.table.subtaskHeader", { id: d })).join(isZh() ? "、" : ", ") })}
                          </Text>
                        </If>
                      </View>
                    </View>

                    <If when={!s.props.readOnly}>
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>
                        <IconBtn
                          testID={`edit-subtask-${sub().id}`}
                          icon="pencil"
                          tone="muted-foreground"
                          tooltip={tip(t("common.edit"))}
                          onPress={() => {
                            editingSubtask.set(sub());
                            subtaskModalOpen.set(true);
                          }}
                        />
                        <IconBtn
                          testID={`delete-subtask-${sub().id}`}
                          icon="trash"
                          tone="muted-foreground"
                          tooltip={tip(t("common.delete"))}
                          onPress={() => pendingDelete.set({ kind: "subtask", id: sub().id })}
                        />
                      </View>
                    </If>
                  </View>
                )}
              </Each>
            </Scroll>
          </If>
        </View>
      </If>

      {/* D3b. Contestant Attachments Management View (Hydro additional_file/) */}
      <If when={selection().kind === "attachments"}>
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
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], minWidth: 0, flex: 1 }}>
              <Icon name="paperclip" size="sm" tone="secondary-foreground" />
              <Text
                style={{
                  fontSize: FONT_SIZE.body,
                  fontWeight: FONT_WEIGHT.semibold,
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                }}
                class="text-foreground"
              >
                {t("build.attachments.title")}
              </Text>
              <Text
                style={{
                  fontSize: FONT_SIZE.caption,
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                }}
                class="text-muted-foreground"
              >
                {t("build.attachments.subtitle")}
              </Text>
            </View>
            <If when={!s.props.readOnly}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                <Btn
                  testID="add-attachment-path-btn"
                  label={t("build.attachments.addByPath")}
                  icon="plus"
                  variant="ghost"
                  onPress={() => addingAttachmentByPath.set(!addingAttachmentByPath())}
                />
                <Btn
                  testID="pick-attachment-btn"
                  label={t("build.attachments.pickFile")}
                  icon="upload"
                  variant="primary"
                  onPress={() => void handlePickAttachment()}
                />
              </View>
            </If>
          </View>

          <If when={!s.props.readOnly && addingAttachmentByPath()}>
            <View
              style={{
                paddingLeft: SPACE[20],
                paddingRight: SPACE[16],
                paddingTop: SPACE[12],
                paddingBottom: SPACE[12],
                borderBottomWidth: 1,
                gap: SPACE[8],
              }}
              class="border-border bg-card/50"
            >
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                <View style={{ flex: 1, minWidth: 0 }}>
                  <Input
                    testID="new-attachment-file-input"
                    value={newAttachmentFile()}
                    onChange={(e) => newAttachmentFile.set(e.value)}
                    placeholder={t("build.attachments.filePlaceholder")}
                  />
                </View>
                <View style={{ flex: 1, minWidth: 0 }}>
                  <Input
                    testID="new-attachment-name-input"
                    value={newAttachmentName()}
                    onChange={(e) => newAttachmentName.set(e.value)}
                    placeholder={t("build.attachments.namePlaceholder")}
                  />
                </View>
                <Btn
                  testID="confirm-add-attachment-path-btn"
                  label={t("build.attachments.save")}
                  variant="primary"
                  disabled={!newAttachmentFile().trim()}
                  onPress={handleAddAttachmentByPath}
                />
                <Btn
                  testID="cancel-add-attachment-path-btn"
                  label={t("build.attachments.cancel")}
                  variant="ghost"
                  onPress={() => {
                    addingAttachmentByPath.set(false);
                    newAttachmentFile.set("");
                    newAttachmentName.set("");
                  }}
                />
              </View>
            </View>
          </If>

          <If
            when={attachments().length > 0}
            else={
              <EmptyState
                placement="local"
                icon="paperclip"
                title={t("build.attachments.emptyTitle")}
                hint={t("build.attachments.emptyHint")}
                action={
                  !s.props.readOnly ? (
                    <Btn
                      testID="empty-pick-attachment-btn"
                      label={t("build.attachments.pickFile")}
                      icon="upload"
                      variant="primary"
                      size="md"
                      onPress={() => void handlePickAttachment()}
                    />
                  ) : undefined
                }
              />
            }
          >
            <Scroll style={{ flex: 1, minHeight: 0 }}>
              <View style={{ padding: SPACE[16], gap: SPACE[8] }}>
                <Each of={attachments()} key={(a, i) => `${i}:${a.file}:${a.export_name}`}>
                  {(att, idx) => (
                    <View
                      testID={`attachment-row-${idx()}`}
                      style={{
                        paddingLeft: SPACE[12],
                        paddingRight: SPACE[12],
                        paddingTop: SPACE[8],
                        paddingBottom: SPACE[8],
                        borderRadius: RADIUS.md,
                        borderWidth: 1,
                        flexDirection: "row",
                        alignItems: "center",
                        justifyContent: "space-between",
                        gap: SPACE[12],
                      }}
                      class="border-border bg-card"
                    >
                      <View style={{ flex: 1, minWidth: 0, gap: SPACE[4] }}>
                        <If
                          when={renamingAttachmentIdx() === idx()}
                          else={
                            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], minWidth: 0 }}>
                              <Text
                                style={{
                                  fontSize: FONT_SIZE.body,
                                  fontWeight: FONT_WEIGHT.semibold,
                                  numberOfLines: 1,
                                  textOverflow: "ellipsis",
                                }}
                                class="text-foreground"
                              >
                                {`additional_file/${att().export_name}`}
                              </Text>
                              <If when={!att().exists}>
                                <Text
                                  style={{
                                    fontSize: FONT_SIZE.caption,
                                    fontWeight: FONT_WEIGHT.semibold,
                                    numberOfLines: 1,
                                    textOverflow: "ellipsis",
                                  }}
                                  class="text-destructive"
                                >
                                  {t("build.attachments.missingFile")}
                                </Text>
                              </If>
                            </View>
                          }
                        >
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                            <View style={{ flex: 1, minWidth: 0 }}>
                              <Input
                                testID={`rename-attachment-input-${idx()}`}
                                value={renamingAttachmentName()}
                                onChange={(e) => renamingAttachmentName.set(e.value)}
                                placeholder={t("build.attachments.namePlaceholder")}
                              />
                            </View>
                            <Btn
                              testID={`save-attachment-name-btn-${idx()}`}
                              label={t("build.attachments.save")}
                              variant="primary"
                              onPress={() => handleSaveAttachmentName(idx())}
                            />
                            <Btn
                              testID={`cancel-attachment-name-btn-${idx()}`}
                              label={t("build.attachments.cancel")}
                              variant="ghost"
                              onPress={() => {
                                renamingAttachmentIdx.set(undefined);
                                renamingAttachmentName.set("");
                              }}
                            />
                          </View>
                        </If>

                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12], minWidth: 0 }}>
                          <Text
                            style={{
                              fontSize: FONT_SIZE.caption,
                              numberOfLines: 1,
                              textOverflow: "ellipsis",
                            }}
                            class="text-muted-foreground"
                          >
                            {att().file}
                          </Text>
                          <If when={att().exists && att().size_bytes != null}>
                            <Text
                              style={{
                                fontSize: FONT_SIZE.caption,
                                fontVariant: ["tabular-nums"],
                                numberOfLines: 1,
                              }}
                              class="text-muted-foreground"
                            >
                              {formatBytesCompact(att().size_bytes!)}
                            </Text>
                          </If>
                        </View>
                      </View>

                      <If when={!s.props.readOnly && renamingAttachmentIdx() !== idx()}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
                          <IconBtn
                            testID={`rename-attachment-btn-${idx()}`}
                            icon="pencil"
                            size="sm"
                            tooltip={tip(t("build.attachments.renameTooltip"))}
                            onPress={() => {
                              renamingAttachmentIdx.set(idx());
                              renamingAttachmentName.set(att().name ?? att().export_name);
                            }}
                          />
                          <IconBtn
                            testID={`remove-attachment-btn-${idx()}`}
                            icon="trash"
                            size="sm"
                            tone="destructive"
                            tooltip={tip(t("build.attachments.removeTooltip"))}
                            onPress={() => handleRemoveAttachment(idx())}
                          />
                        </View>
                      </If>
                    </View>
                  )}
                </Each>
              </View>
            </Scroll>
          </If>
        </View>
      </If>

      {/* F. Generator Detail View (P1-4 unified header) */}
      <If when={selection().kind === "generator"}>
        {(() => {
          const file = () =>
            selection().kind === "generator" ? (selection() as { kind: "generator"; file: string }).file : "";
          const genStem = () => generatorInfos().find((g) => g.file_name === file())?.name ?? file();
          return (
            <View style={{ flex: 1, minHeight: 0 }}>
              <InlineFileEditor
                problemId={s.props.problemId}
                relPath={`generators/${file()}`}
                readOnly={s.props.readOnly}
                refreshKey={fileRefreshKey()}
                title={genStem()}
                icon="sparkles"
                extraActions={
                  !s.props.readOnly ? (
                    <IconBtn
                      testID="generator-delete-btn"
                      icon="trash"
                      tone="muted-foreground"
                      tooltip={tip(t("build.menu.deleteGenerator"))}
                      onPress={() => {
                        const f = file();
                        const stem = genStem();
                        pendingDelete.set({
                          kind: "generator",
                          file: f,
                          stem,
                          refBatchCount: countReferencingBatches(stem),
                        });
                      }}
                    />
                  ) : undefined
                }
                onSaved={() => {
                  finishedReport.set(undefined);
                  s.props.onRefreshPackage();
                }}
                onOpenExternal={openExternal}
              />
            </View>
          );
        })()}
      </If>

      {/* G. Solution Detail View (P1-4 unified header) */}
      <If when={selection().kind === "solution"}>
        {(() => {
          const solName = () =>
            selection().kind === "solution" ? (selection() as { kind: "solution"; name: string }).name : "";
          const spec = () => solutionSpecs().find((sp) => sp.name === solName());
          const role = () => spec()?.role ?? "alt";
          const roleLabel = () =>
            role() === "main"
              ? t("build.role.main")
              : role() === "alt"
                ? t("build.role.alt")
                : t("build.role.wrong");

          return (
            <View style={{ flex: 1, minHeight: 0 }}>
              <If when={spec()?.source_rel}>
                {(rel) => (
                  <InlineFileEditor
                    problemId={s.props.problemId}
                    relPath={rel()}
                    readOnly={s.props.readOnly}
                    refreshKey={fileRefreshKey()}
                    title={solName()}
                    icon={role() === "main" ? "crown" : "code"}
                    badge={roleLabel()}
                    extraActions={
                      !s.props.readOnly && spec() ? (
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                          <AppMenu
                            align="end"
                            minWidth={184}
                            entries={[
                              ...(!spec()!.is_main
                                ? [{ id: "set_main", label: t("build.programs.setMain"), icon: "crown" as IconName }]
                                : []),
                              ...EXPECT_PRESETS.map((preset) => ({
                                id: `expect:${preset.join(",")}`,
                                label: `${t("build.programs.expectPrefix")} ${preset.join(" / ")}`,
                                checked: spec()!.expected.join(",") === preset.join(","),
                                disabled: spec()!.is_main && preset.join(",") !== "AC",
                              })),
                            ]}
                            onSelect={(id) => {
                              if (id === "set_main") {
                                handleSolutionConfig(solName(), true, ["AC"]);
                              } else if (id.startsWith("expect:")) {
                                const exp = id.slice("expect:".length).split(",");
                                handleSolutionConfig(solName(), null, exp);
                              }
                            }}
                            trigger={
                              <View
                                testID={`solution-config-trigger-${solName()}`}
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
                                <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                                  {`${t("build.programs.expectPrefix")} ${spec()!.expected.join("/")}`}
                                </Text>
                                <Icon name="chevronDown" size="sm" tone="muted-foreground" />
                              </View>
                            }
                          />
                          <If when={subtasks().length > 0 && !spec()!.is_main}>
                            <Btn
                              testID={`solution-scoring-btn-${solName()}`}
                              label={
                                formatScoreExpect(spec()!.score)
                                  ? t("build.scoring.buttonValue", { score: formatScoreExpect(spec()!.score)! })
                                  : t("build.scoring.button")
                              }
                              icon="scale"
                              variant="outline"
                              onPress={() => scoringModalSolution.set(solName())}
                            />
                          </If>
                          <IconBtn
                            testID="solution-delete-btn"
                            icon="trash"
                            tone="muted-foreground"
                            tooltip={tip(t("build.menu.deleteSolution"))}
                            onPress={() => pendingDelete.set({ kind: "solution", name: solName() })}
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
    </>
  );
}

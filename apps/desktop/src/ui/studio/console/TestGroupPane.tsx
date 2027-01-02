import { Scroll, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Icon } from "../../Icon";
import { t } from "../../i18n";
import { Btn, FOCUS_RING, IconBtn, Segmented, tip, TruncText } from "../../kit";
import { SectionEmpty } from "../../layout";
import { AppMenu } from "../../Menu";
import { MONO } from "../../theme";
import { InlineFileEditor } from "../BuildDetailPane";
import { canInlineEditTest, formatBytesCompact, matchSelfTestResult } from "../buildLogic";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "../../tokens";
import type { BuildConsoleState, TestPaneTab } from "./consoleState";

/**
 * Right-pane test authoring views:
 * - Logical Test Group Detail View (`testGroup`), including inline generator batch editor
 * - Self-Tests Logical Group View (`selfTests`)
 */
export function TestGroupPane(props: { state: BuildConsoleState }) {
  const s = props.state;
  const {
    isZh,
    selection,
    testPaneTab,
    testPreview,
    fileRefreshKey,
    batchEditGen,
    batchEditArgs,
    batchEditRepeat,
    batchEditTag,
    batchSaved,
    deleteRuleIndex,
    pendingDelete,
    finishedReport,
    activeReport,
    generatorNames,
    testRows,
    testGroups,
    selfTestFiles,
    subtasks,
    openExternal,
    handleSaveBatchRule,
    handleSetTestSubtask,
  } = s;

  return (
    <>
      {/* B. Logical Test Group Detail View (P1-4 unified grammar + dropdown selector + inline batch editor) */}
      <If when={selection().kind === "testGroup"}>
        {(() => {
          const curSel = () =>
            selection().kind === "testGroup"
              ? (selection() as { kind: "testGroup"; groupId: string; testIndex: number })
              : undefined;
          const activeGroup = () => testGroups().find((g) => g.id === curSel()?.groupId);
          const activeIdx = () => curSel()?.testIndex ?? activeGroup()?.tests[0]?.index ?? 1;
          const row = () => testRows().find((r) => r.index === activeIdx());
          const prev = () => testPreview();
          const fileRel = () => prev()?.fileRel ?? null;
          const ruleIdx = () => activeGroup()?.ruleIndex ?? prev()?.ruleIndex ?? null;
          const directlyEditable = () =>
            !s.props.readOnly && testPaneTab() === "input" && canInlineEditTest(prev()) && Boolean(fileRel());
          const isGenBatch = () => Boolean(activeGroup()?.kind === "rule" && activeGroup()?.genCmd && ruleIdx() != null);

          const paneItems = () => {
            const p = prev();
            const items: { value: TestPaneTab; label: string }[] = [
              { value: "input", label: t("build.tests.inputTab") },
            ];
            if (p?.ansAvailable && p.ansSource === "manual_sample") {
              items.push({ value: "sample_ans", label: t("build.tests.sampleAnsTab") });
            }
            if (p?.stdOutputAvailable || (p?.ansAvailable && p.ansSource === "std")) {
              items.push({ value: "std_out", label: t("build.tests.stdOutTab") });
            }
            return items;
          };
          const activeContent = () => {
            const p = prev();
            const tab = testPaneTab();
            if (!p?.ok) return { head: "", tail: "", truncated: false, bytes: 0, linesExact: undefined as number | undefined, omitted: undefined as number | undefined };
            if (tab === "sample_ans") {
              return { head: p.ansHead, tail: p.ansTail, truncated: p.ansTruncated, bytes: p.ansSizeBytes, linesExact: p.ansTotalLines ?? undefined, omitted: undefined };
            }
            if (tab === "std_out") {
              if (p.stdOutputAvailable) {
                return { head: p.stdOutputHead, tail: p.stdOutputTail, truncated: p.stdOutputTruncated, bytes: p.stdOutputSizeBytes, linesExact: undefined, omitted: undefined };
              }
              return { head: p.ansHead, tail: p.ansTail, truncated: p.ansTruncated, bytes: p.ansSizeBytes, linesExact: p.ansTotalLines ?? undefined, omitted: undefined };
            }
            return {
              head: p.head,
              tail: p.tail,
              truncated: p.truncated,
              bytes: p.sizeBytes,
              linesExact: p.totalLinesExact ?? (p.totalLines > 0 ? p.totalLines : undefined),
              omitted: p.omittedBytes ?? undefined,
            };
          };

          const testDropdownSelector = () =>
            (activeGroup()?.tests.length ?? 0) > 1 ? (
              <AppMenu
                align="end"
                minWidth={200}
                entries={(activeGroup()?.tests ?? []).map((item) => ({
                  id: String(item.index),
                  label: `#${String(item.index).padStart(2, "0")} ${item.name}`,
                  checked: item.index === activeIdx(),
                }))}
                onSelect={(id) => {
                  const nextIdx = Number.parseInt(id, 10);
                  if (!Number.isNaN(nextIdx)) {
                    selection.set({
                      kind: "testGroup",
                      groupId: activeGroup()!.id,
                      testIndex: nextIdx,
                    });
                  }
                }}
                trigger={
                  <View
                    testID="batch-test-dropdown"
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
                      {`#${String(activeIdx()).padStart(2, "0")} ${row()?.name ?? ""}`}
                    </Text>
                    <Icon name="chevronDown" size="sm" tone="muted-foreground" />
                  </View>
                }
              />
            ) : undefined;

          const testSubtaskDropdown = () => {
            const rIdx = ruleIdx();
            if (s.props.readOnly || rIdx == null || subtasks().length === 0) return undefined;
            const curSub = activeGroup()?.subtask ?? row()?.subtask ?? null;
            return (
              <AppMenu
                align="end"
                minWidth={172}
                entries={[
                  { id: "__none__", label: t("build.subtasks.assignNone"), checked: curSub == null },
                  ...subtasks().map((sub) => ({
                    id: sub.id,
                    label: `${t("build.table.subtaskHeader", { id: sub.id })}  (${sub.score})`,
                    checked: curSub === sub.id,
                  })),
                ]}
                onSelect={(id) => handleSetTestSubtask(rIdx, id === "__none__" ? null : id)}
                trigger={
                  <View
                    testID="test-subtask-dropdown"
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
                      {curSub ? t("build.table.subtaskHeader", { id: curSub }) : t("build.subtasks.assignNone")}
                    </Text>
                    <Icon name="chevronDown" size="sm" tone="muted-foreground" />
                  </View>
                }
              />
            );
          };

          const deleteRuleBtn = () => {
            if (s.props.readOnly) return undefined;
            if (activeGroup()?.kind === "samples") {
              return (
                <IconBtn
                  testID="sample-delete-btn"
                  icon="trash"
                  tone="muted-foreground"
                  tooltip={tip(t("build.delete.sampleTooltip"))}
                  onPress={() => pendingDelete.set({ kind: "sample", sampleIndex: activeIdx() })}
                />
              );
            }
            if (ruleIdx() != null) {
              return (
                <IconBtn
                  testID="test-delete-rule-btn"
                  icon="trash"
                  tone="muted-foreground"
                  tooltip={tip(t("build.tests.deleteRule"))}
                  onPress={() => deleteRuleIndex.set(ruleIdx()!)}
                />
              );
            }
            return undefined;
          };

          return (
            <View style={{ flex: 1, minHeight: 0 }}>
              {/* Validator failure callout */}
              <If when={row()?.validator_ok === false}>
                <View
                  style={{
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
                  class="border-b-border bg-muted/70"
                >
                  <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                    <Icon name="circleAlert" size="sm" tone="destructive" />
                    <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-destructive">
                      {t("build.tests.validatorFailed")}
                    </Text>
                    <If when={!!row()?.validator_message}>
                      <TruncText style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                        {row()!.validator_message!}
                      </TruncText>
                    </If>
                  </View>
                  <Btn
                    label={t("build.tests.openValidator")}
                    icon="shieldCheck"
                    variant="ghost"
                    onPress={() => selection.set({ kind: "validator" })}
                  />
                </View>
              </If>

              {/* Directly editable small hand/sample test -> Unified InlineFileEditor (NO dual 编辑/完成 mode!) */}
              <If
                when={directlyEditable()}
                else={
                  <View style={{ flex: 1, minHeight: 0 }}>
                    {/* Unified Detail Header for non-editable / generated / large / output views */}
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
                      <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                          <Icon
                            name={activeGroup()?.kind === "samples" ? "fileText" : isGenBatch() ? "sparkles" : "database"}
                            size="sm"
                            tone="secondary-foreground"
                          />
                          <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }} class="text-foreground">
                            {`#${String(activeIdx()).padStart(2, "0")} ${row()?.name ?? prev()?.name ?? ""}`}
                          </Text>
                        </View>
                        <If when={fileRel() || activeGroup()?.genCmd}>
                          <TruncText style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
                            {fileRel() ?? activeGroup()?.genCmd ?? ""}
                          </TruncText>
                        </If>
                      </View>

                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}>
                        {testSubtaskDropdown()}
                        {testDropdownSelector()}
                        <If when={paneItems().length > 1}>
                          <Segmented
                            items={paneItems()}
                            value={testPaneTab()}
                            onChange={(v) => testPaneTab.set(v)}
                            itemWidth={isZh() ? 86 : 98}
                          />
                        </If>
                        <If when={fileRel()}>
                          {(rel) => (
                            <Btn
                              label={t("build.quickEdit.openExternal")}
                              icon="folderOpen"
                              variant="ghost"
                              onPress={() => openExternal(rel())}
                            />
                          )}
                        </If>
                        {deleteRuleBtn()}
                      </View>
                    </View>

                    {/* P1-4 Inline Generator Batch Config Bar (editable generator / args / repeat / tag) */}
                    <If when={isGenBatch() && !s.props.readOnly}>
                      <View
                        testID="generator-batch-editor-bar"
                        style={{
                          paddingLeft: SPACE[20],
                          paddingRight: SPACE[16],
                          paddingTop: SPACE[8],
                          paddingBottom: SPACE[8],
                          borderBottomWidth: 1,
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[8],
                          flexWrap: "wrap",
                        }}
                        class="border-border bg-background/70"
                      >
                        <AppMenu
                          align="start"
                          minWidth={180}
                          entries={generatorNames().map((g) => ({
                            id: g,
                            label: g,
                            checked: g === batchEditGen(),
                          }))}
                          onSelect={(id) => batchEditGen.set(id)}
                          trigger={
                            <View
                              class={`border border-border bg-card hover:bg-muted ${FOCUS_RING}`}
                              style={{ height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[6], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[4] }}
                            >
                              <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                                {batchEditGen() || t("build.tests.genModalGenerator")}
                              </Text>
                              <Icon name="chevronDown" size="sm" tone="muted-foreground" />
                            </View>
                          }
                        />
                        <Input
                          value={batchEditArgs()}
                          autoCapitalize="none"
                          autoCorrect={false}
                          placeholder="-n 100 {i}"
                          onChange={(e) => batchEditArgs.set(e.value)}
                          onSubmit={handleSaveBatchRule}
                          class="flex-1 min-w-[140px] h-7 px-2 rounded-md border border-border bg-card text-[12px] text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring"
                          style={{ fontFamily: MONO }}
                        />
                        <Input
                          value={batchEditRepeat()}
                          keyboardType="number-pad"
                          onChange={(e) => batchEditRepeat.set(e.value)}
                          onSubmit={handleSaveBatchRule}
                          class="w-14 h-7 px-2 rounded-md border border-border bg-card text-[12px] text-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring"
                          style={{ fontVariant: ["tabular-nums"] }}
                        />
                        <Input
                          value={batchEditTag()}
                          autoCapitalize="none"
                          autoCorrect={false}
                          placeholder={t("build.tests.genModalTag")}
                          onChange={(e) => batchEditTag.set(e.value)}
                          onSubmit={handleSaveBatchRule}
                          class="w-24 h-7 px-2 rounded-md border border-border bg-card text-[12px] text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring"
                        />
                        <Btn
                          testID="batch-rule-save-btn"
                          label={batchSaved.active() ? t("build.batch.updated") : t("build.batch.update")}
                          icon="check"
                          variant="outline"
                          style={{ minWidth: 82 }}
                          onPress={handleSaveBatchRule}
                        />
                      </View>
                    </If>

                    {/* Bounded Preview with P1-1 maxWidth: 560 (~72ch) for small previews */}
                    <Scroll style={{ flex: 1, minHeight: 0 }} contentStyle={{ padding: SPACE[20], gap: SPACE[12] }}>
                      <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                        {activeContent().linesExact != null
                          ? `${formatBytesCompact(activeContent().bytes)}   ${t("build.tests.linesCount", { count: activeContent().linesExact! })}`
                          : formatBytesCompact(activeContent().bytes)}
                      </Text>

                      <If when={activeContent().truncated}>
                        <View
                          testID="test-truncation-banner"
                          style={{ paddingLeft: SPACE[12], paddingRight: SPACE[12], paddingTop: SPACE[6], paddingBottom: SPACE[6], borderRadius: RADIUS.sm, maxWidth: 680 }}
                          class="bg-muted/70"
                        >
                          <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                            {activeContent().omitted != null
                              ? t("build.tests.truncatedWithOmitted", { bytes: formatBytesCompact(activeContent().omitted!) })
                              : t("build.tests.truncatedBanner")}
                          </Text>
                        </View>
                      </If>

                      <View
                        style={{
                          padding: SPACE[12],
                          borderRadius: RADIUS.sm,
                          maxWidth: activeContent().truncated ? 820 : 560,
                        }}
                        class="bg-muted/70"
                      >
                        <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
                          {activeContent().head || t("build.tests.emptyContent")}
                        </Text>
                        <If when={activeContent().truncated && activeContent().tail.length > 0}>
                          <View style={{ paddingTop: SPACE[8], paddingBottom: SPACE[8] }}>
                            <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO }} class="text-muted-foreground">
                              {"…"}
                            </Text>
                          </View>
                          <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
                            {activeContent().tail}
                          </Text>
                        </If>
                      </View>
                    </Scroll>
                  </View>
                }
              >
                <InlineFileEditor
                  problemId={s.props.problemId}
                  relPath={fileRel()!}
                  readOnly={s.props.readOnly}
                  refreshKey={fileRefreshKey()}
                  title={`#${String(activeIdx()).padStart(2, "0")} ${row()?.name ?? prev()?.name ?? ""}`}
                  icon={activeGroup()?.kind === "samples" ? "fileText" : "database"}
                  extraActions={
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                      {testSubtaskDropdown()}
                      {testDropdownSelector()}
                      <If when={paneItems().length > 1}>
                        <Segmented
                          items={paneItems()}
                          value={testPaneTab()}
                          onChange={(v) => testPaneTab.set(v)}
                          itemWidth={isZh() ? 86 : 98}
                        />
                      </If>
                      {deleteRuleBtn()}
                    </View>
                  }
                  onSaved={() => {
                    finishedReport.set(undefined);
                    s.props.onRefreshPackage();
                  }}
                  onOpenExternal={openExternal}
                />
              </If>
            </View>
          );
        })()}
      </If>

      {/* C. Self-Tests Logical Group View (P1-4 unified header + crisp status dots) */}
      <If when={selection().kind === "selfTests"}>
        {(() => {
          const activeRel = () => {
            const sel = selection();
            if (sel.kind !== "selfTests") return undefined;
            return sel.relPath ?? selfTestFiles()[0];
          };
          return (
            <View style={{ flex: 1, minHeight: 0 }}>
              <If
                when={selfTestFiles().length > 0 && !!activeRel()}
                else={
                  <SectionEmpty message={t("build.tests.selfTestsEmpty")} style={{ flex: 1 }} />
                }
              >
                <InlineFileEditor
                  problemId={s.props.problemId}
                  relPath={activeRel()!}
                  readOnly={s.props.readOnly}
                  refreshKey={fileRefreshKey()}
                  title={t("build.tree.selfTests")}
                  icon="shieldCheck"
                  extraActions={
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                      <AppMenu
                        align="end"
                        minWidth={210}
                        entries={selfTestFiles().map((rel) => ({
                          id: rel,
                          label: rel.split("/").slice(-2).join("/"),
                          checked: rel === activeRel(),
                        }))}
                        onSelect={(id) => selection.set({ kind: "selfTests", relPath: id })}
                        trigger={
                          <View
                            class={`border border-border bg-card hover:bg-muted ${FOCUS_RING}`}
                            style={{
                              height: CONTROL.md,
                              paddingLeft: SPACE[8],
                              paddingRight: SPACE[8],
                              borderRadius: RADIUS.sm,
                              flexDirection: "row",
                              alignItems: "center",
                              gap: SPACE[6],
                            }}
                          >
                            <If when={matchSelfTestResult(activeRel()!, activeReport()?.self_tests)?.passed === false}>
                              <View style={{ width: 6, height: 6, borderRadius: RADIUS.xs, flexShrink: 0 }} class="bg-destructive" />
                            </If>
                            <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                              {activeRel()!.split("/").slice(-2).join("/")}
                            </Text>
                            <Icon name="chevronDown" size="sm" tone="muted-foreground" />
                          </View>
                        }
                      />
                      <If when={!s.props.readOnly}>
                        <IconBtn
                          testID="selftest-delete-btn"
                          icon="trash"
                          tone="muted-foreground"
                          tooltip={tip(t("build.delete.selfTestTooltip"))}
                          onPress={() => pendingDelete.set({ kind: "selfTest", relPath: activeRel()! })}
                        />
                      </If>
                    </View>
                  }
                  onSaved={() => {
                    finishedReport.set(undefined);
                    s.props.onRefreshPackage();
                  }}
                  onOpenExternal={openExternal}
                />
              </If>
            </View>
          );
        })()}
      </If>
    </>
  );
}

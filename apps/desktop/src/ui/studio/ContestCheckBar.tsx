// The contest studio's unified check control in the title bar (Phase 8E-Craft D-9):
// merges the contest status indicator and check menu into a single `[● 检查 N]` button.
// Progress stays inside the button (`检查中 2/4`, pressing cancels) and in the outline marks.

import { computed, Scroll, signal, Text, View } from "nsh";
import { Popover } from "nsh/base";
import { t } from "../i18n";
import { Btn, FOCUS_RING, tip, TruncText } from "../kit";
import { Modal } from "../Modal";
import type { UiError } from "../errors";
import { goSettings } from "../store/navigation";
import { compilerMissing, ensureToolchainLoaded } from "../store/plugins";
import { popoverShadow } from "../theme";
import {
  cancelContestCheck,
  contestBatch,
  contestCheck,
  exportCheckReport,
  idsToCheck,
  runTesterFolder,
  startContestCheck,
  testerResults,
  testerRunning,
} from "./contestCheck";
import { StatusMark, StatusPopoverContent } from "./StatusSlot";
import { contestStatusModel, markForAuditRow } from "./statusLogic";

import {
  anchorOrigin,
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  LINE_HEIGHT,
  overlayTransform,
  overlayTransition,
  popupEndingStyle,
  popupStartingStyle,
  RADIUS,
  SPACE,
  type AnchorPlacement,
} from "../tokens";

const notice = signal<UiError | undefined>(undefined);
const statusOpen = signal(false);
const folderIntroOpen = signal(false);

export function ContestCheckBar(props: {
  contestId: string;
  readOnly: boolean;
  onGoProblem: (problemId: string) => void;
}) {
  ensureToolchainLoaded();

  const state = computed(() => (contestCheck()?.contestId === props.contestId ? contestCheck() : undefined));
  const batch = computed(() => {
    const b = contestBatch();
    return b?.running ? b : undefined;
  });

  const model = computed(() =>
    contestStatusModel(
      {
        report: state()?.report,
        // Progress lives in the button and the outline marks; the popover keeps the last summary.
        compilerMissing: compilerMissing(),
        error: notice() ?? state()?.error,
        tester: testerResults(),
      },
      { goProblem: props.onGoProblem, goSettings: () => goSettings("toolchain") },
    ),
  );

  // Count shown on `[● 检查 N]`: number of problems with issues, or number unchecked when no issues,
  // or policy violations when the audit policy fails without per-problem issues.
  const badgeCount = computed(() => {
    if (compilerMissing() || (notice() ?? state()?.error)) return 0;
    const report = state()?.report;
    const failOn = report?.policyResult?.failOn;
    const rows = (report?.problems ?? []).filter((r) => r.verificationStatus !== "statement_only");
    let issues = 0;
    let unchecked = 0;
    for (const r of rows) {
      const m = markForAuditRow(r, failOn);
      if (m === "issues") issues += 1;
      else if (m === "unchecked") unchecked += 1;
    }
    if (issues > 0) return issues;
    if (unchecked > 0) return unchecked;
    if (report?.policyResult?.passed === false) {
      return Math.max(1, report.policyResult.violations.length);
    }
    return 0;
  });

  const hasStatusBody = computed(
    () =>
      model().items.length > 0 ||
      model().reminders.length > 0 ||
      !!model().action ||
      !!model().details,
  );

  function run(all: boolean, mode: "verify" | "sanitize" = "verify") {
    if (props.readOnly) return;
    if (compilerMissing()) {
      statusOpen.set(true);
      return;
    }
    notice.set(undefined);
    const report = state()?.report;
    let ids = idsToCheck(report, all || mode === "sanitize");
    if (ids.length === 0 && !all) ids = idsToCheck(report, true);
    const err = startContestCheck(props.contestId, ids, mode, () => statusOpen.set(true));
    if (err) notice.set(err);
  }

  async function tryTesterCode() {
    folderIntroOpen.set(false);
    if (compilerMissing()) {
      statusOpen.set(true);
      return;
    }
    const err = await runTesterFolder(props.contestId, props.readOnly, () => statusOpen.set(true));
    if (err) notice.set(err);
  }

  const actualPlacement = signal<AnchorPlacement>("bottom");

  return (
    <View style={{ flexDirection: "row", alignItems: "center", flexShrink: 0 }}>
      <If
        when={!batch() && !testerRunning()}
        else={
          <Btn
            testID="contest-check-cancel"
            label={
              batch()
                ? t("contestCheck.checking", { done: batch()!.completed, total: batch()!.total })
                : t("build.external.running")
            }
            icon={batch() ? "x" : undefined}
            variant="outline"
            disabled={!batch()}
            tooltip={batch() ? tip(t("common.cancel")) : undefined}
            onPress={() => cancelContestCheck()}
          />
        }
      >
        <Popover
          open={statusOpen()}
          onOpenChange={(e) => {
            if (!e.open && notice()) notice.set(undefined);
            statusOpen.set(e.open);
          }}
          placement="bottom"
          align="end"
          offset={6}
          onPosition={(e) => actualPlacement.set(e.placement)}
          onClose={() => actualPlacement.set("bottom")}
          popupClass="bg-popover border border-border"
          popupStyle={{
            width: 340,
            maxHeight: 440,
            borderRadius: RADIUS.lg,
            boxShadow: popoverShadow(),
            transformOrigin: anchorOrigin(actualPlacement(), "end"),
            opacity: 1,
            transform: overlayTransform(true),
            ...overlayTransition(true),
          }}
          popupStartingStyle={popupStartingStyle()}
          popupEndingStyle={popupEndingStyle()}
          trigger={
            <View
              testID="contest-check-btn"
              tooltip={tip(model().label || t("contestCheck.check"))}
              class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
              style={{
                height: CONTROL.md,
                paddingLeft: model().mark !== "none" ? SPACE[8] : SPACE[12],
                paddingRight: SPACE[12],
                borderRadius: RADIUS.sm,
                flexDirection: "row",
                alignItems: "center",
                gap: SPACE[6],
                flexShrink: 0,
                ...colorTransition(),
              }}
            >
              <If when={model().mark !== "none"}>
                <StatusMark kind={model().mark} emphasis="slot" />
              </If>
              <Text style={{ fontSize: FONT_SIZE.body }} class="text-foreground">
                {t("contestCheck.check")}
              </Text>
              <If when={badgeCount() > 0}>
                <Text
                  testID="contest-check-count"
                  style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }}
                  class={model().mark === "issues" ? "text-destructive" : "text-muted-foreground"}
                >
                  {badgeCount()}
                </Text>
              </If>
            </View>
          }
        >
          <View style={{ padding: SPACE[6], gap: SPACE[4] }}>
            {/* Status summary + primary check trigger */}
            <View
              style={{
                flexDirection: "row",
                alignItems: "center",
                justifyContent: "space-between",
                gap: SPACE[8],
                paddingLeft: SPACE[8],
                paddingRight: SPACE[4],
                paddingTop: SPACE[4],
                paddingBottom: SPACE[4],
              }}
            >
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flex: 1, minWidth: 0 }}>
                <If when={model().mark !== "none"}>
                  <StatusMark kind={model().mark} emphasis="slot" />
                </If>
                <TruncText
                  style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis", fontVariant: ["tabular-nums"] }}
                  class={model().mark === "issues" ? "text-foreground" : "text-secondary-foreground"}
                >
                  {model().label || t("contestCheck.check")}
                </TruncText>
              </View>
              <Btn
                testID="contest-check-run"
                label={t("contestCheck.check")}
                size="sm"
                variant="outline"
                disabled={props.readOnly}
                onPress={() => {
                  statusOpen.set(false);
                  run(false);
                }}
              />
            </View>

            {/* Issues / unchecked / reminders / action / details */}
            <If when={hasStatusBody()}>
              <Scroll style={{ maxHeight: 240 }} contentStyle={{ gap: SPACE[2] }}>
                <StatusPopoverContent model={model()} onClose={() => statusOpen.set(false)} />
              </Scroll>
            </If>

            {/* Secondary check actions */}
            <View style={{ height: 1, marginTop: SPACE[2], marginBottom: SPACE[2] }} class="bg-border" />
            <CheckMenuRow
              label={t("contestCheck.recheckAll")}
              disabled={props.readOnly}
              onPress={() => {
                statusOpen.set(false);
                run(true);
              }}
            />
            <CheckMenuRow
              label={t("contestCheck.memoryCheck")}
              disabled={props.readOnly}
              onPress={() => {
                statusOpen.set(false);
                run(true, "sanitize");
              }}
            />
            <CheckMenuRow
              label={t("contestCheck.tryTesterCode")}
              onPress={() => {
                statusOpen.set(false);
                folderIntroOpen.set(true);
              }}
            />
            <View style={{ height: 1, marginTop: SPACE[2], marginBottom: SPACE[2] }} class="bg-border" />
            <CheckMenuRow
              label={t("contestCheck.exportReport")}
              disabled={!state()?.markdown}
              onPress={() => {
                statusOpen.set(false);
                void exportCheckReport(props.contestId).then((err) => {
                  if (err) notice.set(err);
                });
              }}
            />
          </View>
        </Popover>
      </If>

      {/* One sentence before the folder picker: what the folder should look like (§4.1). */}
      <Modal open={folderIntroOpen()} onClose={() => folderIntroOpen.set(false)} width={400} testID="tester-folder-intro">
        <View style={{ padding: SPACE[16], gap: SPACE[16] }}>
          <Text style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {t("contestCheck.tryTesterCode").replace("…", "")}
          </Text>
          <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.strong }} class="text-secondary-foreground">
            {t("contestCheck.folderIntro")}
          </Text>
          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn label={t("common.cancel")} onPress={() => folderIntroOpen.set(false)} />
            <Btn testID="tester-folder-continue" label={t("contestCheck.folderContinue")} variant="primary" onPress={() => void tryTesterCode()} />
          </View>
        </View>
      </Modal>
    </View>
  );
}

function CheckMenuRow(props: { label: string; disabled?: boolean; onPress: () => void }) {
  return (
    <View
      disabled={props.disabled}
      onPress={() => !props.disabled && props.onPress()}
      class={props.disabled ? "" : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={{
        height: CONTROL.lg,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        opacity: props.disabled ? 0.45 : 1,
        ...colorTransition(),
      }}
    >
      <Text style={{ fontSize: FONT_SIZE.body }} class="text-foreground">
        {props.label}
      </Text>
    </View>
  );
}

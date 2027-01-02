// What the contests space and the studio share about a contest: its composition
// statistics (difficulty bands and tag counts), finalizing (定稿), and the confirmation
// before editing a finalized one again, listing what changed since (GUI only, never MCP).

import { cleanup, computed, Scroll, signal, Text, View } from "nsh";
import type { PreviewDiagnostic } from "xcpc-workstation/native";
import { t } from "./i18n";
import { Btn, Chip, TruncText } from "./kit";
import { ErrorDisplay } from "./ErrorDisplay";
import { DialogHeader, Modal } from "./Modal";
import { diffKind, difficultyLabel } from "./logic";
import { MONO } from "./theme";
import { errorOf, type UiError } from "./errors";
import { preview } from "./store/bridge";
import { unfreezeFor } from "./store/studio";
import { activeRevision, info, refresh } from "./store/workspace";

import { FONT_SIZE, FONT_WEIGHT, RADIUS, SPACE, TYPE } from "./tokens";

/** Displays a Core band label (`"1200-1599"`) with an en dash. */
/** Mini horizontal bar chart over the 5 difficulty levels (Phase 11E): only levels with problems,
 *  one brand color, bar length = count. Studio compact mode adds the top tags below. */
export function ContestStats(props: { id: string; compact?: boolean; active?: boolean }) {
  const rev = activeRevision(() => props.active ?? true);
  const stats = computed(() => {
    void rev();
    return preview.contestStats(props.id);
  });
  const ratedBuckets = computed(() =>
    (stats().difficultyLevels ?? [])
      .map((count, i) => ({ level: i + 1, count }))
      .filter((b) => b.count > 0),
  );
  const hasRatedProblems = () => ratedBuckets().length > 0;
  const maxCount = () => Math.max(1, ...ratedBuckets().map((b) => b.count));
  const bars = (
    <View testID="contest-difficulty-bars" style={{ gap: SPACE[4], minWidth: 0, maxWidth: 360 }}>
      <Each of={ratedBuckets()} key={(b) => String(b.level)}>
        {(b) => (
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <Text style={{ ...TYPE.caption, width: 72, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
              {difficultyLabel(b().level)}
            </Text>
            <View style={{ flex: 1, height: SPACE[6] }}>
              <View
                class="bg-primary"
                style={{ width: `${(b().count / maxCount()) * 100}%`, height: SPACE[6], borderRadius: RADIUS.xs }}
              />
            </View>
            <Text style={{ ...TYPE.caption, width: 20, textAlign: "right", fontVariant: ["tabular-nums"] }} class="text-foreground">
              {String(b().count)}
            </Text>
          </View>
        )}
      </Each>
    </View>
  );
  if (props.compact) {
    const tags = (
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4], minWidth: 0 }}>
        <Each of={stats().tagCounts.slice(0, 8)} key={(t) => t.tag}>
          {(t) => <Chip label={`${t().tag} ${t().count}`} />}
        </Each>
      </View>
    );
    return (
      <If when={hasRatedProblems() || stats().tagCounts.length > 0}>
        <View style={{ gap: SPACE[8] }}>
          <If when={hasRatedProblems()}>{bars}</If>
          <If when={stats().tagCounts.length > 0}>{tags}</If>
        </View>
      </If>
    );
  }
  return <If when={hasRatedProblems()}>{bars}</If>;
}

/** Freezing a contest: in flight, delayed visibility (>=150 ms), and what stopped it (preflight findings, a rule). */
export function createFreeze() {
  const busy = signal(false);
  const busyVisible = signal(false);
  const error = signal<UiError | undefined>(undefined);
  const findings = signal<PreviewDiagnostic[]>([]);
  let timer: number | undefined;
  cleanup(() => clearTimeout(timer));

  function reset() {
    error.set(undefined);
    findings.set([]);
  }

  async function freeze(id: string) {
    if (busy()) return;
    busy.set(true);
    busyVisible.set(false);
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (busy()) busyVisible.set(true);
    }, 150);
    error.set(undefined);
    findings.set([]);
    const res = await preview.freezeContest(id);
    clearTimeout(timer);
    busy.set(false);
    busyVisible.set(false);
    if (!res.ok || !res.frozen) {
      const blocking = res.diagnostics.filter((d) => d.severity === "error");
      findings.set(blocking.length > 0 ? blocking : res.diagnostics);
      error.set(
        res.code
          ? errorOf({ ok: false, code: res.code, error: res.error }, t("ctx.freeze"))
          : { context: t("ctx.freeze"), error: res.error, code: blocking.length > 0 ? "preflight" : undefined },
      );
    }
    refresh();
  }
  return { busy, busyVisible, error, findings, freeze, reset };
}

export type Freeze = ReturnType<typeof createFreeze>;

/** The message for a freeze stopped by preflight findings. */
export function freezeBlockedCopy(n: number): string {
  return n === 1 ? t("contests.freezeBlockedOne") : t("contests.freezeBlockedMany", { count: n });
}

/** The confirmation before unfreezing: what differs between the snapshot and the library. */
export function UnfreezeDialog() {
  const error = signal<UiError | undefined>(undefined);
  const diff = computed(() => {
    const id = unfreezeFor();
    return id ? preview.unfreezeDiff(id) : undefined;
  });
  const diffFailed = () => diff() !== undefined && !diff()!.ok;
  const name = () => info().contests.find((c) => c.id === unfreezeFor())?.name ?? unfreezeFor() ?? "";
  const close = () => {
    error.set(undefined);
    unfreezeFor.set(undefined);
  };
  const confirm = () => {
    if (diffFailed() || info().readOnly) return;
    const id = unfreezeFor();
    if (!id) return;
    const res = preview.unfreezeContest(id);
    if (!res.ok) {
      error.set(errorOf(res, t("ctx.unfreeze")));
      return;
    }
    refresh();
    close();
  };
  const displayedError = () => error() ?? (diffFailed() ? { code: diff()!.code, error: diff()!.error } : undefined);
  return (
    <Modal open={unfreezeFor() !== undefined} onClose={close} width={460} testID="dialog-unfreeze">
      <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
        <DialogHeader
          icon="lockOpen"
          title={t("contests.unfreeze.title", { name: name() })}
          description={
            diffFailed()
              ? t("contests.unfreeze.diffFailed")
              : (diff()?.diffs.length ?? 0) > 0
                ? t("contests.unfreeze.hasDiff")
                : t("contests.unfreeze.noDiff")
          }
        />
        <If when={!diffFailed() && (diff()?.diffs.length ?? 0) > 0}>
          {/* token-exempt: aligned with 32px icon + 12px gap */}
          <View style={{ marginLeft: 44, borderRadius: RADIUS.md, overflow: "hidden" }} class="bg-muted">
            <Scroll style={{ maxHeight: 220 }}>
              <View style={{ gap: SPACE[8], padding: SPACE[12] }}>
                <Each of={diff()?.diffs ?? []} key={(d) => d.label}>
                  {(d) => (
                    <View style={{ gap: SPACE[2] }}>
                      <View style={{ flexDirection: "row", gap: SPACE[8] }}>
                        <Text style={{ fontSize: FONT_SIZE.body, fontVariant: ["tabular-nums"], width: 16, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">{d().label}</Text>
                        <Text style={{ fontSize: FONT_SIZE.body, flex: 1 }} class="text-foreground">{d().kinds.map(diffKind).join(t("diff.listSeparator"))}</Text>
                      </View>
                      <Each of={d().changedFiles.slice(0, 6)} key={(f) => f}>
                        {(f) => (
                          <TruncText
                            style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, marginLeft: SPACE[24], numberOfLines: 1, textOverflow: "ellipsis" }}
                            class="text-muted-foreground"
                          >
                            {f()}
                          </TruncText>
                        )}
                      </Each>
                      <If when={d().changedFiles.length > 6}>
                        <Text style={{ fontSize: FONT_SIZE.caption, marginLeft: SPACE[24], fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                          {t("contests.unfreeze.moreFiles", { count: d().changedFiles.length })}
                        </Text>
                      </If>
                    </View>
                  )}
                </Each>
              </View>
            </Scroll>
          </View>
        </If>
        <ErrorDisplay error={displayedError()} slot />
        <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
          <Btn label={t("common.cancel")} variant="ghost" onPress={close} />
          <Btn label={t("contests.reopen")} variant="primary" disabled={diffFailed() || info().readOnly} onPress={confirm} testID="confirm-unfreeze" />
        </View>
      </View>
    </Modal>
  );
}

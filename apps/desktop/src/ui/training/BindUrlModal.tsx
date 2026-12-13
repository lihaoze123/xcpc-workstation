// Shared OJ contest / problem link binding modal (Phase 13 P2 §5.2).
// Used by PracticeTab, BoardView contest detail, and VpView active topbar menu.

import { effect, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t } from "../i18n";
import { Btn, FieldLabel } from "../kit";
import { DialogHeader, Modal } from "../Modal";
import { bumpInfoRevision, preview, refresh } from "../store";
import { showToast } from "../Toast";
import { CONTROL, FONT_SIZE, RADIUS, SPACE } from "../tokens";
import type { BindContestReport } from "./types";

export type BindTarget = {
  kind: "contest" | "problem";
  contestId: string;
  label?: string;
  current: string;
};

export type BindResult = {
  ok: boolean;
  error?: string | null;
  reportJson?: string | null;
};

export interface BoundProblemEntry {
  url: string;
  platform?: string | null;
  id?: string | null;
  manual?: boolean;
}

export interface ContestBindingPayload {
  url: string;
  problems: Record<string, BoundProblemEntry>;
}

export interface ParsedBindContestReport extends BindContestReport {
  binding?: ContestBindingPayload | null;
}

export interface BindToastNotice {
  tone: "success" | "info";
  text: string;
}

export interface BindExecutionDeps {
  bindContest?: (contestId: string, url: string) => BindResult;
  bindProblem?: (contestId: string, label: string, url: string) => BindResult;
  notify?: (notice: BindToastNotice) => void;
  onRefresh?: () => void;
}

export interface BindExecutionOutcome {
  ok: boolean;
  error?: string;
  url: string;
  report: ParsedBindContestReport | null;
}

/** Parses `trainingBindContest`'s `reportJson` defensively. */
export function parseBindContestReport(reportJson: string | null | undefined): ParsedBindContestReport | null {
  if (!reportJson) return null;
  try {
    const parsed = JSON.parse(reportJson) as Partial<ParsedBindContestReport>;
    if (typeof parsed.matched !== "number" || typeof parsed.total !== "number") return null;
    return {
      matched: parsed.matched,
      total: parsed.total,
      unmatched_labels: Array.isArray(parsed.unmatched_labels) ? parsed.unmatched_labels : [],
      binding: parsed.binding ?? null,
    };
  } catch {
    return null;
  }
}

/** Computes the toast notice for a contest bind / unbind result (full match, partial match, or unbind). */
export function bindContestToastNotice(url: string, report: ParsedBindContestReport | null): BindToastNotice | null {
  if (!url.trim()) {
    return { tone: "info", text: t("training.practice.unboundToast") };
  }
  if (report && report.total > 0) {
    return report.matched >= report.total
      ? {
          tone: "success",
          text: t("training.practice.bindContestMatchedAll", { matched: report.matched, total: report.total }),
        }
      : {
          tone: "info",
          text: t("training.practice.bindContestMatchedPartial", { matched: report.matched, total: report.total }),
        };
  }
  return null;
}

/** Executes contest/problem binding, displays the unified Toast, and refreshes workspace + info state. */
export function executeBindTarget(
  target: BindTarget,
  rawUrl: string,
  deps: BindExecutionDeps = {},
): BindExecutionOutcome {
  const url = rawUrl.trim();
  const res =
    target.kind === "contest"
      ? (deps.bindContest ?? ((c, u) => preview.trainingBindContest(c, u)))(target.contestId, url)
      : (deps.bindProblem ?? ((c, l, u) => preview.trainingBindProblem(c, l, u)))(
          target.contestId,
          target.label ?? "",
          url,
        );
  if (!res.ok) {
    return { ok: false, error: res.error || t("training.practice.bindFailed"), url, report: null };
  }
  let report: ParsedBindContestReport | null = null;
  if (target.kind === "contest") {
    report = parseBindContestReport(res.reportJson);
    const notice = bindContestToastNotice(url, report);
    if (notice) (deps.notify ?? showToast)(notice);
  }
  if (deps.onRefresh) {
    deps.onRefresh();
  } else {
    refresh();
    bumpInfoRevision();
  }
  return { ok: true, url, report };
}

/** Shared URL prompt for 「关联 OJ 比赛」 and 「改链接」 on a VP problem. */
export function BindUrlModal(props: {
  target: BindTarget | null;
  onClose: () => void;
  bindContest?: (contestId: string, url: string) => BindResult;
  bindProblem?: (contestId: string, label: string, url: string) => BindResult;
  notify?: (notice: BindToastNotice) => void;
  onRefresh?: () => void;
  onSuccess?: (result: { target: BindTarget; url: string; report: ParsedBindContestReport | null }) => void;
}) {
  const value = signal("");
  const error = signal("");
  effect(() => {
    const target = props.target;
    if (target) {
      value.set(target.current);
      error.set("");
    }
  });
  const submitUrl = (rawUrl: string) => {
    const target = props.target;
    if (!target) return;
    const outcome = executeBindTarget(target, rawUrl, {
      bindContest: props.bindContest,
      bindProblem: props.bindProblem,
      notify: props.notify,
      onRefresh: props.onRefresh,
    });
    if (!outcome.ok) {
      error.set(outcome.error || t("training.practice.bindFailed"));
      return;
    }
    props.onSuccess?.({ target, url: outcome.url, report: outcome.report });
    props.onClose();
  };
  const submitCurrent = () => {
    if (!value().trim()) return;
    submitUrl(value());
  };
  return (
    <Modal open={Boolean(props.target)} onClose={props.onClose} width={480} testID="practice-bind-modal">
      <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
        <DialogHeader
          icon="link"
          title={
            props.target?.kind === "contest"
              ? t("training.practice.bindContest")
              : t("training.practice.editLinkOf", { label: props.target?.label ?? "" })
          }
          description={
            props.target?.kind === "contest"
              ? t("training.practice.bindContestDesc")
              : t("training.practice.editLinkDesc")
          }
        />
        <View style={{ gap: SPACE[6] }}>
          <FieldLabel label={t("training.practice.urlLabel")} />
          <View
            class="bg-background border border-border focus-within:border-input"
            style={{
              height: CONTROL.lg,
              borderRadius: RADIUS.sm,
              paddingLeft: SPACE[12],
              paddingRight: SPACE[12],
              justifyContent: "center",
            }}
          >
            <Input
              testID="practice-bind-input"
              class="bg-transparent text-foreground placeholder:text-muted-foreground"
              style={{ height: CONTROL.sm, fontSize: FONT_SIZE.caption }}
              value={value()}
              placeholder="https://…"
              autoFocus
              autoCapitalize="none"
              autoCorrect={false}
              onChange={(e) => {
                value.set(e.value);
                error.set("");
              }}
              onSubmit={submitCurrent}
            />
          </View>
          <If when={error()}>
            <Text testID="practice-bind-error" style={{ fontSize: FONT_SIZE.caption }} class="text-destructive">
              {error()}
            </Text>
          </If>
        </View>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], paddingTop: SPACE[4] }}>
          <If when={props.target?.current}>
            <Btn
              testID="practice-bind-clear"
              variant="ghost"
              size="lg"
              label={t("training.practice.unbind")}
              onPress={() => {
                value.set("");
                submitUrl("");
              }}
            />
          </If>
          <View style={{ flex: 1 }} />
          <Btn testID="practice-bind-cancel" variant="ghost" size="lg" label={t("common.cancel")} onPress={props.onClose} />
          <Btn
            testID="practice-bind-save"
            variant="primary"
            size="lg"
            label={t("training.manualLog.save")}
            disabled={!value().trim()}
            onPress={submitCurrent}
          />
        </View>
      </View>
    </Modal>
  );
}

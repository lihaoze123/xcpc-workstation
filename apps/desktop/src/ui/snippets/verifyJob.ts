// Shared snippet verification runner & poller (used by SnippetsView, SnippetStudio, and CommandPalette).

import { t } from "../i18n";
import { bumpSnippetsRevision } from "./snippetsStore";
import { preview } from "../store/bridge";
import { goSettings, spaceEnabled } from "../store/navigation";
import { openTrainingAchievements } from "../training/trainingRouteStore";
import { showErrorToast, showToast } from "../Toast";
import { fetchTrainingProgression, showNewlyUnlockedAchievementsToast } from "../training/progressionBridge";
import type { SnippetVerifyJobState } from "./types";

let activePollTimer: ReturnType<typeof setInterval> | undefined;

export function cancelSnippetVerifyPoll() {
  if (activePollTimer !== undefined) {
    clearInterval(activePollTimer);
    activePollTimer = undefined;
  }
}

export function runSnippetVerifyJob(opts: {
  mode: "single" | "cascade" | "all";
  slug: string | null;
  force: boolean;
  onStart?: () => void;
  onFinish?: (state: SnippetVerifyJobState | undefined) => void;
}): boolean {
  const res = preview.startSnippetVerify(opts.mode, opts.slug, opts.force);
  if (!res.ok) {
    showErrorToast(res, { fallbackKey: "snippets.error.actionFailed" });
    return false;
  }
  opts.onStart?.();
  cancelSnippetVerifyPoll();
  activePollTimer = setInterval(() => {
    const statusRes = preview.snippetVerifyStatus();
    const st = statusRes.ok ? (statusRes.state ?? undefined) : undefined;
    if (!st || st.running) return;
    cancelSnippetVerifyPoll();
    bumpSnippetsRevision();
    opts.onFinish?.(st);

    if (st.error) {
      showErrorToast(st, {
        action:
          st.errorCode === "no_compiler"
            ? { label: t("snippets.verify.goSettings"), run: () => goSettings("toolchain") }
            : undefined,
      });
      return;
    }

    const reports = st.reports ?? [];
    const failedReports = reports.filter((r) => r.status === "failed");
    const unavailableCases = reports.flatMap((r) => (r.cases ?? []).filter((c) => c.verdict === "UNAVAILABLE"));

    if (failedReports.length > 0) {
      showToast({
        tone: "issues",
        text: t("snippets.verify.doneIssues", { count: failedReports.length }),
      });
    } else if (unavailableCases.length > 0) {
      showToast({
        tone: "issues",
        text: t("snippets.verify.unavailable"),
        action: { label: t("snippets.verify.goSettings"), run: () => goSettings("extensions") },
      });
    } else if (reports.length > 0) {
      const passText = t("snippets.studio.verifyDonePass", { count: reports.length });
      if (spaceEnabled("training")) {
        void fetchTrainingProgression().then((prog) => {
          const toasted =
            spaceEnabled("training") && prog && prog.newlyUnlocked.length > 0
              ? showNewlyUnlockedAchievementsToast(prog.newlyUnlocked, () => {
                  openTrainingAchievements();
                })
              : false;
          if (!toasted) {
            showToast({ tone: "success", text: passText });
          }
        });
      } else {
        showToast({ tone: "success", text: passText });
      }
    }
  }, 180);
  return true;
}

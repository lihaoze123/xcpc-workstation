// Competitive Companion 接收器的前端状态 (Phase 11C §4.1)：开关、端口状态、设置，以及从 Rust
// 长轮询接收事件后给出的反馈（单题按「接收后动作」处理；整场直接用小窗打开第一题）。

import { signal, untracked } from "nsh";
import type {
  CompanionEventJs,
  CompanionStatusJs,
  PracticeConfigJs,
  PracticeSettingsViewJs,
} from "xcpc-workstation/native";
import { t } from "../i18n";
import { preview } from "../store/bridge";
import { onWorkspaceProfileReload } from "../store/workspace";
import { showErrorToast, showToast } from "../Toast";
import { openInEditor } from "./benchStore";
import { openProblem } from "./miniWindow";

export const SWITCH_TRACK = "w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]";
export const SWITCH_THUMB =
  "size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]";

export type PracticeConfig = PracticeConfigJs;
export type PracticeSettings = PracticeSettingsViewJs;
export type CompanionStatus = CompanionStatusJs;

export const practiceSettings = signal<PracticeSettingsViewJs | undefined>(undefined);
export const companionStatus = signal<CompanionStatusJs>({ running: false, ports: [] });
/** Bumped when the receiver writes into the practice root, so 本地 reloads. */
export const practiceLocalRevision = signal(0);

export function loadPracticeSettings(): PracticeSettingsViewJs | undefined {
  const res = preview.practiceSettings();
  if (res.ok && res.settings) {
    practiceSettings.set(res.settings);
    return res.settings;
  }
  return undefined;
}

/** Saves the settings (the receiver follows); returns an error message on failure. */
export function savePracticeConfig(next: PracticeConfigJs): string | undefined {
  const res = preview.setPracticeSettings(next);
  if (!res.ok || !res.settings) return res.error || t("bench.failed");
  practiceSettings.set(res.settings);
  refreshCompanionStatus();
  return undefined;
}

export function refreshCompanionStatus(): CompanionStatusJs {
  const status = preview.companionSync();
  companionStatus.set(status);
  if (status.running) ensureEventLoop();
  return status;
}

/** Turns the receiver on or off; reports a port conflict right away. */
export function setCompanionEnabled(enabled: boolean) {
  const cur = untracked(practiceSettings) ?? loadPracticeSettings();
  if (!cur) return;
  const err = savePracticeConfig({ ...cur.config, companionEnabled: enabled });
  if (err) {
    showErrorToast(err);
    return;
  }
  const status = untracked(companionStatus);
  const failed = status.ports.filter((p) => !p.ok);
  if (enabled && failed.length > 0) {
    showErrorToast(failed.map((p) => p.error ?? String(p.port)).join("\n"), { fallbackKey: "bench.failed" });
  }
}

function handleEvent(ev: CompanionEventJs) {
  practiceLocalRevision.set(untracked(practiceLocalRevision) + 1);
  if (ev.kind === "failed") {
    showErrorToast({ error: ev.message ?? "", context: ev.title || undefined }, { fallbackKey: "bench.failed" });
    return;
  }
  if (ev.batch || ev.problems.length > 1) {
    // A whole contest: the practice window opens on its first problem; the rest are one row away.
    const first = [...ev.problems].sort((a, b) => a.relPath.localeCompare(b.relPath))[0];
    if (first) openProblem(first.dir);
    return;
  }
  const p = ev.problems[0];
  if (!p) return;
  const action = untracked(practiceSettings)?.config.companionAction ?? "notify";
  if (action === "open") {
    openProblem(p.dir);
    return;
  }
  if (action === "editor") {
    openInEditor(p.dir);
    openProblem(p.dir);
    return;
  }
  showToast({
    tone: "success",
    text: t("companion.received", { title: p.title }),
    action: { label: t("companion.open"), run: () => openProblem(p.dir) },
    durationMs: 5000,
  });
}

let loopRunning = false;

/** Long-polls receiver events while the receiver runs (one loop at a time). */
function ensureEventLoop() {
  if (loopRunning) return;
  loopRunning = true;
  void (async () => {
    for (;;) {
      let ev: CompanionEventJs | null | undefined;
      try {
        ev = await preview.nextCompanionEvent();
      } catch {
        loopRunning = false;
        return;
      }
      if (!ev) {
        if (!untracked(companionStatus).running) {
          loopRunning = false;
          return;
        }
        continue;
      }
      handleEvent(ev);
    }
  })();
}

/** Applies the saved receiver setting at launch. */
export function startCompanion() {
  loadPracticeSettings();
  if (untracked(practiceSettings)?.config.companionEnabled) refreshCompanionStatus();
}

onWorkspaceProfileReload(() => {
  const next = loadPracticeSettings();
  if (next) {
    refreshCompanionStatus();
  }
});

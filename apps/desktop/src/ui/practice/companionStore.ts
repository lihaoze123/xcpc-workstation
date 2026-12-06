// Competitive Companion 接收器的前端状态 (Phase 11C §4.1)：开关、端口状态、设置，以及从 Rust
// 长轮询接收事件后给出的反馈（单题按「接收后动作」处理；整场只弹一条摘要 Toast）。

import { signal, untracked } from "nsh";
import { t } from "../i18n";
import { openPracticeBench, openPracticeLocal, preview } from "../store";
import { showToast } from "../Toast";
import { parseRes } from "./benchStore";

export const SWITCH_TRACK = "w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]";
export const SWITCH_THUMB =
  "size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]";

export interface PracticeConfig {
  root_dir?: string | null;
  path_template_contest: string;
  path_template_single: string;
  path_template_vp: string;
  platform_aliases: Record<string, string>;
  skeleton_default: string;
  skeleton_by_platform: Record<string, string>;
  companion_enabled: boolean;
  companion_ports: number[];
  companion_action: "notify" | "open" | "editor" | string;
  editor_preset: "vscode" | "cursor" | "nvim" | "clion" | "custom" | string;
  editor_command: string;
}

export interface PracticeSettings {
  config: PracticeConfig;
  root?: string | null;
}

export interface CompanionStatus {
  running: boolean;
  ports: { port: number; ok: boolean; error?: string | null }[];
}

interface CompanionProblem {
  dir: string;
  rel_path: string;
  title: string;
  problem_key: string;
  group: string;
  created: boolean;
}

type CompanionEvent =
  | { kind: "received"; problems: CompanionProblem[]; batch: boolean; group: string }
  | { kind: "failed"; title: string; message: string };

export const practiceSettings = signal<PracticeSettings | undefined>(undefined);
export const companionStatus = signal<CompanionStatus>({ running: false, ports: [] });
/** Bumped when the receiver writes into the practice root, so 本地 reloads. */
export const practiceLocalRevision = signal(0);

export function loadPracticeSettings(): PracticeSettings | undefined {
  const res = parseRes<PracticeSettings>(preview.practiceSettings());
  if (res.ok) practiceSettings.set(res.data);
  return res.ok ? res.data : undefined;
}

/** Saves the settings (the receiver follows); returns an error message on failure. */
export function savePracticeConfig(next: PracticeConfig): string | undefined {
  const res = parseRes<PracticeSettings>(preview.setPracticeSettings(JSON.stringify(next)));
  if (!res.ok) return res.error;
  practiceSettings.set(res.data);
  refreshCompanionStatus();
  return undefined;
}

export function refreshCompanionStatus(): CompanionStatus {
  const res = parseRes<CompanionStatus>(preview.companionSync());
  const status = res.ok ? res.data : { running: false, ports: [] };
  companionStatus.set(status);
  if (status.running) ensureEventLoop();
  return status;
}

/** Turns the receiver on or off; reports a port conflict right away. */
export function setCompanionEnabled(enabled: boolean) {
  const cur = untracked(practiceSettings) ?? loadPracticeSettings();
  if (!cur) return;
  const err = savePracticeConfig({ ...cur.config, companion_enabled: enabled });
  if (err) {
    showToast({ tone: "issues", text: err });
    return;
  }
  const status = untracked(companionStatus);
  const failed = status.ports.filter((p) => !p.ok);
  if (enabled && failed.length > 0) {
    showToast({ tone: "issues", text: failed.map((p) => p.error ?? String(p.port)).join("\n") });
  }
}

function handleEvent(ev: CompanionEvent) {
  practiceLocalRevision.set(untracked(practiceLocalRevision) + 1);
  if (ev.kind === "failed") {
    showToast({ tone: "issues", text: t("companion.failed", { title: ev.title || "", message: ev.message }) });
    return;
  }
  if (ev.batch || ev.problems.length > 1) {
    showToast({
      tone: "success",
      text: t("companion.receivedBatch", { group: ev.group || ev.problems[0]?.group || "", count: ev.problems.length }),
      action: { label: t("companion.view"), run: () => openPracticeLocal() },
      durationMs: 6000,
    });
    return;
  }
  const p = ev.problems[0];
  if (!p) return;
  const action = untracked(practiceSettings)?.config.companion_action ?? "notify";
  if (action === "open") {
    openPracticeBench(p.dir);
  } else if (action === "editor") {
    const res = preview.practiceOpenEditor(p.dir, null);
    if (!res.ok && res.error) showToast({ tone: "issues", text: res.error });
  }
  showToast({
    tone: "success",
    text: t("companion.received", { title: p.title }),
    action: action === "open" ? undefined : { label: t("companion.open"), run: () => openPracticeBench(p.dir) },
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
      let json: string | null | undefined;
      try {
        json = await preview.nextCompanionEvent();
      } catch {
        loopRunning = false;
        return;
      }
      if (!json) {
        if (!untracked(companionStatus).running) {
          loopRunning = false;
          return;
        }
        continue;
      }
      try {
        handleEvent(JSON.parse(json) as CompanionEvent);
      } catch {
        // Malformed event: ignore.
      }
    }
  })();
}

/** Applies the saved receiver setting at launch. */
export function startCompanion() {
  loadPracticeSettings();
  if (untracked(practiceSettings)?.config.companion_enabled) refreshCompanionStatus();
}

// Competitive Companion 接收器的前端状态 (Phase 11C §4.1)：开关、端口状态、设置，以及从 Rust
// 长轮询接收事件后给出的反馈（单题按「接收后动作」处理；整场直接用小窗打开第一题）。

import { signal, untracked } from "nsh";
import { t } from "../i18n";
import { onWorkspaceProfileReload, preview } from "../store";
import { showErrorToast, showToast } from "../Toast";
import { openInEditor, parseRes } from "./benchStore";
import { openProblem } from "./miniWindow";

export const SWITCH_TRACK = "w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]";
export const SWITCH_THUMB =
  "size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]";

export interface PracticeConfig {
  root_dir?: string | null;
  path_template_contest: string;
  path_template_single: string;
  path_template_vp: string;
  source_file_template: string;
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
  custom_template: boolean;
  template_path?: string | null;
  template_scope?: "workspace" | "global" | "builtin" | string;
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
    showErrorToast(err);
    return;
  }
  const status = untracked(companionStatus);
  const failed = status.ports.filter((p) => !p.ok);
  if (enabled && failed.length > 0) {
    showErrorToast(failed.map((p) => p.error ?? String(p.port)).join("\n"), { fallbackKey: "bench.failed" });
  }
}

function handleEvent(ev: CompanionEvent) {
  practiceLocalRevision.set(untracked(practiceLocalRevision) + 1);
  if (ev.kind === "failed") {
    showErrorToast({ error: ev.message, context: ev.title || undefined }, { fallbackKey: "bench.failed" });
    return;
  }
  if (ev.batch || ev.problems.length > 1) {
    // A whole contest: the practice window opens on its first problem; the rest are one row away.
    const first = [...ev.problems].sort((a, b) => a.rel_path.localeCompare(b.rel_path))[0];
    if (first) openProblem(first.dir);
    return;
  }
  const p = ev.problems[0];
  if (!p) return;
  const action = untracked(practiceSettings)?.config.companion_action ?? "notify";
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

onWorkspaceProfileReload(() => {
  const next = loadPracticeSettings();
  if (next) {
    refreshCompanionStatus();
  }
});

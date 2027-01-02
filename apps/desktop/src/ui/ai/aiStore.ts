// AI companion panel state and preferences (Phase 12B).

import { batch, signal } from "nsh";
import { preview } from "../store/bridge";
import { loadPrefs, savePrefs } from "../store/prefs";
import { onWorkspaceProfileReload } from "../store/workspace";
import { AI_PANEL_DEFAULT_WIDTH, AI_PANEL_MAX_WIDTH, AI_PANEL_MIN_WIDTH } from "../tokens";

const initialPrefs = loadPrefs();

/**
 * Global zero-trace switch for the built-in AI assistant (Phase 12B).
 * Factory default is `true`. When `false`, all AI top-bar buttons, shortcuts (`Cmd+J`),
 * command palette actions, and background agent activity are completely disabled.
 */
export const aiEnabled = signal<boolean>(initialPrefs.aiEnabled !== false);

export function setAiEnabled(enabled: boolean) {
  if (aiEnabled() === enabled) return;
  aiEnabled.set(enabled);
  savePrefs({ aiEnabled: enabled });
  if (!enabled) {
    aiPanelOpen.set(false);
    aiRunning.set(false);
    try {
      preview.aiCancelTurn();
    } catch {
      // Best-effort abort.
    }
  }
}

export type AiExecutionMode = "ask" | "agent";

export function clampAiPanelWidth(w: number): number {
  if (!Number.isFinite(w)) return AI_PANEL_DEFAULT_WIDTH;
  return Math.round(Math.max(AI_PANEL_MIN_WIDTH, Math.min(AI_PANEL_MAX_WIDTH, w)));
}

/** Whether the right-side AI companion panel is currently expanded (default collapsed). */
export const aiPanelOpen = signal<boolean>(false);
/** Whether an AI turn is actively streaming in the background. */
export const aiRunning = signal<boolean>(false);
/** Persisted right-side AI panel width in points (`320..560`, default `380`). */
export const aiPanelWidth = signal<number>(
  clampAiPanelWidth(initialPrefs.aiPanelWidth ?? AI_PANEL_DEFAULT_WIDTH),
);
/** Live width while dragging the AI panel resize handle; `undefined` when idle. */
export const aiPanelDragWidth = signal<number | undefined>(undefined);

/** Reserved right inset below the full-width TitleBar while the AI companion panel is docked open. */
export function aiPanelRightInset(): number {
  if (!aiEnabled() || !aiPanelOpen()) return 0;
  return aiPanelDragWidth() ?? aiPanelWidth();
}

/** Persisted execution mode (`"ask"` | `"agent"`, default `"agent"`). */
export const aiMode = signal<AiExecutionMode>(initialPrefs.aiMode === "ask" ? "ask" : "agent");
/** Counter bumped when user requests a new AI session from Cmd+K. */
export const aiNewSessionNonce = signal<number>(0);
/** Counter bumped whenever AI config or API keys are updated in Settings → AI. */
export const aiConfigRevision = signal<number>(0);

export function bumpAiConfigRevision() {
  aiConfigRevision.set(aiConfigRevision() + 1);
}

export function toggleAiPanel() {
  if (!aiEnabled()) return;
  aiPanelOpen.set(!aiPanelOpen());
}

export function openAiPanelNewSession() {
  if (!aiEnabled()) return;
  aiPanelOpen.set(true);
  aiNewSessionNonce.set(aiNewSessionNonce() + 1);
}

export function setAiMode(mode: AiExecutionMode) {
  aiMode.set(mode);
  savePrefs({ aiMode: mode });
}

export function setAiPanelWidth(width: number) {
  const clamped = clampAiPanelWidth(width);
  aiPanelWidth.set(clamped);
  savePrefs({ aiPanelWidth: clamped });
}

onWorkspaceProfileReload(() => {
  const nextPrefs = loadPrefs();
  batch(() => {
    aiEnabled.set(nextPrefs.aiEnabled !== false);
    aiMode.set(nextPrefs.aiMode === "ask" ? "ask" : "agent");
  });
});

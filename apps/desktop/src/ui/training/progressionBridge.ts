// Native bridge wrapper & active-action achievement toast helper for Phase 8B/8C Progression & Problem Sheets.

import type {
  CreateWorkspaceSheetRequestJs,
  ProblemSheetItemInputJs,
  ProblemSheetSectionInputJs,
  TrainingProgressionResultJs,
} from "xcpc-workstation/native";
import { resolveLocalized, t } from "../i18n";
import { preview } from "../store/bridge";
import { showToast } from "../Toast";
import {
  formatNewlyUnlockedToastText,
  type ConfigFileIssue,
  type NewlyUnlockedAchievement,
  type SkillManualStatus,
  type ToggleSheetItemAcRequest,
  type TrainingProgression,
} from "./progressionLogic";

export type CreateSheetPayload = CreateWorkspaceSheetRequestJs;
export type UpsertSheetSectionPayload = ProblemSheetSectionInputJs;
export type AddSheetItemPayload = ProblemSheetItemInputJs;

function mapWriteError(
  res: TrainingProgressionResultJs | undefined,
  fallbackKey: "training.progression.statusUpdateFailed" | "training.sheets.actionFailed",
): string {
  const code = (res?.code ?? "").toLowerCase();
  const rawErr = (res?.error ?? "").toLowerCase();
  if (code === "read_only" || rawErr.includes("read-only") || rawErr.includes("read_only")) {
    return t("training.progression.readOnlyBlocked");
  }
  return t(fallbackKey);
}

/** A progression load failure; `issue` names the broken config file when Core knows it. */
export class ProgressionLoadError extends Error {
  readonly issue?: ConfigFileIssue;

  constructor(message: string, issue?: ConfigFileIssue) {
    super(message);
    this.name = "ProgressionLoadError";
    this.issue = issue;
  }
}

/**
 * Loads the full progression payload. A Core failure rejects with {@link ProgressionLoadError}
 * so the view can show an error state instead of spinning forever.
 */
export async function fetchTrainingProgression(
  preset?: string | null,
): Promise<TrainingProgression | undefined> {
  let res: TrainingProgressionResultJs;
  try {
    res = await preview.trainingProgressionAsync(preset ?? null);
  } catch (err) {
    throw new ProgressionLoadError(err instanceof Error ? err.message : String(err));
  }
  if (!res.ok) {
    throw new ProgressionLoadError(res.error ?? "", res.configIssue ?? undefined);
  }
  if (!res.progression) throw new ProgressionLoadError("invalid progression payload");
  return res.progression;
}

export async function setTrainingSkillStatus(
  nodeId: string,
  status: SkillManualStatus,
): Promise<{ ok: boolean; data?: TrainingProgression; error?: string }> {
  try {
    const res = preview.trainingSkillSet(nodeId, status);
    if (!res.ok) {
      return { ok: false, error: mapWriteError(res, "training.progression.statusUpdateFailed") };
    }
    return { ok: true, data: res.progression ?? undefined };
  } catch {
    return { ok: false, error: t("training.progression.statusUpdateFailed") };
  }
}

export async function setTrainingDomainSkillStatus(
  domainId: string,
  status: SkillManualStatus,
): Promise<{ ok: boolean; data?: TrainingProgression; error?: string }> {
  try {
    const res = preview.trainingDomainSkillSet(domainId, status);
    if (!res.ok) {
      return { ok: false, error: mapWriteError(res, "training.progression.statusUpdateFailed") };
    }
    return { ok: true, data: res.progression ?? undefined };
  } catch {
    return { ok: false, error: t("training.progression.statusUpdateFailed") };
  }
}

export async function toggleProblemSheetItemAc(
  req: ToggleSheetItemAcRequest,
): Promise<{ ok: boolean; data?: TrainingProgression; error?: string }> {
  try {
    const res = preview.trainingSheetToggleAc(req);
    if (!res.ok) {
      return { ok: false, error: mapWriteError(res, "training.sheets.actionFailed") };
    }
    return { ok: true, data: res.progression ?? undefined };
  } catch {
    return { ok: false, error: t("training.sheets.actionFailed") };
  }
}

export async function createWorkspaceProblemSheet(
  req: CreateSheetPayload,
): Promise<{ ok: boolean; data?: TrainingProgression; error?: string }> {
  try {
    const res = preview.trainingSheetCreate(req);
    if (!res.ok) {
      return { ok: false, error: mapWriteError(res, "training.sheets.actionFailed") };
    }
    return { ok: true, data: res.progression ?? undefined };
  } catch {
    return { ok: false, error: t("training.sheets.actionFailed") };
  }
}

export async function upsertWorkspaceProblemSheetSection(
  sheetId: string,
  section: UpsertSheetSectionPayload,
): Promise<{ ok: boolean; data?: TrainingProgression; error?: string }> {
  try {
    const res = preview.trainingSheetUpsertSection(sheetId, section);
    if (!res.ok) {
      return { ok: false, error: mapWriteError(res, "training.sheets.actionFailed") };
    }
    return { ok: true, data: res.progression ?? undefined };
  } catch {
    return { ok: false, error: t("training.sheets.actionFailed") };
  }
}

export async function addWorkspaceProblemSheetItem(
  sheetId: string,
  sectionId: string,
  item: AddSheetItemPayload,
): Promise<{ ok: boolean; data?: TrainingProgression; error?: string }> {
  try {
    const res = preview.trainingSheetAddItem(sheetId, sectionId, item);
    if (!res.ok) {
      return { ok: false, error: mapWriteError(res, "training.sheets.actionFailed") };
    }
    return { ok: true, data: res.progression ?? undefined };
  } catch {
    return { ok: false, error: t("training.sheets.actionFailed") };
  }
}

export async function markTrainingAchievementsSeen(): Promise<boolean> {
  try {
    const res = preview.trainingAchievementsMarkSeen();
    return Boolean(res.ok);
  } catch {
    return false;
  }
}

/**
 * Displays a single-slot bottom-right Toast for newly unlocked achievements (Spec §4.4).
 * Returns `true` if a toast was shown.
 */
export function showNewlyUnlockedAchievementsToast(
  newlyUnlocked: readonly NewlyUnlockedAchievement[],
  onView: () => void,
): boolean {
  const text = formatNewlyUnlockedToastText(newlyUnlocked, (lt) => resolveLocalized(lt), {
    single: (title) => t("training.progression.toastSingle", { title }),
    multiple: (count) => t("training.progression.toastMultiple", { count }),
  });
  if (!text) return false;
  showToast({
    tone: "success",
    text,
    durationMs: 4500,
    action: {
      label: t("training.progression.toastView"),
      run: onView,
    },
  });
  return true;
}

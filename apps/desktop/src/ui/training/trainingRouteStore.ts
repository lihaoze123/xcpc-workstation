// Training & Practice space routing and VP host coordination.

import { batch, signal, untracked } from "nsh";
import { activeVpHost, activeVpSessionId, goInfo, infoSubTab, setInfoSubTab } from "../info/infoStore";
import { closeStudioOverlays, space, spaceHidden } from "../store/navigation";
import { savePrefs } from "../store/prefs";
import type { TrainingTab } from "./types";

export interface TrainingRouteRequest {
  tab: TrainingTab;
  domainId?: string;
  nodeId?: string;
  sheetId?: string;
  sectionId?: string;
  /** 做题: the VP group to scroll to. */
  contestId?: string;
  /** 做题: the problem key to select and scroll to (S8). */
  problemKey?: string;
  seq: number;
}

let trainingRouteSeq = 0;
export const trainingRouteRequest = signal<TrainingRouteRequest | undefined>(undefined);

function routeTraining(req: Omit<TrainingRouteRequest, "seq">) {
  batch(() => {
    closeStudioOverlays();
    trainingRouteRequest.set({ ...req, seq: ++trainingRouteSeq });
    space.set("training");
  });
  savePrefs({ lastSpace: "training", lastTarget: null, lastId: null, lastLabel: null });
}

/** Bumped when the practice window changes a 做题 status, so 训练 reloads its list. */
export const practiceRevision = signal(0);

export function bumpPracticeRevision() {
  practiceRevision.set(untracked(practiceRevision) + 1);
}

/** Opens a VP (B36): stays in 信息 → 榜单 when opened from 信息 or when 训练 is hidden; else opens over 训练 → 做题. */
export function openVp(sessionId: string) {
  const fromInfo = untracked(space) === "info";
  const host: "training" | "info" = fromInfo || spaceHidden("training") ? "info" : "training";
  batch(() => {
    activeVpHost.set(host);
    activeVpSessionId.set(sessionId);
    if (host === "info" && untracked(infoSubTab) !== "board") {
      setInfoSubTab("board");
    }
  });
  if (host === "training") {
    routeTraining({ tab: "practice" });
  } else if (!fromInfo && !spaceHidden("info")) {
    goInfo("board");
  }
}

/** Whether the active VP opens in 训练 → 做题 (else 信息 → 榜单 hosts it). */
export function vpInTraining(): boolean {
  if (spaceHidden("training")) return false;
  return activeVpHost() === "training";
}

/** Jumps to a VP'd contest's group in 训练 → 做题. */
export function focusPracticeContest(contestId: string) {
  if (spaceHidden("training")) return;
  routeTraining({ tab: "practice", contestId });
}

/** Jumps to a problem in 训练 → 做题 and selects it without opening the practice mini-window (S8). */
export function focusPracticeProblem(problemKey: string) {
  if (spaceHidden("training")) return;
  routeTraining({ tab: "practice", problemKey });
}

/** Navigates directly to Training -> Achievements (S1 flattened tabs). */
export function openTrainingAchievements() {
  if (spaceHidden("training")) return;
  batch(() => {
    closeStudioOverlays();
    trainingRouteRequest.set({
      tab: "achievements",
      seq: ++trainingRouteSeq,
    });
    space.set("training");
  });
  savePrefs({ lastSpace: "training", lastTarget: null, lastId: null, lastLabel: null });
}

/** Navigates directly to Training -> Skill Tree and selects `nodeId` (S1 flattened tabs). */
export function jumpToSkillNode(nodeId: string, domainId?: string) {
  if (spaceHidden("training")) return;
  batch(() => {
    closeStudioOverlays();
    trainingRouteRequest.set({
      tab: "skills",
      domainId,
      nodeId,
      seq: ++trainingRouteSeq,
    });
    space.set("training");
  });
  savePrefs({ lastSpace: "training", lastTarget: null, lastId: null, lastLabel: null });
}

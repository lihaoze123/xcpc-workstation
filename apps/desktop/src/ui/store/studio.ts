// Authoring studio target, book mode, studio actions, dialogs, selection,
// Polygon import, and background batch task stream.

import { batch, signal } from "nsh";
import type { BatchExportRequestJs, BatchTaskSnapshotJs, PackageWarningJs } from "xcpc-workstation/native";
import type { UiError } from "../errors";
import { t } from "../i18n";
import type { Book } from "../logic";
import { preview } from "./bridge";
import {
  authoringTab,
  brandReplayOpen,
  closeStudioOverlays,
  goAuthoring,
  registerStudioOverlayCloser,
  space,
} from "./navigation";
import { loadPrefs, savePrefs } from "./prefs";
import { hasWorkspace, info, onWorkspaceReset, openError, refresh } from "./workspace";

/** What the studio shows: a problem, or a contest (and the problem of it in the editor). */
export type StudioTarget = {
  target: "problem" | "contest";
  id: string;
  label?: string;
  initialTab?: "statement" | "samples" | "editorial" | "build";
};

function restoreStudio(): StudioTarget | undefined {
  const w = info();
  const prefs = loadPrefs();
  if (w.root === "" || !prefs.lastId) return undefined;
  if (prefs.lastTarget === "problem" && w.problems.some((p) => p.id === prefs.lastId)) {
    return { target: "problem", id: prefs.lastId };
  }
  if (prefs.lastTarget === "contest") {
    const c = w.contests.find((x) => x.id === prefs.lastId);
    if (c) {
      return {
        target: "contest",
        id: c.id,
        label: c.items.some((i) => i.label === prefs.lastLabel) ? prefs.lastLabel! : undefined,
      };
    }
  }
  return undefined;
}

export const studio = signal<StudioTarget | undefined>(restoreStudio());
export const book = signal<Book>(loadPrefs().lastBook === "editorial" ? "editorial" : "statements");

let visitTimer: number | undefined;

/** Opens `target` in the studio (the nav rail folds away). */
export function openStudio(target: StudioTarget) {
  studio.set(target);
  savePrefs({ lastTarget: target.target, lastId: target.id, lastLabel: target.label ?? null });
  const key = target.target === "contest" && target.label ? `contest_item:${target.id}:${target.label}` : `${target.target}:${target.id}`;
  if (visitTimer !== undefined) clearTimeout(visitTimer);
  visitTimer = setTimeout(() => {
    visitTimer = undefined;
    preview.recordVisit(key);
  }, 250);
}

export function closeStudio() {
  studio.set(undefined);
  savePrefs({ lastTarget: null, lastId: null, lastLabel: null });
}

// ── Studio actions for the command palette ───────────────────────────────────

export type OjPackageFormat = "xcpc" | "domjudge" | "hydro";

export type StudioActions = {
  exportBook(book: Book): void;
  exportOjPackage(format: OjPackageFormat): void;
  copyMarkdownWithSamples(): void;
  reveal(): void;
  freeze(): void;
  unfreeze(): void;
  setTab(tab: "statement" | "samples" | "editorial" | "build"): void;
  /** In a contest: check every problem not checked yet or with issues (§4). */
  checkContest(): void;
  runSanitize(): void;
  toggleInspector(): void;
  openAssets(): void;
  hasAssets(): boolean;
  hasPackage(): boolean;
  initPackage(): void;
  frozen(): boolean;
  archived(): boolean;
  isContest(): boolean;
};

export const studioActions = signal<StudioActions | undefined>(undefined);

/** Requests the views answer: a new/duplicate problem, new contest, adding/picking problems, deleting one, groups, or batch ops. */
export const dialog = signal<
  | { kind: "newProblem"; addTo?: string; group?: string }
  | { kind: "duplicateProblem"; problemId: string }
  | { kind: "newContest"; withProblem?: string }
  | { kind: "addToContest"; problemId: string }
  | { kind: "pickProblems"; contestId: string }
  | {
      kind: "removeContestProblem";
      contestId: string;
      problemId: string;
      title: string;
      onRemoved?: () => void;
    }
  | { kind: "deleteProblem"; problemId: string }
  | { kind: "newGroup" }
  | { kind: "renameGroup"; name: string }
  | { kind: "deleteGroup"; name: string }
  | { kind: "batchTags"; problemIds: string[] }
  | { kind: "batchDelete"; problemIds: string[] }
  | { kind: "batchAddToContest"; problemIds: string[] }
  | { kind: "batchExport"; problemIds: string[] }
  | undefined
>(undefined);

/** The row selected in each space, kept across space switches. */
export const selectedProblem = signal<string | undefined>(undefined);
export const selectedContest = signal<string | undefined>(undefined);
/** Whether the collapsible "已归档" section in the contests sidebar is expanded. */
export const archivedExpanded = signal(false);
/** The contest whose unfreeze waits for the user's confirmation (GUI only). */
export const unfreezeFor = signal<string | undefined>(undefined);

export function jumpToProblem(problemId: string) {
  batch(() => {
    closeStudioOverlays();
    selectedProblem.set(problemId);
    authoringTab.set("problems");
    space.set("authoring");
  });
  savePrefs({ lastSpace: "authoring", authoringTab: "problems", lastTarget: null, lastId: null, lastLabel: null });
}

/** Navigates to the contests space, auto-expanding the archived section if the target contest is archived. */
export function jumpToContest(contestId: string) {
  const c = info().contests.find((x) => x.id === contestId);
  if (c?.archived) archivedExpanded.set(true);
  selectedContest.set(contestId);
  goAuthoring("contests");
}

/** Open the example contest matching the selected layout, falling back to the welcome round. */
export function openExampleContest(template: string) {
  const next = info();
  brandReplayOpen.set(false);
  goAuthoring("contests");
  const preferred = template === "cnoi-classic" ? "oi-mock" : template === "minimal" ? "minimal-round" : "welcome-round";
  const contest = next.contests.find((c) => c.id === preferred)
    ?? next.contests.find((c) => c.id === "welcome-round")
    ?? next.contests[0];
  if (contest) {
    openStudio({ target: "contest", id: contest.id, label: contest.items[0]?.label });
  } else if (next.problems[0]) {
    openStudio({ target: "problem", id: next.problems[0].id });
  }
}

// ── Polygon import ───────────────────────────────────────────────────────────

/** Whether a Polygon ZIP import is currently in flight. */
export const importingPolygon = signal(false);
/** Non-fatal warnings from the most recent Polygon import, shown cleanly until dismissed. */
export const importWarnings = signal<{ title: string; warnings: PackageWarningJs[] } | undefined>(undefined);

/** Picks a Polygon ZIP via the native file dialog, imports it off the UI thread, and opens the imported item. */
export async function importPolygon() {
  if (!hasWorkspace() || info().readOnly || importingPolygon()) return;
  importingPolygon.set(true);
  try {
    const res = await preview.pickAndImportPolygon(null, {
      title: t("dialog.importPolygon.title"),
      buttonLabel: t("dialog.importPolygon.button"),
      filterLabel: t("dialog.importPolygon.filter"),
    });
    if (res.cancelled) return;
    if (!res.ok) {
      openError.set({
        code: res.code,
        error: res.detail ?? res.error,
        context: t("ctx.importPolygon"),
      });
      return;
    }
    batch(() => {
      openError.set(undefined);
      importWarnings.set(
        res.warnings.length > 0 ? { title: res.title || res.id, warnings: res.warnings } : undefined,
      );
    });
    refresh();
    if (res.kind === "contest" && res.id) {
      selectedContest.set(res.id);
      openStudio({ target: "contest", id: res.id });
    } else if (res.id) {
      selectedProblem.set(res.id);
      openStudio({ target: "problem", id: res.id });
    }
  } finally {
    importingPolygon.set(false);
  }
}

// ── Global Background Batch Task Stream (§5.4 / §7.1) ────────────────────────

/** Active or most recently completed background batch task snapshot (persists across space switches). */
export const batchTask = signal<BatchTaskSnapshotJs | undefined>(undefined);
let batchStreamGeneration = 0;

function streamBatchTask(taskId: number) {
  const gen = ++batchStreamGeneration;
  batchTask.set(preview.batchTaskStatus());
  void (async () => {
    for (;;) {
      const ev = await preview.nextBatchEvent(taskId);
      if (gen !== batchStreamGeneration) return;
      if (ev.kind === "closed") {
        const snap = preview.batchTaskStatus();
        if (snap.taskId === taskId) batchTask.set(snap);
        return;
      }
      batchTask.set(ev.snapshot);
      if (ev.kind === "all_finished" || ev.kind === "cancelled" || ev.kind === "error") {
        refresh();
        return;
      }
    }
  })();
}

export function startBatchBuildTask(ids: string[], mode: "verify" | "debug"): UiError | undefined {
  if (ids.length === 0) return undefined;
  const res = preview.startBatchBuild(ids, mode, null);
  if (!res.ok) return { code: res.code, error: res.error };
  streamBatchTask(res.taskId);
  return undefined;
}

export function startBatchExportTask(req: BatchExportRequestJs): UiError | undefined {
  if (req.problemIds.length === 0) return undefined;
  const res = preview.startBatchExport(req);
  if (!res.ok) return { code: res.code, error: res.error };
  streamBatchTask(res.taskId);
  return undefined;
}

export function cancelBatchTask() {
  preview.cancelBatchTask();
}

export function dismissBatchTask() {
  const cur = batchTask();
  if (cur?.running) return;
  batchTask.set(undefined);
}

// ── Workspace & navigation lifecycle bindings ────────────────────────────────

registerStudioOverlayCloser(() => {
  studio.set(undefined);
});

onWorkspaceReset(() => {
  importWarnings.set(undefined);
  studio.set(undefined);
  selectedProblem.set(undefined);
  selectedContest.set(undefined);
  archivedExpanded.set(false);
  unfreezeFor.set(undefined);
  dialog.set(undefined);
  batchTask.set(undefined);
  batchStreamGeneration += 1;
});

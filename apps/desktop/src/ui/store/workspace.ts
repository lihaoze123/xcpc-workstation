// Workspace snapshot, lifecycle transitions, quit guards, external watch loop,
// and portable `.xcpc/` workspace profile reload.

import { batch, computed, effect, signal, untracked } from "nsh";
import type { WorkspaceInfo } from "xcpc-workstation/native";
import type { UiError } from "../errors";
import { t } from "../i18n";
import { showToast } from "../Toast";
import {
  isWorkspaceProfileWatchPath,
  refreshWorkspaceMissingExtensions,
  refreshWorkspaceProfileStatus,
  resetMissingExtensionsNoticeKey,
  setWorkspaceProfileEnabledWithBridge,
  type WorkspaceProfileStatus,
} from "../workspaceProfile";
import { preview } from "./bridge";
import { flushPrefs, loadPrefs, reloadPrefsFromNative, reloadThemeOverrides, syncPrefsCache } from "./prefs";

export const info = signal<WorkspaceInfo>(preview.workspace());
/** Bumped whenever the workspace's content may have changed (ours or another's). */
export const revision = signal(0);
/**
 * Returns a reactive revision getter that latches `revision()` while `active()` is false
 * and advances immediately when `active()` becomes true. Hidden mounted views subscribe to
 * this instead of `revision()` directly so background spaces do zero work during Studio edits.
 */
export function activeRevision(active: () => boolean): () => number {
  return computed((prev: number | undefined): number => {
    if (!active()) return prev ?? untracked(revision);
    return revision();
  });
}

const UNSET_STAMP = Symbol("unset-stamp");

/**
 * Runs `run()` inside `untracked` only when `active()` is true and `stamp()` differs from the
 * last committed stamp. Returning `false` synchronously, throwing synchronously, or settling a
 * returned Promise with `false` / rejection leaves the stamp uncommitted (unless superseded by a
 * newer run) so retries and subsequent activations recover cleanly. Returns a `reset` handle for
 * manual retries.
 */
export function activeStampedEffect<T = string | number>(
  active: () => boolean,
  stamp: () => T,
  run: (stamp: T) => void | boolean | Promise<void | boolean>,
): { reset: () => void } {
  let lastStamp: T | typeof UNSET_STAMP = UNSET_STAMP;
  let runSeq = 0;
  const resetTick = signal(0);

  effect(() => {
    void resetTick();
    if (!active()) return;
    const next = stamp();
    if (Object.is(next, lastStamp)) return;
    const seq = ++runSeq;
    lastStamp = next;
    try {
      const res = untracked(() => run(next));
      if (res === false) {
        if (seq === runSeq && Object.is(lastStamp, next)) lastStamp = UNSET_STAMP;
        return;
      }
      if (res && typeof (res as PromiseLike<unknown>).then === "function") {
        void Promise.resolve(res).then(
          (val) => {
            if (val === false && seq === runSeq && Object.is(lastStamp, next)) {
              lastStamp = UNSET_STAMP;
            }
          },
          () => {
            if (seq === runSeq && Object.is(lastStamp, next)) {
              lastStamp = UNSET_STAMP;
            }
          },
        );
      }
    } catch (err) {
      if (seq === runSeq && Object.is(lastStamp, next)) lastStamp = UNSET_STAMP;
      throw err;
    }
  });

  return {
    reset() {
      lastStamp = UNSET_STAMP;
      runSeq += 1;
      resetTick.set(untracked(resetTick) + 1);
    },
  };
}
/** Bumped whenever the open workspace switches to a different root, so views clear stale filters/errors. */
export const workspaceVersion = signal(0);
/** Why the last attempt to open a workspace failed, for the views that opened it. */
export const openError = signal<UiError | undefined>(undefined);

export function hasWorkspace(): boolean {
  return info().root !== "";
}

// ── Lifecycle hooks for higher-layer store modules ───────────────────────────

const workspaceResetListeners = new Set<() => void>();

/** Registers a callback invoked inside `batch()` whenever the active workspace switches or closes. */
export function onWorkspaceReset(fn: () => void): () => void {
  workspaceResetListeners.add(fn);
  return () => workspaceResetListeners.delete(fn);
}

function resetWorkspaceTransientState() {
  for (const fn of workspaceResetListeners) {
    fn();
  }
}

type WorkspaceSnapshotKind = "refresh" | "adopt" | "close";
const workspaceSnapshotListeners = new Set<(kind: WorkspaceSnapshotKind) => void>();

/** Registers a callback invoked inside `batch()` after `info` updates on refresh/adopt/close. */
export function onWorkspaceSnapshot(fn: (kind: WorkspaceSnapshotKind) => void): () => void {
  workspaceSnapshotListeners.add(fn);
  return () => workspaceSnapshotListeners.delete(fn);
}

function notifyWorkspaceSnapshot(kind: WorkspaceSnapshotKind) {
  for (const fn of workspaceSnapshotListeners) {
    fn(kind);
  }
}

let quickStartNavigator: ((next: WorkspaceInfo) => boolean) | undefined;

/** Registers navigation handling for `quickStartPersonalWorkspace` without cycling into `navigation.ts`. */
export function setQuickStartNavigator(fn: (next: WorkspaceInfo) => boolean): () => void {
  quickStartNavigator = fn;
  return () => {
    if (quickStartNavigator === fn) quickStartNavigator = undefined;
  };
}

/** Reads the workspace again after a change and tells the views. */
export function refresh() {
  const next = preview.workspace();
  batch(() => {
    info.set(next);
    notifyWorkspaceSnapshot("refresh");
    revision.set(revision() + 1);
  });
}

// ── Unsaved-changes quit guard registry (NSH 0.7 `quitRequest`) ──────────────

const quitFlusherSet = new Set<() => boolean>();

/**
 * Registers a synchronous flush handler invoked on `Application.on("quitRequest")`.
 * Returning `false` indicates an unresolved conflict and cancels the quit so the
 * user never loses unsaved work.
 */
export function registerQuitFlusher(fn: () => boolean): () => void {
  quitFlusherSet.add(fn);
  return () => quitFlusherSet.delete(fn);
}

/** Runs `flushPrefs()` and every registered studio flusher; returns `true` when safe to quit. */
export function flushAllBeforeQuit(): boolean {
  flushPrefs();
  for (const fn of quitFlusherSet) {
    try {
      if (fn() === false) return false;
    } catch {
      // Best-effort flush; continue remaining flushers.
    }
  }
  return true;
}

export interface WorkspaceTransitionGuardOptions {
  /** Suppresses the single-slot toast when the caller displays the message inline (e.g. a modal). */
  silent?: boolean;
}

/**
 * Flushes all registered editors against the outgoing workspace before any native workspace
 * root mutation. Returns `false` and surfaces plain-language feedback when an unresolved
 * conflict, save failure, or unpublished fullscreen draft blocks the transition.
 */
export function guardWorkspaceTransition(opts?: WorkspaceTransitionGuardOptions): boolean {
  if (flushAllBeforeQuit()) return true;
  if (!opts?.silent) {
    showToast({ tone: "issues", text: t("workspace.transitionBlocked") });
  }
  return false;
}

// ── Workspace profile reload ─────────────────────────────────────────────────

const workspaceProfileReloadListeners = new Set<() => void>();

/** Registers a callback invoked whenever workspace-scoped profile settings reload (e.g. practice settings). */
export function onWorkspaceProfileReload(fn: () => void): () => void {
  workspaceProfileReloadListeners.add(fn);
  return () => workspaceProfileReloadListeners.delete(fn);
}

/** Refreshes `.xcpc/` workspace profile status for the active workspace. */
export function refreshWorkspaceProfile(): WorkspaceProfileStatus {
  return refreshWorkspaceProfileStatus(preview);
}

/** Toggles saving portable personal settings into `<workspace>/.xcpc/` and refreshes missing extensions. */
export function toggleWorkspaceProfile(enabled: boolean): { ok: boolean; status: WorkspaceProfileStatus; error?: string } {
  const res = setWorkspaceProfileEnabledWithBridge(preview, enabled);
  if (res.ok) {
    refreshWorkspaceMissingExtensions(preview, { notify: false, workspaceRoot: info().root });
  }
  return res;
}

/** Refreshes missing workspace extensions state, optionally showing a single-slot Toast with action. */
export function refreshMissingExtensions(opts?: { notify?: boolean }) {
  return refreshWorkspaceMissingExtensions(preview, { notify: opts?.notify, workspaceRoot: info().root });
}

/** Hot-reloads all workspace-portable preferences, theme overrides, OJ accounts, info sources, practice settings, and missing extensions. */
function reloadWorkspaceProfileState(opts?: { notifyMissingExtensions?: boolean; workspaceRoot?: string }) {
  reloadPrefsFromNative();
  reloadThemeOverrides();
  const root = opts?.workspaceRoot ?? info().root;
  for (const fn of workspaceProfileReloadListeners) {
    try {
      fn();
    } catch {
      // Best-effort reload.
    }
  }
  try {
    refreshWorkspaceProfileStatus(preview);
    refreshWorkspaceMissingExtensions(preview, {
      notify: Boolean(opts?.notifyMissingExtensions),
      workspaceRoot: root,
    });
  } catch {
    // Ignore in headless tests without workspace profile support.
  }
}

// ── Opening & closing workspaces ─────────────────────────────────────────────

/** Makes `next` the open workspace (or reports why not), restarting the watch loop. */
function adopt(next: WorkspaceInfo, failContext: string) {
  if (next.root === "") {
    openError.set({ error: next.error, context: failContext });
    return false;
  }
  const switched = next.root !== info().root;
  if (switched) {
    syncPrefsCache({ recentWorkspaces: preview.recentWorkspaces() });
  }
  batch(() => {
    openError.set(next.error ? { error: next.error, context: failContext } : undefined);
    if (switched) {
      resetWorkspaceTransientState();
      workspaceVersion.set(workspaceVersion() + 1);
    }
    info.set(next);
    notifyWorkspaceSnapshot("adopt");
    revision.set(revision() + 1);
  });
  if (switched) {
    reloadWorkspaceProfileState({ notifyMissingExtensions: true, workspaceRoot: next.root });
    startWatch();
  }
  return true;
}

/** Non-empty non-workspace folder awaiting user confirmation before initialization (D6). */
export const pendingInitFolder = signal<string | undefined>(undefined);

let workspaceTransitionSeq = 0;
let workspaceTransitionInFlight = 0;

/** Allocates a monotonic sequence token for an async workspace lifecycle request so latest wins. */
export function beginWorkspaceTransition(): number {
  workspaceTransitionSeq += 1;
  workspaceTransitionInFlight += 1;
  return workspaceTransitionSeq;
}

/** Marks an in-flight workspace lifecycle request as settled. */
export function finishWorkspaceTransition(): void {
  workspaceTransitionInFlight = Math.max(0, workspaceTransitionInFlight - 1);
}

/** Returns true when `seq` is still the latest workspace lifecycle request. */
export function isLatestWorkspaceTransition(seq: number): boolean {
  return seq === workspaceTransitionSeq;
}

/** Unified "Open Folder…" flow (D6):
 *  - Existing workspace (`workspace.toml` present) → open directly.
 *  - Empty directory → initialize silently & open.
 *  - Non-empty non-workspace directory → prompt confirmation via `pendingInitFolder`.
 */
export async function openFolder() {
  const picked = await preview.pickFolder({
    title: t("dialog.pickFolder.title"),
    buttonLabel: t("dialog.pickFolder.button"),
  });
  if (picked.cancelled) return;
  if (picked.error) {
    openError.set({ error: picked.error, context: t("ctx.openWorkspace") });
    return;
  }
  if (picked.isWorkspace && picked.workspaceRoot) {
    if (!guardWorkspaceTransition()) return;
    const seq = beginWorkspaceTransition();
    try {
      const next = await preview.openWorkspace(picked.workspaceRoot, false);
      if (!isLatestWorkspaceTransition(seq)) return;
      adopt(next, t("ctx.openWorkspace"));
    } finally {
      finishWorkspaceTransition();
    }
    return;
  }
  const inspect = (preview as { inspectFolder?: (path: string) => string }).inspectFolder;
  const kind = typeof inspect === "function" ? inspect.call(preview, picked.path) : "empty";
  if (kind === "workspace") {
    if (!guardWorkspaceTransition()) return;
    const seq = beginWorkspaceTransition();
    try {
      const next = await preview.openWorkspace(picked.path, false);
      if (!isLatestWorkspaceTransition(seq)) return;
      adopt(next, t("ctx.openWorkspace"));
    } finally {
      finishWorkspaceTransition();
    }
    return;
  }
  if (kind === "non_empty") {
    pendingInitFolder.set(picked.path);
    return;
  }
  if (!guardWorkspaceTransition()) return;
  const seq = beginWorkspaceTransition();
  try {
    const next = await preview.initWorkspace(picked.path, null);
    if (!isLatestWorkspaceTransition(seq)) return;
    adopt(next, t("ctx.newWorkspace"));
  } finally {
    finishWorkspaceTransition();
  }
}

/** Confirms initializing the pending non-empty directory as a new workspace (D6). */
export async function confirmInitPendingFolder() {
  const dir = pendingInitFolder();
  pendingInitFolder.set(undefined);
  if (!dir) return;
  if (!guardWorkspaceTransition()) return;
  const seq = beginWorkspaceTransition();
  try {
    const next = await preview.initWorkspace(dir, null);
    if (!isLatestWorkspaceTransition(seq)) return;
    adopt(next, t("ctx.newWorkspace"));
  } finally {
    finishWorkspaceTransition();
  }
}

/** Dismisses the non-empty folder initialization confirmation dialog (D6). */
export function cancelInitPendingFolder() {
  pendingInitFolder.set(undefined);
}

/** The system's folder dialog, unified with `openFolder()` (D6). */
export async function pickWorkspace() {
  return openFolder();
}

/** Default path for the one-click personal training workspace (e.g. `~/XCPC`). */
export function defaultPersonalWorkspaceDir(): string {
  try {
    return typeof preview.defaultPersonalWorkspaceDir === "function" ? preview.defaultPersonalWorkspaceDir() : "";
  } catch {
    return "";
  }
}

/** Opens or initializes the default personal training workspace (`~/XCPC`) in one click. */
export async function quickStartPersonalWorkspace(): Promise<{ ok: boolean; hidAuthoring: boolean }> {
  if (typeof preview.quickStartPersonalWorkspace !== "function") {
    return { ok: false, hidAuthoring: false };
  }
  if (!guardWorkspaceTransition()) {
    return { ok: false, hidAuthoring: false };
  }
  const seq = beginWorkspaceTransition();
  let next: WorkspaceInfo;
  try {
    next = await preview.quickStartPersonalWorkspace();
  } finally {
    finishWorkspaceTransition();
  }
  if (!isLatestWorkspaceTransition(seq)) {
    return { ok: false, hidAuthoring: false };
  }
  if (!adopt(next, t("ctx.newWorkspace"))) {
    return { ok: false, hidAuthoring: false };
  }
  const hidAuthoring = quickStartNavigator ? quickStartNavigator(next) : false;
  return { ok: true, hidAuthoring };
}

/** Opens a workspace from the recent list. */
export async function openRecent(path: string) {
  if (path === info().root && workspaceTransitionInFlight === 0) return;
  if (!guardWorkspaceTransition()) return;
  const seq = beginWorkspaceTransition();
  try {
    const next = await preview.openWorkspace(path, false);
    if (!isLatestWorkspaceTransition(seq)) return;
    adopt(next, t("ctx.openWorkspace"));
  } finally {
    finishWorkspaceTransition();
  }
}

/** Removes a workspace from the recent list without touching any files on disk. */
export function removeRecentWorkspace(path: string): string[] {
  const next = typeof preview.removeRecentWorkspace === "function"
    ? preview.removeRecentWorkspace(path)
    : (loadPrefs().recentWorkspaces ?? []).filter((p) => p !== path);
  syncPrefsCache({ recentWorkspaces: next });
  workspaceVersion.set(workspaceVersion() + 1);
  return next;
}

/** Closes the currently active workspace, returning to the brand page without deleting files. */
export async function closeWorkspace() {
  if (!info().root && workspaceTransitionInFlight === 0) return;
  if (!guardWorkspaceTransition()) return;
  const seq = beginWorkspaceTransition();
  let next: WorkspaceInfo;
  try {
    next = typeof preview.closeWorkspace === "function"
      ? await preview.closeWorkspace()
      : { ...info(), root: "", readOnly: false, problems: [], contests: [], error: undefined };
  } finally {
    finishWorkspaceTransition();
  }
  if (!isLatestWorkspaceTransition(seq)) return;
  batch(() => {
    openError.set(undefined);
    resetWorkspaceTransientState();
    info.set(next);
    notifyWorkspaceSnapshot("close");
    workspaceVersion.set(workspaceVersion() + 1);
    revision.set(revision() + 1);
  });
  resetMissingExtensionsNoticeKey();
  reloadWorkspaceProfileState({ notifyMissingExtensions: false, workspaceRoot: "" });
}

/** The native initializer has already switched workspaces. Adopt its snapshot once. */
export function adoptNewWorkspace(next: WorkspaceInfo, seq?: number) {
  if (seq !== undefined && !isLatestWorkspaceTransition(seq)) return false;
  return adopt(next, t("ctx.newWorkspace"));
}

// ── External changes ─────────────────────────────────────────────────────────

type ChangeListener = (paths: readonly string[], rescan: boolean) => void;
const listeners = new Set<ChangeListener>();

/** Hears external changes (after the workspace index has taken them); returns a function that stops. */
export function onExternalChange(fn: ChangeListener): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

let watchGeneration = 0;

/** The `nextChange()` loop: one per open workspace, ended by `"closed"`. */
export function startWatch() {
  const generation = ++watchGeneration;
  if (!hasWorkspace()) return;
  void (async () => {
    for (;;) {
      const ev = await preview.nextChange();
      if (generation !== watchGeneration) return;
      if (ev.kind === "closed") return;
      refresh();
      if (ev.kind === "rescan" || ev.paths.some(isWorkspaceProfileWatchPath)) {
        reloadWorkspaceProfileState({ notifyMissingExtensions: true, workspaceRoot: info().root });
      }
      for (const fn of listeners) fn(ev.paths, ev.kind === "rescan");
    }
  })();
}

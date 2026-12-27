import { traceIpcCall } from "./trace";
// The app's state shared by the shell and the views: the native bridge, the workspace,
// the preferences, where the user is (a space, or the studio on an object), the watch
// loop on external changes, and the studio's actions for the command palette.

import process from "process";
import { batch, computed, signal, Storage, untracked, type Signal } from "nsh";
import {
  Preview,
  type ActionResult,
  type AppPrefsJs,
  type BatchExportRequestJs,
  type BatchTaskSnapshotJs,
  type PackageWarningJs,
  type PluginsOverviewJs,
  type ToolchainStatusJs,
  type WorkspaceInfo,
} from "xcpc-workstation/native";
import type { Book, LibraryGroupBy, NavOpts, Space, TopSpace } from "./logic";
import { isPracticeGroupBy, type PracticeGroupBy } from "./training/practiceGroups";
import { clampRatio, isLibraryGroupBy, isPinnedSpace, orderedTopSpaces, spaceVisible, visibleSpaces } from "./logic";
import { parseOjPlatformsMetadata, type OjPlatformMetadata } from "./training/difficulty";
import type { TrainingTab } from "./training/types";
import { ojPlatformsMetadata, ojPlatformsMetadataMap, setOjPlatformsMetadata } from "./training/difficultyState";
import type { ExtCategory, ExtFilter } from "./extensionCategories";
export { ojPlatformsMetadata, ojPlatformsMetadataMap };
import {
  languagePref,
  normalizeLanguagePref,
  normalizeLocale,
  systemLocale,
  t,
  type LanguagePref,
} from "./i18n";
import {
  appearanceMode,
  applyAppearancePrefs,
  applyThemeOverrides,
  DEFAULT_EDITOR_FONT_SIZE,
  DEFAULT_EDITOR_LIGATURES,
  DEFAULT_EDITOR_LINE_HEIGHT,
  editorFontSize,
  editorLigatures,
  editorLineHeight,
  editorSourceMode,
  normalizeThemePresetId,
  setAppearanceMode,
  setEditorFontSize,
  setEditorLigatures,
  setEditorLineHeight,
  setEditorSourceMode,
  type AppearanceMode,
  type AppearancePrefs,
  type ThemeOverridesInput,
  type ThemePresetId,
} from "./theme";
import {
  isWorkspaceProfileWatchPath,
  refreshWorkspaceMissingExtensions,
  refreshWorkspaceProfileStatus,
  resetMissingExtensionsNoticeKey,
  setWorkspaceProfileEnabledWithBridge,
  type WorkspaceProfileStatus,
} from "./workspaceProfile";
import { disarmCompetitorOnboarding } from "./training/competitorOnboardingState";
import { showToast } from "./Toast";

const UNTRACED_IPC_METHODS = new Set([
  "o11yEnvEnabled",
  "o11yPollDelta",
  "o11yClear",
  "traceStatus",
  "traceStart",
  "traceStop",
  "traceExportDialog",
]);

/** Wraps a native bridge object so every sync/async method call auto-records `cat: "ipc"` spans (and catches >50ms slow calls in always-on mode). */
export function createTracedPreview<T extends object>(target: T): T {
  return new Proxy(target, {
    get(obj, prop, receiver) {
      const value = Reflect.get(obj, prop, receiver);
      if (typeof value !== "function" || typeof prop !== "string") return value;
      if (UNTRACED_IPC_METHODS.has(prop)) {
        return (...args: unknown[]) => value.apply(obj, args);
      }
      return (...args: unknown[]) => traceIpcCall(prop, () => value.apply(obj, args));
    },
  });
}

export const preview: Preview = createTracedPreview(new Preview(process.dataDir));

// ── The C++ compiler, detected once and on 重新检测 (authoring-ui-refactor §6.1) ──────
// Status slots say 「没有找到 C++ 编译器」 before any check is started.

export const toolchainState = signal<ToolchainStatusJs | undefined>(undefined);

/** Detects the compilers again and remembers the result. */
export function refreshToolchain(): ToolchainStatusJs {
  const next = preview.toolchainStatus();
  toolchainState.set(next);
  return next;
}

let toolchainLoading = false;

/** Lazily detects the host C++ toolchain once (off-startup so cold launch never stalls ~112ms). */
export function ensureToolchainLoaded(): void {
  if (toolchainState() !== undefined || toolchainLoading) return;
  toolchainLoading = true;
  if (typeof preview.toolchainStatusAsync === "function") {
    void preview
      .toolchainStatusAsync()
      .then((next) => {
        toolchainState.set(next);
      })
      .finally(() => {
        toolchainLoading = false;
      });
    return;
  }
  try {
    refreshToolchain();
  } finally {
    toolchainLoading = false;
  }
}

/** Whether no C++ compiler is usable (unknown until the first detection). */
export function compilerMissing(): boolean {
  const s = toolchainState();
  return !!s && !s.active;
}

// Silent startup OJ auto-sync (runs at most once per session on a background thread; silent on success).
setTimeout(() => {
  try {
    if (typeof preview.startupSyncIfEnabled === "function") {
      void preview.startupSyncIfEnabled().then((synced) => {
        if (synced) refresh();
      });
    }
  } catch {
    // Ignore in headless tests or when no data directory is configured.
  }
}, 200);

/** What the studio shows: a problem, or a contest (and the problem of it in the editor). */
export type StudioTarget = {
  target: "problem" | "contest";
  id: string;
  label?: string;
  initialTab?: "statement" | "samples" | "editorial" | "build";
};

/** An error the views show with `ErrorDisplay`: the Core's code and raw text, and where it came from. */
export type UiError = { code?: string | null; error?: string | null; context?: string; referencing?: string[] };

export function errorOf(res: ActionResult, context?: string): UiError | undefined {
  if (res.ok) return undefined;
  return { code: res.code, error: res.error, context, referencing: res.referencingContests };
}

// ── Workspace ────────────────────────────────────────────────────────────────

export const info = signal<WorkspaceInfo>(preview.workspace());
let lastThemeOverrides: ThemeOverridesInput | null = null;

/** Reloads and applies global `<dataDir>/theme.toml` overrides. */
export function reloadThemeOverrides() {
  try {
    const loaded = preview.loadThemeOverrides();
    lastThemeOverrides = loaded;
    applyThemeOverrides(loaded);
  } catch {
    // Headless test environments without theme file stay on default palette.
  }
}

/** Optimistically switches the active theme preset and persists it to `<dataDir>/theme.toml`. */
export function selectThemePreset(id: ThemePresetId): ActionResult {
  const normalized = normalizeThemePresetId(id);
  const optimistic: ThemeOverridesInput = {
    ...(lastThemeOverrides ?? { lightColors: [], darkColors: [] }),
    preset: normalized,
  };
  applyThemeOverrides(optimistic);

  const setter = (preview as { setThemePreset?: (preset: string) => ActionResult }).setThemePreset;
  if (typeof setter !== "function") {
    lastThemeOverrides = optimistic;
    return { ok: true };
  }
  try {
    const res = setter.call(preview, normalized);
    if (!res.ok) {
      reloadThemeOverrides();
      return res;
    }
    lastThemeOverrides = optimistic;
    return res;
  } catch (err) {
    reloadThemeOverrides();
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
}

reloadThemeOverrides();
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
/** Bumped whenever the open workspace switches to a different root, so views clear stale filters/errors. */
export const workspaceVersion = signal(0);
/** Why the last attempt to open a workspace failed, for the views that opened it. */
export const openError = signal<UiError | undefined>(undefined);
/** Whether a Polygon ZIP import is currently in flight. */
export const importingPolygon = signal(false);
/** Non-fatal warnings from the most recent Polygon import, shown cleanly until dismissed. */
export const importWarnings = signal<{ title: string; warnings: PackageWarningJs[] } | undefined>(undefined);

export function hasWorkspace(): boolean {
  return info().root !== "";
}

/** Reads the workspace again after a change and tells the views. */
export function refresh() {
  const next = preview.workspace();
  batch(() => {
    info.set(next);
    if (!spaceEnabled(space())) space.set(firstVisibleSpace());
    revision.set(revision() + 1);
  });
}

// ── Preferences ──────────────────────────────────────────────────────────────

let prefs: AppPrefsJs = preview.loadPrefs();
let prefsDirty = false;
let prefsTimer: number | undefined;
let visitTimer: number | undefined;

// Initialize i18n from OS locale and persisted language preference.
try {
  systemLocale.set(normalizeLocale(preview.systemLocale()));
} catch {
  // Headless tests stay on default locale.
}
languagePref.set(normalizeLanguagePref(prefs.language));

export function updateLanguagePref(pref: LanguagePref): void {
  const next = normalizeLanguagePref(pref);
  languagePref.set(next);
  savePrefs({ language: next });
}

export function loadPrefs(): AppPrefsJs {
  return prefs;
}

/** Updates the in-memory `prefs` cache for fields already persisted by dedicated native setters. */
export function syncPrefsCache(patch: Partial<AppPrefsJs>) {
  prefs = { ...prefs, ...patch };
}

export let splitRatio = clampRatio(prefs.splitRatio);
export const splitRatioSignal = signal(splitRatio);

/** Views with a collapsible left `Sidebar` (Phase 8F-Refine G-3); each remembers its own state. */
export type SidebarView = "library" | "contests" | "snippets" | "trd" | "tools" | "wiki" | "notes" | "practice";

/** Persisted set of views whose sidebar is collapsed (default: all open). */
const collapsedSidebars = signal<ReadonlySet<string>>(new Set(prefs.collapsedSidebars ?? []));

export function sidebarOpen(view: SidebarView): boolean {
  return !collapsedSidebars().has(view);
}

export function setSidebarOpen(view: SidebarView, open: boolean) {
  const next = new Set(collapsedSidebars());
  if (open) next.delete(view);
  else next.add(view);
  collapsedSidebars.set(next);
  savePrefs({ collapsedSidebars: [...next].sort() });
}

export function toggleSidebar(view: SidebarView) {
  setSidebarOpen(view, !sidebarOpen(view));
}

/** Persisted library dynamic grouping mode (default "none"). */
export const libraryGroupBy = signal<LibraryGroupBy>(
  isLibraryGroupBy(prefs.libraryGroupBy) ? prefs.libraryGroupBy : "none",
);

export function setLibraryGroupBy(mode: LibraryGroupBy) {
  libraryGroupBy.set(mode);
  savePrefs({ libraryGroupBy: mode });
}

/** 做题 → 题目「分组方式」(Phase 11C 第六轮): `none` (by latest activity) unless picked. */
export const practiceGroupBy = signal<PracticeGroupBy>(isPracticeGroupBy(prefs.practiceGroupBy) ? prefs.practiceGroupBy : "none");

export function setPracticeGroupBy(mode: PracticeGroupBy) {
  practiceGroupBy.set(mode);
  savePrefs({ practiceGroupBy: mode });
}

/**
 * Global zero-trace switch for the built-in AI assistant (Phase 12B).
 * Factory default is `true`. When `false`, all AI top-bar buttons, shortcuts (`Cmd+J`),
 * command palette actions, and background agent activity are completely disabled.
 */
export const aiEnabled = signal<boolean>(prefs.aiEnabled !== false);

/** Registered cleanup callbacks invoked immediately when `aiEnabled` transitions to `false`. */
const aiDisableListeners = new Set<() => void>();

export function onAiDisabled(fn: () => void): () => void {
  aiDisableListeners.add(fn);
  return () => aiDisableListeners.delete(fn);
}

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
    for (const fn of aiDisableListeners) {
      try {
        fn();
      } catch {
        // Best-effort abort/teardown.
      }
    }
  }
}

export type AiExecutionMode = "ask" | "agent";
import { AI_PANEL_DEFAULT_WIDTH, AI_PANEL_MAX_WIDTH, AI_PANEL_MIN_WIDTH } from "./tokens";
export { AI_PANEL_DEFAULT_WIDTH, AI_PANEL_MAX_WIDTH, AI_PANEL_MIN_WIDTH };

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
  clampAiPanelWidth(prefs.aiPanelWidth ?? AI_PANEL_DEFAULT_WIDTH),
);
/** Live width while dragging the AI panel resize handle; `undefined` when idle. */
export const aiPanelDragWidth = signal<number | undefined>(undefined);
/** Reserved right inset below the full-width TitleBar while the AI companion panel is docked open. */
export function aiPanelRightInset(): number {
  if (!aiEnabled() || !aiPanelOpen()) return 0;
  return aiPanelDragWidth() ?? aiPanelWidth();
}
/** Persisted execution mode (`"ask"` | `"agent"`, default `"agent"`). */
export const aiMode = signal<AiExecutionMode>(prefs.aiMode === "ask" ? "ask" : "agent");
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

/** Flushes any pending debounced preferences write to disk immediately. */
export function flushPrefs() {
  if (prefsTimer !== undefined) {
    clearTimeout(prefsTimer);
    prefsTimer = undefined;
  }
  if (!prefsDirty) return;
  prefsDirty = false;
  preview.savePrefs(prefs);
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

/** Merges `patch` into the in-memory preferences immediately and debounces disk persistence
 *  so high-frequency gestures (splitter drags, view switches, drawer toggles) never block the UI thread. */
export function savePrefs(patch: Partial<AppPrefsJs>) {
  let changed = false;
  for (const key of Object.keys(patch) as (keyof AppPrefsJs)[]) {
    if (patch[key] !== prefs[key]) {
      changed = true;
      break;
    }
  }
  if (!changed) return;
  prefs = { ...prefs, ...patch };
  if (patch.splitRatio !== undefined) {
    const next = clampRatio(patch.splitRatio);
    if (Math.abs(next - splitRatio) > 0.002) {
      splitRatio = next;
      splitRatioSignal.set(splitRatio);
    }
  }
  prefsDirty = true;
  if (prefsTimer !== undefined) clearTimeout(prefsTimer);
  prefsTimer = setTimeout(() => {
    prefsTimer = undefined;
    if (!prefsDirty) return;
    prefsDirty = false;
    preview.savePrefs(prefs);
  }, 600);
}

// ── Where the user is ────────────────────────────────────────────────────────

// ── Nav rail layout (Phase 10 §1.2) ─────────────────────────────────────────

/** The user's nav rail order (may hold stale ids; read through `orderedTopSpaces`). */
export const navOrder = signal<string[]>(prefs.navOrder ?? []);
/** Spaces the user hid from the nav rail. */
export const navHidden = signal<string[]>(prefs.navHidden ?? []);

export function navOpts(): NavOpts {
  return { hasWorkspace: hasWorkspace(), order: navOrder(), hidden: navHidden() };
}

/** Whether `s` is currently shown in the nav rail (and so can be navigated to). */
export function spaceEnabled(s: Space): boolean {
  return spaceVisible(s, navOpts());
}

/** Whether the user hid `s` from the rail (independent of whether a workspace is open). */
export function spaceHidden(s: Space): boolean {
  return !isPinnedSpace(s) && navHidden().includes(s);
}

/** Where to land when the current space disappears. */
export function firstVisibleSpace(): Space {
  // With no workspace, any workspace-bound space shows the welcome view.
  if (!hasWorkspace()) return "training";
  return visibleSpaces(navOpts())[0] ?? "settings";
}

/** Persists a new nav rail order. */
export function setNavOrder(order: readonly TopSpace[]) {
  const next = orderedTopSpaces(order);
  navOrder.set(next);
  savePrefs({ navOrder: next });
}

/** Shows or hides `s` in the nav rail; at least one hideable space always stays visible. */
export function setSpaceHidden(s: TopSpace, hidden: boolean) {
  if (isPinnedSpace(s)) return;
  const cur = navHidden();
  if (hidden === cur.includes(s)) return;
  if (hidden && !canHideSpace(s)) return;
  const next = hidden ? [...cur, s] : cur.filter((x) => x !== s);
  navHidden.set(next);
  savePrefs({ navHidden: next });
  if (hidden && s === "authoring" && settingsSection() === "layout") {
    settingsSection.set(firstVisibleSettingsSection());
  }
  if (hidden && space() === s) goSpace(firstVisibleSpace());
}

/** False when `s` is the last visible hideable space. */
export function canHideSpace(s: TopSpace): boolean {
  if (isPinnedSpace(s)) return false;
  const hidden = navHidden();
  return orderedTopSpaces(navOrder()).some((x) => x !== s && !isPinnedSpace(x) && !hidden.includes(x));
}

export type AuthoringTab = "problems" | "contests";
/** The active tab of the authoring space (remembered across launches). */
export const authoringTab = signal<AuthoringTab>(prefs.authoringTab === "contests" ? "contests" : "problems");

export function setAuthoringTab(tab: AuthoringTab) {
  authoringTab.set(tab);
  savePrefs({ authoringTab: tab });
}

/** Opens the authoring space on `tab`. */
export function goAuthoring(tab: AuthoringTab) {
  setAuthoringTab(tab);
  goSpace("authoring");
}

function initialSpace(): Space {
  const s = prefs.lastSpace as Space;
  const known = s === "settings" || orderedTopSpaces().includes(s as TopSpace);
  return known && (!hasWorkspace() || spaceEnabled(s)) ? s : firstVisibleSpace();
}

export const space = signal<Space>(initialSpace());
export type SettingsSection =
  | "workspace"
  | "navigation"
  | "layout"
  | "practice"
  | "toolchain"
  | "accounts"
  | "extensions"
  | "ai"
  | "appearance"
  | "shortcuts"
  | "about";
/** Accepted by `goSettings`: includes legacy `"sidebar"` -> `"navigation"` and `"editor"` -> `"appearance"` aliases. */
export type SettingsSectionTarget = SettingsSection | "sidebar" | "editor";

export function firstVisibleSettingsSection(): SettingsSection {
  return "workspace";
}

export function resolveSettingsSection(
  section: SettingsSectionTarget,
  authoringHidden = spaceHidden("authoring"),
): SettingsSection {
  if (section === "sidebar") return "navigation";
  if (section === "editor") return "appearance";
  if (section === "layout" && authoringHidden) return firstVisibleSettingsSection();
  return section;
}

export const settingsSection = signal<SettingsSection>("accounts");
/** Category filter of Settings → Extensions (Phase 9D §5.1). */
export const extensionsFilter = signal<ExtFilter>("all");

/** Which info segment a「获取更多」request is for (`RepoPluginEntry.provides`). */
export type InfoProvides = "nav" | "feed" | "board";
export interface GetMoreScope {
  category: ExtCategory;
  provides?: InfoProvides;
}
/** The in-place install dialog (Phase 9D §5.2); `undefined` while closed. */
export const getMoreScope = signal<GetMoreScope | undefined>(undefined);

export function openGetMore(category: ExtCategory, provides?: InfoProvides) {
  getMoreScope.set({ category, provides });
}
export const brandReplayOpen = signal(false);
export const newWorkspaceModalOpen = signal(false);

/** Bumped whenever plugins are enabled, disabled, installed, or reloaded so Tools/Palette/IO menus refresh. */
export const pluginsRevision = signal(0);
/** Per-plugin revision counters so modifying/installing an unrelated plugin never reloads an open PluginWebView. */
const pluginRevisions = new Map<string, Signal<number>>();

function getPluginRevisionSignal(pluginId: string): Signal<number> {
  let sig = pluginRevisions.get(pluginId);
  if (!sig) {
    sig = signal(0);
    pluginRevisions.set(pluginId, sig);
  }
  return sig;
}

/** Reactive per-plugin revision number (only increments when `pluginId` itself changes or on full rescan). */
export function pluginRevisionFor(pluginId: string): number {
  return getPluginRevisionSignal(pluginId)();
}

/** Bumps revision counters for specific plugin IDs (or all tracked plugins when `changedIds` is `undefined`). */
export function bumpPluginRevisions(changedIds?: readonly string[] | null) {
  if (changedIds === undefined || changedIds === null) {
    batch(() => {
      for (const sig of pluginRevisions.values()) {
        sig.set(sig() + 1);
      }
    });
    return;
  }
  if (changedIds.length === 0) return;
  batch(() => {
    for (const id of changedIds) {
      if (!id) continue;
      const sig = getPluginRevisionSignal(id);
      sig.set(sig() + 1);
    }
  });
}

/** Preloaded/cached plugins overview so Settings → Extensions renders immediately with zero blank frame. */
export const cachedPluginsOverview = signal<PluginsOverviewJs | undefined>(undefined);
/** Shared reactive last-synced timestamp (ISO string) kept in sync between TrainingView and Settings → Accounts. */
export const globalLastSyncedAt = signal<string | null>(null);

export function setGlobalLastSyncedAt(ts: string | null | undefined) {
  if (ts !== undefined) {
    globalLastSyncedAt.set(ts);
  }
}

export function refreshOjPlatformsMetadata(): OjPlatformMetadata[] {
  try {
    if (typeof preview.ojPlatformsMetadata === "function") {
      const res = preview.ojPlatformsMetadata();
      if (res.ok && res.reportJson) {
        const list = parseOjPlatformsMetadata(res.reportJson);
        setOjPlatformsMetadata(list);
        return list;
      }
    }
  } catch {
    // Ignore in headless tests without a native plugin manager.
  }
  return ojPlatformsMetadata();
}

export function refreshPluginsOverview(reload = false): PluginsOverviewJs {
  const next = reload ? preview.reloadPlugins() : preview.getPluginsOverview();
  cachedPluginsOverview.set(next);
  if (next?.lastSyncedAt !== undefined) {
    globalLastSyncedAt.set(next.lastSyncedAt ?? null);
  }
  refreshOjPlatformsMetadata();
  return next;
}

export function notifyPluginsChanged(changedPluginIds?: readonly string[] | null) {
  try {
    if (typeof preview.getPluginsOverview === "function") {
      const next = preview.getPluginsOverview();
      cachedPluginsOverview.set(next);
      if (next?.lastSyncedAt !== undefined) {
        globalLastSyncedAt.set(next.lastSyncedAt ?? null);
      }
    }
  } catch {
    // Ignore in headless tests without a native plugin manager.
  }
  refreshOjPlatformsMetadata();
  try {
    refreshWorkspaceMissingExtensions(preview, { notify: false, workspaceRoot: info().root });
  } catch {
    // Ignore in headless tests without workspace profile support.
  }
  batch(() => {
    pluginsRevision.set(pluginsRevision() + 1);
    bumpPluginRevisions(changedPluginIds);
  });
}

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
export function reloadWorkspaceProfileState(opts?: { notifyMissingExtensions?: boolean; workspaceRoot?: string }) {
  if (prefsTimer !== undefined) {
    clearTimeout(prefsTimer);
    prefsTimer = undefined;
  }
  prefsDirty = false;
  try {
    const nextPrefs = preview.loadPrefs();
    prefs = nextPrefs;
    batch(() => {
      languagePref.set(normalizeLanguagePref(nextPrefs.language));
      navOrder.set(nextPrefs.navOrder ?? []);
      navHidden.set(nextPrefs.navHidden ?? []);
      libraryGroupBy.set(isLibraryGroupBy(nextPrefs.libraryGroupBy) ? nextPrefs.libraryGroupBy : "none");
      practiceGroupBy.set(isPracticeGroupBy(nextPrefs.practiceGroupBy) ? nextPrefs.practiceGroupBy : "none");
      aiEnabled.set(nextPrefs.aiEnabled !== false);
      aiMode.set(nextPrefs.aiMode === "ask" ? "ask" : "agent");
      if (!spaceEnabled(space())) space.set(firstVisibleSpace());
    });
  } catch {
    // Ignore in headless tests without a native prefs store.
  }
  reloadThemeOverrides();
  notifyPluginsChanged();
  bumpInfoRevision();
  const root = opts?.workspaceRoot ?? info().root;
  try {
    refreshWorkspaceProfileStatus(preview);
    refreshWorkspaceMissingExtensions(preview, {
      notify: Boolean(opts?.notifyMissingExtensions),
      workspaceRoot: root,
    });
  } catch {
    // Ignore in headless tests without workspace profile support.
  }
  for (const fn of workspaceProfileReloadListeners) {
    try {
      fn();
    } catch {
      // Best-effort reload.
    }
  }
}

setTimeout(() => {
  try {
    if (cachedPluginsOverview() === undefined && typeof preview.getPluginsOverview === "function") {
      cachedPluginsOverview.set(preview.getPluginsOverview());
    }
    if (ojPlatformsMetadata().length === 0) {
      refreshOjPlatformsMetadata();
    }
    if (hasWorkspace()) {
      refreshWorkspaceProfileStatus(preview);
      refreshWorkspaceMissingExtensions(preview, { notify: true, workspaceRoot: info().root });
    }
  } catch {
    // Ignore in headless tests.
  }
}, 0);

/** Currently requested plugin / headless tool / payload for the Tools space. */
export const activeToolPluginId = signal<string | undefined>(undefined);
export const activeToolId = signal<string | undefined>(undefined);
export const activeToolPayload = signal<unknown>(undefined);
export const activeToolMode = signal<"ui" | "headless" | undefined>(undefined);

/** Navigates to the Tools space, optionally selecting a plugin, headless tool, and initial payload. */
export function openToolPlugin(
  pluginId: string,
  opts?: { toolId?: string; payload?: unknown; mode?: "ui" | "headless" },
) {
  batch(() => {
    studio.set(undefined);
    activeSnippetStudio.set(undefined);
    activeTrdStudio.set(undefined);
    activeToolPluginId.set(pluginId);
    activeToolId.set(opts?.toolId);
    if (opts && "payload" in opts) {
      activeToolPayload.set(opts.payload);
    }
    activeToolMode.set(opts?.mode);
    space.set("tools");
  });
  savePrefs({ lastSpace: "tools", lastTarget: null, lastId: null, lastLabel: null });
}

/** Opens Settings → Extensions, optionally narrowed to one category (Phase 9D §5.1). */
export function openExtensions(filter: ExtFilter = "all") {
  batch(() => {
    extensionsFilter.set(filter);
    settingsSection.set("extensions");
  });
  goSpace("settings");
}

/** Opens the "New Workspace" modal so the user can choose between template and empty workspace. */
export function requestNewWorkspace() {
  newWorkspaceModalOpen.set(true);
}
export const studio = signal<StudioTarget | undefined>(restoreStudio());
export const book = signal<Book>(prefs.lastBook === "editorial" ? "editorial" : "statements");
export const paletteOpen = signal(false);

function restoreStudio(): StudioTarget | undefined {
  const w = info();
  if (w.root === "" || !prefs.lastId) return undefined;
  if (prefs.lastTarget === "problem" && w.problems.some((p) => p.id === prefs.lastId)) {
    return { target: "problem", id: prefs.lastId };
  }
  if (prefs.lastTarget === "contest") {
    const c = w.contests.find((x) => x.id === prefs.lastId);
    if (c) return { target: "contest", id: c.id, label: c.items.some((i) => i.label === prefs.lastLabel) ? prefs.lastLabel! : undefined };
  }
  return undefined;
}

export function goSpace(next: Space) {
  let target: Space = next;
  if (hasWorkspace() && !spaceEnabled(target)) target = firstVisibleSpace();
  batch(() => {
    studio.set(undefined);
    activeSnippetStudio.set(undefined);
    activeTrdStudio.set(undefined);
    if (target === "settings") {
      if (!hasWorkspace() && (settingsSection() === "workspace" || settingsSection() === "layout")) {
        settingsSection.set("accounts");
      } else if (settingsSection() === "layout" && spaceHidden("authoring")) {
        settingsSection.set(firstVisibleSettingsSection());
      }
    }
    space.set(target);
  });
  savePrefs({ lastSpace: target, lastTarget: null, lastId: null, lastLabel: null });
}

// ── Phase 9A/9B/9C: Info Hub navigation state ────────────────────────────────

export type InfoSubTab = "schedule" | "board" | "wiki" | "feed" | "nav";
const INFO_SUB_TAB_STORAGE_KEY = "xcpc.infoSubTab.v1";
const VALID_INFO_SUB_TABS: ReadonlySet<string> = new Set(["schedule", "board", "wiki", "feed", "nav"]);

export const infoSubTab = signal<InfoSubTab>("schedule");
let infoSubTabExplicitlySet = false;

export function setInfoSubTab(tab: InfoSubTab) {
  infoSubTabExplicitlySet = true;
  infoSubTab.set(tab);
  try {
    void Storage.setItem(INFO_SUB_TAB_STORAGE_KEY, tab).catch(() => {});
  } catch {
    // Headless test environments may not expose Storage.
  }
}

// Restore last visited Info sub-tab asynchronously on launch (default: "schedule").
try {
  void Storage.getItem(INFO_SUB_TAB_STORAGE_KEY)
    .then((raw) => {
      if (!infoSubTabExplicitlySet && raw && VALID_INFO_SUB_TABS.has(raw)) {
        infoSubTab.set(raw as InfoSubTab);
      }
    })
    .catch(() => {});
} catch {
  // Headless test environments may not expose Storage.
}
export const infoRevision = signal(0);
export const infoSourceManagerOpen = signal(false);
export const infoSyncTrigger = signal(0);
export const activeVpSessionId = signal<string | null>(null);
/** Which space hosts the active VP live standings ("info" when opened from 信息 → 榜单, "training" otherwise, B36). */
export const activeVpHost = signal<"training" | "info">("training");
/** A board contest to open next (set after a local import). */
export const boardFocusContestId = signal<string | null>(null);
/** The board contest page that is open (its formal round's id); `null` on the browse page. */
export const boardOpenContestId = signal<string | null>(null);

export interface WikiFocusTargetState {
  docUid?: string;
  packId?: string;
  pluginId?: string;
  relPath?: string;
  anchor?: string;
  skillNodeId?: string;
  searchQuery?: string;
  seq: number;
}

let wikiFocusSeq = 0;
export const wikiFocusTarget = signal<WikiFocusTargetState | null>(null);

/** The wiki's library manager (mount, import, sync, relocate, remove), opened from the toolbar. */
export const wikiManagerOpen = signal(false);

/** Wiki pages read most recently (`doc_uid`s, newest first), persisted in the preferences. */
export const wikiRecent = signal<readonly string[]>(prefs.wikiRecent ?? []);

/** Records a page as just read (front of the list, at most 8). */
export function pushWikiRecent(docUid: string) {
  const cur = wikiRecent();
  if (cur[0] === docUid) return;
  const next = [docUid, ...cur.filter((d) => d !== docUid)].slice(0, 8);
  wikiRecent.set(next);
  savePrefs({ wikiRecent: next });
}

export function bumpInfoRevision() {
  infoRevision.set(infoRevision() + 1);
}

export function goInfo(
  tab?: InfoSubTab,
  opts?: { openSourceManager?: boolean; triggerSync?: boolean },
) {
  if (spaceHidden("info")) return;
  batch(() => {
    if (tab) setInfoSubTab(tab);
    if (opts?.openSourceManager) infoSourceManagerOpen.set(true);
    if (opts?.triggerSync) infoSyncTrigger.set(infoSyncTrigger() + 1);
  });
  goSpace("info");
}

export function goInfoWiki(target?: Omit<WikiFocusTargetState, "seq">) {
  if (spaceHidden("info")) return;
  batch(() => {
    setInfoSubTab("wiki");
    if (target) {
      wikiFocusTarget.set({ ...target, seq: ++wikiFocusSeq });
    }
  });
  goSpace("info");
}

// ── Phase 5: Snippets & Living TRD navigation state ──────────────────────────

export const snippetsSubTab = signal<"library" | "trds">("library");
export const selectedSnippetSlug = signal<string | undefined>(undefined);
export const selectedTrdId = signal<string | undefined>(undefined);
export const activeSnippetStudio = signal<string | undefined>(undefined);
export const activeTrdStudio = signal<string | undefined>(undefined);
export const newSnippetSeed = signal<{ code?: string; sourceProblem?: string; title?: string } | undefined>(undefined);
export const newTrdModalOpen = signal(false);
export const snippetsRevision = signal(0);

export function bumpSnippetsRevision() {
  snippetsRevision.set(snippetsRevision() + 1);
}

export function openNewSnippetModal(seed?: { code?: string; sourceProblem?: string; title?: string }) {
  newSnippetSeed.set(seed ?? {});
}

export function openSnippetStudio(slug: string) {
  batch(() => {
    studio.set(undefined);
    activeTrdStudio.set(undefined);
    selectedSnippetSlug.set(slug);
    activeSnippetStudio.set(slug);
  });
}

export function closeSnippetStudio() {
  activeSnippetStudio.set(undefined);
}

export function openTrdStudio(id: string) {
  batch(() => {
    studio.set(undefined);
    activeSnippetStudio.set(undefined);
    selectedTrdId.set(id);
    activeTrdStudio.set(id);
  });
}

export function closeTrdStudio() {
  activeTrdStudio.set(undefined);
}

export function jumpToProblem(problemId: string) {
  batch(() => {
    studio.set(undefined);
    activeSnippetStudio.set(undefined);
    activeTrdStudio.set(undefined);
    selectedProblem.set(problemId);
    authoringTab.set("problems");
    space.set("authoring");
  });
  savePrefs({ lastSpace: "authoring", authoringTab: "problems", lastTarget: null, lastId: null, lastLabel: null });
}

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
    studio.set(undefined);
    activeSnippetStudio.set(undefined);
    activeTrdStudio.set(undefined);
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
    studio.set(undefined);
    activeSnippetStudio.set(undefined);
    activeTrdStudio.set(undefined);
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
    studio.set(undefined);
    activeSnippetStudio.set(undefined);
    activeTrdStudio.set(undefined);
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

/** Navigates from Training Skill Tree inspector directly to a verified snippet in Snippets space. */
export function jumpToSnippet(slug: string) {
  if (spaceHidden("snippets")) return;
  batch(() => {
    studio.set(undefined);
    activeTrdStudio.set(undefined);
    snippetsSubTab.set("library");
    selectedSnippetSlug.set(slug);
    activeSnippetStudio.set(slug);
    space.set("snippets");
  });
  savePrefs({ lastSpace: "snippets", lastTarget: null, lastId: null, lastLabel: null });
}

// ── 笔记 (Phase 10 §4) ───────────────────────────────────────────────────────

/** The object the timeline is narrowed to (`<kind>:<target>` or `contest:<id>`); `seq` changes per request. */
export const notesContext = signal<{ link: string; body?: string; seq: number } | undefined>(undefined);
let notesContextSeq = 0;

/** Whether the notes entry points (做题, wiki pages, skills, VP review) show. */
export function notesEnabled(): boolean {
  return hasWorkspace() && spaceEnabled("notes");
}

/** Opens 笔记, narrowed to the notes about `link` (or the whole timeline without it). */
export function openNotes(opts?: { link?: string; body?: string }) {
  if (!notesEnabled()) return;
  notesContext.set(opts?.link ? { link: opts.link, body: opts.body, seq: ++notesContextSeq } : undefined);
  goSpace("notes");
}

/** Leaves the timeline's narrowing. */
export function clearNotesContext() {
  notesContext.set(undefined);
}

/** Controls the collapsible "Advanced" block in Settings -> Toolchain (e.g. expanded when jumping from offline Library Checker toast). */
export const toolchainAdvancedOpen = signal(false);

/** Navigates directly to a specific settings section. */
export function goSettings(section: SettingsSectionTarget, opts?: { expandAdvanced?: boolean }) {
  if (opts?.expandAdvanced) toolchainAdvancedOpen.set(true);
  settingsSection.set(resolveSettingsSection(section));
  goSpace("settings");
}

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

// ── Opening workspaces ───────────────────────────────────────────────────────

/** Makes `next` the open workspace (or reports why not), restarting the watch loop. */
function adopt(next: WorkspaceInfo, failContext: string) {
  if (next.root === "") {
    openError.set({ error: next.error, context: failContext });
    return false;
  }
  const switched = next.root !== info().root;
  if (switched) {
    disarmCompetitorOnboarding();
    prefs = { ...prefs, recentWorkspaces: preview.recentWorkspaces() };
  }
  batch(() => {
    openError.set(next.error ? { error: next.error, context: failContext } : undefined);
    if (switched) {
      importWarnings.set(undefined);
      studio.set(undefined);
      activeSnippetStudio.set(undefined);
      activeTrdStudio.set(undefined);
      selectedProblem.set(undefined);
      selectedContest.set(undefined);
      selectedSnippetSlug.set(undefined);
      selectedTrdId.set(undefined);
      archivedExpanded.set(false);
      unfreezeFor.set(undefined);
      dialog.set(undefined);
      paletteOpen.set(false);
      batchTask.set(undefined);
      batchStreamGeneration += 1;
      workspaceVersion.set(workspaceVersion() + 1);
    }
    info.set(next);
    if (!spaceEnabled(space())) space.set(firstVisibleSpace());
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

/** A folder to make a workspace in: opens it when it already is one. */
export async function newWorkspace(template?: string, opts?: { initialSpace?: Space }) {
  const picked = await preview.pickFolder({
    title: t("dialog.pickFolder.title"),
    buttonLabel: t("dialog.pickFolder.button"),
  });
  if (picked.cancelled) return;
  if (picked.error) {
    openError.set({ error: picked.error, context: t("ctx.newWorkspace") });
    return;
  }
  if (picked.isWorkspace && picked.workspaceRoot) {
    if (!guardWorkspaceTransition()) return;
    const seq = beginWorkspaceTransition();
    try {
      const next = await preview.openWorkspace(picked.workspaceRoot, false);
      if (!isLatestWorkspaceTransition(seq)) return;
      if (adopt(next, t("ctx.openWorkspace")) && opts?.initialSpace) {
        goSpace(opts.initialSpace);
      }
    } finally {
      finishWorkspaceTransition();
    }
    return;
  }
  if (!guardWorkspaceTransition()) return;
  const seq = beginWorkspaceTransition();
  try {
    const next = await preview.initWorkspace(picked.path, template ?? null);
    if (!isLatestWorkspaceTransition(seq)) return;
    if (adopt(next, t("ctx.newWorkspace")) && opts?.initialSpace) {
      goSpace(opts.initialSpace);
    }
  } finally {
    finishWorkspaceTransition();
  }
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
  let hidAuthoring = false;
  if (next.problems.length === 0 && next.contests.length === 0 && !spaceHidden("authoring") && canHideSpace("authoring")) {
    setSpaceHidden("authoring", true);
    hidAuthoring = true;
  }
  if (!spaceHidden("training")) {
    goSpace("training");
  }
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
    : (prefs.recentWorkspaces ?? []).filter((p) => p !== path);
  prefs = { ...prefs, recentWorkspaces: next };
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
    importWarnings.set(undefined);
    studio.set(undefined);
    activeSnippetStudio.set(undefined);
    activeTrdStudio.set(undefined);
    selectedProblem.set(undefined);
    selectedContest.set(undefined);
    selectedSnippetSlug.set(undefined);
    selectedTrdId.set(undefined);
    archivedExpanded.set(false);
    unfreezeFor.set(undefined);
    dialog.set(undefined);
    paletteOpen.set(false);
    batchTask.set(undefined);
    batchStreamGeneration += 1;
    info.set(next);
    space.set("training");
    workspaceVersion.set(workspaceVersion() + 1);
    revision.set(revision() + 1);
  });
  resetMissingExtensionsNoticeKey();
  disarmCompetitorOnboarding();
  reloadWorkspaceProfileState({ notifyMissingExtensions: false, workspaceRoot: "" });
}

/** The native initializer has already switched workspaces. Adopt its snapshot once. */
export function adoptNewWorkspace(next: WorkspaceInfo, seq?: number) {
  if (seq !== undefined && !isLatestWorkspaceTransition(seq)) return false;
  return adopt(next, t("ctx.newWorkspace"));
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

// ── Appearance & editor typography persistence ───────────────────────────────

const APPEARANCE_STORAGE_KEY = "xcpc.appearance.v1";

/** Restores persisted appearance mode and editor typography from NSH Storage. */
export async function hydrateAppearancePrefs(): Promise<void> {
  try {
    const raw = await Storage.getItem(APPEARANCE_STORAGE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw) as AppearancePrefs;
    if (parsed && typeof parsed === "object") {
      applyAppearancePrefs(parsed);
    }
  } catch {
    // Ignore corrupt payloads or headless environments without Storage.
  }
}

/** Persists the current appearance mode and editor typography into NSH Storage. */
export function persistAppearancePrefs(): void {
  const payload: AppearancePrefs = {
    appearance: appearanceMode(),
    editorFontSize: editorFontSize(),
    editorLineHeight: editorLineHeight(),
    editorLigatures: editorLigatures(),
    editorSourceMode: editorSourceMode(),
  };
  try {
    void Storage.setItem(APPEARANCE_STORAGE_KEY, JSON.stringify(payload)).catch(() => {});
  } catch {
    // Headless test environments may not expose Storage.
  }
}

export function updateAppearanceMode(mode: AppearanceMode): void {
  setAppearanceMode(mode);
  persistAppearancePrefs();
}

export function updateEditorFontSize(size: number): void {
  setEditorFontSize(size);
  persistAppearancePrefs();
}

export function updateEditorLineHeight(lineHeight: number): void {
  setEditorLineHeight(lineHeight);
  persistAppearancePrefs();
}

export function updateEditorLigatures(enabled: boolean): void {
  setEditorLigatures(enabled);
  persistAppearancePrefs();
}

export function updateEditorSourceMode(enabled: boolean): void {
  setEditorSourceMode(enabled);
  persistAppearancePrefs();
}

export function resetEditorTypography(): void {
  batch(() => {
    setEditorFontSize(DEFAULT_EDITOR_FONT_SIZE);
    setEditorLineHeight(DEFAULT_EDITOR_LINE_HEIGHT);
    setEditorLigatures(DEFAULT_EDITOR_LIGATURES);
  });
  persistAppearancePrefs();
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

let pluginWatchStarted = false;

/** The `nextPluginChange()` loop: watches `<dataDir>/plugins/` and linked dev plugin targets for hot reload. */
export function startPluginWatch() {
  if (pluginWatchStarted) return;
  if (typeof preview.nextPluginChange !== "function") return;
  pluginWatchStarted = true;
  void (async () => {
    for (;;) {
      const ev = await preview.nextPluginChange();
      if (ev.kind === "closed") {
        pluginWatchStarted = false;
        return;
      }
      const changedIds = ev.changedPluginIds;
      if (ev.kind === "rescan") {
        notifyPluginsChanged(undefined);
      } else if (Array.isArray(changedIds)) {
        notifyPluginsChanged(changedIds);
      } else {
        notifyPluginsChanged([]);
      }
      refresh();
    }
  })();
}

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

/** The row selected in each space, kept across space switches. */
export const selectedProblem = signal<string | undefined>(undefined);
export const selectedContest = signal<string | undefined>(undefined);
/** Whether the collapsible "已归档" section in the contests sidebar is expanded. */
export const archivedExpanded = signal(false);

/** Navigates to the contests space, auto-expanding the archived section if the target contest is archived. */
export function jumpToContest(contestId: string) {
  const c = info().contests.find((x) => x.id === contestId);
  if (c?.archived) archivedExpanded.set(true);
  selectedContest.set(contestId);
  goAuthoring("contests");
}

/** The contest whose unfreeze waits for the user's confirmation (GUI only). */
export const unfreezeFor = signal<string | undefined>(undefined);

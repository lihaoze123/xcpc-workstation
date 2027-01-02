// Plugin overview cache, hot-reload watcher, tool launcher state, and C++ toolchain detection.

import { batch, signal, type Signal } from "nsh";
import type { PluginsOverviewJs, ToolchainStatusJs } from "xcpc-workstation/native";
import type { OjPlatformMetadata } from "../training/difficulty";
import { ojPlatformsMetadata, setOjPlatformsMetadata } from "../training/difficultyState";
import { refreshWorkspaceMissingExtensions } from "../workspaceProfile";
import { preview } from "./bridge";
import { closeStudioOverlays, space } from "./navigation";
import { savePrefs } from "./prefs";
import { info, onWorkspaceProfileReload, refresh } from "./workspace";

// ── C++ compiler toolchain (authoring-ui-refactor §6.1) ──────────────────────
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

// ── Plugins cache & watcher ──────────────────────────────────────────────────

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
function bumpPluginRevisions(changedIds?: readonly string[] | null) {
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
      if (res.ok && res.platforms) {
        setOjPlatformsMetadata(res.platforms);
        return res.platforms;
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

// ── Tool launcher ────────────────────────────────────────────────────────────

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
    closeStudioOverlays();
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

onWorkspaceProfileReload(() => {
  notifyPluginsChanged();
});

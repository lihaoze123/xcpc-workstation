// Space navigation, nav rail layout, settings routing, and global shell modals.

import { batch, signal } from "nsh";
import type { WorkspaceInfo } from "xcpc-workstation/native";
import type { ExtCategory, ExtFilter } from "../extensionCategories";
import { isPinnedSpace, orderedTopSpaces, spaceVisible, visibleSpaces, type NavOpts, type Space, type TopSpace } from "../logic";
import { workspaceProfileStatus } from "../workspaceProfile";
import { loadPrefs, savePrefs } from "./prefs";
import {
  hasWorkspace,
  onWorkspaceProfileReload,
  onWorkspaceReset,
  onWorkspaceSnapshot,
  onWorkspaceSwitched,
  setQuickStartNavigator,
} from "./workspace";

// ── Studio overlay closer hooks (registered by studio.ts & snippetsStore.ts) ─

const studioOverlayClosers = new Set<() => void>();

/** Registers a callback to close full-window studio overlays when navigating to another space. */
export function registerStudioOverlayCloser(fn: () => void): () => void {
  studioOverlayClosers.add(fn);
  return () => studioOverlayClosers.delete(fn);
}

/** Closes all registered full-window studio overlays (must be called inside `batch()` or standalone). */
export function closeStudioOverlays() {
  for (const fn of studioOverlayClosers) {
    fn();
  }
}

// ── Nav rail layout (Phase 10 §1.2) ──────────────────────────────────────────

const initialPrefs = loadPrefs();

/** The user's nav rail order (may hold stale ids; read through `orderedTopSpaces`). */
export const navOrder = signal<string[]>(initialPrefs.navOrder ?? []);
/** Spaces the user hid from the nav rail. */
export const navHidden = signal<string[]>(initialPrefs.navHidden ?? []);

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

/** False when `s` is the last visible hideable space. */
export function canHideSpace(s: TopSpace): boolean {
  if (isPinnedSpace(s)) return false;
  const hidden = navHidden();
  return orderedTopSpaces(navOrder()).some((x) => x !== s && !isPinnedSpace(x) && !hidden.includes(x));
}

export type AuthoringTab = "problems" | "contests";
/** The active tab of the authoring space (remembered across launches). */
export const authoringTab = signal<AuthoringTab>(initialPrefs.authoringTab === "contests" ? "contests" : "problems");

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
  const s = initialPrefs.lastSpace as Space;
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
export const paletteOpen = signal(false);

/** Opens the "New Workspace" modal so the user can choose between template and empty workspace. */
export function requestNewWorkspace() {
  newWorkspaceModalOpen.set(true);
}

/** Controls the collapsible "Advanced" block in Settings -> Toolchain (e.g. expanded when jumping from offline Library Checker toast). */
export const toolchainAdvancedOpen = signal(false);

export function goSpace(next: Space) {
  let target: Space = next;
  if (hasWorkspace() && !spaceEnabled(target)) target = firstVisibleSpace();
  batch(() => {
    closeStudioOverlays();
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

/** Opens Settings → Extensions, optionally narrowed to one category (Phase 9D §5.1). */
export function openExtensions(filter: ExtFilter = "all") {
  batch(() => {
    extensionsFilter.set(filter);
    settingsSection.set("extensions");
  });
  goSpace("settings");
}

/** Navigates directly to a specific settings section. */
export function goSettings(section: SettingsSectionTarget, opts?: { expandAdvanced?: boolean }) {
  if (opts?.expandAdvanced) toolchainAdvancedOpen.set(true);
  settingsSection.set(resolveSettingsSection(section));
  goSpace("settings");
}

// ── Workspace lifecycle bindings ─────────────────────────────────────────────

onWorkspaceReset(() => {
  paletteOpen.set(false);
});

onWorkspaceSnapshot((kind) => {
  if (kind === "close") {
    space.set("training");
  } else if (!spaceEnabled(space())) {
    space.set(firstVisibleSpace());
  }
});

onWorkspaceProfileReload(() => {
  const nextPrefs = loadPrefs();
  batch(() => {
    navOrder.set(nextPrefs.navOrder ?? []);
    navHidden.set(nextPrefs.navHidden ?? []);
    if (!spaceEnabled(space())) space.set(firstVisibleSpace());
  });
});

/** Reveals Authoring when switching to a workspace with problems or contests, unless `.xcpc/profile.toml` explicitly hides it. */
export function maybeAutoRevealAuthoring(
  next: Pick<WorkspaceInfo, "problems" | "contests">,
  profileNavHidden?: readonly string[] | null,
): boolean {
  if (next.problems.length === 0 && next.contests.length === 0) return false;
  if (!spaceHidden("authoring")) return false;
  if (profileNavHidden?.includes("authoring")) return false;
  setSpaceHidden("authoring", false);
  return true;
}

onWorkspaceSwitched((next) => {
  maybeAutoRevealAuthoring(next, workspaceProfileStatus().profileNavHidden);
});

setQuickStartNavigator((next) => {
  let hidAuthoring = false;
  if (next.problems.length === 0 && next.contests.length === 0 && !spaceHidden("authoring") && canHideSpace("authoring")) {
    setSpaceHidden("authoring", true);
    hidAuthoring = true;
  }
  if (!spaceHidden("training")) {
    goSpace("training");
  }
  return hidAuthoring;
});

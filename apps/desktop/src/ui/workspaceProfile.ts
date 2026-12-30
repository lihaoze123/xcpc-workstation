// Workspace portable profile state (`.xcpc/profile.toml`, `.xcpc/info.toml`, `.xcpc/theme.toml`)
// and missing-extension detection helpers (Phase 13 Batch 2, spec §2.4).

import { signal } from "nsh";
import type {
  RepoPluginEntryJs,
  WorkspaceExtensionPluginJs,
  WorkspaceExtensionRepoJs,
  WorkspaceMissingExtensionsJs,
  WorkspaceMissingExtensionsResultJs,
  WorkspaceProfileResultJs,
  WorkspaceProfileStatusJs,
} from "xcpc-workstation/native";
import { t } from "./i18n";
import { showToast } from "./Toast";

export type WorkspaceProfileStatus = WorkspaceProfileStatusJs;
export type MissingExtensionRepo = WorkspaceExtensionRepoJs;
export type MissingExtensionPlugin = WorkspaceExtensionPluginJs;
export type WorkspaceMissingExtensions = WorkspaceMissingExtensionsJs;

export interface MergedPermissionsPreview {
  domains: string[];
  workspaceRead: boolean;
  workspaceWrite: boolean;
}

export interface WorkspaceProfileBridge {
  workspaceProfileStatus?: () => WorkspaceProfileResultJs;
  setWorkspaceProfileEnabled?: (enabled: boolean) => WorkspaceProfileResultJs;
  workspaceMissingExtensions?: () => WorkspaceMissingExtensionsResultJs;
}

export const DEFAULT_WORKSPACE_PROFILE_STATUS: WorkspaceProfileStatusJs = {
  active: false,
  hasProfileFile: false,
  hasInfoFile: false,
  hasThemeFile: false,
  gitignoreIgnoresXcpc: false,
  readOnly: false,
};

export const DEFAULT_WORKSPACE_MISSING_EXTENSIONS: WorkspaceMissingExtensionsJs = {
  active: false,
  missingRepos: [],
  missingPlugins: [],
};

export const workspaceProfileStatus = signal<WorkspaceProfileStatusJs>(DEFAULT_WORKSPACE_PROFILE_STATUS);
export const workspaceMissingExtensions = signal<WorkspaceMissingExtensionsJs>(DEFAULT_WORKSPACE_MISSING_EXTENSIONS);
export const missingExtensionsModalOpen = signal<boolean>(false);

let lastNotifiedWorkspaceKey = "";

export function hasMissingExtensions(diff: WorkspaceMissingExtensionsJs): boolean {
  return diff.active && (diff.missingPlugins.length > 0 || diff.missingRepos.length > 0);
}

export function formatMissingExtensionsSummary(diff: WorkspaceMissingExtensionsJs): string {
  if (diff.missingPlugins.length > 0) {
    return t("ext.missing.summaryPlugins", { count: diff.missingPlugins.length });
  }
  return t("ext.missing.summaryReposOnly", { count: diff.missingRepos.length });
}

export function mergeCatalogPermissions(entries: readonly RepoPluginEntryJs[]): MergedPermissionsPreview {
  const domainSet = new Set<string>();
  const domains: string[] = [];
  let workspaceRead = false;
  let workspaceWrite = false;
  for (const entry of entries) {
    const perms = entry.permissions;
    if (!perms) continue;
    for (const d of perms.domains ?? []) {
      const trimmed = d.trim();
      if (trimmed && !domainSet.has(trimmed)) {
        domainSet.add(trimmed);
        domains.push(trimmed);
      }
    }
    if (perms.workspaceRead) workspaceRead = true;
    if (perms.workspaceWrite) workspaceWrite = true;
  }
  return { domains, workspaceRead, workspaceWrite };
}

export function isWorkspaceProfileWatchPath(path: string): boolean {
  const norm = path.replace(/\\/g, "/").replace(/^\.\//, "");
  return (
    norm === ".xcpc/profile.toml" ||
    norm === ".xcpc/info.toml" ||
    norm === ".xcpc/theme.toml" ||
    norm === ".gitignore" ||
    norm === "practice/template.cpp"
  );
}

export function openMissingExtensionsModal(): void {
  missingExtensionsModalOpen.set(true);
}

export function closeMissingExtensionsModal(): void {
  missingExtensionsModalOpen.set(false);
}

export function resetMissingExtensionsNoticeKey(): void {
  lastNotifiedWorkspaceKey = "";
}

export function refreshWorkspaceProfileStatus(bridge: WorkspaceProfileBridge): WorkspaceProfileStatusJs {
  if (typeof bridge.workspaceProfileStatus !== "function") {
    const fallback = { ...DEFAULT_WORKSPACE_PROFILE_STATUS };
    workspaceProfileStatus.set(fallback);
    return fallback;
  }
  const res = bridge.workspaceProfileStatus();
  const next = res.ok && res.status ? res.status : { ...DEFAULT_WORKSPACE_PROFILE_STATUS };
  workspaceProfileStatus.set(next);
  return next;
}

export function setWorkspaceProfileEnabledWithBridge(
  bridge: WorkspaceProfileBridge,
  enabled: boolean,
): { ok: boolean; status: WorkspaceProfileStatusJs; error?: string } {
  if (typeof bridge.setWorkspaceProfileEnabled !== "function") {
    return { ok: false, status: workspaceProfileStatus(), error: "not_supported" };
  }
  const res = bridge.setWorkspaceProfileEnabled(enabled);
  if (!res.ok) {
    return { ok: false, status: workspaceProfileStatus(), error: res.error || res.code || undefined };
  }
  const next = res.status ?? { ...DEFAULT_WORKSPACE_PROFILE_STATUS };
  workspaceProfileStatus.set(next);
  return { ok: true, status: next };
}

export function refreshWorkspaceMissingExtensions(
  bridge: WorkspaceProfileBridge,
  opts?: { notify?: boolean; workspaceRoot?: string },
): WorkspaceMissingExtensionsJs {
  if (typeof bridge.workspaceMissingExtensions !== "function") {
    const fallback = { ...DEFAULT_WORKSPACE_MISSING_EXTENSIONS };
    workspaceMissingExtensions.set(fallback);
    return fallback;
  }
  const res = bridge.workspaceMissingExtensions();
  const diff = res.ok && res.data ? res.data : { ...DEFAULT_WORKSPACE_MISSING_EXTENSIONS };
  workspaceMissingExtensions.set(diff);
  if (opts?.notify && hasMissingExtensions(diff)) {
    const key = `${opts.workspaceRoot ?? ""}|${diff.missingRepos.map((r) => r.url).join(",")}|${diff.missingPlugins.map((p) => p.id).join(",")}`;
    if (key !== lastNotifiedWorkspaceKey) {
      lastNotifiedWorkspaceKey = key;
      showToast({
        tone: "info",
        text: formatMissingExtensionsSummary(diff),
        action: {
          label: t("ext.missing.installAction"),
          run: () => openMissingExtensionsModal(),
        },
        durationMs: 6000,
      });
    }
  }
  return diff;
}

// Workspace portable profile state (`.xcpc/profile.toml`, `.xcpc/info.toml`, `.xcpc/theme.toml`)
// and missing-extension detection helpers (Phase 13 Batch 2, spec §2.4).

import { signal } from "nsh";
import type { JsonReportResultJs, RepoPluginEntryJs } from "xcpc-workstation/native";
import { t } from "./i18n";
import { showToast } from "./Toast";

export interface WorkspaceProfileStatus {
  active: boolean;
  has_profile_file: boolean;
  has_info_file: boolean;
  has_theme_file: boolean;
  gitignore_ignores_xcpc: boolean;
  read_only: boolean;
}

export interface MissingExtensionRepo {
  name: string;
  url: string;
}

export interface MissingExtensionPlugin {
  id: string;
  enabled: boolean;
}

export interface WorkspaceMissingExtensions {
  active: boolean;
  missing_repos: MissingExtensionRepo[];
  missing_plugins: MissingExtensionPlugin[];
}

export interface MergedPermissionsPreview {
  domains: string[];
  workspaceRead: boolean;
  workspaceWrite: boolean;
}

export interface PracticeSourcePreview {
  exists: boolean;
  file_name: string;
  code: string;
  total_lines: number;
  truncated: boolean;
}

export interface WorkspaceProfileBridge {
  workspaceProfileStatus?: () => JsonReportResultJs;
  setWorkspaceProfileEnabled?: (enabled: boolean) => JsonReportResultJs;
  workspaceMissingExtensions?: () => JsonReportResultJs;
}

export const DEFAULT_WORKSPACE_PROFILE_STATUS: WorkspaceProfileStatus = {
  active: false,
  has_profile_file: false,
  has_info_file: false,
  has_theme_file: false,
  gitignore_ignores_xcpc: false,
  read_only: false,
};

export const DEFAULT_WORKSPACE_MISSING_EXTENSIONS: WorkspaceMissingExtensions = {
  active: false,
  missing_repos: [],
  missing_plugins: [],
};

export const workspaceProfileStatus = signal<WorkspaceProfileStatus>(DEFAULT_WORKSPACE_PROFILE_STATUS);
export const workspaceMissingExtensions = signal<WorkspaceMissingExtensions>(DEFAULT_WORKSPACE_MISSING_EXTENSIONS);
export const missingExtensionsModalOpen = signal<boolean>(false);

let lastNotifiedWorkspaceKey = "";

export function parseWorkspaceProfileStatus(res?: JsonReportResultJs | null): WorkspaceProfileStatus {
  if (!res?.ok || !res.reportJson) return { ...DEFAULT_WORKSPACE_PROFILE_STATUS };
  try {
    const raw = JSON.parse(res.reportJson) as Partial<WorkspaceProfileStatus>;
    return {
      active: Boolean(raw.active),
      has_profile_file: Boolean(raw.has_profile_file),
      has_info_file: Boolean(raw.has_info_file),
      has_theme_file: Boolean(raw.has_theme_file),
      gitignore_ignores_xcpc: Boolean(raw.gitignore_ignores_xcpc),
      read_only: Boolean(raw.read_only),
    };
  } catch {
    return { ...DEFAULT_WORKSPACE_PROFILE_STATUS };
  }
}

export function parseWorkspaceMissingExtensions(res?: JsonReportResultJs | null): WorkspaceMissingExtensions {
  if (!res?.ok || !res.reportJson) return { ...DEFAULT_WORKSPACE_MISSING_EXTENSIONS };
  try {
    const raw = JSON.parse(res.reportJson) as Partial<WorkspaceMissingExtensions>;
    const missing_repos = Array.isArray(raw.missing_repos)
      ? raw.missing_repos
          .filter((r): r is MissingExtensionRepo => Boolean(r && typeof r.url === "string" && r.url.trim()))
          .map((r) => ({ name: typeof r.name === "string" ? r.name : "", url: r.url.trim() }))
      : [];
    const missing_plugins = Array.isArray(raw.missing_plugins)
      ? raw.missing_plugins
          .filter((p): p is MissingExtensionPlugin => Boolean(p && typeof p.id === "string" && p.id.trim()))
          .map((p) => ({ id: p.id.trim(), enabled: p.enabled !== false }))
      : [];
    return {
      active: Boolean(raw.active),
      missing_repos,
      missing_plugins,
    };
  } catch {
    return { ...DEFAULT_WORKSPACE_MISSING_EXTENSIONS };
  }
}

export function hasMissingExtensions(diff: WorkspaceMissingExtensions): boolean {
  return diff.active && (diff.missing_plugins.length > 0 || diff.missing_repos.length > 0);
}

export function formatMissingExtensionsSummary(diff: WorkspaceMissingExtensions): string {
  if (diff.missing_plugins.length > 0) {
    return t("ext.missing.summaryPlugins", { count: diff.missing_plugins.length });
  }
  return t("ext.missing.summaryReposOnly", { count: diff.missing_repos.length });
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

export function refreshWorkspaceProfileStatus(bridge: WorkspaceProfileBridge): WorkspaceProfileStatus {
  if (typeof bridge.workspaceProfileStatus !== "function") {
    const fallback = { ...DEFAULT_WORKSPACE_PROFILE_STATUS };
    workspaceProfileStatus.set(fallback);
    return fallback;
  }
  const next = parseWorkspaceProfileStatus(bridge.workspaceProfileStatus());
  workspaceProfileStatus.set(next);
  return next;
}

export function setWorkspaceProfileEnabledWithBridge(
  bridge: WorkspaceProfileBridge,
  enabled: boolean,
): { ok: boolean; status: WorkspaceProfileStatus; error?: string } {
  if (typeof bridge.setWorkspaceProfileEnabled !== "function") {
    return { ok: false, status: workspaceProfileStatus(), error: "not_supported" };
  }
  const res = bridge.setWorkspaceProfileEnabled(enabled);
  if (!res.ok) {
    return { ok: false, status: workspaceProfileStatus(), error: res.error || res.code || undefined };
  }
  const next = parseWorkspaceProfileStatus(res);
  workspaceProfileStatus.set(next);
  return { ok: true, status: next };
}

export function refreshWorkspaceMissingExtensions(
  bridge: WorkspaceProfileBridge,
  opts?: { notify?: boolean; workspaceRoot?: string },
): WorkspaceMissingExtensions {
  if (typeof bridge.workspaceMissingExtensions !== "function") {
    const fallback = { ...DEFAULT_WORKSPACE_MISSING_EXTENSIONS };
    workspaceMissingExtensions.set(fallback);
    return fallback;
  }
  const diff = parseWorkspaceMissingExtensions(bridge.workspaceMissingExtensions());
  workspaceMissingExtensions.set(diff);
  if (opts?.notify && hasMissingExtensions(diff)) {
    const key = `${opts.workspaceRoot ?? ""}|${diff.missing_repos.map((r) => r.url).join(",")}|${diff.missing_plugins.map((p) => p.id).join(",")}`;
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

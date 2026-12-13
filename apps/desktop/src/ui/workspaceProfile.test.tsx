import { describe, expect, test } from "nsh/test";
import type { RepoPluginEntryJs } from "xcpc-workstation/native";
import { languagePref, systemLocale } from "./i18n";
import { formatPracticeTemplateSubtitle } from "./practice/PracticeSettings";
import { currentToast, dismissToast } from "./Toast";
import {
  applyDesiredEnabledStates,
  resolveMissingPluginPlans,
} from "./WorkspaceMissingExtensionsModal";
import {
  closeMissingExtensionsModal,
  formatMissingExtensionsSummary,
  hasMissingExtensions,
  isWorkspaceProfileWatchPath,
  mergeCatalogPermissions,
  missingExtensionsModalOpen,
  parseWorkspaceMissingExtensions,
  parseWorkspaceProfileStatus,
  refreshWorkspaceMissingExtensions,
  refreshWorkspaceProfileStatus,
  resetMissingExtensionsNoticeKey,
  setWorkspaceProfileEnabledWithBridge,
  workspaceMissingExtensions,
  workspaceProfileStatus,
  type WorkspaceProfileBridge,
} from "./workspaceProfile";

function resetLocale() {
  systemLocale.set("zh-CN");
  languagePref.set("system");
}

function fakeEntry(id: string, overrides?: Partial<RepoPluginEntryJs>): RepoPluginEntryJs {
  return {
    id,
    name: overrides?.name ?? id,
    version: overrides?.version ?? "1.0.0",
    description: overrides?.description ?? "",
    downloadUrl: overrides?.downloadUrl ?? `https://example.com/${id}.zip`,
    sha256: overrides?.sha256 ?? "abc",
    permissions: overrides?.permissions ?? null,
    ...overrides,
  };
}

describe("workspaceProfile status & toggle logic (Phase 13 Batch 2)", () => {
  test("parses workspace profile status payload and handles toggle success/failure", () => {
    const parsed = parseWorkspaceProfileStatus({
      ok: true,
      reportJson: JSON.stringify({
        active: true,
        has_profile_file: true,
        has_info_file: false,
        has_theme_file: true,
        gitignore_ignores_xcpc: true,
        read_only: false,
      }),
    });
    expect(parsed).toEqual({
      active: true,
      has_profile_file: true,
      has_info_file: false,
      has_theme_file: true,
      gitignore_ignores_xcpc: true,
      read_only: false,
    });

    let activeState = false;
    const bridge: WorkspaceProfileBridge = {
      workspaceProfileStatus: () => ({
        ok: true,
        reportJson: JSON.stringify({
          active: activeState,
          has_profile_file: activeState,
          has_info_file: false,
          has_theme_file: false,
          gitignore_ignores_xcpc: activeState,
          read_only: false,
        }),
      }),
      setWorkspaceProfileEnabled: (enabled) => {
        activeState = enabled;
        return {
          ok: true,
          reportJson: JSON.stringify({
            active: enabled,
            has_profile_file: true,
            has_info_file: false,
            has_theme_file: false,
            gitignore_ignores_xcpc: true,
            read_only: false,
          }),
        };
      },
    };

    const s0 = refreshWorkspaceProfileStatus(bridge);
    expect(s0.active).toBe(false);
    expect(workspaceProfileStatus().active).toBe(false);

    const enabledRes = setWorkspaceProfileEnabledWithBridge(bridge, true);
    expect(enabledRes.ok).toBe(true);
    expect(enabledRes.status.active).toBe(true);
    expect(enabledRes.status.gitignore_ignores_xcpc).toBe(true);
    expect(workspaceProfileStatus().active).toBe(true);

    // Disabling keeps existing `.xcpc/profile.toml` (`has_profile_file: true`) while turning active off.
    const disabledRes = setWorkspaceProfileEnabledWithBridge(bridge, false);
    expect(disabledRes.ok).toBe(true);
    expect(disabledRes.status.active).toBe(false);
    expect(disabledRes.status.has_profile_file).toBe(true);

    const errBridge: WorkspaceProfileBridge = {
      setWorkspaceProfileEnabled: () => ({ ok: false, code: "read_only", error: "只读工作区" }),
    };
    const failedRes = setWorkspaceProfileEnabledWithBridge(errBridge, true);
    expect(failedRes.ok).toBe(false);
    expect(failedRes.error).toBe("只读工作区");
  });

  test("identifies workspace profile watch paths while ignoring cache files", () => {
    expect(isWorkspaceProfileWatchPath(".xcpc/profile.toml")).toBe(true);
    expect(isWorkspaceProfileWatchPath(".xcpc/info.toml")).toBe(true);
    expect(isWorkspaceProfileWatchPath(".xcpc/theme.toml")).toBe(true);
    expect(isWorkspaceProfileWatchPath(".gitignore")).toBe(true);
    expect(isWorkspaceProfileWatchPath("practice/template.cpp")).toBe(true);
    expect(isWorkspaceProfileWatchPath(".xcpc/cache/thumbs/abc.png")).toBe(false);
    expect(isWorkspaceProfileWatchPath("training/logs.jsonl")).toBe(false);
  });
});

describe("missing extensions detection, Toast, and batch install helpers", () => {
  test("parses missing extensions, formats zh-CN/en summary, and shows deduplicated Toast with action", () => {
    try {
      resetLocale();
      resetMissingExtensionsNoticeKey();
      closeMissingExtensionsModal();
      dismissToast();

      const payload = {
        active: true,
        missing_repos: [{ name: "Custom Repo", url: "https://example.com/index.json" }],
        missing_plugins: [
          { id: "luogu", enabled: true },
          { id: "qoj", enabled: false },
        ],
      };

      const diff = parseWorkspaceMissingExtensions({
        ok: true,
        reportJson: JSON.stringify(payload),
      });
      expect(hasMissingExtensions(diff)).toBe(true);
      expect(formatMissingExtensionsSummary(diff)).toBe("当前工作区配置了 2 个本机尚未安装的扩展");

      languagePref.set("en");
      expect(formatMissingExtensionsSummary(diff)).toBe(
        "This workspace configures 2 extension(s) not installed on this machine",
      );
      resetLocale();

      const bridge: WorkspaceProfileBridge = {
        workspaceMissingExtensions: () => ({
          ok: true,
          reportJson: JSON.stringify(payload),
        }),
      };

      refreshWorkspaceMissingExtensions(bridge, { notify: true, workspaceRoot: "/tmp/ws-a" });
      expect(workspaceMissingExtensions().missing_plugins.length).toBe(2);
      const toast = currentToast();
      expect(toast).toBeDefined();
      expect(toast?.text).toBe("当前工作区配置了 2 个本机尚未安装的扩展");
      expect(toast?.action?.label).toBe("补装扩展");

      // Clicking the Toast action opens the confirmation modal (never silent install).
      expect(missingExtensionsModalOpen()).toBe(false);
      toast?.action?.run();
      expect(missingExtensionsModalOpen()).toBe(true);
      closeMissingExtensionsModal();

      // Re-checking the same workspace with the same diff does not re-fire the Toast.
      dismissToast();
      refreshWorkspaceMissingExtensions(bridge, { notify: true, workspaceRoot: "/tmp/ws-a" });
      expect(currentToast()).toBeUndefined();

      // Switching to another workspace notifies again.
      refreshWorkspaceMissingExtensions(bridge, { notify: true, workspaceRoot: "/tmp/ws-b" });
      expect(currentToast()?.action?.label).toBe("补装扩展");
    } finally {
      resetLocale();
      dismissToast();
      closeMissingExtensionsModal();
      resetMissingExtensionsNoticeKey();
    }
  });

  test("merges catalog permissions, resolves plugin plans, and applies disabled states", () => {
    const e1 = fakeEntry("luogu", {
      name: "洛谷",
      permissions: { domains: ["www.luogu.com.cn", "api.luogu.com.cn"], workspaceRead: true, workspaceWrite: false },
    });
    const e2 = fakeEntry("qoj", {
      name: "QOJ",
      permissions: { domains: ["qoj.ac", "www.luogu.com.cn"], workspaceRead: false, workspaceWrite: true },
    });

    const perms = mergeCatalogPermissions([e1, e2]);
    expect(perms.domains).toEqual(["www.luogu.com.cn", "api.luogu.com.cn", "qoj.ac"]);
    expect(perms.workspaceRead).toBe(true);
    expect(perms.workspaceWrite).toBe(true);

    const plans = resolveMissingPluginPlans(
      [
        { id: "luogu", enabled: true },
        { id: "qoj", enabled: false },
        { id: "unknown-ext", enabled: true },
      ],
      [
        { repoUrl: "https://official.example/index.json", repoName: "Official", entry: e1 },
        { repoUrl: "https://official.example/index.json", repoName: "Official", entry: e2 },
      ],
    );
    expect(plans.length).toBe(3);
    expect(plans[0]?.catalog?.entry.name).toBe("洛谷");
    expect(plans[1]?.enabled).toBe(false);
    expect(plans[2]?.catalog).toBeUndefined();

    const calls: Array<{ id: string; enabled: boolean }> = [];
    const desired = new Map<string, boolean>([
      ["luogu", true],
      ["qoj", false],
    ]);
    const updated = applyDesiredEnabledStates(desired, (id, enabled) => {
      calls.push({ id, enabled });
      return { ok: true };
    });
    expect(updated).toEqual(["qoj"]);
    expect(calls).toEqual([{ id: "qoj", enabled: false }]);
  });
});

describe("Settings → Practice code template subtitle", () => {
  test("formats workspace-relative, global, and builtin template scopes in zh-CN and en", () => {
    try {
      resetLocale();
      const baseConfig = {
        path_template_contest: "{platform}/{contest}/{index}",
        path_template_single: "{platform}/{id}",
        path_template_vp: "vp/{contest}/{index}",
        source_file_template: "main.cpp",
        platform_aliases: {},
        skeleton_default: "",
        skeleton_by_platform: {},
        companion_enabled: false,
        companion_ports: [10043],
        companion_action: "notify",
        editor_preset: "vscode",
        editor_command: "",
      };

      expect(
        formatPracticeTemplateSubtitle(
          {
            config: baseConfig,
            root: "/home/user/XCPC/practice",
            custom_template: true,
            template_path: "/home/user/XCPC/practice/template.cpp",
            template_scope: "workspace",
          },
          "/home/user/XCPC",
        ),
      ).toBe("工作区模板（practice/template.cpp）");

      expect(
        formatPracticeTemplateSubtitle(
          {
            config: baseConfig,
            root: null,
            custom_template: true,
            template_path: "/tmp/data/practice/template.cpp",
            template_scope: "global",
          },
          "/home/user/XCPC",
        ),
      ).toBe("全局模板（/tmp/data/practice/template.cpp）");

      expect(
        formatPracticeTemplateSubtitle(
          {
            config: baseConfig,
            root: null,
            custom_template: false,
            template_path: null,
            template_scope: "builtin",
          },
          "/home/user/XCPC",
        ),
      ).toBe("内置默认模板");

      languagePref.set("en");
      expect(
        formatPracticeTemplateSubtitle(
          {
            config: baseConfig,
            root: "/home/user/XCPC/practice",
            custom_template: true,
            template_path: "/home/user/XCPC/practice/template.cpp",
            template_scope: "workspace",
          },
          "/home/user/XCPC",
        ),
      ).toBe("Workspace template (practice/template.cpp)");
    } finally {
      resetLocale();
    }
  });
});

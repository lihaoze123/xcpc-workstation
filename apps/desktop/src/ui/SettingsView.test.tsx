import { describe, expect, open, test } from "nsh/test";
import { en, zhCN } from "./i18n";
import { groupedSettingsNavItems, orderedSettingsNavItems, searchSettingsEntries } from "./SettingsView";
import { goSettings, navHidden, resolveSettingsSection, setSpaceHidden, settingsSection } from "./store/navigation";
import { THEME_PRESETS } from "./theme";

describe("SettingsView AppearancePane theme presets (Phase 8G-3)", () => {
  test("renders all 9 preset capsule buttons and highlights the active preset", async () => {
    const app = await open("./settingsTestHarness.tsx", {
      width: 760,
      height: 640,
      platform: "linux",
    });

    await app.waitFor("id:theme-preset-grid");

    expect(THEME_PRESETS.length).toBe(9);
    for (const preset of THEME_PRESETS) {
      const node = app.accessibility(`id:theme-preset-${preset.id}`);
      expect(node).not.toBeNull();
      expect(node?.role).toBe("radio");
      if (preset.id === "default") {
        expect(node?.checked).toBe("true");
        expect(node?.pressed).toBe("true");
      } else {
        expect(node?.checked).toBe("false");
        expect(node?.pressed).toBe("false");
      }
    }

    const texts = app.texts();
    expect(texts).toContain("主题配色");
    expect(texts).toContain("默认");
    expect(texts).toContain("鼠尾草绿");
    expect(texts).toContain("琥珀暖光");
  });

  test("clicking a preset button triggers selection and updates active state immediately", async () => {
    const app = await open("./settingsTestHarness.tsx", {
      width: 760,
      height: 640,
      platform: "linux",
    });

    await app.waitFor("id:theme-preset-sage-green");
    await app.press("id:theme-preset-sage-green");

    await app.waitUntil(() => app.accessibility("id:theme-preset-sage-green")?.checked === "true");
    expect(app.accessibility("id:theme-preset-sage-green")?.pressed).toBe("true");
    expect(app.accessibility("id:theme-preset-default")?.checked).toBe("false");
    expect(app.accessibility("id:theme-preset-default")?.pressed).toBe("false");
    expect(app.texts()).toContain("sage-green");

    await app.press("id:theme-preset-amber-glow");
    await app.waitUntil(() => app.accessibility("id:theme-preset-amber-glow")?.checked === "true");
    expect(app.accessibility("id:theme-preset-sage-green")?.checked).toBe("false");
    expect(app.texts()).toContain("amber-glow");
  });

  test("shows custom color overrides notice when hasCustomColorOverrides() is true", async () => {
    const app = await open("./settingsTestHarness.tsx", {
      width: 760,
      height: 640,
      platform: "linux",
    });

    await app.waitFor("id:theme-preset-grid");
    expect(app.texts()).not.toContain("已叠加自定义颜色覆盖");

    await app.press("id:harness-toggle-custom-overrides");
    await app.waitFor("id:theme-custom-overrides-active");
    expect(app.texts()).toContain("已叠加自定义颜色覆盖");

    // Switching locale updates preset labels and notice reactively.
    await app.press("id:harness-toggle-locale");
    await app.waitUntil(() => app.texts().includes("Custom color overrides active"));
    expect(app.texts()).toContain("Color Theme");
    expect(app.texts()).toContain("Sage Green");
    expect(app.texts()).toContain("Amber Glow");
  });

  test("displays error banner when preset persistence fails", async () => {
    const app = await open("./settingsTestHarness.tsx", {
      width: 760,
      height: 640,
      platform: "linux",
    });

    await app.waitFor("id:theme-preset-rose-blush");
    await app.press("id:harness-toggle-fail");
    await app.press("id:theme-preset-rose-blush");

    await app.waitUntil(() => app.texts().some((line) => line.includes("读写文件失败")));
    expect(app.accessibility("id:theme-preset-default")?.checked).toBe("true");
    expect(app.accessibility("id:theme-preset-rose-blush")?.checked).toBe("false");
  });

  test("keeps AppearancePane focused on theme, language, presets, and editor typography without NavLayoutPane", async () => {
    const app = await open("./settingsTestHarness.tsx", {
      width: 760,
      height: 1200,
      platform: "linux",
    });

    await app.waitFor("id:settings-appearance-theme");
    expect(app.shows("id:settings-nav-layout")).toBe(false);
    expect(app.shows("id:settings-editor-typography")).toBe(true);

    const texts = app.texts();
    const themeIdx = texts.indexOf("主题模式");
    const editorIdx = texts.indexOf("编辑器");
    expect(themeIdx).toBeGreaterThanOrEqual(0);
    expect(editorIdx).toBeGreaterThan(themeIdx);

    // Editor typography stepper works inline and shows reset button when modified.
    expect(app.shows("id:editor-reset-typography")).toBe(false);
    await app.press("id:editor-font-size-inc");
    await app.waitFor("id:editor-reset-typography");
    await app.press("id:editor-reset-typography");
    await app.waitUntil(() => !app.shows("id:editor-reset-typography"));
  });
});

describe("SettingsView workflow grouping & quick search", () => {
  test("groups 11 items under 4 workflow domain headers when authoring is visible", () => {
    const groups = groupedSettingsNavItems(false);
    expect(groups.map((g) => g.id)).toEqual([
      "workspace",
      "practiceCode",
      "accountsTools",
      "preferences",
    ]);
    const ids = orderedSettingsNavItems(false).map((it) => it.id);
    expect(ids).toEqual([
      "workspace",
      "navigation",
      "layout",
      "practice",
      "toolchain",
      "accounts",
      "extensions",
      "ai",
      "appearance",
      "shortcuts",
      "about",
    ]);
  });

  test("hides layout completely (10 items) when authoring space is hidden", () => {
    const ids = orderedSettingsNavItems(true).map((it) => it.id);
    expect(ids).toEqual([
      "workspace",
      "navigation",
      "practice",
      "toolchain",
      "accounts",
      "extensions",
      "ai",
      "appearance",
      "shortcuts",
      "about",
    ]);
    expect(ids).not.toContain("layout");
  });

  test("maps legacy sidebar -> navigation, editor -> appearance, and falls back from layout when authoring is hidden", () => {
    expect(resolveSettingsSection("sidebar", false)).toBe("navigation");
    expect(resolveSettingsSection("editor", false)).toBe("appearance");
    expect(resolveSettingsSection("layout", false)).toBe("layout");
    expect(resolveSettingsSection("layout", true)).toBe("workspace");

    const prevHidden = navHidden();
    const prevSection = settingsSection();
    try {
      navHidden.set([]);
      goSettings("editor");
      expect(settingsSection()).toBe("appearance");

      goSettings("sidebar");
      expect(settingsSection()).toBe("navigation");

      settingsSection.set("layout");
      setSpaceHidden("authoring", true);
      expect(settingsSection()).toBe("workspace");
    } finally {
      navHidden.set(prevHidden);
      settingsSection.set(prevSection);
    }
  });

  test("Quick Start authoringHiddenHint matches the live Navigation section name in zh-CN and en", () => {
    expect(zhCN["newWorkspace.authoringHiddenHint"]).toContain(`设置 → ${zhCN["settings.nav.navigation"]}`);
    expect(en["newWorkspace.authoringHiddenHint"]).toContain(`Settings → ${en["settings.nav.navigation"]}`);
  });

  test("searchSettingsEntries finds matching sections for English and Chinese workflow queries", () => {
    expect(searchSettingsEntries("Authoring", false).map((e) => e.section)).toContain("navigation");
    expect(searchSettingsEntries("出题", false).map((e) => e.section)).toContain("navigation");
    expect(searchSettingsEntries("VS Code", false).map((e) => e.section)).toContain("practice");
    expect(searchSettingsEntries("Library Checker", false).map((e) => e.section)).toContain("extensions");
    expect(searchSettingsEntries("MCP", false).map((e) => e.section)).toContain("toolchain");
    expect(searchSettingsEntries("Reminder", false).map((e) => e.section)).toContain("accounts");
    expect(searchSettingsEntries("赛程开赛提醒", false).map((e) => e.section)).toContain("accounts");
    expect(searchSettingsEntries("Statement Layout", true)).toEqual([]);
  });

  test("SettingsView renders grouped rail, filters via search input, and navigates to matching panes", async () => {
    const app = await open("./settingsSearchHarness.tsx", {
      width: 960,
      height: 760,
      platform: "linux",
    });

    await app.waitFor("id:settings-search-input");
    expect(app.shows("id:settings-nav-group-workspace")).toBe(true);
    expect(app.shows("id:settings-nav-group-practiceCode")).toBe(true);
    expect(app.shows("id:settings-nav-group-accountsTools")).toBe(true);
    expect(app.shows("id:settings-nav-group-preferences")).toBe(true);
    expect(app.shows("id:settings-nav-navigation")).toBe(true);

    // Search for Authoring -> navigates to Navigation pane with NavLayoutPane visible.
    await app.type("id:settings-search-input", "Authoring");
    await app.waitFor("id:settings-navigation-pane");
    expect(app.shows("id:settings-nav-layout")).toBe(true);
    expect(app.texts()).toContain("section:navigation");

    // Clear search and search for VS Code -> navigates to Practice pane with editor selector & regenerate button.
    await app.press("id:settings-search-clear");
    await app.type("id:settings-search-input", "VS Code");
    await app.waitFor("id:settings-practice-pane");
    expect(app.shows("id:settings-practice-editor")).toBe(true);
    expect(app.shows("id:env-editor-regen-btn")).toBe(true);
    expect(app.shows("id:settings-practice-template-edit")).toBe(true);
    expect(app.texts()).toContain("section:practice");

    // Search for Reminder -> navigates to Accounts pane with contest reminder selector.
    await app.press("id:settings-search-clear");
    await app.type("id:settings-search-input", "Reminder");
    await app.waitFor("id:settings-accounts-pane");
    expect(app.shows("id:settings-practice-schedule-reminder")).toBe(true);
    expect(app.texts()).toContain("section:accounts");
  });

  test("PracticePane regenerates .vscode and clangd configs into the practice root", async () => {
    const app = await open("./settingsSearchHarness.tsx", {
      width: 960,
      height: 760,
      platform: "linux",
    });

    await app.waitFor("id:harness-mode-practice");
    await app.press("id:harness-mode-practice");
    await app.waitFor("id:env-editor-regen-btn");
    await app.press("id:env-editor-regen-btn");
    await app.waitUntil(() => app.texts().includes("editor_setup:all:/tmp/my-xcpc-ws"));
    await app.waitUntil(() => app.texts().some((line) => line.includes("Editor config ready")));
  });
});

describe("SettingsView ToolchainPane environment assistant (Phase 11A, folded in 11C)", () => {
  test("doctor lists only the checks with problems; 查看全部 shows the healthy ones; refresh reruns", async () => {
    const app = await open("./toolchainTestHarness.tsx", {
      width: 820,
      height: 900,
      platform: "linux",
    });

    await app.waitFor("id:env-doctor-summary");
    const texts = app.texts();
    expect(texts).toContain("环境检查");
    expect(texts).toContain("提醒 2");
    expect(texts).toContain("缺失 1");
    expect(texts).toContain("sudo pacman -S clang");
    expect(texts).toContain("doctor:1");
    // Healthy checks are folded away; problems carry their in-place actions.
    expect(app.shows("id:env-doctor-item-companion_port")).toBe(false);
    expect(app.shows("id:env-pch-build-btn")).toBe(true);
    expect(app.shows("id:env-editor-open-practice-btn")).toBe(true);
    // The separate PCH and editor sections are gone.
    expect(app.shows("id:env-pch-section")).toBe(false);
    expect(app.shows("id:env-editor-section")).toBe(false);

    await app.press("id:env-doctor-show-all");
    await app.waitFor("id:env-doctor-item-companion_port");

    await app.press("id:toolchain-redetect-btn");
    await app.waitUntil(() => app.texts().includes("doctor:2"));
  });

  test("PCH builds from its doctor row, then offers rebuild and clean there", async () => {
    const app = await open("./toolchainTestHarness.tsx", {
      width: 820,
      height: 1400,
      platform: "linux",
    });

    await app.waitFor("id:env-pch-build-btn");
    await app.press("id:env-pch-build-btn");
    await app.waitUntil(() => app.texts().includes("pch_build:false"));
    await app.waitUntil(() => app.texts().some((line) => line.includes("PCH 构建完成")));

    // Now healthy: visible under 查看全部 with 重建 / 清理.
    await app.press("id:env-doctor-show-all");
    await app.waitFor("id:env-pch-clean-btn");
    await app.press("id:env-pch-clean-btn");
    await app.waitUntil(() => app.texts().includes("pch_clean"));
    await app.waitUntil(() => app.texts().some((line) => line.includes("已清理 1 个 PCH 缓存")));
  });
});

describe("Authoring recovery restores Layout settings section", () => {
  test("unhiding authoring restores layout section and supports navigation settings jump", () => {
    const prevHidden = navHidden();
    const prevSection = settingsSection();
    try {
      navHidden.set(["authoring"]);
      expect(resolveSettingsSection("layout")).toBe("workspace");
      expect(
        groupedSettingsNavItems(true).some((g) => g.items.some((it) => it.id === "layout")),
      ).toBe(false);

      goSettings("navigation");
      expect(settingsSection()).toBe("navigation");

      setSpaceHidden("authoring", false);
      expect(resolveSettingsSection("layout")).toBe("layout");
      expect(
        groupedSettingsNavItems(false).some((g) => g.items.some((it) => it.id === "layout")),
      ).toBe(true);
    } finally {
      navHidden.set(prevHidden);
      settingsSection.set(prevSection);
    }
  });
});

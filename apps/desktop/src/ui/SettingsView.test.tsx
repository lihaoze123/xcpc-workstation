import { describe, expect, open, test } from "nsh/test";
import { orderedSettingsNavItems } from "./SettingsView";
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
});

describe("SettingsView navigation ordering (Phase 10.5 §4.2)", () => {
  test("places accounts, extensions, and appearance ahead of workspace, layout, and toolchain", () => {
    const ids = orderedSettingsNavItems(false).map((it) => it.id);
    expect(ids.slice(0, 3)).toEqual(["accounts", "extensions", "appearance"]);
    expect(ids.indexOf("appearance")).toBeLessThan(ids.indexOf("workspace"));
    expect(ids.indexOf("appearance")).toBeLessThan(ids.indexOf("toolchain"));
    expect(ids.indexOf("appearance")).toBeLessThan(ids.indexOf("layout"));
  });

  test("demotes and subdues layout when authoring space is hidden", () => {
    const items = orderedSettingsNavItems(true);
    const ids = items.map((it) => it.id);
    expect(ids.indexOf("layout")).toBeGreaterThan(ids.indexOf("shortcuts"));
    expect(ids.indexOf("layout")).toBeLessThan(ids.indexOf("about"));
    const layout = items.find((it) => it.id === "layout");
    expect(layout?.subdued).toBe(true);
  });
});

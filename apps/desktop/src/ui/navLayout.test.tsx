import { describe, expect, open, test } from "nsh/test";
import { spaceVisible, visibleSpaces } from "./logic";
import { navHidden, setSpaceHidden, settingsSection } from "./store/navigation";

describe("Settings → 外观 / 侧栏导航 (v0.12 §2.1)", () => {
  test("lists spaces in rail order, hides any top space including tools, and keeps the last one on", async () => {
    const app = await open("./navLayoutHarness.tsx", { width: 680, height: 480, platform: "linux" });

    for (const sp of ["training", "notes", "info", "snippets", "authoring", "tools"]) {
      expect(app.shows(`id:settings-nav-row-${sp}`)).toBe(true);
    }
    expect(app.shows("id:settings-nav-row-settings")).toBe(false);

    const before = app.texts().filter((s) => /^Ctrl\+\d$/.test(s));
    expect(before).toEqual(["Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4", "Ctrl+5", "Ctrl+6"]);
    await app.press("id:settings-nav-switch-snippets");
    // The hidden space loses its key; the rest close up.
    const after = app.texts().filter((s) => /^Ctrl\+\d$/.test(s));
    expect(after).toEqual(["Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4", "Ctrl+5"]);

    // 工具 is toggleable like any other top space (no pinned label).
    expect(app.shows("id:settings-nav-pinned-tools")).toBe(false);
    expect(app.shows("id:settings-nav-switch-tools")).toBe(true);
    await app.press("id:settings-nav-switch-tools");
    expect(app.texts().filter((s) => /^Ctrl\+\d$/.test(s))).toEqual(["Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4"]);

    // Hide everything else but one: the last visible space stays on.
    for (const sp of ["training", "notes", "info"]) await app.press(`id:settings-nav-switch-${sp}`);
    expect(app.enabled("id:settings-nav-switch-authoring")).toBe(false);
    expect(app.texts().filter((s) => /^Ctrl\+\d$/.test(s))).toEqual(["Ctrl+1"]);
  });

  test("falls back from layout settings section when hiding authoring space", () => {
    const prevHidden = navHidden();
    const prevSection = settingsSection();
    try {
      navHidden.set([]);
      settingsSection.set("layout");
      setSpaceHidden("authoring", true);
      expect(settingsSection()).toBe("workspace");
    } finally {
      navHidden.set(prevHidden);
      settingsSection.set(prevSection);
    }
  });

  test("allows read-only info browsing without an open workspace", () => {
    const opts = { hasWorkspace: false };
    expect(spaceVisible("info", opts)).toBe(true);
    expect(spaceVisible("training", opts)).toBe(false);
    expect(spaceVisible("notes", opts)).toBe(false);
    expect(visibleSpaces(opts)).toEqual(["info", "tools", "settings"]);
  });
});

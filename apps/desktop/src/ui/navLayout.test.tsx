import { describe, expect, open, test } from "nsh/test";
import { spaceVisible, visibleSpaces } from "./logic";

describe("Settings → 侧栏 (Phase 10 §1.2)", () => {
  test("lists spaces in rail order, hides one, and never lets tools or the last space be switched off", async () => {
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

    // 工具 is pinned: shows muted 「常驻」 label instead of a toggle switch (Phase 11 Q13).
    expect(app.shows("id:settings-nav-pinned-tools")).toBe(true);
    expect(app.shows("id:settings-nav-switch-tools")).toBe(false);

    // Hide everything else but one: the last hideable space stays on.
    for (const sp of ["training", "notes", "info"]) await app.press(`id:settings-nav-switch-${sp}`);
    expect(app.enabled("id:settings-nav-switch-authoring")).toBe(false);
    expect(app.texts().filter((s) => /^Ctrl\+\d$/.test(s))).toEqual(["Ctrl+1", "Ctrl+2"]);
  });

  test("allows read-only info browsing without an open workspace", () => {
    const opts = { hasWorkspace: false };
    expect(spaceVisible("info", opts)).toBe(true);
    expect(spaceVisible("training", opts)).toBe(false);
    expect(spaceVisible("notes", opts)).toBe(false);
    expect(visibleSpaces(opts)).toEqual(["info", "tools", "settings"]);
  });
});

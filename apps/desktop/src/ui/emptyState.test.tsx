import { describe, expect, open, test } from "nsh/test";
import { EMPTY_ANCHOR } from "./layout";

describe("EmptyState panel anchor (Phase 9D G-2)", () => {
  test("the icon top sits at the same panel height with or without a toolbar above", async () => {
    const app = await open("./emptyStateHarness.tsx", { width: 960, height: 600, platform: "linux" });
    await app.wait(50);
    const bare = app.layout("id:bare-icon");
    const tooled = app.layout("id:tooled-icon");
    const row = app.layout("id:row-icon");
    expect(bare).not.toBeNull();
    expect(tooled).not.toBeNull();
    expect(row).not.toBeNull();
    const target = 600 * EMPTY_ANCHOR;
    expect(Math.abs(bare!.y - target)).toBeLessThan(1.5);
    expect(Math.abs(tooled!.y - target)).toBeLessThan(1.5);
    expect(Math.abs(row!.y - target)).toBeLessThan(1.5);
  });

  test("authoring tabs keep the icon, title and split button aligned on a round trip", async () => {
    const app = await open("./authoringEmptyHarness.tsx", { width: 1200, height: 780, platform: "linux" });
    const position = (prefix: string, button: string) => {
      const y = (id: string) => {
        const bounds = app.layout("id:" + id);
        expect(bounds).not.toBeNull();
        return bounds!.y;
      };
      return [y(prefix + "-icon"), y(prefix + "-title"), y(prefix + "-new-" + button)];
    };
    await app.waitFor("id:library-empty-icon");
    const library = position("library-empty", "problem");
    expect(Math.abs(library[0] - 780 * EMPTY_ANCHOR)).toBeLessThan(1.5);
    await app.press("id:authoring-tab-contests");
    await app.waitFor("id:contests-empty-icon");
    expect(position("contests-empty", "contest")).toEqual(library);
    await app.press("id:authoring-tab-problems");
    expect(position("library-empty", "problem")).toEqual(library);
  });
});

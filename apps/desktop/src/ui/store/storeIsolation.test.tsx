import { Storage } from "nsh";
import { describe, expect, test } from "nsh/test";

describe("desktop store module isolation & bootstrap", () => {
  test("importing domain store modules triggers zero setTimeout or Storage.getItem calls until bootstrapDesktopStore()", async () => {
    const origSetTimeout = globalThis.setTimeout;
    const origGetItem = Storage.getItem;
    let timerCalls = 0;
    let storageGetCalls = 0;
    const scheduledIds: ReturnType<typeof setTimeout>[] = [];

    globalThis.setTimeout = ((...args: Parameters<typeof setTimeout>) => {
      timerCalls += 1;
      const id = origSetTimeout(...args);
      scheduledIds.push(id);
      return id;
    }) as typeof setTimeout;

    Storage.getItem = ((key: string) => {
      storageGetCalls += 1;
      return origGetItem.call(Storage, key);
    }) as typeof Storage.getItem;

    try {
      await import("../errors");
      await import("./bridge");
      await import("./prefs");
      await import("./workspace");
      await import("./navigation");
      await import("./studio");
      await import("./plugins");
      await import("../ai/aiStore");
      await import("../info/infoStore");
      await import("../snippets/snippetsStore");
      await import("../training/trainingRouteStore");
      await import("../notes/notesStore");

      expect(timerCalls).toBe(0);
      expect(storageGetCalls).toBe(0);

      const { bootstrapDesktopStore } = await import("./bootstrap");
      bootstrapDesktopStore();

      expect(timerCalls).toBeGreaterThanOrEqual(2);
      expect(storageGetCalls).toBeGreaterThanOrEqual(1);
    } finally {
      for (const id of scheduledIds) clearTimeout(id);
      globalThis.setTimeout = origSetTimeout;
      Storage.getItem = origGetItem;
    }
  });

  test("adoptNewWorkspace clears cross-domain transient state through the shared workspace reset path", async () => {
    const { adoptNewWorkspace, info } = await import("./workspace");
    const { paletteOpen } = await import("./navigation");
    const { archivedExpanded, dialog, importWarnings, selectedContest, selectedProblem, studio, unfreezeFor } =
      await import("./studio");
    const { activeSnippetStudio, activeTrdStudio, selectedSnippetSlug, selectedTrdId } =
      await import("../snippets/snippetsStore");

    const prevInfo = info();
    try {
      studio.set({ target: "problem", id: "p-1" });
      activeSnippetStudio.set("seg-tree");
      activeTrdStudio.set("trd-1");
      selectedProblem.set("p-1");
      selectedContest.set("c-1");
      selectedSnippetSlug.set("seg-tree");
      selectedTrdId.set("trd-1");
      archivedExpanded.set(true);
      unfreezeFor.set("c-1");
      dialog.set({ kind: "newGroup" });
      paletteOpen.set(true);
      importWarnings.set({ title: "demo", warnings: [] });

      const nextRoot = prevInfo.root === "/tmp/store-reset-a" ? "/tmp/store-reset-b" : "/tmp/store-reset-a";
      const ok = adoptNewWorkspace({
        ...prevInfo,
        root: nextRoot,
        error: undefined,
      });

      expect(ok).toBe(true);
      expect(studio()).toBeUndefined();
      expect(activeSnippetStudio()).toBeUndefined();
      expect(activeTrdStudio()).toBeUndefined();
      expect(selectedProblem()).toBeUndefined();
      expect(selectedContest()).toBeUndefined();
      expect(selectedSnippetSlug()).toBeUndefined();
      expect(selectedTrdId()).toBeUndefined();
      expect(archivedExpanded()).toBe(false);
      expect(unfreezeFor()).toBeUndefined();
      expect(dialog()).toBeUndefined();
      expect(paletteOpen()).toBe(false);
      expect(importWarnings()).toBeUndefined();
    } finally {
      info.set(prevInfo);
    }
  });
});

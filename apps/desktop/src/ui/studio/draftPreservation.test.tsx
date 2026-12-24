// Regression tests for draft preservation across InlineFileEditor and StudioView EditorSlot.

import { describe, expect, open, test } from "nsh/test";
import type { WorkspaceFile } from "xcpc-workstation/native";
import {
  enterEditorSlot,
  hasDirtyEditorSlot,
  leaveEditorSlot,
  type EditorSlotState,
} from "./StudioView";

function wsFile(path: string, text: string, hash: string, readOnly = false): WorkspaceFile {
  return { path, text, hash, readOnly };
}

describe("StudioView conflict-safe EditorSlot", () => {
  test("preserves dirty text and conflict across file switches without overwriting from disk", () => {
    const fileA = wsFile("problems/a/statement.md", "# A original", "hash-a-1");
    const fileB = wsFile("problems/b/statement.md", "# B original", "hash-b-1");

    // Open file A.
    const enterA1 = enterEditorSlot([], fileA, 8);
    expect(enterA1.dirty).toBe(false);
    expect(enterA1.conflict).toBeUndefined();
    expect(enterA1.shouldReplaceText).toBe(false);

    // User edits A, then external disk change causes save() to return false with a conflict.
    const conflictA = { text: "# A external disk", hash: "hash-a-2" };
    leaveEditorSlot(enterA1.slot, {
      text: "# A user edit",
      hash: "hash-a-1",
      dirty: true,
      conflict: conflictA,
      saved: false,
    });
    expect(enterA1.slot.dirty).toBe(true);
    expect(enterA1.slot.conflict).toEqual(conflictA);

    // Switch to file B: clean slot, no conflict.
    const enterB = enterEditorSlot(enterA1.slots, fileB, 8);
    expect(enterB.dirty).toBe(false);
    expect(enterB.conflict).toBeUndefined();
    expect(hasDirtyEditorSlot(enterB.slots)).toBe(true);

    // Leave B cleanly, then return to A (disk still has hash-a-2).
    leaveEditorSlot(enterB.slot, {
      text: "# B original",
      hash: "hash-b-1",
      dirty: false,
      conflict: undefined,
      saved: true,
    });

    const fileADisk = wsFile("problems/a/statement.md", "# A external disk", "hash-a-2");
    const returnA = enterEditorSlot(enterB.slots, fileADisk, 8);
    expect(returnA.reused).toBe(true);
    expect(returnA.dirty).toBe(true);
    expect(returnA.text).toBe("# A user edit");
    expect(returnA.conflict).toEqual({ text: "# A external disk", hash: "hash-a-2" });
    // Must NOT overwrite user edits with disk text.
    expect(returnA.shouldReplaceText).toBe(false);
    // Keeps base hash so subsequent switches/checks still know the edit's origin hash.
    expect(returnA.file.hash).toBe("hash-a-1");
  });

  test("clean slots still adopt external disk changes on return", () => {
    const fileA = wsFile("problems/a/statement.md", "# A v1", "hash-a-1");
    const enterA = enterEditorSlot([], fileA, 8);
    leaveEditorSlot(enterA.slot, {
      text: "# A v1",
      hash: "hash-a-1",
      dirty: false,
      conflict: undefined,
      saved: true,
    });

    const fileAUpdated = wsFile("problems/a/statement.md", "# A v2", "hash-a-2");
    const returnA = enterEditorSlot(enterA.slots, fileAUpdated, 8);
    expect(returnA.dirty).toBe(false);
    expect(returnA.conflict).toBeUndefined();
    expect(returnA.shouldReplaceText).toBe(true);
    expect(returnA.file.hash).toBe("hash-a-2");
  });

  test("evicts oldest clean slot before dirty slots when exceeding maxSlots", () => {
    let slots: EditorSlotState<unknown>[] = [];
    const r1 = enterEditorSlot(slots, wsFile("a.md", "a", "h1"), 2);
    slots = r1.slots;
    leaveEditorSlot(r1.slot, { text: "a edited", hash: "h1", dirty: true, conflict: undefined, saved: false });

    const r2 = enterEditorSlot(slots, wsFile("b.md", "b", "h2"), 2);
    slots = r2.slots;
    leaveEditorSlot(r2.slot, { text: "b", hash: "h2", dirty: false, conflict: undefined, saved: true });

    const r3 = enterEditorSlot(slots, wsFile("c.md", "c", "h3"), 2);
    expect(r3.slots.map((s) => s.path)).toEqual(["a.md", "c.md"]);
  });
});

describe("InlineFileEditor draft preservation", () => {
  test("flushes outgoing file on switch, preserves conflicted draft on return, and supports quit flusher + unmount cleanup", async () => {
    const app = await open("./inlineFileEditorTestHarness.tsx", { width: 1000, height: 700, platform: "linux" });
    await app.waitFor("id:inline-editor-target-path");
    expect(app.texts()).toContain("std.cpp");

    // 1. Edit std.cpp and switch to checker.cpp -> outgoing file flushes silently to disk.
    await app.type("id:inline-file-editor-input", " // edit1");
    await app.waitFor("id:inline-file-save-btn");

    await app.press("id:switch-checker");
    await app.waitUntil(() => app.texts().includes("checker.cpp"));
    expect(app.texts().some((s) => s.startsWith("disk-std:") && s.includes("// edit1"))).toBe(true);
    expect(app.texts()).toContain("saved:1");

    // 2. Switch back to std.cpp, edit it, simulate external disk change, switch away -> conflict preserved.
    await app.press("id:switch-std");
    await app.waitUntil(() => app.texts().includes("std.cpp"));
    await app.type("id:inline-file-editor-input", " // conflict-draft");
    await app.waitFor("id:inline-file-save-btn");

    await app.press("id:external-modify-std");
    await app.press("id:switch-checker");
    await app.waitUntil(() => app.texts().includes("checker.cpp"));

    // Quit flush must return false while std.cpp has an unresolved preserved conflict.
    await app.press("id:trigger-quit-flush");
    await app.waitUntil(() => app.texts().includes("quit:block"));

    // Returning to std.cpp restores the dirty draft and surfaces the conflict bar.
    await app.press("id:switch-std");
    await app.waitFor("id:inline-editor-conflict-bar");
    expect(app.texts().some((s) => !s.startsWith("disk-std:") && s.includes("// conflict-draft"))).toBe(true);
    expect(app.texts().some((s) => !s.startsWith("disk-std:") && s.includes("// external disk change"))).toBe(false);

    // Clicking overwrite save resolves the conflict and allows quitting.
    await app.press("text:覆盖保存");
    await app.waitUntil(() => !app.shows("id:inline-editor-conflict-bar"));
    await app.press("id:trigger-quit-flush");
    await app.waitUntil(() => app.texts().includes("quit:allow"));

    // 3. Edit checker.cpp and unmount -> cleanup flushes dirty edit to disk.
    await app.press("id:switch-checker");
    await app.waitUntil(() => app.texts().includes("checker.cpp"));
    await app.type("id:inline-file-editor-input", " // unmount-flush");
    await app.waitFor("id:inline-file-save-btn");

    await app.press("id:toggle-mount");
    await app.waitUntil(() => app.texts().some((s) => s.startsWith("disk-checker:") && s.includes("// unmount-flush")));
  });
});

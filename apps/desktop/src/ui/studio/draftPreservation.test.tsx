// Regression tests for draft preservation across InlineFileEditor and StudioView EditorSlot.

import { describe, expect, open, test } from "nsh/test";
import type { WorkspaceFile } from "xcpc-workstation/native";
import { en, zhCN } from "../i18n";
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

describe("Workspace transition flush guard and cache resets", () => {
  test("flushes cleanly before switch/close, aborts on conflict with feedback, and blocks NewWorkspaceModal submit", async () => {
    const app = await open("./workspaceTransitionTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.waitFor("id:active-ws");
    expect(app.texts()).toContain("ws:A");
    expect(app.texts()).toContain("toast:none");

    // 1. Clean flusher runs before openRecent(wsB) and stays silent (no toast).
    await app.press("id:btn-clean-spy");
    await app.press("id:btn-switch-b");
    await app.waitUntil(() => app.texts().includes("ws:B"));
    expect(app.texts()).toContain("order:clean-1");
    expect(app.texts()).toContain("toast:none");

    // Switch back to wsA cleanly.
    await app.press("id:btn-switch-a");
    await app.waitUntil(() => app.texts().includes("ws:A"));

    // 2. Blocking flusher aborts openRecent, closeWorkspace, and confirmInitPendingFolder,
    //    leaving active workspace untouched and showing a plain-language single-slot toast.
    await app.press("id:btn-block-on");
    await app.press("id:btn-switch-b");
    await app.waitUntil(() => app.texts().some((s) => s.startsWith("toast:issues:")));
    expect(app.texts()).toContain("ws:A");
    const toastLine = app.texts().find((s) => s.startsWith("toast:issues:")) ?? "";
    const expectedBlockedCopy = [zhCN["workspace.transitionBlocked"], en["workspace.transitionBlocked"]];
    expect(expectedBlockedCopy.some((copy) => toastLine.includes(copy))).toBe(true);
    expect(toastLine.includes("!")).toBe(false);

    await app.press("id:btn-dismiss-toast");
    await app.waitUntil(() => app.texts().includes("toast:none"));

    await app.press("id:btn-close-ws");
    await app.waitUntil(() => app.texts().some((s) => s.startsWith("toast:issues:")));
    expect(app.texts()).toContain("ws:A");

    await app.press("id:btn-dismiss-toast");
    await app.waitUntil(() => app.texts().includes("toast:none"));

    await app.press("id:btn-confirm-pending");
    await app.waitUntil(() => app.texts().some((s) => s.startsWith("toast:issues:")));
    expect(app.texts()).toContain("ws:A");

    // 3. NewWorkspaceModal submit aborts when flusher blocks, showing inline modal error without toast.
    await app.press("id:btn-dismiss-toast");
    await app.waitUntil(() => app.texts().includes("toast:none"));
    await app.press("id:btn-open-modal");
    await app.waitFor("id:new-workspace-submit");
    await app.press("id:new-workspace-submit");
    await app.waitFor("id:new-workspace-error");
    expect(app.texts()).toContain("ws:A");
    expect(app.texts()).toContain("toast:none");
    expect(app.texts().some((s) => expectedBlockedCopy.some((copy) => s.includes(copy)))).toBe(true);
    await app.press("id:new-workspace-cancel");
    await app.waitUntil(() => !app.shows("id:new-workspace-modal") && !app.shows("id:new-workspace-cancel"));

    // 4. Releasing the blocker allows closeWorkspace to succeed silently.
    await app.press("id:btn-block-off");
    await app.press("id:btn-close-ws");
    await app.waitUntil(() => app.texts().includes("ws:none"));
    expect(app.texts()).toContain("toast:none");
  });

  test("InlineFileEditor clears preservedInlineDrafts on workspaceVersion change and skips post-switch unmount write", async () => {
    const app = await open("./workspaceTransitionTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.waitFor("id:mode-inline");
    await app.press("id:mode-inline");
    await app.waitFor("id:inline-file-editor-input");

    // Create a preserved conflict draft on p1:std.cpp in Workspace A.
    await app.type("id:inline-file-editor-input", " // wsA-conflict");
    await app.waitFor("id:inline-file-save-btn");
    await app.press("id:inline-ext-std-a");
    await app.press("id:inline-checker");
    await app.waitUntil(() => app.texts().includes("preserved-std:true"));

    // Quit guard blocks while Workspace A's conflict is preserved.
    await app.press("id:btn-quit-flush");
    await app.waitUntil(() => app.texts().includes("quit:block"));

    // Swap workspaceVersion to Workspace B: preservedInlineDrafts clears and quit guard releases.
    await app.press("id:inline-swap-b");
    await app.waitUntil(() => app.texts().includes("preserved-std:false"));
    await app.press("id:btn-quit-flush");
    await app.waitUntil(() => app.texts().includes("quit:allow"));

    // Opening same-named p1:std.cpp in Workspace B loads fresh disk contents with no conflict bar.
    await app.press("id:inline-std");
    await app.waitUntil(() => app.texts().some((s) => !s.startsWith("inline-disk-") && s.includes("// wsB-std")));
    expect(app.shows("id:inline-editor-conflict-bar")).toBe(false);
    expect(app.texts().some((s) => !s.startsWith("inline-disk-") && s.includes("// wsA-conflict"))).toBe(false);

    // Dirty edit in Workspace B followed by workspaceVersion swap to C + unmount must NOT write to Workspace C.
    await app.type("id:inline-file-editor-input", " // leaked-from-B");
    await app.waitFor("id:inline-file-save-btn");
    await app.press("id:inline-swap-c-unmount");
    await app.waitUntil(() => !app.shows("id:inline-file-editor-input"));
    expect(app.texts()).toContain("inline-disk-c:// wsC-std");
  });

  test("SnippetStudio flushes to outgoing workspace and never writes to incoming workspace on switch/unmount", async () => {
    const app = await open("./workspaceTransitionTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.waitFor("id:mode-snippet");
    await app.press("id:mode-snippet");
    await app.waitFor("id:snippet-code-editor");

    await app.type("id:snippet-code-editor", " // edited-in-A");
    await app.press("id:snippet-switch-b-unmount");
    await app.waitUntil(() => app.texts().includes("ws:B"));

    await app.press("id:btn-quit-flush");
    await app.waitUntil(() => app.texts().includes("quit:allow"));

    await app.press("id:snippet-verify-disks");
    await app.waitUntil(() => app.texts().some((s) => s.startsWith("snippet-check:A=")));
    const check = app.texts().find((s) => s.startsWith("snippet-check:A=")) ?? "";
    expect(check).toContain("// edited-in-A");
    expect(check).toContain("|B=// wsB-snippet|");
  });

  test("StudioView flushes outgoing workspace, clears cached slots, and loads same-named problem freshly in Workspace B", async () => {
    const app = await open("./workspaceTransitionTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.waitFor("id:mode-studio");
    await app.press("id:mode-studio");
    await app.waitFor("id:studio-source-toggle");

    // Switch to source mode and edit Workspace A's p1 statement.
    await app.press("id:studio-source-toggle");
    await app.waitFor("id:source-editor");
    await app.type("id:source-editor", " edited-A");

    // Switch to Workspace B: pre-switch flush writes Workspace A, and StudioView resets cached slots.
    await app.press("id:btn-switch-b");
    await app.waitUntil(() => app.texts().includes("ws:B"));
    await app.press("id:btn-quit-flush");
    await app.waitUntil(() => app.texts().includes("quit:allow"));

    // Opening same-named problem p1 in Workspace B loads fresh Workspace B content.
    await app.press("id:studio-open-p1-b");
    await app.waitUntil(() => app.texts().some((s) => s.includes("# WS-B statement")));
    expect(app.texts().some((s) => !s.startsWith("studio-check:") && s.includes("edited-A"))).toBe(false);

    // Verify Workspace A received the flushed edit and Workspace B stayed intact.
    await app.press("id:studio-verify-disks");
    await app.waitUntil(() => app.texts().some((s) => s.startsWith("studio-check:A=")));
    const check = app.texts().find((s) => s.startsWith("studio-check:A=")) ?? "";
    expect(check).toContain("edited-A");
    expect(check).toContain("|B=# WS-B statement");
  });

  test("NoteFullscreenView releases quit guard and skips unmount write/handback after workspaceVersion change", async () => {
    const app = await open("./workspaceTransitionTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.waitFor("id:mode-note");
    await app.press("id:mode-note");
    await app.waitFor("id:notes-fullscreen-paper");

    // Unpublished fullscreen draft blocks quit in Workspace A.
    await app.press("id:btn-quit-flush");
    await app.waitUntil(() => app.texts().includes("quit:block"));

    // After workspaceVersion increments, stale draft no longer blocks quit and unmount skips write/handback.
    await app.press("id:note-bump-wv");
    await app.press("id:btn-quit-flush");
    await app.waitUntil(() => app.texts().includes("quit:allow"));

    await app.press("id:note-unmount");
    await app.waitUntil(() => !app.shows("id:notes-fullscreen-paper"));
    expect(app.texts()).toContain("note-writes:0|handbacks:0");
  });
});

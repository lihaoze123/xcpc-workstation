// Tests for 笔记 (Phase 10 §4): link helpers and the space's timeline, tags, context and delete.

import { describe, expect, open, test } from "nsh/test";
import { contextDraftLink, linkPairs, linksFromDraft } from "./notes/types";

describe("笔记 link helpers", () => {
  test("a context adds its own link; a VP round adds its latest VP", () => {
    expect(contextDraftLink("wikis:doc-seg", "线段树")).toEqual({ kind: "wikis", target: "doc-seg", label: "线段树" });
    expect(contextDraftLink("problems:board:c1/F", "F")).toEqual({ kind: "problems", target: "board:c1/F", label: "F" });
    expect(contextDraftLink("contest:c1", "沈阳站", "vp-1")).toEqual({ kind: "vps", target: "vp-1", label: "沈阳站" });
    expect(contextDraftLink("contest:c1", "沈阳站")).toBeUndefined();
    expect(contextDraftLink("bogus", "x")).toBeUndefined();
  });

  test("draft chips become links once each, and back", () => {
    const links = linksFromDraft([
      { kind: "skills", target: "dp", label: "DP" },
      { kind: "skills", target: "dp", label: "DP" },
      { kind: "vps", target: "vp-1", label: "VP" },
    ]);
    expect(links).toEqual({ skills: ["dp"], vps: ["vp-1"] });
    expect(linkPairs(links)).toEqual([
      { kind: "vps", target: "vp-1" },
      { kind: "skills", target: "dp" },
    ]);
  });
});

describe("笔记 space", () => {
  test("lists notes newest first with tags in the sidebar, and a tag narrows the timeline", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    expect(app.shows("id:notes-composer")).toBe(true);
    expect(app.count("id:note-card-20261204-143000")).toBe(1);
    expect(app.count("id:note-card-20261203-090000")).toBe(1);
    expect(app.texts()).toContain("沈阳站 F");
    // An empty composer cannot publish.
    expect(app.enabled("id:notes-publish")).toBe(false);

    await app.press("id:notes-tag-graph");
    expect(app.count("id:note-card-20261204-143000")).toBe(0);
    expect(app.count("id:note-card-20261203-090000")).toBe(1);
    await app.press("id:notes-tag-all");
    expect(app.count("id:note-card-20261204-143000")).toBe(1);
  });

  test("entered from a VP round, shows only its notes under a context chip that a new note will link", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.press("id:harness-context");
    await app.waitFor("id:notes-context");
    expect(app.count("id:note-card-20261203-090000")).toBe(0);
    expect(app.count("id:note-card-20261204-143000")).toBe(1);
    // The composer starts with the round's latest VP linked.
    expect(app.texts().filter((s) => s === "沈阳站").length).toBeGreaterThanOrEqual(2);

    await app.press("id:notes-context-clear");
    expect(app.shows("id:notes-context")).toBe(false);
    expect(app.count("id:note-card-20261203-090000")).toBe(1);
  });

  test("deleting asks once, then the card goes", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.hover("id:note-card-20261203-090000");
    await app.press("id:note-card-more-20261203-090000");
    await app.press("text:删除");
    await app.waitFor("id:notes-delete-modal");
    await app.press("id:notes-delete-confirm");
    await app.waitUntil(() => app.count("id:note-card-20261203-090000") === 0);
    expect(app.count("id:note-card-20261204-143000")).toBe(1);
  });
});

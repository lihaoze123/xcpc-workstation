import { describe, expect, test } from "nsh/test";
import { orderedTopSpaces, shortcutForSpace, visibleSpaces } from "./logic";
import {
  buildSnippetFileBuffers,
  collectMissingDeps,
  collectSnippetCodeFiles,
  encodeTrdOptionPatch,
  extractCodeBlockFromMarkdown,
  fillMissingDepsInChapters,
  filterSnippets,
  mergeSnippetFileBuffers,
  partitionTrds,
  resolveSnippetPreviewTemplate,
  snippetFileNameFromPath,
  snippetStatusStyle,
  suggestSnippetSlug,
  verifyFileStarterTemplate,
  verifySpecFileName,
} from "./snippets/snippetLogic";
import { buildTrdSwitcherEntries, SNIPPET_DETAIL_ACTIONS } from "./snippets/SnippetsView";
import type { SnippetDetail, SnippetSummaryItem, TrdChapter, TrdPreflightIssue, TrdSummaryItem } from "./snippets/types";

describe("Phase 10 NavRail order, hiding and dynamic shortcuts", () => {
  test("defaults to 训练 / 笔记 / 信息 / 算法库 / 出题 / 工具 with settings last", () => {
    const opts = { hasWorkspace: true };
    expect(visibleSpaces(opts)).toEqual(["training", "notes", "info", "snippets", "authoring", "tools", "settings"]);
    expect(shortcutForSpace("training", opts)).toBe("mod+1");
    expect(shortcutForSpace("notes", opts)).toBe("mod+2");
    expect(shortcutForSpace("authoring", opts)).toBe("mod+5");
    expect(shortcutForSpace("settings", opts)).toBe("mod+7");
  });

  test("follows the user's order, appending spaces it does not mention and dropping stale ids", () => {
    expect(orderedTopSpaces(["authoring", "bogus", "training"])).toEqual(["authoring", "training", "notes", "info", "snippets", "tools"]);
    const opts = { hasWorkspace: true, order: ["tools", "authoring"] };
    expect(visibleSpaces(opts)).toEqual(["tools", "authoring", "training", "notes", "info", "snippets", "settings"]);
    expect(shortcutForSpace("tools", opts)).toBe("mod+1");
  });

  test("hides spaces including tools and shifts shortcuts, but never hides settings", () => {
    const opts = { hasWorkspace: true, hidden: ["snippets", "tools", "settings"] };
    expect(visibleSpaces(opts)).toEqual(["training", "notes", "info", "authoring", "settings"]);
    expect(shortcutForSpace("snippets", opts)).toBeUndefined();
    expect(shortcutForSpace("tools", opts)).toBeUndefined();
    expect(shortcutForSpace("authoring", opts)).toBe("mod+4");
    expect(shortcutForSpace("settings", opts)).toBe("mod+5");
  });

  test("shows info, tools and settings when no workspace is open", () => {
    const opts = { hasWorkspace: false };
    expect(visibleSpaces(opts)).toEqual(["info", "tools", "settings"]);
    expect(shortcutForSpace("info", opts)).toBe("mod+1");
    expect(shortcutForSpace("tools", opts)).toBe("mod+2");
    expect(shortcutForSpace("settings", opts)).toBe("mod+3");
  });
});

describe("Phase 5 Snippet & TRD pure logic", () => {
  const sampleSnippets: SnippetSummaryItem[] = [
    {
      slug: "modint",
      title: "ModInt",
      tags: ["math"],
      hasCode: true,
      hasNotes: true,
      verifyCount: 1,
      deps: [],
      codeLines: 42,
      status: "passed",
      reverseDeps: ["ntt"],
      relatedProblems: [],
    },
    {
      slug: "ntt",
      title: "快速数论变换",
      tags: ["math", "poly"],
      hasCode: true,
      hasNotes: true,
      verifyCount: 1,
      deps: ["modint"],
      codeLines: 65,
      status: "stale",
      reverseDeps: [],
      relatedProblems: ["poly-mul"],
    },
    {
      slug: "nt-facts",
      title: "数论结论表",
      tags: ["math"],
      hasCode: false,
      hasNotes: true,
      verifyCount: 0,
      deps: [],
      codeLines: 0,
      status: "unverified",
      reverseDeps: [],
      relatedProblems: [],
    },
  ];

  test("filters snippets by status, tag, and query (including tagless snippets)", () => {
    const withTagless: SnippetSummaryItem[] = [
      ...sampleSnippets,
      {
        slug: "plain",
        title: "Plain Template",
        tags: [],
        hasCode: true,
        hasNotes: true,
        verifyCount: 0,
        deps: [],
        codeLines: 10,
        status: "unverified",
        reverseDeps: [],
        relatedProblems: [],
      },
    ];
    expect(filterSnippets(withTagless, { statusFilter: "passed" }).map((s) => s.slug)).toEqual(["modint"]);
    expect(filterSnippets(withTagless, { statusFilter: "stale" }).map((s) => s.slug)).toEqual(["ntt"]);
    expect(filterSnippets(withTagless, { statusFilter: "unverified" }).map((s) => s.slug)).toEqual(["plain"]);
    expect(filterSnippets(withTagless, { tag: "poly" }).map((s) => s.slug)).toEqual(["ntt"]);
    expect(filterSnippets(withTagless, { query: "数论" }).map((s) => s.slug)).toEqual(["ntt", "nt-facts"]);
    // Defensive against missing tags field from legacy JSON payloads (review 0.1)
    const missingTags = [{ ...withTagless[3], tags: undefined as unknown as string[] }];
    expect(filterSnippets(missingTags, { query: "plain" }).map((s) => s.slug)).toEqual(["plain"]);
  });

  test("resolves snippet preview template from referencing TRD (inheriting id) or default", () => {
    const trds = [
      { id: "icpc-regional", template: "trd-compact", chapters: [{ title: "Math", items: ["modint", "ntt"] }] },
      { template: "trd-book", chapters: [{ title: "DS", items: ["dsu"] }] },
    ];
    expect(resolveSnippetPreviewTemplate("ntt", trds)).toBe("trd:icpc-regional");
    expect(resolveSnippetPreviewTemplate("dsu", trds)).toBe("trd-book");
    expect(resolveSnippetPreviewTemplate("other", trds, "trd-compact")).toBe("trd-compact");
  });

  test("encodes namespaced template option patches for TRD metadata updates", () => {
    expect(encodeTrdOptionPatch("trd-compact", "font-size", "8pt")).toEqual({
      "trd-compact": { "font-size": "8pt" },
    });
    expect(encodeTrdOptionPatch("trd-compact", "font-size", null)).toEqual({
      "trd-compact": { "font-size": null },
    });
  });

  test("collects and auto-fills missing upstream dependencies before dependent snippet", () => {
    const chapters: TrdChapter[] = [
      { title: "Math", items: ["ntt", "nt-facts"] },
    ];
    const issues: TrdPreflightIssue[] = [
      {
        severity: "error",
        kind: "missing_dependency",
        snippet: "ntt",
        missingDeps: ["modint"],
        message: "ntt requires modint",
      },
    ];
    expect(collectMissingDeps(issues)).toEqual(["modint"]);
    const filled = fillMissingDepsInChapters(chapters, issues);
    expect(filled[0].items).toEqual(["modint", "ntt", "nt-facts"]);
  });

  test("partitions active and archived TRDs cleanly", () => {
    const trds: TrdSummaryItem[] = [
      { id: "icpc-2026", name: "ICPC 2026", frozen: false, archived: false, chapterCount: 2, itemCount: 5, chapters: [] },
      { id: "old-2024", name: "ICPC 2024", frozen: true, archived: true, chapterCount: 1, itemCount: 2, chapters: [] },
    ];
    const parts = partitionTrds(trds);
    expect(parts.active.map((x) => x.id)).toEqual(["icpc-2026"]);
    expect(parts.archived.map((x) => x.id)).toEqual(["old-2024"]);
  });

  test("builds TRD header switcher dropdown entries with active, archived, and new action (S6)", () => {
    const trds: TrdSummaryItem[] = [
      { id: "icpc-2026", name: "icpc-2026", frozen: false, archived: false, chapterCount: 1, itemCount: 2, chapters: [] },
      { id: "old-2024", name: "old-2024", frozen: true, archived: true, chapterCount: 1, itemCount: 1, chapters: [] },
    ];
    const entries = buildTrdSwitcherEntries(trds, "icpc-2026", false, {
      archived: "已归档",
      newTrd: "新建手册",
    });
    expect(entries.map((e) => e.id)).toEqual([
      "trd:icpc-2026",
      "sep-archived",
      "hdr-archived",
      "trd:old-2024",
      "sep-new-trd",
      "__new__",
    ]);
    expect(entries[0] && "checked" in entries[0] && entries[0].checked).toBe(true);
    expect(entries[5] && "disabled" in entries[5] && entries[5].disabled).toBe(false);
  });

  test("extracts fenced code block from editorial Markdown", () => {
    const md = "## Approach\n\nUse NTT:\n\n```cpp\nint add(int a, int b) { return a + b; }\n```\n\nDone.";
    expect(extractCodeBlockFromMarkdown(md)).toBe("int add(int a, int b) { return a + b; }");
    expect(extractCodeBlockFromMarkdown("No code here")).toBeUndefined();
  });

  test("suggests valid ASCII slugs and maps status styles", () => {
    expect(suggestSnippetSlug("Fast NTT.cpp")).toBe("fast-ntt");
    expect(suggestSnippetSlug("快速数论变换")).toBe("snippet");
    expect(snippetStatusStyle("passed", true, false).labelKey).toBe("snippets.status.passed");
    expect(snippetStatusStyle("passed", true, true).fg).toBe("#4ADE80");
    expect(snippetStatusStyle("failed", true, true).fg).toBe("#F87171");
    expect(snippetStatusStyle("stale", true, true).fg).toBe("#FBBF24");
    expect(snippetStatusStyle("unverified", false, true).fg).toBe("#D4D4D8");
    expect(snippetStatusStyle("unverified", false, false).labelKey).toBe("snippets.status.formula");
  });

  test("P4: SnippetDetailPane uses outline Copy and primary Edit before MoreTrigger; TrdDetailPane keeps primary Edit", () => {
    expect(SNIPPET_DETAIL_ACTIONS.copyVariant).toBe("outline");
    expect(SNIPPET_DETAIL_ACTIONS.editVariant).toBe("primary");
    expect(SNIPPET_DETAIL_ACTIONS.order).toEqual(["verify", "copy", "edit", "more"]);
    expect(SNIPPET_DETAIL_ACTIONS.trdEditVariant).toBe("primary");
    expect(SNIPPET_DETAIL_ACTIONS.trdOrder).toEqual(["edit", "more"]);
  });

  test("collects inline code and verify files in stable order with disk status and extra drafts", () => {
    const detail: SnippetDetail = {
      slug: "seg",
      dir: "snippets/seg",
      meta: {
        title: "SegTree",
        tags: ["ds"],
        verify: [
          { kind: "self", file: "test.cpp" },
          { kind: "library_checker", problem: "point_add_range_sum", adapter: "verify.cpp" },
          { kind: "problem", problem: "a-plus-b", adapter: "missing_adapter.cpp" },
        ],
      },
      code: { path: "snippets/seg/code.hpp", text: "struct Seg {};\n" },
      notes: { path: "snippets/seg/notes.md", text: "# Seg\n" },
      testFile: { path: "snippets/seg/test.cpp", text: "int main() {}\n" },
      verifyFiles: [
        { path: "snippets/seg/verify.cpp", text: "int main() { return 0; }\n" },
      ],
      reverseRefs: {
        deps: [],
        transitiveDeps: [],
        reverseDeps: [],
        relatedProblems: [],
      },
    };

    expect(snippetFileNameFromPath("snippets/seg/verify.cpp")).toBe("verify.cpp");
    expect(verifySpecFileName({ kind: "self", file: "test.cpp" })).toBe("test.cpp");
    expect(verifySpecFileName({ kind: "library_checker", problem: "p", adapter: "verify.cpp" })).toBe("verify.cpp");
    expect(verifySpecFileName({ kind: "self", file: "../escape.cpp" })).toBeUndefined();

    expect(collectSnippetCodeFiles(detail, ["draft.cpp"])).toEqual([
      { fileName: "code.hpp", existsOnDisk: true },
      { fileName: "test.cpp", existsOnDisk: true },
      { fileName: "verify.cpp", existsOnDisk: true },
      { fileName: "missing_adapter.cpp", existsOnDisk: false },
      { fileName: "draft.cpp", existsOnDisk: false },
    ]);

    const initial = buildSnippetFileBuffers(detail);
    expect(initial["code.hpp"]).toBe("struct Seg {};\n");
    expect(initial["test.cpp"]).toBe("int main() {}\n");
    expect(initial["verify.cpp"]).toBe("int main() { return 0; }\n");

    const merged = mergeSnippetFileBuffers(
      { ...initial, "verify.cpp": "// unsaved edit\n" },
      new Set(["verify.cpp"]),
      { ...detail, code: { path: "snippets/seg/code.hpp", text: "struct Seg2 {};\n" } },
    );
    expect(merged["code.hpp"]).toBe("struct Seg2 {};\n");
    expect(merged["verify.cpp"]).toBe("// unsaved edit\n");

    expect(verifyFileStarterTemplate("test.cpp", { kind: "self", file: "test.cpp" })).toContain('#include "code.hpp"');
    expect(verifyFileStarterTemplate("verify.cpp", { kind: "library_checker", problem: "p", adapter: "verify.cpp" })).toContain("std::ios::sync_with_stdio(false)");
  });
});

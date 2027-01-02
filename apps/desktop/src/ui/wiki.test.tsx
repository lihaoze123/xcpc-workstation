// Unit & UI tests for Phase 9C Offline Algorithm Wiki (`WikiView`, `wikiLogic`, `wikiBridge`,
// prefix Command Palette routing, multi-tab, notes, and i18n parity).

import { describe, expect, open, test } from "nsh/test";
import type { WikiNavNodeJs, WikiPackJs, WikiRenderSectionJs } from "xcpc-workstation/native";
import { en, zhCN } from "./i18n";
import {
  assetPayloadToDataUri,
  buildWikiBreadcrumbs,
  closeWikiTab,
  createEmptyWikiTab,
  extractWikiRefsFromText,
  flattenWikiNav,
  highlightWikiSections,
  inkWikiFormulas,
  openDocInTabs,
  parseAssetUri,
  parseWikiPalettePrefix,
  parseWikiUri,
  resolvePackIdByHint,
  sectionOfMatch,
  wikiAncestorKeys,
  wikiNavKey,
  wikiNeighbours,
} from "./info/wikiLogic";
import { goInfoWiki, infoSubTab, wikiFocusTarget } from "./info/infoStore";
import { info } from "./store/workspace";

const SAMPLE_PACK: WikiPackJs = {
  packId: "oi-wiki",
  name: "OI-wiki",
  kind: "local_dir",
  layoutFlavor: "mkdocs",
  rootPath: "/tmp/oi-wiki",
  docsDir: "docs",
  license: "CC BY-SA 4.0",
  upstreamRepo: "https://github.com/OI-wiki/OI-wiki",
  docCount: 2,
  createdAt: 1700000000,
};

const SAMPLE_NAV: WikiNavNodeJs[] = [
  {
    title: "数据结构",
    children: [
      { title: "线段树", relPath: "ds/seg.md", docUid: "doc-seg", children: [] },
      { title: "树状数组", relPath: "ds/bit.md", docUid: "doc-bit", children: [] },
    ],
  },
];

const SAMPLE_SECTIONS: WikiRenderSectionJs[] = [
  {
    anchor: "intro",
    level: 1,
    heading: "",
    blocks: [{ type: "paragraph", content: [{ type: "text", text: "Segment tree basics." }] }],
  },
  {
    anchor: "impl",
    level: 2,
    heading: "Impl",
    blocks: [
      { type: "heading", level: 2, anchor: "impl", content: [{ type: "text", text: "Impl" }] },
      {
        type: "paragraph",
        content: [
          { type: "text", text: "A segment " },
          { type: "code", code: "segment" },
          { type: "strong", content: [{ type: "text", text: "SEGMENT" }] },
        ],
      },
    ],
  },
];

describe("Phase 9C Wiki URI, Prefix Routing & Pure Logic", () => {
  test("parses xcpc-wiki:// and xcpc-asset:// URIs accurately", () => {
    expect(parseWikiUri("xcpc-wiki://oi-wiki/ds/seg.md#区间修改")).toEqual({
      packId: "oi-wiki",
      relPath: "ds/seg.md",
      anchor: "区间修改",
    });
    expect(parseWikiUri("https://example.com")).toBeNull();

    expect(parseAssetUri("xcpc-asset://oi-wiki/ds/images/seg.svg")).toEqual({
      packId: "oi-wiki",
      relPath: "ds/images/seg.svg",
    });
    expect(parseAssetUri("xcpc-wiki://oi-wiki/ds/seg.md")).toBeNull();
  });

  test("extracts xcpc-wiki:// references from snippet notes", () => {
    const refs = extractWikiRefsFromText(
      "参考 [线段树](xcpc-wiki://oi-wiki/ds/seg.md#build) 与 xcpc-wiki://oi-wiki/ds/bit.md",
    );
    expect(refs.length).toBe(2);
    expect(refs[0]).toEqual({ packId: "oi-wiki", relPath: "ds/seg.md", anchor: "build" });
    expect(refs[1]).toEqual({ packId: "oi-wiki", relPath: "ds/bit.md", anchor: undefined });
  });

  test("parses Zeal/Dash-style command palette prefixes and resolves pack hints", () => {
    expect(parseWikiPalettePrefix("oi:线段树")).toEqual({ mode: "pack", packHint: "oi", query: "线段树" });
    expect(parseWikiPalettePrefix("cp:dinic")).toEqual({ mode: "pack", packHint: "cp", query: "dinic" });
    expect(parseWikiPalettePrefix("note:模逆元")).toBeNull();
    expect(parseWikiPalettePrefix("skill:graph.flow")).toEqual({ mode: "skill", query: "graph.flow" });
    expect(parseWikiPalettePrefix("segment tree")).toBeNull();

    const cpPack: WikiPackJs = { ...SAMPLE_PACK, packId: "cp-algorithms", name: "CP-Algorithms" };
    expect(resolvePackIdByHint([SAMPLE_PACK, cpPack], "oi")).toBe("oi-wiki");
    expect(resolvePackIdByHint([SAMPLE_PACK, cpPack], "cp")).toBe("cp-algorithms");
  });

  test("highlights in-page find matches in visible text only, in reading order", () => {
    const colors = { match: "#m", current: "#c" };
    const none = highlightWikiSections(SAMPLE_SECTIONS, "  ", 0, colors);
    expect(none.total).toBe(0);
    expect(none.sections[1].blocks).toBe(SAMPLE_SECTIONS[1].blocks);

    const res = highlightWikiSections(SAMPLE_SECTIONS, "segment", 1, colors);
    // "Segment" (intro), "segment" (impl text), "SEGMENT" (strong); the inline code is skipped.
    expect(res.total).toBe(3);
    expect(res.sections.map((s) => s.count)).toEqual([1, 2]);
    expect(sectionOfMatch(res.sections, 0)).toBe(0);
    expect(sectionOfMatch(res.sections, 2)).toBe(1);
    expect(sectionOfMatch(res.sections, 3)).toBe(-1);
    const para = res.sections[1].blocks[1];
    expect(para.type).toBe("paragraph");
    if (para.type === "paragraph") {
      const marks = para.content.filter((n) => n.type === "highlight");
      expect(marks.length).toBe(1);
      expect(marks[0].type === "highlight" && marks[0].color).toBe("#c");
      expect(para.content.some((n) => n.type === "code")).toBe(true);
    }
  });

  test("inks formulas for the appearance shown, inline and display, nested in custom nodes", () => {
    const blocks = [
      { type: "paragraph" as const, content: [{ type: "math" as const, tex: "x" }] },
      { type: "math" as const, tex: "y" },
      { type: "custom" as const, name: "tabs", children: [{ type: "math" as const, tex: "z" }] },
    ];
    expect(inkWikiFormulas(blocks, null)).toBe(blocks);
    const inked = inkWikiFormulas(blocks, "#FAFAFA");
    expect(JSON.stringify(inked)).toContain("\\\\color{#FAFAFA}{x}");
    expect(JSON.stringify(inked)).toContain("\\\\color{#FAFAFA}{y}");
    expect(JSON.stringify(inked)).toContain("\\\\color{#FAFAFA}{z}");
  });

  test("orders navigation pages, finds neighbours and ancestors", () => {
    const nav: WikiNavNodeJs[] = [
      ...SAMPLE_NAV,
      { title: "图论", children: [{ title: "最短路", relPath: "graph/sp.md", docUid: "doc-sp", children: [] }] },
    ];
    const pages = flattenWikiNav(nav);
    expect(pages.map((p) => p.docUid)).toEqual(["doc-seg", "doc-bit", "doc-sp"]);
    const mid = wikiNeighbours(pages, "doc-bit", null);
    expect(mid.prev?.docUid).toBe("doc-seg");
    expect(mid.next?.docUid).toBe("doc-sp");
    expect(wikiNeighbours(pages, "doc-seg", null).prev).toBeNull();
    expect(wikiAncestorKeys(nav, "doc-sp", null)).toEqual([wikiNavKey(nav[1], 0, 1)]);
    expect(wikiAncestorKeys(nav, "missing", null)).toEqual([]);
  });

  test("manages multi-tab lifecycle, breadcrumbs and asset data URIs", () => {
    const t0 = createEmptyWikiTab("新标签页", "oi-wiki");
    const r1 = openDocInTabs([t0], t0.id, { docUid: "doc-seg", packId: "oi-wiki", title: "线段树" });
    expect(r1.tabs.length).toBe(1);
    expect(r1.tabs[0].docUid).toBe("doc-seg");

    const r2 = openDocInTabs(
      r1.tabs,
      r1.activeTabId,
      { docUid: "doc-bit", packId: "oi-wiki", title: "树状数组" },
      { newTab: true },
    );
    expect(r2.tabs.length).toBe(2);
    expect(r2.activeTabId).toBe(r2.tabs[1].id);

    const r3 = closeWikiTab(r2.tabs, r2.activeTabId, r2.tabs[1].id);
    expect(r3.tabs.length).toBe(1);
    expect(r3.activeTabId).toBe(r1.tabs[0].id);

    const crumbs = buildWikiBreadcrumbs(SAMPLE_NAV, "doc-seg", "ds/seg.md");
    expect(crumbs.map((c) => c.title)).toEqual(["数据结构", "线段树"]);


    expect(
      assetPayloadToDataUri({
        packId: "oi-wiki",
        relPath: "a.png",
        mimeType: "image/png",
        bytes: [72, 105],
      }),
    ).toBe("data:image/png;base64,SGk=");
  });

  test("maintains strict zh-CN / en i18n parity for Phase 9C wiki keys without forbidden separators", () => {
    const wikiKeys = (Object.keys(zhCN) as (keyof typeof zhCN)[]).filter(
      (k) =>
        k.startsWith("info.wiki.") ||
        k === "info.tab.wiki" ||
        k === "palette.action.infoWiki" ||
        k.startsWith("palette.group.wiki") ||
        k === "training.progression.wikiTitle" ||
        k === "snippets.action.openWiki",
    );
    expect(wikiKeys.length).toBeGreaterThan(30);
    for (const key of wikiKeys) {
      expect(typeof en[key]).toBe("string");
      expect(en[key].length).toBeGreaterThan(0);
      expect(zhCN[key]).not.toContain("·");
      expect(en[key]).not.toContain("·");
      expect(zhCN[key]).not.toContain("|");
      expect(en[key]).not.toContain("|");
    }
  });

  test("goInfoWiki updates infoSubTab and wikiFocusTarget", () => {
    const prevInfo = info();
    const prevTab = infoSubTab();
    try {
      goInfoWiki({ docUid: "doc-seg", anchor: "intro" });
      expect(infoSubTab()).toBe("wiki");
      expect(wikiFocusTarget()?.docUid).toBe("doc-seg");
      expect(wikiFocusTarget()?.anchor).toBe("intro");
    } finally {
      info.set(prevInfo);
      infoSubTab.set(prevTab);
    }
  });
});

describe("Phase 9C WikiView Headless UI", () => {
  test("opens pages from the tree, renders the reader document, switches pages in place", async () => {
    const app = await open("./infoWikiTestHarness.tsx", {
      width: 1120,
      height: 700,
      platform: "linux",
    });

    // 1. Empty state when no pack is mounted: primary Extensions CTA + secondary Mount Folder
    await app.waitFor("id:wiki-empty-browse-extensions");
    expect(app.accessibility("id:wiki-empty-mount-local")).not.toBeNull();
    expect(app.accessibility("id:wiki-empty-clone")).toBeNull();

    // 2. A mounted pack: sidebar and toolbar, no third column
    await app.press("id:harness-toggle-mounted");
    await app.waitFor("id:wiki-toc-sidebar");
    expect(app.accessibility("id:wiki-tab-bar")).not.toBeNull();
    expect(app.accessibility("id:wiki-inspector")).toBeNull();

    // 3. Open a page: header, sections, custom nodes, note entry, footer
    await app.waitFor("id:wiki-toc-node-doc-seg");
    await app.press("id:wiki-toc-node-doc-seg");
    await app.waitFor("id:wiki-doc-title");
    expect(app.accessibility("id:wiki-doc-meta")).not.toBeNull();
    expect(app.accessibility("id:wiki-section-简介")).not.toBeNull();
    expect(app.accessibility("id:wiki-section-区间修改")).not.toBeNull();
    expect(app.accessibility("id:wiki-tabs")).not.toBeNull();
    expect(app.accessibility("id:wiki-blocked-image")).not.toBeNull();
    // No note block in the page: notes live in 笔记 (the entry needs an open workspace).
    expect(app.accessibility("id:wiki-note")).toBeNull();
    expect(app.accessibility("id:wiki-tasl-footer")).not.toBeNull();
    expect(app.accessibility("id:wiki-next")).not.toBeNull();

    // 4. Switching pages in the same tab replaces the body (B-1)
    await app.press("id:wiki-next");
    await app.waitFor("id:wiki-prev");
    const texts = app.texts();
    expect(texts.some((tx) => tx.includes("树状数组支持单点修改"))).toBe(true);
    expect(texts.some((tx) => tx.includes("线段树的懒标记下传"))).toBe(false);

    // 5. In-page find counts real matches
    await app.press("id:wiki-toc-node-doc-seg");
    await app.waitFor("id:wiki-section-区间修改");
    await app.press("id:wiki-inpage-find-toggle");
    await app.waitFor("id:wiki-inpage-find-input");
    await app.type("id:wiki-inpage-find-input", "线段树");
    expect(app.texts().some((tx) => tx.includes("1 / 2"))).toBe(true);
  });

  test("shows tabs only with two, recent pages in an empty tab, one row per search hit, and the manager", async () => {
    const app = await open("./infoWikiTestHarness.tsx", { width: 1120, height: 700, platform: "linux" });
    await app.press("id:harness-toggle-mounted");
    await app.waitFor("id:wiki-toc-node-doc-seg");
    await app.press("id:wiki-toc-node-doc-seg");
    await app.waitFor("id:wiki-doc-title");

    // S13: single-tab hides the tab strip and `+`; Ctrl+T opens a second tab and reveals both.
    expect(app.accessibility("id:wiki-new-tab-btn")).toBeNull();
    await app.keyboard.press("mod+t");
    await app.waitFor("id:wiki-new-tab-btn");
    await app.waitFor("id:wiki-recent-doc-seg");
    await app.press("id:wiki-recent-doc-seg");
    await app.waitFor("id:wiki-doc-title");

    // Search: one row for the page, with the matched section and the other matches.
    await app.type("id:wiki-search-input", "修改");
    await app.waitFor("id:wiki-search-hit-doc-seg");
    const texts = app.texts();
    expect(texts.some((tx) => tx.includes("区间修改"))).toBe(true);
    expect(texts.some((tx) => tx.includes("另 2 处"))).toBe(true);

    // The manager lists both local and plugin packs, with Extensions primary CTA & plugin manage action.
    await app.press("id:harness-open-manager");
    await app.waitFor("id:wiki-pack-row-oi-wiki");
    expect(app.accessibility("id:wiki-pack-row-cp-algorithms")).not.toBeNull();
    expect(app.accessibility("id:wiki-pack-remove-oi-wiki")).not.toBeNull();
    expect(app.accessibility("id:wiki-pack-remove-cp-algorithms")).toBeNull();
    expect(app.accessibility("id:wiki-pack-manage-ext-cp-algorithms")).not.toBeNull();
    expect(app.accessibility("id:wiki-manager-browse-extensions")).not.toBeNull();
    expect(app.accessibility("id:wiki-manager-mount")).not.toBeNull();
  });

  test("narrow windows float the sidebar over the reader instead of squeezing it", async () => {
    const app = await open("./infoWikiTestHarness.tsx", { width: 760, height: 640, platform: "linux" });
    await app.press("id:harness-toggle-mounted");
    await app.waitFor("id:wiki-sidebar-toggle");
    expect(app.accessibility("id:wiki-toc-sidebar")).toBeNull();
    await app.press("id:wiki-sidebar-toggle");
    await app.waitFor("id:wiki-sidebar-floating");
    await app.press("id:wiki-toc-node-doc-bit");
    await app.waitFor("id:wiki-doc-title");
    // Opening a page puts the floating sidebar away (it slides out, then unmounts).
    await app.waitUntil(() => app.accessibility("id:wiki-sidebar-floating") === null);
  });

  test("B34: WikiTable rows with inline KaTeX formulas keep compact height", async () => {
    const app = await open("./info/wikiTableTestHarness.tsx", { width: 1024, height: 760, platform: "linux" });
    await app.waitFor("id:wiki-flex-table");
    const r0 = app.layout("id:wiki-table-row-0");
    const r1 = app.layout("id:wiki-table-row-1");
    const r2 = app.layout("id:wiki-table-row-2");
    const c11 = app.layout("id:wiki-cell-1-1");
    const c24 = app.layout("id:wiki-cell-2-4");
    expect(r0).not.toBeNull();
    expect(r1).not.toBeNull();
    expect(r2).not.toBeNull();
    // Table fits within READER_MAX_WIDTH (740) without clipping trailing columns off-screen.
    expect(r1!.width).toBeLessThanOrEqual(740);
    expect(r1!.clipped).toBe(false);
    expect(c24!.clipped).toBe(false);
    // Formula column is not inflated by `\color{#...}{...}` ink wrapper, and row heights stay tight.
    expect(c11!.width).toBeLessThan(200);
    expect(r1!.height).toBeLessThanOrEqual(48);
    expect(r2!.height).toBeLessThanOrEqual(64);
  });
});

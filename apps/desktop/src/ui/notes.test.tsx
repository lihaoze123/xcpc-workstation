// Tests for 笔记 (Phase 10 §4 / 10.5 §3): link helpers, snippet seed extraction, loose-problem jump,
// timeline, pinning, link-kind filter, fullscreen reading & split-pane editing, and delete.

import { describe, expect, open, test } from "nsh/test";
import { resolveProblemJump } from "./notes/linkUi";
import { createMentionLookup } from "./notes/mentionLookup";
import { notesLinkCandidatesAsync, notesList, notesListAsync, setNotesBridgeOverride } from "./notes/notesBridge";
import { extractSnippetSeedFromNote } from "./notes/promoteSnippet";
import { contextDraftLink, extractNotePlainSummary, linkPairs, linksFromDraft, type NoteLinkCandidates } from "./notes/types";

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

  test("extractSnippetSeedFromNote prefers C++ code blocks and falls back to formula title", () => {
    const withCode = extractSnippetSeedFromNote({
      body: "线段树区间加 #ds\n```cpp\nstruct SegTree {};\n```\n",
      links: { problems: ["cf:1900E"] },
    });
    expect(withCode.code).toBe("struct SegTree {};");
    expect(withCode.title).toBeUndefined();
    expect(withCode.sourceProblem).toBe("cf:1900E");
    expect(withCode.notesContent).toContain("线段树区间加");

    const formulaOnly = extractSnippetSeedFromNote({
      body: "## 莫比乌斯反演 #math\n$$\\sum_{d|n} \\mu(d) = [n=1]$$",
      links: {},
    });
    expect(formulaOnly.code).toBeUndefined();
    expect(formulaOnly.title).toBe("莫比乌斯反演");
    expect(formulaOnly.notesContent).toContain("\\mu(d)");
  });

  test("extractNotePlainSummary strips Markdown, math, and wiki-link syntax (B19)", () => {
    expect(extractNotePlainSummary("## 复盘 [[cf:2025D]] 的 **$k$ 步转移**\n详细内容")).toBe("复盘 cf:2025D 的 k 步转移");
    expect(extractNotePlainSummary("```cpp\nint x;\n```\n> [题解](https://example.com) `O(n)` [[skills:dp|动态规划]]")).toBe(
      "题解 O(n) 动态规划",
    );
    expect(extractNotePlainSummary("   \n---\n", "fallback-id")).toBe("fallback-id");
  });

  test("resolveProblemJump routes loose practice problems back to Practice before external URL", () => {
    setNotesBridgeOverride({
      trainingPractice: () => ({
        ok: true,
        view: {
          vpGroups: [],
          loose: [
            {
              key: "codeforces:1900E",
              platform: "codeforces",
              problemKey: "1900E",
              status: "todo",
              addedAt: 1,
              updatedAt: 1,
            },
          ],
          done: [],
        },
      }),
    });
    expect(
      resolveProblemJump("codeforces:1900E", {
        label: "CF 1900E",
        url: "https://codeforces.com/problemset/problem/1900/E",
      }),
    ).toEqual({ kind: "practice" });
    expect(
      resolveProblemJump("codeforces:9999Z", {
        label: "CF 9999Z",
        url: "https://codeforces.com/problemset/problem/9999/Z",
      }),
    ).toEqual({ kind: "url", url: "https://codeforces.com/problemset/problem/9999/Z" });
    setNotesBridgeOverride(null);
  });

  test("notesLinkCandidatesAsync falls back to synchronous notesLinkCandidates when async host is absent", async () => {
    setNotesBridgeOverride({
      notesLinkCandidates: (query) => ({
        ok: true,
        groups: [{ kind: "snippets", items: [{ target: `snip-${query}`, label: `Snippet ${query}` }] }],
      }),
    });
    const res = await notesLinkCandidatesAsync("dp");
    expect(res.groups).toEqual([{ kind: "snippets", items: [{ target: "snip-dp", label: "Snippet dp" }] }]);
    setNotesBridgeOverride(null);
  });

  test("createMentionLookup fetches initial query immediately, debounces typing, and discards stale responses", async () => {
    const calls: string[] = [];
    const resolvers = new Map<string, (value: NoteLinkCandidates) => void>();
    const results: NoteLinkCandidates["groups"][] = [];

    const lookup = createMentionLookup({
      debounceMs: 25,
      fetch: (q) => {
        calls.push(q);
        return new Promise<NoteLinkCandidates>((resolve) => {
          resolvers.set(q, resolve);
        });
      },
      onResult: (groups) => results.push(groups),
    });

    // Initial open query runs immediately.
    lookup.update("");
    expect(calls).toEqual([""]);

    // Rapid non-empty typing is debounced so only the latest query fires.
    lookup.update("d");
    lookup.update("dp");
    expect(calls).toEqual([""]);

    await new Promise((r) => setTimeout(r, 40));
    expect(calls).toEqual(["", "dp"]);

    // Newer response arrives first, then stale initial response arrives later and is discarded.
    resolvers.get("dp")?.({ groups: [{ kind: "skills", items: [{ target: "dp.knapsack", label: "Knapsack" }] }] });
    await Promise.resolve();
    resolvers.get("")?.({ groups: [{ kind: "vps", items: [{ target: "vp-stale", label: "Stale VP" }] }] });
    await Promise.resolve();

    expect(results).toEqual([[{ kind: "skills", items: [{ target: "dp.knapsack", label: "Knapsack" }] }]]);

    // Dispose ignores any subsequent late response.
    lookup.update("seg");
    lookup.flush();
    expect(calls).toEqual(["", "dp", "seg"]);
    lookup.dispose();
    resolvers.get("seg")?.({ groups: [{ kind: "snippets", items: [{ target: "seg", label: "SegTree" }] }] });
    await Promise.resolve();
    expect(results).toHaveLength(1);
  });
});

describe("笔记 space", () => {
  test("lists notes newest first with tags in the sidebar, and a tag narrows the timeline", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    expect(app.shows("id:notes-composer")).toBe(true);
    // S7: composer starts collapsed as a single-line bar with sidebar toggle and fullscreen trigger.
    expect(app.shows("id:notes-composer-collapsed")).toBe(true);
    expect(app.shows("id:notes-sidebar-toggle")).toBe(true);
    expect(app.shows("id:notes-composer-fullscreen")).toBe(true);
    expect(app.shows("id:notes-publish")).toBe(false);
    expect(app.count("id:note-card-20261204-143000")).toBe(1);
    expect(app.count("id:note-card-20261203-090000")).toBe(1);
    expect(app.texts()).toContain("沈阳站 F");
    // Expanding the composer reveals the toolbar; an empty composer cannot publish.
    await app.press("id:notes-composer-trigger");
    await app.waitFor("id:notes-publish");
    expect(app.enabled("id:notes-publish")).toBe(false);
    // Zero pinned notes: sidebar pinned filter does not take space.
    expect(app.shows("id:notes-filter-pinned")).toBe(false);

    await app.press("id:notes-tag-graph");
    expect(app.count("id:note-card-20261204-143000")).toBe(0);
    expect(app.count("id:note-card-20261203-090000")).toBe(1);
    await app.press("id:notes-tag-all");
    expect(app.count("id:note-card-20261204-143000")).toBe(1);
  });

  test("pinning shows badge and sidebar filter, and unpinning hides it again", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    expect(app.shows("id:notes-filter-pinned")).toBe(false);

    await app.hover("id:note-card-20261203-090000");
    await app.press("id:note-card-more-20261203-090000");
    await app.press("text:置顶");
    await app.waitFor("id:notes-filter-pinned");
    expect(app.shows("id:note-card-pin-badge-20261203-090000")).toBe(true);

    await app.press("id:notes-filter-pinned");
    expect(app.count("id:note-card-20261203-090000")).toBe(1);
    expect(app.count("id:note-card-20261204-143000")).toBe(0);

    await app.hover("id:note-card-20261203-090000");
    await app.press("id:note-card-more-20261203-090000");
    await app.press("text:取消置顶");
    await app.waitUntil(() => !app.shows("id:notes-filter-pinned"));
    expect(app.count("id:note-card-20261204-143000")).toBe(1);
  });

  test("sidebar link-kind category narrows notes by linked object kind", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    expect(app.shows("id:notes-link-kind-filter")).toBe(false);
    await app.press("id:notes-kind-wikis");
    await app.waitUntil(() => app.count("id:note-card-20261204-143000") === 0);
    expect(app.count("id:note-card-20261203-090000")).toBe(1);

    await app.press("id:notes-tag-all");
    await app.waitUntil(() => app.count("id:note-card-20261204-143000") === 1);
  });

  test("fullscreen opens directly in rich paper mode, toggles to the source editor, and returns to notes", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.hover("id:note-card-20261204-143000");
    await app.press("id:note-card-fullscreen-20261204-143000");
    await app.waitFor("id:notes-fullscreen-paper");
    expect(app.shows("id:notes-fullscreen-rich-editor")).toBe(true);
    expect(app.shows("id:notes-fullscreen-source-toggle")).toBe(true);
    expect(app.shows("id:notes-fullscreen-add-asset")).toBe(false);
    expect(app.texts()).toContain("返回笔记");

    // One column of source, no split preview.
    await app.press("id:notes-fullscreen-source-toggle");
    await app.waitFor("id:source-editor");
    expect(app.shows("id:rich-editor-host")).toBe(false);

    await app.press("id:notes-fullscreen-source-toggle");
    await app.waitFor("id:rich-editor-host");

    await app.press("id:notes-fullscreen-back");
    await app.waitFor("id:notes-composer");
  });

  test("openNoteById opens the target note in fullscreen paper mode", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.press("id:harness-open-by-id");
    await app.waitFor("id:notes-fullscreen-paper");
    expect(app.texts()).toContain("线段树");
    await app.press("id:notes-fullscreen-back");
    await app.waitFor("id:notes-composer");
  });

  test("composer + button opens the 5-item insert menu", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.press("id:notes-composer-trigger");
    await app.waitFor("id:notes-composer-add-asset");
    await app.press("id:notes-composer-add-asset");
    await app.waitFor("text:插入图片");
    expect(app.texts()).toContain("添加附件");
    expect(app.texts()).toContain("关联题目 / 比赛 / 模板");
    expect(app.texts()).toContain("插入公式块");
    expect(app.texts()).toContain("插入代码块");
  });

  test("entered from a VP round, shows only its notes under a context chip that a new note will link", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.press("id:harness-context");
    await app.waitFor("id:notes-context");
    expect(app.count("id:note-card-20261203-090000")).toBe(0);
    expect(app.count("id:note-card-20261204-143000")).toBe(1);
    // Expand composer: it starts with the round's latest VP linked.
    await app.press("id:notes-composer-trigger");
    await app.waitFor("id:notes-publish");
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

  test("NoteMarkdownView and deferred NotesView render inline and block KaTeX nodes with non-zero bounds (B32/B38)", async () => {
    const app = await open("./notes/noteMathTestHarness.tsx", { width: 960, height: 760, platform: "linux" });
    expect(app.shows("id:note-math-host")).toBe(true);

    const collectLabels = (rootSelector: string): string[] => {
      const labels: string[] = [];
      const walk = (node: { label?: string | null; children?: Array<{ label?: string | null; children?: unknown[] }> } | null) => {
        if (!node) return;
        if (node.label) labels.push(node.label);
        for (const ch of node.children ?? []) walk(ch as typeof node);
      };
      walk(app.accessibility(rootSelector));
      return labels;
    };

    const assertRenderedFormulas = (hostSelector: string) => {
      const labels = collectLabels(hostSelector);
      const expected = ["k", "i", "dp[i] \\leftarrow dp[i] + \\text{diff}[i]", "O(m^2 + n)"];
      for (const tex of expected) {
        expect(labels).toContain(tex);
        const box = app.layout(`${hostSelector} >> label:${tex}`);
        expect(box).not.toBeNull();
        expect(box!.hidden).toBe(false);
        expect(box!.width).toBeGreaterThan(0);
        expect(box!.height).toBeGreaterThan(0);
      }
      expect(labels.some((l) => l.includes("\\color{"))).toBe(false);
    };

    // Direct visible NoteMarkdownView renders every inline & block KaTeX node with real geometry.
    assertRenderedFormulas("id:note-math-host");
    const texts = app.texts().join("\n");
    expect(texts).toContain("状态转移只依赖当前已分配的总点数");
    expect(texts).not.toContain("\\leftarrow");

    // B38: NotesView mounted inside a hidden (`display: "none"`) SpaceStage must defer mounting
    // note cards until activated so inline-attachment math canvases never get stuck at 0×0 on GTK4.
    expect(app.count("id:note-card-20261209-math")).toBe(0);

    await app.press("id:toggle-hidden-stage");
    await app.waitFor("id:note-card-20261209-math");
    assertRenderedFormulas("id:note-card-20261209-math");
  });

  test("NotesView issues 1 notesListAsync call per revision, paginates with offset: 30, and uses id lookup", async () => {
    const app = await open("./notes/notesPerfTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.waitFor("id:note-card-note-000");

    type PerfStats = {
      syncCalls: number;
      asyncCount: number;
      requests: Array<{
        id?: string;
        offset?: number;
        limit?: number;
        includeTags?: boolean;
        includeKindCounts?: boolean;
      }>;
    };
    const readStats = (): PerfStats => {
      const raw = app.texts().find((s) => s.startsWith('{"syncCalls":')) ?? "{}";
      return JSON.parse(raw) as PerfStats;
    };

    // Initial load: exactly 1 async call with kindCounts batched, 0 sync calls.
    const initial = readStats();
    expect(initial.syncCalls).toBe(0);
    expect(initial.asyncCount).toBe(1);
    expect(initial.requests[0]).toMatchObject({
      offset: 0,
      limit: 30,
      includeKindCounts: true,
    });
    expect(app.count("id:note-card-note-000")).toBe(1);
    expect(app.count("id:note-card-note-029")).toBe(1);
    expect(app.count("id:note-card-note-030")).toBe(0);

    // Revision bump: exactly 1 additional async call (not 6).
    await app.press("id:perf-trigger-rev");
    await app.waitUntil(() => readStats().asyncCount === 2);
    const afterRev = readStats();
    expect(afterRev.syncCalls).toBe(0);
    expect(afterRev.asyncCount).toBe(2);
    expect(afterRev.requests[1]).toMatchObject({
      offset: 0,
      limit: 30,
      includeKindCounts: true,
    });

    // Scroll to bottom: requests offset: 30, limit: 30 (not limit: 60) and appends page 2.
    await app.scroll("id:notes-scroll", 20000);
    await app.waitFor("id:note-card-note-030");
    const afterScroll = readStats();
    expect(afterScroll.syncCalls).toBe(0);
    const page2Req = afterScroll.requests.find((r) => r.offset === 30);
    expect(page2Req).toBeDefined();
    expect(page2Req).toMatchObject({
      offset: 30,
      limit: 30,
      includeTags: false,
      includeKindCounts: false,
    });
    expect(afterScroll.requests.some((r) => r.limit === 60)).toBe(false);
    expect(app.count("id:note-card-note-000")).toBe(1);
    expect(app.count("id:note-card-note-030")).toBe(1);

    // Opening a note outside loaded pages uses exact `id` lookup (not `limit: 200`).
    await app.press("id:perf-open-missing");
    await app.waitFor("id:notes-fullscreen-paper");
    const afterLookup = readStats();
    expect(afterLookup.syncCalls).toBe(0);
    const lookupReq = afterLookup.requests.find((r) => r.id === "note-060");
    expect(lookupReq).toBeDefined();
    expect(lookupReq).toMatchObject({
      id: "note-060",
      limit: 1,
      includeTags: false,
      includeKindCounts: false,
    });
    expect(afterLookup.requests.some((r) => r.limit === 200)).toBe(false);
  });

  test("CommandPalette queries notesListAsync with includeRender: false, includeTags: false, and drops stale responses", async () => {
    const app = await open("./notes/commandPaletteNotesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });

    type CpStats = {
      syncCalls: number;
      pendingCount: number;
      requests: Array<{
        query?: string;
        limit?: number;
        includeRender?: boolean;
        includeTags?: boolean;
      }>;
    };
    const readStats = (): CpStats => {
      const raw = app.texts().find((s) => s.startsWith('{"syncCalls":')) ?? "{}";
      return JSON.parse(raw) as CpStats;
    };

    // Initial open issues 1 async recent-notes request with projection flags.
    await app.waitUntil(() => readStats().requests.length === 1);
    const initStats = readStats();
    expect(initStats.syncCalls).toBe(0);
    expect(initStats.requests[0]).toMatchObject({
      limit: 3,
      includeRender: false,
      includeTags: false,
    });
    await app.press("id:cp-resolve-initial");
    await app.waitUntil(() => app.texts().some((s) => s.includes("Initial Recent Note")));

    // First debounced query: "alpha".
    await app.type("id:cp-host", "alpha");
    await app.waitUntil(() => readStats().requests.length === 2);
    expect(readStats().requests[1]).toMatchObject({
      query: "alpha",
      limit: 6,
      includeRender: false,
      includeTags: false,
    });

    // Second debounced query: "alphabeta" while first request is still pending.
    await app.type("id:cp-host", "beta");
    await app.waitUntil(() => readStats().requests.length === 3);
    expect(readStats().requests[2]).toMatchObject({
      query: "alphabeta",
      limit: 6,
      includeRender: false,
      includeTags: false,
    });

    // Resolve the NEWER request first, then resolve the OLDER (stale) request.
    await app.press("id:cp-resolve-latest");
    await app.waitUntil(() => app.texts().some((s) => s.includes("Newest Result Body")));

    await app.press("id:cp-resolve-oldest");
    await app.wait(60);
    expect(app.texts().some((s) => s.includes("Newest Result Body"))).toBe(true);
    expect(app.texts().some((s) => s.includes("Stale Result Body"))).toBe(false);
    expect(readStats().syncCalls).toBe(0);
  });

  test("unpublished fullscreen note draft and links hand back into NoteComposer on Back and notesContext change", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    // Start with a context so the new note also carries a DraftLink chip.
    await app.press("id:harness-context");
    await app.waitFor("id:notes-context");
    await app.press("id:notes-composer-fullscreen");
    await app.waitFor("id:notes-fullscreen-paper");

    // Switch to source editor for deterministic text entry, then type a draft.
    await app.press("id:notes-fullscreen-source-toggle");
    await app.waitFor("id:source-editor");
    await app.type("id:source-editor", "Draft kept on back");

    // Quit guard blocks quitting while an unpublished non-empty fullscreen draft is open.
    await app.press("id:harness-quit-flush");
    await app.waitUntil(() => app.texts().includes("quit:block"));

    // Exiting via Back restores both draft text and linked chip into NoteComposer.
    await app.press("id:notes-fullscreen-back");
    await app.waitFor("id:notes-publish");
    expect(app.enabled("id:notes-publish")).toBe(true);
    expect(app.texts().some((s) => s.includes("Draft kept on back"))).toBe(true);
    expect(app.texts().filter((s) => s === "沈阳站").length).toBeGreaterThanOrEqual(2);

    // Re-open fullscreen with the restored draft, edit it, then trigger a notesContext change.
    await app.press("id:notes-composer-fullscreen");
    await app.waitFor("id:notes-fullscreen-paper");
    await app.waitFor("id:source-editor");
    await app.type("id:source-editor", "ctx2 ");

    await app.press("id:harness-context");
    await app.waitFor("id:notes-publish");
    expect(app.enabled("id:notes-publish")).toBe(true);
    expect(app.texts().some((s) => s.includes("Draft kept on back"))).toBe(true);
    expect(app.texts().some((s) => s.includes("ctx2"))).toBe(true);
  });

  test("NoteFullscreenView quit flusher synchronously saves dirty existing notes", async () => {
    const app = await open("./notesTestHarness.tsx", { width: 1100, height: 760, platform: "linux" });
    await app.press("id:harness-open-by-id");
    await app.waitFor("id:notes-fullscreen-paper");

    await app.press("id:notes-fullscreen-source-toggle");
    await app.waitFor("id:source-editor");
    await app.type("id:source-editor", " updated-before-quit");

    await app.press("id:harness-quit-flush");
    await app.waitUntil(() => app.texts().includes("quit:allow"));
    expect(app.texts()).toContain("writes:1");
    expect(app.texts().some((s) => s.includes("updated-before-quit"))).toBe(true);
  });

  test("notesList and notesListAsync return structured ok/error results instead of swallowing errors", async () => {
    setNotesBridgeOverride({
      notesList: () => ({ ok: false, code: "io", error: "sqlite busy" }),
      notesListAsync: async () => {
        throw new Error("bridge exploded");
      },
    });
    const syncRes = notesList({});
    expect(syncRes.ok).toBe(false);
    if (!syncRes.ok) {
      expect(syncRes.error.code).toBe("io");
      expect(syncRes.error.error).toBe("sqlite busy");
    }

    const asyncRes = await notesListAsync({});
    expect(asyncRes.ok).toBe(false);
    if (!asyncRes.ok) {
      expect(asyncRes.error.error).toContain("bridge exploded");
    }
    setNotesBridgeOverride(null);
  });

  test("NotesView renders PageLoading while pending, ErrorDisplay with Retry on initial failure, and toast on background failure", async () => {
    const app = await open("./notes/notesAsyncStateTestHarness.tsx", {
      width: 1100,
      height: 760,
      platform: "linux",
    });

    // While first request is pending: never flash SectionEmpty or FilterEmpty.
    await app.waitUntil(() => app.texts().includes("calls:1"));
    expect(app.shows("id:notes-loading")).toBe(true);
    expect(app.shows("id:notes-error")).toBe(false);
    expect(app.texts().some((s) => s.includes("No notes yet"))).toBe(false);

    // Initial failure renders ErrorDisplay + outline Retry button.
    await app.press("id:harness-resolve-error");
    await app.waitFor("id:notes-error");
    expect(app.shows("id:notes-retry")).toBe(true);
    expect(app.shows("id:notes-loading")).toBe(false);

    // Clicking Retry re-runs the query and renders notes on recovery.
    await app.press("id:notes-retry");
    await app.waitUntil(() => app.texts().includes("calls:2"));
    await app.press("id:harness-resolve-data");
    await app.waitFor("id:note-card-note-1");
    expect(app.shows("id:notes-error")).toBe(false);

    // Background reload failure keeps existing notes visible and displays an error toast.
    await app.press("id:harness-bump-rev");
    await app.waitUntil(() => app.texts().includes("calls:3"));
    expect(app.shows("id:note-card-note-1")).toBe(true);
    await app.press("id:harness-resolve-error");
    await app.waitUntil(() => app.texts().includes("toast:issues"));
    expect(app.shows("id:note-card-note-1")).toBe(true);
    expect(app.shows("id:notes-error")).toBe(false);
  });
});

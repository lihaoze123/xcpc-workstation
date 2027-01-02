import { describe, expect, open, test } from "nsh/test";
import {
  activeNoteId,
  activePracticeSelection,
  activeTrainingTab,
  activeWikiDocUid,
} from "./activeObjectStore";
import { collectActiveView, resolveActiveView } from "./activeView";
import { clearNoteOpenRequest } from "../notes/notesNav";
import { benchContext, benchDetail } from "../practice/benchStore";
import { activeVpSessionId, infoSubTab, wikiFocusTarget, wikiRecent } from "../info/infoStore";
import { space } from "../store/navigation";
import { studio } from "../store/studio";
import {
  applyAtCompletion,
  applyStreamEventToTimeline,
  buildDisplayTimeline,
  compactToolPreview,
  extractAtQuery,
  extractSlashQuery,
  formatDurationMs,
  formatTokenCount,
  formatToolDisplay,
  formatToolHuman,
  modelSupportsReasoning,
  resolveAiErrorInfo,
  splitRelativePath,
  type DesktopAgentEvent,
  type SessionEvent,
  type TimelineEntry,
} from "./companionTypes";

describe("Phase 12C AI companion pure helpers", () => {
  test("formats tokens, durations, human tool names, paths, and errors cleanly", () => {
    expect(formatTokenCount(186)).toBe("186");
    expect(formatTokenCount(1200)).toBe("1.2k");
    expect(formatDurationMs(38)).toBe("38ms");
    expect(formatDurationMs(1500)).toBe("1.5s");
    expect(formatDurationMs(14200)).toBe("14s");

    expect(formatToolHuman("xcpc", '{"action":"get_training_dashboard"}', true)).toEqual({
      action: "查看训练总览",
      target: "",
    });
    expect(formatToolHuman("read", '{"path":"problems/a/meta.toml"}', true)).toEqual({
      action: "读取",
      target: "meta.toml",
    });
    expect(formatToolHuman("list", '{"path":"problems"}', true)).toEqual({
      action: "浏览",
      target: "problems/",
    });

    expect(splitRelativePath("problems/a-plus-b/statement.md")).toEqual({
      dir: "problems/a-plus-b/",
      file: "statement.md",
    });
    expect(splitRelativePath("README.md")).toEqual({ dir: "", file: "README.md" });

    expect(resolveAiErrorInfo("auth", "HTTP 401: invalid")).toEqual({
      messageKey: "ai.panel.error.auth",
      action: "open_settings",
    });
    expect(resolveAiErrorInfo("not_found", "HTTP 404")).toEqual({
      messageKey: "ai.panel.error.notFound",
      action: "open_settings",
    });
    expect(resolveAiErrorInfo("rate_limit", "HTTP 429")).toEqual({
      messageKey: "ai.panel.error.rateLimit",
      action: "retry",
    });
    expect(resolveAiErrorInfo("network", "dns error")).toEqual({
      messageKey: "ai.panel.error.network",
      action: "open_settings",
    });
    expect(resolveAiErrorInfo("timeout", "stream stalled")).toEqual({
      messageKey: "ai.panel.error.timeout",
      action: "retry",
    });

    expect(modelSupportsReasoning({ id: "gpt-4o", name: "gpt-4o", vision: true, reasoningEffort: "default" })).toBe(false);
    expect(modelSupportsReasoning({ id: "o3-mini", name: "o3-mini", vision: false, reasoningEffort: "default" })).toBe(true);
    expect(modelSupportsReasoning({ id: "deepseek-reasoner", name: "R1", vision: false, reasoningEffort: "default" })).toBe(true);
  });

  test("extracts slash and @ file queries cleanly", () => {
    expect(extractSlashQuery("/")).toBe("");
    expect(extractSlashQuery("/comp")).toBe("comp");
    expect(extractSlashQuery("/compact now")).toBeNull();
    expect(extractSlashQuery("hello /compact")).toBeNull();

    const at = extractAtQuery("check @problems/a");
    expect(at).toEqual({ query: "problems/a", startIndex: 6 });
    expect(applyAtCompletion("check @problems/a", 6, "problems/a-plus-b/statement.md")).toBe(
      "check problems/a-plus-b/statement.md ",
    );
    expect(compactToolPreview("\n  Rendered page 1  \nline 2")).toBe("Rendered page 1");
    expect(
      formatToolDisplay(
        "xcpc",
        '{"action":"build_package","arguments":{"id":"a-plus-b","mode":"verify"}}',
      ),
    ).toEqual({ label: "build_package", detail: "a-plus-b" });
    expect(formatToolDisplay("write", '{"path":"problems/a-plus-b/std.cpp"}')).toEqual({
      label: "write",
      detail: "problems/a-plus-b/std.cpp",
    });
  });

  test("streaming reducer and persisted replay produce isomorphic step-ordered timelines (A1)", () => {
    const streamEvents: DesktopAgentEvent[] = [
      { type: "thinking_delta", sessionId: "s1", delta: "先看训练数据" },
      { type: "text_delta", sessionId: "s1", delta: "我先查一下你最近的训练记录。" },
      { type: "tool_call_start", sessionId: "s1", id: "tc1", name: "xcpc" },
      { type: "tool_exec_start", sessionId: "s1", id: "tc1", name: "xcpc", argsJson: '{"action":"get_training_dashboard"}' },
      {
        type: "tool_exec_finish",
        sessionId: "s1",
        id: "tc1",
        name: "xcpc",
        ok: true,
        outputText: '{"solved":42}',
        durationMs: 45,
        imageDataUri: "data:image/png;base64,AAA",
      },
      // Step 2 after tool finishes
      { type: "thinking_delta", sessionId: "s1", delta: "整理结论" },
      { type: "text_delta", sessionId: "s1", delta: "你最近完成了 42 道题。" },
      {
        type: "turn_complete",
        sessionId: "s1",
        stepsExecuted: 2,
        pausedAtStepLimit: false,
        cancelled: false,
        durationMs: 450,
        inputTokens: 1200,
        outputTokens: 186,
      },
    ];

    let streamed: TimelineEntry[] = [{ kind: "user", id: "u1", text: "看看训练", imageUris: [] }];
    for (const ev of streamEvents) {
      streamed = applyStreamEventToTimeline(streamed, ev, "turn-1").timeline;
    }

    const persistedEvents: SessionEvent[] = [
      { type: "user_message", id: "u1", text: "看看训练", createdAt: "2026-12-08T12:00:00Z" },
      {
        type: "assistant_message",
        id: "a1",
        text: "我先查一下你最近的训练记录。",
        thinking: "先看训练数据",
        toolCalls: [{ id: "tc1", name: "xcpc", argumentsJson: '{"action":"get_training_dashboard"}' }],
        createdAt: "2026-12-08T12:00:01Z",
      },
      {
        type: "tool_result",
        toolCallId: "tc1",
        name: "xcpc",
        output: '{"solved":42}',
        blob: { sha256: "abc", ext: "png", mime: "image/png", relPath: "blobs/abc.png" },
        durationMs: 45,
        isError: false,
        createdAt: "2026-12-08T12:00:02Z",
      },
      {
        type: "assistant_message",
        id: "a2",
        text: "你最近完成了 42 道题。",
        thinking: "整理结论",
        toolCalls: [],
        createdAt: "2026-12-08T12:00:03Z",
      },
      {
        type: "usage",
        inputTokens: 1200,
        outputTokens: 186,
        durationMs: 450,
        createdAt: "2026-12-08T12:00:04Z",
      },
    ];

    const replayed = buildDisplayTimeline(persistedEvents, { abc: "data:image/png;base64,AAA" });

    expect(streamed.length).toBe(2);
    expect(replayed.length).toBe(2);
    const sAsst = streamed[1]!;
    const rAsst = replayed[1]!;
    expect(sAsst.kind).toBe("assistant");
    expect(rAsst.kind).toBe("assistant");
    if (sAsst.kind === "assistant" && rAsst.kind === "assistant") {
      const stripIds = (steps: typeof sAsst.steps) =>
        steps.map(({ thinking, thinkingActive, text, tools }) => ({
          thinking,
          thinkingActive,
          text,
          tools,
        }));
      expect(stripIds(sAsst.steps)).toEqual(stripIds(rAsst.steps));
      expect(sAsst.steps.length).toBe(2);
      expect(sAsst.steps[0]!.text).toBe("我先查一下你最近的训练记录。");
      expect(sAsst.steps[0]!.tools[0]!.imageDataUri).toBe("data:image/png;base64,AAA");
      expect(sAsst.steps[1]!.text).toBe("你最近完成了 42 道题。");
      expect(sAsst.inputTokens).toBe(1200);
      expect(sAsst.outputTokens).toBe(186);
      expect(rAsst.inputTokens).toBe(1200);
      expect(rAsst.outputTokens).toBe(186);
    }
  });

  test("resolves activeView snapshot across all v0.12 §2.2 views and keeps user bubbles raw", () => {
    const problemTitles = new Map([["a-plus-b", "A + B"]]);
    const contestTitles = new Map([["icpc-2026", "ICPC 2026"]]);

    // Studio problem & contest (with selected problem code) take priority over underlying space.
    expect(
      resolveActiveView({
        space: "training",
        studio: { target: "problem", id: "a-plus-b" },
        problemTitles,
      }),
    ).toEqual({
      kind: "studio:problem",
      id: "a-plus-b",
      path: "problems/a-plus-b/",
      title: "A + B",
    });

    expect(
      resolveActiveView({
        space: "authoring",
        studio: { target: "contest", id: "icpc-2026", label: "C" },
        contestTitles,
      }),
    ).toEqual({
      kind: "studio:contest",
      id: "icpc-2026",
      path: "contests/icpc-2026/",
      title: "ICPC 2026",
      problemCode: "C",
    });

    // Snippet & TRD studios and library selections.
    expect(
      resolveActiveView({
        space: "snippets",
        activeSnippetStudio: "dsu",
      }),
    ).toEqual({
      kind: "snippet",
      id: "dsu",
      path: "snippets/dsu/",
    });

    expect(
      resolveActiveView({
        space: "snippets",
        activeTrdStudio: "icpc-trd",
      }),
    ).toEqual({
      kind: "trd",
      id: "icpc-trd",
      path: "trds/icpc-trd/",
    });

    // Practice problem (with local dir & title) vs active VP in training space.
    expect(
      resolveActiveView({
        space: "training",
        vpInTraining: true,
        practice: { key: "cf-1000-a", relPath: "cf/1000A/", title: "Codehorses T-shirts" },
      }),
    ).toEqual({
      kind: "practice",
      id: "cf-1000-a",
      path: "@practice/cf/1000A/",
      title: "Codehorses T-shirts",
    });

    expect(
      resolveActiveView({
        space: "training",
        vpInTraining: true,
        activeVpSessionId: "vp-42",
        practice: { key: "cf-1000-a" },
      }),
    ).toEqual({
      kind: "vp",
      id: "vp-42",
    });

    // Note in notes space.
    expect(
      resolveActiveView({
        space: "notes",
        activeNoteId: "2026-12-09-dp",
      }),
    ).toEqual({
      kind: "note",
      id: "2026-12-09-dp",
      path: "notes/2026-12-09-dp.md",
    });

    // Board, VP (when training hidden), and Wiki in info space.
    expect(
      resolveActiveView({
        space: "info",
        infoSubTab: "board",
        boardOpenContestId: "icpc-shanghai-2025",
      }),
    ).toEqual({
      kind: "board",
      id: "icpc-shanghai-2025",
    });

    expect(
      resolveActiveView({
        space: "info",
        infoSubTab: "wiki",
        wikiRecent: ["oi-wiki:graph/scc.md"],
      }),
    ).toEqual({
      kind: "wiki",
      id: "oi-wiki:graph/scc.md",
    });

    // Unrelated spaces return undefined.
    expect(resolveActiveView({ space: "settings" })).toBeUndefined();

    // Persisted user_message with viewContext renders ONLY raw text in timeline.
    const replayed = buildDisplayTimeline(
      [
        {
          type: "user_message",
          id: "u-ctx",
          text: "检查一下这道题",
          viewContext: {
            kind: "studio:problem",
            id: "a-plus-b",
            path: "problems/a-plus-b/",
            title: "A + B",
          },
          createdAt: "2026-12-09T00:00:00Z",
        },
      ],
      {},
    );
    expect(replayed).toEqual([
      { kind: "user", id: "u-ctx", text: "检查一下这道题", imageUris: [] },
    ]);
  });

  test("resolveActiveView gates training by active tab and respects live wiki empty-tab state", () => {
    // Switching TrainingView away from `practice` hides stale practice and VP context.
    for (const tab of ["overview", "skills", "achievements"] as const) {
      expect(
        resolveActiveView({
          space: "training",
          trainingTab: tab,
          vpInTraining: true,
          activeVpSessionId: "vp-42",
          practice: { key: "cf:1000a", relPath: "cf/1000A/", title: "Codehorses T-shirts" },
        }),
      ).toBeUndefined();
    }

    // Practice tab returns selected problem even without floating bench relPath.
    expect(
      resolveActiveView({
        space: "training",
        trainingTab: "practice",
        practice: { key: "cf:1000a", title: "Codehorses T-shirts" },
      }),
    ).toEqual({
      kind: "practice",
      id: "cf:1000a",
      path: undefined,
      title: "Codehorses T-shirts",
    });

    // Live WikiView doc overrides wikiRecent, and explicit null (blank tab) returns undefined.
    expect(
      resolveActiveView({
        space: "info",
        infoSubTab: "wiki",
        activeWikiDocUid: "oi-wiki:ds/seg.md",
        wikiRecent: ["oi-wiki:graph/scc.md"],
      }),
    ).toEqual({
      kind: "wiki",
      id: "oi-wiki:ds/seg.md",
    });

    expect(
      resolveActiveView({
        space: "info",
        infoSubTab: "wiki",
        activeWikiDocUid: null,
        wikiRecent: ["oi-wiki:graph/scc.md"],
      }),
    ).toBeUndefined();
  });

  test("collectActiveView reads shared activeObjectStore across Notes, Training, and Wiki", () => {
    const prevSpace = space();
    const prevStudio = studio();
    const prevInfoSubTab = infoSubTab();
    const prevVpId = activeVpSessionId();
    const prevNoteId = activeNoteId();
    const prevTrainingTab = activeTrainingTab();
    const prevPracticeSel = activePracticeSelection();
    const prevWikiUid = activeWikiDocUid();
    const prevWikiFocus = wikiFocusTarget();
    const prevWikiRecent = wikiRecent();
    const prevBenchDetail = benchDetail();
    const prevBenchContext = benchContext();

    try {
      studio.set(undefined);
      activeVpSessionId.set(null);
      clearNoteOpenRequest();
      benchDetail.set(undefined);
      benchContext.set({ upsolve: false });

      // 1. Notes: activeNoteId works even after noteOpenRequest is cleared, and clears on close.
      space.set("notes");
      activeNoteId.set("2026-12-22-graph");
      expect(collectActiveView()).toEqual({
        kind: "note",
        id: "2026-12-22-graph",
        path: "notes/2026-12-22-graph.md",
      });
      activeNoteId.set(undefined);
      expect(collectActiveView()).toBeUndefined();

      // 2. Training Practice: selection works without bench, enriches relPath only when benchKey matches.
      space.set("training");
      activeTrainingTab.set("practice");
      activePracticeSelection.set({ key: "cf:1000a", title: "Codehorses T-shirts" });
      expect(collectActiveView()).toEqual({
        kind: "practice",
        id: "cf:1000a",
        path: undefined,
        title: "Codehorses T-shirts",
      });

      const makeBenchDetail = (logKey: string, relPath: string, title: string) => ({
        dir: `/tmp/${relPath}`,
        relPath,
        group: "cf",
        meta: {
          title,
          platform: "codeforces",
          problemKey: logKey,
          timeLimitMs: 2000,
          memoryLimitMb: 256,
          checker: "lcmp",
          elapsedSeconds: 0,
          createdAt: "",
          updatedAt: "",
        },
        sampleCount: 1,
        sourceFile: "main.cpp",
        hasMainCpp: true,
        mainCppCreated: false,
        hasStress: false,
        logKey,
        samples: [],
        hasBrute: false,
        hasGen: false,
        siblings: [],
      });

      // Matching bench enriches relPath (case-insensitive key match).
      benchDetail.set(makeBenchDetail("CF:1000A", "cf/1000A/", "Codehorses T-shirts"));
      expect(collectActiveView()).toEqual({
        kind: "practice",
        id: "cf:1000a",
        path: "@practice/cf/1000A/",
        title: "Codehorses T-shirts",
      });

      // Mismatched bench does NOT leak its relPath onto the selected PracticeTab entry.
      benchDetail.set(makeBenchDetail("cf:999b", "cf/999B/", "Reversing Encryption"));
      expect(collectActiveView()).toEqual({
        kind: "practice",
        id: "cf:1000a",
        path: undefined,
        title: "Codehorses T-shirts",
      });

      // Switching away from practice tab suppresses stale practice & bench context.
      activeTrainingTab.set("overview");
      expect(collectActiveView()).toBeUndefined();

      // 3. Wiki: jump target, navigation to another doc, and blank tab (null) vs wikiRecent.
      space.set("info");
      infoSubTab.set("wiki");
      wikiRecent.set(["oi-wiki:ds/seg.md"]);
      wikiFocusTarget.set({ docUid: "oi-wiki:ds/seg.md", seq: 1 });
      expect(collectActiveView()).toEqual({
        kind: "wiki",
        id: "oi-wiki:ds/seg.md",
      });

      // After WikiView consumes jump and user navigates to a second article:
      wikiFocusTarget.set(null);
      activeWikiDocUid.set("oi-wiki:ds/bit.md");
      expect(collectActiveView()).toEqual({
        kind: "wiki",
        id: "oi-wiki:ds/bit.md",
      });

      // Opening a blank tab or closing all tabs reports undefined instead of stale wikiRecent.
      activeWikiDocUid.set(null);
      expect(collectActiveView()).toBeUndefined();

      // 4. Full-screen studio retains precedence over live store selections.
      activeWikiDocUid.set("oi-wiki:ds/bit.md");
      studio.set({ target: "problem", id: "a-plus-b" });
      expect(collectActiveView()).toEqual({
        kind: "studio:problem",
        id: "a-plus-b",
        path: "problems/a-plus-b/",
        title: undefined,
      });
    } finally {
      space.set(prevSpace);
      studio.set(prevStudio);
      infoSubTab.set(prevInfoSubTab);
      activeVpSessionId.set(prevVpId);
      activeNoteId.set(prevNoteId);
      activeTrainingTab.set(prevTrainingTab);
      activePracticeSelection.set(prevPracticeSel);
      activeWikiDocUid.set(prevWikiUid);
      wikiFocusTarget.set(prevWikiFocus);
      wikiRecent.set(prevWikiRecent);
      benchDetail.set(prevBenchDetail);
      benchContext.set(prevBenchContext);
    }
  });
});

describe("Phase 12C AiCompanionPanel headless UI", () => {
  test("loads history session, fixes header title, supports slash keyboard selection & Enter submit, streams thumbnails, stops immediately, and zero-trace disables", async () => {
    const app = await open("./aiCompanionHarness.tsx", {
      width: 900,
      height: 760,
      platform: "linux",
    });

    await app.waitFor("id:ai-companion-panel");
    // Auto-loads the latest history session; header stays fixed as "AI 助手" (D3 / C10).
    await app.waitUntil(() => app.texts().includes("history:1"));
    expect(app.texts().some((line) => line.includes("旧题面检查已完成"))).toBe(true);
    expect(app.shows("id:ai-panel-delete-btn")).toBe(false);

    // Start a fresh session: empty state has no welcome skill chips (D4).
    await app.press("id:ai-panel-new-btn");
    await app.waitUntil(() => !app.texts().some((line) => line.includes("旧题面检查已完成")));
    expect(app.shows("id:ai-skill-chip-xcpc-problem-creator")).toBe(false);

    // Type `/` to open floating slash menu, then submit/Enter selects highlighted item without sending (A3 / A9).
    await app.type("id:ai-composer-input", "/xcpc");
    await app.waitFor("id:ai-slash-menu");
    await app.submit("id:ai-composer-input");
    // Selecting skill inserts `/xcpc-problem-creator ` instead of sending; now submit to send turn.
    await app.waitUntil(() => !app.shows("id:ai-slash-menu"));
    await app.submit("id:ai-composer-input");

    // Verifies pre-turn editor flush, silent activeView injection, thumbnail tool row pinned visible, and token stats.
    await app.waitFor("id:ai-tool-card-call-1");
    await app.waitFor("id:ai-tool-image-call-1");
    await app.waitUntil(() => app.texts().includes("flushed:1"));
    expect(app.texts().includes("view:studio:problem:problems/a-plus-b/")).toBe(true);
    expect(app.texts().some((line) => line.includes("<current_view"))).toBe(false);
    expect(app.texts().some((line) => line.includes("输入 1.2k"))).toBe(true);
    expect(app.texts().some((line) => line.includes("输出 186"))).toBe(true);

    // Verify 0ms Stop button cancels an in-flight turn immediately (B5).
    await app.type("id:ai-composer-input", "HANG");
    await app.press("id:ai-send-stop-btn");
    await app.waitUntil(() => app.texts().some((line) => line.includes("正在")));
    await app.press("id:ai-send-stop-btn");
    await app.waitUntil(() => app.texts().includes("cancelled:1"));

    // Toggling global aiEnabled off immediately unmounts the entire panel (zero-trace).
    await app.press("id:harness-toggle-enabled");
    await app.waitUntil(() => !app.shows("id:ai-companion-panel"));
  });

  test("ignores out-of-order loadSession responses after faster session switch or New Session", async () => {
    const app = await open("./aiCompanionRaceHarness.tsx", {
      width: 900,
      height: 760,
      platform: "linux",
      storage: { scenario: "session-race" },
    });

    await app.waitFor("id:ai-companion-panel");
    // Initial auto-load starts loading sess-a (held open). Open history and switch to sess-b.
    await app.press("id:ai-panel-history-btn");
    await app.waitUntil(() => app.texts().includes("Session B"));
    await app.press("Session B");

    // Resolve sess-b first, then resolve stale sess-a: sess-a must NOT overwrite sess-b.
    await app.press("id:race-resolve-b");
    await app.waitUntil(() => app.texts().some((line) => line.includes("FRESH_FROM_B")));
    await app.press("id:race-resolve-a");
    await new Promise((r) => setTimeout(r, 40));
    expect(app.texts().some((line) => line.includes("FRESH_FROM_B"))).toBe(true);
    expect(app.texts().some((line) => line.includes("STALE_FROM_A"))).toBe(false);

    // Clicking New Session while a load is in flight also prevents stale overwrite.
    await app.press("id:ai-panel-history-btn");
    await app.waitUntil(() => app.texts().includes("Session A"));
    await app.press("Session A");
    await app.press("id:ai-panel-new-btn");
    await app.press("id:race-resolve-a");
    await new Promise((r) => setTimeout(r, 40));
    expect(app.texts().some((line) => line.includes("STALE_FROM_A"))).toBe(false);
  });

  test("discards stale workspace refresh and clears state synchronously on workspaceVersion change", async () => {
    const app = await open("./aiCompanionRaceHarness.tsx", {
      width: 900,
      height: 760,
      platform: "linux",
      storage: { scenario: "workspace-race" },
    });

    await app.waitFor("id:ai-companion-panel");
    await app.waitUntil(() => app.texts().includes("refreshes:1"));

    // Switch workspace while initial refresh is still pending, then resolve stale refresh.
    await app.press("id:race-bump-ws");
    await app.waitUntil(() => app.texts().includes("refreshes:2"));
    await app.press("id:race-resolve-stale-refresh");
    await new Promise((r) => setTimeout(r, 40));

    // New workspace session loaded; old workspace session must not leak into history.
    expect(app.texts().some((line) => line.includes("Reply from sess-a"))).toBe(true);
    expect(app.texts().some((line) => line.includes("OLD_WORKSPACE_SESSION"))).toBe(false);
  });

  test("surfaces refresh failure via ErrorDisplay and recovers via outline Retry button", async () => {
    const app = await open("./aiCompanionRaceHarness.tsx", {
      width: 900,
      height: 760,
      platform: "linux",
      storage: { scenario: "refresh-error" },
    });

    await app.waitFor("id:ai-panel-refresh-error");
    expect(app.shows("id:ai-panel-refresh-retry")).toBe(true);

    // Heal backend and press Retry -> error clears and latest session loads.
    await app.press("id:race-heal-refresh");
    await app.press("id:ai-panel-refresh-retry");
    await app.waitUntil(() => !app.shows("id:ai-panel-refresh-error"));
    await app.waitUntil(() => app.texts().some((line) => line.includes("Reply from sess-a")));
  });

  test("debounces @ file completion queries by 100ms and ignores stale late responses", async () => {
    const app = await open("./aiCompanionRaceHarness.tsx", {
      width: 900,
      height: 760,
      platform: "linux",
      storage: { scenario: "at-debounce" },
    });

    await app.waitFor("id:ai-composer-input");
    // Rapid keystrokes within 100ms should debounce to only the final query ("slow", not "", "s", "sl", "slo").
    await app.type("id:ai-composer-input", "@slow");
    await new Promise((r) => setTimeout(r, 160));
    expect(app.texts()).toContain("queries:slow");

    // Change query while `slow` is still in flight, then resolve `slow` late.
    await app.type("id:ai-composer-input", " @fast");
    await new Promise((r) => setTimeout(r, 160));
    await app.waitUntil(() => app.texts().includes("queries:slow,fast"));
    await app.press("id:race-resolve-slow-files");
    await new Promise((r) => setTimeout(r, 40));
    expect(app.texts().some((line) => line.includes("stale-slow"))).toBe(false);
    expect(app.texts().some((line) => line.includes("problems/fast/"))).toBe(true);
  });
});

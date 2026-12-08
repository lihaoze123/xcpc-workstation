import { describe, expect, open, test } from "nsh/test";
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

    expect(modelSupportsReasoning({ id: "gpt-4o", name: "gpt-4o", vision: true, reasoning_effort: "default" })).toBe(false);
    expect(modelSupportsReasoning({ id: "o3-mini", name: "o3-mini", vision: false, reasoning_effort: "default" })).toBe(true);
    expect(modelSupportsReasoning({ id: "deepseek-reasoner", name: "R1", vision: false, reasoning_effort: "default" })).toBe(true);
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
      { type: "thinking_delta", session_id: "s1", delta: "先看训练数据" },
      { type: "text_delta", session_id: "s1", delta: "我先查一下你最近的训练记录。" },
      { type: "tool_call_start", session_id: "s1", id: "tc1", name: "xcpc" },
      { type: "tool_exec_start", session_id: "s1", id: "tc1", name: "xcpc", args_json: '{"action":"get_training_dashboard"}' },
      {
        type: "tool_exec_finish",
        session_id: "s1",
        id: "tc1",
        name: "xcpc",
        ok: true,
        output_text: '{"solved":42}',
        duration_ms: 45,
        image_data_uri: "data:image/png;base64,AAA",
      },
      // Step 2 after tool finishes
      { type: "thinking_delta", session_id: "s1", delta: "整理结论" },
      { type: "text_delta", session_id: "s1", delta: "你最近完成了 42 道题。" },
      {
        type: "turn_complete",
        session_id: "s1",
        steps_executed: 2,
        paused_at_step_limit: false,
        cancelled: false,
        duration_ms: 450,
        input_tokens: 1200,
        output_tokens: 186,
      },
    ];

    let streamed: TimelineEntry[] = [{ kind: "user", id: "u1", text: "看看训练", imageUris: [] }];
    for (const ev of streamEvents) {
      streamed = applyStreamEventToTimeline(streamed, ev, "turn-1").timeline;
    }

    const persistedEvents: SessionEvent[] = [
      { type: "user_message", id: "u1", text: "看看训练", created_at: "2026-12-08T12:00:00Z" },
      {
        type: "assistant_message",
        id: "a1",
        text: "我先查一下你最近的训练记录。",
        thinking: "先看训练数据",
        tool_calls: [{ id: "tc1", name: "xcpc", arguments_json: '{"action":"get_training_dashboard"}' }],
        created_at: "2026-12-08T12:00:01Z",
      },
      {
        type: "tool_result",
        tool_call_id: "tc1",
        name: "xcpc",
        output: '{"solved":42}',
        blob: { sha256: "abc", ext: "png", mime: "image/png", rel_path: "blobs/abc.png" },
        duration_ms: 45,
        is_error: false,
        created_at: "2026-12-08T12:00:02Z",
      },
      {
        type: "assistant_message",
        id: "a2",
        text: "你最近完成了 42 道题。",
        thinking: "整理结论",
        tool_calls: [],
        created_at: "2026-12-08T12:00:03Z",
      },
      {
        type: "usage",
        input_tokens: 1200,
        output_tokens: 186,
        duration_ms: 450,
        created_at: "2026-12-08T12:00:04Z",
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

    // Verifies pre-turn editor flush, thumbnail tool row pinned visible even when process collapsed, and token stats.
    await app.waitFor("id:ai-tool-card-call-1");
    await app.waitFor("id:ai-tool-image-call-1");
    await app.waitUntil(() => app.texts().includes("flushed:1"));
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
});

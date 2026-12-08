import { describe, expect, open, test } from "nsh/test";
import {
  applyAtCompletion,
  buildDisplayTimeline,
  compactToolPreview,
  extractAtQuery,
  extractSlashQuery,
  formatDurationMs,
  formatTokenCount,
  formatToolDisplay,
  type SessionEvent,
} from "./companionTypes";

describe("Phase 12C AI companion pure helpers", () => {
  test("formats tokens and durations compactly", () => {
    expect(formatTokenCount(186)).toBe("186");
    expect(formatTokenCount(1200)).toBe("1.2k");
    expect(formatDurationMs(38)).toBe("38ms");
    expect(formatDurationMs(1500)).toBe("1.5s");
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

  test("buildDisplayTimeline pairs tool calls, tool results, image blobs, and usage", () => {
    const events: SessionEvent[] = [
      {
        type: "user_message",
        id: "u1",
        text: "检查 A 题版面",
        created_at: "2026-12-08T12:00:00Z",
      },
      {
        type: "assistant_message",
        id: "a1",
        text: "",
        thinking: "先渲染第 1 页",
        tool_calls: [{ id: "tc1", name: "xcpc", arguments_json: '{"action":"render_page_png"}' }],
        created_at: "2026-12-08T12:00:01Z",
      },
      {
        type: "tool_result",
        tool_call_id: "tc1",
        name: "xcpc",
        output: "page 1 rendered",
        blob: { sha256: "abc", ext: "png", mime: "image/png", rel_path: "blobs/abc.png" },
        duration_ms: 42,
        is_error: false,
        created_at: "2026-12-08T12:00:02Z",
      },
      {
        type: "usage",
        input_tokens: 1200,
        output_tokens: 186,
        duration_ms: 450,
        created_at: "2026-12-08T12:00:03Z",
      },
    ];
    const timeline = buildDisplayTimeline(events, { abc: "data:image/png;base64,AAA" });
    expect(timeline.length).toBe(2);
    const assistant = timeline[1]!;
    expect(assistant.kind).toBe("assistant");
    if (assistant.kind === "assistant") {
      expect(assistant.tools.length).toBe(1);
      expect(assistant.tools[0]!.imageDataUri).toBe("data:image/png;base64,AAA");
      expect(assistant.inputTokens).toBe(1200);
      expect(assistant.outputTokens).toBe(186);
    }
  });
});

describe("Phase 12C AiCompanionPanel headless UI", () => {
  test("loads history session via summary, streams compact tool rows + render_page_png thumbnail, stops in-flight turns immediately, and supports zero-trace disable", async () => {
    const app = await open("./aiCompanionHarness.tsx", {
      width: 900,
      height: 760,
      platform: "linux",
    });

    await app.waitFor("id:ai-companion-panel");
    // Auto-loads the latest history session using `record.summary` (regression guard for Issue #5).
    await app.waitUntil(() => app.texts().includes("history:1"));
    expect(app.texts().some((line) => line.includes("历史会话标题"))).toBe(true);
    expect(app.texts().some((line) => line.includes("旧题面检查已完成"))).toBe(true);

    // Start a fresh session so welcome skill chips appear.
    await app.press("id:ai-panel-new-btn");
    await app.waitFor("id:ai-skill-chip-xcpc-problem-creator");

    // Click skill chip to populate composer, then press Send.
    await app.press("id:ai-skill-chip-xcpc-problem-creator");
    await app.press("id:ai-send-stop-btn");

    // Verifies pre-turn editor flush, compact tool row, inline render_page_png thumbnail, and token stats.
    await app.waitFor("id:ai-tool-card-call-1");
    await app.waitFor("id:ai-tool-image-call-1");
    await app.waitUntil(() => app.texts().includes("flushed:1"));
    expect(app.texts().some((line) => line.includes("输入 1.2k"))).toBe(true);
    expect(app.texts().some((line) => line.includes("输出 186"))).toBe(true);

    // Verify 0ms Stop button cancels an in-flight turn immediately.
    await app.type("id:ai-composer-input", "HANG");
    await app.press("id:ai-send-stop-btn");
    await app.waitFor("id:ai-tool-card-call-hang");
    await app.press("id:ai-send-stop-btn");
    await app.waitUntil(() => app.texts().includes("cancelled:1"));

    // Toggling global aiEnabled off immediately unmounts the entire panel (zero-trace).
    await app.press("id:harness-toggle-enabled");
    await app.waitUntil(() => !app.shows("id:ai-companion-panel"));
  });
});

// Headless test harness for `aiCompanion.test.tsx` (Phase 12C AI Companion Panel).

import { mount, signal, Text, View } from "nsh";
import { languagePref } from "../i18n";
import { ToastHost } from "../Toast";
import { FONT_SIZE, SPACE } from "../tokens";
import { AiCompanionPanel } from "./AiCompanionPanel";
import type { ActiveViewSnapshot } from "./activeView";
import type { AiCompanionBridge, DesktopAgentEvent, StartTurnPayload } from "./companionTypes";
import { FALLBACK_PRESETS, type AiSettingsSnapshot } from "./types";

languagePref.set("zh-CN");

// 1x1 transparent PNG data URI for render_page_png thumbnail verification.
const TINY_PNG_URI =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

function makeSnapshot(hasModels: boolean): AiSettingsSnapshot {
  return {
    config: {
      default_provider: hasModels ? "openai" : undefined,
      default_model: hasModels ? "gpt-5" : undefined,
      max_tool_steps: 25,
      providers: hasModels
        ? [
            {
              id: "openai",
              name: "OpenAI",
              protocol: "responses",
              base_url: "https://api.openai.com/v1",
              models: [
                { id: "gpt-5", name: "GPT-5", vision: true, reasoning_effort: "medium" },
              ],
            },
          ]
        : [],
    },
    configPath: "/tmp/ai.toml",
    credentials: {},
    fallbackCredentialsPath: "/tmp/credentials.json",
    usingFallbackCredentials: false,
    presets: [...FALLBACK_PRESETS],
  };
}

export default function AiCompanionHarness() {
  const enabled = signal(true);
  const open = signal(true);
  const hasModels = signal(true);
  const openedSettings = signal(0);
  const flushedCount = signal(0);
  const compactedCount = signal(0);
  const cancelledCount = signal(0);
  const loadedHistoryCount = signal(0);
  const lastActiveViewTag = signal("none");
  const mockActiveView: ActiveViewSnapshot = {
    kind: "studio:problem",
    id: "a-plus-b",
    path: "problems/a-plus-b/",
    title: "A + B",
  };

  let eventQueue: (string | null)[] = [];
  let holdStream = false;
  let pendingResolve: ((v: string | null) => void) | undefined;

  const bridge: AiCompanionBridge = {
    async getSettings() {
      return { ok: true, reportJson: JSON.stringify(makeSnapshot(hasModels())) };
    },
    async listSessions() {
      return {
        ok: true,
        reportJson: JSON.stringify([
          {
            session_id: "sess-history",
            bucket_id: "b1",
            title: "历史会话标题",
            created_at: "2026-12-08T10:00:00Z",
            updated_at: "2026-12-08T10:05:00Z",
            message_count: 2,
            provider_id: "openai",
            model_id: "gpt-5",
          },
        ]),
      };
    },
    async createSession(providerId?: string, modelId?: string) {
      return {
        ok: true,
        reportJson: JSON.stringify({
          session_id: "sess-1",
          bucket_id: "b1",
          title: "",
          created_at: "2026-12-08T12:00:00Z",
          updated_at: "2026-12-08T12:00:00Z",
          message_count: 0,
          provider_id: providerId,
          model_id: modelId,
        }),
      };
    },
    async loadSession(sessionId: string) {
      if (sessionId === "sess-history") {
        loadedHistoryCount.set(loadedHistoryCount() + 1);
        return {
          ok: true,
          reportJson: JSON.stringify({
            record: {
              summary: {
                session_id: "sess-history",
                bucket_id: "b1",
                title: "历史会话标题",
                created_at: "2026-12-08T10:00:00Z",
                updated_at: "2026-12-08T10:05:00Z",
                message_count: 2,
              },
              events: [
                {
                  type: "user_message",
                  id: "u-old",
                  text: "帮我检查旧题面",
                  created_at: "2026-12-08T10:00:00Z",
                },
                {
                  type: "assistant_message",
                  id: "a-old",
                  text: "旧题面检查已完成。",
                  created_at: "2026-12-08T10:01:00Z",
                },
              ],
            },
            blobs: {},
          }),
        };
      }
      return { ok: false, code: "not_found", error: "not found" };
    },
    async deleteSession() {
      return { ok: true, reportJson: JSON.stringify({ deleted: true }) };
    },
    async listSkills() {
      return {
        ok: true,
        reportJson: JSON.stringify([
          {
            name: "xcpc-problem-creator",
            description: "Author and verify XCPC problems",
            tier: "builtin",
          },
          {
            name: "xcpc-training-review",
            description: "Review VP and training progress",
            tier: "builtin",
          },
        ]),
      };
    },
    async listFiles(query: string) {
      const files = ["problems/a-plus-b/statement.md", "contests/round-1/contest.toml"];
      const matched = files.filter((f) => f.includes(query));
      return { ok: true, reportJson: JSON.stringify(matched) };
    },
    async startTurn(payloadJson: string) {
      const payload = JSON.parse(payloadJson) as StartTurnPayload;
      lastActiveViewTag.set(
        payload.activeView
          ? `${payload.activeView.kind}:${payload.activeView.path ?? payload.activeView.id ?? ""}`
          : "none",
      );
      if (payload.userText?.includes("HANG")) {
        holdStream = true;
        eventQueue = [
          JSON.stringify({
            type: "tool_exec_start",
            session_id: "sess-1",
            id: "call-hang",
            name: "xcpc",
            args_json: '{"action":"build_package","arguments":{"id":"a-plus-b"}}',
          }),
        ];
        return { ok: true, reportJson: JSON.stringify({ started: true, sessionId: "sess-1" }) };
      }
      holdStream = false;
      const events: DesktopAgentEvent[] = [
        { type: "thinking_delta", session_id: "sess-1", delta: "Checking page layout..." },
        {
          type: "tool_exec_start",
          session_id: "sess-1",
          id: "call-0",
          name: "xcpc",
          args_json: '{"action":"write_problem","arguments":{"id":"a-plus-b"}}',
        },
        {
          type: "tool_exec_finish",
          session_id: "sess-1",
          id: "call-0",
          name: "xcpc",
          ok: true,
          output_text: "ok",
          duration_ms: 12,
        },
        {
          type: "tool_exec_start",
          session_id: "sess-1",
          id: "call-1",
          name: "xcpc",
          args_json: '{"action":"render_page_png","arguments":{"page":1}}',
        },
        {
          type: "tool_exec_finish",
          session_id: "sess-1",
          id: "call-1",
          name: "xcpc",
          ok: true,
          output_text: "Rendered page 1 (2 pages total, 0 errors)",
          duration_ms: 38,
          image_data_uri: TINY_PNG_URI,
        },
        {
          type: "text_delta",
          session_id: "sess-1",
          delta: "第 1 页排版正常，公式 $a + b$ 未溢出版心。",
        },
        {
          type: "turn_complete",
          session_id: "sess-1",
          steps_executed: 2,
          paused_at_step_limit: false,
          cancelled: false,
          duration_ms: 420,
          input_tokens: 1200,
          output_tokens: 186,
        },
      ];
      eventQueue = [...events.map((e) => JSON.stringify(e)), null];
      return { ok: true, reportJson: JSON.stringify({ started: true, sessionId: "sess-1" }) };
    },
    async nextEvent() {
      if (eventQueue.length > 0) {
        return eventQueue.shift() ?? null;
      }
      if (holdStream) {
        return await new Promise<string | null>((resolve) => {
          pendingResolve = resolve;
        });
      }
      return null;
    },
    cancelTurn() {
      cancelledCount.set(cancelledCount() + 1);
      holdStream = false;
      eventQueue = [null];
      if (pendingResolve) {
        const fn = pendingResolve;
        pendingResolve = undefined;
        fn(null);
      }
    },
    async compactSession() {
      compactedCount.set(compactedCount() + 1);
      return {
        ok: true,
        reportJson: JSON.stringify({
          summary: "Compacted summary of previous turns",
          createdAt: "2026-12-08T12:05:00Z",
        }),
      };
    },
    async pickImage() {
      return { ok: true, reportJson: JSON.stringify({ cancelled: true }) };
    },
    flushEditors() {
      flushedCount.set(flushedCount() + 1);
    },
    openAiSettings() {
      openedSettings.set(openedSettings() + 1);
    },
    getActiveView() {
      return mockActiveView;
    },
  };

  return (
    <View style={{ flex: 1, flexDirection: "row" }} class="bg-background">
      <View style={{ flex: 1, padding: SPACE[12], gap: SPACE[8] }}>
        <View style={{ flexDirection: "row", gap: SPACE[8] }}>
          <View
            testID="harness-toggle-enabled"
            onPress={() => enabled.set(!enabled())}
            style={{ width: 12, height: 12 }}
          />
          <View
            testID="harness-toggle-models"
            onPress={() => hasModels.set(!hasModels())}
            style={{ width: 12, height: 12 }}
          />
          <Text testID="harness-flushed" style={{ fontSize: FONT_SIZE.micro }}>
            {`flushed:${flushedCount()}`}
          </Text>
          <Text testID="harness-settings" style={{ fontSize: FONT_SIZE.micro }}>
            {`settings:${openedSettings()}`}
          </Text>
          <Text testID="harness-compacted" style={{ fontSize: FONT_SIZE.micro }}>
            {`compacted:${compactedCount()}`}
          </Text>
          <Text testID="harness-cancelled" style={{ fontSize: FONT_SIZE.micro }}>
            {`cancelled:${cancelledCount()}`}
          </Text>
          <Text testID="harness-history" style={{ fontSize: FONT_SIZE.micro }}>
            {`history:${loadedHistoryCount()}`}
          </Text>
          <Text testID="harness-active-view" style={{ fontSize: FONT_SIZE.micro }}>
            {`view:${lastActiveViewTag()}`}
          </Text>
        </View>
      </View>
      <AiCompanionPanel
        bridge={bridge}
        enabled={() => enabled()}
        open={() => open()}
        onClose={() => open.set(false)}
      />
      <ToastHost />
    </View>
  );
}

mount(() => <AiCompanionHarness />);

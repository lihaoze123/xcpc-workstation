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
      defaultProvider: hasModels ? "openai" : undefined,
      defaultModel: hasModels ? "gpt-5" : undefined,
      maxToolSteps: 25,
      providers: hasModels
        ? [
            {
              id: "openai",
              name: "OpenAI",
              protocol: "responses",
              baseUrl: "https://api.openai.com/v1",
              models: [
                { id: "gpt-5", name: "GPT-5", vision: true, reasoningEffort: "medium" },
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

  let eventQueue: (DesktopAgentEvent | null)[] = [];
  let holdStream = false;
  let pendingResolve: ((v: DesktopAgentEvent | null) => void) | undefined;

  const bridge: AiCompanionBridge = {
    async getSettings() {
      return { ok: true, snapshot: makeSnapshot(hasModels()) };
    },
    async listSessions() {
      return {
        ok: true,
        sessions: [
          {
            sessionId: "sess-history",
            bucketId: "b1",
            title: "历史会话标题",
            createdAt: "2026-12-08T10:00:00Z",
            updatedAt: "2026-12-08T10:05:00Z",
            messageCount: 2,
            providerId: "openai",
            modelId: "gpt-5",
          },
        ],
      };
    },
    async createSession(providerId?: string, modelId?: string) {
      return {
        ok: true,
        session: {
          sessionId: "sess-1",
          bucketId: "b1",
          title: "",
          createdAt: "2026-12-08T12:00:00Z",
          updatedAt: "2026-12-08T12:00:00Z",
          messageCount: 0,
          providerId,
          modelId,
        },
      };
    },
    async loadSession(sessionId: string) {
      if (sessionId === "sess-history") {
        loadedHistoryCount.set(loadedHistoryCount() + 1);
        return {
          ok: true,
          data: {
            record: {
              summary: {
                sessionId: "sess-history",
                bucketId: "b1",
                title: "历史会话标题",
                createdAt: "2026-12-08T10:00:00Z",
                updatedAt: "2026-12-08T10:05:00Z",
                messageCount: 2,
              },
              events: [
                {
                  type: "user_message",
                  id: "u-old",
                  text: "帮我检查旧题面",
                  createdAt: "2026-12-08T10:00:00Z",
                },
                {
                  type: "assistant_message",
                  id: "a-old",
                  text: "旧题面检查已完成。",
                  createdAt: "2026-12-08T10:01:00Z",
                },
              ],
            },
            blobs: {},
          },
        };
      }
      return { ok: false, code: "not_found", error: "not found" };
    },
    async deleteSession() {
      return { ok: true, deleted: true };
    },
    async listSkills() {
      return {
        ok: true,
        skills: [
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
        ],
      };
    },
    async listFiles(query: string) {
      const files = ["problems/a-plus-b/statement.md", "contests/round-1/contest.toml"];
      const matched = files.filter((f) => f.includes(query));
      return { ok: true, files: matched };
    },
    async startTurn(payload: StartTurnPayload) {
      lastActiveViewTag.set(
        payload.activeView
          ? `${payload.activeView.kind}:${payload.activeView.path ?? payload.activeView.id ?? ""}`
          : "none",
      );
      if (payload.userText?.includes("HANG")) {
        holdStream = true;
        eventQueue = [
          {
            type: "tool_exec_start",
            sessionId: "sess-1",
            id: "call-hang",
            name: "xcpc",
            argsJson: '{"action":"build_package","arguments":{"id":"a-plus-b"}}',
          },
        ];
        return { ok: true, sessionId: "sess-1" };
      }
      holdStream = false;
      const events: DesktopAgentEvent[] = [
        { type: "thinking_delta", sessionId: "sess-1", delta: "Checking page layout..." },
        {
          type: "tool_exec_start",
          sessionId: "sess-1",
          id: "call-0",
          name: "xcpc",
          argsJson: '{"action":"write_problem","arguments":{"id":"a-plus-b"}}',
        },
        {
          type: "tool_exec_finish",
          sessionId: "sess-1",
          id: "call-0",
          name: "xcpc",
          ok: true,
          outputText: "ok",
          durationMs: 12,
        },
        {
          type: "tool_exec_start",
          sessionId: "sess-1",
          id: "call-1",
          name: "xcpc",
          argsJson: '{"action":"render_page_png","arguments":{"page":1}}',
        },
        {
          type: "tool_exec_finish",
          sessionId: "sess-1",
          id: "call-1",
          name: "xcpc",
          ok: true,
          outputText: "Rendered page 1 (2 pages total, 0 errors)",
          durationMs: 38,
          imageDataUri: TINY_PNG_URI,
        },
        {
          type: "text_delta",
          sessionId: "sess-1",
          delta: "第 1 页排版正常，公式 $a + b$ 未溢出版心。",
        },
        {
          type: "turn_complete",
          sessionId: "sess-1",
          stepsExecuted: 2,
          pausedAtStepLimit: false,
          cancelled: false,
          durationMs: 420,
          inputTokens: 1200,
          outputTokens: 186,
        },
      ];
      eventQueue = [...events, null];
      return { ok: true, sessionId: "sess-1" };
    },
    async nextEvent() {
      if (eventQueue.length > 0) {
        return eventQueue.shift() ?? null;
      }
      if (holdStream) {
        return await new Promise<DesktopAgentEvent | null>((resolve) => {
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
        summary: "Compacted summary of previous turns",
        createdAt: "2026-12-08T12:05:00Z",
      };
    },
    async pickImage() {
      return { ok: true, cancelled: true };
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

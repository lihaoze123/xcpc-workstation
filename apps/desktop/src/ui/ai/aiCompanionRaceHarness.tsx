// Headless concurrency race harness for `AiCompanionPanel` sequence/workspace/debounce guards.

import { mount, signal, Storage, Text, View } from "nsh";
import { languagePref } from "../i18n";
import "../theme";
import { ToastHost } from "../Toast";
import { FONT_SIZE, SPACE } from "../tokens";
import { workspaceVersion } from "../store/workspace";
import { AiCompanionPanel } from "./AiCompanionPanel";
import type { AiCompanionBridge, DesktopAgentEvent } from "./companionTypes";
import { FALLBACK_PRESETS, type AiSettingsSnapshot } from "./types";

languagePref.set("zh-CN");

function makeSnapshot(): AiSettingsSnapshot {
  return {
    config: {
      defaultProvider: "openai",
      defaultModel: "gpt-5",
      maxToolSteps: 25,
      providers: [
        {
          id: "openai",
          name: "OpenAI",
          protocol: "responses",
          baseUrl: "https://api.openai.com/v1",
          models: [{ id: "gpt-5", name: "GPT-5", vision: true, reasoningEffort: "medium" }],
        },
      ],
    },
    configPath: "/tmp/ai.toml",
    credentials: {},
    fallbackCredentialsPath: "/tmp/credentials.json",
    usingFallbackCredentials: false,
    presets: [...FALLBACK_PRESETS],
  };
}

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (err: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeLoadedSession(sessionId: string, title: string, assistantText: string) {
  return {
    ok: true as const,
    data: {
      record: {
        summary: {
          sessionId,
          bucketId: "b1",
          title,
          createdAt: "2026-12-08T10:00:00Z",
          updatedAt: "2026-12-08T10:05:00Z",
          messageCount: 2,
        },
        events: [
          {
            type: "user_message" as const,
            id: `u-${sessionId}`,
            text: `Question for ${sessionId}`,
            createdAt: "2026-12-08T10:00:00Z",
          },
          {
            type: "assistant_message" as const,
            id: `a-${sessionId}`,
            text: assistantText,
            createdAt: "2026-12-08T10:01:00Z",
          },
        ],
      },
      blobs: {},
    },
  };
}

export default function AiCompanionRaceHarness() {
  const scenario = signal<string | null>(null);
  const open = signal(true);
  const listFileQueries = signal<string[]>([]);
  const cancelCount = signal(0);
  const refreshCalls = signal(0);

  let loadA: Deferred<ReturnType<typeof makeLoadedSession>> | undefined;
  let loadB: Deferred<ReturnType<typeof makeLoadedSession>> | undefined;
  let refreshDeferred: Deferred<{ ok: boolean; sessions: unknown[] }> | undefined;
  let compactDeferred: Deferred<{ ok: boolean; summary?: string; createdAt?: string }> | undefined;
  let listFilesDeferred: Deferred<{ ok: boolean; files: string[] }> | undefined;
  let failRefreshOnce = false;

  void Storage.getItem("scenario").then((s) => {
    const resolved = s ?? "session-race";
    failRefreshOnce = resolved === "refresh-error";
    scenario.set(resolved);
  });

  const bridge: AiCompanionBridge = {
    async getSettings() {
      refreshCalls.set(refreshCalls() + 1);
      if (failRefreshOnce) {
        return { ok: false, code: "storage_error", error: "settings unavailable" };
      }
      return { ok: true, snapshot: makeSnapshot() };
    },
    async listSessions() {
      if (scenario() === "workspace-race" && refreshCalls() <= 1) {
        refreshDeferred = deferred();
        const res = await refreshDeferred.promise;
        return res as Awaited<ReturnType<AiCompanionBridge["listSessions"]>>;
      }
      return {
        ok: true,
        sessions: [
          {
            sessionId: "sess-a",
            bucketId: "b1",
            title: "Session A",
            createdAt: "2026-12-08T10:00:00Z",
            updatedAt: "2026-12-08T10:05:00Z",
            messageCount: 2,
          },
          {
            sessionId: "sess-b",
            bucketId: "b1",
            title: "Session B",
            createdAt: "2026-12-08T09:00:00Z",
            updatedAt: "2026-12-08T09:05:00Z",
            messageCount: 2,
          },
        ],
      };
    },
    async createSession(providerId?: string, modelId?: string) {
      return {
        ok: true,
        session: {
          sessionId: "sess-new",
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
      if (scenario() === "session-race") {
        if (sessionId === "sess-a") {
          loadA = deferred();
          return await loadA.promise;
        }
        if (sessionId === "sess-b") {
          loadB = deferred();
          return await loadB.promise;
        }
      }
      return makeLoadedSession(sessionId, sessionId, `Reply from ${sessionId}`);
    },
    async deleteSession() {
      return { ok: true, deleted: true };
    },
    async listSkills() {
      return { ok: true, skills: [] };
    },
    async listFiles(query: string) {
      listFileQueries.set([...listFileQueries(), query]);
      if (scenario() === "at-debounce" && query === "slow") {
        listFilesDeferred = deferred();
        return await listFilesDeferred.promise;
      }
      return { ok: true, files: [`problems/${query}/statement.md`] };
    },
    async startTurn() {
      return { ok: true, sessionId: "sess-a" };
    },
    async nextEvent(): Promise<DesktopAgentEvent | null> {
      return null;
    },
    cancelTurn() {
      cancelCount.set(cancelCount() + 1);
    },
    async compactSession() {
      if (scenario() === "compact-race") {
        compactDeferred = deferred();
        return await compactDeferred.promise;
      }
      return { ok: true, summary: "Compact done", createdAt: "2026-12-08T12:00:00Z" };
    },
    async pickImage() {
      return { ok: true, cancelled: true };
    },
  };

  return (
    <View style={{ flex: 1, flexDirection: "row" }} class="bg-background">
      <View style={{ flex: 1, padding: SPACE[8], gap: SPACE[8] }}>
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[8] }}>
          <View
            testID="race-resolve-a"
            onPress={() => loadA?.resolve(makeLoadedSession("sess-a", "Session A", "STALE_FROM_A"))}
            style={{ width: 12, height: 12 }}
          />
          <View
            testID="race-resolve-b"
            onPress={() => loadB?.resolve(makeLoadedSession("sess-b", "Session B", "FRESH_FROM_B"))}
            style={{ width: 12, height: 12 }}
          />
          <View
            testID="race-bump-ws"
            onPress={() => workspaceVersion.set(workspaceVersion() + 1)}
            style={{ width: 12, height: 12 }}
          />
          <View
            testID="race-toggle-open"
            onPress={() => open.set(!open())}
            style={{ width: 12, height: 12 }}
          />
          <View
            testID="race-resolve-stale-refresh"
            onPress={() =>
              refreshDeferred?.resolve({
                ok: true,
                sessions: [
                  {
                    sessionId: "sess-old-ws",
                    bucketId: "old",
                    title: "OLD_WORKSPACE_SESSION",
                    createdAt: "2026-12-08T08:00:00Z",
                    updatedAt: "2026-12-08T08:05:00Z",
                    messageCount: 1,
                  },
                ],
              })
            }
            style={{ width: 12, height: 12 }}
          />
          <View
            testID="race-heal-refresh"
            onPress={() => {
              failRefreshOnce = false;
            }}
            style={{ width: 12, height: 12 }}
          />
          <View
            testID="race-resolve-compact"
            onPress={() => compactDeferred?.resolve({ ok: true, summary: "STALE_COMPACT_SUMMARY" })}
            style={{ width: 12, height: 12 }}
          />
          <View
            testID="race-resolve-slow-files"
            onPress={() => listFilesDeferred?.resolve({ ok: true, files: ["problems/stale-slow/statement.md"] })}
            style={{ width: 12, height: 12 }}
          />
        </View>
        <Text testID="race-file-queries" style={{ fontSize: FONT_SIZE.micro }}>
          {`queries:${listFileQueries().join(",")}`}
        </Text>
        <Text testID="race-refresh-calls" style={{ fontSize: FONT_SIZE.micro }}>
          {`refreshes:${refreshCalls()}`}
        </Text>
        <Text testID="race-cancel-count" style={{ fontSize: FONT_SIZE.micro }}>
          {`cancels:${cancelCount()}`}
        </Text>
      </View>
      <If when={scenario() !== null}>
        <AiCompanionPanel
          bridge={bridge}
          enabled={() => true}
          open={() => open()}
          onClose={() => open.set(false)}
        />
      </If>
      <ToastHost />
    </View>
  );
}

mount(() => <AiCompanionRaceHarness />);

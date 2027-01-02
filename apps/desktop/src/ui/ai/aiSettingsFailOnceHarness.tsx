// Headless test harness for `AiSettingsPane` initial load failure + Retry recovery.

import { mount, Scroll, signal, Text, View } from "nsh";
import { languagePref } from "../i18n";
import { ToastHost } from "../Toast";
import { FONT_SIZE, SPACE } from "../tokens";
import { AiSettingsPane } from "./AiSettingsPane";
import {
  FALLBACK_PRESETS,
  type AiSettingsBridge,
  type AiSettingsSnapshot,
} from "./types";

languagePref.set("zh-CN");

function sampleSnapshot(): AiSettingsSnapshot {
  return {
    config: {
      defaultProvider: "deepseek",
      defaultModel: "deepseek-chat",
      maxToolSteps: 25,
      providers: [
        {
          id: "deepseek",
          name: "DeepSeek",
          protocol: "chat-completions",
          baseUrl: "https://api.deepseek.com/v1",
          models: [
            {
              id: "deepseek-chat",
              name: "DeepSeek V3",
              vision: false,
              reasoningEffort: "default",
            },
          ],
        },
      ],
    },
    configPath: "/tmp/xcpc-test/ai/ai.toml",
    credentials: {
      deepseek: { hasApiKey: true, source: "keyring" },
    },
    fallbackCredentialsPath: "/tmp/xcpc-test/ai/credentials.json",
    usingFallbackCredentials: false,
    presets: [...FALLBACK_PRESETS],
  };
}

export default function AiSettingsFailOnceHarness() {
  const enabled = signal(true);
  const attempts = signal(0);

  const bridge: AiSettingsBridge = {
    async getSettings() {
      const next = attempts() + 1;
      attempts.set(next);
      if (next === 1) {
        return {
          ok: false,
          code: "io",
          error: "EACCES: permission denied reading /tmp/xcpc-test/ai/ai.toml",
        };
      }
      return { ok: true, snapshot: sampleSnapshot() };
    },
    async saveConfig(config) {
      return { ok: true, snapshot: { ...sampleSnapshot(), config } };
    },
    async setApiKey(providerId, apiKey) {
      return {
        ok: true,
        data: { providerId, hasApiKey: apiKey.trim().length > 0, backend: "keyring" },
      };
    },
    async testConnection() {
      return { ok: true, data: { ok: true, status: 200, latencyMs: 10, modelCount: 1 } };
    },
    async fetchModels() {
      return { ok: true, models: [] };
    },
    async openConfigFile() {
      return { ok: true };
    },
  };

  return (
    <View style={{ flex: 1, padding: SPACE[16], gap: SPACE[8] }} class="bg-card">
      <Text testID="harness-attempts" style={{ fontSize: FONT_SIZE.micro }}>
        {`attempts:${attempts()}`}
      </Text>
      <Scroll style={{ flex: 1 }}>
        <View style={{ padding: SPACE[16] }}>
          <AiSettingsPane
            bridge={bridge}
            enabled={() => enabled()}
            onEnabledChange={(next) => enabled.set(next)}
          />
        </View>
      </Scroll>
      <ToastHost />
    </View>
  );
}

mount(() => <AiSettingsFailOnceHarness />);

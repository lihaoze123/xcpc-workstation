// Headless test harness for `aiSettings.test.tsx` (Phase 12B Settings → AI).

import { mount, Scroll, signal, Text, View } from "nsh";
import { languagePref } from "../i18n";
import { ToastHost } from "../Toast";
import { FONT_SIZE, SPACE } from "../tokens";
import { AiSettingsPane } from "./AiSettingsPane";
import {
  FALLBACK_PRESETS,
  type AiConfig,
  type AiSettingsBridge,
  type AiSettingsSnapshot,
} from "./types";

languagePref.set("zh-CN");

function initialSnapshot(): AiSettingsSnapshot {
  return {
    config: {
      default_provider: "deepseek",
      default_model: "deepseek-chat",
      max_tool_steps: 25,
      providers: [
        {
          id: "deepseek",
          name: "DeepSeek",
          protocol: "chat-completions",
          base_url: "https://api.deepseek.com/v1",
          models: [
            {
              id: "deepseek-chat",
              name: "DeepSeek V3",
              vision: false,
              reasoning_effort: "default",
            },
          ],
        },
      ],
    },
    configPath: "/tmp/xcpc-test/ai/ai.toml",
    credentials: {
      deepseek: { hasApiKey: true, source: "fallback_file" },
    },
    fallbackCredentialsPath: "/tmp/xcpc-test/ai/credentials.json",
    usingFallbackCredentials: true,
    presets: [...FALLBACK_PRESETS],
  };
}

export default function AiSettingsHarness() {
  const enabled = signal(true);
  const state = signal<AiSettingsSnapshot>(initialSnapshot());
  const getSettingsCount = signal(0);
  const saveConfigCount = signal(0);
  const openConfigCount = signal(0);
  const nextSaveUrlOverride = signal<{ providerId: string; baseUrl: string } | undefined>(undefined);

  const bridge: AiSettingsBridge = {
    async getSettings() {
      getSettingsCount.set(getSettingsCount() + 1);
      return { ok: true, reportJson: JSON.stringify(state()) };
    },
    async saveConfig(configJson: string) {
      saveConfigCount.set(saveConfigCount() + 1);
      const parsed = JSON.parse(configJson) as AiConfig;
      const override = nextSaveUrlOverride();
      if (override) {
        nextSaveUrlOverride.set(undefined);
        parsed.providers = parsed.providers.map((p) =>
          p.id === override.providerId ? { ...p, base_url: override.baseUrl } : p,
        );
      }
      const next: AiSettingsSnapshot = { ...state(), config: parsed };
      state.set(next);
      return { ok: true, reportJson: JSON.stringify(next) };
    },
    async setApiKey(providerId: string, apiKey: string) {
      const hasApiKey = apiKey.trim().length > 0;
      return {
        ok: true,
        reportJson: JSON.stringify({
          providerId,
          hasApiKey,
          backend: hasApiKey ? "keyring" : "none",
        }),
      };
    },
    async testConnection() {
      return {
        ok: true,
        reportJson: JSON.stringify({
          ok: true,
          status: 200,
          latencyMs: 42,
          modelCount: 2,
        }),
      };
    },
    async fetchModels() {
      return {
        ok: true,
        reportJson: JSON.stringify({
          models: [
            { id: "deepseek-chat", name: "deepseek-chat", vision: false },
            { id: "deepseek-reasoner", name: "deepseek-reasoner", vision: false },
            { id: "gpt-5", name: "gpt-5", vision: true },
          ],
        }),
      };
    },
    async openConfigFile() {
      openConfigCount.set(openConfigCount() + 1);
      return { ok: true };
    },
  };

  return (
    <View style={{ flex: 1, padding: SPACE[16], gap: SPACE[8] }} class="bg-card">
      <View style={{ flexDirection: "row", gap: SPACE[12] }}>
        <Text testID="harness-get-count" style={{ fontSize: FONT_SIZE.micro }}>
          {`get:${getSettingsCount()}`}
        </Text>
        <Text testID="harness-save-count" style={{ fontSize: FONT_SIZE.micro }}>
          {`save:${saveConfigCount()}`}
        </Text>
        <Text testID="harness-open-count" style={{ fontSize: FONT_SIZE.micro }}>
          {`open:${openConfigCount()}`}
        </Text>
        <View
          testID="harness-override-next-save-url"
          onPress={() =>
            nextSaveUrlOverride.set({
              providerId: "deepseek",
              baseUrl: "https://reloaded.deepseek.example/v1",
            })
          }
        >
          <Text style={{ fontSize: FONT_SIZE.micro }}>override-url</Text>
        </View>
      </View>
      <Text testID="harness-provider-urls" style={{ fontSize: FONT_SIZE.micro }}>
        {state()
          .config.providers.map((p) => `${p.id}=${p.base_url}`)
          .join("|")}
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

mount(() => <AiSettingsHarness />);

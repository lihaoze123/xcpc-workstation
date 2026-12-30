// Shared TypeScript types, pure helpers, and native bridge for Phase 12B AI settings.

import type {
  ActionResult,
  AiConfigJs,
  AiConnectionTestResponseJs,
  AiConnectionTestResultJs,
  AiFetchedModelJs,
  AiFetchModelsResultJs,
  AiModelConfigJs,
  AiProbeRequestJs,
  AiProviderConfigJs,
  AiProviderCredentialStatusJs,
  AiProviderPresetJs,
  AiSetApiKeyResponseJs,
  AiSetApiKeyResultJs,
  AiSettingsResultJs,
  AiSettingsSnapshotJs,
} from "xcpc-workstation/native";

export type AiWireProtocol = "chat-completions" | "responses";

export type AiReasoningEffort = "default" | "none" | "low" | "medium" | "high";

export const REASONING_EFFORTS: readonly AiReasoningEffort[] = [
  "default",
  "none",
  "low",
  "medium",
  "high",
];

export type AiModelConfig = AiModelConfigJs;
export type AiProviderConfig = AiProviderConfigJs;
export type AiConfig = AiConfigJs;
export type ProviderCredentialStatus = AiProviderCredentialStatusJs;
export type ProviderPreset = AiProviderPresetJs;
export type AiSettingsSnapshot = AiSettingsSnapshotJs;
export type AiSetApiKeyResponse = AiSetApiKeyResponseJs;
export type AiProbeRequest = AiProbeRequestJs;
export type AiConnectionTestResponse = AiConnectionTestResponseJs;
export type AiFetchedModel = AiFetchedModelJs;

export interface AiSettingsBridge {
  getSettings(): Promise<AiSettingsResultJs>;
  saveConfig(config: AiConfigJs): Promise<AiSettingsResultJs>;
  setApiKey(providerId: string, apiKey: string): Promise<AiSetApiKeyResultJs>;
  testConnection(req: AiProbeRequestJs): Promise<AiConnectionTestResultJs>;
  fetchModels(req: AiProbeRequestJs): Promise<AiFetchModelsResultJs>;
  openConfigFile(): Promise<ActionResult>;
}

export const FALLBACK_PRESETS: readonly ProviderPreset[] = [
  { id: "openai", name: "OpenAI", protocol: "responses", baseUrl: "https://api.openai.com/v1", requiresApiKey: true },
  { id: "deepseek", name: "DeepSeek", protocol: "chat-completions", baseUrl: "https://api.deepseek.com/v1", requiresApiKey: true },
  { id: "openrouter", name: "OpenRouter", protocol: "chat-completions", baseUrl: "https://openrouter.ai/api/v1", requiresApiKey: true },
  { id: "siliconflow", name: "SiliconFlow", protocol: "chat-completions", baseUrl: "https://api.siliconflow.cn/v1", requiresApiKey: true },
  { id: "ollama", name: "Ollama", protocol: "chat-completions", baseUrl: "http://127.0.0.1:11434/v1", requiresApiKey: false },
  { id: "custom", name: "Custom", protocol: "chat-completions", baseUrl: "", requiresApiKey: true },
];

/** Heuristic matching `xcpc_agent::config::infer_vision_support` for instant UI pre-fill. */
export function inferVisionSupport(modelId: string): boolean {
  const lower = modelId.trim().toLowerCase();
  if (!lower) return false;
  return (
    lower.includes("gpt-4o") ||
    lower.includes("gpt-4.1") ||
    lower.includes("gpt-5") ||
    lower.includes("o1") ||
    lower.includes("o3") ||
    lower.includes("o4") ||
    lower.includes("claude-3") ||
    lower.includes("claude-4") ||
    lower.includes("claude-sonnet-4") ||
    lower.includes("claude-opus-4") ||
    lower.includes("gemini") ||
    lower.includes("qwen-vl") ||
    lower.includes("qwen2-vl") ||
    lower.includes("qwen2.5-vl") ||
    lower.includes("qwen3-vl") ||
    lower.includes("glm-4v") ||
    lower.includes("vision") ||
    lower.includes("llava") ||
    lower.includes("minicpm-v") ||
    lower.includes("pixtral")
  );
}

/** Generates a unique provider ID derived from `baseId` given existing providers. */
export function uniqueProviderId(baseId: string, existing: readonly AiProviderConfig[]): string {
  const used = new Set(existing.map((p) => p.id));
  const clean = baseId.trim().toLowerCase().replace(/[^a-z0-9_-]+/g, "-") || "custom";
  if (!used.has(clean)) return clean;
  for (let i = 2; i < 1000; i += 1) {
    const candidate = `${clean}-${i}`;
    if (!used.has(candidate)) return candidate;
  }
  return `${clean}-${Date.now()}`;
}

/** Builds a new `AiProviderConfig` seeded from a preset without clobbering existing IDs. */
export function createProviderFromPreset(
  preset: ProviderPreset,
  existing: readonly AiProviderConfig[],
  customLabel?: string,
): AiProviderConfig {
  const id = uniqueProviderId(preset.id, existing);
  const baseName = preset.id === "custom" && customLabel ? customLabel : preset.name;
  const name = id === preset.id ? baseName : `${baseName} ${id.slice(preset.id.length + 1)}`;
  return {
    id,
    name,
    protocol: preset.protocol,
    baseUrl: preset.baseUrl,
    models: [],
  };
}

export interface FlattenedModelOption {
  providerId: string;
  providerName: string;
  modelId: string;
  modelName: string;
  key: string;
}

/** Normalizes a deserialized `AiConfig` so `providers` and each `provider.models` are always arrays. */
export function normalizeAiConfig(raw: Partial<AiConfig> | undefined): AiConfig {
  return {
    defaultProvider: raw?.defaultProvider,
    defaultModel: raw?.defaultModel,
    maxToolSteps: raw?.maxToolSteps && raw.maxToolSteps > 0 ? raw.maxToolSteps : 25,
    proxy: raw?.proxy,
    providers: Array.isArray(raw?.providers)
      ? raw.providers.map((p) => ({
          ...p,
          models: Array.isArray(p.models) ? p.models : [],
        }))
      : [],
  };
}

/** Flattens all configured models across providers for the default model selector. */
export function flattenAvailableModels(providers: readonly AiProviderConfig[] | undefined): FlattenedModelOption[] {
  const out: FlattenedModelOption[] = [];
  if (!Array.isArray(providers)) return out;
  for (const p of providers) {
    for (const m of p.models ?? []) {
      if (!m.id.trim()) continue;
      out.push({
        providerId: p.id,
        providerName: p.name || p.id,
        modelId: m.id,
        modelName: m.name || m.id,
        key: `${p.id}::${m.id}`,
      });
    }
  }
  return out;
}

/** Merges newly selected fetched models into a provider's model list, preserving existing entries. */
export function mergeFetchedModels(
  existing: readonly AiModelConfig[],
  selected: readonly AiFetchedModel[],
): AiModelConfig[] {
  const seen = new Set(existing.map((m) => m.id));
  const next = [...existing];
  for (const item of selected) {
    const id = item.id.trim();
    if (!id || seen.has(id)) continue;
    seen.add(id);
    next.push({
      id,
      name: item.name.trim() || id,
      vision: item.vision,
      reasoningEffort: "default",
    });
  }
  return next;
}

// Shared TypeScript types, pure helpers, and native bridge for Phase 12B AI settings.

import type { ActionResult, JsonReportResultJs } from "xcpc-workstation/native";

export type AiWireProtocol = "chat-completions" | "responses";

export type AiReasoningEffort = "default" | "none" | "low" | "medium" | "high";

export const REASONING_EFFORTS: readonly AiReasoningEffort[] = [
  "default",
  "none",
  "low",
  "medium",
  "high",
];

export interface AiModelConfig {
  id: string;
  name: string;
  vision: boolean;
  reasoning_effort?: AiReasoningEffort;
}

export interface AiProviderConfig {
  id: string;
  name: string;
  protocol: AiWireProtocol;
  base_url: string;
  api_key_env?: string;
  headers?: Record<string, string>;
  temperature?: number;
  models: AiModelConfig[];
}

export interface AiConfig {
  default_provider?: string;
  default_model?: string;
  max_tool_steps: number;
  proxy?: string;
  providers: AiProviderConfig[];
}

export interface ProviderCredentialStatus {
  hasApiKey: boolean;
  source: "env" | "keyring" | "fallback_file" | "none";
}

export interface ProviderPreset {
  id: string;
  name: string;
  protocol: AiWireProtocol;
  base_url: string;
  requires_api_key: boolean;
}

export interface AiSettingsSnapshot {
  config: AiConfig;
  configPath: string;
  credentials: Record<string, ProviderCredentialStatus>;
  fallbackCredentialsPath: string;
  usingFallbackCredentials: boolean;
  presets: ProviderPreset[];
}

export interface AiSetApiKeyResponse {
  providerId: string;
  hasApiKey: boolean;
  backend: "keyring" | "fallback_file" | "none";
  fallbackPath?: string;
}

export interface AiProbeRequest {
  providerId: string;
  protocol: AiWireProtocol;
  baseUrl: string;
  apiKeyOverride?: string;
  apiKeyEnv?: string;
  proxy?: string;
  headers?: Record<string, string>;
}

export interface AiConnectionTestResponse {
  ok: boolean;
  status?: number;
  latencyMs: number;
  modelCount?: number;
  errorCode?: string;
  error?: string;
}

export interface AiFetchedModel {
  id: string;
  name: string;
  ownedBy?: string;
  vision: boolean;
}

export interface AiFetchModelsResponse {
  models: AiFetchedModel[];
}

export interface AiSettingsBridge {
  getSettings(): Promise<JsonReportResultJs>;
  saveConfig(configJson: string): Promise<JsonReportResultJs>;
  setApiKey(providerId: string, apiKey: string): Promise<JsonReportResultJs>;
  testConnection(reqJson: string): Promise<JsonReportResultJs>;
  fetchModels(reqJson: string): Promise<JsonReportResultJs>;
  openConfigFile(): Promise<ActionResult>;
}

export const FALLBACK_PRESETS: readonly ProviderPreset[] = [
  { id: "openai", name: "OpenAI", protocol: "responses", base_url: "https://api.openai.com/v1", requires_api_key: true },
  { id: "deepseek", name: "DeepSeek", protocol: "chat-completions", base_url: "https://api.deepseek.com/v1", requires_api_key: true },
  { id: "openrouter", name: "OpenRouter", protocol: "chat-completions", base_url: "https://openrouter.ai/api/v1", requires_api_key: true },
  { id: "siliconflow", name: "SiliconFlow", protocol: "chat-completions", base_url: "https://api.siliconflow.cn/v1", requires_api_key: true },
  { id: "ollama", name: "Ollama", protocol: "chat-completions", base_url: "http://127.0.0.1:11434/v1", requires_api_key: false },
  { id: "custom", name: "Custom", protocol: "chat-completions", base_url: "", requires_api_key: true },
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
    base_url: preset.base_url,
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
    default_provider: raw?.default_provider,
    default_model: raw?.default_model,
    max_tool_steps: raw?.max_tool_steps && raw.max_tool_steps > 0 ? raw.max_tool_steps : 25,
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
      reasoning_effort: "default",
    });
  }
  return next;
}

/** Safely parses `JsonReportResultJs.reportJson`. */
export function parseAiReport<T>(res: JsonReportResultJs): { ok: true; data: T } | { ok: false; error: string } {
  if (!res.ok) {
    return { ok: false, error: res.error || res.code || "操作失败" };
  }
  if (!res.reportJson) {
    return { ok: false, error: "empty response" };
  }
  try {
    return { ok: true, data: JSON.parse(res.reportJson) as T };
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : String(e) };
  }
}

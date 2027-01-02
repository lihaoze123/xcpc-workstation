// 设置 → AI (Phase 12B §6.4):
// 1. 总开关区（关闭时隐藏所有配置区块且不读取 ai.toml / 不触碰钥匙串，实现零痕迹关闭）
// 2. 默认模型、网络代理、单轮工具步数上限与「打开 ai.toml」
// 3. 服务商平铺列表与预设种子（协议切换、掩码 API Key + 钥匙串/本地回退提示、原位连通性测试、
//    `/models` 拉取勾选导入 + 手动添加模型、vision 开关与思考档位）

import { computed, effect, linkedSignal, Scroll, signal, Text, View } from "nsh";
import { Input, Switch } from "nsh/base";
import { t, type MessageKey } from "../i18n";
import { ErrorDisplay } from "../ErrorDisplay";
import type { UiError } from "../errors";
import { Icon } from "../Icon";
import { Btn, Chevron, FOCUS_RING, IconBtn, tip } from "../kit";
import { toUiError } from "../logic";
import { Section, SectionRow } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { ConfirmDeleteModal, DialogHeader, Modal } from "../Modal";
import { SWITCH_THUMB, SWITCH_TRACK } from "../practice/companionStore";
import { aiEnabled as globalAiEnabled, bumpAiConfigRevision, setAiEnabled as setGlobalAiEnabled } from "./aiStore";
import { preview } from "../store/bridge";
import { info } from "../store/workspace";
import { WorkspaceSkillsRow } from "../WorkspaceSkillsRow";
import { MONO } from "../theme";
import { showErrorToast, showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import { resolveAiErrorInfo } from "./companionTypes";
import {
  createProviderFromPreset,
  FALLBACK_PRESETS,
  flattenAvailableModels,
  inferVisionSupport,
  mergeFetchedModels,
  normalizeAiConfig,
  type AiConfig,
  type AiConnectionTestResponse,
  type AiFetchedModel,
  type AiModelConfig,
  type AiProbeRequest,
  type AiProviderConfig,
  type AiSettingsBridge,
  type AiSettingsSnapshot,
  type ProviderCredentialStatus,
  type ProviderPreset,
} from "./types";

const INPUT_CLASS =
  "bg-card border border-border text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring";

const DEFAULT_BRIDGE: AiSettingsBridge = {
  getSettings: () => preview.aiGetSettingsAsync(),
  saveConfig: (cfg) => preview.aiSaveConfigAsync(cfg),
  setApiKey: (providerId, apiKey) => preview.aiSetApiKeyAsync(providerId, apiKey),
  testConnection: (req) => preview.aiTestConnectionAsync(req),
  fetchModels: (req) => preview.aiFetchModelsAsync(req),
  openConfigFile: () => preview.openAiConfigFile(),
};

interface ProbeUiState {
  busy: boolean;
  result?: AiConnectionTestResponse;
  error?: string;
}

interface FetchModalState {
  providerId: string;
  providerName: string;
  models: AiFetchedModel[];
  existingIds: Set<string>;
}

function Label(props: { text: string; hint?: string }) {
  return (
    <View style={{ gap: SPACE[2], minWidth: 0 }}>
      <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
        {props.text}
      </Text>
      <If when={Boolean(props.hint)}>
        <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
          {props.hint ?? ""}
        </Text>
      </If>
    </View>
  );
}

function MenuTrigger(props: { testID: string; label: string; minWidth?: number }) {
  return (
    <View
      testID={props.testID}
      class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={{
        height: CONTROL.md,
        minWidth: props.minWidth ?? 140,
        paddingHorizontal: SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[6],
        ...colorTransition(),
      }}
    >
      <Text style={{ ...TYPE.caption, flex: 1, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
        {props.label}
      </Text>
      <Chevron />
    </View>
  );
}

function keyPlaceholderKey(status: ProviderCredentialStatus | undefined): MessageKey {
  if (!status || !status.hasApiKey) return "settings.ai.apiKeyPlaceholderEmpty";
  switch (status.source) {
    case "env":
      return "settings.ai.apiKeyPlaceholderEnv";
    case "fallback_file":
      return "settings.ai.apiKeyPlaceholderFallback";
    default:
      return "settings.ai.apiKeyPlaceholderKeyring";
  }
}

function presetDisplayName(preset: ProviderPreset): string {
  if (preset.id === "custom") return t("settings.ai.preset.custom");
  if (preset.id === "ollama") return t("settings.ai.preset.ollama");
  return preset.name;
}

export interface AiSettingsPaneProps {
  /** Optional DI bridge for deterministic headless UI testing. */
  bridge?: AiSettingsBridge;
  /** Optional reactive getter overriding global `aiEnabled`. */
  enabled?: () => boolean;
  /** Optional setter overriding global `setAiEnabled`. */
  onEnabledChange?: (next: boolean) => void;
}

export function AiSettingsPane(props: AiSettingsPaneProps) {
  const bridge = props.bridge ?? DEFAULT_BRIDGE;
  const isEnabled = props.enabled ?? (() => globalAiEnabled());
  const setEnabled = props.onEnabledChange ?? setGlobalAiEnabled;

  const snapshot = signal<AiSettingsSnapshot | undefined>(undefined);
  const loadError = signal<UiError | undefined>(undefined);
  const loadingSettings = signal(false);
  const loadedOnce = signal(false);

  // Draft values for debounced / onBlur persistence.
  const proxyDraft = signal("");
  const keyDrafts = signal<Record<string, string>>({});
  const keyErrors = signal<Record<string, UiError | undefined>>({});
  const manualModelDrafts = signal<Record<string, string>>({});
  const probeStates = signal<Record<string, ProbeUiState>>({});
  const fetchingProviderId = signal<string | undefined>(undefined);
  const fetchModal = signal<FetchModalState | undefined>(undefined);
  const fetchFilter = signal("");
  const fetchSelected = signal<Set<string>>(new Set());
  const pendingDelete = signal<
    | { kind: "provider"; providerId: string; name: string; isDefault: boolean }
    | { kind: "model"; providerId: string; modelId: string; name: string; isDefault: boolean }
    | undefined
  >(undefined);

  let loadRequested = false;

  async function loadSettings() {
    if (loadingSettings()) return;
    loadingSettings.set(true);
    loadError.set(undefined);
    try {
      const res = await bridge.getSettings();
      if (!res.ok || !res.snapshot) {
        loadRequested = false;
        loadError.set(toUiError(res));
        return;
      }
      const normalized: AiSettingsSnapshot = {
        ...res.snapshot,
        config: normalizeAiConfig(res.snapshot.config),
        credentials: res.snapshot.credentials ?? {},
        presets: Array.isArray(res.snapshot.presets) ? res.snapshot.presets : [],
      };
      snapshot.set(normalized);
      proxyDraft.set(normalized.config.proxy ?? "");
      bumpAiConfigRevision();
      loadedOnce.set(true);
    } catch (e) {
      loadRequested = false;
      loadError.set(toUiError(e));
    } finally {
      loadingSettings.set(false);
    }
  }

  // Zero-trace guarantee: never read ai.toml or probe keyring when AI is disabled.
  // Schedule outside the effect tracking scope so async loaders never subscribe to internal signals.
  effect(() => {
    if (isEnabled() && !loadRequested) {
      loadRequested = true;
      queueMicrotask(() => {
        void loadSettings();
      });
    }
  });

  const config = computed<AiConfig>(() => {
    return (
      snapshot()?.config ?? {
        maxToolSteps: 25,
        providers: [],
      }
    );
  });

  const presets = computed<readonly ProviderPreset[]>(() => {
    const list = snapshot()?.presets;
    return list && list.length > 0 ? list : FALLBACK_PRESETS;
  });

  const allModels = computed(() => flattenAvailableModels(config().providers));

  const activeDefaultLabel = computed(() => {
    const cfg = config();
    if (!cfg.defaultProvider || !cfg.defaultModel) return t("settings.ai.defaultModelNone");
    const found = allModels().find(
      (m) => m.providerId === cfg.defaultProvider && m.modelId === cfg.defaultModel,
    );
    return found ? `${found.modelName} (${found.providerName})` : cfg.defaultModel;
  });

  async function persistConfig(next: AiConfig) {
    const prev = snapshot();
    if (prev) {
      snapshot.set({ ...prev, config: next });
    }
    try {
      const res = await bridge.saveConfig(next);
      if (!res.ok || !res.snapshot) {
        if (prev) snapshot.set(prev);
        showErrorToast(res);
        return;
      }
      const normalized: AiSettingsSnapshot = {
        ...res.snapshot,
        config: normalizeAiConfig(res.snapshot.config),
        credentials: res.snapshot.credentials ?? {},
        presets: Array.isArray(res.snapshot.presets) ? res.snapshot.presets : [],
      };
      snapshot.set(normalized);
      proxyDraft.set(normalized.config.proxy ?? "");
      bumpAiConfigRevision();
    } catch (e) {
      if (prev) snapshot.set(prev);
      showErrorToast(e);
    }
  }

  function mutateConfig(updater: (cfg: AiConfig) => AiConfig) {
    const next = updater(config());
    void persistConfig(next);
  }

  function commitProxy() {
    const trimmed = proxyDraft().trim();
    const current = config().proxy ?? "";
    if (trimmed === current) return;
    mutateConfig((cfg) => ({
      ...cfg,
      proxy: trimmed || undefined,
    }));
  }

  function addProviderByPresetId(presetId: string) {
    const preset = presets().find((p) => p.id === presetId);
    if (!preset) return;
    mutateConfig((cfg) => {
      const currentProviders = cfg.providers ?? [];
      const created = createProviderFromPreset(
        preset,
        currentProviders,
        preset.id === "custom" ? t("settings.ai.preset.custom") : undefined,
      );
      return {
        ...cfg,
        providers: [...currentProviders, created],
      };
    });
  }

  function updateProvider(providerId: string, patch: Partial<AiProviderConfig>) {
    mutateConfig((cfg) => ({
      ...cfg,
      providers: (cfg.providers ?? []).map((p) => (p.id === providerId ? { ...p, ...patch } : p)),
    }));
  }

  function removeProvider(providerId: string) {
    mutateConfig((cfg) => {
      const providers = (cfg.providers ?? []).filter((p) => p.id !== providerId);
      const clearedDefault = cfg.defaultProvider === providerId;
      return {
        ...cfg,
        defaultProvider: clearedDefault ? undefined : cfg.defaultProvider,
        defaultModel: clearedDefault ? undefined : cfg.defaultModel,
        providers,
      };
    });
  }

  async function saveApiKey(providerId: string, rawKey: string) {
    const trimmed = rawKey.trim();
    if (!trimmed) return;
    keyErrors.set({ ...keyErrors(), [providerId]: undefined });
    try {
      const res = await bridge.setApiKey(providerId, trimmed);
      if (!res.ok || !res.data) {
        keyErrors.set({ ...keyErrors(), [providerId]: toUiError(res) });
        return;
      }
      keyDrafts.set({ ...keyDrafts(), [providerId]: "" });
      const prev = snapshot();
      if (prev) {
        const nextCreds = {
          ...prev.credentials,
          [providerId]: {
            hasApiKey: res.data.hasApiKey,
            source: res.data.backend,
          },
        };
        snapshot.set({
          ...prev,
          credentials: nextCreds,
          usingFallbackCredentials:
            prev.usingFallbackCredentials || res.data.backend === "fallback_file",
        });
      }
      // Auto-commit on blur is silent on success (B2); updated placeholder is the confirmation.
      bumpAiConfigRevision();
    } catch (e) {
      keyErrors.set({
        ...keyErrors(),
        [providerId]: toUiError(e),
      });
    }
  }

  async function clearApiKey(providerId: string) {
    keyErrors.set({ ...keyErrors(), [providerId]: undefined });
    try {
      const res = await bridge.setApiKey(providerId, "");
      if (!res.ok) {
        keyErrors.set({ ...keyErrors(), [providerId]: toUiError(res) });
        return;
      }
      keyDrafts.set({ ...keyDrafts(), [providerId]: "" });
      const prev = snapshot();
      if (prev) {
        const nextCreds = {
          ...prev.credentials,
          [providerId]: { hasApiKey: false, source: "none" },
        };
        const stillFallback = Object.values(nextCreds).some((c) => c.source === "fallback_file");
        snapshot.set({
          ...prev,
          credentials: nextCreds,
          usingFallbackCredentials: stillFallback,
        });
      }
      bumpAiConfigRevision();
    } catch (e) {
      keyErrors.set({
        ...keyErrors(),
        [providerId]: toUiError(e),
      });
    }
  }

  function buildProbeRequest(provider: AiProviderConfig): AiProbeRequest {
    const draftKey = keyDrafts()[provider.id]?.trim();
    return {
      providerId: provider.id,
      protocol: provider.protocol,
      baseUrl: provider.baseUrl,
      apiKeyOverride: draftKey || undefined,
      apiKeyEnv: provider.apiKeyEnv,
      proxy: proxyDraft().trim() || config().proxy,
      headers: provider.headers,
    };
  }

  async function runConnectionTest(provider: AiProviderConfig) {
    probeStates.set({ ...probeStates(), [provider.id]: { busy: true } });
    try {
      const res = await bridge.testConnection(buildProbeRequest(provider));
      if (!res.ok || !res.data) {
        probeStates.set({
          ...probeStates(),
          [provider.id]: { busy: false, error: res.error || res.code || "操作失败" },
        });
        return;
      }
      probeStates.set({
        ...probeStates(),
        [provider.id]: { busy: false, result: res.data },
      });
    } catch (e) {
      probeStates.set({
        ...probeStates(),
        [provider.id]: { busy: false, error: e instanceof Error ? e.message : String(e) },
      });
    }
  }

  async function runFetchModels(provider: AiProviderConfig) {
    fetchingProviderId.set(provider.id);
    try {
      const res = await bridge.fetchModels(buildProbeRequest(provider));
      if (!res.ok) {
        showErrorToast(res);
        return;
      }
      fetchFilter.set("");
      fetchSelected.set(new Set());
      fetchModal.set({
        providerId: provider.id,
        providerName: provider.name || provider.id,
        models: res.models ?? [],
        existingIds: new Set((provider.models ?? []).map((m) => m.id)),
      });
    } catch (e) {
      showErrorToast(e);
    } finally {
      fetchingProviderId.set(undefined);
    }
  }

  function addManualModel(provider: AiProviderConfig) {
    const raw = (manualModelDrafts()[provider.id] ?? "").trim();
    if (!raw) return;
    if ((provider.models ?? []).some((m) => m.id === raw)) {
      manualModelDrafts.set({ ...manualModelDrafts(), [provider.id]: "" });
      return;
    }
    const nextModel: AiModelConfig = {
      id: raw,
      name: raw,
      vision: inferVisionSupport(raw),
      reasoningEffort: "default",
    };
    manualModelDrafts.set({ ...manualModelDrafts(), [provider.id]: "" });
    mutateConfig((cfg) => {
      const nextProviders = (cfg.providers ?? []).map((p) =>
        p.id === provider.id ? { ...p, models: [...(p.models ?? []), nextModel] } : p,
      );
      const shouldSetDefault = !cfg.defaultProvider || !cfg.defaultModel;
      return {
        ...cfg,
        defaultProvider: shouldSetDefault ? provider.id : cfg.defaultProvider,
        defaultModel: shouldSetDefault ? nextModel.id : cfg.defaultModel,
        providers: nextProviders,
      };
    });
  }

  function updateModel(providerId: string, modelId: string, patch: Partial<AiModelConfig>) {
    mutateConfig((cfg) => ({
      ...cfg,
      providers: (cfg.providers ?? []).map((p) =>
        p.id === providerId
          ? {
              ...p,
              models: (p.models ?? []).map((m) => (m.id === modelId ? { ...m, ...patch } : m)),
            }
          : p,
      ),
    }));
  }

  function removeModel(providerId: string, modelId: string) {
    mutateConfig((cfg) => {
      const clearedDefault =
        cfg.defaultProvider === providerId && cfg.defaultModel === modelId;
      return {
        ...cfg,
        defaultProvider: clearedDefault ? undefined : cfg.defaultProvider,
        defaultModel: clearedDefault ? undefined : cfg.defaultModel,
        providers: (cfg.providers ?? []).map((p) =>
          p.id === providerId
            ? { ...p, models: (p.models ?? []).filter((m) => m.id !== modelId) }
            : p,
        ),
      };
    });
  }

  function confirmImportFetchedModels() {
    const modal = fetchModal();
    if (!modal) return;
    const picked = modal.models.filter((m) => fetchSelected().has(m.id));
    if (picked.length === 0) {
      fetchModal.set(undefined);
      return;
    }
    mutateConfig((cfg) => {
      const nextProviders = (cfg.providers ?? []).map((p) =>
        p.id === modal.providerId
          ? { ...p, models: mergeFetchedModels(p.models ?? [], picked) }
          : p,
      );
      const shouldSetDefault = !cfg.defaultProvider || !cfg.defaultModel;
      return {
        ...cfg,
        defaultProvider: shouldSetDefault ? modal.providerId : cfg.defaultProvider,
        defaultModel: shouldSetDefault ? picked[0]!.id : cfg.defaultModel,
        providers: nextProviders,
      };
    });
    fetchModal.set(undefined);
  }

  async function openConfigFile() {
    const res = await bridge.openConfigFile();
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "ai.panel.error.config" });
    }
  }

  const defaultModelEntries = computed<MenuEntry[]>(() => {
    const items = allModels();
    const entries: MenuEntry[] = [
      {
        id: "__none__",
        label: t("settings.ai.defaultModelNone"),
        checked: !config().defaultProvider || !config().defaultModel,
      },
    ];
    for (const m of items) {
      entries.push({
        id: m.key,
        label: `${m.modelName} (${m.providerName})`,
        checked:
          config().defaultProvider === m.providerId && config().defaultModel === m.modelId,
      });
    }
    return entries;
  });

  function selectDefaultModel(id: string) {
    if (id === "__none__") {
      mutateConfig((cfg) => ({
        ...cfg,
        defaultProvider: undefined,
        defaultModel: undefined,
      }));
      return;
    }
    const found = allModels().find((m) => m.key === id);
    if (!found) return;
    mutateConfig((cfg) => ({
      ...cfg,
      defaultProvider: found.providerId,
      defaultModel: found.modelId,
    }));
  }

  const presetMenuEntries = computed<MenuEntry[]>(() =>
    presets().map((preset) => ({
      id: preset.id,
      label: presetDisplayName(preset),
    })),
  );

  const filteredFetchedModels = computed(() => {
    const modal = fetchModal();
    if (!modal) return [];
    const q = fetchFilter().trim().toLowerCase();
    if (!q) return modal.models;
    return modal.models.filter(
      (m) => m.id.toLowerCase().includes(q) || m.name.toLowerCase().includes(q),
    );
  });

  return (
    <View testID="ai-settings-pane" style={{ gap: SPACE[24] }}>
      {/* 1. 总开关区（S4：单节时不重复显示分节标题，启用后有多节再显分节标题） */}
      <Section title={isEnabled() ? t("settings.ai.masterTitle") : undefined}>
        <SectionRow
          first
          trailing={
            <Switch
              testID="ai-enabled-switch"
              checked={isEnabled()}
              onChange={(e) => setEnabled(e.checked)}
              trackClass={SWITCH_TRACK}
              thumbClass={SWITCH_THUMB}
            />
          }
        >
          <Label
            text={t("settings.ai.enabledLabel")}
            hint={t("settings.ai.enabledHint")}
          />
        </SectionRow>
      </Section>

      {/* 其余区块仅在启用内置 AI 助手时渲染 */}
      <If when={isEnabled()}>
        <View testID="ai-settings-body" style={{ gap: SPACE[24] }}>
          <If when={Boolean(loadError())}>
            <View
              style={{
                padding: SPACE[12],
                borderRadius: RADIUS.sm,
                gap: SPACE[4],
              }}
              class="bg-muted/50"
            >
              <ErrorDisplay
                testID="ai-settings-load-error"
                error={loadError()}
                action={
                  <Btn
                    testID="ai-settings-retry-btn"
                    size="sm"
                    variant="outline"
                    label={t("ai.panel.retry")}
                    disabled={loadingSettings()}
                    onPress={() => {
                      loadRequested = true;
                      void loadSettings();
                    }}
                  />
                }
              />
            </View>
          </If>

          <If when={Boolean(snapshot()?.usingFallbackCredentials)}>
            <View
              testID="ai-fallback-credentials-notice"
              style={{
                padding: SPACE[12],
                borderRadius: RADIUS.sm,
                borderWidth: 1,
              }}
              class="bg-muted border-border"
            >
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {t("settings.ai.fallbackNotice")}
              </Text>
            </View>
          </If>

          {/* 2. 默认模型、网络代理与运行护栏 */}
          <Section title={t("settings.ai.generalTitle")} separated>
            <SectionRow
              first
              trailing={
                <AppMenu
                  entries={defaultModelEntries()}
                  onSelect={selectDefaultModel}
                  align="end"
                  trigger={
                    <MenuTrigger
                      testID="ai-default-model-trigger"
                      label={activeDefaultLabel()}
                      minWidth={180}
                    />
                  }
                />
              }
            >
              <Label text={t("settings.ai.defaultModel")} />
            </SectionRow>

            <SectionRow
              wrap
              trailing={
                <Input
                  testID="ai-proxy-input"
                  value={proxyDraft()}
                  onChange={(e) => proxyDraft.set(e.value)}
                  onBlur={commitProxy}
                  onSubmit={commitProxy}
                  placeholder={t("settings.ai.proxyPlaceholder")}
                  class={INPUT_CLASS}
                  style={{
                    width: 240,
                    maxWidth: "100%",
                    height: CONTROL.md,
                    borderRadius: RADIUS.sm,
                    paddingHorizontal: SPACE[8],
                    fontSize: FONT_SIZE.caption,
                    fontFamily: MONO,
                  }}
                />
              }
            >
              <Label
                text={t("settings.ai.proxy")}
                hint={t("settings.ai.proxyHint")}
              />
            </SectionRow>

            <SectionRow
              trailing={
                <Btn
                  testID="ai-open-config-btn"
                  size="sm"
                  icon="externalLink"
                  label={t("settings.ai.openConfigFile")}
                  onPress={() => void openConfigFile()}
                />
              }
            >
              <Label
                text={t("settings.ai.configFile")}
                hint={t("settings.ai.configFileHint")}
              />
            </SectionRow>
          </Section>

          {/* 3. 服务商列表与预设种子 */}
          <Section
            title={t("settings.ai.providersTitle")}
            separated
            trailing={
              <AppMenu
                entries={presetMenuEntries()}
                onSelect={addProviderByPresetId}
                align="end"
                trigger={
                  <MenuTrigger
                    testID="ai-add-provider-btn"
                    label={t("settings.ai.addProvider")}
                    minWidth={128}
                  />
                }
              />
            }
          >
            <If when={(config().providers ?? []).length === 0}>
              <View style={{ paddingTop: SPACE[8], paddingBottom: SPACE[8] }}>
                <Text
                  testID="ai-providers-empty"
                  style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                  class="text-muted-foreground"
                >
                  {t("settings.ai.emptyProviders")}
                </Text>
              </View>
            </If>

            <Each of={config().providers ?? []} key={(p) => p.id}>
              {(providerSignal, idx) => {
                const p = () => providerSignal();
                const pid = p().id;
                const isLast = () => idx() === (config().providers ?? []).length - 1;
                const editingName = signal(false);
                const providerName = computed(() => p().name ?? "");
                const providerBaseUrl = computed(() => p().baseUrl);
                const nameDraft = linkedSignal(() => providerName());
                const baseUrlDraft = linkedSignal(() => providerBaseUrl());

                const credStatus = () => snapshot()?.credentials[pid];
                const probe = () => probeStates()[pid];
                const keyErr = () => keyErrors()[pid];
                const isFetching = () => fetchingProviderId() === pid;

                const commitName = () => {
                  editingName.set(false);
                  const trimmed = nameDraft().trim();
                  if (!trimmed) {
                    nameDraft.set(p().name ?? "");
                    return;
                  }
                  if (trimmed !== nameDraft()) nameDraft.set(trimmed);
                  if (trimmed === (p().name ?? "")) return;
                  updateProvider(pid, { name: trimmed });
                };
                const commitBaseUrl = () => {
                  const trimmed = baseUrlDraft().trim().replace(/\/+$/, "");
                  if (trimmed !== baseUrlDraft()) baseUrlDraft.set(trimmed);
                  if (trimmed === p().baseUrl) return;
                  updateProvider(pid, { baseUrl: trimmed });
                };

                const probeFailureText = () => {
                  const pr = probe();
                  if (!pr) return t("settings.ai.testFailed");
                  const raw = pr.error || pr.result?.error || (pr.result?.status ? `HTTP ${pr.result.status}` : "");
                  const code = pr.result?.errorCode ?? undefined;
                  if (!code && !raw) return t("settings.ai.testFailed");
                  return t(resolveAiErrorInfo(code, raw).messageKey);
                };

                return (
                  <View
                    testID={`ai-provider-${pid}`}
                    style={{
                      paddingTop: SPACE[16],
                      paddingBottom: isLast() ? SPACE[4] : SPACE[16],
                      borderBottomWidth: isLast() ? 0 : 1,
                      gap: SPACE[12],
                    }}
                    class="border-border"
                  >
                    {/* 顶行：小标题（悬停高光、点击原位编辑，C3）+ 删除（已移除协议分段控件 D2/C1） */}
                    <View
                      style={{
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[8],
                      }}
                    >
                      <If when={!editingName()}>
                        <View
                          testID={`ai-provider-name-display-${pid}`}
                          onPress={() => {
                            nameDraft.set(p().name ?? "");
                            editingName.set(true);
                          }}
                          class={`hover:bg-muted ${FOCUS_RING}`}
                          style={{
                            flex: 1,
                            minWidth: 0,
                            height: CONTROL.md,
                            borderRadius: RADIUS.sm,
                            paddingHorizontal: SPACE[6],
                            justifyContent: "center",
                            ...colorTransition(),
                          }}
                        >
                          <Text
                            style={{
                              fontSize: FONT_SIZE.body,
                              lineHeight: LINE_HEIGHT.body,
                              fontWeight: FONT_WEIGHT.semibold,
                              numberOfLines: 1,
                              textOverflow: "ellipsis",
                            }}
                            class="text-foreground"
                          >
                            {p().name || p().id}
                          </Text>
                        </View>
                      </If>
                      <If when={editingName()}>
                        <Input
                          testID={`ai-provider-name-${pid}`}
                          autoFocus
                          value={nameDraft()}
                          onChange={(e) => nameDraft.set(e.value)}
                          onBlur={commitName}
                          onSubmit={commitName}
                          placeholder={t("settings.ai.providerName")}
                          class={INPUT_CLASS}
                          style={{
                            flex: 1,
                            minWidth: 0,
                            height: CONTROL.md,
                            borderRadius: RADIUS.sm,
                            paddingHorizontal: SPACE[8],
                            fontSize: FONT_SIZE.body,
                            fontWeight: FONT_WEIGHT.semibold,
                          }}
                        />
                      </If>
                      <IconBtn
                        testID={`ai-provider-remove-${pid}`}
                        icon="trash"
                        tooltip={tip(t("settings.ai.removeProvider"))}
                        onPress={() =>
                          pendingDelete.set({
                            kind: "provider",
                            providerId: pid,
                            name: p().name || pid,
                            isDefault: config().defaultProvider === pid,
                          })
                        }
                      />
                    </View>

                    {/* Base URL */}
                    <View
                      style={{
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[12],
                      }}
                    >
                      <Text
                        style={{
                          width: 72,
                          fontSize: FONT_SIZE.caption,
                          lineHeight: LINE_HEIGHT.caption,
                          numberOfLines: 1,
                          textOverflow: "ellipsis",
                        }}
                        class="text-secondary-foreground"
                      >
                        {t("settings.ai.baseUrl")}
                      </Text>
                      <Input
                        testID={`ai-provider-url-${pid}`}
                        value={baseUrlDraft()}
                        onChange={(e) => baseUrlDraft.set(e.value)}
                        onBlur={commitBaseUrl}
                        onSubmit={commitBaseUrl}
                        placeholder="https://api.openai.com/v1"
                        class={INPUT_CLASS}
                        style={{
                          flex: 1,
                          minWidth: 0,
                          height: CONTROL.md,
                          borderRadius: RADIUS.sm,
                          paddingHorizontal: SPACE[8],
                          fontSize: FONT_SIZE.caption,
                          fontFamily: MONO,
                        }}
                      />
                    </View>

                    {/* API Key + 清除 + 测试连接 */}
                    <View
                      style={{
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[12],
                      }}
                    >
                      <Text
                        style={{
                          width: 72,
                          fontSize: FONT_SIZE.caption,
                          lineHeight: LINE_HEIGHT.caption,
                          numberOfLines: 1,
                          textOverflow: "ellipsis",
                        }}
                        class="text-secondary-foreground"
                      >
                        {t("settings.ai.apiKey")}
                      </Text>
                      <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                        <Input
                          testID={`ai-provider-key-${pid}`}
                          masked
                          value={keyDrafts()[pid] ?? ""}
                          onChange={(e) =>
                            keyDrafts.set({ ...keyDrafts(), [pid]: e.value })
                          }
                          onBlur={() => {
                            const val = keyDrafts()[pid] ?? "";
                            if (val.trim()) void saveApiKey(pid, val);
                          }}
                          onSubmit={() => {
                            const val = keyDrafts()[pid] ?? "";
                            if (val.trim()) void saveApiKey(pid, val);
                          }}
                          placeholder={t(keyPlaceholderKey(credStatus()))}
                          class={INPUT_CLASS}
                          style={{
                            flex: 1,
                            minWidth: 0,
                            height: CONTROL.md,
                            borderRadius: RADIUS.sm,
                            paddingHorizontal: SPACE[8],
                            fontSize: FONT_SIZE.caption,
                            fontFamily: MONO,
                          }}
                        />
                        <If when={Boolean(credStatus()?.hasApiKey && credStatus()?.source !== "env")}>
                          <Btn
                            testID={`ai-provider-clear-key-${pid}`}
                            size="sm"
                            variant="ghost"
                            label={t("settings.ai.clearKey")}
                            onPress={() => void clearApiKey(pid)}
                          />
                        </If>
                        <Btn
                          testID={`ai-provider-test-${pid}`}
                          size="sm"
                          disabled={Boolean(probe()?.busy)}
                          label={probe()?.busy ? t("settings.ai.testing") : t("settings.ai.testConnection")}
                          onPress={() => void runConnectionTest(p())}
                        />
                      </View>
                    </View>

                    {/* API Key 原位保存失败提示（B2：成功静默，失败原位红字） */}
                    <If when={Boolean(keyErr())}>
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
                        <View style={{ width: 72 }} />
                        <View style={{ flex: 1, minWidth: 0 }}>
                          <ErrorDisplay
                            testID={`ai-provider-key-error-${pid}`}
                            error={keyErr()}
                          />
                        </View>
                      </View>
                    </If>

                    {/* 原位连通性测试反馈（C5 去毫秒数，A5 白话错误原因） */}
                    <If when={Boolean(probe() && !probe()?.busy)}>
                      <View
                        testID={`ai-provider-probe-result-${pid}`}
                        style={{
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[12],
                        }}
                      >
                        <View style={{ width: 72 }} />
                        <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                        <If when={Boolean(probe()?.result?.ok)}>
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                            <Icon name="circleCheck" size="sm" tone="chart-2" />
                            <Text
                              style={{
                                fontSize: FONT_SIZE.caption,
                                lineHeight: LINE_HEIGHT.caption,
                                fontVariant: ["tabular-nums"],
                              }}
                              class="text-secondary-foreground"
                            >
                              {probe()?.result?.modelCount != null
                                ? t("settings.ai.testOkModels", {
                                    count: probe()!.result!.modelCount!,
                                  })
                                : t("settings.ai.testOk")}
                            </Text>
                          </View>
                        </If>
                        <If when={Boolean(!probe()?.result?.ok)}>
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flex: 1, minWidth: 0 }}>
                            <Icon name="circleAlert" size="sm" tone="destructive" />
                            <Text
                              style={{
                                fontSize: FONT_SIZE.caption,
                                lineHeight: LINE_HEIGHT.caption,
                                flex: 1,
                                minWidth: 0,
                              }}
                              class="text-destructive"
                            >
                              {probeFailureText()}
                            </Text>
                          </View>
                        </If>
                        </View>
                      </View>
                    </If>

                    {/* 模型列表管理：拉取勾选 + 手动输入（统一 SPACE[12] 间距和 CONTROL.md 高度，C2） */}
                    <View style={{ gap: SPACE[8], marginTop: SPACE[4] }}>
                      <View
                        style={{
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[12],
                        }}
                      >
                        <Text
                          style={{
                            width: 72,
                            fontSize: FONT_SIZE.caption,
                            lineHeight: LINE_HEIGHT.caption,
                            numberOfLines: 1,
                            textOverflow: "ellipsis",
                          }}
                          class="text-secondary-foreground"
                        >
                          {t("settings.ai.models")}
                        </Text>
                        <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                          <Input
                            testID={`ai-provider-add-model-input-${pid}`}
                            value={manualModelDrafts()[pid] ?? ""}
                            onChange={(e) =>
                              manualModelDrafts.set({ ...manualModelDrafts(), [pid]: e.value })
                            }
                            onSubmit={() => addManualModel(p())}
                            placeholder={t("settings.ai.addModelPlaceholder")}
                            class={INPUT_CLASS}
                            style={{
                              flex: 1,
                              minWidth: 0,
                              height: CONTROL.md,
                              borderRadius: RADIUS.sm,
                              paddingHorizontal: SPACE[8],
                              fontSize: FONT_SIZE.caption,
                              fontFamily: MONO,
                            }}
                          />
                          <Btn
                            testID={`ai-provider-add-model-btn-${pid}`}
                            size="sm"
                            label={t("settings.ai.addModel")}
                            onPress={() => addManualModel(p())}
                          />
                          <Btn
                            testID={`ai-provider-fetch-models-${pid}`}
                            size="sm"
                            icon="download"
                            disabled={isFetching()}
                            label={
                              isFetching()
                                ? t("settings.ai.fetchingModels")
                                : t("settings.ai.fetchModels")
                            }
                            onPress={() => void runFetchModels(p())}
                          />
                        </View>
                      </View>

                      <If when={(p().models ?? []).length === 0}>
                        <View style={{ flexDirection: "row", gap: SPACE[12] }}>
                          <View style={{ width: 72 }} />
                          <Text
                            style={{
                              flex: 1,
                              minWidth: 0,
                              fontSize: FONT_SIZE.caption,
                              lineHeight: LINE_HEIGHT.caption,
                            }}
                            class="text-muted-foreground"
                          >
                            {t("settings.ai.emptyModels")}
                          </Text>
                        </View>
                      </If>

                      <If when={(p().models ?? []).length > 0}>
                        <View style={{ flexDirection: "row", gap: SPACE[12] }}>
                          <View style={{ width: 72 }} />
                          <View style={{ flex: 1, minWidth: 0, gap: SPACE[4] }}>
                          <Each of={p().models ?? []} key={(m) => m.id}>
                            {(modelSignal) => {
                              const m = () => modelSignal();
                              const mid = m().id;

                              return (
                                <View
                                  testID={`ai-model-row-${pid}-${mid}`}
                                  style={{
                                    minHeight: CONTROL.md,
                                    paddingLeft: SPACE[8],
                                    paddingRight: SPACE[4],
                                    borderRadius: RADIUS.sm,
                                    flexDirection: "row",
                                    alignItems: "center",
                                    gap: SPACE[8],
                                  }}
                                  class="bg-muted"
                                >
                                  <Text
                                    style={{
                                      flex: 1,
                                      minWidth: 0,
                                      fontSize: FONT_SIZE.caption,
                                      lineHeight: LINE_HEIGHT.caption,
                                      fontFamily: MONO,
                                      numberOfLines: 1,
                                      textOverflow: "ellipsis",
                                    }}
                                    class="text-foreground"
                                  >
                                    {m().id}
                                  </Text>

                                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                                    <Text
                                      style={{
                                        fontSize: FONT_SIZE.micro,
                                        lineHeight: LINE_HEIGHT.micro,
                                        numberOfLines: 1,
                                        textOverflow: "ellipsis",
                                      }}
                                      class="text-secondary-foreground"
                                    >
                                      {t("settings.ai.vision")}
                                    </Text>
                                    <Switch
                                      testID={`ai-model-vision-${pid}-${mid}`}
                                      checked={Boolean(m().vision)}
                                      onChange={(e) =>
                                        updateModel(pid, mid, { vision: e.checked })
                                      }
                                      trackClass={SWITCH_TRACK}
                                      thumbClass={SWITCH_THUMB}
                                    />
                                  </View>

                                  <IconBtn
                                    testID={`ai-model-remove-${pid}-${mid}`}
                                    icon="x"
                                    tooltip={tip(t("settings.ai.removeModel"))}
                                    onPress={() =>
                                      pendingDelete.set({
                                        kind: "model",
                                        providerId: pid,
                                        modelId: mid,
                                        name: mid,
                                        isDefault:
                                          config().defaultProvider === pid &&
                                          config().defaultModel === mid,
                                      })
                                    }
                                  />
                                </View>
                              );
                            }}
                          </Each>
                          </View>
                        </View>
                      </If>
                    </View>
                  </View>
                );
              }}
            </Each>
          </Section>
        </View>
      </If>

      <If when={Boolean(info().root) && !info().readOnly}>
        <Section title={t("settings.ai.skillsTitle")}>
          <SectionRow first>
            <WorkspaceSkillsRow />
          </SectionRow>
        </Section>
      </If>

      {/* 获取模型列表勾选导入弹窗（B6：SPACE[20] 内边距、右上角 ×、description 放服务商名、方形勾选框、已添加行无勾选框） */}
      <Modal
        open={Boolean(fetchModal())}
        onClose={() => fetchModal.set(undefined)}
        width={480}
      >
        <View
          testID="ai-fetch-models-modal"
          style={{ padding: SPACE[20], gap: SPACE[12] }}
        >
          <View style={{ flexDirection: "row", alignItems: "flex-start", gap: SPACE[8] }}>
            <View style={{ flex: 1, minWidth: 0 }}>
              <DialogHeader
                icon="download"
                title={t("settings.ai.fetchModalTitle")}
                description={fetchModal()?.providerName ?? ""}
              />
            </View>
            <IconBtn
              testID="ai-fetch-models-close-btn"
              icon="x"
              tooltip={tip(t("common.close"))}
              onPress={() => fetchModal.set(undefined)}
            />
          </View>

          <Input
            testID="ai-fetch-models-search"
            value={fetchFilter()}
            onChange={(e) => fetchFilter.set(e.value)}
            placeholder={t("settings.ai.fetchModalSearch")}
            class={INPUT_CLASS}
            style={{
              height: CONTROL.md,
              borderRadius: RADIUS.sm,
              paddingHorizontal: SPACE[8],
              fontSize: FONT_SIZE.caption,
            }}
          />

          <Scroll smoothWheel style={{ maxHeight: 320 }}>
            <View style={{ gap: SPACE[4] }}>
              <If when={filteredFetchedModels().length === 0}>
                <Text
                  style={{
                    padding: SPACE[12],
                    fontSize: FONT_SIZE.caption,
                    lineHeight: LINE_HEIGHT.caption,
                  }}
                  class="text-muted-foreground"
                >
                  {t("settings.ai.fetchModalEmpty")}
                </Text>
              </If>

              <Each of={filteredFetchedModels()} key={(m) => m.id}>
                {(itemSignal) => {
                  const item = () => itemSignal();
                  const already = () => Boolean(fetchModal()?.existingIds.has(item().id));
                  const checked = () => fetchSelected().has(item().id);

                  const toggle = () => {
                    if (already()) return;
                    const next = new Set(fetchSelected());
                    if (next.has(item().id)) next.delete(item().id);
                    else next.add(item().id);
                    fetchSelected.set(next);
                  };

                  return (
                    <View
                      testID={`ai-fetch-model-item-${item().id}`}
                      onPress={toggle}
                      class={already() ? "opacity-60" : `hover:bg-muted ${FOCUS_RING}`}
                      style={{
                        minHeight: CONTROL.md,
                        paddingHorizontal: SPACE[8],
                        borderRadius: RADIUS.sm,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[8],
                      }}
                    >
                      <If when={!already()}>
                        <View
                          class={
                            checked()
                              ? "bg-primary border border-primary"
                              : "bg-card border border-border"
                          }
                          style={{
                            width: SPACE[16],
                            height: SPACE[16],
                            borderRadius: RADIUS.xs,
                            alignItems: "center",
                            justifyContent: "center",
                            flexShrink: 0,
                          }}
                        >
                          <If when={checked()}>
                            <Icon name="check" size="sm" tone="primary-foreground" />
                          </If>
                        </View>
                      </If>
                      <Text
                        style={{
                          flex: 1,
                          minWidth: 0,
                          fontSize: FONT_SIZE.caption,
                          lineHeight: LINE_HEIGHT.caption,
                          fontFamily: MONO,
                          numberOfLines: 1,
                          textOverflow: "ellipsis",
                        }}
                        class={already() ? "text-muted-foreground" : "text-foreground"}
                      >
                        {item().id}
                      </Text>
                      <If when={item().vision && !already()}>
                        <Text
                          style={{
                            fontSize: FONT_SIZE.micro,
                            lineHeight: LINE_HEIGHT.micro,
                            numberOfLines: 1,
                            textOverflow: "ellipsis",
                          }}
                          class="text-muted-foreground"
                        >
                          {t("settings.ai.vision")}
                        </Text>
                      </If>
                      <If when={already()}>
                        <Text
                          style={{
                            fontSize: FONT_SIZE.micro,
                            lineHeight: LINE_HEIGHT.micro,
                            numberOfLines: 1,
                            textOverflow: "ellipsis",
                          }}
                          class="text-muted-foreground"
                        >
                          {t("settings.ai.fetchModalAlreadyAdded")}
                        </Text>
                      </If>
                    </View>
                  );
                }}
              </Each>
            </View>
          </Scroll>

          <View
            style={{
              flexDirection: "row",
              justifyContent: "flex-end",
              gap: SPACE[8],
              paddingTop: SPACE[8],
            }}
          >
            <Btn
              size="sm"
              variant="ghost"
              label={t("common.cancel")}
              onPress={() => fetchModal.set(undefined)}
            />
            <Btn
              testID="ai-fetch-models-import-btn"
              size="sm"
              variant="primary"
              disabled={fetchSelected().size === 0}
              label={t("settings.ai.fetchModalImport", { count: fetchSelected().size })}
              onPress={confirmImportFetchedModels}
            />
          </View>
        </View>
      </Modal>

      <ConfirmDeleteModal
        open={Boolean(pendingDelete())}
        onClose={() => pendingDelete.set(undefined)}
        testID="ai-delete-confirm-modal"
        confirmTestID="ai-delete-confirm-btn"
        cancelTestID="ai-delete-confirm-cancel"
        title={
          pendingDelete()?.kind === "provider"
            ? t("settings.ai.removeProviderTitle", { name: pendingDelete()!.name })
            : pendingDelete()?.kind === "model"
              ? t("settings.ai.removeModelTitle", { name: pendingDelete()!.name })
              : ""
        }
        description={
          pendingDelete()?.kind === "provider"
            ? pendingDelete()!.isDefault
              ? t("settings.ai.removeProviderDefaultDesc")
              : t("settings.ai.removeProviderDesc")
            : pendingDelete()?.kind === "model"
              ? pendingDelete()!.isDefault
                ? t("settings.ai.removeModelDefaultDesc")
                : t("settings.ai.removeModelDesc")
              : undefined
        }
        onConfirm={() => {
          const target = pendingDelete();
          pendingDelete.set(undefined);
          if (!target) return;
          if (target.kind === "provider") removeProvider(target.providerId);
          else removeModel(target.providerId, target.modelId);
        }}
      />
    </View>
  );
}

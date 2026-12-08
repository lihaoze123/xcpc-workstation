// Global right-side AI Companion Panel (Phase 12C §6.2 / §6.3, inspired by motty / dbx).
// Mounted once at the main window root (`App.tsx`); never mounted in `practice_bench` or `o11y`.
// Strictly obeys zero-interference (`aiEnabled === false` -> unmounted, zero background work)
// and design-system §4 / §8 guardrails.

import {
  cleanup,
  Clipboard,
  computed,
  effect,
  Image,
  Scroll,
  signal,
  Text,
  View,
  type ScrollRef,
} from "nsh";
import { Input, TextView } from "nsh/base";
import { titleBar as readTitleBar } from "nsh/desktop";
import { t, type MessageKey } from "../i18n";
import { Icon } from "../Icon";
import { Btn, Chevron, FOCUS_RING, IconBtn, tip } from "../kit";
import { EmptyState } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import {
  aiEnabled,
  aiMode,
  aiNewSessionNonce,
  aiPanelOpen,
  aiPanelWidth,
  aiRunning,
  clampAiPanelWidth,
  flushAllBeforeQuit,
  goSettings,
  preview,
  setAiMode,
  setAiPanelWidth,
  workspaceVersion,
  type AiExecutionMode,
} from "../store";
import { MONO, panelShadow } from "../theme";
import { TITLE_BAR } from "../TitleBar";
import { showToast } from "../Toast";
import {
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  LINE_HEIGHT,
  RADIUS,
  SPACE,
} from "../tokens";
import { AiTopBarButton } from "./AiTopBarButton";
import {
  applyAtCompletion,
  buildDisplayTimeline,
  extractAtQuery,
  extractSlashQuery,
  formatDurationMs,
  formatTokenCount,
  formatToolDisplay,
  type AiCompanionBridge,
  type DesktopAgentEvent,
  type LoadedSessionPayload,
  type PendingImage,
  type SessionSummary,
  type SkillSummary,
  type StartTurnPayload,
  type TimelineEntry,
  type ToolCardItem,
} from "./companionTypes";
import {
  flattenAvailableModels,
  normalizeAiConfig,
  parseAiReport,
  REASONING_EFFORTS,
  type AiConfig,
  type AiReasoningEffort,
  type AiSettingsSnapshot,
} from "./types";

const DEFAULT_COMPANION_BRIDGE: AiCompanionBridge = {
  getSettings: () => preview.aiGetSettingsAsync(),
  listSessions: () => preview.aiListSessionsAsync(),
  createSession: (p, m) => preview.aiCreateSessionAsync(p ?? null, m ?? null),
  loadSession: (sid) => preview.aiLoadSessionAsync(sid),
  deleteSession: (sid) => preview.aiDeleteSessionAsync(sid),
  listSkills: () => preview.aiListSkillsAsync(),
  listFiles: (q) => preview.aiListFilesAsync(q),
  startTurn: (reqJson) => preview.aiStartTurnAsync(reqJson),
  nextEvent: () => preview.aiNextEventAsync(),
  cancelTurn: () => preview.aiCancelTurn(),
  compactSession: (reqJson) => preview.aiCompactSessionAsync(reqJson),
  pickImage: () => preview.aiPickImageAsync({ title: t("ai.panel.attachImage") }),
  flushEditors: () => {
    flushAllBeforeQuit();
  },
  openAiSettings: () => goSettings("ai"),
};

function reasoningLabelKey(effort: AiReasoningEffort | undefined): MessageKey {
  switch (effort) {
    case "none":
      return "settings.ai.reasoning.none";
    case "low":
      return "settings.ai.reasoning.low";
    case "medium":
      return "settings.ai.reasoning.medium";
    case "high":
      return "settings.ai.reasoning.high";
    default:
      return "settings.ai.reasoning.default";
  }
}

function CompactTrigger(props: { testID: string; label: string; maxWidth?: number }) {
  return (
    <View
      testID={props.testID}
      class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={{
        height: CONTROL.sm,
        maxWidth: props.maxWidth ?? 160,
        paddingHorizontal: SPACE[6],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[4],
        ...colorTransition(),
      }}
    >
      <Text
        style={{
          fontSize: FONT_SIZE.micro,
          lineHeight: LINE_HEIGHT.micro,
          flexShrink: 1,
          numberOfLines: 1,
          textOverflow: "ellipsis",
        }}
        class="text-secondary-foreground"
      >
        {props.label}
      </Text>
      <Chevron />
    </View>
  );
}

function safeTitleBarRightInset(): number {
  try {
    return readTitleBar().right ?? 0;
  } catch {
    return 0;
  }
}

function ToolCallRow(props: { item: () => ToolCardItem }) {
  const expanded = signal(false);
  const copied = signal(false);

  const display = computed(() => formatToolDisplay(props.item().name, props.item().argsJson));
  const copyOutput = () => {
    const out = props.item().outputText;
    if (!out) return;
    void Clipboard.writeText(out);
    copied.set(true);
    setTimeout(() => copied.set(false), 1200);
  };

  return (
    <View
      testID={`ai-tool-card-${props.item().id}`}
      class="bg-card border border-border"
      style={{
        borderRadius: RADIUS.sm,
        overflow: "hidden",
      }}
    >
      {/* Compact single-line header: click to expand JSON args + output */}
      <View
        testID={`ai-tool-toggle-${props.item().id}`}
        onPress={() => expanded.set(!expanded())}
        class={`hover:bg-muted ${FOCUS_RING}`}
        style={{
          height: CONTROL.md,
          paddingHorizontal: SPACE[8],
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[6],
          ...colorTransition(),
        }}
      >
        <Icon
          name={expanded() ? "chevronDown" : "chevronRight"}
          size="sm"
          tone="muted-foreground"
        />
        <Text
          style={{
            fontSize: FONT_SIZE.caption,
            lineHeight: LINE_HEIGHT.caption,
            fontFamily: MONO,
            flexShrink: 0,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class="text-foreground"
        >
          {display().label}
        </Text>
        <If when={display().detail.length > 0}>
          <Text
            style={{
              flex: 1,
              minWidth: 0,
              fontSize: FONT_SIZE.micro,
              lineHeight: LINE_HEIGHT.micro,
              fontFamily: MONO,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
            class="text-muted-foreground"
          >
            {display().detail}
          </Text>
        </If>
        <If when={display().detail.length === 0}>
          <View style={{ flex: 1 }} />
        </If>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}>
          <If when={props.item().status === "ok"}>
            <Icon name="circleCheck" size="sm" tone="chart-2" />
          </If>
          <If when={props.item().status === "error"}>
            <Icon name="circleAlert" size="sm" tone="destructive" />
          </If>
          <If when={props.item().status === "running"}>
            <Icon name="activity" size="sm" tone="muted-foreground" />
          </If>
          <If when={props.item().durationMs > 0}>
            <Text
              style={{
                fontSize: FONT_SIZE.micro,
                lineHeight: LINE_HEIGHT.micro,
                fontVariant: ["tabular-nums"],
              }}
              class="text-muted-foreground"
            >
              {formatDurationMs(props.item().durationMs)}
            </Text>
          </If>
        </View>
      </View>

      {/* Inline rendered page thumbnail (render_page_png / read image) always visible */}
      <If when={Boolean(props.item().imageDataUri)}>
        <View
          testID={`ai-tool-image-${props.item().id}`}
          class="border-t border-border bg-muted"
          style={{
            padding: SPACE[8],
            alignItems: "flex-start",
          }}
        >
          <Image
            src={props.item().imageDataUri!}
            style={{ width: 200, height: 260, borderRadius: RADIUS.sm }}
          />
        </View>
      </If>

      {/* Expanded details: JSON args + bounded scrollable output */}
      <If when={expanded()}>
        <View
          class="border-t border-border bg-muted"
          style={{ padding: SPACE[8], gap: SPACE[6] }}
        >
          <If when={props.item().argsJson.trim().length > 0}>
            <Text
              style={{
                fontSize: FONT_SIZE.micro,
                lineHeight: LINE_HEIGHT.micro,
                fontFamily: MONO,
              }}
              class="text-muted-foreground"
            >
              {props.item().argsJson}
            </Text>
          </If>
          <If when={props.item().outputText.trim().length > 0}>
            <View style={{ gap: SPACE[4] }}>
              <View style={{ flexDirection: "row", justifyContent: "flex-end" }}>
                <Btn
                  size="sm"
                  variant="ghost"
                  label={copied() ? t("ai.panel.copied") : t("ai.panel.copy")}
                  onPress={copyOutput}
                />
              </View>
              <Scroll
                smoothWheel
                class="bg-card border border-border"
                style={{
                  maxHeight: 200,
                  borderRadius: RADIUS.sm,
                  padding: SPACE[8],
                }}
              >
                <Text
                  style={{
                    fontSize: FONT_SIZE.micro,
                    lineHeight: LINE_HEIGHT.micro,
                    fontFamily: MONO,
                  }}
                  class={props.item().status === "error" ? "text-destructive" : "text-foreground"}
                >
                  {props.item().outputText}
                </Text>
              </Scroll>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

/** Renders tool calls compactly: when > 3 steps exist, folds older completed steps behind one disclosure row. */
function ToolCallGroup(props: { tools: () => ToolCardItem[] }) {
  const showOlder = signal(false);

  const split = computed(() => {
    const all = props.tools();
    if (all.length <= 3) {
      return { older: [] as ToolCardItem[], recent: all };
    }
    // Keep the last 2 items always visible; fold earlier completed items (except image items).
    const cutoff = all.length - 2;
    const older: ToolCardItem[] = [];
    const recent: ToolCardItem[] = [];
    for (let i = 0; i < all.length; i += 1) {
      const item = all[i]!;
      if (i < cutoff && item.status !== "running" && !item.imageDataUri) {
        older.push(item);
      } else {
        recent.push(item);
      }
    }
    return { older, recent };
  });

  return (
    <View style={{ gap: SPACE[4] }}>
      <If when={split().older.length > 0}>
        <View
          testID="ai-tools-collapsed-toggle"
          onPress={() => showOlder.set(!showOlder())}
          class={`hover:bg-muted ${FOCUS_RING}`}
          style={{
            height: CONTROL.sm,
            paddingHorizontal: SPACE[8],
            borderRadius: RADIUS.sm,
            flexDirection: "row",
            alignItems: "center",
            gap: SPACE[6],
            alignSelf: "flex-start",
            ...colorTransition(),
          }}
        >
          <Icon
            name={showOlder() ? "chevronDown" : "chevronRight"}
            size="sm"
            tone="muted-foreground"
          />
          <Text
            style={{
              fontSize: FONT_SIZE.micro,
              lineHeight: LINE_HEIGHT.micro,
              fontVariant: ["tabular-nums"],
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
            class="text-muted-foreground"
          >
            {t("ai.panel.toolStepsCollapsed", { count: split().older.length })}
          </Text>
        </View>
      </If>

      <If when={showOlder() && split().older.length > 0}>
        <View style={{ gap: SPACE[4] }}>
          <Each of={split().older} key={(tc) => tc.id}>
            {(tc) => <ToolCallRow item={tc} />}
          </Each>
        </View>
      </If>

      <Each of={split().recent} key={(tc) => tc.id}>
        {(tc) => <ToolCallRow item={tc} />}
      </Each>
    </View>
  );
}

function ThinkingBlock(props: { text: () => string; active: () => boolean }) {
  const open = signal(false);
  return (
    <View style={{ gap: SPACE[4] }}>
      <View
        onPress={() => open.set(!open())}
        class={`hover:bg-muted ${FOCUS_RING}`}
        style={{
          alignSelf: "flex-start",
          paddingVertical: SPACE[2],
          paddingHorizontal: SPACE[6],
          borderRadius: RADIUS.sm,
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[6],
        }}
      >
        <Icon
          name={open() ? "chevronDown" : "chevronRight"}
          size="sm"
          tone="muted-foreground"
        />
        <Text
          style={{
            fontSize: FONT_SIZE.caption,
            lineHeight: LINE_HEIGHT.caption,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class="text-muted-foreground"
        >
          {props.active() ? t("ai.panel.thinkingActive") : t("ai.panel.thinking")}
        </Text>
      </View>
      <If when={open() && props.text().trim().length > 0}>
        <View
          class="border-l-2 border-border"
          style={{ paddingLeft: SPACE[12], paddingVertical: SPACE[2] }}
        >
          <Text
            style={{
              fontSize: FONT_SIZE.caption,
              lineHeight: LINE_HEIGHT.caption,
            }}
            class="text-muted-foreground"
          >
            {props.text()}
          </Text>
        </View>
      </If>
    </View>
  );
}

export interface AiCompanionPanelProps {
  /** Optional DI bridge for headless UI testing. */
  bridge?: AiCompanionBridge;
  /** Optional override for panel visibility in test harnesses. */
  open?: () => boolean;
  /** Optional override for close handler in test harnesses. */
  onClose?: () => void;
  /** Optional override for global enabled flag in test harnesses. */
  enabled?: () => boolean;
}

export function AiCompanionPanel(props: AiCompanionPanelProps) {
  const bridge = props.bridge ?? DEFAULT_COMPANION_BRIDGE;
  const isEnabled = props.enabled ?? (() => aiEnabled());
  const isOpen = props.open ?? (() => aiPanelOpen());
  const closePanel = props.onClose ?? (() => aiPanelOpen.set(false));

  const aiConfig = signal<AiConfig | undefined>(undefined);
  const sessions = signal<SessionSummary[]>([]);
  const activeSessionId = signal<string | undefined>(undefined);
  const activeSessionTitle = signal<string>("");
  const timeline = signal<TimelineEntry[]>([]);
  const skills = signal<SkillSummary[]>([]);
  const atFiles = signal<string[]>([]);

  const selectedProviderId = signal<string | undefined>(undefined);
  const selectedModelId = signal<string | undefined>(undefined);
  const selectedReasoning = signal<AiReasoningEffort>("default");

  const composerText = signal("");
  const pendingImages = signal<PendingImage[]>([]);
  const pausedAtStepLimit = signal(false);
  const compacting = signal(false);
  const editingUserMsgId = signal<string | undefined>(undefined);
  const editingUserText = signal("");
  const userScrolledUp = signal(false);

  // Drag resize state (commits width atomically on release).
  const dragWidth = signal<number | undefined>(undefined);
  let dragStartX = 0;
  let dragStartWidth = 380;
  let scrollViewportH = 500;
  let lastScrollY = 0;
  let turnGen = 0;

  // 30Hz coalesced buffer for high-frequency streaming deltas to avoid per-token Markdown reparses.
  let pendingThinking = "";
  let pendingText = "";
  const pendingArgs = new Map<string, string>();
  let flushTimer: ReturnType<typeof setTimeout> | undefined;

  function clearDeltaBuffer() {
    if (flushTimer !== undefined) {
      clearTimeout(flushTimer);
      flushTimer = undefined;
    }
    pendingThinking = "";
    pendingText = "";
    pendingArgs.clear();
  }
  cleanup(() => clearDeltaBuffer());

  let scrollRef: ScrollRef | undefined;

  const availableModels = computed(() =>
    flattenAvailableModels(aiConfig()?.providers ?? []),
  );

  const activeModelConfig = computed(() => {
    const cfg = aiConfig();
    if (!cfg) return undefined;
    const pid = selectedProviderId() ?? cfg.default_provider;
    const mid = selectedModelId() ?? cfg.default_model;
    const p = cfg.providers.find((x) => x.id === pid) ?? cfg.providers[0];
    if (!p) return undefined;
    return p.models.find((m) => m.id === mid) ?? p.models[0];
  });

  const activeProviderConfig = computed(() => {
    const cfg = aiConfig();
    if (!cfg) return undefined;
    const pid = selectedProviderId() ?? cfg.default_provider;
    return cfg.providers.find((x) => x.id === pid) ?? cfg.providers[0];
  });

  const activeModelLabel = computed(() => {
    const m = activeModelConfig();
    if (!m) return t("settings.ai.defaultModelNone");
    return m.name || m.id;
  });

  const visionEnabled = computed(() => Boolean(activeModelConfig()?.vision));

  const slashQuery = computed(() => extractSlashQuery(composerText()));
  const atToken = computed(() => extractAtQuery(composerText()));

  const slashItems = computed(() => {
    const q = slashQuery();
    if (q === null) return [];
    const builtins = [
      { id: "__compact__", label: "/compact", desc: t("ai.panel.slashCompact") },
      { id: "__new__", label: "/new", desc: t("ai.panel.slashNew") },
    ];
    const skillEntries = skills().map((s) => ({
      id: `skill:${s.name}`,
      label: `/${s.name}`,
      desc: s.description,
    }));
    const all = [...builtins, ...skillEntries];
    if (!q) return all;
    return all.filter(
      (it) =>
        it.label.toLowerCase().includes(q) || it.desc.toLowerCase().includes(q),
    );
  });

  function scrollToBottom(animated = false) {
    if (!scrollRef) return;
    scrollRef.scrollTo({ y: 999_999, animated });
    userScrolledUp.set(false);
  }

  async function refreshConfigAndSessions(switchToLatest: boolean) {
    try {
      const [cfgRes, sessRes, skillRes] = await Promise.all([
        bridge.getSettings(),
        bridge.listSessions(),
        bridge.listSkills(),
      ]);

      const cfgParsed = parseAiReport<AiSettingsSnapshot>(cfgRes);
      if (cfgParsed.ok) {
        const cfg = normalizeAiConfig(cfgParsed.data.config);
        aiConfig.set(cfg);
        if (!selectedProviderId() && cfg.default_provider) {
          selectedProviderId.set(cfg.default_provider);
        }
        if (!selectedModelId() && cfg.default_model) {
          selectedModelId.set(cfg.default_model);
        }
        const m = activeModelConfig();
        if (m?.reasoning_effort) {
          selectedReasoning.set(m.reasoning_effort);
        }
      }

      const skillParsed = parseAiReport<SkillSummary[]>(skillRes);
      if (skillParsed.ok) {
        skills.set(skillParsed.data);
      }

      const sessParsed = parseAiReport<SessionSummary[]>(sessRes);
      if (sessParsed.ok) {
        sessions.set(sessParsed.data);
        if (switchToLatest) {
          if (sessParsed.data.length > 0) {
            await selectSession(sessParsed.data[0]!.session_id);
          } else {
            activeSessionId.set(undefined);
            activeSessionTitle.set("");
            timeline.set([]);
            pausedAtStepLimit.set(false);
          }
        }
      }
    } catch {
      // Best-effort refresh.
    }
  }

  async function selectSession(sessionId: string) {
    if (aiRunning()) {
      stopActiveTurn();
    }
    const res = await bridge.loadSession(sessionId);
    const parsed = parseAiReport<LoadedSessionPayload>(res);
    if (!parsed.ok) {
      showToast({ tone: "issues", text: parsed.error });
      return;
    }
    activeSessionId.set(parsed.data.record.summary.session_id);
    activeSessionTitle.set(parsed.data.record.summary.title || "");
    timeline.set(buildDisplayTimeline(parsed.data.record.events, parsed.data.blobs));
    pausedAtStepLimit.set(false);
    editingUserMsgId.set(undefined);
    lastScrollY = 0;
    userScrolledUp.set(false);
    queueMicrotask(() => scrollToBottom(false));
  }

  async function startNewSession() {
    if (aiRunning()) {
      stopActiveTurn();
    }
    activeSessionId.set(undefined);
    activeSessionTitle.set("");
    timeline.set([]);
    pausedAtStepLimit.set(false);
    editingUserMsgId.set(undefined);
    pendingImages.set([]);
    lastScrollY = 0;
    userScrolledUp.set(false);
  }

  async function deleteCurrentSession() {
    const sid = activeSessionId();
    if (!sid) {
      timeline.set([]);
      return;
    }
    if (aiRunning()) {
      stopActiveTurn();
    }
    const res = await bridge.deleteSession(sid);
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error || "删除会话失败" });
      return;
    }
    activeSessionId.set(undefined);
    activeSessionTitle.set("");
    timeline.set([]);
    pausedAtStepLimit.set(false);
    await refreshConfigAndSessions(false);
  }

  // Track workspace changes and panel open state outside effect tracking loops.
  let lastWsVer = -1;
  let lastNewNonce = aiNewSessionNonce();
  let initialized = false;
  effect(() => {
    const enabled = isEnabled();
    const open = isOpen();
    const wsVer = workspaceVersion();
    const nonce = aiNewSessionNonce();

    if (!enabled) {
      initialized = false;
      return;
    }
    if (lastWsVer !== -1 && wsVer !== lastWsVer) {
      stopActiveTurn();
      lastWsVer = wsVer;
      if (open) {
        queueMicrotask(() => void refreshConfigAndSessions(true));
      } else {
        initialized = false;
      }
      return;
    }
    lastWsVer = wsVer;

    if (nonce !== lastNewNonce) {
      lastNewNonce = nonce;
      queueMicrotask(() => void startNewSession());
    }

    if (open && !initialized) {
      initialized = true;
      queueMicrotask(() => void refreshConfigAndSessions(true));
    }
  });

  // `@` file completion query effect.
  effect(() => {
    const tok = atToken();
    if (!tok || !isOpen() || !isEnabled()) {
      atFiles.set([]);
      return;
    }
    const q = tok.query;
    queueMicrotask(() => {
      void bridge.listFiles(q).then((res) => {
        const parsed = parseAiReport<string[]>(res);
        if (parsed.ok) atFiles.set(parsed.data);
      });
    });
  });

  async function ensureActiveSession(): Promise<string | undefined> {
    const existing = activeSessionId();
    if (existing) return existing;
    const p = activeProviderConfig();
    const m = activeModelConfig();
    const res = await bridge.createSession(p?.id, m?.id);
    const parsed = parseAiReport<SessionSummary>(res);
    if (!parsed.ok) {
      showToast({ tone: "issues", text: parsed.error });
      return undefined;
    }
    activeSessionId.set(parsed.data.session_id);
    return parsed.data.session_id;
  }

  function ensureStreamingAssistant(list: TimelineEntry[]) {
    let last = list[list.length - 1];
    if (!last || last.kind !== "assistant" || !last.streaming) {
      last = {
        kind: "assistant",
        id: `stream-${Date.now()}`,
        thinking: "",
        thinkingActive: false,
        tools: [],
        text: "",
        streaming: true,
      };
      list.push(last);
    } else {
      last = { ...last, tools: [...last.tools] };
      list[list.length - 1] = last;
    }
    return last;
  }

  function flushPendingDeltas() {
    if (flushTimer !== undefined) {
      clearTimeout(flushTimer);
      flushTimer = undefined;
    }
    if (!pendingThinking && !pendingText && pendingArgs.size === 0) return;

    const list = [...timeline()];
    const a = ensureStreamingAssistant(list);
    if (pendingThinking) {
      a.thinking += pendingThinking;
      a.thinkingActive = true;
      pendingThinking = "";
    }
    if (pendingText) {
      a.thinkingActive = false;
      a.text += pendingText;
      pendingText = "";
    }
    if (pendingArgs.size > 0) {
      for (const [id, delta] of pendingArgs) {
        const idx = a.tools.findIndex((x) => x.id === id);
        if (idx >= 0) {
          const cur = a.tools[idx]!;
          a.tools[idx] = { ...cur, argsJson: cur.argsJson + delta };
        }
      }
      pendingArgs.clear();
    }

    timeline.set(list);
    if (!userScrolledUp()) {
      queueMicrotask(() => scrollToBottom(false));
    }
  }

  function scheduleDeltaFlush() {
    if (flushTimer !== undefined) return;
    flushTimer = setTimeout(() => {
      flushTimer = undefined;
      flushPendingDeltas();
    }, 33);
  }

  function stopActiveTurn() {
    turnGen += 1;
    flushPendingDeltas();
    clearDeltaBuffer();
    bridge.cancelTurn();
    const list = [...timeline()];
    const last = list[list.length - 1];
    if (last && last.kind === "assistant" && last.streaming) {
      list[list.length - 1] = {
        ...last,
        streaming: false,
        thinkingActive: false,
        tools: last.tools.map((tc) =>
          tc.status === "running"
            ? { ...tc, status: "error", outputText: tc.outputText || t("ai.panel.stopped") }
            : tc,
        ),
      };
      timeline.set(list);
    }
    aiRunning.set(false);
  }

  function applyStreamEvent(ev: DesktopAgentEvent) {
    if (ev.type === "thinking_delta") {
      pendingThinking += ev.delta;
      scheduleDeltaFlush();
      return;
    }
    if (ev.type === "text_delta") {
      pendingText += ev.delta;
      scheduleDeltaFlush();
      return;
    }
    if (ev.type === "tool_call_args_delta") {
      pendingArgs.set(ev.id, (pendingArgs.get(ev.id) ?? "") + ev.delta);
      scheduleDeltaFlush();
      return;
    }

    // Flush any buffered deltas before applying structural events to preserve ordering.
    flushPendingDeltas();

    const list = [...timeline()];
    const last = list[list.length - 1];
    const ensureAssistant = () => ensureStreamingAssistant(list);

    switch (ev.type) {
      case "tool_call_start": {
        const a = ensureAssistant();
        a.thinkingActive = false;
        if (!a.tools.some((x) => x.id === ev.id)) {
          a.tools.push({
            id: ev.id,
            name: ev.name,
            argsJson: "",
            status: "running",
            outputText: "",
            durationMs: 0,
          });
        }
        break;
      }
      case "tool_exec_start": {
        const a = ensureAssistant();
        const idx = a.tools.findIndex((x) => x.id === ev.id);
        if (idx >= 0) {
          const cur = a.tools[idx]!;
          a.tools[idx] = { ...cur, argsJson: ev.args_json, status: "running" };
        } else {
          a.tools.push({
            id: ev.id,
            name: ev.name,
            argsJson: ev.args_json,
            status: "running",
            outputText: "",
            durationMs: 0,
          });
        }
        break;
      }
      case "tool_exec_finish": {
        const a = ensureAssistant();
        const idx = a.tools.findIndex((x) => x.id === ev.id);
        if (idx >= 0) {
          const cur = a.tools[idx]!;
          a.tools[idx] = {
            ...cur,
            status: ev.ok ? "ok" : "error",
            outputText: ev.output_text,
            durationMs: ev.duration_ms,
            imageDataUri: ev.image_data_uri ?? cur.imageDataUri,
          };
        }
        break;
      }
      case "usage": {
        const a = ensureAssistant();
        a.inputTokens = (a.inputTokens ?? 0) + ev.input_tokens;
        a.outputTokens = (a.outputTokens ?? 0) + ev.output_tokens;
        break;
      }
      case "turn_complete": {
        if (last && last.kind === "assistant") {
          list[list.length - 1] = {
            ...last,
            streaming: false,
            thinkingActive: false,
            durationMs: ev.duration_ms,
            inputTokens: ev.input_tokens || last.inputTokens,
            outputTokens: ev.output_tokens || last.outputTokens,
          };
        }
        pausedAtStepLimit.set(ev.paused_at_step_limit);
        break;
      }
      case "error": {
        if (last && last.kind === "assistant" && last.streaming) {
          list[list.length - 1] = { ...last, streaming: false, thinkingActive: false };
        }
        list.push({
          kind: "error",
          id: `err-${Date.now()}`,
          message: ev.message,
        });
        break;
      }
    }

    timeline.set(list);
    if (!userScrolledUp()) {
      queueMicrotask(() => scrollToBottom(false));
    }
  }

  async function pumpEvents(gen: number) {
    aiRunning.set(true);
    try {
      while (true) {
        const line = await bridge.nextEvent();
        if (gen !== turnGen) break;
        if (line === null) break;
        try {
          const ev = JSON.parse(line) as DesktopAgentEvent;
          applyStreamEvent(ev);
          if (ev.type === "turn_complete" || ev.type === "error") {
            break;
          }
        } catch {
          // Ignore malformed event line.
        }
      }
    } finally {
      if (gen === turnGen) {
        flushPendingDeltas();
        aiRunning.set(false);
        await refreshConfigAndSessions(false);
      }
    }
  }

  async function runCompact() {
    const sid = activeSessionId();
    if (!sid || compacting() || aiRunning()) return;
    compacting.set(true);
    try {
      const res = await bridge.compactSession(
        JSON.stringify({
          sessionId: sid,
          providerId: activeProviderConfig()?.id,
          modelId: activeModelConfig()?.id,
        }),
      );
      const parsed = parseAiReport<{ summary: string }>(res);
      if (!parsed.ok) {
        showToast({ tone: "issues", text: parsed.error });
        return;
      }
      timeline.set([
        ...timeline(),
        { kind: "compact", id: `compact-${Date.now()}`, summary: parsed.data.summary },
      ]);
      showToast({ tone: "success", text: t("ai.panel.compactDone") });
    } finally {
      compacting.set(false);
    }
  }

  async function launchTurn(opts: {
    userText?: string;
    images?: PendingImage[];
    editMessageId?: string;
  }) {
    if (aiRunning()) return;
    bridge.flushEditors?.();

    const sid = await ensureActiveSession();
    if (!sid) return;

    pausedAtStepLimit.set(false);

    if (opts.editMessageId) {
      const idx = timeline().findIndex(
        (e) => e.kind === "user" && e.id === opts.editMessageId,
      );
      const prefix = idx >= 0 ? timeline().slice(0, idx) : timeline();
      timeline.set([
        ...prefix,
        {
          kind: "user",
          id: opts.editMessageId,
          text: opts.userText ?? "",
          imageUris: [],
        },
      ]);
    } else if (opts.userText !== undefined) {
      if (!activeSessionTitle()) {
        activeSessionTitle.set(opts.userText.slice(0, 24));
      }
      timeline.set([
        ...timeline(),
        {
          kind: "user",
          id: `u-${Date.now()}`,
          text: opts.userText,
          imageUris: (opts.images ?? []).map((i) => i.dataUri),
        },
      ]);
    }

    const payload: StartTurnPayload = {
      sessionId: sid,
      userText: opts.userText,
      images: (opts.images ?? []).map((i) => ({
        mimeType: i.mimeType,
        dataBase64: i.dataBase64,
      })),
      editMessageId: opts.editMessageId,
      mode: aiMode(),
      providerId: activeProviderConfig()?.id,
      modelId: activeModelConfig()?.id,
      reasoningEffort: selectedReasoning(),
    };

    const res = await bridge.startTurn(JSON.stringify(payload));
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error || "启动 AI 回合失败" });
      return;
    }
    const myGen = ++turnGen;
    queueMicrotask(() => scrollToBottom(false));
    void pumpEvents(myGen);
  }

  function handleSend() {
    if (aiRunning()) {
      stopActiveTurn();
      return;
    }
    const raw = composerText().trim();
    const imgs = pendingImages();
    if (!raw && imgs.length === 0) return;

    if (raw === "/compact") {
      composerText.set("");
      void runCompact();
      return;
    }
    if (raw === "/new") {
      composerText.set("");
      void startNewSession();
      return;
    }

    composerText.set("");
    pendingImages.set([]);
    void launchTurn({ userText: raw, images: imgs });
  }

  function selectSlashItem(id: string) {
    if (id === "__compact__") {
      composerText.set("");
      void runCompact();
      return;
    }
    if (id === "__new__") {
      composerText.set("");
      void startNewSession();
      return;
    }
    if (id.startsWith("skill:")) {
      const skillName = id.slice("skill:".length);
      composerText.set(`请加载并使用技能 ${skillName}：`);
    }
  }

  function selectAtFile(relPath: string) {
    const tok = atToken();
    if (!tok) return;
    composerText.set(applyAtCompletion(composerText(), tok.startIndex, relPath));
    atFiles.set([]);
  }

  async function pickAttachment() {
    if (!visionEnabled()) return;
    const res = await bridge.pickImage();
    const parsed = parseAiReport<{
      cancelled: boolean;
      name?: string;
      mimeType?: string;
      dataBase64?: string;
    }>(res);
    if (!parsed.ok) {
      showToast({ tone: "issues", text: parsed.error });
      return;
    }
    if (parsed.data.cancelled || !parsed.data.dataBase64 || !parsed.data.mimeType) return;
    const item: PendingImage = {
      id: `img-${Date.now()}`,
      name: parsed.data.name ?? "image.png",
      mimeType: parsed.data.mimeType,
      dataBase64: parsed.data.dataBase64,
      dataUri: `data:${parsed.data.mimeType};base64,${parsed.data.dataBase64}`,
    };
    pendingImages.set([...pendingImages(), item]);
  }

  const historyMenuEntries = computed<MenuEntry[]>(() => {
    const list = sessions();
    if (list.length === 0) {
      return [{ id: "__empty__", label: t("ai.panel.historyEmpty"), disabled: true }];
    }
    return list.map((s) => ({
      id: s.session_id,
      label: s.title || t("ai.panel.newSession"),
      checked: s.session_id === activeSessionId(),
      note: String(s.message_count),
    }));
  });

  const modelMenuEntries = computed<MenuEntry[]>(() => {
    const list = availableModels();
    if (list.length === 0) {
      return [{ id: "__cfg__", label: t("ai.panel.configureModel") }];
    }
    const entries: MenuEntry[] = [];
    let lastProvider = "";
    for (const m of list) {
      if (m.providerName !== lastProvider) {
        entries.push({ header: true, id: `h:${m.providerId}`, label: m.providerName });
        lastProvider = m.providerName;
      }
      entries.push({
        id: m.key,
        label: m.modelName,
        checked:
          activeProviderConfig()?.id === m.providerId &&
          activeModelConfig()?.id === m.modelId,
      });
    }
    return entries;
  });

  const modeMenuEntries = computed<MenuEntry[]>(() => [
    {
      id: "agent",
      label: t("ai.panel.modeAgent"),
      checked: aiMode() === "agent",
    },
    {
      id: "ask",
      label: t("ai.panel.modeAsk"),
      checked: aiMode() === "ask",
    },
  ]);

  const reasoningEntries = computed<MenuEntry[]>(() =>
    REASONING_EFFORTS.map((level) => ({
      id: level,
      label: t(reasoningLabelKey(level)),
      checked: selectedReasoning() === level,
    })),
  );

  const panelWidth = () => dragWidth() ?? aiPanelWidth();

  return (
    <If when={isEnabled() && isOpen()}>
      <View
        testID="ai-companion-panel"
        class="bg-background"
        style={{
          width: panelWidth(),
          flexShrink: 0,
          flexDirection: "column",
          height: "100%",
        }}
      >
        {/* Top chrome strip matching TitleBar height so OS window controls (— □ ×) never overlap panel buttons */}
        <View
          desktop={{ windowDrag: true }}
          style={{
            height: TITLE_BAR,
            flexShrink: 0,
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "flex-end",
            paddingRight: safeTitleBarRightInset() + SPACE[12],
          }}
        >
          <AiTopBarButton inPanelChrome />
        </View>

        <View
          style={{
            flex: 1,
            minHeight: 0,
            flexDirection: "row",
          }}
        >
          {/* Left draggable resize handle (320..560pt, commits width on release) */}
          <View
            testID="ai-panel-resize-handle"
            class="hover:bg-primary/20"
            style={{
              width: 4,
              height: "100%",
              cursor: "ew-resize",
            }}
            onStartShouldSetResponder={() => true}
            onResponderGrant={(e) => {
              dragStartX = e.pageX;
              dragStartWidth = panelWidth();
            }}
            onResponderMove={(e) => {
              dragWidth.set(clampAiPanelWidth(dragStartWidth + (dragStartX - e.pageX)));
            }}
            onResponderRelease={() => {
              const finalW = dragWidth();
              dragWidth.set(undefined);
              if (finalW !== undefined) setAiPanelWidth(finalW);
            }}
            onResponderTerminate={() => {
              dragWidth.set(undefined);
            }}
          />

          {/* Main vertical 3-part panel card matching InsetPanel geometry */}
          <View
            class="bg-card border border-border"
            style={{
              flex: 1,
              minWidth: 0,
              minHeight: 0,
              flexDirection: "column",
              marginTop: SPACE[8],
              marginRight: SPACE[8],
              marginBottom: SPACE[8],
              borderRadius: RADIUS.lg,
              overflow: "hidden",
              boxShadow: panelShadow(),
            }}
          >
          {/* 1. Panel Header */}
          <View
            class="border-b border-border"
            style={{
              height: CONTROL.lg + SPACE[8],
              paddingHorizontal: SPACE[12],
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[6],
            }}
          >
            <Text
              testID="ai-panel-header-title"
              style={{
                flex: 1,
                minWidth: 0,
                fontSize: FONT_SIZE.body,
                lineHeight: LINE_HEIGHT.body,
                fontWeight: FONT_WEIGHT.semibold,
                numberOfLines: 1,
                textOverflow: "ellipsis",
              }}
              class="text-foreground"
            >
              {activeSessionTitle() || t("ai.panel.title")}
            </Text>
            <IconBtn
              testID="ai-panel-new-btn"
              icon="plus"
              tooltip={tip(t("ai.panel.newSession"))}
              onPress={() => void startNewSession()}
            />
            <AppMenu
              entries={historyMenuEntries()}
              onSelect={(id) => {
                if (id !== "__empty__") void selectSession(id);
              }}
              align="end"
              trigger={
                <View
                  testID="ai-panel-history-btn"
                  tooltip={tip(t("ai.panel.history"))}
                  class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                  style={{
                    width: CONTROL.sm,
                    height: CONTROL.sm,
                    borderRadius: RADIUS.sm,
                    alignItems: "center",
                    justifyContent: "center",
                    ...colorTransition(),
                  }}
                >
                  <Icon name="history" size="sm" tone="secondary-foreground" />
                </View>
              }
            />
            <IconBtn
              testID="ai-panel-delete-btn"
              icon="trash"
              tooltip={tip(t("ai.panel.deleteSession"))}
              onPress={() => void deleteCurrentSession()}
            />
            <IconBtn
              testID="ai-panel-close-btn"
              icon="x"
              tooltip={tip(t("ai.panel.close"), "mod+j")}
              onPress={closePanel}
            />
          </View>

          {/* 2. Conversation Message Stream */}
          <View style={{ flex: 1, minHeight: 0, position: "relative" }}>
            <If when={availableModels().length === 0}>
              <View testID="ai-panel-no-model" style={{ flex: 1 }}>
                <EmptyState
                  icon="bot"
                  title={t("ai.panel.noModelTitle")}
                  hint={t("ai.panel.noModelDesc")}
                  action={
                    <Btn
                      testID="ai-panel-configure-btn"
                      variant="primary"
                      label={t("ai.panel.configureModel")}
                      onPress={() => bridge.openAiSettings?.()}
                    />
                  }
                />
              </View>
            </If>

            <If when={availableModels().length > 0}>
              <Scroll
                ref={(r) => {
                  scrollRef = r ?? undefined;
                }}
                smoothWheel
                style={{ flex: 1 }}
                contentStyle={{ padding: SPACE[12], gap: SPACE[16] }}
                onLayout={(e) => {
                  if (e.bounds.size.height > 0) scrollViewportH = e.bounds.size.height;
                }}
                onScroll={(e) => {
                  const y = e.offset.y;
                  const distFromBottom = e.contentSize.height - y - scrollViewportH;
                  if (y < lastScrollY - 4 && distFromBottom > 12) {
                    userScrolledUp.set(true);
                  } else if (distFromBottom <= 20) {
                    userScrolledUp.set(false);
                  } else if (distFromBottom > 60) {
                    userScrolledUp.set(true);
                  }
                  lastScrollY = y;
                }}
              >
                <If when={timeline().length === 0}>
                  <View testID="ai-panel-welcome" style={{ gap: SPACE[12], paddingTop: SPACE[8] }}>
                    <Text
                      style={{
                        fontSize: FONT_SIZE.caption,
                        lineHeight: LINE_HEIGHT.caption,
                      }}
                      class="text-muted-foreground"
                    >
                      {t("ai.panel.welcomeHint")}
                    </Text>
                    <If when={skills().length > 0}>
                      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                        <Each of={skills().slice(0, 4)} key={(s) => s.name}>
                          {(sk) => (
                            <View
                              testID={`ai-skill-chip-${sk().name}`}
                              onPress={() => selectSlashItem(`skill:${sk().name}`)}
                              class={`bg-muted hover:bg-accent border border-border ${FOCUS_RING}`}
                              style={{
                                height: CONTROL.sm,
                                paddingHorizontal: SPACE[8],
                                borderRadius: RADIUS.sm,
                                justifyContent: "center",
                                ...colorTransition(),
                              }}
                            >
                              <Text
                                style={{
                                  fontSize: FONT_SIZE.micro,
                                  lineHeight: LINE_HEIGHT.micro,
                                  numberOfLines: 1,
                                  textOverflow: "ellipsis",
                                }}
                                class="text-secondary-foreground"
                              >
                                {`/${sk().name}`}
                              </Text>
                            </View>
                          )}
                        </Each>
                      </View>
                    </If>
                  </View>
                </If>

                <Each of={timeline()} key={(entry) => entry.id}>
                  {(entrySignal) => {
                    const entry = () => entrySignal();

                    return (
                      <View style={{ gap: SPACE[8] }}>
                        {/* User Message Bubble (right-aligned) */}
                        <If when={entry().kind === "user"}>
                          {(() => {
                            const u = () => entry() as Extract<TimelineEntry, { kind: "user" }>;
                            const isEditing = () => editingUserMsgId() === u().id;
                            return (
                              <View
                                testID={`ai-user-msg-${u().id}`}
                                class="group"
                                style={{
                                  flexDirection: "row",
                                  justifyContent: "flex-end",
                                  alignItems: "flex-start",
                                  gap: SPACE[6],
                                }}
                              >
                                <If when={!isEditing() && !aiRunning()}>
                                  <View
                                    class="opacity-0 group-hover:opacity-100"
                                    style={{ flexDirection: "row", gap: SPACE[2], paddingTop: SPACE[4] }}
                                  >
                                    <IconBtn
                                      testID={`ai-user-edit-${u().id}`}
                                      icon="pencil"
                                      tooltip={tip(t("ai.panel.editResend"))}
                                      onPress={() => {
                                        editingUserMsgId.set(u().id);
                                        editingUserText.set(u().text);
                                      }}
                                    />
                                    <IconBtn
                                      icon="copy"
                                      tooltip={tip(t("ai.panel.copy"))}
                                      onPress={() => {
                                        void Clipboard.writeText(u().text);
                                        showToast({ tone: "success", text: t("ai.panel.copied") });
                                      }}
                                    />
                                  </View>
                                </If>

                                <View
                                  class="bg-accent"
                                  style={{
                                    maxWidth: "85%",
                                    borderRadius: RADIUS.lg,
                                    paddingHorizontal: SPACE[12],
                                    paddingVertical: SPACE[8],
                                    gap: SPACE[8],
                                  }}
                                >
                                  <If when={u().imageUris.length > 0}>
                                    <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                                      <Each of={u().imageUris} key={(uri) => uri.slice(0, 48)}>
                                        {(uri) => (
                                          <Image
                                            src={uri()}
                                            style={{
                                              width: 72,
                                              height: 72,
                                              borderRadius: RADIUS.sm,
                                            }}
                                          />
                                        )}
                                      </Each>
                                    </View>
                                  </If>

                                  <If when={!isEditing()}>
                                    <Text
                                      style={{
                                        fontSize: FONT_SIZE.body,
                                        lineHeight: LINE_HEIGHT.body,
                                      }}
                                      class="text-foreground"
                                    >
                                      {u().text}
                                    </Text>
                                  </If>

                                  <If when={isEditing()}>
                                    <View style={{ gap: SPACE[8], minWidth: 220 }}>
                                      <Input
                                        testID={`ai-user-edit-input-${u().id}`}
                                        multiline
                                        value={editingUserText()}
                                        onChange={(e) => editingUserText.set(e.value)}
                                        class="bg-card border border-border text-foreground"
                                        style={{
                                          minHeight: 56,
                                          borderRadius: RADIUS.sm,
                                          padding: SPACE[8],
                                          fontSize: FONT_SIZE.body,
                                        }}
                                      />
                                      <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[6] }}>
                                        <Btn
                                          size="sm"
                                          variant="ghost"
                                          label={t("common.cancel")}
                                          onPress={() => editingUserMsgId.set(undefined)}
                                        />
                                        <Btn
                                          testID={`ai-user-edit-submit-${u().id}`}
                                          size="sm"
                                          variant="primary"
                                          label={t("ai.panel.saveResend")}
                                          onPress={() => {
                                            const nextText = editingUserText().trim();
                                            const targetId = u().id;
                                            editingUserMsgId.set(undefined);
                                            if (nextText) {
                                              void launchTurn({
                                                userText: nextText,
                                                editMessageId: targetId,
                                              });
                                            }
                                          }}
                                        />
                                      </View>
                                    </View>
                                  </If>
                                </View>
                              </View>
                            );
                          })()}
                        </If>

                        {/* Assistant Message (flat surface, no bubble border) */}
                        <If when={entry().kind === "assistant"}>
                          {(() => {
                            const a = () =>
                              entry() as Extract<TimelineEntry, { kind: "assistant" }>;
                            return (
                              <View testID={`ai-assistant-msg-${a().id}`} style={{ gap: SPACE[8] }}>
                                <If when={a().thinking.trim().length > 0 || a().thinkingActive}>
                                  <ThinkingBlock
                                    text={() => a().thinking}
                                    active={() => a().thinkingActive}
                                  />
                                </If>

                                <If when={a().tools.length > 0}>
                                  <ToolCallGroup tools={() => a().tools} />
                                </If>

                                <If when={a().text.trim().length > 0}>
                                  <TextView
                                    markdown={a().text}
                                    options={{ streaming: a().streaming, math: true }}
                                    selectable
                                    codeBlockActions={[{ id: "copy", label: t("ai.panel.copy") }]}
                                    onCodeBlockAction={(e) => {
                                      if (e.id === "copy") {
                                        void Clipboard.writeText(e.code.code);
                                        showToast({ tone: "success", text: t("ai.panel.copied") });
                                      }
                                    }}
                                  />
                                </If>

                                <If
                                  when={
                                    !a().streaming &&
                                    ((a().inputTokens ?? 0) > 0 ||
                                      (a().outputTokens ?? 0) > 0 ||
                                      (a().durationMs ?? 0) > 0)
                                  }
                                >
                                  <View
                                    style={{
                                      flexDirection: "row",
                                      justifyContent: "flex-end",
                                      gap: SPACE[12],
                                    }}
                                  >
                                    <If when={(a().durationMs ?? 0) > 0}>
                                      <Text
                                        style={{
                                          fontSize: FONT_SIZE.micro,
                                          lineHeight: LINE_HEIGHT.micro,
                                          fontVariant: ["tabular-nums"],
                                        }}
                                        class="text-muted-foreground"
                                      >
                                        {formatDurationMs(a().durationMs ?? 0)}
                                      </Text>
                                    </If>
                                    <If when={(a().inputTokens ?? 0) > 0}>
                                      <Text
                                        style={{
                                          fontSize: FONT_SIZE.micro,
                                          lineHeight: LINE_HEIGHT.micro,
                                          fontVariant: ["tabular-nums"],
                                        }}
                                        class="text-muted-foreground"
                                      >
                                        {t("ai.panel.tokensIn", {
                                          count: formatTokenCount(a().inputTokens ?? 0),
                                        })}
                                      </Text>
                                    </If>
                                    <If when={(a().outputTokens ?? 0) > 0}>
                                      <Text
                                        style={{
                                          fontSize: FONT_SIZE.micro,
                                          lineHeight: LINE_HEIGHT.micro,
                                          fontVariant: ["tabular-nums"],
                                        }}
                                        class="text-muted-foreground"
                                      >
                                        {t("ai.panel.tokensOut", {
                                          count: formatTokenCount(a().outputTokens ?? 0),
                                        })}
                                      </Text>
                                    </If>
                                  </View>
                                </If>
                              </View>
                            );
                          })()}
                        </If>

                        {/* Compact Checkpoint Divider */}
                        <If when={entry().kind === "compact"}>
                          <View
                            testID={`ai-compact-${entry().id}`}
                            class="bg-muted border border-border"
                            style={{
                              padding: SPACE[8],
                              borderRadius: RADIUS.sm,
                              gap: SPACE[4],
                            }}
                          >
                            <Text
                              style={{
                                fontSize: FONT_SIZE.micro,
                                lineHeight: LINE_HEIGHT.micro,
                              }}
                              class="text-muted-foreground"
                            >
                              {t("ai.panel.compactBanner")}
                            </Text>
                          </View>
                        </If>

                        {/* Error Banner */}
                        <If when={entry().kind === "error"}>
                          <View
                            testID={`ai-error-${entry().id}`}
                            class="bg-muted border border-border"
                            style={{
                              padding: SPACE[8],
                              borderRadius: RADIUS.sm,
                              flexDirection: "row",
                              alignItems: "center",
                              gap: SPACE[8],
                            }}
                          >
                            <Icon name="circleAlert" size="sm" tone="destructive" />
                            <Text
                              style={{
                                flex: 1,
                                minWidth: 0,
                                fontSize: FONT_SIZE.caption,
                                lineHeight: LINE_HEIGHT.caption,
                              }}
                              class="text-destructive"
                            >
                              {(entry() as Extract<TimelineEntry, { kind: "error" }>).message}
                            </Text>
                          </View>
                        </If>
                      </View>
                    );
                  }}
                </Each>

                {/* Step-limit pause guardrail */}
                <If when={pausedAtStepLimit() && !aiRunning()}>
                  <View
                    testID="ai-step-limit-banner"
                    class="bg-muted border border-border"
                    style={{
                      padding: SPACE[12],
                      borderRadius: RADIUS.md,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[8],
                    }}
                  >
                    <Text
                      style={{
                        flex: 1,
                        minWidth: 0,
                        fontSize: FONT_SIZE.caption,
                        lineHeight: LINE_HEIGHT.caption,
                      }}
                      class="text-secondary-foreground"
                    >
                      {t("ai.panel.stepLimitBanner")}
                    </Text>
                    <Btn
                      testID="ai-continue-run-btn"
                      size="sm"
                      variant="primary"
                      label={t("ai.panel.continueRun")}
                      onPress={() => void launchTurn({})}
                    />
                  </View>
                </If>
              </Scroll>
            </If>

            {/* Floating "Back to bottom" pill */}
            <If when={userScrolledUp() && availableModels().length > 0}>
              <View
                style={{
                  position: "absolute",
                  bottom: SPACE[8],
                  left: 0,
                  right: 0,
                  alignItems: "center",
                  pointerEvents: "box-none",
                }}
              >
                <Btn
                  testID="ai-scroll-bottom-btn"
                  size="sm"
                  icon="arrowDown"
                  label={t("ai.panel.scrollToBottom")}
                  onPress={() => scrollToBottom(true)}
                />
              </View>
            </If>
          </View>

          {/* 3. Bottom Composer Box */}
          <If when={availableModels().length > 0}>
            <View style={{ padding: SPACE[12], gap: SPACE[6] }}>
              {/* `/` Slash Commands Popup */}
              <If when={slashItems().length > 0}>
                <View
                  testID="ai-slash-menu"
                  class="bg-popover border border-border"
                  style={{
                    borderRadius: RADIUS.md,
                    padding: SPACE[4],
                    gap: SPACE[2],
                  }}
                >
                  <Each of={slashItems().slice(0, 6)} key={(it) => it.id}>
                    {(it) => (
                      <View
                        testID={`ai-slash-item-${it().id}`}
                        onPress={() => selectSlashItem(it().id)}
                        class={`hover:bg-muted ${FOCUS_RING}`}
                        style={{
                          height: CONTROL.md,
                          paddingHorizontal: SPACE[8],
                          borderRadius: RADIUS.sm,
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[8],
                        }}
                      >
                        <Text
                          style={{
                            fontSize: FONT_SIZE.caption,
                            lineHeight: LINE_HEIGHT.caption,
                            fontFamily: MONO,
                            numberOfLines: 1,
                            textOverflow: "ellipsis",
                          }}
                          class="text-foreground"
                        >
                          {it().label}
                        </Text>
                        <Text
                          style={{
                            flex: 1,
                            minWidth: 0,
                            fontSize: FONT_SIZE.micro,
                            lineHeight: LINE_HEIGHT.micro,
                            numberOfLines: 1,
                            textOverflow: "ellipsis",
                          }}
                          class="text-muted-foreground"
                        >
                          {it().desc}
                        </Text>
                      </View>
                    )}
                  </Each>
                </View>
              </If>

              {/* `@` File Autocomplete Popup */}
              <If when={atFiles().length > 0 && slashItems().length === 0}>
                <View
                  testID="ai-at-menu"
                  class="bg-popover border border-border"
                  style={{
                    borderRadius: RADIUS.md,
                    padding: SPACE[4],
                    gap: SPACE[2],
                  }}
                >
                  <Each of={atFiles().slice(0, 6)} key={(f) => f}>
                    {(f) => (
                      <View
                        testID={`ai-at-item-${f()}`}
                        onPress={() => selectAtFile(f())}
                        class={`hover:bg-muted ${FOCUS_RING}`}
                        style={{
                          height: CONTROL.sm,
                          paddingHorizontal: SPACE[8],
                          borderRadius: RADIUS.sm,
                          justifyContent: "center",
                        }}
                      >
                        <Text
                          style={{
                            fontSize: FONT_SIZE.caption,
                            lineHeight: LINE_HEIGHT.caption,
                            fontFamily: MONO,
                            numberOfLines: 1,
                            textOverflow: "ellipsis",
                          }}
                          class="text-foreground"
                        >
                          {f()}
                        </Text>
                      </View>
                    )}
                  </Each>
                </View>
              </If>

              {/* Composer Container */}
              <View
                testID="ai-composer-box"
                class="bg-card border border-border focus-within:ring-1 focus-within:ring-inset focus-within:ring-ring"
                style={{
                  borderRadius: RADIUS.lg,
                  padding: SPACE[8],
                  gap: SPACE[8],
                }}
              >
                {/* Pending attached images */}
                <If when={pendingImages().length > 0}>
                  <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                    <Each of={pendingImages()} key={(img) => img.id}>
                      {(img) => (
                        <View
                          class="border border-border bg-muted"
                          style={{
                            borderRadius: RADIUS.sm,
                            padding: SPACE[2],
                            flexDirection: "row",
                            alignItems: "center",
                            gap: SPACE[4],
                          }}
                        >
                          <Image
                            src={img().dataUri}
                            style={{ width: CONTROL.md, height: CONTROL.md, borderRadius: RADIUS.sm }}
                          />
                          <IconBtn
                            icon="x"
                            onPress={() =>
                              pendingImages.set(
                                pendingImages().filter((x) => x.id !== img().id),
                              )
                            }
                          />
                        </View>
                      )}
                    </Each>
                  </View>
                </If>

                <Input
                  testID="ai-composer-input"
                  multiline
                  value={composerText()}
                  onChange={(e) => composerText.set(e.value)}
                  onSubmit={handleSend}
                  placeholder={
                    aiMode() === "ask"
                      ? t("ai.panel.placeholderAsk")
                      : t("ai.panel.placeholderAgent")
                  }
                  class="text-foreground placeholder:text-muted-foreground"
                  style={{
                    minHeight: 40,
                    maxHeight: 140,
                    fontSize: FONT_SIZE.body,
                    lineHeight: LINE_HEIGHT.body,
                  }}
                />

                {/* Bottom Controls Row */}
                <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
                  <AppMenu
                    entries={modeMenuEntries()}
                    onSelect={(id) => setAiMode(id as AiExecutionMode)}
                    align="start"
                    trigger={
                      <CompactTrigger
                        testID="ai-mode-trigger"
                        label={
                          aiMode() === "ask"
                            ? t("ai.panel.modeAsk")
                            : t("ai.panel.modeAgent")
                        }
                        maxWidth={76}
                      />
                    }
                  />

                  <AppMenu
                    entries={modelMenuEntries()}
                    onSelect={(id) => {
                      if (id === "__cfg__") {
                        bridge.openAiSettings?.();
                        return;
                      }
                      const found = availableModels().find((m) => m.key === id);
                      if (found) {
                        selectedProviderId.set(found.providerId);
                        selectedModelId.set(found.modelId);
                        const m = activeModelConfig();
                        selectedReasoning.set(m?.reasoning_effort ?? "default");
                      }
                    }}
                    align="start"
                    trigger={
                      <CompactTrigger
                        testID="ai-model-trigger"
                        label={activeModelLabel()}
                        maxWidth={130}
                      />
                    }
                  />

                  <AppMenu
                    entries={reasoningEntries()}
                    onSelect={(level) =>
                      selectedReasoning.set(level as AiReasoningEffort)
                    }
                    align="start"
                    trigger={
                      <CompactTrigger
                        testID="ai-reasoning-trigger"
                        label={t(reasoningLabelKey(selectedReasoning()))}
                        maxWidth={68}
                      />
                    }
                  />

                  <View style={{ flex: 1 }} />

                  <IconBtn
                    testID="ai-attach-image-btn"
                    icon="paperclip"
                    disabled={!visionEnabled()}
                    tooltip={tip(
                      visionEnabled()
                        ? t("ai.panel.attachImage")
                        : t("ai.panel.visionDisabledTip"),
                    )}
                    onPress={() => void pickAttachment()}
                  />

                  <View
                    testID="ai-send-stop-btn"
                    role="button"
                    accessibilityLabel={
                      aiRunning() ? t("ai.panel.stop") : t("ai.panel.send")
                    }
                    onPress={handleSend}
                    class={
                      aiRunning()
                        ? `bg-destructive text-primary-foreground ${FOCUS_RING}`
                        : `bg-primary text-primary-foreground ${FOCUS_RING}`
                    }
                    style={{
                      width: CONTROL.md,
                      height: CONTROL.md,
                      borderRadius: RADIUS.full,
                      alignItems: "center",
                      justifyContent: "center",
                      opacity:
                        !aiRunning() &&
                        !composerText().trim() &&
                        pendingImages().length === 0
                          ? 0.45
                          : 1,
                      ...colorTransition(),
                    }}
                  >
                    <Icon
                      name={aiRunning() ? "square" : "arrowUp"}
                      size="sm"
                      tone="primary-foreground"
                    />
                  </View>
                </View>
              </View>
            </View>
          </If>
        </View>
        </View>
      </View>
    </If>
  );
}

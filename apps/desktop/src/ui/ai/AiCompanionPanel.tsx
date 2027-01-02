// Global right-side AI Companion Panel (Phase 12C §6.2 / §6.3 + Phase 12 UX Review).
// Mounted once at the main window root (`App.tsx`); never mounted in `practice_bench` or `o11y`.
// Strictly obeys zero-interference (`aiEnabled === false` -> unmounted, zero background work)
// and design-system §4 / §8 guardrails.

import {
  cleanup,
  Clipboard,
  colorScheme,
  computed,
  effect,
  Image,
  Scroll,
  signal,
  Text,
  View,
  type ScrollRef,
} from "nsh";
import { Input, Popover, TextView, type TextViewStyles } from "nsh/base";
import { formatRelativeTime } from "../format";
import { ErrorDisplay } from "../ErrorDisplay";
import type { UiError } from "../errors";
import { locale, t, type MessageKey } from "../i18n";
import { Icon } from "../Icon";
import { COMPACT_TEXT_CLASSES, COMPACT_TEXT_STYLES, openSafeExternalUrl } from "../markdown";
import { Btn, Chevron, FOCUS_RING, IconBtn, tip } from "../kit";
import { EmptyState, Toolbar } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import {
  aiConfigRevision,
  aiEnabled,
  aiMode,
  aiNewSessionNonce,
  aiPanelDragWidth,
  aiPanelOpen,
  aiPanelWidth,
  aiRunning,
  clampAiPanelWidth,
  setAiMode,
  setAiPanelWidth,
  type AiExecutionMode,
} from "./aiStore";
import { preview } from "../store/bridge";
import { goSettings } from "../store/navigation";
import { flushAllBeforeQuit, workspaceVersion } from "../store/workspace";
import { MONO, panelShadow, popoverShadow } from "../theme";
import { TITLE_BAR } from "../TitleBar";
import { showErrorToast, showToast } from "../Toast";
import {
  AI_PANEL_DEFAULT_WIDTH,
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  LINE_HEIGHT,
  RADIUS,
  SPACE,
} from "../tokens";
import { collectActiveView } from "./activeView";
import {
  applyAtCompletion,
  applyStreamEventToTimeline,
  buildDisplayTimeline,
  extractAtQuery,
  extractSlashQuery,
  formatDurationMs,
  formatTokenCount,
  formatToolDisplay,
  formatToolHuman,
  formatToolPhrase,
  modelSupportsReasoning,
  resolveAiErrorInfo,
  splitRelativePath,
  type AiCompanionBridge,
  type AssistantStep,
  type DesktopAgentEvent,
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
  REASONING_EFFORTS,
  type AiConfig,
  type AiReasoningEffort,
} from "./types";

const DEFAULT_COMPANION_BRIDGE: AiCompanionBridge = {
  getSettings: () => preview.aiGetSettingsAsync(),
  listSessions: () => preview.aiListSessionsAsync(),
  createSession: (p, m) => preview.aiCreateSessionAsync(p ?? null, m ?? null),
  loadSession: (sid) => preview.aiLoadSessionAsync(sid),
  deleteSession: (sid) => preview.aiDeleteSessionAsync(sid),
  listSkills: () => preview.aiListSkillsAsync(),
  listFiles: (q) => preview.aiListFilesAsync(q),
  startTurn: (req) => preview.aiStartTurnAsync(req),
  nextEvent: () => preview.aiNextEventAsync(),
  cancelTurn: () => preview.aiCancelTurn(),
  compactSession: (req) => preview.aiCompactSessionAsync(req),
  pickImage: () => preview.aiPickImageAsync({ title: t("ai.panel.attachImage") }),
  flushEditors: () => {
    flushAllBeforeQuit();
  },
  openAiSettings: () => goSettings("ai"),
  getActiveView: () => collectActiveView(),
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

/** Frameless tool row inside a step's process disclosure (D1 / D2 / B1 / B5). */
function ToolCallRow(props: { item: () => ToolCardItem; defaultExpanded?: boolean }) {
  const expanded = signal(Boolean(props.defaultExpanded));
  const copied = signal(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  cleanup(() => {
    if (copyTimer !== undefined) clearTimeout(copyTimer);
  });

  const isZh = () => locale() === "zh-CN";
  const human = computed(() => formatToolHuman(props.item().name, props.item().argsJson, isZh()));
  const rawDisplay = computed(() => formatToolDisplay(props.item().name, props.item().argsJson));

  const copyOutput = () => {
    const out = props.item().outputText;
    if (!out) return;
    void Clipboard.writeText(out);
    copied.set(true);
    if (copyTimer !== undefined) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => copied.set(false), 1400);
  };

  return (
    <View testID={`ai-tool-card-${props.item().id}`} style={{ borderRadius: RADIUS.sm }}>
      {/* Frameless single-line row (hover --bg-elevated / bg-muted) */}
      <View
        testID={`ai-tool-toggle-${props.item().id}`}
        onPress={() => expanded.set(!expanded())}
        class={`hover:bg-muted ${FOCUS_RING}`}
        style={{
          height: CONTROL.sm,
          paddingHorizontal: SPACE[6],
          borderRadius: RADIUS.sm,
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
            flexShrink: 0,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class={props.item().status === "error" ? "text-destructive" : "text-secondary-foreground"}
        >
          {human().action}
        </Text>
        <If when={human().target.length > 0}>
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
            {human().target}
          </Text>
        </If>
        <If when={human().target.length === 0}>
          <View style={{ flex: 1 }} />
        </If>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}>
          <If when={props.item().status === "ok"}>
            <Icon name="circleCheck" size="sm" tone="chart-2" />
          </If>
          <If when={props.item().status === "error"}>
            <Icon name="circleAlert" size="sm" tone="destructive" />
          </If>
          <If when={props.item().status === "stopped"}>
            <Text
              style={{
                fontSize: FONT_SIZE.micro,
                lineHeight: LINE_HEIGHT.micro,
                numberOfLines: 1,
                textOverflow: "ellipsis",
              }}
              class="text-muted-foreground"
            >
              {t("ai.panel.stopped")}
            </Text>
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

      {/* Inline rendered page thumbnail always visible (D1) */}
      <If when={Boolean(props.item().imageDataUri)}>
        <View
          testID={`ai-tool-image-${props.item().id}`}
          style={{
            paddingLeft: SPACE[20],
            paddingVertical: SPACE[6],
            alignItems: "flex-start",
          }}
        >
          <Image
            src={props.item().imageDataUri!}
            style={{ width: 200, height: 260, borderRadius: RADIUS.sm }}
          />
        </View>
      </If>

      {/* Expanded technical details: raw tool name, JSON args, bounded scrollable output */}
      <If when={expanded()}>
        <View
          class="bg-muted"
          style={{
            marginLeft: SPACE[16],
            marginTop: SPACE[4],
            marginBottom: SPACE[4],
            padding: SPACE[8],
            borderRadius: RADIUS.sm,
            gap: SPACE[6],
          }}
        >
          <Text
            style={{
              fontSize: FONT_SIZE.micro,
              lineHeight: LINE_HEIGHT.micro,
              fontFamily: MONO,
            }}
            class="text-muted-foreground"
          >
            {rawDisplay().detail ? `${rawDisplay().label} ${rawDisplay().detail}` : rawDisplay().label}
          </Text>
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
                  icon={copied() ? "check" : "copy"}
                  label={copied() ? t("ai.panel.copied") : t("ai.panel.copy")}
                  style={{ minWidth: 72 }}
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

/** Lightweight single-line thinking disclosure placed above step text (A1). */
function StepThinkingDisclosure(props: { step: () => AssistantStep }) {
  const open = signal(false);
  return (
    <View style={{ gap: SPACE[4] }}>
      <View
        testID={`ai-thinking-toggle-${props.step().id}`}
        onPress={() => open.set(!open())}
        class={`hover:bg-muted ${FOCUS_RING}`}
        style={{
          alignSelf: "flex-start",
          height: CONTROL.sm,
          paddingHorizontal: SPACE[6],
          borderRadius: RADIUS.sm,
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[6],
          ...colorTransition(),
        }}
      >
        <Icon
          name={open() ? "chevronDown" : "chevronRight"}
          size="sm"
          tone="muted-foreground"
        />
        <If when={props.step().thinkingActive}>
          <Icon name="activity" size="sm" tone="muted-foreground" />
        </If>
        <Text
          style={{
            fontSize: FONT_SIZE.caption,
            lineHeight: LINE_HEIGHT.caption,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class="text-muted-foreground"
        >
          {props.step().thinkingActive ? t("ai.panel.thinkingActive") : t("ai.panel.thinking")}
        </Text>
      </View>
      <If when={open() && props.step().thinking.trim().length > 0}>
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
            {props.step().thinking}
          </Text>
        </View>
      </If>
    </View>
  );
}

/**
 * Single-line process disclosure collapsing thinking + tool calls for a step (D1 / D2).
 * - When the step has visible text, thinking renders above the text via `StepThinkingDisclosure`,
 *   and this row only handles tool calls below the text (`includeThinking = false`).
 * - When the step has no text (pure tool step), thinking and tools stay folded in one row.
 */
function StepProcessDisclosure(props: {
  step: () => AssistantStep;
  turnStreaming: () => boolean;
  includeThinking: () => boolean;
}) {
  const open = signal(false);
  const isZh = () => locale() === "zh-CN";

  const hasProcess = computed(() => {
    if (props.step().tools.length > 0) return true;
    return (
      props.includeThinking() &&
      (props.step().thinking.trim().length > 0 || props.step().thinkingActive)
    );
  });

  const runningTool = computed(() => props.step().tools.find((tc) => tc.status === "running"));

  const pinnedTools = computed(() =>
    props.step().tools.filter((tc) => Boolean(tc.imageDataUri)),
  );

  const summaryLabel = computed(() => {
    const s = props.step();
    const active = runningTool();
    if (active) {
      return t("ai.panel.processRunning", {
        action: formatToolPhrase(active.name, active.argsJson, isZh()),
      });
    }
    if (s.thinkingActive) {
      return t("ai.panel.thinkingActive");
    }
    if (s.tools.length === 0) {
      return t("ai.panel.thinking");
    }
    const totalMs = s.tools.reduce((acc, tc) => acc + (tc.durationMs || 0), 0);
    const dur = totalMs > 0 ? formatDurationMs(totalMs) : "";
    if (s.tools.length === 1) {
      const phrase = formatToolPhrase(s.tools[0]!.name, s.tools[0]!.argsJson, isZh());
      return dur ? `${phrase}  ${t("ai.panel.processStepDuration", { duration: dur })}` : phrase;
    }
    const allFileReads = s.tools.every((tc) => tc.name === "read" || tc.name === "list" || tc.name === "grep");
    if (allFileReads) {
      return dur
        ? t("ai.panel.processSummaryFilesDuration", { count: s.tools.length, duration: dur })
        : t("ai.panel.processSummaryFiles", { count: s.tools.length });
    }
    return dur
      ? t("ai.panel.processSummaryStepsDuration", { count: s.tools.length, duration: dur })
      : t("ai.panel.processSummarySteps", { count: s.tools.length });
  });

  return (
    <If when={hasProcess()}>
      <View style={{ gap: SPACE[4] }}>
        <View
          testID={`ai-process-toggle-${props.step().id}`}
          onPress={() => open.set(!open())}
          class={`hover:bg-muted ${FOCUS_RING}`}
          style={{
            alignSelf: "flex-start",
            height: CONTROL.sm,
            paddingHorizontal: SPACE[6],
            borderRadius: RADIUS.sm,
            flexDirection: "row",
            alignItems: "center",
            gap: SPACE[6],
            ...colorTransition(),
          }}
        >
          <Icon
            name={open() ? "chevronDown" : "chevronRight"}
            size="sm"
            tone="muted-foreground"
          />
          <If when={Boolean(runningTool()) || props.step().thinkingActive}>
            <Icon name="activity" size="sm" tone="muted-foreground" />
          </If>
          <Text
            style={{
              fontSize: FONT_SIZE.caption,
              lineHeight: LINE_HEIGHT.caption,
              fontVariant: ["tabular-nums"],
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
            class="text-muted-foreground"
          >
            {summaryLabel()}
          </Text>
        </View>

        {/* When collapsed, keep only rendered thumbnail tool rows visible; failed steps fold with the parent */}
        <If when={!open() && pinnedTools().length > 0}>
          <View style={{ paddingLeft: SPACE[12], gap: SPACE[4] }}>
            <Each of={pinnedTools()} key={(tc) => tc.id}>
              {(tc) => <ToolCallRow item={tc} />}
            </Each>
          </View>
        </If>

        {/* Expanded view: optional thinking + all frameless tool rows */}
        <If when={open()}>
          <View
            class="border-l-2 border-border"
            style={{ paddingLeft: SPACE[12], paddingVertical: SPACE[2], gap: SPACE[6] }}
          >
            <If when={props.includeThinking() && props.step().thinking.trim().length > 0}>
              <Text
                style={{
                  fontSize: FONT_SIZE.caption,
                  lineHeight: LINE_HEIGHT.caption,
                }}
                class="text-muted-foreground"
              >
                {props.step().thinking}
              </Text>
            </If>
            <If when={props.step().tools.length > 0}>
              <View style={{ gap: SPACE[2] }}>
                <Each of={props.step().tools} key={(tc) => tc.id}>
                  {(tc) => <ToolCallRow item={tc} defaultExpanded={tc().status === "error"} />}
                </Each>
              </View>
            </If>
          </View>
        </If>
      </View>
    </If>
  );
}

/** User message bubble with inline copy confirmation (B1). */
function UserMessageRow(props: {
  msg: () => Extract<TimelineEntry, { kind: "user" }>;
  editing: () => boolean;
  editingText: () => string;
  onChangeEditText: (v: string) => void;
  onStartEdit: () => void;
  onCancelEdit: () => void;
  onSubmitEdit: () => void;
}) {
  const copied = signal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  cleanup(() => {
    if (timer !== undefined) clearTimeout(timer);
  });

  const copyMsg = () => {
    void Clipboard.writeText(props.msg().text);
    copied.set(true);
    if (timer !== undefined) clearTimeout(timer);
    timer = setTimeout(() => copied.set(false), 1400);
  };

  return (
    <View
      testID={`ai-user-msg-${props.msg().id}`}
      class="group"
      style={{
        flexDirection: "row",
        justifyContent: "flex-end",
        alignItems: "flex-start",
        gap: SPACE[6],
      }}
    >
      <If when={!props.editing() && !aiRunning()}>
        <View
          class={copied() ? "opacity-100" : "opacity-0 group-hover:opacity-100"}
          style={{ flexDirection: "row", gap: SPACE[2], paddingTop: SPACE[4] }}
        >
          <IconBtn
            testID={`ai-user-edit-${props.msg().id}`}
            icon="pencil"
            tooltip={tip(t("ai.panel.editResend"))}
            onPress={props.onStartEdit}
          />
          <IconBtn
            testID={`ai-user-copy-${props.msg().id}`}
            icon={copied() ? "check" : "copy"}
            tooltip={tip(copied() ? t("ai.panel.copied") : t("ai.panel.copy"))}
            onPress={copyMsg}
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
        <If when={props.msg().imageUris.length > 0}>
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
            <Each of={props.msg().imageUris} key={(uri) => uri.slice(0, 48)}>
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

        <If when={!props.editing()}>
          <Text
            style={{
              fontSize: FONT_SIZE.body,
              lineHeight: LINE_HEIGHT.body,
            }}
            class="text-foreground"
          >
            {props.msg().text}
          </Text>
        </If>

        <If when={props.editing()}>
          <View style={{ gap: SPACE[8], minWidth: 220 }}>
            <Input
              testID={`ai-user-edit-input-${props.msg().id}`}
              multiline
              submitBehavior="submit"
              value={props.editingText()}
              onChange={(e) => props.onChangeEditText(e.value)}
              onSubmit={props.onSubmitEdit}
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
                onPress={props.onCancelEdit}
              />
              <Btn
                testID={`ai-user-edit-submit-${props.msg().id}`}
                size="sm"
                variant="primary"
                label={t("ai.panel.saveResend")}
                onPress={props.onSubmitEdit}
              />
            </View>
          </View>
        </If>
      </View>
    </View>
  );
}

/** Constrained Markdown styles for narrow (320pt) AI panel so wide tables scroll horizontally instead of clipping (B26). */
const AI_MARKDOWN_STYLES: TextViewStyles = {
  ...COMPACT_TEXT_STYLES,
  root: {
    ...COMPACT_TEXT_STYLES.root,
    width: "100%",
    minWidth: 0,
  },
  table: {
    width: "100%",
    maxWidth: "100%",
    minWidth: 0,
  },
  tableScroll: {
    width: "100%",
    maxWidth: "100%",
    minWidth: 0,
    paddingBottom: SPACE[6],
  },
};

/** Markdown text block with inline copy confirmation on code blocks (B1 / C6 / A2 / B26). */
function AssistantMarkdownBlock(props: { text: () => string; streaming: () => boolean }) {
  const copiedKey = signal<string | undefined>(undefined);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  cleanup(() => {
    if (copyTimer !== undefined) clearTimeout(copyTimer);
  });
  // Keep options stable across streamed tokens so NSH v0.10 TextView's incremental
  // MarkdownStream keeps its parsed block boundary intact instead of re-parsing from scratch.
  const textViewOptions = computed(() => ({ streaming: props.streaming(), math: true }));

  return (
    <View style={{ width: "100%", maxWidth: "100%", minWidth: 0 }}>
      <Each of={[colorScheme()]} key={(k) => k}>
        {() => (
          <TextView
            markdown={props.text()}
            options={textViewOptions()}
            streamingCaret={
              props.streaming() ? (
                <View
                  class="bg-foreground/65 rounded-full"
                  style={{ width: 2, height: 13, marginLeft: SPACE[2] }}
                />
              ) : undefined
            }
            classes={COMPACT_TEXT_CLASSES}
            styles={AI_MARKDOWN_STYLES}
            tableScrollbar={true}
            selectable
            onLinkPress={(e) => openSafeExternalUrl(e.url)}
            codeBlockActions={[
              {
                id: "copy",
                label: copiedKey() ? t("ai.panel.copied") : t("ai.panel.copy"),
              },
            ]}
            renderCodeBlockAction={(action) => {
              const isCopied = copiedKey() !== undefined;
              return (
                <View
                  style={{
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[4],
                    minWidth: 56,
                    justifyContent: "center",
                  }}
                >
                  <Icon
                    name={isCopied ? "check" : "copy"}
                    size="sm"
                    tone={isCopied ? "chart-2" : "muted-foreground"}
                  />
                  <Text
                    style={{
                      fontSize: FONT_SIZE.micro,
                      lineHeight: LINE_HEIGHT.micro,
                      numberOfLines: 1,
                      textOverflow: "ellipsis",
                    }}
                    class="text-muted-foreground"
                  >
                    {action.label}
                  </Text>
                </View>
              );
            }}
            onCodeBlockAction={(e) => {
              if (e.id === "copy") {
                void Clipboard.writeText(e.code.code);
                copiedKey.set(e.code.code.slice(0, 64));
                if (copyTimer !== undefined) clearTimeout(copyTimer);
                copyTimer = setTimeout(() => copiedKey.set(undefined), 1400);
              }
            }}
          />
        )}
      </Each>
    </View>
  );
}

/** Plain-language error card with contextual next action and copyable raw details (A5 / B1). */
function ErrorBannerRow(props: {
  entry: () => Extract<TimelineEntry, { kind: "error" }>;
  onOpenSettings: () => void;
  onRetry: () => void;
}) {
  const copied = signal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  cleanup(() => {
    if (timer !== undefined) clearTimeout(timer);
  });

  const info = computed(() => resolveAiErrorInfo(props.entry().code, props.entry().message));

  const copyDetail = () => {
    void Clipboard.writeText(props.entry().message);
    copied.set(true);
    if (timer !== undefined) clearTimeout(timer);
    timer = setTimeout(() => copied.set(false), 1400);
  };

  return (
    <View
      testID={`ai-error-${props.entry().id}`}
      class="bg-muted border border-border"
      style={{
        padding: SPACE[12],
        borderRadius: RADIUS.md,
        gap: SPACE[8],
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "flex-start", gap: SPACE[8] }}>
        <View style={{ paddingTop: SPACE[2] }}>
          <Icon name="circleAlert" size="sm" tone="destructive" />
        </View>
        <Text
          style={{
            flex: 1,
            minWidth: 0,
            fontSize: FONT_SIZE.caption,
            lineHeight: LINE_HEIGHT.caption,
          }}
          class="text-destructive"
        >
          {t(info().messageKey)}
        </Text>
      </View>
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
        <If when={info().action === "open_settings"}>
          <Btn
            testID={`ai-error-action-settings-${props.entry().id}`}
            size="sm"
            label={t("ai.panel.openSettings")}
            onPress={props.onOpenSettings}
          />
        </If>
        <If when={info().action === "retry"}>
          <Btn
            testID={`ai-error-action-retry-${props.entry().id}`}
            size="sm"
            label={t("ai.panel.retry")}
            onPress={props.onRetry}
          />
        </If>
        <Btn
          testID={`ai-error-copy-detail-${props.entry().id}`}
          size="sm"
          variant="ghost"
          icon={copied() ? "check" : "copy"}
          label={copied() ? t("ai.panel.copied") : t("ai.panel.copyDetails")}
          style={{ minWidth: 84 }}
          onPress={copyDetail}
        />
      </View>
    </View>
  );
}

export interface AiCompanionPanelProps {
  /** When true, docks below the full-width `TitleBar` (`top: TITLE_BAR, right: 0, bottom: 0`). */
  docked?: boolean;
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
  const timeline = signal<TimelineEntry[]>([]);
  const skills = signal<SkillSummary[]>([]);
  const atFiles = signal<string[]>([]);

  const selectedProviderId = signal<string | undefined>(undefined);
  const selectedModelId = signal<string | undefined>(undefined);
  const selectedReasoning = signal<AiReasoningEffort>("default");

  const composerText = signal("");
  const pendingImages = signal<PendingImage[]>([]);
  const pausedAtStepLimit = signal(false);
  const pausedStepCount = signal(25);
  const compacting = signal(false);
  const editingUserMsgId = signal<string | undefined>(undefined);
  const editingUserText = signal("");
  const userScrolledUp = signal(false);

  // History popover state with 3-second two-click delete confirmation (A7 / B3 / D3).
  const historyOpen = signal(false);
  const confirmDeleteId = signal<string | undefined>(undefined);
  let confirmDeleteTimer: ReturnType<typeof setTimeout> | undefined;

  // Keyboard-navigable `/` and `@` popup menu state (A3 / A4).
  const menuHighlightIdx = signal(0);
  const menuDismissedFor = signal<string | null>(null);

  // Drag resize state (commits width atomically on release).
  let dragStartX = 0;
  let dragStartWidth: number = AI_PANEL_DEFAULT_WIDTH;
  let scrollViewportH = 500;
  let lastScrollY = 0;
  let turnGen = 0;
  let refreshSeq = 0;
  let sessionSeq = 0;
  let atFileSeq = 0;
  let atFileTimer: ReturnType<typeof setTimeout> | undefined;
  let activeTurnIdSeed = "";
  const refreshError = signal<UiError | undefined>(undefined);

  // 30Hz coalesced buffer for high-frequency streaming deltas.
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
  cleanup(() => {
    clearDeltaBuffer();
    if (confirmDeleteTimer !== undefined) clearTimeout(confirmDeleteTimer);
    if (atFileTimer !== undefined) {
      clearTimeout(atFileTimer);
      atFileTimer = undefined;
    }
  });

  let scrollRef: ScrollRef | undefined;

  const availableModels = computed(() =>
    flattenAvailableModels(aiConfig()?.providers ?? []),
  );

  const activeModelConfig = computed(() => {
    const cfg = aiConfig();
    if (!cfg) return undefined;
    const pid = selectedProviderId() ?? cfg.defaultProvider;
    const mid = selectedModelId() ?? cfg.defaultModel;
    const providers = cfg.providers ?? [];
    const p = providers.find((x) => x.id === pid) ?? providers[0];
    if (!p) return undefined;
    const models = p.models ?? [];
    return models.find((m) => m.id === mid) ?? models[0];
  });

  const activeProviderConfig = computed(() => {
    const cfg = aiConfig();
    if (!cfg) return undefined;
    const pid = selectedProviderId() ?? cfg.defaultProvider;
    const providers = cfg.providers ?? [];
    return providers.find((x) => x.id === pid) ?? providers[0];
  });

  const activeModelLabel = computed(() => {
    const m = activeModelConfig();
    if (!m) return t("settings.ai.defaultModelNone");
    return m.name || m.id;
  });

  const visionEnabled = computed(() => Boolean(activeModelConfig()?.vision));
  const showReasoningSelector = computed(() => modelSupportsReasoning(activeModelConfig()));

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

  const visibleSlashItems = computed(() => {
    if (menuDismissedFor() === composerText()) return [];
    return slashItems().slice(0, 6);
  });

  const visibleAtFiles = computed(() => {
    if (visibleSlashItems().length > 0) return [];
    if (menuDismissedFor() === composerText()) return [];
    return atFiles().slice(0, 6);
  });

  const activeMenuKind = computed<"slash" | "at" | null>(() => {
    if (visibleSlashItems().length > 0) return "slash";
    if (visibleAtFiles().length > 0) return "at";
    return null;
  });

  const activeMenuLength = computed(() => {
    const kind = activeMenuKind();
    if (kind === "slash") return visibleSlashItems().length;
    if (kind === "at") return visibleAtFiles().length;
    return 0;
  });

  // Reset highlight index when menu items change.
  effect(() => {
    const len = activeMenuLength();
    if (len === 0) {
      menuHighlightIdx.set(0);
    } else if (menuHighlightIdx() >= len) {
      menuHighlightIdx.set(0);
    }
  });

  function scrollToBottom(animated = false) {
    if (!scrollRef) return;
    scrollRef.scrollTo({ y: 999_999, animated });
    userScrolledUp.set(false);
  }

  async function refreshConfigAndSessions(switchToLatest: boolean) {
    const seq = ++refreshSeq;
    const wsVer = workspaceVersion();
    try {
      const [cfgRes, sessRes, skillRes] = await Promise.all([
        bridge.getSettings(),
        bridge.listSessions(),
        bridge.listSkills(),
      ]);
      if (seq !== refreshSeq || workspaceVersion() !== wsVer) return;

      const failedRes = !cfgRes.ok ? cfgRes : !sessRes.ok ? sessRes : !skillRes.ok ? skillRes : undefined;
      if (failedRes) {
        refreshError.set({
          code: failedRes.code ?? undefined,
          error: failedRes.error ?? undefined,
          context: t("ai.panel.title"),
        });
      } else {
        refreshError.set(undefined);
      }

      if (cfgRes.ok && cfgRes.snapshot) {
        const cfg = normalizeAiConfig(cfgRes.snapshot.config);
        aiConfig.set(cfg);
        if (!selectedProviderId() && cfg.defaultProvider) {
          selectedProviderId.set(cfg.defaultProvider);
        }
        if (!selectedModelId() && cfg.defaultModel) {
          selectedModelId.set(cfg.defaultModel);
        }
        const m = activeModelConfig();
        if (m?.reasoningEffort && selectedReasoning() === "default") {
          selectedReasoning.set(m.reasoningEffort as AiReasoningEffort);
        }
      }

      if (skillRes.ok) {
        skills.set(skillRes.skills ?? []);
      }

      if (sessRes.ok) {
        const list = sessRes.sessions ?? [];
        sessions.set(list);
        if (switchToLatest) {
          if (list.length > 0) {
            await selectSession(list[0]!.sessionId);
          } else {
            sessionSeq += 1;
            activeSessionId.set(undefined);
            timeline.set([]);
            pausedAtStepLimit.set(false);
          }
        }
      }
    } catch (err) {
      if (seq !== refreshSeq || workspaceVersion() !== wsVer) return;
      refreshError.set({
        error: err instanceof Error ? err.message : String(err),
        context: t("ai.panel.title"),
      });
    }
  }

  async function selectSession(sessionId: string) {
    const seq = ++sessionSeq;
    const wsVer = workspaceVersion();
    if (aiRunning()) {
      stopActiveTurn();
    }
    const res = await bridge.loadSession(sessionId);
    if (seq !== sessionSeq || workspaceVersion() !== wsVer) return;
    if (!res.ok || !res.data) {
      showErrorToast(res);
      return;
    }
    activeSessionId.set(res.data.record.summary.sessionId);
    timeline.set(buildDisplayTimeline(res.data.record.events, res.data.blobs));
    pausedAtStepLimit.set(false);
    editingUserMsgId.set(undefined);
    historyOpen.set(false);
    lastScrollY = 0;
    userScrolledUp.set(false);
    queueMicrotask(() => scrollToBottom(false));
  }

  async function startNewSession() {
    sessionSeq += 1;
    if (aiRunning()) {
      stopActiveTurn();
    }
    activeSessionId.set(undefined);
    timeline.set([]);
    pausedAtStepLimit.set(false);
    editingUserMsgId.set(undefined);
    pendingImages.set([]);
    lastScrollY = 0;
    userScrolledUp.set(false);
  }

  async function deleteHistorySession(sessionId: string) {
    if (confirmDeleteId() !== sessionId) {
      confirmDeleteId.set(sessionId);
      if (confirmDeleteTimer !== undefined) clearTimeout(confirmDeleteTimer);
      confirmDeleteTimer = setTimeout(() => {
        if (confirmDeleteId() === sessionId) confirmDeleteId.set(undefined);
      }, 3000);
      return;
    }
    confirmDeleteId.set(undefined);
    if (confirmDeleteTimer !== undefined) {
      clearTimeout(confirmDeleteTimer);
      confirmDeleteTimer = undefined;
    }
    sessionSeq += 1;
    const wsVer = workspaceVersion();
    if (activeSessionId() === sessionId && aiRunning()) {
      stopActiveTurn();
    }
    const res = await bridge.deleteSession(sessionId);
    if (workspaceVersion() !== wsVer) return;
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "ai.panel.deleteSessionFailed" });
      return;
    }
    if (activeSessionId() === sessionId) {
      activeSessionId.set(undefined);
      timeline.set([]);
      pausedAtStepLimit.set(false);
    }
    await refreshConfigAndSessions(false);
  }

  // Track workspace changes, AI settings updates, and panel open state outside effect tracking loops.
  let lastWsVer = -1;
  let lastNewNonce = aiNewSessionNonce();
  let lastConfigRev = aiConfigRevision();
  let lastOpen = false;
  let initialized = false;
  effect(() => {
    const enabled = isEnabled();
    const open = isOpen();
    const wsVer = workspaceVersion();
    const nonce = aiNewSessionNonce();
    const cfgRev = aiConfigRevision();

    if (!enabled) {
      initialized = false;
      lastOpen = false;
      return;
    }
    if (lastWsVer !== -1 && wsVer !== lastWsVer) {
      stopActiveTurn();
      refreshSeq += 1;
      sessionSeq += 1;
      atFileSeq += 1;
      if (atFileTimer !== undefined) {
        clearTimeout(atFileTimer);
        atFileTimer = undefined;
      }
      sessions.set([]);
      activeSessionId.set(undefined);
      timeline.set([]);
      pausedAtStepLimit.set(false);
      editingUserMsgId.set(undefined);
      pendingImages.set([]);
      atFiles.set([]);
      refreshError.set(undefined);
      lastWsVer = wsVer;
      lastConfigRev = cfgRev;
      lastOpen = open;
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

    const configChanged = cfgRev !== lastConfigRev;
    lastConfigRev = cfgRev;
    const justOpened = open && !lastOpen;
    lastOpen = open;

    if (open && !initialized) {
      initialized = true;
      queueMicrotask(() => void refreshConfigAndSessions(true));
    } else if (open && (configChanged || justOpened)) {
      queueMicrotask(() => void refreshConfigAndSessions(false));
    } else if (!open && configChanged) {
      initialized = false;
    }
  });

  // `@` file completion query effect (debounced 100ms with staleness guards).
  effect(() => {
    const tok = atToken();
    const open = isOpen();
    const enabled = isEnabled();
    const wsVer = workspaceVersion();
    if (atFileTimer !== undefined) {
      clearTimeout(atFileTimer);
      atFileTimer = undefined;
    }
    atFileSeq += 1;
    if (!tok || !open || !enabled) {
      atFiles.set([]);
      return;
    }
    const seq = atFileSeq;
    const q = tok.query;
    atFileTimer = setTimeout(() => {
      atFileTimer = undefined;
      if (seq !== atFileSeq || workspaceVersion() !== wsVer || !isOpen() || !isEnabled()) return;
      const latestTok = atToken();
      if (!latestTok || latestTok.query !== q) return;
      void bridge
        .listFiles(q)
        .then((res) => {
          if (seq !== atFileSeq || workspaceVersion() !== wsVer || !isOpen() || !isEnabled()) return;
          const curTok = atToken();
          if (!curTok || curTok.query !== q) return;
          if (res.ok) atFiles.set(res.files ?? []);
        })
        .catch(() => {
          // Ignore transient file completion errors.
        });
    }, 100);
  });

  async function ensureActiveSession(expectedSessionSeq: number, expectedWsVer: number): Promise<string | undefined> {
    const existing = activeSessionId();
    if (existing) return existing;
    const p = activeProviderConfig();
    const m = activeModelConfig();
    const res = await bridge.createSession(p?.id, m?.id);
    if (sessionSeq !== expectedSessionSeq || workspaceVersion() !== expectedWsVer) return undefined;
    if (!res.ok || !res.session) {
      showErrorToast(res);
      return undefined;
    }
    activeSessionId.set(res.session.sessionId);
    return res.session.sessionId;
  }

  function flushPendingDeltas() {
    if (flushTimer !== undefined) {
      clearTimeout(flushTimer);
      flushTimer = undefined;
    }
    if (!pendingThinking && !pendingText && pendingArgs.size === 0) return;

    let list = timeline();
    const sid = activeSessionId() ?? "";
    if (pendingThinking) {
      list = applyStreamEventToTimeline(
        list,
        { type: "thinking_delta", sessionId: sid, delta: pendingThinking },
        activeTurnIdSeed,
      ).timeline;
      pendingThinking = "";
    }
    if (pendingText) {
      list = applyStreamEventToTimeline(
        list,
        { type: "text_delta", sessionId: sid, delta: pendingText },
        activeTurnIdSeed,
      ).timeline;
      pendingText = "";
    }
    if (pendingArgs.size > 0) {
      for (const [id, delta] of pendingArgs) {
        list = applyStreamEventToTimeline(
          list,
          { type: "tool_call_args_delta", sessionId: sid, id, delta },
          activeTurnIdSeed,
        ).timeline;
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
        steps: last.steps.map((step) => ({
          ...step,
          thinkingActive: false,
          tools: step.tools.map((tc) =>
            tc.status === "running"
              ? { ...tc, status: "stopped", outputText: tc.outputText || t("ai.panel.stopped") }
              : tc,
          ),
        })),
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

    flushPendingDeltas();
    const res = applyStreamEventToTimeline(timeline(), ev, activeTurnIdSeed);
    timeline.set(res.timeline);
    if (res.pausedAtStepLimit !== undefined) {
      pausedAtStepLimit.set(res.pausedAtStepLimit);
      if (res.stepsExecuted && res.stepsExecuted > 0) {
        pausedStepCount.set(res.stepsExecuted);
      } else {
        pausedStepCount.set(aiConfig()?.maxToolSteps ?? 25);
      }
    }
    if (!userScrolledUp()) {
      queueMicrotask(() => scrollToBottom(false));
    }
  }

  async function pumpEvents(gen: number) {
    aiRunning.set(true);
    try {
      while (true) {
        const ev = await bridge.nextEvent();
        if (gen !== turnGen) break;
        if (ev === null) break;
        applyStreamEvent(ev);
        if (ev.type === "turn_complete" || ev.type === "error") {
          break;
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
    const expectedSessionSeq = sessionSeq;
    const expectedWsVer = workspaceVersion();
    compacting.set(true);
    queueMicrotask(() => scrollToBottom(false));
    try {
      const res = await bridge.compactSession({
        sessionId: sid,
        providerId: activeProviderConfig()?.id,
        modelId: activeModelConfig()?.id,
      });
      if (sessionSeq !== expectedSessionSeq || workspaceVersion() !== expectedWsVer) return;
      if (!res.ok || !res.summary) {
        timeline.set([
          ...timeline(),
          {
            kind: "error",
            id: `err-${Date.now()}`,
            code: res.code ?? undefined,
            message: res.error || res.code || "操作失败",
          },
        ]);
        return;
      }
      // Only leave the compact divider in the stream, no duplicate Toast (A6).
      timeline.set([
        ...timeline(),
        { kind: "compact", id: `compact-${Date.now()}`, summary: res.summary },
      ]);
      queueMicrotask(() => scrollToBottom(false));
    } finally {
      compacting.set(false);
    }
  }

  async function launchTurn(opts: {
    userText?: string;
    images?: PendingImage[];
    editMessageId?: string;
  }) {
    if (aiRunning() || compacting()) return;
    const expectedSessionSeq = sessionSeq;
    const expectedWsVer = workspaceVersion();
    bridge.flushEditors?.();

    const sid = await ensureActiveSession(expectedSessionSeq, expectedWsVer);
    if (!sid || sessionSeq !== expectedSessionSeq || workspaceVersion() !== expectedWsVer) return;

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

    const activeView = bridge.getActiveView?.();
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
      reasoningEffort: showReasoningSelector() ? selectedReasoning() : "default",
      ...(activeView ? { activeView } : {}),
    };

    const res = await bridge.startTurn(payload);
    if (sessionSeq !== expectedSessionSeq || workspaceVersion() !== expectedWsVer) {
      if (res.ok) bridge.cancelTurn();
      return;
    }
    if (!res.ok) {
      timeline.set([
        ...timeline(),
        {
          kind: "error",
          id: `err-${Date.now()}`,
          code: res.code ?? undefined,
          message: res.error || t("ai.panel.startTurnFailed"),
        },
      ]);
      return;
    }
    activeTurnIdSeed = `stream-${Date.now()}`;
    const myGen = ++turnGen;
    queueMicrotask(() => scrollToBottom(false));
    void pumpEvents(myGen);
  }

  function retryLastError(errorId: string) {
    if (aiRunning() || compacting()) return;
    timeline.set(timeline().filter((e) => e.id !== errorId));
    void launchTurn({});
  }

  function selectSlashItem(id: string) {
    menuHighlightIdx.set(0);
    menuDismissedFor.set(null);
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
      composerText.set(`/${skillName} `);
    }
  }

  function selectAtFile(relPath: string) {
    const tok = atToken();
    if (!tok) return;
    menuHighlightIdx.set(0);
    menuDismissedFor.set(null);
    composerText.set(applyAtCompletion(composerText(), tok.startIndex, relPath));
    atFiles.set([]);
  }

  function acceptHighlightedMenuItem(): boolean {
    const kind = activeMenuKind();
    if (!kind) return false;
    const idx = menuHighlightIdx();
    if (kind === "slash") {
      const item = visibleSlashItems()[idx];
      if (!item) return false;
      selectSlashItem(item.id);
      return true;
    }
    if (kind === "at") {
      const file = visibleAtFiles()[idx];
      if (!file) return false;
      selectAtFile(file);
      return true;
    }
    return false;
  }

  function handleComposerKeyDown(e: { key: string; shift?: boolean; preventDefault?: () => void }) {
    const kind = activeMenuKind();
    const len = activeMenuLength();
    if (!kind || len === 0) return;

    if (e.key === "ArrowDown") {
      e.preventDefault?.();
      menuHighlightIdx.set((menuHighlightIdx() + 1) % len);
      return;
    }
    if (e.key === "ArrowUp") {
      e.preventDefault?.();
      menuHighlightIdx.set((menuHighlightIdx() - 1 + len) % len);
      return;
    }
    if (e.key === "Tab" || (e.key === "Enter" && !e.shift)) {
      e.preventDefault?.();
      acceptHighlightedMenuItem();
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault?.();
      menuDismissedFor.set(composerText());
    }
  }

  function handleSend() {
    if (compacting()) return;
    if (aiRunning()) {
      stopActiveTurn();
      return;
    }
    // If `/` or `@` menu is open, Enter accepts the highlighted item instead of sending (A3).
    if (acceptHighlightedMenuItem()) {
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

  async function pickAttachment() {
    if (!visionEnabled()) return;
    const res = await bridge.pickImage();
    if (!res.ok) {
      showErrorToast(res);
      return;
    }
    if (res.cancelled || !res.dataBase64 || !res.mimeType) return;
    const item: PendingImage = {
      id: `img-${Date.now()}`,
      name: res.name ?? "image.png",
      mimeType: res.mimeType,
      dataBase64: res.dataBase64,
      dataUri: `data:${res.mimeType};base64,${res.dataBase64}`,
    };
    pendingImages.set([...pendingImages(), item]);
  }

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

  const panelWidth = () => aiPanelDragWidth() ?? aiPanelWidth();

  return (
    <If when={isEnabled() && isOpen()}>
      <View
        testID="ai-companion-panel"
        class="bg-background"
        style={
          props.docked
            ? {
                position: "absolute",
                top: TITLE_BAR,
                right: 0,
                bottom: 0,
                width: panelWidth(),
                flexDirection: "row",
              }
            : {
                width: panelWidth(),
                flexShrink: 0,
                flexDirection: "row",
                height: "100%",
              }
        }
      >
        {/* Left draggable resize handle (320..560pt, commits width on release) */}
        <View
          testID="ai-panel-resize-handle"
          class="hover:bg-primary/20"
          style={{
            width: SPACE[4],
            height: "100%",
            cursor: "ew-resize",
          }}
          onStartShouldSetResponder={() => true}
          onResponderGrant={(e) => {
            dragStartX = e.pageX;
            dragStartWidth = panelWidth();
          }}
          onResponderMove={(e) => {
            aiPanelDragWidth.set(clampAiPanelWidth(dragStartWidth + (dragStartX - e.pageX)));
          }}
          onResponderRelease={() => {
            const finalW = aiPanelDragWidth();
            aiPanelDragWidth.set(undefined);
            if (finalW !== undefined) setAiPanelWidth(finalW);
          }}
          onResponderTerminate={() => {
            aiPanelDragWidth.set(undefined);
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
          {/* 1. Panel Header: reuses Toolbar for exact height/divider alignment (B8) + fixed title & 3 icons (D3) */}
          <Toolbar>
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
              {t("ai.panel.title")}
            </Text>
            <IconBtn
              testID="ai-panel-new-btn"
              icon="plus"
              tooltip={tip(t("ai.panel.newSession"))}
              onPress={() => void startNewSession()}
            />
            <Popover
              open={historyOpen()}
              onOpenChange={(e) => {
                historyOpen.set(e.open);
                if (!e.open) confirmDeleteId.set(undefined);
              }}
              placement="bottom"
              align="end"
              offset={SPACE[4]}
              popupClass="bg-popover border border-border"
              popupStyle={{
                width: 280,
                maxHeight: 320,
                borderRadius: RADIUS.md,
                padding: SPACE[4],
                boxShadow: popoverShadow(),
              }}
              trigger={
                <View
                  testID="ai-panel-history-btn"
                  tooltip={tip(t("ai.panel.history"))}
                  onPress={() => historyOpen.set(!historyOpen())}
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
            >
              <View testID="ai-history-popover" style={{ gap: SPACE[2] }}>
                <If when={sessions().length === 0}>
                  <View style={{ padding: SPACE[12], alignItems: "center" }}>
                    <Text
                      style={{
                        fontSize: FONT_SIZE.caption,
                        lineHeight: LINE_HEIGHT.caption,
                      }}
                      class="text-muted-foreground"
                    >
                      {t("ai.panel.historyEmpty")}
                    </Text>
                  </View>
                </If>
                <If when={sessions().length > 0}>
                  <Scroll smoothWheel style={{ maxHeight: 300 }}>
                    <View style={{ gap: SPACE[2] }}>
                      <Each of={sessions()} key={(s) => s.sessionId}>
                        {(s) => {
                          const active = () => s().sessionId === activeSessionId();
                          const armed = () => confirmDeleteId() === s().sessionId;
                          return (
                            <View
                              testID={`ai-history-row-${s().sessionId}`}
                              class={active() ? "bg-accent" : "hover:bg-muted"}
                              style={{
                                height: CONTROL.md,
                                paddingHorizontal: SPACE[8],
                                borderRadius: RADIUS.sm,
                                flexDirection: "row",
                                alignItems: "center",
                                gap: SPACE[6],
                                ...colorTransition(),
                              }}
                            >
                              <View
                                onPress={() => void selectSession(s().sessionId)}
                                style={{
                                  flex: 1,
                                  minWidth: 0,
                                  height: "100%",
                                  flexDirection: "row",
                                  alignItems: "center",
                                  gap: SPACE[6],
                                }}
                              >
                                <View style={{ width: SPACE[12], alignItems: "center" }}>
                                  <If when={active()}>
                                    <Icon name="check" size="sm" tone="primary" />
                                  </If>
                                </View>
                                <Text
                                  style={{
                                    flex: 1,
                                    minWidth: 0,
                                    fontSize: FONT_SIZE.caption,
                                    lineHeight: LINE_HEIGHT.caption,
                                    numberOfLines: 1,
                                    textOverflow: "ellipsis",
                                  }}
                                  class="text-foreground"
                                >
                                  {s().title || t("ai.panel.newSession")}
                                </Text>
                                <Text
                                  style={{
                                    fontSize: FONT_SIZE.micro,
                                    lineHeight: LINE_HEIGHT.micro,
                                    fontVariant: ["tabular-nums"],
                                    flexShrink: 0,
                                    numberOfLines: 1,
                                    textOverflow: "ellipsis",
                                  }}
                                  class="text-muted-foreground"
                                >
                                  {(() => {
                                    const ms = Date.parse(s().updatedAt);
                                    return Number.isFinite(ms)
                                      ? formatRelativeTime(Math.floor(ms / 1000), locale())
                                      : "";
                                  })()}
                                </Text>
                              </View>
                              <View
                                testID={`ai-history-delete-${s().sessionId}`}
                                onPress={() => void deleteHistorySession(s().sessionId)}
                                class={`hover:bg-destructive/15 ${FOCUS_RING}`}
                                style={{
                                  height: CONTROL.sm,
                                  paddingHorizontal: armed() ? SPACE[6] : SPACE[4],
                                  borderRadius: RADIUS.sm,
                                  alignItems: "center",
                                  justifyContent: "center",
                                  flexShrink: 0,
                                }}
                              >
                                <If when={armed()}>
                                  <Text
                                    style={{
                                      fontSize: FONT_SIZE.micro,
                                      lineHeight: LINE_HEIGHT.micro,
                                      numberOfLines: 1,
                                      textOverflow: "ellipsis",
                                    }}
                                    class="text-destructive"
                                  >
                                    {t("ai.panel.deleteSessionConfirm")}
                                  </Text>
                                </If>
                                <If when={!armed()}>
                                  <Icon name="trash" size="sm" tone="muted-foreground" />
                                </If>
                              </View>
                            </View>
                          );
                        }}
                      </Each>
                    </View>
                  </Scroll>
                </If>
              </View>
            </Popover>
            <IconBtn
              testID="ai-panel-close-btn"
              icon="x"
              tooltip={tip(t("ai.panel.close"), "mod+j")}
              onPress={closePanel}
            />
          </Toolbar>

          <If when={refreshError()}>
            <View
              testID="ai-panel-refresh-error"
              class="border-b border-border bg-muted/40"
              style={{ paddingHorizontal: SPACE[12], paddingVertical: SPACE[8], flexShrink: 0 }}
            >
              <ErrorDisplay
                error={refreshError()}
                action={
                  <Btn
                    testID="ai-panel-refresh-retry"
                    size="sm"
                    variant="outline"
                    label={t("ai.panel.retry")}
                    onPress={() => void refreshConfigAndSessions(true)}
                  />
                }
                onDismiss={() => refreshError.set(undefined)}
              />
            </View>
          </If>

          {/* 2. Conversation Message Stream */}
          <View style={{ flex: 1, minHeight: 0, position: "relative" }}>
            <If when={availableModels().length === 0}>
              <View testID="ai-panel-no-model" style={{ flex: 1 }}>
                <EmptyState
                  placement="local"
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
                contentStyle={{ width: "100%", padding: SPACE[12], gap: SPACE[16] }}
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
                {/* Empty configured session stays cleanly blank (D4) */}
                <Each of={timeline()} key={(entry) => entry.id}>
                  {(entrySignal) => {
                    const entry = () => entrySignal();

                    return (
                      <View style={{ gap: SPACE[8], minWidth: 0 }}>
                        {/* User Message Bubble */}
                        <If when={entry().kind === "user"}>
                          {(() => {
                            const u = () => entry() as Extract<TimelineEntry, { kind: "user" }>;
                            return (
                              <UserMessageRow
                                msg={u}
                                editing={() => editingUserMsgId() === u().id}
                                editingText={() => editingUserText()}
                                onChangeEditText={(v) => editingUserText.set(v)}
                                onStartEdit={() => {
                                  editingUserMsgId.set(u().id);
                                  editingUserText.set(u().text);
                                }}
                                onCancelEdit={() => editingUserMsgId.set(undefined)}
                                onSubmitEdit={() => {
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
                            );
                          })()}
                        </If>

                        {/* Assistant Message Turn: step-ordered (A1), process disclosure (D1), hover-only usage (D6) */}
                        <If when={entry().kind === "assistant"}>
                          {(() => {
                            const a = () =>
                              entry() as Extract<TimelineEntry, { kind: "assistant" }>;
                            return (
                              <View
                                testID={`ai-assistant-msg-${a().id}`}
                                class="group"
                                style={{ gap: SPACE[8], minWidth: 0 }}
                              >
                                <Each of={a().steps} key={(step) => step.id}>
                                  {(stepSig) => {
                                    const step = () => stepSig();
                                    const hasText = () => step().text.trim().length > 0;
                                    const hasThinking = () =>
                                      step().thinking.trim().length > 0 || step().thinkingActive;
                                    return (
                                      <View style={{ gap: SPACE[6], minWidth: 0 }}>
                                        {/* Actual order: thinking -> text -> tools (A1) */}
                                        <If when={hasText() && hasThinking()}>
                                          <StepThinkingDisclosure step={step} />
                                        </If>
                                        <If when={hasText()}>
                                          <AssistantMarkdownBlock
                                            text={() => step().text}
                                            streaming={() => a().streaming}
                                          />
                                        </If>
                                        <StepProcessDisclosure
                                          step={step}
                                          turnStreaming={() => a().streaming}
                                          includeThinking={() => !hasText()}
                                        />
                                      </View>
                                    );
                                  }}
                                </Each>

                                {/* Per-turn stats fade in on hover only (D6) */}
                                <If
                                  when={
                                    !a().streaming &&
                                    ((a().inputTokens ?? 0) > 0 ||
                                      (a().outputTokens ?? 0) > 0 ||
                                      (a().durationMs ?? 0) > 0)
                                  }
                                >
                                  <View
                                    class="opacity-0 group-hover:opacity-100"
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

                        {/* Plain-language Error Banner (A5) */}
                        <If when={entry().kind === "error"}>
                          {(() => {
                            const errEntry = () =>
                              entry() as Extract<TimelineEntry, { kind: "error" }>;
                            return (
                              <ErrorBannerRow
                                entry={errEntry}
                                onOpenSettings={() => bridge.openAiSettings?.()}
                                onRetry={() => retryLastError(errEntry().id)}
                              />
                            );
                          })()}
                        </If>
                      </View>
                    );
                  }}
                </Each>

                {/* In-progress `/compact` indicator row (A6) */}
                <If when={compacting()}>
                  <View
                    testID="ai-compacting-row"
                    style={{
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[6],
                      paddingVertical: SPACE[4],
                    }}
                  >
                    <Icon name="activity" size="sm" tone="muted-foreground" />
                    <Text
                      style={{
                        fontSize: FONT_SIZE.caption,
                        lineHeight: LINE_HEIGHT.caption,
                      }}
                      class="text-muted-foreground"
                    >
                      {t("ai.panel.compacting")}
                    </Text>
                  </View>
                </If>

                {/* Step-limit pause guardrail (C9) */}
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
                        fontVariant: ["tabular-nums"],
                      }}
                      class="text-secondary-foreground"
                    >
                      {t("ai.panel.stepLimitBanner", { steps: pausedStepCount() })}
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

            {/* Floating "Back to bottom" pill with popover background + shadow (B9) */}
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
                <View
                  testID="ai-scroll-bottom-btn"
                  onPress={() => scrollToBottom(true)}
                  class={`bg-popover border border-border hover:bg-muted ${FOCUS_RING}`}
                  style={{
                    height: CONTROL.sm,
                    paddingHorizontal: SPACE[12],
                    borderRadius: RADIUS.full,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[4],
                    boxShadow: popoverShadow(),
                    ...colorTransition(),
                  }}
                >
                  <Icon name="arrowDown" size="sm" tone="secondary-foreground" />
                  <Text
                    style={{
                      fontSize: FONT_SIZE.micro,
                      lineHeight: LINE_HEIGHT.micro,
                      numberOfLines: 1,
                      textOverflow: "ellipsis",
                    }}
                    class="text-secondary-foreground"
                  >
                    {t("ai.panel.scrollToBottom")}
                  </Text>
                </View>
              </View>
            </If>
          </View>

          {/* 3. Bottom Composer Box (with anchored floating `/` & `@` overlays, A3 / A4 / A9) */}
          <If when={availableModels().length > 0}>
            <View style={{ padding: SPACE[12], position: "relative" }}>
              {/* `/` Slash Commands Floating Overlay (anchored above composer, no layout shift) */}
              <If when={visibleSlashItems().length > 0}>
                <View
                  testID="ai-slash-menu"
                  class="bg-popover border border-border"
                  style={{
                    position: "absolute",
                    bottom: "100%",
                    left: SPACE[12],
                    right: SPACE[12],
                    marginBottom: SPACE[4],
                    zIndex: 30,
                    borderRadius: RADIUS.md,
                    padding: SPACE[4],
                    gap: SPACE[2],
                    boxShadow: popoverShadow(),
                  }}
                >
                  <Each of={visibleSlashItems()} key={(it) => it.id}>
                    {(it, idx) => {
                      const highlighted = () => idx() === menuHighlightIdx();
                      return (
                        <View
                          testID={`ai-slash-item-${it().id}`}
                          onPress={() => selectSlashItem(it().id)}
                          class={highlighted() ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted ${FOCUS_RING}`}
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
                      );
                    }}
                  </Each>
                </View>
              </If>

              {/* `@` File Autocomplete Floating Overlay (same row height as `/`, dimmed directory prefix C8) */}
              <If when={visibleAtFiles().length > 0}>
                <View
                  testID="ai-at-menu"
                  class="bg-popover border border-border"
                  style={{
                    position: "absolute",
                    bottom: "100%",
                    left: SPACE[12],
                    right: SPACE[12],
                    marginBottom: SPACE[4],
                    zIndex: 30,
                    borderRadius: RADIUS.md,
                    padding: SPACE[4],
                    gap: SPACE[2],
                    boxShadow: popoverShadow(),
                  }}
                >
                  <Each of={visibleAtFiles()} key={(f) => f}>
                    {(f, idx) => {
                      const highlighted = () => idx() === menuHighlightIdx();
                      const parts = () => splitRelativePath(f());
                      return (
                        <View
                          testID={`ai-at-item-${f()}`}
                          onPress={() => selectAtFile(f())}
                          class={highlighted() ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted ${FOCUS_RING}`}
                          style={{
                            height: CONTROL.md,
                            paddingHorizontal: SPACE[8],
                            borderRadius: RADIUS.sm,
                            flexDirection: "row",
                            alignItems: "center",
                          }}
                        >
                          <If when={parts().dir.length > 0}>
                            <Text
                              style={{
                                fontSize: FONT_SIZE.caption,
                                lineHeight: LINE_HEIGHT.caption,
                                fontFamily: MONO,
                                flexShrink: 1,
                                numberOfLines: 1,
                                textOverflow: "ellipsis",
                              }}
                              class="text-muted-foreground"
                            >
                              {parts().dir}
                            </Text>
                          </If>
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
                            {parts().file}
                          </Text>
                        </View>
                      );
                    }}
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
                            tooltip={tip(t("common.delete"))}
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
                  submitBehavior="submit"
                  value={composerText()}
                  onChange={(e) => {
                    composerText.set(e.value);
                    menuDismissedFor.set(null);
                  }}
                  onKeyDown={handleComposerKeyDown}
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
                        if (m?.reasoningEffort && m.reasoningEffort !== "default") {
                          selectedReasoning.set(m.reasoningEffort as AiReasoningEffort);
                        }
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

                  {/* Reasoning effort selector: only shown for reasoning-capable models (B4 / D5) */}
                  <If when={showReasoningSelector()}>
                    <AppMenu
                      entries={reasoningEntries()}
                      onSelect={(level) =>
                        selectedReasoning.set(level as AiReasoningEffort)
                      }
                      align="start"
                      trigger={
                        <CompactTrigger
                          testID="ai-reasoning-trigger"
                          label={t("ai.panel.thinkingEffortTrigger", {
                            level: t(reasoningLabelKey(selectedReasoning())),
                          })}
                          maxWidth={88}
                        />
                      }
                    />
                  </If>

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
                        compacting() ||
                        (!aiRunning() &&
                          !composerText().trim() &&
                          pendingImages().length === 0)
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
    </If>
  );
}

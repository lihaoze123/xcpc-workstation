// Types, pure timeline/formatting helpers, and DI bridge for the Phase 12C AI Companion Panel.

import type { JsonReportResultJs } from "xcpc-workstation/native";
import type { MessageKey } from "../i18n";
import type { AiExecutionMode } from "../store";
import type { ActiveViewSnapshot } from "./activeView";
import type { AiModelConfig, AiReasoningEffort } from "./types";

export interface SessionSummary {
  session_id: string;
  bucket_id: string;
  title: string;
  created_at: string;
  updated_at: string;
  message_count: number;
  provider_id?: string;
  model_id?: string;
}

export interface BlobRef {
  sha256: string;
  ext: string;
  mime: string;
  rel_path: string;
}

export interface StoredToolCall {
  id: string;
  name: string;
  arguments_json: string;
  extra_content?: unknown;
}

export type SessionEvent =
  | {
      type: "header";
      session_id: string;
      bucket_id: string;
      title: string;
      created_at: string;
      provider_id?: string;
      model_id?: string;
    }
  | {
      type: "user_message";
      id: string;
      text: string;
      images?: BlobRef[];
      view_context?: ActiveViewSnapshot;
      created_at: string;
    }
  | {
      type: "assistant_message";
      id: string;
      text: string;
      thinking?: string;
      encrypted_content?: string;
      tool_calls?: StoredToolCall[];
      created_at: string;
    }
  | {
      type: "tool_result";
      tool_call_id: string;
      name: string;
      output: string;
      blob?: BlobRef;
      duration_ms: number;
      is_error: boolean;
      created_at: string;
    }
  | {
      type: "usage";
      input_tokens: number;
      output_tokens: number;
      duration_ms: number;
      created_at: string;
    }
  | {
      type: "compact_checkpoint";
      summary: string;
      created_at: string;
    };

export interface SessionRecord {
  summary: SessionSummary;
  events: SessionEvent[];
}

export interface LoadedSessionPayload {
  record: SessionRecord;
  blobs: Record<string, string>;
}

export interface SkillSummary {
  name: string;
  description: string;
  tier: string;
}

export interface PendingImage {
  id: string;
  name: string;
  mimeType: string;
  dataBase64: string;
  dataUri: string;
}

export type DesktopAgentEvent =
  | { type: "thinking_delta"; session_id: string; delta: string }
  | { type: "text_delta"; session_id: string; delta: string }
  | { type: "tool_call_start"; session_id: string; id: string; name: string }
  | { type: "tool_call_args_delta"; session_id: string; id: string; delta: string }
  | { type: "tool_exec_start"; session_id: string; id: string; name: string; args_json: string }
  | {
      type: "tool_exec_finish";
      session_id: string;
      id: string;
      name: string;
      ok: boolean;
      output_text: string;
      duration_ms: number;
      image_data_uri?: string | null;
    }
  | { type: "usage"; session_id: string; input_tokens: number; output_tokens: number }
  | {
      type: "turn_complete";
      session_id: string;
      steps_executed: number;
      paused_at_step_limit: boolean;
      cancelled: boolean;
      duration_ms: number;
      input_tokens: number;
      output_tokens: number;
    }
  | { type: "error"; session_id: string; code?: string; message: string };

export interface ToolCardItem {
  id: string;
  name: string;
  argsJson: string;
  status: "running" | "ok" | "error" | "stopped";
  outputText: string;
  durationMs: number;
  imageDataUri?: string;
}

/** Single model step within an assistant turn: rendered in actual arrival order (thinking -> text -> tools). */
export interface AssistantStep {
  id: string;
  thinking: string;
  thinkingActive: boolean;
  text: string;
  tools: ToolCardItem[];
}

export type TimelineEntry =
  | {
      kind: "user";
      id: string;
      text: string;
      imageUris: string[];
    }
  | {
      kind: "assistant";
      id: string;
      steps: AssistantStep[];
      streaming: boolean;
      inputTokens?: number;
      outputTokens?: number;
      durationMs?: number;
    }
  | {
      kind: "compact";
      id: string;
      summary: string;
    }
  | {
      kind: "error";
      id: string;
      code?: string;
      message: string;
    };

export interface AiCompanionBridge {
  getSettings(): Promise<JsonReportResultJs>;
  listSessions(): Promise<JsonReportResultJs>;
  createSession(providerId?: string, modelId?: string): Promise<JsonReportResultJs>;
  loadSession(sessionId: string): Promise<JsonReportResultJs>;
  deleteSession(sessionId: string): Promise<JsonReportResultJs>;
  listSkills(): Promise<JsonReportResultJs>;
  listFiles(query: string): Promise<JsonReportResultJs>;
  startTurn(reqJson: string): Promise<JsonReportResultJs>;
  nextEvent(): Promise<string | null>;
  cancelTurn(): void;
  compactSession(reqJson: string): Promise<JsonReportResultJs>;
  pickImage(): Promise<JsonReportResultJs>;
  flushEditors?(): void;
  openAiSettings?(): void;
  getActiveView?(): ActiveViewSnapshot | undefined;
}

export interface StartTurnPayload {
  sessionId: string;
  userText?: string;
  images?: { mimeType: string; dataBase64: string }[];
  editMessageId?: string;
  mode: AiExecutionMode;
  providerId?: string;
  modelId?: string;
  reasoningEffort?: AiReasoningEffort;
  activeView?: ActiveViewSnapshot;
}

/** Formats token count compactly (`842`, `1.2k`, `12.5k`). */
export function formatTokenCount(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return "0";
  if (n < 1000) return String(Math.round(n));
  return `${(n / 1000).toFixed(1)}k`;
}

/** Formats duration compactly (`38ms`, `1.4s`, `14s`). */
export function formatDurationMs(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return "0ms";
  if (ms < 1000) return `${Math.round(ms)}ms`;
  const secs = ms / 1000;
  return secs >= 10 ? `${Math.round(secs)}s` : `${secs.toFixed(1)}s`;
}

/** Extracts leading `/` command query when composer starts with `/` and has no whitespace yet. */
export function extractSlashQuery(text: string): string | null {
  if (!text.startsWith("/")) return null;
  if (text.includes("\n") || text.includes(" ")) return null;
  return text.slice(1).toLowerCase();
}

/** Extracts trailing `@query` token for workspace relative path autocomplete. */
export function extractAtQuery(text: string): { query: string; startIndex: number } | null {
  const match = text.match(/(?:^|\s)@([^\s@]*)$/);
  if (!match) return null;
  const query = match[1] ?? "";
  const startIndex = text.length - query.length - 1;
  return { query, startIndex };
}

/** Replaces the active `@query` token with the selected relative path. */
export function applyAtCompletion(text: string, startIndex: number, relPath: string): string {
  return `${text.slice(0, startIndex)}${relPath} `;
}

/** Splits a relative file path into dimmed directory prefix and primary filename. */
export function splitRelativePath(relPath: string): { dir: string; file: string } {
  const idx = relPath.lastIndexOf("/");
  if (idx < 0) return { dir: "", file: relPath };
  return { dir: relPath.slice(0, idx + 1), file: relPath.slice(idx + 1) };
}

/** Heuristic: whether a model supports explicit reasoning effort levels (Phase 12 UX B4 / D5). */
export function modelSupportsReasoning(model: AiModelConfig | undefined): boolean {
  if (!model) return false;
  if (model.reasoning_effort && model.reasoning_effort !== "default") return true;
  const id = model.id.toLowerCase();
  return (
    /\b(o1|o3|o4)\b/.test(id) ||
    id.startsWith("o1-") ||
    id.startsWith("o3-") ||
    id.startsWith("o4-") ||
    id.includes("gpt-5") ||
    id.includes("reasoner") ||
    id.includes("deepseek-r1") ||
    id.includes("thinking") ||
    id.includes("qwq") ||
    id.includes("claude-3-7") ||
    id.includes("claude-sonnet-4") ||
    id.includes("claude-opus-4") ||
    id.includes("gemini-2.5") ||
    id.includes("gemini-3")
  );
}

export interface AiErrorPresentation {
  messageKey: MessageKey;
  action: "open_settings" | "retry";
}

/** Maps Core error code (with fallback inspection of raw message) to a user-facing message key and next action (A5). */
export function resolveAiErrorInfo(code: string | undefined, rawMessage: string): AiErrorPresentation {
  const c = (code ?? "").toLowerCase();
  const raw = rawMessage.toLowerCase();
  if (c === "auth" || raw.includes("http 401") || raw.includes("http 403") || raw.includes("invalid api key")) {
    return { messageKey: "ai.panel.error.auth", action: "open_settings" };
  }
  if (c === "not_found" || raw.includes("http 404") || raw.includes("model not found")) {
    return { messageKey: "ai.panel.error.notFound", action: "open_settings" };
  }
  if (c === "rate_limit" || raw.includes("http 429") || raw.includes("rate limit") || raw.includes("quota")) {
    return { messageKey: "ai.panel.error.rateLimit", action: "retry" };
  }
  if (c === "timeout" || raw.includes("stream stalled") || raw.includes("timed out") || raw.includes("timeout")) {
    return { messageKey: "ai.panel.error.timeout", action: "retry" };
  }
  if (c === "network" || raw.includes("network error") || raw.includes("dns") || raw.includes("connection refused")) {
    return { messageKey: "ai.panel.error.network", action: "open_settings" };
  }
  if (c === "config" || raw.includes("invalid configuration") || raw.includes("ai.toml")) {
    return { messageKey: "ai.panel.error.config", action: "open_settings" };
  }
  return { messageKey: "ai.panel.error.unknown", action: "retry" };
}

function cloneAssistantEntry(entry: Extract<TimelineEntry, { kind: "assistant" }>): Extract<TimelineEntry, { kind: "assistant" }> {
  return {
    ...entry,
    steps: entry.steps.map((s) => ({ ...s, tools: [...s.tools] })),
  };
}

function ensureStreamingTurn(
  list: TimelineEntry[],
  idSeed: string,
): Extract<TimelineEntry, { kind: "assistant" }> {
  const last = list[list.length - 1];
  if (last && last.kind === "assistant" && last.streaming) {
    const cloned = cloneAssistantEntry(last);
    list[list.length - 1] = cloned;
    return cloned;
  }
  const created: Extract<TimelineEntry, { kind: "assistant" }> = {
    kind: "assistant",
    id: idSeed,
    steps: [],
    streaming: true,
  };
  list.push(created);
  return created;
}

function ensureCurrentStep(
  turn: Extract<TimelineEntry, { kind: "assistant" }>,
  startNewIfHasTools: boolean,
): AssistantStep {
  const last = turn.steps[turn.steps.length - 1];
  if (!last || (startNewIfHasTools && last.tools.length > 0)) {
    const step: AssistantStep = {
      id: `${turn.id}-step-${turn.steps.length}`,
      thinking: "",
      thinkingActive: false,
      text: "",
      tools: [],
    };
    turn.steps.push(step);
    return step;
  }
  return last;
}

function findToolInTurn(
  turn: Extract<TimelineEntry, { kind: "assistant" }>,
  toolId: string,
): { step: AssistantStep; index: number } | undefined {
  for (let i = turn.steps.length - 1; i >= 0; i -= 1) {
    const step = turn.steps[i]!;
    const idx = step.tools.findIndex((t) => t.id === toolId);
    if (idx >= 0) return { step, index: idx };
  }
  return undefined;
}

/**
 * Pure reducer applying a single streaming `DesktopAgentEvent` onto a `TimelineEntry[]`.
 * Produces the exact same step-based structure as `buildDisplayTimeline` on persisted JSONL (A1).
 */
export function applyStreamEventToTimeline(
  prevList: readonly TimelineEntry[],
  ev: DesktopAgentEvent,
  idSeed = `stream-${Date.now()}`,
): { timeline: TimelineEntry[]; pausedAtStepLimit?: boolean; stepsExecuted?: number } {
  const list = [...prevList];

  switch (ev.type) {
    case "thinking_delta": {
      const turn = ensureStreamingTurn(list, idSeed);
      const step = ensureCurrentStep(turn, true);
      step.thinking += ev.delta;
      step.thinkingActive = true;
      return { timeline: list };
    }
    case "text_delta": {
      const turn = ensureStreamingTurn(list, idSeed);
      const step = ensureCurrentStep(turn, true);
      step.thinkingActive = false;
      step.text += ev.delta;
      return { timeline: list };
    }
    case "tool_call_start": {
      const turn = ensureStreamingTurn(list, idSeed);
      const step = ensureCurrentStep(turn, false);
      step.thinkingActive = false;
      if (!step.tools.some((x) => x.id === ev.id)) {
        step.tools.push({
          id: ev.id,
          name: ev.name,
          argsJson: "",
          status: "running",
          outputText: "",
          durationMs: 0,
        });
      }
      return { timeline: list };
    }
    case "tool_call_args_delta": {
      const turn = ensureStreamingTurn(list, idSeed);
      const found = findToolInTurn(turn, ev.id);
      if (found) {
        const cur = found.step.tools[found.index]!;
        found.step.tools[found.index] = { ...cur, argsJson: cur.argsJson + ev.delta };
      }
      return { timeline: list };
    }
    case "tool_exec_start": {
      const turn = ensureStreamingTurn(list, idSeed);
      const found = findToolInTurn(turn, ev.id);
      if (found) {
        const cur = found.step.tools[found.index]!;
        found.step.tools[found.index] = { ...cur, argsJson: ev.args_json, status: "running" };
      } else {
        const step = ensureCurrentStep(turn, false);
        step.thinkingActive = false;
        step.tools.push({
          id: ev.id,
          name: ev.name,
          argsJson: ev.args_json,
          status: "running",
          outputText: "",
          durationMs: 0,
        });
      }
      return { timeline: list };
    }
    case "tool_exec_finish": {
      const turn = ensureStreamingTurn(list, idSeed);
      const found = findToolInTurn(turn, ev.id);
      if (found) {
        const cur = found.step.tools[found.index]!;
        found.step.tools[found.index] = {
          ...cur,
          status: ev.ok ? "ok" : "error",
          outputText: ev.output_text,
          durationMs: ev.duration_ms,
          imageDataUri: ev.image_data_uri ?? cur.imageDataUri,
        };
      }
      return { timeline: list };
    }
    case "usage": {
      const turn = ensureStreamingTurn(list, idSeed);
      turn.inputTokens = (turn.inputTokens ?? 0) + ev.input_tokens;
      turn.outputTokens = (turn.outputTokens ?? 0) + ev.output_tokens;
      return { timeline: list };
    }
    case "turn_complete": {
      const last = list[list.length - 1];
      if (last && last.kind === "assistant") {
        const cloned = cloneAssistantEntry(last);
        cloned.streaming = false;
        for (const s of cloned.steps) s.thinkingActive = false;
        cloned.durationMs = ev.duration_ms;
        cloned.inputTokens = ev.input_tokens || cloned.inputTokens;
        cloned.outputTokens = ev.output_tokens || cloned.outputTokens;
        list[list.length - 1] = cloned;
      }
      return {
        timeline: list,
        pausedAtStepLimit: ev.paused_at_step_limit,
        stepsExecuted: ev.steps_executed,
      };
    }
    case "error": {
      const last = list[list.length - 1];
      if (last && last.kind === "assistant" && last.streaming) {
        const cloned = cloneAssistantEntry(last);
        cloned.streaming = false;
        for (const s of cloned.steps) s.thinkingActive = false;
        list[list.length - 1] = cloned;
      }
      list.push({
        kind: "error",
        id: `err-${Date.now()}`,
        code: ev.code,
        message: ev.message,
      });
      return { timeline: list };
    }
  }
}

/** Converts persisted JSONL `SessionEvent[]` + resolved blobs into step-structured timeline entries (A1). */
export function buildDisplayTimeline(
  events: readonly SessionEvent[],
  blobs: Record<string, string>,
): TimelineEntry[] {
  const out: TimelineEntry[] = [];
  const toolIndex = new Map<string, ToolCardItem>();

  for (let i = 0; i < events.length; i += 1) {
    const ev = events[i]!;
    switch (ev.type) {
      case "header":
        break;
      case "compact_checkpoint":
        out.push({
          kind: "compact",
          id: `compact-${i}`,
          summary: ev.summary,
        });
        break;
      case "user_message": {
        const imageUris = (ev.images ?? [])
          .map((b) => blobs[b.sha256])
          .filter((u): u is string => Boolean(u));
        out.push({
          kind: "user",
          id: ev.id,
          text: ev.text,
          imageUris,
        });
        break;
      }
      case "assistant_message": {
        const tools: ToolCardItem[] = (ev.tool_calls ?? []).map((tc) => {
          const item: ToolCardItem = {
            id: tc.id,
            name: tc.name,
            argsJson: tc.arguments_json,
            status: "ok",
            outputText: "",
            durationMs: 0,
          };
          toolIndex.set(tc.id, item);
          return item;
        });
        const step: AssistantStep = {
          id: ev.id,
          thinking: ev.thinking ?? "",
          thinkingActive: false,
          text: ev.text,
          tools,
        };
        const prev = out[out.length - 1];
        if (prev && prev.kind === "assistant") {
          prev.steps.push(step);
        } else {
          out.push({
            kind: "assistant",
            id: ev.id,
            steps: [step],
            streaming: false,
          });
        }
        break;
      }
      case "tool_result": {
        const existing = toolIndex.get(ev.tool_call_id);
        const imageDataUri = ev.blob ? blobs[ev.blob.sha256] : undefined;
        if (existing) {
          existing.status = ev.is_error ? "error" : "ok";
          existing.outputText = ev.output;
          existing.durationMs = ev.duration_ms;
          if (imageDataUri) existing.imageDataUri = imageDataUri;
        } else {
          const fallback: ToolCardItem = {
            id: ev.tool_call_id,
            name: ev.name,
            argsJson: "",
            status: ev.is_error ? "error" : "ok",
            outputText: ev.output,
            durationMs: ev.duration_ms,
            imageDataUri,
          };
          const prev = out[out.length - 1];
          if (prev && prev.kind === "assistant" && prev.steps.length > 0) {
            prev.steps[prev.steps.length - 1]!.tools.push(fallback);
          } else {
            out.push({
              kind: "assistant",
              id: `tool-${i}`,
              steps: [
                {
                  id: `tool-step-${i}`,
                  thinking: "",
                  thinkingActive: false,
                  text: "",
                  tools: [fallback],
                },
              ],
              streaming: false,
            });
          }
        }
        break;
      }
      case "usage": {
        for (let j = out.length - 1; j >= 0; j -= 1) {
          const entry = out[j]!;
          if (entry.kind === "assistant") {
            entry.inputTokens = ev.input_tokens;
            entry.outputTokens = ev.output_tokens;
            entry.durationMs = ev.duration_ms;
            break;
          }
        }
        break;
      }
    }
  }
  return out;
}

/** First-line compact preview for a collapsed tool output. */
export function compactToolPreview(output: string): string {
  const first = output
    .split(/\r?\n/)
    .map((l) => l.trim())
    .find((l) => l.length > 0);
  if (!first) return "";
  return first.length > 80 ? `${first.slice(0, 80)}…` : first;
}

function basenameOf(p: string): string {
  const trimmed = p.replace(/\/+$/, "");
  const idx = trimmed.lastIndexOf("/");
  return idx >= 0 ? trimmed.slice(idx + 1) : trimmed;
}

/** Extracts raw action label and target detail for technical display / tests. */
export function formatToolDisplay(name: string, argsJson: string): { label: string; detail: string } {
  let parsed: Record<string, unknown> | undefined;
  try {
    const raw = JSON.parse(argsJson);
    if (raw && typeof raw === "object") parsed = raw as Record<string, unknown>;
  } catch {
    // Partial/streaming JSON.
  }

  if (name === "xcpc" && parsed && typeof parsed.action === "string") {
    const action = parsed.action;
    const inner =
      parsed.arguments && typeof parsed.arguments === "object"
        ? (parsed.arguments as Record<string, unknown>)
        : undefined;
    const target =
      (typeof inner?.id === "string" && inner.id) ||
      (typeof inner?.path === "string" && inner.path) ||
      (typeof inner?.query === "string" && inner.query) ||
      (typeof inner?.mode === "string" && inner.mode) ||
      "";
    return { label: action, detail: target };
  }

  if (parsed) {
    const detail =
      (typeof parsed.path === "string" && parsed.path) ||
      (typeof parsed.name === "string" && parsed.name) ||
      (typeof parsed.xcpc_group === "string" && parsed.xcpc_group) ||
      (typeof parsed.pattern === "string" && parsed.pattern) ||
      (typeof parsed.query === "string" && parsed.query) ||
      "";
    return { label: name, detail };
  }

  return { label: name, detail: "" };
}

const XCPC_ACTION_HUMAN_ZH: Record<string, string> = {
  get_training_dashboard: "查看训练总览",
  list_training_problems: "查看训练题目",
  search_training_problems: "搜索训练题目",
  get_training_problem: "查看题目详情",
  list_problems: "查看题库列表",
  get_problem: "读取题目",
  read_problem: "读取题目",
  write_problem: "保存题目",
  create_problem: "新建题目",
  build_package: "构建并校验题包",
  stress_package: "对拍验证",
  stress_practice: "对拍验证",
  run_practice: "运行样例测试",
  compile_and_diagnose: "编译题面预览",
  render_page_png: "渲染页面预览",
  list_contests: "查看比赛列表",
  get_contest: "查看比赛",
  list_notes: "查看笔记列表",
  read_note: "读取笔记",
  write_note: "保存笔记",
  list_snippets: "查看算法模板",
  read_snippet: "读取算法模板",
  write_snippet: "保存算法模板",
  list_skills: "查看技能",
};

const XCPC_ACTION_HUMAN_EN: Record<string, string> = {
  get_training_dashboard: "View training overview",
  list_training_problems: "List training problems",
  search_training_problems: "Search training problems",
  get_training_problem: "Inspect problem",
  list_problems: "List problems",
  get_problem: "Read problem",
  read_problem: "Read problem",
  write_problem: "Save problem",
  create_problem: "Create problem",
  build_package: "Build & verify package",
  stress_package: "Stress test package",
  stress_practice: "Stress test solution",
  run_practice: "Run sample tests",
  compile_and_diagnose: "Compile statement",
  render_page_png: "Render page preview",
  list_contests: "List contests",
  get_contest: "Inspect contest",
  list_notes: "List notes",
  read_note: "Read note",
  write_note: "Save note",
  list_snippets: "List snippets",
  read_snippet: "Read snippet",
  write_snippet: "Save snippet",
  list_skills: "List skills",
};

/** Returns a human-readable plain-language description of a tool call (D2). */
export function formatToolHuman(name: string, argsJson: string, isZh: boolean): { action: string; target: string } {
  const { label, detail } = formatToolDisplay(name, argsJson);

  if (name === "read") {
    const file = detail ? basenameOf(detail) : "";
    return { action: isZh ? "读取" : "Read", target: file || (isZh ? "文件" : "file") };
  }
  if (name === "write") {
    const file = detail ? basenameOf(detail) : "";
    return { action: isZh ? "写入" : "Write", target: file || (isZh ? "文件" : "file") };
  }
  if (name === "edit") {
    const file = detail ? basenameOf(detail) : "";
    return { action: isZh ? "编辑" : "Edit", target: file || (isZh ? "文件" : "file") };
  }
  if (name === "list") {
    const dir = detail ? (detail.endsWith("/") ? detail : `${detail}/`) : isZh ? "工作区" : "workspace";
    return { action: isZh ? "浏览" : "Browse", target: dir };
  }
  if (name === "grep") {
    return { action: isZh ? "搜索" : "Search", target: detail };
  }
  if (name === "load_skill") {
    return { action: isZh ? "加载技能" : "Load skill", target: detail };
  }
  if (name === "xcpc") {
    const map = isZh ? XCPC_ACTION_HUMAN_ZH : XCPC_ACTION_HUMAN_EN;
    const human = map[label] ?? label.replace(/_/g, " ");
    return { action: human, target: detail };
  }
  return { action: label.replace(/_/g, " "), target: detail };
}

/** Formats a single plain-language phrase for a tool call, e.g. "读取 meta.toml" or "查看训练总览". */
export function formatToolPhrase(name: string, argsJson: string, isZh: boolean): string {
  const { action, target } = formatToolHuman(name, argsJson, isZh);
  return target ? `${action} ${target}` : action;
}

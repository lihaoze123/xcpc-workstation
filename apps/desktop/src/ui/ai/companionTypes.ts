// Types, pure timeline/formatting helpers, and DI bridge for the Phase 12C AI Companion Panel.

import type { JsonReportResultJs } from "xcpc-workstation/native";
import type { AiExecutionMode } from "../store";
import type { AiReasoningEffort } from "./types";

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
  | { type: "error"; session_id: string; message: string };

export interface ToolCardItem {
  id: string;
  name: string;
  argsJson: string;
  status: "running" | "ok" | "error";
  outputText: string;
  durationMs: number;
  imageDataUri?: string;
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
      thinking: string;
      thinkingActive: boolean;
      tools: ToolCardItem[];
      text: string;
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
}

/** Formats token count compactly (`842`, `1.2k`, `12.5k`). */
export function formatTokenCount(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return "0";
  if (n < 1000) return String(Math.round(n));
  return `${(n / 1000).toFixed(1)}k`;
}

/** Formats duration compactly (`38ms`, `1.4s`). */
export function formatDurationMs(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return "0ms";
  if (ms < 1000) return `${Math.round(ms)}ms`;
  return `${(ms / 1000).toFixed(1)}s`;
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

/** Converts persisted JSONL `SessionEvent[]` + resolved blobs into display timeline entries. */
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
        const prev = out[out.length - 1];
        if (prev && prev.kind === "assistant" && prev.text === "" && tools.length > 0) {
          if (ev.thinking) prev.thinking = prev.thinking ? `${prev.thinking}\n${ev.thinking}` : ev.thinking;
          prev.tools.push(...tools);
          if (ev.text) prev.text = ev.text;
        } else {
          out.push({
            kind: "assistant",
            id: ev.id,
            thinking: ev.thinking ?? "",
            thinkingActive: false,
            tools,
            text: ev.text,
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
          if (prev && prev.kind === "assistant") {
            prev.tools.push(fallback);
          } else {
            out.push({
              kind: "assistant",
              id: `tool-${i}`,
              thinking: "",
              thinkingActive: false,
              tools: [fallback],
              text: "",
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

/** Extracts a concise human-readable action label and target detail for a compact tool row. */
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

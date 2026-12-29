// 笔记 (Phase 10 §4 / 10.5 §3): typed calls into Core's notes (`notes/*.md`), asset import,
// live markdown rendering, and the per-object note counts the entry points show.
// `setNotesBridgeOverride` lets headless tests stand in for the native host.

import { computed } from "nsh";
import type { ActionResult, DialogLabelsJs, JsonReportResultJs, TrainingPracticeResultJs } from "xcpc-workstation/native";
import { parseInfoReport } from "../info/infoLogic";
import type { FeedRenderDoc } from "../info/types";
import { notesEnabled, preview, revision } from "../store";
import type { PracticeView } from "../training/types";
import type { NoteAssetImportResult, NoteLinkCandidates, NoteLinkKind, NoteLinks, NoteView, NotesListResult } from "./types";

export interface NotesBridgeHost {
  notesList?: (reqJson: string) => JsonReportResultJs;
  notesListAsync?: (reqJson: string) => Promise<JsonReportResultJs>;
  notesWrite?: (reqJson: string) => JsonReportResultJs;
  notesSetPinned?: (id: string, pinned: boolean) => JsonReportResultJs;
  notesDelete?: (id: string) => ActionResult;
  notesLinkCounts?: () => JsonReportResultJs;
  notesLinkCandidates?: (query: string) => JsonReportResultJs;
  notesLinkCandidatesAsync?: (query: string) => Promise<JsonReportResultJs>;
  notesImportImage?: (ext: string, bytes: Uint8Array) => string;
  notesImportAssetFile?: (sourcePath: string) => JsonReportResultJs;
  pickAndImportNoteAsset?: (labels?: DialogLabelsJs | null) => Promise<JsonReportResultJs>;
  notesRenderMarkdown?: (text: string) => JsonReportResultJs;
  notesReadAsset?: (rel: string) => JsonReportResultJs;
  trainingPractice?: () => TrainingPracticeResultJs;
  writeSnippetFile?: (slug: string, fileName: string, content: string) => ActionResult;
}

let override: NotesBridgeHost | null = null;

/** Replaces the native host (tests). */
export function setNotesBridgeOverride(host: NotesBridgeHost | null) {
  override = host;
}

function host(): NotesBridgeHost {
  return override ?? (preview as unknown as NotesBridgeHost);
}

const EMPTY_LIST: NotesListResult = { notes: [], total: 0, all: 0, pinned: 0, tags: [], labels: {} };
const EMPTY_DOC: FeedRenderDoc = { blocks: [] };

export interface NotesListRequest {
  query?: string;
  tag?: string;
  link?: string;
  link_kind?: NoteLinkKind;
  pinned?: boolean;
  id?: string;
  offset?: number;
  limit?: number;
  include_render?: boolean;
  include_tags?: boolean;
  include_kind_counts?: boolean;
}

export function notesList(req: NotesListRequest): NotesListResult {
  const fn = host().notesList;
  if (typeof fn !== "function") return EMPTY_LIST;
  try {
    return parseInfoReport<NotesListResult>(fn.call(host(), JSON.stringify(req)), EMPTY_LIST);
  } catch {
    return EMPTY_LIST;
  }
}

export async function notesListAsync(req: NotesListRequest): Promise<NotesListResult> {
  const h = host();
  if (typeof h.notesListAsync === "function") {
    try {
      const res = await h.notesListAsync(JSON.stringify(req));
      return parseInfoReport<NotesListResult>(res, EMPTY_LIST);
    } catch {
      return EMPTY_LIST;
    }
  }
  return notesList(req);
}

export function notesWrite(req: { id?: string; body: string; links?: NoteLinks; pinned?: boolean }): {
  ok: boolean;
  note?: NoteView;
  error?: string | null;
} {
  const fn = host().notesWrite;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = fn.call(host(), JSON.stringify(req));
  return { ok: res.ok, note: parseInfoReport<NoteView | undefined>(res, undefined), error: res.error };
}

export function notesSetPinned(id: string, pinned: boolean): { ok: boolean; note?: NoteView; error?: string | null } {
  const fn = host().notesSetPinned;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = fn.call(host(), id, pinned);
  return { ok: res.ok, note: parseInfoReport<NoteView | undefined>(res, undefined), error: res.error };
}

export function notesDelete(id: string): ActionResult {
  const fn = host().notesDelete;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" } as ActionResult;
  return fn.call(host(), id);
}

export function notesLinkCandidates(query: string): NoteLinkCandidates {
  const fn = host().notesLinkCandidates;
  if (typeof fn !== "function") return { groups: [] };
  try {
    return parseInfoReport<NoteLinkCandidates>(fn.call(host(), query), { groups: [] });
  } catch {
    return { groups: [] };
  }
}

export async function notesLinkCandidatesAsync(query: string): Promise<NoteLinkCandidates> {
  const h = host();
  if (typeof h.notesLinkCandidatesAsync === "function") {
    try {
      const res = await h.notesLinkCandidatesAsync(query);
      return parseInfoReport<NoteLinkCandidates>(res, { groups: [] });
    } catch {
      return { groups: [] };
    }
  }
  return notesLinkCandidates(query);
}

/** Saves pasted image bytes under `notes/assets/`; the body's path for them, or an error. */
export function notesImportImage(ext: string, bytes: Uint8Array): { rel?: string; error?: string } {
  const fn = host().notesImportImage;
  if (typeof fn !== "function") return { error: "unavailable" };
  try {
    return { rel: fn.call(host(), ext, bytes) };
  } catch (err) {
    return { error: err instanceof Error ? err.message : String(err) };
  }
}

function parseAssetResult(res: JsonReportResultJs): NoteAssetImportResult {
  if (!res.ok) return { ok: false, error: res.error };
  const payload = parseInfoReport<Omit<NoteAssetImportResult, "ok" | "error"> | null>(res, null);
  if (!payload) return { ok: false, error: res.error ?? "invalid_response" };
  return { ok: true, ...payload };
}

/** Imports a local image or attachment file by path into `notes/assets/`. */
export function notesImportAssetFile(sourcePath: string): NoteAssetImportResult {
  const fn = host().notesImportAssetFile;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  try {
    return parseAssetResult(fn.call(host(), sourcePath));
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
}

/** Opens the system file picker and imports the chosen image/attachment into `notes/assets/`. */
export async function pickAndImportNoteAsset(labels?: DialogLabelsJs | null): Promise<NoteAssetImportResult> {
  const fn = host().pickAndImportNoteAsset;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  try {
    const res = await fn.call(host(), labels ?? null);
    return parseAssetResult(res);
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
}

/** Renders arbitrary Markdown (with KaTeX and syntax highlighting) for live split-pane preview. */
export function notesRenderMarkdown(text: string): FeedRenderDoc {
  if (!text.trim()) return EMPTY_DOC;
  const fn = host().notesRenderMarkdown;
  if (typeof fn !== "function") return EMPTY_DOC;
  try {
    return parseInfoReport<FeedRenderDoc>(fn.call(host(), text), EMPTY_DOC);
  } catch {
    return EMPTY_DOC;
  }
}

/** A note image as a data URI (null when missing). */
export function notesReadAsset(rel: string): string | null {
  const fn = host().notesReadAsset;
  if (typeof fn !== "function") return null;
  const payload = parseInfoReport<{ mime_type: string; base64: string } | null>(fn.call(host(), rel), null);
  return payload ? `data:${payload.mime_type};base64,${payload.base64}` : null;
}

/** Loads the current 做题 practice list to verify whether a loose problem is in the queue. */
export function notesTrainingPractice(): PracticeView | null {
  const fn = host().trainingPractice;
  if (typeof fn !== "function") return null;
  try {
    const res = fn.call(host());
    return res.ok ? (res.view ?? null) : null;
  } catch {
    return null;
  }
}

/** Writes a file inside `snippets/<slug>/` (used when promoting a note to a snippet / formula card). */
export function notesWriteSnippetFile(slug: string, fileName: string, content: string): ActionResult {
  const fn = host().writeSnippetFile;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" } as ActionResult;
  return fn.call(host(), slug, fileName, content);
}

/** How many notes link each object (`<kind>:<target>`, `contest:<id>`), refreshed with the workspace. */
export const noteLinkCounts = computed<Record<string, number>>(() => {
  void revision();
  if (!notesEnabled()) return {};
  const fn = host().notesLinkCounts;
  if (typeof fn !== "function") return {};
  try {
    return parseInfoReport<Record<string, number>>(fn.call(host()), {});
  } catch {
    return {};
  }
});

/** The number of notes linking `key` (`<kind>:<target>` or `contest:<id>`). */
export function noteCount(key: string): number {
  return noteLinkCounts()[key] ?? 0;
}

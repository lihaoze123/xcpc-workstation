// 笔记 (Phase 10 §4 / 10.5 §3): typed calls into Core's notes (`notes/*.md`), asset import,
// live markdown rendering, and the per-object note counts the entry points show.
// `setNotesBridgeOverride` lets headless tests stand in for the native host.

import { computed } from "nsh";
import type {
  ActionResult,
  DialogLabelsJs,
  FeedRenderDocJs,
  NoteAssetImportResultJs,
  NoteLinkCandidatesResultJs,
  NoteLinkCountsResultJs,
  NoteMutationResultJs,
  NoteWriteRequestJs,
  NotesListRequestJs,
  NotesListResultJs,
  RenderDocResultJs,
  TrainingPracticeResultJs,
  WorkspaceAssetResultJs,
} from "xcpc-workstation/native";
import { notesEnabled } from "./notesStore";
import { preview } from "../store/bridge";
import { revision } from "../store/workspace";
import type { UiError } from "../errors";
import type { PracticeView } from "../training/types";
import type { NoteAssetImportResult, NoteLinkCandidates, NoteLinks, NoteView, NotesListResult } from "./types";

export interface NotesBridgeHost {
  notesList?: (req?: NotesListRequestJs | null) => NotesListResultJs;
  notesListAsync?: (req?: NotesListRequestJs | null) => Promise<NotesListResultJs>;
  notesWrite?: (req: NoteWriteRequestJs) => NoteMutationResultJs;
  notesSetPinned?: (id: string, pinned: boolean) => NoteMutationResultJs;
  notesDelete?: (id: string) => ActionResult;
  notesLinkCounts?: () => NoteLinkCountsResultJs;
  notesLinkCandidates?: (query: string) => NoteLinkCandidatesResultJs;
  notesLinkCandidatesAsync?: (query: string) => Promise<NoteLinkCandidatesResultJs>;
  notesImportImage?: (ext: string, bytes: Uint8Array) => string;
  notesImportAssetFile?: (sourcePath: string) => NoteAssetImportResultJs;
  pickAndImportNoteAsset?: (labels?: DialogLabelsJs | null) => Promise<NoteAssetImportResultJs>;
  notesRenderMarkdown?: (text: string) => RenderDocResultJs;
  notesReadAsset?: (rel: string) => WorkspaceAssetResultJs;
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

const EMPTY_DOC: FeedRenderDocJs = { blocks: [] };

export type NotesListRequest = NotesListRequestJs;
export type NotesListReadResult =
  | { ok: true; data: NotesListResult }
  | { ok: false; error: UiError };

function toNotesListReadResult(res: NotesListResultJs): NotesListReadResult {
  if (res.ok && res.data) {
    return { ok: true, data: res.data };
  }
  return {
    ok: false,
    error: {
      code: res.code ?? undefined,
      error: res.error ?? "failed to load notes",
    },
  };
}

export function notesList(req: NotesListRequest): NotesListReadResult {
  const fn = host().notesList;
  if (typeof fn !== "function") {
    return { ok: false, error: { code: "unavailable", error: "notesList unavailable" } };
  }
  try {
    return toNotesListReadResult(fn.call(host(), req));
  } catch (err) {
    return { ok: false, error: { error: err instanceof Error ? err.message : String(err) } };
  }
}

export async function notesListAsync(req: NotesListRequest): Promise<NotesListReadResult> {
  const h = host();
  if (typeof h.notesListAsync === "function") {
    try {
      return toNotesListReadResult(await h.notesListAsync(req));
    } catch (err) {
      return { ok: false, error: { error: err instanceof Error ? err.message : String(err) } };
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
  const res = fn.call(host(), req);
  return { ok: res.ok, note: res.ok ? (res.note ?? undefined) : undefined, error: res.error };
}

export function notesSetPinned(id: string, pinned: boolean): { ok: boolean; note?: NoteView; error?: string | null } {
  const fn = host().notesSetPinned;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = fn.call(host(), id, pinned);
  return { ok: res.ok, note: res.ok ? (res.note ?? undefined) : undefined, error: res.error };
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
    const res = fn.call(host(), query);
    return res.ok ? { groups: res.groups ?? [] } : { groups: [] };
  } catch {
    return { groups: [] };
  }
}

export async function notesLinkCandidatesAsync(query: string): Promise<NoteLinkCandidates> {
  const h = host();
  if (typeof h.notesLinkCandidatesAsync === "function") {
    try {
      const res = await h.notesLinkCandidatesAsync(query);
      return res.ok ? { groups: res.groups ?? [] } : { groups: [] };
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

/** Imports a local image or attachment file by path into `notes/assets/`. */
export function notesImportAssetFile(sourcePath: string): NoteAssetImportResult {
  const fn = host().notesImportAssetFile;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  try {
    return fn.call(host(), sourcePath);
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
}

/** Opens the system file picker and imports the chosen image/attachment into `notes/assets/`. */
export async function pickAndImportNoteAsset(labels?: DialogLabelsJs | null): Promise<NoteAssetImportResult> {
  const fn = host().pickAndImportNoteAsset;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  try {
    return await fn.call(host(), labels ?? null);
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
}

/** Renders arbitrary Markdown (with KaTeX and syntax highlighting) for live split-pane preview. */
export function notesRenderMarkdown(text: string): FeedRenderDocJs {
  if (!text.trim()) return EMPTY_DOC;
  const fn = host().notesRenderMarkdown;
  if (typeof fn !== "function") return EMPTY_DOC;
  try {
    const res = fn.call(host(), text);
    return res.ok && res.doc ? res.doc : EMPTY_DOC;
  } catch {
    return EMPTY_DOC;
  }
}

/** A note image as a data URI (null when missing). */
export function notesReadAsset(rel: string): string | null {
  const fn = host().notesReadAsset;
  if (typeof fn !== "function") return null;
  const res = fn.call(host(), rel);
  const payload = res.ok ? res.asset : undefined;
  return payload ? `data:${payload.mimeType};base64,${payload.base64}` : null;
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
    const res = fn.call(host());
    return res.ok ? (res.counts ?? {}) : {};
  } catch {
    return {};
  }
});

/** The number of notes linking `key` (`<kind>:<target>` or `contest:<id>`). */
export function noteCount(key: string): number {
  return noteLinkCounts()[key] ?? 0;
}

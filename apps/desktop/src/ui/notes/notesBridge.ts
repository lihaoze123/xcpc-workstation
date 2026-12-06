// 笔记 (Phase 10 §4): typed calls into Core's notes (`notes/*.md`), and the per-object note
// counts the entry points show (做题 rows and VP groups, wiki pages, skills, VP review).
// `setNotesBridgeOverride` lets headless tests stand in for the native host.

import { computed } from "nsh";
import type { ActionResult, JsonReportResultJs } from "xcpc-workstation/native";
import { parseInfoReport } from "../info/infoLogic";
import { notesEnabled, preview, revision } from "../store";
import type { NoteLinkCandidates, NoteLinks, NoteView, NotesListResult } from "./types";

export interface NotesBridgeHost {
  notesList?: (reqJson: string) => JsonReportResultJs;
  notesWrite?: (reqJson: string) => JsonReportResultJs;
  notesDelete?: (id: string) => ActionResult;
  notesLinkCounts?: () => JsonReportResultJs;
  notesLinkCandidates?: (query: string) => JsonReportResultJs;
  notesImportImage?: (ext: string, bytes: Uint8Array) => string;
  notesReadAsset?: (rel: string) => JsonReportResultJs;
}

let override: NotesBridgeHost | null = null;

/** Replaces the native host (tests). */
export function setNotesBridgeOverride(host: NotesBridgeHost | null) {
  override = host;
}

function host(): NotesBridgeHost {
  return override ?? (preview as unknown as NotesBridgeHost);
}

const EMPTY_LIST: NotesListResult = { notes: [], total: 0, all: 0, tags: [], labels: {} };

export function notesList(req: { query?: string; tag?: string; link?: string; limit?: number }): NotesListResult {
  const fn = host().notesList;
  if (typeof fn !== "function") return EMPTY_LIST;
  try {
    return parseInfoReport<NotesListResult>(fn.call(host(), JSON.stringify(req)), EMPTY_LIST);
  } catch {
    return EMPTY_LIST;
  }
}

export function notesWrite(req: { id?: string; body: string; links?: NoteLinks }): { ok: boolean; note?: NoteView; error?: string | null } {
  const fn = host().notesWrite;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = fn.call(host(), JSON.stringify(req));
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

/** A note image as a data URI (null when missing). */
export function notesReadAsset(rel: string): string | null {
  const fn = host().notesReadAsset;
  if (typeof fn !== "function") return null;
  const payload = parseInfoReport<{ mime_type: string; base64: string } | null>(fn.call(host(), rel), null);
  return payload ? `data:${payload.mime_type};base64,${payload.base64}` : null;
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

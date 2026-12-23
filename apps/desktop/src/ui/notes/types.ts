// 笔记 (Phase 10 §4): what Core's notes calls return.

import type { FeedRenderDoc } from "../info/types";

export type NoteLinkKind = "problems" | "vps" | "wikis" | "skills" | "snippets";

export const NOTE_LINK_KINDS: readonly NoteLinkKind[] = ["problems", "vps", "wikis", "skills", "snippets"];

export type NoteLinks = Partial<Record<NoteLinkKind, string[]>>;

export interface NoteView {
  id: string;
  created: string;
  updated: string;
  links: NoteLinks;
  tags: string[];
  pinned?: boolean;
  body: string;
  render?: FeedRenderDoc;
}

/** A string, or a `{ zh, en }` map (skills). */
export type NoteLabelText = string | Record<string, string>;

export interface NoteLinkLabel {
  label: NoteLabelText;
  sub?: string;
  url?: string;
  contest_id?: string;
  /** A VP round's latest VP. */
  session_id?: string;
  missing?: boolean;
}

export interface NotesListResult {
  notes: NoteView[];
  /** Notes matching the filters (before `limit`). */
  total: number;
  /** Notes in the workspace. */
  all: number;
  /** Total pinned notes in the workspace. */
  pinned?: number;
  tags: { tag: string; count: number }[];
  /** `<kind>:<target>` (and the context link) → what its chip shows. */
  labels: Record<string, NoteLinkLabel>;
  /** Per-link-kind note counts across the workspace (returned when `include_kind_counts: true`). */
  kind_counts?: Partial<Record<NoteLinkKind, number>>;
}

export interface NoteAssetImportResult {
  ok: boolean;
  cancelled?: boolean;
  rel_path?: string;
  file_name?: string;
  is_image?: boolean;
  size?: number;
  markdown?: string;
  error?: string | null;
}

export interface NoteLinkCandidate {
  target: string;
  label: NoteLabelText;
  sub?: string | null;
}

export interface NoteLinkCandidates {
  /** At most a few per kind; `more`: how many others match. */
  groups: { kind: NoteLinkKind; items: NoteLinkCandidate[]; more?: number }[];
}

/** One link of a note being written, with what its chip shows. */
export interface DraftLink {
  kind: NoteLinkKind;
  target: string;
  label: NoteLabelText;
}

/** `<kind>:<target>`. */
export function linkKey(kind: string, target: string): string {
  return `${kind}:${target}`;
}

/** Every `(kind, target)` of `links`. */
export function linkPairs(links: NoteLinks): { kind: NoteLinkKind; target: string }[] {
  const out: { kind: NoteLinkKind; target: string }[] = [];
  for (const kind of NOTE_LINK_KINDS) for (const target of links[kind] ?? []) out.push({ kind, target });
  return out;
}

/** `links` from draft chips. */
export function linksFromDraft(drafts: readonly DraftLink[]): NoteLinks {
  const out: NoteLinks = {};
  for (const d of drafts) {
    const list = (out[d.kind] ??= []);
    if (!list.includes(d.target)) list.push(d.target);
  }
  return out;
}

/** The link a context adds to a new note: a VP round adds its latest VP (`vpSession`), others themselves. */
export function contextDraftLink(link: string, label: NoteLabelText, vpSession?: string): DraftLink | undefined {
  const idx = link.indexOf(":");
  if (idx < 0) return undefined;
  const kind = link.slice(0, idx);
  const target = link.slice(idx + 1);
  if (kind === "contest") return vpSession ? { kind: "vps", target: vpSession, label } : undefined;
  if ((NOTE_LINK_KINDS as readonly string[]).includes(kind)) return { kind: kind as NoteLinkKind, target, label };
  return undefined;
}

/**
 * Extracts a clean single-line plain-text summary from a note's Markdown body (B19):
 * strips headings/quotes/lists, `[[target|label]]` / `[[target]]` wiki-links, `$...$` / `$$...$$`
 * math delimiters, inline code, images/links, and emphasis markers.
 */
export function extractNotePlainSummary(body: string, fallback = ""): string {
  const lines = body.split(/\r?\n/);
  let inFence = false;
  for (const raw of lines) {
    const trimmed = raw.trim();
    if (/^(`{3,}|~{3,})/.test(trimmed)) {
      inFence = !inFence;
      continue;
    }
    if (inFence || !trimmed) continue;
    if (/^[-*_]{3,}$/.test(trimmed)) continue;

    const cleaned = trimmed
      .replace(/^(?:#{1,6}\s+|>\s*|[-*+]\s+(?:\[[ xX]\]\s+)?|\d+\.\s+)/, "")
      .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
      .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
      .replace(/\[\[([^\]|]+)\|([^\]]+)\]\]/g, "$2")
      .replace(/\[\[([^\]]+)\]\]/g, "$1")
      .replace(/\$\$([^$]+)\$\$/g, "$1")
      .replace(/\$([^$\n]+)\$/g, "$1")
      .replace(/`([^`]+)`/g, "$1")
      .replace(/(\*\*|__|~~)(.*?)\1/g, "$2")
      .replace(/(\*|_)(.*?)\1/g, "$2")
      .replace(/\s+/g, " ")
      .trim();
    if (cleaned.length > 0) return cleaned;
  }
  return fallback;
}

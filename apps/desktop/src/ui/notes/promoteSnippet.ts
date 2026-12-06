// Extracts an Algorithm Snippet / Formula Card seed from a note's Markdown body and links.

import type { NoteView } from "./types";

export interface NoteSnippetSeed {
  code?: string;
  title?: string;
  sourceProblem?: string;
  /** Full note markdown to persist into `notes.md` after snippet creation. */
  notesContent: string;
}

const FENCE_RE = /```([a-zA-Z0-9_+-]*)\r?\n([\s\S]*?)```/g;
const CPP_LANGS = new Set(["cpp", "c++", "cc", "cxx", "hpp", "h", "c"]);

function cleanHeadingTitle(body: string): string | undefined {
  for (const rawLine of body.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("```") || line.startsWith("$$") || line.startsWith("![")) continue;
    const stripped = line
      .replace(/^#{1,6}\s+/, "")
      .replace(/(^|\s)#[\p{L}\p{N}_/-]+/gu, " ")
      .replace(/\s+/g, " ")
      .trim();
    if (stripped) {
      return stripped.length > 48 ? stripped.slice(0, 48).trim() : stripped;
    }
  }
  return undefined;
}

/**
 * Extracts fenced C++ (or first fenced) code block for `code.hpp`, a fallback title for
 * formula-only cards, `sourceProblem` from linked problems, and the full markdown for `notes.md`.
 */
export function extractSnippetSeedFromNote(note: Pick<NoteView, "body" | "links">): NoteSnippetSeed {
  const blocks: { lang: string; content: string }[] = [];
  FENCE_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = FENCE_RE.exec(note.body)) !== null) {
    const lang = (match[1] ?? "").trim().toLowerCase();
    const content = (match[2] ?? "").replace(/\n$/, "");
    if (content.trim()) blocks.push({ lang, content });
  }

  const preferred = blocks.find((b) => CPP_LANGS.has(b.lang)) ?? blocks[0];
  const code = preferred?.content;
  const title = code ? undefined : cleanHeadingTitle(note.body);
  const sourceProblem = note.links.problems?.[0];

  return {
    code,
    title,
    sourceProblem,
    notesContent: note.body.trim(),
  };
}

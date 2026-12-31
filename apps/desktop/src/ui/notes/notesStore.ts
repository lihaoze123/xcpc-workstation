// Notes space context and navigation helpers (Phase 10 §4).

import { signal } from "nsh";
import { goSpace, spaceEnabled } from "../store/navigation";
import { hasWorkspace } from "../store/workspace";

/** The object the timeline is narrowed to (`<kind>:<target>` or `contest:<id>`); `seq` changes per request. */
export const notesContext = signal<{ link: string; body?: string; seq: number } | undefined>(undefined);
let notesContextSeq = 0;

/** Whether the notes entry points (做题, wiki pages, skills, VP review) show. */
export function notesEnabled(): boolean {
  return hasWorkspace() && spaceEnabled("notes");
}

/** Opens 笔记, narrowed to the notes about `link` (or the whole timeline without it). */
export function openNotes(opts?: { link?: string; body?: string }) {
  if (!notesEnabled()) return;
  notesContext.set(opts?.link ? { link: opts.link, body: opts.body, seq: ++notesContextSeq } : undefined);
  goSpace("notes");
}

/** Leaves the timeline's narrowing. */
export function clearNotesContext() {
  notesContext.set(undefined);
}

// Lightweight navigation signal for opening a specific note by ID from other spaces
// (e.g. CommandPalette global search results).

import { signal } from "nsh";
import { notesEnabled, openNotes } from "./notesStore";

export interface NoteOpenRequest {
  id: string;
  fullscreen: boolean;
  seq: number;
}

let openSeq = 0;

/** Pending request consumed by `NotesView` to open or focus a specific note. */
export const noteOpenRequest = signal<NoteOpenRequest | undefined>(undefined);

/**
 * Navigates to the Notes space and opens note `id` (in fullscreen editor by default).
 * Safe to call from CommandPalette or any other space.
 */
export function openNoteById(id: string, fullscreen = true) {
  if (!id || !notesEnabled()) return;
  openNotes();
  noteOpenRequest.set({ id, fullscreen, seq: ++openSeq });
}

export function clearNoteOpenRequest() {
  noteOpenRequest.set(undefined);
}

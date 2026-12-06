// Lightweight navigation signal for opening a specific note by ID from other spaces
// (e.g. CommandPalette global search results).

import { signal } from "nsh";
import { notesEnabled, openNotes } from "../store";

export interface NoteOpenRequest {
  id: string;
  fullscreen: boolean;
  mode: "read" | "edit";
  seq: number;
}

let openSeq = 0;

/** Pending request consumed by `NotesView` to open or focus a specific note. */
export const noteOpenRequest = signal<NoteOpenRequest | undefined>(undefined);

/**
 * Navigates to the Notes space and opens note `id` (in fullscreen read mode by default).
 * Safe to call from CommandPalette or any other space.
 */
export function openNoteById(id: string, fullscreen = true, mode: "read" | "edit" = "read") {
  if (!id || !notesEnabled()) return;
  openNotes();
  noteOpenRequest.set({ id, fullscreen, mode, seq: ++openSeq });
}

export function clearNoteOpenRequest() {
  noteOpenRequest.set(undefined);
}

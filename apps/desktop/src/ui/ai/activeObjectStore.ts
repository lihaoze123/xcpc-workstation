// Shared reactive store publishing live active object selections from Notes, Training, and Wiki
// views so `collectActiveView` can read current context without reaching into transient navigation
// requests or stale fallback lists.

import { signal } from "nsh";
import type { TrainingTab } from "../training/types";

export interface ActivePracticeSelection {
  key: string;
  title?: string;
}

/** Active note ID currently open in fullscreen or inline edit mode in `NotesView`. */
export const activeNoteId = signal<string | undefined>(undefined);

/** Active sub-tab in `TrainingView` (`undefined` when `TrainingView` is unmounted). */
export const activeTrainingTab = signal<TrainingTab | undefined>(undefined);

/** Currently selected problem entry in `PracticeTab` (`undefined` when cleared or unmounted). */
export const activePracticeSelection = signal<ActivePracticeSelection | undefined>(undefined);

/**
 * Currently displayed document UID in `WikiView`:
 * - `string`: a wiki document is displayed
 * - `null`: `WikiView` is mounted with no document shown (blank tab / all tabs closed)
 * - `undefined`: `WikiView` is not mounted
 */
export const activeWikiDocUid = signal<string | null | undefined>(undefined);

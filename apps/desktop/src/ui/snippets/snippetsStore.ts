// Snippets & Team Reference Document (TRD) studio state (Phase 5).

import { batch, signal } from "nsh";
import { registerStudioOverlayCloser, space, spaceHidden } from "../store/navigation";
import { savePrefs } from "../store/prefs";
import { studio } from "../store/studio";
import { onWorkspaceReset } from "../store/workspace";

export const snippetsSubTab = signal<"library" | "trds">("library");
export const selectedSnippetSlug = signal<string | undefined>(undefined);
export const selectedTrdId = signal<string | undefined>(undefined);
export const activeSnippetStudio = signal<string | undefined>(undefined);
export const activeTrdStudio = signal<string | undefined>(undefined);
export const newSnippetSeed = signal<{ code?: string; sourceProblem?: string; title?: string } | undefined>(undefined);
export const newTrdModalOpen = signal(false);
export const snippetsRevision = signal(0);

export function bumpSnippetsRevision() {
  snippetsRevision.set(snippetsRevision() + 1);
}

export function openNewSnippetModal(seed?: { code?: string; sourceProblem?: string; title?: string }) {
  newSnippetSeed.set(seed ?? {});
}

export function openSnippetStudio(slug: string) {
  batch(() => {
    studio.set(undefined);
    activeTrdStudio.set(undefined);
    selectedSnippetSlug.set(slug);
    activeSnippetStudio.set(slug);
  });
}

export function closeSnippetStudio() {
  activeSnippetStudio.set(undefined);
}

export function openTrdStudio(id: string) {
  batch(() => {
    studio.set(undefined);
    activeSnippetStudio.set(undefined);
    selectedTrdId.set(id);
    activeTrdStudio.set(id);
  });
}

export function closeTrdStudio() {
  activeTrdStudio.set(undefined);
}

/** Navigates from Training Skill Tree inspector directly to a verified snippet in Snippets space. */
export function jumpToSnippet(slug: string) {
  if (spaceHidden("snippets")) return;
  batch(() => {
    studio.set(undefined);
    activeTrdStudio.set(undefined);
    snippetsSubTab.set("library");
    selectedSnippetSlug.set(slug);
    activeSnippetStudio.set(slug);
    space.set("snippets");
  });
  savePrefs({ lastSpace: "snippets", lastTarget: null, lastId: null, lastLabel: null });
}

registerStudioOverlayCloser(() => {
  activeSnippetStudio.set(undefined);
  activeTrdStudio.set(undefined);
});

onWorkspaceReset(() => {
  activeSnippetStudio.set(undefined);
  activeTrdStudio.set(undefined);
  selectedSnippetSlug.set(undefined);
  selectedTrdId.set(undefined);
});

// Silent extraction of the currently focused left-window view snapshot for the AI Companion Panel
// (v0.12-convergence §2.2). Read-only over existing store signals; never renders any UI pill.

import { untracked } from "nsh";
import type { Space } from "../logic";
import { noteOpenRequest } from "../notes/notesNav";
import { benchDetail, benchKey } from "../practice/benchStore";
import type { TrainingTab } from "../training/types";
import {
  activeNoteId,
  activePracticeSelection,
  activeTrainingTab,
  activeWikiDocUid,
} from "./activeObjectStore";
import {
  activeVpSessionId,
  boardOpenContestId,
  infoSubTab,
  wikiFocusTarget,
  wikiRecent,
  type WikiFocusTargetState,
} from "../info/infoStore";
import {
  activeSnippetStudio,
  activeTrdStudio,
  selectedSnippetSlug,
  selectedTrdId,
  snippetsSubTab,
} from "../snippets/snippetsStore";
import { authoringTab, space, type AuthoringTab } from "../store/navigation";
import { selectedContest, selectedProblem, studio, type StudioTarget } from "../store/studio";
import { info } from "../store/workspace";
import { vpInTraining } from "../training/trainingRouteStore";

export type ActiveViewKind =
  | "studio:problem"
  | "studio:contest"
  | "snippet"
  | "trd"
  | "practice"
  | "note"
  | "vp"
  | "board"
  | "wiki";

export interface ActiveViewSnapshot {
  kind: ActiveViewKind;
  id?: string;
  path?: string;
  title?: string;
  problemCode?: string;
}

export interface PracticeViewHint {
  key: string;
  relPath?: string;
  title?: string;
}

export interface ActiveViewInputs {
  space: Space;
  studio?: StudioTarget;
  activeSnippetStudio?: string;
  activeTrdStudio?: string;
  authoringTab?: AuthoringTab;
  selectedProblem?: string;
  selectedContest?: string;
  problemTitles?: ReadonlyMap<string, string>;
  contestTitles?: ReadonlyMap<string, string>;
  snippetsSubTab?: "library" | "trds";
  selectedSnippetSlug?: string;
  selectedTrdId?: string;
  activeVpSessionId?: string | null;
  vpInTraining?: boolean;
  trainingTab?: TrainingTab;
  practice?: PracticeViewHint;
  activeNoteId?: string;
  infoSubTab?: "feed" | "nav" | "schedule" | "board" | "wiki";
  boardOpenContestId?: string | null;
  activeWikiDocUid?: string | null;
  wikiFocusTarget?: WikiFocusTargetState | null;
  wikiRecent?: readonly string[];
}

function clean(s: string | null | undefined): string | undefined {
  const trimmed = s?.trim();
  return trimmed ? trimmed : undefined;
}

function formatPracticePath(relPath: string | undefined): string | undefined {
  const rel = clean(relPath)?.replace(/\\/g, "/").replace(/^\/+/, "");
  if (!rel) return undefined;
  return rel.startsWith("@practice/") ? rel : `@practice/${rel}`;
}

function resolveWikiDocUid(
  activeDocUid: string | null | undefined,
  focus: WikiFocusTargetState | null | undefined,
  recent: readonly string[] | undefined,
): string | undefined {
  const focusedUid = clean(focus?.docUid);
  if (focusedUid) return focusedUid;
  const packId = clean(focus?.packId);
  const relPath = clean(focus?.relPath);
  if (packId && relPath) return `${packId}:${relPath}`;
  if (activeDocUid !== undefined) {
    return clean(activeDocUid);
  }
  return clean(recent?.[0]);
}

/** Pure resolver mapping desktop navigation state into an optional `ActiveViewSnapshot`. */
export function resolveActiveView(inputs: ActiveViewInputs): ActiveViewSnapshot | undefined {
  // 1. Full-screen studios always cover the underlying space.
  if (inputs.studio) {
    const id = clean(inputs.studio.id);
    if (id) {
      if (inputs.studio.target === "problem") {
        return {
          kind: "studio:problem",
          id,
          path: `problems/${id}/`,
          title: clean(inputs.problemTitles?.get(id)),
        };
      }
      if (inputs.studio.target === "contest") {
        return {
          kind: "studio:contest",
          id,
          path: `contests/${id}/`,
          title: clean(inputs.contestTitles?.get(id)),
          problemCode: clean(inputs.studio.label),
        };
      }
    }
  }

  const snippetStudio = clean(inputs.activeSnippetStudio);
  if (snippetStudio) {
    return {
      kind: "snippet",
      id: snippetStudio,
      path: `snippets/${snippetStudio}/`,
    };
  }

  const trdStudio = clean(inputs.activeTrdStudio);
  if (trdStudio) {
    return {
      kind: "trd",
      id: trdStudio,
      path: `trds/${trdStudio}/`,
    };
  }

  // 2. Active primary space.
  switch (inputs.space) {
    case "authoring": {
      if (inputs.authoringTab === "contests") {
        const cid = clean(inputs.selectedContest);
        if (!cid) return undefined;
        return {
          kind: "studio:contest",
          id: cid,
          path: `contests/${cid}/`,
          title: clean(inputs.contestTitles?.get(cid)),
        };
      }
      const pid = clean(inputs.selectedProblem);
      if (!pid) return undefined;
      return {
        kind: "studio:problem",
        id: pid,
        path: `problems/${pid}/`,
        title: clean(inputs.problemTitles?.get(pid)),
      };
    }

    case "snippets": {
      if (inputs.snippetsSubTab === "trds") {
        const tid = clean(inputs.selectedTrdId);
        if (!tid) return undefined;
        return { kind: "trd", id: tid, path: `trds/${tid}/` };
      }
      const slug = clean(inputs.selectedSnippetSlug);
      if (!slug) return undefined;
      return { kind: "snippet", id: slug, path: `snippets/${slug}/` };
    }

    case "training": {
      if (inputs.trainingTab !== undefined && inputs.trainingTab !== "practice") {
        return undefined;
      }
      const vpId = clean(inputs.activeVpSessionId);
      if (vpId && inputs.vpInTraining !== false) {
        return { kind: "vp", id: vpId };
      }
      const key = clean(inputs.practice?.key);
      if (key) {
        return {
          kind: "practice",
          id: key,
          path: formatPracticePath(inputs.practice?.relPath),
          title: clean(inputs.practice?.title),
        };
      }
      return undefined;
    }

    case "notes": {
      const nid = clean(inputs.activeNoteId);
      if (!nid) return undefined;
      return {
        kind: "note",
        id: nid,
        path: `notes/${nid}.md`,
      };
    }

    case "info": {
      if (inputs.infoSubTab === "board") {
        const vpId = clean(inputs.activeVpSessionId);
        if (vpId && inputs.vpInTraining === false) {
          return { kind: "vp", id: vpId };
        }
        const contestId = clean(inputs.boardOpenContestId);
        if (contestId) {
          return { kind: "board", id: contestId };
        }
        return undefined;
      }
      if (inputs.infoSubTab === "wiki") {
        const docUid = resolveWikiDocUid(
          inputs.activeWikiDocUid,
          inputs.wikiFocusTarget,
          inputs.wikiRecent,
        );
        if (docUid) {
          return { kind: "wiki", id: docUid };
        }
        return undefined;
      }
      return undefined;
    }

    default:
      return undefined;
  }
}

/** Collects the current left-window active view snapshot without tracking reactive signals. */
export function collectActiveView(): ActiveViewSnapshot | undefined {
  return untracked(() => {
    const ws = info();
    const problemTitles = new Map<string, string>();
    for (const p of ws.problems) {
      if (p.id && p.title) problemTitles.set(p.id, p.title);
    }
    const contestTitles = new Map<string, string>();
    for (const c of ws.contests) {
      if (c.id && c.name) contestTitles.set(c.id, c.name);
    }

    const sel = activePracticeSelection();
    const detail = benchDetail();
    const bKey = benchKey();
    const benchMatchesSel = Boolean(
      sel?.key && bKey && sel.key.trim().toLowerCase() === bKey.trim().toLowerCase(),
    );
    const practice: PracticeViewHint | undefined = sel?.key
      ? {
          key: sel.key,
          relPath: benchMatchesSel ? detail?.relPath : undefined,
          title: sel.title ?? (benchMatchesSel ? detail?.meta?.title : undefined),
        }
      : bKey
        ? {
            key: bKey,
            relPath: detail?.relPath,
            title: detail?.meta?.title,
          }
        : undefined;

    return resolveActiveView({
      space: space(),
      studio: studio(),
      activeSnippetStudio: activeSnippetStudio(),
      activeTrdStudio: activeTrdStudio(),
      authoringTab: authoringTab(),
      selectedProblem: selectedProblem(),
      selectedContest: selectedContest(),
      problemTitles,
      contestTitles,
      snippetsSubTab: snippetsSubTab(),
      selectedSnippetSlug: selectedSnippetSlug(),
      selectedTrdId: selectedTrdId(),
      activeVpSessionId: activeVpSessionId(),
      vpInTraining: vpInTraining(),
      trainingTab: activeTrainingTab(),
      practice,
      activeNoteId: activeNoteId() ?? noteOpenRequest()?.id,
      infoSubTab: infoSubTab(),
      boardOpenContestId: boardOpenContestId(),
      activeWikiDocUid: activeWikiDocUid(),
      wikiFocusTarget: wikiFocusTarget(),
      wikiRecent: wikiRecent(),
    });
  });
}

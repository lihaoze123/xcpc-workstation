// Info Hub, Wiki, Virtual Participation (VP), and Board navigation state (Phase 9A/9B/9C).

import { batch, signal, Storage } from "nsh";
import { goSpace, spaceHidden } from "../store/navigation";
import { loadPrefs, savePrefs } from "../store/prefs";
import { onWorkspaceProfileReload } from "../store/workspace";

export type InfoSubTab = "schedule" | "board" | "wiki" | "feed" | "nav";
const INFO_SUB_TAB_STORAGE_KEY = "xcpc.infoSubTab.v1";
const VALID_INFO_SUB_TABS: ReadonlySet<string> = new Set(["schedule", "board", "wiki", "feed", "nav"]);

export const infoSubTab = signal<InfoSubTab>("schedule");
let infoSubTabExplicitlySet = false;

export function setInfoSubTab(tab: InfoSubTab) {
  infoSubTabExplicitlySet = true;
  infoSubTab.set(tab);
  try {
    void Storage.setItem(INFO_SUB_TAB_STORAGE_KEY, tab).catch(() => {});
  } catch {
    // Headless test environments may not expose Storage.
  }
}

/** Restores the last visited Info sub-tab asynchronously during app bootstrap (default: `"schedule"`). */
export function hydrateInfoSubTab(): void {
  try {
    void Storage.getItem(INFO_SUB_TAB_STORAGE_KEY)
      .then((raw) => {
        if (!infoSubTabExplicitlySet && raw && VALID_INFO_SUB_TABS.has(raw)) {
          infoSubTab.set(raw as InfoSubTab);
        }
      })
      .catch(() => {});
  } catch {
    // Headless test environments may not expose Storage.
  }
}

export const infoRevision = signal(0);
export const infoSourceManagerOpen = signal(false);
export const infoSyncTrigger = signal(0);
export const activeVpSessionId = signal<string | null>(null);
/** Which space hosts the active VP live standings ("info" when opened from 信息 → 榜单, "training" otherwise, B36). */
export const activeVpHost = signal<"training" | "info">("training");
/** A board contest to open next (set after a local import). */
export const boardFocusContestId = signal<string | null>(null);
/** The board contest page that is open (its formal round's id); `null` on the browse page. */
export const boardOpenContestId = signal<string | null>(null);

export interface WikiFocusTargetState {
  docUid?: string;
  packId?: string;
  pluginId?: string;
  relPath?: string;
  anchor?: string;
  skillNodeId?: string;
  searchQuery?: string;
  seq: number;
}

let wikiFocusSeq = 0;
export const wikiFocusTarget = signal<WikiFocusTargetState | null>(null);

/** The wiki's library manager (mount, import, sync, relocate, remove), opened from the toolbar. */
export const wikiManagerOpen = signal(false);

/** Wiki pages read most recently (`doc_uid`s, newest first), persisted in the preferences. */
export const wikiRecent = signal<readonly string[]>(loadPrefs().wikiRecent ?? []);

/** Records a page as just read (front of the list, at most 8). */
export function pushWikiRecent(docUid: string) {
  const cur = wikiRecent();
  if (cur[0] === docUid) return;
  const next = [docUid, ...cur.filter((d) => d !== docUid)].slice(0, 8);
  wikiRecent.set(next);
  savePrefs({ wikiRecent: next });
}

export function bumpInfoRevision() {
  infoRevision.set(infoRevision() + 1);
}

export function goInfo(
  tab?: InfoSubTab,
  opts?: { openSourceManager?: boolean; triggerSync?: boolean },
) {
  if (spaceHidden("info")) return;
  batch(() => {
    if (tab) setInfoSubTab(tab);
    if (opts?.openSourceManager) infoSourceManagerOpen.set(true);
    if (opts?.triggerSync) infoSyncTrigger.set(infoSyncTrigger() + 1);
  });
  goSpace("info");
}

export function goInfoWiki(target?: Omit<WikiFocusTargetState, "seq">) {
  if (spaceHidden("info")) return;
  batch(() => {
    setInfoSubTab("wiki");
    if (target) {
      wikiFocusTarget.set({ ...target, seq: ++wikiFocusSeq });
    }
  });
  goSpace("info");
}

onWorkspaceProfileReload(() => {
  bumpInfoRevision();
});

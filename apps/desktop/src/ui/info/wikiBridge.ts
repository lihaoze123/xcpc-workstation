// Typed bridge wrapper for Phase 9C Offline Algorithm Wiki native IPC methods on `Preview`.
// Safely guards optional methods and supports headless test mocks via `setWikiBridgeOverride`.

import type {
  ActionResult,
  SkillWikiLinkJs,
  WikiAssetPayloadJs,
  WikiAssetResultJs,
  WikiDocJs,
  WikiDocResultJs,
  WikiNavNodeJs,
  WikiNavResultJs,
  WikiPackActionResultJs,
  WikiPackJs,
  WikiPacksResultJs,
  WikiProgressJs,
  WikiResolvePathResultJs,
  WikiSearchHitJs,
  WikiSearchResultJs,
  WikiSkillLinkResultJs,
  WikiSkillLinksResultJs,
  WikiSkillResolutionJs,
  WikiSkillResolutionResultJs,
  WikiSyncReportJs,
  WikiSyncResultJs,
  WikiUnlinkSkillResultJs,
} from "xcpc-workstation/native";
import { preview } from "../store/bridge";

export interface WikiBridgeHost {
  infoWikiListPacks?: () => WikiPacksResultJs;
  infoWikiMountLocal?: (path: string, name?: string | null) => WikiPackActionResultJs;
  infoWikiMountLocalDialog?: () => Promise<WikiPackActionResultJs> | WikiPackActionResultJs;
  infoWikiImportKpackDialog?: () => Promise<WikiPackActionResultJs> | WikiPackActionResultJs;
  infoWikiRelocatePackDialog?: (packId: string) => Promise<WikiPackActionResultJs> | WikiPackActionResultJs;
  infoWikiProgress?: () => WikiProgressJs;
  infoWikiRemovePack?: (packId: string) => ActionResult;
  infoWikiSync?: (packId?: string | null) => WikiSyncResultJs;
  infoWikiSyncAsync?: (packId?: string | null) => Promise<WikiSyncResultJs>;
  infoWikiGetNav?: (packId: string) => WikiNavResultJs;
  infoWikiGetDoc?: (docUid: string) => WikiDocResultJs;
  infoWikiResolvePath?: (packId: string, relPath: string) => WikiResolvePathResultJs;
  infoWikiReadAsset?: (packId: string, relPath: string) => WikiAssetResultJs;
  infoWikiSearch?: (
    query: string,
    packId?: string | null,
    skillNodeId?: string | null,
    limit?: number | null,
  ) => WikiSearchResultJs;
  infoWikiResolveSkill?: (skillNodeId: string) => WikiSkillResolutionResultJs;
  infoWikiGetSkillLinksForDoc?: (docUid: string) => WikiSkillLinksResultJs;
  infoWikiLinkSkill?: (
    skillNodeId: string,
    docUid: string,
    anchorHint?: string | null,
    linkKind?: string | null,
  ) => WikiSkillLinkResultJs;
  infoWikiUnlinkSkill?: (skillNodeId: string, docUid: string) => WikiUnlinkSkillResultJs;
}

let bridgeOverride: WikiBridgeHost | null = null;

/** Test-only hook to inject a mock wiki bridge in headless UI tests. */
export function setWikiBridgeOverride(host: WikiBridgeHost | null): void {
  bridgeOverride = host;
}

function host(): WikiBridgeHost {
  return bridgeOverride ?? (preview as unknown as WikiBridgeHost);
}

export function wikiListPacks(): WikiPackJs[] {
  const fn = host().infoWikiListPacks;
  if (typeof fn !== "function") return [];
  try {
    const res = fn.call(host());
    return res.ok ? res.packs : [];
  } catch {
    return [];
  }
}

export function wikiMountLocal(path: string, name?: string | null): { ok: boolean; pack?: WikiPackJs; error?: string | null } {
  const fn = host().infoWikiMountLocal;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = fn.call(host(), path, name ?? null);
  return { ok: res.ok, pack: res.pack ?? undefined, error: res.error };
}

/** The outcome of a dialog-driven pack action (mount, import, relocate). */
export interface WikiPackDialogResult {
  ok: boolean;
  cancelled?: boolean;
  pack?: WikiPackJs;
  error?: string | null;
  /** Core's error code (`wiki_no_markdown`, `not_found`, ...). */
  code?: string | null;
}

function packDialogOutcome(res: WikiPackActionResultJs): WikiPackDialogResult {
  if (!res.ok) {
    return { ok: false, cancelled: res.code === "cancelled", error: res.error, code: res.code };
  }
  if (res.cancelled) return { ok: false, cancelled: true };
  return { ok: true, pack: res.pack ?? undefined };
}

export async function wikiMountLocalDialog(): Promise<WikiPackDialogResult> {
  const fn = host().infoWikiMountLocalDialog;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  return packDialogOutcome(await fn.call(host()));
}

export async function wikiImportKpackDialog(): Promise<WikiPackDialogResult> {
  const fn = host().infoWikiImportKpackDialog;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  return packDialogOutcome(await fn.call(host()));
}

export async function wikiRelocatePackDialog(packId: string): Promise<WikiPackDialogResult> {
  const fn = host().infoWikiRelocatePackDialog;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  return packDialogOutcome(await fn.call(host(), packId));
}

/** The wiki sync running now (mount, import, relocate, sync): pages done of the pack's total. */
export function wikiProgress(): WikiProgressJs {
  const fn = host().infoWikiProgress;
  if (typeof fn !== "function") return { active: false, done: 0, total: 0 };
  try {
    return fn.call(host());
  } catch {
    return { active: false, done: 0, total: 0 };
  }
}

export function wikiRemovePack(packId: string): ActionResult {
  const fn = host().infoWikiRemovePack;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  return fn.call(host(), packId);
}

export async function wikiSyncPack(packId?: string | null): Promise<{ ok: boolean; reports: WikiSyncReportJs[]; error?: string | null }> {
  const h = host();
  let res: WikiSyncResultJs | undefined;
  if (typeof h.infoWikiSyncAsync === "function") {
    res = await h.infoWikiSyncAsync(packId ?? null);
  } else if (typeof h.infoWikiSync === "function") {
    res = h.infoWikiSync(packId ?? null);
  } else {
    return { ok: false, reports: [], error: "unavailable" };
  }
  if (!res.ok) return { ok: false, reports: [], error: res.error };
  return { ok: true, reports: res.reports };
}

export function wikiGetNav(packId: string): WikiNavNodeJs[] {
  const fn = host().infoWikiGetNav;
  if (typeof fn !== "function") return [];
  try {
    const res = fn.call(host(), packId);
    return res.ok ? res.nodes : [];
  } catch {
    return [];
  }
}

export function wikiGetDoc(docUid: string): WikiDocJs | null {
  const fn = host().infoWikiGetDoc;
  if (typeof fn !== "function") return null;
  try {
    const res = fn.call(host(), docUid);
    return res.ok ? (res.doc ?? null) : null;
  } catch {
    return null;
  }
}

export function wikiResolvePath(packId: string, relPath: string): { docUid?: string } | null {
  const fn = host().infoWikiResolvePath;
  if (typeof fn !== "function") return null;
  try {
    const res = fn.call(host(), packId, relPath);
    if (!res.ok || !res.docUid) return null;
    return { docUid: res.docUid };
  } catch {
    return null;
  }
}

export function wikiReadAsset(packId: string, relPath: string): WikiAssetPayloadJs | null {
  const fn = host().infoWikiReadAsset;
  if (typeof fn !== "function") return null;
  try {
    const res = fn.call(host(), packId, relPath);
    return res.ok ? (res.asset ?? null) : null;
  } catch {
    return null;
  }
}

export function wikiSearch(
  query: string,
  opts?: { packId?: string | null; skillNodeId?: string | null; limit?: number | null },
): WikiSearchHitJs[] {
  const fn = host().infoWikiSearch;
  if (typeof fn !== "function") return [];
  try {
    const res = fn.call(host(), query, opts?.packId ?? null, opts?.skillNodeId ?? null, opts?.limit ?? 20);
    return res.ok ? res.hits : [];
  } catch {
    return [];
  }
}

export function wikiResolveSkill(skillNodeId: string): WikiSkillResolutionJs | null {
  const fn = host().infoWikiResolveSkill;
  if (typeof fn !== "function") return null;
  try {
    const res = fn.call(host(), skillNodeId);
    return res.ok ? (res.resolution ?? null) : null;
  } catch {
    return null;
  }
}

export function wikiGetSkillLinksForDoc(docUid: string): SkillWikiLinkJs[] {
  const fn = host().infoWikiGetSkillLinksForDoc;
  if (typeof fn !== "function") return [];
  try {
    const res = fn.call(host(), docUid);
    return res.ok ? res.links : [];
  } catch {
    return [];
  }
}

export function wikiLinkSkill(
  skillNodeId: string,
  docUid: string,
  opts?: { anchorHint?: string | null; linkKind?: "primary" | "reference" | null },
): { ok: boolean; link?: SkillWikiLinkJs; error?: string | null } {
  const fn = host().infoWikiLinkSkill;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = fn.call(host(), skillNodeId, docUid, opts?.anchorHint ?? null, opts?.linkKind ?? null);
  return { ok: res.ok, link: res.link ?? undefined, error: res.error };
}

export function wikiUnlinkSkill(skillNodeId: string, docUid: string): { ok: boolean; deleted?: boolean; error?: string | null } {
  const fn = host().infoWikiUnlinkSkill;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = fn.call(host(), skillNodeId, docUid);
  return { ok: res.ok, deleted: res.deleted, error: res.error };
}


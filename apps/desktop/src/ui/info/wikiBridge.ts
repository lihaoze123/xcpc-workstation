// Typed bridge wrapper for Phase 9C Offline Algorithm Wiki native IPC methods on `Preview`.
// Safely guards optional methods and supports headless test mocks via `setWikiBridgeOverride`.

import type { ActionResult, JsonReportResultJs } from "xcpc-workstation/native";
import { preview } from "../store";
import { parseInfoReport } from "./infoLogic";
import type {
  SkillWikiLink,
  WikiAssetPayload,
  WikiDoc,
  WikiNavNode,
  WikiPack,
  WikiSearchHit,
  WikiSkillResolution,
  WikiSyncReport,
} from "./types";

export interface WikiBridgeHost {
  infoWikiListPacks?: () => JsonReportResultJs;
  infoWikiMountLocal?: (path: string, name?: string | null) => JsonReportResultJs;
  infoWikiMountLocalDialog?: () => Promise<JsonReportResultJs> | JsonReportResultJs;
  infoWikiImportKpackDialog?: () => Promise<JsonReportResultJs> | JsonReportResultJs;
  infoWikiRelocatePackDialog?: (packId: string) => Promise<JsonReportResultJs> | JsonReportResultJs;
  infoWikiProgress?: () => JsonReportResultJs;
  infoWikiRemovePack?: (packId: string) => ActionResult;
  infoWikiSync?: (packId?: string | null) => JsonReportResultJs;
  infoWikiSyncAsync?: (packId?: string | null) => Promise<JsonReportResultJs>;
  infoWikiGetNav?: (packId: string) => JsonReportResultJs;
  infoWikiGetDoc?: (docUid: string) => JsonReportResultJs;
  infoWikiResolvePath?: (packId: string, relPath: string) => JsonReportResultJs;
  infoWikiReadAsset?: (packId: string, relPath: string) => JsonReportResultJs;
  infoWikiSearch?: (
    query: string,
    packId?: string | null,
    skillNodeId?: string | null,
    limit?: number | null,
  ) => JsonReportResultJs;
  infoWikiResolveSkill?: (skillNodeId: string) => JsonReportResultJs;
  infoWikiGetSkillLinksForDoc?: (docUid: string) => JsonReportResultJs;
  infoWikiLinkSkill?: (
    skillNodeId: string,
    docUid: string,
    anchorHint?: string | null,
    linkKind?: string | null,
  ) => JsonReportResultJs;
  infoWikiUnlinkSkill?: (skillNodeId: string, docUid: string) => JsonReportResultJs;
}

let bridgeOverride: WikiBridgeHost | null = null;

/** Test-only hook to inject a mock wiki bridge in headless UI tests. */
export function setWikiBridgeOverride(host: WikiBridgeHost | null): void {
  bridgeOverride = host;
}

function host(): WikiBridgeHost {
  return bridgeOverride ?? (preview as unknown as WikiBridgeHost);
}

export function wikiListPacks(): WikiPack[] {
  const fn = host().infoWikiListPacks;
  if (typeof fn !== "function") return [];
  try {
    return parseInfoReport<WikiPack[]>(fn.call(host()), []);
  } catch {
    return [];
  }
}

export function wikiMountLocal(path: string, name?: string | null): { ok: boolean; pack?: WikiPack; error?: string | null } {
  const fn = host().infoWikiMountLocal;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = fn.call(host(), path, name ?? null);
  return { ok: res.ok, pack: parseInfoReport<WikiPack | undefined>(res, undefined), error: res.error };
}

/** The outcome of a dialog-driven pack action (mount, import, relocate). */
export interface WikiPackDialogResult {
  ok: boolean;
  cancelled?: boolean;
  pack?: WikiPack;
  error?: string | null;
  /** Core's error code (`wiki_no_markdown`, `not_found`, ...). */
  code?: string | null;
}

/** Core answers a pack action with `{ pack, report }` (or `{ cancelled: true }` from a dialog). */
function packDialogOutcome(res: JsonReportResultJs): WikiPackDialogResult {
  const parsed = parseInfoReport<{ cancelled?: boolean; pack?: WikiPack } | undefined>(res, undefined);
  if (parsed?.cancelled) return { ok: false, cancelled: true };
  return { ok: true, pack: parsed?.pack };
}

export async function wikiMountLocalDialog(): Promise<WikiPackDialogResult> {
  const fn = host().infoWikiMountLocalDialog;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = await fn.call(host());
  if (!res.ok) {
    return { ok: false, cancelled: res.code === "cancelled", error: res.error, code: res.code };
  }
  return packDialogOutcome(res);
}

export async function wikiImportKpackDialog(): Promise<WikiPackDialogResult> {
  const fn = host().infoWikiImportKpackDialog;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = await fn.call(host());
  if (!res.ok) {
    return { ok: false, cancelled: res.code === "cancelled", error: res.error, code: res.code };
  }
  return packDialogOutcome(res);
}

export async function wikiRelocatePackDialog(packId: string): Promise<WikiPackDialogResult> {
  const fn = host().infoWikiRelocatePackDialog;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = await fn.call(host(), packId);
  if (!res.ok) {
    return { ok: false, cancelled: res.code === "cancelled", error: res.error, code: res.code };
  }
  return packDialogOutcome(res);
}

/** The wiki sync running now (mount, import, relocate, sync): pages done of the pack's total. */
export function wikiProgress(): { active: boolean; done: number; total: number } {
  const fn = host().infoWikiProgress;
  if (typeof fn !== "function") return { active: false, done: 0, total: 0 };
  try {
    return parseInfoReport(fn.call(host()), { active: false, done: 0, total: 0 });
  } catch {
    return { active: false, done: 0, total: 0 };
  }
}

export function wikiRemovePack(packId: string): ActionResult {
  const fn = host().infoWikiRemovePack;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  return fn.call(host(), packId);
}

export async function wikiSyncPack(packId?: string | null): Promise<{ ok: boolean; reports: WikiSyncReport[]; error?: string | null }> {
  const h = host();
  let res: JsonReportResultJs | undefined;
  if (typeof h.infoWikiSyncAsync === "function") {
    res = await h.infoWikiSyncAsync(packId ?? null);
  } else if (typeof h.infoWikiSync === "function") {
    res = h.infoWikiSync(packId ?? null);
  } else {
    return { ok: false, reports: [], error: "unavailable" };
  }
  if (!res.ok) return { ok: false, reports: [], error: res.error };
  const parsed = parseInfoReport<WikiSyncReport | WikiSyncReport[] | null>(res, null);
  const reports = Array.isArray(parsed) ? parsed : parsed ? [parsed] : [];
  return { ok: true, reports };
}

export function wikiGetNav(packId: string): WikiNavNode[] {
  const fn = host().infoWikiGetNav;
  if (typeof fn !== "function") return [];
  try {
    return parseInfoReport<WikiNavNode[]>(fn.call(host(), packId), []);
  } catch {
    return [];
  }
}

export function wikiGetDoc(docUid: string): WikiDoc | null {
  const fn = host().infoWikiGetDoc;
  if (typeof fn !== "function") return null;
  try {
    return parseInfoReport<WikiDoc | null>(fn.call(host(), docUid), null);
  } catch {
    return null;
  }
}

export function wikiResolvePath(packId: string, relPath: string): { docUid?: string; doc?: WikiDoc } | null {
  const fn = host().infoWikiResolvePath;
  if (typeof fn !== "function") return null;
  try {
    const raw = parseInfoReport<{ doc_uid?: string; docUid?: string } | WikiDoc | string | null>(
      fn.call(host(), packId, relPath),
      null,
    );
    if (!raw) return null;
    if (typeof raw === "string") return { docUid: raw };
    if ("body_md" in raw && typeof raw.body_md === "string") {
      return { docUid: raw.doc_uid, doc: raw as WikiDoc };
    }
    const rec = raw as { doc_uid?: string; docUid?: string };
    return { docUid: rec.doc_uid ?? rec.docUid };
  } catch {
    return null;
  }
}

export function wikiReadAsset(packId: string, relPath: string): WikiAssetPayload | null {
  const fn = host().infoWikiReadAsset;
  if (typeof fn !== "function") return null;
  try {
    return parseInfoReport<WikiAssetPayload | null>(fn.call(host(), packId, relPath), null);
  } catch {
    return null;
  }
}

export function wikiSearch(
  query: string,
  opts?: { packId?: string | null; skillNodeId?: string | null; limit?: number | null },
): WikiSearchHit[] {
  const fn = host().infoWikiSearch;
  if (typeof fn !== "function") return [];
  try {
    return parseInfoReport<WikiSearchHit[]>(
      fn.call(host(), query, opts?.packId ?? null, opts?.skillNodeId ?? null, opts?.limit ?? 20),
      [],
    );
  } catch {
    return [];
  }
}

export function wikiResolveSkill(skillNodeId: string): WikiSkillResolution | null {
  const fn = host().infoWikiResolveSkill;
  if (typeof fn !== "function") return null;
  try {
    return parseInfoReport<WikiSkillResolution | null>(fn.call(host(), skillNodeId), null);
  } catch {
    return null;
  }
}

export function wikiGetSkillLinksForDoc(docUid: string): SkillWikiLink[] {
  const fn = host().infoWikiGetSkillLinksForDoc;
  if (typeof fn !== "function") return [];
  try {
    return parseInfoReport<SkillWikiLink[]>(fn.call(host(), docUid), []);
  } catch {
    return [];
  }
}

export function wikiLinkSkill(
  skillNodeId: string,
  docUid: string,
  opts?: { anchorHint?: string | null; linkKind?: "primary" | "reference" | null },
): { ok: boolean; link?: SkillWikiLink; error?: string | null } {
  const fn = host().infoWikiLinkSkill;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = fn.call(host(), skillNodeId, docUid, opts?.anchorHint ?? null, opts?.linkKind ?? null);
  const parsed = parseInfoReport<{ link?: SkillWikiLink } | undefined>(res, undefined);
  return { ok: res.ok, link: parsed?.link, error: res.error };
}

export function wikiUnlinkSkill(skillNodeId: string, docUid: string): { ok: boolean; deleted?: boolean; error?: string | null } {
  const fn = host().infoWikiUnlinkSkill;
  if (typeof fn !== "function") return { ok: false, error: "unavailable" };
  const res = fn.call(host(), skillNodeId, docUid);
  const parsed = parseInfoReport<{ deleted?: boolean } | undefined>(res, undefined);
  return { ok: res.ok, deleted: parsed?.deleted, error: res.error };
}


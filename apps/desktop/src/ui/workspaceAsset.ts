// Safe workspace asset loader for `<Image>` components (`ImageNodeView`, `AssetsGalleryModal`).
// Reads local files inside the active workspace through Rust Core (`readWorkspaceAsset`) as
// `data:<mime>;base64,...` URIs so they pass NSH 0.10.x's capability sandbox (`Access::media_url`)
// and carry exact pixel dimensions for PNG / SVG / JPEG / WebP / GIF.

import { untracked } from "nsh";
import type { JsonReportResultJs } from "xcpc-workstation/native";
import { parseInfoReport } from "./info/infoLogic";
import { info, preview } from "./store";

export interface ResolvedImageAsset {
  readonly uri: string;
  readonly width?: number;
  readonly height?: number;
}

export interface WorkspaceAssetHost {
  readWorkspaceAsset?: (relPath: string) => JsonReportResultJs;
}

interface WorkspaceAssetPayload {
  mime_type?: string;
  base64?: string;
  width?: number | null;
  height?: number | null;
}

const MAX_CACHE_ENTRIES = 128;
const cache = new Map<string, ResolvedImageAsset | null>();
let cachedRoot = "";
let hostOverride: WorkspaceAssetHost | null = null;

/** Replaces the native host (headless tests). */
export function setWorkspaceAssetHostOverride(host: WorkspaceAssetHost | null) {
  hostOverride = host;
  cache.clear();
}

/** Clears the in-memory workspace image cache (e.g. after asset import/rename/delete). */
export function clearWorkspaceAssetCache() {
  cache.clear();
}

function getHost(): WorkspaceAssetHost {
  return hostOverride ?? (preview as unknown as WorkspaceAssetHost);
}

function normalizeSlashes(p: string): string {
  return p.replace(/\\/g, "/");
}

/** Resolves a Markdown image `src` relative to `docFilePath` into a workspace-relative path. */
export function resolveRelativeWorkspacePath(docFilePath: string, src: string): string | undefined {
  const normalized = normalizeSlashes(src.trim());
  const rel = normalized.replace(/^\.\//, "");
  if (!rel || /^[a-z][a-z0-9+.-]*:/i.test(rel) || rel.startsWith("/")) return undefined;
  const parts = rel.split("/");
  if (parts.some((seg) => seg === ".." || seg === "")) return undefined;
  const normDoc = normalizeSlashes(docFilePath.trim());
  const dir = normDoc.includes("/") ? normDoc.slice(0, normDoc.lastIndexOf("/") + 1) : "";
  return `${dir}${rel}`;
}

/** Converts an absolute path under `root` into a workspace-relative `/`-separated path. */
export function absPathToWorkspaceRel(root: string, absPath: string): string | undefined {
  if (!root || !absPath) return undefined;
  const normRoot = normalizeSlashes(root).replace(/\/+$/, "");
  const normAbs = normalizeSlashes(absPath);
  if (!normRoot || normAbs.length <= normRoot.length + 1) return undefined;
  const prefix = normAbs.slice(0, normRoot.length);
  const matchesRoot =
    prefix === normRoot ||
    // Windows drive letter case insensitivity (e.g. `C:/...` vs `c:/...`).
    (/^[a-z]:\//i.test(normRoot) && prefix.toLowerCase() === normRoot.toLowerCase());
  if (!matchesRoot || normAbs[normRoot.length] !== "/") return undefined;
  const rel = normAbs.slice(normRoot.length + 1);
  if (!rel || rel.split("/").includes("..")) return undefined;
  return rel;
}

/** Reads a workspace-relative image asset as a cached `data:` URI with optional natural dimensions. */
export function readWorkspaceAsset(relPath: string, cacheEpoch?: number | string): ResolvedImageAsset | null {
  const rel = normalizeSlashes(relPath.trim()).replace(/^\.\//, "");
  if (!rel) return null;

  const currentRoot = hostOverride ? "__override__" : (untracked(info).root ?? "");
  if (currentRoot !== cachedRoot) {
    cache.clear();
    cachedRoot = currentRoot;
  }

  const key = `${cacheEpoch ?? ""}\0${rel}`;
  if (cache.has(key)) {
    const hit = cache.get(key) ?? null;
    // Refresh LRU order.
    cache.delete(key);
    cache.set(key, hit);
    return hit;
  }

  const fn = getHost().readWorkspaceAsset;
  if (typeof fn !== "function") return null;

  let asset: ResolvedImageAsset | null = null;
  try {
    const payload = parseInfoReport<WorkspaceAssetPayload | null>(fn.call(getHost(), rel), null);
    if (payload && typeof payload.mime_type === "string" && typeof payload.base64 === "string" && payload.base64.length > 0) {
      asset = {
        uri: `data:${payload.mime_type};base64,${payload.base64}`,
        width: typeof payload.width === "number" && payload.width > 0 ? payload.width : undefined,
        height: typeof payload.height === "number" && payload.height > 0 ? payload.height : undefined,
      };
    }
  } catch {
    asset = null;
  }

  if (cache.size >= MAX_CACHE_ENTRIES) {
    const oldest = cache.keys().next().value;
    if (oldest !== undefined) cache.delete(oldest);
  }
  cache.set(key, asset);
  return asset;
}

/** Resolves a Markdown image `src` in `docFilePath` to a displayable data URI + natural dimensions. */
export function resolveWorkspaceImageSrc(
  docFilePath: string,
  src: string,
  cacheEpoch?: number | string,
): ResolvedImageAsset | undefined {
  const rel = resolveRelativeWorkspacePath(docFilePath, src);
  if (!rel) return undefined;
  return readWorkspaceAsset(rel, cacheEpoch) ?? undefined;
}

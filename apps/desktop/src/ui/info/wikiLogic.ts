// Pure logic for the offline wiki (docs/specs/info/wiki.md, 9c-polish.md):
// - `xcpc-wiki://` / `xcpc-asset://` URIs and the command palette prefix router
// - tabs, breadcrumbs, the navigation tree's order (previous / next) and ancestors
// - in-page find over the reader's `TextView` documents (match counting and highlighting)
// - asset data-URI conversion
// The document itself is built by Core (`wiki_render`) and shown by NSH's `TextView`.

import type { TextViewBlock, TextViewInline } from "nsh/base";
import type {
  WikiAssetPayloadJs,
  WikiNavNodeJs,
  WikiPackJs,
  WikiRenderSectionJs,
} from "xcpc-workstation/native";

export interface WikiFocusTarget {
  docUid?: string;
  packId?: string;
  relPath?: string;
  anchor?: string;
  skillNodeId?: string;
  query?: string;
}

// ── URI Parsers ──────────────────────────────────────────────────────────────

export interface ParsedWikiUri {
  packId: string;
  relPath: string;
  anchor?: string;
}

export interface ParsedAssetUri {
  packId: string;
  relPath: string;
}

/** Parses `xcpc-wiki://<pack_id>/<rel_path>[#<anchor>]`. */
export function parseWikiUri(raw: string | null | undefined): ParsedWikiUri | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!trimmed.startsWith("xcpc-wiki://")) return null;
  const rest = trimmed.slice("xcpc-wiki://".length);
  const hashIdx = rest.indexOf("#");
  const withoutHash = hashIdx >= 0 ? rest.slice(0, hashIdx) : rest;
  const anchor = hashIdx >= 0 ? decodeURIComponentSafe(rest.slice(hashIdx + 1)) : undefined;
  const slashIdx = withoutHash.indexOf("/");
  if (slashIdx <= 0) return null;
  const packId = withoutHash.slice(0, slashIdx).trim();
  const relPath = withoutHash.slice(slashIdx + 1).trim();
  if (!packId || !relPath) return null;
  return { packId, relPath, anchor: anchor || undefined };
}

/** Parses `xcpc-asset://<pack_id>/<rel_path>`. */
export function parseAssetUri(raw: string | null | undefined): ParsedAssetUri | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!trimmed.startsWith("xcpc-asset://")) return null;
  const rest = trimmed.slice("xcpc-asset://".length);
  const slashIdx = rest.indexOf("/");
  if (slashIdx <= 0) return null;
  const packId = rest.slice(0, slashIdx).trim();
  const relPath = rest.slice(slashIdx + 1).trim();
  if (!packId || !relPath) return null;
  return { packId, relPath };
}

function decodeURIComponentSafe(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

/** Extracts all unique `xcpc-wiki://` references embedded in snippet notes or metadata text. */
export function extractWikiRefsFromText(text: string | null | undefined): ParsedWikiUri[] {
  if (!text) return [];
  const out: ParsedWikiUri[] = [];
  const seen = new Set<string>();
  const re = /xcpc-wiki:\/\/[^\s)\]"'<>]+/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(text)) !== null) {
    const parsed = parseWikiUri(m[0]);
    if (!parsed) continue;
    const key = `${parsed.packId}/${parsed.relPath}#${parsed.anchor ?? ""}`;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(parsed);
  }
  return out;
}

// ── Command Palette Prefix Routing ───────────────────────────────────────────

export type WikiPalettePrefix =
  | { mode: "pack"; packHint: "oi" | "cp"; query: string }
  | { mode: "skill"; query: string };

/**
 * Parses Zeal/Dash-style prefixes in the global command palette:
 * `oi:<q>`, `cp:<q>`, `skill:<q>`.
 */
export function parseWikiPalettePrefix(rawQuery: string): WikiPalettePrefix | null {
  const trimmed = rawQuery.trimStart();
  const match = trimmed.match(/^(oi|cp|skill):(.*)$/i);
  if (!match) return null;
  const prefix = match[1].toLowerCase();
  const query = match[2].trim();
  if (prefix === "oi") return { mode: "pack", packHint: "oi", query };
  if (prefix === "cp") return { mode: "pack", packHint: "cp", query };
  return { mode: "skill", query };
}

/** Resolves a pack prefix hint (`oi` or `cp`) against mounted packs. */
export function resolvePackIdByHint(packs: readonly WikiPackJs[], hint: "oi" | "cp"): string | null {
  if (packs.length === 0) return null;
  const needles =
    hint === "oi"
      ? ["oi-wiki", "oiwiki", "oi_wiki", "oi wiki"]
      : ["cp-algorithms", "cpalgorithms", "cp_algorithms", "cp-algo", "e-maxx"];
  for (const p of packs) {
    const hay = `${p.packId} ${p.name} ${p.upstreamRepo ?? ""}`.toLowerCase();
    if (needles.some((n) => hay.includes(n))) {
      return p.packId;
    }
  }
  return null;
}

// ── Multi-Tab & Breadcrumb Helpers ───────────────────────────────────────────

export interface WikiTab {
  id: string;
  docUid: string | null;
  packId: string | null;
  title: string;
  anchor?: string | null;
}

let tabCounter = 1;

export function createEmptyWikiTab(untitledLabel: string, packId: string | null = null): WikiTab {
  return {
    id: `wtab-${tabCounter++}`,
    docUid: null,
    packId,
    title: untitledLabel,
    anchor: null,
  };
}

export function openDocInTabs(
  tabs: readonly WikiTab[],
  activeTabId: string | null,
  target: { docUid: string; packId: string; title: string; anchor?: string | null },
  opts?: { newTab?: boolean },
): { tabs: WikiTab[]; activeTabId: string } {
  // Reuse existing tab if already open on the same docUid (unless explicitly opening a new tab)
  if (!opts?.newTab) {
    const existing = tabs.find((tb) => tb.docUid === target.docUid);
    if (existing) {
      const updated = tabs.map((tb) =>
        tb.id === existing.id
          ? { ...tb, title: target.title || tb.title, anchor: target.anchor ?? tb.anchor }
          : tb,
      );
      return { tabs: updated, activeTabId: existing.id };
    }
  }

  // Replace current tab if not requesting a new tab and active tab exists
  if (!opts?.newTab && activeTabId) {
    const idx = tabs.findIndex((tb) => tb.id === activeTabId);
    if (idx >= 0) {
      const next = tabs.map((tb, i) =>
        i === idx
          ? {
              ...tb,
              docUid: target.docUid,
              packId: target.packId,
              title: target.title,
              anchor: target.anchor ?? null,
            }
          : tb,
      );
      return { tabs: next, activeTabId };
    }
  }

  const created: WikiTab = {
    id: `wtab-${tabCounter++}`,
    docUid: target.docUid,
    packId: target.packId,
    title: target.title,
    anchor: target.anchor ?? null,
  };
  return { tabs: [...tabs, created], activeTabId: created.id };
}

export function closeWikiTab(
  tabs: readonly WikiTab[],
  activeTabId: string | null,
  closingId: string,
): { tabs: WikiTab[]; activeTabId: string | null } {
  const idx = tabs.findIndex((tb) => tb.id === closingId);
  if (idx < 0) return { tabs: [...tabs], activeTabId };
  const next = tabs.filter((tb) => tb.id !== closingId);
  if (next.length === 0) return { tabs: [], activeTabId: null };
  if (activeTabId !== closingId) return { tabs: next, activeTabId };
  const nextIdx = Math.min(idx, next.length - 1);
  return { tabs: next, activeTabId: next[nextIdx].id };
}

export interface WikiBreadcrumb {
  title: string;
  docUid?: string | null;
  relPath?: string | null;
}

/** Finds the path from the TOC root to the node matching `docUid` or `relPath`. */
export function buildWikiBreadcrumbs(
  nav: readonly WikiNavNodeJs[],
  docUid: string | null | undefined,
  relPath: string | null | undefined,
): WikiBreadcrumb[] {
  if (!docUid && !relPath) return [];
  function dfs(nodes: readonly WikiNavNodeJs[], trail: WikiBreadcrumb[]): WikiBreadcrumb[] | null {
    for (const node of nodes) {
      const nextTrail = [...trail, { title: node.title, docUid: node.docUid, relPath: node.relPath }];
      if ((docUid && node.docUid === docUid) || (relPath && node.relPath === relPath)) {
        return nextTrail;
      }
      if (node.children && node.children.length > 0) {
        const found = dfs(node.children, nextTrail);
        if (found) return found;
      }
    }
    return null;
  }
  return dfs(nav, []) ?? [];
}

/** The key a navigation node is known by (expansion state, test ids). */
export function wikiNavKey(node: WikiNavNodeJs, depth: number, index: number): string {
  return node.docUid || node.relPath || `${depth}:${index}:${node.title}`;
}

/** A readable page of the navigation tree, in reading order. */
export interface WikiNavPage {
  title: string;
  docUid: string | null;
  relPath: string | null;
}

/** The tree's pages in pre-order (reading order), each page once. */
export function flattenWikiNav(nav: readonly WikiNavNodeJs[]): WikiNavPage[] {
  const out: WikiNavPage[] = [];
  const seen = new Set<string>();
  function walk(nodes: readonly WikiNavNodeJs[]) {
    for (const n of nodes) {
      const id = n.docUid || n.relPath;
      if (id && !seen.has(id)) {
        seen.add(id);
        out.push({ title: n.title, docUid: n.docUid ?? null, relPath: n.relPath ?? null });
      }
      if (n.children?.length) walk(n.children);
    }
  }
  walk(nav);
  return out;
}

/** The pages before and after a document in reading order. */
export function wikiNeighbours(
  pages: readonly WikiNavPage[],
  docUid: string | null | undefined,
  relPath: string | null | undefined,
): { prev: WikiNavPage | null; next: WikiNavPage | null } {
  const idx = pages.findIndex(
    (p) => (docUid && p.docUid === docUid) || (relPath && p.relPath === relPath),
  );
  if (idx < 0) return { prev: null, next: null };
  return { prev: pages[idx - 1] ?? null, next: pages[idx + 1] ?? null };
}

/** The keys of the nodes above a document (to expand), outermost first; empty when not found. */
export function wikiAncestorKeys(
  nav: readonly WikiNavNodeJs[],
  docUid: string | null | undefined,
  relPath: string | null | undefined,
): string[] {
  function dfs(nodes: readonly WikiNavNodeJs[], depth: number, trail: string[]): string[] | null {
    for (let i = 0; i < nodes.length; i++) {
      const n = nodes[i];
      if ((docUid && n.docUid === docUid) || (relPath && n.relPath === relPath)) return trail;
      if (n.children?.length) {
        const found = dfs(n.children, depth + 1, [...trail, wikiNavKey(n, depth, i)]);
        if (found) return found;
      }
    }
    return null;
  }
  return dfs(nav, 0, []) ?? [];
}

// ── In-Page Find over `TextView` documents ───────────────────────────────────

/** Colors of find highlights: every match, and the current one. */
export interface WikiFindColors {
  match: string;
  current: string;
}

/** A section's blocks with matches highlighted, and how many matches it holds. */
export interface WikiFindSection {
  blocks: TextViewBlock[];
  count: number;
}

function foldCase(s: string): string {
  return s.toLowerCase();
}

/**
 * Highlights the case-insensitive occurrences of `query` in the visible text of `sections`
 * (text runs only: not code, formulas or link targets), numbering them in reading order; the
 * `current`-th (0-based) gets the stronger color. Returns the sections unchanged (same blocks)
 * when the query is empty.
 */
export function highlightWikiSections(
  sections: readonly WikiRenderSectionJs[],
  query: string,
  current: number,
  colors: WikiFindColors,
): { sections: WikiFindSection[]; total: number } {
  const q = foldCase(query.trim());
  if (!q) {
    return { sections: sections.map((s) => ({ blocks: s.blocks as unknown as TextViewBlock[], count: 0 })), total: 0 };
  }
  let seen = 0;

  function splitText(text: string): TextViewInline[] {
    const hay = foldCase(text);
    const out: TextViewInline[] = [];
    let pos = 0;
    for (;;) {
      const idx = hay.indexOf(q, pos);
      if (idx < 0) break;
      if (idx > pos) out.push({ type: "text", text: text.slice(pos, idx) });
      const color = seen === current ? colors.current : colors.match;
      out.push({ type: "highlight", color, content: [{ type: "text", text: text.slice(idx, idx + q.length) }] });
      seen++;
      pos = idx + q.length;
    }
    if (out.length === 0) return [{ type: "text", text }];
    if (pos < text.length) out.push({ type: "text", text: text.slice(pos) });
    return out;
  }

  function inlines(content: readonly TextViewInline[]): TextViewInline[] {
    const out: TextViewInline[] = [];
    for (const node of content) {
      switch (node.type) {
        case "text":
          out.push(...splitText(node.text));
          break;
        case "strong":
        case "emphasis":
        case "strikethrough":
        case "underline":
        case "superscript":
        case "subscript":
        case "small":
          out.push({ ...node, content: inlines(node.content) });
          break;
        case "highlight":
        case "textStyle":
        case "link":
          out.push({ ...node, content: inlines(node.content) });
          break;
        default:
          out.push(node);
      }
    }
    return out;
  }

  function blocks(list: readonly TextViewBlock[]): TextViewBlock[] {
    return list.map((b): TextViewBlock => {
      switch (b.type) {
        case "paragraph":
          return { ...b, content: inlines(b.content) };
        case "heading":
          return { ...b, content: inlines(b.content) };
        case "blockquote":
          return { ...b, children: blocks(b.children) };
        case "list":
          return { ...b, items: b.items.map((it) => ({ ...it, children: blocks(it.children) })) };
        case "details":
          return { ...b, summary: inlines(b.summary), children: blocks(b.children) };
        case "table":
          return {
            ...b,
            head: b.head.map((c) => ({ ...c, content: inlines(c.content) })),
            rows: b.rows?.map((r) => r.map((c) => ({ ...c, content: inlines(c.content) }))),
          };
        case "custom":
          return b.children ? { ...b, children: blocks(b.children) } : b;
        default:
          return b;
      }
    });
  }

  const out: WikiFindSection[] = [];
  for (const s of sections) {
    const before = seen;
    const highlighted = blocks(s.blocks as unknown as TextViewBlock[]);
    out.push({ blocks: highlighted, count: seen - before });
  }
  return { sections: out, total: seen };
}

/** The section (index) holding the `match`-th (0-based) find match. */
export function sectionOfMatch(sections: readonly WikiFindSection[], match: number): number {
  let acc = 0;
  for (let i = 0; i < sections.length; i++) {
    acc += sections[i].count;
    if (match < acc) return i;
  }
  return -1;
}

/**
 * Inks every formula with `color` (`\color{#rrggbb}{…}`), or returns the blocks unchanged for
 * `null`. NSH draws a formula in the text's color, but the native side keeps the ink it first drew
 * with across an appearance change; an explicit ink per appearance keeps formulas legible.
 */
export function inkWikiFormulas(list: readonly TextViewBlock[], color: string | null): TextViewBlock[] {
  if (!color) return list as TextViewBlock[];
  const ink = (tex: string) => `\\color{${color}}{${tex}}`;
  function inlines(content: readonly TextViewInline[]): TextViewInline[] {
    return content.map((n): TextViewInline => {
      switch (n.type) {
        case "math":
          return { ...n, tex: ink(n.tex) };
        case "strong":
        case "emphasis":
        case "strikethrough":
        case "underline":
        case "superscript":
        case "subscript":
        case "small":
        case "highlight":
        case "textStyle":
        case "link":
          return { ...n, content: inlines(n.content) };
        default:
          return n;
      }
    });
  }
  function blocks(items: readonly TextViewBlock[]): TextViewBlock[] {
    return items.map((b): TextViewBlock => {
      switch (b.type) {
        case "math":
          return { ...b, tex: ink(b.tex) };
        case "paragraph":
        case "heading":
          return { ...b, content: inlines(b.content) };
        case "blockquote":
          return { ...b, children: blocks(b.children) };
        case "list":
          return { ...b, items: b.items.map((it) => ({ ...it, children: blocks(it.children) })) };
        case "details":
          return { ...b, summary: inlines(b.summary), children: blocks(b.children) };
        case "table":
          return {
            ...b,
            head: b.head.map((c) => ({ ...c, content: inlines(c.content) })),
            rows: b.rows?.map((r) => r.map((c) => ({ ...c, content: inlines(c.content) }))),
          };
        case "custom":
          return b.children ? { ...b, children: blocks(b.children) } : b;
        default:
          return b;
      }
    });
  }
  return blocks(list);
}

// ── Asset Conversion ─────────────────────────────────────────────────────────

const BASE64_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

function bytesToBase64(bytes: readonly number[]): string {
  let out = "";
  for (let i = 0; i < bytes.length; i += 3) {
    const b0 = bytes[i] ?? 0;
    const b1 = bytes[i + 1] ?? 0;
    const b2 = bytes[i + 2] ?? 0;
    const triplet = (b0 << 16) | (b1 << 8) | b2;
    out += BASE64_CHARS[(triplet >> 18) & 63];
    out += BASE64_CHARS[(triplet >> 12) & 63];
    out += i + 1 < bytes.length ? BASE64_CHARS[(triplet >> 6) & 63] : "=";
    out += i + 2 < bytes.length ? BASE64_CHARS[triplet & 63] : "=";
  }
  return out;
}

/** Converts a `WikiAssetPayloadJs` returned by `infoWikiReadAsset` into an `<Image src>` data URI. */
export function assetPayloadToDataUri(
  payload: (WikiAssetPayloadJs & { bytes?: number[] | null }) | null | undefined,
): string | null {
  if (!payload) return null;
  if (payload.dataUri && payload.dataUri.startsWith("data:")) {
    return payload.dataUri;
  }
  const mime = payload.mimeType || "application/octet-stream";
  if (payload.base64) {
    return `data:${mime};base64,${payload.base64}`;
  }
  if (Array.isArray(payload.bytes) && payload.bytes.length > 0) {
    return `data:${mime};base64,${bytesToBase64(payload.bytes)}`;
  }
  return null;
}

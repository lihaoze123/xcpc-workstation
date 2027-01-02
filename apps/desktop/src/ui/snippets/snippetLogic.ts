// Pure UI logic for Snippets and Living TRDs (no NSH / native imports so unit tests run headless).

import type {
  SnippetDetail,
  SnippetSummaryItem,
  SnippetVerifySpec,
  SnippetVerifyStatus,
  TrdChapter,
  TrdPreflightIssue,
  TrdSummaryItem,
} from "./types";

export type SnippetStatusFilter = "all" | SnippetVerifyStatus;

/** Filters snippets by search text (title, slug, tags, description), verify status filter, and optional tag. */
export function filterSnippets(
  list: readonly SnippetSummaryItem[],
  opts: {
    query?: string;
    statusFilter?: SnippetStatusFilter;
    tag?: string;
  },
): SnippetSummaryItem[] {
  const q = (opts.query ?? "").trim().toLowerCase();
  const sf = opts.statusFilter ?? "all";
  const tag = opts.tag?.trim() || "";

  return list.filter((s) => {
    if (sf !== "all") {
      if (!s.hasCode || s.status !== sf) return false;
    }
    const tags = s.tags ?? [];
    if (tag && !tags.includes(tag)) return false;
    if (!q) return true;
    return (
      s.slug.toLowerCase().includes(q) ||
      s.title.toLowerCase().includes(q) ||
      tags.some((tg) => tg.toLowerCase().includes(q)) ||
      (s.description ?? "").toLowerCase().includes(q)
    );
  });
}

/** Splits TRDs into active and archived lists, preserving order. */
export function partitionTrds(list: readonly TrdSummaryItem[]): {
  active: TrdSummaryItem[];
  archived: TrdSummaryItem[];
} {
  const active: TrdSummaryItem[] = [];
  const archived: TrdSummaryItem[] = [];
  for (const item of list) {
    if (item.archived) archived.push(item);
    else active.push(item);
  }
  return { active, archived };
}

/** Collects unique missing dependency slugs reported by `missing_dependency` preflight issues. */
export function collectMissingDeps(issues: readonly TrdPreflightIssue[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const issue of issues) {
    if (issue.kind !== "missing_dependency") continue;
    for (const dep of issue.missingDeps) {
      if (dep && !seen.has(dep)) {
        seen.add(dep);
        out.push(dep);
      }
    }
  }
  return out;
}

/**
 * Inserts missing upstream dependencies into `chapters` immediately before the first
 * snippet that depends on them, avoiding duplicates. Pure function returning a new chapter array.
 */
export function fillMissingDepsInChapters(
  chapters: readonly TrdChapter[],
  issues: readonly TrdPreflightIssue[],
): TrdChapter[] {
  const missingIssues = issues.filter((i) => i.kind === "missing_dependency" && i.missingDeps.length > 0);
  if (missingIssues.length === 0) return chapters.map((c) => ({ title: c.title, items: [...c.items] }));

  const present = new Set<string>();
  for (const ch of chapters) {
    for (const slug of ch.items) present.add(slug);
  }

  const next = chapters.map((c) => ({ title: c.title, items: [...c.items] }));
  for (const issue of missingIssues) {
    const toInsert = issue.missingDeps.filter((d) => d && !present.has(d));
    if (toInsert.length === 0) continue;

    let placed = false;
    for (const ch of next) {
      const idx = ch.items.indexOf(issue.snippet);
      if (idx >= 0) {
        ch.items.splice(idx, 0, ...toInsert);
        for (const d of toInsert) present.add(d);
        placed = true;
        break;
      }
    }
    if (!placed && next.length > 0) {
      next[0].items.unshift(...toInsert);
      for (const d of toInsert) present.add(d);
    }
  }
  return next;
}

/** Extracts a fenced code block from Markdown. When `cursorOffset` is provided, only returns the block enclosing the cursor. */
export function extractCodeBlockFromMarkdown(markdown: string, cursorOffset?: number): string | undefined {
  const re = /```[^\n]*\n([\s\S]*?)```/g;
  const blocks: { start: number; end: number; code: string }[] = [];
  let match: RegExpExecArray | null;
  while ((match = re.exec(markdown)) !== null) {
    blocks.push({
      start: match.index,
      end: match.index + match[0].length,
      code: match[1].trimEnd(),
    });
  }
  if (blocks.length === 0) return undefined;
  if (cursorOffset !== undefined) {
    const inside = blocks.find((b) => cursorOffset >= b.start && cursorOffset <= b.end);
    return inside?.code;
  }
  return blocks[0].code;
}

/** Picks the preview book target for a single snippet: `"trd:<id>"` when referenced by a TRD (so the
 * Core inherits that TRD's template AND options), otherwise falls back to `defaultTemplate`. */
export function resolveSnippetPreviewTemplate(
  slug: string,
  trds: readonly { id?: string; template?: string | null; chapters?: readonly TrdChapter[] }[],
  defaultTemplate = "trd-compact",
): string {
  for (const trd of trds) {
    const has = (trd.chapters ?? []).some((ch) => (ch.items ?? []).includes(slug));
    if (has) {
      if (trd.id && trd.id.trim()) return `trd:${trd.id.trim()}`;
      if (trd.template && trd.template.trim()) return trd.template.trim();
    }
  }
  return defaultTemplate;
}

/** Encodes a single template option update into the namespaced `{ [tpl]: { [key]: value | null } }` map. */
export function encodeTrdOptionPatch(
  templateId: string,
  key: string,
  value: unknown,
): Record<string, Record<string, unknown>> {
  return {
    [templateId]: {
      [key]: value === undefined ? null : value,
    },
  };
}

/** Generates a clean ASCII slug suggestion from a title or filename. */
export function suggestSnippetSlug(input: string): string {
  const cleaned = input
    .trim()
    .toLowerCase()
    .replace(/\.[a-z0-9]+$/i, "")
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return cleaned || "snippet";
}

/** Returns badge visual tokens for a snippet verification status (or pure formula card). */
export function snippetStatusStyle(
  status: string,
  hasCode: boolean,
  dark = false,
): { bg: string; fg: string; labelKey: string } {
  if (!hasCode) {
    return dark
      ? { bg: "rgba(161, 161, 170, 0.18)", fg: "#D4D4D8", labelKey: "snippets.status.formula" }
      : { bg: "rgba(113, 113, 122, 0.12)", fg: "#52525B", labelKey: "snippets.status.formula" };
  }
  switch (status) {
    case "passed":
      return dark
        ? { bg: "rgba(34, 197, 94, 0.16)", fg: "#4ADE80", labelKey: "snippets.status.passed" }
        : { bg: "rgba(21, 128, 61, 0.11)", fg: "#15803D", labelKey: "snippets.status.passed" };
    case "failed":
      return dark
        ? { bg: "rgba(248, 113, 113, 0.16)", fg: "#F87171", labelKey: "snippets.status.failed" }
        : { bg: "rgba(185, 28, 28, 0.11)", fg: "#B91C1C", labelKey: "snippets.status.failed" };
    case "stale":
      return dark
        ? { bg: "rgba(251, 191, 36, 0.16)", fg: "#FBBF24", labelKey: "snippets.status.stale" }
        : { bg: "rgba(180, 83, 9, 0.12)", fg: "#B45309", labelKey: "snippets.status.stale" };
    default:
      return dark
        ? { bg: "rgba(161, 161, 170, 0.16)", fg: "#A1A1AA", labelKey: "snippets.status.unverified" }
        : { bg: "rgba(113, 113, 122, 0.10)", fg: "#52525B", labelKey: "snippets.status.unverified" };
  }
}

/** The list / title status mark (D8): show red signal ONLY when verification failed; hide passed/unverified. */
export function snippetMark(status: string, hasCode: boolean): "issues" | "none" {
  if (!hasCode) return "none";
  if (status === "failed") return "issues";
  return "none";
}

export interface SnippetCodeFileEntry {
  fileName: string;
  existsOnDisk: boolean;
}

/** Extracts the basename (`verify.cpp`) from a workspace-relative path (`snippets/seg/verify.cpp`). */
export function snippetFileNameFromPath(path: string): string {
  const norm = path.replace(/\\/g, "/");
  const idx = norm.lastIndexOf("/");
  return idx >= 0 ? norm.slice(idx + 1) : norm;
}

/** Returns the editable C++ verification file referenced by a verify spec, if any. */
export function verifySpecFileName(spec: SnippetVerifySpec): string | undefined {
  const raw = spec.kind === "self" ? spec.file : spec.adapter;
  const trimmed = (raw ?? "").trim();
  if (!trimmed || trimmed.includes("/") || trimmed.includes("\\")) return undefined;
  return trimmed;
}

function isVerifyCodeFileName(name: string): boolean {
  return name.endsWith(".cpp") || name.endsWith(".hpp") || name.endsWith(".h");
}

/**
 * Collects the ordered inline file tabs for Snippet Studio's `Code` tab:
 * `code.hpp`, `test.cpp` (when present, declared, or newly created), and every `.cpp` file
 * present in `detail.verifyFiles` or declared in `detail.meta.verify` (plus `extraFiles`).
 */
export function collectSnippetCodeFiles(
  detail: SnippetDetail | undefined,
  extraFiles: Iterable<string> = [],
): SnippetCodeFileEntry[] {
  if (!detail) return [];
  const onDisk = new Set<string>();
  const out: SnippetCodeFileEntry[] = [];
  const seen = new Set<string>();

  const push = (fileName: string, existsOnDisk: boolean) => {
    if (!fileName || seen.has(fileName)) return;
    seen.add(fileName);
    out.push({ fileName, existsOnDisk });
  };

  if (detail.code) {
    onDisk.add("code.hpp");
    push("code.hpp", true);
  }
  if (detail.testFile) {
    onDisk.add("test.cpp");
  }
  for (const vf of detail.verifyFiles ?? []) {
    const name = snippetFileNameFromPath(vf.path);
    if (name && name !== "code.hpp" && name !== "notes.md") {
      onDisk.add(name);
    }
  }

  const declared: string[] = [];
  for (const spec of detail.meta.verify ?? []) {
    const name = verifySpecFileName(spec);
    if (name && name !== "code.hpp" && isVerifyCodeFileName(name)) {
      declared.push(name);
    }
  }

  const extras = new Set<string>();
  for (const name of extraFiles) {
    if (name && name !== "code.hpp" && name !== "notes.md" && isVerifyCodeFileName(name)) {
      extras.add(name);
    }
  }

  if (onDisk.has("test.cpp") || declared.includes("test.cpp") || extras.has("test.cpp")) {
    push("test.cpp", onDisk.has("test.cpp"));
  }

  for (const vf of detail.verifyFiles ?? []) {
    const name = snippetFileNameFromPath(vf.path);
    if (name && name !== "code.hpp" && name !== "notes.md" && name !== "test.cpp" && isVerifyCodeFileName(name)) {
      push(name, true);
    }
  }

  for (const name of declared) {
    if (name !== "test.cpp") {
      push(name, onDisk.has(name));
    }
  }

  for (const name of extras) {
    if (name !== "test.cpp") {
      push(name, onDisk.has(name));
    }
  }

  return out;
}

/** Builds the initial per-file text buffer map from a loaded `SnippetDetail`. */
export function buildSnippetFileBuffers(detail: SnippetDetail | undefined): Record<string, string> {
  if (!detail) return {};
  const buffers: Record<string, string> = {};
  buffers["code.hpp"] = detail.code?.text ?? "";
  buffers["notes.md"] = detail.notes?.text ?? "";
  if (detail.testFile) {
    buffers["test.cpp"] = detail.testFile.text;
  }
  for (const vf of detail.verifyFiles ?? []) {
    const name = snippetFileNameFromPath(vf.path);
    if (name) buffers[name] = vf.text;
  }
  return buffers;
}

/** Merges freshly loaded disk content into `current`, preserving any file currently marked dirty. */
export function mergeSnippetFileBuffers(
  current: Readonly<Record<string, string>>,
  dirtyFiles: ReadonlySet<string>,
  detail: SnippetDetail | undefined,
): Record<string, string> {
  const loaded = buildSnippetFileBuffers(detail);
  const next: Record<string, string> = { ...loaded };
  for (const fileName of dirtyFiles) {
    if (Object.prototype.hasOwnProperty.call(current, fileName)) {
      next[fileName] = current[fileName];
    }
  }
  return next;
}

/** Generates a minimal C++ starter template for a newly created verification file. */
export function verifyFileStarterTemplate(fileName: string, spec?: SnippetVerifySpec): string {
  if (spec && spec.kind !== "self") {
    return [
      '#include "code.hpp"',
      "#include <iostream>",
      "",
      "int main() {",
      "    std::ios::sync_with_stdio(false);",
      "    std::cin.tie(nullptr);",
      "    return 0;",
      "}",
      "",
    ].join("\n");
  }
  void fileName;
  return [
    '#include "code.hpp"',
    "#include <cassert>",
    "",
    "int main() {",
    "    // Add assertions for this snippet",
    "    return 0;",
    "}",
    "",
  ].join("\n");
}

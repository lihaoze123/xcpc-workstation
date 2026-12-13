// Pure helpers for promoting a local practice solution into an Algorithm Snippet
// (Phase 13 Batch 3, spec §4.3).

export interface PracticeSnippetSeed {
  code: string;
  title?: string;
  sourceProblem?: string;
}

const SNIPPETS_INCLUDE_RE = /^\s*#\s*include\s+"snippets\.h"\s*$/;

/**
 * Strips the default practice skeleton's leading contiguous `// ...` metadata comment
 * lines and leading `#include "snippets.h"` line. Custom templates that start directly
 * with other directives or code are returned untouched.
 */
export function stripPracticeSourceHeader(rawCode: string): string {
  if (!rawCode) return "";
  const normalized = rawCode.replace(/\r\n/g, "\n");
  const lines = normalized.split("\n");
  let idx = 0;
  let stripped = false;

  // Skip leading blank lines only when followed by a header comment or snippets.h include.
  let probe = 0;
  while (probe < lines.length && lines[probe]!.trim() === "") {
    probe += 1;
  }

  if (probe < lines.length && lines[probe]!.trimStart().startsWith("//")) {
    idx = probe;
    while (idx < lines.length && lines[idx]!.trimStart().startsWith("//")) {
      idx += 1;
      stripped = true;
    }
    while (idx < lines.length && lines[idx]!.trim() === "") {
      idx += 1;
    }
  }

  const includeProbe = stripped ? idx : probe;
  if (includeProbe < lines.length && SNIPPETS_INCLUDE_RE.test(lines[includeProbe]!)) {
    idx = includeProbe + 1;
    stripped = true;
    while (idx < lines.length && lines[idx]!.trim() === "") {
      idx += 1;
    }
  }

  if (!stripped) return normalized;
  return lines.slice(idx).join("\n");
}

/**
 * Builds the `newSnippetSeed` payload for `openNewSnippetModal(...)` from a practice entry's
 * local source code, problem title, and canonical problem identifier.
 */
export function buildPracticeSnippetSeed(input: {
  code: string;
  title?: string | null;
  sourceProblem?: string | null;
}): PracticeSnippetSeed {
  const cleanedCode = stripPracticeSourceHeader(input.code);
  const title = (input.title ?? "").trim();
  const sourceProblem = (input.sourceProblem ?? "").trim();
  return {
    code: cleanedCode,
    title: title || undefined,
    sourceProblem: sourceProblem || undefined,
  };
}

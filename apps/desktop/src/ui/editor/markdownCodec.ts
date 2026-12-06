// Markdown ⇄ the rich editor's document, read and written by the Rust Core
// (`xcpc-convert::rich_doc`: `pulldown-cmark` in the statements' dialect, GFM with math).
// This file is only the bridge: no Markdown is parsed in TypeScript.

import type { RichNodeJSON } from "nsh/base";
import { Preview } from "xcpc-workstation/native";

export interface MarkdownParseOptions {
  /** Inline `#tag`s become `inlineTag` badges (notes). */
  parseInlineTags?: boolean;
}

const EMPTY_DOC: RichNodeJSON = { type: "doc", content: [{ type: "paragraph" }] };

/** Reads Markdown (GFM, `$…$` / `$$…$$`, image `{width=…}`) into a `doc` node. */
export function markdownToRichDoc(markdown: string, options?: MarkdownParseOptions): RichNodeJSON {
  try {
    return JSON.parse(Preview.richDocFromMarkdown(markdown, Boolean(options?.parseInlineTags))) as RichNodeJSON;
  } catch {
    return EMPTY_DOC;
  }
}

/** Writes a `doc` node as canonical Markdown (empty for a document of one empty paragraph). */
export function richDocToMarkdown(doc: RichNodeJSON): string {
  return Preview.richDocToMarkdown(JSON.stringify(doc));
}

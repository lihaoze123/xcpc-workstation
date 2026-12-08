// Shared Markdown `<TextView>` rendering presets & safe external link helpers.
// Owned at the UI foundation layer so Wiki, Feed, Notes, Snippets, and AI panels all consume
// one source of truth without cross-importing feature modules.

import { openUrl } from "nsh";
import type { TextViewClasses, TextViewStyles } from "nsh/base";
import { INLINE_CODE_CLASS, MONO } from "./theme";
import { FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "./tokens";

export function isSafeExternalUrl(raw: string | null | undefined): boolean {
  if (!raw) return false;
  const trimmed = raw.trim().toLowerCase();
  return trimmed.startsWith("https://") || trimmed.startsWith("http://");
}

export function openSafeExternalUrl(raw: string | null | undefined): void {
  if (!raw || !isSafeExternalUrl(raw)) return;
  void openUrl(raw).catch(() => {});
}

/** Standard long-form Markdown preset for readers (Wiki, Feed, Notes, Snippets). */
export const READER_TEXT_CLASSES: TextViewClasses = {
  root: "text-foreground",
  link: "text-primary",
  code: `${INLINE_CODE_CLASS} px-1`,
};

export const READER_TEXT_STYLES: TextViewStyles = {
  code: { fontFamily: MONO },
  codeBlockCode: { fontFamily: MONO },
  summary: { fontWeight: FONT_WEIGHT.semibold },
};

/**
 * Compact Markdown preset for narrow panels (e.g. AI Companion Panel), aligned with the
 * workstation's 13/19 stream typography (`RichMarkdownEditor` STREAM_CLASSES):
 * - Headings capped at `strong` (14pt) / `body` (13pt) semibold so narrow panels stay balanced.
 * - Tighter block/list rhythm, subtle blockquote rail, rounded muted code blocks, crisp tables.
 */
export const COMPACT_TEXT_CLASSES: TextViewClasses = {
  ...READER_TEXT_CLASSES,
  heading: "text-foreground font-semibold",
  strong: "font-semibold",
  blockquote: "border-l-2 border-border text-muted-foreground",
  codeBlock: "bg-muted text-foreground",
  listMarker: "text-muted-foreground",
  tableHead: "bg-muted/50",
  tableHeaderCell: "font-semibold text-foreground",
  tableCell: "text-foreground",
  rule: "border-border",
};

export const COMPACT_TEXT_STYLES: TextViewStyles = {
  ...READER_TEXT_STYLES,
  root: {
    fontSize: FONT_SIZE.body,
    lineHeight: LINE_HEIGHT.body,
    gap: SPACE[8],
  },
  heading1: {
    fontSize: FONT_SIZE.strong,
    lineHeight: LINE_HEIGHT.strong,
    fontWeight: FONT_WEIGHT.semibold,
    marginTop: SPACE[4],
  },
  heading2: {
    fontSize: FONT_SIZE.strong,
    lineHeight: LINE_HEIGHT.strong,
    fontWeight: FONT_WEIGHT.semibold,
    marginTop: SPACE[4],
  },
  heading3: {
    fontSize: FONT_SIZE.body,
    lineHeight: LINE_HEIGHT.body,
    fontWeight: FONT_WEIGHT.semibold,
    marginTop: SPACE[2],
  },
  heading4: {
    fontSize: FONT_SIZE.body,
    lineHeight: LINE_HEIGHT.body,
    fontWeight: FONT_WEIGHT.semibold,
  },
  list: {
    gap: SPACE[2],
  },
  blockquote: {
    paddingLeft: SPACE[12],
  },
  codeBlock: {
    borderRadius: RADIUS.md,
    paddingHorizontal: SPACE[12],
    paddingVertical: SPACE[8],
  },
  codeBlockCode: {
    fontFamily: MONO,
    fontSize: FONT_SIZE.caption,
    lineHeight: LINE_HEIGHT.caption,
  },
  tableCell: {
    paddingHorizontal: SPACE[8],
    paddingVertical: SPACE[4],
    fontSize: FONT_SIZE.caption,
    lineHeight: LINE_HEIGHT.caption,
  },
};

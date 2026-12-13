// Shared Markdown `<TextView>` rendering presets & safe external link helpers.
// Owned at the UI foundation layer so Wiki, Feed, Notes, Snippets, and AI panels all consume
// one source of truth without cross-importing feature modules.

import { colorScheme, effect, openUrl, signal, untracked } from "nsh";
import type { TextViewBlock, TextViewClasses, TextViewInline, TextViewStyles } from "nsh/base";
import { INLINE_CODE_CLASS, MONO } from "./theme";
import { FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "./tokens";

/**
 * Visibility-gated appearance state for `<TextView>` hosts that render KaTeX formulas (B38).
 * In NSH 0.8.1 on GTK4:
 * - Mounting `<TextView>` inside a `display: "none"` ancestor (`SpaceStage`) leaves inline-attachment
 *   math `<Canvas>` frames stuck at `0×0` even after the stage becomes `display: "flex"`.
 * - `mark_view_painted` stops at `Kind::Text`, so light/dark switches need a `<TextView>` remount.
 * Deferring initial mount until first active and only syncing `scheme` while active fixes both.
 */
export function useActiveTextViewScheme(active: () => boolean): {
  hasActivated: () => boolean;
  scheme: () => "light" | "dark";
} {
  const hasActivated = signal(untracked(active));
  const activeScheme = signal<"light" | "dark">(untracked(colorScheme));
  effect(() => {
    if (!active()) return;
    if (!untracked(hasActivated)) hasActivated.set(true);
    const next = colorScheme();
    if (untracked(activeScheme) !== next) activeScheme.set(next);
  });
  return {
    hasActivated: () => hasActivated(),
    scheme: () => activeScheme(),
  };
}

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
  link: "text-ring",
  footnoteReference: "text-ring",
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

const BARE_EMPTY_BACKTICKS = /(?<!`)``(?!`)/g;
const COLLAPSIBLE_CJK_PUNCT = new Set(["、", "，", "；", "：", "。"]);

function stripBareBackticksInText(text: string): { text: string; droppedStart: boolean; droppedEnd: boolean } {
  let out = "";
  let i = 0;
  let droppedStart = false;
  let droppedEnd = false;
  BARE_EMPTY_BACKTICKS.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = BARE_EMPTY_BACKTICKS.exec(text)) !== null) {
    const start = m.index;
    const end = start + m[0].length;
    if (start === 0) droppedStart = true;
    if (end === text.length) droppedEnd = true;
    out += text.slice(i, start);
    i = end;
    const prev = out.length > 0 ? out[out.length - 1] : "";
    const next = i < text.length ? text[i] : "";
    if (prev && prev === next && COLLAPSIBLE_CJK_PUNCT.has(prev)) {
      i += 1;
    }
  }
  out += text.slice(i);
  return { text: out, droppedStart, droppedEnd };
}

function cleanInlines(content: readonly TextViewInline[]): TextViewInline[] {
  const out: TextViewInline[] = [];
  let droppedEmptyCode = false;
  for (const node of content) {
    switch (node.type) {
      case "code":
        if (node.code.trim().length > 0) {
          out.push(node);
          droppedEmptyCode = false;
        } else {
          droppedEmptyCode = true;
        }
        break;
      case "text": {
        const res = node.text.includes("``")
          ? stripBareBackticksInText(node.text)
          : { text: node.text, droppedStart: false, droppedEnd: false };
        let cleaned = res.text;
        if ((droppedEmptyCode || res.droppedStart) && cleaned.length > 0 && out.length > 0) {
          const prev = out[out.length - 1];
          if (prev.type === "text" && prev.text.length > 0) {
            const lastCh = prev.text[prev.text.length - 1];
            if (COLLAPSIBLE_CJK_PUNCT.has(lastCh) && cleaned[0] === lastCh) {
              cleaned = cleaned.slice(1);
            }
          }
        }
        if (cleaned.length > 0) {
          out.push(cleaned === node.text ? node : { ...node, text: cleaned });
          droppedEmptyCode = res.droppedEnd;
        } else {
          droppedEmptyCode = droppedEmptyCode || res.droppedStart || res.droppedEnd;
        }
        break;
      }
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
        out.push({ ...node, content: cleanInlines(node.content) });
        droppedEmptyCode = false;
        break;
      default:
        out.push(node);
        droppedEmptyCode = false;
    }
  }
  return out;
}

/**
 * Drops empty/whitespace-only inline code nodes and bare ` `` ` artifacts in text runs before
 * rendering (B33: guards against already-cached feed items sanitized before the B14/B33 fix).
 */
export function stripEmptyInlineCode(blocks: readonly TextViewBlock[]): TextViewBlock[] {
  return blocks.map((b): TextViewBlock => {
    switch (b.type) {
      case "paragraph":
        return { ...b, content: cleanInlines(b.content) };
      case "heading":
        return { ...b, content: cleanInlines(b.content) };
      case "blockquote":
        return { ...b, children: stripEmptyInlineCode(b.children) };
      case "list":
        return { ...b, items: b.items.map((it) => ({ ...it, children: stripEmptyInlineCode(it.children) })) };
      case "details":
        return { ...b, summary: cleanInlines(b.summary), children: stripEmptyInlineCode(b.children) };
      case "table":
        return {
          ...b,
          head: b.head.map((c) => ({ ...c, content: cleanInlines(c.content) })),
          rows: b.rows?.map((r) => r.map((c) => ({ ...c, content: cleanInlines(c.content) }))),
        };
      case "custom":
        return b.children ? { ...b, children: stripEmptyInlineCode(b.children) } : b;
      default:
        return b;
    }
  });
}

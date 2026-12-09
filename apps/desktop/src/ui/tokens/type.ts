// Typography tokens (Phase 6D §2.1).
// Only two weights exist: 400 (regular) and 600 (semibold).
// Hierarchy comes from size, color, or weight — never stacking all three.

import type { TextStyle } from "nsh";

export const FONT_WEIGHT = {
  regular: 400,
  semibold: 600,
} as const;

export type FontWeightToken = keyof typeof FONT_WEIGHT;

export const FONT_SIZE = {
  micro: 11,
  caption: 12,
  body: 13,
  strong: 14,
  heading: 16,
  title: 20,
  display: 32,
} as const;

export type FontSizeToken = keyof typeof FONT_SIZE;

export const LINE_HEIGHT = {
  micro: 14,
  caption: 16,
  body: 19,
  strong: 20,
  heading: 22,
  title: 26,
  display: 36,
} as const;

export const TYPE: Record<FontSizeToken, TextStyle> = {
  /** Keycaps, badges, heatmap axis labels. */
  micro: { fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro, fontWeight: FONT_WEIGHT.semibold },
  /** Metadata, secondary descriptions, table headers, subtitles. */
  caption: { fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontWeight: FONT_WEIGHT.regular },
  /** Primary body copy, list rows, buttons, inputs, menus. */
  body: { fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.regular },
  /** Card titles, emphasized property values. */
  strong: { fontSize: FONT_SIZE.strong, lineHeight: LINE_HEIGHT.strong, fontWeight: FONT_WEIGHT.semibold },
  /** Section headings (overview sections, detail blocks, settings sections, build sections). */
  heading: {
    fontSize: FONT_SIZE.heading,
    lineHeight: LINE_HEIGHT.heading,
    fontWeight: FONT_WEIGHT.semibold,
    letterSpacing: -0.15,
  },
  /** DetailHeader titles, contest names, wiki article titles. */
  title: {
    fontSize: FONT_SIZE.title,
    lineHeight: LINE_HEIGHT.title,
    fontWeight: FONT_WEIGHT.semibold,
    letterSpacing: -0.35,
  },
  /** Training overview hero figures (`tabular-nums`). */
  display: {
    fontSize: FONT_SIZE.display,
    lineHeight: LINE_HEIGHT.display,
    fontWeight: FONT_WEIGHT.semibold,
    letterSpacing: -0.7,
    fontVariant: ["tabular-nums"],
  },
};

export type TypeToken = keyof typeof TYPE;

/**
 * The editing paper's reading scale (笔记, 出题工作室, 代码模板 in block mode). Outside the UI
 * table above, like the code editor's user-set size (design-system §2.1): long-form prose reads
 * at 15/26, headings open sections on their own steps, code sits a step under the prose.
 */
export const READING = {
  body: { fontSize: 15, lineHeight: 26 },
  h1: { fontSize: 26, lineHeight: 34 },
  h2: { fontSize: 20, lineHeight: 28 },
  h3: { fontSize: 17, lineHeight: 26 },
  h4: { fontSize: 15, lineHeight: 26 },
  code: { fontSize: 13, lineHeight: 20 },
} as const satisfies Record<string, TextStyle>;

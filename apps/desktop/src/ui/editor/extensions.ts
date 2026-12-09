// NSH `<RichEditor>` extensions, custom XCPC nodes (`inlineMath`, `blockMath`, `image` with
// `width`), native `suggestion` plugins (`/` and `@`), and live math input-rule conversion.

import {
  chain,
  Code,
  defineExtension,
  deleteRange,
  insertContentAt,
  RichEditorPlugin,
  RichImage,
  RichLink,
  setNodeSelection,
  StarterKit,
  suggestion,
  TableKit,
  type RichEditorSession,
  type RichExtension,
  type RichExtensionClass,
  type RichPluginSpec,
} from "nsh/base";
import { createImageNodeView } from "./ImageNodeView";
import { BlockMathNodeView, InlineMathNodeView } from "./MathNodeViews";
import { createInlineTagNodeView } from "./TagNodeView";

export const SLASH_SUGGESTION_KEY = "slash";

/** What may stand before `/` or `@` for it to open its menu: a space, or the CJK punctuation and
 *  full-width space Chinese prose has in place of spaces (`1/2`, `a@b` stay text). */
export const TRIGGER_PREFIXES = [" ", "\u3000", "，", "。", "、", "；", "：", "？", "！", "（", "）", "“", "”", "《", "》"];
export const MENTION_SUGGESTION_KEY = "mention";

/** Inline math atom node (`$...$`) with `attrs: { latex: string }`. */
export const InlineMathExtension: RichExtension = defineExtension({
  name: "inlineMath",
  priority: 50,
  node: {
    group: "inline",
    inline: true,
    atom: true,
    selectable: true,
    attrs: {
      latex: { default: "" },
    },
    renderText: "${latex}$",
  },
  addNodeView: () => InlineMathNodeView,
});

/** Block math atom node (`$$...$$`) with `attrs: { latex: string }`. */
export const BlockMathExtension: RichExtension = defineExtension({
  name: "blockMath",
  priority: 50,
  node: {
    group: "block",
    atom: true,
    selectable: true,
    attrs: {
      latex: { default: "" },
    },
    renderText: "$$\n{latex}\n$$",
  },
  addNodeView: () => BlockMathNodeView,
});

/** Builds the complete extension stack for `<RichMarkdownEditor>`. */
export function buildEditorExtensions(options: {
  getResolveImageSrc?: () => ((src: string) => string | undefined) | undefined;
  mode?: "stream" | "block";
  enableMention?: boolean;
}): (RichExtension | RichExtensionClass)[] {
  const ExtendedImage = RichImage.extend({
    addGlobalAttributes: () => [
      {
        types: ["image"],
        attributes: {
          width: { default: null },
        },
      },
    ],
    addNodeView: () => createImageNodeView(options.getResolveImageSrc, options.mode),
  });

  const ConfiguredLink = RichLink.configure({
    autolink: true,
    linkOnPaste: true,
    openOnClick: true,
  });

  // ProseMirror/StarterKit defaults inline `code` to `excludes: "_"`, which crashes when
  // loading valid Markdown like `**\`int\` 溢出**` or `[\`fn()\`](url)` (where `code` coexists
  // with `bold`/`italic`/`strike`/`link`). Allow coexistence so Markdown round-trips losslessly.
  const ConfiguredCode = Code.extend({
    mark: {
      code: true,
      excludes: "",
      inclusive: false,
      parseDOM: [{ tag: "code" }],
      toDOM: ["code", 0],
    },
  });

  // Register suggestion plugins at high priority (1000) so `ArrowUp`/`ArrowDown`/`Enter`/`Tab`
  // are captured BEFORE `StarterKit`'s keymaps split the paragraph.
  const SuggestionExtension = defineExtension({
    name: "xcpcSuggestions",
    priority: 1000,
    addProseMirrorPlugins: () => {
      const plugins: RichPluginSpec[] = [
        suggestion({
          key: SLASH_SUGGESTION_KEY,
          char: "/",
          allowedPrefixes: TRIGGER_PREFIXES,
          allowSpaces: false,
          // Left and Right still move the caret (and leave the query) while the menu is up.
          captureKeys: ["ArrowUp", "ArrowDown", "Enter", "Tab"],
        }),
      ];
      if (options.enableMention) {
        plugins.push(
          suggestion({
            key: MENTION_SUGGESTION_KEY,
            char: "@",
            allowedPrefixes: TRIGGER_PREFIXES,
            allowSpaces: false,
            captureKeys: ["ArrowUp", "ArrowDown", "Enter", "Tab"],
          }),
        );
      }
      return plugins;
    },
  });

  const ConfiguredInlineTag = defineExtension({
    name: "inlineTag",
    priority: 50,
    node: {
      group: "inline",
      inline: true,
      atom: true,
      selectable: true,
      attrs: {
        tag: { default: "" },
      },
      renderText: "#{tag}",
    },
    addNodeView: () => createInlineTagNodeView(options.mode ?? "block"),
  });

  return [
    SuggestionExtension,
    StarterKit.configure({
      heading: { levels: [1, 2, 3, 4] },
      taskItem: { nested: true },
      code: false,
      image: false,
      link: false,
    }),
    TableKit.configure({
      table: { resizable: true, fullWidth: true },
    }),
    ConfiguredCode,
    ConfiguredLink,
    ExtendedImage,
    InlineMathExtension,
    BlockMathExtension,
    ConfiguredInlineTag,
  ];
}

/** Builds extra app plugins (e.g. submit/cancel key capture). */
export function buildEditorPlugins(options: {
  enableMention?: boolean;
  extraPlugins?: (RichPluginSpec | RichEditorPlugin)[];
}): (RichPluginSpec | RichEditorPlugin)[] {
  return options.extraPlugins ? [...options.extraPlugins] : [];
}

interface ResolvedPosShape {
  pos: number;
  depth: number;
  parentOffset: number;
  parent: string;
  index: number;
  start: number;
  end: number;
}

function resolvePos(session: RichEditorSession, pos: number): ResolvedPosShape | null {
  try {
    const r = session.resolve(pos);
    if (!r || typeof r !== "object") return null;
    const obj = r as Partial<ResolvedPosShape>;
    if (
      typeof obj.start !== "number" ||
      typeof obj.end !== "number" ||
      typeof obj.depth !== "number" ||
      typeof obj.parent !== "string"
    ) {
      return null;
    }
    return obj as ResolvedPosShape;
  } catch {
    return null;
  }
}

function isEscaped(text: string, index: number): boolean {
  let backslashes = 0;
  for (let i = index - 1; i >= 0 && text[i] === "\\"; i -= 1) {
    backslashes += 1;
  }
  return backslashes % 2 === 1;
}

/**
 * Matches a completed `$...$` inline math token at the end of `textBefore`, following
 * Pandoc / `pulldown-cmark` `ENABLE_MATH` boundary rules plus currency guards so typing
 * prices like `$5 and $10`, `$5,$10`, or `$100到$200` is not misrecognized as math.
 */
export function matchInlineMathRule(textBefore: string, textAfter = ""): string | null {
  const closeIdx = textBefore.length - 1;
  if (closeIdx < 2 || textBefore[closeIdx] !== "$") return null;
  if (isEscaped(textBefore, closeIdx)) return null;
  // Trailing `$$` is display math, never inline math.
  if (textBefore[closeIdx - 1] === "$") return null;
  // Closing `$` immediately followed by an ASCII digit is currency, not math (Pandoc rule).
  if (/^\d/.test(textAfter)) return null;

  // Find the nearest unescaped single `$` on the same line.
  let openIdx = -1;
  for (let i = closeIdx - 1; i >= 0; i -= 1) {
    const ch = textBefore[i];
    if (ch === "\n") break;
    if (ch === "$" && !isEscaped(textBefore, i)) {
      if (i > 0 && textBefore[i - 1] === "$") return null;
      openIdx = i;
      break;
    }
  }
  if (openIdx < 0) return null;

  const latex = textBefore.slice(openIdx + 1, closeIdx);
  if (latex.length === 0) return null;
  // Pandoc / pulldown-cmark: neither side of `$...$` may touch whitespace.
  if (/^\s|\s$/.test(latex)) return null;
  // Guard currency ranges/lists typed without spaces before the next digit arrives:
  // e.g. `$5,$`, `$5/$`, `$5-$`, `$100到$`, `$100元、$`.
  if (/^\d[\d.,]*[,，、；;：:/／\-–—~～]$/.test(latex)) return null;
  if (
    /^\d/.test(latex) &&
    /[\p{Script=Han}]/u.test(latex) &&
    !/\\(?:text|mathrm|mathbf|mathit|operatorname|mbox)\s*\{/.test(latex)
  ) {
    return null;
  }
  return latex;
}

/**
 * Checks whether the caret just completed a math input rule and atomically converts it:
 * - `$$ ` at the start of a paragraph -> `blockMath` (selected so it expands immediately)
 * - `$$` followed by Enter (previous top-level paragraph is `$$` and current paragraph is empty) -> `blockMath`
 * - `$...$` (Pandoc / `pulldown-cmark` boundary rules + currency guards) -> `inlineMath`
 *
 * Returns `true` when a conversion transaction was applied.
 */
export function applyMathInputRules(session: RichEditorSession): boolean {
  if (!session.isEditable || session.composing) return false;
  const sel = session.selection;
  if (sel.type !== "text" || typeof sel.anchor !== "number" || sel.anchor !== sel.head) {
    return false;
  }

  const pos = sel.anchor;
  const resolved = resolvePos(session, pos);
  if (!resolved) return false;
  if (resolved.parent === "codeBlock") return false;
  if (session.isActive("code")) return false;

  const textBefore = session.textBetween(resolved.start, pos, "");

  // 1. Block math via `$$ ` at the start of a paragraph.
  if (resolved.parent === "paragraph" && textBefore === "$$ ") {
    const blockFrom = Math.max(0, resolved.start - 1);
    const blockTo = resolved.end + 1;
    const applied = session.run(
      chain([
        deleteRange({ from: resolved.start, to: pos }),
        insertContentAt(
          { from: blockFrom, to: Math.max(blockFrom, blockTo - 3) },
          { type: "blockMath", attrs: { latex: "" } },
        ),
        setNodeSelection(blockFrom),
      ]),
    );
    if (applied) return true;
    // Fallback if block replacement range differs (e.g. nested paragraph).
    return session.run(
      insertContentAt(
        { from: resolved.start, to: pos },
        { type: "blockMath", attrs: { latex: "" } },
      ),
    );
  }

  // 2. Block math via `$$` + Enter: current paragraph is empty and immediately preceded by a paragraph with `$$`.
  if (resolved.parent === "paragraph" && resolved.depth === 1 && textBefore === "" && resolved.start === resolved.end) {
    const prevBlockEnd = resolved.start - 1;
    if (prevBlockEnd >= 4) {
      const prevStart = prevBlockEnd - 4; // `<p>$$</p>` has nodeSize 4 (open + 2 chars + close)
      const prevNode = session.nodeAt(prevStart);
      if (
        prevNode &&
        prevNode.type === "paragraph" &&
        prevNode.content?.length === 1 &&
        prevNode.content[0]?.type === "text" &&
        prevNode.content[0]?.text === "$$"
      ) {
        const applied = session.run(
          chain([
            insertContentAt(
              { from: prevStart, to: resolved.end + 1 },
              { type: "blockMath", attrs: { latex: "" } },
            ),
            setNodeSelection(prevStart),
          ]),
        );
        if (applied) return true;
      }
    }
  }

  // 3. Inline math via `$...$` (Pandoc / pulldown-cmark rules + currency guards).
  const textAfter = pos < resolved.end ? session.textBetween(pos, Math.min(resolved.end, pos + 1), "") : "";
  const latex = matchInlineMathRule(textBefore, textAfter);
  if (latex !== null) {
    const tokenLen = latex.length + 2; // `$` + latex + `$`
    const from = pos - tokenLen;
    if (from >= resolved.start) {
      return session.run(
        insertContentAt(
          { from, to: pos },
          { type: "inlineMath", attrs: { latex } },
        ),
      );
    }
  }

  return false;
}

const TAG_CHAR_RE = /[\p{L}\p{N}_/-]/u;

function isValidNoteTag(raw: string): string | null {
  const trimmed = raw.replace(/[/-]+$/, "");
  if (!trimmed) return null;
  if (/^[0-9]+$/.test(trimmed)) return null;
  return trimmed;
}

/**
 * Converts typed `#tag` into a restrained `inlineTag` badge node on Space or Enter,
 * matching `xcpc-storage`'s `extract_note_tags` rules.
 */
export function applyTagInputRules(session: RichEditorSession): boolean {
  if (!session.isEditable || session.composing) return false;
  const sel = session.selection;
  if (sel.type !== "text" || typeof sel.anchor !== "number" || sel.anchor !== sel.head) {
    return false;
  }

  const pos = sel.anchor;
  const resolved = resolvePos(session, pos);
  if (!resolved) return false;
  if (resolved.parent === "codeBlock") return false;

  const textBefore = session.textBetween(resolved.start, pos, "");

  // 1. Space after `#tag` -> replace `#tag ` with `[inlineTag, " "]`.
  const spaceMatch = textBefore.match(/(^|[^\p{L}\p{N}_/\-#&])#([\p{L}\p{N}_/-]+) $/u);
  if (spaceMatch) {
    const tag = isValidNoteTag(spaceMatch[2]);
    if (tag) {
      const tokenLen = spaceMatch[2].length + 2; // `#` + raw + ` `
      const from = pos - tokenLen;
      const suffix = spaceMatch[2].slice(tag.length);
      if (from >= resolved.start) {
        return session.run(
          insertContentAt({ from, to: pos }, [
            { type: "inlineTag", attrs: { tag } },
            { type: "text", text: `${suffix} ` },
          ]),
        );
      }
    }
  }

  // 2. Enter after `#tag` -> caret is at start of a new empty paragraph; convert trailing `#tag` in previous paragraph.
  if (resolved.parent === "paragraph" && resolved.depth === 1 && textBefore === "" && resolved.start === resolved.end) {
    const prevEnd = resolved.start - 1;
    if (prevEnd >= 2) {
      const prevInside = resolvePos(session, prevEnd - 1);
      if (prevInside && prevInside.parent !== "codeBlock") {
        const prevText = session.textBetween(prevInside.start, prevInside.end, "");
        const endMatch = prevText.match(/(^|[^\p{L}\p{N}_/\-#&])#([\p{L}\p{N}_/-]+)$/u);
        if (endMatch) {
          const tag = isValidNoteTag(endMatch[2]);
          if (tag) {
            const rawLen = endMatch[2].length + 1; // `#` + raw
            const from = prevInside.end - rawLen;
            const suffix = endMatch[2].slice(tag.length);
            if (from >= prevInside.start) {
              const replacement = suffix
                ? [{ type: "inlineTag", attrs: { tag } }, { type: "text", text: suffix }]
                : [{ type: "inlineTag", attrs: { tag } }];
              const applied = session.run(
                insertContentAt({ from, to: prevInside.end }, replacement, { updateSelection: false }),
              );
              if (applied) return true;
            }
          }
        }
      }
    }
  }

  // Keep TAG_CHAR_RE referenced for future inline scanning parity.
  void TAG_CHAR_RE;
  return false;
}

export interface PendingInlineCode {
  openPos: number;
  closePos: number;
}

/**
 * Detects when the caret is typing non-empty text inside a single-backtick pair `` `...|` ``
 * (the common workflow of typing `` `` `` first, arrowing left, and typing inside).
 */
export function detectPendingInlineCode(session: RichEditorSession): PendingInlineCode | null {
  if (!session.isEditable || session.composing) return null;
  const sel = session.selection;
  if (sel.type !== "text" || typeof sel.anchor !== "number" || sel.anchor !== sel.head) {
    return null;
  }
  const pos = sel.anchor;
  const resolved = resolvePos(session, pos);
  if (!resolved || resolved.parent === "codeBlock") return null;
  if (session.isActive("code")) return null;

  const textAfter = session.textBetween(pos, resolved.end, "");
  // Must have a single unescaped closing backtick right after the caret (not `` or ```).
  if (!textAfter.startsWith("`") || textAfter.startsWith("``")) return null;

  const textBefore = session.textBetween(resolved.start, pos, "");
  let openIdx = -1;
  for (let i = textBefore.length - 1; i >= 0; i -= 1) {
    const ch = textBefore[i];
    if (ch === "\n") break;
    if (ch === "`" && !isEscaped(textBefore, i)) {
      if (i > 0 && textBefore[i - 1] === "`") return null;
      openIdx = i;
      break;
    }
  }
  if (openIdx < 0) return null;
  const content = textBefore.slice(openIdx + 1);
  if (content.length === 0) return null;

  return {
    openPos: resolved.start + openIdx,
    closePos: pos + 1,
  };
}

/**
 * Converts a previously tracked `` `...` `` pair into an inline `code` mark when the caret
 * exits the pair (e.g. pressing Right Arrow past the closing backtick or clicking elsewhere)
 * or overtypes the closing backtick.
 */
export function applyPendingInlineCode(
  session: RichEditorSession,
  pending: PendingInlineCode,
  opts?: { consumeExtraClosingBacktick?: boolean; keepCaretAfter?: boolean },
): boolean {
  if (!session.isEditable || session.composing) return false;
  const endPos = opts?.consumeExtraClosingBacktick ? pending.closePos + 1 : pending.closePos;
  const resolved = resolvePos(session, pending.openPos);
  if (!resolved || resolved.parent === "codeBlock") return false;
  if (pending.openPos < resolved.start || endPos > resolved.end) return false;

  const raw = session.textBetween(pending.openPos, endPos, "");
  const expectedTail = opts?.consumeExtraClosingBacktick ? "``" : "`";
  if (!raw.startsWith("`") || !raw.endsWith(expectedTail)) return false;
  const code = raw.slice(1, raw.length - expectedTail.length);
  if (code.length === 0 || code.includes("`")) return false;

  return session.run(
    insertContentAt(
      { from: pending.openPos, to: endPos },
      { type: "text", text: code, marks: [{ type: "code" }] },
      opts?.keepCaretAfter ? undefined : { updateSelection: false },
    ),
  );
}

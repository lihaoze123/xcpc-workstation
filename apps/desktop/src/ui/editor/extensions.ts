// NSH `<RichEditor>` extensions, custom XCPC nodes (`inlineMath`, `blockMath`, `image` with
// `width`), native `suggestion` plugins (`/` and `@`), and live math input-rule conversion.

import {
  chain,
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

export const SLASH_SUGGESTION_KEY = "slash";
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
          allowedPrefixes: [" "],
          allowSpaces: false,
          captureKeys: ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Enter", "Tab"],
        }),
      ];
      if (options.enableMention) {
        plugins.push(
          suggestion({
            key: MENTION_SUGGESTION_KEY,
            char: "@",
            allowedPrefixes: [" "],
            allowSpaces: false,
            captureKeys: ["ArrowUp", "ArrowDown", "Enter", "Tab"],
          }),
        );
      }
      return plugins;
    },
  });

  return [
    SuggestionExtension,
    StarterKit.configure({
      heading: { levels: [1, 2, 3, 4] },
      taskItem: { nested: true },
      image: false,
      link: false,
    }),
    TableKit.configure({
      table: { resizable: true },
    }),
    ConfiguredLink,
    ExtendedImage,
    InlineMathExtension,
    BlockMathExtension,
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

/**
 * Checks whether the caret just completed a math input rule and atomically converts it:
 * - `$$ ` at the start of a paragraph -> `blockMath` (selected so it expands immediately)
 * - `$$` followed by Enter (previous top-level paragraph is `$$` and current paragraph is empty) -> `blockMath`
 * - `$...$` (non-empty, single-line, not preceded by `$`) -> `inlineMath`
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

  // 3. Inline math via `$...$` (excluding `$$` and empty `$ $`).
  const inlineMatch = textBefore.match(/(?:^|[^$])\$([^$\n]+)\$$/);
  if (inlineMatch) {
    const latex = inlineMatch[1];
    if (latex.trim().length > 0) {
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
  }

  return false;
}

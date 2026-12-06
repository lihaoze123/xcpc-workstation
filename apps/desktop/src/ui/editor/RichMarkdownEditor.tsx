// Shared `<RichMarkdownEditor>` base component (Phase 10.6).
// Wraps NSH 0.7.1 `<RichEditor>` in `"stream"` or `"block"` mode with:
// - lossless Markdown codec (`markdownToRichDoc` / `richDocToMarkdown`)
// - native KaTeX `inlineMath` & `blockMath` node views + input rules
// - custom `image` node view with `{width=NN%}` presets + `onPasteFiles` image paste
// - floating `BubbleMenuBar`, scoped `/` `SlashMenu`, and native `@` suggestion bridge
// - block-mode left-margin `+` insert button only (no drag handle)
// - seamless atomic switching to `<MarkdownEditor>` when `sourceMode` is true

import {
  cleanup,
  effect,
  signal,
  untracked,
  View,
  type Bounds,
  type MouseEvent,
} from "nsh";
import {
  createRichEditor,
  exitSuggestion,
  insertContent,
  replaceSuggestion,
  RichEditor,
  RichEditorPlugin,
  setNode,
  setSuggestionOpen,
  setTextSelection,
  type EditorRef,
  type RichEditorClasses,
  type RichEditorRef,
  type RichEditorStyles,
  type RichRange,
} from "nsh/base";
import { Icon } from "../Icon";
import { FOCUS_RING, tip } from "../kit";
import { MarkdownEditor, type MarkdownEditorActions } from "../studio/MarkdownEditor";
import { MONO, SANS } from "../theme";
import { colorTransition, CONTROL, FONT_SIZE, LINE_HEIGHT, RADIUS, SPACE } from "../tokens";
import { BubbleMenuBar } from "./BubbleMenuBar";
import {
  applyMathInputRules,
  applyTagInputRules,
  buildEditorExtensions,
  buildEditorPlugins,
  MENTION_SUGGESTION_KEY,
  SLASH_SUGGESTION_KEY,
} from "./extensions";
import { markdownToRichDoc, richDocToMarkdown } from "./markdownCodec";
import {
  executeSlashItem,
  filterSlashItems,
  SlashMenu,
  slashItemsForScope,
  type RichSlashItem,
} from "./SlashMenu";
import {
  edText,
  rectToBounds,
  type MentionTriggerState,
  type RichMarkdownEditorProps,
  type RichMarkdownEditorRef,
} from "./types";

const RICH_CLASSES: RichEditorClasses = {
  root: "bg-transparent text-foreground",
  caret: "bg-foreground",
  selection: "bg-primary/20",
  placeholder: "text-muted-foreground/55",
  selectedNode: "rounded-md",
  dropCursor: "bg-primary rounded-full",
  listMarker: "text-muted-foreground",
  taskCheckbox: "border border-border rounded-xs checked:bg-primary checked:border-primary",
  nodes: {
    "heading[level=1]": "text-2xl font-bold tracking-tight text-foreground leading-tight",
    "heading[level=2]": "text-xl font-semibold tracking-tight text-foreground leading-snug",
    "heading[level=3]": "text-base font-semibold text-foreground leading-snug",
    "heading[level=4]": "text-sm font-semibold text-foreground leading-snug",
    paragraph: "text-foreground leading-relaxed",
    blockquote: "border-l-2 border-border pl-3.5 text-muted-foreground",
    codeBlock: "bg-muted/60 border border-border/60 rounded-lg px-3.5 py-2.5 text-foreground",
    horizontalRule: "h-px bg-border my-1",
    bulletList: "pl-5 gap-1",
    orderedList: "pl-5 gap-1",
    taskList: "pl-1 gap-1",
    table: "my-1",
    tableHeader: "bg-muted/50 border border-border px-2.5 py-1.5 font-semibold text-left",
    tableCell: "border border-border px-2.5 py-1.5",
  },
  marks: {
    bold: "font-semibold",
    italic: "italic",
    code: "bg-muted/80 rounded px-1 py-0.5 text-foreground",
    highlight: "bg-primary/25 rounded",
    strike: "line-through text-muted-foreground",
    link: "text-primary underline",
  },
};

/** Blocks that are items of a list: each gets its own `+` handle, as in upstream BlockEditorDemo. */
const HANDLE_ITEMS = new Set(["listItem", "taskItem"]);
/** Leaf blocks without inline text children. */
const LEAF_BLOCKS = new Set(["horizontalRule", "image", "blockMath"]);

interface ResolvedPos {
  depth: number;
  start: number;
  end: number;
  parent: string;
}

/** Walks up from `pos` to collect enclosing blocks (innermost first), matching upstream `BlockEditorDemo`. */
function blocksAround(
  session: ReturnType<typeof createRichEditor>,
  pos: number,
): { type: string; start: number; end: number }[] {
  let at = session.resolve(pos) as ResolvedPos | null;
  if (!at || typeof at.depth !== "number") return [];
  if (at.depth === 0) {
    const node = session.nodeAt(pos);
    if (node) return [{ type: node.type ?? "", start: pos, end: pos + 1 }];
    // At the very end of the document (e.g. hovering an empty single-paragraph doc), step back 1 into the last block.
    if (pos > 0) {
      at = session.resolve(pos - 1) as ResolvedPos | null;
      if (!at || typeof at.depth !== "number") return [];
    } else {
      return [];
    }
  }
  const around: { type: string; start: number; end: number }[] = [];
  while (at && at.depth > 0) {
    around.push({ type: at.parent, start: at.start - 1, end: at.end });
    at = session.resolve(at.start - 1) as ResolvedPos | null;
  }
  return around;
}

/** Finds the block a `+` handle belongs to (list item if inside one, else top-level block) and the top-level block for left margin alignment. */
function handleTarget(
  session: ReturnType<typeof createRichEditor>,
  pos: number,
): { start: number; end: number; type: string; top: number } | null {
  const around = blocksAround(session, pos);
  const top = around[around.length - 1];
  if (!top) return null;
  const target = around.find((b) => HANDLE_ITEMS.has(b.type)) ?? top;
  return { start: target.start, end: target.end, type: target.type, top: top.start };
}

/** Finds the first inline text position inside a non-leaf block so `+` aligns vertically with its first line. */
function firstInlinePos(session: ReturnType<typeof createRichEditor>, start: number): number {
  let inside = start + 1;
  let node = session.nodeAt(start) as { content?: { text?: string | null; content?: unknown[] }[] } | null;
  while (node?.content?.[0] && node.content[0].text == null) {
    inside += 1;
    node = node.content[0] as typeof node;
  }
  return inside;
}

function inferImageExt(mime: string, name: string): string | null {
  const m = mime.toLowerCase();
  if (m === "image/png") return "png";
  if (m === "image/jpeg" || m === "image/jpg") return "jpg";
  if (m === "image/webp") return "webp";
  if (m === "image/gif") return "gif";
  if (m === "image/svg+xml") return "svg";
  const extMatch = name.toLowerCase().match(/\.(png|jpe?g|webp|gif|svg)$/);
  if (extMatch) return extMatch[1] === "jpeg" ? "jpg" : extMatch[1];
  return m.startsWith("image/") ? "png" : null;
}

interface HoveredBlock {
  pos: number;
  end: number;
  left: number;
  top: number;
  height: number;
}

interface SlashPopoverState {
  anchor: Bounds;
  range: RichRange | null;
  query: string;
  items: RichSlashItem[];
  source: "slash" | "plus";
}

export function RichMarkdownEditor(props: RichMarkdownEditorProps) {
  let lastMarkdown = props.value ?? props.defaultValue ?? "";
  let suppressEmit = false;
  let prevSourceMode = Boolean(props.sourceMode);
  let richRef: RichEditorRef | undefined;
  let sourceEditorRef: EditorRef | undefined;
  let sourceActions: MarkdownEditorActions | undefined;
  let lastSlashKeyCount = 0;
  let mentionWasActive = false;
  let convertingMath = false;
  let disposed = false;

  const rev = signal(0);
  const contentHeight = signal<number | undefined>(undefined);
  const slashMenu = signal<SlashPopoverState | null>(null);
  const slashActiveIndex = signal(0);
  const slashNavSeq = signal(0);
  const hoveredBlock = signal<HoveredBlock | null>(null);

  // Keyboard plugins for `Mod+Enter` submit and `Escape` cancel (only active when handlers exist).
  const submitPlugin = new RichEditorPlugin("xcpc-submit");
  submitPlugin.captureKeys(["Mod-Enter"], () => {
    props.onSubmit?.();
  });
  submitPlugin.capturing = Boolean(props.onSubmit);

  const cancelPlugin = new RichEditorPlugin("xcpc-cancel");
  cancelPlugin.captureKeys(["Escape"], () => {
    const slashSt = session.suggestion(SLASH_SUGGESTION_KEY);
    if (slashSt?.active) {
      session.run(exitSuggestion(SLASH_SUGGESTION_KEY));
      return;
    }
    const mentionSt = props.enableMention ? session.suggestion(MENTION_SUGGESTION_KEY) : null;
    if (mentionSt?.active) {
      session.run(exitSuggestion(MENTION_SUGGESTION_KEY));
      return;
    }
    if (untracked(slashMenu)?.source === "plus") {
      slashMenu.set(null);
      return;
    }
    props.onCancel?.();
  });
  cancelPlugin.capturing = Boolean(props.onCancel);

  const parseOpts = () => (props.enableTags ? { parseInlineTags: true } : undefined);
  const initialDoc = markdownToRichDoc(lastMarkdown, parseOpts());
  const session = createRichEditor({
    extensions: buildEditorExtensions({
      getResolveImageSrc: () => props.resolveImageSrc,
      mode: props.mode,
      enableMention: props.enableMention,
    }),
    plugins: buildEditorPlugins({
      extraPlugins: [submitPlugin, cancelPlugin],
    }),
    doc: initialDoc,
    editable: !props.readOnly,
  });

  function isPlainEmptyParagraphDoc(): boolean {
    if (disposed) return false;
    const doc = session.doc;
    const children = doc.content ?? [];
    if (children.length !== 1) return false;
    const first = children[0];
    if (first?.type !== "paragraph") return false;
    if (!first.content || first.content.length === 0) return true;
    return first.content.every((c) => c.type === "text" && (!c.text || c.text.length === 0));
  }

  const showPlaceholder = () => {
    void rev();
    return Boolean(props.placeholder) && isPlainEmptyParagraphDoc();
  };

  function syncSlashSuggestion() {
    const st = session.suggestion(SLASH_SUGGESTION_KEY);
    if (!st || !st.active) {
      lastSlashKeyCount = 0;
      if (untracked(slashMenu)?.source === "slash") {
        slashMenu.set(null);
      }
      return;
    }

    const query = st.query ?? "";
    const catalog = slashItemsForScope(props.slashScope ?? "general");
    const items = filterSlashItems(catalog, query);
    const shouldOpen = items.length > 0;
    if (st.open !== shouldOpen) {
      session.run(setSuggestionOpen(shouldOpen, SLASH_SUGGESTION_KEY));
    }

    const prev = untracked(slashMenu);
    if (!prev || prev.source !== "slash" || prev.query !== query) {
      slashActiveIndex.set(0);
    } else if (untracked(slashActiveIndex) >= items.length) {
      slashActiveIndex.set(Math.max(0, items.length - 1));
    }

    if (st.keyCount > lastSlashKeyCount) {
      lastSlashKeyCount = st.keyCount;
      const key = st.lastKey;
      if (items.length > 0) {
        const idx = untracked(slashActiveIndex);
        if (key === "ArrowDown") {
          slashActiveIndex.set((idx + 1) % items.length);
          slashNavSeq.set(untracked(slashNavSeq) + 1);
        } else if (key === "ArrowUp") {
          slashActiveIndex.set((idx - 1 + items.length) % items.length);
          slashNavSeq.set(untracked(slashNavSeq) + 1);
        } else if (key === "Enter" || key === "Tab") {
          const chosen = items[Math.min(Math.max(0, idx), items.length - 1)];
          if (chosen) {
            slashMenu.set(null);
            executeSlashItem(session, chosen, {
              replaceRange: st.range,
              publishLanguage: props.publishLanguage,
              onInsertImage: props.onInsertImage,
            });
            return;
          }
        }
      }
    }

    const anchor = rectToBounds(session.pageCoordsAtPos(st.range.from));
    if (anchor) {
      slashMenu.set({
        anchor,
        range: st.range,
        query,
        items,
        source: "slash",
      });
    }
  }

  function syncMentionSuggestion() {
    if (!props.enableMention || !props.onMentionState) return;
    const st = session.suggestion(MENTION_SUGGESTION_KEY);
    if (!st || !st.active) {
      if (mentionWasActive) {
        mentionWasActive = false;
        props.onMentionState(null);
      }
      return;
    }

    mentionWasActive = true;
    const anchor = rectToBounds(session.pageCoordsAtPos(st.range.from));
    const state: MentionTriggerState = {
      active: true,
      query: st.query ?? "",
      range: st.range,
      anchor,
      replace: (content) => {
        session.run(replaceSuggestion(content, MENTION_SUGGESTION_KEY));
        session.focus();
      },
      dismiss: () => {
        session.run(exitSuggestion(MENTION_SUGGESTION_KEY));
        session.focus();
      },
    };
    props.onMentionState(state);
  }

  function syncSuggestions() {
    syncSlashSuggestion();
    syncMentionSuggestion();
  }

  const offUpdate = session.on("update", () => {
    if (disposed) return;
    if (!convertingMath && !suppressEmit) {
      convertingMath = true;
      const converted = applyMathInputRules(session) || (props.enableTags ? applyTagInputRules(session) : false);
      convertingMath = false;
      if (converted) return;
    }
    // Match upstream `BlockEditorDemo.tsx`: hide the hover `+` handle while typing so it
    // never flashes or lags on stale pre-layout coordinates; it reappears cleanly on pointer move.
    if (untracked(hoveredBlock) !== null && untracked(slashMenu)?.source !== "plus") {
      hoveredBlock.set(null);
    }
    rev.set(untracked(rev) + 1);
    syncSuggestions();
    if (suppressEmit) return;
    const md = richDocToMarkdown(session.getJSON());
    if (md !== lastMarkdown) {
      lastMarkdown = md;
      props.onChange?.(md);
    }
  });

  const offSelection = session.on("selectionUpdate", () => {
    if (disposed) return;
    rev.set(untracked(rev) + 1);
    syncSuggestions();
  });

  const offTransaction = session.on("transaction", () => {
    if (disposed) return;
    syncSuggestions();
  });

  const offBlur = session.on("blur", () => {
    if (disposed) return;
    if (untracked(slashMenu)?.source !== "plus") {
      hoveredBlock.set(null);
    }
  });

  // Sync `readOnly` and shortcut plugin capture flags reactively.
  effect(() => {
    if (disposed) return;
    session.setEditable(!props.readOnly);
    submitPlugin.capturing = Boolean(props.onSubmit) && !props.readOnly;
    cancelPlugin.capturing = Boolean(props.onCancel);
  });

  // Sync controlled `props.value` when updated from outside (e.g. external file watcher / reset).
  effect(() => {
    if (disposed) return;
    const ext = props.value;
    if (ext === undefined || ext === lastMarkdown) return;
    lastMarkdown = ext;
    if (props.sourceMode) {
      sourceEditorRef?.setValue(ext);
    } else {
      suppressEmit = true;
      session.setContent(markdownToRichDoc(ext, parseOpts()), "json");
      suppressEmit = false;
      rev.set(untracked(rev) + 1);
    }
  });

  // Atomic sync when toggling between rich mode and source mode.
  effect(() => {
    if (disposed) return;
    const nextSource = Boolean(props.sourceMode);
    if (nextSource === prevSourceMode) return;
    prevSourceMode = nextSource;
    if (nextSource) {
      // Rich -> Source: snapshot latest rich markdown.
      slashMenu.set(null);
      hoveredBlock.set(null);
      if (mentionWasActive) {
        mentionWasActive = false;
        props.onMentionState?.(null);
      }
      lastMarkdown = richDocToMarkdown(session.getJSON());
    } else {
      // Source -> Rich: atomically load latest markdown into ProseMirror session.
      suppressEmit = true;
      session.setContent(markdownToRichDoc(lastMarkdown, parseOpts()), "json");
      suppressEmit = false;
      rev.set(untracked(rev) + 1);
    }
  });

  // Imperative handle exposed to parent callers.
  const handle: RichMarkdownEditorRef = {
    focus() {
      if (disposed) return;
      if (props.sourceMode) {
        sourceEditorRef?.focus();
      } else {
        richRef?.focus();
        session.focus();
      }
    },
    blur() {
      if (disposed) return;
      if (props.sourceMode) {
        sourceEditorRef?.blur();
      } else {
        richRef?.blur();
        session.blur();
      }
    },
    getMarkdown() {
      if (disposed || props.sourceMode) return lastMarkdown;
      return richDocToMarkdown(session.getJSON());
    },
    setMarkdown(md: string) {
      lastMarkdown = md;
      if (disposed) return;
      if (props.sourceMode) {
        sourceEditorRef?.setValue(md);
      } else {
        suppressEmit = true;
        session.setContent(markdownToRichDoc(md, parseOpts()), "json");
        suppressEmit = false;
        rev.set(untracked(rev) + 1);
      }
    },
    insertImage(src: string, alt = "") {
      if (disposed) return;
      if (props.sourceMode) {
        void sourceActions?.insertImage(src);
        return;
      }
      session.run(
        insertContent({
          type: "image",
          attrs: { src, alt, width: null },
        }),
      );
      session.focus();
    },
    insertBlockMath(latex = "") {
      if (disposed) return;
      if (props.sourceMode) {
        sourceActions?.displayMath();
        return;
      }
      session.run(
        insertContent({
          type: "blockMath",
          attrs: { latex },
        }),
      );
      session.focus();
    },
    insertCodeBlock(lang = "cpp") {
      if (disposed) return;
      if (props.sourceMode) {
        const snippet = `\`\`\`${lang}\n\n\`\`\``;
        lastMarkdown = lastMarkdown ? `${lastMarkdown}\n\n${snippet}` : snippet;
        sourceEditorRef?.setValue(lastMarkdown);
        props.onChange?.(lastMarkdown);
        return;
      }
      session.run(setNode("codeBlock", { language: lang }));
      session.focus();
    },
    triggerMention() {
      if (disposed) return;
      if (props.sourceMode) {
        sourceEditorRef?.focus();
        return;
      }
      richRef?.focus();
      session.focus();
      richRef?.insertText("@");
    },
    isFocused() {
      if (disposed) return false;
      if (props.sourceMode) return sourceActions?.isFocused() ?? false;
      return session.isFocused;
    },
    session() {
      return disposed || props.sourceMode ? null : session;
    },
  };

  props.ref?.(handle);
  props.onRef?.(handle);

  cleanup(() => {
    disposed = true;
    offUpdate();
    offSelection();
    offTransaction();
    offBlur();
    submitPlugin.dispose();
    cancelPlugin.dispose();
    session.dispose();
  });

  function computeHandleAtPos(pos: number): HoveredBlock | null {
    const target = handleTarget(session, pos);
    if (!target) return null;
    const rect = rectToBounds(session.nodeRect(target.start));
    const topRect =
      (target.top === target.start ? rect : rectToBounds(session.nodeRect(target.top))) ?? rect;
    if (!rect || !topRect) return null;

    // Center the 24px `+` button against the first line of text (works for paragraph, H1-H4, and multi-line blocks).
    let buttonTop = rect.origin.y;
    if (!LEAF_BLOCKS.has(target.type)) {
      const lineRect = rectToBounds(session.coordsAtPos(firstInlinePos(session, target.start)));
      if (lineRect && lineRect.size.height > 0) {
        buttonTop = Math.round(lineRect.origin.y + (lineRect.size.height - CONTROL.sm) / 2);
      }
    }
    const buttonLeft = Math.max(SPACE[4], Math.round(topRect.origin.x - CONTROL.sm - SPACE[6]));
    return {
      pos: target.start,
      end: target.end,
      left: buttonLeft,
      top: buttonTop,
      height: rect.size.height,
    };
  }

  function applyHandle(next: HoveredBlock | null) {
    if (!next) {
      if (untracked(hoveredBlock) !== null) hoveredBlock.set(null);
      return;
    }
    const prev = untracked(hoveredBlock);
    if (
      prev &&
      prev.pos === next.pos &&
      Math.abs(prev.top - next.top) < 1 &&
      Math.abs(prev.left - next.left) < 1
    ) {
      return;
    }
    hoveredBlock.set(next);
  }

  // Track hovered block in `block` mode using upstream `BlockEditorDemo`'s `handleTarget`
  // and align `+` vertically to the exact center of the block's first line of text.
  function handleMouseMove(e: MouseEvent) {
    if (disposed || props.mode !== "block" || props.readOnly) return;
    if (untracked(slashMenu)) return;
    const sel = session.selection;
    if (sel.type === "text" && sel.anchor !== sel.head) {
      applyHandle(null);
      return;
    }
    const pos = session.posAtPageCoords(e.pagePosition);
    if (pos === null || pos === undefined) return;
    try {
      const next = computeHandleAtPos(pos);
      if (next) applyHandle(next);
    } catch {
      // Ignore transient positions during rapid edits.
    }
  }

  function openPlusMenu(block: HoveredBlock) {
    const anchor =
      rectToBounds(session.pageNodeRect(block.pos)) ??
      rectToBounds(session.pageCoordsAtPos(block.pos));
    if (!anchor) return;
    // Move selection to the end of the hovered block so inserted content lands cleanly there.
    try {
      session.run(setTextSelection(block.end));
    } catch {
      // Non-text block (e.g. blockMath / image): keep current selection.
    }
    const items = [...slashItemsForScope(props.slashScope ?? "general")];
    slashActiveIndex.set(0);
    slashMenu.set({
      anchor: {
        origin: { x: anchor.origin.x, y: anchor.origin.y + Math.min(CONTROL.sm, anchor.size.height) },
        size: { width: CONTROL.sm, height: CONTROL.sm },
      },
      range: null,
      query: "",
      items,
      source: "plus",
    });
  }

  function handleSelectSlashItem(item: RichSlashItem) {
    const menu = untracked(slashMenu);
    slashMenu.set(null);
    executeSlashItem(session, item, {
      replaceRange: menu?.range ?? null,
      publishLanguage: props.publishLanguage,
      onInsertImage: props.onInsertImage,
    });
  }

  function handleDismissSlash() {
    const menu = untracked(slashMenu);
    slashMenu.set(null);
    if (menu?.source === "slash") {
      session.run(exitSuggestion(SLASH_SUGGESTION_KEY));
    }
    session.focus();
  }

  const richStyles = (): RichEditorStyles => {
    const isBlock = props.mode === "block";
    // Fullscreen paper (`block`) uses comfortable reading scale (14/24, 1.71 line-height);
    // inline stream composer matches the 13/19 body scale of timeline cards.
    const bodyTypo = isBlock
      ? {
          fontFamily: SANS,
          fontSize: FONT_SIZE.strong,
          lineHeight: LINE_HEIGHT.title,
        }
      : {
          fontFamily: SANS,
          fontSize: FONT_SIZE.body,
          lineHeight: LINE_HEIGHT.body,
        };
    return {
      root: bodyTypo,
      placeholder: bodyTypo,
      listMarker: bodyTypo,
      content: isBlock
        ? {
            gap: SPACE[8],
            paddingLeft: SPACE[32],
            paddingRight: SPACE[8],
            paddingTop: SPACE[4],
            paddingBottom: SPACE[32],
          }
        : {
            gap: SPACE[4],
            paddingHorizontal: SPACE[4],
            paddingVertical: SPACE[4],
          },
      nodes: {
        paragraph: bodyTypo,
        blockquote: bodyTypo,
        tableHeader: bodyTypo,
        tableCell: bodyTypo,
        "heading[level=1]": { fontFamily: SANS },
        "heading[level=2]": { fontFamily: SANS },
        "heading[level=3]": { fontFamily: SANS },
        "heading[level=4]": { fontFamily: SANS },
        codeBlock: { fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption },
      },
      marks: {
        code: { fontFamily: MONO, fontSize: FONT_SIZE.caption },
      },
    };
  };

  const containerHeightStyle = () => {
    if (props.mode !== "stream") return { flex: 1 };
    const minH = props.minHeight ?? 44;
    const maxH = props.maxHeight;
    const measured = contentHeight();
    if (measured === undefined) {
      return { minHeight: minH, overflow: "hidden" as const, ...(maxH !== undefined ? { maxHeight: maxH } : {}) };
    }
    const clamped = Math.max(minH, maxH !== undefined ? Math.min(measured + 12, maxH) : measured + 12);
    return {
      height: clamped,
      minHeight: minH,
      overflow: "hidden" as const,
      ...(maxH !== undefined ? { maxHeight: maxH } : {}),
    };
  };

  return (
    <View
      testID={props.testID ?? "rich-markdown-editor"}
      class={props.class}
      style={[{ position: "relative" }, containerHeightStyle(), props.style]}
      onMouseMove={(e) => handleMouseMove(e)}
      onMouseLeave={() => {
        if (untracked(slashMenu)?.source !== "plus") {
          hoveredBlock.set(null);
        }
      }}
    >
      <If
        when={!props.sourceMode}
        else={
          <MarkdownEditor
            active={props.active ?? (() => true)}
            hidden={props.hidden}
            previewHidden={props.previewHidden}
            typewriter={props.typewriter}
            defaultValue={lastMarkdown}
            placeholder={props.placeholder}
            publishLanguage={props.publishLanguage}
            readOnly={Boolean(props.readOnly)}
            diagnostics={props.diagnostics ?? []}
            autoFocus={props.autoFocus}
            onRef={(r) => {
              sourceEditorRef = r;
            }}
            onActions={(a) => {
              sourceActions = a;
            }}
            onInsertImage={props.onInsertImage}
            onPasteImage={props.onPasteImage}
            onSubmit={props.onSubmit}
            onCancel={props.onCancel}
            onChange={(md) => {
              lastMarkdown = md;
              props.onChange?.(md);
            }}
          />
        }
      >
        <RichEditor
          ref={(r) => {
            richRef = r;
          }}
          testID="rich-editor-host"
          editor={session}
          editable={!props.readOnly}
          placeholder={showPlaceholder() ? (props.placeholder ?? "") : ""}
          autoFocus={props.autoFocus}
          classes={RICH_CLASSES}
          styles={richStyles()}
          style={{ flex: 1, width: "100%" }}
          onMouseMove={(e) => handleMouseMove(e)}
          onContentSizeChange={(e) => {
            if (props.mode === "stream") {
              contentHeight.set(e.contentSize.height);
            }
          }}
          onPasteFiles={(e) => {
            if (props.readOnly || !props.onPasteImage) return;
            const imgFile = e.paste.files.find((f) => inferImageExt(f.mime, f.name) !== null);
            if (!imgFile) return;
            const ext = inferImageExt(imgFile.mime, imgFile.name) ?? "png";
            void Promise.resolve(props.onPasteImage(ext, imgFile.data)).then((rel) => {
              if (!rel) return;
              session.run(
                insertContent({
                  type: "image",
                  attrs: { src: rel, alt: "", width: null },
                }),
              );
              session.focus();
            });
          }}
          bubbleMenu={<BubbleMenuBar session={session} revision={rev} />}
          contentLayer={
            props.mode === "block" && !props.readOnly ? (
              <If when={hoveredBlock() !== null && slashMenu() === null}>
                <View
                  testID="block-insert-plus"
                  onPress={() => {
                    const b = untracked(hoveredBlock);
                    if (b) openPlusMenu(b);
                  }}
                  tooltip={tip(edText("插入块", "Insert block"))}
                  class={`bg-transparent hover:bg-accent ${FOCUS_RING}`}
                  style={{
                    position: "absolute",
                    left: hoveredBlock()?.left ?? SPACE[4],
                    top: hoveredBlock()?.top ?? SPACE[0],
                    width: CONTROL.sm,
                    height: CONTROL.sm,
                    borderRadius: RADIUS.sm,
                    alignItems: "center",
                    justifyContent: "center",
                    ...colorTransition(),
                  }}
                >
                  <Icon name="plus" size="sm" tone="muted-foreground" />
                </View>
              </If>
            ) : undefined
          }
        />

        <If when={slashMenu() !== null}>
          <SlashMenu
            anchor={slashMenu()!.anchor}
            items={slashMenu()!.items}
            activeIndex={slashActiveIndex()}
            navSeq={slashNavSeq()}
            onActiveChange={(i) => slashActiveIndex.set(i)}
            onSelect={(item) => handleSelectSlashItem(item)}
            onDismiss={() => handleDismissSlash()}
          />
        </If>
      </If>
    </View>
  );
}

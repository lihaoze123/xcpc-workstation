// Shared `<RichMarkdownEditor>` base component (Phase 10.6).
// Wraps NSH 0.7.1 `<RichEditor>` in `"stream"` or `"block"` mode, after upstream `BlockEditorDemo`:
// - lossless Markdown codec (`markdownToRichDoc` / `richDocToMarkdown`)
// - native KaTeX `inlineMath` & `blockMath` node views + input rules
// - custom `image` node view with `{width=NN%}` presets + `onPasteFiles` image paste
// - `bubbleMenu` holds the `/` menu (native slash suggestion) or the selection format bar
// - block mode: a hover `+` in the margin adds a block below with the `/` menu open in it
// - `sourceMode` swaps in `<SourceEditor>`, the plain Markdown source, with the text carried over

import {
  cleanup,
  effect,
  keymap,
  signal,
  untracked,
  View,
  type InputRef,
  type MouseEvent,
} from "nsh";
import {
  chain,
  createRichEditor,
  defineExtension,
  exitSuggestion,
  findNext,
  findPrev,
  insertContent,
  insertContentAt,
  replaceAll,
  replaceNext,
  replaceSuggestion,
  RichEditor,
  RichEditorPlugin,
  search,
  setSearchState,
  setSuggestionOpen,
  setTextSelection,
  type RichEditorClasses,
  type RichEditorRef,
  type RichEditorStyles,
  type RichEditorTableMenu,
  type RichNodeJSON,
} from "nsh/base";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { FOCUS_RING, tip } from "../kit";
import { INLINE_CODE_CLASS, MONO, SANS } from "../theme";
import { CONTROL, hoverHighlightTransition, FONT_SIZE, LINE_HEIGHT, RADIUS, READING, SPACE, TYPE } from "../tokens";
import { BubbleMenuBar } from "./BubbleMenuBar";
import { FindReplaceBar, type FindMatchSummary } from "./FindReplaceBar";
import { mathEditRequest } from "./MathNodeViews";
import { SourceEditor, type SourceEditorRef } from "./SourceEditor";
import { TableMenu } from "./TableMenu";
import {
  applyMathInputRules,
  applyPendingInlineCode,
  applyPendingInlineMath,
  applyTagInputRules,
  buildEditorExtensions,
  buildEditorPlugins,
  detectPendingInlineCode,
  detectPendingInlineMath,
  MENTION_SUGGESTION_KEY,
  SLASH_SUGGESTION_KEY,
  TRIGGER_PREFIXES,
  type PendingInlineCode,
  type PendingInlineMath,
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
  rectToBounds,
  type MentionTriggerState,
  type RichMarkdownEditorProps,
  type RichMarkdownEditorRef,
} from "./types";

// After upstream `nsh-gallery-ui`'s `richEditorClasses` (the Block editor demo's base), set on
// the paper's reading scale (`READING`): 15/26 prose with a 12pt step between paragraphs, headings
// that open a section with a wide top margin and sit close to their text, code a step under the
// prose. Only the 400 and 600 weights (design-system §2.1); no italic quote (CJK has no true
// italic) and no press scale on the checkbox (§8).
//
// Rhythm comes from the blocks' own margins: in NSH 0.7.1 the `content` part's `gap` spaces the
// content box's children, and the blocks sit in one wrapper inside it, so a `gap` there never
// reaches them. The first block takes no top margin and the last no bottom one, so a list item's
// or a quote's paragraph sits flush and the item steps 4pt to the next.
const RICH_CLASSES: RichEditorClasses = {
  root: "bg-transparent text-foreground",
  caret: "bg-foreground",
  selection: "bg-primary/20",
  placeholder: "text-muted-foreground/55",
  selectedNode: "rounded-md ring-2 ring-ring/50",
  dropCursor: "bg-primary rounded-full",
  bulletMarker: "text-muted-foreground",
  orderedMarker: "text-muted-foreground",
  taskCheckbox:
    "size-4 mr-2 mt-1 rounded border border-border cursor-pointer transition duration-150 ease-out hover:border-foreground/40 hover:bg-foreground/5 checked:bg-primary checked:border-primary checked:hover:bg-primary/80",
  taskCheckmark: "text-primary-foreground",
  selectedCell: "bg-primary/15",
  tableGrip: "bg-border hover:bg-primary/70",
  tableResizeHandle: "bg-primary/70",
  tableDropIndicator: "bg-primary",
  nodes: {
    "heading[level=1]": "mt-8 mb-3 first:mt-0 font-semibold tracking-tight text-foreground",
    "heading[level=2]": "mt-7 mb-2 first:mt-0 font-semibold tracking-tight text-foreground",
    "heading[level=3]": "mt-5 mb-1.5 first:mt-0 font-semibold text-foreground",
    "heading[level=4]": "mt-4 mb-1 first:mt-0 font-semibold text-foreground",
    paragraph: "mb-3 last:mb-0 text-foreground",
    listItem: "mb-1 last:mb-0",
    taskItem: "mb-1 last:mb-0",
    blockquote: "mb-3 border-l-2 border-border pl-4 text-muted-foreground",
    codeBlock: "mb-3 bg-muted rounded-lg px-4 py-3 text-foreground",
    blockMath: "mb-3",
    horizontalRule: "h-px bg-border my-6",
    bulletList: "mb-3 pl-6",
    orderedList: "mb-3 pl-6",
    table: "mb-3",
    tableHeader: "bg-muted/50 border border-border px-3 py-1.5 font-semibold text-left",
    tableCell: "border border-border px-3 py-1.5",
  },
  marks: {
    bold: "font-semibold",
    italic: "italic",
    code: `${INLINE_CODE_CLASS} px-1.5`,
    highlight: "bg-primary/25 rounded",
    strike: "line-through text-muted-foreground",
    link: "text-ring underline",
  },
};

/** The stream composer's classes: the paper's on its tighter 13/19 body. */
const STREAM_CLASSES: RichEditorClasses = {
  root: "bg-transparent text-foreground",
  caret: "bg-foreground",
  selection: "bg-primary/20",
  placeholder: "text-muted-foreground/55",
  selectedNode: "rounded-md ring-2 ring-ring/50",
  dropCursor: "bg-primary rounded-full",
  bulletMarker: "text-muted-foreground",
  orderedMarker: "text-muted-foreground",
  taskCheckbox:
    "size-4 mr-2 mt-1 rounded border border-border cursor-pointer transition duration-150 ease-out hover:border-foreground/40 hover:bg-foreground/5 checked:bg-primary checked:border-primary checked:hover:bg-primary/80",
  taskCheckmark: "text-primary-foreground",
  selectedCell: "bg-primary/15",
  tableGrip: "bg-border hover:bg-primary/70",
  tableResizeHandle: "bg-primary/70",
  tableDropIndicator: "bg-primary",
  nodes: {
    "heading[level=1]": "mt-4 mb-1.5 first:mt-0 font-semibold tracking-tight text-foreground",
    "heading[level=2]": "mt-4 mb-1.5 first:mt-0 font-semibold tracking-tight text-foreground",
    "heading[level=3]": "mt-3 mb-1 first:mt-0 font-semibold text-foreground",
    "heading[level=4]": "mt-2 mb-1 first:mt-0 font-semibold text-foreground",
    paragraph: "mb-2 last:mb-0 text-foreground",
    listItem: "mb-0.5 last:mb-0",
    taskItem: "mb-0.5 last:mb-0",
    blockquote: "mb-2 border-l-2 border-border pl-4 text-muted-foreground",
    codeBlock: "mb-2 bg-muted rounded-lg px-3 py-2 text-foreground",
    blockMath: "mb-2",
    horizontalRule: "h-px bg-border my-3",
    bulletList: "mb-2 pl-6",
    orderedList: "mb-2 pl-6",
    table: "mb-2",
    tableHeader: "bg-muted/50 border border-border px-3 py-1.5 font-semibold text-left",
    tableCell: "border border-border px-3 py-1.5",
  },
  marks: {
    bold: "font-semibold",
    italic: "italic",
    code: `${INLINE_CODE_CLASS} px-1`,
    highlight: "bg-primary/25 rounded",
    strike: "line-through text-muted-foreground",
    link: "text-ring underline",
  },
};

/** The block paper's left margin, where the `+` handle stands; hosts align their header rows to it. */
export const PAPER_MARGIN = SPACE[48];
/** The paper's column: a 720pt text measure between even margins; hosts center it. */
export const PAPER_COLUMN = 720 + 2 * PAPER_MARGIN;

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
  let at = session.resolve(pos) as ResolvedPos;
  // Between blocks (a leaf has no inside): the block after it.
  if (at.depth === 0) {
    const node = session.nodeAt(pos);
    return node ? [{ type: node.type ?? "", start: pos, end: pos + 1 }] : [];
  }
  const around: { type: string; start: number; end: number }[] = [];
  while (at.depth > 0) {
    around.push({ type: at.parent, start: at.start - 1, end: at.end });
    at = session.resolve(at.start - 1) as ResolvedPos;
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
  left: number;
  top: number;
}

/** Where the block starting at `start` ends (upstream `BlockEditorDemo`'s `blockEnd`). */
function blockEnd(session: ReturnType<typeof createRichEditor>, start: number): number {
  const node = session.nodeAt(start);
  if (!node || LEAF_BLOCKS.has(node.type ?? "")) return start + 1;
  return (session.resolve(start + 1) as ResolvedPos).end + 1;
}

/** Serialization waits this long after the last keystroke (matches `RESTYLE_AFTER` in `SourceEditor`). */
const EMIT_DEBOUNCE_MS = 120;

export function RichMarkdownEditor(props: RichMarkdownEditorProps) {
  let lastMarkdown = props.value ?? props.defaultValue ?? "";
  let suppressEmit = false;
  let emitTimer: ReturnType<typeof setTimeout> | undefined;
  let emitDirty = false;
  let loadedRevision = -1;
  let prevSourceMode = Boolean(props.sourceMode);
  let richRef: RichEditorRef | undefined;
  let sourceEditorRef: SourceEditorRef | undefined;
  let findInput: InputRef | undefined;
  let replaceInput: InputRef | undefined;
  let lastSlashKeyCount = 0;
  let mentionWasActive = false;
  let convertingMath = false;
  let disposed = false;

  const rev = signal(0);
  const contentHeight = signal<number | undefined>(undefined);
  // The `/` menu: open while the slash suggestion is active with matches; it floats in `bubbleMenu`.
  const slashOpen = signal(false);
  const slashItems = signal<readonly RichSlashItem[]>([]);
  const slashActiveIndex = signal(0);
  const slashNavSeq = signal(0);
  // The `@` mention picker: open while the mention suggestion is active; floats in `bubbleMenu`
  // when `renderMentionMenu` is provided so its anchor stays in the document scroll flow.
  const mentionOpen = signal(false);
  let latestMention: MentionTriggerState | null = null;
  // A range of text is selected: the format bar shows and the `+` handle goes.
  const rangeSelected = signal(false);
  const hoveredBlock = signal<HoveredBlock | null>(null);
  const tableMenu = signal<RichEditorTableMenu | null>(null);
  const findOpen = signal(false);
  const replaceOpen = signal(false);
  const findQuery = signal("");
  const replaceQuery = signal("");
  const searchSummary = signal<FindMatchSummary>({ count: 0 });
  // Where the pointer was at its last move over the editor: a menu row under a resting pointer is not hovered.
  let lastPointer = { x: -1, y: -1 };

  // Keyboard plugins for `Mod+Enter` submit and `Escape` cancel (only active when handlers exist).
  const submitPlugin = new RichEditorPlugin("xcpc-submit");
  submitPlugin.captureKeys(["Mod-Enter"], () => {
    flushPendingInline();
    flushEmit();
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
    if (untracked(findOpen)) {
      closeRichFind();
      return;
    }
    flushEmit();
    props.onCancel?.();
  });
  const syncCancelCapture = () => {
    cancelPlugin.capturing =
      Boolean(props.onCancel) || untracked(slashOpen) || mentionWasActive || untracked(findOpen);
  };
  syncCancelCapture();

  // What was loaded, as given and as the codec writes it back: while the document still writes
  // as it did when loaded, its text is the loaded one, byte for byte. Opening a file (or the
  // editor normalizing it) never rewrites it; only a real edit does, and undoing every edit
  // gives the original bytes back. A file that ends with a newline keeps it.
  let loaded = { text: lastMarkdown, canonical: "" };
  const currentMarkdown = () => {
    const md = richDocToMarkdown(session.getJSON());
    if (md === loaded.canonical) return loaded.text;
    return md && loaded.text.endsWith("\n") ? `${md}\n` : md;
  };

  function cancelPendingEmit() {
    if (emitTimer !== undefined) {
      clearTimeout(emitTimer);
      emitTimer = undefined;
    }
    emitDirty = false;
  }

  function flushEmit() {
    if (emitTimer !== undefined) {
      clearTimeout(emitTimer);
      emitTimer = undefined;
    }
    if (disposed || !emitDirty) return;
    emitDirty = false;
    const md = currentMarkdown();
    if (md !== lastMarkdown) {
      lastMarkdown = md;
      props.onChange?.(md);
    }
  }

  function scheduleEmit() {
    emitDirty = true;
    if (emitTimer !== undefined) clearTimeout(emitTimer);
    emitTimer = setTimeout(() => {
      emitTimer = undefined;
      flushEmit();
    }, EMIT_DEBOUNCE_MS);
  }

  // Enter on a selected formula opens it (the arrows only select it, see `MathNodeViews`).
  let mathSeq = 0;
  const mathEnterPlugin = new RichEditorPlugin("xcpc-math-enter");
  mathEnterPlugin.captureKeys(["Enter"], () => {
    const sel = session.selection;
    const pos = Math.min(sel.anchor ?? 0, sel.head ?? 0);
    mathEditRequest.set({ editor: session, pos, seq: ++mathSeq });
  });
  mathEnterPlugin.capturing = false;
  const syncMathEnterCapture = () => {
    const sel = session.selection;
    const type = sel.type === "node" ? session.nodeAt(Math.min(sel.anchor ?? 0, sel.head ?? 0))?.type : undefined;
    mathEnterPlugin.capturing = type === "inlineMath" || type === "blockMath";
  };

  const editorWidth = signal(0);
  const availableContentWidth = () => {
    const w = editorWidth();
    const pad = props.mode === "block" ? 2 * PAPER_MARGIN : 2 * SPACE[4];
    return w > pad + 48 ? Math.floor(w - pad) : 0;
  };

  const parseOpts = () => (props.enableTags ? { parseInlineTags: true } : undefined);
  const initialDoc = markdownToRichDoc(lastMarkdown, parseOpts());
  const submitExtension = defineExtension({
    name: "xcpcSubmit",
    priority: 1000,
    addProseMirrorPlugins: () => [submitPlugin],
  });
  const session = createRichEditor({
    extensions: [
      submitExtension,
      ...buildEditorExtensions({
        getResolveImageSrc: () => props.resolveImageSrc,
        getContentWidth: availableContentWidth,
        mode: props.mode,
        enableMention: props.enableMention,
      }),
    ],
    plugins: buildEditorPlugins({
      extraPlugins: [
        search({
          matchClass: "bg-amber-400/30",
          activeMatchClass: "bg-amber-400/65",
        }),
        cancelPlugin,
        mathEnterPlugin,
      ],
    }),
    doc: initialDoc,
    editable: !props.readOnly,
  });
  loaded.canonical = richDocToMarkdown(session.getJSON());

  /** Puts `md` into the rich session as the new loaded text (no change is emitted). */
  function loadRich(md: string) {
    cancelPendingEmit();
    pendingInlineMath = null;
    pendingInlineCode = null;
    suppressEmit = true;
    session.setContent(markdownToRichDoc(md, parseOpts()), "json");
    loadedRevision = session.revision;
    suppressEmit = false;
    loaded = { text: md, canonical: richDocToMarkdown(session.getJSON()) };
    rev.set(untracked(rev) + 1);
  }

  let lastSlashQuery: string | null = null;

  function closeSlash() {
    // `keyCount` runs on across activations (keys are captured only while the menu is open), so
    // it is never reset here: a reset replays the last activation's Enter on the next `/`.
    lastSlashQuery = null;
    if (untracked(slashOpen)) slashOpen.set(false);
  }

  function syncSlashSuggestion() {
    const st = session.suggestion(SLASH_SUGGESTION_KEY);
    if (!st || !st.active) {
      closeSlash();
      return;
    }

    const query = st.query ?? "";
    const catalog = slashItemsForScope(props.slashScope ?? "general");
    const items = filterSlashItems(catalog, query);
    const shouldOpen = items.length > 0;
    // Without matches the suggestion stops taking Enter and the arrows, so they edit the text again.
    if (st.open !== shouldOpen) {
      session.run(setSuggestionOpen(shouldOpen, SLASH_SUGGESTION_KEY));
    }

    // Each opening and each new query starts at the first item.
    if (query !== lastSlashQuery) {
      lastSlashQuery = query;
      slashActiveIndex.set(0);
    } else if (untracked(slashActiveIndex) >= items.length) {
      slashActiveIndex.set(Math.max(0, items.length - 1));
    }

    if (st.keyCount < lastSlashKeyCount) lastSlashKeyCount = 0;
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
            pickSlashItem(chosen);
            return;
          }
        }
      }
    }

    slashItems.set(items);
    if (untracked(slashOpen) !== shouldOpen) slashOpen.set(shouldOpen);
  }

  /** Runs a `/` item in place of the typed `/query` (upstream `pick`). */
  function pickSlashItem(item: RichSlashItem) {
    const range = session.suggestion(SLASH_SUGGESTION_KEY)?.range ?? null;
    closeSlash();
    executeSlashItem(session, item, {
      replaceRange: range,
      publishLanguage: props.publishLanguage,
      onInsertImage: props.onInsertImage,
    });
  }

  /** A range of text, or the whole document, outside code: the format bar's selection. */
  function syncRangeSelected() {
    const sel = session.selection;
    const range =
      session.isEditable &&
      (sel.type === "all" || (sel.type === "text" && sel.anchor !== sel.head)) &&
      !session.isActive("codeBlock");
    if (untracked(rangeSelected) !== range) rangeSelected.set(range);
  }

  function syncMentionSuggestion() {
    if (!props.enableMention || (!props.onMentionState && !props.renderMentionMenu)) return;
    const st = session.suggestion(MENTION_SUGGESTION_KEY);
    if (!st || !st.active) {
      if (mentionWasActive) {
        mentionWasActive = false;
        latestMention = null;
        if (untracked(mentionOpen)) mentionOpen.set(false);
        props.onMentionState?.(null);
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
    latestMention = state;
    if (!untracked(mentionOpen)) mentionOpen.set(true);
    props.onMentionState?.(state);
  }

  function syncSearchSummary() {
    if (disposed || !untracked(findOpen)) {
      const cur = untracked(searchSummary);
      if (cur.count !== 0 || cur.current !== undefined) searchSummary.set({ count: 0 });
      return;
    }
    const q = untracked(findQuery);
    if (!q) {
      searchSummary.set({ count: 0 });
      return;
    }
    const matches = session.getMatchHighlights();
    if (matches.length === 0) {
      searchSummary.set({ count: 0 });
      return;
    }
    const sel = session.selection;
    const from = Math.min(sel.anchor ?? 0, sel.head ?? 0);
    const to = Math.max(sel.anchor ?? 0, sel.head ?? 0);
    const idx = matches.findIndex((m) => m.from === from && m.to === to);
    searchSummary.set(idx >= 0 ? { count: matches.length, current: idx } : { count: matches.length });
  }

  function applyRichSearch(query: string, replace: string) {
    if (disposed) return;
    session.run(
      setSearchState({
        search: query,
        replace,
        caseSensitive: false,
      }),
    );
    syncSearchSummary();
  }

  function openRichFind(withReplace = false) {
    if (disposed) return;
    const sel = session.selection;
    if (sel.type === "text" && typeof sel.anchor === "number" && typeof sel.head === "number" && sel.anchor !== sel.head) {
      const from = Math.min(sel.anchor, sel.head);
      const to = Math.max(sel.anchor, sel.head);
      const picked = session.textBetween(from, to, "\n");
      if (picked && !picked.includes("\n") && picked.length <= 120) {
        findQuery.set(picked);
      }
    }
    findOpen.set(true);
    if (withReplace && !props.readOnly) replaceOpen.set(true);
    applyRichSearch(untracked(findQuery), untracked(replaceQuery));
    syncCancelCapture();
    queueMicrotask(() => (withReplace && !props.readOnly && untracked(findQuery) ? replaceInput : findInput)?.focus());
  }

  function closeRichFind(): boolean {
    if (!untracked(findOpen)) return false;
    findOpen.set(false);
    replaceOpen.set(false);
    applyRichSearch("", "");
    syncCancelCapture();
    richRef?.focus();
    session.focus();
    return true;
  }

  effect(() => {
    if (props.mode === "stream" || props.sourceMode || !(props.active?.() ?? true)) return;
    const bindings: Record<string, () => void> = { "mod+f": () => openRichFind(false) };
    if (!props.readOnly) bindings["mod+h"] = () => openRichFind(true);
    const unbind = keymap.bind(bindings, { when: "always" });
    cleanup(unbind);
  });

  function syncSuggestions() {
    syncSlashSuggestion();
    syncMentionSuggestion();
    syncRangeSelected();
    syncCancelCapture();
    syncMathEnterCapture();
    if (untracked(findOpen)) syncSearchSummary();
  }

  let pendingInlineMath: PendingInlineMath | null = null;
  let pendingInlineCode: PendingInlineCode | null = null;

  /** Flushes any in-progress pre-paired `$...$` / `$$...$$` or `` `...` `` before blur, submit, or mode switch. */
  function flushPendingInline(syncEmit = false): boolean {
    if (disposed || convertingMath || suppressEmit) return false;
    let applied = false;
    convertingMath = true;
    if (pendingInlineMath) {
      const pending = pendingInlineMath;
      pendingInlineMath = null;
      applied = applyPendingInlineMath(session, pending, { caretPlacement: "preserve" }) || applied;
    }
    if (pendingInlineCode) {
      const pending = pendingInlineCode;
      pendingInlineCode = null;
      applied = applyPendingInlineCode(session, pending, { keepCaretAfter: false }) || applied;
    }
    convertingMath = false;
    if (applied && syncEmit) {
      emitDirty = true;
      flushEmit();
    }
    return applied;
  }

  const offUpdate = session.on("update", () => {
    if (disposed) return;
    if (!convertingMath && !suppressEmit && !session.composing) {
      convertingMath = true;
      let converted = false;
      const prevMath = pendingInlineMath;
      const sel = session.selection;

      // Check overtyping the closing `$` inside `$foo|$` -> `$foo$|$` BEFORE `applyMathInputRules`,
      // so the pre-paired trailing `$` is consumed rather than left behind.
      if (
        prevMath &&
        prevMath.kind === "inline" &&
        sel.type === "text" &&
        sel.anchor === sel.head &&
        sel.anchor === prevMath.closePos
      ) {
        converted = applyPendingInlineMath(session, prevMath, {
          consumeExtraClosingDollar: true,
          caretPlacement: "after",
        });
      }

      if (!converted) {
        converted = applyMathInputRules(session) || (props.enableTags ? applyTagInputRules(session) : false);
      }

      if (!converted) {
        pendingInlineMath = detectPendingInlineMath(session);
        const prevCode = pendingInlineCode;
        const nextCode = detectPendingInlineCode(session);
        if (nextCode) {
          pendingInlineCode = nextCode;
        } else if (prevCode) {
          // Handle overtyping the closing backtick inside `` `foo|` `` -> `` `foo`|` ``.
          if (sel.type === "text" && sel.anchor === sel.head && sel.anchor === prevCode.closePos) {
            converted = applyPendingInlineCode(session, prevCode, {
              consumeExtraClosingBacktick: true,
              keepCaretAfter: true,
            });
          }
          pendingInlineCode = null;
        }
      } else {
        pendingInlineMath = null;
        pendingInlineCode = null;
      }
      convertingMath = false;
      if (converted) return;
    }
    // As upstream `BlockEditorDemo`: a change of the document moves the blocks, so the handle
    // goes until the pointer finds a block again.
    if (untracked(hoveredBlock) !== null) hoveredBlock.set(null);
    rev.set(untracked(rev) + 1);
    syncSuggestions();
    if (suppressEmit || session.revision === loadedRevision) return;
    scheduleEmit();
  });

  const offSelection = session.on("selectionUpdate", () => {
    if (disposed) return;
    if (pendingInlineMath && !convertingMath && !suppressEmit) {
      const sel = session.selection;
      const inside =
        sel.type === "text" &&
        typeof sel.anchor === "number" &&
        sel.anchor === sel.head &&
        (pendingInlineMath.kind === "block"
          ? sel.anchor >= pendingInlineMath.openPos + 2 && sel.anchor <= pendingInlineMath.closePos - 2
          : sel.anchor > pendingInlineMath.openPos && sel.anchor < pendingInlineMath.closePos);
      if (!inside) {
        const pending = pendingInlineMath;
        pendingInlineMath = null;
        const caretPos =
          sel.type === "text" && typeof sel.anchor === "number" && sel.anchor === sel.head
            ? sel.anchor
            : null;
        const caretPlacement =
          caretPos !== null &&
          (pending.kind === "block"
            ? caretPos > pending.closePos - 2 && caretPos <= pending.closePos
            : caretPos === pending.closePos)
            ? "after"
            : caretPos !== null && caretPos === pending.openPos
              ? "before"
              : "preserve";
        convertingMath = true;
        applyPendingInlineMath(session, pending, { caretPlacement });
        convertingMath = false;
      }
    }
    if (pendingInlineCode && !convertingMath && !suppressEmit) {
      const sel = session.selection;
      const inside =
        sel.type === "text" &&
        typeof sel.anchor === "number" &&
        sel.anchor === sel.head &&
        sel.anchor > pendingInlineCode.openPos &&
        sel.anchor < pendingInlineCode.closePos;
      if (!inside) {
        const pending = pendingInlineCode;
        pendingInlineCode = null;
        const steppedPastClose =
          sel.type === "text" && sel.anchor === sel.head && sel.anchor === pending.closePos;
        convertingMath = true;
        applyPendingInlineCode(session, pending, { keepCaretAfter: steppedPastClose });
        convertingMath = false;
      }
    }
    rev.set(untracked(rev) + 1);
    syncSuggestions();
  });

  const offBlur = session.on("blur", () => {
    flushPendingInline();
    flushEmit();
  });

  const offTransaction = session.on("transaction", () => {
    if (disposed) return;
    syncSuggestions();
  });

  // Sync `readOnly` and shortcut plugin capture flags reactively.
  effect(() => {
    if (disposed) return;
    session.setEditable(!props.readOnly);
    submitPlugin.capturing = Boolean(props.onSubmit) && !props.readOnly;
    syncCancelCapture();
  });

  // Sync controlled `props.value` when updated from outside (e.g. external file watcher / reset).
  effect(() => {
    if (disposed) return;
    const ext = props.value;
    if (ext === undefined || ext === lastMarkdown) return;
    lastMarkdown = ext;
    if (props.sourceMode) sourceEditorRef?.setValue(ext);
    else loadRich(ext);
  });

  // Atomic sync when toggling between rich mode and source mode.
  effect(() => {
    if (disposed) return;
    const nextSource = Boolean(props.sourceMode);
    if (nextSource === prevSourceMode) return;
    prevSourceMode = nextSource;
    if (nextSource) {
      // Rich -> Source: flush any pending pre-paired math/code before snapshotting markdown.
      if (untracked(findOpen)) {
        findOpen.set(false);
        replaceOpen.set(false);
        applyRichSearch("", "");
        syncCancelCapture();
      }
      flushPendingInline();
      closeSlash();
      hoveredBlock.set(null);
      tableMenu.set(null);
      if (mentionWasActive) {
        mentionWasActive = false;
        latestMention = null;
        if (untracked(mentionOpen)) mentionOpen.set(false);
        props.onMentionState?.(null);
      }
      flushEmit();
    } else {
      // Source -> Rich: the source's text is the loaded one.
      loadRich(lastMarkdown);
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
      return currentMarkdown();
    },
    setMarkdown(md: string) {
      cancelPendingEmit();
      lastMarkdown = md;
      if (disposed) return;
      if (props.sourceMode) sourceEditorRef?.setValue(md);
      else loadRich(md);
    },
    insertImage(src: string, alt = "") {
      if (disposed) return;
      if (props.sourceMode) {
        sourceEditorRef?.insert(`![${alt}](${src})`);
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
        sourceEditorRef?.insert(`$$\n${latex}\n$$`);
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
        sourceEditorRef?.insert(`\`\`\`${lang}\n\n\`\`\``);
        return;
      }
      // A block of its own at the caret: the paragraph there keeps its text.
      session.run(insertContent({ type: "codeBlock", attrs: { language: lang } }));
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
      // `@` opens its menu after a space or the start of a line: after other text, a space first.
      const at = session.selection.head ?? 0;
      const before = at > 0 ? session.textBetween(at - 1, at, "\n") : "";
      richRef?.insertText(before === "" || /\s/.test(before) || TRIGGER_PREFIXES.includes(before) ? "@" : " @");
    },
    isFocused() {
      if (disposed) return false;
      if (props.sourceMode) return sourceEditorRef?.isFocused() ?? false;
      return session.isFocused;
    },
    flush() {
      flushEmit();
    },
    session() {
      return disposed || props.sourceMode ? null : session;
    },
    closeFind() {
      if (props.sourceMode) return sourceEditorRef?.closeFind() ?? false;
      return closeRichFind();
    },
  };

  props.ref?.(handle);
  props.onRef?.(handle);

  cleanup(() => {
    flushEmit();
    disposed = true;
    offUpdate();
    offSelection();
    offBlur();
    offTransaction();
    submitPlugin.dispose();
    cancelPlugin.dispose();
    mathEnterPlugin.dispose();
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
    const buttonLeft = Math.max(SPACE[0], Math.round(topRect.origin.x - CONTROL.sm - SPACE[12]));
    return { pos: target.start, left: buttonLeft, top: buttonTop };
  }

  function applyHandle(next: HoveredBlock) {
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

  /** The pointer over the editor: the handle goes to the block under it (upstream `onMove` + `place`). */
  function handleMouseMove(e: MouseEvent) {
    lastPointer = e.pagePosition;
    if (disposed || props.mode !== "block" || props.readOnly) return;
    const pos = session.posAtPageCoords(e.pagePosition);
    if (pos === null) return;
    const next = computeHandleAtPos(pos);
    if (next) applyHandle(next);
  }

  /** `+`: a new block below (an item of the same list below an item), with the `/` menu open in it (upstream `addBelow`). */
  function addBelow(block: HoveredBlock) {
    const end = blockEnd(session, block.pos);
    const node = session.nodeAt(block.pos);
    const item = node !== null && HANDLE_ITEMS.has(node.type ?? "");
    const added: RichNodeJSON = item
      ? {
          type: node.type,
          attrs: node.type === "taskItem" ? { checked: false } : undefined,
          content: [{ type: "paragraph" }],
        }
      : { type: "paragraph" };
    // Past the item's and its paragraph's opening, or the paragraph's.
    session.run(
      chain([insertContentAt(end, added), setTextSelection(end + (item ? 2 : 1)), insertContent("/")]),
    );
    session.focus();
  }

  // The handle shows for the block under the pointer, unless a menu or the format bar is up.
  const handleShown = () =>
    hoveredBlock() !== null && !slashOpen() && !mentionOpen() && !rangeSelected() && tableMenu() === null;

  /** What floats by the caret or the selection: the `/` menu, `@` mention menu, else the format bar. */
  const bubble = () => {
    if (slashOpen()) {
      return (
        <SlashMenu
          caretX={rectToBounds(session.pageCoordsAtPos(session.suggestion(SLASH_SUGGESTION_KEY)?.range.from ?? 0))?.origin.x ?? 0}
          items={slashItems()}
          activeIndex={slashActiveIndex()}
          navSeq={slashNavSeq()}
          onHover={(i, at) => {
            // A pointer at rest under the menu as it opens is not the user's hand: only a move lights a row.
            if (at.x !== lastPointer.x || at.y !== lastPointer.y) slashActiveIndex.set(i);
          }}
          onSelect={(item) => pickSlashItem(item)}
        />
      );
    }
    if (mentionOpen() && props.renderMentionMenu && latestMention) {
      return props.renderMentionMenu(latestMention);
    }
    if (!rangeSelected()) return undefined;
    return <BubbleMenuBar session={session} revision={rev} />;
  };

  const richStyles = (): RichEditorStyles => {
    const isBlock = props.mode === "block";
    // The paper (`block`) reads at `READING`; the inline stream composer matches the 13/19 body
    // of the timeline cards it sits among.
    const bodyTypo = isBlock
      ? { fontFamily: SANS, ...READING.body }
      : { fontFamily: SANS, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body };
    const codeTypo = isBlock
      ? { fontFamily: MONO, ...READING.code }
      : { fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption };
    return {
      root: bodyTypo,
      placeholder: bodyTypo,
      bulletMarker: bodyTypo,
      orderedMarker: bodyTypo,
      content: isBlock
        ? {
            // Upstream `pl-16 pr-10 py-8`, on our scale and even on both sides: the left margin
            // holds the `+` with a 12pt gap to the text (see `computeHandleAtPos`). Block spacing
            // is in `RICH_CLASSES`.
            paddingLeft: PAPER_MARGIN,
            paddingRight: PAPER_MARGIN,
            paddingTop: SPACE[16],
            paddingBottom: SPACE[48],
          }
        : {
            paddingHorizontal: SPACE[4],
            paddingVertical: SPACE[4],
          },
      nodes: {
        paragraph: bodyTypo,
        blockquote: bodyTypo,
        tableHeader: bodyTypo,
        tableCell: bodyTypo,
        "heading[level=1]": { fontFamily: SANS, ...(isBlock ? READING.h1 : TYPE.title) },
        "heading[level=2]": { fontFamily: SANS, ...(isBlock ? READING.h2 : TYPE.strong) },
        "heading[level=3]": { fontFamily: SANS, ...(isBlock ? READING.h3 : TYPE.strong) },
        "heading[level=4]": { fontFamily: SANS, ...(isBlock ? READING.h4 : TYPE.body) },
        codeBlock: codeTypo,
      },
      marks: {
        // Inline code a step under the prose (its ink is in `INLINE_CODE_CLASS`).
        code: { fontFamily: MONO, fontSize: codeTypo.fontSize },
      },
    };
  };

  const streamDefaultMinHeight = CONTROL.lg + SPACE[12];

  const containerHeightStyle = () => {
    if (props.mode !== "stream") return { flex: 1 };
    const minH = props.minHeight ?? streamDefaultMinHeight;
    const maxH = props.maxHeight;
    const measured = contentHeight();
    if (measured === undefined) {
      return { minHeight: minH, overflow: "hidden" as const, ...(maxH !== undefined ? { maxHeight: maxH } : {}) };
    }
    const clamped = Math.max(minH, maxH !== undefined ? Math.min(measured + SPACE[12], maxH) : measured + SPACE[12]);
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
      onMouseLeave={() => hoveredBlock.set(null)}
    >
      <If
        when={!props.sourceMode}
        else={
          <SourceEditor
            active={props.active}
            defaultValue={lastMarkdown}
            placeholder={props.placeholder}
            readOnly={props.readOnly}
            autoFocus={props.autoFocus}
            compact={props.mode === "stream" ? { minRows: 3, maxRows: 16 } : undefined}
            onSubmit={props.onSubmit}
            onCancel={props.onCancel}
            onRef={(r) => {
              sourceEditorRef = r;
            }}
            onChange={(md) => {
              lastMarkdown = md;
              props.onChange?.(md);
            }}
          />
        }
      >
        <View
          style={{ flex: 1, minHeight: 0, width: "100%" }}
          onLayout={(e) => {
            const w = e.bounds.size.width;
            if (w > 0 && Math.abs(w - untracked(editorWidth)) > 1) editorWidth.set(w);
          }}
        >
          <If when={findOpen()}>
            <FindReplaceBar
              query={findQuery}
              replaceText={replaceQuery}
              replaceOpen={replaceOpen}
              result={searchSummary}
              readOnly={props.readOnly}
              onQueryChange={(v) => {
                findQuery.set(v);
                applyRichSearch(v, untracked(replaceQuery));
              }}
              onReplaceTextChange={(v) => {
                replaceQuery.set(v);
                applyRichSearch(untracked(findQuery), v);
              }}
              onToggleReplace={() => replaceOpen.set(!replaceOpen())}
              onFindPrev={() => {
                session.run(findPrev());
                syncSearchSummary();
              }}
              onFindNext={() => {
                session.run(findNext());
                syncSearchSummary();
              }}
              onReplace={() => {
                session.run(replaceNext());
                syncSearchSummary();
              }}
              onReplaceAll={() => {
                session.run(replaceAll());
                syncSearchSummary();
              }}
              onClose={closeRichFind}
              onFindInputRef={(r) => (findInput = r)}
              onReplaceInputRef={(r) => (replaceInput = r)}
            />
          </If>
          <RichEditor
          ref={(r) => {
            richRef = r;
          }}
          testID="rich-editor-host"
          editor={session}
          editable={!props.readOnly}
          placeholder={props.placeholder}
          autoFocus={props.autoFocus}
          classes={props.mode === "block" ? RICH_CLASSES : STREAM_CLASSES}
          styles={richStyles()}
          style={{ flex: 1, width: "100%" }}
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
          bubbleMenu={bubble()}
          bubbleMenuPlacement={slashOpen() || mentionOpen() ? "bottom" : "top"}
          bubbleMenuOffset={SPACE[6]}
          onTableMenu={(e) => {
            if (!props.readOnly) tableMenu.set(e);
          }}
          contentLayer={
            props.mode === "block" && !props.readOnly ? (
              // Always mounted, shown by opacity: a view re-mounted into `contentLayer` after
              // unmounting is not painted until a later style change (NSH 0.7.1), so the handle
              // never goes through `<If>`.
              <View
                testID="block-insert-plus"
                onPress={() => {
                  const b = untracked(hoveredBlock);
                  if (b) addBelow(b);
                }}
                tooltip={tip(t("editor.insertBlock"))}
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
                  opacity: handleShown() ? 1 : 0,
                  pointerEvents: handleShown() ? "auto" : "none",
                  ...hoverHighlightTransition(),
                }}
              >
                <Icon name="plus" size="sm" tone="muted-foreground" />
              </View>
            ) : undefined
          }
          />
        </View>

      </If>
      <If when={tableMenu() !== null}>
        <TableMenu
          menu={tableMenu()!}
          session={session}
          onClose={() => tableMenu.set(null)}
        />
      </If>
    </View>
  );
}

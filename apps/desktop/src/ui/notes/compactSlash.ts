// Compact-editor slash command controller for `NoteComposer`: reuses `SlashPopover`'s
// command catalog & matching rules so the inline timeline composer gets `/` commands
// without modifying `MarkdownEditor.tsx`.

import { signal, untracked, type Bounds } from "nsh";
import type { EditorPosition, EditorRange, EditorRef } from "nsh/base";
import {
  matchSlashTrigger,
  matchesSlashCommand,
  SLASH_COMMANDS,
  slashSnippetFor,
  type SlashCommand,
} from "../studio/SlashPopover";

export interface CompactSlashState {
  line: number;
  startColumn: number;
  endColumn: number;
  query: string;
  items: readonly SlashCommand[];
}

export function createCompactSlash(opts: {
  getEditor: () => EditorRef | undefined;
  getText: () => string;
  onInsertImage: () => void | Promise<void>;
}) {
  const state = signal<CompactSlashState | undefined>(undefined);
  const anchor = signal<Bounds | undefined>(undefined);
  const activeIndex = signal(0);
  const navSeq = signal(0);
  let anchorSeq = 0;
  let dismissed: { line: number; startColumn: number } | undefined;

  function close(dismissCurrent = false) {
    if (dismissCurrent) {
      const cur = untracked(state);
      if (cur) dismissed = { line: cur.line, startColumn: cur.startColumn };
    }
    anchorSeq++;
    if (untracked(state)) state.set(undefined);
    if (untracked(anchor)) anchor.set(undefined);
    activeIndex.set(0);
  }

  function syncFromEditor(nextText: string) {
    const ed = opts.getEditor();
    if (!ed) {
      close();
      return;
    }
    const seq = ++anchorSeq;
    void ed.selections().then((sels) => {
      if (seq !== anchorSeq) return;
      const head = sels[sels.length - 1]?.head;
      if (!head) {
        close();
        return;
      }
      const lines = nextText.split("\n");
      const lineStr = lines[head.line] ?? "";
      const matched = matchSlashTrigger(lineStr, head.column);
      if (!matched) {
        dismissed = undefined;
        close();
        return;
      }
      if (dismissed && dismissed.line === head.line && dismissed.startColumn === matched.startColumn) {
        return;
      }
      dismissed = undefined;
      const items = SLASH_COMMANDS.filter((cmd) => matchesSlashCommand(cmd, matched.query));
      if (items.length === 0) {
        close();
        return;
      }
      const prev = untracked(state);
      const queryChanged =
        !prev || prev.query !== matched.query || prev.line !== head.line || prev.startColumn !== matched.startColumn;
      state.set({
        line: head.line,
        startColumn: matched.startColumn,
        endColumn: matched.endColumn,
        query: matched.query,
        items,
      });
      if (queryChanged) {
        activeIndex.set(0);
        navSeq.set(untracked(navSeq) + 1);
      } else if (untracked(activeIndex) >= items.length) {
        activeIndex.set(Math.max(0, items.length - 1));
      }
      void ed.caretBounds().then((cb) => {
        if (seq !== anchorSeq || !cb || !untracked(state)) return;
        anchor.set(cb.pageBounds);
      });
    });
  }

  function accept(cmd: SlashCommand) {
    const st = untracked(state);
    const ed = opts.getEditor();
    close();
    if (!st || !ed) return;

    const lines = opts.getText().split("\n");
    const lineStr = lines[st.line] ?? "";
    const slashRange: EditorRange = {
      start: { line: st.line, column: st.startColumn },
      end: { line: st.line, column: st.endColumn },
    };

    if (cmd.kind === "image") {
      ed.edit([{ range: slashRange, text: "" }]);
      const pos: EditorPosition = { line: st.line, column: st.startColumn };
      ed.setSelections([{ anchor: pos, head: pos }]);
      void opts.onInsertImage();
      return;
    }

    const snippet = slashSnippetFor(cmd);
    const template = snippet?.template ?? "";
    const isMultiLine = template.includes("\n");
    const beforeSlash = lineStr.slice(0, st.startColumn);
    const afterSlash = lineStr.slice(st.endColumn);
    const onlyWhitespaceBefore = beforeSlash.trim() === "";
    const onlyWhitespaceAfter = afterSlash.trim() === "";

    let range: EditorRange = slashRange;
    let insertText = template;
    let baseLine = st.line;
    let baseCol = st.startColumn;

    if (isMultiLine && onlyWhitespaceBefore && onlyWhitespaceAfter) {
      range = { start: { line: st.line, column: 0 }, end: { line: st.line, column: lineStr.length } };
      baseLine = st.line;
      baseCol = 0;
    } else if (isMultiLine && !onlyWhitespaceBefore) {
      insertText = `\n\n${template}`;
      baseLine = st.line + 2;
      baseCol = 0;
    }

    ed.edit([{ range, text: insertText }]);
    if (snippet?.caret) {
      const pos: EditorPosition = {
        line: baseLine + snippet.caret.line,
        column: snippet.caret.line === 0 ? baseCol + snippet.caret.column : snippet.caret.column,
      };
      ed.setSelections([{ anchor: pos, head: pos }]);
    }
    ed.focus();
  }

  function acceptSelected() {
    const st = untracked(state);
    if (!st || st.items.length === 0) return;
    const idx = Math.min(Math.max(0, untracked(activeIndex)), st.items.length - 1);
    accept(st.items[idx]);
  }

  function updateQuery(nextQuery: string) {
    const st = untracked(state);
    const ed = opts.getEditor();
    if (!st || !ed) return;
    const items = SLASH_COMMANDS.filter((cmd) => matchesSlashCommand(cmd, nextQuery));
    const slashRange: EditorRange = {
      start: { line: st.line, column: st.startColumn },
      end: { line: st.line, column: st.endColumn },
    };
    const nextToken = `/${nextQuery}`;
    ed.edit([{ range: slashRange, text: nextToken }]);
    state.set({
      ...st,
      endColumn: st.startColumn + nextToken.length,
      query: nextQuery,
      items,
    });
    activeIndex.set(0);
    navSeq.set(untracked(navSeq) + 1);
  }

  function emptyBackspace() {
    const st = untracked(state);
    const ed = opts.getEditor();
    close(true);
    if (!st || !ed) return;
    ed.edit([
      {
        range: {
          start: { line: st.line, column: st.startColumn },
          end: { line: st.line, column: st.endColumn },
        },
        text: "",
      },
    ]);
    const pos: EditorPosition = { line: st.line, column: st.startColumn };
    ed.setSelections([{ anchor: pos, head: pos }]);
    ed.focus();
  }

  function leadingSpace() {
    const st = untracked(state);
    const ed = opts.getEditor();
    close(true);
    if (!st || !ed) return;
    const pos: EditorPosition = { line: st.line, column: st.endColumn };
    ed.edit([{ range: { start: pos, end: pos }, text: " " }]);
    const nextPos: EditorPosition = { line: st.line, column: st.endColumn + 1 };
    ed.setSelections([{ anchor: nextPos, head: nextPos }]);
    ed.focus();
  }

  function cancel() {
    close(true);
    opts.getEditor()?.focus();
  }

  return {
    state,
    anchor,
    activeIndex,
    navSeq,
    syncFromEditor,
    accept,
    acceptSelected,
    updateQuery,
    emptyBackspace,
    leadingSpace,
    cancel,
    close,
  };
}

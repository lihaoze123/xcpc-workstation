// The Markdown source editor (Phase 10.6): NSH's `<Editor>` as a plain code editor, the source
// mode of every `<RichMarkdownEditor>` (笔记, 出题工作室, 代码模板). Ink first: prose and heading
// text in the foreground (headings semibold), the characters that only mark structure up
// (`##`, `**`, `$`, backticks, fences, list and quote markers, a link's destination) in the muted
// gray, and a fenced block's code in NSH's own syntax colors. The structure comes from the Core's
// pulldown-cmark spans (`Preview.markdownSpans`), so what reads as math here typesets as math.
// Line numbers, soft wrap, no folding, no current-line fill; `Mod+F` opens find and replace.

import { cleanup, effect, keymap, signal, Text, untracked, View, type InputRef } from "nsh";
import {
  Editor,
  Input,
  type EditorDecoration,
  type EditorRef,
  type EditorSearch,
  type EditorSearchResult,
  type EditorToken,
} from "nsh/base";
import { Preview, type MarkdownSpanJs } from "xcpc-workstation/native";
import { t } from "../i18n";
import { Btn, IconBtn, tip } from "../kit";
import { editorFontSize, editorLigatures, editorLineHeight, editorMono } from "../theme";
import { CONTROL, FONT_SIZE, SPACE } from "../tokens";

/** Imperative handle of a `<SourceEditor>`. */
export interface SourceEditorRef {
  focus(): void;
  blur(): void;
  /** Replaces the whole text (an edit undo takes back). */
  setValue(text: string): void;
  /** Inserts `text` at the caret. */
  insert(text: string): void;
  isFocused(): boolean;
  /** Closes the find bar: whether it was open. */
  closeFind(): boolean;
}

export interface SourceEditorProps {
  defaultValue: string;
  onChange: (text: string) => void;
  readOnly?: boolean;
  placeholder?: string;
  autoFocus?: boolean;
  /** Whether this editor is the one in view: only then does `Mod+F` open its find bar. */
  active?: () => boolean;
  /** A composer that grows with its text (the timeline): no gutter, from `minRows` to `maxRows`. */
  compact?: { minRows: number; maxRows: number };
  onSubmit?: () => void;
  onCancel?: () => void;
  onRef?: (ref: SourceEditorRef) => void;
}

const TOKENS: Partial<Record<string, EditorToken>> = {
  codeKeyword: "keyword",
  codeString: "string",
  codeComment: "comment",
  codeNumber: "number",
};

const CLASSES: Partial<Record<string, string>> = {
  heading: "font-semibold",
  strong: "font-semibold",
  emphasis: "italic",
  strikethrough: "line-through",
  markup: "text-muted-foreground",
  url: "text-muted-foreground",
};

/** The source's decorations, drawn in span order (later over earlier, as the Core emits them). */
function decorationsOf(spans: readonly MarkdownSpanJs[]): EditorDecoration[] {
  const out: EditorDecoration[] = [];
  for (const s of spans) {
    const token = TOKENS[s.kind];
    const cls = CLASSES[s.kind];
    if (!token && !cls) continue;
    out.push({
      range: { start: { line: s.startLine, column: s.startColumn }, end: { line: s.endLine, column: s.endColumn } },
      ...(token ? { token } : {}),
      ...(cls ? { class: cls } : {}),
    });
  }
  return out;
}

/** Restyling waits this long after the last keystroke (one parse per pause, not per key). */
const RESTYLE_AFTER = 120;

export function SourceEditor(props: SourceEditorProps) {
  let editor: EditorRef | undefined;
  let findInput: InputRef | undefined;
  let text = props.defaultValue;
  let restyleTimer: ReturnType<typeof setTimeout> | undefined;

  const decorations = signal<EditorDecoration[]>(decorationsOf(Preview.markdownSpans(text)));
  const focused = signal(false);
  const findOpen = signal(false);
  const replaceOpen = signal(false);
  const findQuery = signal("");
  const replaceQuery = signal("");
  const searchResult = signal<EditorSearchResult>({ count: 0 });

  const restyle = () => decorations.set(decorationsOf(Preview.markdownSpans(text)));
  cleanup(() => {
    if (restyleTimer !== undefined) clearTimeout(restyleTimer);
  });

  const search = (): EditorSearch | null =>
    findOpen() && findQuery() ? { query: findQuery(), caseSensitive: false } : null;

  function openFind() {
    void editor?.selectedText().then((sel) => {
      if (sel && !sel.includes("\n") && sel.length <= 120) findQuery.set(sel);
    });
    findOpen.set(true);
    queueMicrotask(() => findInput?.focus());
  }

  function closeFind(): boolean {
    if (!untracked(findOpen)) return false;
    findOpen.set(false);
    replaceOpen.set(false);
    editor?.focus();
    return true;
  }

  effect(() => {
    if (props.compact || !(props.active?.() ?? true)) return;
    const unbind = keymap.bind({ "mod+f": () => openFind() }, { when: "always" });
    cleanup(unbind);
  });

  // A composer's submit (`Mod+Enter`, over the editor's insert-line-below) and cancel (`Escape`).
  effect(() => {
    if (!focused()) return;
    const table: Record<string, () => void> = {};
    if (props.onSubmit) table["mod+enter"] = () => props.onSubmit?.();
    if (props.onCancel) table.escape = () => props.onCancel?.();
    if (Object.keys(table).length === 0) return;
    const unbind = keymap.bind(table, { when: "always", overFocused: true });
    cleanup(unbind);
  });

  props.onRef?.({
    focus: () => editor?.focus(),
    blur: () => editor?.blur(),
    setValue: (next) => {
      text = next;
      editor?.setValue(next);
      restyle();
    },
    insert: (s) => editor?.insert(s),
    isFocused: () => untracked(focused),
    closeFind,
  });

  const matchLabel = () => {
    if (!findQuery()) return "";
    const r = searchResult();
    if (r.count === 0) return t("editor.find.noMatch");
    return r.current != null ? `${r.current + 1} / ${r.count}` : t("editor.find.matchCount", { count: r.count });
  };

  const inputClass =
    "flex-1 h-7 px-2 rounded-md border border-border bg-card text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring transition-colors";

  return (
    <View style={props.compact ? undefined : { flex: 1, minHeight: 0 }}>
      <If when={findOpen()}>
        <View
          testID="find-bar"
          class="border-b border-border"
          style={{ paddingHorizontal: SPACE[12], paddingVertical: SPACE[6], gap: SPACE[6] }}
        >
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
            <If when={!props.readOnly}>
              <IconBtn
                icon={replaceOpen() ? "chevronDown" : "chevronRight"}
                size="sm"
                tooltip={tip(replaceOpen() ? t("editor.find.collapseReplace") : t("editor.find.expandReplace"))}
                onPress={() => replaceOpen.set(!replaceOpen())}
              />
            </If>
            <Input
              ref={(r) => (findInput = r)}
              value={findQuery()}
              placeholder={t("editor.find.placeholder")}
              autoCapitalize="none"
              autoCorrect={false}
              submitBehavior="submit"
              onChange={(e) => findQuery.set(e.value)}
              onSubmit={() => editor?.run("findNext")}
              onKeyPress={(e) => {
                if (e.key === "Escape") closeFind();
              }}
              class={inputClass}
              style={{ fontSize: FONT_SIZE.caption }}
            />
            <Text
              style={{ minWidth: 46, textAlign: "right", fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
              class={findQuery() && searchResult().count === 0 ? "text-destructive" : "text-muted-foreground"}
            >
              {matchLabel()}
            </Text>
            <IconBtn
              icon="chevronLeft"
              size="sm"
              disabled={searchResult().count === 0}
              tooltip={tip(t("editor.find.prevMatch"))}
              onPress={() => editor?.run("findPrevious")}
            />
            <IconBtn
              icon="chevronRight"
              size="sm"
              disabled={searchResult().count === 0}
              tooltip={tip(t("editor.find.nextMatch"))}
              onPress={() => editor?.run("findNext")}
            />
            <IconBtn icon="x" size="sm" tooltip={tip(t("common.close"), "escape")} onPress={closeFind} />
          </View>
          <If when={replaceOpen() && !props.readOnly}>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], paddingLeft: CONTROL.sm + SPACE[6] }}>
              <Input
                value={replaceQuery()}
                placeholder={t("editor.find.replacePlaceholder")}
                autoCapitalize="none"
                autoCorrect={false}
                submitBehavior="submit"
                onChange={(e) => replaceQuery.set(e.value)}
                onSubmit={() => editor?.replace(replaceQuery())}
                onKeyPress={(e) => {
                  if (e.key === "Escape") closeFind();
                }}
                class={inputClass}
                style={{ fontSize: FONT_SIZE.caption }}
              />
              <Btn
                label={t("editor.find.replace")}
                size="sm"
                disabled={searchResult().count === 0}
                onPress={() => editor?.replace(replaceQuery())}
              />
              <Btn
                label={t("editor.find.replaceAll")}
                size="sm"
                disabled={searchResult().count === 0}
                onPress={() => void editor?.replaceAll(replaceQuery())}
              />
            </View>
          </If>
        </View>
      </If>
      <Editor
        ref={(r) => {
          editor = r;
        }}
        testID="source-editor"
        style={props.compact ? undefined : { flex: 1 }}
        minRows={props.compact?.minRows}
        maxRows={props.compact?.maxRows}
        defaultValue={props.defaultValue}
        placeholder={props.placeholder}
        autoFocus={props.autoFocus}
        readOnly={props.readOnly}
        language="markdown"
        highlighting={false}
        lineNumbers={!props.compact}
        softWrap
        folding={false}
        activeLine={false}
        indentGuides={false}
        tabSize={2}
        hardTabs={false}
        fontFamily={editorLigatures() || editorMono() === "monospace" ? editorMono() : `'JetBrains Mono NL', ${editorMono()}`}
        fontSize={editorFontSize()}
        lineHeight={Math.round(editorFontSize() * editorLineHeight())}
        scrollBeyondLastLine={props.compact ? false : 120}
        search={search()}
        decorations={decorations()}
        class="bg-transparent"
        classes={{
          gutter: "pl-4",
          content: props.compact ? "px-0 py-0" : "px-6 pt-4",
          lineNumber: "text-muted-foreground/60",
          activeLineNumber: "text-foreground",
          caret: "bg-foreground",
          selection: "bg-primary/20",
          placeholder: "text-muted-foreground/55",
        }}
        styles={{
          lineNumber: { fontVariant: ["tabular-nums"] },
          activeLineNumber: { fontVariant: ["tabular-nums"] },
        }}
        onFocus={() => focused.set(true)}
        onBlur={() => focused.set(false)}
        onSearchChange={(e) => searchResult.set(e.result)}
        onFindWithSelection={(e) => {
          if (e.query) findQuery.set(e.query);
          openFind();
        }}
        onChange={(e) => {
          text = e.value;
          if (restyleTimer !== undefined) clearTimeout(restyleTimer);
          restyleTimer = setTimeout(() => {
            restyleTimer = undefined;
            restyle();
          }, RESTYLE_AFTER);
          props.onChange(e.value);
        }}
      />
    </View>
  );
}

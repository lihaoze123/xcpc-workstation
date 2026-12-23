// Math node views (`inlineMath` and `blockMath`) rendered via NSH `<TextView>` native KaTeX.
// - `inlineMath`: stays rendered inline; clicking or selecting opens a compact floating TeX
//   input popover with live KaTeX preview (Enter commits, Esc cancels).
// - `blockMath`: stays rendered as a centered display block; clicking or selecting expands
//   in-place into a 2-layer editor (monospace TeX input above + live KaTeX preview below),
//   collapsing on blur or `Mod+Enter`.

import {
  cleanup,
  colorScheme,
  effect,
  keymap,
  Overlay,
  signal,
  Text,
  untracked,
  View,
  type Bounds,
  type InputRef,
} from "nsh";
import { Input, TextView, type RichNodeViewProps } from "nsh/base";
import { t } from "../i18n";
import { MONO, popoverShadow } from "../theme";
import {
  anchorOrigin,
  colorTransition,
  CONTROL,
  FONT_SIZE,
  LINE_HEIGHT,
  overlayTransform,
  overlayTransition,
  RADIUS,
  SPACE,
  type AnchorPlacement,
} from "../tokens";
import { rectToBounds } from "./types";

const INLINE_MATH_CLASSES = {
  root: "text-foreground m-0 p-0",
  paragraph: "m-0 p-0",
};

const INLINE_MATH_STYLES = {};

const BLOCK_MATH_CLASSES = {
  root: "text-foreground m-0 p-0",
  paragraph: "m-0 p-0",
};

const BLOCK_MATH_STYLES = {
  root: { alignItems: "center" as const },
};

/**
 * Thin wrapper around NSH `<TextView>` for KaTeX math inside `<RichEditor>` node views.
 * Works around two NSH 0.8.1 GTK4 defects:
 * 1. Mounting a `<TextView>` while an ancestor is `display: "none"` emits `Frame { w: 0, h: 0 }`
 *    for the inner math `<Canvas>` and never re-emits it when shown. Detecting a `0 -> >0` layout
 *    transition remounts `<TextView>` once at its real visible size.
 * 2. `mark_view_painted` stops at `Kind::Text`, so light/dark theme switches do not repaint
 *    `currentColor` math canvases unless `<TextView>` remounts with `colorScheme()`.
 */
function MathTextView(props: {
  markdown: string;
  classes: { root: string; paragraph: string };
  styles: Record<string, unknown>;
}) {
  const remountGen = signal(0);
  let sawFirstLayout = false;
  let needsRemountOnShow = false;
  let rafId: number | undefined = requestAnimationFrame(() => {
    rafId = undefined;
    if (!sawFirstLayout) needsRemountOnShow = true;
  });
  cleanup(() => {
    if (rafId !== undefined) cancelAnimationFrame(rafId);
  });
  const renderKey = () => `${colorScheme()}:${remountGen()}`;

  return (
    <View
      onLayout={(e) => {
        const w = e.bounds.size.width;
        const h = e.bounds.size.height;
        if (w <= 0 || h <= 0) {
          needsRemountOnShow = true;
          return;
        }
        sawFirstLayout = true;
        if (needsRemountOnShow) {
          needsRemountOnShow = false;
          remountGen.update((n) => n + 1);
        }
      }}
    >
      <Each of={[renderKey()]} key={(k: string) => k}>
        {() => (
          <TextView
            markdown={props.markdown}
            options={{ math: true, html: false, links: false, images: false }}
            classes={props.classes}
            styles={props.styles}
          />
        )}
      </Each>
    </View>
  );
}

function readNodeLatex(props: RichNodeViewProps): string {
  const raw = props.node.attrs?.latex;
  return typeof raw === "string" ? raw : "";
}

function resolveNodeAnchor(props: RichNodeViewProps): Bounds | null {
  const pos = props.getPos();
  if (pos === null || pos === undefined) return null;
  try {
    return (
      rectToBounds(props.editor.pageNodeRect(pos)) ??
      rectToBounds(props.editor.pageCoordsAtPos(pos))
    );
  } catch {
    return null;
  }
}

/** Enter on a selected formula: the editor asks the formula at `pos` to open (`RichMarkdownEditor`). */
export const mathEditRequest = signal<{ editor: RichNodeViewProps["editor"]; pos: number; seq: number } | null>(null);

/** Inline math atom node view (`$...$`). */
export function InlineMathNodeView(props: RichNodeViewProps) {
  const editing = signal(false);
  const draft = signal(readNodeLatex(props));
  const anchor = signal<Bounds | null>(null);
  const shown = signal(false);
  const placement = signal<AnchorPlacement>("bottom");
  let inputRef: InputRef | undefined;
  let openRaf: number | undefined;
  let focusRaf: number | undefined;
  let suppressSelectedReopen = false;

  function openEditor() {
    if (!props.editor.isEditable) return;
    draft.set(readNodeLatex(props));
    const b = resolveNodeAnchor(props);
    if (!b) return;
    anchor.set(b);
    editing.set(true);
    shown.set(false);
    if (openRaf !== undefined) cancelAnimationFrame(openRaf);
    if (focusRaf !== undefined) cancelAnimationFrame(focusRaf);
    openRaf = requestAnimationFrame(() => {
      openRaf = undefined;
      shown.set(true);
    });
    focusRaf = requestAnimationFrame(() => {
      focusRaf = undefined;
      inputRef?.focus();
    });
  }

  function closeEditor(refocus = true) {
    if (openRaf !== undefined) {
      cancelAnimationFrame(openRaf);
      openRaf = undefined;
    }
    if (focusRaf !== undefined) {
      cancelAnimationFrame(focusRaf);
      focusRaf = undefined;
    }
    suppressSelectedReopen = true;
    editing.set(false);
    shown.set(false);
    if (refocus) props.editor.focus();
  }

  function commit() {
    const next = untracked(draft).trim();
    if (next.length === 0) {
      closeEditor(false);
      props.deleteNode();
      props.editor.focus();
      return;
    }
    if (next !== readNodeLatex(props)) {
      props.updateAttributes({ latex: next });
    }
    closeEditor(true);
  }

  function cancel() {
    const existing = readNodeLatex(props).trim();
    draft.set(existing);
    if (!existing) {
      closeEditor(false);
      props.deleteNode();
      props.editor.focus();
      return;
    }
    closeEditor(true);
  }

  // Selected (the arrows reach it), it only shows as selected; a click or Enter opens it. A new,
  // empty one opens at once.
  effect(() => {
    const sel = props.selected;
    if (sel) {
      if (!untracked(editing) && !suppressSelectedReopen && props.editor.isEditable && !readNodeLatex(props).trim()) {
        untracked(() => openEditor());
      }
    } else {
      suppressSelectedReopen = false;
      if (untracked(editing)) {
        untracked(() => closeEditor(false));
      }
    }
  });

  effect(() => {
    const req = mathEditRequest();
    if (req && req.editor === props.editor && req.pos === props.getPos() && !untracked(editing)) {
      untracked(() => openEditor());
    }
  });

  cleanup(() => {
    if (openRaf !== undefined) cancelAnimationFrame(openRaf);
    if (focusRaf !== undefined) cancelAnimationFrame(focusRaf);
  });

  const latex = () => readNodeLatex(props);
  const previewLatex = () => {
    const v = draft().trim();
    return v ? `$${v}$` : "";
  };

  return (
    <View
      testID="rich-inline-math"
      onPress={() => openEditor()}
      class={
        props.selected || editing()
          ? "bg-accent/80 border border-ring/60"
          : "hover:bg-accent/50 border border-transparent"
      }
      style={{
        flexDirection: "row",
        alignItems: "center",
        // Sits in the line like text: a hairline of room for the selected outline, no gap of its own.
        paddingHorizontal: SPACE[2],
        borderRadius: RADIUS.xs,
        ...colorTransition(),
      }}
    >
      <If
        when={latex().trim().length > 0}
        else={
          <Text
            style={{
              fontSize: FONT_SIZE.caption,
              lineHeight: LINE_HEIGHT.caption,
              fontFamily: MONO,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
            class="text-muted-foreground"
          >
            {t("editor.math.inlineLabel")}
          </Text>
        }
      >
        <MathTextView
          markdown={`$${latex()}$`}
          classes={INLINE_MATH_CLASSES}
          styles={INLINE_MATH_STYLES}
        />
      </If>

      <If when={editing() && anchor() !== null}>
        <Overlay
          anchor={anchor()!}
          placement="bottom"
          align="start"
          offset={6}
          margin={10}
          onPosition={(e) => placement.set(e.placement)}
          onPressOutside={() => commit()}
          onCancel={() => cancel()}
        >
          <View
            testID="inline-math-popover"
            class="bg-popover border border-border"
            style={{
              width: 280,
              borderRadius: RADIUS.lg,
              padding: SPACE[6],
              gap: SPACE[6],
              boxShadow: popoverShadow(),
              transformOrigin: anchorOrigin(placement(), "start"),
              opacity: shown() ? 1 : 0,
              transform: overlayTransform(shown()),
              ...overlayTransition(shown()),
            }}
          >
            <View
              class="bg-muted/45 border border-border/70"
              style={{
                flexDirection: "row",
                alignItems: "center",
                borderRadius: RADIUS.md,
                paddingLeft: SPACE[8],
                paddingRight: SPACE[8],
                height: CONTROL.md,
                gap: SPACE[4],
              }}
            >
              <Text
                style={{
                  fontSize: FONT_SIZE.caption,
                  fontFamily: MONO,
                }}
                class="text-muted-foreground/70"
              >
                $
              </Text>
              <Input
                ref={(r) => {
                  inputRef = r;
                }}
                testID="inline-math-input"
                value={draft()}
                placeholder={t("editor.math.inlinePlaceholder")}
                autoCapitalize="none"
                autoCorrect={false}
                submitBehavior="submit"
                onChange={(e) => draft.set(e.value)}
                onSubmit={() => commit()}
                onKeyPress={(e) => {
                  if (e.key === "Escape") cancel();
                  else if (e.key === "Backspace" && untracked(draft).length === 0) cancel();
                }}
                class="flex-1 bg-transparent text-foreground placeholder:text-muted-foreground/55"
                style={{
                  borderWidth: 0,
                  fontSize: FONT_SIZE.caption,
                  fontFamily: MONO,
                  paddingLeft: SPACE[2],
                  paddingRight: SPACE[2],
                }}
              />
              <Text
                style={{
                  fontSize: FONT_SIZE.caption,
                  fontFamily: MONO,
                }}
                class="text-muted-foreground/70"
              >
                $
              </Text>
            </View>

            <If when={previewLatex().length > 0}>
              <View
                style={{
                  paddingHorizontal: SPACE[8],
                  paddingVertical: SPACE[4],
                  justifyContent: "center",
                  alignItems: "center",
                }}
              >
                <TextView
                  markdown={previewLatex()}
                  options={{ math: true, html: false, links: false, images: false }}
                  classes={INLINE_MATH_CLASSES}
                  styles={INLINE_MATH_STYLES}
                />
              </View>
            </If>
          </View>
        </Overlay>
      </If>
    </View>
  );
}

/** Block math atom node view (`$$...$$`). */
export function BlockMathNodeView(props: RichNodeViewProps) {
  const editing = signal(false);
  const draft = signal(readNodeLatex(props));
  let inputRef: InputRef | undefined;
  let focusRaf: number | undefined;
  let blurTimer: ReturnType<typeof setTimeout> | undefined;
  let suppressSelectedReopen = false;

  function openEditor() {
    if (!props.editor.isEditable) return;
    if (blurTimer !== undefined) {
      clearTimeout(blurTimer);
      blurTimer = undefined;
    }
    draft.set(readNodeLatex(props));
    editing.set(true);
    if (focusRaf !== undefined) cancelAnimationFrame(focusRaf);
    focusRaf = requestAnimationFrame(() => {
      focusRaf = undefined;
      inputRef?.focus();
    });
  }

  function commit(refocus = true) {
    if (blurTimer !== undefined) {
      clearTimeout(blurTimer);
      blurTimer = undefined;
    }
    const next = untracked(draft).trim();
    suppressSelectedReopen = true;
    editing.set(false);
    if (!next) {
      props.deleteNode();
      if (refocus) props.editor.focus();
      return;
    }
    if (next !== readNodeLatex(props)) {
      props.updateAttributes({ latex: next });
    }
    if (refocus) props.editor.focus();
  }

  function cancel() {
    if (blurTimer !== undefined) {
      clearTimeout(blurTimer);
      blurTimer = undefined;
    }
    const existing = readNodeLatex(props).trim();
    draft.set(existing);
    suppressSelectedReopen = true;
    editing.set(false);
    if (!existing) {
      props.deleteNode();
    }
    props.editor.focus();
  }

  // Expands at once when new and empty; selected by the arrows it only shows as selected, and a
  // click or Enter expands it.
  effect(() => {
    const sel = props.selected;
    if (sel) {
      if (!untracked(editing) && !suppressSelectedReopen && props.editor.isEditable && !readNodeLatex(props).trim()) {
        untracked(() => openEditor());
      }
    } else {
      suppressSelectedReopen = false;
    }
  });

  effect(() => {
    const req = mathEditRequest();
    if (req && req.editor === props.editor && req.pos === props.getPos() && !untracked(editing)) {
      untracked(() => openEditor());
    }
  });

  // Bind `Mod+Enter` while block math editor is expanded.
  effect(() => {
    if (!editing()) return;
    const unbind = keymap.bind(
      {
        "mod+enter": () => commit(true),
      },
      { when: "always" },
    );
    cleanup(unbind);
  });

  cleanup(() => {
    if (focusRaf !== undefined) cancelAnimationFrame(focusRaf);
    if (blurTimer !== undefined) clearTimeout(blurTimer);
  });

  const latex = () => readNodeLatex(props);
  const displaySource = () => {
    const src = (editing() ? draft() : latex()).trim();
    return src ? `$$\n${src}\n$$` : "";
  };

  return (
    <View
      testID="rich-block-math"
      style={{
        width: "100%",
      }}
    >
      <If
        when={editing()}
        else={
          <View
            testID="block-math-rendered"
            onPress={() => openEditor()}
            class={
              props.selected
                ? "bg-muted/45 border border-border/80"
                : "bg-transparent hover:bg-muted/35 border border-transparent"
            }
            style={{
              width: "100%",
              borderRadius: RADIUS.md,
              paddingHorizontal: SPACE[16],
              paddingVertical: SPACE[8],
              alignItems: "center",
              justifyContent: "center",
              ...colorTransition(),
            }}
          >
            <If
              when={latex().trim().length > 0}
              else={
                <Text
                  style={{
                    fontSize: FONT_SIZE.caption,
                    lineHeight: LINE_HEIGHT.caption,
                    fontFamily: MONO,
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                  }}
                  class="text-muted-foreground/60"
                >
                  $$
                </Text>
              }
            >
              <MathTextView
                markdown={`$$\n${latex().trim()}\n$$`}
                classes={BLOCK_MATH_CLASSES}
                styles={BLOCK_MATH_STYLES}
              />
            </If>
          </View>
        }
      >
        <View
          testID="block-math-editor"
          class="bg-muted/35 border border-border/70"
          style={{
            width: "100%",
            borderRadius: RADIUS.md,
            overflow: "hidden",
          }}
        >
          {/* Typora-style native paper block: subtle $$ delimiters around monospace TeX input */}
          <View
            style={{
              paddingHorizontal: SPACE[12],
              paddingVertical: SPACE[8],
              gap: SPACE[2],
            }}
          >
            <Text
              style={{
                fontSize: FONT_SIZE.micro,
                lineHeight: LINE_HEIGHT.micro,
                fontFamily: MONO,
                numberOfLines: 1,
              }}
              class="text-muted-foreground/55"
            >
              $$
            </Text>

            <Input
              ref={(r) => {
                inputRef = r;
              }}
              testID="block-math-input"
              value={draft()}
              multiline
              placeholder={t("editor.math.blockPlaceholder")}
              autoCapitalize="none"
              autoCorrect={false}
              onChange={(e) => draft.set(e.value)}
              onKeyPress={(e) => {
                if (e.key === "Escape") {
                  cancel();
                } else if (e.key === "Backspace" && untracked(draft).length === 0) {
                  cancel();
                }
              }}
              onBlur={() => {
                if (blurTimer !== undefined) clearTimeout(blurTimer);
                blurTimer = setTimeout(() => {
                  blurTimer = undefined;
                  if (untracked(editing)) commit(false);
                }, 120);
              }}
              class="bg-transparent text-foreground placeholder:text-muted-foreground/50"
              style={{
                borderWidth: 0,
                minHeight: LINE_HEIGHT.body,
                maxHeight: 220,
                fontSize: FONT_SIZE.caption,
                lineHeight: LINE_HEIGHT.caption,
                fontFamily: MONO,
                paddingHorizontal: SPACE[4],
                paddingVertical: SPACE[2],
              }}
            />

            <Text
              style={{
                fontSize: FONT_SIZE.micro,
                lineHeight: LINE_HEIGHT.micro,
                fontFamily: MONO,
                numberOfLines: 1,
              }}
              class="text-muted-foreground/55"
            >
              $$
            </Text>
          </View>

          {/* Live KaTeX preview appears quietly only when non-empty */}
          <If when={displaySource().length > 0}>
            <View
              class="border-t border-border/50 bg-card/60"
              style={{
                paddingHorizontal: SPACE[16],
                paddingVertical: SPACE[8],
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              <TextView
                markdown={displaySource()}
                options={{ math: true, html: false, links: false, images: false }}
                classes={BLOCK_MATH_CLASSES}
                styles={BLOCK_MATH_STYLES}
              />
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

// Math node views (`inlineMath` and `blockMath`) rendered via NSH `<TextView>` native KaTeX.
// - `inlineMath`: stays rendered inline; clicking or selecting opens a compact floating TeX
//   input popover with live KaTeX preview (Enter commits, Esc cancels).
// - `blockMath`: stays rendered as a centered display block; clicking or selecting expands
//   in-place into a 2-layer editor (monospace TeX input above + live KaTeX preview below),
//   collapsing on blur or `Mod+Enter`.

import {
  cleanup,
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
import { FOCUS_RING, Kbd } from "../kit";
import { MONO, popoverShadow } from "../theme";
import {
  anchorOrigin,
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  LINE_HEIGHT,
  overlayTransform,
  overlayTransition,
  RADIUS,
  SPACE,
  type AnchorPlacement,
} from "../tokens";
import { edText, rectToBounds } from "./types";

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
    draft.set(readNodeLatex(props));
    closeEditor(true);
  }

  // Open the floating popover when the node becomes selected via keyboard or click.
  effect(() => {
    const sel = props.selected;
    if (sel) {
      if (!untracked(editing) && !suppressSelectedReopen && props.editor.isEditable) {
        untracked(() => openEditor());
      }
    } else {
      suppressSelectedReopen = false;
      if (untracked(editing)) {
        untracked(() => closeEditor(false));
      }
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
        paddingLeft: SPACE[4],
        paddingRight: SPACE[4],
        paddingTop: SPACE[2],
        paddingBottom: SPACE[2],
        borderRadius: RADIUS.sm,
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
            {edText("行内公式", "Inline math")}
          </Text>
        }
      >
        <TextView
          markdown={`$${latex()}$`}
          options={{ math: true, html: false, links: false, images: false }}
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
              width: 320,
              borderRadius: RADIUS.lg,
              padding: SPACE[8],
              gap: SPACE[8],
              boxShadow: popoverShadow(),
              transformOrigin: anchorOrigin(placement(), "start"),
              opacity: shown() ? 1 : 0,
              transform: overlayTransform(shown()),
              ...overlayTransition(shown()),
            }}
          >
            <View
              class="bg-muted/50 border border-border"
              style={{
                flexDirection: "row",
                alignItems: "center",
                borderRadius: RADIUS.md,
                paddingLeft: SPACE[8],
                paddingRight: SPACE[6],
                height: CONTROL.lg,
                gap: SPACE[4],
              }}
            >
              <Text
                style={{
                  fontSize: FONT_SIZE.caption,
                  fontFamily: MONO,
                  fontWeight: FONT_WEIGHT.semibold,
                }}
                class="text-muted-foreground"
              >
                $
              </Text>
              <Input
                ref={(r) => {
                  inputRef = r;
                }}
                testID="inline-math-input"
                value={draft()}
                placeholder={edText("输入 LaTeX 公式…", "Enter LaTeX…")}
                autoCapitalize="none"
                autoCorrect={false}
                submitBehavior="submit"
                onChange={(e) => draft.set(e.value)}
                onSubmit={() => commit()}
                onKeyPress={(e) => {
                  if (e.key === "Escape") cancel();
                }}
                class="flex-1 bg-transparent text-foreground placeholder:text-muted-foreground/65"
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
                  fontWeight: FONT_WEIGHT.semibold,
                }}
                class="text-muted-foreground"
              >
                $
              </Text>
            </View>

            <View
              class="bg-muted/30 border border-border/60"
              style={{
                minHeight: 34,
                borderRadius: RADIUS.md,
                paddingHorizontal: SPACE[8],
                paddingVertical: SPACE[6],
                justifyContent: "center",
                alignItems: "center",
              }}
            >
              <If
                when={previewLatex().length > 0}
                else={
                  <Text
                    style={{
                      fontSize: FONT_SIZE.micro,
                      lineHeight: LINE_HEIGHT.micro,
                      numberOfLines: 1,
                      textOverflow: "ellipsis",
                    }}
                    class="text-muted-foreground"
                  >
                    {edText("实时预览", "Live preview")}
                  </Text>
                }
              >
                <TextView
                  markdown={previewLatex()}
                  options={{ math: true, html: false, links: false, images: false }}
                  classes={INLINE_MATH_CLASSES}
                  styles={INLINE_MATH_STYLES}
                />
              </If>
            </View>

            <View
              style={{
                flexDirection: "row",
                alignItems: "center",
                justifyContent: "space-between",
                gap: SPACE[8],
              }}
            >
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Kbd keys="enter" onPopover />
                <Text
                  style={{
                    fontSize: FONT_SIZE.micro,
                    lineHeight: LINE_HEIGHT.micro,
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                  }}
                  class="text-muted-foreground"
                >
                  {edText("确认", "Apply")}
                </Text>
              </View>
              <View
                testID="inline-math-apply"
                onPress={() => commit()}
                class={`bg-primary ${FOCUS_RING}`}
                style={{
                  height: CONTROL.sm,
                  paddingHorizontal: SPACE[12],
                  borderRadius: RADIUS.sm,
                  alignItems: "center",
                  justifyContent: "center",
                }}
              >
                <Text
                  style={{
                    fontSize: FONT_SIZE.micro,
                    fontWeight: FONT_WEIGHT.semibold,
                    lineHeight: LINE_HEIGHT.micro,
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                  }}
                  class="text-primary-foreground"
                >
                  {edText("完成", "Done")}
                </Text>
              </View>
            </View>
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
    if (next !== readNodeLatex(props)) {
      props.updateAttributes({ latex: next });
    }
    suppressSelectedReopen = true;
    editing.set(false);
    if (refocus) props.editor.focus();
  }

  function cancel() {
    if (blurTimer !== undefined) {
      clearTimeout(blurTimer);
      blurTimer = undefined;
    }
    draft.set(readNodeLatex(props));
    suppressSelectedReopen = true;
    editing.set(false);
    props.editor.focus();
  }

  // Expand immediately when newly inserted with empty latex or when node-selected.
  effect(() => {
    const sel = props.selected;
    if (sel) {
      if (!untracked(editing) && !suppressSelectedReopen && props.editor.isEditable) {
        untracked(() => openEditor());
      }
    } else {
      suppressSelectedReopen = false;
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
        marginVertical: SPACE[6],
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
                ? "bg-accent/60 border border-ring/60"
                : "bg-muted/25 hover:bg-muted/45 border border-transparent hover:border-border/60"
            }
            style={{
              width: "100%",
              minHeight: 44,
              borderRadius: RADIUS.md,
              paddingHorizontal: SPACE[16],
              paddingVertical: SPACE[12],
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
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                  }}
                  class="text-muted-foreground"
                >
                  {edText("点击输入块级公式", "Click to enter block formula")}
                </Text>
              }
            >
              <TextView
                markdown={`$$\n${latex().trim()}\n$$`}
                options={{ math: true, html: false, links: false, images: false }}
                classes={BLOCK_MATH_CLASSES}
                styles={BLOCK_MATH_STYLES}
              />
            </If>
          </View>
        }
      >
        <View
          testID="block-math-editor"
          class="bg-popover border border-ring/60"
          style={{
            width: "100%",
            borderRadius: RADIUS.lg,
            overflow: "hidden",
            boxShadow: popoverShadow(),
          }}
        >
          {/* Top layer: monospace TeX source input */}
          <View
            class="bg-muted/35 border-b border-border/70"
            style={{
              paddingHorizontal: SPACE[12],
              paddingTop: SPACE[8],
              paddingBottom: SPACE[8],
              gap: SPACE[6],
            }}
          >
            <View
              style={{
                flexDirection: "row",
                alignItems: "center",
                justifyContent: "space-between",
                gap: SPACE[8],
              }}
            >
              <Text
                style={{
                  fontSize: FONT_SIZE.micro,
                  fontWeight: FONT_WEIGHT.semibold,
                  lineHeight: LINE_HEIGHT.micro,
                  fontFamily: MONO,
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                }}
                class="text-muted-foreground"
              >
                LaTeX
              </Text>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Kbd keys="mod+enter" onPopover />
                <View
                  testID="block-math-done"
                  onPress={() => commit(true)}
                  class={`bg-primary ${FOCUS_RING}`}
                  style={{
                    height: CONTROL.sm,
                    paddingHorizontal: SPACE[8],
                    borderRadius: RADIUS.sm,
                    alignItems: "center",
                    justifyContent: "center",
                  }}
                >
                  <Text
                    style={{
                      fontSize: FONT_SIZE.micro,
                      fontWeight: FONT_WEIGHT.semibold,
                      lineHeight: LINE_HEIGHT.micro,
                      numberOfLines: 1,
                      textOverflow: "ellipsis",
                    }}
                    class="text-primary-foreground"
                  >
                    {edText("完成", "Done")}
                  </Text>
                </View>
              </View>
            </View>

            <Input
              ref={(r) => {
                inputRef = r;
              }}
              testID="block-math-input"
              value={draft()}
              multiline
              placeholder={edText("输入块级 LaTeX 公式…", "Enter block LaTeX…")}
              autoCapitalize="none"
              autoCorrect={false}
              onChange={(e) => draft.set(e.value)}
              onKeyPress={(e) => {
                if (e.key === "Escape") {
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
              class="bg-transparent text-foreground placeholder:text-muted-foreground/65"
              style={{
                borderWidth: 0,
                minHeight: 64,
                maxHeight: 220,
                fontSize: FONT_SIZE.body,
                lineHeight: LINE_HEIGHT.body,
                fontFamily: MONO,
                padding: SPACE[4],
              }}
            />
          </View>

          {/* Bottom layer: live KaTeX preview */}
          <View
            style={{
              minHeight: 48,
              paddingHorizontal: SPACE[16],
              paddingVertical: SPACE[12],
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            <If
              when={displaySource().length > 0}
              else={
                <Text
                  style={{
                    fontSize: FONT_SIZE.micro,
                    lineHeight: LINE_HEIGHT.micro,
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                  }}
                  class="text-muted-foreground"
                >
                  {edText("实时预览", "Live preview")}
                </Text>
              }
            >
              <TextView
                markdown={displaySource()}
                options={{ math: true, html: false, links: false, images: false }}
                classes={BLOCK_MATH_CLASSES}
                styles={BLOCK_MATH_STYLES}
              />
            </If>
          </View>
        </View>
      </If>
    </View>
  );
}

// Selection floating bubble menu (`bubbleMenu`) for `<RichMarkdownEditor>` (Phase 10.6).
// Actions: Bold, Italic, Inline Code, Convert to Inline Math, Link (URL input / unlink), Clear Marks.

import { cleanup, effect, signal, Text, untracked, View, type InputRef } from "nsh";
import {
  Input,
  insertContentAt,
  setLink,
  toggleMark,
  unsetAllMarks,
  unsetLink,
  type RichEditorSession,
} from "nsh/base";
import { t } from "../i18n";
import { Icon, type IconName } from "../Icon";
import { FOCUS_RING, SOLID_FOCUS_RING, tip } from "../kit";
import { popoverShadow } from "../theme";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "../tokens";

function normalizeHref(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  if (/^(https?:|mailto:|#|\.|\/)/i.test(trimmed)) return trimmed;
  return `https://${trimmed}`;
}

export function BubbleMenuBar(props: {
  session: RichEditorSession;
  /** Reactive revision counter bumped on selection/doc updates so active mark states refresh. */
  revision: () => number;
}) {
  const linkEditing = signal(false);
  const linkDraft = signal("");
  let linkInputRef: InputRef | undefined;
  let focusRaf: number | undefined;

  // Reset inline link input whenever selection collapses or changes away.
  effect(() => {
    void props.revision();
    const sel = props.session.selection;
    const isRange = sel.type === "text" && typeof sel.anchor === "number" && typeof sel.head === "number" && sel.anchor !== sel.head;
    if (!isRange && untracked(linkEditing)) {
      linkEditing.set(false);
    }
  });

  cleanup(() => {
    if (focusRaf !== undefined) cancelAnimationFrame(focusRaf);
  });

  const isVisible = () => {
    void props.revision();
    if (!props.session.isEditable) return false;
    const sel = props.session.selection;
    if (sel.type !== "text") return false;
    if (typeof sel.anchor !== "number" || typeof sel.head !== "number") return false;
    if (sel.anchor === sel.head) return false;
    if (props.session.isActive("codeBlock")) return false;
    return true;
  };

  const isBold = () => {
    void props.revision();
    return props.session.isActive("bold");
  };
  const isItalic = () => {
    void props.revision();
    return props.session.isActive("italic");
  };
  const isCode = () => {
    void props.revision();
    return props.session.isActive("code");
  };
  const isLink = () => {
    void props.revision();
    return props.session.isActive("link");
  };

  function openLinkInput() {
    const attrs = props.session.getAttributes("link") as { href?: unknown } | undefined;
    const existing = typeof attrs?.href === "string" ? attrs.href : "";
    linkDraft.set(existing);
    linkEditing.set(true);
    if (focusRaf !== undefined) cancelAnimationFrame(focusRaf);
    focusRaf = requestAnimationFrame(() => {
      focusRaf = undefined;
      linkInputRef?.focus();
    });
  }

  function applyLink() {
    const href = normalizeHref(untracked(linkDraft));
    linkEditing.set(false);
    if (!href) {
      props.session.run(unsetLink());
    } else {
      props.session.run(setLink({ href }));
    }
    props.session.focus();
  }

  function convertToInlineMath() {
    const sel = props.session.selection;
    if (sel.type !== "text" || typeof sel.anchor !== "number" || typeof sel.head !== "number") return;
    const from = Math.min(sel.anchor, sel.head);
    const to = Math.max(sel.anchor, sel.head);
    if (from === to) return;
    const raw = props.session.textBetween(from, to, " ").trim();
    const latex = raw.replace(/^\$+|\$+$/g, "").trim();
    props.session.run(
      insertContentAt(
        { from, to },
        { type: "inlineMath", attrs: { latex } },
      ),
    );
    props.session.focus();
  }

  function ActionBtn(btnProps: {
    testID: string;
    icon: IconName;
    label: string;
    shortcut?: string;
    active?: () => boolean;
    onPress: () => void;
  }) {
    const active = () => btnProps.active?.() ?? false;
    return (
      <View
        testID={btnProps.testID}
        onPress={btnProps.onPress}
        tooltip={tip(btnProps.label, btnProps.shortcut)}
        class={active() ? `bg-accent ${FOCUS_RING}` : `hover:bg-accent ${FOCUS_RING}`}
        style={{
          width: CONTROL.md,
          height: CONTROL.md,
          borderRadius: RADIUS.sm,
          alignItems: "center",
          justifyContent: "center",
          ...colorTransition(),
        }}
      >
        <Icon
          name={btnProps.icon}
          size="sm"
          tone={active() ? "primary" : "foreground"}
        />
      </View>
    );
  }

  return (
    <If when={isVisible()}>
      <View
        testID="rich-bubble-menu"
        class="bg-popover border border-border"
        style={{
          flexDirection: "row",
          alignItems: "center",
          padding: SPACE[4],
          gap: SPACE[2],
          borderRadius: RADIUS.lg,
          boxShadow: popoverShadow(),
        }}
      >
        <If
          when={!linkEditing()}
          else={
            <View
              testID="bubble-link-editor"
              style={{
                flexDirection: "row",
                alignItems: "center",
                gap: SPACE[4],
                paddingHorizontal: SPACE[4],
              }}
            >
              <Input
                ref={(r) => {
                  linkInputRef = r;
                }}
                testID="bubble-link-input"
                value={linkDraft()}
                placeholder={t("editor.bubble.linkPlaceholder")}
                autoCapitalize="none"
                autoCorrect={false}
                submitBehavior="submit"
                onChange={(e) => linkDraft.set(e.value)}
                onSubmit={() => applyLink()}
                onKeyPress={(e) => {
                  if (e.key === "Escape") {
                    linkEditing.set(false);
                    props.session.focus();
                  }
                }}
                class="bg-muted/50 border border-border text-foreground placeholder:text-muted-foreground/65"
                style={{
                  width: 210,
                  height: CONTROL.sm,
                  borderRadius: RADIUS.sm,
                  fontSize: FONT_SIZE.caption,
                  paddingHorizontal: SPACE[8],
                }}
              />
              <View
                testID="bubble-link-apply"
                onPress={() => applyLink()}
                class={`bg-primary ${SOLID_FOCUS_RING}`}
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
                  {t("editor.bubble.apply")}
                </Text>
              </View>
              <If when={isLink()}>
                <ActionBtn
                  testID="bubble-link-remove"
                  icon="trash"
                  label={t("editor.bubble.removeLink")}
                  onPress={() => {
                    linkEditing.set(false);
                    props.session.run(unsetLink());
                    props.session.focus();
                  }}
                />
              </If>
            </View>
          }
        >
          <ActionBtn
            testID="bubble-bold"
            icon="bold"
            label={t("editor.bubble.bold")}
            shortcut="mod+b"
            active={isBold}
            onPress={() => {
              props.session.run(toggleMark("bold"));
              props.session.focus();
            }}
          />
          <ActionBtn
            testID="bubble-italic"
            icon="italic"
            label={t("editor.bubble.italic")}
            shortcut="mod+i"
            active={isItalic}
            onPress={() => {
              props.session.run(toggleMark("italic"));
              props.session.focus();
            }}
          />
          <ActionBtn
            testID="bubble-code"
            icon="code"
            label={t("editor.bubble.inlineCode")}
            shortcut="mod+e"
            active={isCode}
            onPress={() => {
              props.session.run(toggleMark("code"));
              props.session.focus();
            }}
          />
          <ActionBtn
            testID="bubble-inline-math"
            icon="sigma"
            label={t("editor.bubble.toInlineMath")}
            onPress={() => convertToInlineMath()}
          />

          <View
            class="bg-border/70"
            style={{ width: 1, height: SPACE[16], marginHorizontal: SPACE[2] }}
          />

          <ActionBtn
            testID="bubble-link"
            icon="link"
            label={t("editor.bubble.link")}
            active={isLink}
            onPress={() => openLinkInput()}
          />
          <ActionBtn
            testID="bubble-clear"
            icon="filterX"
            label={t("editor.bubble.clearFormatting")}
            onPress={() => {
              props.session.run(unsetAllMarks());
              props.session.focus();
            }}
          />
        </If>
      </View>
    </If>
  );
}

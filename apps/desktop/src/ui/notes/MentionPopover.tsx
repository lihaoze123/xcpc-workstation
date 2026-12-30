// The `@` picker of the notes composer (Phase 10 §4.3): a SlashPopover-style list under the caret
// that fuzzy-searches the objects a note can link (problems in 做题, VPs, wiki pages, skills,
// snippets), grouped by kind. Choosing one adds a link chip; nothing is written into the text.

import { cleanup, colorScheme, computed, effect, keymap, Scroll, signal, Text, untracked, View, windowSize, type InputRef, type ScrollRef } from "nsh";
import { Input } from "nsh/base";
import { Icon } from "../Icon";
import { t, type MessageKey } from "../i18n";
import { FOCUS_RING, TruncText } from "../kit";
import { SectionEmpty } from "../layout";
import { tintPalette, type SlashTint } from "../editor/slashTint";
import { popoverShadow } from "../theme";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, inner, LINE_HEIGHT, overlayTransform, overlayTransition, RADIUS, ROW, SPACE } from "../tokens";
import { LINK_ICON, labelText } from "./linkUi";
import { createMentionLookup } from "./mentionLookup";
import { notesLinkCandidatesAsync } from "./notesBridge";
import type { DraftLink, NoteLinkCandidates, NoteLinkKind } from "./types";

const MENU_WIDTH = 300;
const EDGE_MARGIN = SPACE[12];
const ROW_H = ROW.list;
const LIST_MAX_H = 8 * ROW.list;

const KIND_TINT: Record<NoteLinkKind, SlashTint> = {
  problems: "amber",
  vps: "violet",
  wikis: "sky",
  skills: "emerald",
  snippets: "teal",
};

const KIND_LABEL: Record<NoteLinkKind, MessageKey> = {
  problems: "notes.kind.problems",
  vps: "notes.kind.vps",
  wikis: "notes.kind.wikis",
  skills: "notes.kind.skills",
  snippets: "notes.kind.snippets",
};

export function MentionPopover(props: {
  /** Caret x in window points, used to left-align the menu under `@` inside `bubbleMenu`. */
  caretX: number;
  initialQuery?: string;
  onSelect: (link: DraftLink) => void;
  onCancel: () => void;
}) {
  const query = signal(props.initialQuery ?? "");
  const activeIndex = signal(0);
  const shown = signal(false);
  const groups = signal<NoteLinkCandidates["groups"]>([]);
  const pending = signal(false);
  let inputRef: InputRef | undefined;
  let scrollRef: ScrollRef | undefined;
  let blurTimer: ReturnType<typeof setTimeout> | undefined;
  let pointerAt = 0;

  const lookup = createMentionLookup({
    fetch: notesLinkCandidatesAsync,
    onResult: (nextGroups) => {
      groups.set(nextGroups);
      activeIndex.set(0);
    },
    onPendingChange: (isPending) => {
      pending.set(isPending);
    },
  });

  const flat = computed(() => groups().flatMap((g) => g.items.map((it) => ({ kind: g.kind, ...it }))));
  /** Index of each group's first row in `flat`. */
  const starts = computed(() => {
    const out: number[] = [];
    let n = 0;
    for (const g of groups()) {
      out.push(n);
      n += g.items.length;
    }
    return out;
  });

  effect(() => {
    const q = query();
    untracked(() => {
      activeIndex.set(0);
      lookup.update(q);
    });
  });

  const raf = requestAnimationFrame(() => {
    shown.set(true);
    inputRef?.focus();
  });
  cleanup(() => {
    cancelAnimationFrame(raf);
    if (blurTimer !== undefined) clearTimeout(blurTimer);
    lookup.dispose();
  });

  function move(delta: number) {
    const total = untracked(flat).length;
    if (total === 0) return;
    const next = (untracked(activeIndex) + delta + total) % total;
    activeIndex.set(next);
    scrollRef?.scrollTo({ x: 0, y: Math.max(0, next * ROW_H - LIST_MAX_H / 2), animated: false });
  }

  function choose(index: number) {
    const item = untracked(flat)[index];
    if (item) {
      lookup.dispose();
      props.onSelect({ kind: item.kind as NoteLinkKind, target: item.target, label: item.label });
    } else {
      lookup.flush();
    }
  }

  effect(() => {
    const unbind = keymap.bind(
      {
        up: () => move(-1),
        down: () => move(1),
        tab: () => choose(untracked(activeIndex)),
      },
      { when: "always", repeat: true },
    );
    cleanup(unbind);
  });

  const dark = () => colorScheme() === "dark";
  // `RichEditor`'s `bubbleMenu` centers on the caret; shift right by half the menu width
  // (clamped to the window's right edge) so the left edge aligns with `@`.
  const shift = () =>
    Math.max(0, Math.min(MENU_WIDTH / 2, windowSize().width - EDGE_MARGIN - props.caretX - MENU_WIDTH / 2));
  const scale = () => overlayTransform(shown());

  return (
    <View
      testID="mention-popover"
      onResponderGrant={() => {
        pointerAt = Date.now();
        return false;
      }}
      class="bg-popover border border-border"
      style={{
        width: MENU_WIDTH,
        borderRadius: RADIUS.lg,
        padding: SPACE[6],
        overflow: "hidden",
        boxShadow: popoverShadow(),
        transformOrigin: "top left",
        opacity: shown() ? 1 : 0,
        transform: `translateX(${shift()}px)${scale() ? ` ${scale()}` : ""}`,
        ...overlayTransition(shown()),
      }}
    >
        <View
          class="border-b border-border/70"
          style={{ flexDirection: "row", alignItems: "center", height: CONTROL.md, paddingLeft: SPACE[8], paddingRight: SPACE[6], marginBottom: SPACE[4], gap: SPACE[4] }}
        >
          <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-ring">
            @
          </Text>
          <Input
            ref={(r) => {
              inputRef = r;
            }}
            testID="mention-filter-input"
            value={query()}
            placeholder={t("notes.mention.placeholder")}
            autoCapitalize="none"
            autoCorrect={false}
            submitBehavior="submit"
            onChange={(e) => query.set(e.value)}
            onSubmit={() => choose(untracked(activeIndex))}
            onKeyPress={(e) => {
              if (e.key === "Escape") props.onCancel();
              else if (e.key === "Backspace" && untracked(query).length === 0) props.onCancel();
            }}
            onBlur={() => {
              if (blurTimer !== undefined) clearTimeout(blurTimer);
              blurTimer = setTimeout(() => props.onCancel(), Date.now() - pointerAt < 250 ? 150 : 60);
            }}
            class="flex-1 h-6 bg-transparent text-[12.5px] text-foreground placeholder:text-muted-foreground/65"
            style={{ borderWidth: 0, paddingLeft: SPACE[2], paddingRight: SPACE[4] }}
          />
        </View>
        <Scroll
          ref={(r) => {
            scrollRef = r;
          }}
          style={{ maxHeight: LIST_MAX_H }}
        >
          {/* Unfiltered, the list holds only recent objects: say what typing searches. */}
          <If when={!query().trim()}>
            <Text
              testID="mention-hint"
              style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro, paddingHorizontal: SPACE[8], paddingTop: SPACE[4], paddingBottom: SPACE[4] }}
              class="text-muted-foreground"
            >
              {t("notes.mention.hint")}
            </Text>
          </If>
          <If when={flat().length > 0 || !query().trim() || pending()} else={<SectionEmpty message={t("notes.mention.empty")} style={{ paddingVertical: SPACE[12] }} />}>
            <Each of={groups()} key={(g) => g.kind}>
              {(g, gi) => (
                <View style={{ gap: SPACE[2] }}>
                  <View style={{ flexDirection: "row", alignItems: "baseline", justifyContent: "space-between", paddingHorizontal: SPACE[8], paddingTop: SPACE[6], paddingBottom: SPACE[4] }}>
                    <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold, lineHeight: LINE_HEIGHT.micro }} class="text-muted-foreground">
                      {query().trim() ? t(KIND_LABEL[g().kind as NoteLinkKind]) : t("notes.mention.recent", { kind: t(KIND_LABEL[g().kind as NoteLinkKind]) })}
                    </Text>
                    <If when={(g().more ?? 0) > 0}>
                      <Text style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                        {t("notes.mention.more", { count: g().more ?? 0 })}
                      </Text>
                    </If>
                  </View>
                  <Each of={g().items} key={(it) => it.target}>
                    {(it, ii) => {
                      const index = () => (starts()[gi()] ?? 0) + ii();
                      const active = () => activeIndex() === index();
                      const palette = () => tintPalette(KIND_TINT[g().kind as NoteLinkKind], dark());
                      return (
                        <View
                          testID={`mention-item-${g().kind}-${it().target}`}
                          onPress={() => choose(index())}
                          onMouseEnter={() => activeIndex.set(index())}
                          class={active() ? `bg-accent ${FOCUS_RING}` : `hover:bg-accent ${FOCUS_RING}`}
                          style={{ height: ROW_H, paddingLeft: SPACE[8], paddingRight: SPACE[12], borderRadius: inner(RADIUS.lg, SPACE[6]), flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
                        >
                          <View style={{ width: CONTROL.sm, height: CONTROL.sm, borderRadius: RADIUS.sm, backgroundColor: palette().bg, alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
                            <Icon name={LINK_ICON[g().kind as NoteLinkKind]} size="sm" color={palette().fg} />
                          </View>
                          <TruncText
                            style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                            class="text-foreground"
                          >
                            {labelText(it().label)}
                          </TruncText>
                          <If when={Boolean(it().sub)}>
                            <Text style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro, numberOfLines: 1, flexShrink: 0, maxWidth: 96, textOverflow: "ellipsis" }} class="text-muted-foreground">
                              {it().sub ?? ""}
                            </Text>
                          </If>
                        </View>
                      );
                    }}
                  </Each>
                </View>
              )}
            </Each>
          </If>
        </Scroll>
      </View>
  );
}

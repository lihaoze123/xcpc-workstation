// The contest's outline in the studio: the cover and each problem `A..Z` with the page
// it starts on (the compiled book's, `tabular-nums`), scrolled inside a native Scroll view,
// and dragged to reorder (labels follow the order at once; the order stays as dropped until
// `composeContest` lands).

import { computed, effect, Scroll, signal, Text, View } from "nsh";
import { Menu as DesktopMenu } from "nsh/desktop";
import type { ContestDetailJs, ContestItemDetailJs, PreviewStart } from "xcpc-workstation/native";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { FOCUS_RING, tip, TruncText } from "../kit";
import { labels, moveItem } from "../logic";
import { popoverShadow } from "../theme";
import { createReorder } from "./reorder";
import { StatusMark, type StatusMarkKind } from "./StatusSlot";

import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, RADIUS, SPACE } from "../tokens";
export const OUTLINE_WIDTH = 232;
const ROW_GAP = 1;

export function Outline(props: {
  detail: ContestDetailJs;
  starts: readonly PreviewStart[];
  current: string | undefined;
  coverActive?: boolean;
  readOnly?: boolean;
  /** The problem's status mark (§3.1); none when absent. */
  markFor?: (problemId: string) => StatusMarkKind;
  onSelect: (label: string) => void;
  onCover: () => void;
  onReorder: (ids: string[]) => boolean;
  onPickProblems?: () => void;
  onRemoveProblem?: (item: ContestItemDetailJs) => void;
  onRevealProblem?: (problemId: string) => void;
}) {
  // The order as dropped, until the contest reads back the same.
  const pending = signal<string[] | undefined>(undefined);
  effect(() => {
    const p = pending();
    if (p && props.detail.items.map((i) => i.id).join() === p.join()) queueMicrotask(() => pending.set(undefined));
  });

  const items = computed(() => {
    const base = props.detail.items;
    const p = pending();
    const ordered = p ? p.map((id) => base.find((i) => i.id === id)).filter((x) => x !== undefined) : base;
    const ls = labels(ordered.length);
    return ordered.map((item, i) => ({ item, label: ls[i] }));
  });

  const r = createReorder((from, to) => {
    const ids = moveItem(
      items().map((x) => x.item.id),
      from,
      to,
    );
    pending.set(ids);
    if (!props.onReorder(ids)) pending.set(undefined);
  }, ROW_GAP);

  effect(() => {
    r.prune(items().length);
  });

  const startOf = (id: string) => props.starts.find((s) => s.id === id);
  const frozen = () => props.detail.frozen;
  const locked = () => frozen() || props.detail.archived || !!props.readOnly;
  const canDrag = () => !locked() && items().length > 1;

  return (
    <View
      style={{ width: OUTLINE_WIDTH, borderRightWidth: 1, overflow: "hidden" }}
      class="border-border bg-background"
      onMouseMove={(e) => r.move(e)}
      onMouseUp={(e) => r.end(e)}
      onMouseLeave={(e) => r.leave(e)}
    >
      <Scroll style={{ flex: 1 }}>
        <View ref={(v) => r.container(v)} style={{ paddingTop: SPACE[8], paddingBottom: SPACE[8], paddingLeft: SPACE[6], paddingRight: SPACE[6], gap: ROW_GAP }}>
          <If when={props.detail.hasCover}>
            <Row
              isCover
              label=""
              title={t("outline.cover")}
              page={1}
              active={!!props.coverActive}
              onPress={props.onCover}
            />
          </If>
          <Each of={items()} key={(x) => x.item.id}>
            {(x, index) => {
              const dragging = () => r.drag()?.from === index();
              return (
                <View
                  ref={r.bindRow(index)}
                  testID={`outline-${x().label}`}
                  onPressDown={(e) => canDrag() && r.pressDown(index(), e, items().length)}
                  onPress={() => r.clicked() && props.onSelect(x().label)}
                  onContextMenu={(e) => {
                    if (!props.onRemoveProblem && !props.onRevealProblem) return;
                    const cur = x().item;
                    const entries: Parameters<typeof DesktopMenu.popup>[0][number][] = [];
                    if (!cur.missing && props.onRevealProblem) {
                      entries.push({
                        label: t("common.revealInFolder"),
                        onSelect: () => props.onRevealProblem?.(cur.id),
                      });
                    }
                    if (props.onRemoveProblem) {
                      if (entries.length > 0) entries.push({ type: "separator" });
                      entries.push({
                        label: t("contests.removeProblem"),
                        disabled: locked(),
                        destructive: true,
                        onSelect: () => props.onRemoveProblem?.(cur),
                      });
                    }
                    if (entries.length > 0) {
                      void DesktopMenu.popup(entries, e.pagePosition);
                    }
                  }}
                  tooltip={tip(x().item.title)}
                  style={{
                    zIndex: r.isElevated(index()) ? 2 : 0,
                    transform: r.rowTransform(index()),
                    boxShadow: r.isElevated(index()) ? popoverShadow() : "none",
                    borderRadius: RADIUS.sm,
                    cursor: canDrag() ? (dragging() ? "grabbing" : "grab") : "default",
                  }}
                  class={dragging() ? `bg-card border border-border ${FOCUS_RING}` : `border border-transparent ${FOCUS_RING}`}
                >
                  <Row
                    label={x().label}
                    title={x().item.title}
                    page={startOf(x().item.id)?.first}
                    active={!props.coverActive && x().label === props.current}
                    missing={x().item.missing}
                    mark={props.markFor?.(x().item.id)}
                  />
                </View>
              );
            }}
          </Each>
        </View>
      </Scroll>
      <If when={!locked() && !!props.onPickProblems}>
        <View style={{ paddingLeft: SPACE[8], paddingRight: SPACE[8], paddingTop: SPACE[6], paddingBottom: SPACE[8] }}>
          <View
            testID="outline-pick-problems"
            onPress={() => props.onPickProblems?.()}
            class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
            style={{
              height: CONTROL.md,
              borderRadius: RADIUS.sm,
              flexDirection: "row",
              alignItems: "center",
              justifyContent: "center",
              gap: SPACE[6],
              ...colorTransition(),
            }}
          >
            <Icon name="listPlus" size="sm" tone="secondary-foreground" />
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-foreground">
              {t("contests.pickProblems")}
            </Text>
          </View>
        </View>
      </If>
    </View>
  );
}

function Row(props: {
  label: string;
  title: string;
  page?: number;
  active: boolean;
  missing?: boolean;
  isCover?: boolean;
  mark?: StatusMarkKind;
  onPress?: () => void;
}) {
  return (
    <View
      onPress={props.onPress ? () => props.onPress!() : undefined}
      class={`${props.active ? "bg-accent" : "hover:bg-muted active:bg-accent/70"}${props.onPress ? ` ${FOCUS_RING}` : ""}`}
      style={{
        height: CONTROL.lg,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        ...colorTransition(),
      }}
    >
      <View style={{ width: 16, flexShrink: 0, alignItems: "center", justifyContent: "center" }}>
        <If
          when={props.isCover}
          else={
            <Text
              style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }}
              class={props.active ? "text-foreground" : "text-secondary-foreground"}
            >
              {props.label}
            </Text>
          }
        >
          <Icon name="fileText" size="sm" tone={props.active ? "foreground" : "muted-foreground"} />
        </If>
      </View>
      <TruncText
        style={{ numberOfLines: 1, textOverflow: "ellipsis", flex: 1, minWidth: 0, fontSize: FONT_SIZE.body }}
        class={props.missing ? "text-destructive" : props.isCover ? "text-secondary-foreground" : "text-foreground"}
      >
        {props.title}
      </TruncText>
      <If when={props.missing}>
        <View style={{ flexShrink: 0 }} tooltip={tip(t("contests.missingSuffix", { title: props.title }))}>
          <Icon name="triangleAlert" size="sm" tone="destructive" />
        </View>
      </If>
      <If when={!props.isCover && !props.missing}>
        <StatusMark kind={props.mark ?? "none"} />
      </If>
      <If when={props.page !== undefined}>
        <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, textAlign: "right" }} class="text-muted-foreground">
          {t("preview.pageNumber", { page: props.page ?? 0 })}
        </Text>
      </If>
    </View>
  );
}

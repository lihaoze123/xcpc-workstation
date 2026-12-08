// "标签" block of the overview's 难度与标签 section (Phase 8F-Refine O-5 / R2): cross-platform tag
// table with a single solved-count column. It stretches to the height of the 难度 column beside
// it and scrolls inside (no 「显示全部」), so the section keeps its rhythm.
// Tags read through the skill tree's aliases (`segtree` -> 线段树) and otherwise as the OJ wrote
// them; internal OJ tags (e.g. `*special`) stay hidden. A row drills into 提交.

import { computed, Scroll, Text, View } from "nsh";
import { t } from "../i18n";
import { FOCUS_RING, TruncText } from "../kit";
import { SectionEmpty } from "../layout";
import { SubTitle } from "./OverviewSection";
import { isHiddenInternalTag, type TagStat } from "./types";

import { colorTransition, CONTROL, RADIUS, SPACE, TYPE } from "../tokens";

/** Height when the block wraps below 难度 on narrow windows and has no column to match. */
const MIN_HEIGHT = 280;

function TagRow(props: { label: string; count: number; onPress: () => void; testID?: string }) {
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      class={`hover:bg-muted ${FOCUS_RING}`}
      style={{
        height: CONTROL.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        paddingLeft: SPACE[6],
        paddingRight: SPACE[6],
        borderRadius: RADIUS.sm,
        ...colorTransition(),
      }}
    >
      <TruncText
        style={[TYPE.caption, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
        class="text-secondary-foreground"
      >
        {props.label}
      </TruncText>
      <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"] }]} class="text-foreground">
        {String(props.count)}
      </Text>
    </View>
  );
}

export function TagDistributionCard(props: {
  tags: readonly TagStat[];
  onSelectTag: (tag: string) => void;
  /** Built-in / skill-tree name of an OJ tag; unmatched tags show as the OJ wrote them. */
  tagName?: (tag: string) => string | undefined;
}) {
  const label = (tag: string) => props.tagName?.(tag) ?? tag;
  const visible = computed(() => props.tags.filter((x) => !isHiddenInternalTag(x.tag)));

  return (
    <View testID="training-tags-card" style={{ flex: 1, minWidth: 280, minHeight: MIN_HEIGHT, gap: SPACE[12] }}>
      <SubTitle title={t("training.tags.title")} />
      <If
        when={visible().length > 0}
        else={
          <SectionEmpty
            message={t("training.tags.empty")}
            style={{ height: 80, alignItems: "flex-start", justifyContent: "flex-start", paddingTop: SPACE[8] }}
          />
        }
      >
        {/* flexBasis 0 + minHeight 0: the list never grows the row; it fills what the 难度 column sets. */}
        <Scroll testID="training-tags-scroll" style={{ flex: 1, flexBasis: 0, minHeight: 0 }}>
          <View style={{ gap: SPACE[2] }}>
            <Each of={visible()} key={(x) => x.tag}>
              {(x) => <TagRow testID={`training-tag-${x().tag}`} label={label(x().tag)} count={x().ac_count} onPress={() => props.onSelectTag(x().tag)} />}
            </Each>
          </View>
        </Scroll>
      </If>
    </View>
  );
}

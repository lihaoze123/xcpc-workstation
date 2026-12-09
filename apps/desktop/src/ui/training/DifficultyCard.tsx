// "难度" block of the overview's 难度与标签 section (Phase 11E, v0.12 R2): solved problems per
// self-rated level (很简单 .. 很难, then 未评定), uniform neutral gray bars (6pt height, no tier
// colors, no highlight on max bar), length = count; click drills into 做题 filtered to that level.

import { colorScheme, Text, View } from "nsh";
import { locale, t } from "../i18n";
import { FOCUS_RING, TruncText } from "../kit";
import { SectionEmpty } from "../layout";
import { DIFFICULTY_LEVELS, difficultyLabel } from "../logic";
import { SubTitle } from "./OverviewSection";
import type { DifficultyDistribution } from "./types";

import { colorTransition, CONTROL, RADIUS, SPACE, TYPE } from "../tokens";

const BAR_LIGHT = "#A1A1AA";
const BAR_DARK = "#52525B";

/** One distribution row: label, uniform neutral gray 6pt bar, right-aligned foreground count. */
function DistributionRow(props: {
  label: string;
  count: number;
  max: number;
  labelWidth: number;
  muted?: boolean;
  onPress?: () => void;
  testID?: string;
}) {
  const pct = () => (props.count > 0 ? Math.max(2, (props.count / props.max) * 100) : 0);
  const barColor = () => (colorScheme() === "dark" ? BAR_DARK : BAR_LIGHT);
  return (
    <View
      testID={props.testID}
      onPress={props.count > 0 ? props.onPress : undefined}
      class={props.count > 0 && props.onPress ? `group hover:bg-muted ${FOCUS_RING}` : ""}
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
        style={[TYPE.caption, { width: props.labelWidth, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }]}
        class={props.muted ? "text-muted-foreground" : "text-secondary-foreground"}
      >
        {props.label}
      </TruncText>
      <View style={{ flex: 1, height: SPACE[6] }}>
        <If when={props.count > 0}>
          <View
            testID={props.testID ? `${props.testID}-bar` : undefined}
            class={props.muted ? "opacity-60" : "opacity-90 group-hover:opacity-100"}
            style={{
              width: `${pct()}%`,
              height: SPACE[6],
              borderRadius: RADIUS.xs,
              backgroundColor: barColor(),
              ...colorTransition(),
            }}
          />
        </If>
      </View>
      <Text style={[TYPE.caption, { width: 32, textAlign: "right", fontVariant: ["tabular-nums"] }]} class={props.muted || props.count === 0 ? "text-muted-foreground" : "text-foreground"}>
        {String(props.count)}
      </Text>
    </View>
  );
}

export function DifficultyCard(props: {
  distribution?: DifficultyDistribution | null;
  onSelectLevel?: (level: number) => void;
}) {
  const levels = () => props.distribution?.levels ?? [];
  const unrated = () => props.distribution?.unrated ?? 0;
  const ratedTotal = () => levels().reduce((a, b) => a + b, 0);
  const maxCount = () => Math.max(1, ...levels(), unrated());
  const labelWidth = () => (locale() === "en" ? 72 : 56);
  return (
    <View testID="training-trend-chart" style={{ flex: 1, minWidth: 320, gap: SPACE[12] }}>
      <SubTitle title={t("difficulty.title")} />
      <If
        when={ratedTotal() > 0}
        else={
          <SectionEmpty
            align="start"
            message={t("training.difficulty.emptyRated")}
            style={{ height: 80, paddingTop: SPACE[8] }}
          />
        }
      >
        <View testID="training-buckets-card" style={{ gap: SPACE[2] }}>
          <Each of={[...DIFFICULTY_LEVELS]} key={(d) => String(d)}>
            {(d) => (
              <DistributionRow
                testID={`training-difficulty-${d()}`}
                label={difficultyLabel(d())}
                count={levels()[d() - 1] ?? 0}
                max={maxCount()}
                labelWidth={labelWidth()}
                onPress={() => props.onSelectLevel?.(d())}
              />
            )}
          </Each>
          <If when={unrated() > 0}>
            <DistributionRow
              testID="training-difficulty-unrated"
              label={t("difficulty.unrated")}
              count={unrated()}
              max={maxCount()}
              labelWidth={labelWidth()}
              muted
            />
          </If>
        </View>
      </If>
    </View>
  );
}

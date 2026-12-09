// Shared section scaffolding for the training overview (Phase 8F-Refine O-1): no rules or cards,
// sections are separated by space alone; a fixed-height title row carries an optional gray
// summary on the left and the section's own controls on the right.

import { Text, View, type JSX } from "nsh";
import { TruncText } from "../kit";
import { CONTROL, SPACE, TYPE } from "../tokens";

/** Space between two overview sections. */
export const SECTION_GAP = SPACE[48];
/** Space between a section title and its content. */
export const SECTION_HEAD_GAP = SPACE[16];

/** A section title row: `heading` title, secondary summary, controls on the right; fixed height. */
export function SectionTitle(props: { title: string; summary?: string; trailing?: JSX.Element; testID?: string }) {
  return (
    <View
      testID={props.testID}
      style={{ height: CONTROL.md, flexDirection: "row", alignItems: "center", gap: SPACE[12], minWidth: 0 }}
    >
      <Text style={[TYPE.heading, { flexShrink: 0 }]} class="text-foreground">
        {props.title}
      </Text>
      <If when={props.summary}>
        <TruncText
          style={[TYPE.caption, { flexShrink: 1, minWidth: 0, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }]}
          class="text-secondary-foreground"
        >
          {props.summary!}
        </TruncText>
      </If>
      <View style={{ flex: 1 }} />
      {props.trailing}
    </View>
  );
}

/** A sub-title inside a section: caption secondary text, controls on the right; fixed height. */
export function SubTitle(props: { title: string; trailing?: JSX.Element }) {
  return (
    <View style={{ height: CONTROL.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
      <Text style={TYPE.caption} class="text-secondary-foreground">
        {props.title}
      </Text>
      <View style={{ flex: 1 }} />
      {props.trailing}
    </View>
  );
}

// A linked object chip: kind icon and localized label; opens it, or drops it with × in the composer.

import { Text, View } from "nsh";
import { Icon } from "../Icon";
import { t } from "../i18n";
import { FOCUS_RING, IconBtn, tip } from "../kit";
import { colorTransition, CONTROL, FONT_SIZE, LINE_HEIGHT, RADIUS, SPACE } from "../tokens";
import { LINK_ICON } from "./linkUi";
import type { NoteLinkKind } from "./types";

export function LinkChip(props: {
  kind: NoteLinkKind;
  label: string;
  missing?: boolean;
  onPress?: () => void;
  onRemove?: () => void;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      class={props.onPress ? `border border-border hover:bg-muted ${FOCUS_RING}` : "border border-border"}
      style={{
        height: CONTROL.sm,
        maxWidth: 260,
        paddingLeft: SPACE[6],
        paddingRight: props.onRemove ? SPACE[2] : SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[4],
        ...colorTransition(),
      }}
    >
      <Icon name={LINK_ICON[props.kind]} size="sm" tone="muted-foreground" />
      <Text
        style={{
          fontSize: FONT_SIZE.caption,
          lineHeight: LINE_HEIGHT.caption,
          numberOfLines: 1,
          textOverflow: "ellipsis",
          minWidth: 0,
          flexShrink: 1,
        }}
        class={props.missing ? "text-muted-foreground line-through" : "text-secondary-foreground"}
      >
        {props.label}
      </Text>
      <If when={Boolean(props.onRemove)}>
        <IconBtn
          size="sm"
          icon="x"
          tone="muted-foreground"
          tooltip={tip(t("notes.link.remove"))}
          onPress={() => props.onRemove?.()}
        />
      </If>
    </View>
  );
}

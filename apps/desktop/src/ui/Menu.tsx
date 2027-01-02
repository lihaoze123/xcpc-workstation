// The app's menus on `nsh/base`'s `Menu`: one look for the filter menus, the ⋯ menus and
// the pickers. Rows are 32 points with a 16-point icon column (a check, or the item's
// icon), the label, and a shortcut on the right; a destructive row is red.

import { signal, Text, View, type JSX, type ViewStyle, type StyleProp } from "nsh";
import { Menu, MenuItem, MenuSeparator } from "nsh/base";
import { Icon, type IconName } from "./Icon";
import { DifficultyDot, FOCUS_RING, Kbd, SOLID_FOCUS_RING, TruncText } from "./kit";
import type { DifficultyLevel } from "./logic";
import {
  anchorOrigin,
  colorTransition,
  overlayTransform,
  overlayTransition,
  popupEndingStyle,
  popupStartingStyle,
  type AnchorPlacement,
} from "./tokens";
import { popoverShadow } from "./theme";

import { CONTROL, FONT_SIZE, LINE_HEIGHT, RADIUS, SPACE } from "./tokens";
export type MenuEntry =
  | {
      id: string;
      label: string;
      icon?: IconName;
      checked?: boolean;
      keys?: string;
      disabled?: boolean;
      destructive?: boolean;
      /** A short note after the label, muted (a count). */
      note?: string;
      /** A self-rated level: its `6pt` tier dot before the label (§3.3). */
      level?: DifficultyLevel;
    }
  | { separator: true; id: string }
  /** A muted, non-interactive group title (「难度」 above its levels). */
  | { header: true; id: string; label: string };

type MenuItemEntry = Exclude<MenuEntry, { separator: true } | { header: true }>;
const isItem = (e: MenuEntry): e is MenuItemEntry => !("separator" in e) && !("header" in e);

export function AppMenu(props: {
  entries: MenuEntry[];
  onSelect: (id: string) => void;
  /** Keep the menu open on a choice (multi-select filters). */
  stayOpen?: boolean;
  trigger: JSX.Element;
  align?: "start" | "end";
  minWidth?: number;
}) {
  // Whether any row has an icon or a check: then every row keeps the icon column.
  const column = () => props.entries.some((e) => isItem(e) && (e.icon || e.checked !== undefined));
  const actualPlacement = signal<AnchorPlacement>("bottom");
  return (
    <Menu
      trigger={props.trigger}
      placement="bottom"
      align={props.align ?? "start"}
      offset={4}
      onPosition={(e) => actualPlacement.set(e.placement)}
      onClose={() => actualPlacement.set("bottom")}
      popupClass="bg-popover border border-border"
      popupStyle={{
        minWidth: props.minWidth ?? 180,
        padding: SPACE[4],
        borderRadius: RADIUS.lg,
        boxShadow: popoverShadow(),
        transformOrigin: anchorOrigin(actualPlacement(), props.align ?? "start"),
        opacity: 1,
        transform: overlayTransform(true),
        ...overlayTransition(true),
      }}
      popupStartingStyle={popupStartingStyle()}
      popupEndingStyle={popupEndingStyle()}
    >
      <Each of={props.entries} key={(e) => e.id}>
        {(e) => {
          const entry = e();
          if ("separator" in entry) {
            return <MenuSeparator style={{ height: 1, marginTop: SPACE[4], marginBottom: SPACE[4], marginLeft: SPACE[4], marginRight: SPACE[4] }} class="bg-border" />;
          }
          if ("header" in entry) {
            return (
              <View style={{ height: CONTROL.sm, paddingLeft: SPACE[8], paddingRight: SPACE[8], justifyContent: "center" }}>
                <Text style={{ fontSize: FONT_SIZE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
                  {entry.label}
                </Text>
              </View>
            );
          }
          const item = () => e() as MenuItemEntry;
          return (
            <MenuItem
              disabled={item().disabled}
              closeOnSelect={!props.stayOpen}
              onSelect={() => setTimeout(() => props.onSelect(item().id), 0)}
              class={item().disabled ? "" : "hover:bg-accent focus:bg-accent active:bg-accent"}
              style={
                {
                  height: CONTROL.lg,
                  paddingLeft: SPACE[8],
                  paddingRight: SPACE[8],
                  borderRadius: RADIUS.sm,
                  flexDirection: "row",
                  alignItems: "center",
                  gap: SPACE[8],
                  opacity: item().disabled ? 0.5 : 1,
                  ...colorTransition(),
                } as StyleProp<ViewStyle>
              }
              indicator={<View />}
            >
              <If when={column()}>
                <View style={{ width: 16, alignItems: "center", flexShrink: 0 }}>
                  {item().checked !== undefined ? (
                    <Icon name="check" size="sm" tone={item().disabled ? "muted-foreground" : "foreground"} style={{ opacity: item().checked ? 1 : 0 }} />
                  ) : item().icon ? (
                    <Icon
                      name={item().icon!}
                      size="md"
                      tone={item().disabled ? "muted-foreground" : item().destructive ? "destructive" : "secondary-foreground"}
                    />
                  ) : null}
                </View>
              </If>
              <TruncText
                style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, numberOfLines: 1, textOverflow: "ellipsis" }}
                class={item().disabled ? "text-muted-foreground" : item().destructive ? "text-destructive" : "text-foreground"}
              >
                {item().label}
              </TruncText>
              {item().level && <DifficultyDot level={item().level!} />}
              {item().note && (
                <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
                  {item().note}
                </Text>
              )}
              {item().keys && <Kbd keys={item().keys!} faint />}
            </MenuItem>
          );
        }}
      </Each>
    </Menu>
  );
}

/** A trigger: an outlined square with the ⋯ icon. */
export function MoreTrigger(props: { testID?: string }) {
  return (
    <View
      testID={props.testID}
      class="border border-border bg-card hover:bg-muted active:bg-accent focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-ring"
      style={{
        width: 28,
        height: CONTROL.md,
        flexShrink: 0,
        borderRadius: RADIUS.sm,
        alignItems: "center",
        justifyContent: "center",
        ...colorTransition(),
      }}
    >
      <Icon name="ellipsis" size="md" tone="foreground" />
    </View>
  );
}

/** A split button: main CTA on the left, chevron dropdown menu on the right. */
export function SplitBtn(props: {
  variant?: "primary" | "outline";
  frame?: { width: number; height: number; borderRadius: number };
  label: string;
  icon?: IconName;
  onPress: () => void;
  tooltip?: JSX.Element;
  testID?: string;
  menuEntries: MenuEntry[];
  onMenuSelect: (id: string) => void;
  menuTooltip?: JSX.Element;
  menuTestID?: string;
  disabled?: boolean;
}) {
  const outline = props.variant === "outline";
  const height = props.frame?.height ?? CONTROL.md;
  const tone = outline ? "foreground" : "primary-foreground";
  const disabled = () => Boolean(props.disabled);
  const segClass = () =>
    outline
      ? disabled() ? "bg-card" : `bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`
      : disabled()
        ? "bg-primary"
        : `bg-primary hover:bg-sidebar-primary active:opacity-90 ${SOLID_FOCUS_RING}`;
  return (
    <View
      style={{
        flexDirection: "row",
        width: props.frame?.width,
        height,
        borderRadius: props.frame?.borderRadius ?? RADIUS.sm,
        overflow: "hidden",
        opacity: disabled() ? 0.6 : 1,
      }}
      class={outline ? "border border-border bg-card" : "bg-primary"}
    >
      <View
        testID={props.testID}
        disabled={disabled()}
        tooltip={props.tooltip}
        onPress={() => {
          if (!disabled()) props.onPress();
        }}
        class={segClass()}
        style={{
          flex: props.frame ? 1 : undefined,
          minWidth: 0,
          paddingLeft: SPACE[12],
          paddingRight: SPACE[12],
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "center",
          gap: SPACE[6],
          ...colorTransition(),
        }}
      >
        {props.icon && <Icon name={props.icon} size="md" tone={tone} />}
        <Text
          style={{
            fontSize: FONT_SIZE.body,
            flexShrink: 1,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class={outline ? "text-foreground" : "text-primary-foreground"}
        >
          {props.label}
        </Text>
      </View>
      <View style={{ width: 1, alignSelf: "stretch" }} class={outline ? "bg-border" : "bg-primary-foreground/20"} />
      <AppMenu
        entries={props.menuEntries}
        onSelect={props.onMenuSelect}
        align="end"
        trigger={
          <View
            testID={props.menuTestID}
            disabled={disabled()}
            tooltip={props.menuTooltip}
            class={segClass()}
            style={{
              width: 26,
              height: outline ? height - 2 : height,
              alignItems: "center",
              justifyContent: "center",
              ...colorTransition(),
            }}
          >
            <Icon name="chevronDown" size="sm" tone={tone} />
          </View>
        }
      />
    </View>
  );
}

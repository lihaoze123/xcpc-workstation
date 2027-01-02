// Every workspace error the views show (design-system.md §7.3; Phase 2.5 seam #3):
// what happened in plain words → a place to click → the next step only when there is
// one. A rule's refusal (`contest_frozen`, `problem_referenced`, `read_only`) is a fact
// in secondary text with its way out, not a red error. The Core's code and English text
// never show; 复制详情 puts them on the clipboard. The slot keeps its height whether or
// not there is an error, so nothing below it moves.

import { cleanup, Clipboard, signal, Text, View, type JSX } from "nsh";
import { t, type MessageKey } from "./i18n";
import { Icon } from "./Icon";
import { FOCUS_RING } from "./kit";
import { resolveErrorPresentation } from "./logic";
import type { UiError } from "./errors";

import { colorTransition, FONT_SIZE, RADIUS, SPACE } from "./tokens";
export function ErrorDisplay(props: {
  error: UiError | undefined;
  /** Localized fallback key used when `errorCopy` has no specific translation. */
  fallbackKey?: MessageKey;
  /** Optional pre-localized fallback text used when `errorCopy` has no specific translation. */
  fallbackText?: string;
  /** When true, also map plugin-specific error codes/transport errors before `errorCopy`. */
  plugin?: boolean;
  /** Optional testID attached to the error container. */
  testID?: string;
  /** Where to look: a label to press (a file and line, a page, a contest). */
  locate?: { label: string; onPress: () => void }[];
  /** The way out of a rule's refusal (重新编辑, 打开比赛). */
  action?: JSX.Element;
  /** Reserve the slot's height while there is no error. */
  slot?: boolean;
  align?: "start" | "center";
  /** Optional dismiss handler: shows a quiet close button when set. */
  onDismiss?: () => void;
}) {
  const copied = signal(false);
  let copyTimer: number | undefined;
  cleanup(() => clearTimeout(copyTimer));
  const resolved = () =>
    props.error
      ? resolveErrorPresentation(props.error, {
          fallbackKey: props.fallbackKey,
          fallbackText: props.fallbackText,
          plugin: props.plugin,
        })
      : undefined;
  const copy = () => {
    const details = resolved()?.details;
    if (!details) return;
    void Clipboard.writeText(details).then(() => {
      copied.set(true);
      clearTimeout(copyTimer);
      copyTimer = setTimeout(() => copied.set(false), 1200);
    });
  };
  return (
    <View
      testID={props.testID}
      style={{
        minHeight: props.slot ? 20 : 0,
        flexDirection: "row",
        flexWrap: "wrap",
        alignItems: "center",
        justifyContent: props.align === "center" ? "center" : "flex-start",
        columnGap: SPACE[8],
        rowGap: SPACE[2],
      }}
    >
      <If when={resolved()}>
        {(w) => (
          <>
            <Text style={{ fontSize: FONT_SIZE.caption }} class={w().rule ? "text-secondary-foreground" : "text-destructive"}>
              {w().text}
            </Text>
            <Each of={props.locate ?? []} key={(l, i) => `${i}:${l.label}`}>
              {(l) => (
                <View onPress={() => l().onPress()} class={FOCUS_RING} style={{ borderRadius: RADIUS.xs }}>
                  <Text style={{ fontSize: FONT_SIZE.caption, textDecorationLine: "underline" }} class="text-ring">
                    {l().label}
                  </Text>
                </View>
              )}
            </Each>
            {w().next && (
              <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                {w().next}
              </Text>
            )}
            {props.action}
            {w().details && (
              <View onPress={copy} class={FOCUS_RING} style={{ borderRadius: RADIUS.xs }}>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground hover:text-secondary-foreground">
                  {copied() ? t("common.copied") : t("common.copyDetails")}
                </Text>
              </View>
            )}
            {props.onDismiss && (
              <View
                onPress={() => props.onDismiss!()}
                class={`hover:bg-accent active:bg-accent ${FOCUS_RING}`}
                style={{
                  width: 18,
                  height: 18, // token-exempt: compact inline icon badge box
                  borderRadius: RADIUS.xs,
                  alignItems: "center",
                  justifyContent: "center",
                  ...colorTransition(),
                }}
              >
                <Icon name="x" size="sm" tone="muted-foreground" />
              </View>
            )}
          </>
        )}
      </If>
    </View>
  );
}

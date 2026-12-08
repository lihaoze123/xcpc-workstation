// Shared problem row (Phase 8E §5 / B-7, Phase 10 §2.2):
//   [✓ or blank]  P1000  Title  [+]  note   [NativeDiff]  Optional
// Whole row clickable: opens in library if it is a library problem, else the external URL.
// The hover `+` beside the title adds an unsolved problem to 训练 → 做题.
// No hollow circle: solved shows a check, unsolved shows nothing.

import { signal, Text, View } from "nsh";
import { Icon } from "../Icon";
import { resolveLocalized, t, type LocalizedText } from "../i18n";
import { FOCUS_RING, IconBtn, RatingBadge, tip, TruncText } from "../kit";
import { colorTransition, CONTROL, RADIUS, SPACE, TYPE } from "../tokens";
import { isEn } from "./locale";
import { formatPlatformProblemKey, stripProblemIdPrefix } from "./types";

export interface ProblemRowItem {
  platform?: string | null;
  problem_key?: string | null;
  problem_id?: string | null;
  title: string;
  url?: string | null;
  rating?: number | null;
  difficulty_label?: string | null;
  difficulty_label_en?: string | null;
  difficulty_color?: string | null;
  required: boolean;
  note?: LocalizedText | null;
  solved: boolean;
  solved_by_oj?: boolean;
  library_problem_id?: string | null;
  has_editorial?: boolean;
}

/** Row heights (8D §5.1): 36 in lists, a compact 32 in the narrow inspector. */
export const PROBLEM_ROW_H = CONTROL.lg + SPACE[4];
export const PROBLEM_ROW_DENSE_H = CONTROL.lg;

export function ProblemRow(props: {
  item: ProblemRowItem;
  testID: string;
  /** Narrow contexts (inspector): caption type, no note. */
  dense?: boolean;
  readOnly?: boolean;
  /** True when the problem is already queued in 「做题」 (Phase 10.5 §1.5). */
  inPractice?: boolean;
  onToggleAc?: () => void;
  onOpenExternal?: (url: string) => void;
  onOpenLibrary?: (problemId: string) => void;
  onAddToPractice?: () => void;
}) {
  const focusWithin = signal(false);
  const item = () => props.item;
  const rawKey = () => item().problem_key ?? item().problem_id ?? "";
  const keyLabel = () => {
    const k = rawKey();
    if (!k) return "";
    return formatPlatformProblemKey(item().platform ?? "", k, isEn());
  };
  const displayTitle = () =>
    stripProblemIdPrefix(item().title, rawKey(), item().platform ?? undefined) || keyLabel();
  const synced = () => item().solved && item().solved_by_oj === true;
  const canToggle = () => !props.readOnly && !synced() && !!props.onToggleAc;
  const noteText = () => (props.dense ? "" : resolveLocalized(item().note));
  const canAdd = () => !item().solved && !props.inPractice && !!props.onAddToPractice && !props.readOnly;
  const showInPractice = () => !item().solved && Boolean(props.inPractice);
  const rowAction = (): (() => void) | undefined => {
    const it = item();
    if (it.library_problem_id && props.onOpenLibrary) {
      return () => props.onOpenLibrary?.(it.library_problem_id!);
    }
    if (it.url && props.onOpenExternal) {
      return () => props.onOpenExternal?.(it.url!);
    }
    return undefined;
  };

  return (
    <View
      testID={props.testID}
      onPress={rowAction()}
      onFocusIn={() => focusWithin.set(true)}
      onFocusOut={() => focusWithin.set(false)}
      class={`group hover:bg-muted ${rowAction() ? FOCUS_RING : ""}`}
      style={{
        height: props.dense ? PROBLEM_ROW_DENSE_H : PROBLEM_ROW_H,
        paddingLeft: SPACE[4],
        paddingRight: SPACE[4],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        cursor: rowAction() ? "pointer" : undefined,
        ...colorTransition(),
      }}
    >
      {/* Problem key (flush left, no invisible 24px indent, D-11) */}
      <If when={keyLabel()}>
        <Text
          style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]}
          class="text-muted-foreground"
        >
          {keyLabel()}
        </Text>
      </If>

      {/* Title + hover `+` (加入做题) right next to the title while unsolved */}
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 1, minWidth: 0 }}>
        <TruncText
          style={[props.dense ? TYPE.caption : TYPE.body, { flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
          class={item().solved ? "text-muted-foreground" : "text-foreground"}
        >
          {displayTitle()}
        </TruncText>
        <If when={showInPractice()}>
          <Text
            testID={`${props.testID}-in-practice`}
            style={[TYPE.micro, { flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
            class="text-muted-foreground"
          >
            {t("training.practice.alreadyInPractice")}
          </Text>
        </If>
        <If when={canAdd()}>
          <View
            class={focusWithin() ? "" : "opacity-0 group-hover:opacity-100"}
            style={{ flexShrink: 0 }}
          >
            <IconBtn
              testID={`${props.testID}-add`}
              icon="plus"
              size="sm"
              tone="muted-foreground"
              tooltip={tip(t("training.practice.addToPractice"))}
              onPress={() => props.onAddToPractice?.()}
            />
          </View>
        </If>
      </View>

      <View style={{ flex: 1, minWidth: 0 }}>
        <If when={noteText()}>
          <TruncText
            style={[TYPE.caption, { numberOfLines: 1, textOverflow: "ellipsis" }]}
            class="text-muted-foreground"
          >
            {noteText()}
          </TruncText>
        </If>
      </View>

      {/* Solved check on right, right next to difficulty (D-11) */}
      <If when={item().solved || canToggle()}>
        <View
          testID={`${props.testID}-ac`}
          disabled={!canToggle()}
          onPress={canToggle() ? () => props.onToggleAc?.() : undefined}
          tooltip={
            canToggle() || synced()
              ? tip(
                  synced()
                    ? t("training.sheets.syncedAc")
                    : item().solved
                      ? t("training.sheets.undoAc")
                      : t("training.sheets.markAc"),
                )
              : undefined
          }
          class={
            item().solved
              ? canToggle()
                ? `hover:bg-accent ${FOCUS_RING}`
                : ""
              : focusWithin()
                ? `hover:bg-accent ${FOCUS_RING}`
                : `opacity-0 group-hover:opacity-100 hover:bg-accent ${FOCUS_RING}`
          }
          style={{
            width: CONTROL.sm,
            height: CONTROL.sm,
            borderRadius: RADIUS.xs,
            alignItems: "center",
            justifyContent: "center",
            flexShrink: 0,
            ...colorTransition(),
          }}
        >
          <Icon name="check" size="sm" tone="muted-foreground" />
        </View>
      </If>

      <If when={item().rating != null || item().difficulty_label}>
        <RatingBadge
          tone="oj"
          rating={item().rating}
          platform={item().platform}
          label={item().difficulty_label}
          labelEn={item().difficulty_label_en}
          color={item().difficulty_color}
        />
      </If>

      <If when={!item().required}>
        <Text style={[TYPE.micro, { flexShrink: 0 }]} class="text-muted-foreground">
          {t("training.sheets.optionalTag")}
        </Text>
      </If>
    </View>
  );
}


// Shared find-and-replace bar for `<RichMarkdownEditor>` (rich paper via `prosemirror-search`)
// and `<SourceEditor>` (plain Markdown via NSH `<Editor>`). Keeps layout, typography, focus,
// and shortcuts 100% consistent across both modes.

import { Text, View, type InputRef } from "nsh";
import { Input } from "nsh/base";
import { t } from "../i18n";
import { Btn, IconBtn, tip } from "../kit";
import { CONTROL, FONT_SIZE, SPACE } from "../tokens";

export interface FindMatchSummary {
  count: number;
  current?: number | null;
}

export interface FindReplaceBarProps {
  query: () => string;
  replaceText: () => string;
  replaceOpen: () => boolean;
  result: () => FindMatchSummary;
  readOnly?: boolean;
  onQueryChange: (value: string) => void;
  onReplaceTextChange: (value: string) => void;
  onToggleReplace: () => void;
  onFindPrev: () => void;
  onFindNext: () => void;
  onReplace: () => void;
  onReplaceAll: () => void;
  onClose: () => void;
  onFindInputRef?: (ref: InputRef | undefined) => void;
  onReplaceInputRef?: (ref: InputRef | undefined) => void;
}

const INPUT_CLASS =
  "flex-1 h-7 px-2 rounded-md border border-border bg-card text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring transition-colors";

export function FindReplaceBar(props: FindReplaceBarProps) {
  const matchLabel = () => {
    if (!props.query()) return "";
    const r = props.result();
    if (r.count === 0) return t("editor.find.noMatch");
    return r.current != null ? `${r.current + 1} / ${r.count}` : t("editor.find.matchCount", { count: r.count });
  };

  return (
    <View
      testID="find-bar"
      class="border-b border-border"
      style={{ paddingHorizontal: SPACE[12], paddingVertical: SPACE[6], gap: SPACE[6] }}
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
        <If when={!props.readOnly}>
          <IconBtn
            icon={props.replaceOpen() ? "chevronDown" : "chevronRight"}
            size="sm"
            tooltip={tip(props.replaceOpen() ? t("editor.find.collapseReplace") : t("editor.find.expandReplace"))}
            onPress={props.onToggleReplace}
          />
        </If>
        <Input
          ref={(r) => props.onFindInputRef?.(r)}
          value={props.query()}
          placeholder={t("editor.find.placeholder")}
          autoCapitalize="none"
          autoCorrect={false}
          submitBehavior="submit"
          onChange={(e) => props.onQueryChange(e.value)}
          onSubmit={props.onFindNext}
          onKeyPress={(e) => {
            if (e.key === "Escape") props.onClose();
          }}
          class={INPUT_CLASS}
          style={{ fontSize: FONT_SIZE.caption }}
        />
        <Text
          style={{
            minWidth: 46,
            textAlign: "right",
            fontSize: FONT_SIZE.caption,
            fontVariant: ["tabular-nums"],
            numberOfLines: 1,
          }}
          class={props.query() && props.result().count === 0 ? "text-destructive" : "text-muted-foreground"}
        >
          {matchLabel()}
        </Text>
        <IconBtn
          icon="chevronLeft"
          size="sm"
          disabled={props.result().count === 0}
          tooltip={tip(t("editor.find.prevMatch"))}
          onPress={props.onFindPrev}
        />
        <IconBtn
          icon="chevronRight"
          size="sm"
          disabled={props.result().count === 0}
          tooltip={tip(t("editor.find.nextMatch"))}
          onPress={props.onFindNext}
        />
        <IconBtn icon="x" size="sm" tooltip={tip(t("common.close"), "escape")} onPress={props.onClose} />
      </View>
      <If when={props.replaceOpen() && !props.readOnly}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], paddingLeft: CONTROL.sm + SPACE[6] }}>
          <Input
            ref={(r) => props.onReplaceInputRef?.(r)}
            value={props.replaceText()}
            placeholder={t("editor.find.replacePlaceholder")}
            autoCapitalize="none"
            autoCorrect={false}
            submitBehavior="submit"
            onChange={(e) => props.onReplaceTextChange(e.value)}
            onSubmit={props.onReplace}
            onKeyPress={(e) => {
              if (e.key === "Escape") props.onClose();
            }}
            class={INPUT_CLASS}
            style={{ fontSize: FONT_SIZE.caption }}
          />
          <Btn
            label={t("editor.find.replace")}
            size="sm"
            disabled={props.result().count === 0}
            onPress={props.onReplace}
          />
          <Btn
            label={t("editor.find.replaceAll")}
            size="sm"
            disabled={props.result().count === 0}
            onPress={props.onReplaceAll}
          />
        </View>
      </If>
    </View>
  );
}

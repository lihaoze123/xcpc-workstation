// Restrained inline `#tag` badge node view for `<RichMarkdownEditor>` (Phase 10.6).
// Serializes back to plain `#tag` in Markdown so disk `.md` stays 100% compatible with
// `xcpc-storage`'s `extract_note_tags`.

import { Text, View } from "nsh";
import type { RichNodeViewProps } from "nsh/base";
import { colorTransition, FONT_SIZE, LINE_HEIGHT, RADIUS, READING, SPACE } from "../tokens";
import type { RichEditorMode } from "./types";

function renderInlineTag(props: RichNodeViewProps, mode: RichEditorMode) {
  const tag = () => {
    const raw = props.node.attrs?.tag;
    return typeof raw === "string" ? raw : "";
  };
  // Align with the editor's typography scale: a step under the prose in both modes
  // (`READING.code` 13/20 on the 15/26 paper; `caption` 12/16 on the 13/19 stream).
  const textTypo =
    mode === "block"
      ? { fontSize: READING.code.fontSize, lineHeight: READING.code.lineHeight }
      : { fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption };

  return (
    <View
      testID={`rich-inline-tag-${tag()}`}
      class={
        props.selected
          ? "bg-accent border border-ring/60"
          : "bg-muted/80 border border-border/70"
      }
      style={{
        flexDirection: "row",
        alignItems: "center",
        paddingHorizontal: SPACE[6],
        paddingVertical: SPACE[2],
        borderRadius: RADIUS.xs,
        gap: SPACE[2],
        ...colorTransition(),
      }}
    >
      <Text
        style={{
          ...textTypo,
          numberOfLines: 1,
        }}
        class="text-muted-foreground"
      >
        #
      </Text>
      <Text
        style={{
          ...textTypo,
          numberOfLines: 1,
          textOverflow: "ellipsis",
        }}
        class="text-secondary-foreground"
      >
        {tag()}
      </Text>
    </View>
  );
}

export function createInlineTagNodeView(mode: RichEditorMode = "block") {
  return function InlineTagNodeViewForMode(props: RichNodeViewProps) {
    return renderInlineTag(props, mode);
  };
}

export function InlineTagNodeView(props: RichNodeViewProps) {
  return renderInlineTag(props, "block");
}

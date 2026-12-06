// Restrained inline `#tag` badge node view for `<RichMarkdownEditor>` (Phase 10.6).
// Serializes back to plain `#tag` in Markdown so disk `.md` stays 100% compatible with
// `xcpc-storage`'s `extract_note_tags`.

import { Text, View } from "nsh";
import type { RichNodeViewProps } from "nsh/base";
import { colorTransition, FONT_SIZE, LINE_HEIGHT, RADIUS, SPACE } from "../tokens";

export function InlineTagNodeView(props: RichNodeViewProps) {
  const tag = () => {
    const raw = props.node.attrs?.tag;
    return typeof raw === "string" ? raw : "";
  };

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
        borderRadius: RADIUS.sm,
        gap: SPACE[2],
        ...colorTransition(),
      }}
    >
      <Text
        style={{
          fontSize: FONT_SIZE.caption,
          lineHeight: LINE_HEIGHT.caption,
          numberOfLines: 1,
        }}
        class="text-muted-foreground"
      >
        #
      </Text>
      <Text
        style={{
          fontSize: FONT_SIZE.caption,
          lineHeight: LINE_HEIGHT.caption,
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

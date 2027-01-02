// The quiet 「记一笔」 / 「笔记 N」 entry under an object (wiki page, skill): opens 笔记 on the
// notes about it (Phase 10 §4.4). Hidden while 笔记 is hidden from the rail.

import { Text, View } from "nsh";
import { Icon } from "../Icon";
import { t } from "../i18n";
import { FOCUS_RING } from "../kit";
import { notesEnabled, openNotes } from "./notesStore";
import { CONTROL, SPACE, TYPE } from "../tokens";
import { noteCount } from "./notesBridge";

export function NotesEntry(props: { link: string; testID?: string; compact?: boolean }) {
  const count = () => noteCount(props.link);
  return (
    <If when={notesEnabled()}>
      <View
        testID={props.testID}
        onPress={() => openNotes({ link: props.link })}
        class={`group ${FOCUS_RING}`}
        style={{
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[6],
          height: props.compact ? CONTROL.sm : CONTROL.md,
          alignSelf: "flex-start",
        }}
      >
        <Icon name="notebookPen" size="sm" tone={count() > 0 ? "secondary-foreground" : "muted-foreground"} />
        <Text
          style={{ ...(props.compact ? TYPE.caption : TYPE.body), numberOfLines: 1 }}
          class={count() > 0 ? "text-secondary-foreground group-hover:text-foreground" : "text-muted-foreground group-hover:text-foreground"}
        >
          {count() > 0 ? t("notes.entry.count", { count: count() }) : t("notes.entry.empty")}
        </Text>
      </View>
    </If>
  );
}

// Shared 5-item `+` insert menu for `NoteComposer` and `NoteFullscreenView` (Phase 10.6).

import { computed } from "nsh";
import { t } from "../i18n";
import { IconBtn, tip } from "../kit";
import { AppMenu, type MenuEntry } from "../Menu";

export type NoteInsertAction = "image" | "attachment" | "mention" | "math" | "code";

export function NoteInsertMenu(props: {
  testID: string;
  onAction: (action: NoteInsertAction) => void;
}) {
  const entries = computed<MenuEntry[]>(() => [
    { id: "image", label: t("notes.composer.insertImage"), icon: "image" },
    { id: "attachment", label: t("notes.composer.insertAttachment"), icon: "paperclip" },
    { id: "mention", label: t("notes.composer.insertMention"), icon: "atSign" },
    { id: "math", label: t("notes.composer.insertMath"), icon: "sigma" },
    { id: "code", label: t("notes.composer.insertCode"), icon: "squareCode" },
  ]);

  return (
    <AppMenu
      align="start"
      entries={entries()}
      onSelect={(id) => props.onAction(id as NoteInsertAction)}
      trigger={
        <IconBtn
          testID={props.testID}
          size="sm"
          icon="plus"
          tone="muted-foreground"
          tooltip={tip(t("notes.composer.insertMenu"))}
        />
      }
    />
  );
}

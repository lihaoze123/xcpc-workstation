// The one switch between the rich paper and the Markdown source (笔记, 出题工作室, 代码模板):
// a global, remembered choice (`editorSourceMode`), labeled with the mode it switches to.

import { t } from "../i18n";
import { Btn } from "../kit";
import { updateEditorSourceMode } from "../store/prefs";
import { editorSourceMode } from "../theme";

export function SourceModeToggle(props: { testID?: string; disabled?: boolean }) {
  return (
    <Btn
      testID={props.testID ?? "source-mode-toggle"}
      size="sm"
      variant={editorSourceMode() ? "outline" : "ghost"}
      icon={editorSourceMode() ? "fileText" : "codeXml"}
      label={editorSourceMode() ? t("editor.mode.rich") : t("editor.mode.source")}
      disabled={props.disabled}
      onPress={() => updateEditorSourceMode(!editorSourceMode())}
    />
  );
}

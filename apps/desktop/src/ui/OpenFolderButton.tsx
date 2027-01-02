import { t } from "./i18n";
import { tip } from "./kit";
import { SplitBtn } from "./Menu";
import { requestNewWorkspace } from "./store/navigation";
import { openFolder } from "./store/workspace";

/** Keep the folder-first flow on the main segment. The menu opens creation options. */
export function OpenFolderButton(props: {
  testID: string;
  frame?: { width: number; height: number; borderRadius: number };
  onOpen?: () => void;
  onNew?: () => void;
  disabled?: boolean;
}) {
  return (
    <SplitBtn
      variant="outline"
      frame={props.frame}
      disabled={props.disabled}
      testID={props.testID}
      menuTestID={props.testID + "-more"}
      label={t("brand.openFolder")}
      icon="folderOpen"
      tooltip={props.disabled ? undefined : tip(t("brand.openFolder"), "mod+o")}
      onPress={props.onOpen ?? openFolder}
      menuEntries={[{ id: "new", icon: "folderPlus", label: t("shell.newWorkspaceEllipsis") }]}
      menuTooltip={props.disabled ? undefined : tip(t("shell.newWorkspaceEllipsis"))}
      onMenuSelect={() => {
        if (!props.disabled) (props.onNew ?? requestNewWorkspace)();
      }}
    />
  );
}

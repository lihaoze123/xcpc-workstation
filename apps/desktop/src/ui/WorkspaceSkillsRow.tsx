import { Clipboard, Text, View } from "nsh";
import { t } from "./i18n";
import { Btn, createTransientFlag, tip } from "./kit";
import { showToast } from "./Toast";
import { SPACE, TYPE } from "./tokens";

// Keep agent and scope selection interactive. Never interpolate a workspace path.
const INSTALL_COMMAND = 'npx skills add lihaoze123/xcpc-workstation --skill "*"';

export function WorkspaceSkillsRow() {
  const copied = createTransientFlag();
  const copy = async () => {
    try {
      await Clipboard.writeText(INSTALL_COMMAND);
      copied.trigger();
    } catch {
      showToast({ tone: "issues", text: t("workspaceSkills.copyFailed") });
    }
  };

  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
      <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
        <Text style={TYPE.body} class="text-foreground">{t("workspaceSkills.title")}</Text>
        <Text style={TYPE.caption} class="text-secondary-foreground">{t("workspaceSkills.hint")}</Text>
      </View>
      <Btn
        testID="workspace-skills-copy"
        variant="outline"
        icon={copied.active() ? "check" : "copy"}
        label={copied.active() ? t("common.copied") : t("workspaceSkills.copy")}
        tooltip={tip(INSTALL_COMMAND)}
        style={{ minWidth: 128 }}
        onPress={() => void copy()}
      />
    </View>
  );
}

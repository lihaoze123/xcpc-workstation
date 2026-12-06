// 「题目」页右上角的接收开关 (Phase 11C §4.4)：一个安静的图标按钮。关着是灰色；接收中是主色；
// 端口被占用时是红色，提示里写明原因。按一下开或关。

import { t } from "../i18n";
import { IconBtn, tip } from "../kit";
import { companionStatus, practiceSettings, setCompanionEnabled } from "./companionStore";

export function CompanionToggle(props: { readOnly: boolean }) {
  const enabled = () => Boolean(practiceSettings()?.config.companion_enabled);
  const okPorts = () => companionStatus().ports.filter((p) => p.ok).map((p) => p.port);
  const failed = () => companionStatus().ports.filter((p) => !p.ok);
  const label = () => {
    if (!enabled()) return t("companion.offHint");
    if (okPorts().length === 0) return failed()[0]?.error ?? t("companion.notListening");
    return t("companion.listening", { ports: okPorts().join(", ") });
  };
  const tone = () => (!enabled() ? "muted-foreground" : okPorts().length === 0 ? "destructive" : "primary");
  return (
    <IconBtn
      testID="companion-toggle"
      icon="download"
      tone={tone()}
      disabled={props.readOnly}
      tooltip={tip(label(), undefined, "bottom")}
      onPress={() => setCompanionEnabled(!enabled())}
    />
  );
}

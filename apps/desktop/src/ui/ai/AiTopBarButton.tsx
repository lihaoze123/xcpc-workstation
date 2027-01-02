// Quiet top-bar `bot` toggle button for the built-in AI assistant (Phase 12C §6.1 / §6.2).
// Renders nothing when `aiEnabled() === false` (zero-trace guarantee).
// Always lives in the full-width TitleBar's trailing slot next to OS window controls.
// Right-click offers one-click 「关闭内置 AI 助手」.

import { View } from "nsh";
import { Menu as DesktopMenu } from "nsh/desktop";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { FOCUS_RING, tip } from "../kit";
import { aiEnabled, aiPanelOpen, aiRunning, setAiEnabled, toggleAiPanel } from "./aiStore";
import { colorTransition, CONTROL, RADIUS } from "../tokens";

export function AiTopBarButton() {
  return (
    <If when={aiEnabled()}>
      <View
        testID="ai-topbar-toggle"
        role="button"
        accessibilityLabel={t("ai.panel.toggle")}
        accessibilityState={{ selected: aiPanelOpen() }}
        tooltip={tip(t("ai.panel.toggle"), "mod+j")}
        onPress={toggleAiPanel}
        onContextMenu={(e) => {
          void DesktopMenu.popup(
            [
              {
                label: t("ai.panel.disableAction"),
                onSelect: () => setAiEnabled(false),
              },
            ],
            e.pagePosition,
          );
        }}
        class={
          aiPanelOpen()
            ? `bg-accent text-foreground ${FOCUS_RING}`
            : `hover:bg-muted active:bg-accent ${FOCUS_RING}`
        }
        style={{
          width: CONTROL.md,
          height: CONTROL.md,
          borderRadius: RADIUS.sm,
          alignItems: "center",
          justifyContent: "center",
          position: "relative",
          ...colorTransition(),
        }}
      >
        <Icon
          name="bot"
          size="md"
          tone={aiPanelOpen() ? "foreground" : "secondary-foreground"}
        />
        <If when={aiRunning() && !aiPanelOpen()}>
          <View
            testID="ai-topbar-running-dot"
            class="bg-secondary-foreground"
            style={{
              position: "absolute",
              top: 4,
              right: 4,
              width: 6,
              height: 6,
              borderRadius: RADIUS.full,
            }}
          />
        </If>
      </View>
    </If>
  );
}

// Quiet top-bar `bot` toggle button for the built-in AI assistant (Phase 12C §6.1 / §6.2).
// Renders nothing when `aiEnabled() === false` (zero-trace guarantee).
// When the AI panel is collapsed, lives in the main TitleBar's trailing slot.
// When the AI panel is expanded, moves to the panel's top chrome strip so it stays
// anchored at the window's top-right next to OS window controls (never jumping to the middle).
// Right-click offers one-click 「关闭内置 AI 助手」.

import { View } from "nsh";
import { Menu as DesktopMenu } from "nsh/desktop";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { FOCUS_RING, tip } from "../kit";
import { aiEnabled, aiPanelOpen, aiRunning, setAiEnabled, toggleAiPanel } from "../store";
import { colorTransition, CONTROL, RADIUS } from "../tokens";

export function AiTopBarButton(props: { inPanelChrome?: boolean } = {}) {
  const visible = () => {
    if (!aiEnabled()) return false;
    return props.inPanelChrome ? aiPanelOpen() : !aiPanelOpen();
  };

  return (
    <If when={visible()}>
      <View
        testID={props.inPanelChrome ? "ai-topbar-toggle-panel" : "ai-topbar-toggle"}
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
            class="bg-primary"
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

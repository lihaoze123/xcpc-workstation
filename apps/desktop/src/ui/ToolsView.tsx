// Tools space (`工具`, Phase 9D §5.3): only runs installed tools. The sidebar lists them; with
// none installed the space shows an empty state whose action opens Settings → Extensions.

import { batch, cleanup, computed, effect, Scroll, signal, Text, View } from "nsh";
import { t } from "./i18n";
import { Btn, FOCUS_RING, TruncText } from "./kit";
import { EmptyState, GUTTER, SidebarAction, SidebarToggle, Toolbar, WithSidebar } from "./layout";
import {
  activeToolId,
  activeToolMode,
  activeToolPayload,
  activeToolPluginId,
  openGetMore,
  pluginsRevision,
  preview,
  setSidebarOpen,
  sidebarOpen,
} from "./store";
import { HeadlessToolRunner } from "./tools/HeadlessToolRunner";
import { PluginWebView } from "./tools/PluginWebView";
import { parseJsonReport, type PluginToolGroup } from "./tools/types";
import { FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "./tokens";

function consumeInitialPayload(): unknown {
  const p = activeToolPayload();
  if (p !== undefined) {
    queueMicrotask(() => {
      if (activeToolPayload() === p) {
        activeToolPayload.set(undefined);
      }
    });
  }
  return p;
}

export function ToolsView(props: { active?: boolean }) {
  const toolGroups = computed<PluginToolGroup[]>(() => {
    void pluginsRevision();
    return parseJsonReport<PluginToolGroup[]>(preview.pluginListTools(), []);
  });

  const selectedPluginId = signal<string>("");

  // Unmount idle WebView2 plugin surfaces 15s after leaving Tools to reclaim GPU/renderer RAM
  // while keeping quick tab-switching back to Tools instant (plugin state persists in xcpc.storage).
  const webviewAlive = signal<boolean>(props.active !== false);
  let webviewUnloadTimer: ReturnType<typeof setTimeout> | undefined;
  effect(() => {
    clearTimeout(webviewUnloadTimer);
    webviewUnloadTimer = undefined;
    if (props.active !== false) {
      webviewAlive.set(true);
      return;
    }
    webviewUnloadTimer = setTimeout(() => {
      webviewUnloadTimer = undefined;
      webviewAlive.set(false);
      if (typeof preview.reclaimMemory === "function") {
        preview.reclaimMemory(false);
      }
    }, 15_000);
  });
  cleanup(() => clearTimeout(webviewUnloadTimer));

  // Sync external navigation requests (`openToolPlugin`) and keep selection valid when plugins change.
  effect(() => {
    const groups = toolGroups();
    const requested = activeToolPluginId();
    if (requested && groups.some((g) => g.plugin_id === requested)) {
      batch(() => {
        selectedPluginId.set(requested);
        activeToolPluginId.set(undefined);
        activeToolMode.set(undefined);
      });
      return;
    }

    if (groups.length === 0) {
      selectedPluginId.set("");
      return;
    }

    const cur = selectedPluginId();
    if (!cur || !groups.some((g) => g.plugin_id === cur)) {
      const first = groups[0];
      selectedPluginId.set(first?.plugin_id ?? "");
    }
  });

  const activeGroup = computed<PluginToolGroup | undefined>(() =>
    toolGroups().find((g) => g.plugin_id === selectedPluginId()),
  );

  const graphEditorEnabled = computed(() =>
    toolGroups().some((g) => g.plugin_id === "graph-editor" && g.has_ui),
  );

  const selectPlugin = (group: PluginToolGroup) => {
    batch(() => {
      selectedPluginId.set(group.plugin_id);
      activeToolId.set(undefined);
      activeToolPayload.set(undefined);
    });
  };

  const getTools = () => openGetMore("tool");

  return (
    <View testID="tools-view" style={{ flex: 1, flexDirection: "row", minHeight: 0 }} class="bg-card">
      <If
        when={toolGroups().length > 0}
        else={
          <EmptyState
            placement="panel"
            testID="tools-empty"
            icon="wrench"
            title={t("tools.emptyTitle")}
            hint={t("tools.emptyDesc")}
            action={
              <Btn
                testID="tools-empty-get"
                variant="primary"
                icon="download"
                label={t("tools.getTools")}
                onPress={getTools}
              />
            }
          />
        }
      >
        <WithSidebar
          open={sidebarOpen("tools")}
          testID="tools-sidebar"
          footer={
            <SidebarAction testID="tools-get-more" icon="download" label={t("tools.getTools")} onPress={getTools} />
          }
          sidebar={
            <Scroll style={{ flex: 1 }} contentStyle={{ padding: SPACE[8], gap: SPACE[4] }}>
              <Each of={toolGroups()} key={(g) => g.plugin_id}>
                {(group) => {
                  const isSelected = () => selectedPluginId() === group().plugin_id;
                  return (
                    <View
                      testID={`tool-item-${group().plugin_id}`}
                      onPress={() => selectPlugin(group())}
                      class={
                        isSelected()
                          ? `bg-accent ${FOCUS_RING}`
                          : `hover:bg-muted/70 active:bg-accent/60 ${FOCUS_RING}`
                      }
                      style={{
                        paddingLeft: SPACE[12],
                        paddingRight: SPACE[12],
                        paddingTop: SPACE[8],
                        paddingBottom: SPACE[8],
                        borderRadius: RADIUS.sm,
                        gap: SPACE[2],
                      }}
                    >
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                        <TruncText
                          style={{
                            fontSize: FONT_SIZE.body,
                            fontWeight: FONT_WEIGHT.semibold,
                            numberOfLines: 1,
                            textOverflow: "ellipsis",
                            flexShrink: 1,
                          }}
                          class={isSelected() ? "text-foreground" : "text-secondary-foreground"}
                        >
                          {group().plugin_name}
                        </TruncText>
                        <If when={Boolean(group().is_linked)}>
                          <View
                            class="bg-muted border border-border"
                            style={{ paddingLeft: SPACE[4], paddingRight: SPACE[4], borderRadius: RADIUS.xs, flexShrink: 0 }}
                          >
                            <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                              {t("tools.devLink")}
                            </Text>
                          </View>
                        </If>
                      </View>
                      <If when={Boolean(group().plugin_description)}>
                        <TruncText
                          style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.caption, numberOfLines: 2, textOverflow: "ellipsis" }}
                          class="text-muted-foreground"
                        >
                          {group().plugin_description}
                        </TruncText>
                      </If>
                    </View>
                  );
                }}
              </Each>
            </Scroll>
          }
        >
          <View style={{ flex: 1, minWidth: 0, minHeight: 0, flexDirection: "column" }}>
            <If when={activeGroup()}>
              {(group) => (
                <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
                  {/* Every tool gets the host 52pt Toolbar so the sidebar toggle always sits at its left end (G-3). */}
                  <Toolbar style={{ paddingRight: GUTTER }}>
                    <SidebarToggle
                      testID="tools-sidebar-toggle"
                      open={sidebarOpen("tools")}
                      onToggle={() => setSidebarOpen("tools", !sidebarOpen("tools"))}
                    />
                    <TruncText
                      style={{ ...TYPE.strong, numberOfLines: 1, textOverflow: "ellipsis" }}
                      class="text-foreground"
                    >
                      {group().plugin_name}
                    </TruncText>
                  </Toolbar>

                  {/* Render interactive UI (`ui.html`) if available, otherwise headless (`index.js`) runner */}
                  <View style={{ flex: 1, minWidth: 0, minHeight: 0, flexDirection: "column" }}>
                    <If
                      when={group().has_ui}
                      else={
                        <Each of={[group()]} key={(g) => g.plugin_id}>
                          {(g) => (
                            <HeadlessToolRunner
                              group={g()}
                              initialToolId={activeToolId()}
                              initialInputs={activeToolPayload()}
                              graphEditorEnabled={graphEditorEnabled()}
                            />
                          )}
                        </Each>
                      }
                    >
                      <If when={webviewAlive()}>
                        <Each of={[group()]} key={(g) => g.plugin_id}>
                          {(g) => (
                            <PluginWebView
                              pluginId={g().plugin_id}
                              getInitialPayload={consumeInitialPayload}
                            />
                          )}
                        </Each>
                      </If>
                    </If>
                  </View>
                </View>
              )}
            </If>
          </View>
        </WithSidebar>
      </If>
    </View>
  );
}

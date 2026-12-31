// Headless test harness for SettingsView grouped navigation, quick search, and PracticePane editor config.

import { mount, signal, Text, View } from "nsh";
import type { EditorSetupResultJs } from "xcpc-workstation/native";
import { languagePref } from "./i18n";
import { PracticePane } from "./practice/PracticeSettings";
import { SettingsView } from "./SettingsView";
import { navHidden, settingsSection } from "./store/navigation";
import { info } from "./store/workspace";
import { ToastHost } from "./Toast";
import { FONT_SIZE, SPACE } from "./tokens";

languagePref.set("en");
navHidden.set([]);
settingsSection.set("workspace");
info.set({ ...info(), root: "/tmp/my-xcpc-ws", readOnly: false });

export default function SettingsSearchHarness() {
  const mode = signal<"settings" | "practice">("settings");
  const lastAction = signal("none");

  const envSetup = async (targetDir?: string | null, editor?: string | null): Promise<EditorSetupResultJs> => {
    lastAction.set(`editor_setup:${editor ?? "all"}:${targetDir ?? ""}`);
    const dir = targetDir ?? "/tmp/my-xcpc-ws";
    return {
      ok: true,
      report: {
        targetDir: dir,
        target: editor ?? "all",
        std: "cpp20",
        files: [
          { path: `${dir}/.vscode/tasks.json`, relativePath: ".vscode/tasks.json", status: "created" },
          { path: `${dir}/.clangd`, relativePath: ".clangd", status: "updated" },
          { path: `${dir}/compile_flags.txt`, relativePath: "compile_flags.txt", status: "unchanged" },
        ],
      },
    };
  };

  return (
    <View style={{ flex: 1 }} class="bg-card">
      <View style={{ flexDirection: "row", gap: SPACE[8], padding: SPACE[4] }}>
        <View
          testID="harness-mode-practice"
          onPress={() => mode.set("practice")}
          style={{ width: SPACE[8], height: SPACE[8] }}
        />
        <View
          testID="harness-mode-settings"
          onPress={() => mode.set("settings")}
          style={{ width: SPACE[8], height: SPACE[8] }}
        />
        <Text testID="harness-active-section" style={{ fontSize: FONT_SIZE.micro }}>
          {`section:${settingsSection()}`}
        </Text>
        <Text testID="harness-last-action" style={{ fontSize: FONT_SIZE.micro }}>
          {lastAction()}
        </Text>
      </View>
      <If
        when={mode() === "settings"}
        else={
          <View style={{ flex: 1, padding: SPACE[16] }}>
            <PracticePane envSetup={envSetup} workspaceRoot={() => "/tmp/my-xcpc-ws"} />
          </View>
        }
      >
        <SettingsView active />
      </If>
      <ToastHost />
    </View>
  );
}

mount(SettingsSearchHarness);

// Headless test harness for `SettingsView.test.tsx` (AppearancePane merged sections: theme, sidebar, editor).

import { mount, Scroll, signal, Text, View } from "nsh";
import { languagePref } from "./i18n";
import { AppearancePane } from "./SettingsView";
import { navHidden } from "./store/navigation";
import { info } from "./store/workspace";
import {
  activeThemePreset,
  DEFAULT_EDITOR_FONT_SIZE,
  DEFAULT_EDITOR_LIGATURES,
  DEFAULT_EDITOR_LINE_HEIGHT,
  hasCustomColorOverrides,
  setEditorFontSize,
  setEditorLigatures,
  setEditorLineHeight,
  type ThemePresetId,
} from "./theme";
import { FONT_SIZE, SPACE } from "./tokens";

// Pin locale and defaults so headless tests do not depend on CI environment.
languagePref.set("zh-CN");
activeThemePreset.set("default");
hasCustomColorOverrides.set(false);
setEditorFontSize(DEFAULT_EDITOR_FONT_SIZE);
setEditorLineHeight(DEFAULT_EDITOR_LINE_HEIGHT);
setEditorLigatures(DEFAULT_EDITOR_LIGATURES);
navHidden.set([]);
info.set({ ...info(), root: "/tmp/ws" });

export default function SettingsTestHarness() {
  const lastSelected = signal<string>("");
  const failNext = signal<boolean>(false);

  const onSelectPreset = (id: ThemePresetId) => {
    lastSelected.set(id);
    if (failNext()) {
      return { ok: false, code: "io", error: "disk full" };
    }
    activeThemePreset.set(id);
    return { ok: true };
  };

  return (
    <View style={{ flex: 1, padding: SPACE[16], gap: SPACE[12] }} class="bg-card">
      <View style={{ flexDirection: "row", gap: SPACE[8] }}>
        <View
          testID="harness-toggle-custom-overrides"
          onPress={() => hasCustomColorOverrides.set(!hasCustomColorOverrides())}
          style={{ width: 8, height: 8 }}
        />
        <View
          testID="harness-toggle-locale"
          onPress={() => languagePref.set(languagePref() === "zh-CN" ? "en" : "zh-CN")}
          style={{ width: 8, height: 8 }}
        />
        <View
          testID="harness-toggle-fail"
          onPress={() => failNext.set(!failNext())}
          style={{ width: 8, height: 8 }}
        />
        <Text testID="harness-last-selected" style={{ fontSize: FONT_SIZE.micro }}>
          {lastSelected()}
        </Text>
      </View>
      <Scroll style={{ flex: 1 }}>
        <AppearancePane onSelectPreset={onSelectPreset} />
      </Scroll>
    </View>
  );
}

mount(SettingsTestHarness);

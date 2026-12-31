// Headless harness for Settings → 侧栏 (`NavLayoutPane`, Phase 10 §1.2).

import { mount, View } from "nsh";
import { languagePref } from "./i18n";
import { NavLayoutPane } from "./NavLayoutPane";
import { info } from "./store/workspace";
import { SPACE } from "./tokens";

languagePref.set("zh-CN");
// A workspace is open so every space can show.
info.set({ ...info(), root: "/tmp/ws" });

export default function NavLayoutHarness() {
  return (
    <View style={{ flex: 1, padding: SPACE[16] }} class="bg-card">
      <NavLayoutPane />
    </View>
  );
}

mount(NavLayoutHarness);

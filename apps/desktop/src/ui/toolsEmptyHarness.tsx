// Headless harness for `tools.test.tsx` (Phase 9D §5.3): the Tools space with no tool plugins
// installed, plus a probe line showing which「获取更多」dialog「获取工具」asked for.

import "./theme";
import { mount, Text, View } from "nsh";
import { languagePref } from "./i18n";
import { getMoreScope } from "./store/navigation";
import { ToolsView } from "./ToolsView";

languagePref.set("zh-CN");

function App() {
  return (
    <View style={{ flex: 1, flexDirection: "column" }}>
      <Text testID="probe">{`get-more/${getMoreScope()?.category ?? "closed"}`}</Text>
      <View style={{ flex: 1, flexDirection: "row" }}>
        <ToolsView active />
      </View>
    </View>
  );
}

mount(App);

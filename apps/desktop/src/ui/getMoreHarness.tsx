// Headless harness for `tools.test.tsx` (Phase 9D §5.2): the shared「获取更多」dialog over a
// seeded catalog (no network), with buttons that reopen it for each scope.

import "./theme";
import { mount, View } from "nsh";
import type { PluginsOverviewJs } from "xcpc-workstation/native";
import { catalogItems, type CatalogEntryItem } from "./extensionCatalog";
import { GetMoreModal } from "./GetMoreModal";
import { languagePref } from "./i18n";
import { Btn } from "./kit";
import { openGetMore } from "./store/navigation";
import { cachedPluginsOverview } from "./store/plugins";
import { SPACE } from "./tokens";

languagePref.set("zh-CN");

const entry = (id: string, capabilities: string[], provides: string[] = []): CatalogEntryItem => ({
  repoUrl: "https://repo.example/index.json",
  repoName: "Example",
  entry: {
    id,
    name: `Name ${id}`,
    version: "1.0.0",
    description: `Description ${id}`,
    downloadUrl: `https://repo.example/${id}.zip`,
    sha256: "00",
    capabilities,
    hasUi: false,
    official: true,
    provides,
  },
});

const installed = (id: string, enabled: boolean) => ({
  id,
  name: `Name ${id}`,
  version: "1.0.0",
  description: `Description ${id}`,
  origin: "local",
  enabled,
  pendingTrust: false,
  capabilities: ["tool"],
  domains: [],
  credentials: [],
  provides: [],
  sourceRepo: "https://repo.example/index.json",
});

catalogItems.set([
  entry("nav-pack", ["info_source"], ["nav"]),
  entry("feed-pack", ["info_source"], ["feed"]),
  entry("board-pack", ["info_source"], ["board"]),
  entry("legacy-info", ["info_source"]),
  entry("calc", ["tool"]),
  entry("calc-disabled", ["tool"]),
]);
cachedPluginsOverview.set({
  repos: [{ url: "https://repo.example/index.json", name: "Example" }],
  plugins: [installed("calc", true), installed("calc-disabled", false)],
  autoSyncOnStartup: false,
} as unknown as PluginsOverviewJs);

function App() {
  return (
    <View style={{ flex: 1, flexDirection: "row", gap: SPACE[8], padding: SPACE[8], alignItems: "flex-start" }}>
      <Btn testID="open-feed" label="feed" onPress={() => openGetMore("info", "feed")} />
      <Btn testID="open-board" label="board" onPress={() => openGetMore("info", "board")} />
      <Btn testID="open-tool" label="tool" onPress={() => openGetMore("tool")} />
      <GetMoreModal />
    </View>
  );
}

mount(App);

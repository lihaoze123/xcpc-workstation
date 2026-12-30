// Headless test harness for the info source manager (Phase 9D §4.5): one source of each kind, the
// directory one from a plugin; the dialog opens on 动态 as if from that segment.

import { mount, View } from "nsh";
import type { InfoSourceJs } from "xcpc-workstation/native";
import { languagePref } from "./i18n";
import { SourceManagerModal } from "./info/SourceManagerModal";

languagePref.set("zh-CN");

const base = { enabled: true, ttlSeconds: 1800, consecutiveFailures: 0, createdAt: 1700000000 };

const SOURCES: InfoSourceJs[] = [
  { ...base, id: "feed-1", kind: "feed_url", name: "选手博客", url: "https://blog.example.com/feed.xml" },
  { ...base, id: "nav-1", kind: "plugin_nav", name: "ACMer.info", pluginId: "acmer-info" },
  { ...base, id: "board-1", kind: "xcpcio_board", name: "XCPCIO 榜单", url: "https://board.xcpcio.com/" },
];

const noop = () => {};

export default function InfoSourcesTestHarness() {
  return (
    <View style={{ flex: 1 }} class="bg-card">
      <SourceManagerModal open initialMode="feed" onClose={noop} sources={SOURCES} onChanged={noop} onGetMore={noop} />
    </View>
  );
}

mount(InfoSourcesTestHarness);

// Headless test harness for SnippetStudio and TrdStudio layered Escape dismissal.

import { mount, signal, Storage, Text, View } from "nsh";
import { languagePref } from "../i18n";
import "../theme";
import { ToastHost } from "../Toast";
import { FONT_SIZE, SPACE } from "../tokens";
import { preview } from "../store/bridge";
import { activeSnippetStudio, activeTrdStudio } from "./snippetsStore";
import { SnippetStudio } from "./SnippetStudio";
import { TrdStudio } from "./TrdStudio";

languagePref.set("zh-CN");

// Stub snippet/TRD preview methods so the studios mount deterministically in headless tests.
const prevAny = preview as unknown as Record<string, unknown>;
prevAny.listTrds = () => ({ ok: true, trds: [] });
prevAny.listSnippets = () => ({ ok: true, data: { snippets: [] } });
prevAny.listTrdTemplatesJson = () =>
  JSON.stringify({
    default: "trd-compact",
    templates: [{ id: "trd-compact", name: "Compact", options: [] }],
  });
prevAny.trdExportStatus = () => ({ exported: false });
prevAny.loadSnippet = (slug: string) => ({
  ok: true,
  data: {
    status: "unverified",
    detail: {
      meta: {
        slug,
        title: "ModInt",
        tags: ["math"],
        timeComplexity: "O(1)",
        spaceComplexity: "O(1)",
        description: "Modular arithmetic",
        verify: [],
      },
      code: { text: "struct Mint {};", language: "cpp" },
      notes: { text: "Notes" },
    },
  },
});
prevAny.saveSnippet = () => ({ ok: true });
prevAny.loadTrd = (id: string) => ({
  ok: true,
  data: {
    preflight: [],
    detail: {
      meta: {
        id,
        name: "ICPC 2026 TRD",
        author: "Team",
        date: "2026-12-08",
        template: "trd-compact",
        frozen: false,
        archived: false,
        chapters: [{ title: "Math", items: [] }],
      },
    },
  },
});

export default function StudioEscapeHarness() {
  const mode = signal<string | null>(null);
  void Storage.getItem("mode").then((m) => {
    const resolved = m ?? "snippet";
    if (resolved === "snippet") {
      activeSnippetStudio.set("modint");
      activeTrdStudio.set(undefined);
    } else {
      activeSnippetStudio.set(undefined);
      activeTrdStudio.set("trd-2026");
    }
    mode.set(resolved);
  });

  return (
    <View style={{ flex: 1, flexDirection: "column" }} class="bg-background">
      <View style={{ flexDirection: "row", gap: SPACE[8], padding: SPACE[8] }}>
        <View testID="harness-blur" onPress={() => {}} style={{ width: 12, height: 12 }} />
        <Text testID="harness-snippet-open" style={{ fontSize: FONT_SIZE.micro }}>
          {`snippet:${activeSnippetStudio() ?? "closed"}`}
        </Text>
        <Text testID="harness-trd-open" style={{ fontSize: FONT_SIZE.micro }}>
          {`trd:${activeTrdStudio() ?? "closed"}`}
        </Text>
      </View>
      <View style={{ flex: 1, minHeight: 0 }}>
        <If when={mode() === "snippet"}>
          <SnippetStudio active={Boolean(activeSnippetStudio())} />
        </If>
        <If when={mode() === "trd"}>
          <TrdStudio active={Boolean(activeTrdStudio())} />
        </If>
      </View>
      <ToastHost />
    </View>
  );
}

mount(() => <StudioEscapeHarness />);

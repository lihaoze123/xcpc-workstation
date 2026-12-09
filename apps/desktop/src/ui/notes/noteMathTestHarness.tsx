// Headless harness for verifying NoteMarkdownView & NotesView inline/block KaTeX rendering (B32/B38).

import { mount, signal, Text, View } from "nsh";
import { languagePref } from "../i18n";
import type { FeedRenderDoc } from "../info/types";
import { info } from "../store";
import { SPACE } from "../tokens";
import { NoteMarkdownView } from "./noteImages";
import { setNotesBridgeOverride } from "./notesBridge";
import { NotesView } from "./NotesView";
import type { NoteView } from "./types";

languagePref.set("zh-CN");
info.set({ ...info(), root: "/tmp/ws", readOnly: false });

const DOC: FeedRenderDoc = {
  blocks: [
    {
      type: "paragraph",
      content: [
        { type: "text", text: "在 [[cf:2025D]] 中，状态转移只依赖当前已分配的总点数 " },
        { type: "math", tex: "k" },
        { type: "text", text: " 与智力值 " },
        { type: "math", tex: "i" },
        { type: "text", text: "：" },
      ],
    },
    {
      type: "math",
      tex: "dp[i] \\leftarrow dp[i] + \\text{diff}[i]",
    },
    {
      type: "paragraph",
      content: [
        { type: "text", text: "关键在于把区间加拆成差分数组，在遇到 " },
        { type: "code", code: "0" },
        { type: "text", text: "（新能力点）时统一做一次前缀和即可将复杂度压到 " },
        { type: "math", tex: "O(m^2 + n)" },
        { type: "text", text: "。" },
      ],
    },
  ],
};

const MATH_NOTE: NoteView = {
  id: "20261209-math",
  created: "2026-12-09T10:00:00+08:00",
  updated: "2026-12-09T10:00:00+08:00",
  links: { problems: ["codeforces:2025D"] },
  tags: ["dp"],
  pinned: false,
  body: "在 [[cf:2025D]] 中，状态转移只依赖当前已分配的总点数 $k$ 与智力值 $i$：\n\n$$dp[i] \\leftarrow dp[i] + \\text{diff}[i]$$\n\n关键在于把区间加拆成差分数组，在遇到 `0`（新能力点）时统一做一次前缀和即可将复杂度压到 $O(m^2 + n)$。",
  render: DOC,
};

const ok = (value: unknown) => ({ ok: true, reportJson: JSON.stringify(value) });

setNotesBridgeOverride({
  notesList: () =>
    ok({
      notes: [MATH_NOTE],
      total: 1,
      all: 1,
      pinned: 0,
      tags: [{ tag: "dp", count: 1 }],
      labels: { "problems:codeforces:2025D": { label: "CF 2025D" } },
    }),
  notesLinkCounts: () => ok({}),
  notesLinkCandidates: () => ok({ groups: [] }),
});

export default function NoteMathHarness() {
  const stageVisible = signal(false);
  return (
    <View style={{ flex: 1, padding: SPACE[16], gap: SPACE[12] }} class="bg-card">
      <View testID="toggle-hidden-stage" onPress={() => stageVisible.set(!stageVisible())}>
        <Text>{stageVisible() ? "HideStage" : "ShowStage"}</Text>
      </View>
      <View testID="note-math-host">
        <NoteMarkdownView doc={() => DOC} maxWidth={720} />
      </View>
      <View testID="notes-space-stage" style={{ flex: 1, minHeight: 0, display: stageVisible() ? "flex" : "none" }}>
        <NotesView active={stageVisible()} />
      </View>
    </View>
  );
}

mount(NoteMathHarness);

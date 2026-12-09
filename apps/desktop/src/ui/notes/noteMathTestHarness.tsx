// Headless harness for verifying NoteMarkdownView inline & block KaTeX rendering (B32).

import { mount, View } from "nsh";
import { languagePref } from "../i18n";
import type { FeedRenderDoc } from "../info/types";
import { SPACE } from "../tokens";
import { NoteMarkdownView } from "./noteImages";

languagePref.set("zh-CN");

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

export default function NoteMathHarness() {
  return (
    <View style={{ flex: 1, padding: SPACE[16] }} class="bg-card">
      <View testID="note-math-host">
        <NoteMarkdownView doc={() => DOC} maxWidth={720} />
      </View>
    </View>
  );
}

mount(NoteMathHarness);

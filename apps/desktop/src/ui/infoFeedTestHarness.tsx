// Minimal headless test harness for the feed reader's body (Phase 9D §4.2): a Core-rendered
// article in a `TextView` (title kept, formulas, a blocked image card) and the empty fallback.

import { mount, Scroll, View } from "nsh";
import type { FeedRenderDocJs } from "xcpc-workstation/native";
import { languagePref } from "./i18n";
import { FeedReaderBody } from "./info/FeedView";
import { SPACE } from "./tokens";

languagePref.set("zh-CN");

const article: FeedRenderDocJs = {
  blocks: [
    { type: "heading", level: 1, content: [{ type: "text", text: "Round 1 题解" }] },
    {
      type: "paragraph",
      content: [
        { type: "text", text: "复杂度为 " },
        { type: "math", tex: "O(n \\log n)" },
        { type: "text", text: "，见 " },
        { type: "link", url: "https://example.com/p/A", content: [{ type: "text", text: "原题" }] },
        { type: "text", text: "。" },
      ],
    },
    { type: "math", tex: "\\sum_{i=1}^n i" },
    {
      type: "list",
      items: [
        {
          children: [
            { type: "paragraph", content: [{ type: "text", text: "外层" }] },
            { type: "list", items: [{ children: [{ type: "paragraph", content: [{ type: "text", text: "内层" }] }] }] },
          ],
        },
      ],
    },
    {
      type: "paragraph",
      content: [{ type: "custom", name: "blockedImage", attributes: { label: "线段树示意", url: "https://cdn.example.org/t.png" } }],
    },
  ],
};

export default function InfoFeedTestHarness() {
  return (
    <View style={{ flex: 1 }} class="bg-card">
      <Scroll style={{ flex: 1, padding: SPACE[16] }}>
        <View style={{ gap: SPACE[24] }}>
          <FeedReaderBody render={article} fallbackUrl="https://example.com/post/1" />
          <FeedReaderBody render={{ blocks: [] }} fallbackUrl="https://example.com/post/2" />
        </View>
      </Scroll>
    </View>
  );
}

mount(InfoFeedTestHarness);

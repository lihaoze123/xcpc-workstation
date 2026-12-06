import { describe, expect, test } from "nsh/test";
import { markdownToRichDoc, richDocToMarkdown } from "./markdownCodec";

// The codec's cases live with it in Rust (`xcpc-convert` `rich_doc::tests`); these check the bridge.
describe("markdownCodec bridge", () => {
  test("reads and writes through the Rust Core", () => {
    const src = "## 思路\n\n复杂度 $O(n \\log n)$，见 **二分**。\n\n- [x] 写完\n- [ ] 补题";
    const doc = markdownToRichDoc(src);
    expect(doc.content?.map((n) => n.type)).toEqual(["heading", "paragraph", "taskList"]);
    expect(richDocToMarkdown(doc)).toBe(src);
  });

  test("tags only when asked, and an empty text is one empty paragraph", () => {
    const tagged = markdownToRichDoc("复盘 #dp", { parseInlineTags: true });
    expect(tagged.content?.[0].content?.[1]).toEqual({ type: "inlineTag", attrs: { tag: "dp" } });
    expect(markdownToRichDoc("复盘 #dp").content?.[0].content).toEqual([{ type: "text", text: "复盘 #dp" }]);
    expect(markdownToRichDoc("")).toEqual({ type: "doc", content: [{ type: "paragraph" }] });
    expect(richDocToMarkdown({ type: "doc", content: [{ type: "paragraph" }] })).toBe("");
  });
});

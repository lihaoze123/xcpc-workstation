import { createRichEditor } from "nsh/base";
import { describe, expect, test } from "nsh/test";
import { buildEditorExtensions, matchInlineMathRule } from "./extensions";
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

  test("RichEditor accepts inline code combined with bold, italic, strike, and link marks", () => {
    const src =
      "- **`int` 溢出**：用 `int` 读入。\n- *`double`*、~~`float`~~、[`long long`](https://example.com)。";
    const doc = markdownToRichDoc(src);
    const session = createRichEditor({
      extensions: buildEditorExtensions({ mode: "block" }),
      doc,
      editable: true,
    });
    try {
      expect(richDocToMarkdown(session.getJSON())).toBe(src);
    } finally {
      session.dispose();
    }
  });
});

describe("matchInlineMathRule", () => {
  test("matches valid inline formulas", () => {
    expect(matchInlineMathRule("复杂度 $O(n \\log n)$")).toBe("O(n \\log n)");
    expect(matchInlineMathRule("$a + b = c$")).toBe("a + b = c");
    expect(matchInlineMathRule("$10^9 + 7$")).toBe("10^9 + 7");
    expect(matchInlineMathRule("$0$")).toBe("0");
    expect(matchInlineMathRule("$\\text{答案}$")).toBe("\\text{答案}");
  });

  test("rejects currency amounts, whitespace boundaries, and escaped dollars", () => {
    expect(matchInlineMathRule("价格 $100 和 $")).toBe(null);
    expect(matchInlineMathRule("price is $5 to $")).toBe(null);
    expect(matchInlineMathRule("价格 $5,$")).toBe(null);
    expect(matchInlineMathRule("价格 $5/$")).toBe(null);
    expect(matchInlineMathRule("价格 $5-$")).toBe(null);
    expect(matchInlineMathRule("预算 $100到$")).toBe(null);
    expect(matchInlineMathRule("预算 $100元、$")).toBe(null);
    expect(matchInlineMathRule("转义 \\$x$")).toBe(null);
    expect(matchInlineMathRule("转义 $x\\$")).toBe(null);
    expect(matchInlineMathRule("$$x$")).toBe(null);
    expect(matchInlineMathRule("$ x$")).toBe(null);
    expect(matchInlineMathRule("$x $")).toBe(null);
    expect(matchInlineMathRule("$x$", "5")).toBe(null);
  });
});

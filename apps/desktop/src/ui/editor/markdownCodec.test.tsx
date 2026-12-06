import { describe, expect, test } from "nsh/test";
import type { RichNodeJSON } from "nsh/base";
import { markdownToRichDoc, richDocToMarkdown } from "./markdownCodec";

function roundtrip(src: string): string {
  return richDocToMarkdown(markdownToRichDoc(src));
}

function assertIdempotent(src: string): string {
  const once = roundtrip(src);
  const twice = roundtrip(once);
  expect(twice).toBe(once);
  return once;
}

describe("markdownCodec: empty document protection", () => {
  test("empty and whitespace-only markdown return a valid doc with one empty paragraph", () => {
    for (const input of ["", "   ", "\n\n", "  \t \r\n \n "]) {
      const doc = markdownToRichDoc(input);
      expect(doc).toEqual({ type: "doc", content: [{ type: "paragraph" }] });
      expect(richDocToMarkdown(doc)).toBe("");
    }
  });

  test("serializing docs with only an empty paragraph or empty content returns empty string", () => {
    expect(richDocToMarkdown({ type: "doc", content: [{ type: "paragraph" }] })).toBe("");
    expect(richDocToMarkdown({ type: "doc", content: [{ type: "paragraph", content: [] }] })).toBe("");
    expect(richDocToMarkdown({ type: "doc", content: [] })).toBe("");
  });
});

describe("markdownCodec: headings H1–H6", () => {
  test("parses and roundtrips headings level 1 through 6 with inline math and marks", () => {
    const src = [
      "# 一级标题",
      "",
      "## 输入格式",
      "",
      "### Subtask $k$ **约束**",
      "",
      "#### 四级标题 `code`",
      "",
      "##### Five ###",
      "",
      "###### Six",
    ].join("\n");

    const doc = markdownToRichDoc(src);
    expect(doc.content?.map((n) => n.type)).toEqual([
      "heading",
      "heading",
      "heading",
      "heading",
      "heading",
      "heading",
    ]);
    expect(doc.content?.map((n) => n.attrs?.level)).toEqual([1, 2, 3, 4, 5, 6]);
    // Closing hashes stripped on H5
    expect(doc.content?.[4].content).toEqual([{ type: "text", text: "Five" }]);

    const out = assertIdempotent(src);
    expect(out).toContain("# 一级标题");
    expect(out).toContain("### Subtask $k$ **约束**");
    expect(out).toContain("##### Five");
    expect(out).toContain("###### Six");
  });
});

describe("markdownCodec: inline marks, links, and hard breaks", () => {
  test("parses and roundtrips bold, italic, strike, highlight, code, and links", () => {
    const src =
      "**粗体**、*斜体*、***粗斜体***、~~删除线~~、==高亮==、`inline_code` 与 [OI Wiki](https://oi-wiki.org \"算法指南\")。";
    const doc = markdownToRichDoc(src);
    const para = doc.content?.[0];
    expect(para?.type).toBe("paragraph");

    const marks = (para?.content ?? [])
      .filter((n) => n.type === "text" && n.marks && n.marks.length > 0)
      .map((n) => ({ text: n.text, marks: n.marks }));

    expect(marks).toContainEqual({ text: "粗体", marks: [{ type: "bold" }] });
    expect(marks).toContainEqual({ text: "斜体", marks: [{ type: "italic" }] });
    expect(marks).toContainEqual({ text: "删除线", marks: [{ type: "strike" }] });
    expect(marks).toContainEqual({ text: "高亮", marks: [{ type: "highlight" }] });
    expect(marks).toContainEqual({ text: "inline_code", marks: [{ type: "code" }] });
    expect(marks).toContainEqual({
      text: "OI Wiki",
      marks: [{ type: "link", attrs: { href: "https://oi-wiki.org", title: "算法指南" } }],
    });

    const out = assertIdempotent(src);
    expect(out).toBe(src);
  });

  test("handles nested marks, intraword underscores, and backticks inside inline code", () => {
    const src = "**hello *world*!** and foo_bar_baz and ``a ` b`` and [**bold link**](https://example.com)";
    const doc = markdownToRichDoc(src);
    const inline = doc.content?.[0].content ?? [];

    // foo_bar_baz must stay plain text (no italic mark)
    const plainSnake = inline.find((n) => n.type === "text" && n.text?.includes("foo_bar_baz"));
    expect(plainSnake).toBeDefined();
    expect(plainSnake?.marks).toBeUndefined();

    // Double-backtick inline code preserves inner backtick
    const codeNode = inline.find((n) => n.type === "text" && n.marks?.some((m) => m.type === "code"));
    expect(codeNode?.text).toBe("a ` b");

    const out = assertIdempotent(src);
    expect(out).toContain("**hello *world*!**");
    expect(out).toContain("foo_bar_baz");
    expect(out).toContain("``a ` b``");
    expect(out).toContain("[**bold link**](https://example.com)");
  });

  test("parses both two-space and trailing-backslash hard breaks", () => {
    const srcSpaces = "第一行  \n第二行";
    const srcSlash = "第一行\\\n第二行";

    const doc1 = markdownToRichDoc(srcSpaces);
    const doc2 = markdownToRichDoc(srcSlash);
    expect(doc1).toEqual(doc2);
    expect(doc1.content?.[0].content).toEqual([
      { type: "text", text: "第一行" },
      { type: "hardBreak" },
      { type: "text", text: "第二行" },
    ]);

    expect(assertIdempotent(srcSpaces)).toBe("第一行\\\n第二行");
    expect(assertIdempotent(srcSlash)).toBe("第一行\\\n第二行");
  });
});

describe("markdownCodec: lists, task lists, blockquotes, horizontal rules", () => {
  test("parses and roundtrips nested bullet and ordered lists with custom start", () => {
    const src = [
      "- 外层项 A",
      "  - 内层项 A1",
      "  - 内层项 A2",
      "- 外层项 B",
      "  3. 有序子项 3",
      "  4. 有序子项 4",
    ].join("\n");

    const doc = markdownToRichDoc(src);
    expect(doc.content?.length).toBe(1);
    const outer = doc.content![0];
    expect(outer.type).toBe("bulletList");
    expect(outer.content?.length).toBe(2);

    const firstItem = outer.content![0];
    expect(firstItem.content?.[0].type).toBe("paragraph");
    expect(firstItem.content?.[1].type).toBe("bulletList");

    const secondItem = outer.content![1];
    expect(secondItem.content?.[1].type).toBe("orderedList");
    expect(secondItem.content?.[1].attrs?.start).toBe(3);

    const out = assertIdempotent(src);
    expect(out).toBe(src);
  });

  test("parses and roundtrips task lists with checked and unchecked items", () => {
    const src = [
      "- [ ] 编写 validator",
      "- [x] 校验全部样例",
      "- [X] 生成 PDF 题面",
    ].join("\n");

    const doc = markdownToRichDoc(src);
    expect(doc.content?.length).toBe(1);
    const list = doc.content![0];
    expect(list.type).toBe("taskList");
    expect(list.content?.map((n) => n.type)).toEqual(["taskItem", "taskItem", "taskItem"]);
    expect(list.content?.map((n) => n.attrs?.checked)).toEqual([false, true, true]);

    const out = assertIdempotent(src);
    expect(out).toBe("- [ ] 编写 validator\n- [x] 校验全部样例\n- [x] 生成 PDF 题面");
  });

  test("parses blockquotes and horizontal rules without confusing HR with bullet list", () => {
    const src = [
      "> 注意：$1 \\le n \\le 10^5$。",
      ">",
      "> > 嵌套引用",
      "",
      "---",
      "",
      "- - -",
      "",
      "***",
    ].join("\n");

    const doc = markdownToRichDoc(src);
    expect(doc.content?.map((n) => n.type)).toEqual([
      "blockquote",
      "horizontalRule",
      "horizontalRule",
      "horizontalRule",
    ]);
    expect(doc.content?.[0].content?.[1].type).toBe("blockquote");

    assertIdempotent(src);
  });
});

describe("markdownCodec: code blocks (cpp, typst, dynamic fence)", () => {
  test("preserves language info string for cpp and typst blocks", () => {
    const src = [
      "```cpp",
      "#include <bits/stdc++.h>",
      "int main() { return 0; }",
      "```",
      "",
      "```typst",
      "#import \"@preview/cetz:0.3.2\"",
      "#cetz.canvas({",
      "  import cetz.draw: *",
      "  circle((0, 0), radius: 1)",
      "})",
      "```",
    ].join("\n");

    const doc = markdownToRichDoc(src);
    expect(doc.content?.length).toBe(2);
    expect(doc.content?.[0]).toEqual({
      type: "codeBlock",
      attrs: { language: "cpp" },
      content: [{ type: "text", text: "#include <bits/stdc++.h>\nint main() { return 0; }" }],
    });
    expect(doc.content?.[1].attrs?.language).toBe("typst");

    const out = assertIdempotent(src);
    expect(out).toBe(src);
  });

  test("uses longer backtick fence when code content contains triple backticks", () => {
    const doc: RichNodeJSON = {
      type: "doc",
      content: [
        {
          type: "codeBlock",
          attrs: { language: "markdown" },
          content: [{ type: "text", text: "```cpp\nint x = 1;\n```" }],
        },
      ],
    };

    const md = richDocToMarkdown(doc);
    expect(md.startsWith("````markdown\n")).toBe(true);
    expect(md.endsWith("\n````")).toBe(true);

    const reparsed = markdownToRichDoc(md);
    expect(reparsed).toEqual(doc);
    assertIdempotent(md);
  });

  test("handles empty code blocks without emitting empty text nodes", () => {
    const src = "```python\n```";
    const doc = markdownToRichDoc(src);
    expect(doc.content?.[0]).toEqual({
      type: "codeBlock",
      attrs: { language: "python" },
    });
    expect(assertIdempotent(src)).toBe(src);
  });
});

describe("markdownCodec: inline math and block math", () => {
  test("parses inline math while skipping escaped dollars, inline code, and currency", () => {
    const src =
      "公式 $a + b = c$，代码 `$x + y$`，转义 \\$100 与 \\$x\\$，货币 $100 和 $200，空格 $ 100 $。";
    const doc = markdownToRichDoc(src);
    const inline = doc.content?.[0].content ?? [];

    const mathNodes = inline.filter((n) => n.type === "inlineMath");
    expect(mathNodes).toEqual([{ type: "inlineMath", attrs: { latex: "a + b = c" } }]);

    const codeNodes = inline.filter((n) => n.type === "text" && n.marks?.some((m) => m.type === "code"));
    expect(codeNodes.map((n) => n.text)).toEqual(["$x + y$"]);

    const out = assertIdempotent(src);
    const reparsed = markdownToRichDoc(out);
    const reparsedMath = (reparsed.content?.[0].content ?? []).filter((n) => n.type === "inlineMath");
    expect(reparsedMath).toEqual([{ type: "inlineMath", attrs: { latex: "a + b = c" } }]);
  });

  test("handles escaped dollar inside inline math and currency without false match", () => {
    const src = "价格 $100+$200 不应匹配，而 $\\$100$ 是合法公式。";
    const doc = markdownToRichDoc(src);
    const mathNodes = (doc.content?.[0].content ?? []).filter((n) => n.type === "inlineMath");
    expect(mathNodes).toEqual([{ type: "inlineMath", attrs: { latex: "\\$100" } }]);
    assertIdempotent(src);
  });

  test("parses single-line and multi-line block math including cases and bmatrix", () => {
    const src = [
      "$$E = mc^2$$",
      "",
      "$$",
      "f(n) = \\begin{cases}",
      "  1 & n = 0, \\\\",
      "  n \\cdot f(n - 1) & n > 0.",
      "\\end{cases}",
      "$$",
      "",
      "$$",
      "A = \\begin{bmatrix}",
      "  1 & 2 \\\\",
      "  3 & 4",
      "\\end{bmatrix}",
      "$$",
    ].join("\n");

    const doc = markdownToRichDoc(src);
    expect(doc.content?.map((n) => n.type)).toEqual(["blockMath", "blockMath", "blockMath"]);
    expect(doc.content?.[0].attrs?.latex).toBe("E = mc^2");
    expect(String(doc.content?.[1].attrs?.latex)).toContain("\\begin{cases}");
    expect(String(doc.content?.[2].attrs?.latex)).toContain("\\begin{bmatrix}");

    const out = assertIdempotent(src);
    expect(out).toContain("$$\nE = mc^2\n$$");
    expect(out).toContain("\\begin{cases}");
    expect(out).toContain("\\begin{bmatrix}");
  });
});

describe("markdownCodec: images with optional {width=...}", () => {
  test("parses and serializes plain images without trailing empty braces", () => {
    const src = "![示意图](figures/graph.png)\n\n![](figures/raw.svg)\n\n![标题图](figures/tree.png \"二叉树\")";
    const doc = markdownToRichDoc(src);

    expect(doc.content?.[0].content?.[0]).toEqual({
      type: "image",
      attrs: { src: "figures/graph.png", alt: "示意图", title: null, width: null },
    });
    expect(doc.content?.[1].content?.[0]).toEqual({
      type: "image",
      attrs: { src: "figures/raw.svg", alt: null, title: null, width: null },
    });
    expect(doc.content?.[2].content?.[0]).toEqual({
      type: "image",
      attrs: { src: "figures/tree.png", alt: "标题图", title: "二叉树", width: null },
    });

    const out = assertIdempotent(src);
    expect(out).not.toContain("{}");
    expect(out).toBe(src);
  });

  test("parses and preserves {width=50%}, {width=75%}, and {width=320px}", () => {
    const src = [
      "![半宽图](fig1.png){width=50%}",
      "",
      "![宽图](fig2.png){width=75%}",
      "",
      "![像素宽](fig3.png){width=320px}",
    ].join("\n");

    const doc = markdownToRichDoc(src);
    expect(doc.content?.map((p) => p.content?.[0].attrs?.width)).toEqual(["50%", "75%", "320px"]);

    const out = assertIdempotent(src);
    expect(out).toBe(src);
  });
});

describe("markdownCodec: GFM tables", () => {
  test("parses alignments, paragraph-wrapped cells, and pipes inside math/code/escapes", () => {
    const src = [
      "| 子任务 | 分值 | 约束 | 特殊性质 |",
      "| :--- | :---: | ---: | --- |",
      "| 1 | $20$ | $1 \\le n \\le 10$ | $|S| \\le 5$ |",
      "| 2 | $30$ | `a | b` | A \\| B |",
      "| 3 | $50$ | $1 \\le n \\le 10^5$ | **无限制** |",
    ].join("\n");

    const doc = markdownToRichDoc(src);
    expect(doc.content?.length).toBe(1);
    const table = doc.content![0];
    expect(table.type).toBe("table");
    expect(table.content?.length).toBe(4);

    // Header cells are tableHeader with paragraph children & alignments
    const headerRow = table.content![0];
    expect(headerRow.content?.map((c) => c.type)).toEqual([
      "tableHeader",
      "tableHeader",
      "tableHeader",
      "tableHeader",
    ]);
    expect(headerRow.content?.map((c) => c.attrs?.align)).toEqual([
      "left",
      "center",
      "right",
      null,
    ]);
    for (const cell of headerRow.content ?? []) {
      expect(cell.content?.[0].type).toBe("paragraph");
    }

    // Body cells preserve math pipe, code pipe, and escaped pipe
    const row1 = table.content![1];
    expect(row1.content?.[3].content?.[0].content).toEqual([
      { type: "inlineMath", attrs: { latex: "|S| \\le 5" } },
    ]);
    const row2 = table.content![2];
    expect(row2.content?.[2].content?.[0].content).toEqual([
      { type: "text", text: "a | b", marks: [{ type: "code" }] },
    ]);
    expect(row2.content?.[3].content?.[0].content).toEqual([
      { type: "text", text: "A | B" },
    ]);

    const out = assertIdempotent(src);
    expect(out).toBe(src);
  });
});

describe("markdownCodec: real olymp-ref fixtures & full XCPC statement roundtrip", () => {
  // Verbatim fixtures from tests/fixtures/olymp-ref/
  const FIXTURE_CONTEST_ZH_A = [
    "给定两个整数 $a$ 和 $b$，计算它们的和。这是一道签到题，请注意 $a$ 和 $b$ 可能为负数。",
    "",
    "## 输入格式",
    "",
    "一行两个整数 $a,b$，满足 $-10^9\\leq a,b\\leq 10^9$。",
    "",
    "## 输出格式",
    "",
    "输出一个整数，表示 $a+b$。",
    "",
    "## 提示",
    "",
    "在第一组样例中，$1+2=3$。",
  ].join("\n");

  const FIXTURE_CONTEST_ZH_B = [
    "这是一道交互题。交互库在 $[1,n]$ 中选定了一个整数 $x$，你需要通过不超过 $\\lceil \\log_2 n \\rceil + 1$ 次询问找出它。",
    "",
    "每次询问你可以给出一个整数 $y$，交互库会告诉你：",
    "",
    "- 若 $x<y$，返回 `<`；",
    "- 若 $x>y$，返回 `>`；",
    "- 若 $x=y$，返回 `=`，此时你需要立即结束程序。",
    "",
    "询问次数的上界满足",
    "$$",
    "q \\leq \\left\\lceil \\log_2 n \\right\\rceil + 1 .",
    "$$",
    "",
    "## 交互",
    "",
    "首先读入一个整数 $n$（$1\\leq n\\leq 10^{18}$）。",
    "",
    "之后每次输出一行 `? y` 进行询问，并读入一个字符作为回答。每次输出后请刷新缓冲区。",
    "",
    "## 输出格式",
    "",
    "当回答为 `=` 时结束程序，不需要额外输出。",
  ].join("\n");

  const FIXTURE_CONTEST_EN_A = [
    "Polycarp keeps $n$ cups of yogurt in a row; the $i$-th cup has flavour $a_i$. He wants to split the row into the minimum number of contiguous groups so that no group contains two cups of the same flavour, because mixing identical flavours is boring.",
    "",
    "Formally, you have to find the smallest $k$ such that the sequence can be cut into $k$ segments, and for every segment the following quantity is equal to its length:",
    "",
    "$$",
    "\\left|\\{a_l, a_{l+1}, \\ldots, a_r\\}\\right| = r - l + 1.",
    "$$",
    "",
    "Note that a single cup always forms a valid group. Some useful facts:",
    "",
    "- a greedy cut is optimal;",
    "- each flavour is remembered with its last position;",
    "- the answer never exceeds $n$.",
    "",
    "## Input",
    "",
    "The first line contains an integer $n$ ($1 \\le n \\le 2 \\cdot 10^5$). The second line contains $n$ integers $a_1, a_2, \\ldots, a_n$ ($1 \\le a_i \\le 10^9$).",
    "",
    "## Output",
    "",
    "Print one integer: the minimum number of groups.",
    "",
    "## Explanation",
    "",
    "In the first example the groups are $[1, 2]$ and $[1, 3, 2]$.",
  ].join("\n");

  const FIXTURE_CONTEST_ZH_MIXED_B = [
    "本题没有样例，用于检验没有限制表时题头之后的间距。",
    "",
    "## 约束",
    "",
    "- $1 \\le n \\le 10$；",
    "- $1 \\le a_i \\le 100$。",
    "",
    "## 评分",
    "",
    "共 $10$ 个测试点，每个测试点 $10$ 分。",
  ].join("\n");

  const FULL_XCPC_STATEMENT = [
    "给定一棵 $n$ 个节点的树，边权非负。定义转移方程如下：",
    "",
    "$$",
    "dp[u] = \\begin{cases}",
    "  0 & u \\text{ 为叶子}, \\\\",
    "  \\min_{v \\in \\text{son}(u)} (dp[v] + w(u, v)) & \\text{其他情况}.",
    "\\end{cases}",
    "$$",
    "",
    "![树形结构示意](assets/tree.svg){width=60%}",
    "",
    "## 数据范围",
    "",
    "| Subtask | $n$ | 特殊性质 | 分值 |",
    "| :---: | :--- | :--- | ---: |",
    "| 1 | $n \\le 20$ | 无 | $20$ |",
    "| 2 | $n \\le 10^5$ | 树退化为链 | $30$ |",
    "| 3 | $n \\le 5 \\times 10^5$ | 无 | $50$ |",
    "",
    "## 题解附图",
    "",
    "```typst",
    "#align(center)[",
    "  #rect(inset: 8pt)[状态转移图]",
    "]",
    "```",
    "",
    "参考实现如下：",
    "",
    "```cpp",
    "long long dfs(int u) { return dp[u]; }",
    "```",
  ].join("\n");

  test("roundtrips all olymp-ref fixtures and full XCPC statement losslessly and idempotently", () => {
    const cases: Array<[string, string]> = [
      ["contest-zh-a", FIXTURE_CONTEST_ZH_A],
      ["contest-zh-b", FIXTURE_CONTEST_ZH_B],
      ["contest-en-a", FIXTURE_CONTEST_EN_A],
      ["contest-zh-mixed-b", FIXTURE_CONTEST_ZH_MIXED_B],
      ["full-xcpc-statement", FULL_XCPC_STATEMENT],
    ];

    for (const [_name, src] of cases) {
      assertIdempotent(src);
    }

    // contest-zh-b: blockMath immediately after paragraph without blank line is preserved
    const zhB = roundtrip(FIXTURE_CONTEST_ZH_B);
    expect(zhB).toContain("q \\leq \\left\\lceil \\log_2 n \\right\\rceil + 1 .");
    expect(zhB).toContain("$\\lceil \\log_2 n \\rceil + 1$");
    expect(zhB).toContain("`? y`");

    // full XCPC statement: formulas, table, typst block, cpp block, and {width=60%} image all preserved
    const full = roundtrip(FULL_XCPC_STATEMENT);
    expect(full).toContain("\\begin{cases}");
    expect(full).toContain("![树形结构示意](assets/tree.svg){width=60%}");
    expect(full).toContain("| Subtask | $n$ | 特殊性质 | 分值 |");
    expect(full).toContain("```typst\n#align(center)[");
    expect(full).toContain("```cpp\nlong long dfs(int u) { return dp[u]; }\n```");
  });
});

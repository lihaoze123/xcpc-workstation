import {
  createRichEditor,
  findNext,
  findPrev,
  insertContent,
  replaceAll,
  replaceNext,
  search,
  setSearchState,
  setTextSelection,
} from "nsh/base";
import { describe, expect, test } from "nsh/test";
import {
  applyMathInputRules,
  applyPendingInlineCode,
  applyPendingInlineMath,
  buildEditorExtensions,
  detectPendingInlineCode,
  detectPendingInlineMath,
  matchInlineMathRule,
} from "./extensions";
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

describe("pre-paired $$ math cursor workflow", () => {
  function newSession(md = "") {
    return createRichEditor({
      extensions: buildEditorExtensions({ mode: "block" }),
      doc: markdownToRichDoc(md),
      editable: true,
    });
  }

  test("converts $$ -> move caret inside -> type formula -> exit right into inlineMath", () => {
    const session = newSession();
    try {
      // Type `$$`, move caret between the two `$`s, type `x^2 + 1`.
      session.run(insertContent("$$"));
      expect(applyMathInputRules(session)).toBe(false);
      session.run(setTextSelection(2)); // `$|$`
      session.run(insertContent("x^2 + 1"));

      const pending = detectPendingInlineMath(session);
      expect(pending).toEqual({ kind: "inline", openPos: 1, closePos: 10 });

      // Move caret past the closing `$` and convert.
      session.run(setTextSelection(10));
      expect(applyPendingInlineMath(session, pending!, { caretPlacement: "after" })).toBe(true);
      expect(session.getJSON().content?.[0].content).toEqual([
        { type: "inlineMath", attrs: { latex: "x^2 + 1" } },
      ]);
      expect(richDocToMarkdown(session.getJSON())).toBe("$x^2 + 1$");
      expect(session.selection).toMatchObject({ type: "text", anchor: 2, head: 2 });
    } finally {
      session.dispose();
    }
  });

  test("keeps tracking while moving caret inside the formula and converts on exit left", () => {
    const session = newSession();
    try {
      session.run(insertContent("$$"));
      session.run(setTextSelection(2));
      session.run(insertContent("\\frac{}{}"));
      // Move caret inside the first `{}`: `$\frac{|}{}$`
      const insideBrace = (session.selection.anchor ?? 0) - 3;
      session.run(setTextSelection(insideBrace));
      session.run(insertContent("1"));
      expect(detectPendingInlineMath(session)).not.toBe(null);

      // Move inside the second `{}`: `$\frac{1}{|}$`
      session.run(setTextSelection((session.selection.anchor ?? 0) + 2));
      session.run(insertContent("2"));
      const pending = detectPendingInlineMath(session);
      expect(pending).not.toBe(null);

      // Move caret before the opening `$` (`|$\frac{1}{2}$`) and convert.
      session.run(setTextSelection(pending!.openPos));
      expect(applyPendingInlineMath(session, pending!, { caretPlacement: "before" })).toBe(true);
      expect(richDocToMarkdown(session.getJSON())).toBe("$\\frac{1}{2}$");
      expect(session.selection).toMatchObject({ type: "text", anchor: 1, head: 1 });
    } finally {
      session.dispose();
    }
  });

  test("handles pre-paired $$ after an existing inlineMath in the same paragraph without offset drift", () => {
    const session = newSession("已知 $n \\le 10^5$，且");
    try {
      const endPos = session.selection.anchor ?? 1;
      const para = session.nodeAt(0);
      expect(para?.content?.[1]).toEqual({ type: "inlineMath", attrs: { latex: "n \\le 10^5" } });

      // Move to end of paragraph, type ` $$`, step inside, type `m \le 10^5`.
      const resolved = session.resolve(endPos) as { end: number };
      session.run(setTextSelection(resolved.end));
      session.run(insertContent(" $$"));
      session.run(setTextSelection((session.selection.anchor ?? 0) - 1));
      session.run(insertContent("m \\le 10^5"));

      const pending = detectPendingInlineMath(session);
      expect(pending).not.toBe(null);
      session.run(setTextSelection(pending!.closePos));
      expect(applyPendingInlineMath(session, pending!, { caretPlacement: "after" })).toBe(true);
      expect(richDocToMarkdown(session.getJSON())).toBe("已知 $n \\le 10^5$，且 $m \\le 10^5$");
    } finally {
      session.dispose();
    }
  });

  test("consumes an overtyped closing $ instead of leaving a stray trailing $", () => {
    const session = newSession();
    try {
      session.run(insertContent("$$"));
      session.run(setTextSelection(2));
      session.run(insertContent("a+b"));
      const pending = detectPendingInlineMath(session);
      expect(pending).toEqual({ kind: "inline", openPos: 1, closePos: 6 });

      // User overtypes `$` at `$a+b|$` -> `$a+b$|$` (caret at `pending.closePos`).
      session.run(insertContent("$"));
      expect(session.selection.anchor).toBe(pending!.closePos);
      expect(
        applyPendingInlineMath(session, pending!, {
          consumeExtraClosingDollar: true,
          caretPlacement: "after",
        }),
      ).toBe(true);
      expect(richDocToMarkdown(session.getJSON())).toBe("$a+b$");
    } finally {
      session.dispose();
    }
  });

  test("respects currency guards and converts standalone pre-paired $$$$ into blockMath", () => {
    const session = newSession();
    try {
      // Currency guard still rejects `$100到$`
      session.run(insertContent("$$"));
      session.run(setTextSelection(2));
      session.run(insertContent("100到"));
      const currencyPending = detectPendingInlineMath(session);
      expect(currencyPending).not.toBe(null);
      expect(applyPendingInlineMath(session, currencyPending!, { caretPlacement: "after" })).toBe(false);
    } finally {
      session.dispose();
    }

    const blockSession = newSession();
    try {
      blockSession.run(insertContent("$$$$"));
      blockSession.run(setTextSelection(3)); // `$$|$$`
      blockSession.run(insertContent("E = mc^2"));
      const pending = detectPendingInlineMath(blockSession);
      expect(pending).toEqual({ kind: "block", openPos: 1, closePos: 13 });
      expect(applyPendingInlineMath(blockSession, pending!, { caretPlacement: "after" })).toBe(true);
      expect(blockSession.getJSON().content?.[0]).toEqual({
        type: "blockMath",
        attrs: { latex: "E = mc^2" },
      });
    } finally {
      blockSession.dispose();
    }
  });

  test("handles pre-paired backticks after an existing inlineMath without offset drift", () => {
    const session = newSession("设 $k$ 为");
    try {
      const resolved = session.resolve(1) as { end: number };
      session.run(setTextSelection(resolved.end));
      session.run(insertContent(" ``"));
      session.run(setTextSelection((session.selection.anchor ?? 0) - 1));
      session.run(insertContent("long long"));
      const pending = detectPendingInlineCode(session);
      expect(pending).not.toBe(null);
      expect(applyPendingInlineCode(session, pending!, { keepCaretAfter: true })).toBe(true);
      expect(richDocToMarkdown(session.getJSON())).toBe("设 $k$ 为 `long long`");
    } finally {
      session.dispose();
    }
  });
});

describe("RichEditor native find and replace (NSH 0.10)", () => {
  test("highlights matches, navigates next/prev, and replaces single and all occurrences", () => {
    const session = createRichEditor({
      extensions: buildEditorExtensions({ mode: "block" }),
      plugins: [search({ matchClass: "bg-amber-400/30", activeMatchClass: "bg-amber-400/65" })],
      doc: markdownToRichDoc("线段树维护区间和，线段树支持懒标记，线段树复杂度对数级。"),
      editable: true,
    });
    try {
      session.run(setSearchState({ search: "线段树", replace: "树状数组", caseSensitive: false }));
      const matches = session.getMatchHighlights();
      expect(matches.length).toBe(3);

      expect(session.run(findNext())).toBe(true);
      expect(session.selection).toMatchObject({ anchor: matches[0].from, head: matches[0].to });

      expect(session.run(findNext())).toBe(true);
      expect(session.selection).toMatchObject({ anchor: matches[1].from, head: matches[1].to });

      expect(session.run(findPrev())).toBe(true);
      expect(session.selection).toMatchObject({ anchor: matches[0].from, head: matches[0].to });

      expect(session.run(replaceNext())).toBe(true);
      expect(session.getMatchHighlights().length).toBe(2);
      expect(richDocToMarkdown(session.getJSON())).toBe("树状数组维护区间和，线段树支持懒标记，线段树复杂度对数级。");

      expect(session.run(replaceAll())).toBe(true);
      expect(session.getMatchHighlights().length).toBe(0);
      expect(richDocToMarkdown(session.getJSON())).toBe("树状数组维护区间和，树状数组支持懒标记，树状数组复杂度对数级。");

      session.run(setSearchState({ search: "", replace: "", caseSensitive: false }));
      expect(session.getMatchHighlights().length).toBe(0);
    } finally {
      session.dispose();
    }
  });
});

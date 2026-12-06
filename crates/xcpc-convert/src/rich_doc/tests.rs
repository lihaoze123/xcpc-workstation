use serde_json::{Value, json};

use super::{RichDocOptions, markdown_to_rich_doc, rich_doc_to_markdown};

fn read(md: &str) -> Value {
    markdown_to_rich_doc(md, RichDocOptions::default())
}

fn roundtrip(md: &str) -> String {
    rich_doc_to_markdown(&read(md))
}

/// Written once, the Markdown reads back as the same document and writes the same text.
fn idempotent(md: &str) -> String {
    let once = roundtrip(md);
    assert_eq!(read(&once), read(md), "document changed through\n{once}");
    let twice = roundtrip(&once);
    assert_eq!(twice, once);
    once
}

fn blocks(doc: &Value) -> &Vec<Value> {
    doc["content"].as_array().unwrap()
}

fn inline(doc: &Value, i: usize) -> Vec<Value> {
    blocks(doc)[i]["content"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn types(nodes: &[Value]) -> Vec<&str> {
    nodes.iter().map(|n| n["type"].as_str().unwrap()).collect()
}

#[test]
fn empty_markdown_is_one_empty_paragraph_and_writes_nothing() {
    for src in ["", "   ", "\n\n"] {
        let doc = read(src);
        assert_eq!(
            doc,
            json!({ "type": "doc", "content": [{ "type": "paragraph" }] })
        );
        assert_eq!(rich_doc_to_markdown(&doc), "");
    }
    assert_eq!(
        rich_doc_to_markdown(&json!({ "type": "doc", "content": [] })),
        ""
    );
    assert_eq!(
        rich_doc_to_markdown(
            &json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [] }] })
        ),
        ""
    );
}

#[test]
fn headings_with_math_and_marks() {
    let src = "# 一级标题\n\n## 输入格式\n\n### Subtask $k$ **约束**\n\n#### 四级标题 `code`\n\n##### Five ###\n\n###### Six";
    let doc = read(src);
    let levels: Vec<u64> = blocks(&doc)
        .iter()
        .map(|b| b["attrs"]["level"].as_u64().unwrap())
        .collect();
    assert_eq!(levels, [1, 2, 3, 4, 5, 6]);
    assert_eq!(inline(&doc, 4), [json!({ "type": "text", "text": "Five" })]);
    let out = idempotent(src);
    assert!(out.contains("### Subtask $k$ **约束**"));
    assert!(out.contains("##### Five\n"));
}

#[test]
fn marks_highlight_code_and_links() {
    let src = "**粗体**、*斜体*、***粗斜体***、~~删除线~~、==高亮==、`inline_code` 与 [OI Wiki](https://oi-wiki.org \"算法指南\")。";
    let doc = read(src);
    let nodes = inline(&doc, 0);
    let marked = |text: &str| {
        nodes
            .iter()
            .find(|n| n["text"] == text)
            .map(|n| n["marks"].clone())
    };
    assert_eq!(marked("粗体"), Some(json!([{ "type": "bold" }])));
    assert_eq!(marked("斜体"), Some(json!([{ "type": "italic" }])));
    assert_eq!(marked("删除线"), Some(json!([{ "type": "strike" }])));
    assert_eq!(marked("高亮"), Some(json!([{ "type": "highlight" }])));
    assert_eq!(marked("inline_code"), Some(json!([{ "type": "code" }])));
    assert_eq!(
        marked("OI Wiki"),
        Some(
            json!([{ "type": "link", "attrs": { "href": "https://oi-wiki.org", "title": "算法指南" } }])
        )
    );
    assert_eq!(idempotent(src), src);
}

#[test]
fn nested_marks_intraword_underscores_and_backticks_in_code() {
    let src =
        "**hello *world*!** and foo_bar_baz and ``a ` b`` and [**bold link**](https://example.com)";
    let doc = read(src);
    let nodes = inline(&doc, 0);
    assert!(nodes.iter().any(|n| {
        n["text"]
            .as_str()
            .is_some_and(|t| t.contains("foo_bar_baz"))
            && n.get("marks").is_none()
    }));
    assert!(nodes.iter().any(|n| n["text"] == "a ` b"));
    let out = idempotent(src);
    assert!(out.contains("**hello *world*!**"));
    assert!(out.contains("foo_bar_baz"));
    assert!(out.contains("``a ` b``"));
    assert!(out.contains("[**bold link**](https://example.com)"));
}

#[test]
fn both_hard_break_spellings() {
    let spaces = read("第一行  \n第二行");
    assert_eq!(spaces, read("第一行\\\n第二行"));
    assert_eq!(
        inline(&spaces, 0),
        [
            json!({ "type": "text", "text": "第一行" }),
            json!({ "type": "hardBreak" }),
            json!({ "type": "text", "text": "第二行" })
        ]
    );
    assert_eq!(idempotent("第一行  \n第二行"), "第一行\\\n第二行");
}

#[test]
fn nested_lists_with_custom_start() {
    let src =
        "- 外层项 A\n  - 内层项 A1\n  - 内层项 A2\n- 外层项 B\n  1. 有序子项 1\n  2. 有序子项 2";
    let doc = read(src);
    let outer = &blocks(&doc)[0];
    assert_eq!(outer["type"], "bulletList");
    let items = outer["content"].as_array().unwrap();
    assert_eq!(
        types(items[0]["content"].as_array().unwrap()),
        ["paragraph", "bulletList"]
    );
    assert_eq!(items[1]["content"][1]["type"], "orderedList");
    assert_eq!(idempotent(src), src);

    // CommonMark: a list starting past 1 cannot interrupt a paragraph, so it is written
    // after a blank line and still reads back as the same list.
    let custom = "3. 第三步\n4. 第四步";
    assert_eq!(blocks(&read(custom))[0]["attrs"]["start"], 3);
    assert_eq!(idempotent(custom), custom);
    let nested = json!({ "type": "doc", "content": [{ "type": "bulletList", "content": [{ "type": "listItem", "content": [
        { "type": "paragraph", "content": [{ "type": "text", "text": "外层" }] },
        { "type": "orderedList", "attrs": { "start": 3 }, "content": [{ "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "子项" }] }] }] },
    ] }] }] });
    let md = rich_doc_to_markdown(&nested);
    assert_eq!(read(&md), nested, "{md}");
}

#[test]
fn task_lists() {
    let src = "- [ ] 编写 validator\n- [x] 校验全部样例\n- [X] 生成 PDF 题面";
    let doc = read(src);
    let list = &blocks(&doc)[0];
    assert_eq!(list["type"], "taskList");
    let checked: Vec<bool> = list["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["attrs"]["checked"].as_bool().unwrap())
        .collect();
    assert_eq!(checked, [false, true, true]);
    assert_eq!(
        idempotent(src),
        "- [ ] 编写 validator\n- [x] 校验全部样例\n- [x] 生成 PDF 题面"
    );
}

#[test]
fn a_mixed_list_keeps_its_task_markers_as_text() {
    let doc = read("- [x] 已做\n- 普通项");
    let list = &blocks(&doc)[0];
    assert_eq!(list["type"], "bulletList");
    assert_eq!(
        list["content"][0]["content"][0]["content"][0]["text"],
        "[x] 已做"
    );
    idempotent("- [x] 已做\n- 普通项");
}

#[test]
fn blockquotes_and_rules() {
    let src = "> 注意：$1 \\le n \\le 10^5$。\n>\n> > 嵌套引用\n\n---\n\n- - -\n\n***";
    let doc = read(src);
    assert_eq!(
        types(blocks(&doc)),
        [
            "blockquote",
            "horizontalRule",
            "horizontalRule",
            "horizontalRule"
        ]
    );
    assert_eq!(blocks(&doc)[0]["content"][1]["type"], "blockquote");
    idempotent(src);
}

#[test]
fn code_blocks_keep_their_info_string() {
    let src = "```cpp\n#include <bits/stdc++.h>\nint main() { return 0; }\n```\n\n```typst\n#import \"@preview/cetz:0.3.2\"\n#cetz.canvas({\n  import cetz.draw: *\n  circle((0, 0), radius: 1)\n})\n```";
    let doc = read(src);
    assert_eq!(
        blocks(&doc)[0],
        json!({ "type": "codeBlock", "attrs": { "language": "cpp" }, "content": [{ "type": "text", "text": "#include <bits/stdc++.h>\nint main() { return 0; }" }] })
    );
    assert_eq!(blocks(&doc)[1]["attrs"]["language"], "typst");
    assert_eq!(idempotent(src), src);
}

#[test]
fn a_longer_fence_around_backticks_and_empty_code() {
    let doc = json!({ "type": "doc", "content": [{ "type": "codeBlock", "attrs": { "language": "markdown" }, "content": [{ "type": "text", "text": "```cpp\nint x = 1;\n```" }] }] });
    let md = rich_doc_to_markdown(&doc);
    assert!(md.starts_with("````markdown\n") && md.ends_with("\n````"));
    assert_eq!(read(&md), doc);
    let empty = read("```python\n```");
    assert_eq!(
        blocks(&empty)[0],
        json!({ "type": "codeBlock", "attrs": { "language": "python" } })
    );
    assert_eq!(idempotent("```python\n```"), "```python\n```");
}

#[test]
fn inline_math_against_escapes_code_and_currency() {
    let src = "公式 $a + b = c$，代码 `$x + y$`，转义 \\$100 与 \\$x\\$，货币 $100 和 $200。";
    let doc = read(src);
    let nodes = inline(&doc, 0);
    let math: Vec<&Value> = nodes.iter().filter(|n| n["type"] == "inlineMath").collect();
    assert_eq!(
        math,
        [&json!({ "type": "inlineMath", "attrs": { "latex": "a + b = c" } })]
    );
    assert!(nodes.iter().any(|n| n["text"] == "$x + y$"));
    let out = idempotent(src);
    let again = read(&out);
    assert_eq!(
        inline(&again, 0)
            .iter()
            .filter(|n| n["type"] == "inlineMath")
            .count(),
        1
    );
}

#[test]
fn block_math_single_and_multi_line_and_after_a_paragraph_line() {
    let src = "$$E = mc^2$$\n\n$$\nf(x)=\\begin{cases}\n1 & x>0\\\\\n0 & x\\le 0\n\\end{cases}\n$$\n\n询问次数的上界满足\n$$\nq \\leq \\left\\lceil \\log_2 n \\right\\rceil + 1 .\n$$";
    let doc = read(src);
    assert_eq!(
        types(blocks(&doc)),
        ["blockMath", "blockMath", "paragraph", "blockMath"]
    );
    assert_eq!(blocks(&doc)[0]["attrs"]["latex"], "E = mc^2");
    let out = idempotent(src);
    assert!(out.contains("$$\nE = mc^2\n$$"));
    assert!(out.contains("q \\leq \\left\\lceil \\log_2 n \\right\\rceil + 1 ."));
}

#[test]
fn display_math_inside_a_line_stays_inline() {
    let doc = read("前 $$x$$ 后");
    assert_eq!(types(&inline(&doc, 0)), ["text", "inlineMath", "text"]);
}

#[test]
fn images_and_their_width() {
    let src = "![示意图](figures/graph.png)\n\n![](figures/raw.svg)\n\n![标题图](figures/tree.png \"二叉树\")";
    let doc = read(src);
    assert_eq!(
        inline(&doc, 0)[0],
        json!({ "type": "image", "attrs": { "src": "figures/graph.png", "alt": "示意图", "title": null, "width": null } })
    );
    assert_eq!(inline(&doc, 1)[0]["attrs"]["alt"], Value::Null);
    assert_eq!(inline(&doc, 2)[0]["attrs"]["title"], "二叉树");
    assert_eq!(idempotent(src), src);

    let widths = "![半宽图](fig1.png){width=50%}\n\n![宽图](fig2.png){width=75%}\n\n![像素宽](fig3.png){width=320px}";
    let doc = read(widths);
    let w: Vec<&Value> = blocks(&doc)
        .iter()
        .map(|b| &b["content"][0]["attrs"]["width"])
        .collect();
    assert_eq!(w, [&json!("50%"), &json!("75%"), &json!("320px")]);
    assert_eq!(idempotent(widths), widths);
}

#[test]
fn tables_with_alignment_and_escaped_pipes() {
    let src = "| 子任务 | 分值 | 约束 | 特殊性质 |\n| :--- | :---: | ---: | --- |\n| 1 | $20$ | $1 \\le n \\le 10$ | `a \\| b` |\n| 2 | $30$ | A \\| B | **无限制** |";
    let doc = read(src);
    let table = &blocks(&doc)[0];
    let rows = table["content"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let header = rows[0]["content"].as_array().unwrap();
    assert_eq!(types(header), ["tableHeader"; 4]);
    let aligns: Vec<&Value> = header.iter().map(|c| &c["attrs"]["align"]).collect();
    assert_eq!(
        aligns,
        [
            &json!("left"),
            &json!("center"),
            &json!("right"),
            &Value::Null
        ]
    );
    assert_eq!(
        rows[1]["content"][3]["content"][0]["content"],
        json!([{ "type": "text", "text": "a | b", "marks": [{ "type": "code" }] }])
    );
    assert_eq!(
        rows[2]["content"][2]["content"][0]["content"],
        json!([{ "type": "text", "text": "A | B" }])
    );
    assert_eq!(idempotent(src), src);
}

#[test]
fn pipes_in_cell_math_text_and_code_survive() {
    let cell = |content: Value| json!({ "type": "tableCell", "attrs": { "align": null }, "content": [{ "type": "paragraph", "content": [content] }] });
    let head = |text: &str| json!({ "type": "tableHeader", "attrs": { "align": null }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }] });
    let doc = json!({ "type": "doc", "content": [{ "type": "table", "content": [
        { "type": "tableRow", "content": [head("a"), head("b"), head("c"), head("d")] },
        { "type": "tableRow", "content": [
            cell(json!({ "type": "inlineMath", "attrs": { "latex": "|S| \\le 5" } })),
            cell(json!({ "type": "inlineMath", "attrs": { "latex": "\\|x\\|" } })),
            cell(json!({ "type": "text", "text": "a | b", "marks": [{ "type": "code" }] })),
            cell(json!({ "type": "text", "text": "x \\| y" })),
        ] },
    ] }] });
    let md = rich_doc_to_markdown(&doc);
    assert_eq!(read(&md), doc, "{md}");
}

#[test]
fn text_that_would_read_as_markup_is_escaped() {
    for text in [
        "1*2*3",
        "a_b c_",
        "# not a heading",
        "1. not a list",
        "- not a list",
        "[x](y)",
        "==no highlight==",
        "~tilde~",
        "$5 and $6",
        "\\backslash",
        "&amp; entity",
    ] {
        let doc = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }] });
        let md = rich_doc_to_markdown(&doc);
        assert_eq!(read(&md), doc, "{text:?} written as {md:?}");
    }
}

#[test]
fn inline_tags_only_when_asked_and_never_in_code() {
    let src = "复盘 #dp 与 #图论/最短路，`#include` 不是，#123 不是，a#b 不是";
    let tagged = markdown_to_rich_doc(src, RichDocOptions { inline_tags: true });
    let tags: Vec<Value> = inline(&tagged, 0)
        .into_iter()
        .filter(|n| n["type"] == "inlineTag")
        .map(|n| n["attrs"]["tag"].clone())
        .collect();
    assert_eq!(tags, [json!("dp"), json!("图论/最短路")]);
    assert_eq!(rich_doc_to_markdown(&tagged), src);
    assert!(
        inline(&read(src), 0)
            .iter()
            .all(|n| n["type"] != "inlineTag")
    );
}

#[test]
fn every_olymp_ref_fixture_roundtrips() {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/olymp-ref");
    let mut seen = 0;
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "md") {
                let text = std::fs::read_to_string(&path).unwrap();
                // A problem file's frontmatter is not the editor's.
                let body = text
                    .strip_prefix("---\n")
                    .and_then(|t| t.split_once("\n---\n"))
                    .map_or(text.as_str(), |(_, b)| b);
                idempotent(body);
                seen += 1;
            }
        }
    }
    assert!(seen > 0);
}

#[test]
fn super_and_subscripts_stay_their_source() {
    for src in ["$2$^10^ 次方", "水分子 H~2~O", "上 x^2^ 下 a~i~ 删 ~~去~~"] {
        assert_eq!(idempotent(src), src);
    }
    // Shown as text in the editor, delimiters and all.
    let doc = read("H~2~O");
    let text: String = inline(&doc, 0)
        .iter()
        .filter_map(|n| n["text"].as_str())
        .collect();
    assert_eq!(text, "H~2~O");
}

#[test]
fn the_editors_trailing_empty_paragraph_is_no_text() {
    let doc = json!({ "type": "doc", "content": [
        { "type": "codeBlock", "attrs": { "language": "cpp" }, "content": [{ "type": "text", "text": "x" }] },
        { "type": "paragraph" },
    ]});
    assert_eq!(rich_doc_to_markdown(&doc), "```cpp\nx\n```");
}

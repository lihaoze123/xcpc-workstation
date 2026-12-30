import { mount, View } from "nsh";
import type { WikiDocJs } from "xcpc-workstation/native";
import { languagePref } from "../i18n";
import { WikiReader } from "./WikiReader";

languagePref.set("zh-CN");

const SYMBOLS_DOC: WikiDocJs = {
  docUid: "doc-symbols",
  packId: "oi-wiki",
  relPath: "math/symbols.md",
  title: "数学符号表",
  tags: [],
  bodyMd: "",
  render: {
    sections: [
      {
        anchor: "logic",
        level: 2,
        heading: "数理逻辑",
        blocks: [
          {
            type: "table",
            align: ["left", "left", "left", "left", "left"],
            head: [
              { content: [{ type: "text", text: "编号" }] },
              { content: [{ type: "text", text: "符号" }] },
              { content: [{ type: "text", text: "含义" }] },
              { content: [{ type: "text", text: "读作" }] },
              { content: [{ type: "text", text: "备注" }] },
            ],
            rows: [
              [
                { content: [{ type: "text", text: "n1.5" }] },
                { content: [{ type: "math", tex: "p \\Leftrightarrow q" }] },
                { content: [{ type: "math", tex: "p" }, { type: "text", text: " 等价于 " }, { type: "math", tex: "q" }] },
                { content: [{ type: "text", text: "当且仅当" }] },
                { content: [{ type: "text", text: "等价" }] },
              ],
              [
                { content: [{ type: "text", text: "n1.6" }] },
                { content: [{ type: "math", tex: "(\\forall x \\in A)\\ p(x)" }] },
                {
                  content: [
                    { type: "text", text: "对集合 " },
                    { type: "math", tex: "A" },
                    { type: "text", text: " 中所有元素 " },
                    { type: "math", tex: "x" },
                    { type: "text", text: "，" },
                    { type: "math", tex: "p(x)" },
                    { type: "text", text: " 成立" },
                  ],
                },
                {
                  content: [
                    { type: "text", text: "对于所有 " },
                    { type: "math", tex: "x \\in A" },
                    { type: "text", text: "，有 " },
                    { type: "math", tex: "p(x)" },
                  ],
                },
                {
                  content: [
                    { type: "text", text: "如果上下文中集合 " },
                    { type: "math", tex: "A" },
                    { type: "text", text: " 明确，可简写为 " },
                    { type: "math", tex: "\\forall x\\ p(x)" },
                    { type: "text", text: "。" },
                    { type: "math", tex: "\\forall" },
                    { type: "text", text: " 称为全称量词。" },
                  ],
                },
              ],
              [
                { content: [{ type: "text", text: "n1.7" }] },
                { content: [{ type: "math", tex: "(\\exists x \\in A)\\ p(x)" }] },
                {
                  content: [
                    { type: "text", text: "存在集合 " },
                    { type: "math", tex: "A" },
                    { type: "text", text: " 中元素 " },
                    { type: "math", tex: "x" },
                    { type: "text", text: "，使 " },
                    { type: "math", tex: "p(x)" },
                    { type: "text", text: " 成立" },
                  ],
                },
                {
                  content: [
                    { type: "text", text: "存在 " },
                    { type: "math", tex: "x \\in A" },
                    { type: "text", text: "，使 " },
                    { type: "math", tex: "p(x)" },
                  ],
                },
                {
                  content: [
                    { type: "text", text: "如果上下文中集合 " },
                    { type: "math", tex: "A" },
                    { type: "text", text: " 明确，可简写为 " },
                    { type: "math", tex: "\\exists x\\ p(x)" },
                    { type: "text", text: "。" },
                    { type: "math", tex: "\\exists" },
                    { type: "text", text: " 称为存在量词。" },
                    { type: "math", tex: "\\exists^1" },
                    { type: "text", text: " 或 " },
                    { type: "math", tex: "\\exists!" },
                    { type: "text", text: " 表示「存在唯一的」。" },
                  ],
                },
              ],
            ],
          },
        ],
      },
    ],
  },
  skillLinks: [],
};

function Harness() {
  return (
    <View style={{ flex: 1, flexDirection: "column" }} class="bg-card">
      <WikiReader
        doc={SYMBOLS_DOC}
        empty={<View />}
        pack={undefined}
        ancestors={[]}
        skillLinks={[]}
        skillNodes={new Map()}
        snippets={[]}
        prev={null}
        next={null}
        anchor={null}
        viewKey="t1:doc-symbols"
        restoreY={0}
        onScrollY={() => {}}
        findRequest={0}
        onOpenSnippet={() => {}}
        onOpenAncestor={() => {}}
        onOpenPage={() => {}}
        onOpenWikiLink={() => {}}
      />
    </View>
  );
}

mount(Harness);

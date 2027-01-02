// Headless test harness for the offline wiki (`WikiView`): switches between the empty state (no
// packs) and a mounted pack with a navigation tree and two pages whose reader documents (Core's
// `render` tree) carry a disclosure, a tab group, a blocked image and two sections.

import { mount, signal, View } from "nsh";
import type { WikiDocJs, WikiNavNodeJs, WikiPackJs } from "xcpc-workstation/native";
import { languagePref } from "./i18n";
import { setWikiBridgeOverride } from "./info/wikiBridge";
import { WikiView } from "./info/WikiView";
import { Btn } from "./kit";
import { bumpInfoRevision, wikiManagerOpen } from "./info/infoStore";
import { SPACE } from "./tokens";

languagePref.set("zh-CN");

const SAMPLE_PACK: WikiPackJs = {
  packId: "oi-wiki",
  name: "OI-wiki",
  kind: "local_dir",
  layoutFlavor: "mkdocs",
  rootPath: "/tmp/oi-wiki",
  docsDir: "docs",
  license: "CC BY-SA 4.0",
  upstreamRepo: "https://github.com/OI-wiki/OI-wiki",
  attribution: {
    title: "OI-wiki",
    author: "OI-wiki Contributors",
    source: "https://github.com/OI-wiki/OI-wiki",
    licenseUrl: "https://creativecommons.org/licenses/by-sa/4.0/",
    sataNotice: "本项目遵循 SATA 协议，欢迎 Star 致谢全体作者。",
  },
  docCount: 2,
  createdAt: 1700000000,
};

const SAMPLE_PLUGIN_PACK: WikiPackJs = {
  packId: "cp-algorithms",
  name: "CP-Algorithms",
  kind: "plugin_pack",
  pluginId: "cp-algorithms",
  layoutFlavor: "mkdocs",
  rootPath: "/tmp/plugins/cp-algorithms",
  docsDir: "src",
  license: "CC BY-SA 4.0",
  docCount: 168,
  createdAt: 1700000010,
};

const SAMPLE_NAV: WikiNavNodeJs[] = [
  {
    title: "数据结构",
    children: [
      { title: "线段树", relPath: "ds/seg.md", docUid: "doc-seg", children: [] },
      { title: "树状数组", relPath: "ds/bit.md", docUid: "doc-bit", children: [] },
    ],
  },
];

const SAMPLE_DOC_SEG: WikiDocJs = {
  docUid: "doc-seg",
  packId: "oi-wiki",
  relPath: "ds/seg.md",
  title: "线段树",
  tags: ["ds", "tree"],
  bodyMd: "## 简介\n\n线段树支持区间查询与修改。",
  render: {
    sections: [
      {
        anchor: "简介",
        level: 2,
        heading: "简介",
        blocks: [
          { type: "heading", level: 2, anchor: "简介", content: [{ type: "text", text: "简介" }] },
          {
            type: "paragraph",
            content: [
              { type: "text", text: "线段树支持区间查询与修改，参见 " },
              { type: "link", url: "xcpc-wiki://oi-wiki/ds/bit.md#intro", content: [{ type: "text", text: "树状数组" }] },
              { type: "text", text: "。单次操作 " },
              { type: "math", tex: "O(\\log n)" },
            ],
          },
          {
            type: "details",
            open: true,
            summary: [{ type: "text", text: "复杂度提示" }],
            children: [{ type: "paragraph", content: [{ type: "text", text: "区间修改需要懒标记。" }] }],
          },
          {
            type: "custom",
            name: "tabs",
            children: [
              {
                type: "custom",
                name: "tab",
                attributes: { label: "C++" },
                children: [{ type: "codeBlock", id: "cb-1", language: "cpp", code: "void build(int p, int l, int r) {}" }],
              },
              {
                type: "custom",
                name: "tab",
                attributes: { label: "Python" },
                children: [{ type: "codeBlock", id: "cb-2", language: "python", code: "def build(p, l, r): pass" }],
              },
            ],
          },
          {
            type: "paragraph",
            content: [{ type: "custom", name: "blockedImage", attributes: { label: "外部示意图", url: "https://example.com/a.png" } }],
          },
        ],
      },
      {
        anchor: "区间修改",
        level: 2,
        heading: "区间修改",
        blocks: [
          { type: "heading", level: 2, anchor: "区间修改", content: [{ type: "text", text: "区间修改" }] },
          { type: "paragraph", content: [{ type: "text", text: "线段树的懒标记下传。" }] },
        ],
      },
    ],
  },
  skillLinks: [
    {
      skillNodeId: "ds.seg_tree",
      packId: "oi-wiki",
      targetDocUid: "doc-seg",
      linkKind: "primary",
      origin: "builtin",
    },
  ],
};

const SAMPLE_DOC_BIT: WikiDocJs = {
  docUid: "doc-bit",
  packId: "oi-wiki",
  relPath: "ds/bit.md",
  title: "树状数组",
  tags: [],
  bodyMd: "## 简介\n\n树状数组支持单点修改与前缀和查询。",
  render: {
    sections: [
      {
        anchor: "简介",
        level: 2,
        heading: "简介",
        blocks: [
          { type: "heading", level: 2, anchor: "简介", content: [{ type: "text", text: "简介" }] },
          { type: "paragraph", content: [{ type: "text", text: "树状数组支持单点修改与前缀和查询。" }] },
        ],
      },
    ],
  },
  skillLinks: [],
};

const mountedMode = signal(false);

setWikiBridgeOverride({
  infoWikiListPacks: () => ({ ok: true, packs: mountedMode() ? [SAMPLE_PACK, SAMPLE_PLUGIN_PACK] : [] }),
  infoWikiGetNav: () => ({ ok: true, nodes: SAMPLE_NAV }),
  infoWikiGetDoc: (docUid) => ({
    ok: true,
    doc: docUid === "doc-bit" ? SAMPLE_DOC_BIT : SAMPLE_DOC_SEG,
  }),
  infoWikiResolvePath: (_packId, relPath) => ({
    ok: true,
    docUid: relPath.includes("bit") ? "doc-bit" : "doc-seg",
  }),
  infoWikiGetSkillLinksForDoc: (docUid) => ({
    ok: true,
    links: docUid === "doc-seg" ? (SAMPLE_DOC_SEG.skillLinks ?? []) : [],
  }),
  infoWikiSearch: (query) => ({
    ok: true,
    hits: query.includes("修改")
      ? [
          {
            docUid: "doc-seg",
            packId: "oi-wiki",
            packName: "OI-wiki",
            relPath: "ds/seg.md",
            title: "线段树",
            headingPath: "线段树 / 区间修改",
            sectionId: "区间修改",
            excerpt: "线段树的懒标记下传。",
            estTokens: 10,
            score: 1,
            matchKind: "heading",
            moreMatches: 2,
          },
        ]
      : [],
  }),
});

function Harness() {
  return (
    <View style={{ flex: 1, flexDirection: "column" }} class="bg-card">
      <View style={{ flexDirection: "row", padding: SPACE[4], gap: SPACE[4] }}>
        <Btn
          testID="harness-toggle-mounted"
          size="sm"
          variant="outline"
          label="Toggle Mounted"
          onPress={() => {
            mountedMode.set(!mountedMode());
            bumpInfoRevision();
          }}
        />
        <Btn testID="harness-open-manager" size="sm" variant="outline" label="Manager" onPress={() => wikiManagerOpen.set(true)} />
      </View>
      <View style={{ flex: 1, minHeight: 0 }}>
        <WikiView active />
      </View>
    </View>
  );
}

mount(Harness);

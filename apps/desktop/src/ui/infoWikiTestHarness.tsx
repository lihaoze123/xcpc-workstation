// Headless test harness for the offline wiki (`WikiView`): switches between the empty state (no
// packs) and a mounted pack with a navigation tree and two pages whose reader documents (Core's
// `render` tree) carry a disclosure, a tab group, a blocked image and two sections.

import { mount, signal, View } from "nsh";
import { languagePref } from "./i18n";
import type { WikiDoc, WikiNavNode, WikiPack } from "./info/types";
import { setWikiBridgeOverride } from "./info/wikiBridge";
import { WikiView } from "./info/WikiView";
import { Btn } from "./kit";
import { bumpInfoRevision, wikiManagerOpen } from "./store";
import { SPACE } from "./tokens";

languagePref.set("zh-CN");

const SAMPLE_PACK: WikiPack = {
  pack_id: "oi-wiki",
  name: "OI-wiki",
  kind: "local_dir",
  layout_flavor: "mkdocs",
  root_path: "/tmp/oi-wiki",
  docs_dir: "docs",
  license: "CC BY-SA 4.0",
  upstream_repo: "https://github.com/OI-wiki/OI-wiki",
  attribution: {
    title: "OI-wiki",
    author: "OI-wiki Contributors",
    source: "https://github.com/OI-wiki/OI-wiki",
    license_url: "https://creativecommons.org/licenses/by-sa/4.0/",
    sata_notice: "本项目遵循 SATA 协议，欢迎 Star 致谢全体作者。",
  },
  doc_count: 2,
  created_at: 1700000000,
};

const SAMPLE_PLUGIN_PACK: WikiPack = {
  pack_id: "cp-algorithms",
  name: "CP-Algorithms",
  kind: "plugin_pack",
  plugin_id: "cp-algorithms",
  layout_flavor: "mkdocs",
  root_path: "/tmp/plugins/cp-algorithms",
  docs_dir: "src",
  license: "CC BY-SA 4.0",
  doc_count: 168,
  created_at: 1700000010,
};

const SAMPLE_NAV: WikiNavNode[] = [
  {
    title: "数据结构",
    children: [
      { title: "线段树", rel_path: "ds/seg.md", doc_uid: "doc-seg" },
      { title: "树状数组", rel_path: "ds/bit.md", doc_uid: "doc-bit" },
    ],
  },
];

const SAMPLE_DOC_SEG: WikiDoc = {
  doc_uid: "doc-seg",
  pack_id: "oi-wiki",
  rel_path: "ds/seg.md",
  title: "线段树",
  tags: ["ds", "tree"],
  body_md: "## 简介\n\n线段树支持区间查询与修改。",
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
  skill_links: [
    {
      skill_node_id: "ds.seg_tree",
      pack_id: "oi-wiki",
      target_doc_uid: "doc-seg",
      link_kind: "primary",
      origin: "builtin",
    },
  ],
};

const SAMPLE_DOC_BIT: WikiDoc = {
  doc_uid: "doc-bit",
  pack_id: "oi-wiki",
  rel_path: "ds/bit.md",
  title: "树状数组",
  body_md: "## 简介\n\n树状数组支持单点修改与前缀和查询。",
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
  skill_links: [],
};

const mountedMode = signal(false);

setWikiBridgeOverride({
  infoWikiListPacks: () => ({ ok: true, reportJson: JSON.stringify(mountedMode() ? [SAMPLE_PACK, SAMPLE_PLUGIN_PACK] : []) }),
  infoWikiGetNav: () => ({ ok: true, reportJson: JSON.stringify(SAMPLE_NAV) }),
  infoWikiGetDoc: (docUid) => ({
    ok: true,
    reportJson: JSON.stringify(docUid === "doc-bit" ? SAMPLE_DOC_BIT : SAMPLE_DOC_SEG),
  }),
  infoWikiResolvePath: (_packId, relPath) => ({
    ok: true,
    reportJson: JSON.stringify({ doc_uid: relPath.includes("bit") ? "doc-bit" : "doc-seg" }),
  }),
  infoWikiGetSkillLinksForDoc: (docUid) => ({
    ok: true,
    reportJson: JSON.stringify(docUid === "doc-seg" ? SAMPLE_DOC_SEG.skill_links : []),
  }),
  infoWikiSearch: (query) => ({
    ok: true,
    reportJson: JSON.stringify(
      query.includes("修改")
        ? [
            {
              doc_uid: "doc-seg",
              pack_id: "oi-wiki",
              pack_name: "OI-wiki",
              rel_path: "ds/seg.md",
              title: "线段树",
              heading_path: "线段树 / 区间修改",
              section_id: "区间修改",
              excerpt: "线段树的懒标记下传。",
              est_tokens: 10,
              score: 1,
              match_kind: "heading",
              more_matches: 2,
            },
          ]
        : [],
    ),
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

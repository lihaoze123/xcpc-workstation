// Headless harness for 笔记 (`NotesView`, Phase 10 §4): an in-memory notes bridge.

import { mount, Text, View } from "nsh";
import type { ActionResult } from "xcpc-workstation/native";
import { languagePref } from "./i18n";
import { setNotesBridgeOverride } from "./notes/notesBridge";
import { NotesView } from "./notes/NotesView";
import type { NoteLinks, NoteView } from "./notes/types";
import { info, notesContext, revision } from "./store";
import { SPACE } from "./tokens";

languagePref.set("zh-CN");
info.set({ ...info(), root: "/tmp/ws", readOnly: false });

function note(id: string, body: string, tags: string[], links: NoteLinks): NoteView {
  return {
    id,
    created: "2026-12-04T14:30:00+08:00",
    updated: "2026-12-04T14:30:00+08:00",
    links,
    tags,
    body,
    render: { blocks: [{ type: "paragraph", content: [{ type: "text", text: body }] }] },
  };
}

let store: NoteView[] = [
  note("20261204-143000", "F 题卡在区间合并的边界 #dp", ["dp"], { problems: ["board:c1/F"] }),
  note("20261203-090000", "最短路复习 #graph", ["graph"], { wikis: ["doc-seg"] }),
];
let seq = 0;
const writes: string[] = [];

const labels = {
  "problems:board:c1/F": { label: "沈阳站 F", contest_id: "c1" },
  "wikis:doc-seg": { label: "线段树" },
  "contest:c1": { label: "沈阳站", contest_id: "c1", session_id: "vp-1" },
};

const ok = (value: unknown) => ({ ok: true, reportJson: JSON.stringify(value) });

setNotesBridgeOverride({
  notesList: (reqJson) => {
    const req = JSON.parse(reqJson) as { query?: string; tag?: string; link?: string; limit?: number };
    const notes = store.filter(
      (n) =>
        (!req.tag || n.tags.includes(req.tag)) &&
        (!req.query || n.body.includes(req.query)) &&
        (!req.link ||
          (req.link === "contest:c1"
            ? (n.links.problems ?? []).some((p) => p.startsWith("board:c1/")) || (n.links.vps ?? []).includes("vp-1")
            : JSON.stringify(n.links).includes(req.link.slice(req.link.indexOf(":") + 1)))),
    );
    const counts = new Map<string, number>();
    for (const n of store) for (const t of n.tags) counts.set(t, (counts.get(t) ?? 0) + 1);
    return ok({
      notes,
      total: notes.length,
      all: store.length,
      tags: [...counts].map(([tag, count]) => ({ tag, count })),
      labels,
    });
  },
  notesWrite: (reqJson) => {
    writes.push(reqJson);
    const req = JSON.parse(reqJson) as { id?: string; body: string; links?: NoteLinks };
    const n = note(req.id ?? `new-${++seq}`, req.body, [], req.links ?? {});
    store = [n, ...store.filter((x) => x.id !== n.id)];
    return ok(n);
  },
  notesDelete: (id) => {
    store = store.filter((n) => n.id !== id);
    return { ok: true } as ActionResult;
  },
  notesLinkCounts: () => ok({ "contest:c1": 1, "problems:board:c1/F": 1 }),
  notesLinkCandidates: () => ok({ groups: [{ kind: "skills", items: [{ target: "dp.knapsack", label: { zh: "背包", en: "Knapsack" } }] }] }),
});

export default function NotesHarness() {
  return (
    <View style={{ flex: 1 }} class="bg-card">
      <View style={{ flexDirection: "row", gap: SPACE[8] }}>
        <Text testID="harness-context" onPress={() => notesContext.set({ link: "contest:c1", seq: 1 })}>
          Context
        </Text>
        <Text testID="harness-writes">{`writes:${revision() >= 0 ? writes.length : 0}`}</Text>
        <Text testID="harness-last-write">{revision() >= 0 ? (writes[writes.length - 1] ?? "") : ""}</Text>
      </View>
      <NotesView active />
    </View>
  );
}

mount(NotesHarness);

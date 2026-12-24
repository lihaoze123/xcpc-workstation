// Headless harness for 笔记 (`NotesView`, Phase 10 §4 / 10.5 §3): an in-memory notes bridge.

import { mount, signal, Text, View } from "nsh";
import type { ActionResult } from "xcpc-workstation/native";
import { languagePref } from "./i18n";
import { setNotesBridgeOverride } from "./notes/notesBridge";
import { openNoteById } from "./notes/notesNav";
import { NotesView } from "./notes/NotesView";
import type { NoteLinkKind, NoteLinks, NoteView } from "./notes/types";
import { flushAllBeforeQuit, info, notesContext, revision } from "./store";
import { SPACE } from "./tokens";

languagePref.set("zh-CN");
info.set({ ...info(), root: "/tmp/ws", readOnly: false });

function note(id: string, body: string, tags: string[], links: NoteLinks, pinned = false): NoteView {
  return {
    id,
    created: "2026-12-04T14:30:00+08:00",
    updated: "2026-12-04T14:30:00+08:00",
    links,
    tags,
    pinned,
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
    const req = JSON.parse(reqJson) as {
      query?: string;
      tag?: string;
      link?: string;
      link_kind?: NoteLinkKind;
      pinned?: boolean;
      limit?: number;
    };
    const terms = (req.query ?? "")
      .trim()
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean);
    const notes = store
      .filter(
        (n) =>
          (!req.tag || n.tags.includes(req.tag)) &&
          (!req.pinned || Boolean(n.pinned)) &&
          (!req.link_kind || (n.links[req.link_kind]?.length ?? 0) > 0) &&
          (terms.length === 0 || terms.every((term) => n.body.toLowerCase().includes(term))) &&
          (!req.link ||
            (req.link === "contest:c1"
              ? (n.links.problems ?? []).some((p) => p.startsWith("board:c1/")) || (n.links.vps ?? []).includes("vp-1")
              : JSON.stringify(n.links).includes(req.link.slice(req.link.indexOf(":") + 1)))),
      )
      .sort((a, b) => Number(Boolean(b.pinned)) - Number(Boolean(a.pinned)));
    const counts = new Map<string, number>();
    let pinnedCount = 0;
    for (const n of store) {
      if (n.pinned) pinnedCount++;
      for (const t of n.tags) counts.set(t, (counts.get(t) ?? 0) + 1);
    }
    return ok({
      notes,
      total: notes.length,
      all: store.length,
      pinned: pinnedCount,
      tags: [...counts].map(([tag, count]) => ({ tag, count })),
      labels,
    });
  },
  notesWrite: (reqJson) => {
    writes.push(reqJson);
    const req = JSON.parse(reqJson) as { id?: string; body: string; links?: NoteLinks; pinned?: boolean };
    const existing = req.id ? store.find((x) => x.id === req.id) : undefined;
    const n = note(req.id ?? `new-${++seq}`, req.body, existing?.tags ?? [], req.links ?? {}, req.pinned ?? existing?.pinned ?? false);
    store = [n, ...store.filter((x) => x.id !== n.id)];
    return ok(n);
  },
  notesSetPinned: (id, pinned) => {
    const target = store.find((n) => n.id === id);
    if (!target) return { ok: false, error: "not found" };
    const updated = { ...target, pinned };
    store = store.map((n) => (n.id === id ? updated : n));
    return ok(updated);
  },
  notesDelete: (id) => {
    store = store.filter((n) => n.id !== id);
    return { ok: true } as ActionResult;
  },
  notesRenderMarkdown: (text) =>
    ok({ blocks: [{ type: "paragraph", content: [{ type: "text", text }] }] }),
  pickAndImportNoteAsset: async () =>
    ok({
      rel_path: "assets/diagram.png",
      file_name: "diagram.png",
      is_image: true,
      size: 1024,
      markdown: "![diagram.png](assets/diagram.png)",
    }),
  notesLinkCounts: () => ok({ "contest:c1": 1, "problems:board:c1/F": 1 }),
  notesLinkCandidates: () => ok({ groups: [{ kind: "skills", items: [{ target: "dp.knapsack", label: { zh: "背包", en: "Knapsack" } }] }] }),
});

export default function NotesHarness() {
  const quitResult = signal("quit:none");
  let ctxSeq = 0;
  return (
    <View style={{ flex: 1 }} class="bg-card">
      <View style={{ flexDirection: "row", gap: SPACE[8] }}>
        <Text testID="harness-context" onPress={() => notesContext.set({ link: "contest:c1", seq: ++ctxSeq })}>
          Context
        </Text>
        <Text testID="harness-open-by-id" onPress={() => openNoteById("20261203-090000", true)}>
          OpenById
        </Text>
        <Text
          testID="harness-quit-flush"
          onPress={() => quitResult.set(`quit:${flushAllBeforeQuit() ? "allow" : "block"}`)}
        >
          QuitFlush
        </Text>
        <Text testID="harness-quit-result">{quitResult()}</Text>
        <Text testID="harness-writes">{`writes:${revision() >= 0 ? writes.length : 0}`}</Text>
        <Text testID="harness-last-write">{revision() >= 0 ? (writes[writes.length - 1] ?? "") : ""}</Text>
      </View>
      <NotesView active />
    </View>
  );
}

mount(NotesHarness);

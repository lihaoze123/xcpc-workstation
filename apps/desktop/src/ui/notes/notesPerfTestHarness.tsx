// Headless harness verifying NotesView async batching, offset pagination, and single-note id lookup.

import { mount, signal, Text, untracked, View } from "nsh";
import { languagePref } from "../i18n";
import { info, revision } from "../store/workspace";
import { SPACE } from "../tokens";
import { setNotesBridgeOverride, type NotesListRequest } from "./notesBridge";
import { openNoteById } from "./notesNav";
import { NotesView } from "./NotesView";
import type { NoteLinkKind, NoteLinks, NoteView } from "./types";

languagePref.set("zh-CN");
info.set({ ...info(), root: "/tmp/ws", readOnly: false });

function makeNote(index: number): NoteView {
  const id = `note-${String(index).padStart(3, "0")}`;
  const links: NoteLinks = {};
  if (index % 2 === 0) links.problems = [`board:c1/P${index}`];
  if (index % 3 === 0) links.vps = [`vp-${index}`];
  if (index % 5 === 0) links.wikis = [`wiki-${index}`];
  if (index % 7 === 0) links.skills = [`skill-${index}`];
  if (index % 11 === 0) links.snippets = [`snip-${index}`];
  const body = `Note ${id} content for pagination test #tag${index % 3}`;
  return {
    id,
    created: "2026-12-04T14:30:00+08:00",
    updated: "2026-12-04T14:30:00+08:00",
    links,
    tags: [`tag${index % 3}`],
    pinned: index === 0,
    body,
    render: { blocks: [{ type: "paragraph", content: [{ type: "text", text: body }] }] },
  };
}

const ALL_NOTES: NoteView[] = Array.from({ length: 65 }, (_, i) => makeNote(i));
const KIND_COUNTS: Record<NoteLinkKind, number> = {
  problems: ALL_NOTES.filter((n) => (n.links.problems?.length ?? 0) > 0).length,
  vps: ALL_NOTES.filter((n) => (n.links.vps?.length ?? 0) > 0).length,
  wikis: ALL_NOTES.filter((n) => (n.links.wikis?.length ?? 0) > 0).length,
  skills: ALL_NOTES.filter((n) => (n.links.skills?.length ?? 0) > 0).length,
  snippets: ALL_NOTES.filter((n) => (n.links.snippets?.length ?? 0) > 0).length,
};

let syncCalls = 0;
const asyncRequests: NotesListRequest[] = [];
const logTick = signal(0);

setNotesBridgeOverride({
  notesList: () => {
    syncCalls += 1;
    queueMicrotask(() => logTick.set(untracked(logTick) + 1));
    return {
      ok: true,
      data: { notes: [], total: 0, all: ALL_NOTES.length, pinned: 1, tags: [], labels: {} },
    };
  },
  notesListAsync: async (reqArg) => {
    const req = reqArg ?? {};
    asyncRequests.push(req);
    queueMicrotask(() => logTick.set(untracked(logTick) + 1));

    let matched = ALL_NOTES;
    if (req.id) {
      matched = matched.filter((n) => n.id === req.id);
    }
    if (req.tag) {
      matched = matched.filter((n) => n.tags.includes(req.tag!));
    }
    if (req.linkKind) {
      const kind = req.linkKind as NoteLinkKind;
      matched = matched.filter((n) => (n.links[kind]?.length ?? 0) > 0);
    }
    if (req.pinned !== undefined && req.pinned !== null) {
      matched = matched.filter((n) => Boolean(n.pinned) === req.pinned);
    }
    const total = matched.length;
    const offset = req.offset ?? 0;
    const limit = req.limit ?? matched.length;
    const page = matched.slice(offset, offset + limit);

    return {
      ok: true,
      data: {
        notes: page,
        total,
        all: ALL_NOTES.length,
        pinned: 1,
        tags: req.includeTags === false ? [] : [{ tag: "tag0", count: 22 }],
        labels: {},
        ...(req.includeKindCounts ? { kindCounts: KIND_COUNTS } : {}),
      },
    };
  },
  notesLinkCounts: () => ({ ok: true, counts: {} }),
  notesLinkCandidates: () => ({ ok: true, groups: [] }),
});

export default function NotesPerfHarness() {
  return (
    <View style={{ flex: 1 }} class="bg-card">
      <View style={{ flexDirection: "row", gap: SPACE[8] }}>
        <Text testID="perf-trigger-rev" onPress={() => revision.set(untracked(revision) + 1)}>
          BumpRev
        </Text>
        <Text testID="perf-open-missing" onPress={() => openNoteById("note-060", true)}>
          OpenMissing
        </Text>
      </View>
      <Text testID="perf-stats" style={{ numberOfLines: 1 }}>
        {logTick() >= 0
          ? JSON.stringify({
              syncCalls,
              asyncCount: asyncRequests.length,
              requests: asyncRequests,
            })
          : ""}
      </Text>
      <NotesView active />
    </View>
  );
}

mount(NotesPerfHarness);

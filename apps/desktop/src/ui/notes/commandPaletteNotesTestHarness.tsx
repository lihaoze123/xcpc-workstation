// Headless harness verifying CommandPalette debounced notesListAsync projections and stale-response dropping.

import { mount, signal, Text, untracked, View } from "nsh";
import type { JsonReportResultJs } from "xcpc-workstation/native";
import { CommandPalette } from "../CommandPalette";
import { languagePref } from "../i18n";
import { info, paletteOpen } from "../store";
import { SPACE } from "../tokens";
import { setNotesBridgeOverride, type NotesListRequest } from "./notesBridge";
import type { NoteView } from "./types";

languagePref.set("zh-CN");
info.set({ ...info(), root: "/tmp/ws", readOnly: false });
paletteOpen.set(true);

let syncCalls = 0;
const asyncRequests: NotesListRequest[] = [];
const pending: Array<{
  req: NotesListRequest;
  resolve: (res: JsonReportResultJs) => void;
}> = [];
const logTick = signal(0);

function makeRes(noteId: string, body: string): JsonReportResultJs {
  const note: NoteView = {
    id: noteId,
    created: "2026-12-04T14:30:00+08:00",
    updated: "2026-12-04T14:30:00+08:00",
    links: {},
    tags: ["dp"],
    pinned: false,
    body,
  };
  return {
    ok: true,
    reportJson: JSON.stringify({
      notes: [note],
      total: 1,
      all: 1,
      pinned: 0,
      tags: [],
      labels: {},
    }),
  };
}

setNotesBridgeOverride({
  notesList: () => {
    syncCalls += 1;
    queueMicrotask(() => logTick.set(untracked(logTick) + 1));
    return makeRes("sync-note", "SYNC_SHOULD_NOT_RUN");
  },
  notesListAsync: (reqJson) => {
    const req = JSON.parse(reqJson) as NotesListRequest;
    asyncRequests.push(req);
    return new Promise<JsonReportResultJs>((resolve) => {
      pending.push({ req, resolve });
      queueMicrotask(() => logTick.set(untracked(logTick) + 1));
    });
  },
});

export default function CommandPaletteNotesHarness() {
  return (
    <View style={{ flex: 1 }} class="bg-card">
      <View testID="cp-host" style={{ flex: 1 }}>
        <CommandPalette />
      </View>
      <View style={{ position: "absolute", top: 0, left: 0, flexDirection: "row", gap: SPACE[8], zIndex: 200 }}>
        <Text
          testID="cp-resolve-initial"
          onPress={() => {
            const first = pending.shift();
            if (first) {
              first.resolve(makeRes("init-1", "Initial Recent Note"));
              logTick.set(logTick() + 1);
            }
          }}
        >
          ResolveInitial
        </Text>
        <Text
          testID="cp-resolve-latest"
          onPress={() => {
            const last = pending.pop();
            if (last) {
              last.resolve(makeRes("latest-1", "Newest Result Body"));
              logTick.set(logTick() + 1);
            }
          }}
        >
          ResolveLatest
        </Text>
        <Text
          testID="cp-resolve-oldest"
          onPress={() => {
            const first = pending.shift();
            if (first) {
              first.resolve(makeRes("stale-1", "Stale Result Body"));
              logTick.set(logTick() + 1);
            }
          }}
        >
          ResolveOldest
        </Text>
        <Text testID="cp-stats">
          {logTick() >= 0
            ? JSON.stringify({
                syncCalls,
                pendingCount: pending.length,
                requests: asyncRequests,
              })
            : ""}
        </Text>
      </View>
    </View>
  );
}

mount(CommandPaletteNotesHarness);

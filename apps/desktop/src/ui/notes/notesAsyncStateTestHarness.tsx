// Headless harness for NotesView AsyncData loading, initial error + Retry, and background reload error toast.

import { mount, signal, Text, untracked, View } from "nsh";
import "../theme";
import type { NotesListResultJs } from "xcpc-workstation/native";
import { languagePref } from "../i18n";
import { info, revision } from "../store/workspace";
import { currentToast, dismissToast, ToastHost } from "../Toast";
import { setNotesBridgeOverride } from "./notesBridge";
import { NotesView } from "./NotesView";
import type { NoteView } from "./types";
import { SPACE } from "../tokens";

languagePref.set("en");
info.set({ ...info(), root: "/tmp/ws-notes-async", readOnly: false });

function makeNote(id: string, body: string): NoteView {
  return {
    id,
    created: "2026-12-04T14:30:00+08:00",
    updated: "2026-12-04T14:30:00+08:00",
    links: {},
    tags: ["dp"],
    pinned: false,
    body,
    render: { blocks: [{ type: "paragraph", content: [{ type: "text", text: body }] }] },
  };
}

const SAMPLE_NOTE = makeNote("note-1", "Segment tree lazy propagation");

type PendingReq = {
  resolve: (res: NotesListResultJs) => void;
};

const pending: PendingReq[] = [];
const callCount = signal(0);

setNotesBridgeOverride({
  notesListAsync: () => {
    callCount.set(untracked(callCount) + 1);
    return new Promise<NotesListResultJs>((resolve) => {
      pending.push({ resolve });
    });
  },
  notesLinkCounts: () => ({ ok: true, counts: {} }),
  notesLinkCandidates: () => ({ ok: true, groups: [] }),
});

function resolveNext(res: NotesListResultJs) {
  const next = pending.shift();
  next?.resolve(res);
}

export default function NotesAsyncStateHarness() {
  return (
    <View style={{ flex: 1, flexDirection: "column" }} class="bg-background">
      <View style={{ flexDirection: "row", gap: SPACE[8], padding: SPACE[8] }}>
        <View
          testID="harness-resolve-error"
          onPress={() => resolveNext({ ok: false, code: "io", error: "disk read failed" })}
        >
          <Text>Resolve Error</Text>
        </View>
        <View
          testID="harness-resolve-data"
          onPress={() =>
            resolveNext({
              ok: true,
              data: {
                notes: [SAMPLE_NOTE],
                total: 1,
                all: 1,
                pinned: 0,
                tags: [{ tag: "dp", count: 1 }],
                labels: {},
              },
            })
          }
        >
          <Text>Resolve Data</Text>
        </View>
        <View
          testID="harness-bump-rev"
          onPress={() => {
            dismissToast();
            revision.set(revision() + 1);
          }}
        >
          <Text>Bump Rev</Text>
        </View>
        <Text testID="harness-calls">{`calls:${callCount()}`}</Text>
        <Text testID="harness-toast">{`toast:${currentToast()?.tone ?? "none"}`}</Text>
      </View>
      <View style={{ flex: 1, minHeight: 0 }}>
        <NotesView active />
      </View>
      <ToastHost />
    </View>
  );
}

mount(NotesAsyncStateHarness);

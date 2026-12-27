// Headless harness for workspace transition guard, cache resets, and unmount cleanup guards.

import process from "process";
import "../theme";
import { mount, signal, Text, View } from "nsh";
import type { ActionResult } from "xcpc-workstation/native";
import { languagePref } from "../i18n";
import { NewWorkspaceModal } from "../NewWorkspaceModal";
import { NoteFullscreenView } from "../notes/NoteFullscreenView";
import { setNotesBridgeOverride } from "../notes/notesBridge";
import { SnippetStudio } from "../snippets/SnippetStudio";
import {
  activeSnippetStudio,
  adoptNewWorkspace,
  closeWorkspace,
  confirmInitPendingFolder,
  flushAllBeforeQuit,
  info,
  openRecent,
  openSnippetStudio,
  openStudio,
  pendingInitFolder,
  preview,
  registerQuitFlusher,
  studio,
  workspaceVersion,
} from "../store";
import { currentToast, dismissToast, ToastHost } from "../Toast";
import { SPACE } from "../tokens";
import { clearPreservedInlineDrafts, hasPreservedInlineDraft, InlineFileEditor, type InlineFileIo } from "./BuildDetailPane";
import { StudioView } from "./StudioView";

languagePref.set("zh-CN");
clearPreservedInlineDrafts();
dismissToast();

const runId = `${Date.now()}-${Math.floor(Math.random() * 1e6)}`;
const baseDir = `/tmp/xcpc-ws-transition-test-${runId}`;
let wsADir = `${baseDir}/ws-a`;
let wsBDir = `${baseDir}/ws-b`;
const wsCDir = `${baseDir}/ws-c`;

const workspacesReady = signal(false);

async function seedWorkspaces() {
  const resA = await preview.initWorkspace(wsADir, null);
  wsADir = resA.root || wsADir;
  adoptNewWorkspace(resA);
  preview.createProblem("p1", "Problem A");
  const p1A = preview.read("problems/p1/statement.md");
  preview.save("problems/p1/statement.md", "# WS-A statement", p1A.hash);
  preview.createSnippet("seg-tree", JSON.stringify({ title: "SegTree A" }), "// wsA-snippet", "wsA notes");

  const resB = await preview.initWorkspace(wsBDir, null);
  wsBDir = resB.root || wsBDir;
  adoptNewWorkspace(resB);
  preview.createProblem("p1", "Problem B");
  const p1B = preview.read("problems/p1/statement.md");
  preview.save("problems/p1/statement.md", "# WS-B statement", p1B.hash);
  preview.createSnippet("seg-tree", JSON.stringify({ title: "SegTree B" }), "// wsB-snippet", "wsB notes");

  // Start on Workspace A.
  await openRecent(wsADir);
  languagePref.set("zh-CN");
  dismissToast();
  workspacesReady.set(true);
}

void seedWorkspaces();

// Mock in-memory disks per workspace for InlineFileEditor isolation tests.
interface DiskFile {
  content: string;
  hash: string;
}
const inlineDisks: Record<string, Map<string, DiskFile>> = {
  A: new Map([
    ["p1:std.cpp", { content: "// wsA-std", hash: "a-std-1" }],
    ["p1:checker.cpp", { content: "// wsA-chk", hash: "a-chk-1" }],
  ]),
  B: new Map([
    ["p1:std.cpp", { content: "// wsB-std", hash: "b-std-1" }],
    ["p1:checker.cpp", { content: "// wsB-chk", hash: "b-chk-1" }],
  ]),
  C: new Map([
    ["p1:std.cpp", { content: "// wsC-std", hash: "c-std-1" }],
    ["p1:checker.cpp", { content: "// wsC-chk", hash: "c-chk-1" }],
  ]),
};

let activeInlineDisk: "A" | "B" | "C" = "A";
let inlineSaveSeq = 0;

// Spy bridge for NoteFullscreenView tests.
let noteWrites = 0;
let noteHandbacks = 0;
setNotesBridgeOverride({
  notesWrite: () => {
    noteWrites += 1;
    return { ok: true, reportJson: JSON.stringify({ id: "n1", created: "", updated: "", links: {}, tags: [], pinned: false, body: "" }) };
  },
  notesList: () => ({ ok: true, reportJson: JSON.stringify({ notes: [], total: 0, all: 0, pinned: 0, tags: [], labels: {} }) }),
  notesSetPinned: () => ({ ok: true, reportJson: "{}" }),
  notesDelete: () => ({ ok: true }) as ActionResult,
  notesRenderMarkdown: () => ({ ok: true, reportJson: JSON.stringify({ blocks: [] }) }),
  notesLinkCounts: () => ({ ok: true, reportJson: "{}" }),
  notesLinkCandidates: () => ({ ok: true, reportJson: JSON.stringify({ groups: [] }) }),
});

export default function WorkspaceTransitionHarness() {
  const mode = signal<"none" | "inline" | "snippet" | "studio" | "note">("none");
  const modalOpen = signal(false);
  const inlineRel = signal("std.cpp");
  const inlineMounted = signal(true);
  const inlineDiskTick = signal(0);
  const quitResult = signal("quit:none");
  const blockFlusher = signal(false);
  const snippetActive = signal(true);
  const studioActive = signal(true);
  const noteMounted = signal(true);
  const noteCounters = signal("note-writes:0|handbacks:0");
  const snippetDiskCheck = signal("snippet-check:none");
  const studioDiskCheck = signal("studio-check:none");
  const flushOrder = signal("order:none");

  let unregisterSynthetic: (() => void) | undefined;
  let syntheticFlushCount = 0;

  function setSyntheticBlocker(on: boolean) {
    unregisterSynthetic?.();
    unregisterSynthetic = undefined;
    blockFlusher.set(on);
    if (on) {
      unregisterSynthetic = registerQuitFlusher(() => {
        syntheticFlushCount += 1;
        flushOrder.set(`order:flushed-${syntheticFlushCount}`);
        return false;
      });
    }
  }

  function registerCleanSpyFlusher() {
    unregisterSynthetic?.();
    unregisterSynthetic = registerQuitFlusher(() => {
      syntheticFlushCount += 1;
      flushOrder.set(`order:clean-${syntheticFlushCount}`);
      return true;
    });
  }

  const inlineIo: InlineFileIo = {
    readPackageFile(slug, rel) {
      const f = inlineDisks[activeInlineDisk].get(`${slug}:${rel}`);
      if (!f) {
        return { ok: false, content: "", contentHash: "", sizeBytes: 0, tooLarge: false, code: "not_found", error: "missing" };
      }
      return { ok: true, content: f.content, contentHash: f.hash, sizeBytes: f.content.length, tooLarge: false };
    },
    savePackageFile(slug, rel, content, expectedHash) {
      inlineSaveSeq += 1;
      const disk = inlineDisks[activeInlineDisk];
      const key = `${slug}:${rel}`;
      const cur = disk.get(key);
      if (expectedHash && cur && cur.hash !== expectedHash) {
        setTimeout(() => inlineDiskTick.set(inlineDiskTick() + 1), 0);
        return { ok: false, conflict: true, contentHash: cur.hash };
      }
      const nextHash = `h-${inlineSaveSeq}`;
      disk.set(key, { content, hash: nextHash });
      inlineDiskTick.set(inlineDiskTick() + 1);
      return { ok: true, conflict: false, contentHash: nextHash };
    },
  };

  const activeWsLabel = () => {
    const r = info().root;
    if (r === wsADir) return "ws:A";
    if (r === wsBDir) return "ws:B";
    if (r === wsCDir) return "ws:C";
    if (!r) return "ws:none";
    return `ws:other:${r}`;
  };

  const toastSummary = () => {
    const cur = currentToast();
    return cur ? `toast:${cur.tone}:${cur.text}` : "toast:none";
  };

  return (
    <If when={workspacesReady()}>
      <View style={{ flex: 1, gap: SPACE[6], padding: SPACE[8] }} class="bg-card">
        {/* Control bar */}
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
          <Text testID="btn-switch-a" onPress={() => void openRecent(wsADir)}>SwitchA</Text>
          <Text testID="btn-switch-b" onPress={() => void openRecent(wsBDir)}>SwitchB</Text>
          <Text testID="btn-close-ws" onPress={() => void closeWorkspace()}>CloseWS</Text>
          <Text
            testID="btn-confirm-pending"
            onPress={() => {
              pendingInitFolder.set(wsCDir);
              void confirmInitPendingFolder();
            }}
          >
            ConfirmPending
          </Text>
        <Text testID="btn-block-on" onPress={() => setSyntheticBlocker(true)}>BlockOn</Text>
        <Text testID="btn-block-off" onPress={() => setSyntheticBlocker(false)}>BlockOff</Text>
        <Text testID="btn-clean-spy" onPress={() => registerCleanSpyFlusher()}>CleanSpy</Text>
        <Text testID="btn-dismiss-toast" onPress={() => dismissToast()}>DismissToast</Text>
        <Text testID="btn-open-modal" onPress={() => modalOpen.set(true)}>OpenModal</Text>
        <Text
          testID="btn-quit-flush"
          onPress={() => quitResult.set(`quit:${flushAllBeforeQuit() ? "allow" : "block"}`)}
        >
          QuitFlush
        </Text>
      </View>

      {/* Mode & scenario controls */}
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
        <Text testID="mode-inline" onPress={() => { mode.set("inline"); inlineMounted.set(true); }}>ModeInline</Text>
        <Text testID="inline-std" onPress={() => inlineRel.set("std.cpp")}>InlineStd</Text>
        <Text testID="inline-checker" onPress={() => inlineRel.set("checker.cpp")}>InlineChecker</Text>
        <Text
          testID="inline-ext-std-a"
          onPress={() => {
            inlineDisks.A.set("p1:std.cpp", { content: "// wsA-external", hash: "a-std-ext" });
            inlineDiskTick.set(inlineDiskTick() + 1);
          }}
        >
          InlineExtA
        </Text>
        <Text
          testID="inline-swap-b"
          onPress={() => {
            activeInlineDisk = "B";
            workspaceVersion.set(workspaceVersion() + 1);
            inlineDiskTick.set(inlineDiskTick() + 1);
          }}
        >
          InlineSwapB
        </Text>
        <Text
          testID="inline-swap-c-unmount"
          onPress={() => {
            activeInlineDisk = "C";
            workspaceVersion.set(workspaceVersion() + 1);
            inlineMounted.set(false);
            inlineDiskTick.set(inlineDiskTick() + 1);
          }}
        >
          InlineSwapCUnmount
        </Text>

        <Text
          testID="mode-snippet"
          onPress={async () => {
            await openRecent(wsADir);
            snippetActive.set(true);
            openSnippetStudio("seg-tree");
            mode.set("snippet");
          }}
        >
          ModeSnippet
        </Text>
        <Text
          testID="snippet-switch-b-unmount"
          onPress={async () => {
            await openRecent(wsBDir);
            snippetActive.set(false);
            mode.set("none");
          }}
        >
          SnippetSwitchBUnmount
        </Text>
        <Text
          testID="snippet-verify-disks"
          onPress={async () => {
            const resA = await preview.openWorkspace(wsADir, false);
            const jsonA = preview.loadSnippetJson("seg-tree");
            const resB = await preview.openWorkspace(wsBDir, false);
            const jsonB = preview.loadSnippetJson("seg-tree");
            const codeA = JSON.parse(jsonA.reportJson ?? "{}")?.detail?.code?.text ?? "";
            const codeB = JSON.parse(jsonB.reportJson ?? "{}")?.detail?.code?.text ?? "";
            snippetDiskCheck.set(`snippet-check:A=${codeA}|B=${codeB}|roots=${Boolean(resA.root && resB.root)}`);
          }}
        >
          SnippetVerify
        </Text>

        <Text
          testID="mode-studio"
          onPress={async () => {
            await openRecent(wsADir);
            studioActive.set(true);
            openStudio({ target: "problem", id: "p1" });
            mode.set("studio");
          }}
        >
          ModeStudio
        </Text>
        <Text
          testID="studio-open-p1-b"
          onPress={() => {
            openStudio({ target: "problem", id: "p1" });
          }}
        >
          StudioOpenP1B
        </Text>
        <Text
          testID="studio-verify-disks"
          onPress={async () => {
            const curRoot = info().root;
            await preview.openWorkspace(wsADir, false);
            const textA = preview.read("problems/p1/statement.md").text;
            await preview.openWorkspace(wsBDir, false);
            const textB = preview.read("problems/p1/statement.md").text;
            if (curRoot) await preview.openWorkspace(curRoot, false);
            studioDiskCheck.set(`studio-check:A=${textA.trim()}|B=${textB.trim()}`);
          }}
        >
          StudioVerify
        </Text>

        <Text
          testID="mode-note"
          onPress={() => {
            noteWrites = 0;
            noteHandbacks = 0;
            noteCounters.set("note-writes:0|handbacks:0");
            noteMounted.set(true);
            mode.set("note");
          }}
        >
          ModeNote
        </Text>
        <Text
          testID="note-bump-wv"
          onPress={() => {
            workspaceVersion.set(workspaceVersion() + 1);
          }}
        >
          NoteBumpWV
        </Text>
        <Text
          testID="note-unmount"
          onPress={() => {
            noteMounted.set(false);
            noteCounters.set(`note-writes:${noteWrites}|handbacks:${noteHandbacks}`);
          }}
        >
          NoteUnmount
        </Text>
      </View>

      {/* Telemetry readouts */}
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[8] }}>
        <Text testID="active-ws">{activeWsLabel()}</Text>
        <Text testID="toast-summary">{toastSummary()}</Text>
        <Text testID="quit-result">{quitResult()}</Text>
        <Text testID="flush-order">{flushOrder()}</Text>
        <Text testID="preserved-a-std">{`preserved-std:${inlineRel() && inlineDiskTick() >= 0 && workspaceVersion() >= 0 ? hasPreservedInlineDraft("p1", "std.cpp") : false}`}</Text>
        <Text testID="inline-disk-b">{`inline-disk-b:${inlineDiskTick() >= 0 ? (inlineDisks.B.get("p1:std.cpp")?.content ?? "") : ""}`}</Text>
        <Text testID="inline-disk-c">{`inline-disk-c:${inlineDiskTick() >= 0 ? (inlineDisks.C.get("p1:std.cpp")?.content ?? "") : ""}`}</Text>
        <Text testID="snippet-disk-check">{snippetDiskCheck()}</Text>
        <Text testID="studio-disk-check">{studioDiskCheck()}</Text>
        <Text testID="note-counters">{noteCounters()}</Text>
      </View>

      <If when={mode() === "inline" && inlineMounted()}>
        <InlineFileEditor
          problemId="p1"
          relPath={inlineRel()}
          readOnly={false}
          title={inlineRel()}
          onSaved={() => {}}
          onOpenExternal={() => {}}
          fileIo={inlineIo}
        />
      </If>

      <If when={mode() === "snippet"}>
        <SnippetStudio active={snippetActive() && Boolean(activeSnippetStudio())} />
      </If>

      <If when={mode() === "studio"}>
        <StudioView active={studioActive() && Boolean(studio())} />
      </If>

      <If when={mode() === "note" && noteMounted()}>
        <NoteFullscreenView
          active={() => true}
          labels={() => ({})}
          initialBody="unpublished wsA draft"
          readOnly={false}
          onBack={() => {}}
          onDraftHandback={() => {
            noteHandbacks += 1;
            noteCounters.set(`note-writes:${noteWrites}|handbacks:${noteHandbacks}`);
          }}
        />
      </If>

      <NewWorkspaceModal
        open={modalOpen()}
        onClose={() => modalOpen.set(false)}
        initialParentDir={wsCDir}
      />

      <ToastHost />
      </View>
    </If>
  );
}

mount(WorkspaceTransitionHarness);

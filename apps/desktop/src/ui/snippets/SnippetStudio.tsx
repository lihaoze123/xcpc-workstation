// Full-screen Single Snippet Studio: auto-saving left editor (`代码 | 说明 | 验板`),
// center live Typst preview (`PreviewCanvas` inheriting referencing TRD template & options),
// and right collapsible 320pt Info drawer (`Cmd+I`) for title/tags/complexity/verify specs.

import { cleanup, Clipboard, colorScheme, computed, effect, keymap, Scroll, signal, Text, untracked, View } from "nsh";
import { Editor, Input, ResizablePanel, ResizablePanelGroup } from "nsh/base";
import type { PreviewRequest, SnippetMetaPatchJs } from "xcpc-workstation/native";
import { RichMarkdownEditor, SourceModeToggle, type RichMarkdownEditorRef } from "../editor";
import { Icon } from "../Icon";
import { t, type MessageKey } from "../i18n";
import { Btn, Chip, createTransientFlag, FOCUS_RING, IconBtn, Segmented, tip, TruncText } from "../kit";
import { SectionEmpty } from "../layout";
import { InsetPanel } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { DialogHeader, Modal } from "../Modal";
import { NotesEntry } from "../notes/NotesEntry";
import { PreviewCanvas, type CanvasController } from "../studio/PreviewCanvas";
import { TitleBar } from "../TitleBar";
import { AiTopBarButton } from "../ai/AiTopBarButton";
import { showErrorToast, showToast } from "../Toast";
import { goInfoWiki } from "../info/infoStore";
import { activeSnippetStudio, bumpSnippetsRevision, closeSnippetStudio, openSnippetStudio, snippetsRevision } from "./snippetsStore";
import { preview } from "../store/bridge";
import { goSettings, spaceEnabled } from "../store/navigation";
import { info, registerQuitFlusher, revision, workspaceVersion } from "../store/workspace";
import { editorFontSize, editorLineHeight, editorSourceMode, MONO, monoFont } from "../theme";
import {
  buildSnippetFileBuffers,
  collectSnippetCodeFiles,
  mergeSnippetFileBuffers,
  resolveSnippetPreviewTemplate,
  snippetFileNameFromPath,
  snippetStatusStyle,
  verifyFileStarterTemplate,
  verifySpecFileName,
} from "./snippetLogic";
import type { SnippetDetailPayload, SnippetVerifySpec } from "./types";
import { runSnippetVerifyJob } from "./verifyJob";
import { wikiResolveSkill } from "../info/wikiBridge";
import { extractWikiRefsFromText } from "../info/wikiLogic";

import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, ROW, SPACE } from "../tokens";
type SnippetTab = "code" | "notes" | "verify";
type VerifyKindOption = "self" | "library_checker" | "problem";

export function SnippetStudio(props: { active: boolean }) {
  // Retain last active slug while SpaceStage slides out symmetrically.
  const slug = computed((prev: string | undefined): string => activeSnippetStudio() ?? prev ?? "");
  const payload = signal<SnippetDetailPayload | undefined>(undefined);
  const previewTemplate = signal<string>("trd-compact");
  const tab = signal<SnippetTab>("code");
  const infoOpen = signal(false);
  const fileBuffers = signal<Record<string, string>>({});
  const dirtyFiles = signal<ReadonlySet<string>>(new Set());
  const activeCodeFile = signal<string>("code.hpp");
  const createdFiles = signal<ReadonlySet<string>>(new Set());
  const pendingSaveFailure = signal<{ slug: string; onContinue: () => void } | undefined>(undefined);
  const verifying = signal(false);

  const codeText = () => fileBuffers()[activeCodeFile()] ?? "";
  const notesText = () => fileBuffers()["notes.md"] ?? "";
  const codeFiles = computed(() => collectSnippetCodeFiles(payload()?.detail, createdFiles()));

  function setFileBuffer(fileName: string, content: string, markDirty = true) {
    fileBuffers.set({ ...untracked(fileBuffers), [fileName]: content });
    if (markDirty) {
      const next = new Set(untracked(dirtyFiles));
      next.add(fileName);
      dirtyFiles.set(next);
    }
  }

  function clearDirtyState() {
    dirtyFiles.set(new Set());
    createdFiles.set(new Set());
  }

  function findVerifySpecForFile(fileName: string): SnippetVerifySpec | undefined {
    return (payload()?.detail.meta.verify ?? []).find((spec) => verifySpecFileName(spec) === fileName);
  }

  function openCodeFile(fileName: string) {
    const buffers = untracked(fileBuffers);
    if (!Object.prototype.hasOwnProperty.call(buffers, fileName)) {
      if (untracked(info).readOnly) return;
      const starter = verifyFileStarterTemplate(fileName, findVerifySpecForFile(fileName));
      setFileBuffer(fileName, starter, true);
      const nextCreated = new Set(untracked(createdFiles));
      nextCreated.add(fileName);
      createdFiles.set(nextCreated);
      scheduleAutoSave(false);
    }
    activeCodeFile.set(fileName);
    tab.set("code");
  }

  const nextVerifyFileName = computed(() => {
    const files = codeFiles();
    const dirty = dirtyFiles();
    const missingDeclared = files.find((entry) => !entry.existsOnDisk && !dirty.has(entry.fileName));
    if (missingDeclared) return missingDeclared.fileName;
    const existingNames = new Set(files.map((entry) => entry.fileName));
    if (!existingNames.has("test.cpp")) return "test.cpp";
    if (!existingNames.has("verify.cpp")) return "verify.cpp";
    let idx = 2;
    while (existingNames.has(`verify${idx}.cpp`)) idx += 1;
    return `verify${idx}.cpp`;
  });

  function createDefaultVerifyFile() {
    if (untracked(info).readOnly) return;
    openCodeFile(untracked(nextVerifyFileName));
  }

  // Editable metadata fields inside the collapsible Info drawer (review A)
  const metaTitle = signal("");
  const metaDesc = signal("");
  const metaTime = signal("");
  const metaSpace = signal("");
  const metaTags = signal("");
  const newVerifyKind = signal<VerifyKindOption>("self");
  const newVerifyTarget = signal("");
  const newVerifyAdapter = signal("");

  let autoSaveTimer: ReturnType<typeof setTimeout> | undefined;
  let compileTimer: ReturnType<typeof setTimeout> | undefined;
  let canvasCtrl: CanvasController | undefined;
  let notesEditorRef: RichMarkdownEditorRef | undefined;
  let syncingNotes = false;
  let loadedWorkspaceVersion = untracked(workspaceVersion);
  let lastWorkspaceVersion = loadedWorkspaceVersion;

  const copiedFlag = createTransientFlag(1500);

  function resolveTemplateFor(targetSlug: string) {
    const trdsRes = preview.listTrds();
    const trds = trdsRes.ok ? (trdsRes.trds ?? []) : [];
    previewTemplate.set(resolveSnippetPreviewTemplate(targetSlug, trds, "trd-compact"));
  }

  function loadDetail(targetSlug: string, resetTab = false) {
    if (!targetSlug) return;
    loadedWorkspaceVersion = untracked(workspaceVersion);
    const res = preview.loadSnippet(targetSlug);
    const parsed = res.ok ? (res.data ?? undefined) : undefined;
    if (!parsed) return;
    payload.set(parsed);
    metaTitle.set(parsed.detail.meta.title ?? "");
    metaDesc.set(parsed.detail.meta.description ?? "");
    metaTime.set(parsed.detail.meta.timeComplexity ?? "");
    metaSpace.set(parsed.detail.meta.spaceComplexity ?? "");
    metaTags.set((parsed.detail.meta.tags ?? []).join(", "));
    if (resetTab) {
      const nextBuffers = buildSnippetFileBuffers(parsed.detail);
      fileBuffers.set(nextBuffers);
      activeCodeFile.set("code.hpp");
      createdFiles.set(new Set());
      const nextNotes = nextBuffers["notes.md"] ?? "";
      syncingNotes = true;
      notesEditorRef?.setMarkdown(nextNotes);
      syncingNotes = false;
      tab.set(parsed.detail.code ? "code" : "notes");
      resolveTemplateFor(targetSlug);
      return;
    }
    const prevNotes = untracked(notesText);
    const dirty = untracked(dirtyFiles);
    const nextBuffers = mergeSnippetFileBuffers(untracked(fileBuffers), dirty, parsed.detail);
    fileBuffers.set(nextBuffers);
    if (untracked(createdFiles).size > 0) {
      const onDisk = new Set<string>();
      if (parsed.detail.testFile) onDisk.add("test.cpp");
      for (const vf of parsed.detail.verifyFiles ?? []) {
        const name = snippetFileNameFromPath(vf.path);
        if (name) onDisk.add(name);
      }
      const nextCreated = new Set<string>();
      for (const name of untracked(createdFiles)) {
        if (!onDisk.has(name)) nextCreated.add(name);
      }
      if (nextCreated.size !== untracked(createdFiles).size) {
        createdFiles.set(nextCreated);
      }
    }
    if (!dirty.has("notes.md")) {
      const nextNotes = nextBuffers["notes.md"] ?? "";
      if (nextNotes !== prevNotes) {
        syncingNotes = true;
        notesEditorRef?.setMarkdown(nextNotes);
        syncingNotes = false;
      }
    }
    const available = collectSnippetCodeFiles(parsed.detail, untracked(createdFiles));
    if (available.length > 0 && !available.some((entry) => entry.fileName === untracked(activeCodeFile))) {
      activeCodeFile.set(available[0].fileName);
    }
  }

  function saveSnippetMeta(extra?: { verify?: SnippetVerifySpec[] }) {
    const s = slug();
    if (!s || info().readOnly) return;
    const tagList = metaTags()
      .split(/[,，]/)
      .map((x) => x.trim())
      .filter(Boolean);
    const patch: SnippetMetaPatchJs = {
      title: metaTitle().trim() || payload()?.detail.meta.title || s,
      tags: tagList,
      timeComplexity: metaTime().trim() || null,
      spaceComplexity: metaSpace().trim() || null,
      description: metaDesc().trim() || null,
    };
    if (extra?.verify !== undefined) {
      patch.verify = extra.verify;
    }
    const res = preview.updateSnippetMeta(s, patch);
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "snippets.error.updateFailed" });
      return;
    }
    bumpSnippetsRevision();
    loadDetail(s, false);
    canvasCtrl?.compile();
  }

  function addVerifySpec() {
    const kind = newVerifyKind();
    const target = newVerifyTarget().trim();
    const adapter = newVerifyAdapter().trim();
    if (!target) return;
    if (kind !== "self" && !adapter) return;
    const nextSpec: SnippetVerifySpec =
      kind === "self"
        ? { kind: "self", file: target }
        : kind === "problem"
          ? { kind: "problem", problem: target, adapter }
          : { kind: "library_checker", problem: target, adapter };
    const existing = payload()?.detail.meta.verify ?? [];
    newVerifyTarget.set("");
    newVerifyAdapter.set("");
    saveSnippetMeta({ verify: [...existing, nextSpec] });
  }

  function removeVerifySpec(idx: number) {
    const existing = payload()?.detail.meta.verify ?? [];
    saveSnippetMeta({ verify: existing.filter((_, i) => i !== idx) });
  }

  function flushSave(targetSlug?: string): boolean {
    if (untracked(workspaceVersion) !== loadedWorkspaceVersion) {
      clearTimeout(autoSaveTimer);
      autoSaveTimer = undefined;
      return true;
    }
    notesEditorRef?.flush();
    clearTimeout(autoSaveTimer);
    autoSaveTimer = undefined;
    const s = targetSlug ?? untracked(slug);
    if (!s || untracked(info).readOnly) return true;
    const dirty = Array.from(untracked(dirtyFiles));
    if (dirty.length === 0) return true;
    const buffers = untracked(fileBuffers);
    const remainingDirty = new Set<string>(dirty);
    let wroteAny = false;
    let wrotePreviewFile = false;
    let ok = true;
    for (const fileName of dirty) {
      const r = preview.writeSnippetFile(s, fileName, buffers[fileName] ?? "");
      if (r.ok) {
        remainingDirty.delete(fileName);
        wroteAny = true;
        if (fileName === "code.hpp" || fileName === "notes.md") {
          wrotePreviewFile = true;
        }
      } else {
        ok = false;
        if (r.error) showErrorToast(r);
      }
    }
    dirtyFiles.set(remainingDirty);
    if (wroteAny) {
      bumpSnippetsRevision();
      if (s === untracked(slug)) {
        loadDetail(s, false);
      }
      if (wrotePreviewFile) {
        canvasCtrl?.compile();
      }
    }
    return ok;
  }
  cleanup(registerQuitFlusher(() => flushSave()));

  function scheduleAutoSave(triggerCompile: boolean) {
    if (triggerCompile) {
      clearTimeout(compileTimer);
      compileTimer = setTimeout(() => {
        canvasCtrl?.compile();
      }, 80);
    }
    clearTimeout(autoSaveTimer);
    autoSaveTimer = setTimeout(() => {
      flushSave();
    }, 450);
  }

  function guardSaveBefore(onContinue: () => void, targetSlug?: string) {
    const s = targetSlug ?? untracked(slug);
    if (!flushSave(s)) {
      pendingSaveFailure.set({ slug: s, onContinue });
      return;
    }
    onContinue();
  }

  function handleBack() {
    guardSaveBefore(() => closeSnippetStudio());
  }

  let lastSlug = "";
  effect(() => {
    const wv = workspaceVersion();
    const activeSlug = activeSnippetStudio();
    const s = slug();
    void revision();
    void snippetsRevision();
    if (wv !== lastWorkspaceVersion) {
      lastWorkspaceVersion = wv;
      loadedWorkspaceVersion = wv;
      clearTimeout(autoSaveTimer);
      autoSaveTimer = undefined;
      clearTimeout(compileTimer);
      compileTimer = undefined;
      lastSlug = "";
      clearDirtyState();
      pendingSaveFailure.set(undefined);
      payload.set(undefined);
    }
    if (!activeSlug && !lastSlug) return;
    if (!s) return;
    const changed = s !== lastSlug;
    if (changed && lastSlug) {
      if (!flushSave(lastSlug)) {
        const previousSlug = lastSlug;
        const nextSlug = s;
        pendingSaveFailure.set({
          slug: previousSlug,
          onContinue: () => openSnippetStudio(nextSlug),
        });
        openSnippetStudio(previousSlug);
        return;
      }
    }
    lastSlug = s;
    loadedWorkspaceVersion = wv;
    if (changed) {
      clearDirtyState();
      pendingSaveFailure.set(undefined);
    }
    loadDetail(s, changed);
    if (!changed) {
      canvasCtrl?.compile();
    }
  });

  effect(() => {
    if (!props.active && untracked(workspaceVersion) === loadedWorkspaceVersion) {
      flushSave();
    }
  });

  cleanup(() => {
    if (untracked(workspaceVersion) === loadedWorkspaceVersion) {
      flushSave();
    }
    clearTimeout(autoSaveTimer);
    autoSaveTimer = undefined;
    clearTimeout(compileTimer);
    compileTimer = undefined;
  });

  function copySingleFile() {
    const s = slug();
    if (!s) return;
    guardSaveBefore(() => {
      const res = preview.bundleSnippet(s, false);
      if (res.ok && res.bundle?.code) {
        void Clipboard.writeText(res.bundle.code);
        copiedFlag.trigger();
      } else if (res.error) {
        showErrorToast(res);
      }
    }, s);
  }

  function runVerify(mode: "single" | "cascade") {
    const s = slug();
    if (!s) return;
    if (!flushSave(s)) {
      showToast({ tone: "issues", text: t("snippets.studio.verifySaveFailed") });
      return;
    }
    runSnippetVerifyJob({
      mode,
      slug: s,
      force: true,
      onStart: () => verifying.set(true),
      onFinish: () => {
        verifying.set(false);
        loadDetail(s, false);
      },
    });
  }

  keymap.bind(
    {
      escape: () => props.active && !pendingSaveFailure() && handleBack(),
      "mod+s": () => props.active && flushSave(),
      "mod+shift+i": () => props.active && infoOpen.set(!infoOpen()),
    },
    { when: "always" },
  );

  const hasCode = () => Boolean(payload()?.detail.code);
  const linkedWikiTarget = computed<{ docUid?: string; packId?: string; relPath?: string; anchor?: string } | null>(() => {
    const p = payload();
    if (!p || !spaceEnabled("info")) return null;
    const refs = extractWikiRefsFromText(`${notesText()}\n${p.detail.meta.description ?? ""}`);
    if (refs.length > 0) {
      return { packId: refs[0].packId, relPath: refs[0].relPath, anchor: refs[0].anchor };
    }
    for (const tag of p.detail.meta.tags ?? []) {
      const res = wikiResolveSkill(tag);
      if (res && res.docs.length > 0) {
        return { docUid: res.docs[0].docUid };
      }
    }
    return null;
  });
  const statusInfo = computed(() => {
    const p = payload();
    if (!p) return undefined;
    return snippetStatusStyle(p.status, Boolean(p.detail.code), colorScheme() === "dark");
  });

  const previewRequest = computed<PreviewRequest>(() => {
    const s = slug();
    if (!s) return { target: "snippet", id: "", book: "", path: "", text: "" };
    const tpl = previewTemplate();
    const dirty = dirtyFiles();
    if (tab() === "code" && dirty.has("code.hpp")) {
      return { target: "snippet", id: s, book: tpl, path: `snippets/${s}/code.hpp`, text: fileBuffers()["code.hpp"] ?? "" };
    }
    if (tab() === "notes" && dirty.has("notes.md")) {
      return { target: "snippet", id: s, book: tpl, path: `snippets/${s}/notes.md`, text: fileBuffers()["notes.md"] ?? "" };
    }
    return { target: "snippet", id: s, book: tpl, path: "", text: "" };
  });

  const tabItems = computed(() => {
    const list: { value: SnippetTab; label: string }[] = [];
    if (hasCode()) list.push({ value: "code", label: t("snippets.studio.tabCode") });
    list.push({ value: "notes", label: t("snippets.studio.tabNotes") });
    if (hasCode()) list.push({ value: "verify", label: t("snippets.studio.tabVerify") });
    return list;
  });

  const unifiedVerifyRows = computed(() => {
    const specs = payload()?.detail.meta.verify ?? [];
    const cases = payload()?.report?.cases ?? [];
    return specs.map((spec) => {
      const target = spec.kind === "self" ? spec.file : spec.problem;
      const adapter = spec.kind === "self" ? undefined : spec.adapter;
      const matched = cases.find((c) => c.kind === spec.kind && c.target === target);
      return { spec, target, adapter, result: matched };
    });
  });

  const verifyKindEntries: MenuEntry[] = [
    { id: "self", label: t("snippets.verifyKind.self") },
    { id: "library_checker", label: t("snippets.verifyKind.library_checker") },
    { id: "problem", label: t("snippets.verifyKind.problem") },
  ];

  const verifyKindLabel = (k: VerifyKindOption) =>
    k === "self"
      ? t("snippets.verifyKind.self")
      : k === "problem"
        ? t("snippets.verifyKind.problem")
        : t("snippets.verifyKind.library_checker");

  return (
    <View style={{ flex: 1, flexDirection: "column" }} class="bg-background">
      <TitleBar
        borderless
        leading={
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], minWidth: 0 }}>
            <Btn
              testID="snippet-studio-back"
              icon="arrowLeft"
              variant="ghost"
              tooltip={tip(t("common.back"), "escape")}
              onPress={handleBack}
            />
            <TruncText
              style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1 }}
              class="text-foreground"
            >
              {payload()?.detail.meta.title ?? slug()}
            </TruncText>
            <If when={!!statusInfo()}>
              <View
                style={{
                  height: 20, // token-exempt: compact status badge height
                  paddingLeft: SPACE[8],
                  paddingRight: SPACE[8],
                  borderRadius: RADIUS.xs,
                  justifyContent: "center",
                  backgroundColor: statusInfo()!.bg,
                }}
              >
                <Text style={{ fontSize: FONT_SIZE.caption, color: statusInfo()!.fg }}>
                  {t(statusInfo()!.labelKey as MessageKey)}
                </Text>
              </View>
            </If>
          </View>
        }
        trailing={
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
            <If when={linkedWikiTarget() !== null}>
              <IconBtn
                testID="snippet-studio-open-wiki"
                icon="bookOpen"
                tooltip={tip(t("snippets.action.openWiki"))}
                tone="secondary-foreground"
                onPress={() => {
                  const tgt = linkedWikiTarget();
                  if (tgt) {
                    guardSaveBefore(() => goInfoWiki(tgt));
                  }
                }}
              />
            </If>
            <If when={hasCode()}>
              <Btn
                variant="outline"
                icon={copiedFlag.active() ? "check" : "copy"}
                label={copiedFlag.active() ? t("snippets.action.copied") : t("snippets.action.copySingleFile")}
                onPress={copySingleFile}
                style={{ width: 112 }}
              />
              <Btn
                variant="primary"
                icon="play"
                label={verifying() ? t("snippets.action.verifying") : t("snippets.action.verify")}
                disabled={verifying()}
                onPress={() => runVerify("single")}
                style={{ width: 104 }}
              />
            </If>
            <IconBtn
              testID="snippet-info-toggle"
              icon="panelRight"
              tooltip={tip(t("palette.action.properties"), "mod+shift+i")}
              tone={infoOpen() ? "foreground" : "secondary-foreground"}
              onPress={() => infoOpen.set(!infoOpen())}
            />
            <AiTopBarButton />
          </View>
        }
      />

      <InsetPanel direction="row">
        <ResizablePanelGroup style={{ flex: 1, minWidth: 0 }}>
          <ResizablePanel size={500} minSize={300}>
            <View style={{ flex: 1, flexDirection: "column", borderRightWidth: 1 }} class="border-border bg-card">
              <View
                style={{
                  height: ROW.table,
                  paddingLeft: SPACE[12],
                  paddingRight: SPACE[12],
                  flexDirection: "row",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: SPACE[8],
                  borderBottomWidth: 1,
                }}
                class="border-border"
              >
                <Segmented items={tabItems()} value={tab()} onChange={(v) => tab.set(v)} itemWidth={68} underline />
                <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                  <If when={tab() === "notes"}>
                    <SourceModeToggle testID="snippet-notes-source-toggle" />
                  </If>
                </View>
              </View>

              <View style={{ flex: 1, position: "relative" }}>
                <If when={hasCode()}>
                  <View
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      right: 0,
                      bottom: 0,
                      flexDirection: "column",
                      visibility: tab() === "code" ? "visible" : "hidden",
                      pointerEvents: tab() === "code" ? "auto" : "none",
                    }}
                  >
                    <View
                      testID="snippet-code-file-strip"
                      style={{
                        height: ROW.menu,
                        paddingLeft: SPACE[12],
                        paddingRight: SPACE[8],
                        flexDirection: "row",
                        alignItems: "center",
                        justifyContent: "space-between",
                        gap: SPACE[8],
                        borderBottomWidth: 1,
                      }}
                      class="border-border bg-card"
                    >
                      <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[4], overflow: "hidden" }}>
                        <Each of={codeFiles()} key={(entry) => entry.fileName}>
                          {(entry) => {
                            const selected = () => activeCodeFile() === entry().fileName;
                            const dirty = () => dirtyFiles().has(entry().fileName);
                            const missing = () => !entry().existsOnDisk && !dirty();
                            return (
                              <View
                                testID={`snippet-file-tab-${entry().fileName}`}
                                focusable
                                tooltip={dirty() ? tip(t("snippets.studio.unsavedFileTooltip")) : undefined}
                                onPress={() => openCodeFile(entry().fileName)}
                                style={{
                                  height: CONTROL.sm,
                                  paddingLeft: SPACE[8],
                                  paddingRight: SPACE[8],
                                  borderRadius: RADIUS.sm,
                                  flexDirection: "row",
                                  alignItems: "center",
                                  gap: SPACE[6],
                                  opacity: missing() ? 0.65 : 1,
                                }}
                                class={
                                  selected()
                                    ? `bg-muted text-foreground ${FOCUS_RING}`
                                    : `text-muted-foreground hover:bg-muted/60 hover:text-foreground ${FOCUS_RING}`
                                }
                              >
                                <Text
                                  style={{
                                    fontSize: FONT_SIZE.caption,
                                    fontWeight: FONT_WEIGHT.regular,
                                    fontFamily: MONO,
                                  }}
                                  class={selected() ? "text-foreground" : "text-muted-foreground"}
                                >
                                  {entry().fileName}
                                </Text>
                                <If when={dirty()}>
                                  <View
                                    testID={`snippet-file-dirty-${entry().fileName}`}
                                    style={{ width: 6, height: 6, borderRadius: RADIUS.full }}
                                    class="bg-foreground"
                                  />
                                </If>
                              </View>
                            );
                          }}
                        </Each>
                      </View>
                      <If when={!info().readOnly}>
                        <Btn
                          testID="snippet-create-verify-file"
                          variant="ghost"
                          icon="plus"
                          label={t("snippets.studio.createVerifyFile")}
                          tooltip={tip(t("snippets.studio.createVerifyFileTooltip", { file: nextVerifyFileName() }))}
                          onPress={createDefaultVerifyFile}
                        />
                      </If>
                    </View>
                    <Editor
                      testID="snippet-code-editor"
                      class="bg-card"
                      style={{ flex: 1 }}
                      value={codeText()}
                      language="cpp"
                      readOnly={info().readOnly || tab() !== "code"}
                      fontFamily={monoFont()}
                      fontSize={editorFontSize()}
                      lineHeight={Math.round(editorFontSize() * editorLineHeight())}
                      scrollBeyondLastLine={80}
                      onChange={(e) => {
                        const currentFile = untracked(activeCodeFile);
                        setFileBuffer(currentFile, e.value, true);
                        scheduleAutoSave(currentFile === "code.hpp");
                      }}
                      classes={{ gutter: "pl-2 pr-1", content: "pl-2 pt-2" }}
                    />
                  </View>
                </If>

                <View
                  style={{
                    position: "absolute",
                    top: 0,
                    left: 0,
                    right: 0,
                    bottom: 0,
                    visibility: tab() === "notes" ? "visible" : "hidden",
                    pointerEvents: tab() === "notes" ? "auto" : "none",
                  }}
                >
                  <RichMarkdownEditor
                    testID="snippet-notes-editor"
                    mode="block"
                    slashScope="general"
                    value={notesText()}
                    sourceMode={editorSourceMode()}
                    readOnly={info().readOnly || tab() !== "notes"}
                    active={() => props.active && tab() === "notes"}
                    placeholder={t("snippets.studio.notesPlaceholder")}
                    class="bg-card"
                    style={{ flex: 1 }}
                    onRef={(r) => {
                      notesEditorRef = r;
                    }}
                    onChange={(md) => {
                      if (info().readOnly || tab() !== "notes" || syncingNotes) return;
                      if (md === notesText()) return;
                      setFileBuffer("notes.md", md, true);
                      scheduleAutoSave(true);
                    }}
                  />
                </View>

                <If when={tab() === "verify"}>
                  <Scroll
                    style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0 }}
                    contentStyle={{ padding: SPACE[16], gap: SPACE[12] }}
                  >
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                      <Btn
                        variant="outline"
                        icon="shieldCheck"
                        label={t("snippets.action.verifyCascade")}
                        disabled={verifying()}
                        onPress={() => runVerify("cascade")}
                      />
                    </View>

                    <View style={{ gap: SPACE[8] }}>
                      <If
                        when={unifiedVerifyRows().length > 0}
                        else={
                          <SectionEmpty message={t("snippets.studio.noVerifyCases")} />
                        }
                      >
                        <Each of={unifiedVerifyRows()} key={(row, i) => `${i}:${row.spec.kind}:${row.target}`}>
                          {(row, i) => {
                            const r = () => row().result;
                            const isUnavail = () => r()?.verdict === "UNAVAILABLE";
                            return (
                              <View
                                style={{
                                  paddingTop: i() === 0 ? SPACE[4] : SPACE[12],
                                  paddingBottom: SPACE[12],
                                  borderTopWidth: i() === 0 ? 0 : 1,
                                  gap: SPACE[8],
                                }}
                                class="border-border"
                              >
                                <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                                  <Chip label={verifyKindLabel(row().spec.kind as VerifyKindOption)} />
                                  <TruncText
                                    style={{ fontSize: FONT_SIZE.body, fontFamily: row().spec.kind === "self" ? MONO : undefined, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                                    class="text-foreground"
                                  >
                                    {row().adapter ? `${row().target} (${row().adapter})` : row().target}
                                  </TruncText>
                                  <If when={Boolean(verifySpecFileName(row().spec))}>
                                    <IconBtn
                                      icon="pencil"
                                      size="sm"
                                      tone="muted-foreground"
                                      tooltip={tip(t("snippets.studio.verifyEditFile", { file: verifySpecFileName(row().spec) ?? "" }))}
                                      onPress={() => {
                                        const fileName = verifySpecFileName(row().spec);
                                        if (fileName) openCodeFile(fileName);
                                      }}
                                    />
                                  </If>
                                  <If when={!!r()}>
                                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                                      <Icon
                                        name={r()!.passed ? "check" : "circleAlert"}
                                        size="sm"
                                        tone={r()!.passed ? "chart-2" : isUnavail() ? "chart-4" : "destructive"}
                                      />
                                      <Text
                                        style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }}
                                        class={r()!.passed ? "text-foreground" : isUnavail() ? "text-secondary-foreground" : "text-destructive"}
                                      >
                                        {isUnavail() ? t("snippets.verify.unavailable") : r()!.verdict}
                                      </Text>
                                      <If when={!isUnavail()}>
                                        <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                                          {`${r()!.passedCases}/${r()!.totalCases}`}
                                        </Text>
                                      </If>
                                    </View>
                                  </If>
                                </View>

                                <If when={!!r()?.message}>
                                  <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                                    {r()!.message!}
                                  </Text>
                                </If>

                                <If when={!!r()?.compileStderr}>
                                  <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }} class="text-destructive">
                                    {r()!.compileStderr!}
                                  </Text>
                                </If>

                                <If when={isUnavail()}>
                                  <View style={{ flexDirection: "row", justifyContent: "flex-start" }}>
                                    <Btn
                                      variant="outline"
                                      icon="settings"
                                      label={t("snippets.verify.goSettings")}
                                      onPress={() => {
                                        guardSaveBefore(() => {
                                          closeSnippetStudio();
                                          goSettings("extensions");
                                        });
                                      }}
                                    />
                                  </View>
                                </If>
                              </View>
                            );
                          }}
                        </Each>
                      </If>
                    </View>
                  </Scroll>
                </If>
              </View>
            </View>
          </ResizablePanel>

          <ResizablePanel size={500} minSize={280}>
            <PreviewCanvas
              request={previewRequest}
              controller={(c) => {
                canvasCtrl = c;
              }}
              hud
              active={props.active}
            />
          </ResizablePanel>
        </ResizablePanelGroup>

        {/* Right collapsible 320pt Info & Verify Specs drawer (review A) */}
        <If when={infoOpen()}>
          <View
            testID="snippet-info-drawer"
            style={{ width: 320, borderLeftWidth: 1, flexDirection: "column" }}
            class="border-border bg-card"
          >
            <View
              style={{
                height: ROW.table,
                paddingLeft: SPACE[12],
                paddingRight: SPACE[12],
                justifyContent: "center",
                borderBottomWidth: 1,
              }}
              class="border-border"
            >
              <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("snippets.trd.propInfo")}
              </Text>
            </View>

            <Scroll style={{ flex: 1 }} contentStyle={{ padding: SPACE[12], gap: SPACE[12] }}>
              <View style={{ gap: SPACE[4] }}>
                <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
                  {t("snippets.newModal.name")}
                </Text>
                <Input
                  testID="snippet-meta-title"
                  value={metaTitle()}
                  readonly={info().readOnly}
                  onChange={(e) => metaTitle.set(e.value)}
                  onBlur={() => saveSnippetMeta()}
                  onSubmit={() => saveSnippetMeta()}
                  class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                  style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.body }}
                />
              </View>

              <View style={{ gap: SPACE[4] }}>
                <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
                  {t("snippets.studio.description")}
                </Text>
                <Input
                  value={metaDesc()}
                  readonly={info().readOnly}
                  onChange={(e) => metaDesc.set(e.value)}
                  onBlur={() => saveSnippetMeta()}
                  onSubmit={() => saveSnippetMeta()}
                  class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                  style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.body }}
                />
              </View>

              <View style={{ flexDirection: "row", gap: SPACE[8] }}>
                <View style={{ flex: 1, gap: SPACE[4] }}>
                  <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
                    {t("snippets.newModal.timeComplexity")}
                  </Text>
                  <Input
                    value={metaTime()}
                    placeholder="O(n log n)"
                    readonly={info().readOnly}
                    onChange={(e) => metaTime.set(e.value)}
                    onBlur={() => saveSnippetMeta()}
                    onSubmit={() => saveSnippetMeta()}
                    class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring placeholder:text-muted-foreground"
                    style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.caption }}
                  />
                </View>
                <View style={{ flex: 1, gap: SPACE[4] }}>
                  <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
                    {t("snippets.newModal.spaceComplexity")}
                  </Text>
                  <Input
                    value={metaSpace()}
                    placeholder="O(n)"
                    readonly={info().readOnly}
                    onChange={(e) => metaSpace.set(e.value)}
                    onBlur={() => saveSnippetMeta()}
                    onSubmit={() => saveSnippetMeta()}
                    class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring placeholder:text-muted-foreground"
                    style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.caption }}
                  />
                </View>
              </View>

              <View style={{ gap: SPACE[4] }}>
                <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
                  {t("snippets.newModal.tags")}
                </Text>
                <Input
                  testID="snippet-meta-tags"
                  value={metaTags()}
                  placeholder={t("snippets.newModal.tagsPlaceholder")}
                  readonly={info().readOnly}
                  onChange={(e) => metaTags.set(e.value)}
                  onBlur={() => saveSnippetMeta()}
                  onSubmit={() => saveSnippetMeta()}
                  class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring placeholder:text-muted-foreground"
                  style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.body }}
                />
              </View>

              {/* Verify specs management ([[verify]]) */}
              <If when={hasCode()}>
                <View style={{ paddingTop: SPACE[8], borderTopWidth: 1, gap: SPACE[8] }} class="border-border">
                  <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {t("snippets.studio.verifyCases")}
                  </Text>

                  <Each of={payload()?.detail.meta.verify ?? []} key={(v, i) => `${i}:${v.kind}`}>
                    {(spec, idx) => (
                      <View
                        style={{
                          padding: SPACE[8],
                          borderRadius: RADIUS.md,
                          borderWidth: 1,
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[6],
                        }}
                        class="border-border bg-card"
                      >
                        <Chip label={verifyKindLabel(spec().kind as VerifyKindOption)} />
                        <TruncText
                          style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.caption, fontFamily: spec().kind === "self" ? MONO : undefined, numberOfLines: 1, textOverflow: "ellipsis" }}
                          class="text-foreground"
                        >
                          {spec().kind === "self"
                            ? (spec() as { kind: "self"; file: string }).file
                            : (spec() as { problem: string }).problem}
                        </TruncText>
                        <If when={Boolean(verifySpecFileName(spec()))}>
                          <IconBtn
                            icon="pencil"
                            size="sm"
                            tone="muted-foreground"
                            tooltip={tip(t("snippets.studio.verifyEditFile", { file: verifySpecFileName(spec()) ?? "" }))}
                            onPress={() => {
                              const fileName = verifySpecFileName(spec());
                              if (fileName) openCodeFile(fileName);
                            }}
                          />
                        </If>
                        <If when={!info().readOnly}>
                          <IconBtn
                            icon="x"
                            size="sm"
                            tone="muted-foreground"
                            tooltip={tip(t("snippets.studio.verifyRemove"))}
                            onPress={() => removeVerifySpec(idx())}
                          />
                        </If>
                      </View>
                    )}
                  </Each>

                  <If when={!info().readOnly}>
                    <View style={{ gap: SPACE[6], paddingTop: SPACE[2] }}>
                      <AppMenu
                        entries={verifyKindEntries.map((e) => ({
                          ...e,
                          checked: e.id === newVerifyKind(),
                        }))}
                        onSelect={(id) => newVerifyKind.set(id as VerifyKindOption)}
                        trigger={
                          <View
                            class="bg-card border border-border hover:bg-muted"
                            style={{
                              height: CONTROL.md,
                              paddingLeft: SPACE[12],
                              paddingRight: SPACE[8],
                              borderRadius: RADIUS.sm,
                              flexDirection: "row",
                              alignItems: "center",
                              justifyContent: "space-between",
                            }}
                          >
                            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-foreground">
                              {verifyKindLabel(newVerifyKind())}
                            </Text>
                            <Icon name="chevronDown" size="sm" tone="muted-foreground" />
                          </View>
                        }
                      />
                      <Input
                        value={newVerifyTarget()}
                        placeholder={
                          newVerifyKind() === "self"
                            ? "test.cpp"
                            : newVerifyKind() === "library_checker"
                              ? "convolution_mod"
                              : t("snippets.studio.verifyTarget")
                        }
                        onChange={(e) => newVerifyTarget.set(e.value)}
                        onSubmit={addVerifySpec}
                        class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring placeholder:text-muted-foreground"
                        style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.caption, fontFamily: newVerifyKind() === "self" ? MONO : undefined }}
                      />
                      <If when={newVerifyKind() !== "self"}>
                        <Input
                          value={newVerifyAdapter()}
                          placeholder="verify.cpp"
                          onChange={(e) => newVerifyAdapter.set(e.value)}
                          onSubmit={addVerifySpec}
                          class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring placeholder:text-muted-foreground"
                          style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                        />
                      </If>
                      <Btn
                        variant="outline"
                        icon="plus"
                        label={t("snippets.studio.addVerify")}
                        disabled={
                          !newVerifyTarget().trim() ||
                          (newVerifyKind() !== "self" && !newVerifyAdapter().trim())
                        }
                        onPress={addVerifySpec}
                      />
                    </View>
                  </If>
                </View>
              </If>
            </Scroll>
          </View>
        </If>
      </InsetPanel>

      <Modal
        open={Boolean(pendingSaveFailure())}
        onClose={() => pendingSaveFailure.set(undefined)}
        width={420}
        testID="snippet-save-failed-modal"
      >
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader
            icon="triangleAlert"
            tone="destructive"
            title={t("snippets.studio.saveFailedTitle")}
            description={t("snippets.studio.saveFailedDesc")}
          />
          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn
              testID="snippet-save-failed-cancel"
              variant="outline"
              label={t("common.cancel")}
              onPress={() => pendingSaveFailure.set(undefined)}
            />
            <Btn
              testID="snippet-save-failed-discard"
              variant="danger"
              label={t("snippets.studio.saveFailedDiscard")}
              onPress={() => {
                const pending = pendingSaveFailure();
                pendingSaveFailure.set(undefined);
                clearDirtyState();
                pending?.onContinue();
              }}
            />
            <Btn
              testID="snippet-save-failed-retry"
              variant="outline"
              label={t("snippets.studio.saveFailedRetry")}
              onPress={() => {
                const pending = pendingSaveFailure();
                if (!pending) return;
                if (flushSave(pending.slug)) {
                  pendingSaveFailure.set(undefined);
                  pending.onContinue();
                }
              }}
            />
          </View>
        </View>
      </Modal>
    </View>
  );
}

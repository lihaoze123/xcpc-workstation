// Focused detail subcomponents for the Authoring console:
// - InlineFileEditor: unified frameless conflict-checked editor (P1-4, Fix A-3, P0-3, P2 no-ligatures)
// - CellDiagnosticDrawer: conclusion-first right-side overlay drawer with 3-column Input / Expected / Actual diff (P1-3, P1-7)

import { cleanup, Clipboard, colorScheme, effect, keymap, Scroll, signal, Text, untracked, View, windowSize, type JSX } from "nsh";
import { Editor } from "nsh/base";
import type { TestCasePreviewJs } from "xcpc-workstation/native";
import { ErrorDisplay } from "../ErrorDisplay";
import { Icon, type IconName } from "../Icon";
import { locale, t } from "../i18n";
import { Btn, createTransientFlag, IconBtn, tip, TruncText } from "../kit";
import { EmptyState } from "../layout";
import { errorOf, type UiError } from "../errors";
import { preview } from "../store/bridge";
import { registerQuitFlusher, workspaceVersion } from "../store/workspace";
import { editorFontSize, editorLineHeight, editorMono, MONO, popoverShadow } from "../theme";
import {
  cellTimeMs,
  formatBytesCompact,
  formatMemoryKib,
  formatScoreRatioPercent,
  type MatrixCellData,
  type TranscriptEntryData,
} from "./buildLogic";
import { cellHeadline, groupTranscriptByRun } from "./statusLogic";

import { FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "../tokens";
/** No-ligature monospace font stack so `!=`, `<=`, `>=` never render as ligatures in code/TOML editors (P2). */
function codeNoLigatureFont(): string {
  const base = editorMono();
  return base === "monospace" ? base : `'JetBrains Mono NL', ${base}`;
}

interface PreservedInlineDraft {
  draftText: string;
  initialText: string;
  baseHash: string | undefined;
  sizeBytes: number;
  conflict: boolean;
  err: UiError | undefined;
}

const preservedInlineDrafts = new Map<string, PreservedInlineDraft>();
let preservedInlineDraftsWorkspaceVersion = untracked(workspaceVersion);

function syncPreservedInlineDraftsWorkspace(wv = untracked(workspaceVersion)) {
  if (wv !== preservedInlineDraftsWorkspaceVersion) {
    preservedInlineDrafts.clear();
    preservedInlineDraftsWorkspaceVersion = wv;
  }
}

function inlineDraftKey(slug: string, rel: string): string {
  return `${slug}:${rel}`;
}

/** Clears preserved in-memory drafts (used by tests to isolate runs). */
export function clearPreservedInlineDrafts() {
  preservedInlineDrafts.clear();
  preservedInlineDraftsWorkspaceVersion = untracked(workspaceVersion);
}

/** Returns whether a file currently has a preserved dirty draft in memory. */
export function hasPreservedInlineDraft(slug: string, rel: string): boolean {
  syncPreservedInlineDraftsWorkspace();
  return preservedInlineDrafts.has(inlineDraftKey(slug, rel));
}

export interface InlineFileIo {
  readPackageFile: typeof preview.readPackageFile;
  savePackageFile: typeof preview.savePackageFile;
}

/**
 * Unified frameless inline file editor (P1-4):
 * - Single header (`Icon + Name + Role chip | Right actions`) with target relative path shown ONCE below the name
 * - Directly editable with `保存` button appearing cleanly only when dirty (never a faded disabled cyan CTA)
 * - SHA-256 external-edit conflict detection (Fix A-3), 256 KiB cap, 24px horizontal padding, no ligatures
 */
export function InlineFileEditor(props: {
  problemId: string;
  relPath: string;
  readOnly: boolean;
  refreshKey?: number;
  title?: string;
  icon?: IconName;
  badge?: string;
  extraActions?: JSX.Element;
  onSaved: () => void;
  onOpenExternal: (relPath: string) => void;
  /** Optional I/O override for headless unit/UI tests; defaults to the native `preview` bridge. */
  fileIo?: InlineFileIo;
}) {
  const io = props.fileIo ?? preview;
  const loadSeq = signal(0);
  const initialText = signal("");
  const editorValue = signal("");
  const baseHash = signal<string | undefined>(undefined);
  const sizeBytes = signal(0);
  const tooLarge = signal(false);
  const dirty = signal(false);
  const conflict = signal(false);
  const savedFeedback = createTransientFlag(1500);
  const err = signal<UiError | undefined>(undefined);
  let draftText = "";
  let loadedSlug = "";
  let loadedRel = "";
  let loadedWorkspaceVersion = untracked(workspaceVersion);

  function loadFile(slug: string, rel: string, opts?: { discardDraft?: boolean }) {
    const wv = untracked(workspaceVersion);
    syncPreservedInlineDraftsWorkspace(wv);
    const key = inlineDraftKey(slug, rel);
    loadedSlug = slug;
    loadedRel = rel;
    loadedWorkspaceVersion = wv;
    if (opts?.discardDraft) {
      preservedInlineDrafts.delete(key);
    } else {
      const preserved = preservedInlineDrafts.get(key);
      if (preserved) {
        loadSeq.set(loadSeq() + 1);
        sizeBytes.set(preserved.sizeBytes);
        tooLarge.set(false);
        initialText.set(preserved.initialText);
        editorValue.set(preserved.draftText);
        baseHash.set(preserved.baseHash);
        draftText = preserved.draftText;
        dirty.set(true);
        conflict.set(preserved.conflict);
        err.set(preserved.err);
        return;
      }
    }
    const res = io.readPackageFile(slug, rel);
    if (!res.ok) {
      loadSeq.set(loadSeq() + 1);
      tooLarge.set(false);
      initialText.set("");
      editorValue.set("");
      baseHash.set(undefined);
      draftText = "";
      dirty.set(false);
      conflict.set(false);
      err.set({ code: res.code, error: res.error, context: t("ctx.openPackageFile") });
      return;
    }
    loadSeq.set(loadSeq() + 1);
    sizeBytes.set(res.sizeBytes);
    tooLarge.set(res.tooLarge);
    initialText.set(res.content);
    editorValue.set(res.content);
    baseHash.set(res.contentHash || undefined);
    draftText = res.content;
    dirty.set(false);
    conflict.set(false);
    err.set(undefined);
  }

  function saveFile(
    forceOverwrite = false,
    target?: { slug: string; relPath: string; silent?: boolean },
  ): boolean {
    const curWv = untracked(workspaceVersion);
    syncPreservedInlineDraftsWorkspace(curWv);
    if (curWv !== loadedWorkspaceVersion) return true;
    const slug = target?.slug ?? (loadedSlug || props.problemId);
    const rel = target?.relPath ?? (loadedRel || props.relPath);
    const silent = target?.silent ?? false;
    if (!slug || !rel || props.readOnly || untracked(tooLarge)) return true;
    if (!forceOverwrite && !untracked(dirty)) return true;
    const key = inlineDraftKey(slug, rel);
    const isActive = props.problemId === slug && props.relPath === rel;
    const curInitial = untracked(initialText);
    const curBaseHash = untracked(baseHash);
    const curSize = untracked(sizeBytes);
    const expected = forceOverwrite ? null : (curBaseHash ?? null);
    const res = io.savePackageFile(slug, rel, draftText, expected);
    if (res.conflict) {
      preservedInlineDrafts.set(key, {
        draftText,
        initialText: curInitial,
        baseHash: curBaseHash,
        sizeBytes: curSize,
        conflict: true,
        err: undefined,
      });
      if (isActive) {
        conflict.set(true);
        err.set(undefined);
        dirty.set(true);
      }
      return false;
    }
    if (!res.ok) {
      const saveErr = errorOf(res, t("ctx.savePackageFile"));
      preservedInlineDrafts.set(key, {
        draftText,
        initialText: curInitial,
        baseHash: curBaseHash,
        sizeBytes: curSize,
        conflict: false,
        err: saveErr,
      });
      if (isActive) {
        err.set(saveErr);
        dirty.set(true);
      }
      return false;
    }
    preservedInlineDrafts.delete(key);
    dirty.set(false);
    if (isActive) {
      err.set(undefined);
      conflict.set(false);
      initialText.set(draftText);
      if (res.contentHash) baseHash.set(res.contentHash);
      if (!silent) savedFeedback.trigger();
    }
    props.onSaved();
    return true;
  }

  effect(() => {
    const wv = workspaceVersion();
    const slug = props.problemId;
    const rel = props.relPath;
    void props.refreshKey;
    untracked(() => {
      const workspaceChanged = wv !== loadedWorkspaceVersion;
      if (workspaceChanged) {
        syncPreservedInlineDraftsWorkspace(wv);
        loadedSlug = "";
        loadedRel = "";
        loadedWorkspaceVersion = wv;
        draftText = "";
        dirty.set(false);
        conflict.set(false);
        err.set(undefined);
      }
      const sameFile = !workspaceChanged && loadedSlug === slug && loadedRel === rel;
      if (!workspaceChanged && !sameFile && loadedSlug && loadedRel && dirty()) {
        saveFile(false, { slug: loadedSlug, relPath: loadedRel, silent: true });
      }
      if (!rel) {
        loadedSlug = "";
        loadedRel = "";
        return;
      }
      if (sameFile && (dirty() || conflict())) return;
      loadFile(slug, rel);
    });
  });

  cleanup(
    registerQuitFlusher(() => {
      const curWv = untracked(workspaceVersion);
      syncPreservedInlineDraftsWorkspace(curWv);
      if (loadedWorkspaceVersion !== curWv) {
        return preservedInlineDrafts.size === 0;
      }
      if (loadedSlug && loadedRel && untracked(dirty)) {
        if (!saveFile(false, { slug: loadedSlug, relPath: loadedRel, silent: true })) {
          return false;
        }
      }
      return preservedInlineDrafts.size === 0;
    }),
  );

  cleanup(() => {
    if (untracked(workspaceVersion) !== loadedWorkspaceVersion) return;
    if (loadedSlug && loadedRel && untracked(dirty)) {
      saveFile(false, { slug: loadedSlug, relPath: loadedRel, silent: true });
    }
  });

  keymap.bind(
    "mod+s",
    () => {
      if (!props.readOnly && untracked(dirty)) saveFile(false);
    },
    { when: "always" },
  );

  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      {/* Unified Detail Header (P1-4): Name + Role chip + target relative path once below */}
      <View
        style={{
          minHeight: props.title ? 52 : 38,
          paddingLeft: SPACE[20],
          paddingRight: SPACE[16],
          paddingTop: SPACE[8],
          paddingBottom: SPACE[8],
          borderBottomWidth: 1,
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
          gap: SPACE[12],
        }}
        class="border-border bg-background/70"
      >
        <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
          <If when={!!props.title}>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <If when={!!props.icon}>
                <Icon name={props.icon!} size="sm" tone="secondary-foreground" />
              </If>
              <TruncText
                style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }}
                class="text-foreground"
              >
                {props.title!}
              </TruncText>
              <If when={!!props.badge}>
                <View
                  style={{ height: 19, paddingLeft: SPACE[6], paddingRight: SPACE[6], borderRadius: RADIUS.xs, justifyContent: "center" }} // token-exempt: compact status badge height
                  class="bg-muted"
                >
                  <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                    {props.badge!}
                  </Text>
                </View>
              </If>
              <If when={dirty()}>
                <View style={{ width: 6, height: 6, borderRadius: RADIUS.xs, flexShrink: 0 }} class="bg-chart-4" />
              </If>
              <If when={savedFeedback.active() && !dirty()}>
                <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[2], flexShrink: 0 }}>
                  <Icon name="check" size="sm" tone="secondary-foreground" />
                  <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                    {t("build.quickEdit.saved")}
                  </Text>
                </View>
              </If>
            </View>
          </If>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
            <TruncText
              testID="inline-editor-target-path"
              style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, numberOfLines: 1, textOverflow: "ellipsis" }}
              class="text-muted-foreground"
            >
              {props.relPath}
            </TruncText>
            <If when={!props.title && dirty()}>
              <View style={{ width: 6, height: 6, borderRadius: RADIUS.xs, flexShrink: 0 }} class="bg-chart-4" />
            </If>
            <If when={!props.title && savedFeedback.active() && !dirty()}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[2], flexShrink: 0 }}>
                <Icon name="check" size="sm" tone="secondary-foreground" />
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                  {t("build.quickEdit.saved")}
                </Text>
              </View>
            </If>
          </View>
        </View>

        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}>
          {props.extraActions}
          <Btn
            label={t("build.quickEdit.openExternal")}
            icon="folderOpen"
            variant="ghost"
            onPress={() => props.onOpenExternal(props.relPath)}
          />
          <If when={!props.readOnly && !tooLarge() && dirty()}>
            <Btn
              testID="inline-file-save-btn"
              label={t("build.quickEdit.save")}
              icon="check"
              variant="primary"
              tooltip={tip(t("build.quickEdit.save"), "mod+s")}
              onPress={() => saveFile(false)}
            />
          </If>
        </View>
      </View>

      {/* Fix A-3: Conflict bar */}
      <If when={conflict()}>
        <View
          testID="inline-editor-conflict-bar"
          style={{
            paddingLeft: SPACE[20],
            paddingRight: SPACE[16],
            paddingTop: SPACE[8],
            paddingBottom: SPACE[8],
            borderBottomWidth: 1,
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "space-between",
            gap: SPACE[8],
          }}
          class="border-b-border bg-muted/70"
        >
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flex: 1, minWidth: 0 }}>
            <Icon name="triangleAlert" size="sm" tone="chart-4" />
            <Text style={{ fontSize: FONT_SIZE.caption, flex: 1 }} class="text-foreground">
              {t("build.quickEdit.conflictNotice")}
            </Text>
          </View>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}>
            <Btn
              label={t("build.quickEdit.loadExternal")}
              variant="outline"
              onPress={() => loadFile(props.problemId, props.relPath, { discardDraft: true })}
            />
            <Btn
              label={t("build.quickEdit.overwriteSave")}
              variant="danger"
              onPress={() => saveFile(true)}
            />
          </View>
        </View>
      </If>

      <If when={err()}>
        <View style={{ padding: SPACE[12], borderBottomWidth: 1 }} class="border-border bg-muted/70">
          <ErrorDisplay error={err()} onDismiss={() => err.set(undefined)} />
        </View>
      </If>

      <If
        when={!tooLarge()}
        else={
          <EmptyState
            placement="local"
            icon="fileText"
            title={`${t("build.quickEdit.tooLarge")} (${formatBytesCompact(sizeBytes())})`}
            action={
              <Btn
                label={t("build.quickEdit.openExternal")}
                icon="folderOpen"
                variant="primary"
                onPress={() => props.onOpenExternal(props.relPath)}
              />
            }
          />
        }
      >
        <View style={{ flex: 1, minHeight: 0 }}>
          <Each of={[`${props.problemId}:${props.relPath}:${loadSeq()}`]} key={(k) => k}>
            {() => (
              <Editor
                testID="inline-file-editor-input"
                style={{ flex: 1 }}
                defaultValue={editorValue()}
                highlighting={false}
                folding={false}
                autoClose
                tabSize={2}
                hardTabs={false}
                softWrap={false}
                readOnly={props.readOnly}
                fontFamily={codeNoLigatureFont()}
                fontSize={editorFontSize()}
                lineHeight={Math.round(editorFontSize() * editorLineHeight())}
                activeLine
                class="bg-card"
                classes={{ content: "pl-6 pr-6 pt-4 pb-6" }}
                onChange={(e) => {
                  draftText = e.value;
                  dirty.set(e.value !== initialText() || untracked(conflict));
                }}
              />
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}

/**
 * P1-3 Conclusion-first right-side overlay diagnostic drawer:
 * - Line 1: Large human conclusion (`应为 WA，实际通过` amber / `应为 AC，实际 WA` red / `符合预期（WA）` muted)
 * - Order: Conclusion -> 3-column Input / Expected / Actual -> Single-step repro command -> Neutral checker output
 * - Responsive width so narrow windows are never crushed; absolute positioned so the table never reflows
 */
export function CellDiagnosticDrawer(props: {
  problemId: string;
  cell: MatrixCellData;
  expected: readonly string[];
  isAnomaly: boolean;
  genCmd?: string | null;
  solutionRelPath?: string;
  onClose: () => void;
  onOpenSolution: (relPath: string) => void;
  onOpenTest: (testIndex: number) => void;
}) {
  const testPreview = signal<TestCasePreviewJs | undefined>(undefined);
  const copied = createTransientFlag(1600);

  effect(() => {
    const slug = props.problemId;
    const idx = props.cell.test_index;
    untracked(() => {
      testPreview.set(preview.inspectTestCase(slug, String(idx), 12, 4));
    });
  });

  const headline = () => cellHeadline(props.cell.verdict, props.expected, props.isAnomaly);

  const drawerWidth = () => {
    const w = windowSize().width;
    if (w <= 0) return 460;
    return Math.min(460, Math.max(320, w - 280));
  };

  const inputSnippet = () => {
    const p = testPreview();
    if (!p?.ok || !p.availableOnDisk) return t("build.diag.unavailable");
    return p.head || t("build.tests.emptyContent");
  };

  const expectedSnippet = () => {
    const p = testPreview();
    if (!p?.ok) return t("build.diag.unavailable");
    if (p.stdOutputAvailable) return p.stdOutputHead || t("build.tests.emptyContent");
    if (p.ansAvailable) return p.ansHead || t("build.tests.emptyContent");
    return t("build.diag.unavailable");
  };

  const actualSnippet = () => {
    if (props.cell.output_preview && props.cell.output_preview.length > 0) {
      return props.cell.output_preview;
    }
    return t("build.diag.noOutputPreview");
  };

  const partialPct = () => formatScoreRatioPercent(props.cell.score_ratio, false);
  const transcript = () => props.cell.transcript ?? undefined;
  const transcriptGroups = () => {
    const tr = transcript();
    if (!tr) return { head: [], tail: [] };
    return { head: groupTranscriptByRun(tr.head ?? []), tail: groupTranscriptByRun(tr.tail ?? []) };
  };
  const multiRun = () => [...transcriptGroups().head, ...transcriptGroups().tail].some((g) => g.run != null && g.run > 1);

  /** 「判定说明」: the interactor's and the checker's words, merged unless both exist and differ (§5.4). */
  const verdictNotes = () => {
    const notes = [transcript()?.interactor_message, props.cell.checker_message]
      .map((n) => n?.trim())
      .filter((n): n is string => !!n);
    return notes.length === 2 && notes[0] === notes[1] ? [notes[0]] : notes;
  };

  /** 「测试 1　gen_n-3　std　2 ms　3.9 MB」: spaced, no `#`, wall time for TLE / ILE. */
  const meta = () =>
    [
      t("build.diag.meta", { index: props.cell.test_index }),
      props.cell.test_name,
      props.cell.solution,
      `${cellTimeMs(props.cell)} ms`,
      formatMemoryKib(props.cell.peak_memory_kib),
      partialPct() ? `${t("build.diag.partialScore")} ${partialPct()}` : undefined,
    ]
      .filter(Boolean)
      .join("　");

  const renderEntry = (entry: TranscriptEntryData) => {
    const toSolution = entry.direction === "interactor_to_solution";
    return (
      <View
        style={{ flexDirection: "row", alignItems: "flex-start", gap: SPACE[8], paddingLeft: SPACE[8], borderLeftWidth: 2 }}
        class={toSolution ? "border-primary" : "border-chart-4"}
      >
        <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold, width: 12, flexShrink: 0 }} class={toSolution ? "text-ring" : "text-chart-4"}>
          {toSolution ? "→" : "←"}
        </Text>
        <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body, flex: 1 }} class="text-foreground">
          {entry.text}
        </Text>
      </View>
    );
  };

  const renderGroups = (groups: { run: number | null; entries: TranscriptEntryData[] }[]) =>
    groups.map((g) => (
      <View style={{ gap: SPACE[2] }}>
        <If when={multiRun() && g.run != null}>
          <Text style={{ fontSize: FONT_SIZE.caption, paddingTop: SPACE[6] }} class="text-muted-foreground">
            {t("build.diag.run", { run: g.run ?? 1 })}
          </Text>
        </If>
        {g.entries.map((e) => renderEntry(e))}
      </View>
    ));

  const block = (label: string, body: JSX.Element) => (
    <View style={{ gap: SPACE[6] }}>
      <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
        {label}
      </Text>
      {body}
    </View>
  );

  const mono = (text: string, maxHeight?: number) => (
    <Scroll style={{ borderRadius: RADIUS.sm, maxHeight }} contentStyle={{ padding: SPACE[8] }} class="bg-muted">
      <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
        {text}
      </Text>
    </Scroll>
  );

  return (
    <View
      testID="cell-diagnostic-drawer"
      style={{
        position: "absolute",
        top: 0,
        right: 0,
        bottom: 0,
        width: drawerWidth(),
        borderLeftWidth: 1,
        boxShadow: popoverShadow(),
      }}
      class="bg-card border-border"
    >
      {/* Header: the verdict in words (or 「应 AC，实际 WA」), then where it happened */}
      <View style={{ paddingLeft: SPACE[16], paddingRight: SPACE[12], paddingTop: SPACE[12], paddingBottom: SPACE[12], borderBottomWidth: 1, gap: SPACE[6] }} class="border-border">
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <Text
            testID="diag-conclusion-headline"
            style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold, flex: 1, numberOfLines: 2 }}
            class={headline().mismatch ? "text-destructive" : "text-foreground"}
          >
            {headline().text}
          </Text>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[2], flexShrink: 0 }}>
            <If when={props.solutionRelPath}>
              {(rel) => (
                <Btn testID="diag-open-solution-btn" label={t("build.diag.openSolution")} variant="ghost" onPress={() => props.onOpenSolution(rel())} />
              )}
            </If>
            <Btn testID="diag-open-test-btn" label={t("build.diag.editTest")} variant="ghost" onPress={() => props.onOpenTest(props.cell.test_index)} />
            <IconBtn icon="x" size="sm" tooltip={tip(t("common.close"))} onPress={props.onClose} />
          </View>
        </View>
        <TruncText style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
          {meta()}
        </TruncText>
      </View>

      <View style={{ flex: 1, minHeight: 0, padding: SPACE[16], gap: SPACE[12] }}>
        {/* Only a mismatch gets an explanation */}
        <If when={headline().explain}>
          {(ex) => (
            <View testID="diag-explain" style={{ padding: SPACE[12], borderRadius: RADIUS.sm }} class="bg-destructive/12">
              <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
                {ex()}
              </Text>
            </View>
          )}
        </If>

        <If when={verdictNotes().length > 0}>
          {block(
            t("build.diag.verdictNote"),
            <View style={{ gap: SPACE[6] }}>{verdictNotes().map((n) => mono(n, 96))}</View>,
          )}
        </If>

        <If when={!!props.genCmd}>{block(t("build.diag.genCmd"), mono(props.genCmd ?? ""))}</If>

        {/* Interactive: the transcript fills the rest */}
        <If when={transcript()}>
          {(tr) => (
            <View testID="diag-interaction-transcript" style={{ flex: 1, minHeight: 120, gap: SPACE[6] }}>
              <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                  {t("build.diag.transcript")}
                </Text>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                  {t("build.diag.transcriptLegend")}
                </Text>
              </View>
              <Scroll style={{ flex: 1, minHeight: 0 }} contentStyle={{ gap: SPACE[2], paddingBottom: SPACE[8] }}>
                {renderGroups(transcriptGroups().head)}
                <If when={tr().omitted_entries > 0}>
                  <Text style={{ fontSize: FONT_SIZE.caption, paddingTop: SPACE[4], paddingBottom: SPACE[4], textAlign: "center", fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                    {t("build.diag.transcriptOmitted", { count: tr().omitted_entries })}
                  </Text>
                </If>
                {renderGroups(transcriptGroups().tail)}
              </Scroll>
            </View>
          )}
        </If>

        {/* Standard: input / answer / output, then how to reproduce */}
        <If when={!transcript()}>
          <Scroll style={{ flex: 1, minHeight: 0 }} contentStyle={{ gap: SPACE[12] }}>
            <View style={{ flexDirection: "row", gap: SPACE[8] }}>
              <View style={{ flex: 1, minWidth: 0 }}>{block(t("build.diag.input"), mono(inputSnippet(), 168))}</View>
              <View style={{ flex: 1, minWidth: 0 }}>{block(t("build.diag.expected"), mono(expectedSnippet(), 168))}</View>
              <View style={{ flex: 1, minWidth: 0 }}>{block(t("build.diag.actual"), mono(actualSnippet(), 168))}</View>
            </View>
          </Scroll>
        </If>

        <If when={!!props.cell.stderr}>{block(t("build.diag.stderr"), mono(props.cell.stderr ?? "", 120))}</If>

        <If when={!!props.cell.repro_cmd}>
          <View style={{ gap: SPACE[6] }}>
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
              <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                {t("build.diag.reproCmd")}
              </Text>
              <Btn
                testID="diag-copy-repro-btn"
                label={copied.active() ? t("common.copied") : t("common.copy")}
                icon={copied.active() ? "check" : "copy"}
                variant="ghost"
                style={{ minWidth: 74 }}
                onPress={() => {
                  if (!props.cell.repro_cmd) return;
                  void Clipboard.writeText(props.cell.repro_cmd);
                  copied.trigger();
                }}
              />
            </View>
            {mono(props.cell.repro_cmd ?? "")}
          </View>
        </If>
      </View>
    </View>
  );
}

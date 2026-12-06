// Fullscreen reading & split-pane live-preview editor overlay for 笔记 (Phase 10.5 §3.2).
// - Read mode: comfortable-width Core `<TextView>` document with KaTeX, code highlighting,
//   link chips, and one-click switch to Edit.
// - Edit mode: `<ResizablePanelGroup>` with `<MarkdownEditor>` (full `/` slash commands, `@`
//   mentions, `+` local asset import) on the left and debounced Core `<TextView>` live preview
//   on the right, sharing atomic debounced auto-save with the timeline.

import { cleanup, computed, Scroll, signal, Text, untracked, View, type Bounds } from "nsh";
import { ResizablePanel, ResizablePanelGroup, type EditorRef } from "nsh/base";
import { Icon } from "../Icon";
import { locale, t } from "../i18n";
import { formatAbsoluteDateTime, formatRelativeTime } from "../info/infoLogic";
import type { FeedRenderDoc } from "../info/types";
import { Btn, IconBtn, tip } from "../kit";
import { Toolbar } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { MarkdownEditor } from "../studio/MarkdownEditor";
import { refresh } from "../store";
import { showToast } from "../Toast";
import { GUTTER, SPACE, TYPE } from "../tokens";
import { LinkChip } from "./LinkChip";
import { labelText, openNoteLink } from "./linkUi";
import { MentionPopover } from "./MentionPopover";
import { NoteMarkdownView } from "./noteImages";
import { notesImportImage, notesRenderMarkdown, notesWrite, pickAndImportNoteAsset } from "./notesBridge";
import {
  linkKey,
  linkPairs,
  linksFromDraft,
  type DraftLink,
  type NoteLinkLabel,
  type NoteView,
} from "./types";

const READ_COLUMN_W = 780;
const SAVE_DELAY_MS = 800;
const PREVIEW_DEBOUNCE_MS = 150;

function unixOf(iso: string): number {
  const ms = Date.parse(iso);
  return Number.isFinite(ms) ? Math.floor(ms / 1000) : 0;
}

export function NoteFullscreenView(props: {
  active: () => boolean;
  note?: NoteView;
  labels: () => Record<string, NoteLinkLabel>;
  initialBody?: string;
  initialLinks?: DraftLink[];
  initialMode: "read" | "edit";
  readOnly: boolean;
  onBack: () => void;
  onTogglePin?: (note: NoteView) => void;
  onPromoteSnippet?: (note: NoteView) => void;
  onDelete?: (note: NoteView) => void;
  onNoteSaved?: (note: NoteView) => void;
}) {
  const currentNote = signal<NoteView | undefined>(props.note);
  const mode = signal<"read" | "edit">(props.note ? props.initialMode : "edit");
  let draftText = props.initialBody ?? props.note?.body ?? "";
  let editorRef: EditorRef | undefined;
  const empty = signal(draftText.trim().length === 0);
  const links = signal<DraftLink[]>(
    props.initialLinks
      ? [...props.initialLinks]
      : props.note
        ? linkPairs(props.note.links).map(({ kind, target }) => ({
            kind,
            target,
            label: props.labels()[linkKey(kind, target)]?.label ?? target,
          }))
        : [],
  );
  const previewDoc = signal<FeedRenderDoc>(
    props.note && draftText === props.note.body
      ? props.note.render
      : notesRenderMarkdown(draftText),
  );
  const mention = signal<{ anchor: Bounds; remove: () => void } | undefined>(undefined);
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  let dirty = Boolean(props.note && props.initialBody !== undefined && props.initialBody !== props.note.body);

  function saveNow(): NoteView | undefined {
    if (saveTimer !== undefined) {
      clearTimeout(saveTimer);
      saveTimer = undefined;
    }
    const cur = untracked(currentNote);
    if (!dirty || !cur || !draftText.trim()) return undefined;
    dirty = false;
    const res = notesWrite({
      id: cur.id,
      body: draftText,
      links: linksFromDraft(untracked(links)),
      pinned: cur.pinned,
    });
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("notes.saveFailed") });
      return undefined;
    }
    if (res.note) {
      currentNote.set(res.note);
      previewDoc.set(res.note.render);
      props.onNoteSaved?.(res.note);
    }
    refresh();
    return res.note;
  }

  function scheduleSave() {
    if (!untracked(currentNote)) return;
    dirty = true;
    if (saveTimer !== undefined) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void saveNow(), SAVE_DELAY_MS);
  }

  function schedulePreview(nextText: string) {
    if (previewTimer !== undefined) clearTimeout(previewTimer);
    if (!nextText.trim()) {
      previewDoc.set({ blocks: [] });
      return;
    }
    previewTimer = setTimeout(() => {
      previewTimer = undefined;
      previewDoc.set(notesRenderMarkdown(nextText));
    }, PREVIEW_DEBOUNCE_MS);
  }

  cleanup(() => {
    if (previewTimer !== undefined) clearTimeout(previewTimer);
    void saveNow();
  });

  function handleBack() {
    void saveNow();
    props.onBack();
  }

  function finishEditToRead() {
    void saveNow();
    if (untracked(currentNote)) mode.set("read");
    else props.onBack();
  }

  function publishNew() {
    if (untracked(currentNote)) {
      finishEditToRead();
      return;
    }
    if (!draftText.trim()) return;
    const res = notesWrite({ body: draftText, links: linksFromDraft(untracked(links)) });
    if (!res.ok || !res.note) {
      showToast({ tone: "issues", text: res.error ?? t("notes.saveFailed") });
      return;
    }
    currentNote.set(res.note);
    previewDoc.set(res.note.render);
    props.onNoteSaved?.(res.note);
    refresh();
    mode.set("read");
  }

  function addLink(link: DraftLink) {
    const cur = untracked(links);
    if (!cur.some((l) => l.kind === link.kind && l.target === link.target)) {
      links.set([...cur, link]);
      scheduleSave();
    }
  }

  function removeLink(link: DraftLink) {
    links.set(untracked(links).filter((l) => !(l.kind === link.kind && l.target === link.target)));
    scheduleSave();
  }

  async function handlePickAsset() {
    const res = await pickAndImportNoteAsset({
      title: t("notes.composer.insertAsset"),
    });
    if (res.cancelled) return;
    if (!res.ok || !res.markdown) {
      showToast({ tone: "issues", text: res.error ?? t("notes.asset.importFailed") });
      return;
    }
    if (editorRef) {
      editorRef.insert(res.markdown);
      editorRef.focus();
    } else {
      const next = draftText ? `${draftText}\n${res.markdown}` : res.markdown;
      draftText = next;
      empty.set(next.trim().length === 0);
      schedulePreview(next);
      scheduleSave();
    }
  }

  const readMenuEntries = computed<MenuEntry[]>(() => {
    const cur = currentNote();
    if (!cur) return [];
    const entries: MenuEntry[] = [
      { id: "promote", label: t("notes.card.promoteSnippet"), icon: "sparkles" },
      { separator: true, id: "sep" },
      { id: "delete", label: t("notes.card.delete"), icon: "trash", destructive: true },
    ];
    return entries;
  });

  const readChips = computed(() => {
    const cur = currentNote();
    return cur ? linkPairs(cur.links) : [];
  });

  return (
    <View testID="notes-fullscreen" style={{ flex: 1, minHeight: 0, minWidth: 0 }}>
      <Toolbar>
        <Btn
          testID="notes-fullscreen-back"
          size="sm"
          variant="ghost"
          icon="arrowLeft"
          label={t("notes.fullscreen.back")}
          onPress={handleBack}
        />
        <View style={{ flex: 1 }} />
        <If when={mode() === "read" && Boolean(currentNote()) && !props.readOnly}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
            <IconBtn
              testID="notes-fullscreen-pin"
              size="sm"
              icon={currentNote()?.pinned ? "pinOff" : "pin"}
              tooltip={tip(currentNote()?.pinned ? t("notes.card.unpin") : t("notes.card.pin"))}
              onPress={() => {
                const cur = untracked(currentNote);
                if (cur) {
                  props.onTogglePin?.(cur);
                  currentNote.set({ ...cur, pinned: !cur.pinned });
                }
              }}
            />
            <Btn
              testID="notes-fullscreen-edit"
              size="sm"
              variant="outline"
              icon="pencil"
              label={t("notes.card.edit")}
              onPress={() => {
                const cur = untracked(currentNote);
                if (cur) {
                  draftText = cur.body;
                  empty.set(draftText.trim().length === 0);
                  previewDoc.set(cur.render);
                }
                mode.set("edit");
              }}
            />
            <AppMenu
              align="end"
              entries={readMenuEntries()}
              onSelect={(id) => {
                const cur = untracked(currentNote);
                if (!cur) return;
                if (id === "promote") props.onPromoteSnippet?.(cur);
                else if (id === "delete") props.onDelete?.(cur);
              }}
              trigger={<IconBtn testID="notes-fullscreen-more" size="sm" icon="ellipsis" tooltip={tip(t("notes.card.more"))} />}
            />
          </View>
        </If>
        <If when={mode() === "edit"}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
            <If
              when={Boolean(currentNote())}
              else={
                <Btn
                  testID="notes-fullscreen-publish"
                  size="sm"
                  variant="primary"
                  label={t("notes.composer.publish")}
                  disabled={empty()}
                  tooltip={tip(t("notes.composer.publish"), "mod+enter")}
                  onPress={publishNew}
                />
              }
            >
              <Btn
                testID="notes-fullscreen-done"
                size="sm"
                variant="outline"
                icon="bookOpen"
                label={t("notes.fullscreen.readMode")}
                tooltip={tip(t("notes.fullscreen.readMode"), "mod+enter")}
                onPress={finishEditToRead}
              />
            </If>
          </View>
        </If>
      </Toolbar>

      <If
        when={mode() === "edit"}
        else={
          <Scroll
            testID="notes-fullscreen-reader"
            style={{ flex: 1, minHeight: 0 }}
            contentStyle={{ paddingHorizontal: GUTTER, paddingVertical: SPACE[24], alignItems: "center" }}
          >
            <View style={{ width: "100%", maxWidth: READ_COLUMN_W, gap: SPACE[16] }}>
              <If when={Boolean(currentNote())}>
                <View style={{ flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: SPACE[8] }}>
                  <If when={Boolean(currentNote()?.pinned)}>
                    <View tooltip={tip(t("notes.card.pinned"))} style={{ flexShrink: 0 }}>
                      <Icon name="pin" size="sm" tone="muted-foreground" />
                    </View>
                  </If>
                  <View tooltip={tip(formatAbsoluteDateTime(unixOf(currentNote()!.created)))} style={{ flexShrink: 0 }}>
                    <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
                      {formatRelativeTime(unixOf(currentNote()!.created), locale())}
                    </Text>
                  </View>
                  <Each of={readChips()} key={(c) => linkKey(c.kind, c.target)}>
                    {(c) => {
                      const lbl = () => props.labels()[linkKey(c().kind, c().target)];
                      return (
                        <LinkChip
                          kind={c().kind}
                          label={labelText(lbl()?.label) || c().target}
                          missing={lbl()?.missing}
                          onPress={lbl()?.missing ? undefined : () => openNoteLink(c().kind, c().target, lbl())}
                        />
                      );
                    }}
                  </Each>
                </View>
                <NoteMarkdownView doc={() => currentNote()!.render} maxWidth={READ_COLUMN_W} />
              </If>
            </View>
          </Scroll>
        }
      >
        <ResizablePanelGroup
          style={{ flex: 1, minHeight: 0 }}
          handleClass="bg-border w-px group-hover:bg-primary/50 group-active:bg-primary transition-colors"
        >
          <ResizablePanel minSize={280}>
            <View testID="notes-fullscreen-editor-pane" style={{ flex: 1, minHeight: 0 }}>
              <View style={{ flex: 1, minHeight: 0 }}>
                <MarkdownEditor
                  active={() => props.active() && mode() === "edit"}
                  autoFocus
                  defaultValue={draftText}
                  placeholder={t("notes.composer.placeholder")}
                  readOnly={false}
                  diagnostics={[]}
                  onRef={(r) => {
                    editorRef = r;
                  }}
                  onChange={(v) => {
                    draftText = v;
                    empty.set(v.trim().length === 0);
                    schedulePreview(v);
                    scheduleSave();
                  }}
                  onPasteImage={(ext, bytes) => {
                    const res = notesImportImage(ext, bytes);
                    if (res.error) showToast({ tone: "issues", text: res.error });
                    return res.rel ?? null;
                  }}
                  onInsertImage={handlePickAsset}
                  onSubmit={publishNew}
                  onMentionTrigger={(anchor, remove) => mention.set({ anchor, remove })}
                />
              </View>
              <View
                class="border-t border-border bg-card"
                style={{
                  paddingHorizontal: SPACE[12],
                  paddingVertical: SPACE[8],
                  flexDirection: "row",
                  alignItems: "center",
                  gap: SPACE[8],
                }}
              >
                <IconBtn
                  testID="notes-fullscreen-add-asset"
                  size="sm"
                  icon="plus"
                  tooltip={tip(t("notes.composer.insertAsset"))}
                  onPress={() => void handlePickAsset()}
                />
                <View style={{ flex: 1, minWidth: 0, flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                  <Each of={links()} key={(l) => linkKey(l.kind, l.target)}>
                    {(l) => <LinkChip kind={l().kind} label={labelText(l().label)} onRemove={() => removeLink(l())} />}
                  </Each>
                </View>
              </View>
            </View>
          </ResizablePanel>
          <ResizablePanel minSize={280}>
            <Scroll
              testID="notes-fullscreen-preview"
              style={{ flex: 1, minHeight: 0 }}
              contentStyle={{ paddingHorizontal: SPACE[24], paddingVertical: SPACE[20] }}
            >
              <If
                when={!empty()}
                else={
                  <Text style={{ ...TYPE.body }} class="text-muted-foreground">
                    {t("notes.fullscreen.previewEmpty")}
                  </Text>
                }
              >
                <NoteMarkdownView doc={() => previewDoc()} maxWidth={720} />
              </If>
            </Scroll>
          </ResizablePanel>
        </ResizablePanelGroup>
      </If>

      <If when={mention()}>
        {(m) => (
          <MentionPopover
            anchor={m().anchor}
            onSelect={(link) => {
              const cur = untracked(mention);
              mention.set(undefined);
              cur?.remove();
              addLink(link);
            }}
            onCancel={() => {
              mention.set(undefined);
              editorRef?.focus();
            }}
          />
        )}
      </If>
    </View>
  );
}

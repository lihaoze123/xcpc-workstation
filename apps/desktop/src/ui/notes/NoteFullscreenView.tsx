// Fullscreen focused WYSIWYG paper & split-pane source fallback for 笔记 (Phase 10.6).
// - Default mode: single-column centered paper (780pt) running `<RichMarkdownEditor mode="block">`
//   with auto-save (automatically `readOnly` in read-only workspaces).
// - Source fallback: one-click toggle to `<ResizablePanelGroup>` with `<MarkdownEditor>` on the
//   left and debounced Core `<NoteMarkdownView>` live preview on the right, atomically syncing
//   Markdown in both directions.
// - Footer bar: 5-item `+` insert menu and linked `LinkChip`s, plus unified `@` `MentionPopover`.

import { cleanup, computed, Scroll, signal, Text, untracked, View } from "nsh";
import { insertContent, ResizablePanel, ResizablePanelGroup, type EditorRef } from "nsh/base";
import { RichMarkdownEditor, type MentionTriggerState, type RichMarkdownEditorRef } from "../editor";
import { Icon } from "../Icon";
import { locale, t } from "../i18n";
import { formatAbsoluteDateTime, formatRelativeTime } from "../info/infoLogic";
import type { FeedRenderDoc } from "../info/types";
import { Btn, IconBtn, tip } from "../kit";
import { Toolbar } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { refresh } from "../store";
import { MarkdownEditor } from "../studio/MarkdownEditor";
import { showToast } from "../Toast";
import { CONTROL, GUTTER, SPACE, TYPE } from "../tokens";
import { LinkChip } from "./LinkChip";
import { labelText, openNoteLink } from "./linkUi";
import { MentionPopover } from "./MentionPopover";
import { NoteMarkdownView, resolveNoteImageSrc } from "./noteImages";
import { NoteInsertMenu, type NoteInsertAction } from "./NoteInsertMenu";
import { notesImportImage, notesRenderMarkdown, notesWrite, pickAndImportNoteAsset } from "./notesBridge";
import {
  linkKey,
  linkPairs,
  linksFromDraft,
  type DraftLink,
  type NoteLinkLabel,
  type NoteView,
} from "./types";

const PAPER_COLUMN_W = 780;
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
  readOnly: boolean;
  onBack: () => void;
  onTogglePin?: (note: NoteView) => void;
  onPromoteSnippet?: (note: NoteView) => void;
  onDelete?: (note: NoteView) => void;
  onNoteSaved?: (note: NoteView) => void;
}) {
  const currentNote = signal<NoteView | undefined>(props.note);
  const sourceMode = signal(false);
  let draftText = props.initialBody ?? props.note?.body ?? "";
  let richRef: RichMarkdownEditorRef | undefined;
  let sourceEditorRef: EditorRef | undefined;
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
  const mention = signal<MentionTriggerState | null>(null);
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
    if (!untracked(currentNote) || props.readOnly) return;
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
    mention.set(null);
    void saveNow();
    props.onBack();
  }

  function publishNew() {
    if (props.readOnly) return;
    if (untracked(currentNote)) {
      void saveNow();
      return;
    }
    if (!draftText.trim()) return;
    const res = notesWrite({ body: draftText, links: linksFromDraft(untracked(links)) });
    if (!res.ok || !res.note) {
      showToast({ tone: "issues", text: res.error ?? t("notes.saveFailed") });
      return;
    }
    dirty = false;
    currentNote.set(res.note);
    previewDoc.set(res.note.render);
    props.onNoteSaved?.(res.note);
    refresh();
  }

  function toggleSourceMode() {
    if (props.readOnly) return;
    mention.set(null);
    const next = !untracked(sourceMode);
    if (next) {
      if (richRef) draftText = richRef.getMarkdown();
      if (previewTimer !== undefined) {
        clearTimeout(previewTimer);
        previewTimer = undefined;
      }
      previewDoc.set(draftText.trim() ? notesRenderMarkdown(draftText) : { blocks: [] });
      sourceMode.set(true);
    } else {
      sourceMode.set(false);
    }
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
    if (!res.ok || (!res.markdown && !res.rel_path)) {
      showToast({ tone: "issues", text: res.error ?? t("notes.asset.importFailed") });
      return;
    }
    if (untracked(sourceMode)) {
      if (sourceEditorRef && res.markdown) {
        sourceEditorRef.insert(res.markdown);
        sourceEditorRef.focus();
      } else if (res.markdown) {
        const next = draftText ? `${draftText}\n${res.markdown}` : res.markdown;
        draftText = next;
        empty.set(next.trim().length === 0);
        schedulePreview(next);
        scheduleSave();
      }
      return;
    }
    if (richRef) {
      if (res.is_image && res.rel_path) {
        richRef.insertImage(res.rel_path, res.file_name ?? "");
      } else {
        const session = richRef.session();
        if (session && res.rel_path) {
          session.run(
            insertContent({
              type: "text",
              text: res.file_name ?? res.rel_path,
              marks: [{ type: "link", attrs: { href: res.rel_path } }],
            }),
          );
          session.focus();
        } else if (res.markdown) {
          const cur = richRef.getMarkdown();
          richRef.setMarkdown(cur ? `${cur}\n${res.markdown}` : res.markdown);
          richRef.focus();
        }
      }
    } else if (res.markdown) {
      const next = draftText ? `${draftText}\n${res.markdown}` : res.markdown;
      draftText = next;
      empty.set(next.trim().length === 0);
      scheduleSave();
    }
  }

  function handleInsertAction(action: NoteInsertAction) {
    if (action === "image" || action === "attachment") {
      void handlePickAsset();
      return;
    }
    if (untracked(sourceMode)) {
      if (action === "mention") {
        sourceEditorRef?.insert("@");
        sourceEditorRef?.focus();
      } else if (action === "math") {
        sourceEditorRef?.insert("\n$$\n\n$$\n");
        sourceEditorRef?.focus();
      } else if (action === "code") {
        sourceEditorRef?.insert("\n```cpp\n\n```\n");
        sourceEditorRef?.focus();
      }
      return;
    }
    if (action === "mention") {
      richRef?.triggerMention();
    } else if (action === "math") {
      richRef?.insertBlockMath();
    } else if (action === "code") {
      richRef?.insertCodeBlock("cpp");
    }
  }

  const moreMenuEntries = computed<MenuEntry[]>(() => {
    const cur = currentNote();
    if (!cur) return [];
    return [
      { id: "promote", label: t("notes.card.promoteSnippet"), icon: "sparkles" },
      { separator: true, id: "sep" },
      { id: "delete", label: t("notes.card.delete"), icon: "trash", destructive: true },
    ];
  });

  const showFooter = () => !props.readOnly || links().length > 0;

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
        <If when={!props.readOnly}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
            <If when={Boolean(currentNote())}>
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
            </If>
            <Btn
              testID="notes-fullscreen-source-toggle"
              size="sm"
              variant={sourceMode() ? "outline" : "ghost"}
              icon={sourceMode() ? "fileText" : "codeXml"}
              label={sourceMode() ? t("notes.fullscreen.richMode") : t("notes.fullscreen.sourceMode")}
              onPress={toggleSourceMode}
            />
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
              <AppMenu
                align="end"
                entries={moreMenuEntries()}
                onSelect={(id) => {
                  const cur = untracked(currentNote);
                  if (!cur) return;
                  if (id === "promote") props.onPromoteSnippet?.(cur);
                  else if (id === "delete") props.onDelete?.(cur);
                }}
                trigger={<IconBtn testID="notes-fullscreen-more" size="sm" icon="ellipsis" tooltip={tip(t("notes.card.more"))} />}
              />
            </If>
          </View>
        </If>
      </Toolbar>

      <If
        when={!sourceMode()}
        else={
          <ResizablePanelGroup
            style={{ flex: 1, minHeight: 0 }}
            handleClass="bg-border w-px group-hover:bg-primary/50 group-active:bg-primary transition-colors"
          >
            <ResizablePanel minSize={280}>
              <View testID="notes-fullscreen-editor-pane" style={{ flex: 1, minHeight: 0 }}>
                <MarkdownEditor
                  active={() => props.active() && sourceMode()}
                  autoFocus
                  defaultValue={draftText}
                  placeholder={t("notes.composer.placeholder")}
                  readOnly={props.readOnly}
                  diagnostics={[]}
                  onRef={(r) => {
                    sourceEditorRef = r;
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
                  onMentionTrigger={(anchor, remove) =>
                    mention.set({
                      active: true,
                      query: "",
                      range: { from: 0, to: 0 },
                      anchor,
                      replace: () => {
                        remove();
                        sourceEditorRef?.focus();
                      },
                      dismiss: () => {
                        sourceEditorRef?.focus();
                      },
                    })
                  }
                />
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
        }
      >
        <View
          testID="notes-fullscreen-paper"
          style={{
            flex: 1,
            minHeight: 0,
            width: "100%",
            alignItems: "center",
            paddingHorizontal: GUTTER,
            paddingTop: SPACE[32],
          }}
        >
          <View style={{ width: "100%", maxWidth: PAPER_COLUMN_W, flex: 1, minHeight: 0, gap: SPACE[12] }}>
            <If when={Boolean(currentNote())}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], paddingLeft: SPACE[32] }}>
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
              </View>
            </If>
            <RichMarkdownEditor
              testID="notes-fullscreen-rich-editor"
              mode="block"
              slashScope="general"
              enableMention={!props.readOnly}
              active={() => props.active() && !sourceMode()}
              autoFocus={!props.readOnly}
              defaultValue={draftText}
              placeholder={t("notes.composer.placeholder")}
              readOnly={props.readOnly}
              resolveImageSrc={resolveNoteImageSrc}
              onRef={(r) => {
                richRef = r;
              }}
              onChange={(v) => {
                draftText = v;
                empty.set(v.trim().length === 0);
                scheduleSave();
              }}
              onPasteImage={(ext, bytes) => {
                const res = notesImportImage(ext, bytes);
                if (res.error) showToast({ tone: "issues", text: res.error });
                return res.rel ?? null;
              }}
              onInsertImage={handlePickAsset}
              onSubmit={publishNew}
              onMentionState={(state) => mention.set(state)}
              style={{ flex: 1, minHeight: 0 }}
            />
          </View>
        </View>
      </If>

      <If when={showFooter()}>
        <View
          testID="notes-fullscreen-footer"
          class={sourceMode() ? "border-t border-border bg-card" : "border-t border-border/50 bg-transparent"}
          style={{
            width: "100%",
            alignItems: sourceMode() ? "stretch" : "center",
            paddingHorizontal: sourceMode() ? SPACE[12] : GUTTER,
            paddingVertical: SPACE[8],
            minHeight: CONTROL.lg,
          }}
        >
          <View
            style={{
              width: "100%",
              maxWidth: sourceMode() ? undefined : PAPER_COLUMN_W,
              paddingLeft: sourceMode() ? SPACE[0] : SPACE[32],
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[8],
            }}
          >
            <If when={!props.readOnly}>
              <NoteInsertMenu testID="notes-fullscreen-add-asset" onAction={handleInsertAction} />
            </If>
            <View style={{ flex: 1, minWidth: 0, flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
              <Each of={links()} key={(l) => linkKey(l.kind, l.target)}>
                {(l) => {
                  const lbl = () => props.labels()[linkKey(l().kind, l().target)];
                  return (
                    <LinkChip
                      kind={l().kind}
                      label={labelText(lbl()?.label ?? l().label) || l().target}
                      missing={lbl()?.missing}
                      onPress={lbl()?.missing ? undefined : () => openNoteLink(l().kind, l().target, lbl())}
                      onRemove={props.readOnly ? undefined : () => removeLink(l())}
                    />
                  );
                }}
              </Each>
            </View>
          </View>
        </View>
      </If>

      <If when={Boolean(mention()?.anchor)}>
        <MentionPopover
          anchor={mention()!.anchor!}
          initialQuery={mention()!.query}
          onSelect={(link) => {
            const cur = untracked(mention);
            mention.set(null);
            cur?.replace("");
            addLink(link);
          }}
          onCancel={() => {
            const cur = untracked(mention);
            mention.set(null);
            cur?.dismiss();
          }}
        />
      </If>
    </View>
  );
}

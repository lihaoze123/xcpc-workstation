// Fullscreen focused paper for 笔记 (Phase 10.6).
// - A single centered column (`PAPER_COLUMN`) running `<RichMarkdownEditor mode="block">` with
//   auto-save (automatically `readOnly` in read-only workspaces).
// - The global source switch (`SourceModeToggle`) shows the same note as its Markdown source,
//   one full-width column; the text carries over both ways.
// - Footer bar: 5-item `+` insert menu and linked `LinkChip`s, plus unified `@` `MentionPopover`.

import { cleanup, computed, signal, Text, untracked, View } from "nsh";
import { insertContent } from "nsh/base";
import { PAPER_COLUMN, PAPER_MARGIN, RichMarkdownEditor, SourceModeToggle, type RichMarkdownEditorRef } from "../editor";
import { Icon } from "../Icon";
import { locale, t } from "../i18n";
import { formatAbsoluteDateTime, formatRelativeTime } from "../info/infoLogic";
import { Btn, IconBtn, tip } from "../kit";
import { Toolbar } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { refresh, registerQuitFlusher, workspaceVersion } from "../store/workspace";
import { editorSourceMode } from "../theme";
import { showErrorToast, showToast } from "../Toast";
import { CONTROL, GUTTER, SPACE, TYPE } from "../tokens";
import { LinkChip } from "./LinkChip";
import { labelText, openNoteLink } from "./linkUi";
import { MentionPopover } from "./MentionPopover";
import { resolveNoteImageSrc } from "./noteImages";
import { notesImportImage, notesWrite, pickAndImportNoteAsset } from "./notesBridge";
import {
  linkKey,
  linkPairs,
  linksFromDraft,
  type DraftLink,
  type NoteLinkLabel,
  type NoteView,
} from "./types";

const SAVE_DELAY_MS = 800;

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
  onDraftHandback?: (draft: { body: string; links: DraftLink[] }) => void;
}) {
  const currentNote = signal<NoteView | undefined>(props.note);
  let draftText = props.initialBody ?? props.note?.body ?? "";
  let richRef: RichMarkdownEditorRef | undefined;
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
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let dirty = Boolean(props.note && props.initialBody !== undefined && props.initialBody !== props.note.body);
  let handedBack = false;
  const loadedWorkspaceVersion = untracked(workspaceVersion);

  function saveNow(): NoteView | undefined {
    if (saveTimer !== undefined) {
      clearTimeout(saveTimer);
      saveTimer = undefined;
    }
    if (untracked(workspaceVersion) !== loadedWorkspaceVersion) return undefined;
    richRef?.flush();
    const cur = untracked(currentNote);
    if (!dirty || !cur || !draftText.trim()) return undefined;
    const res = notesWrite({
      id: cur.id,
      body: draftText,
      links: linksFromDraft(untracked(links)),
      pinned: cur.pinned,
    });
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "notes.saveFailed" });
      return undefined;
    }
    dirty = false;
    if (res.note) {
      currentNote.set(res.note);
      props.onNoteSaved?.(res.note);
    }
    refresh();
    return res.note;
  }

  function handBackDraft() {
    if (handedBack || props.readOnly) return;
    richRef?.flush();
    if (untracked(currentNote)) return;
    const curLinks = untracked(links);
    if (draftText.trim().length === 0 && curLinks.length === 0) return;
    handedBack = true;
    props.onDraftHandback?.({ body: draftText, links: [...curLinks] });
  }

  function scheduleSave() {
    if (!untracked(currentNote) || props.readOnly) return;
    dirty = true;
    if (saveTimer !== undefined) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void saveNow(), SAVE_DELAY_MS);
  }

  cleanup(
    registerQuitFlusher(() => {
      if (untracked(workspaceVersion) !== loadedWorkspaceVersion) return true;
      richRef?.flush();
      const cur = untracked(currentNote);
      if (cur) {
        if (!dirty || !draftText.trim()) return true;
        return saveNow() !== undefined;
      }
      // Unpublished non-empty draft: cancel quit so the user does not lose unsaved text.
      if (!props.readOnly && draftText.trim().length > 0) {
        return false;
      }
      return true;
    }),
  );

  cleanup(() => {
    if (saveTimer !== undefined) {
      clearTimeout(saveTimer);
      saveTimer = undefined;
    }
    if (untracked(workspaceVersion) !== loadedWorkspaceVersion) return;
    if (untracked(currentNote)) {
      void saveNow();
    } else {
      handBackDraft();
    }
  });

  function handleBack() {
    if (untracked(currentNote)) {
      void saveNow();
    } else {
      handBackDraft();
    }
    props.onBack();
  }

  function publishNew() {
    if (props.readOnly) return;
    richRef?.flush();
    if (untracked(currentNote)) {
      void saveNow();
      return;
    }
    if (!draftText.trim()) return;
    const res = notesWrite({ body: draftText, links: linksFromDraft(untracked(links)) });
    if (!res.ok || !res.note) {
      showErrorToast(res, { fallbackKey: "notes.saveFailed" });
      return;
    }
    dirty = false;
    currentNote.set(res.note);
    props.onNoteSaved?.(res.note);
    refresh();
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
    if (!res.ok || (!res.markdown && !res.relPath)) {
      showErrorToast(res, { fallbackKey: "notes.asset.importFailed" });
      return;
    }
    if (richRef) {
      if (res.isImage && res.relPath) {
        richRef.insertImage(res.relPath, res.fileName ?? "");
      } else {
        const session = richRef.session();
        if (session && res.relPath) {
          session.run(
            insertContent({
              type: "text",
              text: res.fileName ?? res.relPath,
              marks: [{ type: "link", attrs: { href: res.relPath } }],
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

  const moreMenuEntries = computed((): MenuEntry[] => {
    const cur = currentNote();
    if (!cur) return [];
    return [
      { id: "promote", label: t("notes.card.promoteSnippet"), icon: "sparkles" },
      { separator: true, id: "sep" },
      { id: "delete", label: t("notes.card.delete"), icon: "trash", destructive: true },
    ];
  });

  const showFooter = () => links().length > 0;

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
            <SourceModeToggle testID="notes-fullscreen-source-toggle" />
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

      <View
        testID="notes-fullscreen-paper"
        style={{
          flex: 1,
          minHeight: 0,
          width: "100%",
          alignItems: "center",
          paddingHorizontal: editorSourceMode() ? SPACE[0] : GUTTER,
          paddingTop: editorSourceMode() ? SPACE[0] : SPACE[32],
        }}
      >
        <View style={{ width: "100%", maxWidth: editorSourceMode() ? undefined : PAPER_COLUMN, flex: 1, minHeight: 0, gap: SPACE[12] }}>
          <If when={Boolean(currentNote()) && !editorSourceMode()}>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], paddingLeft: PAPER_MARGIN }}>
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
            enableTags
            sourceMode={editorSourceMode()}
            active={props.active}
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
              if (res.error) showErrorToast(res, { fallbackKey: "notes.asset.importFailed" });
              return res.rel ?? null;
            }}
            onInsertImage={handlePickAsset}
            onSubmit={publishNew}
            renderMentionMenu={(state) => (
              <MentionPopover
                caretX={state.anchor?.origin.x ?? 0}
                initialQuery={state.query}
                onSelect={(link) => {
                  state.replace("");
                  addLink(link);
                }}
                onCancel={() => state.dismiss()}
              />
            )}
            style={{ flex: 1, minHeight: 0 }}
          />
        </View>
      </View>

      <If when={showFooter()}>
        <View
          testID="notes-fullscreen-footer"
          class="border-t border-border/50 bg-transparent"
          style={{
            width: "100%",
            alignItems: "center",
            paddingHorizontal: GUTTER,
            paddingVertical: SPACE[8],
            minHeight: CONTROL.lg,
          }}
        >
          <View
            style={{
              width: "100%",
              maxWidth: PAPER_COLUMN,
              paddingLeft: PAPER_MARGIN,
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[8],
            }}
          >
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
    </View>
  );
}

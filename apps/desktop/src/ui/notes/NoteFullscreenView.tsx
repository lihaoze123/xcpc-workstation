// Fullscreen focused paper for 笔记 (Phase 10.6).
// - A single centered column (`PAPER_COLUMN`) running `<RichMarkdownEditor mode="block">` with
//   auto-save (automatically `readOnly` in read-only workspaces).
// - The global source switch (`SourceModeToggle`) shows the same note as its Markdown source,
//   one full-width column; the text carries over both ways.
// - Footer bar: 5-item `+` insert menu and linked `LinkChip`s, plus unified `@` `MentionPopover`.

import { cleanup, computed, signal, Text, untracked, View } from "nsh";
import { insertContent } from "nsh/base";
import { PAPER_COLUMN, PAPER_MARGIN, RichMarkdownEditor, SourceModeToggle, type MentionTriggerState, type RichMarkdownEditorRef } from "../editor";
import { Icon } from "../Icon";
import { locale, t } from "../i18n";
import { formatAbsoluteDateTime, formatRelativeTime } from "../info/infoLogic";
import { Btn, IconBtn, tip } from "../kit";
import { Toolbar } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { refresh } from "../store";
import { editorSourceMode } from "../theme";
import { showToast } from "../Toast";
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
  const mention = signal<MentionTriggerState | null>(null);
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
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

  cleanup(() => {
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
    if (!res.ok || (!res.markdown && !res.rel_path)) {
      showToast({ tone: "issues", text: res.error ?? t("notes.asset.importFailed") });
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

  const moreMenuEntries = computed<MenuEntry[]>(() => {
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

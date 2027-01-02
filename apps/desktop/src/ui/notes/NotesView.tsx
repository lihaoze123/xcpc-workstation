// 笔记 (Phase 10 §4 / Phase 10.5 §3): a Memos-style timeline over the workspace's `notes/*.md`.
// - Left sidebar (collapsible): 150ms debounced search, "All notes", conditional "Pinned N"
//   filter (only when pinned > 0), and tags with counts.
// - Main column (~720pt, centered): composer with `/` slash commands, `@` link picker, `+` local
//   image/attachment import, and fullscreen toggle; then notes (pinned first, newest first) with
//   Core-rendered `TextView`, fold toggle, link chips, pin/unpin, promote-to-snippet, and
//   fullscreen reading / split-pane live-preview editor overlay.

import { batch, cleanup, colorScheme, computed, effect, keymap, Scroll, signal, Text, untracked, View, type JSX, type ViewRef } from "nsh";
import { insertContent } from "nsh/base";
import { Menu as DesktopMenu } from "nsh/desktop";
import { activeNoteId } from "../ai/activeObjectStore";
import { RichMarkdownEditor, type RichMarkdownEditorRef } from "../editor";
import { ErrorDisplay } from "../ErrorDisplay";
import { Icon } from "../Icon";
import { locale, t } from "../i18n";
import { formatAbsoluteDateTime, formatRelativeTime } from "../info/infoLogic";
import { Btn, FOCUS_RING, IconBtn, SearchInput, tip } from "../kit";
import { FilterEmpty, PageLoading, SectionEmpty, SidebarRow, SidebarToggle, Toolbar, WithSidebar } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { ConfirmDeleteModal } from "../Modal";
import { clearNotesContext, notesContext } from "./notesStore";
import { newSnippetSeed, openNewSnippetModal, selectedSnippetSlug, snippetsRevision } from "../snippets/snippetsStore";
import { setSidebarOpen, sidebarOpen } from "../store/prefs";
import { activeRevision, info, refresh } from "../store/workspace";
import { showErrorToast, showToast } from "../Toast";
import type { AsyncData } from "../training/types";
import { cardFadeImage } from "../theme";
import { animateLayoutStandard, colorTransition, CONTROL, FONT_SIZE, GUTTER, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import { LinkChip } from "./LinkChip";
import { LINK_ICON, labelText, openNoteLink } from "./linkUi";
import { MentionPopover } from "./MentionPopover";
import { NoteFullscreenView } from "./NoteFullscreenView";
import { NoteMarkdownView, resolveNoteImageSrc } from "./noteImages";
import { NoteInsertMenu, type NoteInsertAction } from "./NoteInsertMenu";
import {
  notesDelete,
  notesImportImage,
  notesListAsync,
  notesSetPinned,
  notesWrite,
  notesWriteSnippetFile,
  pickAndImportNoteAsset,
  type NotesListRequest,
} from "./notesBridge";
import { clearNoteOpenRequest, noteOpenRequest } from "./notesNav";
import { extractSnippetSeedFromNote } from "./promoteSnippet";
import {
  contextDraftLink,
  linkKey,
  linkPairs,
  linksFromDraft,
  NOTE_LINK_KINDS,
  type DraftLink,
  type NoteLinkKind,
  type NoteLinkLabel,
  type NoteRenderDoc,
  type NotesListResult,
  type NoteView,
} from "./types";

export { LinkChip } from "./LinkChip";

/** The reading column's width (spec §4.2: about 720pt). */
const COLUMN_W = 720;
/** S7: collapsed single-line composer height. */
const COLLAPSED_COMPOSER_H = CONTROL.lg + SPACE[12];
/** A card taller than this folds behind 「展开」. */
const FOLD_H = 360;
const PAGE = 30;
const SAVE_DELAY_MS = 800;
const SEARCH_DEBOUNCE_MS = 150;
const EMPTY_DOC: NoteRenderDoc = { blocks: [] };
const EMPTY_KIND_COUNTS: Record<NoteLinkKind, number> = {
  problems: 0,
  vps: 0,
  wikis: 0,
  skills: 0,
  snippets: 0,
};
const EMPTY_DATA: NotesListResult = {
  notes: [],
  total: 0,
  all: 0,
  pinned: 0,
  tags: [],
  labels: {},
  kindCounts: EMPTY_KIND_COUNTS,
};

function unixOf(iso: string): number {
  const ms = Date.parse(iso);
  return Number.isFinite(ms) ? Math.floor(ms / 1000) : 0;
}

// ── Composer ─────────────────────────────────────────────────────────────────

/**
 * The note editor: a new note (no `note`), or a card being edited. A new note publishes on
 * `mod+Enter`; an edited one saves itself as you type and leaves editing on `mod+Enter` / `Escape`.
 */
function NoteComposer(props: {
  active: () => boolean;
  note?: NoteView;
  labels?: Record<string, NoteLinkLabel>;
  /** Links a new note starts with (the context's). */
  initialLinks?: DraftLink[];
  /** Text a new note starts with (e.g. 「用时 23:41」 from the practice window). */
  initialBody?: { text: string; seq: number };
  /** Unpublished draft handed back when exiting fullscreen without publishing. */
  restoredDraft?: { body: string; links: DraftLink[]; seq: number };
  /** Optional leading control in the toolbar row (e.g. sidebar toggle on the top composer). */
  leading?: JSX.Element;
  /** S7: collapse to a 44pt single line when idle & empty; expand in-place with spring on click / `N`. */
  collapsible?: boolean;
  /** Invoked immediately before toggling collapsed/expanded so the parent column can `animateLayoutStandard`. */
  onBeforeLayoutChange?: () => void;
  /** Exposes an imperative expand trigger (e.g. for the `N` shortcut). */
  onExpandRef?: (expand: () => void) => void;
  onDone: (note?: NoteView) => void;
  onOpenFullscreen: (draft: { note?: NoteView; body: string; links: DraftLink[] }) => void;
  testID?: string;
}) {
  const editing = Boolean(props.note);
  const collapsible = Boolean(props.collapsible && !editing);
  let text = props.note?.body ?? props.restoredDraft?.body ?? "";
  let editorRef: RichMarkdownEditorRef | undefined;
  const expanded = signal(!collapsible || text.trim().length > 0 || (!editing && (props.restoredDraft?.links.length ?? 0) > 0));
  const empty = signal(text.trim().length === 0);
  let pointerInside = false;
  let blurTimer: ReturnType<typeof setTimeout> | undefined;
  const links = signal<DraftLink[]>(
    props.note
      ? linkPairs(props.note.links).map(({ kind, target }) => ({
          kind,
          target,
          label: props.labels?.[linkKey(kind, target)]?.label ?? target,
        }))
      : [...(props.restoredDraft ? props.restoredDraft.links : (props.initialLinks ?? []))],
  );
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let dirty = false;
  let lastRestoredSeq = props.restoredDraft?.seq ?? 0;
  let skipInitialLinksSync = Boolean(!editing && props.restoredDraft);

  function setExpanded(next: boolean) {
    if (!collapsible || untracked(expanded) === next) return;
    if (blurTimer !== undefined) {
      clearTimeout(blurTimer);
      blurTimer = undefined;
    }
    props.onBeforeLayoutChange?.();
    expanded.set(next);
    if (next) {
      requestAnimationFrame(() => editorRef?.focus());
    }
  }

  props.onExpandRef?.(() => setExpanded(true));

  // A new note follows the context it is written in.
  effect(() => {
    const initial = props.initialLinks;
    if (editing) return;
    if (skipInitialLinksSync) {
      skipInitialLinksSync = false;
      return;
    }
    untracked(() => links.set([...(initial ?? [])]));
  });
  // Restore unpublished draft handed back from fullscreen.
  effect(() => {
    const draft = props.restoredDraft;
    if (editing || !draft || draft.seq === lastRestoredSeq) return;
    lastRestoredSeq = draft.seq;
    text = draft.body;
    empty.set(!text.trim());
    links.set([...draft.links]);
    if (text.trim() || draft.links.length > 0) setExpanded(true);
    editorRef?.setMarkdown(text);
  });
  // …and starts with the context's prefilled text, unless something is already typed.
  let lastBodySeq = 0;
  effect(() => {
    const body = props.initialBody;
    if (editing || !body || body.seq === lastBodySeq) return;
    lastBodySeq = body.seq;
    if (text.trim()) return;
    text = body.text;
    empty.set(!text.trim());
    if (text.trim()) setExpanded(true);
    editorRef?.setMarkdown(text);
  });

  function save(): NoteView | undefined {
    editorRef?.flush();
    if (saveTimer !== undefined) {
      clearTimeout(saveTimer);
      saveTimer = undefined;
    }
    if (!dirty || !props.note || !text.trim()) return undefined;
    dirty = false;
    const res = notesWrite({
      id: props.note.id,
      body: text,
      links: linksFromDraft(untracked(links)),
      pinned: props.note.pinned,
    });
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "notes.saveFailed" });
      return undefined;
    }
    return res.note;
  }

  // Leaving the space (or the card) mid-edit keeps what was typed.
  cleanup(() => {
    if (blurTimer !== undefined) clearTimeout(blurTimer);
    void save();
  });

  function scheduleSave() {
    if (!editing) return;
    dirty = true;
    if (saveTimer !== undefined) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void save(), SAVE_DELAY_MS);
  }

  /** Leaves editing, saving what is pending. */
  function finish() {
    const saved = save();
    refresh();
    props.onDone(saved);
  }

  function publish() {
    editorRef?.flush();
    if (editing) {
      finish();
      return;
    }
    if (!text.trim()) return;
    const res = notesWrite({ body: text, links: linksFromDraft(untracked(links)) });
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "notes.saveFailed" });
      return;
    }
    text = "";
    empty.set(true);
    editorRef?.setMarkdown("");
    links.set([...(props.initialLinks ?? [])]);
    setExpanded(false);
    // Our own writes raise no watch event: re-read now.
    refresh();
    props.onDone(res.note);
  }

  function addLink(link: DraftLink) {
    const cur = untracked(links);
    if (!cur.some((l) => l.kind === link.kind && l.target === link.target)) links.set([...cur, link]);
    scheduleSave();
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
    if (editorRef) {
      if (res.isImage && res.relPath) {
        editorRef.insertImage(res.relPath, res.fileName ?? "");
      } else {
        const session = editorRef.session();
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
          const cur = editorRef.getMarkdown();
          editorRef.setMarkdown(cur ? `${cur}\n${res.markdown}` : res.markdown);
          editorRef.focus();
        }
      }
    } else if (res.markdown) {
      text = text ? `${text}\n${res.markdown}` : res.markdown;
      empty.set(text.trim().length === 0);
      scheduleSave();
    }
  }

  function handleInsertAction(action: NoteInsertAction) {
    if (action === "image" || action === "attachment") {
      void handlePickAsset();
    } else if (action === "mention") {
      editorRef?.triggerMention();
    } else if (action === "math") {
      editorRef?.insertBlockMath();
    } else if (action === "code") {
      editorRef?.insertCodeBlock("cpp");
    }
  }

  function openFullscreen() {
    const saved = editing ? save() : undefined;
    const bodySnapshot = text;
    const linksSnapshot = untracked(links);
    if (!editing) {
      text = "";
      empty.set(true);
      editorRef?.setMarkdown("");
      links.set([...(props.initialLinks ?? [])]);
    }
    props.onOpenFullscreen({
      note: saved ?? props.note,
      body: bodySnapshot,
      links: linksSnapshot,
    });
  }

  function scheduleCollapseOnBlur() {
    if (!collapsible || !untracked(expanded)) return;
    if (blurTimer !== undefined) clearTimeout(blurTimer);
    blurTimer = setTimeout(() => {
      blurTimer = undefined;
      if (pointerInside) return;
      if (editorRef?.isFocused()) return;
      if (text.trim().length > 0) return;
      setExpanded(false);
    }, 120);
  }

  return (
    <View
      testID={props.testID}
      class="border-b border-border"
      onMouseEnter={() => {
        pointerInside = true;
      }}
      onMouseLeave={() => {
        pointerInside = false;
      }}
      onBlur={scheduleCollapseOnBlur}
      style={{ overflow: "hidden", ...colorTransition() }}
    >
      <If
        when={expanded()}
        else={
          <View
            testID="notes-composer-collapsed"
            style={{
              height: COLLAPSED_COMPOSER_H,
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[8],
            }}
          >
            {props.leading}
            <View
              testID="notes-composer-trigger"
              onPress={() => setExpanded(true)}
              class={`hover:bg-muted/60 ${FOCUS_RING}`}
              style={{
                flex: 1,
                minWidth: 0,
                height: CONTROL.lg,
                paddingHorizontal: SPACE[8],
                borderRadius: RADIUS.sm,
                justifyContent: "center",
                ...colorTransition(),
              }}
            >
              <Text
                style={{ ...TYPE.body, numberOfLines: 1, textOverflow: "ellipsis" }}
                class="text-muted-foreground"
              >
                {t("notes.composer.placeholder")}
              </Text>
            </View>
            <IconBtn
              testID="notes-composer-fullscreen"
              size="sm"
              icon="maximize2"
              tone="muted-foreground"
              tooltip={tip(t("notes.fullscreen.open"))}
              onPress={openFullscreen}
            />
          </View>
        }
      >
        <View style={{ paddingVertical: SPACE[12], gap: SPACE[8] }}>
          <RichMarkdownEditor
            mode="stream"
            slashScope="general"
            enableMention
            enableTags
            active={props.active}
            minHeight={68}
            maxHeight={360}
            autoFocus={editing || collapsible}
            defaultValue={text}
            placeholder={t("notes.composer.placeholder")}
            readOnly={false}
            resolveImageSrc={resolveNoteImageSrc}
            onRef={(r) => {
              editorRef = r;
            }}
            onChange={(v) => {
              text = v;
              empty.set(v.trim().length === 0);
              scheduleSave();
            }}
            onPasteImage={(ext, bytes) => {
              const res = notesImportImage(ext, bytes);
              if (res.error) showErrorToast(res, { fallbackKey: "notes.asset.importFailed" });
              return res.rel ?? null;
            }}
            onInsertImage={handlePickAsset}
            onSubmit={publish}
            onCancel={editing ? finish : () => text.trim().length === 0 && setExpanded(false)}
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
          />
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], minHeight: CONTROL.sm }}>
            {props.leading}
            <NoteInsertMenu
              testID={editing ? "notes-card-editor-add-asset" : "notes-composer-add-asset"}
              onAction={handleInsertAction}
            />
            <View style={{ flex: 1, minWidth: 0, flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
              <Each of={links()} key={(l) => linkKey(l.kind, l.target)}>
                {(l) => <LinkChip kind={l().kind} label={labelText(l().label)} onRemove={() => removeLink(l())} />}
              </Each>
            </View>
            <IconBtn
              testID={editing ? "notes-card-editor-fullscreen" : "notes-composer-fullscreen"}
              size="sm"
              icon="maximize2"
              tone="muted-foreground"
              tooltip={tip(t("notes.fullscreen.open"))}
              onPress={openFullscreen}
            />
            <If
              when={editing}
              else={
                <Btn
                  testID="notes-publish"
                  size="sm"
                  variant="primary"
                  label={t("notes.composer.publish")}
                  disabled={empty()}
                  tooltip={tip(t("notes.composer.publish"), "mod+enter")}
                  onPress={publish}
                />
              }
            >
              <Btn size="sm" variant="ghost" label={t("notes.composer.done")} tooltip={tip(t("notes.composer.done"), "mod+enter")} onPress={publish} />
            </If>
          </View>
        </View>
      </If>
    </View>
  );
}

// ── Cards ────────────────────────────────────────────────────────────────────

function NoteCard(props: {
  note: NoteView;
  labels: Record<string, NoteLinkLabel>;
  readOnly: boolean;
  renderKey: () => string;
  onEdit: () => void;
  onFullscreen: () => void;
  onTogglePin: () => void;
  onPromoteSnippet: () => void;
  onDelete: () => void;
}) {
  const expanded = signal(false);
  const fullHeight = signal(0);
  const folds = () => fullHeight() > FOLD_H;
  const created = () => unixOf(props.note.created);
  const chips = computed(() => linkPairs(props.note.links));

  const menuEntries = computed((): MenuEntry[] => [
    {
      id: "pin",
      label: props.note.pinned ? t("notes.card.unpin") : t("notes.card.pin"),
      icon: props.note.pinned ? "pinOff" : "pin",
    },
    {
      id: "fullscreen",
      label: t("notes.fullscreen.open"),
      icon: "maximize2",
    },
    {
      id: "promote",
      label: t("notes.card.promoteSnippet"),
      icon: "sparkles",
    },
    { separator: true, id: "sep" },
    { id: "delete", label: t("notes.card.delete"), icon: "trash", destructive: true },
  ]);

  return (
    <View
      testID={`note-card-${props.note.id}`}
      class="group border-b border-border"
      style={{ paddingVertical: SPACE[12], gap: SPACE[8] }}
      onPress={(e) => {
        if (e.clickCount === 2 && !props.readOnly) props.onEdit();
      }}
      onContextMenu={(e) => {
        void DesktopMenu.popup(
          [
            { label: t("notes.card.edit"), disabled: props.readOnly, onSelect: props.onEdit },
            {
              label: props.note.pinned ? t("notes.card.unpin") : t("notes.card.pin"),
              disabled: props.readOnly,
              onSelect: props.onTogglePin,
            },
            { label: t("notes.fullscreen.open"), onSelect: props.onFullscreen },
            {
              label: t("notes.card.promoteSnippet"),
              disabled: props.readOnly,
              onSelect: props.onPromoteSnippet,
            },
            { type: "separator" },
            {
              label: t("notes.card.delete"),
              disabled: props.readOnly,
              destructive: true,
              onSelect: props.onDelete,
            },
          ],
          e.pagePosition,
        );
      }}
    >
      <View style={{ position: "relative" }}>
        <View style={folds() && !expanded() ? { maxHeight: FOLD_H, overflow: "hidden" } : undefined}>
          <View onLayout={(e) => fullHeight.set(e.bounds.size.height)}>
            <NoteMarkdownView doc={() => props.note.render ?? EMPTY_DOC} maxWidth={COLUMN_W} renderKey={props.renderKey} />
          </View>
        </View>
        <If when={folds() && !expanded()}>
          <View
            style={{
              position: "absolute",
              left: 0,
              right: 0,
              bottom: 0,
              height: SPACE[48],
              pointerEvents: "none",
              backgroundImage: cardFadeImage(),
            }}
          />
        </If>
      </View>
      <If when={folds()}>
        <View
          testID="note-card-fold"
          onPress={() => expanded.set(!expanded())}
          class={`bg-muted/45 hover:bg-muted ${FOCUS_RING}`}
          style={{
            alignSelf: "center",
            height: CONTROL.sm,
            paddingHorizontal: SPACE[12],
            borderRadius: RADIUS.full,
            flexDirection: "row",
            alignItems: "center",
            gap: SPACE[4],
            ...colorTransition(),
          }}
        >
          <Icon name={expanded() ? "chevronUp" : "chevronDown"} size="sm" tone="muted-foreground" />
          <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
            {expanded() ? t("notes.card.collapse") : t("notes.card.expand")}
          </Text>
        </View>
      </If>
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], minHeight: CONTROL.sm }}>
        <If when={Boolean(props.note.pinned)}>
          <View testID={`note-card-pin-badge-${props.note.id}`} tooltip={tip(t("notes.card.pinned"))} style={{ flexShrink: 0 }}>
            <Icon name="pin" size="sm" tone="muted-foreground" />
          </View>
        </If>
        <View tooltip={tip(formatAbsoluteDateTime(created()))} style={{ flexShrink: 0 }}>
          <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-secondary-foreground">
            {formatRelativeTime(created(), locale())}
          </Text>
        </View>
        <View style={{ flex: 1, minWidth: 0, flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
          <Each of={chips()} key={(c) => linkKey(c.kind, c.target)}>
            {(c) => {
              const label = () => props.labels[linkKey(c().kind, c().target)];
              return (
                <LinkChip
                  kind={c().kind}
                  label={labelText(label()?.label) || c().target}
                  missing={label()?.missing}
                  onPress={label()?.missing ? undefined : () => openNoteLink(c().kind, c().target, label())}
                />
              );
            }}
          </Each>
        </View>
        <View class="opacity-0 group-hover:opacity-100" style={{ flexDirection: "row", alignItems: "center", gap: SPACE[2], flexShrink: 0 }}>
          <IconBtn
            testID={`note-card-fullscreen-${props.note.id}`}
            size="sm"
            icon="maximize2"
            tooltip={tip(t("notes.fullscreen.open"))}
            onPress={props.onFullscreen}
          />
          <If when={!props.readOnly}>
            <IconBtn testID={`note-card-edit-${props.note.id}`} size="sm" icon="pencil" tooltip={tip(t("notes.card.edit"))} onPress={props.onEdit} />
            <AppMenu
              align="end"
              entries={menuEntries()}
              onSelect={(id) => {
                if (id === "pin") props.onTogglePin();
                else if (id === "fullscreen") props.onFullscreen();
                else if (id === "promote") props.onPromoteSnippet();
                else if (id === "delete") props.onDelete();
              }}
              trigger={<IconBtn testID={`note-card-more-${props.note.id}`} size="sm" icon="ellipsis" tooltip={tip(t("notes.card.more"))} />}
            />
          </If>
        </View>
      </View>
    </View>
  );
}

// ── The space ────────────────────────────────────────────────────────────────

interface FullscreenState {
  note?: NoteView;
  initialBody?: string;
  initialLinks?: DraftLink[];
}

export function NotesView(props: { active: boolean }) {
  const rev = activeRevision(() => props.active);
  // B38: Defer mounting note cards (and their TextView KaTeX canvases) until NotesView is first
  // active/visible (`display: "flex"`), and only sync appearance remounts while active. Mounting
  // inline-attachment math canvases inside `display: "none"` leaves their child Canvas frames at
  // 0×0 in NSH 0.8.1 on GTK4 even after the stage switches to `display: "flex"`.
  const hasActivated = signal(props.active);
  const activeScheme = signal(untracked(colorScheme));
  effect(() => {
    if (!props.active) return;
    if (!untracked(hasActivated)) hasActivated.set(true);
    const scheme = colorScheme();
    if (untracked(activeScheme) !== scheme) activeScheme.set(scheme);
  });
  const queryInput = signal("");
  const debouncedQuery = signal("");
  const tag = signal<string | undefined>(undefined);
  const pinnedOnly = signal(false);
  const linkKind = signal<NoteLinkKind | undefined>(undefined);
  const notesState = signal<AsyncData<NotesListResult>>({ status: "loading" });
  const reloadTick = signal(0);
  const data = () => notesState().data ?? EMPTY_DATA;
  const isInitialLoading = () => notesState().status === "loading" && notesState().data === undefined;
  const initialError = () => {
    const st = notesState();
    return st.status === "error" && st.data === undefined ? st.error : undefined;
  };
  const retryLoad = () => reloadTick.set(untracked(reloadTick) + 1);
  const editingId = signal<string | undefined>(undefined);
  const deleting = signal<NoteView | undefined>(undefined);
  const fullscreen = signal<FullscreenState | undefined>(undefined);
  const restoredDraft = signal<{ body: string; links: DraftLink[]; seq: number } | undefined>(undefined);
  let restoredDraftSeq = 0;
  const pendingPromote = signal<{ noteId: string; baseRev: number; notesContent: string } | undefined>(undefined);
  const readOnly = () => info().readOnly;
  const context = () => notesContext()?.link;
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let lastHandledOpenSeq = 0;
  let fetchSeq = 0;
  let openNoteSeq = 0;
  let loadingMore = false;
  let columnRef: ViewRef | undefined;
  let expandTopComposer: (() => void) | undefined;

  keymap.bind(
    "n",
    () => {
      if (!props.active || readOnly() || editingId() || fullscreen()) return false;
      expandTopComposer?.();
      return true;
    },
    { when: "notEditing" },
  );

  // 150ms debounced search: input stays instantaneous while backend queries are throttled.
  function onSearchChange(v: string) {
    queryInput.set(v);
    if (searchTimer !== undefined) {
      clearTimeout(searchTimer);
      searchTimer = undefined;
    }
    if (!v.trim()) {
      debouncedQuery.set("");
      return;
    }
    searchTimer = setTimeout(() => {
      searchTimer = undefined;
      debouncedQuery.set(v);
    }, SEARCH_DEBOUNCE_MS);
  }

  cleanup(() => {
    if (searchTimer !== undefined) clearTimeout(searchTimer);
    fetchSeq += 1;
    openNoteSeq += 1;
    activeNoteId.set(undefined);
  });

  effect(() => {
    const id = fullscreen()?.note?.id ?? editingId();
    untracked(() => activeNoteId.set(id));
  });

  // A new context starts from the top of its notes.
  effect(() => {
    void notesContext();
    untracked(() =>
      batch(() => {
        editingId.set(undefined);
        fullscreen.set(undefined);
      }),
    );
  });

  // Primary async load: 1 request per revision / filter change with batched `kind_counts`.
  effect(() => {
    if (!hasActivated()) {
      fetchSeq += 1;
      loadingMore = false;
      return;
    }
    void rev();
    void reloadTick();
    const req: NotesListRequest = {
      query: debouncedQuery() || undefined,
      tag: tag(),
      link: context(),
      linkKind: linkKind(),
      pinned: pinnedOnly() ? true : undefined,
      offset: 0,
      limit: PAGE,
      includeKindCounts: true,
    };
    const seq = ++fetchSeq;
    loadingMore = false;
    const prevData = untracked(notesState).data;
    notesState.set(prevData ? { status: "loading", data: prevData } : { status: "loading" });
    void notesListAsync(req).then((res) => {
      if (seq !== fetchSeq) return;
      if (res.ok) {
        notesState.set({ status: "ready", data: res.data });
      } else {
        const curData = untracked(notesState).data;
        if (curData) {
          notesState.set({ status: "error", error: res.error, data: curData });
          showErrorToast(res.error, {
            action: { label: t("training.progression.retry"), run: retryLoad },
          });
        } else {
          notesState.set({ status: "error", error: res.error });
        }
      }
    });
  });

  function loadMore() {
    if (loadingMore) return;
    const cur = untracked(notesState).data;
    if (!cur || cur.notes.length >= cur.total) return;
    const seq = fetchSeq;
    loadingMore = true;
    const req: NotesListRequest = {
      query: untracked(debouncedQuery) || undefined,
      tag: untracked(tag),
      link: untracked(context),
      linkKind: untracked(linkKind),
      pinned: untracked(pinnedOnly) ? true : undefined,
      offset: cur.notes.length,
      limit: PAGE,
      includeTags: false,
      includeKindCounts: false,
    };
    void notesListAsync(req)
      .then((res) => {
        if (seq !== fetchSeq) return;
        if (!res.ok) {
          showErrorToast(res.error, {
            action: { label: t("training.progression.retry"), run: loadMore },
          });
          return;
        }
        const prev = untracked(notesState).data ?? EMPTY_DATA;
        const seen = new Set(prev.notes.map((n) => n.id));
        const appended = res.data.notes.filter((n) => !seen.has(n.id));
        notesState.set({
          status: "ready",
          data: {
            ...prev,
            notes: appended.length > 0 ? [...prev.notes, ...appended] : prev.notes,
            total: res.data.total,
            all: res.data.all,
            pinned: res.data.pinned ?? prev.pinned,
            labels: { ...prev.labels, ...res.data.labels },
          },
        });
      })
      .finally(() => {
        if (seq === fetchSeq) loadingMore = false;
      });
  }

  const pinnedCount = () => data().pinned ?? 0;

  // Per-category counts across the workspace (B12: shown on every category, muted when 0).
  const kindCounts = computed<Record<NoteLinkKind, number>>(() => {
    const kc = data().kindCounts;
    return {
      problems: kc?.problems ?? 0,
      vps: kc?.vps ?? 0,
      wikis: kc?.wikis ?? 0,
      skills: kc?.skills ?? 0,
      snippets: kc?.snippets ?? 0,
    };
  });

  // If the last pinned note is unpinned while viewing the pinned filter, return to all notes.
  effect(() => {
    if (pinnedOnly() && pinnedCount() === 0) {
      untracked(() => pinnedOnly.set(false));
    }
  });

  // Honor external open-note requests (e.g. CommandPalette clicking a note search result).
  effect(() => {
    const req = noteOpenRequest();
    if (!req || req.seq === lastHandledOpenSeq) return;
    lastHandledOpenSeq = req.seq;
    untracked(() => {
      clearNoteOpenRequest();
      const applyOpen = (target: NoteView) => {
        if (req.fullscreen) {
          editingId.set(undefined);
          fullscreen.set({ note: target });
        } else {
          batch(() => {
            queryInput.set("");
            debouncedQuery.set("");
            tag.set(undefined);
            pinnedOnly.set(false);
            linkKind.set(undefined);
            fullscreen.set(undefined);
          });
        }
      };
      const currentList = data().notes;
      const existing = currentList.find((n) => n.id === req.id);
      if (existing) {
        applyOpen(existing);
        return;
      }
      const openSeq = ++openNoteSeq;
      void notesListAsync({
        id: req.id,
        limit: 1,
        includeTags: false,
        includeKindCounts: false,
      }).then((res) => {
        if (openSeq !== openNoteSeq) return;
        if (!res.ok) {
          showErrorToast(res.error);
          return;
        }
        const target = res.data.notes.find((n) => n.id === req.id);
        if (!target) return;
        if (Object.keys(res.data.labels).length > 0) {
          const curState = untracked(notesState);
          const prev = curState.data ?? EMPTY_DATA;
          notesState.set({
            status: curState.status === "ready" ? "ready" : "ready",
            data: { ...prev, labels: { ...prev.labels, ...res.data.labels } },
          });
        }
        applyOpen(target);
      });
    });
  });

  // Complete snippet promotion once `NewSnippetModal` creates the snippet:
  // persist note markdown into `notes.md` and link `snippets:<slug>` back onto the note.
  effect(() => {
    const pending = pendingPromote();
    if (!pending) return;
    const sRev = snippetsRevision();
    const modalSeed = newSnippetSeed();
    untracked(() => {
      if (sRev > pending.baseRev) {
        const slug = selectedSnippetSlug();
        pendingPromote.set(undefined);
        if (!slug) return;
        if (pending.notesContent) {
          notesWriteSnippetFile(slug, "notes.md", pending.notesContent);
        }
        const linkSnippetToNote = (curNote: NoteView | undefined) => {
          if (curNote) {
            const existing = curNote.links.snippets ?? [];
            if (!existing.includes(slug)) {
              const nextLinks = { ...curNote.links, snippets: [...existing, slug] };
              notesWrite({
                id: curNote.id,
                body: curNote.body,
                links: nextLinks,
                pinned: curNote.pinned,
              });
              refresh();
            }
          }
          showToast({ tone: "success", text: t("notes.promote.linked", { slug }) });
        };
        const curNote = data().notes.find((n) => n.id === pending.noteId);
        if (curNote) {
          linkSnippetToNote(curNote);
        } else {
          void notesListAsync({
            id: pending.noteId,
            limit: 1,
            includeRender: false,
            includeTags: false,
            includeKindCounts: false,
          }).then((res) => {
            if (!res.ok) {
              showErrorToast(res.error);
              return;
            }
            linkSnippetToNote(res.data.notes.find((n) => n.id === pending.noteId));
          });
        }
      } else if (modalSeed === undefined) {
        // Modal was closed without creating a snippet.
        pendingPromote.set(undefined);
      }
    });
  });

  const contextLabel = () => {
    const link = context();
    return link ? data().labels[link] : undefined;
  };
  const contextKind = (): NoteLinkKind | "contest" | undefined => {
    const link = context();
    const kind = link?.slice(0, link.indexOf(":"));
    return kind as NoteLinkKind | "contest" | undefined;
  };
  const initialLinks = computed<DraftLink[]>(() => {
    const link = context();
    if (!link) return [];
    const label = contextLabel();
    const draft = contextDraftLink(link, label?.label ?? link, label?.sessionId ?? undefined);
    return draft ? [draft] : [];
  });

  const filtered = () => Boolean(debouncedQuery() || tag() || pinnedOnly() || linkKind() || context());

  function togglePin(note: NoteView) {
    const res = notesSetPinned(note.id, !note.pinned);
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "notes.pinFailed" });
      return;
    }
    refresh();
  }

  function promoteToSnippet(note: NoteView) {
    const seed = extractSnippetSeedFromNote(note);
    pendingPromote.set({
      noteId: note.id,
      baseRev: untracked(snippetsRevision),
      notesContent: seed.notesContent,
    });
    openNewSnippetModal({
      code: seed.code,
      title: seed.title,
      sourceProblem: seed.sourceProblem,
    });
  }

  function confirmDelete() {
    const n = deleting();
    deleting.set(undefined);
    if (!n) return;
    const res = notesDelete(n.id);
    if (!res.ok) showErrorToast(res, { fallbackKey: "notes.deleteFailed" });
    else {
      if (untracked(fullscreen)?.note?.id === n.id) fullscreen.set(undefined);
      if (untracked(editingId) === n.id) editingId.set(undefined);
      refresh();
    }
  }

  const linkKindMenuEntries = computed((): MenuEntry[] => [
    { id: "all", label: t("notes.filter.allLinks"), checked: !linkKind() },
    { separator: true, id: "sep" },
    ...NOTE_LINK_KINDS.map((k) => ({
      id: k,
      label: t(`notes.kind.${k}`),
      icon: LINK_ICON[k],
      checked: linkKind() === k,
    })),
  ]);

  const sidebar = (
    <>
      <Toolbar>
        <SearchInput testID="notes-search" value={queryInput()} onChange={onSearchChange} placeholder={t("notes.search")} style={{ flex: 1, minWidth: 0 }} />
      </Toolbar>
      <Scroll style={{ flex: 1, minHeight: 0 }} contentStyle={{ paddingHorizontal: SPACE[8], paddingTop: SPACE[8], paddingBottom: SPACE[12], gap: SPACE[2] }}>
        <SidebarRow
          testID="notes-tag-all"
          icon="list"
          label={t("notes.allNotes")}
          count={data().all}
          active={!tag() && !pinnedOnly() && !linkKind()}
          onPress={() =>
            batch(() => {
              tag.set(undefined);
              pinnedOnly.set(false);
              linkKind.set(undefined);
            })
          }
        />
        <If when={pinnedCount() > 0}>
          <SidebarRow
            testID="notes-filter-pinned"
            icon="pin"
            label={t("notes.pinned")}
            count={pinnedCount()}
            active={pinnedOnly()}
            onPress={() =>
              batch(() => {
                const next = !pinnedOnly();
                pinnedOnly.set(next);
                if (next) {
                  tag.set(undefined);
                  linkKind.set(undefined);
                }
              })
            }
          />
        </If>
        <Each of={[...NOTE_LINK_KINDS]} key={(k) => k}>
          {(k) => (
            <SidebarRow
              testID={`notes-kind-${k()}`}
              icon={LINK_ICON[k()]}
              label={t(`notes.kind.${k()}`)}
              count={kindCounts()[k()]}
              active={linkKind() === k() && !tag() && !pinnedOnly()}
              onPress={() =>
                batch(() => {
                  const next = linkKind() === k() ? undefined : k();
                  linkKind.set(next);
                  if (next) {
                    tag.set(undefined);
                    pinnedOnly.set(false);
                  }
                })
              }
            />
          )}
        </Each>
        <If when={data().tags.length > 0}>
          <View style={{ paddingTop: SPACE[8], paddingHorizontal: SPACE[8], paddingBottom: SPACE[2] }}>
            <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-secondary-foreground">
              {t("library.filter.tags")}
            </Text>
          </View>
          <Each of={data().tags} key={(x) => x.tag}>
            {(x) => (
              <SidebarRow
                testID={`notes-tag-${x().tag}`}
                icon="hash"
                label={x().tag}
                count={x().count > 0 ? x().count : undefined}
                active={tag() === x().tag}
                onPress={() =>
                  batch(() => {
                    const next = tag() === x().tag ? undefined : x().tag;
                    tag.set(next);
                    if (next) {
                      pinnedOnly.set(false);
                      linkKind.set(undefined);
                    }
                  })
                }
              />
            )}
          </Each>
        </If>
      </Scroll>
    </>
  );

  return (
    <View testID="notes-view" style={{ flex: 1, minHeight: 0, flexDirection: "row" }}>
      <If
        when={fullscreen()}
        else={
          <WithSidebar open={sidebarOpen("notes")} width="wide" testID="notes-sidebar" sidebar={sidebar}>
            <View style={{ flex: 1, minWidth: 0, minHeight: 0 }}>
              <Scroll
                testID="notes-scroll"
                style={{ flex: 1, minHeight: 0 }}
                scrollEventThrottle={100}
                onScroll={(e) => {
                  const nearEnd = e.offset.y + e.size.height >= e.contentSize.height - 600;
                  if (nearEnd) loadMore();
                }}
                contentStyle={{ paddingHorizontal: GUTTER, paddingTop: SPACE[24], paddingBottom: SPACE[48], alignItems: "center" }}
              >
                <View ref={(r) => (columnRef = r)} style={{ width: "100%", maxWidth: COLUMN_W, gap: SPACE[12] }}>
                  <If
                    when={!readOnly()}
                    else={
                      <View style={{ flexDirection: "row", alignItems: "center", minHeight: CONTROL.sm }}>
                        <SidebarToggle testID="notes-sidebar-toggle" open={sidebarOpen("notes")} onToggle={() => setSidebarOpen("notes", !sidebarOpen("notes"))} />
                      </View>
                    }
                  >
                    <NoteComposer
                      testID="notes-composer"
                      collapsible
                      onBeforeLayoutChange={() => animateLayoutStandard(columnRef)}
                      onExpandRef={(fn) => {
                        expandTopComposer = fn;
                      }}
                      active={() => props.active && !editingId() && !fullscreen()}
                      initialLinks={initialLinks()}
                      initialBody={notesContext()?.body ? { text: notesContext()!.body!, seq: notesContext()!.seq } : undefined}
                      restoredDraft={restoredDraft()}
                      leading={
                        <SidebarToggle
                          testID="notes-sidebar-toggle"
                          open={sidebarOpen("notes")}
                          onToggle={() => setSidebarOpen("notes", !sidebarOpen("notes"))}
                        />
                      }
                      onDone={() => {
                        restoredDraft.set(undefined);
                      }}
                      onOpenFullscreen={(draft) => {
                        restoredDraft.set(undefined);
                        fullscreen.set({
                          note: draft.note,
                          initialBody: draft.body,
                          initialLinks: draft.links,
                        });
                      }}
                    />
                  </If>

                  <If when={Boolean(context())}>
                    <View testID="notes-context" style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], minHeight: CONTROL.md }}>
                      <View
                        class="bg-accent"
                        style={{ height: CONTROL.sm, maxWidth: 360, paddingLeft: SPACE[8], paddingRight: SPACE[2], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[4] }}
                      >
                        <Icon name={contextKind() === "contest" ? "trophy" : LINK_ICON[(contextKind() ?? "problems") as NoteLinkKind]} size="sm" tone="secondary-foreground" />
                        <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis", minWidth: 0, flexShrink: 1 }} class="text-foreground">
                          {labelText(contextLabel()?.label) || (context() ?? "")}
                        </Text>
                        <IconBtn testID="notes-context-clear" size="sm" icon="x" tone="muted-foreground" tooltip={tip(t("notes.context.clear"))} onPress={clearNotesContext} />
                      </View>
                    </View>
                  </If>

                  <If
                    when={!isInitialLoading()}
                    else={<PageLoading active testID="notes-loading" />}
                  >
                    <If
                      when={!initialError()}
                      else={
                        <View
                          testID="notes-error"
                          style={{
                            paddingTop: SPACE[48],
                            paddingBottom: SPACE[48],
                            alignItems: "center",
                            justifyContent: "center",
                            gap: SPACE[16],
                          }}
                        >
                          <ErrorDisplay error={initialError()} align="center" />
                          <Btn
                            testID="notes-retry"
                            label={t("training.progression.retry")}
                            variant="outline"
                            onPress={retryLoad}
                          />
                        </View>
                      }
                    >
                      <If
                        when={data().notes.length > 0}
                        else={
                          filtered() ? (
                            <FilterEmpty
                              message={t("notes.filterEmpty")}
                              onClear={() =>
                                batch(() => {
                                  queryInput.set("");
                                  debouncedQuery.set("");
                                  tag.set(undefined);
                                  pinnedOnly.set(false);
                                  linkKind.set(undefined);
                                  clearNotesContext();
                                })
                              }
                            />
                          ) : (
                            <SectionEmpty message={t("notes.empty")} />
                          )
                        }
                      >
                        <Each of={data().notes} key={(n) => n.id}>
                          {(n) => (
                            <If
                              when={editingId() === n().id}
                              else={
                                <NoteCard
                                  note={n()}
                                  labels={data().labels}
                                  readOnly={readOnly()}
                                  renderKey={activeScheme}
                                  onEdit={() => editingId.set(n().id)}
                                  onFullscreen={() => fullscreen.set({ note: n() })}
                                  onTogglePin={() => togglePin(n())}
                                  onPromoteSnippet={() => promoteToSnippet(n())}
                                  onDelete={() => deleting.set(n())}
                                />
                              }
                            >
                              <NoteComposer
                                testID="notes-card-editor"
                                active={() => props.active && !fullscreen()}
                                note={n()}
                                labels={data().labels}
                                onDone={() => editingId.set(undefined)}
                                onOpenFullscreen={(draft) => {
                                  editingId.set(undefined);
                                  fullscreen.set({
                                    note: draft.note ?? n(),
                                    initialBody: draft.body,
                                    initialLinks: draft.links,
                                  });
                                }}
                              />
                            </If>
                          )}
                        </Each>
                      </If>
                    </If>
                  </If>
                </View>
              </Scroll>
            </View>
          </WithSidebar>
        }
      >
        {(fs) => (
          <NoteFullscreenView
            active={() => props.active}
            note={fs().note}
            labels={() => data().labels}
            initialBody={fs().initialBody}
            initialLinks={fs().initialLinks}
            readOnly={readOnly()}
            onBack={() => fullscreen.set(undefined)}
            onDraftHandback={(draft) => {
              restoredDraft.set({
                body: draft.body,
                links: draft.links,
                seq: ++restoredDraftSeq,
              });
            }}
            onTogglePin={togglePin}
            onPromoteSnippet={promoteToSnippet}
            onDelete={(n) => deleting.set(n)}
          />
        )}
      </If>

      <ConfirmDeleteModal
        open={Boolean(deleting())}
        onClose={() => deleting.set(undefined)}
        width={400}
        testID="notes-delete-modal"
        confirmTestID="notes-delete-confirm"
        title={t("notes.delete.title")}
        description={t("notes.delete.desc")}
        confirmLabel={t("notes.card.delete")}
        onConfirm={confirmDelete}
      />
    </View>
  );
}

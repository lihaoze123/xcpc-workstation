// 笔记 (Phase 10 §4.2): a Memos-style timeline over the workspace's `notes/*.md`.
// - Left sidebar (collapsible): search, then tags with counts (a tag narrows the timeline).
// - Main column (~720pt, centered): the composer (Markdown editor growing from 3 rows, `mod+Enter`
//   publishes, pasted images go to `notes/assets/`, `@` links an object), then the notes newest
//   first: Core-rendered `TextView` cards, tall ones folded, link chips that open their object.
// - A card edits in place (double-click or hover 「编辑」): it saves itself as you type,
//   `mod+Enter` / `Escape` leave editing.
// - Entered from an object (做题, a wiki page, a skill, a VP review), the timeline shows only the
//   notes about it under a context chip, and a note written there links it.

import { batch, cleanup, colorScheme, computed, effect, Image, openUrl, Scroll, signal, Text, untracked, View, type Bounds, type JSX } from "nsh";
import { TextView, type TextViewImage } from "nsh/base";
import { Icon } from "../Icon";
import { locale, t } from "../i18n";
import { formatAbsoluteDateTime, formatRelativeTime, isSafeExternalUrl } from "../info/infoLogic";
import { MissingImage, naturalSize, READER_TEXT_CLASSES, READER_TEXT_STYLES } from "../info/WikiReader";
import { inkWikiFormulas } from "../info/wikiLogic";
import { Btn, FOCUS_RING, IconBtn, SearchInput, tip } from "../kit";
import { FilterEmpty, SectionEmpty, SidebarRow, SidebarToggle, Toolbar, WithSidebar } from "../layout";
import { AppMenu } from "../Menu";
import { DialogHeader, Modal } from "../Modal";
import { MarkdownEditor } from "../studio/MarkdownEditor";
import {
  activeRevision,
  clearNotesContext,
  focusPracticeContest,
  goInfoWiki,
  info,
  jumpToSkillNode,
  jumpToSnippet,
  notesContext,
  openVp,
  refresh,
  setSidebarOpen,
  sidebarOpen,
} from "../store";
import { token } from "../theme";
import { showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_SIZE, GUTTER, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import { LINK_ICON, labelText } from "./linkUi";
import { MentionPopover } from "./MentionPopover";
import { notesDelete, notesImportImage, notesList, notesReadAsset, notesWrite } from "./notesBridge";
import {
  contextDraftLink,
  linkKey,
  linkPairs,
  linksFromDraft,
  type DraftLink,
  type NoteLinkKind,
  type NoteLinkLabel,
  type NotesListResult,
  type NoteView,
} from "./types";

/** The reading column's width (spec §4.2: about 720pt). */
const COLUMN_W = 720;
/** A card taller than this folds behind 「展开」. */
const FOLD_H = 360;
const PAGE = 30;
const SAVE_DELAY_MS = 800;

function unixOf(iso: string): number {
  const ms = Date.parse(iso);
  return Number.isFinite(ms) ? Math.floor(ms / 1000) : 0;
}

/** Opens the object a link chip names. */
function openLink(kind: NoteLinkKind, target: string, label: NoteLinkLabel | undefined) {
  switch (kind) {
    case "problems":
      if (label?.contest_id) focusPracticeContest(label.contest_id);
      else if (label?.url && isSafeExternalUrl(label.url)) void openUrl(label.url).catch(() => {});
      return;
    case "vps":
      openVp(target);
      return;
    case "wikis":
      goInfoWiki({ docUid: target });
      return;
    case "skills":
      jumpToSkillNode(target);
      return;
    case "snippets":
      jumpToSnippet(target);
      return;
  }
}

// ── Images ───────────────────────────────────────────────────────────────────

const imageCache = new Map<string, { uri: string; width: number; height: number } | null>();

function renderNoteImage(image: TextViewImage): JSX.Element {
  let loaded = imageCache.get(image.src);
  if (loaded === undefined) {
    const uri = notesReadAsset(image.src);
    if (uri) {
      const size = naturalSize(uri) ?? { width: COLUMN_W, height: Math.round(COLUMN_W / 2) };
      const scale = Math.min(1, (COLUMN_W - 2 * SPACE[16]) / size.width);
      loaded = { uri, width: Math.round(size.width * scale), height: Math.round(size.height * scale) };
    } else {
      loaded = null;
    }
    imageCache.set(image.src, loaded);
  }
  if (!loaded) return <MissingImage label={image.alt ?? ""} />;
  return (
    <Image
      src={loaded.uri}
      style={{ width: loaded.width, height: loaded.height, maxWidth: "100%", objectFit: "contain", borderRadius: RADIUS.sm }}
    />
  );
}

// ── Chips ────────────────────────────────────────────────────────────────────

/** A linked object: kind icon and name; opens it, or (in the composer) drops it with ×. */
export function LinkChip(props: {
  kind: NoteLinkKind;
  label: string;
  missing?: boolean;
  onPress?: () => void;
  onRemove?: () => void;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      class={props.onPress ? `border border-border hover:bg-muted ${FOCUS_RING}` : "border border-border"}
      style={{
        height: CONTROL.sm,
        maxWidth: 260,
        paddingLeft: SPACE[6],
        paddingRight: props.onRemove ? SPACE[2] : SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[4],
        ...colorTransition(),
      }}
    >
      <Icon name={LINK_ICON[props.kind]} size="sm" tone="muted-foreground" />
      <Text
        style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, numberOfLines: 1, textOverflow: "ellipsis", minWidth: 0, flexShrink: 1 }}
        class={props.missing ? "text-muted-foreground line-through" : "text-secondary-foreground"}
      >
        {props.label}
      </Text>
      <If when={Boolean(props.onRemove)}>
        <IconBtn size="sm" icon="x" tone="muted-foreground" tooltip={tip(t("notes.link.remove"))} onPress={() => props.onRemove?.()} />
      </If>
    </View>
  );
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
  onDone: (note?: NoteView) => void;
  testID?: string;
}) {
  const editing = Boolean(props.note);
  let text = props.note?.body ?? "";
  let editorRef: { setValue(v: string): void; focus(): void } | undefined;
  const empty = signal(text.trim().length === 0);
  const links = signal<DraftLink[]>(
    props.note
      ? linkPairs(props.note.links).map(({ kind, target }) => ({
          kind,
          target,
          label: props.labels?.[linkKey(kind, target)]?.label ?? target,
        }))
      : [...(props.initialLinks ?? [])],
  );
  const mention = signal<{ anchor: Bounds; remove: () => void } | undefined>(undefined);
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let dirty = false;

  // A new note follows the context it is written in.
  effect(() => {
    const initial = props.initialLinks;
    if (editing) return;
    untracked(() => links.set([...(initial ?? [])]));
  });

  function save(): NoteView | undefined {
    if (saveTimer !== undefined) {
      clearTimeout(saveTimer);
      saveTimer = undefined;
    }
    if (!dirty || !props.note || !text.trim()) return undefined;
    dirty = false;
    const res = notesWrite({ id: props.note.id, body: text, links: linksFromDraft(untracked(links)) });
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("notes.saveFailed") });
      return undefined;
    }
    return res.note;
  }

  // Leaving the space (or the card) mid-edit keeps what was typed.
  cleanup(() => void save());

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
    if (editing) {
      finish();
      return;
    }
    if (!text.trim()) return;
    const res = notesWrite({ body: text, links: linksFromDraft(untracked(links)) });
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("notes.saveFailed") });
      return;
    }
    text = "";
    empty.set(true);
    editorRef?.setValue("");
    links.set([...(props.initialLinks ?? [])]);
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

  return (
    <View
      testID={props.testID}
      onPress={() => editorRef?.focus()}
      class="bg-card border border-border focus-within:border-primary"
      style={{ borderRadius: RADIUS.lg, padding: SPACE[12], gap: SPACE[8], ...colorTransition() }}
    >
      <MarkdownEditor
        active={props.active}
        compact={{ minRows: 3, maxRows: 18 }}
        autoFocus={editing}
        defaultValue={text}
        placeholder={t("notes.composer.placeholder")}
        readOnly={false}
        diagnostics={[]}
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
          if (res.error) showToast({ tone: "issues", text: res.error });
          return res.rel ?? null;
        }}
        onSubmit={publish}
        onCancel={editing ? finish : undefined}
        onMentionTrigger={(anchor, remove) => mention.set({ anchor, remove })}
      />
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], minHeight: CONTROL.sm }}>
        <View style={{ flex: 1, minWidth: 0, flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
          <Each of={links()} key={(l) => linkKey(l.kind, l.target)}>
            {(l) => <LinkChip kind={l().kind} label={labelText(l().label)} onRemove={() => removeLink(l())} />}
          </Each>
        </View>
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

// ── Cards ────────────────────────────────────────────────────────────────────

function NoteCard(props: {
  note: NoteView;
  labels: Record<string, NoteLinkLabel>;
  readOnly: boolean;
  onEdit: () => void;
  onDelete: () => void;
}) {
  const expanded = signal(false);
  const fullHeight = signal(0);
  const folds = () => fullHeight() > FOLD_H;
  /** Formula ink for the appearance shown (see `inkWikiFormulas`). */
  const ink = computed(() => {
    void colorScheme();
    return token("foreground") || null;
  });
  const blocks = computed(() => inkWikiFormulas(props.note.render.blocks, ink()));
  const footnotes = computed(() => (props.note.render.footnotes ?? []).map((f) => ({ ...f, children: inkWikiFormulas(f.children, ink()) })));
  const created = () => unixOf(props.note.created);
  const chips = computed(() => linkPairs(props.note.links));

  return (
    <View
      testID={`note-card-${props.note.id}`}
      class="group bg-card border border-border"
      style={{ borderRadius: RADIUS.lg, paddingHorizontal: SPACE[16], paddingTop: SPACE[12], paddingBottom: SPACE[12], gap: SPACE[8] }}
      onPress={(e) => {
        if (e.clickCount === 2 && !props.readOnly) props.onEdit();
      }}
    >
      <View style={{ maxHeight: expanded() ? undefined : FOLD_H, overflow: "hidden" }}>
        <View onLayout={(e) => fullHeight.set(e.bounds.size.height)}>
          <TextView
            document={{ blocks: blocks(), footnotes: footnotes() }}
            selectable
            classes={READER_TEXT_CLASSES}
            styles={READER_TEXT_STYLES}
            onLinkPress={(e) => {
              if (isSafeExternalUrl(e.url)) void openUrl(e.url).catch(() => {});
            }}
            renderImage={renderNoteImage}
            renderCustom={(node) =>
              node.name === "blockedImage" ? <MissingImage label={node.attributes?.label ?? ""} url={node.attributes?.url ?? null} /> : <View />
            }
          />
        </View>
      </View>
      <If when={folds()}>
        <View
          testID="note-card-fold"
          onPress={() => expanded.set(!expanded())}
          class={`hover:bg-muted ${FOCUS_RING}`}
          style={{ alignSelf: "flex-start", height: CONTROL.sm, paddingHorizontal: SPACE[6], borderRadius: RADIUS.xs, justifyContent: "center", ...colorTransition() }}
        >
          <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-ring">
            {expanded() ? t("notes.card.collapse") : t("notes.card.expand")}
          </Text>
        </View>
      </If>
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], minHeight: CONTROL.sm }}>
        <View tooltip={tip(formatAbsoluteDateTime(created()))} style={{ flexShrink: 0 }}>
          <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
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
                  onPress={label()?.missing ? undefined : () => openLink(c().kind, c().target, label())}
                />
              );
            }}
          </Each>
        </View>
        <If when={!props.readOnly}>
          <View class="opacity-0 group-hover:opacity-100" style={{ flexDirection: "row", alignItems: "center", gap: SPACE[2], flexShrink: 0 }}>
            <IconBtn testID={`note-card-edit-${props.note.id}`} size="sm" icon="pencil" tooltip={tip(t("notes.card.edit"))} onPress={props.onEdit} />
            <AppMenu
              align="end"
              entries={[{ id: "delete", label: t("notes.card.delete"), icon: "trash", destructive: true }]}
              onSelect={(id) => {
                if (id === "delete") props.onDelete();
              }}
              trigger={<IconBtn testID={`note-card-more-${props.note.id}`} size="sm" icon="ellipsis" tooltip={tip(t("notes.card.more"))} />}
            />
          </View>
        </If>
      </View>
    </View>
  );
}

// ── The space ────────────────────────────────────────────────────────────────

export function NotesView(props: { active: boolean }) {
  const rev = activeRevision(() => props.active);
  const query = signal("");
  const tag = signal<string | undefined>(undefined);
  const limit = signal(PAGE);
  const editingId = signal<string | undefined>(undefined);
  const deleting = signal<NoteView | undefined>(undefined);
  const readOnly = () => info().readOnly;
  const context = () => notesContext()?.link;

  // A new context starts from the top of its notes.
  effect(() => {
    void notesContext();
    untracked(() =>
      batch(() => {
        limit.set(PAGE);
        editingId.set(undefined);
      }),
    );
  });

  const data = computed<NotesListResult>(() => {
    void rev();
    return notesList({ query: query() || undefined, tag: tag(), link: context(), limit: limit() });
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
    const draft = contextDraftLink(link, label?.label ?? link, label?.session_id);
    return draft ? [draft] : [];
  });

  const filtered = () => Boolean(query() || tag() || context());

  function confirmDelete() {
    const n = deleting();
    deleting.set(undefined);
    if (!n) return;
    const res = notesDelete(n.id);
    if (!res.ok) showToast({ tone: "issues", text: res.error ?? t("notes.deleteFailed") });
    else refresh();
  }

  const sidebar = (
    <>
      <Toolbar>
        <SearchInput testID="notes-search" value={query()} onChange={(v) => query.set(v)} placeholder={t("notes.search")} style={{ flex: 1, minWidth: 0 }} />
      </Toolbar>
      <Scroll style={{ flex: 1, minHeight: 0 }} contentStyle={{ paddingHorizontal: SPACE[8], paddingTop: SPACE[8], paddingBottom: SPACE[12], gap: SPACE[2] }}>
        <SidebarRow testID="notes-tag-all" icon="notebookPen" label={t("notes.allNotes")} count={data().all} active={!tag()} onPress={() => tag.set(undefined)} />
        <Each of={data().tags} key={(x) => x.tag}>
          {(x) => (
            <SidebarRow
              testID={`notes-tag-${x().tag}`}
              icon="hash"
              label={x().tag}
              count={x().count}
              active={tag() === x().tag}
              onPress={() => tag.set(tag() === x().tag ? undefined : x().tag)}
            />
          )}
        </Each>
      </Scroll>
    </>
  );

  return (
    <View testID="notes-view" style={{ flex: 1, minHeight: 0, flexDirection: "row" }}>
      <WithSidebar open={sidebarOpen("notes")} width="wide" testID="notes-sidebar" sidebar={sidebar}>
        <View style={{ flex: 1, minWidth: 0, minHeight: 0 }}>
          <Toolbar>
            <SidebarToggle testID="notes-sidebar-toggle" open={sidebarOpen("notes")} onToggle={() => setSidebarOpen("notes", !sidebarOpen("notes"))} />
          </Toolbar>
          <Scroll
            testID="notes-scroll"
            style={{ flex: 1, minHeight: 0 }}
            scrollEventThrottle={100}
            onScroll={(e) => {
              const nearEnd = e.offset.y + e.size.height >= e.contentSize.height - 600;
              if (nearEnd && untracked(data).notes.length < untracked(data).total) limit.set(untracked(limit) + PAGE);
            }}
            contentStyle={{ paddingHorizontal: GUTTER, paddingTop: SPACE[4], paddingBottom: SPACE[48], alignItems: "center" }}
          >
            <View style={{ width: "100%", maxWidth: COLUMN_W, gap: SPACE[12] }}>
              <If when={!readOnly()}>
                <NoteComposer testID="notes-composer" active={() => props.active && !editingId()} initialLinks={initialLinks()} onDone={() => {}} />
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
                when={data().notes.length > 0}
                else={
                  filtered() ? (
                    <FilterEmpty
                      message={t("notes.filterEmpty")}
                      onClear={() =>
                        batch(() => {
                          query.set("");
                          tag.set(undefined);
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
                          onEdit={() => editingId.set(n().id)}
                          onDelete={() => deleting.set(n())}
                        />
                      }
                    >
                      <NoteComposer
                        testID="notes-card-editor"
                        active={() => props.active}
                        note={n()}
                        labels={data().labels}
                        onDone={() => editingId.set(undefined)}
                      />
                    </If>
                  )}
                </Each>
              </If>
            </View>
          </Scroll>
        </View>
      </WithSidebar>

      <Modal open={Boolean(deleting())} onClose={() => deleting.set(undefined)} width={400} testID="notes-delete-modal">
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader icon="trash" tone="destructive" title={t("notes.delete.title")} description={t("notes.delete.desc")} />
          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn variant="outline" label={t("common.cancel")} onPress={() => deleting.set(undefined)} />
            <Btn testID="notes-delete-confirm" variant="danger" label={t("notes.card.delete")} onPress={confirmDelete} />
          </View>
        </View>
      </Modal>
    </View>
  );
}


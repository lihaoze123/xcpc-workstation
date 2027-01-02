// The offline wiki (docs/specs/info/wiki.md, 9c-polish.md):
// - the navigation sidebar: pack switcher (a missing folder is flagged), search across every
//   pack (one row per page), and the tree following the page shown; docked beside the reader
//   when the reading column keeps 560pt, else floating over it
// - the toolbar: sidebar, tabs (only with two or more), new tab, find, the note
// - the reader (`WikiReader`), mounted once: a tab without a page shows the recently read
// - the library manager (`WikiPackManager`), opened from the space toolbar; mounting, importing
//   and relocating report indexing progress in the toast; packs sync quietly in the background

import {
  cleanup,
  computed,
  effect,
  keymap,
  Scroll,
  signal,
  Storage,
  Text,
  untracked,
  View,
  type JSX,
  type ScrollRef,
  type ViewRef,
} from "nsh";
import { activeWikiDocUid } from "../ai/activeObjectStore";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, FOCUS_RING, IconBtn, SearchInput, tip, TruncText } from "../kit";
import { EmptyState, FilterEmpty, SidebarToggle, WithSidebar } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import type { SnippetSummaryItem } from "../snippets/types";
import {
  bumpInfoRevision,
  infoRevision,
  pushWikiRecent,
  wikiFocusTarget,
  wikiManagerOpen,
  wikiRecent,
} from "./infoStore";
import { bumpSnippetsRevision, jumpToSnippet, snippetsRevision } from "../snippets/snippetsStore";
import { preview } from "../store/bridge";
import { openExtensions, openGetMore, spaceEnabled } from "../store/navigation";
import { pluginsRevision } from "../store/plugins";
import { setSidebarOpen, sidebarOpen as sidebarPref } from "../store/prefs";
import { activeStampedEffect, info } from "../store/workspace";
import { dismissToast, showErrorToast, showToast } from "../Toast";
import {
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  LINE_HEIGHT,
  RADIUS,
  ROW,
  SIDEBAR,
  SPACE,
  TYPE,
} from "../tokens";
import { fetchTrainingProgression } from "../training/progressionBridge";
import type { SkillNodeState } from "../training/progressionLogic";
import type { SkillWikiLinkJs, WikiDocJs, WikiNavNodeJs, WikiPackJs, WikiSearchHitJs } from "xcpc-workstation/native";
import { WikiPackManager } from "./WikiPackManager";
import { WikiReader, type WikiLinkedSnippet } from "./WikiReader";
import {
  wikiGetDoc,
  wikiGetNav,
  wikiGetSkillLinksForDoc,
  wikiImportKpackDialog,
  wikiLinkSkill,
  wikiListPacks,
  wikiMountLocalDialog,
  wikiProgress,
  wikiRelocatePackDialog,
  wikiRemovePack,
  wikiResolvePath,
  wikiSearch,
  wikiSyncPack,
  wikiUnlinkSkill,
  type WikiPackDialogResult,
} from "./wikiBridge";
import {
  buildWikiBreadcrumbs,
  closeWikiTab,
  createEmptyWikiTab,
  flattenWikiNav,
  openDocInTabs,
  wikiAncestorKeys,
  wikiNavKey,
  wikiNeighbours,
  type WikiBreadcrumb,
  type WikiNavPage,
  type WikiTab,
} from "./wikiLogic";

const SIDEBAR_WIDTH = SIDEBAR.wide;
/** The reading column keeps at least this width beside a docked sidebar (9c-polish S-2). */
const READING_MIN_WIDTH = 560;

/** Packs sync quietly once per app session, the first time the wiki is shown. */
let backgroundSyncDone = false;

const WIKI_LAST_READ_KEY = "xcpc.wiki.lastRead";

interface WikiLastRead {
  docUid: string;
  scrollY: number;
}

async function loadLastReadWiki(): Promise<WikiLastRead | null> {
  try {
    const raw = await Storage.getItem(WIKI_LAST_READ_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<WikiLastRead>;
    if (typeof parsed.docUid === "string" && parsed.docUid.trim()) {
      return {
        docUid: parsed.docUid,
        scrollY: typeof parsed.scrollY === "number" && Number.isFinite(parsed.scrollY) ? Math.max(0, parsed.scrollY) : 0,
      };
    }
  } catch {
    // Ignore storage errors in headless tests.
  }
  return null;
}

function saveLastReadWiki(docUid: string, scrollY: number): void {
  try {
    Storage.setItem(WIKI_LAST_READ_KEY, JSON.stringify({ docUid, scrollY: Math.max(0, Math.round(scrollY)) }));
  } catch {
    // Ignore storage errors in headless tests.
  }
}

// ── Navigation tree ──────────────────────────────────────────────────────────

function WikiNavTreeNode(props: {
  node: WikiNavNodeJs;
  depth: number;
  index: number;
  activeDocUid: string | null;
  onSelectedRow: (row: ViewRef) => void;
  expandedKeys: () => ReadonlySet<string>;
  onToggleExpand: (key: string) => void;
  onSelectDoc: (node: WikiNavNodeJs, newTab?: boolean) => void;
}) {
  const hasChildren = () => Boolean(props.node.children && props.node.children.length > 0);
  const nodeKey = () => wikiNavKey(props.node, props.depth, props.index);
  const expanded = () => props.expandedKeys().has(nodeKey());
  const isSelected = () => Boolean(props.node.docUid && props.node.docUid === props.activeDocUid);
  let rowRef: ViewRef | null = null;
  let suppressNextPress = false;
  effect(() => {
    if (isSelected() && rowRef) props.onSelectedRow(rowRef);
  });

  function handlePress() {
    if (suppressNextPress) {
      suppressNextPress = false;
      return;
    }
    if (props.node.docUid || props.node.relPath) {
      props.onSelectDoc(props.node, false);
    } else if (hasChildren()) {
      props.onToggleExpand(nodeKey());
    }
  }

  return (
    <View>
      <View
        ref={(r) => {
          rowRef = r;
          if (isSelected()) props.onSelectedRow(r);
        }}
        class={isSelected() ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted/70 ${FOCUS_RING}`}
        style={{
          height: CONTROL.md,
          paddingLeft: SPACE[8] + props.depth * SPACE[12],
          paddingRight: SPACE[8],
          borderRadius: RADIUS.sm,
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[4],
          ...colorTransition(),
        }}
      >
        <If when={hasChildren()} else={<View style={{ width: SPACE[16], flexShrink: 0 }} />}>
          <View
            onPress={() => props.onToggleExpand(nodeKey())}
            style={{ width: SPACE[16], height: SPACE[16], alignItems: "center", justifyContent: "center", flexShrink: 0 }}
          >
            <Icon name={expanded() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
          </View>
        </If>
        <View
          testID={`wiki-toc-node-${nodeKey()}`}
          onPress={handlePress}
          onMouseUp={(e) => {
            if (!(props.node.docUid || props.node.relPath)) return;
            if (e.button === "middle") {
              props.onSelectDoc(props.node, true);
              return;
            }
            if (e.button === "left" && (e.modifiers.control || e.modifiers.platform)) {
              suppressNextPress = true;
              props.onSelectDoc(props.node, true);
            }
          }}
          style={{ flex: 1, minWidth: 0, justifyContent: "center", height: "100%" }}
        >
          <TruncText
            style={{
              fontSize: FONT_SIZE.caption,
              lineHeight: LINE_HEIGHT.caption,
              fontWeight: isSelected() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
            class={isSelected() ? "text-foreground" : "text-secondary-foreground"}
          >
            {props.node.title}
          </TruncText>
        </View>
      </View>
      <If when={hasChildren() && expanded()}>
        <View>
          <Each of={props.node.children!} key={(ch, i) => wikiNavKey(ch, props.depth + 1, i)}>
            {(ch, i) => (
              <WikiNavTreeNode
                node={ch()}
                depth={props.depth + 1}
                index={i()}
                activeDocUid={props.activeDocUid}
                onSelectedRow={props.onSelectedRow}
                expandedKeys={props.expandedKeys}
                onToggleExpand={props.onToggleExpand}
                onSelectDoc={props.onSelectDoc}
              />
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}

// ── Search results ───────────────────────────────────────────────────────────

/** The text with the query's occurrences in semibold (no colored backgrounds). */
function MatchedText(props: { text: string; query: string }): JSX.Element {
  const parts = computed(() => {
    const q = props.query.trim().toLowerCase();
    const text = props.text;
    if (!q) return [{ text, hit: false }];
    const out: { text: string; hit: boolean }[] = [];
    const hay = text.toLowerCase();
    let pos = 0;
    for (;;) {
      const idx = hay.indexOf(q, pos);
      if (idx < 0) break;
      if (idx > pos) out.push({ text: text.slice(pos, idx), hit: false });
      out.push({ text: text.slice(idx, idx + q.length), hit: true });
      pos = idx + q.length;
    }
    if (pos < text.length) out.push({ text: text.slice(pos), hit: false });
    return out;
  });
  return (
    <Each of={parts()} key={(_p, i) => `${i}`}>
      {(p) => (
        <Text style={p().hit ? { fontWeight: FONT_WEIGHT.semibold } : undefined} class={p().hit ? "text-foreground" : undefined}>
          {p().text}
        </Text>
      )}
    </Each>
  );
}

/** The section path of a hit below its title (`Title / A / B` → `A / B`), when it adds anything. */
function hitSectionPath(hit: WikiSearchHitJs): string {
  if (hit.matchKind !== "heading" && hit.matchKind !== "body") return "";
  const path = hit.headingPath.trim();
  const title = hit.title.trim();
  const rest = path.startsWith(`${title} / `) ? path.slice(title.length + 3) : path;
  return rest === title ? "" : rest;
}

function SearchHitRow(props: { hit: WikiSearchHitJs; query: string; showPack: boolean; onOpen: () => void }) {
  const section = () => hitSectionPath(props.hit);
  const excerpt = () => (props.hit.matchKind === "body" ? props.hit.excerpt.trim() : "");
  const more = () => props.hit.moreMatches ?? 0;
  return (
    <View
      testID={`wiki-search-hit-${props.hit.docUid}`}
      onPress={props.onOpen}
      class={`hover:bg-muted/70 ${FOCUS_RING}`}
      style={{ paddingHorizontal: SPACE[8], paddingVertical: SPACE[6], borderRadius: RADIUS.sm, gap: SPACE[2], ...colorTransition() }}
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
        <TruncText
          style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }}
          class="text-foreground"
        >
          {props.hit.title}
        </TruncText>
        <If when={props.showPack}>
          <Text style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
            {props.hit.packName}
          </Text>
        </If>
      </View>
      {/* The section line only when it names a section; its other matches ride along. */}
      <If when={Boolean(section())}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
          <TruncText style={{ ...TYPE.caption, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
            {section()}
          </TruncText>
          <If when={more() > 0}>
            <Text style={{ ...TYPE.caption, flexShrink: 0, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
              {t("info.wiki.moreMatches", { count: more() })}
            </Text>
          </If>
        </View>
      </If>
      <If when={Boolean(excerpt())}>
        <Text style={{ ...TYPE.caption, numberOfLines: 2, textOverflow: "ellipsis" }} class="text-muted-foreground">
          <MatchedText text={excerpt()} query={props.query} />
        </Text>
      </If>
    </View>
  );
}

// ── Empty states ─────────────────────────────────────────────────────────────

function NoPacksState(props: { onBrowseExtensions: () => void; onMount: () => void }) {
  return (
    <EmptyState
      testID="wiki-empty"
      placement="tab"
      icon="bookOpen"
      title={t("info.wiki.empty.title")}
      hint={t("info.wiki.empty.desc")}
      action={
        <Btn
          testID="wiki-empty-browse-extensions"
          variant="primary"
          icon="download"
          label={t("info.wiki.empty.browse")}
          onPress={props.onBrowseExtensions}
        />
      }
      secondary={
        <Btn
          testID="wiki-empty-mount-local"
          variant="outline"
          icon="folderPlus"
          label={t("info.wiki.mountLocal")}
          onPress={props.onMount}
        />
      }
    />
  );
}

function RecentReads(props: { onOpen: (docUid: string) => void }) {
  const docs = computed(() =>
    wikiRecent()
      .map((uid) => wikiGetDoc(uid))
      .filter((d): d is WikiDocJs => Boolean(d)),
  );
  const packName = (packId: string) => wikiListPacks().find((p) => p.packId === packId)?.name ?? "";
  // Top-aligned like every page with content (Phase 9D G-3): the prompt sits where the list starts.
  return (
    <If
      when={docs().length > 0}
      else={
        <View
          testID="wiki-home-prompt"
          style={{
            width: "100%",
            maxWidth: 420,
            alignSelf: "center",
            alignItems: "center",
            justifyContent: "center",
            paddingHorizontal: SPACE[16],
          }}
        >
          <Text style={{ ...TYPE.body, textAlign: "center" }} class="text-muted-foreground">
            {t("info.wiki.selectPrompt")}
          </Text>
        </View>
      }
    >
      <View testID="wiki-recent" style={{ width: "100%", maxWidth: 520, alignSelf: "center", gap: SPACE[8] }}>
        <Text style={TYPE.caption} class="text-muted-foreground">
          {t("info.wiki.recent")}
        </Text>
        <View>
          <Each of={docs()} key={(d) => d.docUid}>
            {(d) => (
              <View
                testID={`wiki-recent-${d().docUid}`}
                onPress={() => props.onOpen(d().docUid)}
                class={`hover:bg-muted/70 ${FOCUS_RING}`}
                style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12], height: ROW.menu, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, ...colorTransition() }}
              >
                <TruncText style={{ ...TYPE.body, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                  {d().title}
                </TruncText>
                <Text style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
                  {packName(d().packId)}
                </Text>
              </View>
            )}
          </Each>
        </View>
      </View>
    </If>
  );
}

// ── The view ─────────────────────────────────────────────────────────────────

export function WikiView(props: { active: boolean }) {
  const packs = signal<WikiPackJs[]>([]);
  const activePackId = signal<string | null>(null);
  const navTree = signal<WikiNavNodeJs[]>([]);
  const expandedKeys = signal<ReadonlySet<string>>(new Set());

  // Layout: the sidebar docks when the reading column keeps its minimum width, else floats.
  const viewWidth = signal(0);
  const docked = computed(() => viewWidth() === 0 || viewWidth() - SIDEBAR_WIDTH >= READING_MIN_WIDTH);
  const floatingOpen = signal(false);
  const sidebarShown = computed(() => (docked() ? sidebarPref("wiki") : floatingOpen()));

  // Search (every pack)
  const searchQuery = signal("");
  const searchHits = signal<WikiSearchHitJs[]>([]);

  // Tabs and the page shown
  const tabs = signal<WikiTab[]>([]);
  const activeTabId = signal<string | null>(null);
  const currentDoc = signal<WikiDocJs | null>(null);
  effect(() => {
    const uid = currentDoc()?.docUid ?? null;
    untracked(() => activeWikiDocUid.set(uid));
  });
  cleanup(() => {
    activeWikiDocUid.set(undefined);
  });
  const docSkillLinks = signal<SkillWikiLinkJs[]>([]);
  /** Bumped to ask the reader to open in-page find. */
  const findRequest = signal(0);
  /** Where each tab's page was left (scroll offset by tab and page). */
  const tabScrollY = new Map<string, number>();
  let searchInput: { focus: () => void } | null = null;

  // Workspace skill proficiency & snippets for bidirectional linkage
  const skillNodeMap = signal<Map<string, SkillNodeState>>(new Map());
  const workspaceSnippets = signal<SnippetSummaryItem[]>([]);

  // The library manager's busy row and brief "just synced" marks
  const busyPackId = signal<string | null>(null);
  const justSynced = signal<ReadonlySet<string>>(new Set());

  let treeScrollBox: ViewRef | null = null;

  const activePack = computed(() => packs().find((p) => p.packId === activePackId()) ?? packs()[0]);
  const docPack = computed(() => packs().find((p) => p.packId === currentDoc()?.packId) ?? activePack());
  const activeTab = computed(() => tabs().find((tb) => tb.id === activeTabId()) ?? null);
  const activeAnchor = computed(() => activeTab()?.anchor ?? null);
  const viewKey = computed(() => `${activeTabId() ?? ""}:${currentDoc()?.docUid ?? ""}`);

  /** Ancestors of the page in the navigation tree (the page itself is the title). */
  const ancestors = computed<WikiBreadcrumb[]>(() => {
    const doc = currentDoc();
    if (!doc) return [];
    return buildWikiBreadcrumbs(navTree(), doc.docUid, doc.relPath).slice(0, -1);
  });

  const navPages = computed(() => flattenWikiNav(navTree()));
  const neighbours = computed(() => {
    const doc = currentDoc();
    return doc ? wikiNeighbours(navPages(), doc.docUid, doc.relPath) : { prev: null, next: null };
  });

  const linkedWorkspaceSnippets = computed<WikiLinkedSnippet[]>(() => {
    const doc = currentDoc();
    if (!doc) return [];
    const allSnips = workspaceSnippets();
    if (allSnips.length === 0) return [];
    const linkedSkillIds = new Set(docSkillLinks().map((l) => l.skillNodeId.toLowerCase()));
    const titleLower = doc.title.toLowerCase();
    return allSnips
      .filter((s) => {
        const slugLower = s.slug.toLowerCase();
        const tagsLower = (s.tags ?? []).map((tg) => tg.toLowerCase());
        if (tagsLower.some((tg) => linkedSkillIds.has(tg))) return true;
        if (titleLower.length >= 2 && s.title.toLowerCase().includes(titleLower)) return true;
        for (const sid of linkedSkillIds) {
          const shortKey = sid.includes(".") ? sid.split(".").pop()! : sid;
          if (shortKey.length >= 3 && (slugLower.includes(shortKey) || tagsLower.includes(shortKey))) {
            return true;
          }
        }
        return false;
      })
      .slice(0, 6)
      .map((s) => ({ slug: s.slug, title: s.title }));
  });

  /** Brings the selected tree row into view, only when it is outside the visible part. */
  function revealTreeRow(row: ViewRef) {
    setTimeout(() => {
      const box = treeScrollBox;
      if (!box) return;
      void Promise.all([row.measure(), box.measure()]).then(([r, b]) => {
        if (!r || !b) return;
        const top = r.pagePosition.y;
        const bottom = top + r.bounds.size.height;
        const viewTop = b.pagePosition.y;
        const viewBottom = viewTop + b.bounds.size.height;
        if (top < viewTop || bottom > viewBottom) row.reveal({ vertical: "center", animated: false });
      });
    }, 0);
  }

  /** Expands the ancestors of the page shown (the user's other collapses stay). */
  function expandToDoc(doc: WikiDocJs) {
    const keys = wikiAncestorKeys(navTree(), doc.docUid, doc.relPath);
    if (keys.length === 0) return;
    const cur = untracked(expandedKeys);
    if (keys.every((k) => cur.has(k))) return;
    const next = new Set(cur);
    for (const k of keys) next.add(k);
    expandedKeys.set(next);
  }

  function loadPacks() {
    const list = wikiListPacks();
    packs.set(list);
    if (list.length === 0) {
      activePackId.set(null);
      navTree.set([]);
      return;
    }
    const cur = untracked(activePackId);
    const targetId = cur && list.some((p) => p.packId === cur) ? cur : list[0].packId;
    if (targetId !== cur || untracked(navTree).length === 0) {
      activePackId.set(targetId);
      loadNavForPack(targetId);
    }
  }

  function loadNavForPack(packId: string) {
    const tree = wikiGetNav(packId);
    navTree.set(tree);
    // The first groups open, so the tree shows pages right away.
    const initialExpanded = new Set(untracked(expandedKeys));
    tree.slice(0, 3).forEach((node, i) => initialExpanded.add(wikiNavKey(node, 0, i)));
    expandedKeys.set(initialExpanded);
  }

  function loadWorkspaceContext(): boolean | Promise<boolean> {
    if (!info().root) return false;
    let ok = true;
    if (spaceEnabled("snippets")) {
      const res = preview.listSnippets();
      workspaceSnippets.set(res.ok ? (res.data?.snippets ?? []) : []);
      if (!res.ok) ok = false;
    }
    if (spaceEnabled("training")) {
      return fetchTrainingProgression()
        .then((res) => {
          if (!res) return false;
          const m = new Map<string, SkillNodeState>();
          for (const n of res.nodes) m.set(n.id, n);
          skillNodeMap.set(m);
          return ok;
        })
        .catch(() => false);
    }
    return ok;
  }

  function loadDocument(docUid: string, opts?: { anchor?: string | null; newTab?: boolean; restoreScrollY?: number }) {
    const doc = wikiGetDoc(docUid);
    if (!doc) return;

    if (doc.packId && doc.packId !== activePackId()) {
      activePackId.set(doc.packId);
      loadNavForPack(doc.packId);
    }

    const tabRes = openDocInTabs(
      tabs(),
      activeTabId(),
      { docUid: doc.docUid, packId: doc.packId, title: doc.title, anchor: opts?.anchor ?? null },
      { newTab: opts?.newTab },
    );
    const nextViewKey = `${tabRes.activeTabId}:${doc.docUid}`;
    if (typeof opts?.restoreScrollY === "number" && opts.restoreScrollY > 0) {
      tabScrollY.set(nextViewKey, opts.restoreScrollY);
    }
    tabs.set(tabRes.tabs);
    activeTabId.set(tabRes.activeTabId);
    currentDoc.set(doc);
    expandToDoc(doc);
    pushWikiRecent(doc.docUid);
    saveLastReadWiki(doc.docUid, tabScrollY.get(nextViewKey) ?? 0);
    if (!docked()) floatingOpen.set(false);

    const links = doc.skillLinks && doc.skillLinks.length > 0 ? doc.skillLinks : wikiGetSkillLinksForDoc(doc.docUid);
    docSkillLinks.set(links);
  }

  function openByPath(packId: string, relPath: string, anchor?: string | null, newTab = false) {
    const resolved = wikiResolvePath(packId, relPath);
    if (resolved?.docUid) loadDocument(resolved.docUid, { anchor, newTab });
  }

  function openPage(page: WikiNavPage) {
    if (page.docUid) loadDocument(page.docUid);
    else if (page.relPath && activePackId()) openByPath(activePackId()!, page.relPath);
  }

  function openAncestor(crumb: WikiBreadcrumb) {
    openPage({ title: crumb.title, docUid: crumb.docUid ?? null, relPath: crumb.relPath ?? null });
  }

  function handleSelectNavNode(node: WikiNavNodeJs, newTab = false) {
    if (node.docUid) loadDocument(node.docUid, { newTab });
    else if (node.relPath && activePackId()) openByPath(activePackId()!, node.relPath, null, newTab);
  }

  function showNoPage() {
    currentDoc.set(null);
    docSkillLinks.set([]);
  }

  function handleNewTab() {
    const created = createEmptyWikiTab(t("info.wiki.untitledTab"), activePackId());
    tabs.set([...tabs(), created]);
    activeTabId.set(created.id);
    showNoPage();
    if (docked()) setSidebarOpen("wiki", true);
    else floatingOpen.set(true);
    setTimeout(() => searchInput?.focus(), 0);
  }

  function handleSwitchTab(tabId: string) {
    if (tabId === activeTabId()) return;
    const target = tabs().find((tb) => tb.id === tabId);
    if (!target) return;
    activeTabId.set(tabId);
    if (target.docUid) loadDocument(target.docUid, { anchor: target.anchor });
    else showNoPage();
  }

  function handleCloseTab(tabId: string) {
    const res = closeWikiTab(tabs(), activeTabId(), tabId);
    tabs.set(res.tabs);
    activeTabId.set(res.activeTabId);
    const nextTab = res.tabs.find((tb) => tb.id === res.activeTabId);
    if (nextTab?.docUid) loadDocument(nextTab.docUid, { anchor: nextTab.anchor });
    else showNoPage();
  }

  // ── Pack actions (with indexing progress in the toast) ──

  function showPackErrorToast(res: WikiPackDialogResult) {
    const fallbackKey =
      res.code === "wiki_no_markdown"
        ? "info.wiki.error.noMarkdown"
        : res.code === "wiki_root_missing"
          ? "info.wiki.manager.missing"
          : "info.wiki.error.generic";
    showErrorToast(res, { fallbackKey });
  }

  /** Runs a pack action, showing "indexing N / M" in the toast while Core reports progress. */
  async function withProgress(run: () => Promise<WikiPackDialogResult>): Promise<WikiPackDialogResult> {
    let shown = false;
    const timer = setInterval(() => {
      const p = wikiProgress();
      if (!p.active || p.total === 0) return;
      shown = true;
      showToast({ tone: "info", text: t("info.wiki.indexing", { done: p.done, total: p.total }), durationMs: 60_000 });
    }, 150);
    try {
      return await run();
    } finally {
      clearInterval(timer);
      if (shown) dismissToast();
    }
  }

  function afterPackChange(pack: WikiPackJs | undefined) {
    loadPacks();
    bumpInfoRevision();
    if (pack) {
      activePackId.set(pack.packId);
      loadNavForPack(pack.packId);
    }
  }

  async function handleMountLocal() {
    const res = await withProgress(() => wikiMountLocalDialog());
    if (!res.ok) {
      if (!res.cancelled) showPackErrorToast(res);
      return;
    }
    afterPackChange(res.pack);
    if (res.pack) showToast({ tone: "success", text: t("info.wiki.mounted", { name: res.pack.name }) });
  }

  async function handleImportKpack() {
    const res = await withProgress(() => wikiImportKpackDialog());
    if (!res.ok) {
      if (!res.cancelled) showPackErrorToast(res);
      return;
    }
    afterPackChange(res.pack);
    if (res.pack) showToast({ tone: "success", text: t("info.wiki.imported", { name: res.pack.name }) });
  }

  async function handleRelocate(pack: WikiPackJs) {
    busyPackId.set(pack.packId);
    try {
      const res = await withProgress(() => wikiRelocatePackDialog(pack.packId));
      if (!res.ok) {
        if (!res.cancelled) showPackErrorToast(res);
        return;
      }
      afterPackChange(res.pack ?? pack);
      markJustSynced(pack.packId);
    } finally {
      busyPackId.set(null);
    }
  }

  function markJustSynced(packId: string) {
    justSynced.set(new Set([...justSynced(), packId]));
    setTimeout(() => {
      const next = new Set(justSynced());
      next.delete(packId);
      justSynced.set(next);
    }, 4000);
  }

  function reloadShownDoc() {
    const cur = untracked(currentDoc);
    if (!cur) return;
    const fresh = wikiGetDoc(cur.docUid);
    if (fresh) currentDoc.set(fresh);
  }

  async function handleSync(pack: WikiPackJs) {
    if (busyPackId()) return;
    busyPackId.set(pack.packId);
    try {
      const res = await withProgress(async () => {
        const r = await wikiSyncPack(pack.packId);
        const out: WikiPackDialogResult = r.ok ? { ok: true } : { ok: false, error: r.error, code: null };
        return out;
      });
      if (!res.ok) {
        showPackErrorToast(res);
        return;
      }
      loadPacks();
      reloadShownDoc();
      markJustSynced(pack.packId);
    } finally {
      busyPackId.set(null);
    }
  }

  function handleRemove(pack: WikiPackJs) {
    const res = wikiRemovePack(pack.packId);
    if (!res.ok) {
      if (res.error) showErrorToast(res, { fallbackKey: "info.wiki.error.generic" });
      return;
    }
    if (currentDoc()?.packId === pack.packId) showNoPage();
    tabs.set(tabs().filter((tb) => tb.packId !== pack.packId));
    if (!tabs().some((tb) => tb.id === activeTabId())) activeTabId.set(tabs()[0]?.id ?? null);
    loadPacks();
    bumpInfoRevision();
    showToast({ tone: "success", text: t("info.wiki.packRemoved", { name: pack.name }) });
  }

  function handleLinkSkill(skillNodeId: string) {
    const doc = currentDoc();
    if (!doc) return;
    const res = wikiLinkSkill(skillNodeId, doc.docUid);
    if (res.ok) {
      docSkillLinks.set(wikiGetSkillLinksForDoc(doc.docUid));
      bumpInfoRevision();
    } else {
      showErrorToast(res, { fallbackKey: "info.wiki.error.generic" });
    }
  }

  function handleUnlinkSkill(skillNodeId: string) {
    const doc = currentDoc();
    if (!doc) return;
    const res = wikiUnlinkSkill(skillNodeId, doc.docUid);
    if (res.ok) {
      docSkillLinks.set(wikiGetSkillLinksForDoc(doc.docUid));
      bumpInfoRevision();
    } else {
      showErrorToast(res, { fallbackKey: "info.wiki.error.generic" });
    }
  }

  // S13: open last-read entry (restoring scroll) or first-time KB home entry on initial visit.
  let initialDocRestored = false;
  function openInitialDocIfNeeded() {
    if (initialDocRestored) return;
    if (untracked(packs).length === 0 || untracked(currentDoc) || untracked(tabs).length > 0) return;
    initialDocRestored = true;
    void loadLastReadWiki().then((saved) => {
      if (untracked(currentDoc) || untracked(tabs).length > 0 || untracked(wikiFocusTarget)) return;
      if (saved && wikiGetDoc(saved.docUid)) {
        loadDocument(saved.docUid, { restoreScrollY: saved.scrollY });
        return;
      }
      const recentUid = untracked(wikiRecent)[0];
      if (recentUid && wikiGetDoc(recentUid)) {
        loadDocument(recentUid);
        return;
      }
      const home = flattenWikiNav(untracked(navTree))[0];
      if (home) openPage(home);
    });
  }

  // Packs and workspace context when the wiki is shown; one quiet background sync per session.
  activeStampedEffect(
    () => props.active,
    () => `${infoRevision()}|${pluginsRevision()}`,
    () => {
      loadPacks();
      if (!untracked(wikiFocusTarget)) openInitialDocIfNeeded();
      if (!backgroundSyncDone && untracked(packs).length > 0) {
        backgroundSyncDone = true;
        void wikiSyncPack(null).then((res) => {
          if (!res.ok) return;
          const parsed = res.reports.reduce((n, r) => n + (r.filesParsed ?? 0), 0);
          loadPacks();
          if (parsed > 0) {
            const pid = untracked(activePackId);
            if (pid) loadNavForPack(pid);
            reloadShownDoc();
          }
        });
      }
    },
  );

  activeStampedEffect(
    () => props.active,
    () => `${info().root}|${snippetsRevision()}|${spaceEnabled("snippets") ? 1 : 0}|${spaceEnabled("training") ? 1 : 0}`,
    () => loadWorkspaceContext(),
  );

  // Search across every pack
  effect(() => {
    const q = searchQuery().trim();
    if (!q) {
      searchHits.set([]);
      return;
    }
    searchHits.set(wikiSearch(q, { limit: 30 }));
  });

  // Cross-space navigation requests (`goInfoWiki(...)`)
  let lastFocusSeq = 0;
  effect(() => {
    const req = wikiFocusTarget();
    if (!props.active || !req || req.seq === lastFocusSeq) return;
    lastFocusSeq = req.seq;
    untracked(() => {
      wikiFocusTarget.set(null);
      if (req.searchQuery) {
        searchQuery.set(req.searchQuery);
        if (docked()) setSidebarOpen("wiki", true);
        else floatingOpen.set(true);
      }
      if (req.docUid) {
        loadDocument(req.docUid, { anchor: req.anchor ?? null });
      } else if (req.packId && req.relPath) {
        openByPath(req.packId, req.relPath, req.anchor ?? null);
      } else if (req.packId) {
        activePackId.set(req.packId);
        loadNavForPack(req.packId);
      } else if (req.pluginId) {
        loadPacks();
        const match = untracked(packs).find((p) => p.pluginId === req.pluginId);
        if (match) {
          activePackId.set(match.packId);
          loadNavForPack(match.packId);
        }
      }
    });
  });

  function toggleSidebar() {
    if (docked()) setSidebarOpen("wiki", !sidebarPref("wiki"));
    else floatingOpen.set(!floatingOpen());
  }

  keymap.bind(
    {
      "mod+t": () => {
        if (!props.active || packs().length === 0) return false;
        handleNewTab();
        return true;
      },
      "mod+w": () => {
        if (!props.active || tabs().length === 0) return false;
        const cur = activeTabId();
        if (cur) handleCloseTab(cur);
        return true;
      },
      "mod+f": () => {
        if (!props.active || !currentDoc()) return false;
        findRequest.set(findRequest() + 1);
        return true;
      },
      "/": () => {
        if (!props.active || !currentDoc()) return false;
        findRequest.set(findRequest() + 1);
        return true;
      },
      "[": () => {
        if (!props.active || !neighbours().prev) return false;
        openPage(neighbours().prev!);
        return true;
      },
      "]": () => {
        if (!props.active || !neighbours().next) return false;
        openPage(neighbours().next!);
        return true;
      },
      escape: () => {
        if (!props.active || docked() || !floatingOpen()) return false;
        floatingOpen.set(false);
        return true;
      },
    },
    { when: "notEditing" },
  );


  const packMenuEntries = computed((): MenuEntry[] =>
    packs().map((p) => ({
      id: p.packId,
      label: p.name,
      icon: p.kind === "local_dir" ? "folder" : "package",
      checked: p.packId === activePack()?.packId,
      note: t("info.wiki.docCount", { count: p.docCount }),
    })),
  );

  function toggleExpand(key: string) {
    const next = new Set(expandedKeys());
    if (next.has(key)) next.delete(key);
    else next.add(key);
    expandedKeys.set(next);
  }

  const showTabs = computed(() => tabs().length >= 2);

  const renderSidebar = () => (
    <View
      testID="wiki-toc-sidebar"
      style={{ flex: 1, flexDirection: "column", minHeight: 0 }}
    >
      {/* Pack switcher */}
      <View class="border-border" style={{ height: ROW.table, paddingHorizontal: SPACE[8], borderBottomWidth: 1, flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
        <View style={{ flex: 1, minWidth: 0 }}>
          <AppMenu
            entries={packMenuEntries()}
            onSelect={(pid) => {
              activePackId.set(pid);
              loadNavForPack(pid);
            }}
            trigger={
              <View
                testID="wiki-pack-selector"
                class={`hover:bg-muted ${FOCUS_RING}`}
                style={{ height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[6], ...colorTransition() }}
              >
                <TruncText
                  style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }}
                  class="text-foreground"
                >
                  {activePack()?.name ?? ""}
                </TruncText>
                <Icon name="chevronDown" size="sm" tone="muted-foreground" />
              </View>
            }
          />
        </View>
        <If when={Boolean(activePack()?.rootMissing)}>
          <IconBtn
            testID="wiki-pack-missing"
            size="sm"
            icon="circleAlert"
            tone="destructive"
            tooltip={tip(t("info.wiki.manager.missing"))}
            onPress={() => wikiManagerOpen.set(true)}
          />
        </If>
      </View>

      {/* Search */}
      <View style={{ padding: SPACE[8], borderBottomWidth: 1 }} class="border-border">
        <SearchInput
          inputRef={(r) => {
            searchInput = r;
          }}
          testID="wiki-search-input"
          value={searchQuery()}
          placeholder={t("info.wiki.searchPlaceholder")}
          onChange={(v) => searchQuery.set(v)}
        />
      </View>

      {/* Search results or the tree */}
      <View
        style={{ flex: 1, minHeight: 0 }}
        ref={(r) => {
          treeScrollBox = r;
        }}
      >
        <Scroll style={{ flex: 1, minHeight: 0 }} contentStyle={{ padding: SPACE[6], gap: SPACE[2] }}>
          <If
            when={searchQuery().trim().length > 0}
            else={
              <Each of={navTree()} key={(n, i) => wikiNavKey(n, 0, i)}>
                {(n, i) => (
                  <WikiNavTreeNode
                    node={n()}
                    depth={0}
                    index={i()}
                    activeDocUid={currentDoc()?.docUid ?? null}
                    onSelectedRow={revealTreeRow}
                    expandedKeys={expandedKeys}
                    onToggleExpand={toggleExpand}
                    onSelectDoc={handleSelectNavNode}
                  />
                )}
              </Each>
            }
          >
            <If
              when={searchHits().length > 0}
              else={<FilterEmpty message={t("info.wiki.searchEmpty")} onClear={() => searchQuery.set("")} clearLabel={t("common.clear")} />}
            >
              <Each of={searchHits()} key={(h) => h.docUid}>
                {(h) => (
                  <SearchHitRow
                    hit={h()}
                    query={searchQuery()}
                    showPack={packs().length > 1}
                    onOpen={() => loadDocument(h().docUid, { anchor: h().sectionId !== "intro" ? h().sectionId : null })}
                  />
                )}
              </Each>
            </If>
          </If>
        </Scroll>
      </View>
    </View>
  );

  return (
    <View
      testID="wiki-view"
      style={{ flex: 1, minHeight: 0, flexDirection: "column" }}
      class="bg-card"
      onLayout={(e) => viewWidth.set(e.bounds.size.width)}
    >
      <If
        when={packs().length > 0}
        else={
          <NoPacksState
            onBrowseExtensions={() => openGetMore("knowledge")}
            onMount={() => void handleMountLocal()}
          />
        }
      >
        {/* Docked beside the reader, or floating over it in a narrow window. */}
        <WithSidebar
          open={sidebarShown()}
          float={!docked()}
          width="wide"
          testID={docked() ? undefined : "wiki-sidebar-floating"}
          sidebar={renderSidebar()}
        >

          {/* Reader column */}
          <View style={{ flex: 1, minWidth: 0, flexDirection: "column", minHeight: 0 }}>
            <View
              testID="wiki-tab-bar"
              class="border-border bg-card"
              style={{ height: ROW.table, paddingLeft: SPACE[12], paddingRight: SPACE[8], borderBottomWidth: 1, flexDirection: "row", alignItems: "center", gap: SPACE[6] }}
            >
              <SidebarToggle
                testID="wiki-sidebar-toggle"
                open={sidebarShown()}
                onToggle={toggleSidebar}
              />
              {/* Tabs only with two or more; the row's height never changes. A plain row, not
                  a horizontal Scroll (a press inside one left wheel scrolling dead, B-4). */}
              <View style={{ flex: 1, minWidth: 0, overflow: "hidden", flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
                <If when={showTabs()}>
                  <Each of={tabs()} key={(tb) => tb.id}>
                    {(tb) => {
                      const isActive = () => tb().id === activeTabId();
                      return (
                        <View
                          testID={`wiki-tab-${tb().id}`}
                          class={isActive() ? `group bg-muted ${FOCUS_RING}` : `group hover:bg-muted/60 ${FOCUS_RING}`}
                          style={{ height: CONTROL.sm, maxWidth: 180, minWidth: 0, flexShrink: 1, paddingLeft: SPACE[8], paddingRight: SPACE[4], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[4], ...colorTransition() }}
                        >
                          <View onPress={() => handleSwitchTab(tb().id)} style={{ flexShrink: 1, minWidth: 0, height: "100%", justifyContent: "center" }}>
                            <Text
                              style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontWeight: isActive() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular, numberOfLines: 1, textOverflow: "ellipsis" }}
                              class={isActive() ? "text-foreground" : "text-secondary-foreground"}
                            >
                              {tb().title}
                            </Text>
                          </View>
                          {/* Close: always on the active tab, on hover for the others (fixed slot). */}
                          <View
                            testID={`wiki-tab-close-${tb().id}`}
                            onPress={() => handleCloseTab(tb().id)}
                            class={isActive() ? "hover:bg-accent" : "opacity-0 group-hover:opacity-100 hover:bg-accent"}
                            style={{ width: SPACE[16], height: SPACE[16], borderRadius: RADIUS.xs, alignItems: "center", justifyContent: "center", flexShrink: 0 }}
                          >
                            <Icon name="x" size="sm" tone="muted-foreground" />
                          </View>
                        </View>
                      );
                    }}
                  </Each>
                  <IconBtn testID="wiki-new-tab-btn" icon="plus" size="sm" tooltip={tip(t("info.wiki.newTab"), "mod+t")} onPress={handleNewTab} />
                </If>
              </View>
              {/* Page-only actions: gone without a page, but their slots stay (no shift). */}
              <View
                testID="wiki-page-actions"
                style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], opacity: currentDoc() ? 1 : 0, pointerEvents: currentDoc() ? "auto" : "none" }}
              >
                <IconBtn
                  testID="wiki-inpage-find-toggle"
                  icon="search"
                  disabled={!currentDoc()}
                  tooltip={tip(t("info.wiki.inPageSearchPlaceholder"), "mod+f")}
                  onPress={() => findRequest.set(findRequest() + 1)}
                />
              </View>
            </View>

            {/* The reader stays mounted; a tab without a page shows the recently read. */}
            <WikiReader
              active={props.active}
              doc={currentDoc()}
              empty={<RecentReads onOpen={(uid) => loadDocument(uid)} />}
              pack={docPack()}
              ancestors={ancestors()}
              skillLinks={docSkillLinks()}
              skillNodes={skillNodeMap()}
              snippets={linkedWorkspaceSnippets()}
              prev={neighbours().prev}
              next={neighbours().next}
              anchor={activeAnchor()}
              viewKey={viewKey()}
              restoreY={tabScrollY.get(viewKey()) ?? 0}
              onScrollY={(y) => {
                tabScrollY.set(untracked(viewKey), y);
                const doc = untracked(currentDoc);
                if (doc) saveLastReadWiki(doc.docUid, y);
              }}
              findRequest={findRequest()}
              onOpenSnippet={(slug) => jumpToSnippet(slug)}
              onLinkSkill={handleLinkSkill}
              onUnlinkSkill={handleUnlinkSkill}
              onOpenAncestor={openAncestor}
              onOpenPage={openPage}
              onOpenWikiLink={(packId, relPath, anchor) => openByPath(packId, relPath, anchor)}
            />
          </View>
        </WithSidebar>
      </If>

      <WikiPackManager
        open={wikiManagerOpen()}
        onClose={() => wikiManagerOpen.set(false)}
        packs={packs()}
        busyPackId={busyPackId()}
        justSynced={justSynced()}
        onGetMore={() => openGetMore("knowledge")}
        onManageInExtensions={() => openExtensions("knowledge")}
        onMount={() => void handleMountLocal()}
        onImport={() => void handleImportKpack()}
        onSync={(p) => void handleSync(p)}
        onRelocate={(p) => void handleRelocate(p)}
        onRemove={handleRemove}
      />
    </View>
  );
}

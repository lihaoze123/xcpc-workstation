// The wiki's reading pane (docs/specs/info/9c-polish.md S-1..S-4, P-3, P-13):
// - the document Core built (`WikiDoc.render`: `TextView` blocks in H2/H3 sections), one
//   `TextView` per section so anchors, search hits and in-page find can scroll to a section
// - formulas, code (highlighted, hover actions), footnotes, alerts and disclosures are
//   `TextView`'s own; tabbed blocks, local images and blocked external images are ours
// - header: ancestors, title, linked skills (and the snippets entry); then the body, the
//   reader's note, the attribution footer and previous / next
// - in-page find floats over the top-right corner (no layout shift)

import {
  computed,
  effect,
  Image,
  keymap,
  openUrl,
  Scroll,
  signal,
  Text,
  untracked,
  View,
  type InputRef,
  type JSX,
  type ScrollRef,
  type ViewRef,
} from "nsh";
import {
  Input,
  TextView,
  type TextViewBlock,
  type TextViewClasses,
  type TextViewCodeAction,
  type TextViewCustomNode,
  type TextViewImage,
  type TextViewInline,
  type TextViewLinkPressEvent,
  type TextViewStyles,
  type TextViewTable,
} from "nsh/base";
import { resolveLocalized, t } from "../i18n";
import { Icon } from "../Icon";
import { FOCUS_RING, IconBtn, tip, TruncText } from "../kit";
import { AppMenu } from "../Menu";
import { notesEnabled } from "../notes/notesStore";
import { jumpToSkillNode } from "../training/trainingRouteStore";
import { withAlpha } from "../oklch";
import {
  isSafeExternalUrl,
  openSafeExternalUrl,
  READER_TEXT_CLASSES,
  READER_TEXT_STYLES,
  useActiveTextViewScheme,
} from "../markdown";
import { MONO, popoverShadow, token } from "../theme";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import type { SkillNodeState } from "../training/progressionLogic";
import type { SkillWikiLinkJs, TaslAttributionJs, WikiDocJs, WikiPackJs } from "xcpc-workstation/native";
import { wikiReadAsset } from "./wikiBridge";
import { NotesEntry } from "../notes/NotesEntry";
import {
  assetPayloadToDataUri,
  highlightWikiSections,
  parseAssetUri,
  parseWikiUri,
  sectionOfMatch,
  type WikiBreadcrumb,
  type WikiNavPage,
} from "./wikiLogic";

/** A workspace snippet linked to the page shown. */
export interface WikiLinkedSnippet {
  slug: string;
  title: string;
}

/** The reading column's width cap (wiki.md §2: a centered column). */
export const READER_MAX_WIDTH = 740;


function openExternalSafe(url: string | null | undefined) {
  openSafeExternalUrl(url);
}

// ── Local images (`xcpc-asset://`) ───────────────────────────────────────────

interface LocalAsset {
  uri: string;
  width: number;
  height: number;
}

const assetCache = new Map<string, LocalAsset | null>();

function decodeBase64Prefix(b64: string, maxChars: number): string {
  try {
    return atob(b64.slice(0, maxChars));
  } catch {
    return "";
  }
}

/** The natural size of a PNG / SVG data URI (null when unknown). */
export function naturalSize(uri: string): { width: number; height: number } | null {
  const comma = uri.indexOf(",");
  const header = comma > 0 ? uri.slice(0, comma) : "";
  const mime = header.match(/^data:([^;,]+)/i)?.[1]?.toLowerCase() ?? "";
  const data = /;base64$/i.test(header) && comma > 0 ? uri.slice(comma + 1) : "";
  if (!data) return null;
  if (mime === "image/svg+xml") {
    const head = decodeBase64Prefix(data, 2048);
    const w = head.match(/\bwidth\s*=\s*["'](\d+(?:\.\d+)?)(?:px)?["']/i);
    const h = head.match(/\bheight\s*=\s*["'](\d+(?:\.\d+)?)(?:px)?["']/i);
    if (w && h) return { width: Number(w[1]), height: Number(h[1]) };
    const vb = head.match(/\bviewBox\s*=\s*["'][^"']*?\s+(\d+(?:\.\d+)?)\s+(\d+(?:\.\d+)?)\s*["']/i);
    if (vb) return { width: Number(vb[1]), height: Number(vb[2]) };
    return null;
  }
  if (mime === "image/png") {
    const bin = decodeBase64Prefix(data, 40);
    if (bin.length < 24) return null;
    const read = (o: number) =>
      ((bin.charCodeAt(o) << 24) | (bin.charCodeAt(o + 1) << 16) | (bin.charCodeAt(o + 2) << 8) | bin.charCodeAt(o + 3)) >>> 0;
    const width = read(16);
    const height = read(20);
    if (width > 0 && height > 0 && width < 20000 && height < 20000) return { width, height };
  }
  return null;
}

function loadLocalAsset(packId: string, relPath: string): LocalAsset | null {
  const key = `${packId}/${relPath}`;
  if (assetCache.has(key)) return assetCache.get(key) ?? null;
  const uri = assetPayloadToDataUri(wikiReadAsset(packId, relPath));
  if (!uri) {
    assetCache.set(key, null);
    return null;
  }
  const size = naturalSize(uri) ?? { width: READER_MAX_WIDTH, height: Math.round(READER_MAX_WIDTH / 2) };
  const scale = Math.min(1, READER_MAX_WIDTH / size.width);
  const asset = { uri, width: Math.round(size.width * scale), height: Math.round(size.height * scale) };
  assetCache.set(key, asset);
  return asset;
}

/** An image the reader does not load (remote, or missing offline): a card that opens it. */
export function MissingImage(props: { label: string; url?: string | null }) {
  const canOpen = () => Boolean(props.url && isSafeExternalUrl(props.url));
  return (
    <View
      testID="wiki-blocked-image"
      class="border border-border"
      style={{
        alignSelf: "flex-start",
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        height: CONTROL.lg,
        paddingHorizontal: SPACE[12],
        borderRadius: RADIUS.sm,
      }}
    >
      <Icon name="image" size="sm" tone="muted-foreground" />
      <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
        {props.label ? `${t("info.wiki.imageNotLoaded")}  ${props.label}` : t("info.wiki.imageNotLoaded")}
      </Text>
      <If when={canOpen()}>
        <Text
          onPress={() => openExternalSafe(props.url)}
          style={{ ...TYPE.caption, numberOfLines: 1 }}
          class={`text-ring hover:underline ${FOCUS_RING}`}
        >
          {t("info.action.openInBrowser")}
        </Text>
      </If>
    </View>
  );
}

function renderWikiImage(image: TextViewImage): JSX.Element {
  const asset = parseAssetUri(image.src);
  const loaded = asset ? loadLocalAsset(asset.packId, asset.relPath) : null;
  if (!loaded) return <MissingImage label={image.alt ?? ""} />;
  return (
    <Image
      src={loaded.uri}
      style={{ width: loaded.width, height: loaded.height, maxWidth: "100%", objectFit: "contain", borderRadius: RADIUS.sm }}
    />
  );
}

/** The name of an untitled admonition's kind (one of the five alert families). */
function kindLabel(kind: string): string {
  switch (kind) {
    case "tip":
      return t("info.wiki.kind.tip");
    case "important":
      return t("info.wiki.kind.important");
    case "warning":
      return t("info.wiki.kind.warning");
    case "caution":
      return t("info.wiki.kind.caution");
    default:
      return t("info.wiki.kind.note");
  }
}

// ── Tabbed blocks (`=== "Label"`) ────────────────────────────────────────────

/** The label chosen in tab groups of the page shown: groups with a tab of that label follow it. */
const chosenTabLabel = signal<string | null>(null);

function WikiTabs(props: { node: TextViewCustomNode; renderBody: (blocks: TextViewBlock[]) => JSX.Element }) {
  const tabs = () =>
    (props.node.children ?? []).filter(
      (c): c is Extract<TextViewBlock, { type: "custom" }> => c.type === "custom" && c.name === "tab",
    );
  const local = signal(0);
  const active = computed(() => {
    const list = tabs();
    const label = chosenTabLabel();
    const byLabel = label ? list.findIndex((tb) => tb.attributes?.label === label) : -1;
    return byLabel >= 0 ? byLabel : Math.min(local(), Math.max(0, list.length - 1));
  });
  return (
    <View testID="wiki-tabs" style={{ gap: SPACE[12] }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[16] }}>
        <Each of={tabs()} key={(tb, i) => `${i}:${tb.attributes?.label ?? ""}`}>
          {(tb, i) => {
            const isActive = () => i() === active();
            return (
              <View
                onPress={() => {
                  local.set(i());
                  chosenTabLabel.set(tb().attributes?.label ?? null);
                }}
                class={FOCUS_RING}
                style={{
                  height: CONTROL.md,
                  justifyContent: "center",
                  borderBottomWidth: 2,
                  borderColor: isActive() ? token("foreground") : "transparent",
                  ...colorTransition(),
                }}
              >
                <Text
                  style={{ ...TYPE.body, fontWeight: isActive() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular, numberOfLines: 1 }}
                  class={isActive() ? "text-foreground" : "text-secondary-foreground hover:text-foreground"}
                >
                  {tb().attributes?.label ?? ""}
                </Text>
              </View>
            );
          }}
        </Each>
      </View>
      {props.renderBody(tabs()[active()]?.children ?? [])}
    </View>
  );
}

// ── Header pieces ────────────────────────────────────────────────────────────

function SnippetsEntry(props: { snippets: WikiLinkedSnippet[]; onOpenSnippet: (slug: string) => void }) {
  const trigger = (
    <View
      testID="wiki-doc-snippets"
      onPress={props.snippets.length === 1 ? () => props.onOpenSnippet(props.snippets[0].slug) : undefined}
      class={`group ${FOCUS_RING}`}
      style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], height: CONTROL.sm }}
    >
      <Icon name="code" size="sm" tone="secondary-foreground" />
      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-secondary-foreground group-hover:text-foreground">
        {t("info.wiki.snippetsEntry")}
      </Text>
      <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
        {String(props.snippets.length)}
      </Text>
    </View>
  );
  return (
    <If when={props.snippets.length > 1} else={trigger}>
      <AppMenu
        entries={props.snippets.map((sn) => ({ id: sn.slug, label: sn.title || sn.slug, icon: "code" }))}
        onSelect={props.onOpenSnippet}
        trigger={trigger}
      />
    </If>
  );
}

function SkillLinksRow(props: {
  docUid: string;
  links: SkillWikiLinkJs[];
  nodes: Map<string, SkillNodeState>;
  snippets: WikiLinkedSnippet[];
  onOpenSnippet: (slug: string) => void;
  onLinkSkill?: (skillNodeId: string) => void;
  onUnlinkSkill?: (skillNodeId: string) => void;
}) {
  const picking = signal(false);
  const query = signal("");
  let inputRef: InputRef | null = null;

  const linkedIds = computed(() => new Set(props.links.map((l) => l.skillNodeId)));
  const candidates = computed(() => {
    const q = query().trim().toLowerCase();
    const linked = linkedIds();
    const out: SkillNodeState[] = [];
    for (const node of props.nodes.values()) {
      if (linked.has(node.id)) continue;
      if (!q) {
        out.push(node);
      } else {
        const name = (resolveLocalized(node.name) || "").toLowerCase();
        if (name.includes(q) || node.id.toLowerCase().includes(q) || (node.domain ?? "").toLowerCase().includes(q)) {
          out.push(node);
        }
      }
      if (out.length >= 8) break;
    }
    return out;
  });

  function openPicker() {
    query.set("");
    picking.set(true);
    setTimeout(() => inputRef?.focus(), 0);
  }

  function closePicker() {
    picking.set(false);
    query.set("");
  }

  return (
    <View style={{ gap: SPACE[8] }}>
      <View testID="wiki-doc-meta" style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", columnGap: SPACE[16], rowGap: SPACE[6] }}>
        <Each of={props.links} key={(lk) => lk.skillNodeId}>
          {(lk) => {
            const node = () => props.nodes.get(lk().skillNodeId);
            const name = () => (node() ? resolveLocalized(node()!.name) || lk().skillNodeId : lk().skillNodeId);
            const proficiency = () => Math.round(node()?.proficiency ?? 0);
            const isUser = () => lk().origin === "user";
            return (
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], height: CONTROL.sm }}>
                <View
                  testID={`wiki-skill-badge-${lk().skillNodeId}`}
                  onPress={() => jumpToSkillNode(lk().skillNodeId, node()?.domain)}
                  class={`group ${FOCUS_RING}`}
                  style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], height: CONTROL.sm }}
                >
                  <Icon name="activity" size="sm" tone="secondary-foreground" />
                  <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-secondary-foreground group-hover:text-foreground">
                    {name()}
                  </Text>
                  <If when={proficiency() > 0}>
                    <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                      {`${proficiency()}%`}
                    </Text>
                  </If>
                </View>
                <If when={isUser() && Boolean(props.onUnlinkSkill)}>
                  <IconBtn
                    testID={`wiki-skill-unlink-${lk().skillNodeId}`}
                    size="sm"
                    icon="x"
                    tone="muted-foreground"
                    tooltip={tip(t("info.wiki.skillUnlink"))}
                    onPress={() => props.onUnlinkSkill?.(lk().skillNodeId)}
                  />
                </If>
              </View>
            );
          }}
        </Each>
        <If when={props.snippets.length > 0}>
          <SnippetsEntry snippets={props.snippets} onOpenSnippet={props.onOpenSnippet} />
        </If>
        <NotesEntry testID="wiki-notes-entry" link={`wikis:${props.docUid}`} compact />
        <If when={props.nodes.size > 0 && Boolean(props.onLinkSkill)}>
          <View
            testID="wiki-skill-link-add"
            onPress={() => (picking() ? closePicker() : openPicker())}
            class={`group ${FOCUS_RING}`}
            style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], height: CONTROL.sm }}
          >
            <Icon name="plus" size="sm" tone="muted-foreground" />
            <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground group-hover:text-foreground">
              {t("info.wiki.skillLinkAdd")}
            </Text>
          </View>
        </If>
      </View>

      <If when={picking()}>
        <View
          testID="wiki-skill-picker"
          class="bg-popover border-border"
          style={{
            borderWidth: 1,
            borderRadius: RADIUS.md,
            padding: SPACE[8],
            gap: SPACE[6],
            maxWidth: 360,
          }}
        >
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
            <View style={{ flex: 1, minWidth: 0 }}>
              <Input
                ref={(r) => {
                  inputRef = r;
                }}
                testID="wiki-skill-picker-input"
                value={query()}
                onChange={(e) => query.set(e.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape") closePicker();
                  else if (e.key === "Enter") {
                    const first = candidates()[0];
                    if (first) {
                      props.onLinkSkill?.(first.id);
                      closePicker();
                    }
                  }
                }}
                placeholder={t("info.wiki.skillLinkPlaceholder")}
                class="bg-transparent text-foreground"
                style={{ fontSize: FONT_SIZE.caption, height: CONTROL.sm }}
              />
            </View>
            <IconBtn size="sm" icon="x" tone="muted-foreground" tooltip={tip(t("common.close"))} onPress={closePicker} />
          </View>
          <If
            when={candidates().length > 0}
            else={
              <Text style={{ ...TYPE.caption, paddingHorizontal: SPACE[6], paddingVertical: SPACE[4] }} class="text-muted-foreground">
                {t("info.wiki.skillLinkEmpty")}
              </Text>
            }
          >
            <View style={{ gap: SPACE[2] }}>
              <Each of={candidates()} key={(n) => n.id}>
                {(n) => (
                  <View
                    testID={`wiki-skill-pick-${n().id}`}
                    onPress={() => {
                      props.onLinkSkill?.(n().id);
                      closePicker();
                    }}
                    class={`hover:bg-accent ${FOCUS_RING}`}
                    style={{
                      flexDirection: "row",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: SPACE[8],
                      height: CONTROL.sm,
                      paddingHorizontal: SPACE[8],
                      borderRadius: RADIUS.sm,
                    }}
                  >
                    <Text style={{ ...TYPE.caption, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                      {resolveLocalized(n().name) || n().id}
                    </Text>
                    <Text style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
                      {n().id}
                    </Text>
                  </View>
                )}
              </Each>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

// ── Attribution & previous / next ────────────────────────────────────────────

function WikiFooter(props: { doc: WikiDocJs; pack: WikiPackJs | undefined }) {
  const attr = computed<TaslAttributionJs | null>(() => props.doc.attribution ?? props.pack?.attribution ?? null);
  const license = computed(() => props.doc.license || props.pack?.license || "CC BY-SA 4.0");
  const upstreamUrl = computed(() => props.doc.upstreamUrl || props.pack?.upstreamRepo || attr()?.source || null);
  const licenseUrl = computed(() => attr()?.licenseUrl ?? null);
  const credits = computed(() => {
    const out: string[] = [];
    if (attr()?.author) out.push(attr()!.author);
    if (attr()?.title) out.push(attr()!.title);
    return out;
  });
  return (
    <View testID="wiki-tasl-footer" class="border-border" style={{ borderTopWidth: 1, paddingTop: SPACE[12], gap: SPACE[4] }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", columnGap: SPACE[16], rowGap: SPACE[4] }}>
        <Text
          onPress={licenseUrl() && isSafeExternalUrl(licenseUrl()) ? () => openExternalSafe(licenseUrl()) : undefined}
          style={TYPE.caption}
          class={licenseUrl() ? "text-secondary-foreground hover:text-foreground" : "text-secondary-foreground"}
        >
          {license()}
        </Text>
        <Each of={credits()} key={(c, i) => `${i}:${c}`}>
          {(c) => (
            <Text style={TYPE.caption} class="text-muted-foreground">
              {c()}
            </Text>
          )}
        </Each>
        <If when={Boolean(upstreamUrl() && isSafeExternalUrl(upstreamUrl()))}>
          <Text onPress={() => openExternalSafe(upstreamUrl())} style={TYPE.caption} class={`text-ring hover:underline ${FOCUS_RING}`}>
            {attr()?.sataNotice ? t("info.wiki.footer.starUpstream") : t("info.wiki.footer.openUpstream")}
          </Text>
        </If>
      </View>
      <If when={Boolean(attr()?.sataNotice)}>
        <Text style={TYPE.caption} class="text-muted-foreground">
          {attr()!.sataNotice!}
        </Text>
      </If>
      <Each of={attr()?.extraCredits ?? []} key={(_c, i) => `ec-${i}`}>
        {(c) => (
          <Text style={TYPE.caption} class="text-muted-foreground">
            {c()}
          </Text>
        )}
      </Each>
    </View>
  );
}

function NeighbourLink(props: { page: WikiNavPage | null; label: string; align: "left" | "right"; onOpen: (p: WikiNavPage) => void; testID: string }) {
  return (
    <View style={{ flex: 1, minWidth: 0, alignItems: props.align === "left" ? "flex-start" : "flex-end" }}>
      <If when={Boolean(props.page)}>
        <View
          testID={props.testID}
          onPress={() => props.onOpen(props.page!)}
          class={`group ${FOCUS_RING}`}
          style={{ gap: SPACE[2], maxWidth: "100%", alignItems: props.align === "left" ? "flex-start" : "flex-end" }}
        >
          <Text style={TYPE.caption} class="text-muted-foreground">
            {props.label}
          </Text>
          <TruncText style={{ ...TYPE.body, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground group-hover:text-foreground">
            {props.page!.title}
          </TruncText>
        </View>
      </If>
    </View>
  );
}

// ── The reader ───────────────────────────────────────────────────────────────

/** Room above a section: each section is its own `TextView`, whose first heading keeps none. */
function sectionGap(index: number, level: number): number {
  if (index === 0) return 0;
  return level <= 2 ? SPACE[24] : SPACE[16];
}

export interface WikiReaderProps {
  /** Whether the reader is currently visible (gates `<TextView>` KaTeX mount & theme remounts, B38). */
  active?: boolean;
  /** The page shown; `null` for a tab without one (the reader stays mounted: see below). */
  doc: WikiDocJs | null;
  /** Shown in place of a page when `doc` is null. */
  empty: JSX.Element;
  pack: WikiPackJs | undefined;
  /** Ancestors in the navigation tree (the page itself excluded). */
  ancestors: WikiBreadcrumb[];
  skillLinks: SkillWikiLinkJs[];
  skillNodes: Map<string, SkillNodeState>;
  /** Workspace snippets linked to the page (the header's library entry, shown when any). */
  snippets: WikiLinkedSnippet[];
  prev: WikiNavPage | null;
  next: WikiNavPage | null;
  /** The section to show first (`null`: the top). Changes to it scroll there. */
  anchor: string | null;
  /** What is being read (tab and page): a change of it shows `anchor`, else `restoreY`. */
  viewKey: string;
  /** Where the tab was left (its scroll offset), restored when coming back to it. */
  restoreY: number;
  /** Reports the scroll offset as the reader scrolls, for `restoreY`. */
  onScrollY: (y: number) => void;
  /** Bumped by the view to open in-page find (Cmd+F). */
  findRequest: number;
  onOpenSnippet: (slug: string) => void;
  onLinkSkill?: (skillNodeId: string) => void;
  onUnlinkSkill?: (skillNodeId: string) => void;
  onOpenAncestor: (crumb: WikiBreadcrumb) => void;
  onOpenPage: (page: WikiNavPage) => void;
  onOpenWikiLink: (packId: string, relPath: string, anchor: string | null) => void;
}

export function WikiReader(props: WikiReaderProps) {
  let scrollRef: ScrollRef | null = null;
  let footnotesRef: ViewRef | null = null;
  let findInputRef: InputRef | null = null;
  const sectionRefs = new Map<string, ViewRef>();

  const findOpen = signal(false);
  const findQuery = signal("");
  const findIndex = signal(0);

  const findColors = computed(() => {
    const amber = token("chart-4");
    return { match: withAlpha(amber, 0.25), current: withAlpha(amber, 0.6) };
  });

  const { hasActivated, scheme: activeScheme } = useActiveTextViewScheme(() => props.active ?? true);
  const sections = computed(() => props.doc?.render?.sections ?? []);
  const found = computed(() => highlightWikiSections(sections(), findQuery(), findIndex(), findColors()));
  const footnotes = computed(() => props.doc?.render?.footnotes ?? []);

  // Sections settle over a few frames (formulas, code, images measure late), so a jump keeps
  // its target for a moment and lands again whenever a section's layout changes.
  let pendingAnchor: string | null = null;
  let pendingUntil = 0;
  let relandScheduled = false;

  function revealNow(anchor: string) {
    const ref = sectionRefs.get(anchor);
    if (ref) ref.reveal({ vertical: "start", animated: false });
  }

  function scrollToSection(anchor: string | null) {
    if (!anchor || anchor === "intro" || !sectionRefs.has(anchor)) {
      pendingAnchor = null;
      scrollRef?.scrollTo({ y: 0, animated: false });
      return;
    }
    pendingAnchor = anchor;
    pendingUntil = Date.now() + 600;
    revealNow(anchor);
  }

  function onSectionLayout() {
    if (!pendingAnchor || relandScheduled) return;
    if (Date.now() > pendingUntil) {
      pendingAnchor = null;
      return;
    }
    relandScheduled = true;
    requestAnimationFrame(() => {
      relandScheduled = false;
      if (pendingAnchor) revealNow(pendingAnchor);
    });
  }

  // A new page or tab starts at its anchor, else where the tab was left (the top for a page
  // opened anew); a new anchor in the same page scrolls there.
  let lastView = "";
  let lastAnchor: string | null = null;
  effect(() => {
    const view = props.viewKey;
    const anchor = props.anchor;
    if (view === lastView && anchor === lastAnchor) return;
    const sameView = view === lastView;
    lastView = view;
    lastAnchor = anchor;
    const restoreY = untracked(() => props.restoreY);
    untracked(() => {
      findIndex.set(0);
      if (!sameView) chosenTabLabel.set(null);
    });
    setTimeout(() => {
      if (anchor || sameView) scrollToSection(anchor);
      else scrollRef?.scrollTo({ y: restoreY, animated: false });
    }, 0);
  });

  function openFind() {
    findOpen.set(true);
    setTimeout(() => findInputRef?.focus(), 0);
  }
  function closeFind() {
    findOpen.set(false);
    findQuery.set("");
    findIndex.set(0);
  }

  let lastFindRequest = props.findRequest;
  effect(() => {
    const req = props.findRequest;
    if (req === lastFindRequest) return;
    lastFindRequest = req;
    untracked(openFind);
  });

  function stepFind(delta: number) {
    const total = found().total;
    if (total === 0) return;
    const next = (findIndex() + delta + total) % total;
    findIndex.set(next);
    const sectionIdx = sectionOfMatch(found().sections, next);
    const anchor = sections()[sectionIdx]?.anchor;
    if (anchor) setTimeout(() => scrollToSection(anchor), 0);
  }

  // A new query starts at its first match.
  effect(() => {
    void findQuery();
    untracked(() => {
      findIndex.set(0);
      if (found().total > 0) {
        const anchor = sections()[sectionOfMatch(found().sections, 0)]?.anchor;
        if (anchor) setTimeout(() => scrollToSection(anchor), 0);
      }
    });
  });

  keymap.bind(
    {
      escape: () => {
        if (!findOpen()) return false;
        closeFind();
        return true;
      },
    },
    {},
  );

  function handleLink(e: TextViewLinkPressEvent) {
    const url = e.url;
    if (url.startsWith("#footnote-")) {
      footnotesRef?.reveal({ vertical: "center", animated: false });
      return;
    }
    if (url.startsWith("#")) {
      scrollToSection(decodeURIComponent(url.slice(1)));
      return;
    }
    const wiki = parseWikiUri(url);
    if (wiki) {
      if (wiki.packId === props.doc?.packId && wiki.relPath === props.doc?.relPath) {
        scrollToSection(wiki.anchor ?? null);
      } else {
        props.onOpenWikiLink(wiki.packId, wiki.relPath, wiki.anchor ?? null);
      }
      return;
    }
    openExternalSafe(url);
  }

  const codeActions: TextViewCodeAction[] = [{ id: "copy", label: t("info.feed.copyCode") }];

  const textClasses = READER_TEXT_CLASSES;
  const textStyles = READER_TEXT_STYLES;

  function makeTableCellStyles(isHeader: boolean, align: "left" | "center" | "right"): TextViewStyles {
    const base = {
      fontSize: FONT_SIZE.caption,
      lineHeight: LINE_HEIGHT.caption,
      fontWeight: isHeader ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
      textAlign: align,
    } as const;
    return {
      ...textStyles,
      root: { ...base, width: "100%", minWidth: 0 },
      paragraph: { textAlign: align },
    };
  }

  /** Strips the `\color{#rrggbb}{...}` wrapper added by `inkWikiFormulas` before width estimation (B34). */
  function stripMathInkWrapper(tex: string): string {
    const m = tex.match(/^\\color\{[^}]*\}\{(.*)\}$/s);
    return m ? m[1] : tex;
  }

  /** Trims stray leading/trailing `<br>` breaks in table cells so empty trailing lines never inflate row height. */
  function trimCellBreaks(inlines: readonly TextViewInline[]): TextViewInline[] {
    let start = 0;
    let end = inlines.length;
    while (start < end && inlines[start]?.type === "break") start++;
    while (end > start && inlines[end - 1]?.type === "break") end--;
    return start === 0 && end === inlines.length ? (inlines as TextViewInline[]) : inlines.slice(start, end);
  }

  function estimateInlineWidth(inlines: readonly TextViewInline[]): number {
    let maxLine = 0;
    let w = 0;
    for (const node of inlines) {
      switch (node.type) {
        case "break":
          if (w > maxLine) maxLine = w;
          w = 0;
          break;
        case "text":
          for (const ch of node.text) {
            w += ch.charCodeAt(0) > 0x7f ? 12.5 : 7;
          }
          break;
        case "code":
          w += node.code.length * 7.5 + 10;
          break;
        case "math": {
          // Estimate visual width of rendered inline TeX without `\color{#...}{...}` ink wrapper.
          const raw = stripMathInkWrapper(node.tex)
            .replace(/\\[a-zA-Z]+/g, "xx")
            .replace(/[{}~]/g, "");
          w += Math.max(20, raw.length * 6.8 + 8);
          break;
        }
        case "strong":
        case "emphasis":
        case "strikethrough":
        case "superscript":
        case "subscript":
        case "highlight":
        case "textStyle":
        case "link":
          w += estimateInlineWidth(node.content);
          break;
        default:
          w += 16;
          break;
      }
    }
    return Math.max(maxLine, w);
  }

  /** Flexbox table renderer (B15 / B34): avoids CSS Grid mis-measuring row height for cells with inline KaTeX math. */
  function WikiTable(p: { table: TextViewTable }): JSX.Element {
    const colCount = () => {
      const headCols = p.table.head.reduce((acc, c) => acc + (c.colspan ?? 1), 0);
      const bodyCols = (p.table.rows ?? []).reduce(
        (max, r) => Math.max(max, r.reduce((acc, c) => acc + (c.colspan ?? 1), 0)),
        0,
      );
      return Math.max(1, headCols, bodyCols);
    };
    const colWidths = computed(() => {
      const n = colCount();
      const minCol = 52;
      const widths = Array.from({ length: n }, () => minCol);
      const allRows = [...(p.table.head.length > 0 ? [p.table.head] : []), ...(p.table.rows ?? [])];
      for (const row of allRows) {
        let col = 0;
        for (const cell of row) {
          const span = Math.max(1, cell.colspan ?? 1);
          if (span === 1 && col < n) {
            const est = Math.min(300, Math.max(minCol, Math.ceil(estimateInlineWidth(cell.content) + SPACE[20])));
            if (est > widths[col]) widths[col] = est;
          }
          col += span;
        }
      }
      return widths;
    });
    const totalW = () => colWidths().reduce((a, b) => a + b, 0);
    // Keep typical reference tables (<= 5 columns, moderately wide) fitted inside the reading column
    // so prose columns wrap visibly instead of pushing tall trailing columns off-screen (B34).
    const fitsContainer = () => totalW() <= READER_MAX_WIDTH || (colCount() <= 5 && totalW() <= READER_MAX_WIDTH * 1.35);

    const renderRow = (cells: { content: TextViewInline[]; colspan?: number }[], isHeader: boolean, isLast: boolean, rowIdx: number) => {
      const n = colCount();
      const ws = colWidths();
      const fits = fitsContainer();
      const padded: { content: TextViewInline[]; colspan: number; startCol: number }[] = [];
      let col = 0;
      for (const cell of cells) {
        if (col >= n) break;
        const span = Math.min(Math.max(1, cell.colspan ?? 1), n - col);
        padded.push({ content: trimCellBreaks(cell.content), colspan: span, startCol: col });
        col += span;
      }
      while (col < n) {
        padded.push({ content: [], colspan: 1, startCol: col });
        col += 1;
      }
      return (
        <View
          testID={isHeader ? "wiki-table-head" : `wiki-table-row-${rowIdx}`}
          class={`${isHeader ? "bg-muted/50" : ""} ${isLast ? "" : "border-b border-border"}`}
          style={{ flexDirection: "row", alignItems: "stretch" }}
        >
          {padded.map((cell, idx) => {
            const spanW = ws.slice(cell.startCol, cell.startCol + cell.colspan).reduce((a, b) => a + b, 0);
            const rawAlign = p.table.align?.[cell.startCol];
            const align: "left" | "center" | "right" = rawAlign === "center" || rawAlign === "right" ? rawAlign : "left";
            const lastCell = idx === padded.length - 1;
            return (
              <View
                testID={isHeader ? `wiki-head-cell-${idx}` : `wiki-cell-${rowIdx}-${idx}`}
                class={lastCell ? undefined : "border-r border-border"}
                style={{
                  ...(fits ? { flex: spanW, flexBasis: 0, minWidth: 48 } : { width: spanW, flexShrink: 0 }),
                  paddingHorizontal: SPACE[8],
                  paddingVertical: SPACE[6],
                  justifyContent: "center",
                  alignItems: "stretch",
                }}
              >
                {cell.content.length > 0 ? (
                  <TextView
                    document={{ blocks: [{ type: "paragraph", content: cell.content }] }}
                    selectable
                    classes={textClasses}
                    styles={makeTableCellStyles(isHeader, align)}
                    onLinkPress={handleLink}
                    renderImage={renderWikiImage}
                    renderCustom={(node) => {
                      if (node.name === "blockedImage") {
                        return <MissingImage label={node.attributes?.label ?? ""} url={node.attributes?.url ?? null} />;
                      }
                      return <View />;
                    }}
                  />
                ) : null}
              </View>
            );
          })}
        </View>
      );
    };

    const bodyRows = () => p.table.rows ?? [];
    const hasHead = () => p.table.head.length > 0;

    return (
      <Scroll horizontal testID="wiki-flex-table" style={{ width: "100%" }}>
        <View
          class="border border-border"
          style={{
            borderRadius: RADIUS.sm,
            overflow: "hidden",
            ...(fitsContainer() ? { width: "100%", minWidth: "100%" } : { width: totalW() }),
          }}
        >
          {hasHead() ? renderRow(p.table.head, true, bodyRows().length === 0, -1) : null}
          {bodyRows().map((r, i) => renderRow(r, false, i === bodyRows().length - 1, i))}
        </View>
      </Scroll>
    );
  }

  function renderTextView(blocks: TextViewBlock[]): JSX.Element {
    return (
      <TextView
        document={{ blocks }}
        selectable
        classes={textClasses}
        styles={textStyles}
        onLinkPress={handleLink}
        codeBlockActions={codeActions}
        renderCodeBlockAction={() => <Icon name="copy" size="sm" tone="secondary-foreground" />}
        renderImage={renderWikiImage}
        renderCustom={(node) => {
          if (node.name === "tabs") return <WikiTabs node={node} renderBody={renderBlocks} />;
          if (node.name === "kindLabel") return <Text class="text-foreground">{kindLabel(node.attributes?.kind ?? "note")}</Text>;
          if (node.name === "blockedImage") {
            return <MissingImage label={node.attributes?.label ?? ""} url={node.attributes?.url ?? null} />;
          }
          return <View />;
        }}
      />
    );
  }

  function renderBlocks(blocks: TextViewBlock[]): JSX.Element {
    if (!blocks.some((b) => b.type === "table")) {
      return renderTextView(blocks);
    }
    const parts: JSX.Element[] = [];
    let chunk: TextViewBlock[] = [];
    for (const block of blocks) {
      if (block.type === "table") {
        if (chunk.length > 0) {
          parts.push(renderTextView(chunk));
          chunk = [];
        }
        parts.push(<WikiTable table={block} />);
      } else {
        chunk.push(block);
      }
    }
    if (chunk.length > 0) parts.push(renderTextView(chunk));
    return <View style={{ gap: SPACE[12] }}>{parts}</View>;
  }

  return (
    <View testID="wiki-reader" style={{ flex: 1, minHeight: 0 }}>
      <Scroll
        ref={(r) => {
          scrollRef = r;
        }}
        testID="wiki-reader-scroll"
        scrollEventThrottle={100}
        onScroll={(e) => {
          if (props.doc) props.onScrollY(e.offset.y);
        }}
        style={{ flex: 1, minHeight: 0 }}
        contentStyle={{
          paddingHorizontal: SPACE[32],
          paddingTop: SPACE[24],
          paddingBottom: SPACE[48],
          alignItems: "center",
          flexGrow: 1,
        }}
      >
        {/* The scroll view is never torn down between pages or tabs: a `Scroll` mounted again in
            its place stops taking wheel input (B-4), so a tab without a page shows its empty
            state inside it. */}
        <If when={Boolean(props.doc)} else={<View style={{ flex: 1, alignSelf: "stretch", justifyContent: "center", alignItems: "center" }}>{props.empty}</View>}>
        <View style={{ width: "100%", maxWidth: READER_MAX_WIDTH, gap: SPACE[24] }}>
          {/* Header */}
          <View style={{ gap: SPACE[8] }}>
            <If when={props.ancestors.length > 0}>
              <View testID="wiki-breadcrumbs" style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[4] }}>
                <Each of={props.ancestors} key={(bc, i) => `${i}:${bc.title}`}>
                  {(bc, idx) => (
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
                      <If when={idx() > 0}>
                        <Icon name="chevronRight" size="sm" tone="muted-foreground" />
                      </If>
                      <Text
                        onPress={bc().docUid || bc().relPath ? () => props.onOpenAncestor(bc()) : undefined}
                        style={TYPE.caption}
                        class={bc().docUid || bc().relPath ? "text-muted-foreground hover:text-foreground" : "text-muted-foreground"}
                      >
                        {bc().title}
                      </Text>
                    </View>
                  )}
                </Each>
              </View>
            </If>
            <Text
              testID="wiki-doc-title"
              style={{ fontSize: FONT_SIZE.display, lineHeight: LINE_HEIGHT.display, fontWeight: FONT_WEIGHT.semibold }}
              class="text-foreground"
            >
              {props.doc!.title}
            </Text>
            <If when={props.skillLinks.length > 0 || props.snippets.length > 0 || (props.skillNodes.size > 0 && Boolean(props.onLinkSkill)) || notesEnabled()}>
              <SkillLinksRow
                docUid={props.doc!.docUid}
                links={props.skillLinks}
                nodes={props.skillNodes}
                snippets={props.snippets}
                onOpenSnippet={props.onOpenSnippet}
                onLinkSkill={props.onLinkSkill}
                onUnlinkSkill={props.onUnlinkSkill}
              />
            </If>
          </View>

          {/* Body: one TextView per section (visibility-gated + scheme-keyed for GTK4 KaTeX, B38) */}
          <If when={hasActivated()}>
            <View testID="wiki-reader-body">
              <Each of={found().sections} key={(_s, i) => `${activeScheme()}:${props.doc!.docUid}:${sections()[i]?.anchor ?? i}`}>
                {(sec, i) => (
                  <View
                    ref={(r) => {
                      const anchor = sections()[i()]?.anchor;
                      if (anchor) sectionRefs.set(anchor, r);
                    }}
                    testID={`wiki-section-${sections()[i()]?.anchor ?? i()}`}
                    onLayout={onSectionLayout}
                    style={{ marginTop: sectionGap(i(), sections()[i()]?.level ?? 1) }}
                  >
                    {renderBlocks(sec().blocks)}
                  </View>
                )}
              </Each>
              <If when={footnotes().length > 0}>
                <View
                  ref={(r) => {
                    footnotesRef = r;
                  }}
                  testID="wiki-footnotes"
                  class="border-border"
                  style={{ marginTop: SPACE[24], paddingTop: SPACE[12], borderTopWidth: 1 }}
                >
                  <Each of={[activeScheme()]} key={(k) => k}>
                    {() => (
                      <TextView
                        document={{ blocks: [], footnotes: footnotes() as never }}
                        selectable
                        classes={textClasses}
                        styles={textStyles}
                        onLinkPress={handleLink}
                      />
                    )}
                  </Each>
                </View>
              </If>
            </View>
          </If>

          <WikiFooter doc={props.doc!} pack={props.pack} />

          <If when={Boolean(props.prev || props.next)}>
            <View testID="wiki-neighbours" style={{ flexDirection: "row", gap: SPACE[24] }}>
              <NeighbourLink testID="wiki-prev" page={props.prev} label={t("info.wiki.prev")} align="left" onOpen={props.onOpenPage} />
              <NeighbourLink testID="wiki-next" page={props.next} label={t("info.wiki.next")} align="right" onOpen={props.onOpenPage} />
            </View>
          </If>
        </View>
        </If>
      </Scroll>

      {/* In-page find: floats over the reader, never shifts the page. */}
      <If when={findOpen() && Boolean(props.doc)}>
        <View
          testID="wiki-inpage-find-bar"
          class="bg-popover border border-border"
          captureKeys={["enter", "shift+enter"]}
          onKeyDown={(e) => {
            if (e.key === "Enter") stepFind(e.modifiers.shift ? -1 : 1);
          }}
          style={{
            position: "absolute",
            top: SPACE[8],
            right: SPACE[16],
            width: 300,
            height: CONTROL.lg + SPACE[8],
            paddingLeft: SPACE[12],
            paddingRight: SPACE[4],
            borderRadius: RADIUS.md,
            flexDirection: "row",
            alignItems: "center",
            gap: SPACE[4],
            boxShadow: popoverShadow(),
          }}
        >
          <Icon name="search" size="sm" tone="muted-foreground" />
          <Input
            ref={(r) => {
              findInputRef = r;
            }}
            testID="wiki-inpage-find-input"
            value={findQuery()}
            placeholder={t("info.wiki.inPageSearchPlaceholder")}
            onChange={(e) => findQuery.set(e.value)}
            class="flex-1 bg-transparent text-foreground placeholder:text-muted-foreground"
            style={{ fontSize: FONT_SIZE.body, height: CONTROL.sm, marginLeft: SPACE[4] }}
          />
          {/* Fixed-width counter slot: typing never moves the buttons. */}
          <View style={{ width: 56, alignItems: "flex-end" }}>
            <If when={findQuery().trim().length > 0}>
              <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
                {found().total > 0
                  ? t("info.wiki.inPageMatches", { current: findIndex() + 1, total: found().total })
                  : t("info.wiki.inPageNoMatch")}
              </Text>
            </If>
          </View>
          <IconBtn icon="chevronUp" size="sm" disabled={found().total === 0} tooltip={tip(t("info.wiki.findPrev"), "shift+enter")} onPress={() => stepFind(-1)} />
          <IconBtn icon="chevronDown" size="sm" disabled={found().total === 0} tooltip={tip(t("info.wiki.findNext"), "enter")} onPress={() => stepFind(1)} />
          <IconBtn testID="wiki-inpage-find-close" icon="x" size="sm" tooltip={tip(t("common.close"), "escape")} onPress={closeFind} />
        </View>
      </If>
    </View>
  );
}

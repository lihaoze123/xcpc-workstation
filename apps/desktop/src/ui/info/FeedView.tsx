// Dynamic Feed View for Info Hub (`docs/specs/info/hub.md` §8.2).
// Shared inset list-detail panel (1px border-border divider, no nested cards):
// - Left: compact filter row (FTS5 search, source filter, all/unread/starred, mark-all-read)
//   and high-density scan rows (6pt brand dot, max-2-line title, source + tabular-nums time, star).
// - Right: fixed reader header (spacing-separated metadata, read/star/open-in-browser) +
//   max-width 720px body rendered by Core (`feed_render`) into a `TextView`: formulas, code,
//   tables and footnotes are its own; images stay placeholder cards (zero remote fetches).
// - Keyboard shortcuts: j/k/Up/Down, m, s, o, r.

import { batch, Clipboard, computed, effect, keymap, List, openUrl, Scroll, signal, Text, View, type ScrollRef } from "nsh";
import { TextView } from "nsh/base";
import { Menu as DesktopMenu } from "nsh/desktop";
import { locale, resolveLocalized, t } from "../i18n";
import { Icon } from "../Icon";
import {
  Btn,
  Chevron,
  createTransientFlag,
  FOCUS_RING,
  IconBtn,
  SearchInput,
  Segmented,
  tip,
  TruncText,
} from "../kit";
import { EmptyState, FilterEmpty, SectionEmpty } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { bumpInfoRevision, infoRevision, infoSourceManagerOpen } from "./infoStore";
import { preview } from "../store/bridge";
import { activeStampedEffect } from "../store/workspace";
import { showErrorToast, showToast } from "../Toast";
import {
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  GUTTER,
  LINE_HEIGHT,
  opacityTransition,
  RADIUS,
  SIDEBAR,
  SPACE,
  TYPE,
} from "../tokens";
import { requestSiteIcons, SiteIcon } from "./SiteIcon";
import type { FeedRenderDocJs, InfoItemJs, InfoItemSummaryJs, InfoSourceJs } from "xcpc-workstation/native";
import {
  extractUrlHost,
  formatAbsoluteDateTime,
  formatRelativeTime,
  hasEnabledFeedSources,
  isFeedSourceKind,
  isSafeExternalUrl,
  siteOriginKey,
  type FeedStatusFilter,
} from "./infoLogic";
import { READER_TEXT_CLASSES, READER_TEXT_STYLES, stripEmptyInlineCode, useActiveTextViewScheme } from "../markdown";
import { MissingImage } from "./WikiReader";

function openExternalSafe(url: string) {
  if (!isSafeExternalUrl(url)) return;
  void openUrl(url).catch(() => {});
}

/** The article's body: one `TextView`, never refetched images (Core `feed_render`). */
export function FeedReaderBody(props: { render: FeedRenderDocJs; fallbackUrl: string; active?: boolean }) {
  const { hasActivated, scheme: activeScheme } = useActiveTextViewScheme(() => props.active ?? true);
  const blocks = computed(() =>
    stripEmptyInlineCode(props.render.blocks as Parameters<typeof stripEmptyInlineCode>[0]),
  );
  const footnotes = computed(() =>
    (props.render.footnotes ?? []).map((f) => ({
      ...f,
      children: stripEmptyInlineCode(f.children as Parameters<typeof stripEmptyInlineCode>[0]),
    })),
  );
  return (
    <If
      when={blocks().length > 0}
      else={
        <View testID="info-reader-no-content" style={{ gap: SPACE[12], alignItems: "flex-start" }}>
          <Text style={TYPE.body} class="text-secondary-foreground">
            {t("info.feed.noContent")}
          </Text>
          {isSafeExternalUrl(props.fallbackUrl) && (
            <Btn
              size="sm"
              variant="outline"
              icon="externalLink"
              label={t("info.action.openInBrowser")}
              onPress={() => openExternalSafe(props.fallbackUrl)}
            />
          )}
        </View>
      }
    >
      <If when={hasActivated()}>
        <View testID="info-reader-body">
          <Each of={[activeScheme()]} key={(k) => k}>
            {() => (
              <TextView
                document={{ blocks: blocks(), footnotes: footnotes() }}
                selectable
                classes={READER_TEXT_CLASSES}
                styles={READER_TEXT_STYLES}
                onLinkPress={(e) => {
                  // Articles have no in-page anchors worth a jump; web links open in the browser.
                  if (!e.url.startsWith("#")) openExternalSafe(e.url);
                }}
                codeBlockActions={[{ id: "copy", label: t("info.feed.copyCode") }]}
                renderCodeBlockAction={() => <Icon name="copy" size="sm" tone="secondary-foreground" />}
                renderCustom={(node) =>
                  node.name === "blockedImage" ? (
                    <MissingImage label={node.attributes?.label ?? ""} url={node.attributes?.url ?? null} />
                  ) : (
                    <View />
                  )
                }
              />
            )}
          </Each>
        </View>
      </If>
    </If>
  );
}

export function FeedView(props: {
  active: boolean;
  sources: InfoSourceJs[];
  onOpenSourceManager: () => void;
  onBrowsePacks: () => void;
  onRefresh: () => void;
}) {
  const query = signal("");
  const sourceFilter = signal<string>("__all__");
  const statusFilter = signal<FeedStatusFilter>("all");
  const items = signal<InfoItemSummaryJs[]>([]);
  const selectedId = signal<string | undefined>(undefined);
  /** The article shown and its body: both change together, once the next one is rendered. */
  const selectedDetail = signal<InfoItemJs | undefined>(undefined);
  const selectedRender = signal<FeedRenderDocJs>({ blocks: [], footnotes: [] });
  let renderSeq = 0;
  let readerScroll: ScrollRef | null = null;
  const markAllFeedback = createTransientFlag(1600);

  const feedSources = computed(() => props.sources.filter((s) => s.enabled && isFeedSourceKind(s.kind)));
  /** A row's icon is its source's own (a news aggregator's, not each linked site's; 9A N-6). */
  const sourceById = computed(() => new Map(props.sources.map((s) => [s.id, s])));
  const sourceIconKey = (sourceId: string) => siteOriginKey(sourceById().get(sourceId)?.url);
  const sourceSeed = (sourceId: string, label: string) => extractUrlHost(sourceById().get(sourceId)?.url ?? "") || label;
  /** Filtered to one source: rows stop repeating its name. */
  const singleSource = computed(() => sourceFilter() !== "__all__");
  const hasEnabled = computed(() => hasEnabledFeedSources(props.sources));

  function clearSelection() {
    renderSeq++;
    selectedId.set(undefined);
    selectedDetail.set(undefined);
  }

  /**
   * Loads and renders an article off the UI thread; the reader keeps the one it shows until
   * this one is ready (j/k never flash an empty pane), and a later request supersedes it.
   */
  function showItem(id: string) {
    const seq = ++renderSeq;
    void preview
      .infoRenderItemAsync(id)
      .then((res) => {
        if (seq !== renderSeq) return;
        const { item, render } = res;
        if (!res.ok || !item || !render) return;
        const sameArticle = selectedDetail()?.id === item.id;
        batch(() => {
          selectedDetail.set(item);
          selectedRender.set(render);
        });
        if (!sameArticle) readerScroll?.scrollTo({ y: 0, animated: false });
      })
      .catch(() => {});
  }

  function loadItems(): boolean {
    if (!hasEnabled()) {
      items.set([]);
      clearSelection();
      return true;
    }
    const srcId = sourceFilter() === "__all__" ? null : sourceFilter();
    const unreadOnly = statusFilter() === "unread";
    const starredOnly = statusFilter() === "starred";
    const q = query().trim() || null;
    const res = preview.infoListItems(srcId, unreadOnly, starredOnly, q, 200, 0);
    const list = res.ok ? res.items : [];
    items.set(list);
    requestSiteIcons([...new Set(list.map((it) => it.sourceId))].map(sourceIconKey));
    const curId = selectedId();
    if (curId && list.some((it) => it.id === curId)) {
      showItem(curId);
    } else if (list.length > 0) {
      // Q5: auto-select first article on enter so reading pane is never blank.
      selectedId.set(list[0]!.id);
      showItem(list[0]!.id);
    } else {
      clearSelection();
    }
    return res.ok;
  }

  function selectItem(item: InfoItemSummaryJs) {
    selectedId.set(item.id);
    if (!item.isRead) {
      const res = preview.infoMarkItemRead(item.id, true);
      if (res.ok) {
        items.set(items().map((it) => (it.id === item.id ? { ...it, isRead: true } : it)));
      }
    }
    showItem(item.id);
  }

  /** The article j/k landed on (its list row): m/s/o act on it even before it is shown. */
  const currentItem = () => items().find((it) => it.id === selectedId()) ?? selectedDetail();

  function toggleRead(item: InfoItemSummaryJs) {
    const next = !item.isRead;
    const res = preview.infoMarkItemRead(item.id, next);
    if (!res.ok) {
      showErrorToast(res, { context: t("info.feed.markRead") });
      return;
    }
    items.set(items().map((it) => (it.id === item.id ? { ...it, isRead: next } : it)));
    const cur = selectedDetail();
    if (cur && cur.id === item.id) {
      selectedDetail.set({ ...cur, isRead: next });
    }
    if (statusFilter() === "unread" && next) {
      loadItems();
    }
  }

  function toggleStar(item: InfoItemSummaryJs) {
    const next = !item.isStarred;
    const res = preview.infoSetItemStar(item.id, next);
    if (!res.ok) {
      showErrorToast(res, { context: t("info.feed.star") });
      return;
    }
    items.set(items().map((it) => (it.id === item.id ? { ...it, isStarred: next } : it)));
    const cur = selectedDetail();
    if (cur && cur.id === item.id) {
      selectedDetail.set({ ...cur, isStarred: next });
    }
    if (statusFilter() === "starred" && !next) {
      loadItems();
    }
  }

  function handleMarkAllRead() {
    const srcId = sourceFilter() === "__all__" ? null : sourceFilter();
    const res = preview.infoMarkAllRead(srcId);
    if (!res.ok) {
      showErrorToast(res, { context: t("info.feed.markAllRead") });
      return;
    }
    markAllFeedback.trigger();
    bumpInfoRevision();
  }

  activeStampedEffect(
    () => props.active,
    () =>
      `${infoRevision()}|${props.sources.length}|${hasEnabled() ? 1 : 0}|${sourceFilter()}|${statusFilter()}|${query()}`,
    () => loadItems(),
  );

  // Reset source filter if the filtered source was removed/disabled.
  effect(() => {
    const cur = sourceFilter();
    if (cur !== "__all__" && !feedSources().some((s) => s.id === cur)) {
      sourceFilter.set("__all__");
    }
  });

  function stepSelection(delta: number) {
    const list = items();
    if (list.length === 0) return;
    const curIdx = list.findIndex((it) => it.id === selectedId());
    const nextIdx = curIdx < 0 ? 0 : Math.max(0, Math.min(list.length - 1, curIdx + delta));
    if (list[nextIdx]) selectItem(list[nextIdx]);
  }

  const canHandleKeys = () => props.active && !infoSourceManagerOpen() && hasEnabled();

  keymap.bind(
    {
      j: () => {
        if (canHandleKeys()) stepSelection(1);
      },
      down: () => {
        if (canHandleKeys()) stepSelection(1);
      },
      k: () => {
        if (canHandleKeys()) stepSelection(-1);
      },
      up: () => {
        if (canHandleKeys()) stepSelection(-1);
      },
      m: () => {
        if (!canHandleKeys()) return;
        const cur = currentItem();
        if (cur) toggleRead(cur);
      },
      s: () => {
        if (!canHandleKeys()) return;
        const cur = currentItem();
        if (cur) toggleStar(cur);
      },
      o: () => {
        if (!canHandleKeys()) return;
        const cur = currentItem();
        if (cur) openExternalSafe(cur.url);
      },
      r: () => {
        if (canHandleKeys()) props.onRefresh();
      },
    },
    { when: "notEditing" },
  );

  const sourceMenuEntries = computed<MenuEntry[]>(() => [
    { id: "__all__", label: t("info.feed.allSources"), checked: sourceFilter() === "__all__" },
    ...feedSources().map((s): MenuEntry => ({ id: s.id, label: resolveLocalized(s.name, locale()), checked: sourceFilter() === s.id })),
  ]);

  const currentSourceLabel = computed(() => {
    const cur = sourceFilter();
    if (cur === "__all__") return t("info.feed.allSources");
    const src = feedSources().find((s) => s.id === cur);
    return src ? resolveLocalized(src.name, locale()) : t("info.feed.allSources");
  });

  const hasFilterActive = () => query().trim().length > 0 || sourceFilter() !== "__all__" || statusFilter() !== "all";

  return (
    <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }} testID="info-feed-view">
      <If
        when={hasEnabled()}
        else={
          <EmptyState
            testID="info-feed-empty"
            placement="tab"
            icon="rss"
            title={t("info.feed.emptyNoSources.title")}
            hint={t("info.feed.emptyNoSources.desc")}
            action={
              <Btn
                testID="info-feed-empty-cta"
                variant="primary"
                icon="plus"
                label={t("info.feed.emptyNoSources.cta")}
                onPress={props.onOpenSourceManager}
              />
            }
            secondary={
              <Btn
                testID="info-feed-empty-browse"
                variant="outline"
                icon="download"
                label={t("info.feed.emptyNoSources.browse")}
                onPress={props.onBrowsePacks}
              />
            }
          />
        }
      >
        <View style={{ flex: 1, minHeight: 0, flexDirection: "row" }}>
          {/* Left list column */}
          <View
            testID="info-feed-list-pane"
            class="border-border"
            style={{
              width: SIDEBAR.list,
              flexShrink: 0,
              borderRightWidth: 1,
              flexDirection: "column",
              minHeight: 0,
            }}
          >
            {/* Compact filter row */}
            <View
              style={{
                padding: SPACE[8],
                paddingBottom: SPACE[4],
                gap: SPACE[8],
                flexShrink: 0,
              }}
            >
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <SearchInput
                  testID="info-feed-search"
                  value={query()}
                  placeholder={t("info.feed.searchPlaceholder")}
                  onChange={(v) => query.set(v)}
                  style={{ flex: 1, minWidth: 0 }}
                />

                <AppMenu
                  entries={sourceMenuEntries()}
                  onSelect={(id) => sourceFilter.set(id)}
                  minWidth={180}
                  trigger={
                    <View
                      testID="info-feed-source-filter"
                      class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                      style={{
                        height: CONTROL.md,
                        maxWidth: 120,
                        paddingLeft: SPACE[8],
                        paddingRight: SPACE[6],
                        borderRadius: RADIUS.sm,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[4],
                        ...colorTransition(),
                      }}
                    >
                      <TruncText
                        style={{
                          fontSize: FONT_SIZE.caption,
                          lineHeight: LINE_HEIGHT.caption,
                          flexShrink: 1,
                          numberOfLines: 1,
                          textOverflow: "ellipsis",
                        }}
                        class="text-secondary-foreground"
                      >
                        {currentSourceLabel()}
                      </TruncText>
                      <Chevron size="sm" tone="muted-foreground" />
                    </View>
                  }
                />
              </View>

              <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
                <Segmented
                  size="sm"
                  autoWidth
                  items={[
                    { value: "all" as const, label: t("info.feed.filter.all"), testID: "info-feed-filter-all" },
                    { value: "unread" as const, label: t("info.feed.filter.unread"), testID: "info-feed-filter-unread" },
                    { value: "starred" as const, label: t("info.feed.filter.starred"), testID: "info-feed-filter-starred" },
                  ]}
                  value={statusFilter()}
                  onChange={(v) => statusFilter.set(v)}
                />
                <IconBtn
                  testID="info-feed-mark-all-read"
                  icon={markAllFeedback.active() ? "check" : "checkCheck"}
                  tone={markAllFeedback.active() ? "primary" : "secondary-foreground"}
                  tooltip={tip(
                    markAllFeedback.active() ? t("info.feed.markedAllRead") : t("info.feed.markAllRead"),
                  )}
                  onPress={handleMarkAllRead}
                />
              </View>
            </View>

            {/* High-density item list */}
            <If
              when={items().length > 0}
              else={
                <If when={hasFilterActive()} else={<SectionEmpty message={t("info.feed.emptyItems")} style={{ flex: 1 }} />}>
                  <FilterEmpty
                    message={t("info.feed.emptyFiltered")}
                    onClear={() => {
                      query.set("");
                      sourceFilter.set("__all__");
                      statusFilter.set("all");
                    }}
                  />
                </If>
              }
            >
              <List
                each={items()}
                keyExtractor={(it) => it.id}
                style={{ flex: 1, minHeight: 0 }}
                contentStyle={{ paddingTop: SPACE[6], paddingBottom: SPACE[6] }}
              >
                {(it) => {
                    const row = () => it();
                    const isSelected = () => selectedId() === row().id;
                    // No publish date, no time: the fetch time would read 「3 分钟前」 on every row.
                    const ts = () => (row().publishedAt ? formatRelativeTime(row().publishedAt, locale()) : "");
                    const sourceLabel = () => resolveLocalized(row().sourceName, locale()) || row().sourceId;
                    const hovered = signal(false);
                    return (
                      <View
                        testID={`info-feed-row-${row().id}`}
                        onPress={() => selectItem(row())}
                        onContextMenu={(e) => {
                          const cur = row();
                          void DesktopMenu.popup(
                            [
                              {
                                label: cur.isRead ? t("info.feed.markUnread") : t("info.feed.markRead"),
                                onSelect: () => toggleRead(cur),
                              },
                              {
                                label: cur.isStarred ? t("info.feed.unstar") : t("info.feed.star"),
                                onSelect: () => toggleStar(cur),
                              },
                              { type: "separator" },
                              {
                                label: t("info.action.openInBrowser"),
                                disabled: !cur.url,
                                onSelect: () => openExternalSafe(cur.url),
                              },
                              {
                                label: t("info.feed.copyLink"),
                                disabled: !cur.url,
                                onSelect: () => {
                                  if (cur.url) void Clipboard.writeText(cur.url);
                                },
                              },
                            ],
                            e.pagePosition,
                          );
                        }}
                        onMouseEnter={() => hovered.set(true)}
                        onMouseLeave={() => hovered.set(false)}
                        class={isSelected() ? `bg-muted ${FOCUS_RING}` : `hover:bg-muted/60 active:bg-accent/50 ${FOCUS_RING}`}
                        style={{
                          marginHorizontal: SPACE[8],
                          paddingHorizontal: SPACE[8],
                          paddingVertical: SPACE[8],
                          borderRadius: RADIUS.sm,
                          gap: SPACE[4],
                          ...colorTransition(),
                        }}
                      >
                        <Text
                          testID={`info-feed-title-${row().id}`}
                          style={{
                            fontSize: FONT_SIZE.body,
                            lineHeight: LINE_HEIGHT.body,
                            fontWeight: row().isRead ? FONT_WEIGHT.regular : FONT_WEIGHT.semibold,
                            numberOfLines: 2,
                            textOverflow: "ellipsis",
                          }}
                          class={row().isRead ? "text-secondary-foreground" : "text-foreground"}
                        >
                          {row().title}
                        </Text>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], height: CONTROL.sm }}>
                          <If when={!singleSource()}>
                            <>
                              <SiteIcon size={14} title={sourceLabel()} seed={sourceSeed(row().sourceId, sourceLabel())} iconKey={sourceIconKey(row().sourceId)} fallbackIcon="rss" />
                              <TruncText style={{ ...TYPE.caption, flexShrink: 1, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
                                {sourceLabel()}
                              </TruncText>
                            </>
                          </If>
                          {ts() ? (
                            <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0 }} class="text-secondary-foreground">
                              {ts()}
                            </Text>
                          ) : null}
                          <View style={{ flex: 1 }} />
                          <View style={{ opacity: row().isStarred || hovered() || isSelected() ? 1 : 0, ...opacityTransition("base") }}>
                            <IconBtn
                              testID={`info-feed-star-${row().id}`}
                              size="sm"
                              icon="star"
                              tone={row().isStarred ? "chart-4" : "muted-foreground"}
                              tooltip={tip(row().isStarred ? t("info.feed.unstar") : t("info.feed.star"))}
                              onPress={() => toggleStar(row())}
                            />
                          </View>
                        </View>
                      </View>
                    );
                  }}
              </List>
            </If>
          </View>

          {/* Right reader pane */}
          <View style={{ flex: 1, minWidth: 0, flexDirection: "column" }} testID="info-feed-reader-pane">
            <If
              when={selectedDetail()}
              else={
                <View style={{ flex: 1 }} />
              }
            >
              {(detail) => {
                const item = () => detail();
                const absTime = () => (item().publishedAt ? formatAbsoluteDateTime(item().publishedAt) : "");
                return (
                  <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
                    {/* Fixed reader header */}
                    <View
                      class="border-border"
                      style={{
                        paddingHorizontal: GUTTER,
                        paddingVertical: SPACE[16],
                        borderBottomWidth: 1,
                        gap: SPACE[8],
                        flexShrink: 0,
                      }}
                    >
                      <View style={{ flexDirection: "row", alignItems: "flex-start", justifyContent: "space-between", gap: SPACE[16] }}>
                        <Text
                          testID="info-reader-title"
                          style={[TYPE.title, { flex: 1 }]}
                          class="text-foreground"
                        >
                          {item().title}
                        </Text>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>
                          <IconBtn
                            testID="info-reader-toggle-read"
                            icon={item().isRead ? "mail" : "mailOpen"}
                            tone="secondary-foreground"
                            tooltip={tip(item().isRead ? t("info.feed.markUnread") : t("info.feed.markRead"), "m")}
                            onPress={() => toggleRead(item())}
                          />
                          <IconBtn
                            testID="info-reader-toggle-star"
                            icon="star"
                            tone={item().isStarred ? "chart-4" : "secondary-foreground"}
                            tooltip={tip(item().isStarred ? t("info.feed.unstar") : t("info.feed.star"), "s")}
                            onPress={() => toggleStar(item())}
                          />
                          <Btn
                            testID="info-reader-open-browser"
                            size="sm"
                            variant="outline"
                            icon="externalLink"
                            label={t("info.action.openInBrowser")}
                            tooltip={tip(t("info.action.openInBrowser"), "o")}
                            onPress={() => openExternalSafe(item().url)}
                          />
                        </View>
                      </View>

                      {/* Spacing-separated metadata (no dot/pipe dividers) */}
                      <View style={{ flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: SPACE[16] }}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                          <SiteIcon
                            size={16}
                            title={resolveLocalized(item().sourceName, locale()) || item().sourceId}
                            seed={sourceSeed(item().sourceId, resolveLocalized(item().sourceName, locale()) || item().sourceId)}
                            iconKey={sourceIconKey(item().sourceId)}
                            fallbackIcon="rss"
                          />
                          <Text style={TYPE.caption} class="text-secondary-foreground">
                            {resolveLocalized(item().sourceName, locale()) || item().sourceId}
                          </Text>
                        </View>
                        {item().author ? (
                          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                            {item().author}
                          </Text>
                        ) : null}
                        {absTime() ? (
                          <Text
                            style={{
                              fontSize: FONT_SIZE.caption,
                              lineHeight: LINE_HEIGHT.caption,
                              fontVariant: ["tabular-nums"],
                            }}
                            class="text-secondary-foreground"
                          >
                            {absTime()}
                          </Text>
                        ) : null}
                      </View>
                      {item().tags.length > 0 ? (
                        <View testID="info-reader-tags" style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                          <Each of={item().tags} key={(tag) => tag}>
                            {(tag) => (
                              <View
                                class="bg-muted"
                                style={{
                                  paddingHorizontal: SPACE[6],
                                  paddingVertical: SPACE[2],
                                  borderRadius: RADIUS.xs,
                                }}
                              >
                                <Text
                                  style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro }}
                                  class="text-secondary-foreground"
                                >
                                  {tag()}
                                </Text>
                              </View>
                            )}
                          </Each>
                        </View>
                      ) : null}
                    </View>

                    {/* Scrollable Markdown body (max-width: 720px) */}
                    <Scroll
                      ref={(r) => {
                        readerScroll = r;
                      }}
                      style={{ flex: 1 }}
                    >
                      <View
                        style={{
                          width: "100%",
                          maxWidth: 720,
                          alignSelf: "center",
                          paddingHorizontal: GUTTER,
                          paddingVertical: SPACE[24],
                        }}
                      >
                        <FeedReaderBody render={selectedRender()} fallbackUrl={item().url} active={props.active} />
                      </View>
                    </Scroll>
                  </View>
                );
              }}
            </If>
          </View>
        </View>
      </If>
    </View>
  );
}

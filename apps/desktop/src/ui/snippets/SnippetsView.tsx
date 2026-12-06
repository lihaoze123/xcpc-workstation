// Top-level 「算法库」 space: `SpaceTabs` (`算法库 | 模板册`, Phase 9D G-1), the snippet
// library (wide `Sidebar` keeping its search toolbar) beside the selected snippet, and the TRD
// list (standard `Sidebar`, 「+ 新建模板册」 in its bottom row) with a collapsible Archived section.

import { cleanup, Clipboard, colorScheme, computed, effect, keymap, openUrl, Scroll, signal, Text, View } from "nsh";
import { Editor, Popover, ResizablePanel, ResizablePanelGroup, TextView } from "nsh/base";
import type { PreviewRequest } from "xcpc-workstation/native";
import { Icon } from "../Icon";
import { t, type MessageKey } from "../i18n";
import { Btn, Chevron, Chip, createTransientFlag, DelayedSpinner, FOCUS_RING, IconBtn, Lock, SearchInput, Segmented, tip, TruncText } from "../kit";
import {
  Collapsible,
  createListMotion,
  DetailHeader,
  EmptyState,
  FilterEmpty,
  GUTTER,
  SidebarAction,
  SidebarToggle,
  SpaceTabs,
  Toolbar,
  WithSidebar,
} from "../layout";
import { StatusMark } from "../studio/StatusSlot";
import { isSafeExternalUrl } from "../info/infoLogic";
import { MissingImage, READER_TEXT_CLASSES, READER_TEXT_STYLES } from "../info/WikiReader";
import { wikiResolveSkill } from "../info/wikiBridge";
import { extractWikiRefsFromText, inkWikiFormulas, parseWikiUri } from "../info/wikiLogic";
import { AppMenu, MoreTrigger, type MenuEntry } from "../Menu";
import { Modal } from "../Modal";
import { NotesEntry } from "../notes/NotesEntry";
import { PreviewCanvas, type CanvasController } from "../studio/PreviewCanvas";
import { showToast } from "../Toast";
import {
  activeRevision,
  bundlerModalOpen,
  bumpSnippetsRevision,
  goInfoWiki,
  goSettings,
  info,
  jumpToProblem,
  newTrdModalOpen,
  notesEnabled,
  openNewSnippetModal,
  openSnippetStudio,
  openTrdStudio,
  preview,
  selectedSnippetSlug,
  selectedTrdId,
  setSidebarOpen,
  sidebarOpen,
  snippetsRevision,
  snippetsSubTab,
  spaceEnabled,
} from "../store";
import { editorFontSize, editorLineHeight, MONO, monoFont, popoverShadow, token } from "../theme";
import {
  filterSnippets,
  parseJsonPayload,
  partitionTrds,
  resolveSnippetPreviewTemplate,
  snippetMark,
  type SnippetStatusFilter,
} from "./snippetLogic";
import type {
  SnippetDetailPayload,
  SnippetListPayload,
  SnippetSummaryItem,
  TrdDetailPayload,
  TrdSummaryItem,
} from "./types";
import { runSnippetVerifyJob } from "./verifyJob";

import { anchorOrigin, colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, overlayTransform, overlayTransition, popupEndingStyle, popupStartingStyle, RADIUS, ROW, SPACE, TOOLBAR, type AnchorPlacement } from "../tokens";
// Per review S-4: formula cards are a type (Σ icon), not a verification status.
const STATUS_FILTERS: { id: SnippetStatusFilter; labelKey: MessageKey }[] = [
  { id: "all", labelKey: "snippets.filter.all" },
  { id: "unverified", labelKey: "snippets.filter.unverified" },
  { id: "stale", labelKey: "snippets.filter.stale" },
  { id: "failed", labelKey: "snippets.filter.failed" },
  { id: "passed", labelKey: "snippets.filter.passed" },
];

export function SnippetsView(props: { active: boolean }) {
  const snippetList = signal<SnippetSummaryItem[]>([]);
  const allTags = signal<string[]>([]);
  const trdList = signal<TrdSummaryItem[]>([]);
  const query = signal("");
  const statusFilter = signal<SnippetStatusFilter>("all");
  const tagFilter = signal<string>("");
  const filterOpen = signal(false);
  const filterPlacement = signal<AnchorPlacement>("bottom");
  const archivedOpen = signal(false);
  const deleteSnippetTarget = signal<SnippetSummaryItem | undefined>(undefined);
  const deleteTrdTarget = signal<TrdSummaryItem | undefined>(undefined);
  const snippetListMotion = createListMotion();
  const trdListMotion = createListMotion();
  // Watch the unfiltered list: typing in the search box must stay a 1-frame swap, not a structural animation.
  snippetListMotion.watchKeys(() => snippetList().map((s) => s.slug));
  trdListMotion.watchKeys(() => trdParts().active.map((t) => t.id));

  function loadLists() {
    if (!info().root) return;
    const snips = parseJsonPayload<SnippetListPayload>(preview.listSnippetsJson());
    if (snips) {
      snippetList.set(snips.snippets ?? []);
      allTags.set(snips.tags ?? []);
    }
    const trds = parseJsonPayload<{ trds: TrdSummaryItem[] }>(preview.listTrdsJson());
    if (trds) {
      trdList.set(trds.trds ?? []);
    }
  }

  const rev = activeRevision(() => props.active);
  const workspaceRoot = computed(() => info().root);

  effect(() => {
    if (!props.active) return;
    void workspaceRoot();
    void rev();
    void snippetsRevision();
    loadLists();
  });

  const filteredSnippets = computed(() =>
    filterSnippets(snippetList(), {
      query: query(),
      statusFilter: statusFilter(),
      tag: tagFilter(),
    }),
  );

  effect(() => {
    const list = filteredSnippets();
    const cur = selectedSnippetSlug();
    if (list.length === 0) {
      if (cur !== undefined) queueMicrotask(() => selectedSnippetSlug.set(undefined));
    } else if (!cur || !list.some((s) => s.slug === cur)) {
      queueMicrotask(() => selectedSnippetSlug.set(list[0].slug));
    }
  });

  const trdParts = computed(() => partitionTrds(trdList()));
  effect(() => {
    const all = trdList();
    const cur = selectedTrdId();
    if (all.length === 0) {
      if (cur !== undefined) queueMicrotask(() => selectedTrdId.set(undefined));
    } else if (!cur || !all.some((x) => x.id === cur)) {
      const next = trdParts().active[0]?.id ?? trdParts().archived[0]?.id;
      if (next !== cur) queueMicrotask(() => selectedTrdId.set(next));
    }
  });

  function confirmDeleteSnippet() {
    const target = deleteSnippetTarget();
    if (!target) return;
    const res = preview.deleteSnippet(target.slug);
    deleteSnippetTarget.set(undefined);
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("snippets.error.deleteFailed") });
      return;
    }
    bumpSnippetsRevision();
  }

  function confirmDeleteTrd() {
    const target = deleteTrdTarget();
    if (!target) return;
    const res = preview.deleteTrd(target.id);
    deleteTrdTarget.set(undefined);
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("snippets.error.deleteFailed") });
      return;
    }
    bumpSnippetsRevision();
  }

  keymap.bind(
    {
      j: () => {
        if (!props.active) return;
        if (snippetsSubTab() === "library") {
          const list = filteredSnippets();
          const idx = list.findIndex((s) => s.slug === selectedSnippetSlug());
          if (idx >= 0 && idx + 1 < list.length) selectedSnippetSlug.set(list[idx + 1].slug);
        }
      },
      k: () => {
        if (!props.active) return;
        if (snippetsSubTab() === "library") {
          const list = filteredSnippets();
          const idx = list.findIndex((s) => s.slug === selectedSnippetSlug());
          if (idx > 0) selectedSnippetSlug.set(list[idx - 1].slug);
        }
      },
    },
    { when: "notEditing" },
  );

  const hasFilterActive = () => statusFilter() !== "all" || tagFilter() !== "";

  return (
    <View style={{ flex: 1, flexDirection: "column" }} class="bg-card">
      {/* The space's sub-pages (Phase 9D G-1): navigation-level underline tabs in the 52pt toolbar */}
      <SpaceTabs
        testID="snippets-subtabs"
        items={[
          { value: "library" as const, label: t("snippets.tab.library"), testID: "snippets-subtab-library" },
          { value: "trds" as const, label: t("snippets.tab.trds"), testID: "snippets-subtab-trds" },
        ]}
        value={snippetsSubTab()}
        onChange={(v) => snippetsSubTab.set(v)}
      />

      {/* Sub-view 1: 算法库 */}
      <If when={snippetsSubTab() === "library"}>
        <If
          when={snippetList().length > 0}
          else={
            <EmptyState
              inset={TOOLBAR}
              icon="codeXml"
              title={t("snippets.emptyTitle")}
              hint={t("snippets.emptyDesc")}
              action={
                <Btn
                  variant="primary"
                  icon="plus"
                  label={t("snippets.newSnippet")}
                  disabled={info().readOnly}
                  onPress={() => openNewSnippetModal()}
                />
              }
            />
          }
        >
          <View style={{ flex: 1, flexDirection: "row", minHeight: 0 }}>
            {/* Wide sidebar keeping its 52pt toolbar (search + filter + New, G-4) */}
            <WithSidebar
              open={sidebarOpen("snippets") || !selectedSnippetSlug()}
              width="wide"
              testID="snippets-sidebar"
              sidebar={
              <>
              <Toolbar>
                <SearchInput
                  testID="snippets-search"
                  value={query()}
                  onChange={(v) => query.set(v)}
                  placeholder={t("snippets.searchPlaceholder")}
                  style={{ flex: 1, minWidth: 0 }}
                />

                <Popover
                  open={filterOpen()}
                  onOpenChange={(e) => filterOpen.set(e.open)}
                  placement="bottom"
                  align="end"
                  offset={4}
                  onPosition={(e) => filterPlacement.set(e.placement)}
                  onClose={() => filterPlacement.set("bottom")}
                  popupClass="bg-popover border border-border"
                  popupStyle={{
                    width: 248,
                    maxHeight: 360,
                    padding: SPACE[12],
                    borderRadius: RADIUS.lg,
                    boxShadow: popoverShadow(),
                    transformOrigin: anchorOrigin(filterPlacement(), "end"),
                    opacity: 1,
                    transform: overlayTransform(true),
                    ...overlayTransition(true),
                  }}
                  popupStartingStyle={popupStartingStyle()}
                  popupEndingStyle={popupEndingStyle()}
                  trigger={
                    <View
                      class={
                        hasFilterActive()
                          ? `bg-accent border border-border hover:bg-accent/80 active:bg-accent ${FOCUS_RING}`
                          : `border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`
                      }
                      style={{
                        height: CONTROL.md,
                        paddingLeft: SPACE[8],
                        paddingRight: SPACE[6],
                        borderRadius: RADIUS.sm,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[4],
                        flexShrink: 0,
                        ...colorTransition(),
                      }}
                    >
                      <Text
                        style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }}
                        class={hasFilterActive() ? "text-foreground" : "text-secondary-foreground"}
                      >
                        {t("library.filter.more")}
                      </Text>
                      <If when={hasFilterActive()}>
                        <View style={{ width: 6, height: 6, borderRadius: RADIUS.full, flexShrink: 0 }} class="bg-primary" />
                      </If>
                      <Chevron size="sm" tone={hasFilterActive() ? "foreground" : "muted-foreground"} />
                    </View>
                  }
                >
                  <Scroll style={{ maxHeight: 336 }}>
                    <View style={{ gap: SPACE[12] }}>
                      <View style={{ gap: SPACE[6] }}>
                        <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-muted-foreground">
                          {t("snippets.filter.all")}
                        </Text>
                        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4] }}>
                          <Each of={STATUS_FILTERS} key={(f) => f.id}>
                            {(f) => (
                              <View
                                onPress={() => statusFilter.set(f().id)}
                                class={
                                  statusFilter() === f().id
                                    ? `bg-accent border border-primary/40 ${FOCUS_RING}`
                                    : `bg-accent/45 border border-transparent hover:bg-accent ${FOCUS_RING}`
                                }
                                style={{
                                  height: CONTROL.sm,
                                  paddingLeft: SPACE[8],
                                  paddingRight: SPACE[8],
                                  borderRadius: RADIUS.sm,
                                  alignItems: "center",
                                  justifyContent: "center",
                                  ...colorTransition(),
                                }}
                              >
                                <Text
                                  style={{ fontSize: FONT_SIZE.caption }}
                                  class={statusFilter() === f().id ? "text-foreground" : "text-secondary-foreground"}
                                >
                                  {t(f().labelKey)}
                                </Text>
                              </View>
                            )}
                          </Each>
                        </View>
                      </View>
                      <If when={allTags().length > 0}>
                        <View style={{ gap: SPACE[6] }}>
                          <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-muted-foreground">
                            {t("snippets.newModal.tags")}
                          </Text>
                          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4] }}>
                            <View
                              onPress={() => tagFilter.set("")}
                              class={
                                !tagFilter()
                                  ? `bg-accent border border-primary/40 ${FOCUS_RING}`
                                  : `bg-accent/45 border border-transparent hover:bg-accent ${FOCUS_RING}`
                              }
                              style={{
                                height: CONTROL.sm,
                                paddingLeft: SPACE[8],
                                paddingRight: SPACE[8],
                                borderRadius: RADIUS.sm,
                                alignItems: "center",
                                justifyContent: "center",
                                ...colorTransition(),
                              }}
                            >
                              <Text style={{ fontSize: FONT_SIZE.caption }} class={!tagFilter() ? "text-foreground" : "text-secondary-foreground"}>
                                {t("snippets.filter.all")}
                              </Text>
                            </View>
                            <Each of={allTags()} key={(tg) => tg}>
                              {(tg) => (
                                <View
                                  onPress={() => tagFilter.set(tagFilter() === tg() ? "" : tg())}
                                  class={
                                    tagFilter() === tg()
                                      ? `bg-accent border border-primary/40 ${FOCUS_RING}`
                                      : `bg-accent/45 border border-transparent hover:bg-accent ${FOCUS_RING}`
                                  }
                                  style={{
                                    height: CONTROL.sm,
                                    paddingLeft: SPACE[8],
                                    paddingRight: SPACE[8],
                                    borderRadius: RADIUS.sm,
                                    alignItems: "center",
                                    justifyContent: "center",
                                    ...colorTransition(),
                                  }}
                                >
                                  <Text style={{ fontSize: FONT_SIZE.caption }} class={tagFilter() === tg() ? "text-foreground" : "text-secondary-foreground"}>
                                    {tg()}
                                  </Text>
                                </View>
                              )}
                            </Each>
                          </View>
                        </View>
                      </If>
                    </View>
                  </Scroll>
                </Popover>

                <IconBtn
                  testID="snippets-new-primary"
                  icon="plus"
                  tone="foreground"
                  disabled={info().readOnly}
                  tooltip={tip(t("snippets.newSnippet"))}
                  onPress={() => openNewSnippetModal()}
                />
              </Toolbar>

              <If
                when={filteredSnippets().length > 0}
                else={
                  <FilterEmpty
                    message={t("snippets.filterEmptyTitle")}
                    clearLabel={t("snippets.filterEmptyClear")}
                    onClear={() => {
                      query.set("");
                      statusFilter.set("all");
                      tagFilter.set("");
                    }}
                  />
                }
              >
                <Scroll style={{ flex: 1 }}>
                  <View ref={(r) => snippetListMotion.containerRef(r)} style={{ padding: SPACE[8], gap: SPACE[2] }}>
                    <Each of={filteredSnippets()} key={(s) => s.slug}>
                      {(s) => {
                        const selected = () => s().slug === selectedSnippetSlug();
                        return (
                          <View
                            testID={`snippet-row-${s().slug}`}
                            onPress={(e) => {
                              selectedSnippetSlug.set(s().slug);
                              if (e.clickCount >= 2) openSnippetStudio(s().slug);
                            }}
                            class={selected() ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                            style={{
                              height: 54,
                              paddingLeft: SPACE[12],
                              paddingRight: SPACE[12],
                              borderRadius: RADIUS.sm,
                              flexDirection: "row",
                              alignItems: "center",
                              gap: SPACE[8],
                              ...colorTransition(),
                              ...snippetListMotion.rowStyle(s().slug),
                            }}
                          >
                          <Icon name={s().has_code ? "code" : "sigma"} size="sm" tone="secondary-foreground" />
                          <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                            <TruncText
                              style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, numberOfLines: 1, textOverflow: "ellipsis" }}
                              class="text-foreground"
                            >
                              {s().title}
                            </TruncText>
                            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                              <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                                {s().slug}
                              </Text>
                              <If when={s().has_code}>
                                <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                                  {t("snippets.lines", { count: s().code_lines })}
                                </Text>
                              </If>
                            </View>
                          </View>
                          <StatusMark
                            kind={snippetMark(s().status, s().has_code)}
                            tooltip={s().status === "failed" && s().has_code ? tip(t("snippets.status.failed")) : undefined}
                          />
                        </View>
                      );
                    }}
                  </Each>
                  </View>
                </Scroll>
              </If>
              </>
              }
            >

            {/* Right detail pane centered on live rendered snippet preview */}
            <View style={{ flex: 1, minWidth: 0 }}>
              <If when={!!selectedSnippetSlug()}>
                <SnippetDetailPane
                  slug={selectedSnippetSlug()!}
                  allSnippets={snippetList()}
                  active={props.active && snippetsSubTab() === "library"}
                  onJumpSnippet={(targetSlug) => selectedSnippetSlug.set(targetSlug)}
                  onRequestDelete={(item) => deleteSnippetTarget.set(item)}
                />
              </If>
            </View>
            </WithSidebar>
          </View>
        </If>
      </If>

      {/* Sub-view 2: 模板册 */}
      <If when={snippetsSubTab() === "trds"}>
        <If
          when={trdList().length > 0}
          else={
            <EmptyState
              inset={TOOLBAR}
              icon="bookOpen"
              title={t("snippets.trd.emptyTitle")}
              hint={t("snippets.trd.emptyDesc")}
              action={
                <Btn
                  variant="primary"
                  icon="plus"
                  label={t("snippets.newTrd")}
                  disabled={info().readOnly}
                  onPress={() => newTrdModalOpen.set(true)}
                />
              }
            />
          }
        >
          <View style={{ flex: 1, flexDirection: "row", minHeight: 0 }}>
            <WithSidebar
              open={sidebarOpen("trd") || !selectedTrdId()}
              testID="trd-sidebar"
              footer={
                <SidebarAction
                  testID="trd-new"
                  icon="plus"
                  label={t("snippets.newTrd")}
                  disabled={info().readOnly}
                  onPress={() => newTrdModalOpen.set(true)}
                />
              }
              sidebar={
              <>
              <Scroll style={{ flex: 1 }} contentStyle={{ padding: SPACE[8], gap: SPACE[2] }}>
                <View ref={(r) => trdListMotion.containerRef(r)} style={{ gap: SPACE[2] }}>
                  <Each of={trdParts().active} key={(trd) => trd.id}>
                    {(trd) => (
                      <View style={trdListMotion.rowStyle(trd().id)}>
                        <TrdRow
                          item={trd()}
                          selected={trd().id === selectedTrdId()}
                          onSelect={() => selectedTrdId.set(trd().id)}
                          onOpen={() => openTrdStudio(trd().id)}
                        />
                      </View>
                    )}
                  </Each>
                </View>

                <If when={trdParts().archived.length > 0}>
                  <View style={{ marginTop: SPACE[8] }}>
                    <View
                      onPress={() => archivedOpen.set(!archivedOpen())}
                      style={{
                        height: CONTROL.md,
                        paddingLeft: SPACE[8],
                        paddingRight: SPACE[8],
                        borderRadius: RADIUS.sm,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[6],
                      }}
                      class={`hover:bg-muted ${FOCUS_RING}`}
                    >
                      <Icon
                        name={archivedOpen() ? "chevronDown" : "chevronRight"}
                        size="sm"
                        tone="muted-foreground"
                      />
                      <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                        {t("snippets.trd.archived")}
                      </Text>
                      <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                        {String(trdParts().archived.length)}
                      </Text>
                    </View>
                    <Collapsible open={archivedOpen()}>
                      <View style={{ gap: SPACE[2], marginTop: SPACE[2] }}>
                        <Each of={trdParts().archived} key={(trd) => trd.id}>
                          {(trd) => (
                            <TrdRow
                              item={trd()}
                              muted
                              selected={trd().id === selectedTrdId()}
                              onSelect={() => selectedTrdId.set(trd().id)}
                              onOpen={() => openTrdStudio(trd().id)}
                            />
                          )}
                        </Each>
                      </View>
                    </Collapsible>
                  </View>
                </If>
              </Scroll>
              </>
              }
            >

            <View style={{ flex: 1, minWidth: 0 }}>
              <If when={!!selectedTrdId()}>
                <TrdDetailPane
                  id={selectedTrdId()!}
                  allSnippets={snippetList()}
                  active={props.active && snippetsSubTab() === "trds"}
                  onRequestDelete={(item) => deleteTrdTarget.set(item)}
                />
              </If>
            </View>
            </WithSidebar>
          </View>
        </If>
      </If>

      {/* Delete Snippet confirm modal */}
      <Modal
        open={deleteSnippetTarget() !== undefined}
        onClose={() => deleteSnippetTarget.set(undefined)}
        width={420}
      >
        <View style={{ padding: SPACE[16], gap: SPACE[12] }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <View
              style={{ width: 32, height: CONTROL.lg, borderRadius: RADIUS.md, alignItems: "center", justifyContent: "center", flexShrink: 0 }}
              class="bg-muted"
            >
              <Icon name="trash" size="md" tone="destructive" />
            </View>
            <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("snippets.deleteTitle")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
                {deleteSnippetTarget() ? t("snippets.deleteDesc", { title: deleteSnippetTarget()!.title }) : ""}
              </Text>
            </View>
          </View>
          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn variant="outline" label={t("common.cancel")} onPress={() => deleteSnippetTarget.set(undefined)} />
            <Btn variant="danger" label={t("common.delete")} onPress={confirmDeleteSnippet} />
          </View>
        </View>
      </Modal>

      {/* Delete TRD confirm modal */}
      <Modal open={deleteTrdTarget() !== undefined} onClose={() => deleteTrdTarget.set(undefined)} width={420}>
        <View style={{ padding: SPACE[16], gap: SPACE[12] }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <View
              style={{ width: 32, height: CONTROL.lg, borderRadius: RADIUS.md, alignItems: "center", justifyContent: "center", flexShrink: 0 }}
              class="bg-muted"
            >
              <Icon name="trash" size="md" tone="destructive" />
            </View>
            <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("snippets.trd.deleteTitle")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
                {deleteTrdTarget() ? t("snippets.trd.deleteDesc", { name: deleteTrdTarget()!.name }) : ""}
              </Text>
            </View>
          </View>
          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn variant="outline" label={t("common.cancel")} onPress={() => deleteTrdTarget.set(undefined)} />
            <Btn variant="danger" label={t("common.delete")} onPress={confirmDeleteTrd} />
          </View>
        </View>
      </Modal>
    </View>
  );
}

function SnippetDetailPane(props: {
  slug: string;
  allSnippets: readonly SnippetSummaryItem[];
  active: boolean;
  onJumpSnippet: (slug: string) => void;
  onRequestDelete: (item: SnippetSummaryItem) => void;
}) {
  const payload = signal<SnippetDetailPayload | undefined>(undefined);
  const previewTemplate = signal<string>("trd-compact");
  const detailTab = signal<"code" | "notes">("code");
  const verifying = signal(false);
  const showVerifySpinner = signal(false);
  const copiedFlag = createTransientFlag(1500);
  let verifySpinTimer: ReturnType<typeof setTimeout> | undefined;
  let canvasCtrl: CanvasController | undefined;

  effect(() => {
    const busy = verifying();
    clearTimeout(verifySpinTimer);
    if (!busy) showVerifySpinner.set(false);
    else verifySpinTimer = setTimeout(() => showVerifySpinner.set(true), 150);
  });

  function load(s: string) {
    const parsed = parseJsonPayload<SnippetDetailPayload>(preview.loadSnippetJson(s));
    payload.set(parsed);
    const trds = parseJsonPayload<{ trds: TrdSummaryItem[] }>(preview.listTrdsJson())?.trds ?? [];
    previewTemplate.set(resolveSnippetPreviewTemplate(s, trds, "trd-compact"));
  }

  const rev = activeRevision(() => props.active);
  let lastLoadedSlug = "";
  effect(() => {
    if (!props.active) return;
    const s = props.slug;
    void rev();
    void snippetsRevision();
    const changed = s !== lastLoadedSlug;
    lastLoadedSlug = s;
    if (changed) detailTab.set("code");
    load(s);
    if (!changed) {
      canvasCtrl?.compile();
    }
  });

  cleanup(() => {
    clearTimeout(verifySpinTimer);
  });

  function copyBundled() {
    const res = preview.bundleSnippetJson(props.slug, false);
    const parsed = parseJsonPayload<{ code: string }>(res);
    if (parsed?.code) {
      void Clipboard.writeText(parsed.code);
      copiedFlag.trigger();
    } else if (res.error) {
      showToast({ tone: "issues", text: res.error });
    }
  }

  function runVerify() {
    runSnippetVerifyJob({
      mode: "single",
      slug: props.slug,
      force: true,
      onStart: () => verifying.set(true),
      onFinish: () => {
        verifying.set(false);
        load(props.slug);
      },
    });
  }

  const detail = () => payload()?.detail;
  const hasCode = () => Boolean(detail()?.code);
  const hasNotes = () => Boolean(detail()?.notes?.text?.trim());
  const totalHash = () => detail()?.printed_code?.total_hash?.trim() || "";
  const mark = computed(() => {
    const p = payload();
    return p ? snippetMark(p.status, Boolean(p.detail.code)) : "none";
  });

  const deps = () => detail()?.reverse_refs?.deps ?? [];
  const reverseDeps = () => detail()?.reverse_refs?.reverse_deps ?? [];
  const relatedProblems = () => detail()?.reverse_refs?.related_problems ?? [];
  const hasRelations = () => deps().length > 0 || reverseDeps().length > 0 || relatedProblems().length > 0;

  const linkedWikiTarget = computed<{ docUid?: string; packId?: string; relPath?: string; anchor?: string } | null>(() => {
    const d = detail();
    if (!d || !spaceEnabled("info")) return null;
    const refs = extractWikiRefsFromText(`${d.notes?.text ?? ""}\n${d.meta.description ?? ""}`);
    if (refs.length > 0) {
      return { packId: refs[0].packId, relPath: refs[0].relPath, anchor: refs[0].anchor };
    }
    for (const tag of d.meta.tags ?? []) {
      const res = wikiResolveSkill(tag);
      if (res && res.docs.length > 0) {
        return { docUid: res.docs[0].doc_uid };
      }
    }
    return null;
  });

  const failedCases = computed(() =>
    (payload()?.report?.cases ?? []).filter((c) => !c.passed),
  );

  const previewRequest = computed<PreviewRequest>(() => ({
    target: "snippet",
    id: props.slug,
    book: previewTemplate(),
    path: "",
    text: "",
  }));

  const ink = computed(() => {
    void colorScheme();
    return token("foreground") || null;
  });
  const notesRender = computed(() => payload()?.notes_render ?? null);
  const noteBlocks = computed(() => {
    const doc = notesRender();
    return doc ? inkWikiFormulas(doc.blocks, ink()) : [];
  });
  const noteFootnotes = computed(() => {
    const doc = notesRender();
    return (doc?.footnotes ?? []).map((f) => ({ ...f, children: inkWikiFormulas(f.children, ink()) }));
  });

  const moreEntries = computed<MenuEntry[]>(() => [
    { id: "bundler", label: t("snippets.bundler"), icon: "combine" },
    { separator: true, id: "sep-rev" },
    { id: "reveal", label: t("common.revealInFolder"), icon: "folderOpen" },
    { separator: true, id: "sep-del" },
    {
      id: "delete",
      label: t("common.delete"),
      icon: "trash",
      destructive: true,
      disabled: info().readOnly,
    },
  ]);

  const titleOf = (s: string) => props.allSnippets.find((x) => x.slug === s)?.title ?? s;

  return (
    <View style={{ flex: 1, flexDirection: "column" }} class="bg-card">
      <DetailHeader
        leading={
            <SidebarToggle
              testID="snippets-sidebar-toggle"
              open={sidebarOpen("snippets")}
              onToggle={() => setSidebarOpen("snippets", !sidebarOpen("snippets"))}
            />
          }
          title={detail()?.meta.title ?? props.slug}
          badge={
            mark() !== "none" ? (
              <StatusMark kind={mark()} tooltip={mark() === "issues" ? tip(t("snippets.status.failed")) : undefined} />
            ) : undefined
          }
          second={
            detail() &&
            ((detail()!.meta.tags ?? []).length > 0 ||
              detail()!.meta.time_complexity ||
              detail()!.meta.space_complexity) ? (
              <>
                <If when={!!detail()!.meta.time_complexity}>
                  <Chip label={detail()!.meta.time_complexity!} />
                </If>
                <If when={!!detail()!.meta.space_complexity}>
                  <Chip label={detail()!.meta.space_complexity!} />
                </If>
                <Each of={detail()!.meta.tags ?? []} key={(tg) => tg}>
                  {(tg) => <Chip label={tg()} />}
                </Each>
              </>
            ) : undefined
          }
          actions={
            <>
              <If when={linkedWikiTarget() !== null}>
                <Btn
                  testID="snippet-open-wiki-btn"
                  variant="outline"
                  icon="bookOpen"
                  label={t("snippets.action.openWiki")}
                  onPress={() => {
                    const tgt = linkedWikiTarget();
                    if (tgt) goInfoWiki(tgt);
                  }}
                />
              </If>
              <Btn variant="primary" icon="pencil" label={t("common.edit")} onPress={() => openSnippetStudio(props.slug)} />
              <If when={hasCode()}>
                <Btn
                  testID="snippet-copy-single-file-btn"
                  variant="outline"
                  icon={copiedFlag.active() ? "check" : "copy"}
                  label={copiedFlag.active() ? t("snippets.action.copied") : t("snippets.action.copySingleFile")}
                  onPress={copyBundled}
                  style={{ minWidth: 108 }}
                />
                <Btn
                  variant="outline"
                  icon={showVerifySpinner() ? undefined : "play"}
                  label={verifying() ? t("snippets.action.verifying") : t("snippets.action.verify")}
                  disabled={verifying()}
                  onPress={runVerify}
                  style={{ minWidth: 96 }}
                >
                  <DelayedSpinner active={verifying()} size={13} />
                </Btn>
              </If>
              <AppMenu
                align="end"
                entries={moreEntries()}
                onSelect={(id) => {
                  if (id === "bundler") bundlerModalOpen.set(true);
                  else if (id === "reveal") void preview.revealInFolder(`snippets/${props.slug}`);
                  else if (id === "delete" && detail()) {
                    props.onRequestDelete({
                      slug: props.slug,
                      title: detail()!.meta.title,
                      tags: detail()!.meta.tags ?? [],
                      has_code: hasCode(),
                      has_notes: Boolean(detail()!.notes),
                      verify_count: (detail()!.meta.verify ?? []).length,
                      deps: deps(),
                      code_lines: 0,
                      status: payload()!.status,
                      reverse_deps: reverseDeps(),
                      related_problems: relatedProblems(),
                    });
                  }
                }}
                trigger={<MoreTrigger />}
              />
            </>
          }
        />

        {/* S-6: Compact inline notes & relation row directly under header (hidden when empty) */}
        <If when={hasRelations() || notesEnabled()}>
          <View
            style={{
              paddingLeft: GUTTER,
              paddingRight: GUTTER,
              paddingBottom: SPACE[12],
              flexDirection: "row",
              flexWrap: "wrap",
              alignItems: "center",
              gap: SPACE[12],
            }}
          >
            <NotesEntry testID="snippet-detail-notes" link={`snippets:${props.slug}`} />
            <If when={deps().length > 0}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                  {t("snippets.section.deps")}
                </Text>
                <Each of={deps()} key={(id) => id}>
                  {(id) => <Chip label={titleOf(id())} onPress={() => props.onJumpSnippet(id())} />}
                </Each>
              </View>
            </If>
            <If when={reverseDeps().length > 0}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                  {t("snippets.section.reverseDeps")}
                </Text>
                <Each of={reverseDeps()} key={(id) => id}>
                  {(id) => <Chip label={titleOf(id())} onPress={() => props.onJumpSnippet(id())} />}
                </Each>
              </View>
            </If>
            <If when={relatedProblems().length > 0}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                  {t("snippets.section.relatedProblems")}
                </Text>
                <Each of={relatedProblems()} key={(id) => id}>
                  {(id) => <Chip label={id()} onPress={() => jumpToProblem(id())} />}
                </Each>
              </View>
            </If>
          </View>
        </If>

      {/* Optional Code | Notes switcher when a code snippet also has notes */}
      <If when={hasCode() && hasNotes()}>
        <View
          style={{
            height: ROW.table,
            flexDirection: "row",
            alignItems: "stretch",
            paddingLeft: SPACE[20],
            paddingRight: SPACE[20],
            borderBottomWidth: 1,
            flexShrink: 0,
          }}
          class="border-border"
        >
          <Segmented
            items={[
              { value: "code" as const, label: t("snippets.studio.tabCode") },
              { value: "notes" as const, label: t("snippets.studio.tabNotes") },
            ]}
            value={detailTab()}
            onChange={(v) => detailTab.set(v)}
            itemWidth={64}
            underline
          />
        </View>
      </If>

      {/* Flat inline failure summary (D-1: no floating shadow card over code) */}
      <If when={failedCases().length > 0}>
        <View
          style={{
            paddingLeft: GUTTER,
            paddingRight: GUTTER,
            paddingTop: SPACE[12],
            paddingBottom: SPACE[12],
            borderBottomWidth: 1,
            gap: SPACE[6],
            flexShrink: 0,
          }}
          class="border-border bg-muted/50"
        >
          <Each of={failedCases()} key={(c, i) => `${i}:${c.target}`}>
            {(c) => {
              const isUnavail = () => c().verdict === "UNAVAILABLE";
              return (
                <View style={{ gap: SPACE[4] }}>
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                    <Icon
                      name="circleAlert"
                      size="sm"
                      tone={isUnavail() ? "chart-4" : "destructive"}
                    />
                    <Text
                      style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }}
                      class={isUnavail() ? "text-foreground" : "text-destructive"}
                    >
                      {isUnavail() ? t("snippets.verify.unavailable") : c().verdict}
                    </Text>
                    <Text style={{ fontSize: FONT_SIZE.body, flex: 1 }} class="text-secondary-foreground">
                      {c().target}
                    </Text>
                    <If when={isUnavail()}>
                      <Btn
                        variant="outline"
                        label={t("snippets.verify.goSettings")}
                        onPress={() => goSettings("toolchain", { expandAdvanced: true })}
                      />
                    </If>
                  </View>
                  <If when={!!c().message}>
                    <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                      {c().message!}
                    </Text>
                  </If>
                </View>
              );
            }}
          </Each>
        </View>
      </If>

      {/* Main body (D-10): full-bleed normal-size code on bg-card with line numbers & hash; formula cards use reader preview */}
      <View style={{ flex: 1, minHeight: 0 }}>
        <If
          when={hasCode()}
          else={
            <PreviewCanvas
              request={previewRequest}
              controller={(c) => {
                canvasCtrl = c;
              }}
              readerMode
              active={props.active}
            />
          }
        >
          <If
            when={detailTab() === "code" || !hasNotes()}
            else={
              <If
                when={noteBlocks().length > 0}
                else={
                  <Editor
                    style={{ flex: 1 }}
                    value={detail()?.notes?.text ?? ""}
                    language="markdown"
                    softWrap
                    readOnly
                    fontFamily={monoFont()}
                    fontSize={editorFontSize()}
                    lineHeight={Math.round(editorFontSize() * editorLineHeight())}
                    activeLine={false}
                    scrollBeyondLastLine={24}
                    class="bg-card"
                    classes={{ gutter: "pl-2 pr-1", content: "pl-2 pt-2" }}
                  />
                }
              >
                <Scroll
                  style={{ flex: 1 }}
                  contentStyle={{ paddingHorizontal: GUTTER, paddingTop: SPACE[16], paddingBottom: SPACE[24] }}
                >
                  <View testID="snippet-notes-rendered" style={{ maxWidth: 720, width: "100%" }}>
                    <TextView
                      document={{ blocks: noteBlocks(), footnotes: noteFootnotes() }}
                      selectable
                      classes={READER_TEXT_CLASSES}
                      styles={READER_TEXT_STYLES}
                      onLinkPress={(e) => {
                        const wiki = parseWikiUri(e.url);
                        if (wiki && spaceEnabled("info")) {
                          goInfoWiki({ packId: wiki.packId, relPath: wiki.relPath, anchor: wiki.anchor });
                          return;
                        }
                        if (isSafeExternalUrl(e.url)) void openUrl(e.url).catch(() => {});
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
                  </View>
                </Scroll>
              </If>
            }
          >
            <If when={Boolean(totalHash())}>
              <View
                style={{ height: CONTROL.md, flexShrink: 0, flexDirection: "row", alignItems: "center", justifyContent: "flex-end", paddingRight: GUTTER }}
              >
                <Text
                  testID="snippet-print-hash"
                  tooltip={tip(t("snippets.printHashHint"))}
                  style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                  class="text-muted-foreground"
                >
                  {t("snippets.printHash", { hash: totalHash() })}
                </Text>
              </View>
            </If>
            <Editor
              style={{ flex: 1 }}
              value={detail()?.code?.text ?? ""}
              language="cpp"
              readOnly
              fontFamily={monoFont()}
              fontSize={editorFontSize()}
              lineHeight={Math.round(editorFontSize() * editorLineHeight())}
              activeLine={false}
              scrollBeyondLastLine={24}
              class="bg-card"
              classes={{ gutter: "pl-2 pr-1", content: "pl-2 pt-2" }}
            />
          </If>
        </If>
      </View>
    </View>
  );
}

function TrdRow(props: {
  item: TrdSummaryItem;
  selected: boolean;
  muted?: boolean;
  onSelect: () => void;
  onOpen: () => void;
}) {
  return (
    <View
      testID={`trd-row-${props.item.id}`}
      onPress={(e) => {
        props.onSelect();
        if (e.clickCount >= 2) props.onOpen();
      }}
      class={props.selected ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={{
        height: 54,
        paddingLeft: SPACE[12],
        paddingRight: SPACE[12],
        borderRadius: RADIUS.md,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        opacity: props.muted && !props.selected ? 0.78 : 1,
        ...colorTransition(),
      }}
    >
      <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
        <TruncText
          style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }}
          class="text-foreground"
        >
          {props.item.name}
        </TruncText>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
            {t("snippets.trd.chapterCount", {
              chapters: props.item.chapter_count,
              items: props.item.item_count,
            })}
          </Text>
          <If when={props.item.frozen}>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
              {t("snippets.trd.finalized")}
            </Text>
          </If>
        </View>
      </View>
      <Lock closed={props.item.frozen} size="sm" />
    </View>
  );
}

function TrdDetailPane(props: {
  id: string;
  allSnippets: readonly SnippetSummaryItem[];
  active: boolean;
  onRequestDelete: (item: TrdSummaryItem) => void;
}) {
  const payload = signal<TrdDetailPayload | undefined>(undefined);
  const rev = activeRevision(() => props.active);
  let canvasCtrl: CanvasController | undefined;

  let lastTrdId = "";
  effect(() => {
    if (!props.active) return;
    const id = props.id;
    void rev();
    void snippetsRevision();
    const changed = id !== lastTrdId;
    lastTrdId = id;
    payload.set(parseJsonPayload<TrdDetailPayload>(preview.loadTrdJson(id)));
    if (!changed) {
      canvasCtrl?.compile();
    }
  });

  const detail = () => payload()?.detail;
  const frozen = () => Boolean(detail()?.meta.frozen);
  const archived = () => Boolean(detail()?.meta.archived);
  const chapters = () => detail()?.meta.chapter ?? [];

  const trdPreviewRequest = computed<PreviewRequest>(() => ({
    target: "trd",
    id: props.id,
    book: "statements",
    path: "",
    text: "",
  }));

  function toggleArchive() {
    const res = preview.setTrdArchived(props.id, !archived());
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("snippets.error.actionFailed") });
      return;
    }
    bumpSnippetsRevision();
  }

  const moreEntries = computed<MenuEntry[]>(() => [
    {
      id: "archive",
      label: archived() ? t("snippets.trd.unarchive") : t("snippets.trd.archive"),
      icon: "folder",
      disabled: info().readOnly,
    },
    { id: "reveal", label: t("common.revealInFolder"), icon: "folderOpen" },
    { separator: true, id: "sep-del" },
    {
      id: "delete",
      label: t("common.delete"),
      icon: "trash",
      destructive: true,
      disabled: info().readOnly || frozen() || archived(),
    },
  ]);

  return (
    <View style={{ flex: 1, flexDirection: "column" }} class="bg-card">
      <DetailHeader
        bordered
        leading={
            <SidebarToggle
              testID="trd-sidebar-toggle"
              open={sidebarOpen("trd")}
              onToggle={() => setSidebarOpen("trd", !sidebarOpen("trd"))}
            />
          }
          title={detail()?.meta.name ?? props.id}
          badge={
            frozen() ? (
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
                <Lock closed size="sm" />
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                  {t("snippets.trd.finalized")}
                </Text>
              </View>
            ) : undefined
          }
          second={
            detail() && (detail()!.meta.author || detail()!.meta.date) ? (
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
                <If when={!!detail()!.meta.author}>
                  <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
                    {detail()!.meta.author!}
                  </Text>
                </If>
                <If when={!!detail()!.meta.date}>
                  <Text style={{ fontSize: FONT_SIZE.body, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                    {detail()!.meta.date!}
                  </Text>
                </If>
              </View>
            ) : undefined
          }
          actions={
            <>
              <Btn
                variant="primary"
                icon={frozen() || archived() ? "bookOpen" : "pencil"}
                label={frozen() || archived() ? t("common.view") : t("common.edit")}
                onPress={() => openTrdStudio(props.id)}
              />
              <AppMenu
                align="end"
                entries={moreEntries()}
                onSelect={(id) => {
                  if (id === "archive") toggleArchive();
                  else if (id === "reveal") void preview.revealInFolder(`trds/${props.id}`);
                  else if (id === "delete" && detail()) {
                    props.onRequestDelete({
                      id: props.id,
                      name: detail()!.meta.name,
                      author: detail()!.meta.author,
                      date: detail()!.meta.date,
                      template: detail()!.meta.template,
                      frozen: frozen(),
                      archived: archived(),
                      chapter_count: chapters().length,
                      item_count: chapters().reduce((acc, c) => acc + (c.items ?? []).length, 0),
                    });
                  }
                }}
                trigger={<MoreTrigger />}
              />
            </>
          }
        />

      {/* D-10: Left chapter outline + right compiled book PDF preview */}
      <ResizablePanelGroup handleClass="bg-border w-px group-hover:bg-primary/50 group-active:bg-primary transition-colors">
        <ResizablePanel size={248} minSize={180} maxSize={360}>
          <Scroll style={{ flex: 1 }} contentStyle={{ padding: SPACE[16], gap: SPACE[12] }}>
            <Each of={chapters()} key={(c) => c.title}>
              {(ch, idx) => (
                <View
                  style={{
                    paddingTop: idx() === 0 ? SPACE[0] : SPACE[12],
                    borderTopWidth: idx() === 0 ? 0 : 1,
                    gap: SPACE[6],
                  }}
                  class="border-border"
                >
                  <TruncText
                    style={{
                      fontSize: FONT_SIZE.body,
                      fontWeight: FONT_WEIGHT.semibold,
                      numberOfLines: 1,
                      textOverflow: "ellipsis",
                    }}
                    class="text-foreground"
                  >
                    {ch().title}
                  </TruncText>
                  <View style={{ gap: SPACE[4] }}>
                    <Each of={ch().items ?? []} key={(slug) => slug}>
                      {(slug) => {
                        const meta = () => props.allSnippets.find((s) => s.slug === slug());
                        return (
                          <View
                            style={{
                              height: CONTROL.sm,
                              paddingLeft: SPACE[6],
                              paddingRight: SPACE[6],
                              borderRadius: RADIUS.xs,
                              flexDirection: "row",
                              alignItems: "center",
                              gap: SPACE[6],
                            }}
                          >
                            <If
                              when={Boolean(meta())}
                              else={
                                <>
                                  <Icon name="circleAlert" size="sm" tone="destructive" />
                                  <TruncText
                                    style={{ fontSize: FONT_SIZE.caption, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                                    class="text-destructive"
                                  >
                                    {slug()}
                                  </TruncText>
                                </>
                              }
                            >
                              <Icon name={meta()!.has_code ? "code" : "sigma"} size="sm" tone="muted-foreground" />
                              <TruncText
                                style={{ fontSize: FONT_SIZE.caption, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                                class="text-secondary-foreground"
                              >
                                {meta()!.title}
                              </TruncText>
                            </If>
                          </View>
                        );
                      }}
                    </Each>
                  </View>
                </View>
              )}
            </Each>
          </Scroll>
        </ResizablePanel>

        <ResizablePanel minSize={320}>
          <PreviewCanvas
            request={trdPreviewRequest}
            controller={(c) => {
              canvasCtrl = c;
            }}
            readerMode
            active={props.active}
          />
        </ResizablePanel>
      </ResizablePanelGroup>
    </View>
  );
}

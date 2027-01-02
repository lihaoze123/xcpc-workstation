// Top-level 「算法库」 space: `SpaceTabs` (`算法库 | 模板册`, Phase 9D G-1), the snippet
// library (wide `Sidebar` keeping its search toolbar) beside the selected snippet, and the TRD
// list (standard `Sidebar`, 「+ 新建模板册」 in its bottom row) with a collapsible Archived section.

import { Clipboard, colorScheme, computed, effect, keymap, openUrl, Scroll, signal, Text, View } from "nsh";
import { Editor, Popover, ResizablePanel, ResizablePanelGroup, TextView, type TextViewDocument } from "nsh/base";
import { Menu as DesktopMenu } from "nsh/desktop";
import type { PreviewRequest } from "xcpc-workstation/native";
import { Icon } from "../Icon";
import { t, type MessageKey } from "../i18n";
import { Btn, Chevron, Chip, createTransientFlag, FOCUS_RING, IconBtn, Lock, SearchInput, Segmented, tip, TruncText } from "../kit";
import {
  createListMotion,
  DetailHeader,
  EmptyState,
  FilterEmpty,
  GUTTER,
  SidebarToggle,
  SpaceTabs,
  Toolbar,
  WithSidebar,
} from "../layout";
import { StatusMark } from "../studio/StatusSlot";
import { isSafeExternalUrl } from "../info/infoLogic";
import { READER_TEXT_CLASSES, READER_TEXT_STYLES, useActiveTextViewScheme } from "../markdown";
import { MissingImage } from "../info/WikiReader";
import { wikiResolveSkill } from "../info/wikiBridge";
import { extractWikiRefsFromText, parseWikiUri } from "../info/wikiLogic";
import { AppMenu, MoreTrigger, type MenuEntry } from "../Menu";
import { ConfirmDeleteModal } from "../Modal";
import { PreviewCanvas, type CanvasController } from "../studio/PreviewCanvas";
import { showErrorToast, showToast } from "../Toast";
import { goInfoWiki } from "../info/infoStore";
import { notesEnabled } from "../notes/notesStore";
import {
  bumpSnippetsRevision,
  newTrdModalOpen,
  openNewSnippetModal,
  openSnippetStudio,
  openTrdStudio,
  selectedSnippetSlug,
  selectedTrdId,
  snippetsRevision,
  snippetsSubTab,
} from "./snippetsStore";
import { preview } from "../store/bridge";
import { goSettings, spaceEnabled } from "../store/navigation";
import { setSidebarOpen, sidebarOpen } from "../store/prefs";
import { jumpToProblem } from "../store/studio";
import { activeRevision, activeStampedEffect, info } from "../store/workspace";
import { editorFontSize, editorLineHeight, MONO, monoFont, popoverShadow, token } from "../theme";
import {
  filterSnippets,
  partitionTrds,
  resolveSnippetPreviewTemplate,
  snippetMark,
  type SnippetStatusFilter,
} from "./snippetLogic";
import type {
  SnippetDetailPayload,
  SnippetSummaryItem,
  TrdDetailPayload,
  TrdSummaryItem,
} from "./types";
import { runSnippetVerifyJob } from "./verifyJob";

import { anchorOrigin, colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, overlayTransform, overlayTransition, popupEndingStyle, popupStartingStyle, RADIUS, ROW, SPACE, TYPE, type AnchorPlacement } from "../tokens";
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
  const deleteSnippetTarget = signal<SnippetSummaryItem | undefined>(undefined);
  const deleteTrdTarget = signal<TrdSummaryItem | undefined>(undefined);
  const snippetListMotion = createListMotion();
  // Watch the unfiltered list: typing in the search box must stay a 1-frame swap, not a structural animation.
  snippetListMotion.watchKeys(() => snippetList().map((s) => s.slug));

  function loadLists(): boolean {
    if (!info().root) return false;
    const snipsRes = preview.listSnippets();
    if (snipsRes.ok && snipsRes.data) {
      snippetList.set(snipsRes.data.snippets ?? []);
      allTags.set(snipsRes.data.tags ?? []);
    }
    const trdsRes = preview.listTrds();
    if (trdsRes.ok) {
      trdList.set(trdsRes.trds ?? []);
    }
    return snipsRes.ok && trdsRes.ok;
  }

  const rev = activeRevision(() => props.active);
  const workspaceRoot = computed(() => info().root);

  activeStampedEffect(
    () => props.active,
    () => `${workspaceRoot()}|${rev()}|${snippetsRevision()}`,
    () => loadLists(),
  );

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
      showErrorToast(res, { fallbackKey: "snippets.error.deleteFailed" });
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
      showErrorToast(res, { fallbackKey: "snippets.error.deleteFailed" });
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
              placement="tab"
              icon="codeXml"
              title={t("snippets.emptyTitle")}
              hint={info().readOnly ? t("common.readOnlyWorkspaceHint") : t("snippets.emptyDesc")}
              action={
                info().readOnly ? undefined : (
                  <Btn
                    variant="primary"
                    icon="plus"
                    label={t("snippets.newSnippet")}
                    onPress={() => openNewSnippetModal()}
                  />
                )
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
                        <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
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
                          <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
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
                          const isFailed = () => s().hasCode && s().status === "failed";
                          return (
                            <View
                              testID={`snippet-row-${s().slug}`}
                              onPress={(e) => {
                                selectedSnippetSlug.set(s().slug);
                                if (e.clickCount >= 2) openSnippetStudio(s().slug);
                              }}
                              onContextMenu={(e) => {
                                const cur = s();
                                selectedSnippetSlug.set(cur.slug);
                                const ro = info().readOnly;
                                void DesktopMenu.popup(
                                  [
                                    {
                                      label: ro ? t("common.view") : t("common.edit"),
                                      onSelect: () => openSnippetStudio(cur.slug),
                                    },
                                    {
                                      label: t("snippets.action.copySingleFile"),
                                      disabled: !cur.hasCode,
                                      onSelect: () => {
                                        const res = preview.bundleSnippet(cur.slug, false);
                                        if (res.ok && res.bundle?.code) {
                                          void Clipboard.writeText(res.bundle.code);
                                        } else if (res.error) {
                                          showErrorToast(res);
                                        }
                                      },
                                    },
                                    {
                                      label: t("snippets.action.verify"),
                                      disabled: ro || !cur.hasCode,
                                      onSelect: () => {
                                        runSnippetVerifyJob({
                                          mode: "single",
                                          slug: cur.slug,
                                          force: true,
                                          onStart: () => {},
                                          onFinish: () => bumpSnippetsRevision(),
                                        });
                                      },
                                    },
                                    {
                                      label: t("common.revealInFolder"),
                                      onSelect: () => void preview.revealInFolder(`snippets/${cur.slug}`),
                                    },
                                    { type: "separator" },
                                    {
                                      label: t("common.delete"),
                                      disabled: ro,
                                      destructive: true,
                                      onSelect: () => deleteSnippetTarget.set(cur),
                                    },
                                  ],
                                  e.pagePosition,
                                );
                              }}
                              class={selected() ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                              style={{
                                minHeight: ROW.list,
                                paddingVertical: SPACE[6],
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
                            <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                              <TruncText
                                style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, numberOfLines: 1, textOverflow: "ellipsis" }}
                                class="text-foreground"
                              >
                                {s().title}
                              </TruncText>
                              <If when={isFailed()}>
                                <Text
                                  style={{ fontSize: FONT_SIZE.caption, numberOfLines: 1 }}
                                  class="text-destructive"
                                >
                                  {t("snippets.status.failed")}
                                </Text>
                              </If>
                            </View>
                            <If when={isFailed()}>
                              <StatusMark
                                kind={snippetMark(s().status, s().hasCode)}
                                tooltip={tip(t("snippets.status.failed"))}
                              />
                            </If>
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

      {/* Sub-view 2: 手册 (S6: two columns — outline + fit-width preview; header title is the switcher dropdown) */}
      <If when={snippetsSubTab() === "trds"}>
        <If
          when={trdList().length > 0}
          else={
            <EmptyState
              placement="tab"
              icon="bookOpen"
              title={t("snippets.trd.emptyTitle")}
              hint={info().readOnly ? t("common.readOnlyWorkspaceHint") : t("snippets.trd.emptyDesc")}
              action={
                info().readOnly ? undefined : (
                  <Btn
                    variant="primary"
                    icon="plus"
                    label={t("snippets.newTrd")}
                    onPress={() => newTrdModalOpen.set(true)}
                  />
                )
              }
            />
          }
        >
          <View style={{ flex: 1, minHeight: 0 }}>
            <If when={!!selectedTrdId()}>
              <TrdDetailPane
                id={selectedTrdId()!}
                allTrds={trdList()}
                allSnippets={snippetList()}
                active={props.active && snippetsSubTab() === "trds"}
                onSelectTrd={(nextId) => selectedTrdId.set(nextId)}
                onNewTrd={() => newTrdModalOpen.set(true)}
                onRequestDelete={(item) => deleteTrdTarget.set(item)}
              />
            </If>
          </View>
        </If>
      </If>

      {/* Delete Snippet confirm modal */}
      <ConfirmDeleteModal
        open={deleteSnippetTarget() !== undefined}
        onClose={() => deleteSnippetTarget.set(undefined)}
        testID="snippet-delete-modal"
        confirmTestID="snippet-delete-confirm"
        title={t("snippets.deleteTitle")}
        description={deleteSnippetTarget() ? t("snippets.deleteDesc", { title: deleteSnippetTarget()!.title }) : ""}
        onConfirm={confirmDeleteSnippet}
      />

      {/* Delete TRD confirm modal */}
      <ConfirmDeleteModal
        open={deleteTrdTarget() !== undefined}
        onClose={() => deleteTrdTarget.set(undefined)}
        testID="trd-delete-modal"
        confirmTestID="trd-delete-confirm"
        title={t("snippets.trd.deleteTitle")}
        description={deleteTrdTarget() ? t("snippets.trd.deleteDesc", { name: deleteTrdTarget()!.name }) : ""}
        onConfirm={confirmDeleteTrd}
      />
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
  const copiedFlag = createTransientFlag(1500);
  let canvasCtrl: CanvasController | undefined;

  function load(s: string): boolean {
    const res = preview.loadSnippet(s);
    payload.set(res.ok ? (res.data ?? undefined) : undefined);
    const trdsRes = preview.listTrds();
    const trds = trdsRes.ok ? (trdsRes.trds ?? []) : [];
    previewTemplate.set(resolveSnippetPreviewTemplate(s, trds, "trd-compact"));
    return res.ok && trdsRes.ok;
  }

  const rev = activeRevision(() => props.active);
  let lastLoadedSlug = "";
  activeStampedEffect(
    () => props.active,
    () => `${props.slug}|${rev()}|${snippetsRevision()}`,
    () => {
      const s = props.slug;
      const changed = s !== lastLoadedSlug;
      lastLoadedSlug = s;
      if (changed) detailTab.set("code");
      const ok = load(s);
      if (!changed) {
        canvasCtrl?.compile();
      }
      return ok;
    },
  );

  function copyBundled() {
    const res = preview.bundleSnippet(props.slug, false);
    if (res.ok && res.bundle?.code) {
      void Clipboard.writeText(res.bundle.code);
      copiedFlag.trigger();
    } else if (res.error) {
      showErrorToast(res);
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
  const mark = computed(() => {
    const p = payload();
    return p ? snippetMark(p.status, Boolean(p.detail.code)) : "none";
  });

  const deps = () => detail()?.reverseRefs?.deps ?? [];
  const reverseDeps = () => detail()?.reverseRefs?.reverseDeps ?? [];
  const relatedProblems = () => detail()?.reverseRefs?.relatedProblems ?? [];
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
        return { docUid: res.docs[0].docUid };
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

  const { hasActivated: notesActivated, scheme: notesScheme } = useActiveTextViewScheme(
    () => props.active && detailTab() === "notes",
  );
  const notesRender = computed(() => payload()?.notesRender ?? null);
  const noteBlocks = computed(() => (notesRender()?.blocks ?? []) as TextViewDocument["blocks"]);
  const noteFootnotes = computed(() => (notesRender()?.footnotes ?? []) as NonNullable<TextViewDocument["footnotes"]>);

  const moreEntries = computed((): MenuEntry[] => [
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
              detail()!.meta.timeComplexity ||
              detail()!.meta.spaceComplexity) ? (
              <>
                <If when={!!detail()!.meta.timeComplexity}>
                  <Chip label={detail()!.meta.timeComplexity!} />
                </If>
                <If when={!!detail()!.meta.spaceComplexity}>
                  <Chip label={detail()!.meta.spaceComplexity!} />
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
              <If when={hasCode()}>
                <Btn
                  testID="snippet-verify-btn"
                  variant="outline"
                  icon="play"
                  label={verifying() ? t("snippets.action.verifying") : t("snippets.action.verify")}
                  disabled={verifying()}
                  onPress={runVerify}
                  style={{ minWidth: 96 }}
                />
                <Btn
                  testID="snippet-copy-single-file-btn"
                  variant="outline"
                  icon={copiedFlag.active() ? "check" : "copy"}
                  label={copiedFlag.active() ? t("snippets.action.copied") : t("snippets.action.copySingleFile")}
                  onPress={copyBundled}
                  style={{ minWidth: 108 }}
                />
              </If>
              <Btn
                testID="snippet-edit-btn"
                variant="primary"
                icon="pencil"
                label={t("common.edit")}
                onPress={() => openSnippetStudio(props.slug)}
              />
              <AppMenu
                align="end"
                entries={moreEntries()}
                onSelect={(id) => {
                  if (id === "reveal") void preview.revealInFolder(`snippets/${props.slug}`);
                  else if (id === "delete" && detail()) {
                    props.onRequestDelete({
                      slug: props.slug,
                      title: detail()!.meta.title,
                      tags: detail()!.meta.tags ?? [],
                      hasCode: hasCode(),
                      hasNotes: Boolean(detail()!.notes),
                      verifyCount: (detail()!.meta.verify ?? []).length,
                      deps: deps(),
                      codeLines: 0,
                      status: payload()!.status,
                      reverseDeps: reverseDeps(),
                      relatedProblems: relatedProblems(),
                    });
                  }
                }}
                trigger={<MoreTrigger />}
              />
            </>
          }
        />

        {/* S-6: Compact inline relation row directly under header (hidden when empty) */}
        <If when={hasRelations()}>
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
            <If when={deps().length > 0}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                  {t("snippets.section.deps")}
                </Text>
                <Each of={deps()} key={(id) => id}>
                  {(id) => <Chip label={titleOf(id())} onPress={() => props.onJumpSnippet(id())} />}
                </Each>
              </View>
            </If>
            <If when={reverseDeps().length > 0}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                  {t("snippets.section.reverseDeps")}
                </Text>
                <Each of={reverseDeps()} key={(id) => id}>
                  {(id) => <Chip label={titleOf(id())} onPress={() => props.onJumpSnippet(id())} />}
                </Each>
              </View>
            </If>
            <If when={relatedProblems().length > 0}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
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
                        onPress={() => goSettings("extensions")}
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
                  <If when={notesActivated()}>
                    <View testID="snippet-notes-rendered" style={{ maxWidth: 720, width: "100%" }}>
                      <Each of={[notesScheme()]} key={(k) => k}>
                        {() => (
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
                        )}
                      </Each>
                    </View>
                  </If>
                </Scroll>
              </If>
            }
          >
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

/** P4: Canonical action hierarchy for SnippetDetailPane (Templates) and TrdDetailPane (TRD). */
export const SNIPPET_DETAIL_ACTIONS = {
  copyVariant: "outline" as const,
  editVariant: "primary" as const,
  order: ["verify", "copy", "edit", "more"] as const,
  trdEditVariant: "primary" as const,
  trdOrder: ["edit", "more"] as const,
};

/** Builds the S6 header switcher dropdown entries for TRDs (active, archived, then `+ 新建手册`). */
export function buildTrdSwitcherEntries(
  trds: readonly TrdSummaryItem[],
  activeId: string,
  readOnly: boolean,
  labels: { archived: string; newTrd: string },
): MenuEntry[] {
  const parts = partitionTrds(trds);
  const out: MenuEntry[] = parts.active.map((trd) => ({
    id: `trd:${trd.id}`,
    label: trd.name,
    checked: trd.id === activeId,
  }));
  if (parts.archived.length > 0) {
    if (out.length > 0) out.push({ separator: true, id: "sep-archived" });
    out.push({ header: true, id: "hdr-archived", label: labels.archived });
    for (const trd of parts.archived) {
      out.push({
        id: `trd:${trd.id}`,
        label: trd.name,
        checked: trd.id === activeId,
      });
    }
  }
  out.push({ separator: true, id: "sep-new-trd" });
  out.push({
    id: "__new__",
    label: labels.newTrd,
    icon: "plus",
    disabled: readOnly,
  });
  return out;
}

function TrdDetailPane(props: {
  id: string;
  allTrds: readonly TrdSummaryItem[];
  allSnippets: readonly SnippetSummaryItem[];
  active: boolean;
  onSelectTrd: (id: string) => void;
  onNewTrd: () => void;
  onRequestDelete: (item: TrdSummaryItem) => void;
}) {
  const payload = signal<TrdDetailPayload | undefined>(undefined);
  const rev = activeRevision(() => props.active);
  let canvasCtrl: CanvasController | undefined;

  let lastTrdId = "";
  activeStampedEffect(
    () => props.active,
    () => `${props.id}|${rev()}|${snippetsRevision()}`,
    () => {
      const id = props.id;
      const changed = id !== lastTrdId;
      lastTrdId = id;
      const trdRes = preview.loadTrd(id);
      payload.set(trdRes.ok ? (trdRes.data ?? undefined) : undefined);
      if (!changed) {
        canvasCtrl?.compile();
      }
      return trdRes.ok;
    },
  );

  const detail = () => payload()?.detail;
  const frozen = () => Boolean(detail()?.meta.frozen);
  const archived = () => Boolean(detail()?.meta.archived);
  const chapters = () => detail()?.meta.chapters ?? [];
  const itemCount = () => chapters().reduce((acc, c) => acc + (c.items ?? []).length, 0);
  const chapterSummary = () =>
    t("snippets.trd.chapterCount", {
      chapters: chapters().length,
      items: itemCount(),
    });

  const switcherEntries = computed<MenuEntry[]>(() =>
    buildTrdSwitcherEntries(props.allTrds, props.id, info().readOnly, {
      archived: t("snippets.trd.archived"),
      newTrd: t("snippets.newTrd"),
    }),
  );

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
      showErrorToast(res, { fallbackKey: "snippets.error.actionFailed" });
      return;
    }
    bumpSnippetsRevision();
  }

  const moreEntries = computed((): MenuEntry[] => [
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
          <AppMenu
            align="start"
            minWidth={220}
            entries={switcherEntries()}
            onSelect={(selected) => {
              if (selected === "__new__") props.onNewTrd();
              else if (selected.startsWith("trd:")) props.onSelectTrd(selected.slice(4));
            }}
            trigger={
              <View
                testID="trd-switcher"
                tooltip={tip(chapterSummary())}
                class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                style={{
                  height: CONTROL.md,
                  maxWidth: 320,
                  paddingHorizontal: SPACE[8],
                  borderRadius: RADIUS.sm,
                  flexDirection: "row",
                  alignItems: "center",
                  gap: SPACE[6],
                  ...colorTransition(),
                }}
              >
                <Text
                  style={{ ...TYPE.title, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                  class="text-foreground"
                >
                  {detail()?.meta.name ?? props.id}
                </Text>
                <Icon name="chevronDown" size="sm" tone="muted-foreground" />
              </View>
            }
          />
        }
        title=""
        badge={
          frozen() ? (
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
              <Lock closed size="sm" />
              <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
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
                <Text style={{ fontSize: FONT_SIZE.body, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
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
                    chapterCount: chapters().length,
                    itemCount: itemCount(),
                    chapters: chapters(),
                  });
                }
              }}
              trigger={<MoreTrigger />}
            />
          </>
        }
      />

      {/* S6: Two columns — left chapter outline (count in footer) + right fit-width compiled book PDF preview */}
      <ResizablePanelGroup handleClass="bg-border w-px group-hover:bg-primary/50 group-active:bg-primary transition-colors">
        <ResizablePanel size={248} minSize={180} maxSize={360}>
          <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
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
                              testID={`trd-outline-row-${slug()}`}
                              onContextMenu={(e) => {
                                const curSlug = slug();
                                const curMeta = meta();
                                void DesktopMenu.popup(
                                  [
                                    {
                                      label: t("snippets.trd.openSnippet"),
                                      disabled: !curMeta,
                                      onSelect: () => openSnippetStudio(curSlug),
                                    },
                                    {
                                      label: t("snippets.trd.editHandbook"),
                                      onSelect: () => openTrdStudio(props.id),
                                    },
                                    {
                                      label: t("common.revealInFolder"),
                                      disabled: !curMeta,
                                      onSelect: () => void preview.revealInFolder(`snippets/${curSlug}`),
                                    },
                                  ],
                                  e.pagePosition,
                                );
                              }}
                              class="hover:bg-muted"
                              style={{
                                height: CONTROL.sm,
                                paddingLeft: SPACE[6],
                                paddingRight: SPACE[6],
                                borderRadius: RADIUS.xs,
                                flexDirection: "row",
                                alignItems: "center",
                                gap: SPACE[6],
                                ...colorTransition(),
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
                                <Icon name={meta()!.hasCode ? "code" : "sigma"} size="sm" tone="muted-foreground" />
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
            <View
              testID="trd-outline-footer"
              style={{
                paddingHorizontal: SPACE[16],
                paddingVertical: SPACE[8],
                borderTopWidth: 1,
                flexShrink: 0,
              }}
              class="border-border"
            >
              <Text
                style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }}
                class="text-muted-foreground"
              >
                {chapterSummary()}
              </Text>
            </View>
          </View>
        </ResizablePanel>

        <ResizablePanel minSize={320}>
          <PreviewCanvas
            request={trdPreviewRequest}
            controller={(c) => {
              canvasCtrl = c;
            }}
            hud
            active={props.active}
          />
        </ResizablePanel>
      </ResizablePanelGroup>
    </View>
  );
}

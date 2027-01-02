// Source manager for Info Hub (`docs/specs/info/hub.md` §8.4, `9a-polish.md` P-3 / P-4 / P-7,
// Phase 9D §4.5). One flat dialog: the kind switch at the top (preselected by the segment it was
// opened from) picks both what the add row adds and which sources the list below shows — the
// user's and the plugins' — in one fixed-height list whose rows stay live (sync state,
// plain-language failure reason). OPML sits in the footer menu next to 「获取更多」. The dialog
// never changes height as sources come and go or as the kind switches.

import { cleanup, computed, effect, Scroll, signal, Text, View } from "nsh";
import { Input, Switch } from "nsh/base";
import { locale, resolveLocalized, t } from "../i18n";
import { ErrorDisplay } from "../ErrorDisplay";
import type { UiError } from "../errors";
import { Btn, FOCUS_RING, IconBtn, Segmented, tip, TruncText } from "../kit";
import { toUiError } from "../logic";
import { AppMenu, type MenuEntry } from "../Menu";
import { ConfirmDeleteModal, DialogHeader, Modal } from "../Modal";
import { boardFocusContestId } from "./infoStore";
import { preview } from "../store/bridge";
import { cardFadeImage } from "../theme";
import { showErrorToast, showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import type { InfoSourceJs } from "xcpc-workstation/native";
import {
  classifySyncError,
  formatRelativeTime,
  isBoardSourceKind,
  isFeedSourceKind,
  isNativeSource,
  siteOriginKey,
  type BoardSourceKindInput,
} from "./infoLogic";
import { requestSiteIcons, SiteIcon } from "./SiteIcon";

export type AddMode = "feed" | "nav" | "board";

/** Height of the source list: the dialog keeps one size however many sources there are. */
const LIST_HEIGHT = 300;
/** The board kind row (format switch, local import) under the add row; the list gives it room. */
const BOARD_ROW = CONTROL.sm + SPACE[6];
/** The list's bottom edge fades out instead of cutting a row in half. */
const LIST_FADE = SPACE[24];

function sourceKindOf(src: InfoSourceJs): AddMode {
  return isFeedSourceKind(src.kind) ? "feed" : isBoardSourceKind(src.kind) ? "board" : "nav";
}

export function syncFailureText(message: string | null | undefined, kind?: InfoSourceJs["kind"]): string {
  switch (classifySyncError(message)) {
    case "not_feed":
      return kind && isBoardSourceKind(kind)
        ? t("info.sources.error.notBoard")
        : t("info.sources.error.notFeed");
    case "not_found":
      return t("info.sources.error.notFound");
    case "timeout":
      return t("info.sources.error.timeout");
    case "too_large":
      return t("info.sources.error.tooLarge");
    case "unavailable":
      return t("info.sources.error.unavailable");
    default:
      return t("info.sources.error.other");
  }
}

function parseKeywordList(raw: string): string[] {
  return raw
    .split(/[,，;\n]/)
    .map((s) => s.trim())
    .filter(Boolean);
}

function SourceRow(props: {
  source: () => InfoSourceJs;
  syncing: boolean;
  onSync: () => void;
  onToggle: (next: boolean) => void;
  onRename: (name: string) => void;
  onSaveFilter: (excludeKeywords: string[], includeKeywords: string[]) => void;
  onRemove: () => void;
}) {
  const src = props.source;
  const renaming = signal(false);
  const draft = signal("");
  const filtering = signal(false);
  const excludeDraft = signal("");
  const includeDraft = signal("");
  const name = () => resolveLocalized(src().name, locale());
  const native = () => isNativeSource(src());
  const isFeed = () => isFeedSourceKind(src().kind);
  const hasFilter = () => {
    const f = src().filter;
    return Boolean((f?.excludeKeywords?.length ?? 0) > 0 || (f?.includeKeywords?.length ?? 0) > 0);
  };
  const status = () => {
    const s = src();
    if (s.lastError && s.consecutiveFailures > 0) return { text: syncFailureText(s.lastError, s.kind), error: true };
    if (s.lastSyncedAt) return { text: t("info.sources.lastSynced", { time: formatRelativeTime(s.lastSyncedAt, locale()) }), error: false };
    return { text: t("info.sources.neverSynced"), error: false };
  };
  const menu = computed((): MenuEntry[] => [
    { id: "rename", label: t("info.sources.rename"), icon: "pencil" },
    { id: "remove", label: t("common.delete"), icon: "trash", destructive: true },
  ]);

  function commitRename() {
    const next = draft().trim();
    renaming.set(false);
    if (next && next !== name()) props.onRename(next);
  }

  function toggleFilterEditor() {
    if (!filtering()) {
      excludeDraft.set((src().filter?.excludeKeywords ?? []).join(", "));
      includeDraft.set((src().filter?.includeKeywords ?? []).join(", "));
    }
    filtering.set(!filtering());
  }

  function saveFilter() {
    props.onSaveFilter(parseKeywordList(excludeDraft()), parseKeywordList(includeDraft()));
    filtering.set(false);
  }

  function clearFilter() {
    excludeDraft.set("");
    includeDraft.set("");
    props.onSaveFilter([], []);
    filtering.set(false);
  }

  return (
    <View testID={`info-source-row-${src().id}`}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12], height: 52, paddingHorizontal: SPACE[4] }}>
        <SiteIcon size={24} title={name()} seed={src().url ?? name()} iconKey={siteOriginKey(src().url)} fallbackIcon="rss" />
        <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
          <If
            when={renaming()}
            else={
              <TruncText
                style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }}
                class={src().enabled ? "text-foreground" : "text-muted-foreground"}
              >
                {name()}
              </TruncText>
            }
          >
            <View
              class={`bg-card border border-primary ${FOCUS_RING}`}
              style={{ height: CONTROL.sm, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[6], justifyContent: "center" }}
            >
              <Input
                testID={`info-source-edit-name-${src().id}`}
                autoFocus
                value={draft()}
                onChange={(e) => draft.set(e.value)}
                onSubmit={commitRename}
                onBlur={commitRename}
                class="bg-transparent text-foreground"
                style={{ height: CONTROL.sm - 4, fontSize: FONT_SIZE.body }}
              />
            </View>
          </If>
          <TruncText style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class={status().error ? "text-destructive" : "text-muted-foreground"}>
            {status().text}
          </TruncText>
        </View>

        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>
          {isFeed() ? (
            <IconBtn
              testID={`info-source-filter-${src().id}`}
              size="sm"
              icon="slidersHorizontal"
              tone={hasFilter() || filtering() ? "primary" : "muted-foreground"}
              tooltip={tip(t("info.sources.filter"))}
              onPress={toggleFilterEditor}
            />
          ) : null}
          <IconBtn
            testID={`info-source-sync-${src().id}`}
            size="sm"
            icon="refreshCw"
            tone="muted-foreground"
            disabled={!src().enabled || props.syncing}
            tooltip={tip(t("info.sources.syncNow"))}
            onPress={props.onSync}
          />
          <View style={{ width: CONTROL.sm, opacity: native() ? 1 : 0 }}>
            <AppMenu
              entries={menu()}
              align="end"
              minWidth={140}
              onSelect={(id) => {
                if (id === "rename") {
                  draft.set(name());
                  renaming.set(true);
                } else if (id === "remove") {
                  props.onRemove();
                }
              }}
              trigger={<IconBtn testID={`info-source-more-${src().id}`} size="sm" icon="ellipsis" tone="muted-foreground" tooltip={tip(t("common.more"))} disabled={!native()} />}
            />
          </View>
          <Switch
            testID={`info-source-toggle-${src().id}`}
            checked={src().enabled}
            onChange={(e) => props.onToggle(e.checked)}
            trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
            thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
          />
        </View>
      </View>

      <If when={filtering() && isFeed()}>
        <View
          testID={`info-source-filter-panel-${src().id}`}
          class="bg-muted/40"
          style={{
            marginHorizontal: SPACE[4],
            marginBottom: SPACE[8],
            padding: SPACE[12],
            borderRadius: RADIUS.sm,
            gap: SPACE[8],
          }}
        >
          <View style={{ gap: SPACE[4] }}>
            <Text style={TYPE.caption} class="text-secondary-foreground">
              {t("info.sources.filterExclude")}
            </Text>
            <View
              class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
              style={{ height: CONTROL.sm, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
            >
              <Input
                testID={`info-source-filter-exclude-${src().id}`}
                value={excludeDraft()}
                placeholder={t("info.sources.filterExcludePlaceholder")}
                onChange={(e) => excludeDraft.set(e.value)}
                onSubmit={saveFilter}
                class="bg-transparent text-foreground placeholder:text-muted-foreground"
                style={{ height: CONTROL.sm - 4, fontSize: FONT_SIZE.caption }}
              />
            </View>
          </View>

          <View style={{ gap: SPACE[4] }}>
            <Text style={TYPE.caption} class="text-secondary-foreground">
              {t("info.sources.filterInclude")}
            </Text>
            <View
              class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
              style={{ height: CONTROL.sm, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
            >
              <Input
                testID={`info-source-filter-include-${src().id}`}
                value={includeDraft()}
                placeholder={t("info.sources.filterIncludePlaceholder")}
                onChange={(e) => includeDraft.set(e.value)}
                onSubmit={saveFilter}
                class="bg-transparent text-foreground placeholder:text-muted-foreground"
                style={{ height: CONTROL.sm - 4, fontSize: FONT_SIZE.caption }}
              />
            </View>
          </View>

          <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
            <Text style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro, flex: 1 }} class="text-muted-foreground">
              {t("info.sources.filterHint")}
            </Text>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
              {hasFilter() ? (
                <Btn size="sm" variant="ghost" label={t("info.sources.filterClear")} onPress={clearFilter} />
              ) : null}
              <Btn size="sm" variant="ghost" label={t("common.cancel")} onPress={() => filtering.set(false)} />
              <Btn
                testID={`info-source-filter-save-${src().id}`}
                size="sm"
                variant="primary"
                label={t("info.action.save")}
                onPress={saveFilter}
              />
            </View>
          </View>
        </View>
      </If>
    </View>
  );
}

export function SourceManagerModal(props: {
  open: boolean;
  /** Which kind the add row starts on: the view the dialog was opened from. */
  initialMode: AddMode;
  onClose: () => void;
  sources: InfoSourceJs[];
  onChanged: () => void;
  /** 「获取更多」: the shared install dialog for the selected kind. */
  onGetMore: (mode: AddMode) => void;
}) {
  const addMode = signal<AddMode>(props.initialMode);
  const boardKind = signal<BoardSourceKindInput>("auto");
  const urlInput = signal("");
  const formError = signal<{ error: UiError; fallbackText?: string } | undefined>(undefined);
  const busyIds = signal<ReadonlySet<string>>(new Set());
  const pendingRemove = signal<InfoSourceJs | null>(null);
  let suppressModalClose = false;
  let suppressModalCloseTimer: ReturnType<typeof setTimeout> | undefined;
  const dismissRemoveModal = () => {
    suppressModalClose = true;
    clearTimeout(suppressModalCloseTimer);
    pendingRemove.set(null);
    suppressModalCloseTimer = setTimeout(() => {
      suppressModalClose = false;
    }, 50);
  };
  cleanup(() => clearTimeout(suppressModalCloseTimer));

  effect(() => {
    if (props.open) {
      addMode.set(props.initialMode);
      boardKind.set("auto");
      requestSiteIcons(props.sources.map((s) => siteOriginKey(s.url)));
    } else {
      formError.set(undefined);
      urlInput.set("");
      pendingRemove.set(null);
    }
  });

  // Only the selected kind; the user's own sources first, then the plugins'.
  const ordered = computed(() => {
    const ofKind = props.sources.filter((s) => sourceKindOf(s) === addMode());
    return [...ofKind.filter(isNativeSource), ...ofKind.filter((s) => !isNativeSource(s))];
  });

  async function syncOne(id: string) {
    if (busyIds().has(id)) return;
    busyIds.set(new Set([...busyIds(), id]));
    try {
      await preview.infoSyncAsync(id, true);
      props.onChanged();
    } finally {
      const next = new Set(busyIds());
      next.delete(id);
      busyIds.set(next);
    }
  }

  function handleAdd() {
    const rawUrl = urlInput().trim();
    if (!rawUrl) {
      formError.set({
        error: {},
        fallbackText:
          addMode() === "feed"
            ? t("info.sources.feedUrlRequired")
            : addMode() === "board"
              ? t("info.sources.boardUrlRequired")
              : t("info.sources.navUrlRequired"),
      });
      return;
    }
    formError.set(undefined);
    const res =
      addMode() === "feed"
        ? preview.infoAddFeedSource(rawUrl, null, null)
        : addMode() === "board"
          ? preview.infoAddBoardSource(rawUrl, boardKind() === "auto" ? null : boardKind(), null, null)
          : preview.infoAddNavSource(rawUrl, null, null);
    if (!res.ok) {
      formError.set({ error: toUiError(res) });
      return;
    }
    urlInput.set("");
    props.onChanged();
    if (res.source?.id) void syncOne(res.source.id);
  }

  async function handleImportLocalBoard(pickFolder: boolean) {
    const res = await preview.infoImportLocalBoardDialog(pickFolder, {
      title: pickFolder ? t("info.board.dialog.importFolderTitle") : t("info.board.dialog.importFileTitle"),
      buttonLabel: t("info.board.dialog.importButton"),
      filterLabel: t("info.board.dialog.importFilter"),
    });
    if (!res.ok) {
      if (res.code !== "cancelled") showErrorToast(res, { context: t("info.board.importLocal") });
      return;
    }
    const imported = res.contest;
    showToast({ tone: "success", text: t("info.board.imported", { title: imported?.title ?? "" }) });
    props.onChanged();
    if (imported?.id) boardFocusContestId.set(imported.id);
    props.onClose();
  }

  const importBoardEntries = computed((): MenuEntry[] => [
    { id: "file", label: t("info.board.importFile"), icon: "fileText" },
    { id: "folder", label: t("info.board.importFolder"), icon: "folderOpen" },
  ]);

  function handleClearBoardCache() {
    const res = preview.infoClearBoardCache();
    if (!res.ok) {
      showErrorToast(res, { context: t("info.sources.clearBoardCache") });
      return;
    }
    const removed = res.removed ?? 0;
    showToast({
      tone: "success",
      text:
        removed > 0
          ? t("info.sources.boardCacheCleared", { count: removed })
          : t("info.sources.boardCacheAlreadyEmpty"),
    });
    props.onChanged();
  }

  function handleToggleEnabled(src: InfoSourceJs, next: boolean) {
    const res = preview.infoUpdateSource(src.id, null, null, next);
    if (!res.ok) {
      showErrorToast(res, { context: t("info.sources.title") });
      return;
    }
    props.onChanged();
  }

  function handleRename(src: InfoSourceJs, name: string) {
    const res = preview.infoUpdateSource(src.id, name, null, null);
    if (!res.ok) {
      showErrorToast(res, { context: t("info.sources.rename") });
      return;
    }
    props.onChanged();
  }

  function handleSaveFilter(src: InfoSourceJs, excludeKeywords: string[], includeKeywords: string[]) {
    const res = preview.infoSetSourceFilter(src.id, excludeKeywords, includeKeywords);
    if (!res.ok) {
      showErrorToast(res, { context: t("info.sources.filter") });
      return;
    }
    props.onChanged();
  }

  function handleRemove(src: InfoSourceJs) {
    const res = preview.infoRemoveSource(src.id);
    if (!res.ok) {
      showErrorToast(res, { context: t("common.delete") });
      return;
    }
    props.onChanged();
  }

  async function handleImportOpml() {
    const res = await preview.infoImportOpmlDialog({
      title: t("info.sources.dialog.importOpmlTitle"),
      buttonLabel: t("info.sources.dialog.importOpmlButton"),
      filterLabel: t("info.sources.dialog.importOpmlFilter"),
    });
    if (!res.ok) {
      if (res.code !== "cancelled") showErrorToast(res, { context: t("info.sources.importOpml") });
      return;
    }
    const report = res.report;
    const addedCount = report?.added?.length ?? 0;
    const skipped = report?.skippedDuplicates ?? 0;
    showToast({
      tone: "success",
      text:
        skipped > 0
          ? t("info.sources.opmlImportedWithSkipped", { added: addedCount, skipped })
          : t("info.sources.opmlImported", { added: addedCount }),
    });
    props.onChanged();
    if (addedCount > 0) void preview.infoSyncAsync(null, false).then(() => props.onChanged());
  }

  async function handleExportOpml() {
    const res = await preview.infoExportOpmlDialog("XCPC Workstation Feeds", "xcpc-feeds.opml", {
      title: t("info.sources.dialog.exportOpmlTitle"),
      buttonLabel: t("info.sources.dialog.exportOpmlButton"),
      filterLabel: t("info.sources.dialog.exportOpmlFilter"),
    });
    if (!res.ok) {
      if (res.code !== "cancelled") showErrorToast(res, { context: t("info.sources.exportOpml") });
      return;
    }
    showToast({ tone: "success", text: t("info.sources.opmlExported") });
  }

  const moreEntries = computed((): MenuEntry[] => [
    { id: "import", label: t("info.sources.importOpml"), icon: "upload" },
    { id: "export", label: t("info.sources.exportOpml"), icon: "download" },
    { id: "clearBoardCache", label: t("info.sources.clearBoardCache"), icon: "trash" },
  ]);

  return (
    <>
      <Modal
        open={props.open}
        onClose={() => {
          if (pendingRemove() || suppressModalClose) return;
          props.onClose();
        }}
        width={600}
        testID="info-source-manager-modal"
      >
      <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
          <View style={{ flex: 1 }}>
            <DialogHeader icon="slidersHorizontal" title={t("info.sources.title")} />
          </View>
          <IconBtn icon="x" tone="muted-foreground" tooltip={tip(t("common.close"))} onPress={props.onClose} />
        </View>

        <View style={{ gap: SPACE[6], position: "relative" }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <Segmented
              autoWidth
              items={[
                { value: "feed" as const, label: t("info.sources.kindFeed"), testID: "info-add-mode-feed" },
                { value: "nav" as const, label: t("info.sources.kindNav"), testID: "info-add-mode-nav" },
                { value: "board" as const, label: t("info.sources.kindBoard"), testID: "info-add-mode-board" },
              ]}
              value={addMode()}
              onChange={(v) => {
                addMode.set(v);
                formError.set(undefined);
              }}
            />
            <View
              class={`bg-card border ${formError() ? "border-destructive" : "border-border"} focus-within:border-primary ${FOCUS_RING}`}
              style={{ flex: 1, height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center", ...colorTransition() }}
            >
              <Input
                testID="info-source-url-input"
                value={urlInput()}
                placeholder={
                  addMode() === "feed"
                    ? t("info.sources.feedUrlPlaceholder")
                    : addMode() === "board"
                      ? t("info.sources.boardUrlPlaceholder")
                      : t("info.sources.navUrlPlaceholder")
                }
                onChange={(e) => {
                  urlInput.set(e.value);
                  if (formError()) formError.set(undefined);
                }}
                onSubmit={handleAdd}
                class="bg-transparent text-foreground placeholder:text-muted-foreground"
                style={{ height: CONTROL.sm, fontSize: FONT_SIZE.body }}
              />
            </View>
            <Btn testID="info-source-add-submit" variant="primary" label={t("info.sources.add")} onPress={handleAdd} />
          </View>
          {/* S15: always auto-detect board format (no format pills); keep local import button. */}
          <If when={addMode() === "board"}>
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: SPACE[6], height: CONTROL.sm }}>
              <AppMenu
                entries={importBoardEntries()}
                align="end"
                minWidth={240}
                onSelect={(id) => void handleImportLocalBoard(id === "folder")}
                trigger={<Btn testID="info-board-import-local" size="sm" variant="ghost" icon="upload" label={t("info.board.importLocal")} />}
              />
            </View>
          </If>
          {/* The error floats in the gap above the list: it never takes room or pushes the list. */}
          <View
            style={{
              position: "absolute",
              left: 0,
              right: 0,
              bottom: -LINE_HEIGHT.caption,
              height: LINE_HEIGHT.caption,
              pointerEvents: formError() ? "auto" : "none",
            }}
          >
            <ErrorDisplay
              testID="info-source-form-error"
              error={formError()?.error}
              fallbackKey="info.sources.urlInvalid"
              fallbackText={formError()?.fallbackText}
            />
          </View>
        </View>

        {/* Q6: no top/bottom borders on modal list; C10: per-tab empty state */}
        <View
          testID="info-source-list"
          style={{
            height: LIST_HEIGHT - (addMode() === "board" ? BOARD_ROW : 0),
            marginTop: SPACE[4],
            position: "relative",
          }}
        >
          <If
            when={ordered().length > 0}
            else={
              <View style={{ flex: 1, alignItems: "center", justifyContent: "center" }}>
                <Text style={TYPE.caption} class="text-muted-foreground">
                  {addMode() === "feed"
                    ? t("info.sources.emptyFeed")
                    : addMode() === "nav"
                      ? t("info.sources.emptyNav")
                      : t("info.sources.emptyBoard")}
                </Text>
              </View>
            }
          >
            <Scroll style={{ flex: 1 }}>
              <Each of={ordered()} key={(s) => s.id}>
                {(s) => (
                  <SourceRow
                    source={s}
                    syncing={busyIds().has(s().id)}
                    onSync={() => void syncOne(s().id)}
                    onToggle={(next) => handleToggleEnabled(s(), next)}
                    onRename={(name) => handleRename(s(), name)}
                    onSaveFilter={(exc, inc) => handleSaveFilter(s(), exc, inc)}
                    onRemove={() => pendingRemove.set(s())}
                  />
                )}
              </Each>
              <View style={{ height: LIST_FADE }} />
            </Scroll>
            <View
              style={{
                position: "absolute",
                left: 0,
                right: 0,
                bottom: 0,
                height: LIST_FADE,
                pointerEvents: "none",
                backgroundImage: cardFadeImage(),
              }}
            />
          </If>
        </View>

        {/* C10: explicit OPML buttons on feed tab only; S22: close via top-right × only */}
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
            <If when={addMode() === "feed"}>
              <Btn testID="info-sources-import-opml" variant="ghost" size="sm" icon="upload" label={t("info.sources.importOpml")} onPress={() => void handleImportOpml()} />
              <Btn testID="info-sources-export-opml" variant="ghost" size="sm" icon="download" label={t("info.sources.exportOpml")} onPress={() => void handleExportOpml()} />
            </If>
            <If when={addMode() === "board"}>
              <Btn testID="info-sources-clear-board-cache" variant="ghost" size="sm" icon="trash" label={t("info.sources.clearBoardCache")} onPress={handleClearBoardCache} />
            </If>
          </View>
          <Btn
            testID="info-sources-get-more"
            variant="outline"
            icon="download"
            label={t("info.sources.getMore")}
            onPress={() => {
              const mode = addMode();
              props.onClose();
              props.onGetMore(mode);
            }}
          />
        </View>
      </View>
    </Modal>
    <ConfirmDeleteModal
      open={props.open && Boolean(pendingRemove())}
      onClose={dismissRemoveModal}
      testID="info-source-remove-modal"
      confirmTestID="info-source-remove-confirm"
      cancelTestID="info-source-remove-cancel"
      title={pendingRemove() ? t("info.sources.removeTitle", { name: resolveLocalized(pendingRemove()!.name, locale()) }) : ""}
      description={t("info.sources.removeDesc")}
      onConfirm={() => {
        const target = pendingRemove();
        dismissRemoveModal();
        if (target) handleRemove(target);
      }}
    />
    </>
  );
}

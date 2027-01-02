// Cmd+1: the problem library (Phase 6D §8.1).
// Collapsible persistent group sidebar on the left, fixed ~440pt headerless problem list
// (40pt single-line rows, unified filter+sort popover, 28pt active filter chip bar, `+` split menu),
// multi-select floating batch bar, and right-hand reader-mode ProblemInspector / BatchInspector.

import { batch, cleanup, Clipboard, computed, effect, keymap, List, Scroll, signal, Text, View, type InputRef, type ListRef } from "nsh";
import {
  Editor,
  Popover,
  ResizablePanel,
  ResizablePanelGroup,
} from "nsh/base";
import { Menu as DesktopMenu } from "nsh/desktop";
import type { PreviewRequest } from "xcpc-workstation/native";
import { Btn, Chevron, Chip, FOCUS_RING, IconBtn, SearchInput, Segmented, tip, TruncText } from "./kit";
import { difficultyDesktopItems } from "./difficultyMenu";
import { locale, t } from "./i18n";
import { Icon } from "./Icon";
import { AppMenu, MoreTrigger, SplitBtn, type MenuEntry } from "./Menu";
import { DetailHeader, EmptyState, FilterEmpty, SidebarToggle, Toolbar } from "./layout";
import {
  applyRowSelection,
  EMPTY_SELECTION,
  groupProblems,
  isNamedGroupEmptyState,
  resolveActiveGroupName,
  DIFFICULTY_LEVELS,
  difficultyLabel,
  type DifficultyLevel,
  type LibraryGroupBy,
  type SelectionState,
  type SidebarGroupSelection,
} from "./logic";
import { anchorOrigin, colorTransition, overlayTransform, overlayTransition, popupEndingStyle, popupStartingStyle, type AnchorPlacement } from "./tokens";
import { MONO, monoFont, popoverShadow } from "./theme";
import { PreviewCanvas, type CanvasController } from "./studio/PreviewCanvas";
import { openNewSnippetModal } from "./snippets/snippetsStore";
import { preview } from "./store/bridge";
import { spaceEnabled } from "./store/navigation";
import { pluginsRevision } from "./store/plugins";
import { libraryGroupBy, sidebarOpen, setLibraryGroupBy, setSidebarOpen } from "./store/prefs";
import {
  batchTask,
  dialog,
  importPolygon,
  importingPolygon,
  jumpToContest,
  openStudio,
  selectedProblem,
  startBatchBuildTask,
} from "./store/studio";
import { activeRevision, info, refresh, workspaceVersion } from "./store/workspace";
import { showErrorToast, showToast } from "./Toast";
import {
  parseJsonReport,
  type ImportAppliedReport,
  type RegisteredImporter,
} from "./tools/types";
import { GroupSidebar } from "./library/GroupSidebar";
import {
  DEFAULT_LIBRARY_SORT,
  LibraryListRow,
  sortLibraryRows,
  type LibraryRow,
  type LibrarySortKey,
} from "./library/cells";
import { GroupedProblemList } from "./library/GroupedProblemList";
import { BatchFloatingBar } from "./library/BatchFloatingBar";
import { BatchInspector } from "./library/BatchInspector";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, ROW, SPACE, TYPE } from "./tokens";

const SEARCH_DEBOUNCE_MS = 120;
const AUTO_COLLAPSE_WIDTH = 1040;

interface ActiveFilterChip {
  id: string;
  label: string;
  onRemove: () => void;
}

/** Compact selectable pill used inside the grouped Filter popover. */
function FilterOptionPill(props: { label: string; active: boolean; onPress: () => void }) {
  return (
    <View
      onPress={props.onPress}
      class={
        props.active
          ? `bg-accent border border-transparent text-foreground ${FOCUS_RING}`
          : `bg-accent/45 border border-transparent hover:bg-accent text-secondary-foreground ${FOCUS_RING}`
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
      <TruncText
        style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
        class={props.active ? "text-foreground" : "text-secondary-foreground"}
      >
        {props.label}
      </TruncText>
    </View>
  );
}

/** Radio option row for the bottom Sort section of the Filter popover. */
function SortRadioRow(props: { label: string; selected: boolean; onPress: () => void; testID?: string }) {
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      class={`hover:bg-accent active:bg-accent ${FOCUS_RING}`}
      style={{
        height: CONTROL.lg,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        ...colorTransition(),
      }}
    >
      <View
        class={props.selected ? "border border-primary" : "border border-border"}
        style={{
          width: 14,
          height: 14,
          borderRadius: RADIUS.full,
          alignItems: "center",
          justifyContent: "center",
          flexShrink: 0,
        }}
      >
        <If when={props.selected}>
          <View style={{ width: 6, height: 6, borderRadius: RADIUS.full }} class="bg-primary" />
        </If>
      </View>
      <Text style={{ ...TYPE.body, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
        {props.label}
      </Text>
    </View>
  );
}

export function LibraryView(props: { active: boolean }) {
  const inputText = signal("");
  const queryText = signal("");
  const tags = signal<string[]>([]);
  const level = signal<DifficultyLevel | undefined>(undefined);
  const platform = signal<string | undefined>(undefined);
  const sidebarGroup = signal<SidebarGroupSelection>({ kind: "all" });
  const sortKey = signal<LibrarySortKey>(DEFAULT_LIBRARY_SORT);
  const filterOpen = signal(false);
  const filterPlacement = signal<AnchorPlacement>("bottom");
  const selection = signal<SelectionState>(EMPTY_SELECTION);

  const outerWidth = signal(1280);
  const narrowSidebarOverride = signal<boolean | undefined>(undefined);
  const width = signal(440); // list container width
  let listScroll: ListRef | undefined;
  let listHeight = 0;
  let listScrollY = 0;
  let search: InputRef | undefined;
  let searchTimer: number | undefined;
  let widthTimer: number | undefined;
  cleanup(() => {
    clearTimeout(searchTimer);
    clearTimeout(widthTimer);
  });

  const isNarrowWindow = () => outerWidth() > 0 && outerWidth() < AUTO_COLLAPSE_WIDTH;
  const effectiveSidebarOpen = () => {
    if (isNarrowWindow()) return narrowSidebarOverride() ?? false;
    return sidebarOpen("library");
  };

  const toggleSidebar = () => {
    if (isNarrowWindow()) {
      narrowSidebarOverride.set(!effectiveSidebarOpen());
    } else {
      setSidebarOpen("library", !sidebarOpen("library"));
    }
  };

  // Reset session narrow override when returning to wide window.
  effect(() => {
    if (!isNarrowWindow() && narrowSidebarOverride() !== undefined) {
      narrowSidebarOverride.set(undefined);
    }
  });

  const setSearch = (val: string) => {
    inputText.set(val);
    clearTimeout(searchTimer);
    if (val === "") {
      queryText.set("");
      return;
    }
    searchTimer = setTimeout(() => queryText.set(val), SEARCH_DEBOUNCE_MS);
  };

  const clearStructuredFilters = () => {
    batch(() => {
      tags.set([]);
      level.set(undefined);
      platform.set(undefined);
      sidebarGroup.set({ kind: "all" });
      setLibraryGroupBy("none");
    });
  };

  const clearFilters = () => {
    clearTimeout(searchTimer);
    batch(() => {
      inputText.set("");
      queryText.set("");
      tags.set([]);
      level.set(undefined);
      platform.set(undefined);
      sidebarGroup.set({ kind: "all" });
    });
  };

  // Clear stale filters, sort, and selection whenever the user switches workspaces.
  effect(() => {
    void workspaceVersion();
    clearFilters();
    sortKey.set(DEFAULT_LIBRARY_SORT);
    selection.set(EMPTY_SELECTION);
  });

  const readOnly = () => info().readOnly;
  const activeGroupName = () => resolveActiveGroupName(sidebarGroup());
  const openNewProblem = (group?: string) => {
    if (!readOnly()) dialog.set({ kind: "newProblem", group: group ?? activeGroupName() });
  };

  const rev = activeRevision(() => props.active);

  const facets = computed(() => {
    void rev();
    return preview.workspaceFacets();
  });

  // If the selected named group was deleted externally, fall back to "all".
  effect(() => {
    const sel = sidebarGroup();
    if (sel.kind === "named" && !facets().groups.some((g) => g.name === sel.name)) {
      sidebarGroup.set({ kind: "all" });
    }
  });

  const recentRank = computed<Map<string, number>>(() => {
    if (sortKey() !== "recent") return new Map();
    void rev();
    const map = new Map<string, number>();
    try {
      const hits = typeof preview.fuzzyJump === "function" ? preview.fuzzyJump("", null) : [];
      let idx = 0;
      for (const h of hits) {
        if (h.kind === "problem" && !map.has(h.id)) {
          map.set(h.id, idx++);
        }
      }
    } catch {
      // Fall back to deterministic ID order when fuzzyJump is unavailable.
    }
    return map;
  });

  const rows = computed<LibraryRow[]>(() => {
    void rev();
    const lv = level() ?? null;
    const sg = sidebarGroup();
    const found = preview.searchProblems({
      text: queryText().trim() || null,
      tags: tags(),
      difficultyMin: lv,
      difficultyMax: lv,
      platform: platform() ?? null,
      group: sg.kind === "named" ? sg.name : null,
      ungroupedOnly: sg.kind === "ungrouped",
    });
    const list: LibraryRow[] = found
      .map((p) => ({
        ...p,
        difficultyText: difficultyLabel(p.difficulty),
        tagsText: p.tags.join(" "),
        source: p.sources.map((s) => `${s.platform} ${s.id}`).join("  "),
        status: `${p.packageStatus ?? ""}:${p.hasEditorial ? "e" : ""}:${p.hasSolutions ? "c" : ""}`,
      }));
    return sortLibraryRows(list, sortKey(), locale(), recentRank());
  });

  const visibleIds = computed(() => rows().map((r) => r.id));

  const sections = computed(() =>
    groupProblems(
      rows(),
      libraryGroupBy(),
      facets().groups.map((g) => g.name),
      info().contests,
    ),
  );

  // Ordered visible IDs (follows section order when grouped so Shift+Click range matches visual order).
  const orderedVisibleIds = computed(() => {
    if (libraryGroupBy() === "none") return visibleIds();
    const out: string[] = [];
    for (const sec of sections()) {
      for (const r of sec.rows) out.push(r.id);
    }
    return out;
  });

  // Workspace-wide slot presence (§6.2): evaluated across ALL problems in the workspace
  // (never the current filtered subset) so toggling filters never causes slots to pop in/out.
  const allWorkspaceProblems = computed(() => {
    void rev();
    return preview.searchProblems({
      text: null,
      tags: [],
      difficultyMin: null,
      difficultyMax: null,
      platform: null,
      group: null,
      ungroupedOnly: false,
    });
  });

  const workspaceColPresence = computed(() => {
    const all = allWorkspaceProblems();
    let hasDifficulty = false;
    let hasStatus = false;
    for (const p of all) {
      if (!hasDifficulty && p.difficulty != null) hasDifficulty = true;
      // B7: row-end status slot shows verified / failed / stale package states consistently.
      if (!hasStatus && (p.packageStatus === "verified_fresh" || p.packageStatus === "failed" || p.packageStatus === "stale")) {
        hasStatus = true;
      }
      if (hasDifficulty && hasStatus) break;
    }
    return { hasDifficulty, hasStatus };
  });


  const groupByOptionLabel = (mode: LibraryGroupBy) => {
    if (mode === "none") return t("library.groupBy.none");
    if (mode === "group") return t("library.groupBy.group");
    if (mode === "difficulty") return t("difficulty.title");
    if (mode === "platform") return t("library.groupBy.platform");
    if (mode === "contest") return t("library.groupBy.contest");
    return t("library.groupBy.packageStatus");
  };

  const activeFilterChips = computed<ActiveFilterChip[]>(() => {
    const chips: ActiveFilterChip[] = [];
    const curLevel = level();
    if (curLevel !== undefined) {
      chips.push({
        id: `difficulty:${curLevel}`,
        label: `${t("difficulty.title")} ${difficultyLabel(curLevel)}`,
        onRemove: () => level.set(undefined),
      });
    }
    for (const tg of tags()) {
      chips.push({
        id: `tag:${tg}`,
        label: tg,
        onRemove: () => tags.set(tags().filter((x) => x !== tg)),
      });
    }
    const curPlatform = platform();
    if (curPlatform !== undefined) {
      chips.push({
        id: `platform:${curPlatform}`,
        label: `${t("library.filter.source")} ${curPlatform}`,
        onRemove: () => platform.set(undefined),
      });
    }
    const curGroupBy = libraryGroupBy();
    if (curGroupBy !== "none") {
      chips.push({
        id: `groupBy:${curGroupBy}`,
        label: `${t("library.groupBy.label")} ${groupByOptionLabel(curGroupBy)}`,
        onRemove: () => setLibraryGroupBy("none"),
      });
    }
    const sg = sidebarGroup();
    if (sg.kind === "named") {
      chips.push({
        id: `sidebar:${sg.name}`,
        label: sg.name,
        onRemove: () => sidebarGroup.set({ kind: "all" }),
      });
    } else if (sg.kind === "ungrouped") {
      chips.push({
        id: "sidebar:__ungrouped__",
        label: t("library.sidebar.ungrouped"),
        onRemove: () => sidebarGroup.set({ kind: "all" }),
      });
    }
    return chips;
  });

  const hasFilterMenuActive = () =>
    tags().length > 0 ||
    level() !== undefined ||
    platform() !== undefined ||
    libraryGroupBy() !== "none" ||
    sortKey() !== DEFAULT_LIBRARY_SORT;

  const hasSearchOrFacetFilter = () =>
    inputText().trim() !== "" ||
    queryText().trim() !== "" ||
    tags().length > 0 ||
    level() !== undefined ||
    platform() !== undefined;

  const filtered = () => hasSearchOrFacetFilter() || sidebarGroup().kind !== "all";

  const visibleSelected = computed(() => {
    const id = selectedProblem();
    return id && rows().some((r) => r.id === id) ? id : undefined;
  });

  const selectedRow = computed(() => {
    const id = visibleSelected();
    return id ? rows().findIndex((r) => r.id === id) : -1;
  });

  const selectedProblemsList = computed(() => {
    const sel = selection().selectedIds;
    if (sel.size === 0) return [];
    const byId = new Map(rows().map((r) => [r.id, r]));
    const out: LibraryRow[] = [];
    for (const id of sel) {
      const r = byId.get(id);
      if (r) out.push(r);
    }
    return out;
  });

  const selectedIdArray = () => [...selection().selectedIds];

  // Prune multi-selection whenever visible rows change (prevents acting on hidden rows).
  effect(() => {
    const ids = orderedVisibleIds();
    const cur = selection();
    const next = applyRowSelection(cur, ids, { kind: "prune" });
    if (next !== cur) queueMicrotask(() => selection.set(next));
  });

  let lastSelectedId: string | undefined = selectedProblem();
  effect(() => {
    const list = rows();
    const id = selectedProblem();
    const selectionChanged = id !== lastSelectedId;
    lastSelectedId = id;
    if (list.length === 0) {
      if (id !== undefined) {
        if (selectionChanged && filtered() && info().problems.some((p) => p.id === id)) {
          queueMicrotask(clearFilters);
          return;
        }
        queueMicrotask(() => selectedProblem.set(undefined));
      }
    } else if (id === undefined || !list.some((r) => r.id === id)) {
      if (selectionChanged && id !== undefined && filtered() && info().problems.some((p) => p.id === id)) {
        queueMicrotask(clearFilters);
        return;
      }
      queueMicrotask(() => selectedProblem.set(list[0].id));
    }
  });

  function ensureRowVisible(index: number) {
    if (!listScroll || listHeight <= 0 || index < 0) return;
    const rowTop = index * ROW.list;
    const rowBottom = rowTop + ROW.list;
    if (rowTop < listScrollY) {
      listScroll.scrollTo({ y: Math.max(0, rowTop), animated: false });
    } else if (rowBottom > listScrollY + listHeight) {
      listScroll.scrollTo({ y: Math.max(0, rowBottom - listHeight), animated: false });
    }
  }

  effect(() => {
    const row = selectedRow();
    if (row >= 0 && libraryGroupBy() === "none") ensureRowVisible(row);
  });

  const applySel = (action: Parameters<typeof applyRowSelection>[2]) => {
    const next = applyRowSelection(
      { ...selection(), focusedId: selection().focusedId ?? selectedProblem() },
      orderedVisibleIds(),
      action,
    );
    batch(() => {
      selection.set(next);
      if (next.focusedId && next.focusedId !== selectedProblem()) {
        selectedProblem.set(next.focusedId);
      }
    });
  };

  function move(delta: number) {
    const ids = orderedVisibleIds();
    if (ids.length === 0) return;
    const curId = selectedProblem();
    const cur = curId ? ids.indexOf(curId) : -1;
    const i = cur < 0 ? 0 : Math.min(ids.length - 1, Math.max(0, cur + delta));
    const nextId = ids[i];
    batch(() => {
      selectedProblem.set(nextId);
      selection.set({ selectedIds: new Set(), anchorId: nextId, focusedId: nextId });
    });
    if (libraryGroupBy() === "none") ensureRowVisible(i);
  }

  function open() {
    const id = visibleSelected();
    if (id) openStudio({ target: "problem", id });
  }

  keymap.bind({ j: () => props.active && move(1), k: () => props.active && move(-1) }, { when: "notEditing" });
  keymap.bind("mod+a", () => {
    if (!props.active) return;
    applySel({ kind: "selectAll" });
  }, { when: "notEditing" });
  keymap.bind("escape", () => {
    if (!props.active) return;
    if (filterOpen()) {
      filterOpen.set(false);
    } else if (selection().selectedIds.size > 0) {
      applySel({ kind: "clear" });
    } else if (inputText().length > 0) {
      setSearch("");
    }
  }, { when: "notEditing" });
  keymap.bind("mod+n", () => props.active && openNewProblem());
  keymap.bind("mod+f", () => props.active && search?.focus());

  const setDifficulty = (ids: string[], d: DifficultyLevel | null) => {
    if (ids.length === 0 || readOnly()) return;
    const res = preview.batchSetDifficulty(ids, d);
    if (res.ok || res.succeeded > 0) refresh();
    else if (res.error) showErrorToast(res);
  };

  const moveIdsToGroup = (ids: string[], group: string | null) => {
    if (ids.length === 0 || readOnly()) return;
    const res = preview.batchSetGroup(ids, group);
    if (res.ok || res.succeeded > 0) refresh();
  };

  const openContextMenuForRow = (row: LibraryRow, x: number, y: number, onClose?: () => void) => {
    const ro = readOnly();
    const sel = selection().selectedIds;
    if (sel.has(row.id) && sel.size >= 2) {
      const ids = [...sel];
      const groupItems = [
        ...facets().groups.map((g) => ({
          label: g.name,
          disabled: ro,
          onSelect: () => moveIdsToGroup(ids, g.name),
        })),
        ...(facets().groups.length > 0 ? [{ type: "separator" as const }] : []),
        { label: t("library.menu.ungroup"), disabled: ro, onSelect: () => moveIdsToGroup(ids, null) },
        { label: t("library.sidebar.newGroup"), disabled: ro, onSelect: () => dialog.set({ kind: "newGroup" }) },
      ];
      void DesktopMenu.popup(
        [
          { label: t("library.batch.selectedCount", { count: ids.length }), disabled: true },
          { type: "separator" },
          { label: t("library.batch.addToContest"), disabled: ro, onSelect: () => dialog.set({ kind: "batchAddToContest", problemIds: ids }) },
          { label: t("library.batch.moveToGroup"), disabled: ro, submenu: groupItems },
          { label: t("library.batch.editTags"), disabled: ro, onSelect: () => dialog.set({ kind: "batchTags", problemIds: ids }) },
          { label: t("difficulty.set"), disabled: ro, submenu: difficultyDesktopItems((d) => setDifficulty(ids, d), { disabled: ro }) },
          { type: "separator" },
          { label: t("library.batch.buildVerify"), disabled: ro, onSelect: () => { startBatchBuildTask(ids, "verify"); } },
          { label: t("library.batch.buildDebug"), disabled: ro, onSelect: () => { startBatchBuildTask(ids, "debug"); } },
          { label: t("library.batch.export"), disabled: ro, onSelect: () => dialog.set({ kind: "batchExport", problemIds: ids }) },
          { type: "separator" },
          { label: t("library.batch.delete"), disabled: ro, destructive: true, onSelect: () => dialog.set({ kind: "batchDelete", problemIds: ids }) },
        ],
        { x, y },
      ).finally(() => onClose?.());
      return;
    }

    selectedProblem.set(row.id);
    const singleGroupSubmenu = [
      ...facets().groups.map((g) => ({
        label: g.name,
        checked: row.group === g.name,
        disabled: ro,
        onSelect: () => moveIdsToGroup([row.id], g.name),
      })),
      ...(facets().groups.length > 0 ? [{ type: "separator" as const }] : []),
      { label: t("library.menu.ungroup"), checked: !row.group, disabled: ro, onSelect: () => moveIdsToGroup([row.id], null) },
      { label: t("library.sidebar.newGroup"), disabled: ro, onSelect: () => dialog.set({ kind: "newGroup" }) },
    ];

    void DesktopMenu.popup(
      [
        { label: ro ? t("common.view") : t("common.edit"), onSelect: () => openStudio({ target: "problem", id: row.id }) },
        {
          label: t("library.menu.copyMarkdownWithSamples"),
          onSelect: () => {
            try {
              void Clipboard.writeText(preview.exportMarkdownWithSamples(row.id, null));
            } catch {
              // Ignore errors when problem files are unreadable.
            }
          },
        },
        { label: t("library.menu.duplicate"), disabled: ro, onSelect: () => dialog.set({ kind: "duplicateProblem", problemId: row.id }) },
        {
          label: t("library.menu.createPackage"),
          disabled: ro || row.packageStatus != null,
          onSelect: () => {
            const res = preview.initPackage(row.id);
            if (res.ok) {
              refresh();
              openStudio({ target: "problem", id: row.id, initialTab: "build" });
            }
          },
        },
        { label: t("library.menu.moveToGroup"), disabled: ro, submenu: singleGroupSubmenu },
        { label: t("library.menu.addToContest"), disabled: ro, onSelect: () => dialog.set({ kind: "addToContest", problemId: row.id }) },
        { label: t("common.revealInFolder"), onSelect: () => void preview.revealInFolder(`problems/${row.id}`) },
        { type: "separator" },
        { label: t("library.menu.delete"), disabled: ro, destructive: true, onSelect: () => dialog.set({ kind: "deleteProblem", problemId: row.id }) },
      ],
      { x, y },
    ).finally(() => onClose?.());
  };

  const showBatchInspector = () => selection().selectedIds.size >= 2 || batchTask() !== undefined;
  const rightPanelVisible = () => showBatchInspector() || visibleSelected() !== undefined;

  const pluginImporters = computed<RegisteredImporter[]>(() => {
    void pluginsRevision();
    const res = typeof preview.pluginListImporters === "function" ? preview.pluginListImporters() : undefined;
    return res?.ok ? (res.importers ?? []) : [];
  });

  const onSelectImporter = (key: string) => {
    const idx = key.indexOf(":");
    if (idx < 0) return;
    const pid = key.slice(0, idx);
    const iid = key.slice(idx + 1);
    void preview
      .pluginRunImporter(pid, iid, {
        title: t("tools.importDialogTitle"),
        buttonLabel: t("tools.importAction"),
      })
      .then((res) => {
        if (!res.ok) {
          if (res.code !== "cancelled") {
            showErrorToast(res, { fallbackKey: "tools.importFailed" });
          }
          return;
        }
        const report = parseJsonReport<ImportAppliedReport>(res, {
          kind: "problem",
          created_ids: [],
          skipped_ids: [],
        });
        refresh();
        showToast({
          tone: "success",
          text: t("tools.importSuccess", { count: report.created_ids.length }),
        });
      });
  };

  const addMenuEntries = computed<MenuEntry[]>(() => {
    const ro = readOnly();
    const list: MenuEntry[] = [
      { id: "newProblem", label: t("library.newProblem"), icon: "plus", keys: "mod+n", disabled: ro },
      {
        id: "importPolygon",
        label: t("packages.importPolygon"),
        icon: "folderOpen",
        disabled: ro || importingPolygon(),
      },
    ];
    const importers = pluginImporters();
    if (importers.length > 0) {
      list.push({ separator: true, id: "sep-importers" });
      for (const imp of importers) {
        list.push({
          id: `imp:${imp.pluginId}:${imp.importer.id}`,
          label: imp.importer.name,
          note: imp.pluginName,
          icon: "sparkles",
          disabled: ro,
        });
      }
    }
    return list;
  });

  const handleAddMenuSelect = (id: string) => {
    if (id === "newProblem") {
      openNewProblem();
    } else if (id === "importPolygon") {
      if (!readOnly() && !importingPolygon()) void importPolygon();
    } else if (id.startsWith("imp:")) {
      if (!readOnly()) onSelectImporter(id.slice(4));
    }
  };

  const sortSectionTitle = () => (locale() === "en" ? "Sort" : "排序");
  const sortRecentLabel = () => (locale() === "en" ? "Recently Modified" : "最近修改");

  // The workspace snapshot is independent of any retained search or group selection.
  const workspaceEmpty = () => info().problems.length === 0;

  const emptyImportMenuEntries = computed<MenuEntry[]>(() => {
    const ro = readOnly();
    const list: MenuEntry[] = [
      {
        id: "importPolygon",
        label: `${t("packages.importPolygon")}…`,
        icon: "folderOpen",
        disabled: ro || importingPolygon(),
      },
    ];
    const importers = pluginImporters();
    if (importers.length > 0) {
      list.push({ separator: true, id: "sep-importers" });
      for (const imp of importers) {
        list.push({
          id: `imp:${imp.pluginId}:${imp.importer.id}`,
          label: imp.importer.name,
          note: imp.pluginName,
          icon: "sparkles",
          disabled: ro,
        });
      }
    }
    return list;
  });

  const emptyElement = () =>
    isNamedGroupEmptyState({
      workspaceEmpty: workspaceEmpty(),
      selection: sidebarGroup(),
      hasSearchOrFacetFilter: hasSearchOrFacetFilter(),
    }) ? (
      <EmptyState
        placement="local"
        testID="library-group-empty"
        icon="folder"
        title={t("library.emptyGroupTitle", { name: activeGroupName()! })}
        hint={readOnly() ? t("common.readOnlyWorkspaceHint") : t("library.emptyGroupHint")}
        action={
          readOnly() ? undefined : (
            <Btn
              testID="library-group-empty-new-problem"
              variant="primary"
              icon="plus"
              label={t("library.newProblem")}
              onPress={() => openNewProblem()}
              tooltip={tip(t("library.newProblem"), "mod+n")}
            />
          )
        }
        secondary={
          <Btn
            testID="library-group-empty-show-all"
            variant="outline"
            icon="libraryBig"
            label={t("library.emptyGroupShowAll")}
            onPress={clearFilters}
          />
        }
      />
    ) : !workspaceEmpty() ? (
      <FilterEmpty message={t("library.emptyFilteredTitle")} onClear={clearFilters} />
    ) : (
      <EmptyState
        placement="tab"
        testID="library-empty"
        icon="libraryBig"
        title={t("library.emptyTitle")}
        hint={readOnly() ? t("common.readOnlyWorkspaceHint") : t("library.emptyHint")}
        action={
          readOnly() ? undefined : (
            <SplitBtn
              testID="library-empty-new-problem"
              menuTestID="library-empty-new-more"
              label={t("library.newProblem")}
              icon="plus"
              onPress={() => openNewProblem()}
              tooltip={tip(t("library.newProblem"), "mod+n")}
              menuEntries={emptyImportMenuEntries()}
              onMenuSelect={handleAddMenuSelect}
              menuTooltip={tip(t("packages.importPolygonTooltip"))}
            />
          )
        }
      />
    );

  return (
    <View
      style={{ flex: 1, flexDirection: "row" }}
      class="bg-card"
      onLayout={(e) => {
        const w = Math.round(e.bounds.size.width);
        if (w > 0 && Math.abs(w - outerWidth()) >= 2) outerWidth.set(w);
      }}
    >
      <If when={!workspaceEmpty()} else={emptyElement()}>
      <GroupSidebar
          open={effectiveSidebarOpen()}
          selection={sidebarGroup()}
          onSelect={(sel) => sidebarGroup.set(sel)}
          totalCount={facets().totalCount}
          ungroupedCount={facets().ungroupedCount}
          groups={facets().groups}
          readOnly={readOnly()}
          onNewGroup={() => dialog.set({ kind: "newGroup" })}
          onNewProblemInGroup={(name) => openNewProblem(name)}
          onRenameGroup={(name) => dialog.set({ kind: "renameGroup", name })}
          onDeleteGroup={(name) => dialog.set({ kind: "deleteGroup", name })}
        >

      <View style={{ flex: 1, minWidth: 0 }}>
        <ResizablePanelGroup handleClass="bg-border w-px group-hover:bg-primary/50 group-active:bg-primary transition-colors">
          <ResizablePanel size={440} minSize={340} maxSize={580} fixed={rightPanelVisible()}>
            <View
              style={{ flex: 1, minWidth: 0, position: "relative" }}
              onLayout={(e) => {
                const nextW = Math.round(e.bounds.size.width);
                if (nextW <= 0) return;
                if (width() === 0) {
                  width.set(nextW);
                  return;
                }
                if (Math.abs(nextW - width()) < 2) return;
                clearTimeout(widthTimer);
                widthTimer = setTimeout(() => {
                  widthTimer = undefined;
                  width.set(nextW);
                }, 80);
              }}
            >
              {/* 52pt Toolbar with ONLY 4 elements (§8.1): sidebar toggle, flex search, unified Filter, `+` split menu */}
              <Toolbar>
                <SidebarToggle testID="library-sidebar-toggle" open={effectiveSidebarOpen()} onToggle={toggleSidebar} />

                <SearchInput
                  value={inputText()}
                  onChange={setSearch}
                  placeholder={t("library.searchPlaceholder")}
                  testID="library-search"
                  inputRef={(r) => (search = r)}
                  style={{ flex: 1, minWidth: 80 }}
                  captureKeys={["up", "down", "enter", "escape"]}
                  onKeyDown={(e) => {
                    if (e.key === "ArrowDown") move(1);
                    else if (e.key === "ArrowUp") move(-1);
                    else if (e.key === "Enter") open();
                    else if (e.key === "Escape" && selection().selectedIds.size > 0) {
                      applySel({ kind: "clear" });
                    }
                  }}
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
                    width: 296,
                    maxHeight: 440,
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
                      testID="library-filter-trigger"
                      class={
                        hasFilterMenuActive()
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
                        class={hasFilterMenuActive() ? "text-foreground" : "text-secondary-foreground"}
                      >
                        {t("library.filter.more")}
                      </Text>
                      <If when={hasFilterMenuActive()}>
                        <View
                          testID="library-filter-dot"
                          style={{ width: 6, height: 6, borderRadius: RADIUS.full, flexShrink: 0 }}
                          class="bg-secondary-foreground"
                        />
                      </If>
                      <Chevron size="sm" tone={hasFilterMenuActive() ? "foreground" : "muted-foreground"} />
                    </View>
                  }
                >
                  <Scroll style={{ maxHeight: 416 }}>
                    <View style={{ gap: SPACE[12] }}>
                      {/* Group 1: Difficulty */}
                      <View style={{ gap: SPACE[6] }}>
                        <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                          {t("difficulty.title")}
                        </Text>
                        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4] }}>
                          <FilterOptionPill
                            label={t("library.filter.allRatings")}
                            active={level() === undefined}
                            onPress={() => level.set(undefined)}
                          />
                          <Each of={DIFFICULTY_LEVELS} key={(d) => String(d)}>
                            {(d) => (
                              <FilterOptionPill
                                label={difficultyLabel(d())}
                                active={level() === d()}
                                onPress={() => level.set(level() === d() ? undefined : d())}
                              />
                            )}
                          </Each>
                        </View>
                      </View>

                      {/* Group 2: Tags */}
                      <If when={facets().tags.length > 0}>
                        <View style={{ gap: SPACE[6] }}>
                          <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                            {t("library.filter.tags")}
                          </Text>
                          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4] }}>
                            <Each of={facets().tags} key={(tg) => tg}>
                              {(tg) => (
                                <FilterOptionPill
                                  label={tg()}
                                  active={tags().includes(tg())}
                                  onPress={() =>
                                    tags.set(
                                      tags().includes(tg()) ? tags().filter((x) => x !== tg()) : [...tags(), tg()],
                                    )
                                  }
                                />
                              )}
                            </Each>
                          </View>
                        </View>
                      </If>

                      {/* Group 3: Source platform */}
                      <If when={facets().platforms.length > 0}>
                        <View style={{ gap: SPACE[6] }}>
                          <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                            {t("library.filter.source")}
                          </Text>
                          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4] }}>
                            <FilterOptionPill
                              label={t("library.filter.allSources")}
                              active={platform() === undefined}
                              onPress={() => platform.set(undefined)}
                            />
                            <Each of={facets().platforms} key={(p) => p}>
                              {(p) => (
                                <FilterOptionPill
                                  label={p()}
                                  active={platform() === p()}
                                  onPress={() => platform.set(platform() === p() ? undefined : p())}
                                />
                              )}
                            </Each>
                          </View>
                        </View>
                      </If>

                      <View style={{ height: 1 }} class="bg-border" />

                      {/* Group-by */}
                      <View style={{ gap: SPACE[6] }}>
                        <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                          {t("library.groupBy.label")}
                        </Text>
                        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4] }}>
                          <Each
                            of={["none", "group", "difficulty", "platform", "contest", "package_status"] as LibraryGroupBy[]}
                            key={(m) => m}
                          >
                            {(m) => (
                              <FilterOptionPill
                                label={groupByOptionLabel(m())}
                                active={libraryGroupBy() === m()}
                                onPress={() => setLibraryGroupBy(m())}
                              />
                            )}
                          </Each>
                        </View>
                      </View>

                      <View style={{ height: 1 }} class="bg-border" />

                      {/* Sort radio group at the bottom (§8.1) */}
                      <View style={{ gap: SPACE[2] }}>
                        <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold, paddingBottom: SPACE[2] }} class="text-secondary-foreground">
                          {sortSectionTitle()}
                        </Text>
                        <SortRadioRow
                          testID="library-sort-title"
                          label={t("library.col.title")}
                          selected={sortKey() === "title"}
                          onPress={() => sortKey.set("title")}
                        />
                        <SortRadioRow
                          testID="library-sort-difficulty"
                          label={t("difficulty.title")}
                          selected={sortKey() === "difficulty"}
                          onPress={() => sortKey.set("difficulty")}
                        />
                        <SortRadioRow
                          testID="library-sort-recent"
                          label={sortRecentLabel()}
                          selected={sortKey() === "recent"}
                          onPress={() => sortKey.set("recent")}
                        />
                      </View>
                    </View>
                  </Scroll>
                </Popover>

                {/* Right `+` split icon button (D-6: outline so detail header Edit remains the sole primary CTA) */}
                <View
                  testID="library-add-split"
                  style={{
                    height: CONTROL.md,
                    borderRadius: RADIUS.sm,
                    borderWidth: 1,
                    flexDirection: "row",
                    alignItems: "center",
                    overflow: "hidden",
                    flexShrink: 0,
                    opacity: readOnly() ? 0.5 : 1,
                  }}
                  class="border-border bg-card"
                >
                  <View
                    testID="library-new-problem"
                    disabled={readOnly()}
                    onPress={() => openNewProblem()}
                    tooltip={tip(readOnly() ? t("library.readOnlyCannotCreate") : t("library.newProblem"), readOnly() ? undefined : "mod+n")}
                    class={readOnly() ? "" : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                    style={{
                      width: CONTROL.md,
                      height: CONTROL.md,
                      alignItems: "center",
                      justifyContent: "center",
                      ...colorTransition(),
                    }}
                  >
                    <Icon name="plus" size="md" tone="foreground" />
                  </View>
                  <View style={{ width: 1, height: 14 }} class="bg-border" />
                  <AppMenu
                    align="end"
                    entries={addMenuEntries()}
                    onSelect={handleAddMenuSelect}
                    trigger={
                      <View
                        testID="library-add-menu-trigger"
                        disabled={readOnly()}
                        tooltip={tip(readOnly() ? t("library.readOnlyCannotCreate") : t("packages.importPolygon"))}
                        class={readOnly() ? "" : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                        style={{
                          width: 20,
                          height: CONTROL.md,
                          alignItems: "center",
                          justifyContent: "center",
                          ...colorTransition(),
                        }}
                      >
                        <Chevron size="sm" tone="muted-foreground" />
                      </View>
                    }
                  />
                </View>
              </Toolbar>

              {/* 28pt active filter chip bar — rendered ONLY when at least one filter is active (§8.1) */}
              <If when={activeFilterChips().length > 0}>
                <View
                  testID="library-active-filters"
                  style={{
                    height: CONTROL.md,
                    paddingLeft: SPACE[16],
                    paddingRight: SPACE[12],
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[6],
                    borderBottomWidth: 1,
                    flexShrink: 0,
                  }}
                  class="border-border bg-card"
                >
                  <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[4], overflow: "hidden" }}>
                    <Each of={activeFilterChips()} key={(c) => c.id}>
                      {(chip) => (
                        <View
                          onPress={() => chip().onRemove()}
                          class={`bg-muted hover:bg-accent active:bg-accent ${FOCUS_RING}`}
                          style={{
                            height: 20, // token-exempt: compact inline filter chip height
                            maxWidth: 160,
                            paddingLeft: SPACE[6],
                            paddingRight: SPACE[4],
                            borderRadius: RADIUS.xs,
                            flexDirection: "row",
                            alignItems: "center",
                            gap: SPACE[4],
                            flexShrink: 0,
                            ...colorTransition(),
                          }}
                        >
                          <TruncText
                            style={{ fontSize: FONT_SIZE.caption, numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1, minWidth: 0 }}
                            class="text-secondary-foreground"
                          >
                            {chip().label}
                          </TruncText>
                          <Icon name="x" size="sm" tone="muted-foreground" />
                        </View>
                      )}
                    </Each>
                  </View>
                  <View
                    testID="library-active-filters-clear"
                    onPress={clearStructuredFilters}
                    class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                    style={{
                      height: CONTROL.sm,
                      paddingLeft: SPACE[6],
                      paddingRight: SPACE[6],
                      borderRadius: RADIUS.sm,
                      alignItems: "center",
                      justifyContent: "center",
                      flexShrink: 0,
                      ...colorTransition(),
                    }}
                  >
                    <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                      {t("common.clear")}
                    </Text>
                  </View>
                </View>
              </If>

              {/* Headerless 40pt problem list (flat or grouped) */}
              <View
                style={{ flex: 1, minHeight: 0 }}
                captureKeys={["up", "down", "enter"]}
                onKeyDown={(e) => {
                  if (e.key === "ArrowDown") move(1);
                  else if (e.key === "ArrowUp") move(-1);
                  else if (e.key === "Enter") open();
                }}
              >
                <If
                  when={libraryGroupBy() === "none"}
                  else={
                    <GroupedProblemList
                      sections={sections()}
                      showDifficultyCol={workspaceColPresence().hasDifficulty}
                      showStatusCol={workspaceColPresence().hasStatus}
                      selectedIds={selection().selectedIds}
                      focusedId={visibleSelected()}
                      onRowClick={(id, opts) => applySel({ kind: "click", id, ...opts })}
                      onRowDoubleClick={(id) => openStudio({ target: "problem", id })}
                      onToggleGroupSelect={(ids) => applySel({ kind: "toggleGroup", ids })}
                      onRowContextMenu={(row, x, y) => openContextMenuForRow(row, x, y)}
                      empty={emptyElement()}
                    />
                  }
                >
                  <If when={rows().length > 0} else={<View style={{ flex: 1 }}>{emptyElement()}</View>}>
                    <List
                      ref={(r: ListRef) => {
                        listScroll = r;
                      }}
                      each={rows()}
                      keyExtractor={(r) => r.id}
                      testID="library-list"
                      style={{ flex: 1, minHeight: 0 }}
                      contentStyle={{
                        paddingTop: SPACE[4],
                        paddingBottom: 72, // token-exempt: clearance above batch floating bar
                        gap: SPACE[2],
                      }}
                      onLayout={(e) => {
                        listHeight = e.bounds.size.height;
                      }}
                      onScroll={(e) => {
                        listScrollY = e.offset.y;
                      }}
                    >
                      {(row) => (
                        <LibraryListRow
                          row={row()}
                          showDifficultyCol={workspaceColPresence().hasDifficulty}
                          showStatusCol={workspaceColPresence().hasStatus}
                          selected={selection().selectedIds.has(row().id)}
                          anySelected={selection().selectedIds.size > 0}
                          focused={visibleSelected() === row().id && selection().selectedIds.size === 0}
                          onRowClick={(id, opts) => applySel({ kind: "click", id, ...opts })}
                          onRowDoubleClick={(id) => openStudio({ target: "problem", id })}
                          onRowContextMenu={(r, x, y) => openContextMenuForRow(r, x, y)}
                        />
                      )}
                    </List>
                  </If>
                </If>
              </View>

              <If when={selection().selectedIds.size >= 1}>
                <BatchFloatingBar
                  count={selection().selectedIds.size}
                  tableWidth={width()}
                  readOnly={readOnly()}
                  groups={facets().groups}
                  onAddToContest={() => dialog.set({ kind: "batchAddToContest", problemIds: selectedIdArray() })}
                  onMoveToGroup={(g) => moveIdsToGroup(selectedIdArray(), g)}
                  onNewGroupAndMove={() => dialog.set({ kind: "newGroup" })}
                  onEditTags={() => dialog.set({ kind: "batchTags", problemIds: selectedIdArray() })}
                  onSetDifficulty={(d) => setDifficulty(selectedIdArray(), d)}
                  onStartBuild={(mode) => {
                    startBatchBuildTask(selectedIdArray(), mode);
                  }}
                  onExport={() => dialog.set({ kind: "batchExport", problemIds: selectedIdArray() })}
                  onDelete={() => dialog.set({ kind: "batchDelete", problemIds: selectedIdArray() })}
                  onClear={() => applySel({ kind: "clear" })}
                />
              </If>
            </View>
          </ResizablePanel>

          <ResizablePanel minSize={360} visible={rightPanelVisible()}>
            <If
              when={showBatchInspector()}
              else={
                <If when={visibleSelected()}>
                  {(id) => (
                    <ProblemInspector
                      id={id()}
                      active={props.active}
                      groups={facets().groups}
                    />
                  )}
                </If>
              }
            >
              <BatchInspector
                selectedProblems={selectedProblemsList()}
                groups={facets().groups}
                readOnly={readOnly()}
                onClearSelection={() => applySel({ kind: "clear" })}
                onAddToContest={() => dialog.set({ kind: "batchAddToContest", problemIds: selectedIdArray() })}
                onMoveToGroup={(g) => moveIdsToGroup(selectedIdArray(), g)}
                onNewGroupAndMove={() => dialog.set({ kind: "newGroup" })}
                onEditTags={() => dialog.set({ kind: "batchTags", problemIds: selectedIdArray() })}
                onSetDifficulty={(d) => setDifficulty(selectedIdArray(), d)}
                onStartBuild={(mode) => {
                  startBatchBuildTask(selectedIdArray(), mode);
                }}
                onExport={() => dialog.set({ kind: "batchExport", problemIds: selectedIdArray() })}
                onDelete={() => dialog.set({ kind: "batchDelete", problemIds: selectedIdArray() })}
              />
            </If>
          </ResizablePanel>
        </ResizablePanelGroup>
      </View>
      </GroupSidebar>
      </If>
    </View>
  );
}

type Tab = "statements" | "editorial" | "code";

/** The selected problem in reader mode, with its sources, referencing contests, and actions. */
function ProblemInspector(props: {
  id: string;
  active: boolean;
  groups: readonly { name: string; count: number }[];
}) {
  const tab = signal<Tab>("statements");
  const solution = signal<string | undefined>(undefined);
  let canvas: CanvasController | undefined;

  const rev = activeRevision(() => props.active);

  const detail = computed(() => {
    void rev();
    return preview.problemDetail(props.id);
  });

  const referencingContests = computed(() => {
    const ids = detail().referencingContests;
    const byId = new Map(info().contests.map((c) => [c.id, c]));
    return ids.map((id) => byId.get(id) ?? { id, name: id, frozen: false });
  });

  effect(() => {
    void props.id;
    batch(() => {
      if (tab() === "code" && detail().solutions.length === 0) tab.set("statements");
      if (tab() === "editorial" && !detail().hasEditorial) tab.set("statements");
      solution.set(undefined);
    });
  });

  // Recompile when workspace revision bumps while this inspector is visible.
  let lastRev = rev();
  effect(() => {
    const cur = rev();
    if (props.active && cur !== lastRev) {
      lastRev = cur;
      if (tab() !== "code") canvas?.compile();
    }
  });

  const tabs = computed(() => [
    { value: "statements" as Tab, label: t("library.inspector.statement") },
    ...(detail().hasEditorial ? [{ value: "editorial" as Tab, label: t("library.inspector.editorial") }] : []),
    ...(detail().solutions.length > 0 ? [{ value: "code" as Tab, label: t("library.inspector.code") }] : []),
  ]);

  const request = (): PreviewRequest | undefined => {
    const cur = tab();
    if (cur === "code") return undefined;
    return { target: "problem", id: props.id, book: cur, path: "", text: "" };
  };
  const currentSolution = () => solution() ?? detail().solutions[0];
  const code = computed(() => {
    const name = currentSolution();
    return tab() === "code" && name ? preview.readSolution(props.id, name).text : "";
  });

  const hasMeta = () =>
    !!detail().group ||
    detail().tags.length > 0 ||
    detail().sources.length > 0 ||
    referencingContests().length > 0 ||
    detail().hasEditorial ||
    detail().solutions.length > 0;
  const readOnly = () => info().readOnly;

  const jumpContest = (contestId: string) => {
    jumpToContest(contestId);
  };

  const moreEntries = (): MenuEntry[] => {
    const ro = readOnly();
    const curGroup = detail().group ?? null;
    const groupEntries: MenuEntry[] = [
      ...props.groups.map((g) => ({
        id: `group:${g.name}`,
        label: `${t("library.menu.moveToGroup")}: ${g.name}`,
        icon: "folder" as const,
        checked: curGroup === g.name,
        disabled: ro,
      })),
      ...(curGroup
        ? [{ id: "group:__clear__", label: t("library.menu.ungroup"), icon: "x" as const, disabled: ro }]
        : []),
    ];
    return [
      { id: "copyMd", label: t("library.menu.copyMarkdownWithSamples"), icon: "fileText" },
      ...(ro || preview.hasPackage(props.id)
        ? []
        : [{ id: "createPackage", label: t("library.menu.createPackage"), icon: "code" as const }]),
      { id: "duplicate", label: t("library.menu.duplicate"), icon: "copy", disabled: ro },
      { id: "add", label: t("library.menu.addToContest"), icon: "listPlus", disabled: ro },
      ...(groupEntries.length > 0 ? [{ separator: true as const, id: "sep-grp" }, ...groupEntries] : []),
      { separator: true, id: "sep-rev" },
      { id: "reveal", label: t("common.revealInFolder"), icon: "folderOpen" },
      { separator: true, id: "sep-del" },
      { id: "delete", label: t("library.menu.delete"), icon: "trash", destructive: true, disabled: ro },
    ];
  };

  return (
    <View style={{ flex: 1, minWidth: 0 }} class="bg-card">
      <DetailHeader
        title={detail().title}
          badge={
            detail().difficulty != null ? (
              <Text class="text-secondary-foreground" style={{ fontSize: FONT_SIZE.caption, numberOfLines: 1, textOverflow: "ellipsis" }}>
                {difficultyLabel(detail().difficulty)}
              </Text>
            ) : undefined
          }
          second={
            hasMeta() ? (
              <>
                <If when={detail().group}>
                  {(g) => (
                    <View
                      style={{
                        height: 20, // token-exempt: compact inline tag chip height
                        maxWidth: 160,
                        minWidth: 0,
                        overflow: "hidden",
                        paddingLeft: SPACE[6],
                        paddingRight: SPACE[6],
                        borderRadius: RADIUS.xs,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[4],
                      }}
                      class="bg-muted"
                    >
                      <Icon name="folder" size="sm" tone="muted-foreground" />
                      <TruncText
                        style={{ fontSize: FONT_SIZE.caption, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                        class="text-secondary-foreground"
                      >
                        {g()}
                      </TruncText>
                    </View>
                  )}
                </If>
                <Each of={detail().tags} key={(tg) => tg}>
                  {(tg) => <Chip label={tg()} />}
                </Each>
                <Each of={detail().sources} key={(s) => `${s.platform}:${s.id}`}>
                  {(s) => (
                    <View
                      tooltip={tip(`${s().platform} ${s().id}`)}
                      style={{
                        height: 20, // token-exempt: compact inline source chip height
                        maxWidth: 180,
                        minWidth: 0,
                        overflow: "hidden",
                        paddingLeft: SPACE[6],
                        paddingRight: SPACE[6],
                        borderRadius: RADIUS.xs,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[4],
                      }}
                      class="bg-muted"
                    >
                      <Icon name="link" size="sm" tone="muted-foreground" />
                      <Text
                        style={{
                          fontSize: FONT_SIZE.caption,
                          fontVariant: ["tabular-nums"],
                          flexShrink: 1,
                          minWidth: 0,
                          numberOfLines: 1,
                          textOverflow: "ellipsis",
                        }}
                        class="text-secondary-foreground"
                      >
                        {`${s().platform} ${s().id}`}
                      </Text>
                    </View>
                  )}
                </Each>
                <Each of={referencingContests()} key={(c) => c.id}>
                  {(c) => (
                    <View
                      onPress={() => jumpContest(c().id)}
                      tooltip={tip(t("library.inspector.jumpContest", { name: c().name }))}
                      class={`bg-muted hover:bg-accent active:bg-accent ${FOCUS_RING}`}
                      style={{
                        height: 20, // token-exempt: compact inline tag chip height
                        maxWidth: 320,
                        minWidth: 0,
                        overflow: "hidden",
                        paddingLeft: SPACE[6],
                        paddingRight: SPACE[6],
                        borderRadius: RADIUS.xs,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[4],
                        ...colorTransition(),
                      }}
                    >
                      <Icon name="trophy" size="sm" tone="muted-foreground" />
                      <Text
                        style={{
                          fontSize: FONT_SIZE.caption,
                          flexShrink: 1,
                          minWidth: 0,
                          numberOfLines: 1,
                          textOverflow: "ellipsis",
                        }}
                        class="text-secondary-foreground"
                      >
                        {c().name}
                      </Text>
                    </View>
                  )}
                </Each>
                <If when={detail().hasEditorial}>
                  <View
                    style={{
                      height: 20, // token-exempt: compact inline tag chip height
                      paddingLeft: SPACE[6],
                      paddingRight: SPACE[6],
                      borderRadius: RADIUS.xs,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[4],
                    }}
                    class="bg-muted"
                  >
                    <Icon name="filePenLine" size="sm" tone="muted-foreground" />
                    <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                      {t("library.status.hasEditorial")}
                    </Text>
                  </View>
                </If>
                <If when={detail().solutions.length > 0}>
                  <View
                    style={{
                      height: 20, // token-exempt: compact inline tag chip height
                      paddingLeft: SPACE[6],
                      paddingRight: SPACE[6],
                      borderRadius: RADIUS.xs,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[4],
                    }}
                    class="bg-muted"
                  >
                    <Icon name="code" size="sm" tone="muted-foreground" />
                    <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                      {t("library.status.hasCode")}
                    </Text>
                  </View>
                </If>
              </>
            ) : undefined
          }
          actions={
            <>
              <Btn
                variant="primary"
                icon={readOnly() ? "fileText" : "pencil"}
                label={readOnly() ? t("common.view") : t("common.edit")}
                tooltip={tip(readOnly() ? t("library.inspector.viewTooltip") : t("library.inspector.editTooltip"), "enter")}
                onPress={() => openStudio({ target: "problem", id: props.id })}
              />
              <AppMenu
                align="end"
                entries={moreEntries()}
                onSelect={(id) => {
                  if (id === "copyMd") {
                    try {
                      void Clipboard.writeText(preview.exportMarkdownWithSamples(props.id, null));
                    } catch {
                      // Ignore errors when problem files are unreadable.
                    }
                  } else if (id === "createPackage") {
                    const res = preview.initPackage(props.id);
                    if (res.ok) {
                      refresh();
                      openStudio({ target: "problem", id: props.id, initialTab: "build" });
                    }
                  } else if (id === "duplicate") dialog.set({ kind: "duplicateProblem", problemId: props.id });
                  else if (id === "add") dialog.set({ kind: "addToContest", problemId: props.id });
                  else if (id === "group:__clear__") {
                    const res = preview.batchSetGroup([props.id], null);
                    if (res.ok || res.succeeded > 0) refresh();
                  } else if (id.startsWith("group:")) {
                    const res = preview.batchSetGroup([props.id], id.slice(6));
                    if (res.ok || res.succeeded > 0) refresh();
                  } else if (id === "reveal") void preview.revealInFolder(`problems/${props.id}`);
                  else if (id === "delete") dialog.set({ kind: "deleteProblem", problemId: props.id });
                }}
                trigger={<MoreTrigger testID="problem-more" />}
              />
            </>
          }
        />
      <If when={tabs().length > 1}>
        <View style={{ height: ROW.table, flexDirection: "row", alignItems: "stretch", paddingLeft: SPACE[20], paddingRight: SPACE[20], gap: SPACE[8], borderBottomWidth: 1 }} class="border-border">
          <Segmented items={tabs()} value={tab()} onChange={(v) => tab.set(v)} itemWidth={72} underline />
          <View style={{ flex: 1 }} />
          <If when={tab() === "code" && spaceEnabled("snippets") && !info().readOnly}>
            <View style={{ justifyContent: "center" }}>
              <Btn
                testID="library-promote-snippet"
                variant="outline"
                icon="bookOpen"
                label={t("snippets.action.promoteToSnippet")}
                onPress={() =>
                  openNewSnippetModal({
                    code: code(),
                    sourceProblem: props.id,
                    title: detail().title,
                  })
                }
              />
            </View>
          </If>
          <If when={tab() === "code" && detail().solutions.length > 1}>
            <View style={{ justifyContent: "center" }}>
              <AppMenu
                align="end"
                entries={detail().solutions.map((s) => ({ id: s, label: s, checked: s === currentSolution() }))}
                onSelect={(id) => solution.set(id)}
                trigger={
                  <View
                    class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                    style={{
                      height: CONTROL.sm,
                      paddingLeft: SPACE[8],
                      paddingRight: SPACE[6],
                      borderRadius: RADIUS.sm,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[4],
                      ...colorTransition(),
                    }}
                  >
                    <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO }} class="text-secondary-foreground">
                      {currentSolution() ?? ""}
                    </Text>
                    <Chevron size="sm" />
                  </View>
                }
              />
            </View>
          </If>
        </View>
      </If>
      <If
        when={tab() === "code"}
        else={<PreviewCanvas request={request} controller={(c) => (canvas = c)} readerMode active={props.active} />}
      >
        <Editor
          style={{ flex: 1 }}
          value={code()}
          language={currentSolution() ?? "cpp"}
          readOnly
          fontFamily={monoFont()}
          fontSize={12.5}
          lineHeight={20}
          activeLine={false}
          scrollBeyondLastLine={24}
          class="bg-card"
          classes={{ gutter: "pl-2 pr-1", content: "pl-2 pt-2" }}
        />
      </If>
    </View>
  );
}

// Cmd+2: the local contests (composition, finalized copies, and collapsible archived list).
// The list on the left (active contests + collapsible 已归档 section, 新建 at its toolbar's end);
// on the right the selected one's head (language, date, place; 编辑/查看, 定稿 / 重新编辑 / 取消归档, ⋯),
// its overview (the difficulty bar and tags) and its problems.

import { computed, effect, keymap, Scroll, signal, Text, View, type ScrollRef, type ViewRef } from "nsh";
import { ResizablePanel, ResizablePanelGroup } from "nsh/base";
import { Menu as DesktopMenu } from "nsh/desktop";
import type { ContestItemDetailJs, PreviewRequest, WorkspaceContest } from "xcpc-workstation/native";
import { Btn, DelayedSpinner, DifficultyText, FOCUS_RING, tip, TruncText } from "./kit";
import { t } from "./i18n";
import { Icon } from "./Icon";
import { AppMenu, MoreTrigger, SplitBtn } from "./Menu";
import { ErrorDisplay } from "./ErrorDisplay";
import { ContestStats, createFreeze, freezeBlockedCopy } from "./Contest";
import { Collapsible, createListMotion, DetailHeader, EmptyState, GUTTER, SidebarAction, SidebarToggle, WithSidebar } from "./layout";
import { hasContestItemOverrides, labels, moveItem, partitionContests } from "./logic";
import { PreviewCanvas, type CanvasController } from "./studio/PreviewCanvas";
import { popoverShadow } from "./theme";
import { showToast } from "./Toast";
import { errorOf, type UiError } from "./errors";
import { preview } from "./store/bridge";
import { setSidebarOpen, sidebarOpen } from "./store/prefs";
import {
  archivedExpanded,
  dialog,
  importPolygon,
  importingPolygon,
  openStudio,
  selectedContest,
  unfreezeFor,
} from "./store/studio";
import { activeRevision, info, refresh, workspaceVersion } from "./store/workspace";
import { createReorder } from "./studio/reorder";
import { StatusMark } from "./studio/StatusSlot";
import { markForPackageStatus } from "./studio/statusLogic";

import { chevronTransition, colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, ICON_SIZE, opacityTransition, RADIUS, ROW, SPACE, TOOLBAR, TYPE } from "./tokens";
const ROW_STRIDE = 54; // 52pt row + 2pt gap

function toggleContestArchive(
  id: string,
  archive: boolean,
  onError?: (err: UiError) => void,
) {
  const before = info().contests;
  const res = preview.setContestArchived(id, archive);
  if (!res.ok) {
    onError?.(errorOf(res, archive ? t("ctx.archiveContest") : t("ctx.unarchiveContest"))!);
    return;
  }
  if (archive) {
    if (selectedContest() === id) {
      const remainingActive = before.filter((c) => !c.archived && c.id !== id);
      selectedContest.set(remainingActive[0]?.id);
    }
  } else {
    selectedContest.set(id);
  }
  refresh();
}

export function ContestsView(props: { active: boolean }) {
  const rev = activeRevision(() => props.active);
  const contests = () => info().contests;
  const contestListMotion = createListMotion();
  contestListMotion.watchKeys(() => activeContests().map((c) => c.id));
  const contestDates = computed(() => {
    void rev();
    const map = new Map<string, string>();
    for (const c of contests()) {
      const date = preview.contestDetail(c.id).date?.trim();
      if (date) map.set(c.id, date);
    }
    return map;
  });
  const split = computed(() => partitionContests(contests()));
  const activeContests = () => split().active;
  const archivedContests = () => split().archived;
  const visibleContests = computed(() =>
    archivedExpanded() ? [...activeContests(), ...archivedContests()] : activeContests(),
  );
  const readOnly = () => info().readOnly;
  const listError = signal<UiError | undefined>(undefined);
  let listScroll: ScrollRef | undefined;
  let listHeight = 0;
  let listScrollY = 0;
  let archivedScroll: ScrollRef | undefined;
  let archivedHeight = 0;
  let archivedScrollY = 0;

  effect(() => {
    void workspaceVersion();
    listError.set(undefined);
  });

  effect(() => {
    const all = contests();
    const active = activeContests();
    const id = selectedContest();
    if (all.length === 0) {
      if (id !== undefined) queueMicrotask(() => selectedContest.set(undefined));
    } else if (id === undefined || !all.some((c) => c.id === id)) {
      const next = active[0]?.id ?? (archivedExpanded() ? archivedContests()[0]?.id : undefined);
      if (next !== id) queueMicrotask(() => selectedContest.set(next));
    }
  });

  function ensureActiveVisible(index: number) {
    if (!listScroll || listHeight <= 0 || index < 0) return;
    const rowTop = 8 + index * ROW_STRIDE;
    const rowBottom = rowTop + 52;
    if (rowTop < listScrollY + 8) {
      listScroll.scrollTo({ y: Math.max(0, rowTop - 8), animated: false });
    } else if (rowBottom > listScrollY + listHeight - 8) {
      listScroll.scrollTo({ y: Math.max(0, rowBottom - listHeight + 8), animated: false });
    }
  }

  function ensureArchivedVisible(index: number) {
    if (!archivedScroll || archivedHeight <= 0 || index < 0) return;
    const rowTop = 4 + index * ROW_STRIDE;
    const rowBottom = rowTop + 52;
    if (rowTop < archivedScrollY + 4) {
      archivedScroll.scrollTo({ y: Math.max(0, rowTop - 4), animated: false });
    } else if (rowBottom > archivedScrollY + archivedHeight - 4) {
      archivedScroll.scrollTo({ y: Math.max(0, rowBottom - archivedHeight + 4), animated: false });
    }
  }

  effect(() => {
    const id = selectedContest();
    if (!id) return;
    const activeIdx = activeContests().findIndex((c) => c.id === id);
    if (activeIdx >= 0) {
      ensureActiveVisible(activeIdx);
      return;
    }
    if (archivedExpanded()) {
      const archIdx = archivedContests().findIndex((c) => c.id === id);
      if (archIdx >= 0) {
        requestAnimationFrame(() => ensureArchivedVisible(archIdx));
      }
    }
  });

  function move(delta: number) {
    const list = visibleContests();
    if (list.length === 0) return;
    const cur = list.findIndex((c) => c.id === selectedContest());
    const i = cur < 0 ? 0 : Math.min(list.length - 1, Math.max(0, cur + delta));
    const target = list[i];
    selectedContest.set(target.id);
    if (target.archived) {
      const archIdx = archivedContests().findIndex((c) => c.id === target.id);
      ensureArchivedVisible(archIdx);
    } else {
      ensureActiveVisible(i);
    }
  }

  function openSelected() {
    const id = selectedContest();
    if (id && contests().some((c) => c.id === id)) openStudio({ target: "contest", id });
  }

  keymap.bind({ j: () => props.active && move(1), k: () => props.active && move(-1) }, { when: "notEditing" });
  keymap.bind("mod+shift+n", () => props.active && !readOnly() && dialog.set({ kind: "newContest" }));

  const renderContestRow = (c: () => WorkspaceContest, muted = false) => {
    const selected = () => c().id === selectedContest();
    const date = () => contestDates().get(c().id);
    const hasSecondLine = () => Boolean(date()) || c().frozen;
    return (
      <View
        testID={`contest-${c().id}`}
        onPress={(e) => {
          selectedContest.set(c().id);
          if (e.clickCount >= 2) openStudio({ target: "contest", id: c().id });
        }}
        onContextMenu={(e) => {
          const cur = c();
          selectedContest.set(cur.id);
          const ro = readOnly();
          const locked = cur.frozen || cur.archived || ro;
          void DesktopMenu.popup(
            [
              { label: locked ? t("common.view") : t("common.edit"), onSelect: () => openStudio({ target: "contest", id: cur.id }) },
              {
                label: t("contests.pickProblemsEllipsis"),
                disabled: locked,
                onSelect: () => dialog.set({ kind: "pickProblems", contestId: cur.id }),
              },
              {
                label: t("contests.newProblemAddEllipsis"),
                disabled: locked,
                onSelect: () => dialog.set({ kind: "newProblem", addTo: cur.id }),
              },
              { type: "separator" },
              {
                label: cur.archived ? t("contests.unarchive") : t("contests.archive"),
                disabled: ro,
                onSelect: () => toggleContestArchive(cur.id, !cur.archived, (err) => listError.set(err)),
              },
              { label: t("common.revealInFolder"), onSelect: () => void preview.revealInFolder(`contests/${cur.id}`) },
            ],
            e.pagePosition,
          );
        }}
        class={selected() ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
        style={{
          height: TOOLBAR,
          paddingLeft: SPACE[12],
          paddingRight: SPACE[12],
          borderRadius: RADIUS.sm,
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[8],
          opacity: muted && !selected() ? 0.78 : 1,
          ...colorTransition(),
        }}
      >
        <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
          <TruncText style={{ ...TYPE.body, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
            {c().name}
          </TruncText>
          <If when={hasSecondLine()}>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], minWidth: 0 }}>
              {/* The date truncates; the lock keeps a fixed 16pt slot and never shrinks (Phase 9D G-6). */}
              <TruncText
                style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                class="text-secondary-foreground"
              >
                {date() ?? ""}
              </TruncText>
              <If when={c().frozen}>
                <View testID={`contest-row-lock-${c().id}`} style={{ width: ICON_SIZE.md, flexShrink: 0, alignItems: "center" }}>
                  <Icon name="lock" size="sm" tone="muted-foreground" />
                </View>
              </If>
            </View>
          </If>
        </View>
      </View>
    );
  };

  let rootRef: ViewRef | undefined;
  effect(() => {
    if (props.active) {
      rootRef?.focus();
    }
  });

  return (
    <View
      ref={(r) => (rootRef = r)}
      focusable
      style={{ flex: 1, flexDirection: "row" }}
      class="bg-card"
      captureKeys={["up", "down", "enter"]}
      onKeyDown={(e) => {
        if (e.key === "ArrowDown") move(1);
        else if (e.key === "ArrowUp") move(-1);
        else if (e.key === "Enter") openSelected();
      }}
    >
      <If
        when={contests().length > 0}
        else={
          <EmptyState
            testID="contests-empty"
            icon="trophy"
            placement="tab"
            title={t("contests.emptyTitle")}
            hint={readOnly() ? t("common.readOnlyWorkspaceHint") : t("contests.emptyHint")}
            action={
              readOnly() ? undefined : (
                <SplitBtn
                  testID="contests-empty-new-contest"
                  menuTestID="contests-empty-new-more"
                  label={t("contests.newContest")}
                  icon="plus"
                  onPress={() => dialog.set({ kind: "newContest" })}
                  tooltip={tip(t("contests.newContest"), "mod+shift+n")}
                  menuEntries={[
                    {
                      id: "importPolygon",
                      label: `${t("packages.importContestPackage")}…`,
                      icon: "folderOpen",
                      disabled: readOnly() || importingPolygon(),
                    },
                  ]}
                  onMenuSelect={(id) => {
                    if (id === "importPolygon") void importPolygon();
                  }}
                  menuTooltip={tip(t("packages.importContestPackageTooltip"))}
                />
              )
            }
          />
        }
      >
      <WithSidebar
        open={sidebarOpen("contests") || !contests().some((c) => c.id === selectedContest())}
        testID="contests-sidebar"
        footer={
          <>
            <SidebarAction
              testID="contests-new-contest"
              icon="plus"
              label={t("contests.newContest")}
              disabled={readOnly()}
              tooltip={tip(readOnly() ? t("library.readOnlyCannotCreate") : t("contests.newContest"), readOnly() ? undefined : "mod+shift+n")}
              onPress={() => dialog.set({ kind: "newContest" })}
            />
            <AppMenu
              entries={[
                {
                  id: "importPolygon",
                  label: `${t("packages.importContestPackage")}…`,
                  icon: "folderOpen",
                  disabled: readOnly() || importingPolygon(),
                },
              ]}
              onSelect={(id) => {
                if (id === "importPolygon") void importPolygon();
              }}
              trigger={<SidebarAction testID="contests-new-more" icon="chevronDown" tooltip={tip(t("packages.importContestPackageTooltip"))} />}
            />
          </>
        }
        sidebar={
          <>
        <Scroll
          ref={(r) => (listScroll = r)}
          style={{ flex: 1 }}
          onLayout={(e) => (listHeight = e.bounds.size.height)}
          onScroll={(e) => (listScrollY = e.offset.y)}
        >
          <View ref={(r) => contestListMotion.containerRef(r)} style={{ padding: SPACE[8], gap: SPACE[2] }}>
            <Each of={activeContests()} key={(c) => c.id}>
              {(c) => (
                <View style={contestListMotion.rowStyle(c().id)}>
                  {renderContestRow(c, false)}
                </View>
              )}
            </Each>
          </View>
        </Scroll>
        <If when={listError()}>
          <View style={{ padding: SPACE[8], borderTopWidth: 1 }} class="border-border">
            <ErrorDisplay error={listError()} onDismiss={() => listError.set(undefined)} />
          </View>
        </If>
        <If when={archivedContests().length > 0}>
          <View style={{ borderTopWidth: 1, flexShrink: 0 }} class="border-border bg-card">
            <View
              testID="archived-contests-toggle"
              onPress={() => archivedExpanded.set(!archivedExpanded())}
              class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
              style={{
                height: ROW.table,
                paddingLeft: SPACE[12],
                paddingRight: SPACE[12],
                flexDirection: "row",
                alignItems: "center",
                gap: SPACE[6],
                ...colorTransition(),
              }}
            >
              <Icon
                name="chevronDown"
                size="sm"
                tone="muted-foreground"
                style={{
                  transform: archivedExpanded() ? "rotate(0deg)" : "rotate(-90deg)",
                  ...chevronTransition(),
                }}
              />
              <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                {t("contests.archived")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                {String(archivedContests().length)}
              </Text>
            </View>
            <Collapsible open={archivedExpanded()}>
              <Scroll
                ref={(r) => (archivedScroll = r)}
                style={{ maxHeight: 220 }}
                onLayout={(e) => (archivedHeight = e.bounds.size.height)}
                onScroll={(e) => (archivedScrollY = e.offset.y)}
              >
                <View style={{ paddingLeft: SPACE[8], paddingRight: SPACE[8], paddingTop: SPACE[2], paddingBottom: SPACE[8], gap: SPACE[2] }}>
                  <Each of={archivedContests()} key={(c) => c.id}>
                    {(c) => renderContestRow(c, true)}
                  </Each>
                </View>
              </Scroll>
            </Collapsible>
          </View>
        </If>
          </>
        }
      >
        <If
          when={selectedContest() && contests().some((c) => c.id === selectedContest())}
          else={
            <EmptyState
              placement="local"
              icon="trophy"
              title={t("contests.noActiveTitle")}
              hint={t("contests.noActiveHint")}
              action={
                readOnly() ? undefined : (
                  <Btn label={t("contests.newContest")} icon="plus" variant="primary" onPress={() => dialog.set({ kind: "newContest" })} tooltip={tip(t("contests.newContest"), "mod+shift+n")} />
                )
              }
            />
          }
        >
          <ContestPanel id={selectedContest()!} active={props.active} />
        </If>
      </WithSidebar>
      </If>
    </View>
  );
}

function ContestPanel(props: { id: string; active: boolean }) {
  const rev = activeRevision(() => props.active);
  const detail = computed(() => {
    void rev();
    return preview.contestDetail(props.id);
  });
  const f = createFreeze();
  const actionError = signal<UiError | undefined>(undefined);
  const pendingOrder = signal<string[] | undefined>(undefined);
  const hoveredId = signal<string | undefined>(undefined);
  let canvas: CanvasController | undefined;
  const open = (label?: string) => openStudio({ target: "contest", id: props.id, label });
  const readOnly = () => info().readOnly;
  const viewOnly = () => detail().frozen || detail().archived || readOnly();

  // Recompile reader preview when workspace revision bumps while this panel is visible.
  let lastRev = rev();
  effect(() => {
    const cur = rev();
    if (props.active && cur !== lastRev) {
      lastRev = cur;
      if (detail().items.length > 0) canvas?.compile();
    }
  });

  const previewRequest = (): PreviewRequest => ({
    target: "contest",
    id: props.id,
    book: "statements",
    path: "",
    text: "",
  });

  // Clear stale freeze/action errors and pending drag order whenever switching contests or workspaces.
  effect(() => {
    void props.id;
    void workspaceVersion();
    f.reset();
    actionError.set(undefined);
    pendingOrder.set(undefined);
    hoveredId.set(undefined);
  });

  effect(() => {
    const p = pendingOrder();
    if (p && detail().items.map((i) => i.id).join() === p.join()) {
      queueMicrotask(() => pendingOrder.set(undefined));
    }
  });

  const items = computed(() => {
    const base = detail().items;
    const p = pendingOrder();
    const ordered = p ? p.map((id) => base.find((i) => i.id === id)).filter((x) => x !== undefined) : base;
    const ls = labels(ordered.length);
    return ordered.map((item, i) => ({ item, label: ls[i] }));
  });

  const hasRated = computed(() => items().some((x) => x.item.difficulty != null));
  const hasStatus = computed(() =>
    items().some((x) => x.item.missing || markForPackageStatus(x.item.packageStatus) !== "unchecked"),
  );
  const canDrag = () => !viewOnly() && items().length > 1;
  // P-3: date, then subtitle, spaced (no separators); the language shows only when not the default (中文).
  const metaItems = computed(() =>
    [detail().date?.trim() ?? "", detail().location?.trim() ?? "", detail().language === "english" ? "English" : ""].filter(Boolean),
  );

  const commitReorder = (from: number, to: number) => {
    const ids = moveItem(
      items().map((x) => x.item.id),
      from,
      to,
    );
    pendingOrder.set(ids);
    const res = preview.composeContest(props.id, ids);
    if (!res.ok) {
      pendingOrder.set(undefined);
      actionError.set(errorOf(res, t("ctx.reorderContest")));
      return;
    }
    actionError.set(undefined);
    refresh();
  };

  const reorder = createReorder(commitReorder);

  effect(() => {
    reorder.prune(items().length);
  });

  const reveal = async () => {
    const res = await preview.revealInFolder(`contests/${props.id}`);
    actionError.set(res.ok ? undefined : errorOf(res));
  };

  const requestRemoveProblem = (targetItem: ContestItemDetailJs) => {
    if (viewOnly()) return;
    const afterRemoved = () => {
      pendingOrder.set(undefined);
      hoveredId.set(undefined);
      actionError.set(undefined);
      refresh();
    };
    if (hasContestItemOverrides(targetItem)) {
      dialog.set({
        kind: "removeContestProblem",
        contestId: props.id,
        problemId: targetItem.id,
        title: targetItem.title,
        onRemoved: afterRemoved,
      });
      return;
    }
    const res = preview.removeProblemFromContest(props.id, targetItem.id);
    if (!res.ok) {
      actionError.set(errorOf(res, t("ctx.removeContestProblem")));
      return;
    }
    afterRemoved();
    showToast({ tone: "success", text: t("contests.removedProblemToast", { title: targetItem.title }) });
  };

  return (
    <View style={{ flex: 1, minWidth: 0 }}>
      <DetailHeader
        bordered
        size="lg"
        leading={
          <SidebarToggle
            testID="contests-sidebar-toggle"
            open={sidebarOpen("contests")}
            onToggle={() => setSidebarOpen("contests", !sidebarOpen("contests"))}
          />
        }
        title={detail().name}
        badge={
          detail().frozen || detail().archived ? (
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
              <If when={detail().frozen}>
                <View style={{ height: CONTROL.sm, paddingLeft: SPACE[6], paddingRight: SPACE[8], borderRadius: RADIUS.xs, flexDirection: "row", alignItems: "center", gap: SPACE[4] }} class="bg-muted">
                  <Icon name="lock" size="sm" />
                  <Text style={TYPE.caption} class="text-secondary-foreground">
                    {t("contests.finalized")}
                  </Text>
                </View>
              </If>
              <If when={detail().archived}>
                <View style={{ height: CONTROL.sm, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.xs, flexDirection: "row", alignItems: "center" }} class="bg-muted">
                  <Text style={TYPE.caption} class="text-secondary-foreground">
                    {t("contests.archived")}
                  </Text>
                </View>
              </If>
            </View>
          ) : undefined
        }
        actions={
          <>
            <If
              when={detail().archived}
              else={
                <If
                  when={detail().frozen}
                  else={
                    <Btn
                      tooltip={tip(readOnly() ? t("contests.readOnlyCannotFinalize") : t("contests.finalizeTooltip"))}
                      disabled={f.busy() || readOnly() || detail().items.length === 0}
                      onPress={() => void f.freeze(props.id)}
                      style={{ minWidth: 76 }}
                    >
                      <View style={{ width: 15, height: 15, alignItems: "center", justifyContent: "center" }}>
                        <If when={f.busyVisible()} else={<Icon name="stamp" size="md" tone="foreground" />}>
                          <DelayedSpinner active={f.busy()} size={13} />
                        </If>
                      </View>
                      <Text class="text-foreground" style={{ fontSize: FONT_SIZE.body }}>
                        {t("contests.finalize")}
                      </Text>
                    </Btn>
                  }
                >
                  <Btn
                    icon="lockOpen"
                    label={t("contests.reopen")}
                    disabled={readOnly()}
                    tooltip={tip(readOnly() ? t("contests.readOnlyCannotReopen") : t("contests.reopenTooltip"))}
                    onPress={() => unfreezeFor.set(props.id)}
                  />
                </If>
              }
            >
              <Btn
                icon="rotateCcw"
                label={t("contests.unarchive")}
                disabled={readOnly()}
                tooltip={tip(readOnly() ? t("contests.readOnlyCannotUnarchive") : t("contests.unarchiveTooltip"))}
                onPress={() => toggleContestArchive(props.id, false, (e) => actionError.set(e))}
                testID="contest-unarchive"
              />
            </If>
            <Btn
              variant={detail().items.length > 0 || viewOnly() ? "primary" : "outline"}
              icon={viewOnly() ? "fileText" : "pencil"}
              label={viewOnly() ? t("common.view") : t("common.edit")}
              tooltip={tip(
                detail().archived
                  ? t("contests.editTooltip.archived")
                  : detail().frozen
                    ? t("contests.editTooltip.finalized")
                    : readOnly()
                      ? t("contests.editTooltip.readOnly")
                      : t("contests.editTooltip.editable"),
                "enter",
              )}
              onPress={() => open()}
              testID="contest-edit"
            />
            <AppMenu
              align="end"
              entries={[
                { id: "pickProblems", label: t("contests.pickProblemsEllipsis"), icon: "listPlus", disabled: viewOnly() },
                { id: "newProblem", label: t("contests.newProblemAddEllipsis"), icon: "plus", disabled: viewOnly() },
                { separator: true, id: "sep" },
                {
                  id: "archive",
                  label: detail().archived ? t("contests.unarchive") : t("contests.archive"),
                  icon: detail().archived ? "rotateCcw" : "folder",
                  disabled: readOnly(),
                },
                { id: "reveal", label: t("common.revealInFolder"), icon: "folderOpen" },
              ]}
              onSelect={(id) => {
                if (id === "pickProblems") dialog.set({ kind: "pickProblems", contestId: props.id });
                else if (id === "newProblem") dialog.set({ kind: "newProblem", addTo: props.id });
                else if (id === "archive") toggleContestArchive(props.id, !detail().archived, (e) => actionError.set(e));
                else if (id === "reveal") void reveal();
              }}
              trigger={<MoreTrigger testID="contest-more" />}
            />
          </>
        }
      />
      <If when={f.error() || actionError()}>
        <View style={{ paddingLeft: GUTTER, paddingRight: GUTTER, paddingTop: SPACE[12] }}>
          <ErrorDisplay
            error={f.error() ? { ...f.error()!, context: undefined } : actionError()}
            onDismiss={() => {
              f.reset();
              actionError.set(undefined);
            }}
            locate={
              f.error()
                ? f.findings().slice(0, 4).map((d) => ({
                    label: d.code?.startsWith("package_")
                      ? d.message
                      : d.file
                        ? `${d.file}${d.line ? `:${d.line}` : ""}`
                        : d.message,
                    onPress: () => {
                      if (d.code?.startsWith("package_") && d.file) {
                        const m = d.file.match(/^problems\/([^/]+)\//);
                        if (m) {
                          openStudio({ target: "problem", id: m[1], initialTab: "build" });
                          return;
                        }
                      }
                      open(detail().items.find((i) => d.file?.startsWith(`problems/${i.id}/`))?.label);
                    },
                  }))
                : undefined
            }
            action={
              f.error() && f.findings().length > 0 ? (
                <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                  {f.findings().length > 4
                    ? t("contests.freezeBlockedMore", {
                        summary: freezeBlockedCopy(f.findings().length),
                        more: f.findings().length - 4,
                      })
                    : freezeBlockedCopy(f.findings().length)}
                </Text>
              ) : undefined
            }
          />
        </View>
      </If>
      <If
        when={detail().items.length > 0}
        else={
          <EmptyState
            placement="local"
            icon="listPlus"
            title={t("contests.emptyProblemsTitle")}
            hint={
              detail().archived
                ? t("contests.emptyProblemsArchivedHint")
                : readOnly()
                  ? t("common.readOnlyWorkspaceHint")
                  : t("contests.emptyProblemsHint")
            }
            action={
              !viewOnly() ? (
                <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                  <Btn
                    label={t("contests.pickProblems")}
                    icon="listPlus"
                    variant="primary"
                    onPress={() => dialog.set({ kind: "pickProblems", contestId: props.id })}
                  />
                  <Btn
                    label={t("contests.newProblemAdd")}
                    icon="plus"
                    variant="outline"
                    onPress={() => dialog.set({ kind: "newProblem", addTo: props.id })}
                  />
                </View>
              ) : undefined
            }
          />
        }
      >
        <ResizablePanelGroup handleClass="bg-border w-px group-hover:bg-primary/50 group-active:bg-primary transition-colors">
          <ResizablePanel size={400} minSize={300} maxSize={540}>
            <Scroll
              smoothWheel
              style={{ flex: 1 }}
              onMouseMove={(e) => reorder.move(e)}
              onMouseUp={(e) => reorder.end(e)}
              onMouseLeave={(e) => {
                reorder.leave(e);
                hoveredId.set(undefined);
              }}
            >
              <View style={{ paddingTop: SPACE[12], paddingLeft: GUTTER, paddingRight: GUTTER, paddingBottom: SPACE[24], gap: SPACE[16] }}>
                <If when={metaItems().length > 0}>
                  <View style={{ flexDirection: "row", flexWrap: "wrap", columnGap: SPACE[12], rowGap: SPACE[2], paddingLeft: SPACE[8] }}>
                    <Each of={metaItems()} key="index">
                      {(meta) => (
                        <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                          {meta()}
                        </Text>
                      )}
                    </Each>
                  </View>
                </If>
                <View ref={(v) => reorder.container(v)}>
                  <Each of={items()} key={(x) => x.item.id}>
                    {(x, index) => {
                      const dragging = () => reorder.drag()?.from === index();
                      const showHandle = () => canDrag() && (hoveredId() === x().item.id || dragging());
                      return (
                        <View
                          ref={reorder.bindRow(index)}
                          testID={`contest-problem-${x().item.id}`}
                          onMouseEnter={() => hoveredId.set(x().item.id)}
                          onMouseLeave={() => {
                            if (hoveredId() === x().item.id) hoveredId.set(undefined);
                          }}
                          onPressDown={(e) => canDrag() && reorder.pressDown(index(), e, items().length)}
                          onPress={() => reorder.clicked() && !x().item.missing && open(x().label)}
                          onContextMenu={(e) => {
                            const cur = x().item;
                            const curLabel = x().label;
                            const idx = index();
                            const locked = viewOnly();
                            const total = items().length;
                            const entries: Parameters<typeof DesktopMenu.popup>[0][number][] = [];
                            if (!cur.missing) {
                              entries.push(
                                {
                                  label: locked ? t("common.view") : t("common.edit"),
                                  onSelect: () => open(curLabel),
                                },
                                {
                                  label: t("common.revealInFolder"),
                                  onSelect: () => void preview.revealInFolder(`problems/${cur.id}`),
                                },
                                { type: "separator" },
                              );
                            }
                            entries.push(
                              {
                                label: t("contests.problem.moveUp"),
                                disabled: locked || idx <= 0,
                                onSelect: () => commitReorder(idx, idx - 1),
                              },
                              {
                                label: t("contests.problem.moveDown"),
                                disabled: locked || idx >= total - 1,
                                onSelect: () => commitReorder(idx, idx + 1),
                              },
                              { type: "separator" },
                              {
                                label: t("contests.removeProblem"),
                                disabled: locked,
                                destructive: true,
                                onSelect: () => requestRemoveProblem(cur),
                              },
                            );
                            void DesktopMenu.popup(entries, e.pagePosition);
                          }}
                          tooltip={x().item.missing ? tip(t("contests.missingProblemTooltip")) : undefined}
                          class={
                            dragging()
                              ? "bg-card border border-border"
                              : x().item.missing
                                ? `${index() === 0 ? "border border-transparent" : "border border-transparent border-t-border"} ${FOCUS_RING}`
                                : `${index() === 0 ? "border border-transparent" : "border border-transparent border-t-border"} hover:bg-muted active:bg-accent ${FOCUS_RING}`
                          }
                          style={{
                            height: ROW.list,
                            paddingLeft: SPACE[8],
                            paddingRight: SPACE[12],
                            flexDirection: "row",
                            alignItems: "center",
                            gap: SPACE[8],
                            borderRadius: dragging() ? RADIUS.sm : RADIUS.none,
                            zIndex: reorder.isElevated(index()) ? 2 : 0,
                            transform: reorder.rowTransform(index()),
                            boxShadow: reorder.isElevated(index()) ? popoverShadow() : "none",
                            cursor: canDrag() ? (dragging() ? "grabbing" : "grab") : "default",
                            opacity: x().item.missing ? 0.65 : 1,
                            ...colorTransition(),
                          }}
                        >
                          <View
                            style={{
                              width: 16,
                              flexShrink: 0,
                              alignItems: "center",
                              justifyContent: "center",
                              opacity: showHandle() ? 1 : 0,
                              ...opacityTransition(),
                            }}
                          >
                            <Icon name="gripVertical" size="sm" tone="muted-foreground" />
                          </View>
                          <Text
                            style={{ width: 22, flexShrink: 0, numberOfLines: 1, ...TYPE.strong, fontVariant: ["tabular-nums"] }}
                            class="text-foreground"
                          >
                            {x().label}
                          </Text>
                          <View style={{ flex: 1, minWidth: 0 }}>
                            <If
                              when={x().item.missing}
                              else={
                                <TruncText
                                  style={{ ...TYPE.body, numberOfLines: 1, textOverflow: "ellipsis" }}
                                  class="text-foreground"
                                >
                                  {x().item.title}
                                </TruncText>
                              }
                            >
                              <Text
                                style={{ ...TYPE.body, numberOfLines: 1, textOverflow: "ellipsis" }}
                                class="text-destructive"
                              >
                                {t("contests.missingSuffix", { title: x().item.title })}
                              </Text>
                            </If>
                          </View>
                          <If when={hasStatus()}>
                            <If
                              when={x().item.missing}
                              else={
                                <StatusMark
                                  kind={markForPackageStatus(x().item.packageStatus)}
                                  tooltip={x().item.packageStatus === "failed" ? tip(t("library.package.failed")) : undefined}
                                />
                              }
                            >
                              <View style={{ flexShrink: 0 }} tooltip={tip(t("contests.missingProblemTooltip"))}>
                                <Icon name="triangleAlert" size="sm" tone="destructive" />
                              </View>
                            </If>
                          </If>
                          <Text
                            style={{ width: 92, flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis", ...TYPE.caption, textAlign: "right", fontVariant: ["tabular-nums"] }}
                            class="text-secondary-foreground"
                          >
                            {[x().item.limits.time, x().item.limits.memory].filter(Boolean).join(" / ")}
                          </Text>
                          <If when={hasRated()}>
                            <DifficultyText level={x().item.difficulty} />
                          </If>
                        </View>
                      );
                    }}
                  </Each>
                  <If when={!viewOnly()}>
                    <View
                      testID="contest-pick-problems"
                      onPress={() => dialog.set({ kind: "pickProblems", contestId: props.id })}
                      class={`hover:bg-muted active:bg-accent border-border ${FOCUS_RING}`}
                      style={{
                        height: ROW.list,
                        paddingLeft: SPACE[32],
                        paddingRight: SPACE[12],
                        borderTopWidth: 1,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[8],
                        ...colorTransition(),
                      }}
                    >
                      <Icon name="plus" size="sm" tone="muted-foreground" />
                      <Text style={TYPE.body} class="text-muted-foreground">
                        {t("contests.pickProblems")}
                      </Text>
                    </View>
                  </If>
                </View>
                <ContestStats id={props.id} active={props.active} />
              </View>
            </Scroll>
          </ResizablePanel>

          <ResizablePanel minSize={320}>
            <PreviewCanvas
              request={previewRequest}
              controller={(c) => (canvas = c)}
              readerMode
              active={props.active}
            />
          </ResizablePanel>
        </ResizablePanelGroup>
      </If>
    </View>
  );
}

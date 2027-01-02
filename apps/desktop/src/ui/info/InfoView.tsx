// Info Hub top-level space (`docs/specs/info/hub.md` §8.1, `9a-polish.md` P-2 / P-7).
// Top `SpaceTabs` (Phase 9D G-1): `导航 | 动态 | 赛程 | 看榜 | 百科` on the left (赛程 since Phase 10); on the right one fixed set of slots shared by both
// views (refresh as an icon that spins in place, `添加` acting on the current view, `管理源`).
// The board stays mounted once opened (hidden, not unmounted), so switching segments and back
// returns to the same page and scroll position and a running VP keeps its clock. On the board's
// deep pages (a contest, its standings, a VP) the source controls on the right hide.
// Background refresh on enter is silent; a refresh the user asked for reports failures in one
// plain-language toast that opens the source manager.

import { computed, effect, signal, View } from "nsh";
import { t } from "../i18n";
import { Btn, createTransientFlag, DelayedSpinner, IconBtn, tip } from "../kit";
import { CONTROL, SPACE } from "../tokens";
import { SpaceTabs } from "../layout";
import {
  activeVpSessionId,
  boardOpenContestId,
  bumpInfoRevision,
  wikiManagerOpen,
  infoRevision,
  infoSourceManagerOpen,
  infoSubTab,
  infoSyncTrigger,
  setInfoSubTab,
} from "./infoStore";
import { preview } from "../store/bridge";
import { openGetMore } from "../store/navigation";
import { pluginsRevision } from "../store/plugins";
import { activeStampedEffect, refresh } from "../store/workspace";
import { vpInTraining } from "../training/trainingRouteStore";
import { showErrorToast, showToast } from "../Toast";
import { BoardView } from "./BoardView";
import { FeedView } from "./FeedView";
import type { InfoSourceJs } from "xcpc-workstation/native";
import {
  hasEnabledFeedSources,
  hasInfoTabContent,
  hasRefreshableBoardSources,
  hasRefreshableNavSources,
} from "./infoLogic";
import { NavView } from "./NavView";
import { ScheduleView } from "./ScheduleView";
import { SourceManagerModal, type AddMode } from "./SourceManagerModal";
import { WikiView } from "./WikiView";

export function InfoView(props: { active: boolean }) {
  const sources = signal<InfoSourceJs[]>([]);
  const syncing = signal(false);
  const addLinkOpen = signal(false);
  const navHasEntries = signal(false);
  /** The source manager opens on the current segment (百科 has no sources: 导航). */
  const managerMode = computed<AddMode>(() => {
    const tab = infoSubTab();
    return (tab === "wiki" || tab === "schedule" ? "nav" : tab) as AddMode;
  });
  const refreshedFlag = createTransientFlag(1600);
  const scheduleSyncing = signal(false);
  const scheduleRefreshedFlag = createTransientFlag(1600);
  let silentSyncedOnce = false;
  let lastHandledSyncTrigger = infoSyncTrigger();

  async function runScheduleSync(silent: boolean) {
    if (scheduleSyncing()) return;
    if (!silent) scheduleSyncing.set(true);
    try {
      const report = await preview.syncOj(null, false);
      if (report.error) {
        if (!silent) {
          showErrorToast(report, { fallbackKey: "info.schedule.syncFailed", plugin: true });
        }
        return;
      }
      refresh();
      if (!silent) scheduleRefreshedFlag.trigger();
    } catch (err) {
      if (!silent) {
        showErrorToast(err, { fallbackKey: "info.schedule.syncFailed", plugin: true });
      }
    } finally {
      if (!silent) scheduleSyncing.set(false);
    }
  }

  function loadSources(): boolean {
    const res = preview.infoListSources(null, false);
    sources.set(res.ok ? res.sources : []);
    return res.ok;
  }

  async function runSync(force: boolean, silent: boolean) {
    if (syncing()) return;
    if (!silent) syncing.set(true);
    try {
      const res = await preview.infoSyncAsync(null, force);
      if (res.ok) {
        const results = res.results;
        const changed = results.some((r) => r.status === "updated" || r.itemsUpserted > 0);
        if (changed || !silent) {
          bumpInfoRevision();
        }
        if (!silent) {
          const failed = results.filter((r) => r.status === "error").length;
          if (failed > 0) {
            loadSources();
            showToast({
              tone: "issues",
              text: t("info.sync.failedCount", { count: failed }),
              action: {
                label: t("info.sync.view"),
                run: openManager,
              },
            });
          } else {
            refreshedFlag.trigger();
          }
        }
      } else if (!silent) {
        showToast({ tone: "issues", text: t("info.sync.failed") });
      }
    } finally {
      if (!silent) syncing.set(false);
    }
  }

  function openManager() {
    infoSourceManagerOpen.set(true);
  }

  // Reload source list whenever active and revision changed.
  activeStampedEffect(
    () => props.active,
    () => infoRevision(),
    () => loadSources(),
  );

  // Silent background refresh on first enter (zero flash, reads local cache immediately), and
  // again whenever plugins changed since (a newly trusted or enabled info source fills in by itself).
  let syncedPluginsRevision = -1;
  effect(() => {
    if (!props.active) return;
    const rev = pluginsRevision();
    if (!silentSyncedOnce || rev !== syncedPluginsRevision) {
      const pluginsChanged = silentSyncedOnce;
      silentSyncedOnce = true;
      syncedPluginsRevision = rev;
      void runSync(pluginsChanged, true);
    }
  });

  // Handle explicit sync triggers from Command Palette (`Cmd+K` -> "刷新信息源").
  effect(() => {
    const trig = infoSyncTrigger();
    if (trig !== lastHandledSyncTrigger) {
      lastHandledSyncTrigger = trig;
      void runSync(true, false);
    }
  });

  const boardMounted = signal(false);
  effect(() => {
    if (infoSubTab() === "board") boardMounted.set(true);
  });
  const boardDeep = computed(
    () => infoSubTab() === "board" && Boolean(boardOpenContestId() || (activeVpSessionId() && !vpInTraining())),
  );

  const canRefresh = computed(
    () =>
      hasEnabledFeedSources(sources()) ||
      hasRefreshableNavSources(sources()) ||
      hasRefreshableBoardSources(sources()),
  );

  // S13: hide top-bar actions when the active tab has no content/sources (empty state has its own CTAs).
  const hasTabSources = computed(() => hasInfoTabContent(infoSubTab(), sources(), navHasEntries()));

  return (
    <View style={{ flex: 1, flexDirection: "column", minHeight: 0 }} class="bg-card" testID="info-view">
      <SpaceTabs
        testID="info-toolbar"
        items={[
          { value: "schedule" as const, label: t("info.tab.schedule"), testID: "info-tab-schedule" },
          { value: "board" as const, label: t("info.tab.board"), testID: "info-tab-board" },
          { value: "wiki" as const, label: t("info.tab.wiki"), testID: "info-tab-wiki" },
          { value: "feed" as const, label: t("info.tab.feed"), testID: "info-tab-feed" },
          { value: "nav" as const, label: t("info.tab.nav"), testID: "info-tab-nav" },
        ]}
        value={infoSubTab()}
        onChange={(v) => setInfoSubTab(v)}
        trailing={
          <>
            <If when={infoSubTab() !== "wiki" && infoSubTab() !== "schedule" && !boardDeep() && hasTabSources()}>
              {/* Refresh is leftmost so appearing never moves the other controls (C8: icon button). */}
              <If when={canRefresh()}>
                <View style={{ width: CONTROL.md, height: CONTROL.md, alignItems: "center", justifyContent: "center" }}>
                  <If
                    when={!syncing()}
                    else={<DelayedSpinner active size={14} />}
                  >
                    <IconBtn
                      testID="info-toolbar-refresh"
                      icon={refreshedFlag.active() ? "check" : "refreshCw"}
                      tone={refreshedFlag.active() ? "primary" : "secondary-foreground"}
                      tooltip={tip(t("info.action.refresh"), infoSubTab() === "feed" ? "r" : undefined)}
                      onPress={() => void runSync(true, false)}
                    />
                  </If>
                </View>
              </If>
              {/* S14: remove generic 「添加」; keep 「+ 添加网站」 on 导航 only. */}
              <If when={infoSubTab() === "nav"}>
                <Btn
                  testID="info-toolbar-add"
                  variant="outline"
                  icon="plus"
                  label={t("info.action.addLink")}
                  onPress={() => addLinkOpen.set(true)}
                />
              </If>
              <Btn
                testID="info-toolbar-manage-sources"
                variant="outline"
                icon="slidersHorizontal"
                label={t("info.action.manageSources")}
                onPress={openManager}
              />
            </If>
            <If when={infoSubTab() === "schedule"}>
              <View style={{ width: CONTROL.md, height: CONTROL.md, alignItems: "center", justifyContent: "center" }}>
                <If when={!scheduleSyncing()} else={<DelayedSpinner active size={14} />}>
                  <IconBtn
                    testID="info-toolbar-sync-schedule"
                    icon={scheduleRefreshedFlag.active() ? "check" : "refreshCw"}
                    tone={scheduleRefreshedFlag.active() ? "primary" : "secondary-foreground"}
                    tooltip={tip(t("info.action.refresh"))}
                    onPress={() => void runScheduleSync(false)}
                  />
                </If>
              </View>
            </If>
            <If when={infoSubTab() === "wiki"}>
              <Btn
                testID="info-toolbar-wiki-manage"
                variant="outline"
                icon="slidersHorizontal"
                label={t("info.wiki.manage")}
                onPress={() => wikiManagerOpen.set(true)}
              />
            </If>
          </>
        }
      />

      <View style={{ flex: 1, minHeight: 0, flexDirection: "column", position: "relative" }}>
        <If when={infoSubTab() === "feed"}>
          <FeedView
            active={props.active && infoSubTab() === "feed"}
            sources={sources()}
            onOpenSourceManager={openManager}
            onBrowsePacks={() => openGetMore("info", "feed")}
            onRefresh={() => void runSync(true, false)}
          />
        </If>
        <If when={infoSubTab() === "nav"}>
          <NavView
            active={props.active && infoSubTab() === "nav"}
            sources={sources()}
            addLinkOpen={addLinkOpen()}
            onCloseAddLink={() => addLinkOpen.set(false)}
            onOpenAddLink={() => addLinkOpen.set(true)}
            onBrowsePacks={() => openGetMore("info", "nav")}
            onHasEntriesChange={(has) => navHasEntries.set(has)}
          />
        </If>
        <If when={infoSubTab() === "schedule"}>
          <ScheduleView
            active={props.active && infoSubTab() === "schedule"}
            onSilentSync={() => void runScheduleSync(true)}
          />
        </If>
        <If when={boardMounted()}>
          {/* Stacked and hidden, not `display: none` (which tears down the native views and their scroll offsets). */}
          <View
            style={{
              position: "absolute",
              top: 0,
              right: 0,
              bottom: 0,
              left: 0,
              flexDirection: "column",
              visibility: infoSubTab() === "board" ? "visible" : "hidden",
              pointerEvents: infoSubTab() === "board" ? "auto" : "none",
            }}
          >
            <BoardView
              active={props.active && infoSubTab() === "board"}
              onOpenSourceManager={openManager}
              onBrowsePacks={() => openGetMore("info", "board")}
            />
          </View>
        </If>
        <If when={infoSubTab() === "wiki"}>
          <WikiView active={props.active && infoSubTab() === "wiki"} />
        </If>
      </View>

      <SourceManagerModal
        open={infoSourceManagerOpen()}
        initialMode={managerMode()}
        onClose={() => infoSourceManagerOpen.set(false)}
        sources={sources()}
        onChanged={() => {
          loadSources();
          bumpInfoRevision();
        }}
        onGetMore={(mode) => openGetMore("info", mode)}
      />
    </View>
  );
}

import "./src/ui/theme";
import { cleanup, computed, effect, keymap, mount, registerFont, signal, Text, View, type JSX } from "nsh";
import { Preview } from "xcpc-workstation/native";
import { CommandPalette } from "./src/ui/CommandPalette";
import { UnfreezeDialog } from "./src/ui/Contest";
import { AuthoringView } from "./src/ui/AuthoringView";
import { Dialogs } from "./src/ui/Dialogs";
import { ErrorDisplay } from "./src/ui/ErrorDisplay";
import { Btn, Chevron, FOCUS_RING, Kbd, tip } from "./src/ui/kit";
import { InsetPanel } from "./src/ui/layout";
import { Icon } from "./src/ui/Icon";
import { locale, t } from "./src/ui/i18n";
import { InfoView } from "./src/ui/info/InfoView";
import { pathBase, visibleSpaces, windowTitle } from "./src/ui/logic";
import { AppMenu, type MenuEntry } from "./src/ui/Menu";
import { colorTransition, studioExitMs, studioTransform, studioTransition } from "./src/ui/tokens";
import { NavRail } from "./src/ui/NavRail";
import { NewWorkspaceModal } from "./src/ui/NewWorkspaceModal";
import { NoWorkspaceView } from "./src/ui/NoWorkspaceView";
import { OjWebFetchProxyHost } from "./src/ui/ojWebSession";
import { GetMoreModal } from "./src/ui/GetMoreModal";
import { WorkspaceMissingExtensionsModal } from "./src/ui/WorkspaceMissingExtensionsModal";
import { formatAppVersion, readAboutInfo, SettingsView } from "./src/ui/SettingsView";
import { ShortcutsModal, shortcutsOpen } from "./src/ui/ShortcutsModal";
import { NewSnippetModal, NewTrdModal } from "./src/ui/snippets/NewSnippetModal";
import { NotesView } from "./src/ui/notes/NotesView";
import { SnippetsView } from "./src/ui/snippets/SnippetsView";
import { SnippetStudio } from "./src/ui/snippets/SnippetStudio";
import { TrdStudio } from "./src/ui/snippets/TrdStudio";
import { StudioView } from "./src/ui/studio/StudioView";
import { ToastHost } from "./src/ui/Toast";
import { ToolsView } from "./src/ui/ToolsView";
import { TrainingView } from "./src/ui/TrainingView";
import interVariableFontUrl from "./src/ui/fonts/InterVariable.woff2?url";
import jetBrainsMonoRegularFontUrl from "./src/ui/fonts/JetBrainsMono-Regular.woff2?url";
import jetBrainsMonoSemiBoldFontUrl from "./src/ui/fonts/JetBrainsMono-SemiBold.woff2?url";
import { fontsReady, popoverShadow, uiFontSource } from "./src/ui/theme";
import { TITLE_BAR, TitleBar, useWindowTitle } from "./src/ui/TitleBar";
import { AiCompanionPanel } from "./src/ui/ai/AiCompanionPanel";
import { AiTopBarButton } from "./src/ui/ai/AiTopBarButton";
import { bindDiagnosticsLifecycle, openDiagnosticsWindow } from "./src/ui/o11y/windowManager";
import { startCompanion } from "./src/ui/practice/companionStore";
import { syncTraceStatus, traceInteraction } from "./src/ui/trace";
import { hydrateUpdaterPrefs, scheduleStartupUpdateCheck } from "./src/ui/updater";
import { aiEnabled, toggleAiPanel } from "./src/ui/ai/aiStore";
import { activeSnippetStudio, activeTrdStudio } from "./src/ui/snippets/snippetsStore";
import { bootstrapDesktopStore } from "./src/ui/store/bootstrap";
import { preview } from "./src/ui/store/bridge";
import {
  brandReplayOpen,
  canHideSpace,
  firstVisibleSpace,
  goSpace,
  navOpts,
  newWorkspaceModalOpen,
  paletteOpen,
  requestNewWorkspace,
  setSpaceHidden,
  space,
  spaceEnabled,
} from "./src/ui/store/navigation";
import { startPluginWatch } from "./src/ui/store/plugins";
import { flushPrefs, hydrateAppearancePrefs } from "./src/ui/store/prefs";
import { importWarnings, jumpToContest, selectedContest, selectedProblem, studio } from "./src/ui/store/studio";
import {
  hasWorkspace,
  info,
  closeWorkspace,
  openError,
  openRecent,
  pickWorkspace,
  startWatch,
  workspaceVersion,
} from "./src/ui/store/workspace";

import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "./src/ui/tokens";
// The shell: the title bar, the 3 spaces behind the nav rail, and the studio that
// takes the whole window when a problem or contest is open (the rail folds away). The
// spaces and the studio stay mounted once shown, so switching back is instant and
// keeps their state; only `display` changes. The root renders in the first frame, on
// the canvas color, whatever is still loading.

/** Keeps a space or studio mounted (`display: none/flex`). Full-window studio switches use a
 *  short pure-opacity fade; peer space switches (`题库 ⇄ 比赛 ⇄ 设置`) swap in 1 frame so
 *  GTK4 never allocates a full-screen offscreen FBO (NavRail's spring pill provides the motion). */
function SpaceStage(props: {
  visible: boolean;
  variant?: "space" | "studio";
  animateOnMount?: boolean;
  direction?: "row" | "column";
  children?: JSX.Element;
}) {
  const isStudio = props.variant === "studio";
  const mounted = signal(props.visible);
  const revealed = signal(props.visible && (!isStudio || !props.animateOnMount));
  const displayed = signal(props.visible);
  let initialized = false;
  let raf: number | undefined;
  let hideTimer: ReturnType<typeof setTimeout> | undefined;

  effect(() => {
    const isVisible = props.visible;
    if (isVisible && !mounted()) {
      mounted.set(true);
    }
    const first = !initialized;
    initialized = true;
    if (raf !== undefined) {
      cancelAnimationFrame(raf);
      raf = undefined;
    }
    if (hideTimer !== undefined) {
      clearTimeout(hideTimer);
      hideTimer = undefined;
    }
    if (!isStudio) {
      // Peer spaces swap synchronously in 1 frame (zero blank frame, no full-screen FBO);
      // NavRail's spring indicator carries the spatial cue cleanly.
      displayed.set(isVisible);
      revealed.set(isVisible);
      return;
    }
    if (isVisible) {
      const wasDisplayed = displayed();
      displayed.set(true);
      if (wasDisplayed || (first && !props.animateOnMount)) {
        // Re-entering mid-exit interrupts the native spring from its current position/velocity.
        revealed.set(true);
      } else {
        revealed.set(false);
        raf = requestAnimationFrame(() => {
          raf = undefined;
          revealed.set(true);
        });
      }
    } else {
      revealed.set(false);
      const exitMs = studioExitMs();
      if (exitMs === 0) {
        displayed.set(false);
      } else {
        hideTimer = setTimeout(() => {
          hideTimer = undefined;
          displayed.set(false);
        }, exitMs);
      }
    }
  });
  cleanup(() => {
    if (raf !== undefined) cancelAnimationFrame(raf);
    if (hideTimer !== undefined) clearTimeout(hideTimer);
  });

  return (
    <View
      class={isStudio ? "bg-background" : undefined}
      style={{
        flex: isStudio ? undefined : 1,
        ...(isStudio ? { position: "absolute", top: 0, left: 0, right: 0, bottom: 0 } : { minWidth: 0, minHeight: 0 }),
        flexDirection: props.direction,
        display: displayed() ? "flex" : "none",
        pointerEvents: props.visible ? "auto" : "none",
        ...(isStudio
          ? {
              opacity: revealed() ? 1 : 0,
              transform: studioTransform(revealed()),
              ...studioTransition(),
            }
          : undefined),
      }}
    >
      <If when={mounted()}>{props.children}</If>
    </View>
  );
}

/** Full-screen overlay that replays the brand page from Settings -> About without disturbing the open workspace. */
function BrandReplayOverlay(props: { version: string }) {
  const close = () => brandReplayOpen.set(false);
  keymap.bind({ escape: close }, { when: "always" });

  return (
    <View
      testID="brand-replay-overlay"
      style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, flexDirection: "column" }}
      class="bg-background"
    >
      <TitleBar
        borderless
        leading={
          <Btn
            testID="brand-replay-close"
            label={t("common.back")}
            icon="arrowLeft"
            variant="ghost"
            onPress={close}
          />
        }
      />
      <NoWorkspaceView version={props.version} replayOnly />
    </View>
  );
}

function App() {
  cleanup(flushPrefs);
  cleanup(scheduleStartupUpdateCheck(() => locale()));
  const appVersion = formatAppVersion(readAboutInfo());

  // Mounted synchronously on first use (no 1-frame blank flash), then kept mounted.
  const inStudio = computed(() => studio() !== undefined);
  const inSnippetStudio = computed(() => activeSnippetStudio() !== undefined);
  const inTrdStudio = computed(() => activeTrdStudio() !== undefined);
  const inAnyStudio = computed(() => inStudio() || inSnippetStudio() || inTrdStudio());
  const studioMounted = computed((prev: boolean | undefined): boolean => Boolean(prev) || inStudio());
  const snippetStudioMounted = computed((prev: boolean | undefined): boolean => Boolean(prev) || inSnippetStudio());
  const trdStudioMounted = computed((prev: boolean | undefined): boolean => Boolean(prev) || inTrdStudio());

  // After browsing settles outside Studio (6s idle), drop heavy Typst AST/comemo/WASM
  // caches while keeping already-rasterized thumbnail pixels warm so visuals never flash.
  let idleReclaimTimer: ReturnType<typeof setTimeout> | undefined;
  effect(() => {
    clearTimeout(idleReclaimTimer);
    idleReclaimTimer = undefined;
    const activeStudio = inAnyStudio();
    void space();
    void selectedProblem();
    void selectedContest();
    if (activeStudio) return;
    idleReclaimTimer = setTimeout(() => {
      idleReclaimTimer = undefined;
      if (!inAnyStudio() && typeof preview.reclaimMemory === "function") {
        preview.reclaimMemory(false);
      }
    }, 6000);
  });
  cleanup(() => clearTimeout(idleReclaimTimer));

  useWindowTitle(() => {
    const t = studio();
    let s: { problemTitle?: string; label?: string; contestName?: string } | undefined;
    if (t?.target === "problem") s = { problemTitle: info().problems.find((p) => p.id === t.id)?.title ?? t.id };
    else if (t?.target === "contest") {
      const c = info().contests.find((x) => x.id === t.id);
      const it = c?.items.find((i) => i.label === t.label) ?? c?.items[0];
      s = { contestName: c?.name ?? t.id, problemTitle: it?.title, label: it?.label };
    }
    return windowTitle({
      workspace: hasWorkspace(),
      workspaceName: hasWorkspace() ? pathBase(info().root) : undefined,
      space: space(),
      studio: s,
    });
  });

  const goVisibleSlot = (idx: number) => {
    if (inAnyStudio()) return;
    const list = visibleSpaces(navOpts());
    const target = list[idx];
    if (target) traceInteraction("nav.space", () => goSpace(target), { space: target });
  };

  keymap.bind({
    "mod+k": () => traceInteraction("palette.toggle", () => paletteOpen.set(!paletteOpen())),
    "mod+j": () => {
      if (aiEnabled()) toggleAiPanel();
    },
    "mod+/": () => shortcutsOpen.set(!shortcutsOpen()),
    "ctrl+shift+d": () => openDiagnosticsWindow(),
    "mod+1": () => goVisibleSlot(0),
    "mod+2": () => goVisibleSlot(1),
    "mod+3": () => goVisibleSlot(2),
    "mod+4": () => goVisibleSlot(3),
    "mod+5": () => goVisibleSlot(4),
    "mod+6": () => goVisibleSlot(5),
    "mod+7": () => goVisibleSlot(6),
    "mod+o": () => void pickWorkspace(),
  }, { when: "always" });

  bindDiagnosticsLifecycle();
  startCompanion();
  startWatch();
  startPluginWatch();

  const workspaceRoot = computed(() => info().root);
  const workspaceEntries = computed((): MenuEntry[] => {
    void workspaceVersion();
    const cur = workspaceRoot();
    const recents = preview.recentWorkspaces().filter((p) => p !== cur).slice(0, 5);
    const allPaths = cur ? [cur, ...recents] : recents;
    const baseCounts = new Map<string, number>();
    for (const p of allPaths) {
      const b = pathBase(p);
      baseCounts.set(b, (baseCounts.get(b) ?? 0) + 1);
    }
    const parentNote = (p: string): string | undefined => {
      if ((baseCounts.get(pathBase(p)) ?? 0) <= 1) return undefined;
      const parts = p.replace(/[\\/]+$/, "").split(/[\\/]/).filter(Boolean);
      return parts.length >= 2 ? parts[parts.length - 2] : undefined;
    };
    const wsItems: MenuEntry[] = [];
    if (cur) {
      wsItems.push({ id: `current:${cur}`, label: pathBase(cur), note: parentNote(cur), checked: true });
    }
    for (const p of recents) {
      wsItems.push({ id: `recent:${p}`, label: pathBase(p), note: parentNote(p), icon: "folder" });
    }
    return [
      ...wsItems,
      ...(wsItems.length > 0 ? [{ separator: true as const, id: "sep-recent" }] : []),
      { id: "open", label: t("shell.openOtherWorkspace"), icon: "folderOpen", keys: "mod+o" },
      { id: "new", label: t("shell.newWorkspaceEllipsis"), icon: "folderPlus" },
      ...(cur
        ? [
            { separator: true as const, id: "sep-reveal" },
            { id: "reveal", label: t("common.revealInFolder"), icon: "folder" as const },
            { id: "close", label: t("settings.workspace.close"), icon: "x" as const },
          ]
        : []),
    ];
  });

  const onWorkspaceAction = (id: string) => {
    if (id.startsWith("recent:")) void openRecent(id.slice("recent:".length));
    else if (id === "open") void pickWorkspace();
    else if (id === "new") requestNewWorkspace();
    else if (id === "reveal" && info().root) void preview.revealInFolder(info().root);
    else if (id === "close") void closeWorkspace();
  };

  const shell = (
    <View
      style={{
        flex: 1,
        flexDirection: "column",
        pointerEvents: inAnyStudio() ? "none" : "auto",
      }}
    >
      <TitleBar
        borderless
        leading={
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], minWidth: 0, maxWidth: 224 }}>
            <AppMenu
              entries={workspaceEntries()}
              onSelect={onWorkspaceAction}
              minWidth={200}
              trigger={
                <View
                  testID="workspace-switcher"
                  tooltip={tip(info().root)}
                  class="hover:bg-muted active:bg-accent focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-ring"
                  style={{
                    height: CONTROL.md,
                    maxWidth: info().readOnly ? 168 : 220,
                    paddingLeft: SPACE[8],
                    paddingRight: SPACE[6],
                    borderRadius: RADIUS.sm,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[4],
                    flexShrink: 1,
                    minWidth: 0,
                    ...colorTransition(),
                  }}
                >
                  <Icon name="folder" size="sm" tone="secondary-foreground" />
                  <Text
                    style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold, flexShrink: 1, numberOfLines: 1, textOverflow: "ellipsis" }}
                    class="text-foreground"
                  >
                    {pathBase(info().root)}
                  </Text>
                  <Chevron size="sm" tone="muted-foreground" />
                </View>
              }
            />
            <If when={info().readOnly}>
              <View
                tooltip={tip(t("common.readOnlyWorkspaceDisabled"))}
                class="bg-muted border border-border"
                style={{
                  height: 22, // token-exempt: compact inline status badge height
                  paddingLeft: SPACE[6],
                  paddingRight: SPACE[6],
                  borderRadius: RADIUS.xs,
                  flexDirection: "row",
                  alignItems: "center",
                  gap: SPACE[4],
                  flexShrink: 0,
                }}
              >
                <Icon name="lock" size="sm" tone="muted-foreground" />
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                  {t("common.readOnly")}
                </Text>
              </View>
            </If>
          </View>
        }
        center={
          <View
            testID="palette-trigger"
            onPress={() => paletteOpen.set(true)}
            class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
            style={{
              width: 320,
              height: CONTROL.md,
              borderRadius: RADIUS.md,
              paddingLeft: SPACE[12],
              paddingRight: SPACE[4],
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[8],
              ...colorTransition(),
            }}
          >
            <Icon name="search" size="sm" tone="muted-foreground" />
            <Text style={{ flex: 1, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-muted-foreground">
              {t("shell.paletteTrigger")}
            </Text>
            <Kbd keys="mod+k" faint />
          </View>
        }
        trailing={<AiTopBarButton />}
      />
      <View style={{ flex: 1, flexDirection: "row", minHeight: 0 }}>
        <NavRail
          space={space()}
          opts={navOpts()}
          onHide={(s) => setSpaceHidden(s, true)}
          canHide={canHideSpace}
          onChange={(next) => traceInteraction("nav.space", () => goSpace(next), { space: next })}
        />
        <InsetPanel flushLeft testID="shell-inset-panel">
          <SpaceStage visible={space() === "training"} variant="space">
            <If when={spaceEnabled("training")}>
              <TrainingView active={!inAnyStudio() && space() === "training"} />
            </If>
          </SpaceStage>
          <SpaceStage visible={space() === "notes"} variant="space">
            <If when={spaceEnabled("notes")}>
              <NotesView active={!inAnyStudio() && space() === "notes"} />
            </If>
          </SpaceStage>
          <SpaceStage visible={space() === "info"} variant="space">
            <If when={spaceEnabled("info")}>
              <InfoView active={!inAnyStudio() && space() === "info"} />
            </If>
          </SpaceStage>
          <SpaceStage visible={space() === "snippets"} variant="space">
            <If when={spaceEnabled("snippets")}>
              <SnippetsView active={!inAnyStudio() && space() === "snippets"} />
            </If>
          </SpaceStage>
          <SpaceStage visible={space() === "authoring"} variant="space">
            <If when={spaceEnabled("authoring")}>
              <AuthoringView active={!inAnyStudio() && space() === "authoring"} />
            </If>
          </SpaceStage>
          <SpaceStage visible={space() === "tools"} variant="space">
            <ToolsView active={!inAnyStudio() && space() === "tools"} />
          </SpaceStage>
          <SpaceStage visible={space() === "settings"} variant="space">
            <SettingsView active={!inAnyStudio() && space() === "settings"} />
          </SpaceStage>
        </InsetPanel>
      </View>
    </View>
  );

  const noWorkspaceShell = (
    <If
      when={space() === "info" || space() === "tools" || space() === "settings"}
      else={
        <View style={{ flex: 1 }}>
          <TitleBar borderless />
          <NoWorkspaceView version={appVersion} />
        </View>
      }
    >
      <View style={{ flex: 1, flexDirection: "column" }}>
        <TitleBar
          borderless
          leading={
            <Btn
              testID="no-workspace-back"
              label={t("common.back")}
              icon="arrowLeft"
              variant="ghost"
              onPress={() => goSpace(firstVisibleSpace())}
            />
          }
          trailing={
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <Btn
                size="sm"
                variant="outline"
                icon="folderOpen"
                label={t("brand.openExistingFolder")}
                onPress={() => void pickWorkspace()}
              />
              <AiTopBarButton />
            </View>
          }
        />
        <View style={{ flex: 1, flexDirection: "row", minHeight: 0 }}>
          <NavRail
            space={space()}
            opts={navOpts()}
            onChange={(next) => traceInteraction("nav.space", () => goSpace(next), { space: next })}
          />
          <InsetPanel flushLeft>
            <SpaceStage visible={space() === "info"} variant="space">
              <If when={spaceEnabled("info")}>
                <InfoView active={space() === "info"} />
              </If>
            </SpaceStage>
            <SpaceStage visible={space() === "tools"} variant="space">
              <ToolsView active={space() === "tools"} />
            </SpaceStage>
            <SpaceStage visible={space() === "settings"} variant="space">
              <SettingsView active={space() === "settings"} />
            </SpaceStage>
          </InsetPanel>
        </View>
      </View>
    </If>
  );

  return (
    <View style={{ flex: 1, minWidth: 0, position: "relative" }} class="bg-background">
      <If when={hasWorkspace()} else={noWorkspaceShell}>
        <View style={{ flex: 1 }}>
          {shell}
          <If when={studioMounted()}>
            <SpaceStage visible={inStudio()} variant="studio" animateOnMount>
              <StudioView active={inStudio()} />
            </SpaceStage>
          </If>
          <If when={snippetStudioMounted()}>
            <SpaceStage visible={inSnippetStudio()} variant="studio" animateOnMount>
              <SnippetStudio active={inSnippetStudio()} />
            </SpaceStage>
          </If>
          <If when={trdStudioMounted()}>
            <SpaceStage visible={inTrdStudio()} variant="studio" animateOnMount>
              <TrdStudio active={inTrdStudio()} />
            </SpaceStage>
          </If>
          <If when={openError() && (inStudio() || space() !== "settings")}>
            <View
              class="bg-popover border border-border"
              style={{
                position: "absolute",
                top: TITLE_BAR + 8,
                right: 16,
                maxWidth: 420,
                paddingLeft: SPACE[12],
                paddingRight: SPACE[12],
                paddingTop: SPACE[8],
                paddingBottom: SPACE[8],
                borderRadius: RADIUS.md,
                boxShadow: popoverShadow(),
              }}
            >
              <ErrorDisplay error={openError()} onDismiss={() => openError.set(undefined)} />
            </View>
          </If>
          <If when={!openError() ? importWarnings() : undefined}>
            {(iw) => (
              <View
                testID="import-warnings-notice"
                class="bg-popover border border-border"
                style={{
                  position: "absolute",
                  top: TITLE_BAR + 8,
                  right: 16,
                  maxWidth: 420,
                  paddingLeft: SPACE[12],
                  paddingRight: SPACE[12],
                  paddingTop: SPACE[8],
                  paddingBottom: SPACE[8],
                  borderRadius: RADIUS.md,
                  gap: SPACE[4],
                  boxShadow: popoverShadow(),
                }}
              >
                <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                  <Icon name="triangleAlert" size="sm" tone="chart-4" />
                  <Text style={{ flex: 1, fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {iw().warnings.length === 1
                      ? t("packages.importWarningsOne", { title: iw().title })
                      : t("packages.importWarningsMany", { title: iw().title, count: iw().warnings.length })}
                  </Text>
                  <View
                    testID="import-warnings-dismiss"
                    onPress={() => importWarnings.set(undefined)}
                    class="hover:bg-accent active:bg-accent focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-ring"
                    style={{
                      width: 18,
                      height: 18, // token-exempt: compact inline icon badge box
                      borderRadius: RADIUS.xs,
                      alignItems: "center",
                      justifyContent: "center",
                      ...colorTransition(),
                    }}
                  >
                    <Icon name="x" size="sm" tone="muted-foreground" />
                  </View>
                </View>
                <Each of={iw().warnings.slice(0, 3)} key={(w, i) => `${i}:${w.code}:${w.path ?? ""}`}>
                  {(w) => (
                    <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                      {w().message}
                    </Text>
                  )}
                </Each>
              </View>
            )}
          </If>
        </View>
        <Dialogs onJumpContest={(contestId) => jumpToContest(contestId)} />
        <UnfreezeDialog />
        <NewSnippetModal />
        <NewTrdModal />
      </If>
      <AiCompanionPanel docked />
      <CommandPalette />
      <If when={brandReplayOpen()}>
        <BrandReplayOverlay version={appVersion} />
      </If>
      <ShortcutsModal />
      <GetMoreModal />
      <WorkspaceMissingExtensionsModal />
      <NewWorkspaceModal open={newWorkspaceModalOpen()} onClose={() => newWorkspaceModalOpen.set(false)} />
      <OjWebFetchProxyHost />
      <ToastHost />
    </View>
  );
}

// Sync JS trace collector at startup when launched with `XCPC_TRACE=1`.
syncTraceStatus();

async function registerBundledUiFonts(): Promise<void> {
  try {
    const [interRes, monoRegularRes, monoSemiBoldRes] = await Promise.allSettled([
      registerFont(interVariableFontUrl),
      registerFont(jetBrainsMonoRegularFontUrl),
      registerFont(jetBrainsMonoSemiBoldFontUrl),
    ]);
    const hasInter = interRes.status === "fulfilled";
    const monoLoaded = (monoRegularRes.status === "fulfilled" ? 1 : 0) + (monoSemiBoldRes.status === "fulfilled" ? 1 : 0);
    if (hasInter && monoLoaded === 2) {
      uiFontSource.set("bundled Inter + JetBrains Mono");
    } else if (hasInter && monoLoaded === 1) {
      uiFontSource.set("bundled Inter + JetBrains Mono (partial)");
    } else if (hasInter) {
      uiFontSource.set("bundled Inter (JetBrains Mono fallback)");
    } else if (monoLoaded === 2) {
      uiFontSource.set("bundled JetBrains Mono (Inter fallback)");
    } else if (monoLoaded === 1) {
      uiFontSource.set("bundled JetBrains Mono (partial, Inter fallback)");
    } else {
      uiFontSource.set("system fallback");
    }
  } catch {
    uiFontSource.set("system fallback");
  }
}

// Load extra JetBrains Mono faces (Italic/Bold/NL) asynchronously for the editor
// without blocking the first frame.
function loadExtraEditorFonts(): void {
  try {
    const fonts = Preview.uiFonts();
    if (fonts.length > 0) {
      void Promise.all(fonts.map((bytes) => registerFont(bytes).catch(() => {}))).finally(() => fontsReady.set(true));
    } else {
      fontsReady.set(true);
    }
  } catch {
    fontsReady.set(true);
  }
}

// Register bundled UI fonts, bootstrap desktop store startup effects, and hydrate persisted
// appearance & updater preferences before mounting the root component so the very first frame
// renders with zero font-swap or light/dark flash.
bootstrapDesktopStore();
void Promise.allSettled([registerBundledUiFonts(), hydrateAppearancePrefs(), hydrateUpdaterPrefs()]).finally(() => {
  mount(App);
  loadExtraEditorFonts();
});

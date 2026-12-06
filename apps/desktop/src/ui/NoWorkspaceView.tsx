// Brand page shown only when no workspace is open (first launch or missing remembered
// workspace; §6.3, §8.5). Plays a calm 1.53s (0.75x) entrance on the native frame clock:
//   0–960ms    Icon plate + 3 draft papers fade in & fan out (-20° / -10° / 0°)
//   640–1400ms Geometric yellow pencil glides in & settles
//   900–1530ms Wordmark, 2 action buttons, status notice, and footer stagger in (opacity + translateY)
// Any pointer press, keystroke, or scroll wheel snaps immediately to final; buttons
// remain non-interactive while completely transparent (`opacity === 0`) to prevent blind
// misclicks, and `replayOnly` keeps the workspace entries non-destructive during replay.

import {
  Animated,
  cleanup,
  computed,
  createAnimatedValue,
  Easing,
  keymap,
  reduceMotion,
  signal,
  Text,
  View,
  type CompositeAnimation,
} from "nsh";
import { BrandIcon, type BrandIconController } from "./BrandIcon";
import { ErrorDisplay } from "./ErrorDisplay";
import { t } from "./i18n";
import { Icon } from "./Icon";
import { Btn, FOCUS_RING, tip } from "./kit";
import { abbreviateHome, pathBase, shortcutForSpace } from "./logic";

// Documented exception (§8.5): brand intro stagger uses an exponential ease-out curve.
const EASE_EXPO_CURVE = Easing.bezier(0.16, 1, 0.3, 1);
import { formatAppVersion, readAboutInfo } from "./SettingsView";
import {
  defaultPersonalWorkspaceDir,
  goSpace,
  info,
  navOpts,
  openError,
  openGetMore,
  openRecent,
  pickWorkspace,
  preview,
  quickStartPersonalWorkspace,
  requestNewWorkspace,
  workspaceVersion,
} from "./store";
import { showToast } from "./Toast";

import { colorTransition, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, ROW, SPACE } from "./tokens";

/** Middle-truncates a long path (`~/a/b…y/z`) so both prefix and leaf remain legible. */
export function truncateMiddle(text: string, maxChars = 42): string {
  if (text.length <= maxChars) return text;
  const keep = Math.max(4, maxChars - 1);
  const head = Math.ceil(keep * 0.45);
  const tail = keep - head;
  return `${text.slice(0, head)}…${text.slice(-tail)}`;
}
export interface NoWorkspaceViewProps {
  onNew?: () => void;
  onOpen?: () => void;
  /** Optional version override (defaults to `formatAppVersion(readAboutInfo())`). */
  version?: string;
  /** When replayed from Settings -> About, display the workspace buttons without switching workspaces. */
  replayOnly?: boolean;
}

const STAGGER_DELAYS = [900, 1005, 1110, 1215] as const;
const STAGGER_DURATION = 315;

const FAST_FORWARD_KEYS: readonly string[] = [
  "space",
  "enter",
  "escape",
  "tab",
  "backspace",
  "delete",
  "up",
  "down",
  "left",
  "right",
  "mod+o",
  "mod+n",
  ..."abcdefghijklmnopqrstuvwxyz0123456789".split(""),
];

export function NoWorkspaceView(props: NoWorkspaceViewProps) {
  const shouldAnimate = !reduceMotion();
  let iconCtrl: BrandIconController | undefined;
  let running: CompositeAnimation | undefined;
  let animating = shouldAnimate;
  let unbindKeys: (() => void) | undefined;
  const stageTimers: number[] = [];

  // 0: buttons hidden (opacity 0), 1..2: buttons 1..2 have started fading in.
  const visibleStage = signal(shouldAnimate ? 0 : 2);

  const opacities = STAGGER_DELAYS.map(() => createAnimatedValue(shouldAnimate ? 0 : 1));
  const offsets = STAGGER_DELAYS.map(() => createAnimatedValue(shouldAnimate ? 6 : 0));

  function clearStageTimers() {
    while (stageTimers.length > 0) {
      clearTimeout(stageTimers.pop());
    }
  }

  function releaseKeymap() {
    if (unbindKeys) {
      unbindKeys();
      unbindKeys = undefined;
    }
  }

  function stopUi() {
    clearStageTimers();
    releaseKeymap();
    if (running) {
      running.stop();
      running = undefined;
    }
  }

  function snapToFinal() {
    if (!animating) return;
    animating = false;
    stopUi();
    visibleStage.set(2);
    iconCtrl?.snapToFinal();
    for (let i = 0; i < STAGGER_DELAYS.length; i++) {
      opacities[i].set(1);
      offsets[i].set(0);
    }
  }

  if (shouldAnimate) {
    for (let stage = 1; stage <= 2; stage++) {
      const s = stage;
      stageTimers.push(
        setTimeout(() => {
          if (visibleStage() < s) visibleStage.set(s);
        }, STAGGER_DELAYS[s]),
      );
    }

    const anim = Animated.parallel(
      STAGGER_DELAYS.map((delay, i) =>
        Animated.sequence([
          Animated.delay(delay),
          Animated.parallel([
            Animated.timing(opacities[i], { toValue: 1, duration: STAGGER_DURATION, easing: EASE_EXPO_CURVE }),
            Animated.timing(offsets[i], { toValue: 0, duration: STAGGER_DURATION, easing: EASE_EXPO_CURVE }),
          ]),
        ]),
      ),
    );
    running = anim;
    void anim.start(({ finished }) => {
      if (running === anim) running = undefined;
      if (finished) {
        animating = false;
        visibleStage.set(2);
        releaseKeymap();
      }
    });

    // Any keystroke fast-forwards to final pose while passing the key straight through.
    const bindings: Record<string, () => void> = {};
    for (const key of FAST_FORWARD_KEYS) bindings[key] = () => snapToFinal();
    unbindKeys = keymap.bind(bindings, { when: "always", passThrough: true });
  }

  cleanup(stopUi);

  const handleQuickStart = () => {
    if (props.replayOnly || visibleStage() < 1) {
      snapToFinal();
      return;
    }
    snapToFinal();
    const res = quickStartPersonalWorkspace();
    if (res.ok && res.hidAuthoring) {
      showToast({ tone: "info", text: t("newWorkspace.authoringHiddenHint") });
    }
  };

  const handleNew = () => {
    if (props.replayOnly || visibleStage() < 2) {
      snapToFinal();
      return;
    }
    snapToFinal();
    if (props.onNew) props.onNew();
    else requestNewWorkspace();
  };

  const handleOpen = () => {
    if (props.replayOnly || visibleStage() < 2) {
      snapToFinal();
      return;
    }
    snapToFinal();
    if (props.onOpen) props.onOpen();
    else void pickWorkspace();
  };

  const personalDirRaw = defaultPersonalWorkspaceDir();
  const personalDirLabel = personalDirRaw ? abbreviateHome(personalDirRaw) : "~/XCPC";
  const btnStyle = { width: 280, height: ROW.table, borderRadius: RADIUS.md };
  const halfBtnStyle = { flex: 1, minWidth: 0, height: ROW.table, borderRadius: RADIUS.md };
  const versionText = props.version ?? formatAppVersion(readAboutInfo());
  const noWsNavOpts = () => ({ ...navOpts(), hasWorkspace: false });

  const recentWorkspaces = computed<string[]>(() => {
    void workspaceVersion();
    try {
      const list = typeof preview.recentWorkspaces === "function" ? preview.recentWorkspaces() : [];
      return Array.isArray(list) ? list.filter((p) => typeof p === "string" && p.length > 0).slice(0, 5) : [];
    } catch {
      return [];
    }
  });

  return (
    <View
      testID="brand-page"
      focusable
      ref={(el) => {
        if (el) queueMicrotask(() => el.focus());
      }}
      onPress={() => snapToFinal()}
      onKeyDown={() => snapToFinal()}
      onWheel={() => snapToFinal()}
      style={{ flex: 1, flexDirection: "column" }}
      class="bg-background"
    >
      <View style={{ flex: 1, alignItems: "center", justifyContent: "center", paddingLeft: SPACE[24], paddingRight: SPACE[24] }}>
        <BrandIcon
          testID="brand-icon"
          size={144}
          animated={shouldAnimate}
          controller={(c) => (iconCtrl = c)}
        />

        <View
          style={{
            marginTop: SPACE[20],
            flexDirection: "row",
            alignItems: "baseline",
            justifyContent: "center",
            gap: SPACE[8],
            opacity: opacities[0],
            transform: [{ translateY: offsets[0] }],
          }}
        >
          <Text style={{ fontSize: FONT_SIZE.display, lineHeight: LINE_HEIGHT.display, fontWeight: FONT_WEIGHT.semibold, letterSpacing: -0.4 }} class="text-foreground">
            XCPC
          </Text>
          <Text style={{ fontSize: FONT_SIZE.display, lineHeight: LINE_HEIGHT.display, fontWeight: FONT_WEIGHT.regular, letterSpacing: -0.3 }} class="text-secondary-foreground">
            Workstation
          </Text>
        </View>

        <View style={{ marginTop: SPACE[32], width: 280, gap: SPACE[8] }}>
          <View
            style={{
              gap: SPACE[4],
              pointerEvents: !props.replayOnly && visibleStage() >= 1 ? "auto" : "none",
              opacity: opacities[1],
              transform: [{ translateY: offsets[1] }],
            }}
          >
            <Btn
              testID="quick-start-workspace"
              variant="primary"
              size="md"
              label={t("brand.quickStart")}
              onPress={handleQuickStart}
              tooltip={props.replayOnly ? undefined : tip(personalDirRaw || personalDirLabel)}
              style={btnStyle}
              textStyle={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }}
            />
            <Text
              testID="quick-start-path"
              style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, textAlign: "center", numberOfLines: 1, textOverflow: "ellipsis" }}
              class="text-muted-foreground"
            >
              {t("brand.quickStartDesc", { path: personalDirLabel })}
            </Text>
          </View>
          <View
            style={{
              flexDirection: "row",
              gap: SPACE[8],
              pointerEvents: !props.replayOnly && visibleStage() >= 2 ? "auto" : "none",
              opacity: opacities[2],
              transform: [{ translateY: offsets[2] }],
            }}
          >
            <Btn
              testID="new-workspace"
              variant="outline"
              size="md"
              label={t("brand.chooseFolder")}
              onPress={handleNew}
              style={halfBtnStyle}
              textStyle={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }}
            />
            <Btn
              testID="open-workspace"
              variant="outline"
              size="md"
              label={t("brand.openExistingFolder")}
              onPress={handleOpen}
              tooltip={props.replayOnly ? undefined : tip(t("brand.openExistingFolder"), "mod+o")}
              style={halfBtnStyle}
              textStyle={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }}
            />
          </View>
          <If when={!props.replayOnly}>
            <View
              style={{
                marginTop: SPACE[6],
                flexDirection: "row",
                flexWrap: "wrap",
                justifyContent: "center",
                gap: SPACE[6],
                pointerEvents: visibleStage() >= 2 ? "auto" : "none",
                opacity: opacities[3],
                transform: [{ translateY: offsets[3] }],
              }}
            >
              <Btn
                testID="no-workspace-info"
                variant="ghost"
                size="sm"
                icon="compass"
                label={t("space.info")}
                tooltip={tip(t("space.info"), shortcutForSpace("info", noWsNavOpts()))}
                onPress={() => {
                  snapToFinal();
                  goSpace("info");
                }}
              />
              <Btn
                testID="no-workspace-tools"
                variant="ghost"
                size="sm"
                icon="wrench"
                label={t("space.tools")}
                tooltip={tip(t("space.tools"), shortcutForSpace("tools", noWsNavOpts()))}
                onPress={() => {
                  snapToFinal();
                  goSpace("tools");
                }}
              />
              <Btn
                testID="no-workspace-settings"
                variant="ghost"
                size="sm"
                icon="settings"
                label={t("space.settings")}
                tooltip={tip(t("space.settings"), shortcutForSpace("settings", noWsNavOpts()))}
                onPress={() => {
                  snapToFinal();
                  goSpace("settings");
                }}
              />
              <Btn
                testID="no-workspace-recommended-pack"
                variant="ghost"
                size="sm"
                icon="sparkles"
                label={t("brand.recommendedPack")}
                onPress={() => {
                  snapToFinal();
                  openGetMore("oj");
                }}
              />
            </View>
          </If>
        </View>

        <If when={!props.replayOnly && recentWorkspaces().length > 0}>
          <View
            testID="brand-recent-workspaces"
            style={{
              marginTop: SPACE[20],
              width: 320,
              maxWidth: "90%",
              gap: SPACE[4],
              pointerEvents: visibleStage() >= 2 ? "auto" : "none",
              opacity: opacities[3],
              transform: [{ translateY: offsets[3] }],
            }}
          >
            <Text
              style={{
                fontSize: FONT_SIZE.caption,
                lineHeight: LINE_HEIGHT.caption,
                fontWeight: FONT_WEIGHT.semibold,
                paddingLeft: SPACE[8],
                paddingBottom: SPACE[2],
              }}
              class="text-muted-foreground"
            >
              {t("brand.recentWorkspaces")}
            </Text>
            <Each of={recentWorkspaces()} key={(p) => p}>
              {(path) => (
                <View
                  testID={`brand-recent-${pathBase(path())}`}
                  onPress={() => {
                    if (props.replayOnly || visibleStage() < 2) {
                      snapToFinal();
                      return;
                    }
                    snapToFinal();
                    openRecent(path());
                  }}
                  tooltip={tip(path())}
                  class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                  style={{
                    paddingLeft: SPACE[8],
                    paddingRight: SPACE[8],
                    paddingTop: SPACE[6],
                    paddingBottom: SPACE[6],
                    borderRadius: RADIUS.sm,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[8],
                    ...colorTransition(),
                  }}
                >
                  <Icon name="folder" size="sm" tone="muted-foreground" />
                  <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                    <Text
                      style={{
                        fontSize: FONT_SIZE.body,
                        lineHeight: LINE_HEIGHT.caption,
                        fontWeight: FONT_WEIGHT.semibold,
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class="text-foreground"
                    >
                      {pathBase(path())}
                    </Text>
                    <Text
                      style={{
                        fontSize: FONT_SIZE.caption,
                        lineHeight: LINE_HEIGHT.caption,
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class="text-secondary-foreground"
                    >
                      {truncateMiddle(abbreviateHome(path()), 42)}
                    </Text>
                  </View>
                </View>
              )}
            </Each>
          </View>
        </If>

        {/* Fixed-height slot for missing-workspace / open errors, staggered with the final phase
            so it never floats alone over the blank page during the icon reveal (§6.3). */}
        <View
          style={{
            minHeight: 36,
            width: 320,
            maxWidth: "90%",
            marginTop: SPACE[8],
            justifyContent: "center",
            opacity: opacities[3],
            transform: [{ translateY: offsets[3] }],
          }}
        >
          <If
            when={!props.replayOnly && Boolean(openError())}
            else={
              !props.replayOnly && info().lastWorkspaceMissing ? (
                <Text style={{ fontSize: FONT_SIZE.caption, textAlign: "center" }} class="text-secondary-foreground">
                  {t("brand.lastWorkspaceMissing")}
                </Text>
              ) : !props.replayOnly ? (
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, textAlign: "center" }} class="text-muted-foreground">
                  {t("brand.workspaceBoundaryHint")}
                </Text>
              ) : null
            }
          >
            <ErrorDisplay error={openError()} align="center" onDismiss={() => openError.set(undefined)} />
          </If>
        </View>
      </View>

      <View
        style={{
          paddingTop: SPACE[12],
          paddingBottom: SPACE[20],
          paddingLeft: SPACE[24],
          paddingRight: SPACE[24],
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "center",
          gap: SPACE[16],
          opacity: opacities[3],
          transform: [{ translateY: offsets[3] }],
        }}
      >
        <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
          {versionText}
        </Text>
        <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
          {t("brand.madeWithLove")}
        </Text>
      </View>
    </View>
  );
}

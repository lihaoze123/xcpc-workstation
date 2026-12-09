// 信息 → 赛程 (Phase 10 §1.1, S11): upcoming OJ contest calendar with fixed-width monospace
// schedule timestamps, dot-coded platform short labels, duration on a caption second line,
// plain right-aligned countdowns (solid pill only for running contests), hover actions (open
// page + pre-contest NSH Notifications reminder).

import { cleanup, colorScheme, computed, effect, Scroll, signal, Text, untracked, View } from "nsh";
import { Switch } from "nsh/base";
import { Icon as NshIcon } from "nsh-icon";
import { Bell, BellRing } from "nsh-icon-lucide";
import { Preview } from "xcpc-workstation/native";
import { locale, t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, FOCUS_RING, IconBtn, tip, TruncText } from "../kit";
import { EmptyState, FilterEmpty } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { pluginsRevision, preview, refresh, revision, workspaceVersion } from "../store";
import { MONO } from "../theme";
import { showToast } from "../Toast";
import {
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  ICON_SIZE,
  iconStrokeWidth,
  LINE_HEIGHT,
  RADIUS,
  SPACE,
  TOOLBAR,
  TYPE,
} from "../tokens";
import {
  formatDuration,
  groupContestsByTime,
  platformDisplayName,
  type ContestCalendarItem,
  type ContestTimeGroup,
} from "../training/types";
import { formatScheduleCountdown, formatScheduleDateTime, schedulePlatformBadge } from "./infoLogic";
import {
  armedScheduleReminders,
  scheduleContestKey,
  scheduleReminderMinutes,
  toggleScheduleReminder,
} from "./scheduleReminder";

/** Loads the contest calendar (`platform` empty = all), or `[]` when unavailable. */
export function loadContestCalendar(platform: string | null, includeFinished: boolean): ContestCalendarItem[] {
  try {
    const res = preview.trainingContests(platform, includeFinished);
    if (res.ok && res.reportJson) return JSON.parse(res.reportJson) as ContestCalendarItem[];
  } catch {
    // Headless tests have no native sync DB.
  }
  return [];
}

function groupLabel(group: ContestTimeGroup): string {
  return t(`info.schedule.group.${group}`);
}

export function ScheduleView(props: {
  active: boolean;
  fetchContests?: (platform: string | null, includeFinished: boolean) => ContestCalendarItem[];
  /** Triggered silently once when entering with an empty local contest cache (Phase 10.5 §1.1). */
  onSilentSync?: () => void;
}) {
  const platform = signal("");
  const includeFinished = signal(false);
  const contests = signal<ContestCalendarItem[]>([]);
  const seenPlatforms = signal<string[]>([]);
  const hoveredKey = signal<string | undefined>(undefined);
  const nowSec = signal(Math.floor(Date.now() / 1000));
  let silentSyncedOnce = false;

  const timer = setInterval(() => nowSec.set(Math.floor(Date.now() / 1000)), 30_000);
  cleanup(() => clearInterval(timer));

  effect(() => {
    void revision();
    void workspaceVersion();
    void pluginsRevision();
    const plat = platform().trim() || null;
    const finished = includeFinished();
    if (!props.active) return;
    untracked(() => {
      const items = (props.fetchContests ?? loadContestCalendar)(plat, finished);
      contests.set(items);
      const prev = seenPlatforms();
      const merged = new Set(prev);
      for (const c of items) if (c.platform) merged.add(c.platform);
      if (merged.size !== prev.length) seenPlatforms.set([...merged].sort());
      if (!silentSyncedOnce && plat === null && !finished && items.length === 0) {
        silentSyncedOnce = true;
        if (props.onSilentSync) {
          props.onSilentSync();
        } else if (!props.fetchContests && typeof preview.syncOj === "function") {
          void preview
            .syncOj(null, false)
            .then((res) => {
              if (!res.error) refresh();
            })
            .catch(() => {});
        }
      }
    });
  });

  const isEn = () => locale() === "en";
  const dark = () => colorScheme() === "dark";

  const platforms = computed(() => {
    const set = new Set(seenPlatforms());
    const active = platform().trim();
    if (active) set.add(active);
    return [...set].sort();
  });

  const showPlatformFilter = computed(() => platforms().length > 1 || platform() !== "");
  const grouped = computed(() => groupContestsByTime(contests(), nowSec()));

  const platformMenuEntries = computed<MenuEntry[]>(() => [
    {
      id: "",
      label: t("training.contests.allPlatforms"),
      checked: platform() === "",
    },
    ...platforms().map((plat) => ({
      id: plat,
      label: platformDisplayName(plat, isEn()),
      checked: platform() === plat,
    })),
  ]);

  const platformChipLabel = () =>
    platform()
      ? platformDisplayName(platform(), isEn())
      : t("training.contests.allPlatforms");

  const openContestUrl = (url: string | null | undefined) => {
    if (!url) return;
    const res = Preview.openExternalUrl(url);
    if (!res.ok && res.error) {
      showToast({ tone: "issues", text: res.error });
    }
  };

  function handleReminderToggle(item: ContestCalendarItem) {
    void toggleScheduleReminder(item).then((armed) => {
      const mins = scheduleReminderMinutes();
      showToast({
        tone: "info",
        text: armed
          ? t("info.schedule.reminderArmed", { minutes: mins })
          : t("info.schedule.reminderCancelled"),
      });
    });
  }

  return (
    <If
      when={grouped().length > 0 || platform() !== ""}
      else={
        <EmptyState
          testID="training-contests-empty"
          inset={TOOLBAR}
          icon="trophy"
          title={t("training.contests.emptyTitle")}
          hint={t("training.contests.emptyDesc")}
          secondary={
            includeFinished() ? undefined : (
              <Btn
                testID="training-contests-empty-show-finished"
                variant="outline"
                icon="list"
                label={t("training.contests.includeFinished")}
                onPress={() => includeFinished.set(true)}
              />
            )
          }
        />
      }
    >
      <Scroll
        testID="training-contests-scroll"
        style={{ flex: 1, minHeight: 0 }}
        contentStyle={{ alignItems: "center", padding: SPACE[20], paddingBottom: SPACE[32] }}
      >
        <View style={{ width: "100%", maxWidth: 1120, gap: SPACE[12] }}>
          {/* Filter bar */}
          <View
            style={{
              flexDirection: "row",
              alignItems: "center",
              justifyContent: showPlatformFilter() ? "space-between" : "flex-end",
              flexWrap: "wrap",
              gap: SPACE[8],
            }}
          >
            <If when={showPlatformFilter()}>
              <View testID="contests-platform-bar" style={{ flexDirection: "row", alignItems: "center" }}>
                <AppMenu
                  entries={platformMenuEntries()}
                  onSelect={(plat) => platform.set(plat)}
                  minWidth={148}
                  trigger={
                    <View
                      testID="contests-platform-menu"
                      class={
                        platform() !== ""
                          ? `bg-accent border border-foreground/40 active:opacity-90 ${FOCUS_RING}`
                          : `bg-transparent border border-border/70 hover:bg-muted/80 active:bg-accent ${FOCUS_RING}`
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
                        style={{
                          fontSize: FONT_SIZE.caption,
                          fontWeight: FONT_WEIGHT.semibold,
                          numberOfLines: 1,
                          textOverflow: "ellipsis",
                        }}
                        class={platform() !== "" ? "text-foreground" : "text-muted-foreground"}
                      >
                        {platformChipLabel()}
                      </Text>
                      <Icon
                        name="chevronDown"
                        size="sm"
                        tone={platform() !== "" ? "foreground" : "muted-foreground"}
                      />
                    </View>
                  }
                />
              </View>
            </If>

            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <Text
                onPress={() => includeFinished.set(!includeFinished())}
                style={{ fontSize: FONT_SIZE.caption, borderRadius: RADIUS.xs, numberOfLines: 1, textOverflow: "ellipsis" }}
                class={`text-secondary-foreground ${FOCUS_RING}`}
              >
                {t("training.contests.includeFinished")}
              </Text>
              <Switch
                testID="contests-include-finished"
                checked={includeFinished()}
                onChange={(e) => includeFinished.set(e.checked)}
                trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
                thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
              />
            </View>
          </View>

          {/* Grouped contest list */}
          <If
            when={grouped().length > 0}
            else={
              <View testID="training-contests-filter-empty" style={{ flex: 1 }}>
                <FilterEmpty
                  message={t("training.contests.emptyTitle")}
                  onClear={() => platform.set("")}
                />
              </View>
            }
          >
            <View testID="training-contests-list" style={{ gap: SPACE[24] }}>
              <Each of={grouped()} key={(g) => g.group}>
                {(section) => (
                  <View testID={`contests-group-${section().group}`} style={{ gap: SPACE[4] }}>
                    <Text style={TYPE.strong} class="text-foreground">
                      {groupLabel(section().group)}
                    </Text>
                    <View>
                      <Each of={section().items} key={(c) => scheduleContestKey(c)}>
                        {(item, idx) => {
                          const rowKey = () => scheduleContestKey(item());
                          const isHovered = () => hoveredKey() === rowKey();
                          const isArmed = () => armedScheduleReminders().has(rowKey());
                          const plat = () => schedulePlatformBadge(item().platform, dark());
                          const isUpcoming = () => item().status === "upcoming";
                          const isRunning = () => item().status === "running";
                          const urgent = () => isUpcoming() && item().start_time - nowSec() < 86400;

                          return (
                            <View>
                              <If when={idx() > 0}>
                                <View style={{ height: 1 }} class="bg-border/60" />
                              </If>
                              <View
                                testID={`contest-row-${item().platform}-${item().contest_id}`}
                                onPress={item().url ? () => openContestUrl(item().url) : undefined}
                                onMouseEnter={() => hoveredKey.set(rowKey())}
                                onMouseLeave={() => {
                                  if (hoveredKey() === rowKey()) hoveredKey.set(undefined);
                                }}
                                class={item().url ? `hover:bg-muted/60 active:bg-accent/60 ${FOCUS_RING}` : "hover:bg-muted/40"}
                                style={{
                                  flexDirection: "row",
                                  alignItems: "center",
                                  gap: SPACE[12],
                                  paddingVertical: SPACE[12],
                                  paddingHorizontal: SPACE[8],
                                  borderRadius: RADIUS.sm,
                                  ...colorTransition(),
                                }}
                              >
                                {/* Left: fixed-width monospace timestamp (NO tabular-nums on MONO) */}
                                <Text
                                  testID={`contest-time-${item().platform}-${item().contest_id}`}
                                  style={{
                                    width: isEn() ? 132 : 126,
                                    flexShrink: 0,
                                    fontSize: FONT_SIZE.caption,
                                    lineHeight: LINE_HEIGHT.caption,
                                    fontFamily: MONO,
                                    numberOfLines: 1,
                                    textOverflow: "ellipsis",
                                  }}
                                  class="text-muted-foreground"
                                >
                                  {formatScheduleDateTime(item().start_time, isEn())}
                                </Text>

                                {/* Platform: colored dot + short label, no border/box */}
                                <View
                                  tooltip={tip(plat().fullName)}
                                  style={{
                                    width: 52,
                                    flexShrink: 0,
                                    flexDirection: "row",
                                    alignItems: "center",
                                    gap: SPACE[6],
                                  }}
                                >
                                  <View
                                    style={{
                                      width: 6,
                                      height: 6,
                                      borderRadius: RADIUS.full,
                                      backgroundColor: plat().color,
                                      flexShrink: 0,
                                    }}
                                  />
                                  <Text
                                    style={{
                                      ...TYPE.caption,
                                      fontWeight: FONT_WEIGHT.semibold,
                                      numberOfLines: 1,
                                      textOverflow: "ellipsis",
                                    }}
                                    class="text-secondary-foreground"
                                  >
                                    {plat().short}
                                  </Text>
                                </View>

                                {/* Center: title + duration on caption second line */}
                                <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                                  <TruncText
                                    style={{
                                      fontSize: FONT_SIZE.body,
                                      lineHeight: LINE_HEIGHT.body,
                                      fontWeight: FONT_WEIGHT.regular,
                                      numberOfLines: 1,
                                      textOverflow: "ellipsis",
                                    }}
                                    class="text-foreground"
                                  >
                                    {item().name}
                                  </TruncText>
                                  <Text
                                    style={{
                                      ...TYPE.caption,
                                      numberOfLines: 1,
                                      textOverflow: "ellipsis",
                                    }}
                                    class="text-muted-foreground"
                                  >
                                    {formatDuration(item().duration_sec, isEn())}
                                  </Text>
                                </View>

                                {/* Hover actions: bell reminder + external link */}
                                <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>
                                  <If when={isUpcoming() && (isHovered() || isArmed())}>
                                    <View
                                      testID={`contest-remind-${item().platform}-${item().contest_id}`}
                                      onPress={() => handleReminderToggle(item())}
                                      tooltip={tip(
                                        isArmed()
                                          ? t("info.schedule.remindCancel")
                                          : t("info.schedule.remindTooltip", { minutes: scheduleReminderMinutes() }),
                                      )}
                                      class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                                      style={{
                                        width: CONTROL.sm,
                                        height: CONTROL.sm,
                                        borderRadius: RADIUS.sm,
                                        alignItems: "center",
                                        justifyContent: "center",
                                        ...colorTransition(),
                                      }}
                                    >
                                      <NshIcon
                                        icon={isArmed() ? BellRing : Bell}
                                        size={ICON_SIZE.sm}
                                        class={isArmed() ? "text-primary" : "text-muted-foreground"}
                                        strokeWidth={iconStrokeWidth("sm")}
                                      />
                                    </View>
                                  </If>
                                  <If when={Boolean(item().url) && isHovered()}>
                                    <IconBtn
                                      testID={`contest-open-${item().platform}-${item().contest_id}`}
                                      size="sm"
                                      icon="externalLink"
                                      tone="muted-foreground"
                                      tooltip={tip(t("training.contests.openPage"))}
                                      onPress={() => openContestUrl(item().url)}
                                    />
                                  </If>
                                </View>

                                {/* Right: plain right-aligned countdown; only running keeps solid pill */}
                                <View style={{ minWidth: 84, alignItems: "flex-end", justifyContent: "center", flexShrink: 0 }}>
                                  <If when={isRunning()}>
                                    <View
                                      testID={`contest-countdown-${item().platform}-${item().contest_id}`}
                                      class="bg-primary"
                                      style={{
                                        paddingVertical: SPACE[2],
                                        paddingHorizontal: SPACE[8],
                                        borderRadius: RADIUS.full,
                                        justifyContent: "center",
                                        alignItems: "center",
                                      }}
                                    >
                                      <Text
                                        style={{
                                          fontSize: FONT_SIZE.micro,
                                          lineHeight: LINE_HEIGHT.micro,
                                          fontWeight: FONT_WEIGHT.semibold,
                                          numberOfLines: 1,
                                          textOverflow: "ellipsis",
                                        }}
                                        class="text-primary-foreground"
                                      >
                                        {t("info.schedule.running")}
                                      </Text>
                                    </View>
                                  </If>
                                  <If when={isUpcoming()}>
                                    <Text
                                      testID={`contest-countdown-${item().platform}-${item().contest_id}`}
                                      style={{
                                        ...TYPE.caption,
                                        fontVariant: ["tabular-nums"],
                                        fontWeight: urgent() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
                                        numberOfLines: 1,
                                        textOverflow: "ellipsis",
                                      }}
                                      class={urgent() ? "text-foreground" : "text-muted-foreground"}
                                    >
                                      {formatScheduleCountdown(item().start_time, nowSec(), isEn())}
                                    </Text>
                                  </If>
                                  <If when={!isRunning() && !isUpcoming()}>
                                    <Text
                                      style={{
                                        ...TYPE.caption,
                                        numberOfLines: 1,
                                        textOverflow: "ellipsis",
                                      }}
                                      class="text-muted-foreground"
                                    >
                                      {t("training.contests.finished")}
                                    </Text>
                                  </If>
                                </View>
                              </View>
                            </View>
                          );
                        }}
                      </Each>
                    </View>
                  </View>
                )}
              </Each>
            </View>
          </If>
        </View>
      </Scroll>
    </If>
  );
}

//「成长 → 成就」Precision Hexagon Grid (Spec §6.4):
// Centered 1120px single-page, 2-3 col responsive card grid, 4-segment progress bars,
// hidden easter egg reveal, and one-shot border shimmer on newly unlocked items.

import { cleanup, colorScheme, computed, effect, Scroll, signal, Text, View } from "nsh";
import { resolveLocalized, t } from "../i18n";
import { Segmented, TruncText } from "../kit";
import { FilterEmpty, PageLoading } from "../layout";
import { token } from "../theme";
import {
  colorTransition,
  FONT_SIZE,
  FONT_WEIGHT,
  RADIUS,
  shimmerHoldMs,
  SPACE,
  TYPE,
} from "../tokens";
import { HexBadge } from "./HexBadge";
import { isEn } from "./locale";
import {
  filterAchievements,
  romanTier,
  type AchievementFilter,
  type AchievementState,
  type TrainingProgression,
} from "./progressionLogic";

function AchievementCard(props: {
  item: AchievementState;
  shimmer: boolean;
}) {
  const a = () => props.item;
  const hiddenLocked = () => a().kind === "hidden" && !a().unlocked;
  const badgeTier = () =>
    a().unlocked ? (a().kind === "tiered" ? a().current_tier : a().display_tier) : 0;

  const titleText = () =>
    hiddenLocked()
      ? t("training.progression.hiddenTitle")
      : resolveLocalized(a().title) || a().id;

  const descText = () =>
    hiddenLocked()
      ? resolveLocalized(a().hidden_hint)
      : resolveLocalized(a().description);

  const unitText = () => resolveLocalized(a().unit);

  // Compute continuous progress fraction (0..1) and tier step label (e.g. "I → II") for tiered achievements
  const continuousPct = () => {
    const cur = a();
    const tiers = cur.tiers.length > 0 ? cur.tiers : [1];
    if (cur.current_tier >= tiers.length) return 100;
    const prevThreshold = cur.current_tier > 0 ? tiers[cur.current_tier - 1] : 0;
    const nextThreshold = tiers[cur.current_tier] ?? tiers[tiers.length - 1];
    const span = Math.max(1, nextThreshold - prevThreshold);
    const frac = Math.min(1, Math.max(0, (cur.current_value - prevThreshold) / span));
    return Math.round(((cur.current_tier + frac) / tiers.length) * 100);
  };

  const tierStepLabel = () => {
    const cur = a();
    if (cur.kind !== "tiered") return "";
    const tiers = cur.tiers.length > 0 ? cur.tiers : [1];
    if (cur.current_tier >= tiers.length) return romanTier(tiers.length);
    const nextRoman = romanTier(cur.current_tier + 1);
    if (cur.current_tier === 0) return nextRoman;
    return `${romanTier(cur.current_tier)} → ${nextRoman}`;
  };

  const formatUnit = (rawUnit: string, count: number): string => {
    if (!rawUnit) return "";
    if (isEn() && count === 1 && rawUnit.endsWith("s") && !rawUnit.endsWith("ss")) {
      return rawUnit.slice(0, -1);
    }
    return rawUnit;
  };

  const progressLabel = () => {
    const cur = a();
    const rawUnit = unitText();
    if (cur.next_threshold != null) {
      const unit = formatUnit(rawUnit, cur.next_threshold);
      const suffix = unit ? ` ${unit}` : "";
      return `${cur.current_value} / ${cur.next_threshold}${suffix}`;
    }
    if (cur.unlocked) {
      return cur.kind === "tiered"
        ? t("training.progression.achievementCompleted")
        : cur.trigger_label || "";
    }
    return "";
  };

  return (
    <View
      testID={`achievement-card-${a().id}`}
      style={{
        flexGrow: 1,
        flexShrink: 1,
        flexBasis: 300,
        minWidth: 280,
        maxWidth: 540,
        flexDirection: "column",
        justifyContent: "space-between",
        gap: SPACE[12],
        ...colorTransition(),
      }}
    >
      {/* Top row: HexBadge (smaller/subtler when locked) + title/desc + optional New pill */}
      <View style={{ flexDirection: "row", alignItems: "flex-start", gap: SPACE[12] }}>
        <View style={{ width: 42, height: 42, alignItems: "center", justifyContent: "center", flexShrink: 0, opacity: a().unlocked ? 1 : 0.65 }}>
          <HexBadge
            testID={`achievement-hex-${a().id}`}
            tier={badgeTier()}
            unlocked={a().unlocked}
            hiddenLocked={hiddenLocked()}
            size={a().unlocked ? 42 : 34}
          />
        </View>
        <View style={{ flex: 1, minWidth: 0, gap: SPACE[4] }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
            <TruncText
              style={[TYPE.strong, { flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
              class={a().unlocked ? "text-foreground" : "text-secondary-foreground"}
            >
              {titleText()}
            </TruncText>
            <If when={a().is_new}>
              <View
                testID={`achievement-new-badge-${a().id}`}
                class="bg-muted"
                style={{
                  height: 18, // token-exempt: compact inline new-achievement pill height
                  paddingLeft: SPACE[6],
                  paddingRight: SPACE[6],
                  borderRadius: RADIUS.xs,
                  alignItems: "center",
                  justifyContent: "center",
                  flexShrink: 0,
                }}
              >
                <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold }} class="text-ring">
                  {t("training.progression.achievementNew")}
                </Text>
              </View>
            </If>
          </View>
          <TruncText
            style={[TYPE.caption, { numberOfLines: 2, textOverflow: "ellipsis" }]}
            class="text-muted-foreground"
          >
            {descText()}
          </TruncText>
        </View>
      </View>

      {/* Bottom row: single continuous progress bar + tier label (for tiered) or trigger info + unlock date */}
      <View style={{ gap: SPACE[6] }}>
        <If when={a().kind === "tiered"}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <View
              class="bg-muted"
              style={{
                flex: 1,
                height: 4,
                borderRadius: RADIUS.full,
                overflow: "hidden",
              }}
            >
              <If when={continuousPct() > 0}>
                <View
                  style={{
                    width: `${continuousPct()}%`,
                    height: "100%",
                    borderRadius: RADIUS.full,
                    backgroundColor: token("primary"),
                  }}
                />
              </If>
            </View>
            <If when={tierStepLabel()}>
              <Text
                style={[TYPE.micro, { fontVariant: ["tabular-nums"], flexShrink: 0 }]}
                class="text-muted-foreground"
              >
                {tierStepLabel()}
              </Text>
            </If>
          </View>
        </If>

        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <TruncText
            style={[
              TYPE.caption,
              { flex: 1, minWidth: 0, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" },
            ]}
            class="text-secondary-foreground"
          >
            {progressLabel()}
          </TruncText>
          <If when={a().unlocked && a().unlocked_date}>
            <Text
              style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]}
              class="text-muted-foreground"
            >
              {a().unlocked_date!}
            </Text>
          </If>
        </View>
      </View>
    </View>
  );
}

export function AchievementsPane(props: {
  progression: TrainingProgression | undefined;
  active: boolean;
  onMarkSeen?: () => void;
}) {
  const filter = signal<AchievementFilter>("all");
  const shimmerIds = signal<Set<string>>(new Set());
  let shimmerTimer: ReturnType<typeof setTimeout> | undefined;
  let lastMarkedSig = "";

  // When Achievements pane becomes active with unread items: trigger one-shot border shimmer & mark seen.
  effect(() => {
    const isActive = props.active;
    const prog = props.progression;
    if (!isActive || !prog) return;
    const newIds = prog.achievements.filter((a) => a.is_new).map((a) => a.id);
    if (newIds.length === 0) return;

    const sig = newIds.join(",");
    if (sig === lastMarkedSig) return;
    lastMarkedSig = sig;

    const holdMs = shimmerHoldMs();
    if (holdMs > 0) {
      shimmerIds.set(new Set(newIds));
      clearTimeout(shimmerTimer);
      shimmerTimer = setTimeout(() => {
        shimmerIds.set(new Set());
      }, holdMs);
    }

    props.onMarkSeen?.();
  });

  cleanup(() => {
    clearTimeout(shimmerTimer);
  });

  const filterItems = computed(() => [
    { value: "all" as const, label: t("training.progression.filterAll"), testID: "achievements-filter-all" },
    { value: "unlocked" as const, label: t("training.progression.filterUnlocked"), testID: "achievements-filter-unlocked" },
    { value: "in_progress" as const, label: t("training.progression.filterInProgress"), testID: "achievements-filter-in-progress" },
  ]);

  const filtered = computed(() =>
    filterAchievements(props.progression?.achievements ?? [], filter()),
  );

  const summary = () => props.progression?.achievement_summary;

  return (
    <If
      when={props.progression !== undefined}
      else={<PageLoading active />}
    >
      <Scroll
        smoothWheel
        testID="training-achievements-scroll"
        style={{ flex: 1, minHeight: 0 }}
        contentStyle={{ alignItems: "center", padding: SPACE[20], paddingBottom: SPACE[32] }}
      >
        <View style={{ width: "100%", maxWidth: 1120, gap: SPACE[16] }}>
        {/* Top row: Unlocked X / Y + Filter Segmented */}
        <View
          style={{
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "space-between",
            flexWrap: "wrap",
            gap: SPACE[12],
          }}
        >
          <Text
            testID="achievements-unlocked-summary"
            style={[TYPE.strong, { fontVariant: ["tabular-nums"] }]}
            class="text-foreground"
          >
            {t("training.progression.achievementsUnlocked", {
              unlocked: summary()?.unlocked_count ?? 0,
              total: summary()?.total_count ?? 0,
            })}
          </Text>

          <Segmented
            size="sm"
            items={filterItems()}
            value={filter()}
            onChange={(next) => filter.set(next)}
            autoWidth
          />
        </View>

        {/* 2-3 column flat grid with equal-height bottom alignment (D-1, Bug #4) */}
        <If
          when={filtered().length > 0}
          else={
            <FilterEmpty
              message={t("training.progression.achievementEmpty")}
              onClear={filter() !== "all" ? () => filter.set("all") : undefined}
              clearLabel={t("training.submissions.clearFilters")}
            />
          }
        >
          <View
            testID="achievements-grid"
            style={{
              flexDirection: "row",
              flexWrap: "wrap",
              alignItems: "stretch",
              columnGap: SPACE[24],
              rowGap: SPACE[24],
            }}
          >
            <Each of={filtered()} key={(a) => a.id}>
              {(item) => (
                <AchievementCard
                  item={item()}
                  shimmer={shimmerIds().has(item().id)}
                />
              )}
            </Each>
          </View>
        </If>
        </View>
      </Scroll>
    </If>
  );
}

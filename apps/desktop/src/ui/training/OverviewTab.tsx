// Training space View 1: Overview (Phase 8F-Refine §3) — a panoramic dashboard, top to bottom:
// header (cross-OJ numbers) → 下一场 line → progress band (点亮 / 下一题 / 成就) → heatmap → 难度与标签 →
// OJ section. Unified data first, OJ-specific last; recent to long-term. No rules or cards:
// sections are separated by space (48) and titled by `SectionTitle` (O-1).

import { cleanup, computed, Scroll, signal, Text, View, type JSX } from "nsh";
import { Preview } from "xcpc-workstation/native";
import { ErrorDisplay } from "../ErrorDisplay";
import { resolveLocalized, t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, FOCUS_RING, IconBtn, Segmented, tip, TruncText } from "../kit";
import { showToast } from "../Toast";
import { PageLoading, PanelAnchorSpacer } from "../layout";
import { colorTransition, CONTROL, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import type { VpSession } from "../info/types";
import { DifficultyCard } from "./DifficultyCard";
import { TagDistributionCard } from "./DistributionsRow";
import { HeatmapCard } from "./HeatmapCard";
import { isEn } from "./locale";
import { CompetitorOnboarding } from "./CompetitorOnboarding";
import {
  competitorOnboardingArmed,
  competitorOnboardingDone,
  hasAnyPracticeItems,
  shouldShowCompetitorOnboarding,
} from "./competitorOnboardingState";
import type { NewProblemResult } from "./NewProblemModal";
import { OnboardingEmptyState, type OnboardingOjSource } from "./OnboardingEmptyState";
import { openProblemInPractice, type OpenInPracticeTarget } from "./openInPractice";
import { SECTION_GAP, SECTION_HEAD_GAP, SectionTitle } from "./OverviewSection";
import { problemIdentity } from "./problemIdentity";
import type { TrainingProgression } from "./progressionLogic";
import { RatingChartCard } from "./RatingChartCard";
import {
  formatCountdown,
  isPracticeDone,
  type AsyncData,
  type ContestCalendarItem,
  type PracticeView,
  type TimeWindow,
  type TrainingDashboardData,
} from "./types";

/** P5: One quiet status line above the 3×2 stats grid: 「下一场  <name>  还有 N 天/小时」, hover reveals ↗. */
function NextContestLine(props: { contest: ContestCalendarItem; onPress?: () => void }) {
  const nowSec = signal(Math.floor(Date.now() / 1000));
  const timer = setInterval(() => nowSec.set(Math.floor(Date.now() / 1000)), 30_000);
  cleanup(() => clearInterval(timer));
  return (
    <View
      testID="training-next-contest"
      onPress={props.onPress}
      tooltip={tip(t("training.overview.openSchedule"))}
      class={`group hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={{
        flexDirection: "row",
        alignItems: "center",
        alignSelf: "center",
        maxWidth: "100%",
        gap: SPACE[12],
        height: CONTROL.md,
        paddingLeft: SPACE[12],
        paddingRight: SPACE[12],
        borderRadius: RADIUS.md,
        ...colorTransition(),
      }}
    >
      <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 0 }} class="text-secondary-foreground">
        {t("training.overview.nextContest")}
      </Text>
      <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1 }} class="text-foreground">
        {props.contest.name}
      </Text>
      <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 0, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
        {t("training.overview.countdownIn", { countdown: formatCountdown(props.contest.start_time, nowSec(), isEn()) })}
      </Text>
      <View testID="training-next-contest-arrow" class="opacity-0 group-hover:opacity-100" style={{ flexShrink: 0, ...colorTransition() }}>
        <Icon name="externalLink" size="sm" tone="secondary-foreground" />
      </View>
    </View>
  );
}

function HeaderMetric(props: { label: string; value: string; sub: string; testID?: string }) {
  return (
    <View testID={props.testID} style={{ flex: 1, minWidth: 0, gap: SPACE[4], alignItems: "center" }}>
      <Text style={TYPE.caption} class="text-secondary-foreground">
        {props.label}
      </Text>
      <Text style={[TYPE.title, { fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-foreground">
        {props.value}
      </Text>
      <View style={{ minHeight: LINE_HEIGHT.caption, maxWidth: "100%", justifyContent: "center", alignItems: "center" }}>
        <TruncText
          style={[TYPE.caption, { fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }]}
          class="text-secondary-foreground"
        >
          {props.sub}
        </TruncText>
      </View>
    </View>
  );
}

/** One progress-band column (B5): unified 3-tier layout (caption label -> main value -> sub info). */
function BandSegment(props: {
  label: string;
  onPress?: () => void;
  testID?: string;
  value: JSX.Element;
  sub?: JSX.Element;
}) {
  return (
    <View
      testID={props.testID}
      onPress={props.onPress}
      class={props.onPress ? `group ${FOCUS_RING}` : undefined}
      style={{ flex: 1, minWidth: 0, gap: SPACE[4], alignItems: "center", borderRadius: RADIUS.xs }}
    >
      <Text style={TYPE.caption} class="text-secondary-foreground">
        {props.label}
      </Text>
      <View style={{ height: LINE_HEIGHT.title, maxWidth: "100%", flexDirection: "row", alignItems: "center", justifyContent: "center", minWidth: 0 }}>
        {props.value}
      </View>
      <View style={{ minHeight: LINE_HEIGHT.caption, maxWidth: "100%", justifyContent: "center", alignItems: "center", minWidth: 0 }}>
        {props.sub}
      </View>
    </View>
  );
}

/** The clickable text of a band column: foreground, link color while its column is hovered. */
const BAND_LINK = "text-foreground group-hover:text-ring";

type NextProblemCandidate = {
  kind: "practice" | "skill";
  primary: string;
  secondary: string;
  target: OpenInPracticeTarget;
  contestId?: string;
  domainId?: string;
  nodeId?: string;
};

/** Resolves 「下一题」 (S8 / S10): problems only (never a running VP banner).
 *  1. Head unsolved problem of the most recently active unfinished VP or official contest group
 *  2. Head of loose unsolved queue
 *  3. Skill tree `recommended_problems[0]` fallback
 */
export function resolveOverviewNextProblem(
  practice: PracticeView | undefined,
  _runningVp: VpSession | null | undefined,
  progression: TrainingProgression | undefined,
): NextProblemCandidate | undefined {
  // 1. Most recently active unfinished VP or official contest group head unsolved problem
  let bestGroup: { updatedAt: number; candidate: NextProblemCandidate } | undefined;
  for (const g of practice?.vp_groups ?? []) {
    if (g.done >= g.total) continue;
    const head = g.problems.find((p) => !isPracticeDone(p.status));
    if (!head) continue;
    if (!bestGroup || g.updated_at > bestGroup.updatedAt) {
      const id = problemIdentity({
        platform: head.platform,
        problemKey: head.problem_key,
        title: head.title,
        slug: head.key,
        isEn: isEn(),
      });
      bestGroup = {
        updatedAt: g.updated_at,
        candidate: {
          kind: "practice",
          primary: id.isManual ? [head.label, head.title].filter(Boolean).join(" ") : id.display,
          secondary: g.short_title || g.title,
          target: {
            slug: head.key,
            platform: head.platform ?? undefined,
            problemId: head.problem_key ?? undefined,
            title: head.title ?? undefined,
            url: head.url ?? undefined,
          },
          contestId: g.contest_id,
        },
      };
    }
  }
  for (const cg of practice?.contest_groups ?? []) {
    if (cg.done >= cg.total) continue;
    const head = cg.problems.find((p) => !isPracticeDone(p.status));
    if (!head) continue;
    if (!bestGroup || cg.updated_at > bestGroup.updatedAt) {
      const id = problemIdentity({
        platform: head.platform,
        problemKey: head.problem_key,
        title: head.title,
        slug: head.key,
        isEn: isEn(),
      });
      bestGroup = {
        updatedAt: cg.updated_at,
        candidate: {
          kind: "practice",
          primary: id.display,
          secondary: cg.title,
          target: {
            slug: head.key,
            platform: head.platform || undefined,
            problemId: head.problem_key || undefined,
            title: head.title ?? undefined,
            url: head.url ?? undefined,
          },
          contestId: cg.key,
        },
      };
    }
  }
  if (bestGroup) return bestGroup.candidate;

  // 2. Loose unsolved queue head (C6: no redundant "做题" secondary label; D2 unified problemIdentity)
  const looseHead = practice?.loose.find((it) => !isPracticeDone(it.status));
  if (looseHead) {
    const id = problemIdentity({
      platform: looseHead.platform,
      problemKey: looseHead.problem_key,
      title: looseHead.title,
      slug: looseHead.problem_key || looseHead.key,
      isEn: isEn(),
    });
    return {
      kind: "practice",
      primary: id.display,
      secondary: "",
      target: {
        slug: looseHead.key,
        platform: looseHead.platform || undefined,
        problemId: looseHead.problem_key || undefined,
        title: looseHead.title ?? undefined,
        url: looseHead.url ?? undefined,
      },
    };
  }

  // 3. Skill tree fallback
  const rec = progression?.recommended_problems[0];
  if (rec) {
    const id = problemIdentity({
      platform: rec.platform,
      problemKey: rec.problem_key ?? rec.problem_id,
      title: rec.title,
      slug: rec.problem_id ?? rec.problem_key,
      isEn: isEn(),
    });
    return {
      kind: "skill",
      primary: id.display,
      secondary: resolveLocalized(rec.node_name) || rec.node_id,
      target: {
        slug: rec.problem_id ?? rec.problem_key ?? undefined,
        platform: rec.platform ?? undefined,
        problemId: rec.problem_key ?? rec.problem_id ?? undefined,
        title: rec.title || undefined,
        url: rec.url ?? undefined,
      },
      domainId: rec.domain_id,
      nodeId: rec.node_id,
    };
  }
  return undefined;
}

function ProgressBand(props: {
  progression: TrainingProgression;
  practice?: PracticeView;
  runningVp?: VpSession | null;
  onOpenSkillTree?: (opts?: { domainId?: string; nodeId?: string }) => void;
  onOpenAchievements?: () => void;
  onOpenVp?: (sessionId: string) => void;
  onOpenPractice?: (contestId?: string, problemKey?: string) => void;
}) {
  const p = () => props.progression;
  const lit = () => p().tree_summary.lit_nodes;
  const total = () => p().tree_summary.total_nodes;
  const next = () => resolveOverviewNextProblem(props.practice, props.runningVp, p());
  const ach = () => p().achievement_summary;
  const latest = () => {
    const id = ach().latest_unlocked_id;
    const found = id ? p().achievements.find((a) => a.id === id) : undefined;
    return found ? resolveLocalized(found.title) : undefined;
  };
  // The skill tree opens on the next node to light, if any.
  const openSkills = () => {
    const id = p().recommended_next_ids[0];
    const node = id ? p().nodes.find((n) => n.id === id) : undefined;
    props.onOpenSkillTree?.(node ? { domainId: node.domain, nodeId: node.id } : undefined);
  };
  const openNext = () => {
    const cand = next();
    if (!cand) {
      props.onOpenSkillTree?.();
      return;
    }
    void openProblemInPractice(cand.target);
  };
  const openNextExternal = () => {
    const url = next()?.target.url;
    if (!url) return;
    const res = Preview.openExternalUrl(url);
    if (!res.ok && res.error) showToast({ tone: "issues", text: res.error });
  };

  return (
    <View testID="training-progression-strip" style={{ flexDirection: "row", gap: SPACE[24] }}>
      <BandSegment
        testID="progression-strip-skills"
        label={t("training.progression.overallProgress")}
        onPress={openSkills}
        value={
          <Text style={[TYPE.title, { fontVariant: ["tabular-nums"], numberOfLines: 1 }]} class={BAND_LINK}>
            {`${lit()} / ${total()}`}
          </Text>
        }
        sub={
          <View
            testID="progression-strip-skills-bar"
            style={{ width: 96, height: SPACE[4], borderRadius: RADIUS.full, overflow: "hidden" }}
            class="bg-muted"
          >
            <View class="bg-primary" style={{ width: `${total() > 0 ? (lit() / total()) * 100 : 0}%`, height: SPACE[4] }} />
          </View>
        }
      />

      <BandSegment
        testID="progression-strip-next-problem"
        label={t("training.progression.stripNext")}
        onPress={openNext}
        value={
          <If
            when={next()}
            else={
              <Text style={[TYPE.title, { numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-secondary-foreground">
                {t("training.progression.stripAllLit")}
              </Text>
            }
          >
            {(cand) => (
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], maxWidth: "100%", minWidth: 0 }}>
                <TruncText style={[TYPE.title, { flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]} class={BAND_LINK}>
                  {cand().primary}
                </TruncText>
                <If when={cand().target.url}>
                  <View class="opacity-0 group-hover:opacity-100" style={{ flexShrink: 0 }}>
                    <IconBtn
                      testID="progression-strip-next-oj"
                      icon="externalLink"
                      size="sm"
                      tone="muted-foreground"
                      tooltip={tip(t("bench.openPage"))}
                      onPress={openNextExternal}
                    />
                  </View>
                </If>
              </View>
            )}
          </If>
        }
        sub={
          <If when={next()?.secondary}>
            <TruncText style={[TYPE.caption, { numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-secondary-foreground">
              {next()!.secondary}
            </TruncText>
          </If>
        }
      />

      <BandSegment
        testID="progression-strip-achievements"
        label={t("training.overview.achievements")}
        onPress={props.onOpenAchievements}
        value={
          <Text style={[TYPE.title, { fontVariant: ["tabular-nums"], numberOfLines: 1 }]} class={BAND_LINK}>
            {`${ach().unlocked_count} / ${ach().total_count}`}
          </Text>
        }
        sub={
          <If when={latest()}>
            <TruncText style={[TYPE.caption, { numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-secondary-foreground">
              {t("training.overview.latest", { title: latest()! })}
            </TruncText>
          </If>
        }
      />
    </View>
  );
}

export function OverviewTab(props: {
  data: AsyncData<TrainingDashboardData>;
  progression?: TrainingProgression;
  practice?: PracticeView;
  runningVp?: VpSession | null;
  ojSources?: readonly OnboardingOjSource[];
  hasConfiguredAccounts?: boolean;
  window: TimeWindow;
  onWindowChange?: (w: TimeWindow) => void;
  onRetry?: () => void;
  onDrilldownLevel: (level: number) => void;
  onDrilldownTag: (tag: string) => void;
  /** Skill-tree alias of an OJ tag (`segtree` -> 线段树). */
  tagName?: (tag: string) => string | undefined;
  onOpenSkillTree?: (opts?: { domainId?: string; nodeId?: string }) => void;
  onOpenAchievements?: () => void;
  onOpenVp?: (sessionId: string) => void;
  onOpenPractice?: (contestId?: string, problemKey?: string) => void;
  onAccountConfigured?: () => void;
  onFirstProblemOpened?: (made: NewProblemResult) => void;
  onOpenManualLog?: () => void;
  /** The next upcoming OJ contest; pressing the line opens 信息 → 赛程. */
  nextContest?: ContestCalendarItem;
  onOpenSchedule?: () => void;
}) {
  const d = () => props.data.data;
  const isInitialLoading = () => props.data.status === "loading" && props.data.data === undefined;
  const initialError = () => (props.data.status === "error" && props.data.data === undefined ? props.data.error : undefined);
  const hasAnyData = () => {
    const cur = d();
    if (!cur) return false;
    return (
      cur.accounts.length > 0 ||
      Boolean(cur.has_local_records) ||
      cur.kpi.total_ac > 0 ||
      cur.kpi.total_submissions > 0 ||
      cur.rating_series.length > 0
    );
  };

  const showCompetitorOnboarding = computed(() =>
    shouldShowCompetitorOnboarding({
      armed: competitorOnboardingArmed(),
      done: competitorOnboardingDone(),
      hasTrainingData: hasAnyData(),
      hasConfiguredAccounts: Boolean(props.hasConfiguredAccounts),
      hasPracticeItems: hasAnyPracticeItems(props.practice),
    }),
  );

  const windowItems = computed(() => [
    { value: "90d" as const, label: t("training.window.90d"), testID: "training-window-90d" },
    { value: "year" as const, label: t("training.window.year"), testID: "training-window-year" },
    { value: "all" as const, label: t("training.window.all"), testID: "training-window-all" },
  ]);

  return (
    <If
      when={!isInitialLoading()}
      else={<PageLoading active testID="training-overview-loading" />}
    >
    <If
      when={!initialError()}
      else={
        <View
          testID="training-overview-error"
          style={{ flex: 1, alignItems: "center", justifyContent: "center", padding: SPACE[24], paddingBottom: SPACE[32], gap: SPACE[16] }}
        >
          <ErrorDisplay error={initialError()} align="center" />
          <If when={props.onRetry}>
            <Btn
              testID="training-overview-retry"
              label={t("training.progression.retry")}
              variant="outline"
              onPress={() => props.onRetry?.()}
            />
          </If>
        </View>
      }
    >
    <If
      when={hasAnyData()}
      else={
        // First-run guide (Phase 9D G-3 / Phase 13 §3): the form starts at the panel anchor,
        // like an empty state, and only the part below it scrolls when the window is short.
        <View testID="training-overview-onboarding" style={{ flex: 1, minHeight: 0 }}>
          <PanelAnchorSpacer placement="tab" />
          <Scroll
            testID="training-overview-scroll"
            style={{ flex: 1, minHeight: 0 }}
            contentStyle={{ alignItems: "center", paddingLeft: SPACE[20], paddingRight: SPACE[20], paddingBottom: SPACE[48] }}
          >
            <If
              when={showCompetitorOnboarding()}
              else={
                <OnboardingEmptyState
                  sources={props.ojSources ?? []}
                  onAccountConfigured={props.onAccountConfigured ?? (() => {})}
                  onOpenManualLog={props.onOpenManualLog}
                />
              }
            >
              <CompetitorOnboarding
                sources={props.ojSources ?? []}
                onAccountConfigured={props.onAccountConfigured ?? (() => {})}
                onFirstProblemOpened={props.onFirstProblemOpened}
              />
            </If>
          </Scroll>
        </View>
      }
    >
    <Scroll
      smoothWheel
      testID="training-overview-scroll"
      style={{ flex: 1, minHeight: 0 }}
      contentStyle={{ alignItems: "center", padding: SPACE[20], paddingTop: SPACE[24], paddingBottom: SPACE[48] }}
    >
      <View style={{ width: "100%", maxWidth: 1120, gap: SECTION_GAP }}>
          <If when={d()}>
            {(cur) => (
              <>
                {/* P5: 下一场 status line sits above the uniform 3×2 stats grid; no VP line in Overview. */}
                <View style={{ gap: SPACE[24] }}>
                  <If when={props.nextContest}>
                    <NextContestLine contest={props.nextContest!} onPress={props.onOpenSchedule} />
                  </If>
                  <View testID="training-overview-band" style={{ flexDirection: "row", gap: SPACE[24] }}>
                    <HeaderMetric
                      testID="training-kpi-total"
                      label={t("training.overview.kpi.solved")}
                      value={String(cur().kpi.total_ac)}
                      sub={t("training.overview.kpi.last30Days", { count: cur().kpi.month_ac })}
                    />
                    <HeaderMetric
                      testID="training-kpi-streak"
                      label={t("training.overview.kpi.streak")}
                      value={t("training.kpi.days", { count: cur().kpi.streak_days })}
                      sub={t("training.kpi.longestStreak", { count: cur().kpi.longest_streak_days })}
                    />
                    <HeaderMetric
                      testID="training-kpi-today"
                      label={t("training.overview.kpi.today")}
                      value={String(cur().kpi.today_ac)}
                      sub={t("training.kpi.subsCount", { count: cur().kpi.today_submissions })}
                    />
                  </View>
                  <If when={props.progression}>
                    {(prog) => (
                      <ProgressBand
                        progression={prog()}
                        practice={props.practice}
                        runningVp={props.runningVp}
                        onOpenSkillTree={props.onOpenSkillTree}
                        onOpenAchievements={props.onOpenAchievements}
                        onOpenVp={props.onOpenVp}
                        onOpenPractice={props.onOpenPractice}
                      />
                    )}
                  </If>
                </View>

                <HeatmapCard cells={cur().heatmap} />

                <View testID="training-difficulty-section" style={{ gap: SECTION_HEAD_GAP }}>
                  <SectionTitle
                    title={t("training.overview.difficultyAndTags")}
                    trailing={
                      <Segmented
                        size="sm"
                        items={windowItems()}
                        value={props.window === "30d" ? "90d" : props.window}
                        onChange={(w) => props.onWindowChange?.(w)}
                        autoWidth
                      />
                    }
                  />
                  <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[32] }}>
                    <DifficultyCard distribution={cur().difficulty_distribution} onSelectLevel={props.onDrilldownLevel} />
                    <TagDistributionCard tags={cur().tag_distribution} onSelectTag={props.onDrilldownTag} tagName={props.tagName} />
                  </View>
                </View>

                <RatingChartCard accounts={cur().accounts} series={cur().rating_series} />
              </>
            )}
          </If>
      </View>
    </Scroll>
    </If>
    </If>
    </If>
  );
}

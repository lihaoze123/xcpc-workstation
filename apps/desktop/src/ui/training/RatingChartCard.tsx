// OJ section of the training overview (Phase 8F-Refine O-6).
// - Metric tabs act as the section title: one per OJ with a Rating, showing tier dot + platform
//   name / current Rating / 最高 N, sorted by current Rating, equal widths, wrapping when they do
//   not fit; the selected one has an indicator bar. No rated OJ at all -> nothing renders.
// - Curve (Phase 8F-Refine R2): real-time horizontal axis (whole-year ticks), brand-color line over
//   a brand fill fading to transparent, hairline grid. Tiers are not painted as bands: the
//   vertical axis is ticked at the tier cutoffs inside the range, each with a short tier-color
//   mark. OJs without declared tiers use round rating ticks. Hover / pin reads one contest.

import { Canvas, colorScheme, computed, effect, signal, Text, View } from "nsh";
import { t } from "../i18n";
import { FOCUS_RING, TruncText } from "../kit";
import { SectionEmpty } from "../layout";
import { ratingTier } from "../logic";
import { SANS, tierColor, token } from "../theme";
import { buildPlatformRatingBands, matchRatingTier, readableNativeColor } from "./difficulty";
import { ojPlatformsMetadataMap } from "./difficultyState";
import { isEn } from "./locale";
import { SECTION_HEAD_GAP } from "./OverviewSection";
import { niceRatingTicks, platformDisplayName, type PlatformAccountMetric, type PlatformRatingSeries } from "./types";

import { colorTransition, FONT_SIZE, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";

const MIN_YEAR_TICK_GAP = 42;

/**
 * Picks whole-year ticks inside `(startYear, endYear]` with a clean step (`1, 2, 5, 10, …`)
 * so adjacent labels are always at least `minGap` px apart and never collide.
 */
export function pickYearTicks(startYear: number, endYear: number, plotWidth: number, minGap = MIN_YEAR_TICK_GAP): number[] {
  if (endYear <= startYear || plotWidth <= 0) return [];
  const span = endYear - startYear;
  const maxLabels = Math.max(1, Math.floor(plotWidth / minGap));
  const steps = [1, 2, 5, 10, 20, 50];
  let step = steps[steps.length - 1];
  for (const s of steps) {
    if (Math.ceil(span / s) <= maxLabels) {
      step = s;
      break;
    }
  }
  const first = step === 1 ? startYear + 1 : Math.ceil((startYear + 1) / step) * step;
  const out: number[] = [];
  for (let y = first; y <= endYear; y += step) out.push(y);
  return out;
}


const CHART_H = 220;
const PAD_L = 44;
const PAD_R = 14;
const PAD_T = 12;
const PAD_B = 22;
const TAB_MIN_W = 168;
const TAB_GAP = SPACE[8];

/** The tier color (graphics only) of `rating` on `platform`, or `undefined` without declared tiers. */
function tierColorFor(platform: string, rating: number): string | undefined {
  const key = platform.trim().toLowerCase();
  const spec = ojPlatformsMetadataMap().get(key)?.rating ?? null;
  const dark = colorScheme() === "dark";
  if (spec && spec.tiers.length > 0) {
    const tier = matchRatingTier(spec, rating);
    if (tier?.color) return readableNativeColor(tier.color, dark);
  }
  if (key === "codeforces") return tierColor(ratingTier(rating));
  return undefined;
}

export function RatingChartCard(props: {
  accounts: readonly PlatformAccountMetric[];
  series: readonly PlatformRatingSeries[];
}) {
  const selected = signal<string>("");
  const hoveredIdx = signal<number | undefined>(undefined);
  const pinnedIdx = signal<number | undefined>(undefined);
  const chartW = signal(600);
  const tabsW = signal(0);

  const rated = computed(() =>
    props.accounts
      .filter((a) => a.rating != null && a.rating > 0)
      .slice()
      .sort((a, b) => (b.rating ?? 0) - (a.rating ?? 0)),
  );

  effect(() => {
    const list = rated();
    if (list.length === 0) return;
    if (!list.some((a) => a.platform === selected())) {
      selected.set(list[0].platform);
      hoveredIdx.set(undefined);
      pinnedIdx.set(undefined);
    }
  });

  const active = computed(() => rated().find((a) => a.platform === selected()) ?? rated()[0]);
  const points = computed(() => {
    const plat = active()?.platform.trim().toLowerCase();
    return props.series.find((s) => s.platform.trim().toLowerCase() === plat)?.points ?? [];
  });
  const bands = computed(() => {
    const key = (active()?.platform ?? "").trim().toLowerCase();
    return buildPlatformRatingBands(ojPlatformsMetadataMap().get(key)?.rating ?? null, colorScheme() === "dark");
  });

  const tabWidth = computed(() => {
    const w = tabsW();
    const n = rated().length;
    if (w <= 0 || n === 0) return TAB_MIN_W;
    const cols = Math.max(1, Math.min(n, Math.floor((w + TAB_GAP) / (TAB_MIN_W + TAB_GAP))));
    return Math.floor((w - TAB_GAP * (cols - 1)) / cols);
  });

  const yRange = computed(() => {
    const pts = points();
    if (pts.length === 0) return { min: 800, max: 2000 };
    const lo = Math.min(...pts.map((p) => p.rating_after));
    const hi = Math.max(...pts.map((p) => p.rating_after));
    const min = Math.floor((lo - 100) / 200) * 200;
    return { min, max: Math.max(min + 400, Math.ceil((hi + 100) / 200) * 200) };
  });
  const xRange = computed(() => {
    const pts = points();
    if (pts.length === 0) return { min: 0, max: 1 };
    return { min: pts[0].at, max: Math.max(pts[pts.length - 1].at, pts[0].at + 1) };
  });

  const xOf = (at: number, width: number) => {
    const { min, max } = xRange();
    return PAD_L + ((at - min) / Math.max(1, max - min)) * Math.max(1, width - PAD_L - PAD_R);
  };
  const yOf = (r: number) => {
    const { min, max } = yRange();
    const ratio = (r - min) / Math.max(1, max - min);
    return PAD_T + (CHART_H - PAD_T - PAD_B) * (1 - Math.max(0, Math.min(1, ratio)));
  };

  const nearest = (x: number): number | undefined => {
    const pts = points();
    if (pts.length === 0) return undefined;
    let best = 0;
    for (let i = 1; i < pts.length; i++) {
      if (Math.abs(xOf(pts[i].at, chartW()) - x) < Math.abs(xOf(pts[best].at, chartW()) - x)) best = i;
    }
    return best;
  };

  const inspected = () => {
    const i = hoveredIdx() ?? pinnedIdx();
    return i === undefined ? undefined : points()[i];
  };

  return (
    <If when={rated().length > 0}>
      <View testID="training-rating-chart" style={{ gap: SECTION_HEAD_GAP }}>
        {/* Metric tabs (section title) */}
        <View
          testID="training-oj-tabs"
          onLayout={(e) => {
            const w = Math.round(e.bounds.size.width);
            if (w > 0 && Math.abs(w - tabsW()) >= 2) tabsW.set(w);
          }}
          style={{ flexDirection: "row", flexWrap: "wrap", gap: TAB_GAP }}
        >
          <Each of={rated()} key={(a) => a.platform}>
            {(acc) => {
              const isActive = () => acc().platform === active()?.platform;
              const dot = () => tierColorFor(acc().platform, acc().rating!);
              return (
                <View
                  testID={`training-account-${acc().platform}`}
                  onPress={() => {
                    selected.set(acc().platform);
                    hoveredIdx.set(undefined);
                    pinnedIdx.set(undefined);
                  }}
                  class={`group ${FOCUS_RING}`}
                  style={{
                    width: tabWidth(),
                    paddingTop: SPACE[8],
                    paddingLeft: SPACE[12],
                    paddingRight: SPACE[12],
                    borderRadius: RADIUS.sm,
                    gap: SPACE[2],
                    ...colorTransition(),
                  }}
                >
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                    <If when={dot()}>
                      <View
                        style={{ width: SPACE[6], height: SPACE[6], borderRadius: RADIUS.full, backgroundColor: dot(), flexShrink: 0 }}
                      />
                    </If>
                    <TruncText
                      style={[TYPE.caption, { numberOfLines: 1, textOverflow: "ellipsis" }]}
                      class="text-secondary-foreground group-hover:text-ring"
                    >
                      {platformDisplayName(acc().platform, isEn())}
                    </TruncText>
                  </View>
                  <View style={{ flexDirection: "row", alignItems: "baseline", gap: SPACE[8] }}>
                    <Text style={[TYPE.title, { fontVariant: ["tabular-nums"] }]} class="text-foreground">
                      {String(acc().rating)}
                    </Text>
                    <If when={acc().max_rating != null && acc().max_rating! > 0}>
                      <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"] }]} class="text-muted-foreground">
                        {t("training.kpi.maxRating", { rating: acc().max_rating! })}
                      </Text>
                    </If>
                  </View>
                  <View
                    class={isActive() ? "bg-primary" : undefined}
                    style={{ height: 2, marginTop: SPACE[6], borderRadius: RADIUS.full, ...colorTransition() }}
                  />
                </View>
              );
            }}
          </Each>
        </View>

        <View style={{ gap: SPACE[4] }}>
          {/* Readout for the hovered / pinned contest; fixed height */}
          <View testID="training-rating-detail" style={{ height: LINE_HEIGHT.caption, flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <If when={inspected()}>
              {(pt) => (
                <>
                  <TruncText style={[TYPE.caption, { flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-secondary-foreground">
                    {pt().contest_name}
                  </TruncText>
                  <If when={pt().rank != null}>
                    <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]} class="text-muted-foreground">
                      {`#${pt().rank}`}
                    </Text>
                  </If>
                  <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]} class="text-foreground">
                    {String(pt().rating_after)}
                  </Text>
                  <If when={pt().delta != null}>
                    <Text
                      style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]}
                      class={pt().delta! >= 0 ? "text-chart-2" : "text-destructive"}
                    >
                      {pt().delta! >= 0 ? `+${pt().delta}` : String(pt().delta)}
                    </Text>
                  </If>
                </>
              )}
            </If>
          </View>

          <If
            when={points().length >= 2}
            else={<SectionEmpty message={points().length === 0 ? t("training.rating.empty") : t("training.chart.tooLittleData")} style={{ height: CHART_H }} />}
          >
            <Canvas
              testID="training-rating-canvas"
              style={{ width: "100%", height: CHART_H }}
              onLayout={(e) => {
                if (e.bounds.size.width > 0) chartW.set(e.bounds.size.width);
              }}
              onMouseMove={(e) => hoveredIdx.set(nearest(e.position.x))}
              onMouseLeave={() => hoveredIdx.set(undefined)}
              onPress={(e) => {
                const idx = nearest(e.position.x);
                if (idx !== undefined) pinnedIdx.set(pinnedIdx() === idx ? undefined : idx);
              }}
              draw={(cx, size) => {
                const pts = points();
                const w = size.width;
                const { min, max } = yRange();
                const plotR = w - PAD_R;
                const muted = token("muted-foreground");
                const border = token("border");
                const primary = token("primary");
                const card = token("card");

                cx.clearRect(0, 0, w, size.height);
                cx.font = `${FONT_SIZE.micro - 0.5}px ${SANS}`;

                // Ticks at the tier cutoffs inside the range (each with a tier-color mark), or round ticks.
                const cutoffs = bands()
                  .filter((b) => Number.isFinite(b.min) && b.min > min && b.min < max)
                  .map((b) => ({ v: b.min, color: b.color as string | undefined }));
                // Round ticks fill the range the cutoffs leave empty (e.g. above the top tier).
                const round = niceRatingTicks(min, max)
                  .filter((v) => cutoffs.every((c) => Math.abs(c.v - v) >= (max - min) / 12))
                  .map((v) => ({ v, color: undefined as string | undefined }));
                const ticks = cutoffs.length >= 2 ? [...cutoffs, ...round] : round;
                cx.lineWidth = 1;
                cx.textAlign = "right";
                cx.textBaseline = "middle";
                for (const tick of ticks) {
                  const y = Math.round(yOf(tick.v)) + 0.5;
                  cx.strokeStyle = border;
                  cx.globalAlpha = 0.7;
                  cx.beginPath();
                  cx.moveTo(PAD_L, y);
                  cx.lineTo(plotR, y);
                  cx.stroke();
                  cx.globalAlpha = 1;
                  if (tick.color) {
                    cx.fillStyle = tick.color;
                    cx.fillRect(PAD_L - 4, y - 0.5 - 3, 2, 6);
                  }
                  cx.fillStyle = muted;
                  cx.fillText(String(tick.v), PAD_L - 10, y);
                }

                // Brand fill fading to transparent under the curve, then the brand line.
                const x0 = xOf(pts[0].at, w);
                const x1 = xOf(pts[pts.length - 1].at, w);
                // Theme tokens are not always hex, so fade via globalAlpha + a stop at the card color.
                const fill = cx.createLinearGradient(0, PAD_T, 0, CHART_H - PAD_B);
                fill.addColorStop(0, primary);
                fill.addColorStop(1, card);
                cx.fillStyle = fill;
                cx.globalAlpha = 0.16;
                cx.beginPath();
                cx.moveTo(x0, CHART_H - PAD_B);
                pts.forEach((p) => cx.lineTo(xOf(p.at, w), yOf(p.rating_after)));
                cx.lineTo(x1, CHART_H - PAD_B);
                cx.closePath();
                cx.fill();
                cx.globalAlpha = 1;

                cx.strokeStyle = primary;
                cx.lineWidth = 1.75;
                cx.lineJoin = "round";
                cx.lineCap = "round";
                cx.beginPath();
                pts.forEach((p, i) => {
                  if (i === 0) cx.moveTo(xOf(p.at, w), yOf(p.rating_after));
                  else cx.lineTo(xOf(p.at, w), yOf(p.rating_after));
                });
                cx.stroke();

                // Hairline on inspect; the brand dot sits on the inspected (or last) point.
                const sel = hoveredIdx() ?? pinnedIdx();
                const dotIdx = sel !== undefined && sel < pts.length ? sel : pts.length - 1;
                const dp = pts[dotIdx];
                const dx = xOf(dp.at, w);
                if (sel !== undefined) {
                  cx.strokeStyle = border;
                  cx.lineWidth = 1;
                  cx.beginPath();
                  cx.moveTo(dx, PAD_T);
                  cx.lineTo(dx, CHART_H - PAD_B);
                  cx.stroke();
                }
                cx.fillStyle = primary;
                cx.beginPath();
                cx.arc(dx, yOf(dp.rating_after), sel !== undefined ? 4.5 : 3.5, 0, Math.PI * 2);
                cx.fill();
                cx.strokeStyle = card;
                cx.lineWidth = 1.5;
                cx.stroke();

                // Real-time axis: whole years with automatic thinning; a span inside one year shows first / last month.
                cx.fillStyle = muted;
                cx.textBaseline = "top";
                const first = new Date(pts[0].at * 1000);
                const last = new Date(pts[pts.length - 1].at * 1000);
                const years = pickYearTicks(first.getFullYear(), last.getFullYear(), Math.max(1, plotR - PAD_L));
                if (years.length > 0) {
                  cx.textAlign = "center";
                  for (const y of years) {
                    const x = xOf(new Date(y, 0, 1).getTime() / 1000, w);
                    if (x < PAD_L + 14 || x > plotR - 14) continue;
                    cx.fillText(String(y), x, CHART_H - PAD_B + 6);
                  }
                } else {
                  const ym = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
                  cx.textAlign = "left";
                  cx.fillText(ym(first), PAD_L, CHART_H - PAD_B + 6);
                  cx.textAlign = "right";
                  cx.fillText(ym(last), plotR, CHART_H - PAD_B + 6);
                }
              }}
            />
          </If>
        </View>
      </View>
    </If>
  );
}

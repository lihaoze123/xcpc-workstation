// Rolling 12-month training heatmap (Phase 8F-Refine O-4): Monday-start weeks (rows 一 / 三 / 五
// are the 1st, 3rd and 5th rows), brand-teal 5-step scale whose boundaries adapt to the
// person's own P25 / P50 / P75 over the past year, and a readout row that always shows a day:
// today by default, the hovered or pinned day otherwise (so the row never blinks).

import { Canvas, colorScheme, computed, signal, Text, View } from "nsh";
import { t } from "../i18n";
import { difficultyLabel } from "../logic";
import { SANS, token } from "../theme";
import { isEn } from "./locale";
import { SECTION_HEAD_GAP, SectionTitle } from "./OverviewSection";
import {
  buildRollingHeatmapGrid,
  heatmapLevel,
  heatmapLevelColor,
  heatmapThresholds,
  platformDisplayName,
  type HeatmapCell,
  type HeatmapGridDay,
} from "./types";

import { FONT_SIZE, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
const MONTH_LABELS_ZH = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
const MONTH_LABELS_EN = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
// Row index 0 = Monday: 一 / 三 / 五 sit on the 1st, 3rd and 5th rows.
const WEEKDAY_LABELS_ZH = [
  [0, "一"],
  [2, "三"],
  [4, "五"],
] as const;
const WEEKDAY_LABELS_EN = [
  [0, "M"],
  [2, "W"],
  [4, "F"],
] as const;

const LEFT_LABEL_W = 22;
const RIGHT_PAD = 2;
const TOP_LABEL_H = 18;
const CELL_GAP = 3;

function computeGridGeometry(width: number, weeks: number) {
  const safeWeeks = Math.max(1, weeks);
  const availW = Math.max(200, width - LEFT_LABEL_W - RIGHT_PAD);
  const step = (availW + CELL_GAP) / safeWeeks;
  const cellSize = Math.max(6, Math.min(18, step - CELL_GAP));
  const actualStep = cellSize + CELL_GAP;
  const height = Math.ceil(TOP_LABEL_H + 7 * actualStep - CELL_GAP + 4);
  return { cellSize, step: actualStep, height };
}

export function HeatmapCard(props: { cells: readonly HeatmapCell[]; endDate?: Date }) {
  const hovered = signal<HeatmapGridDay | undefined>(undefined);
  const pinned = signal<HeatmapGridDay | undefined>(undefined);
  const canvasWidth = signal(720);

  const grid = computed(() => buildRollingHeatmapGrid(props.cells, props.endDate));
  const thresholds = computed(() => heatmapThresholds(grid().days));
  const today = () => grid().days[grid().days.length - 1];
  const readoutDay = () => hovered() ?? pinned() ?? today();

  const cellMetrics = computed(() => computeGridGeometry(canvasWidth(), grid().weeks));

  const dayLookup = computed(() => {
    const map = new Map<string, HeatmapGridDay>();
    for (const d of grid().days) map.set(`${d.weekIndex}:${d.dayOfWeek}`, d);
    return map;
  });

  const hitDay = (x: number, y: number): HeatmapGridDay | undefined => {
    const { step } = cellMetrics();
    const gx = x - LEFT_LABEL_W;
    const gy = y - TOP_LABEL_H;
    if (gx < 0 || gy < 0) return undefined;
    const w = Math.floor(gx / step);
    const d = Math.floor(gy / step);
    if (d < 0 || d > 6) return undefined;
    return dayLookup().get(`${w}:${d}`);
  };

  const totalAc = computed(() => grid().days.reduce((acc, d) => acc + d.acCount, 0));
  const activeDays = computed(() => grid().days.filter((d) => d.acCount > 0).length);

  const readout = () => {
    const d = readoutDay();
    if (!d) return "";
    const diff = d.topDifficulty != null ? difficultyLabel(d.topDifficulty) : null;
    if (d.acCount > 0 && diff) {
      const plat = d.topProblemPlatform ? platformDisplayName(d.topProblemPlatform, isEn()) : "";
      const problem = `${plat} ${d.topProblemKey ?? ""}`;
      return t("training.heatmap.dayHardest", { count: d.acCount, problem, difficulty: diff })
        .replace(/\s{2,}/g, " ")
        .trim();
    }
    return t("training.heatmap.dayAc", { count: d.acCount });
  };

  return (
    <View testID="training-heatmap-card" style={{ gap: SECTION_HEAD_GAP }}>
      <SectionTitle
        title={t("training.heatmap.title")}
        summary={t("training.heatmap.yearSummary", { ac: totalAc(), days: activeDays() })}
      />

      <View style={{ gap: SPACE[8] }}>
        <Canvas
          testID="training-heatmap-canvas"
          style={{ width: "100%", height: cellMetrics().height }}
          onLayout={(e) => {
            if (e.bounds.size.width > 0 && Math.abs(e.bounds.size.width - canvasWidth()) > 1) {
              canvasWidth.set(e.bounds.size.width);
            }
          }}
          onMouseMove={(e) => hovered.set(hitDay(e.position.x, e.position.y))}
          onMouseLeave={() => hovered.set(undefined)}
          onPress={(e) => {
            const hit = hitDay(e.position.x, e.position.y);
            if (hit) pinned.set(pinned()?.date === hit.date ? undefined : hit);
          }}
          draw={(cx, size) => {
            const dark = colorScheme() === "dark";
            const en = isEn();
            const g = grid();
            const th = thresholds();
            const sel = hovered() ?? pinned();
            const { cellSize, step } = computeGridGeometry(size.width, g.weeks);
            const mutedText = token("muted-foreground");
            const fg = token("foreground");
            const monthLabels = en ? MONTH_LABELS_EN : MONTH_LABELS_ZH;
            const weekdayLabels = en ? WEEKDAY_LABELS_EN : WEEKDAY_LABELS_ZH;

            cx.clearRect(0, 0, size.width, size.height);
            cx.font = `${FONT_SIZE.micro - 1}px ${SANS}`;
            cx.fillStyle = mutedText;
            cx.textBaseline = "top";
            cx.textAlign = "left";

            let prevX = -999;
            for (const m of g.monthStarts) {
              const mx = LEFT_LABEL_W + m.weekIndex * step;
              if (mx - prevX >= 28 && mx < size.width - 18) {
                cx.fillText(monthLabels[m.month - 1] ?? "", mx, 2);
                prevX = mx;
              }
            }

            cx.textBaseline = "middle";
            for (const [dow, label] of weekdayLabels) {
              cx.fillText(label, 2, TOP_LABEL_H + dow * step + cellSize / 2);
            }

            const radius = Math.min(3, Math.max(1.5, cellSize * 0.22));
            for (const d of g.days) {
              const x = LEFT_LABEL_W + d.weekIndex * step;
              const y = TOP_LABEL_H + d.dayOfWeek * step;
              cx.fillStyle = heatmapLevelColor(heatmapLevel(d.acCount, th), dark);
              cx.beginPath();
              cx.roundRect(x, y, cellSize, cellSize, radius);
              cx.fill();
              if (sel && sel.date === d.date) {
                cx.strokeStyle = fg;
                cx.lineWidth = 1.5;
                cx.beginPath();
                cx.roundRect(x - 0.5, y - 0.5, cellSize + 1, cellSize + 1, radius);
                cx.stroke();
              }
            }
          }}
        />

        {/* Readout (always a day: today by default) + legend 少 → 多 without numbers */}
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[12], height: LINE_HEIGHT.caption }}>
          <View testID="training-heatmap-detail" style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flex: 1, minWidth: 0 }}>
            <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]} class="text-foreground">
              {readoutDay()?.date ?? ""}
            </Text>
            <Text
              testID="training-heatmap-readout"
              style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 1 }]}
              class="text-secondary-foreground"
            >
              {readout()}
            </Text>
          </View>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>
            <Text style={{ fontSize: FONT_SIZE.micro }} class="text-muted-foreground">
              {t("training.heatmap.less")}
            </Text>
            <Each of={[0, 1, 2, 3, 4]} key={(v) => String(v)}>
              {(level) => (
                <View
                  style={{
                    width: 10,
                    height: 10,
                    borderRadius: RADIUS.xs / 2 + 0.5, // token-exempt: heatmap cell corner radius
                    backgroundColor: heatmapLevelColor(level(), colorScheme() === "dark"),
                  }}
                />
              )}
            </Each>
            <Text style={{ fontSize: FONT_SIZE.micro }} class="text-muted-foreground">
              {t("training.heatmap.more")}
            </Text>
          </View>
        </View>
      </View>
    </View>
  );
}

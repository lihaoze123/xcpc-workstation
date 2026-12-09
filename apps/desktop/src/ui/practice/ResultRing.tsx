// 小窗结果区左侧的 32px 结果圆环（Phase 11 v2 §5.6，复用原 VerdictBadge 的造型并缩小）：
// - 未运行 / 无期望输出：灰色轨道环；评测中：主色按 i/N 分段描环（不转圈）；
// - 通过绿 ✓、样例失败红 ✗、编译错误红 `</>`、无法评测红 `!`，结果色环 + 10% 填充；
// - 新结果到达时才播放：跑满的环由主色淡成结果色、填充淡入，然后标记描出；没跑满就用结果色把环描完。
//   不缩放、不弹；「停止」或打开题目时直接停在终态；减少动态效果时同样直接停在终态。
// 动画全是 Canvas 读取的原生动画值（描边 lineDashOffset、颜色插值、globalAlpha），JS 只在状态切换时启动一次。
// 虚线空白段取两倍路径长：只取一倍时，offset 等于路径长会在终点画出一个圆点。

import { Canvas, colorScheme, createAnimatedValue, Easing, effect } from "nsh";
import { activeThemePalette } from "../theme";
import { isReducedMotion, scaledDuration } from "../tokens";

export type VerdictState = "idle" | "running" | "ok" | "bad" | "ce" | "blocked";

export const RING_SIZE = 32;
const STROKE = 2;
const MARK_STROKE = 2.25;
const R = RING_SIZE / 2 - STROKE / 2 - 1.5;
const CIRC = 2 * Math.PI * R;
const C = RING_SIZE / 2;
// Mark geometry, relative to the center.
const CHECK: [number, number][] = [
  [-5.5, 0.5],
  [-1.5, 4.5],
  [6, -4],
];
const CHECK_LEN = Math.hypot(4, 4) + Math.hypot(7.5, 8.5);
const CROSS = 4.5;
const CROSS_LEN = Math.hypot(2 * CROSS, 2 * CROSS);
// Push hidden dash offsets well past the dash boundary + round-cap radius (`MARK_STROKE / 2`)
// into the 2*L gap so `lineCap = "round"` never paints a dot or subpixel cap at the origin.
const DASH_HIDE_PAD = 4;
const ARC_HIDDEN = CIRC + DASH_HIDE_PAD;
const CHECK_HIDDEN = CHECK_LEN + DASH_HIDE_PAD;
const CROSS_HIDDEN = CROSS_LEN + DASH_HIDE_PAD;
const EASE_OUT = Easing.bezier(0.2, 0, 0, 1);

const RESULTS: ReadonlySet<VerdictState> = new Set(["ok", "bad", "ce", "blocked"]);

/**
 * `token` names the result shown (the report or the error object): the arrival animation plays
 * only when a judge ends with a new one, never when 停止 brings the old one back.
 */
export function ResultRing(props: { state: VerdictState; progress: number; token?: unknown; testID?: string }) {
  const arc = createAnimatedValue(ARC_HIDDEN); // dash offset: ARC_HIDDEN (hidden) → 0 (closed)
  const tint = createAnimatedValue(1); // ring color: 0 primary → 1 result color
  const fill = createAnimatedValue(0); // result fill and the instant marks: 0 → 1
  const mark1 = createAnimatedValue(0); // first stroke offset → 0
  const mark2 = createAnimatedValue(0); // second stroke offset → 0
  let prev: VerdictState | undefined;
  let progressShown = 0;
  let tokenBeforeRun: unknown;

  const settle = (state: VerdictState) => {
    const result = RESULTS.has(state);
    arc.set(result ? 0 : ARC_HIDDEN);
    tint.set(1);
    fill.set(result ? 1 : 0);
    mark1.set(0);
    mark2.set(0);
  };

  const arrive = (state: VerdictState) => {
    const full = progressShown >= 1;
    const markHidden = state === "ok" ? CHECK_HIDDEN : CROSS_HIDDEN;
    const drawn = state === "ok" || state === "bad";
    mark1.set(drawn ? markHidden : 0);
    mark2.set(state === "bad" ? CROSS_HIDDEN : 0);
    const marks = () => {
      if (!drawn) return;
      void mark1.timing(0, { duration: scaledDuration(state === "ok" ? 200 : 120), easing: EASE_OUT }).then((r) => {
        if (r.finished && state === "bad") void mark2.timing(0, { duration: scaledDuration(120), easing: EASE_OUT });
      });
    };
    if (full) {
      // The ring is already closed in the primary color: it turns into the result's.
      void tint.timing(1, { duration: scaledDuration(150), easing: EASE_OUT });
      void fill.timing(1, { duration: scaledDuration(150), easing: EASE_OUT }).then((r) => r.finished && marks());
    } else {
      tint.set(1);
      void fill.timing(1, { duration: scaledDuration(240), easing: EASE_OUT });
      void arc.timing(0, { duration: scaledDuration(240), easing: EASE_OUT }).then((r) => r.finished && marks());
    }
  };

  effect(() => {
    const state = props.state;
    const progress = Math.max(0, Math.min(1, props.progress));
    const token = props.token;
    const was = prev;
    prev = state;
    if (state === "running") {
      if (was !== "running") {
        tokenBeforeRun = token;
        progressShown = 0;
        arc.set(ARC_HIDDEN);
        tint.set(0);
        fill.set(0);
        mark1.set(0);
        mark2.set(0);
      }
      if (progress !== progressShown) {
        progressShown = progress;
        const targetOffset = progress <= 0 ? ARC_HIDDEN : CIRC * (1 - progress);
        if (isReducedMotion()) arc.set(targetOffset);
        else void arc.timing(targetOffset, { duration: scaledDuration(150), easing: EASE_OUT });
      }
      return;
    }
    if (was === "running" && RESULTS.has(state) && token !== tokenBeforeRun && !isReducedMotion()) {
      arrive(state);
      return;
    }
    settle(state);
  });

  return (
    <Canvas
      testID={props.testID}
      accessibilityLabel={props.state}
      style={{ width: RING_SIZE, height: RING_SIZE, flexShrink: 0 }}
      draw={(cx) => {
        const palette = colorScheme() === "dark" ? activeThemePalette().dark : activeThemePalette().light;
        const state = props.state;
        const result = RESULTS.has(state);
        const tone = state === "ok" ? palette["chart-2"] : result ? palette.destructive : palette.primary;
        cx.clearRect(0, 0, RING_SIZE, RING_SIZE);
        cx.lineCap = "round";
        cx.lineJoin = "round";
        cx.save();
        cx.translate(C, C);

        // The quiet track, always there so nothing jumps.
        cx.lineWidth = STROKE;
        cx.strokeStyle = palette.border;
        cx.beginPath();
        cx.arc(0, 0, R, 0, 2 * Math.PI);
        cx.stroke();

        if (state === "running" || result) {
          if (result) {
            cx.globalAlpha = fill.mul(0.1);
            cx.fillStyle = tone;
            cx.beginPath();
            cx.arc(0, 0, R, 0, 2 * Math.PI);
            cx.fill();
            cx.globalAlpha = 1;
          }
          // The ring, drawn from the top: progress while judging, then the result.
          cx.save();
          cx.rotate(-Math.PI / 2);
          cx.strokeStyle = tint.interpolate({ inputRange: [0, 1], outputRange: [palette.primary, tone] });
          cx.setLineDash([CIRC, 2 * CIRC]);
          cx.lineDashOffset = arc;
          cx.beginPath();
          cx.arc(0, 0, R, 0, 2 * Math.PI);
          cx.stroke();
          cx.restore();
        }

        if (result) {
          cx.lineWidth = MARK_STROKE;
          cx.strokeStyle = tone;
          cx.fillStyle = tone;
          if (state === "ok") {
            cx.setLineDash([CHECK_LEN, 2 * CHECK_LEN]);
            cx.lineDashOffset = mark1;
            cx.beginPath();
            cx.moveTo(CHECK[0][0], CHECK[0][1]);
            cx.lineTo(CHECK[1][0], CHECK[1][1]);
            cx.lineTo(CHECK[2][0], CHECK[2][1]);
            cx.stroke();
          } else if (state === "bad") {
            cx.setLineDash([CROSS_LEN, 2 * CROSS_LEN]);
            cx.lineDashOffset = mark1;
            cx.beginPath();
            cx.moveTo(-CROSS, -CROSS);
            cx.lineTo(CROSS, CROSS);
            cx.stroke();
            cx.lineDashOffset = mark2;
            cx.beginPath();
            cx.moveTo(CROSS, -CROSS);
            cx.lineTo(-CROSS, CROSS);
            cx.stroke();
          } else {
            // `</>` and `!` appear with the fill instead of being drawn.
            cx.setLineDash([]);
            cx.globalAlpha = fill;
            cx.beginPath();
            if (state === "ce") {
              cx.lineWidth = 1.75;
              cx.moveTo(-3.5, -3.5);
              cx.lineTo(-7, 0);
              cx.lineTo(-3.5, 3.5);
              cx.moveTo(3.5, -3.5);
              cx.lineTo(7, 0);
              cx.lineTo(3.5, 3.5);
              cx.moveTo(1.5, -4.5);
              cx.lineTo(-1.5, 4.5);
              cx.stroke();
            } else {
              cx.moveTo(0, -5.5);
              cx.lineTo(0, 1);
              cx.stroke();
              cx.beginPath();
              cx.arc(0, 4.5, 1.25, 0, 2 * Math.PI);
              cx.fill();
            }
            cx.globalAlpha = 1;
          }
          cx.setLineDash([]);
        }
        cx.restore();
      }}
    />
  );
}

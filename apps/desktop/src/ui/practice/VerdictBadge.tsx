// 小窗的大圆形结果标志 (Phase 11C §4.4, 2026-12-07 对齐)：
// 未评测灰环；评测中主色圆弧旋转（<150ms 不出现）；通过绿环描一圈 + ✓ 描出 + 轻微弹簧放大；
// 未通过红环 + ✗ 两笔；编译错误红环 + `</>`。只分对 / 错两色。
// 动画全部是 Canvas 读取的原生动画值：描边用 lineDashOffset，放大用 scale，旋转用 rotate，
// JS 只在状态切换时启动一次；减少动态效果时直接停在终态。
// 虚线的空白段取两倍路径长：若只取一倍，offset 等于路径长时下一段实线正好从终点开始，
// 零长度线段配合 round 线帽会在终点画出一个圆点。

import { Canvas, cleanup, colorScheme, createAnimatedValue, Easing, effect, signal, untracked } from "nsh";
import { activeThemePalette } from "../theme";
import { isReducedMotion, scaledDuration, SPRING } from "../tokens";

export type VerdictState = "idle" | "running" | "ok" | "bad" | "ce";

const SIZE = 88;
const STROKE = 3;
const R = SIZE / 2 - STROKE - 2;
const CIRC = 2 * Math.PI * R;
const C = SIZE / 2;
// Mark geometry, relative to the center.
const CHECK: [number, number][] = [
  [-14, 1],
  [-4, 11],
  [15, -10],
];
const CHECK_LEN = Math.hypot(10, 10) + Math.hypot(19, 21);
const CROSS = 11;
const CROSS_LEN = Math.hypot(2 * CROSS, 2 * CROSS);
const EASE_OUT = Easing.bezier(0.2, 0, 0, 1);

/** How long a run must take before the spinner shows (design-system §6.5). */
const SPINNER_DELAY_MS = 150;

export function VerdictBadge(props: { state: VerdictState; testID?: string }) {
  const ring = createAnimatedValue(0); // dash offset: CIRC (hidden) → 0 (closed)
  const mark1 = createAnimatedValue(0); // first stroke offset → 0
  const mark2 = createAnimatedValue(0); // second stroke offset → 0
  const scale = createAnimatedValue(1);
  const spin = createAnimatedValue(0);
  /** The state drawn: `running` only after the spinner delay. */
  const shown = signal<VerdictState>(props.state === "running" ? "idle" : props.state);
  let spinnerTimer: ReturnType<typeof setTimeout> | undefined;

  const settle = (state: VerdictState) => {
    const markLen = state === "ok" ? CHECK_LEN : CROSS_LEN;
    if (isReducedMotion() || state === "idle") {
      ring.set(0);
      mark1.set(0);
      mark2.set(0);
      scale.set(1);
      return;
    }
    ring.set(CIRC);
    mark1.set(markLen);
    mark2.set(state === "bad" ? CROSS_LEN : 0);
    scale.set(0.94);
    void ring.timing(0, { duration: scaledDuration(320), easing: EASE_OUT }).then(({ finished }) => {
      if (!finished) return;
      void mark1.timing(0, { duration: scaledDuration(state === "ok" ? 260 : 160), easing: EASE_OUT }).then((r) => {
        if (r.finished && state === "bad") void mark2.timing(0, { duration: scaledDuration(160), easing: EASE_OUT });
      });
      void scale.spring(1, SPRING.standard);
    });
  };

  effect(() => {
    const next = props.state;
    clearTimeout(spinnerTimer);
    if (next === "running") {
      spinnerTimer = setTimeout(() => {
        shown.set("running");
        spin.set(0);
        if (!isReducedMotion()) {
          void spin.keyframes([0, 2 * Math.PI], { duration: 900, easing: Easing.linear, iterations: "infinite" });
        }
      }, SPINNER_DELAY_MS);
      return;
    }
    void spin.stop();
    if (untracked(shown) === next && next === "idle") return;
    shown.set(next);
    settle(next);
  });
  cleanup(() => clearTimeout(spinnerTimer));

  return (
    <Canvas
      testID={props.testID}
      accessibilityLabel={shown()}
      style={{ width: SIZE, height: SIZE, flexShrink: 0 }}
      draw={(cx) => {
        const palette = colorScheme() === "dark" ? activeThemePalette().dark : activeThemePalette().light;
        const state = shown();
        const tone = state === "ok" ? palette["chart-2"] : state === "bad" || state === "ce" ? palette.destructive : undefined;
        cx.clearRect(0, 0, SIZE, SIZE);
        cx.lineCap = "round";
        cx.lineJoin = "round";
        cx.save();
        cx.translate(C, C);
        cx.scale(scale, scale);

        // The quiet track, always there so nothing jumps.
        cx.lineWidth = STROKE;
        cx.strokeStyle = palette.border;
        cx.beginPath();
        cx.arc(0, 0, R, 0, 2 * Math.PI);
        cx.stroke();

        if (state === "running") {
          cx.save();
          cx.rotate(spin);
          cx.strokeStyle = palette.primary;
          cx.beginPath();
          cx.arc(0, 0, R, -Math.PI / 2, -Math.PI / 2 + Math.PI * 0.6);
          cx.stroke();
          cx.restore();
        }

        if (tone) {
          // Soft fill, then the ring drawing itself closed from the top.
          cx.globalAlpha = 0.1;
          cx.fillStyle = tone;
          cx.beginPath();
          cx.arc(0, 0, R, 0, 2 * Math.PI);
          cx.fill();
          cx.globalAlpha = 1;
          cx.save();
          cx.rotate(-Math.PI / 2);
          cx.strokeStyle = tone;
          cx.setLineDash([CIRC, 2 * CIRC]);
          cx.lineDashOffset = ring;
          cx.beginPath();
          cx.arc(0, 0, R, 0, 2 * Math.PI);
          cx.stroke();
          cx.restore();

          cx.lineWidth = 4;
          cx.strokeStyle = tone;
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
            // `</>`: two chevrons and a slash, drawn at once with the ring.
            cx.setLineDash([]);
            cx.lineWidth = 3;
            cx.beginPath();
            cx.moveTo(-9, -8);
            cx.lineTo(-17, 0);
            cx.lineTo(-9, 8);
            cx.moveTo(9, -8);
            cx.lineTo(17, 0);
            cx.lineTo(9, 8);
            cx.moveTo(4, -11);
            cx.lineTo(-4, 11);
            cx.stroke();
          }
          cx.setLineDash([]);
        }
        cx.restore();
      }}
    />
  );
}

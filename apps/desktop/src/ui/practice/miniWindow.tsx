// 做题小窗（Phase 11C §4.4；质感按 Phase 11 v2 §5 收敛）：唯一的做题界面，约 360pt 宽，贴在外部编辑器旁。
// 沿用主窗口「外壳 + 内嵌面板」：
// - 外壳（--bg-canvas）：标题栏（题号弱色、题名半粗、时空限制 `1 s  512 MB` 可原位编辑、图钉置顶）；
//   同场多题时标题栏下一行题号条（字母 + ○ / ✗ / ✓，Ctrl+Tab 切题）；底栏（状态、停表、「复制」、笔记、
//   在编辑器中打开、更多），底栏没有上边线。
// - 内嵌面板（--bg-surface，圆角 12）：固定高度两行的结果区（左侧 32px 结果圆环，评测中按进度描环，§5.6；
//   主结论主文本色 + 摘要；运行中按钮变「停止」）；编译错误区；样例列表。面板内只用 1px 横线分隔。
// 同一时间只有一个小窗；从列表点另一题时内容切换。快捷键 Ctrl+Enter 评测、Ctrl+Shift+C 复制。
// 胶囊态（标题栏「收起」，与图钉各自记忆、互不联动）：总高 96pt，标题栏只留题号题名，下面一行内嵌面板
// 「结果圆环 + 单行结论 │ 评测 │ 复制」；时限、题号条、样例与底栏收起，停表照常在后台计时。
// 自动评测无论结果如何都不弹开；点结论区或「展开」才展开。切换时窗口左上角不动，展开超出屏幕底边时才上移。

import { computed, effect, keymap, openUrl, Scroll, signal, Storage, Text, untracked, View, type Bounds, type ViewRef } from "nsh";
import { Input, Popover } from "nsh/base";
import { displays, isAvailable as desktopAvailable, Menu as DesktopMenu, Window, type WindowRef } from "nsh/desktop";
import { t } from "../i18n";
import { DIFFICULTY_LEVELS, difficultyLabel } from "../logic";
import { Icon } from "../Icon";
import { Btn, Chevron, createTransientFlag, DelayedSpinner, FOCUS_RING, IconBtn, keyLabel, Segmented, tip, TruncText } from "../kit";
import { isSafeExternalUrl } from "../info/infoLogic";
import { AppMenu, type MenuEntry } from "../Menu";
import { Modal } from "../Modal";
import { noteCount } from "../notes/notesBridge";
import { goSettings, notesEnabled, preview } from "../store";
import { panelShadow, popoverShadow } from "../theme";
import { MONO } from "../theme";
import { TITLE_BAR, TitleBar, useWindowTitle } from "../TitleBar";
import { animateLayoutStandard, colorTransition, CONTROL, FONT_WEIGHT, inner, RADIUS, SPACE, TYPE } from "../tokens";
import { isEn } from "../training/locale";
import { problemIdentity } from "../training/problemIdentity";
import type { PracticeStatus } from "../training/types";
import {
  activateBench,
  benchAutoRun,
  benchBundlePreview,
  benchBundlePreviewError,
  benchBundlePreviewLoading,
  benchBundlePreviewOpen,
  benchBusy,
  benchError,
  benchContext,
  benchCopying,
  benchDetail,
  benchKey,
  benchNote,
  benchProgress,
  benchReport,
  benchDifficulty,
  benchStatus,
  benchStatuses,
  benchStressMaxIter,
  benchStressReport,
  benchStressSaved,
  benchStressSetupOpen,
  clearCompileOverrides,
  closeBundledPreview,
  copyBundled,
  copyBundledPreview,
  dismissStressResult,
  formatStopwatch,
  initStressFiles,
  isToolchainError,
  openBenchNotes,
  openBundledPreview,
  openInEditor,
  pauseStopwatch,
  resetStopwatch,
  runBench,
  runStress,
  saveStressSample,
  setBenchDifficulty,
  setBenchStatus,
  setChecker,
  setCompileOverrides,
  setLimits,
  startStopwatch,
  stopBench,
  stopwatchRunning,
  stopwatchSeconds,
  suspendBench,
  verdictTone,
  type BenchSibling,
  type PracticeStressReport,
  type RunReport,
} from "./benchStore";
import { BlockLabel, CodeLines, firstDiffLine, formatMemoryMb, sampleLabel, SampleList, splitLines, verdictShort } from "./SampleList";
import { ResultRing, type VerdictState } from "./ResultRing";

export const BENCH_MINI_WINDOW_ID = "practice-mini";
const WIDTH = 360;
const PIN_KEY = "practice.mini.pinned";
const COMPACT_KEY = "practice.mini.compact";
const EXPANDED_H_KEY = "practice.mini.expandedHeight";
/** The expanded window's least height. */
const MIN_EXPANDED_H = 420;
const MIN_W = 320;
/** No width limit while the height is locked in the capsule. */
const MAX_W = 100000;
export const STANDARD_CHECKERS = ["wcmp", "ncmp", "fcmp", "lcmp", "rcmp4", "rcmp6", "rcmp9", "yesno", "nyesno"] as const;

export function isStandardChecker(checker: string | undefined): boolean {
  return Boolean(checker && (STANDARD_CHECKERS as readonly string[]).includes(checker));
}
/** The result area's fixed height (M3): two lines, never shifting. */
const RESULT_H = 56;
/** The bottom bar's fixed height. */
const BAR_H = CONTROL.lg + SPACE[12];
/** 评测 / 停止 keep one width. */
const RUN_W = 76;
/** The inset panel's gap to the shell. */
const INSET = SPACE[8];
/** The capsule's one row, as tall as the bottom bar. */
const CAPSULE_ROW_H = BAR_H;
/** The capsule window's height: title bar, the row and the inset under it. */
export const COMPACT_H = TITLE_BAR + CAPSULE_ROW_H + INSET;

/** Whether the window floats above other windows (remembered). */
export const benchMiniPinned = signal(false);
try {
  void Storage.getItem(PIN_KEY)
    .then((v) => benchMiniPinned.set(v === "1"))
    .catch(() => {});
} catch {
  // Storage unavailable.
}
/** Whether the window is collapsed to the capsule (remembered, independent of the pin). */
export const benchMiniCompact = signal(false);
/** The expanded height to come back to (remembered). */
let expandedHeight: number | undefined;
try {
  void Storage.getItem(COMPACT_KEY)
    .then((v) => benchMiniCompact.set(v === "1"))
    .catch(() => {});
  void Storage.getItem(EXPANDED_H_KEY)
    .then((v) => {
      const n = Number(v);
      if (Number.isFinite(n) && n >= MIN_EXPANDED_H) expandedHeight = n;
    })
    .catch(() => {});
} catch {
  // Storage unavailable.
}
let miniRef: WindowRef | null = null;

function remember(key: string, value: string) {
  try {
    void Storage.setItem(key, value).catch(() => {});
  } catch {
    // Storage unavailable.
  }
}

/**
 * The usable area of the window's display: the one the platform reports, else the display that
 * holds `at` (some window managers report none), else the primary one.
 */
function visibleBoundsAt(display: { visibleBounds: Bounds } | null, at: { x: number; y: number }): Bounds | undefined {
  if (display) return display.visibleBounds;
  const all = displays();
  const inside = (b: Bounds) => at.x >= b.origin.x && at.x < b.origin.x + b.size.width && at.y >= b.origin.y && at.y < b.origin.y + b.size.height;
  return (all.find((d) => inside(d.bounds)) ?? all.find((d) => d.primary) ?? all[0])?.visibleBounds;
}

/**
 * Resizes the window for the capsule or the full layout. The top left corner stays; expanding
 * moves the window up only as far as it takes to stay on its display.
 */
function fitWindow(ref: WindowRef, compact: boolean) {
  const st = ref.state();
  // `setBounds` sizes the outer frame; the size limits are content sizes.
  const frameExtra = st ? Math.max(0, st.bounds.size.height - st.contentBounds.size.height) : 0;
  if (compact) {
    const h = st?.contentBounds.size.height ?? 0;
    if (h >= MIN_EXPANDED_H) {
      expandedHeight = Math.round(h);
      remember(EXPANDED_H_KEY, String(expandedHeight));
    }
    ref.set({ minSize: { width: MIN_W, height: COMPACT_H }, maxSize: { width: MAX_W, height: COMPACT_H } });
    ref.setBounds({ size: { height: COMPACT_H + frameExtra }, animated: true });
    return;
  }
  const want = Math.max(MIN_EXPANDED_H, expandedHeight ?? firstPlacement().height);
  const outer = want + frameExtra;
  let origin: { y: number } | undefined;
  const vis = st ? visibleBoundsAt(st.display, st.bounds.origin) : undefined;
  if (st && vis) {
    const bottom = vis.origin.y + vis.size.height;
    if (st.bounds.origin.y + outer > bottom) origin = { y: Math.max(vis.origin.y, bottom - outer) };
  }
  ref.set({ maxSize: null });
  ref.setBounds({ origin, size: { height: outer }, animated: true });
  ref.set({ minSize: { width: MIN_W, height: MIN_EXPANDED_H } });
}

/** Collapses the window to the capsule or expands it again. */
export function setCompact(next: boolean) {
  if (untracked(benchMiniCompact) === next) return;
  benchMiniCompact.set(next);
  remember(COMPACT_KEY, next ? "1" : "0");
  try {
    const ref = Window.get(BENCH_MINI_WINDOW_ID) ?? miniRef;
    if (ref) fitWindow(ref, next);
  } catch {
    // Headless.
  }
}

function setPinned(next: boolean) {
  benchMiniPinned.set(next);
  try {
    void Storage.setItem(PIN_KEY, next ? "1" : "0").catch(() => {});
  } catch {
    // Storage unavailable.
  }
  try {
    (Window.get(BENCH_MINI_WINDOW_ID) ?? miniRef)?.set({ level: next ? "floating" : "normal" });
  } catch {
    // Headless.
  }
}

/** The result ring's state from the latest run or stress test (§5.6 R3). */
export function verdictState(state: { busy: boolean; runError: boolean; report?: RunReport; stressReport?: PracticeStressReport }): VerdictState {
  if (state.busy) return "running";
  if (state.runError) return "blocked";
  const sr = state.stressReport;
  if (sr) {
    if (sr.compile_error) return "ce";
    return sr.found_counterexample ? "bad" : "ok";
  }
  const r = state.report;
  if (!r) return "idle";
  if (r.compile_error) return "ce";
  if (r.ok) {
    if (r.total_cases === 0) return "ok";
    return r.verdict === "NO_EXPECTED" ? "idle" : "ok";
  }
  return "bad";
}

/** The state of the latest run. */
export const benchVerdict = computed<VerdictState>(() =>
  verdictState({
    busy: benchBusy() !== undefined,
    runError: Boolean(benchError()?.run),
    report: benchReport(),
    stressReport: benchStressReport(),
  }),
);

/** The result area's main conclusion (M3 / M7), in primary text: the ring carries the color (§5.6 R5). */
export function headline(state: {
  busy: boolean;
  busyMode?: "run" | "asan" | "stress";
  done: number;
  total: number;
  runError: boolean;
  report?: RunReport;
  stressReport?: PracticeStressReport;
}): string {
  if (state.busy) {
    if (state.busyMode === "stress") {
      return state.total > 0 ? t("bench.stress.runningProgress", { done: Math.min(state.done, state.total), total: state.total }) : t("bench.stress.running");
    }
    return state.total > 0 ? t("bench.judgingProgress", { done: Math.min(state.done, state.total), total: state.total }) : t("bench.running");
  }
  if (state.runError) return t("bench.cannotJudge");
  const sr = state.stressReport;
  if (sr) {
    if (sr.compile_error) return t("bench.compileError");
    if (sr.found_counterexample && sr.counterexample) return t("bench.stress.foundSeed", { seed: sr.counterexample.seed });
    if (sr.timed_out) return t("bench.stress.timedOut", { count: sr.iterations_run });
    return t("bench.stress.passed", { count: sr.iterations_run });
  }
  const r = state.report;
  if (!r) return state.total === 0 ? t("bench.noSamples") : t("bench.notRun");
  if (r.compile_error) return t("bench.compileError");
  if (r.ok) {
    if (r.total_cases === 0) return t("bench.compiledOk");
    return r.verdict === "NO_EXPECTED" ? t("bench.ranDone") : t("bench.allPassed");
  }
  return t("bench.passed", { passed: r.passed_cases, total: r.total_cases });
}

/**
 * The capsule's one line: the conclusion, then a muted detail (`error` when it is a reason that
 * could not be done). A failed sample is named straight away (`样例 2 答案错误`).
 */
export function capsuleLine(state: {
  busy: boolean;
  busyMode?: "run" | "asan" | "stress";
  done: number;
  total: number;
  runError: boolean;
  errorText?: string;
  report?: RunReport;
  stressReport?: PracticeStressReport;
}): {
  main: string;
  sub?: string;
  error?: boolean;
} {
  const main = headline(state);
  if (state.busy) return { main };
  if (state.errorText) return { main, sub: state.errorText, error: true };
  const sr = state.stressReport;
  if (sr) {
    if (sr.compile_error) return { main, sub: firstCompileError(sr.compile_error.stderr || sr.compile_error.message || "") || undefined };
    if (sr.found_counterexample && sr.counterexample) return { main, sub: verdictShort(sr.counterexample.verdict) || undefined };
    return { main, sub: `${sr.elapsed_ms}ms` };
  }
  const r = state.report;
  if (!r) return state.total > 0 ? { main, sub: t("bench.sampleCount", { count: state.total }) } : { main };
  if (r.compile_error) return { main, sub: firstCompileError(r.compile_error.stderr || r.compile_stderr || r.compile_error.message || "") || undefined };
  if (r.ok) {
    if (r.total_cases === 0) return { main, sub: t("bench.compileOnlySummary") };
    return { main, sub: r.verdict === "NO_EXPECTED" ? undefined : t("bench.slowest", { time: `${r.max_cpu_time_ms}ms` }) };
  }
  return { main: summaryParts(r, state.total, false)[0] || main };
}

/** A short phrase for why the last action failed (the full reason goes in a tooltip). */
export function shortError(e: { text: string; code?: string } | undefined): string {
  if (!e) return "";
  if (isToolchainError(e.code)) return t("bench.noCompilerShort");
  const cut = e.text.indexOf("。");
  return (cut > 0 ? e.text.slice(0, cut) : e.text).replace(/\s*[（(][^）)]*[）)]/g, "");
}

/** The first compiler error as `第 12 行  expected ';'` (M7); the first line of the output otherwise. */
export function firstCompileError(stderr: string): string {
  const lines = stderr.split("\n");
  for (const line of lines) {
    const m = /:(\d+):(?:\d+:)?\s*(?:fatal )?error:\s*(.*)$/.exec(line);
    if (m) return `${t("bench.ceLine", { line: m[1] })}  ${m[2].trim()}`;
  }
  return lines.find((l) => l.trim())?.trim() ?? "";
}

/** The result area's summary parts, shown with space between them (M3). */
export function summaryParts(report: RunReport | undefined, sampleCount: number, busy: boolean, stressReport?: PracticeStressReport): string[] {
  if (busy) return sampleCount > 0 ? [t("bench.sampleCount", { count: sampleCount })] : [];
  if (stressReport) {
    if (stressReport.compile_error) {
      return [firstCompileError(stressReport.compile_error.stderr || stressReport.compile_error.message || "")];
    }
    if (stressReport.found_counterexample && stressReport.counterexample) {
      const ce = stressReport.counterexample;
      const v = verdictShort(ce.verdict);
      return [v, `${ce.cpu_time_ms}ms`].filter(Boolean);
    }
    return [`${stressReport.elapsed_ms}ms`];
  }
  if (!report) {
    if (sampleCount === 0) return [];
    return [t("bench.sampleCount", { count: sampleCount }), t("bench.idleRunHint", { keys: keyLabel("mod+enter") })];
  }
  if (report.compile_error) return [firstCompileError(report.compile_error.stderr || report.compile_stderr || report.compile_error.message || "")];
  if (report.ok) {
    if (report.total_cases === 0) return [t("bench.compileOnlySummary")];
    const mem = formatMemoryMb(report.max_memory_kib);
    return [t("bench.slowest", { time: `${report.max_cpu_time_ms}ms` }), ...(mem ? [t("bench.peak", { mem })] : [])];
  }
  const fail = report.cases.find((c) => verdictTone(c.verdict) === "bad" || verdictTone(c.verdict) === "warn");
  return fail ? [`${t("bench.sampleLabel", { n: sampleLabel(fail.name) })} ${verdictShort(fail.verdict)}`] : [];
}

/** Stopwatch: running is primary text with ⏸; paused is muted with ▷; reset lives in the context menu. */
function StopwatchPill() {
  return (
    <View
      testID="bench-stopwatch"
      onPress={() => (stopwatchRunning() ? pauseStopwatch() : startStopwatch())}
      onContextMenu={(e) =>
        void DesktopMenu.popup([{ label: t("bench.stopwatchReset"), disabled: stopwatchRunning() || stopwatchSeconds() === 0, onSelect: resetStopwatch }], {
          x: e.pagePosition.x,
          y: e.pagePosition.y,
        })
      }
      tooltip={tip(stopwatchRunning() ? t("bench.stopwatchPause") : t("bench.stopwatchStart"))}
      class={`hover:bg-muted ${FOCUS_RING}`}
      style={{ height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0, ...colorTransition() }}
    >
      <Icon name={stopwatchRunning() ? "pause" : "play"} size="sm" tone={stopwatchRunning() ? "foreground" : "muted-foreground"} />
      <Text testID="bench-stopwatch-time" style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], minWidth: 36, numberOfLines: 1 }} class={stopwatchRunning() ? "text-foreground" : "text-muted-foreground"}>
        {formatStopwatch(stopwatchSeconds())}
      </Text>
    </View>
  );
}

/** Unified problem identity for the mini window title bar (D2). */
function metaIdentity() {
  const m = benchDetail()?.meta;
  if (!m) return undefined;
  const rawId = m.problem_key.includes(":") ? m.problem_key.slice(m.problem_key.indexOf(":") + 1) : m.problem_key;
  if (m.platform === "vp") {
    const code = t("bench.sourceVp", { id: rawId });
    const title = (m.title ?? "").trim();
    return {
      code,
      title,
      isManual: false,
      slug: rawId,
      display: [code, title].filter(Boolean).join(" "),
    };
  }
  return problemIdentity({
    platform: m.platform,
    problemKey: m.problem_key,
    title: m.title,
    slug: rawId,
    isEn: isEn(),
  });
}

/** `1 s  512 MB` (M6). */
export function formatLimits(timeLimitMs: number, memoryLimitMb: number): string {
  const time = timeLimitMs % 1000 === 0 ? `${timeLimitMs / 1000} s` : `${timeLimitMs} ms`;
  return `${time}  ${memoryLimitMb} MB`;
}

function limitsLabel(): string {
  const m = benchDetail()?.meta;
  if (!m) return "";
  return formatLimits(m.time_limit_ms ?? 0, m.memory_limit_mb ?? 0);
}

/** The title bar's one line (M6 / D2 / V2): problem ID secondary mono, title primary and semibold, limits secondary. */
function TitleLine() {
  const id = () => metaIdentity();
  const src = () => id()?.code ?? "";
  const titleText = () => {
    const cur = id();
    if (!cur) return t("bench.miniTitle");
    return cur.title || (!cur.code ? t("bench.miniTitle") : "");
  };
  return (
    <View testID="bench-meta" style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 1, minWidth: 0 }}>
      <If when={src()}>
        <Text testID="bench-code" style={{ ...TYPE.body, fontFamily: MONO, flexShrink: 0, numberOfLines: 1 }} class="text-secondary-foreground">
          {src()}
        </Text>
      </If>
      <If when={titleText()}>
        <TruncText
          testID="bench-title"
          tooltip={id()?.isManual && id()?.slug && id()?.slug !== titleText() ? tip(id()!.slug) : undefined}
          style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
          class="text-foreground"
        >
          {titleText()}
        </TruncText>
      </If>
      <If when={benchDetail() && !benchMiniCompact()}>
        <LimitsEditor />
      </If>
    </View>
  );
}

/** 「2s 256MB」: pressing it edits the limits in a small popover (Enter saves). */
function LimitsEditor() {
  const open = signal(false);
  const tl = signal("");
  const ml = signal("");
  const invalid = signal(false);
  const reset = () => {
    const m = benchDetail()?.meta;
    tl.set(String((m?.time_limit_ms ?? 2000) / 1000));
    ml.set(String(m?.memory_limit_mb ?? 256));
    invalid.set(false);
  };
  const save = () => {
    const secs = Number(tl());
    const mb = Number(ml());
    if (!(secs > 0 && secs <= 60) || !Number.isInteger(mb) || mb < 1 || mb > 8192) {
      invalid.set(true);
      return;
    }
    if (setLimits(Math.round(secs * 1000), mb)) open.set(false);
  };
  const field = (id: string, value: () => string, set: (v: string) => void, unit: string) => (
    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
      <Input
        testID={id}
        value={value()}
        onChange={(e) => {
          set(e.value);
          invalid.set(false);
        }}
        onSubmit={save}
        class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
        style={{ height: CONTROL.md, width: 72, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], ...TYPE.caption, fontVariant: ["tabular-nums"] }}
      />
      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-secondary-foreground">
        {unit}
      </Text>
    </View>
  );
  return (
    <Popover
      open={open()}
      onOpenChange={(e) => {
        if (e.open) reset();
        open.set(e.open);
      }}
      placement="bottom"
      align="start"
      offset={6}
      popupClass="bg-popover border border-border"
      popupStyle={{ padding: SPACE[12], gap: SPACE[8], borderRadius: RADIUS.md, boxShadow: popoverShadow() }}
      trigger={
        <View testID="bench-limits-trigger" tooltip={tip(t("bench.editLimits"))} class={`hover:bg-muted ${FOCUS_RING}`} style={{ height: CONTROL.sm, paddingHorizontal: SPACE[4], borderRadius: RADIUS.xs, justifyContent: "center", flexShrink: 0, ...colorTransition() }}>
          <Text testID="bench-limits" style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-secondary-foreground">
            {limitsLabel()}
          </Text>
        </View>
      }
    >
      <View style={{ gap: SPACE[8] }}>
        {field("bench-limit-time", tl, (v) => tl.set(v), "s")}
        {field("bench-limit-memory", ml, (v) => ml.set(v), "MB")}
        <If when={invalid()}>
          <Text testID="bench-limits-invalid" style={{ ...TYPE.caption }} class="text-destructive">
            {t("bench.limitsInvalid")}
          </Text>
        </If>
      </View>
    </Popover>
  );
}

/** Opens a sibling problem in place, keeping whether the contest is being upsolved. */
function switchTo(sib: BenchSibling) {
  if (sib.dir === benchDetail()?.dir) return;
  activateBench(sib.dir, { upsolve: benchContext().upsolve });
}

/** `Ctrl+Tab` / `Ctrl+Shift+Tab`: the next or previous problem of the contest, wrapping. */
function stepProblem(delta: number) {
  const d = benchDetail();
  const list = d?.siblings ?? [];
  if (list.length < 2) return;
  const at = list.findIndex((s) => s.dir === d?.dir);
  switchTo(list[(at + delta + list.length) % list.length]);
}

/** The contest's problems between the title bar and the panel (M6); only for contests. */
function ProblemStrip() {
  const mark = (sib: BenchSibling): "ok" | "attempted" | undefined => {
    const s = benchStatuses().get(sib.log_key.toLowerCase());
    return s === "ac" ? "ok" : s === "attempted" ? "attempted" : undefined;
  };
  return (
    <Scroll horizontal testID="bench-problems" style={{ flexShrink: 0 }} contentStyle={{ flexDirection: "row", alignItems: "center", gap: SPACE[2], paddingHorizontal: INSET, paddingBottom: SPACE[6] }}>
      <Each of={benchDetail()?.siblings ?? []} key={(s) => s.dir}>
        {(sib) => {
          const current = () => sib().dir === benchDetail()?.dir;
          const m = () => mark(sib());
          return (
            <View
              testID={`bench-problem-${sib().index}`}
              onPress={() => switchTo(sib())}
              tooltip={tip(sib().title)}
              class={`${current() ? "bg-accent" : "hover:bg-muted"} ${FOCUS_RING}`}
              style={{ height: CONTROL.md, minWidth: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", justifyContent: "center", gap: SPACE[4], flexShrink: 0, ...colorTransition() }}
            >
              <Text
                style={{ ...TYPE.caption, fontWeight: current() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular, numberOfLines: 1 }}
                class={current() ? "text-foreground" : "text-secondary-foreground"}
              >
                {sib().index}
              </Text>
              <If when={m()}>
                <View testID={`bench-problem-${sib().index}-${m()}`} style={{ opacity: m() === "ok" ? 0.7 : 1 }}>
                  <Icon name={m() === "ok" ? "check" : "circleDashed"} size="sm" tone={m() === "ok" ? "chart-2" : "secondary-foreground"} />
                </View>
              </If>
            </View>
          );
        }}
      </Each>
    </Scroll>
  );
}

/** 评测, or 停止 while judging; one width either way. Blocked only on toolchain error or an active run. */
function RunButton() {
  const running = () => benchBusy() !== undefined;
  const noSamples = () => (benchDetail()?.samples.length ?? 0) === 0;
  const blocked = () => !running() && isToolchainError(benchError()?.code);
  return (
    <If
      when={running()}
      else={
        <Btn
          testID="bench-run"
          variant="primary"
          icon="play"
          label={t("bench.run")}
          disabled={blocked()}
          onPress={() => void runBench(false)}
          tooltip={
            blocked()
              ? tip(benchError()?.text ?? "")
              : tip(noSamples() ? t("bench.compileOnlyRun") : t("bench.run"), "mod+enter")
          }
          style={{ width: RUN_W }}
        />
      }
    >
      <Btn testID="bench-stop" variant="outline" icon="square" label={t("bench.stop")} onPress={stopBench} style={{ width: RUN_W }} />
    </If>
  );
}

/** Why the last action failed, in the summary line; compiler trouble links to the toolchain settings. */
function ErrorSummary() {
  const e = () => benchError();
  /** A short phrase that fits beside the link (the first sentence without its parenthetical otherwise); the full reason is in the tooltip. */
  const short = () => shortError(e());
  const toSettings = () => {
    goSettings("toolchain");
    try {
      Window.get("main")?.focus();
    } catch {
      // Headless.
    }
  };
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], minWidth: 0 }}>
      <TruncText testID="bench-error" label={e()?.text ?? ""} style={{ ...TYPE.caption, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-destructive">
        {short()}
      </TruncText>
      <If when={isToolchainError(e()?.code)}>
        <View testID="bench-error-settings" onPress={toSettings} class={`group ${FOCUS_RING}`} style={{ borderRadius: RADIUS.xs, flexShrink: 0 }}>
          <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-secondary-foreground group-hover:text-foreground transition-colors">
            {t("bench.openToolchain")}
          </Text>
        </View>
      </If>
    </View>
  );
}

/** The fixed-height result area at the top of the panel (M3). */
function ResultArea() {
  const mode = () => benchBusy();
  const busy = () => mode() !== undefined;
  const sampleTotal = () => benchDetail()?.samples.length ?? 0;
  const total = () => (mode() === "stress" ? benchStressMaxIter() : sampleTotal());
  const head = () =>
    headline({
      busy: busy(),
      busyMode: mode(),
      done: benchProgress(),
      total: total(),
      runError: Boolean(benchError()?.run),
      report: benchReport(),
      stressReport: benchStressReport(),
    });
  const parts = () => summaryParts(benchReport(), mode() === "stress" ? 0 : sampleTotal(), busy(), benchStressReport());
  const progress = () => (total() > 0 ? Math.min(1, benchProgress() / total()) : 0);
  /** What the ring shows: a new one of these after a judge plays the arrival. */
  const token = () => (benchError()?.run ? benchError() : (benchStressReport() ?? benchReport()));
  return (
    <View
      testID="bench-result"
      class="border-b border-border"
      style={{ height: RESULT_H, flexShrink: 0, paddingHorizontal: SPACE[12], flexDirection: "row", alignItems: "center", gap: SPACE[12] }}
    >
      <ResultRing testID="bench-verdict" state={benchVerdict()} progress={progress()} token={token()} />
      <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
        <Text testID="bench-verdict-line" style={{ ...TYPE.title, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
          {head()}
        </Text>
        <View style={{ height: TYPE.caption.lineHeight, justifyContent: "center", minWidth: 0 }}>
          <If
            when={benchError() && !busy()}
            else={
              <If
                when={benchNote() && !busy()}
                else={
                  <View testID="bench-summary" style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12], minWidth: 0 }}>
                    <Each of={parts()} key={(x) => x}>
                      {(x) => (
                        <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
                          {x()}
                        </Text>
                      )}
                    </Each>
                  </View>
                }
              >
                <Text testID="bench-note" style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
                  {benchNote() ?? ""}
                </Text>
              </If>
            }
          >
            <ErrorSummary />
          </If>
        </View>
      </View>
      <RunButton />
    </View>
  );
}

/** Strips the problem directory prefix from compiler diagnostics so `main.cpp:6:18` stays readable (B23). */
export function relativizeCompilePaths(stderr: string, problemDir: string | undefined): string {
  if (!stderr || !problemDir) return stderr;
  const trimmed = problemDir.replace(/[\\/]+$/, "");
  if (!trimmed) return stderr;
  const escaped = trimmed.replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace(/[\\/]/g, "[\\\\/]");
  return stderr.replace(new RegExp(`${escaped}[\\\\/]`, "g"), "");
}

/** Counts compiler warning diagnostics in stderr, falling back to non-empty line count. */
export function countCompileWarnings(stderr: string): number {
  const lines = splitLines(stderr);
  if (lines.length === 0) return 0;
  const diagCount = lines.filter((line) => /:\d+:(?:\d+:)?\s*warning:/i.test(line)).length;
  return diagCount > 0 ? diagCount : lines.length;
}

/** Compact collapsible compiler warnings under the result area on passing builds. */
function CompileWarningsArea(props: { onBeforeLayoutChange?: () => void }) {
  const open = signal(false);
  const rawText = () => benchReport()?.compile_stderr ?? "";
  const displayText = () => relativizeCompilePaths(rawText(), benchDetail()?.dir);
  const warningCount = () => countCompileWarnings(rawText());
  return (
    <View testID="bench-compile-warnings" class="border-b border-border" style={{ paddingHorizontal: SPACE[12], paddingVertical: SPACE[8], gap: SPACE[6] }}>
      <View
        testID="bench-compile-warnings-toggle"
        onPress={() => {
          props.onBeforeLayoutChange?.();
          open.set(!open());
        }}
        class={`hover:bg-muted ${FOCUS_RING}`}
        style={{ height: CONTROL.sm, alignSelf: "flex-start", paddingHorizontal: SPACE[4], marginLeft: -SPACE[4], borderRadius: RADIUS.xs, flexDirection: "row", alignItems: "center", gap: SPACE[4], ...colorTransition() }}
      >
        <Icon name={open() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
        <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-secondary-foreground">
          {t("bench.compileWarningsCount", { count: warningCount() })}
        </Text>
      </View>
      <If when={open()}>
        <View testID="bench-compile-warnings-body" class="group bg-muted" style={{ borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], paddingBottom: SPACE[6] }}>
          <BlockLabel label={t("bench.compileWarnings")} text={rawText()} testID="bench-compile-warnings" />
          <CodeLines lines={splitLines(displayText())} testID="bench-compile-warnings-text" onBeforeLayoutChange={props.onBeforeLayoutChange} />
        </View>
      </If>
    </View>
  );
}

/** The compiler's output under the result area (M7): gone as soon as the next judge starts. */
function CompileErrorArea(props: { onBeforeLayoutChange?: () => void }) {
  const rawText = () => {
    const sr = benchStressReport();
    if (sr?.compile_error) return sr.compile_error.stderr || sr.compile_error.message || "";
    const r = benchReport();
    return r?.compile_error?.stderr || r?.compile_stderr || r?.compile_error?.message || "";
  };
  const displayText = () => relativizeCompilePaths(rawText(), benchDetail()?.dir);
  return (
    <View class="border-b border-border" style={{ padding: SPACE[12] }}>
      <View testID="bench-compile-error" class="group bg-muted" style={{ borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], paddingBottom: SPACE[6] }}>
        <BlockLabel label={t("bench.compileError")} text={rawText()} testID="bench-compile-error" />
        <CodeLines lines={splitLines(displayText())} testID="bench-compile-error-text" onBeforeLayoutChange={props.onBeforeLayoutChange} />
      </View>
    </View>
  );
}

/** Inline prompt to scaffold missing `stress/brute.cpp` and/or `stress/gen.cpp` and open in editor. */
function StressSetupArea() {
  const missingFiles = () => {
    const d = benchDetail();
    const list: string[] = [];
    if (!d?.has_brute) list.push("stress/brute.cpp");
    if (!d?.has_gen) list.push("stress/gen.cpp");
    return list.join(", ");
  };
  return (
    <View testID="bench-stress-setup" class="border-b border-border" style={{ padding: SPACE[12], gap: SPACE[8] }}>
      <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
        <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1 }} class="text-foreground">
          {t("bench.stress.setupTitle")}
        </Text>
        <IconBtn testID="bench-stress-setup-close" icon="x" size="sm" tone="muted-foreground" tooltip={tip(t("bench.stress.dismiss"))} onPress={dismissStressResult} />
      </View>
      <Text style={{ ...TYPE.caption }} class="text-secondary-foreground">
        {t("bench.stress.setupDesc", { files: missingFiles() })}
      </Text>
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
        <Btn testID="bench-stress-init-btn" variant="outline" icon="fileCode" label={t("bench.stress.setupAction")} onPress={() => initStressFiles()} />
      </View>
    </View>
  );
}

/** Counterexample diff and on-demand sample save panel shown inside the 360pt mini-window. */
function StressCounterexampleArea(props: { onBeforeLayoutChange?: () => void }) {
  const ce = () => benchStressReport()?.counterexample;
  const expected = computed(() => splitLines(ce()?.brute_stdout));
  const runtime = () => {
    const c = ce();
    return Boolean(c && ["RE", "TLE", "MLE"].includes(c.verdict) && (c.solution_stderr ?? "").trim().length > 0);
  };
  const actualText = () => {
    const c = ce();
    if (!c) return "";
    return runtime() ? (c.solution_stderr ?? "") : c.solution_stdout;
  };
  const actual = computed(() => splitLines(actualText()));
  const diff = computed(() => {
    const c = ce();
    if (!c || runtime()) return undefined;
    return firstDiffLine(
      {
        index: 0,
        name: "stress",
        verdict: c.verdict,
        cpu_time_ms: c.cpu_time_ms,
        wall_time_ms: c.cpu_time_ms,
        peak_memory_kib: c.peak_memory_kib,
        input: c.input,
        expected: c.brute_stdout,
        stdout: c.solution_stdout,
        diff: c.diff,
      },
      expected(),
      actual(),
    );
  });
  return (
    <If when={ce()}>
      {(c) => (
        <View testID="bench-stress-ce" class="border-b border-border" style={{ padding: SPACE[12], gap: SPACE[8] }}>
          <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[6] }}>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flexShrink: 1, minWidth: 0 }}>
              <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-destructive">
                {verdictShort(c().verdict) || c().verdict}
              </Text>
              <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
                {t("bench.stress.seed", { seed: c().seed })}
              </Text>
            </View>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>
              <Btn
                testID="bench-stress-save-sample"
                variant="outline"
                icon={benchStressSaved() ? "check" : "plus"}
                label={benchStressSaved() ? t("bench.stress.savedSample") : t("bench.stress.saveSample")}
                disabled={benchStressSaved()}
                onPress={() => saveStressSample()}
              />
              <IconBtn testID="bench-stress-dismiss" icon="x" size="sm" tone="muted-foreground" tooltip={tip(t("bench.stress.dismiss"))} onPress={dismissStressResult} />
            </View>
          </View>
          <If when={(c().checker_message ?? "").trim().length > 0}>
            <Text style={{ ...TYPE.caption }} class="text-secondary-foreground">
              {c().checker_message ?? ""}
            </Text>
          </If>
          <View class="group">
            <BlockLabel label={t("bench.input")} text={c().input} testID="bench-stress-input" />
            <View class="bg-muted" style={{ borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], paddingVertical: SPACE[6] }}>
              <CodeLines lines={splitLines(c().input)} testID="bench-stress-input" onBeforeLayoutChange={props.onBeforeLayoutChange} />
            </View>
          </View>
          <View testID="bench-stress-compare" class="bg-muted" style={{ flexDirection: "row", borderRadius: RADIUS.sm, overflow: "hidden" }}>
            <View class="group border-r border-border" style={{ flex: 1, minWidth: 0, paddingHorizontal: SPACE[8], paddingBottom: SPACE[6] }}>
              <BlockLabel label={t("bench.stress.bruteExpected")} text={c().brute_stdout} testID="bench-stress-expected" />
              <CodeLines lines={expected()} highlight={diff()?.expected} testID="bench-stress-expected" onBeforeLayoutChange={props.onBeforeLayoutChange} />
            </View>
            <View class="group" style={{ flex: 1, minWidth: 0, paddingHorizontal: SPACE[8], paddingBottom: SPACE[6] }}>
              <BlockLabel label={t("bench.actualShort")} text={actualText()} testID="bench-stress-actual" />
              <CodeLines lines={actual()} highlight={diff()?.actual} testID="bench-stress-actual" onBeforeLayoutChange={props.onBeforeLayoutChange} />
            </View>
          </View>
        </View>
      )}
    </If>
  );
}

function openProblemPage() {
  const url = benchDetail()?.meta.url;
  if (url && isSafeExternalUrl(url)) void openUrl(url).catch(() => {});
}

const STATUSES: readonly Exclude<PracticeStatus, "none">[] = ["todo", "attempted", "ac"];

/** 复制: a ghost button with words; 「已复制 ✓」 in place for 1.2s, never changing width (M5). */
function CopyButton(props: { onPress: () => void; copied: boolean }) {
  return (
    <View
      testID="bench-copy"
      onPress={props.onPress}
      tooltip={tip(t("bench.copyBundled"), "mod+shift+c")}
      class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={{ height: CONTROL.md, width: 72, borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", justifyContent: "center", gap: SPACE[4], flexShrink: 0, ...colorTransition() }}
    >
      <If when={benchCopying()} else={<Icon name={props.copied ? "check" : "copy"} size="sm" tone={props.copied ? "chart-2" : "secondary-foreground"} />}>
        <View style={{ width: 14, height: 14, alignItems: "center", justifyContent: "center" }}>
          <DelayedSpinner active={benchCopying()} size={12} class="text-muted-foreground" />
        </View>
      </If>
      <Text testID="bench-copy-label" style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-foreground">
        {props.copied ? t("bench.bundledCopied") : t("bench.copy")}
      </Text>
    </View>
  );
}

/**
 * The capsule's one row (inset panel): ring and conclusion (pressing them expands the window),
 * 评测 / 停止 and 复制. It never grows: a failed run only changes the ring and the line.
 */
function CapsuleRow(props: { onCopy: () => void; copied: boolean }) {
  const mode = () => benchBusy();
  const busy = () => mode() !== undefined;
  const total = () => (mode() === "stress" ? benchStressMaxIter() : (benchDetail()?.samples.length ?? 0));
  const line = () =>
    capsuleLine({
      busy: busy(),
      busyMode: mode(),
      done: benchProgress(),
      total: total(),
      runError: Boolean(benchError()?.run),
      errorText: shortError(benchError()) || undefined,
      report: benchReport(),
      stressReport: benchStressReport(),
    });
  const progress = () => (total() > 0 ? Math.min(1, benchProgress() / total()) : 0);
  const token = () => (benchError()?.run ? benchError() : (benchStressReport() ?? benchReport()));
  /** Inner corners follow the panel's: 12 outer, 5 padding (border included). */
  const pad = (CAPSULE_ROW_H - 2 - CONTROL.lg) / 2;
  return (
    <View
      testID="bench-capsule"
      class="bg-card border border-border"
      style={{
        height: CAPSULE_ROW_H,
        flexShrink: 0,
        marginHorizontal: INSET,
        marginBottom: INSET,
        borderRadius: RADIUS.lg,
        boxShadow: panelShadow(),
        paddingHorizontal: pad,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[6],
      }}
    >
      <View
        testID="bench-capsule-expand"
        onPress={() => setCompact(false)}
        tooltip={tip(t("bench.expand"))}
        class={`hover:bg-muted ${FOCUS_RING}`}
        style={{
          flex: 1,
          minWidth: 0,
          height: CONTROL.lg,
          paddingRight: SPACE[6],
          overflow: "hidden",
          borderRadius: inner(RADIUS.lg, pad),
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[8],
          ...colorTransition(),
        }}
      >
        <ResultRing testID="bench-verdict" state={benchVerdict()} progress={progress()} token={token()} />
        {/* The conclusion is a short phrase and never gives way; the detail truncates instead. */}
        <Text testID="bench-capsule-line" style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-foreground">
          {line().main}
        </Text>
        <If when={line().sub}>
          <Text
            testID="bench-capsule-sub"
            style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
            class={line().error ? "text-destructive" : "text-secondary-foreground"}
          >
            {line().sub ?? ""}
          </Text>
        </If>
      </View>
      <RunButton />
      <IconBtn
        testID="bench-copy"
        icon={props.copied ? "check" : "copy"}
        tone={props.copied ? "chart-2" : "secondary-foreground"}
        tooltip={tip(t("bench.copyBundled"), "mod+shift+c")}
        onPress={props.onCopy}
      />
    </View>
  );
}

function BottomBar(props: { onCopy: () => void; copied: boolean }) {
  const running = () => benchBusy() !== undefined;
  // Phase 11E: rate the difficulty from the same menu; picking the checked level clears it.
  const statusEntries = computed((): MenuEntry[] => [
    ...STATUSES.map((s) => ({ id: s, label: t(`training.practice.status.${s}`), checked: benchStatus() === s })),
    { separator: true, id: "sep-difficulty" },
    { header: true, id: "difficulty-header", label: t("difficulty.title") },
    ...DIFFICULTY_LEVELS.map((d) => ({ id: `difficulty:${d}`, label: difficultyLabel(d), level: d, checked: benchDifficulty() === d })),
  ]);
  const moreEntries = computed((): MenuEntry[] => [
    { id: "page", label: t("bench.openPage"), icon: "externalLink", disabled: !benchDetail()?.meta.url },
    { id: "reveal", label: t("bench.revealDir"), icon: "folderOpen", disabled: !benchDetail()?.dir },
    { separator: true, id: "s1" },
    { id: "preview-bundled", label: t("bench.previewBundled"), icon: "fileCode" },
    { id: "compile-flags", label: t("bench.compileFlags"), icon: "slidersHorizontal" },
    { id: "asan", label: t("bench.runSanitized"), icon: "shieldCheck", disabled: running() },
    { id: "stress", label: t("bench.stress.run"), icon: "scale", disabled: running() },
    { separator: true, id: "s2" },
    ...STANDARD_CHECKERS.map((c) => ({ id: `checker:${c}`, label: t(`bench.checker.${c}`), checked: benchDetail()?.meta.checker === c })),
    {
      id: "checker-custom",
      label: t("bench.checker.custom"),
      checked: Boolean(benchDetail()?.meta.checker && !isStandardChecker(benchDetail()?.meta.checker)),
    },
    { separator: true, id: "s3" },
    { id: "auto", label: t("bench.autoRun"), checked: benchAutoRun() },
    { separator: true, id: "s4" },
    { id: "remove", label: t("bench.removeFromPractice"), icon: "trash", destructive: true, disabled: benchStatus() === "none" },
  ]);
  const notes = () => {
    const key = benchKey();
    return key ? noteCount(`problems:${key}`) : 0;
  };
  const statusIconName = () => {
    const s = benchStatus();
    if (s === "ac") return "check" as const;
    if (s === "attempted") return "circleDashed" as const;
    return null;
  };
  const statusIconTone = () => {
    const s = benchStatus();
    if (s === "ac") return "chart-2" as const;
    return "secondary-foreground" as const;
  };
  return (
    <View testID="bench-bar" style={{ height: BAR_H, flexShrink: 0, paddingHorizontal: INSET, flexDirection: "row", alignItems: "center", gap: SPACE[2] }}>
      <AppMenu
        entries={statusEntries()}
        align="start"
        minWidth={160}
        onSelect={(id) => {
          if (id.startsWith("difficulty:")) {
            const d = Number(id.slice("difficulty:".length));
            setBenchDifficulty(benchDifficulty() === d ? null : d);
            return;
          }
          setBenchStatus(id as PracticeStatus | "clear");
        }}
        trigger={
          <View testID="bench-status" class={`hover:bg-muted ${FOCUS_RING}`} style={{ height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0, ...colorTransition() }}>
            <If when={statusIconName()}>
              {(name) => (
                <View testID={`bench-status-icon-${name()}`} style={{ opacity: benchStatus() === "ac" ? 0.7 : 1 }}>
                  <Icon name={name()} size="sm" tone={statusIconTone()} />
                </View>
              )}
            </If>
            <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
              {benchStatus() === "none" ? t("bench.notInPractice") : t(`training.practice.status.${benchStatus() as Exclude<PracticeStatus, "none">}`)}
            </Text>
            <Chevron />
          </View>
        }
      />
      <StopwatchPill />
      <View style={{ flex: 1, minWidth: 0 }} />
      <CopyButton onPress={props.onCopy} copied={props.copied} />
      <If when={notesEnabled()}>
        <IconBtn testID="bench-notes" icon="notebookPen" tooltip={tip(notes() > 0 ? t("bench.notesCount", { count: notes() }) : t("bench.notes"))} onPress={openBenchNotes} />
      </If>
      <IconBtn testID="bench-editor" icon="squareCode" tooltip={tip(t("bench.openEditor"))} onPress={() => openInEditor()} />
      <AppMenu
        entries={moreEntries()}
        align="end"
        minWidth={220}
        onSelect={(id) => {
          if (id === "preview-bundled") void openBundledPreview();
          else if (id === "compile-flags") openCompileFlagsModal();
          else if (id === "asan") void runBench(true);
          else if (id === "stress") void runStress();
          else if (id === "auto") benchAutoRun.set(!benchAutoRun());
          else if (id === "page") openProblemPage();
          else if (id === "reveal") {
            const dir = benchDetail()?.dir;
            if (dir) void preview.revealInFolder?.(dir);
          } else if (id === "remove") {
            setBenchStatus("clear");
          } else if (id === "checker-custom") {
            openCustomCheckerModal();
          } else if (id.startsWith("checker:")) setChecker(id.slice("checker:".length));
        }}
        trigger={<IconBtn testID="bench-more" icon="ellipsis" tooltip={tip(t("bench.more"))} />}
      />
    </View>
  );
}

const compileFlagsModalOpen = signal(false);

function openCompileFlagsModal() {
  compileFlagsModalOpen.set(true);
}

const customCheckerModalOpen = signal(false);
const customCheckerDraft = signal<string>("");
const customCheckerInvalid = signal<boolean>(false);

export function openCustomCheckerModal() {
  const cur = untracked(benchDetail)?.meta.checker ?? "";
  customCheckerDraft.set(isStandardChecker(cur) ? "" : cur);
  customCheckerInvalid.set(false);
  customCheckerModalOpen.set(true);
}

function CustomCheckerModal() {
  const hasCustomChecker = () => {
    const cur = benchDetail()?.meta.checker ?? "";
    return cur.length > 0 && !isStandardChecker(cur);
  };

  const save = () => {
    const trimmed = customCheckerDraft().trim();
    const target = trimmed.length === 0 ? "wcmp" : trimmed;
    const res = setChecker(target, { silent: true });
    if (!res.ok) {
      customCheckerInvalid.set(true);
      return;
    }
    customCheckerInvalid.set(false);
    customCheckerModalOpen.set(false);
  };

  const clear = () => {
    const res = setChecker("wcmp", { silent: true });
    if (res.ok) {
      customCheckerInvalid.set(false);
      customCheckerModalOpen.set(false);
    }
  };

  return (
    <Modal open={customCheckerModalOpen()} onClose={() => customCheckerModalOpen.set(false)} width={320} testID="bench-custom-checker-modal">
      <View style={{ padding: SPACE[16], gap: SPACE[12] }}>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
            {t("bench.checker.customTitle")}
          </Text>
          <IconBtn
            testID="bench-custom-checker-close"
            icon="x"
            size="sm"
            tone="muted-foreground"
            tooltip={tip(t("common.close"), "escape")}
            onPress={() => customCheckerModalOpen.set(false)}
          />
        </View>
        <View style={{ gap: SPACE[6] }}>
          <Text style={{ ...TYPE.caption }} class="text-secondary-foreground">
            {t("bench.checker.customHint")}
          </Text>
          <Input
            testID="bench-custom-checker-input"
            value={customCheckerDraft()}
            placeholder={t("bench.checker.customPlaceholder")}
            autoCapitalize="none"
            autoCorrect={false}
            onChange={(e) => {
              customCheckerDraft.set(e.value);
              customCheckerInvalid.set(false);
            }}
            onSubmit={save}
            class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
            style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], ...TYPE.caption, fontFamily: MONO }}
          />
        </View>
        <If when={customCheckerInvalid()}>
          <Text testID="bench-custom-checker-invalid" style={{ ...TYPE.caption }} class="text-destructive">
            {t("bench.checker.customInvalid")}
          </Text>
        </If>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <Btn
            testID="bench-custom-checker-clear"
            label={t("bench.checker.customClear")}
            variant="ghost"
            disabled={!hasCustomChecker()}
            onPress={clear}
          />
          <Btn
            testID="bench-custom-checker-save"
            label={t("bench.checker.customSave")}
            variant="outline"
            style={{ minWidth: 68 }}
            onPress={save}
          />
        </View>
      </View>
    </Modal>
  );
}

function CompileFlagsModal() {
  const stdChoice = signal<string>("inherit");
  const localChoice = signal<string>("inherit");
  const pchChoice = signal<string>("inherit");
  const flagsDraft = signal<string>("");
  const invalid = signal<boolean>(false);
  const saved = createTransientFlag(1200);

  const syncFromMeta = () => {
    const m = benchDetail()?.meta;
    stdChoice.set(m?.cpp_std ?? "inherit");
    localChoice.set(m?.define_local === true ? "on" : m?.define_local === false ? "off" : "inherit");
    pchChoice.set(m?.use_pch === true ? "on" : m?.use_pch === false ? "off" : "inherit");
    flagsDraft.set(m?.extra_flags ? m.extra_flags.join(" ") : "");
    invalid.set(false);
  };

  effect(() => {
    if (compileFlagsModalOpen()) {
      syncFromMeta();
    }
  });

  const hasAnyOverride = () => {
    const m = benchDetail()?.meta;
    return Boolean(
      m?.cpp_std != null ||
      m?.define_local != null ||
      m?.use_pch != null ||
      m?.extra_flags != null,
    );
  };

  const stdItems = computed(() => [
    { value: "inherit", label: t("bench.compileFlagsInherit") },
    { value: "c++17", label: "C++17" },
    { value: "c++20", label: "C++20" },
    { value: "c++23", label: "C++23" },
  ]);

  const triItems = computed(() => [
    { value: "inherit", label: t("bench.compileFlagsInherit") },
    { value: "on", label: t("bench.compileFlagsOn") },
    { value: "off", label: t("bench.compileFlagsOff") },
  ]);

  const save = () => {
    const trimmedFlags = flagsDraft().trim();
    const res = setCompileOverrides({
      cpp_std: stdChoice() === "inherit" ? null : stdChoice(),
      define_local: localChoice() === "inherit" ? null : localChoice() === "on",
      use_pch: pchChoice() === "inherit" ? null : pchChoice() === "on",
      extra_flags_raw: trimmedFlags.length === 0 ? null : trimmedFlags,
    });
    if (!res.ok) {
      invalid.set(true);
      return;
    }
    invalid.set(false);
    saved.trigger();
    compileFlagsModalOpen.set(false);
  };

  const resetToGlobal = () => {
    if (clearCompileOverrides()) {
      syncFromMeta();
      compileFlagsModalOpen.set(false);
    }
  };

  return (
    <Modal open={compileFlagsModalOpen()} onClose={() => compileFlagsModalOpen.set(false)} width={320} testID="bench-compile-flags-modal">
      <View style={{ padding: SPACE[16], gap: SPACE[12] }}>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
            {t("bench.compileFlagsTitle")}
          </Text>
          <IconBtn
            testID="bench-compile-flags-close"
            icon="x"
            size="sm"
            tone="muted-foreground"
            tooltip={tip(t("common.close"), "escape")}
            onPress={() => compileFlagsModalOpen.set(false)}
          />
        </View>
        <View style={{ gap: SPACE[6] }}>
          <Text style={{ ...TYPE.caption }} class="text-secondary-foreground">
            {t("bench.compileFlagsStdLabel")}
          </Text>
          <Segmented items={stdItems()} value={stdChoice()} onChange={(v) => stdChoice.set(v)} itemWidth={64} />
        </View>
        <View style={{ gap: SPACE[6] }}>
          <Text style={{ ...TYPE.caption }} class="text-secondary-foreground">
            {t("bench.compileFlagsLocalLabel")}
          </Text>
          <Segmented items={triItems()} value={localChoice()} onChange={(v) => localChoice.set(v)} itemWidth={68} />
        </View>
        <View style={{ gap: SPACE[6] }}>
          <Text style={{ ...TYPE.caption }} class="text-secondary-foreground">
            {t("bench.compileFlagsPchLabel")}
          </Text>
          <Segmented items={triItems()} value={pchChoice()} onChange={(v) => pchChoice.set(v)} itemWidth={68} />
        </View>
        <View style={{ gap: SPACE[6] }}>
          <Text style={{ ...TYPE.caption }} class="text-secondary-foreground">
            {t("bench.compileFlagsExtraLabel")}
          </Text>
          <Input
            testID="bench-compile-flags-input"
            value={flagsDraft()}
            placeholder={t("bench.compileFlagsPlaceholder")}
            autoCapitalize="none"
            autoCorrect={false}
            onChange={(e) => {
              flagsDraft.set(e.value);
              invalid.set(false);
            }}
            onSubmit={save}
            class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
            style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], ...TYPE.caption, fontFamily: MONO }}
          />
        </View>
        <If when={invalid()}>
          <Text testID="bench-compile-flags-invalid" style={{ ...TYPE.caption }} class="text-destructive">
            {t("bench.compileFlagsInvalid")}
          </Text>
        </If>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <Btn
            testID="bench-compile-flags-reset"
            label={t("bench.compileFlagsReset")}
            variant="ghost"
            disabled={!hasAnyOverride()}
            onPress={resetToGlobal}
          />
          <Btn
            testID="bench-compile-flags-save"
            label={saved.active() ? t("bench.compileFlagsSaved") : t("bench.compileFlagsSave")}
            icon={saved.active() ? "check" : undefined}
            variant="outline"
            style={{ minWidth: 68 }}
            onPress={save}
          />
        </View>
      </View>
    </Modal>
  );
}

function BundledCodeModal() {
  const copied = createTransientFlag(1400);
  const lineCount = computed(() => {
    const code = benchBundlePreview()?.code;
    if (!code) return 0;
    const trimmed = code.endsWith("\n") ? code.slice(0, -1) : code;
    return trimmed.length === 0 ? 0 : trimmed.split("\n").length;
  });
  const copy = () =>
    void copyBundledPreview().then((ok) => {
      if (ok) copied.trigger();
    });
  return (
    <Modal open={benchBundlePreviewOpen()} onClose={closeBundledPreview} width={560} testID="bench-bundled-modal">
      <View style={{ padding: SPACE[16], gap: SPACE[12] }}>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
            {t("bench.bundledModalTitle")}
          </Text>
          <IconBtn testID="bench-bundled-close" icon="x" size="sm" tone="muted-foreground" tooltip={tip(t("common.close"), "escape")} onPress={closeBundledPreview} />
        </View>
        <If when={benchBundlePreview()}>
          <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[12] }}>
            <Text testID="bench-bundled-lines" style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-secondary-foreground">
              {t("bench.bundledLines", { count: lineCount() })}
            </Text>
            <If when={(benchBundlePreview()?.snippets.length ?? 0) > 0}>
              <Text testID="bench-bundled-snippets" style={{ ...TYPE.caption, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
                {t("bench.bundledSnippets", { names: (benchBundlePreview()?.snippets ?? []).join(", ") })}
              </Text>
            </If>
          </View>
        </If>
        <If when={benchBundlePreview()?.all_snippets}>
          <Text testID="bench-bundled-all-note" style={{ ...TYPE.caption }} class="text-secondary-foreground">
            {t("bench.bundledAllNote")}
          </Text>
        </If>
        <If
          when={benchBundlePreviewLoading()}
          else={
            <If
              when={benchBundlePreviewError()}
              else={
                <View selectable testID="bench-bundled-code" class="bg-muted border border-border" style={{ borderRadius: RADIUS.sm, padding: SPACE[8], minHeight: 160, maxHeight: 420 }}>
                  <Scroll horizontal style={{ maxHeight: 400 }}>
                    <Scroll style={{ maxHeight: 400 }}>
                      <Text style={{ ...TYPE.caption, fontFamily: MONO }} class="text-foreground">
                        {benchBundlePreview()?.code ?? ""}
                      </Text>
                    </Scroll>
                  </Scroll>
                </View>
              }
            >
              <Text testID="bench-bundled-error" style={{ ...TYPE.caption }} class="text-destructive">
                {benchBundlePreviewError() ?? ""}
              </Text>
            </If>
          }
        >
          <View style={{ height: 160, alignItems: "center", justifyContent: "center" }}>
            <DelayedSpinner active={benchBundlePreviewLoading()} size={16} class="text-muted-foreground" />
          </View>
        </If>
        <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
          <Btn
            testID="bench-bundled-copy"
            variant="primary"
            icon={copied.active() ? "check" : "copy"}
            label={copied.active() ? t("bench.bundledCopied") : t("bench.bundledCopy")}
            disabled={!benchBundlePreview()}
            onPress={copy}
          />
        </View>
      </View>
    </Modal>
  );
}

export function BenchMiniContent() {
  useWindowTitle(() => metaIdentity()?.display || t("bench.miniTitle"));
  const copied = createTransientFlag(1200);
  const copy = () =>
    void copyBundled().then((ok) => {
      if (ok) copied.trigger();
    });
  let panelRef: ViewRef | undefined;
  const animatePanel = () => {
    if (!untracked(benchMiniCompact)) animateLayoutStandard(panelRef);
  };
  let panelInitialized = false;
  effect(() => {
    const compact = benchMiniCompact();
    const detail = benchDetail();
    const report = benchReport();
    const busy = benchBusy();
    const runErr = Boolean(benchError()?.run);
    void detail?.dir;
    void detail?.samples;
    void report;
    void busy;
    void runErr;
    if (compact || !detail) {
      panelInitialized = false;
      return;
    }
    if (!panelInitialized) {
      panelInitialized = true;
      return;
    }
    animateLayoutStandard(panelRef);
  });
  // Bound here so they work in the capsule too.
  keymap.bind({
    "mod+enter": () => {
      if (benchDetail() && benchBusy() === undefined && !isToolchainError(benchError()?.code)) {
        void runBench(false);
      }
    },
    "mod+shift+c": copy,
    "ctrl+tab": () => stepProblem(1),
    "ctrl+shift+tab": () => stepProblem(-1),
  });
  return (
    <View testID="bench-mini" class="bg-background" style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
      <TitleBar
        borderless
        leading={<TitleLine />}
        trailing={
          <>
          <IconBtn
            testID="bench-compact"
            icon={benchMiniCompact() ? "chevronDown" : "chevronUp"}
            size="sm"
            tone="muted-foreground"
            tooltip={tip(benchMiniCompact() ? t("bench.expand") : t("bench.collapse"))}
            onPress={() => setCompact(!benchMiniCompact())}
          />
          <View class={benchMiniPinned() ? "bg-accent" : undefined} style={{ borderRadius: RADIUS.sm }}>
            <IconBtn
              testID="bench-pin"
              icon="pin"
              size="sm"
              tone={benchMiniPinned() ? "foreground" : "muted-foreground"}
              tooltip={tip(benchMiniPinned() ? t("bench.unpin") : t("bench.pin"))}
              onPress={() => setPinned(!benchMiniPinned())}
            />
          </View>
          </>
        }
      />
      <If when={!benchMiniCompact() && (benchDetail()?.siblings.length ?? 0) > 1}>
        <ProblemStrip />
      </If>
      <If
        when={benchDetail()}
        else={
          <View style={{ flex: 1, alignItems: "center", justifyContent: "center", padding: benchMiniCompact() ? SPACE[8] : SPACE[20] }}>
            <Text style={{ ...TYPE.caption, textAlign: "center", numberOfLines: benchMiniCompact() ? 1 : undefined, textOverflow: "ellipsis" }} class="text-muted-foreground">
              {t("bench.miniEmptyHint")}
            </Text>
          </View>
        }
      >
        <If
          when={!benchMiniCompact()}
          else={<CapsuleRow onCopy={copy} copied={copied.active()} />}
        >
          {/* V4: shell stage fills space between title bar and fixed bottom bar; panel hugs content up to available height, exposing --bg-canvas below when short. */}
          <View testID="bench-stage" style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
            {/* The inset panel (M2 / V4): result area and samples on --bg-surface. */}
            <View
              ref={(r) => {
                panelRef = r;
              }}
              testID="bench-panel"
              class="bg-card border border-border"
              style={{ flexShrink: 1, minHeight: 0, maxHeight: "100%", marginHorizontal: INSET, borderRadius: RADIUS.lg, overflow: "hidden", boxShadow: panelShadow() }}
            >
              <ResultArea />
              <Scroll smoothWheel testID="bench-scroll" style={{ flexShrink: 1, minHeight: 0 }}>
                <If when={(benchStressReport()?.compile_error || benchReport()?.compile_error) && !benchBusy() && !benchError()?.run}>
                  <CompileErrorArea onBeforeLayoutChange={animatePanel} />
                </If>
                <If when={!benchStressReport() && !benchReport()?.compile_error && !benchBusy() && !benchError()?.run && (benchReport()?.compile_stderr ?? "").trim().length > 0}>
                  <CompileWarningsArea onBeforeLayoutChange={animatePanel} />
                </If>
                <If when={benchStressSetupOpen() && !benchBusy()}>
                  <StressSetupArea />
                </If>
                <If when={benchStressReport()?.found_counterexample && !benchBusy() && !benchError()?.run}>
                  <StressCounterexampleArea onBeforeLayoutChange={animatePanel} />
                </If>
                <SampleList onBeforeLayoutChange={animatePanel} />
              </Scroll>
            </View>
          </View>
          <BottomBar onCopy={copy} copied={copied.active()} />
        </If>
        <BundledCodeModal />
        <CompileFlagsModal />
        <CustomCheckerModal />
      </If>
    </View>
  );
}

/** Where the window first opens: the right edge of the primary display, full height. */
function firstPlacement(): { position?: { x: number; y: number }; height: number } {
  try {
    const d = displays().find((x) => x.primary) ?? displays()[0];
    if (d) {
      const v = d.visibleBounds;
      return { position: { x: v.origin.x + v.size.width - WIDTH - 12, y: v.origin.y + 12 }, height: Math.max(480, v.size.height - 24 - 44) };
    }
  } catch {
    // Headless.
  }
  return { height: 720 };
}

/**
 * Opens (or switches) the practice window to `dir`. `context` carries the 做题 row's key and
 * whether it is being upsolved.
 */
export function openProblem(dir: string, context?: { key?: string; upsolve: boolean }): void {
  if (!activateBench(dir, context ?? { upsolve: false })) return;
  if (!desktopAvailable) return;
  const existing = Window.get(BENCH_MINI_WINDOW_ID);
  if (existing) {
    existing.focus();
    return;
  }
  try {
    const place = firstPlacement();
    const compact = untracked(benchMiniCompact);
    miniRef = Window.open(BenchMiniContent, {
      id: BENCH_MINI_WINDOW_ID,
      title: untracked(benchDetail)?.meta.title ?? t("bench.miniTitle"),
      titleBar: { style: "hidden", height: TITLE_BAR },
      defaultSize: { width: WIDTH, height: compact ? COMPACT_H : place.height },
      defaultPosition: place.position,
      // The capsule locks its height; restored bounds are clamped to it.
      minSize: { width: MIN_W, height: compact ? COMPACT_H : MIN_EXPANDED_H },
      maxSize: compact ? { width: MAX_W, height: COMPACT_H } : null,
      // A side window: no maximize (it would fight the capsule's locked height and costs title bar room).
      maximizable: false,
      level: untracked(benchMiniPinned) ? "floating" : "normal",
      restoreBounds: true,
    });
    const ref = miniRef;
    // Back from fixing the toolchain: 评测 is no longer greyed by the old 「找不到编译器」.
    ref.on("focusChange", (e) => {
      if (e.focused && !untracked(benchBusy) && isToolchainError(untracked(benchError)?.code)) benchError.set(undefined);
    });
    ref.on("close", () => {
      if (miniRef === ref) miniRef = null;
      suspendBench();
    });
  } catch {
    miniRef = null;
  }
}

/** Closes the window (when the main window quits). */
export function closeBenchMini(): void {
  suspendBench();
  if (!desktopAvailable) return;
  try {
    (Window.get(BENCH_MINI_WINDOW_ID) ?? miniRef)?.close();
  } catch {
    // Already closed.
  }
  miniRef = null;
}

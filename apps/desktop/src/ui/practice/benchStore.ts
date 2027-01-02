// 做题小窗的状态 (Phase 11C, 2026-12-07 对齐)：小窗是唯一的做题界面，这里放它打开的题、
// 最近一次评测、停表、做题状态与笔记跳转。所有磁盘操作都走 Rust Core。

import { batch, Clipboard, computed, signal, untracked } from "nsh";
import { Window } from "nsh/desktop";
import type {
  BenchDetailJs,
  BenchDetailResultJs,
  BenchSampleJs,
  BenchSiblingJs,
  PracticeBundleDataJs,
  PracticeCaseResultJs,
  PracticeCounterexampleJs,
  PracticeDiffLineJs,
  PracticeMetaJs,
  PracticeMetaPatchJs,
  PracticeRunReportJs,
  PracticeStressOptionsJs,
  PracticeStressReportJs,
} from "xcpc-workstation/native";
import { t } from "../i18n";
import { openNotes } from "../notes/notesStore";
import { preview } from "../store/bridge";
import { bumpPracticeRevision } from "../training/trainingRouteStore";
import type { PracticeStatus } from "../training/types";
import { showErrorToast } from "../Toast";

// ── Core DTO aliases ──────────────────────────────────────────────────────────

export type PracticeMeta = PracticeMetaJs;
export type BenchSample = BenchSampleJs;
export type BenchSibling = BenchSiblingJs;
export type BenchDetail = BenchDetailJs;
export type CaseVerdict = "AC" | "WA" | "PE" | "TLE" | "MLE" | "RE" | "CE" | "NO_EXPECTED" | string;
export type DiffLine = PracticeDiffLineJs;
export type CaseResult = PracticeCaseResultJs;
export type RunReport = PracticeRunReportJs;
export type PracticeCounterexample = PracticeCounterexampleJs;
export type PracticeStressReport = PracticeStressReportJs;
export type BundledPreview = PracticeBundleDataJs;

/**
 * Something could not be done. The practice window has no Toast of its own, so the reason also
 * stays in place under its badge (`benchError`) until the next successful run.
 */
function issue(text: string, code?: string, run?: boolean) {
  benchError.set({ text, code, run });
  showErrorToast({ code, error: text });
}

// ── State ────────────────────────────────────────────────────────────────────

export const benchDetail = signal<BenchDetailJs | undefined>(undefined);
export const benchReport = signal<PracticeRunReportJs | undefined>(undefined);
export const benchStressReport = signal<PracticeStressReportJs | undefined>(undefined);
export const benchStressMaxIter = signal(100);
export const benchStressSaved = signal(false);
export const benchStressSetupOpen = signal(false);
/** What is running now: a plain run, a sanitizer run, or a stress test. */
export const benchBusy = signal<"run" | "asan" | "stress" | undefined>(undefined);
/** Why the last action could not be done (no compiler, a missing file …), shown in place. */
export const benchError = signal<{ text: string; code?: string; run?: boolean } | undefined>(undefined);
/** Samples the running judge has finished (for 「评测中 i/N」 and the progress bar). */
export const benchProgress = signal(0);
/** Bumped whenever a judge starts, so per-run view state (hand-opened samples) starts over. */
export const benchRunSeq = signal(0);

/** Error codes that mean no judge can run until the toolchain is fixed. */
export function isToolchainError(code: string | undefined): boolean {
  return code === "no_compiler" || code === "compiler_not_found";
}
/** Re-run samples whenever `main.cpp` is saved (default on). */
export const benchAutoRun = signal(true);
/**
 * Where the problem came from: a 做题 row's key (its status is written there) and whether it
 * is being upsolved (VP / contest groups put 「已补」 first).
 */
export const benchContext = signal<{ key?: string; upsolve: boolean }>({ upsolve: false });
/** 做题 statuses by lowercase key, pushed by 训练 whenever its list reloads. */
export const benchStatuses = signal<ReadonlyMap<string, PracticeStatus>>(new Map());

/** The 做题 key the status menu writes. */
export function benchKey(): string | undefined {
  const d = benchDetail();
  if (!d) return undefined;
  return benchContext().key ?? d.logKey;
}

/** Self-rated difficulty (1..5) by lowercase 做题 key, pushed by 训练 with the statuses (Phase 11E). */
export const benchDifficulties = signal<ReadonlyMap<string, number>>(new Map());

/** The problem's self-rated difficulty, if any. */
export const benchDifficulty = computed<number | null>(() => {
  const key = benchKey();
  return (key && benchDifficulties().get(key.toLowerCase())) || null;
});

/** The problem's current 做题 status (`none` when it is not in 做题). */
export const benchStatus = computed<PracticeStatus>(() => {
  const key = benchKey();
  return (key && benchStatuses().get(key.toLowerCase())) || "none";
});

// Stopwatch: `base` seconds already saved in meta.toml plus the running span.
const swBase = signal(0);
const swStartedAt = signal<number | undefined>(undefined);
const swTick = signal(0);
let swTimer: ReturnType<typeof setInterval> | undefined;
let swLastSaved = 0;

export const stopwatchRunning = computed(() => swStartedAt() !== undefined);
export const stopwatchSeconds = computed(() => {
  swTick();
  const started = swStartedAt();
  return swBase() + (started === undefined ? 0 : Math.floor((Date.now() - started) / 1000));
});

export function formatStopwatch(total: number): string {
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const mm = String(m).padStart(2, "0");
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}

function persistStopwatch() {
  const d = untracked(benchDetail);
  if (!d) return;
  const secs = untracked(stopwatchSeconds);
  if (secs === swLastSaved) return;
  swLastSaved = secs;
  preview.practiceUpdateMeta(d.dir, { elapsedSeconds: secs });
}

export function startStopwatch() {
  if (untracked(swStartedAt) !== undefined) return;
  swStartedAt.set(Date.now());
  clearInterval(swTimer);
  let n = 0;
  swTimer = setInterval(() => {
    swTick.set(untracked(swTick) + 1);
    // Keep progress on disk every minute so a crash never loses much.
    if (++n % 60 === 0) persistStopwatch();
  }, 1000);
}

/** Back to 00:00; only while paused, so a running clock is never lost by a slip. */
export function resetStopwatch() {
  if (untracked(swStartedAt) !== undefined) return;
  swBase.set(0);
  persistStopwatch();
}

export function pauseStopwatch() {
  const started = untracked(swStartedAt);
  if (started === undefined) return;
  clearInterval(swTimer);
  swTimer = undefined;
  batch(() => {
    swBase.set(untracked(swBase) + Math.floor((Date.now() - started) / 1000));
    swStartedAt.set(undefined);
  });
  persistStopwatch();
}

// ── Loading ──────────────────────────────────────────────────────────────────

let loadedDir: string | undefined;
let watchToken = 0;

/** The window closed: saves the stopwatch and stops watching saves. */
export function suspendBench() {
  pauseStopwatch();
  watchToken++;
  loadedDir = undefined;
  closeBundledPreview();
}

/**
 * Shows `dir`: loads it, restores the stopwatch total and watches `main.cpp` saves. Opening
 * judges nothing: samples run on a save or on 评测. Returns whether it loaded.
 */
export function activateBench(dir: string, context?: { key?: string; upsolve: boolean }): boolean {
  if (context) benchContext.set(context);
  if (dir === loadedDir && untracked(benchDetail)) return true;
  if (loadedDir !== undefined) pauseStopwatch();
  watchToken++;
  loadedDir = dir;
  closeBundledPreview();
  const res = preview.practiceDetail(dir);
  if (!res.ok || !res.detail) {
    issue(res.error || t("bench.failed"));
    loadedDir = undefined;
    return false;
  }
  const detail = res.detail;
  batch(() => {
    if (!context) benchContext.set({ upsolve: false });
    benchDetail.set(detail);
    benchReport.set(undefined);
    benchStressReport.set(undefined);
    benchStressSaved.set(false);
    benchStressSetupOpen.set(false);
    benchError.set(undefined);
    benchNote.set(undefined);
    benchBundlePreview.set(undefined);
    benchBundlePreviewError.set(undefined);
    swStartedAt.set(undefined);
    swBase.set(detail.meta.elapsedSeconds ?? 0);
  });
  swLastSaved = detail.meta.elapsedSeconds ?? 0;
  void watchSaves(dir, watchToken);
  return true;
}

/** Reloads the detail (after a save outside). */
export function reloadBench() {
  const d = untracked(benchDetail);
  if (!d) return;
  const res = preview.practiceDetail(d.dir);
  if (res.ok && res.detail) benchDetail.set(res.detail);
}

async function watchSaves(dir: string, token: number) {
  let stamp = preview.practiceSourceStamp(dir);
  while (token === watchToken) {
    const next = await preview.practiceWaitSourceChange(dir, stamp, 20000);
    if (token !== watchToken) return;
    if (next === stamp) continue;
    stamp = next;
    reloadBench();
    if (untracked(benchAutoRun) && untracked(benchBusy) === undefined) void runBench(false);
  }
}

// ── Actions ──────────────────────────────────────────────────────────────────

/** Compiles and runs every sample; `sanitize` builds with ASan/UBSan. */
export async function runBench(sanitize: boolean) {
  const d = untracked(benchDetail);
  if (!d || untracked(benchBusy)) return;
  batch(() => {
    benchBusy.set(sanitize ? "asan" : "run");
    benchProgress.set(0);
    benchStressReport.set(undefined);
    benchStressSaved.set(false);
    benchStressSetupOpen.set(false);
    benchRunSeq.set(untracked(benchRunSeq) + 1);
  });
  // The judge runs off the UI thread; its finished-case count is read a few times a second.
  const poll = setInterval(() => {
    try {
      benchProgress.set(preview.practiceRunProgress());
    } catch {
      // Headless.
    }
  }, 100);
  try {
    const res = await preview.practiceRunAsync(d.dir, sanitize);
    if (untracked(benchDetail)?.dir !== d.dir) return;
    if (res.ok && res.report) {
      benchReport.set(res.report);
      benchError.set(undefined);
      benchNote.set(undefined);
    } else if (res.code !== "cancelled") {
      issue(res.error || t("bench.failed"), res.code ?? undefined, true);
    }
  } finally {
    clearInterval(poll);
    batch(() => {
      benchBusy.set(undefined);
      benchProgress.set(0);
    });
  }
}

/** 停止: cancels the running judge or stress test; the previous result stays. */
export function stopBench() {
  if (!untracked(benchBusy)) return;
  try {
    preview.practiceRunCancel();
  } catch {
    // Headless.
  }
}

/** Runs 3-file practice stress testing (`main.cpp` vs `stress/brute.cpp` with `stress/gen.cpp`). */
export async function runStress(opts?: PracticeStressOptionsJs) {
  const d = untracked(benchDetail);
  if (!d || untracked(benchBusy)) return;
  if (!d.hasBrute || !d.hasGen) {
    benchStressSetupOpen.set(true);
    return;
  }
  const maxIter = opts?.maxIterations ?? 100;
  batch(() => {
    benchBusy.set("stress");
    benchProgress.set(0);
    benchStressMaxIter.set(maxIter);
    benchStressSaved.set(false);
    benchStressSetupOpen.set(false);
    benchError.set(undefined);
    benchRunSeq.set(untracked(benchRunSeq) + 1);
  });
  const poll = setInterval(() => {
    try {
      benchProgress.set(preview.practiceRunProgress());
    } catch {
      // Headless.
    }
  }, 100);
  try {
    const res = await preview.practiceStressAsync(d.dir, opts ?? null);
    if (untracked(benchDetail)?.dir !== d.dir) return;
    if (res.ok && res.report) {
      benchStressReport.set(res.report);
      benchError.set(undefined);
      benchNote.set(undefined);
    } else if (res.code !== "cancelled") {
      issue(res.error || t("bench.failed"), res.code ?? undefined, true);
    }
  } finally {
    clearInterval(poll);
    batch(() => {
      benchBusy.set(undefined);
      benchProgress.set(0);
    });
  }
}

/** Scaffolds missing `stress/brute.cpp` and `stress/gen.cpp` atomically and opens them in editor. */
export function initStressFiles(): boolean {
  const d = untracked(benchDetail);
  if (!d) return false;
  const missingBrute = !d.hasBrute;
  const missingGen = !d.hasGen;
  const ok = applyDetail(preview.practiceStressInit(d.dir));
  if (!ok) return false;
  benchStressSetupOpen.set(false);
  if (missingBrute) openInEditor(d.dir, "stress/brute.cpp");
  if (missingGen) openInEditor(d.dir, "stress/gen.cpp");
  if (!missingBrute && !missingGen) {
    openInEditor(d.dir, "stress/brute.cpp");
  }
  return true;
}

/** Saves the current stress counterexample into `samples/` atomically on demand. */
export function saveStressSample(): boolean {
  const d = untracked(benchDetail);
  const ce = untracked(benchStressReport)?.counterexample;
  if (!d || !ce) return false;
  const ok = applyDetail(preview.practiceSaveStressSample(d.dir, ce.input, ce.bruteStdout));
  if (ok) benchStressSaved.set(true);
  return ok;
}

/** Dismisses the stress result panel and returns to sample results. */
export function dismissStressResult() {
  batch(() => {
    benchStressReport.set(undefined);
    benchStressSaved.set(false);
    benchStressSetupOpen.set(false);
  });
}

function applyDetail(res: BenchDetailResultJs): boolean {
  if (!res.ok || !res.detail) {
    issue(res.error || t("bench.failed"), res.code ?? undefined);
    return false;
  }
  benchDetail.set(res.detail);
  return true;
}

/** Saves a sample (`name` undefined → a new one) and re-runs. */
export function saveSample(name: string | undefined, input: string, expected: string): boolean {
  const d = untracked(benchDetail);
  if (!d) return false;
  const ok = applyDetail(preview.practiceSaveSample(d.dir, name ?? null, input, expected));
  if (ok) void runBench(false);
  return ok;
}

export function deleteSample(name: string) {
  const d = untracked(benchDetail);
  if (!d) return;
  if (applyDetail(preview.practiceDeleteSample(d.dir, name))) {
    const r = untracked(benchReport);
    if (r) benchReport.set({ ...r, cases: r.cases.filter((c) => c.name !== name) });
  }
}

/** Changes the time and memory limits (ms, MB). Returns whether it saved. */
export function setLimits(timeLimitMs: number, memoryLimitMb: number): boolean {
  const d = untracked(benchDetail);
  if (!d) return false;
  const res = preview.practiceUpdateMeta(d.dir, { timeLimitMs, memoryLimitMb });
  if (!res.ok || !res.meta) {
    issue(res.error || t("bench.failed"), res.code ?? undefined);
    return false;
  }
  benchDetail.set({ ...d, meta: { ...d.meta, ...res.meta } });
  return true;
}

/** Changes the checker, then re-runs. */
export function setChecker(checker: string, opts?: { silent?: boolean }): { ok: boolean; code?: string } {
  const d = untracked(benchDetail);
  if (!d) return { ok: false };
  const res = preview.practiceUpdateMeta(d.dir, { checker });
  if (!res.ok || !res.meta) {
    if (!opts?.silent) issue(res.error || t("bench.failed"), res.code ?? undefined);
    return { ok: false, code: res.code ?? "invalid_checker" };
  }
  benchDetail.set({ ...d, meta: { ...d.meta, ...res.meta } });
  if (untracked(benchReport)) void runBench(false);
  return { ok: true };
}

/** Updates per-problem compile overrides (`null` clears an override to inherit global defaults). */
export function setCompileOverrides(patch: Pick<PracticeMetaPatchJs, "cppStd" | "defineLocal" | "extraFlagsRaw" | "usePch">): { ok: boolean; code?: string } {
  const d = untracked(benchDetail);
  if (!d) return { ok: false };
  const res = preview.practiceUpdateMeta(d.dir, patch);
  if (!res.ok || !res.meta) {
    return { ok: false, code: res.code ?? "invalid_compile_flags" };
  }
  benchDetail.set({ ...d, meta: res.meta });
  return { ok: true };
}

/** Resets all per-problem compile overrides back to global defaults. */
export function clearCompileOverrides(): boolean {
  const d = untracked(benchDetail);
  if (!d) return false;
  const res = preview.practiceUpdateMeta(d.dir, { clearCompileOverrides: true });
  if (!res.ok || !res.meta) {
    issue(res.error || t("bench.failed"), res.code ?? undefined);
    return false;
  }
  benchDetail.set({ ...d, meta: res.meta });
  return true;
}

/** 复制代码 is running (it compiles the trimmed file once). */
export const benchCopying = signal(false);
/** A quiet note under the result line: the last copy had to expand every snippet. */
export const benchNote = signal<string | undefined>(undefined);

export const benchBundlePreviewOpen = signal(false);
export const benchBundlePreviewLoading = signal(false);
export const benchBundlePreview = signal<PracticeBundleDataJs | undefined>(undefined);
export const benchBundlePreviewError = signal<string | undefined>(undefined);
let previewToken = 0;

export function closeBundledPreview() {
  previewToken++;
  batch(() => {
    benchBundlePreviewOpen.set(false);
    benchBundlePreviewLoading.set(false);
  });
}

/** Opens the bundled-code preview modal and loads the latest expanded single-file source. */
export async function openBundledPreview(): Promise<void> {
  const d = untracked(benchDetail);
  if (!d) return;
  const token = ++previewToken;
  batch(() => {
    benchBundlePreviewOpen.set(true);
    benchBundlePreviewLoading.set(true);
    benchBundlePreview.set(undefined);
    benchBundlePreviewError.set(undefined);
  });
  try {
    const res = await preview.practiceBundleAsync(d.dir);
    if (token !== previewToken) return;
    if (!res.ok || !res.bundle) {
      benchBundlePreviewError.set(res.error || t("bench.failed"));
      return;
    }
    benchBundlePreview.set(res.bundle);
  } finally {
    if (token === previewToken) benchBundlePreviewLoading.set(false);
  }
}

/** Copies the code currently shown in the preview modal without re-bundling. */
export async function copyBundledPreview(): Promise<boolean> {
  const data = untracked(benchBundlePreview);
  if (!data) return false;
  await Clipboard.writeText(data.code);
  return true;
}

/**
 * 复制代码: `main.cpp` as one file, with only the snippets it uses expanded (checked by
 * compiling once; when that fails, every snippet, and a note says so).
 */
export async function copyBundled(): Promise<boolean> {
  const d = untracked(benchDetail);
  if (!d || untracked(benchCopying)) return false;
  benchCopying.set(true);
  try {
    const res = await preview.practiceBundleAsync(d.dir);
    if (!res.ok || !res.bundle) {
      issue(res.error || t("bench.failed"), res.code ?? undefined);
      return false;
    }
    await Clipboard.writeText(res.bundle.code);
    benchNote.set(res.bundle.allSnippets ? t("bench.copiedAllSnippets") : undefined);
    return true;
  } finally {
    benchCopying.set(false);
  }
}

export function openInEditor(dir?: string, file?: string | null) {
  const target = dir ?? untracked(benchDetail)?.dir;
  if (!target) return;
  const res = preview.practiceOpenEditor(target, file ?? null);
  if (!res.ok) issue(res.error || t("bench.failed"));
}

/**
 * Writes the 做题 status. 已过 / 已补 pause the stopwatch. Returns whether it saved.
 */
export function setBenchStatus(status: PracticeStatus | "clear"): boolean {
  const d = untracked(benchDetail);
  const key = untracked(benchKey);
  if (!d || !key) return false;
  let ok: boolean;
  let error: string | null | undefined;
  if (untracked(benchContext).key || status === "clear" || status === "none") {
    const res = preview.trainingPracticeSetStatus(key, status === "none" ? "clear" : status);
    ok = res.ok;
    error = res.error;
  } else {
    const res = preview.practiceMark(d.dir, status);
    ok = res.ok;
    error = res.ok ? undefined : res.error;
  }
  if (!ok) {
    issue(error || t("training.practice.saveFailed"));
    return false;
  }
  const next = new Map(untracked(benchStatuses));
  if (status === "clear" || status === "none") next.delete(key.toLowerCase());
  else next.set(key.toLowerCase(), status);
  benchStatuses.set(next);
  if (status === "ac") pauseStopwatch();
  bumpPracticeRevision();
  return true;
}

/** Writes (or clears) the self-rated difficulty of this problem. Returns whether it saved. */
export function setBenchDifficulty(level: number | null): boolean {
  const key = untracked(benchKey);
  if (!key) return false;
  const res = preview.setTrainingDifficulty([key], level);
  if (!res.ok) {
    issue(res.error || t("training.practice.saveFailed"));
    return false;
  }
  const next = new Map(untracked(benchDifficulties));
  if (level == null) next.delete(key.toLowerCase());
  else next.set(key.toLowerCase(), level);
  benchDifficulties.set(next);
  bumpPracticeRevision();
  return true;
}

/** 笔记: the main window's 笔记, narrowed to this problem, with the time spent prefilled. */
export function openBenchNotes() {
  const key = untracked(benchKey);
  if (!key) return;
  pauseStopwatch();
  const secs = untracked(stopwatchSeconds);
  openNotes({ link: `problems:${key}`, body: secs > 0 ? t("bench.notesTime", { time: formatStopwatch(secs) }) : undefined });
  try {
    Window.get("main")?.focus();
  } catch {
    // Headless.
  }
}

// ── Formatting ───────────────────────────────────────────────────────────────

export function verdictTone(v: CaseVerdict): "ok" | "bad" | "warn" | "muted" {
  if (v === "AC" || v === "OK") return "ok";
  if (v === "TLE" || v === "MLE") return "warn";
  if (v === "NO_EXPECTED") return "muted";
  return "bad";
}

/** Case result by sample name (from the latest run). */
export function caseFor(report: RunReport | undefined, name: string): CaseResult | undefined {
  return report?.cases.find((c) => c.name === name);
}

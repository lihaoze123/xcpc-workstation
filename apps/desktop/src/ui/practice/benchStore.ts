// 做题工作台的共享状态 (Phase 11C)：主窗口的工作台和窄侧条小窗读写同一份信号，
// 所以两边的运行结果、停表和样例永远一致。所有磁盘操作都走 Rust Core。

import { batch, Clipboard, computed, signal, untracked } from "nsh";
import { Preview } from "xcpc-workstation/native";
import { t } from "../i18n";
import { practiceBenchDir, practiceBenchMark, preview } from "../store";
import { showToast } from "../Toast";

// ── Core DTOs ─────────────────────────────────────────────────────────────────

export interface PracticeMeta {
  title: string;
  url?: string | null;
  platform: string;
  contest?: string | null;
  index?: string | null;
  problem_key: string;
  time_limit_ms: number;
  memory_limit_mb: number;
  checker: string;
  elapsed_seconds: number;
}

export interface LocalPracticeEntry {
  dir: string;
  rel_path: string;
  group: string;
  meta: PracticeMeta;
  sample_count: number;
  has_main_cpp: boolean;
  has_stress: boolean;
  log_key: string;
}

export interface BenchSample {
  name: string;
  input: string;
  expected?: string | null;
}

export interface BenchDetail extends LocalPracticeEntry {
  samples: BenchSample[];
  source?: { text: string; hash: string } | null;
  has_brute: boolean;
  has_gen: boolean;
}

export type CaseVerdict = "AC" | "WA" | "PE" | "TLE" | "MLE" | "RE" | "CE" | "NO_EXPECTED" | string;

export interface DiffLine {
  kind: "equal" | "removed" | "added" | "changed" | string;
  expected_line?: number | null;
  actual_line?: number | null;
  expected?: string | null;
  actual?: string | null;
}

export interface CaseResult {
  index: number;
  name: string;
  verdict: CaseVerdict;
  cpu_time_ms: number;
  wall_time_ms: number;
  peak_memory_kib: number;
  exit_code?: number | null;
  signal?: number | null;
  input: string;
  expected?: string | null;
  stdout: string;
  stderr: string;
  checker_message: string;
  diff: DiffLine[];
}

export interface CompileFailure {
  stderr?: string;
  message?: string;
}

export interface RunReport {
  ok: boolean;
  verdict: CaseVerdict;
  sanitize: boolean;
  compile_stderr?: string;
  compile_error?: CompileFailure | null;
  total_cases: number;
  passed_cases: number;
  max_cpu_time_ms: number;
  max_memory_kib: number;
  cases: CaseResult[];
}

export interface StressReport {
  found_counterexample: boolean;
  timed_out: boolean;
  iterations_run: number;
  max_iterations: number;
  compile_error?: CompileFailure | null;
  counterexample?: {
    seed: number;
    verdict: string;
    input: string;
    solution_stdout: string;
    solution_stderr?: string;
    brute_stdout: string;
    diff?: DiffLine[];
  } | null;
}

type JsonRes = { ok: boolean; reportJson?: string | null; error?: string | null; code?: string | null };

export function parseRes<T>(res: JsonRes): { ok: true; data: T } | { ok: false; error: string; code?: string } {
  if (!res.ok) return { ok: false, error: res.error || t("bench.failed"), code: res.code ?? undefined };
  try {
    return { ok: true, data: JSON.parse(res.reportJson ?? "null") as T };
  } catch (e) {
    return { ok: false, error: String(e) };
  }
}

function issue(text: string) {
  showToast({ tone: "issues", text });
}

// ── State ────────────────────────────────────────────────────────────────────

export const benchDetail = signal<BenchDetail | undefined>(undefined);
export const benchReport = signal<RunReport | undefined>(undefined);
/** What is running now: a plain run, a sanitizer run, a stress test. */
export const benchBusy = signal<"run" | "asan" | "stress" | undefined>(undefined);
export const benchStress = signal<StressReport | undefined>(undefined);
/** Re-run samples whenever `main.cpp` is saved (default on). */
export const benchAutoRun = signal(true);
/** Where 「标为已过」 writes: a 做题 row's key and its done status, or the directory's own key. */
export const benchMarkTarget = practiceBenchMark;
/** Set once the problem is marked done in this session (shows 「记一笔复盘」). */
export const benchMarked = signal(false);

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
  preview.practiceUpdateMeta(d.dir, JSON.stringify({ elapsed_seconds: secs }));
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

export function resetStopwatch() {
  clearInterval(swTimer);
  swTimer = undefined;
  batch(() => {
    swStartedAt.set(undefined);
    swBase.set(0);
  });
  persistStopwatch();
}

// ── Loading ──────────────────────────────────────────────────────────────────

let loadedDir: string | undefined;
let watchToken = 0;

/** Leaves the workbench: saves the stopwatch and stops watching. */
export function closeBench() {
  pauseStopwatch();
  watchToken++;
  loadedDir = undefined;
  batch(() => {
    practiceBenchDir.set(undefined);
    benchDetail.set(undefined);
    benchReport.set(undefined);
    benchStress.set(undefined);
    benchMarkTarget.set(undefined);
    benchMarked.set(false);
  });
}

/**
 * Makes the workbench show `dir` (called when 训练 sees `practiceBenchDir` change). Loads the
 * detail, restores the stopwatch total, runs the samples once and starts watching saves.
 */
export function activateBench(dir: string | undefined) {
  if (dir === loadedDir) return;
  if (loadedDir !== undefined) pauseStopwatch();
  watchToken++;
  loadedDir = dir;
  if (!dir) return;
  const res = parseRes<BenchDetail>(preview.practiceDetail(dir));
  if (!res.ok) {
    issue(res.error);
    closeBench();
    return;
  }
  batch(() => {
    benchDetail.set(res.data);
    benchReport.set(undefined);
    benchStress.set(undefined);
    benchMarked.set(false);
    swStartedAt.set(undefined);
    swBase.set(res.data.meta.elapsed_seconds ?? 0);
  });
  swLastSaved = res.data.meta.elapsed_seconds ?? 0;
  if (res.data.samples.length > 0) void runBench(false);
  void watchSaves(dir, watchToken);
}

/** Reloads the detail (after an external change or a sample edit elsewhere). */
export function reloadBench() {
  const d = untracked(benchDetail);
  if (!d) return;
  const res = parseRes<BenchDetail>(preview.practiceDetail(d.dir));
  if (res.ok) benchDetail.set(res.data);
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
  benchBusy.set(sanitize ? "asan" : "run");
  try {
    const res = parseRes<RunReport>(await preview.practiceRunAsync(d.dir, sanitize));
    if (untracked(benchDetail)?.dir !== d.dir) return;
    if (res.ok) benchReport.set(res.data);
    else issue(res.error);
  } finally {
    benchBusy.set(undefined);
  }
}

function applyDetail(res: JsonRes): boolean {
  const parsed = parseRes<BenchDetail>(res);
  if (!parsed.ok) {
    issue(parsed.error);
    return false;
  }
  benchDetail.set(parsed.data);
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

export function updateMeta(patch: Partial<Pick<PracticeMeta, "checker" | "time_limit_ms" | "memory_limit_mb">>) {
  const d = untracked(benchDetail);
  if (!d) return;
  const res = parseRes<PracticeMeta>(preview.practiceUpdateMeta(d.dir, JSON.stringify(patch)));
  if (!res.ok) {
    issue(res.error);
    return;
  }
  benchDetail.set({ ...d, meta: { ...d.meta, ...res.data } });
  if (untracked(benchReport)) void runBench(false);
}

/** 复制展开版: expands snippet includes and copies the single file. */
export async function copyBundled(): Promise<boolean> {
  const d = untracked(benchDetail);
  if (!d) return false;
  const res = parseRes<{ code: string }>(preview.practiceBundle(d.dir));
  if (!res.ok) {
    issue(res.error);
    return false;
  }
  await Clipboard.writeText(res.data.code);
  return true;
}

export function openInEditor(file?: string) {
  const d = untracked(benchDetail);
  if (!d) return;
  const res = preview.practiceOpenEditor(d.dir, file ?? null);
  if (!res.ok) issue(res.error || t("bench.failed"));
}

export function openProblemPage() {
  const url = untracked(benchDetail)?.meta.url;
  if (!url) return;
  const res = Preview.openExternalUrl(url);
  if (!res.ok && res.error) issue(res.error);
}

/** 标为已过 / 已补: writes the status into 做题 and pauses the stopwatch. */
export function markDone(): boolean {
  const d = untracked(benchDetail);
  if (!d) return false;
  const target = untracked(benchMarkTarget);
  if (target) {
    const res = preview.trainingPracticeSetStatus(target.key, target.status);
    if (!res.ok) {
      issue(res.error || t("training.practice.saveFailed"));
      return false;
    }
  } else {
    const res = parseRes<{ log_key: string }>(preview.practiceMark(d.dir, "ac"));
    if (!res.ok) {
      issue(res.error);
      return false;
    }
  }
  pauseStopwatch();
  benchMarked.set(true);
  return true;
}

/** The note link for 「记一笔复盘」. */
export function benchNoteKey(): string | undefined {
  const d = untracked(benchDetail);
  if (!d) return undefined;
  return `problems:${untracked(benchMarkTarget)?.key ?? d.log_key}`;
}

/** Creates the stress starters when missing, then opens them in the editor. */
export function prepareStress() {
  const d = untracked(benchDetail);
  if (!d) return;
  if (!applyDetail(preview.practiceStressInit(d.dir))) return;
  openInEditor("stress/brute.cpp");
  openInEditor("stress/gen.cpp");
}

export async function runStress(maxIterations: number) {
  const d = untracked(benchDetail);
  if (!d || untracked(benchBusy)) return;
  benchBusy.set("stress");
  benchStress.set(undefined);
  try {
    const res = parseRes<StressReport>(await preview.practiceStressAsync(d.dir, maxIterations));
    if (untracked(benchDetail)?.dir !== d.dir) return;
    if (res.ok) benchStress.set(res.data);
    else issue(res.error);
  } finally {
    benchBusy.set(undefined);
  }
}

/** 加入样例: saves the stress counterexample (brute output as the answer). */
export function addCounterexample(): boolean {
  const ce = untracked(benchStress)?.counterexample;
  if (!ce) return false;
  const ok = saveSample(undefined, ce.input, ce.brute_stdout);
  if (ok) benchStress.set(undefined);
  return ok;
}

/** Saves the code box into `main.cpp`; returns the new hash, or `"conflict"`. */
export function saveSource(text: string, hash: string | undefined): "ok" | "conflict" | "error" {
  const d = untracked(benchDetail);
  if (!d) return "error";
  const res = parseRes<{ text: string; hash: string }>(preview.practiceSaveSource(d.dir, text, hash ?? null));
  if (!res.ok) {
    if (res.code === "conflict") return "conflict";
    issue(res.error);
    return "error";
  }
  benchDetail.set({ ...d, source: res.data });
  return "ok";
}

// ── Formatting ───────────────────────────────────────────────────────────────

export function formatMemory(kib: number): string {
  if (kib >= 1024) return `${(kib / 1024).toFixed(1)}MB`;
  return `${kib}KB`;
}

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

// Types & helpers for the Phase 4B Training space.
import { hexToOklch, oklchToHex } from "../oklch";
import { activeThemePalette } from "../theme";
import type { BoardMedal, VpSession } from "../info/types";


export type TimeWindow = "30d" | "90d" | "year" | "all";
export type TrainingTab = "overview" | "practice" | "progression";
export type ManualLogStatus = "ac" | "upsolved" | "attempted" | "todo";

export interface ProblemSourceItem {
  platform: string;
  id: string;
  url?: string | null;
}

export interface PlatformAccountMetric {
  platform: string;
  handle: string;
  rating?: number | null;
  max_rating?: number | null;
  rank?: string | null;
  solved_count: number;
  submission_count: number;
  updated_at?: string | null;
}

export interface TrainingKpi {
  today_ac: number;
  today_submissions: number;
  week_ac: number;
  week_submissions: number;
  month_ac: number;
  month_submissions: number;
  window_ac: number;
  window_submissions: number;
  total_ac: number;
  total_submissions: number;
  streak_days: number;
  longest_streak_days: number;
  unsolved_attempted_count: number;
  library_todo_count: number;
  library_attempted_count: number;
}

export interface HeatmapCell {
  date: string;
  ac_count: number;
  submission_count: number;
  max_rating?: number | null;
  max_priority?: number | null;
  top_problem_platform?: string | null;
  top_problem_key?: string | null;
  top_problem_title?: string | null;
  top_problem_raw_rating?: number | null;
  top_problem_label?: string | null;
  top_problem_label_en?: string | null;
  top_problem_color?: string | null;
}

export interface RatingPoint {
  contest_id: string;
  contest_name: string;
  rating_before?: number | null;
  rating_after: number;
  delta?: number | null;
  rank?: number | null;
  at: number;
}

export interface PlatformRatingSeries {
  platform: string;
  points: RatingPoint[];
}

export interface DifficultyTrendPoint {
  period: string;
  p25?: number | null;
  p75?: number | null;
  median?: number | null;
  ac_count: number;
  rated_ac_count: number;
}

export interface DifficultyBucket {
  label: string;
  min_rating?: number | null;
  max_rating?: number | null;
  ac_count: number;
}

export interface TagStat {
  tag: string;
  ac_count: number;
  avg_rating?: number | null;
}

export type SubmissionsSortBy = "submitted_at" | "priority_desc" | "priority_asc";

export interface SubmissionViewRow {
  platform: string;
  submission_id: string;
  handle: string;
  contest_id?: string | null;
  problem_index?: string | null;
  problem_key: string;
  /** `CF 165D` — Core's platform abbreviation + key. */
  display_key?: string;
  problem_title?: string | null;
  problem_url?: string | null;
  raw_rating?: number | null;
  normalized_rating?: number | null;
  effective_priority?: number | null;
  priority_overridden?: boolean;
  difficulty_label?: string | null;
  difficulty_label_en?: string | null;
  difficulty_color?: string | null;
  tags: string[];
  verdict: string;
  language?: string | null;
  submitted_at: number;
  attempt_count: number;
  solved: boolean;
  library_problem_id?: string | null;
}

export interface PlatformTierCount {
  value: number;
  label: string;
  label_en?: string | null;
  color: string;
  ac_count: number;
}

export interface PlatformDifficultyStats {
  platform: string;
  kind: "rating" | "tiers";
  trend?: DifficultyTrendPoint[];
  buckets?: DifficultyBucket[];
  tier_distribution?: PlatformTierCount[];
}

export interface WorkspaceBacklogItem {
  problem_id: string;
  title: string;
  status: string;
  rating?: number | null;
  tags: string[];
  sources?: ProblemSourceItem[];
}

export interface TrainingDashboardData {
  window: TimeWindow;
  last_synced_at?: string | null;
  has_local_records?: boolean;
  local_solved_count?: number;
  accounts: PlatformAccountMetric[];
  kpi: TrainingKpi;
  available_years: number[];
  heatmap_year: number;
  heatmap: HeatmapCell[];
  rating_series: PlatformRatingSeries[];
  difficulty_trend: DifficultyTrendPoint[];
  difficulty_buckets: DifficultyBucket[];
  platform_difficulty?: PlatformDifficultyStats[];
  tag_distribution: TagStat[];
  unsolved_problems: SubmissionViewRow[];
  workspace_backlog: WorkspaceBacklogItem[];
}

export interface ContestCalendarItem {
  platform: string;
  contest_id: string;
  name: string;
  start_time: number;
  duration_sec: number;
  end_time: number;
  status: "running" | "upcoming" | "finished" | string;
  url?: string | null;
  updated_at: string;
}

export interface SubmissionsPage {
  total: number;
  offset: number;
  limit: number;
  items: SubmissionViewRow[];
}

export interface SubmissionsFilter {
  platform: string;
  verdict: string;
  unsolvedOnly: boolean;
  minRating: number | null;
  maxRating: number | null;
  tag: string;
  search: string;
  sortBy: SubmissionsSortBy;
}

export const DEFAULT_SUBMISSIONS_FILTER: SubmissionsFilter = {
  platform: "",
  verdict: "",
  unsolvedOnly: false,
  minRating: null,
  maxRating: null,
  tag: "",
  search: "",
  sortBy: "submitted_at",
};

/** Returns true when any submission filter (beyond raw mode) is active. */
export function hasActiveSubmissionsFilter(f: SubmissionsFilter): boolean {
  return (
    f.platform !== "" ||
    f.verdict !== "" ||
    f.unsolvedOnly ||
    f.minRating !== null ||
    f.maxRating !== null ||
    f.tag !== "" ||
    f.search.trim() !== "" ||
    f.sortBy !== "submitted_at"
  );
}

/** Builds a submissions filter when drilling down from a difficulty bucket bar on Overview. */
export function drilldownFromBucket(bucket: DifficultyBucket, platform?: string): SubmissionsFilter {
  return {
    ...DEFAULT_SUBMISSIONS_FILTER,
    platform: platform ?? "",
    verdict: "AC",
    minRating: bucket.min_rating ?? null,
    maxRating: bucket.max_rating ?? null,
  };
}

/**
 * Splits a submission row into its gray key column (`CF 165D`, from Core) and a title that
 * repeats neither the key nor the contest letter (`D. Beard Graph` -> `Beard Graph`, P-1).
 */
export function formatSubmissionTitle(
  row: Pick<SubmissionViewRow, "problem_key" | "problem_title" | "display_key">,
): { key: string; title: string } {
  const rawKey = (row.problem_key ?? "").trim();
  let key = (row.display_key ?? "").trim() || rawKey;
  let title = (row.problem_title ?? "").trim();
  // Manual records may carry `CF 165D - Beard Graph` as their key: split it into key and title.
  const joined = /^(.+?)\s+[-–—]\s+(.+)$/.exec(key);
  if (joined && (!title || title.toLowerCase().startsWith(joined[1].toLowerCase()))) {
    key = joined[1];
    title = joined[2];
  }
  for (const k of [key, rawKey]) {
    if (k && title.toLowerCase().startsWith(k.toLowerCase())) {
      title = title.slice(k.length).replace(/^[\s.:：\-–—]+/, "");
    }
  }
  title = title.replace(/^[A-Z][0-9]?\.\s+/, "");
  return { key, title: title || rawKey };
}

/** `MM-DD HH:mm` within the current year, `YYYY-MM-DD HH:mm` otherwise (P-1). */
export function formatSubmissionTime(unixSec: number, now: Date = new Date()): string {
  const full = formatUnixDateTime(unixSec);
  if (!full) return "";
  return new Date(unixSec * 1000).getFullYear() === now.getFullYear() ? full.slice(5) : full;
}

/** Builds a submissions filter when drilling down from a tag bar on Overview. */
export function drilldownFromTag(tag: string): SubmissionsFilter {
  return {
    ...DEFAULT_SUBMISSIONS_FILTER,
    verdict: "AC",
    tag,
  };
}

// ── Platform & verdict formatting ────────────────────────────────────────────

const registeredPlatformNames = new Map<string, string>();

/**
 * Registers plugin-declared display names (preferring `[oj].short_name` or manifest `name`)
 * so unknown/third-party OJ platforms render with their real casing instead of a naive capitalize fallback.
 */
export function registerPlatformDisplayNames(
  entries: readonly { id: string; name?: string | null; short_name?: string | null }[],
): void {
  for (const entry of entries) {
    const key = entry.id.trim().toLowerCase();
    if (!key) continue;
    const label = (entry.short_name || entry.name || "").trim();
    if (label) {
      registeredPlatformNames.set(key, label);
    }
  }
}

export function platformDisplayName(platform: string, isEn = false): string {
  const key = platform.trim().toLowerCase();
  switch (key) {
    case "local":
      return isEn ? "Local" : "本地";
    case "codeforces":
      return "Codeforces";
    case "atcoder":
      return "AtCoder";
    case "luogu":
      return isEn ? "Luogu" : "洛谷";
    case "nowcoder":
      return isEn ? "NowCoder" : "牛客";
    case "qoj":
      return "QOJ";
    case "uoj":
      return "UOJ";
    case "loj":
      return "LOJ";
    case "vjudge":
      return "VJudge";
    case "hdu":
      return "HDU";
    case "poj":
      return "POJ";
    case "uva":
      return "UVA";
    default: {
      const registered = registeredPlatformNames.get(key);
      if (registered) return registered;
      return platform ? platform.charAt(0).toUpperCase() + platform.slice(1) : "";
    }
  }
}

export type VerdictTone = "ac" | "wa" | "tle" | "attempted" | "todo" | "other";

export function verdictTone(verdict: string): VerdictTone {
  const v = verdict.trim().toUpperCase();
  if (v === "AC" || v === "OK") return "ac";
  if (v === "WA" || v === "RE" || v === "CE") return "wa";
  if (v === "TLE" || v === "MLE" || v === "ILE") return "tle";
  if (v === "ATTEMPTED") return "attempted";
  if (v === "TODO") return "todo";
  return "other";
}

export function verdictDisplayLabel(verdict: string, isEn = false): string {
  const v = verdict.trim().toUpperCase();
  if (v === "ATTEMPTED") return isEn ? "Attempted" : "尝试中";
  if (v === "TODO") return isEn ? "Todo" : "待补";
  return verdict;
}

export function formatIsoDateShort(iso: string | null | undefined): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
}

// ── Algorithm tag localization (zh-CN concise labels) ────────────────────────

const TAG_ZH_LABELS: Record<string, string> = {
  dp: "动态规划",
  "dynamic programming": "动态规划",
  graphs: "图论",
  graph: "图论",
  trees: "树",
  tree: "树",
  math: "数学",
  "data structures": "数据结构",
  greedy: "贪心",
  strings: "字符串",
  string: "字符串",
  "binary search": "二分",
  implementation: "模拟",
  simulation: "模拟",
  "constructive algorithms": "构造",
  constructive: "构造",
  "number theory": "数论",
  combinatorics: "组合数学",
  geometry: "几何",
  flows: "网络流",
  "network flow": "网络流",
  bitmasks: "位运算",
  "dfs and similar": "搜索",
  search: "搜索",
  dfs: "深度优先搜索",
  bfs: "广度优先搜索",
  "two pointers": "双指针",
  "2-pointers": "双指针",
  sortings: "排序",
  sorting: "排序",
  "brute force": "暴力",
  "shortest paths": "最短路",
  dsu: "并查集",
  "union find": "并查集",
  games: "博弈",
  probabilities: "概率",
  probability: "概率",
  "divide and conquer": "分治",
  interactive: "交互",
  hashing: "哈希",
  matrices: "矩阵",
  fft: "FFT",
  ntt: "NTT",
  "graph matchings": "图匹配",
  "bipartite matching": "二分图匹配",
  "string suffix structures": "后缀结构",
  "suffix array": "后缀数组",
  "ternary search": "三分",
  "meet-in-the-middle": "折半搜索",
  "2-sat": "2-SAT",
  "chinese remainder theorem": "中国剩余定理",
  "expression parsing": "表达式解析",
  schedules: "调度",
  "segment tree": "线段树",
  "fenwick tree": "树状数组",
  lca: "最近公共祖先",
  scc: "强连通分量",
  mst: "最小生成树",
  "topological sort": "拓扑排序",
  trie: "字典树",
  kmp: "KMP",
  "prefix sum": "前缀和",
  "difference array": "差分",
  discretization: "离散化",
  "monotonic stack": "单调栈",
  "monotonic queue": "单调队列",
  heap: "堆",
  knapsack: "背包",
  "interval dp": "区间 DP",
  "tree dp": "树形 DP",
  "bitmask dp": "状压 DP",
  "digit dp": "数位 DP",
  "convex hull": "凸包",
  "gaussian elimination": "高斯消元",
  "linear basis": "线性基",
  "inclusion-exclusion": "容斥原理",
  "heavy-light decomposition": "重链剖分",
  "centroid decomposition": "点分治",
  "mo's algorithm": "莫队",
  recursion: "递归",
  communication: "通信",
  "output only": "提交答案",
  "output-only": "提交答案",
  polynomials: "多项式",
  polynomial: "多项式",
  sqrt: "根号分治",
  "sqrt decomposition": "根号分治",
  bitsets: "Bitset",
  bitset: "Bitset",
  backtracking: "回溯",
  memoization: "记忆化搜索",
  random: "随机化",
  randomized: "随机化",
  offline: "离线算法",
  "sliding window": "滑动窗口",
  "sweep line": "扫描线",
  "sweeping line": "扫描线",
  "line sweep": "扫描线",
  "binary indexed tree": "树状数组",
  "suffix automaton": "后缀自动机",
  sam: "后缀自动机",
  "ac automaton": "AC 自动机",
  "game theory": "博弈论",
  expectation: "期望",
  "ad-hoc": "思维",
  "ad hoc": "思维",
  adhoc: "思维",
};

/** Returns true for raw internal OJ tags (such as Codeforces `*special`) that should be hidden in UI. */
export function isHiddenInternalTag(tag: string): boolean {
  const trimmed = tag.trim().toLowerCase();
  return trimmed === "" || trimmed.startsWith("*");
}

/** Translates common OJ algorithm tags to concise Chinese in zh-CN; falls back to raw tag. */
export function formatTagLabel(tag: string, isEn = false): string {
  if (isEn) return tag;
  const key = tag.trim().toLowerCase();
  return TAG_ZH_LABELS[key] ?? tag;
}

/** Generates clean round Y-axis tick values covering `[minY, maxY]` (including 3000+). */
export function niceRatingTicks(minY: number, maxY: number): number[] {
  const span = Math.max(200, maxY - minY);
  const step = span <= 800 ? 200 : span <= 1600 ? 400 : 500;
  const first = Math.ceil(minY / step) * step;
  const ticks: number[] = [];
  for (let v = first; v <= maxY; v += step) {
    ticks.push(v);
  }
  return ticks;
}

// ── Rolling 12-month dual-mode heatmap grid builder ──────────────────────────

export interface HeatmapGridDay {
  date: string;
  weekIndex: number;
  dayOfWeek: number; // 0 = Mon .. 6 = Sun
  month: number; // 1..12
  acCount: number;
  submissionCount: number;
  maxRating: number | null;
  maxPriority?: number | null;
  topProblemPlatform?: string | null;
  topProblemKey?: string | null;
  topProblemTitle?: string | null;
  topProblemRawRating?: number | null;
  topProblemLabel?: string | null;
  topProblemLabelEn?: string | null;
  topProblemColor?: string | null;
}

export interface HeatmapGrid {
  weeks: number;
  days: HeatmapGridDay[];
  monthStarts: { month: number; weekIndex: number }[];
}

function pad2(n: number): string {
  return n < 10 ? `0${n}` : String(n);
}

/**
 * Builds a rolling 12-month calendar grid (Monday-start weeks, row 0 = Monday, 53 columns
 * ending on `endDate` / today) merged with sparse `HeatmapCell`s.
 */
export function buildRollingHeatmapGrid(
  cells: readonly HeatmapCell[],
  endDate: Date = new Date(),
): HeatmapGrid {
  const byDate = new Map<string, HeatmapCell>();
  for (const c of cells) byDate.set(c.date, c);

  const endUtc = Date.UTC(endDate.getFullYear(), endDate.getMonth(), endDate.getDate());
  const endDow = (new Date(endUtc).getUTCDay() + 6) % 7; // 0 = Mon .. 6 = Sun
  const totalDays = 52 * 7 + endDow + 1; // 365..371 days -> always 53 weeks (col 0..52)
  const startUtc = endUtc - (totalDays - 1) * 86_400_000;

  const days: HeatmapGridDay[] = [];
  const monthStarts: { month: number; weekIndex: number }[] = [];

  for (let i = 0; i < totalDays; i++) {
    const dt = new Date(startUtc + i * 86_400_000);
    const y = dt.getUTCFullYear();
    const m = dt.getUTCMonth() + 1;
    const d = dt.getUTCDate();
    const date = `${y}-${pad2(m)}-${pad2(d)}`;
    const weekIndex = Math.floor(i / 7);
    const dayOfWeek = i % 7;
    if (d === 1) {
      monthStarts.push({ month: m, weekIndex });
    }
    const cell = byDate.get(date);
    days.push({
      date,
      weekIndex,
      dayOfWeek,
      month: m,
      acCount: cell?.ac_count ?? 0,
      submissionCount: cell?.submission_count ?? 0,
      maxRating: cell?.max_rating ?? null,
      maxPriority: cell?.max_priority ?? null,
      topProblemPlatform: cell?.top_problem_platform ?? null,
      topProblemKey: cell?.top_problem_key ?? null,
      topProblemTitle: cell?.top_problem_title ?? null,
      topProblemRawRating: cell?.top_problem_raw_rating ?? null,
      topProblemLabel: cell?.top_problem_label ?? null,
      topProblemLabelEn: cell?.top_problem_label_en ?? null,
      topProblemColor: cell?.top_problem_color ?? null,
    });
  }

  const weeks = days.length > 0 ? days[days.length - 1].weekIndex + 1 : 53;
  return { weeks, days, monthStarts };
}

// Fallback 5-step teal-blue scale (§3.4); dynamically derived in OKLCH from `activeThemePalette()` below.
const COUNT_PALETTE_LIGHT = ["#EFEFF1", "#CBE5EE", "#7DC0D6", "#2B92B3", "#0B6989"];
const COUNT_PALETTE_DARK = ["#1B1B1F", "#113B4A", "#13617C", "#1689B0", "#45C4E8"];

function buildHeatmapPalette(dark: boolean): readonly string[] {
  const pal = activeThemePalette();
  if (dark) {
    const empty = pal.dark.muted ?? COUNT_PALETTE_DARK[0];
    const anchor = pal.dark.ring ?? "#249AC2";
    const base = hexToOklch(anchor);
    if (!base) return COUNT_PALETTE_DARK;
    const lowL = 0.33;
    const topL = Math.max(0.74, base.l);
    return [
      empty,
      oklchToHex({ l: lowL, c: base.c * 0.45, h: base.h }),
      oklchToHex({ l: lowL + (topL - lowL) * 0.33, c: base.c * 0.72, h: base.h }),
      oklchToHex({ l: lowL + (topL - lowL) * 0.66, c: base.c * 0.92, h: base.h }),
      oklchToHex({ l: topL, c: base.c, h: base.h }),
    ];
  }
  const empty = pal.light.muted ?? COUNT_PALETTE_LIGHT[0];
  const anchor = pal.light.primary ?? "#0B6989";
  const base = hexToOklch(anchor);
  if (!base) return COUNT_PALETTE_LIGHT;
  const hiL = 0.9;
  const loL = base.l;
  return [
    empty,
    oklchToHex({ l: hiL, c: base.c * 0.35, h: base.h }),
    oklchToHex({ l: loL + (hiL - loL) * 0.67, c: base.c * 0.7, h: base.h }),
    oklchToHex({ l: loL + (hiL - loL) * 0.33, c: base.c * 0.92, h: base.h }),
    anchor.toUpperCase(),
  ];
}

/** Nearest-rank percentile of an ascending list. */
function percentileOf(sorted: readonly number[], p: number): number {
  if (sorted.length === 0) return 0;
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil(p * sorted.length) - 1));
  return sorted[idx];
}

/**
 * Adaptive level boundaries (O-4): P25 / P50 / P75 of the AC counts on active days in the grid
 * (the past year), so the scale follows the person's own rhythm.
 */
export function heatmapThresholds(days: readonly { acCount: number }[]): [number, number, number] {
  const active = days.map((d) => d.acCount).filter((n) => n > 0).sort((a, b) => a - b);
  return [percentileOf(active, 0.25), percentileOf(active, 0.5), percentileOf(active, 0.75)];
}

/** The 0–4 level of a day: 0 = no AC, then one step past each boundary it exceeds. */
export function heatmapLevel(acCount: number, thresholds: readonly [number, number, number]): number {
  if (acCount <= 0) return 0;
  return 1 + thresholds.filter((t) => acCount > t).length;
}

/** The fill color for a heatmap level (0–4), dynamically derived from the active theme preset. */
export function heatmapLevelColor(level: number, dark: boolean): string {
  const palette = buildHeatmapPalette(dark);
  return palette[Math.max(0, Math.min(4, level))];
}

// ── Time formatting ──────────────────────────────────────────────────────────

export function formatUnixDateTime(unixSec: number): string {
  if (!Number.isFinite(unixSec) || unixSec <= 0) return "";
  const d = new Date(unixSec * 1000);
  if (Number.isNaN(d.getTime())) return "";
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

const WEEKDAYS_ZH = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"] as const;
const WEEKDAYS_EN = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] as const;

export function formatContestStartBrief(unixSec: number, isEn = false): string {
  if (!Number.isFinite(unixSec) || unixSec <= 0) return "";
  const d = new Date(unixSec * 1000);
  if (Number.isNaN(d.getTime())) return "";
  const wd = (isEn ? WEEKDAYS_EN : WEEKDAYS_ZH)[d.getDay()];
  return `${wd} ${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

export function formatDuration(durationSec: number, isEn = false): string {
  const mins = Math.max(0, Math.round(durationSec / 60));
  const totalHours = Math.floor(mins / 60);
  const remMins = mins % 60;
  if (totalHours >= 48) {
    const days = Math.floor(totalHours / 24);
    const remHours = totalHours % 24;
    if (isEn) {
      return remHours === 0 ? `${days}d` : `${days}d ${remHours}h`;
    }
    return remHours === 0 ? `${days} 天` : `${days} 天 ${remHours} 小时`;
  }
  if (isEn) {
    if (totalHours === 0) return `${remMins}m`;
    if (remMins === 0) return `${totalHours}h`;
    return `${totalHours}h ${remMins}m`;
  }
  if (totalHours === 0) return `${remMins} 分`;
  if (remMins === 0) return `${totalHours} 小时`;
  return `${totalHours} 小时 ${remMins} 分`;
}

export function formatCountdown(targetUnixSec: number, nowUnixSec: number, isEn = false): string {
  const diff = Math.max(0, Math.floor(targetUnixSec - nowUnixSec));
  const days = Math.floor(diff / 86_400);
  const hours = Math.floor((diff % 86_400) / 3_600);
  const mins = Math.floor((diff % 3_600) / 60);
  if (isEn) {
    if (days > 0) return hours > 0 ? `${days}d ${hours}h` : `${days}d`;
    if (hours > 0) return mins > 0 ? `${hours}h ${mins}m` : `${hours}h`;
    return `${Math.max(1, mins)}m`;
  }
  if (days > 0) return `${days} 天`;
  if (hours > 0) return mins > 0 ? `${hours} 小时 ${mins} 分` : `${hours} 小时`;
  return `${Math.max(1, mins)} 分`;
}

export type ContestTimeGroup = "today" | "thisWeek" | "later" | "finished";

export interface GroupedContests {
  group: ContestTimeGroup;
  items: ContestCalendarItem[];
}

/** Groups contests into Today / This Week / Later / Finished buckets using local calendar boundaries. */
export function groupContestsByTime(
  contests: readonly ContestCalendarItem[],
  nowUnixSec: number,
): GroupedContests[] {
  const nowDate = new Date(nowUnixSec * 1000);
  const startOfToday = new Date(nowDate.getFullYear(), nowDate.getMonth(), nowDate.getDate()).getTime() / 1000;
  const endOfToday = startOfToday + 86_400;
  const endOfWeek = startOfToday + 7 * 86_400;

  const buckets: Record<ContestTimeGroup, ContestCalendarItem[]> = {
    today: [],
    thisWeek: [],
    later: [],
    finished: [],
  };

  for (const c of contests) {
    if (c.status === "finished") {
      buckets.finished.push(c);
    } else if (c.status === "running" || c.start_time < endOfToday) {
      buckets.today.push(c);
    } else if (c.start_time < endOfWeek) {
      buckets.thisWeek.push(c);
    } else {
      buckets.later.push(c);
    }
  }

  const order: ContestTimeGroup[] = ["today", "thisWeek", "later", "finished"];
  return order
    .filter((g) => buckets[g].length > 0)
    .map((group) => ({ group, items: buckets[group] }));
}

export function formatSyncTimestamp(iso: string | null | undefined, neverText: string): string {
  if (!iso) return neverText;
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

// ── 训练 → 做题 (Phase 10 §2) ────────────────────────────────────────────────

/** A problem's status in 做题 (`none` only before it enters). */
export type PracticeStatus = "none" | "todo" | "attempted" | "ac" | "upsolved";

/** A problem added to 做题 by hand (or from 提交 / 题单 / 技能树 / 正式赛补题). */
export interface PracticeLogItem {
  key: string;
  platform: string;
  problem_key: string;
  title?: string | null;
  url?: string | null;
  rating?: number | null;
  library_problem_id?: string | null;
  status: PracticeStatus;
  added_at: number;
  updated_at: number;
  contest_id?: string | null;
  contest_name?: string | null;
}

/** One official OJ contest imported for upsolving (Phase 10.5 §2.2). */
export interface PracticeContestGroup {
  /** Stable group key: `contest:<platform>:<contest_id>`. */
  key: string;
  platform: string;
  contest_id: string;
  title: string;
  done: number;
  total: number;
  problems: PracticeLogItem[];
  updated_at: number;
}

/** Result returned by `trainingBindContest` (Phase 10.5 §1.4). */
export interface BindContestReport {
  matched: number;
  total: number;
  unmatched_labels: string[];
  binding?: unknown;
}

/** One unsolved problem inside a recent official contest (Phase 10.5 §2.2). */
export interface RecentContestProblem {
  platform: string;
  problem_key: string;
  title?: string | null;
  url?: string | null;
  raw_rating?: number | null;
  difficulty_label?: string | null;
  difficulty_label_en?: string | null;
  difficulty_color?: string | null;
}

/** One recent official OJ contest with unsolved problems (Phase 10.5 §2.2). */
export interface RecentOfficialContest {
  platform: string;
  contest_id: string;
  contest_name: string;
  at: number;
  date: string;
  solved_count: number;
  unsolved_count: number;
  unsolved_problems: RecentContestProblem[];
}

/** Result returned by `trainingImportContestUpsolve` (Phase 10.5 §2.2). */
export interface ImportContestUpsolveResult {
  key: string;
  platform: string;
  contest_id: string;
  contest_name: string;
  imported: number;
  skipped: number;
}

/** One problem of a VP'd contest. */
export interface PracticeBoardProblem {
  /** `board:<contest_id>/<label>`. */
  key: string;
  label: string;
  index: number;
  status: PracticeStatus;
  solved_count?: number | null;
  url?: string | null;
  platform?: string | null;
  problem_key?: string | null;
  title?: string | null;
  rating?: number | null;
  difficulty_label?: string | null;
  difficulty_label_en?: string | null;
  difficulty_color?: string | null;
  manual_binding: boolean;
  /** What the VP runs alone say (restoring a removed problem writes this back). */
  vp_status: PracticeStatus;
}

/** One VP'd contest: all its VPs share the problems' status. */
export interface PracticeVpGroup {
  contest_id: string;
  title: string;
  short_title?: string | null;
  session: VpSession;
  active: boolean;
  duration_seconds: number;
  final_rank?: number | null;
  final_medal?: BoardMedal | null;
  done: number;
  total: number;
  binding_url?: string | null;
  problems: PracticeBoardProblem[];
  /** In-contest AC problems for unfinished VP groups (Phase 10.5 §2.1). */
  in_contest_ac?: PracticeBoardProblem[];
  /** Problems removed from this round: in neither `done` nor `total`. */
  removed: PracticeBoardProblem[];
  /** Unix seconds of the round's latest activity. */
  updated_at: number;
}

export interface PracticeView {
  vp_groups: PracticeVpGroup[];
  contest_groups?: PracticeContestGroup[];
  loose: PracticeLogItem[];
  done: PracticeLogItem[];
  /** A loose Codeforces / AtCoder problem's contest, by its key (Phase 11C 第五轮批 3). */
  derived_contests?: Record<string, DerivedContest>;
  /** The user's own groups, in sidebar order; keys are lowercase 做题 keys. */
  custom_groups?: PracticeCustomGroup[];
}

export interface DerivedContest {
  /** `contest:<platform>:<contest_id>`, the same key as an imported contest group. */
  key: string;
  platform: string;
  contest_id: string;
  title: string;
}

export interface PracticeCustomGroup {
  name: string;
  keys: string[];
}

export function isPracticeDone(status: PracticeStatus): boolean {
  return status === "ac" || status === "upsolved";
}

/** Canonical lowercase key for matching problems across 提交 / 题单 / 做题. */
export function practiceCanonicalKey(
  platform: string | null | undefined,
  problemKey: string | null | undefined,
  libraryProblemId?: string | null,
): string | null {
  const p = (platform ?? "").trim().toLowerCase();
  const k = (problemKey ?? "").trim().toLowerCase();
  if (p && k) return `${p}:${k}`;
  const lid = (libraryProblemId ?? "").trim().toLowerCase();
  if (lid) return `local:${lid}`;
  return null;
}

/** Set of lowercase keys currently open in 「做题」 (for 「已在做题」 deduplication, Phase 10.5 §1.5). */
export function collectInPracticeKeys(view: PracticeView | undefined): ReadonlySet<string> {
  const set = new Set<string>();
  if (!view) return set;
  const addItem = (it: PracticeLogItem) => {
    if (isPracticeDone(it.status)) return;
    set.add(it.key.trim().toLowerCase());
    const ck = practiceCanonicalKey(it.platform, it.problem_key, it.library_problem_id);
    if (ck) set.add(ck);
  };
  for (const it of view.loose) addItem(it);
  for (const cg of view.contest_groups ?? []) {
    for (const it of cg.problems) addItem(it);
  }
  for (const vp of view.vp_groups) {
    for (const p of vp.problems) {
      if (isPracticeDone(p.status)) continue;
      set.add(p.key.trim().toLowerCase());
      const ck = practiceCanonicalKey(p.platform, p.problem_key);
      if (ck) set.add(ck);
    }
  }
  return set;
}

/** Case-insensitive match of the search box against a problem's visible text. */
export function practiceMatches(query: string, ...texts: (string | null | undefined)[]): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  return texts.some((s) => (s ?? "").toLowerCase().includes(q));
}

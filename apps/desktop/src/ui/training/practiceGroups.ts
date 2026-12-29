// 训练 → 做题 → 题目 (Phase 11C 第六轮): one flat list of entries, grouped only when the user asks.
// - Every VP problem, imported / received contest problem and loose problem becomes one entry.
// - 「分组方式」: 无 (default; newest activity first, ties by code), 分组 (the user's own groups,
//   then 「未分组」), 来源 (platform), 比赛 (one round = platform + contest id; sheets get their
//   own section; the rest 「未加入比赛」), 难度 (5 self-rated levels, then 「未评定」). No automatic groups.

import { asDifficulty, DIFFICULTY_LEVELS, difficultyLabel } from "../logic";
import { isManualPlatform, problemIdentity } from "./problemIdentity";
import type { PracticeCustomGroup, PracticeStatus, PracticeView } from "./types";
import { isPracticeDone } from "./types";

export type PracticeGroupBy = "none" | "group" | "platform" | "contest" | "difficulty";
export const PRACTICE_GROUP_BY: readonly PracticeGroupBy[] = ["none", "group", "platform", "contest", "difficulty"];
export function isPracticeGroupBy(v: string | null | undefined): v is PracticeGroupBy {
  return (PRACTICE_GROUP_BY as readonly string[]).includes(v ?? "");
}

export type PracticeFilter = "todo" | "done" | "all";

export interface PracticeEntry {
  /** The 做题 key: status, selection and notes (`problems:<key>`). */
  key: string;
  status: PracticeStatus;
  title: string | null;
  url: string | null;
  /** Lowercase platform; `null` for problems typed by hand. */
  platform: string | null;
  problemKey: string | null;
  /** Self-rated difficulty (1..5), else the matching library problem's. */
  difficulty: number | null;
  libraryProblemId: string | null;
  /** Unix seconds of the latest activity (added, status change, synced submission). */
  activity: number;
  /** `CF 2025D`, `ABC350 A`, `洛谷 P4719`. */
  code: string;
  /** The code without the platform: `2025D`, `ABC350 A`, `P4719`. */
  bareCode: string;
  /** The problem's index inside its contest (`A`, `D1`), else the bare code. */
  index: string;
  /** True for manual / custom / local problems with no OJ platform prefix. */
  isManual?: boolean;
  /** Raw slug/key for tooltip or copy path on manual problems. */
  slug?: string;
  contest?: { key: string; title: string; platform: string };
  sheet?: string;
  /** True for optional items in a ProblemSheet (S1). */
  optional?: boolean;
  /** A VP problem: its round, for 「打开榜单」 and 「编辑链接」. */
  vp?: { contestId: string; sessionId: string; label: string; manualBinding: boolean; bindingUrl: string | null };
  /** Upsolving (a VP or contest round): 「已补」 comes first in the practice window. */
  upsolve: boolean;
  /** What the practice window opens: a URL, `<platform>:<key>` or `vp:<contest>/<label>`. */
  openTarget: string;
}

export interface PracticeSection {
  key: string;
  title: string;
  /** 比赛: the round's platform, shown weak after the title. */
  platform?: string;
  /** 分组: the user's group name (rename / delete on right-click). */
  groupName?: string;
  entries: PracticeEntry[];
}

/** `{code, bare}` for a platform problem key using Core's platform display table (§2.5). */
export function problemCode(platform: string | null | undefined, problemKey: string | null | undefined, isEn = false): { code: string; bare: string } {
  if (isManualPlatform(platform)) return { code: "", bare: "" };
  const id = problemIdentity({ platform, problemKey, isEn });
  return { code: id.code, bare: id.bareCode };
}

/** The index of `problemKey` inside contest `contestId` (`2025D` in 2025 → `D`; `abc350_f` → `F`). */
export function indexInContest(problemKey: string, contestId: string | null | undefined): string {
  const k = problemKey.trim();
  const c = (contestId ?? "").trim();
  if (c && k.toLowerCase().startsWith(c.toLowerCase()) && k.length > c.length) {
    const rest = k.slice(c.length).replace(/^[_/\-\s]+/, "");
    if (rest) return rest.toUpperCase();
  }
  return k;
}

const byCode = (a: PracticeEntry, b: PracticeEntry) => a.code.localeCompare(b.code, undefined, { numeric: true });
const byIndex = (a: PracticeEntry, b: PracticeEntry) =>
  a.index.localeCompare(b.index, undefined, { numeric: true }) || byCode(a, b);
/** Newest activity first; one batch (same second) in code order, so a received round reads A B C. */
export const byActivity = (a: PracticeEntry, b: PracticeEntry) => b.activity - a.activity || byCode(a, b);

/** Every problem in 做题 as one entry. */
export function practiceEntries(view: PracticeView | undefined, opts: { sheetOf?: (key: string) => string | undefined; isEn?: boolean } = {}): PracticeEntry[] {
  if (!view) return [];
  const isEn = opts.isEn ?? false;
  const derived = view.derivedContests ?? {};
  // A round's title: the imported / received name, else the VP's, else the synced or fallback one.
  const titles = new Map<string, string>();
  for (const c of view.contestGroups ?? []) titles.set(c.key, c.title);
  const out: PracticeEntry[] = [];

  for (const g of view.vpGroups) {
    for (const p of g.problems) {
      const d = derived[p.key];
      const contestKey = d?.key ?? `board:${g.contestId}`;
      if (!titles.has(contestKey)) titles.set(contestKey, g.shortTitle || g.title);
      const id = problemIdentity({ platform: p.platform, problemKey: p.problemKey, title: p.title, slug: p.key, isEn });
      const prefix = (g.shortTitle || "").trim();
      out.push({
        key: p.key,
        status: p.status as PracticeStatus,
        title: id.isManual ? (p.title ?? null) : (id.title || null),
        url: p.url ?? null,
        platform: id.isManual ? null : (p.platform ?? null),
        problemKey: id.isManual ? null : (p.problemKey ?? null),
        difficulty: p.difficulty ?? null,
        libraryProblemId: null,
        activity: g.updatedAt,
        code: id.code || (prefix ? `${prefix} ${p.label}` : p.label),
        bareCode: id.bareCode || (prefix ? `${prefix} ${p.label}` : p.label),
        index: p.label,
        isManual: false,
        slug: id.slug,
        contest: { key: contestKey, title: "", platform: d?.platform ?? p.platform ?? "" },
        vp: { contestId: g.contestId, sessionId: g.session.id, label: p.label, manualBinding: p.manualBinding, bindingUrl: g.bindingUrl ?? null },
        upsolve: true,
        openTarget: `vp:${g.contestId}/${p.label}`,
      });
    }
  }

  const loose = (it: PracticeView["loose"][number], contest?: { key: string; platform: string; contestId: string }) => {
    const platform = it.platform.trim().toLowerCase();
    const id = problemIdentity({
      platform: it.platform,
      problemKey: it.problemKey,
      title: it.title,
      slug: it.problemKey || it.key,
      isEn,
    });
    const d = contest ? undefined : derived[it.key];
    const c = contest ?? (d ? { key: d.key, platform: d.platform, contestId: d.contestId } : undefined);
    if (d && !titles.has(d.key)) titles.set(d.key, d.title);
    const sheet = opts.sheetOf?.(it.key);
    out.push({
      key: it.key,
      status: it.status as PracticeStatus,
      title: id.title || null,
      url: it.url ?? null,
      platform: id.isManual ? null : platform,
      problemKey: id.isManual ? null : it.problemKey,
      difficulty: it.difficulty ?? null,
      libraryProblemId: it.libraryProblemId ?? null,
      activity: Math.max(it.updatedAt, it.addedAt),
      code: id.code,
      bareCode: id.bareCode,
      index: c ? indexInContest(it.problemKey, c.contestId) : id.bareCode,
      isManual: id.isManual,
      slug: id.slug,
      contest: c ? { key: c.key, title: "", platform: c.platform } : undefined,
      sheet,
      upsolve: Boolean(it.contestId),
      openTarget: it.url || `${it.platform}:${it.problemKey}`,
    });
  };
  for (const c of view.contestGroups ?? []) for (const it of c.problems) loose(it, { key: c.key, platform: c.platform, contestId: c.contestId });
  for (const it of [...view.loose, ...view.done]) loose(it);

  for (const e of out) if (e.contest) e.contest.title = titles.get(e.contest.key) ?? e.contest.key;
  return out;
}

export function filterEntries(entries: readonly PracticeEntry[], filter: PracticeFilter): PracticeEntry[] {
  if (filter === "all") return [...entries];
  const done = filter === "done";
  return entries.filter((e) => isPracticeDone(e.status) === done);
}

export interface SectionLabels {
  ungrouped: string;
  noContest: string;
  unrated: string;
  platformTitle: (platform: string) => string;
}

/** Sections in display order; `none` gives one untitled section. */
export function groupEntries(
  entries: readonly PracticeEntry[],
  mode: PracticeGroupBy,
  customGroups: readonly PracticeCustomGroup[],
  labels: SectionLabels,
): PracticeSection[] {
  if (entries.length === 0) return [];
  if (mode === "none") return [{ key: "all", title: "", entries: [...entries].sort(byActivity) }];

  const bucket = (keyOf: (e: PracticeEntry) => { key: string; title: string; platform?: string; groupName?: string }) => {
    const map = new Map<string, PracticeSection>();
    for (const e of entries) {
      const k = keyOf(e);
      let s = map.get(k.key);
      if (!s) {
        s = { key: k.key, title: k.title, platform: k.platform, groupName: k.groupName, entries: [] };
        map.set(k.key, s);
      }
      s.entries.push(e);
    }
    return map;
  };
  const newest = (s: PracticeSection) => Math.max(...s.entries.map((e) => e.activity));
  const byNewest = (a: PracticeSection, b: PracticeSection) => newest(b) - newest(a) || a.title.localeCompare(b.title);

  if (mode === "group") {
    const groupOf = new Map<string, string>();
    for (const g of customGroups) for (const k of g.keys) groupOf.set(k.toLowerCase(), g.name);
    const map = bucket((e) => {
      const name = groupOf.get(e.key.toLowerCase());
      return name ? { key: `group:${name}`, title: name, groupName: name } : { key: "group:", title: labels.ungrouped };
    });
    const out: PracticeSection[] = [];
    for (const g of customGroups) {
      const s = map.get(`group:${g.name}`);
      if (s) out.push(s);
    }
    const rest = map.get("group:");
    if (rest) out.push(rest);
    for (const s of out) s.entries.sort(byActivity);
    return out;
  }

  if (mode === "platform") {
    const map = bucket((e) => {
      const p = e.platform ?? "local";
      return { key: `platform:${p}`, title: labels.platformTitle(p) };
    });
    const out = [...map.values()].sort(byNewest);
    for (const s of out) s.entries.sort(byActivity);
    return out;
  }

  if (mode === "contest") {
    const map = bucket((e) => {
      if (e.contest) return { key: e.contest.key, title: e.contest.title, platform: e.contest.platform };
      if (e.sheet) return { key: `sheet:${e.sheet}`, title: e.sheet };
      return { key: "contest:", title: labels.noContest };
    });
    const rest = map.get("contest:");
    map.delete("contest:");
    const out = [...map.values()].sort(byNewest);
    for (const s of out) s.entries.sort(s.platform !== undefined ? byIndex : byActivity);
    if (rest) {
      rest.entries.sort(byActivity);
      out.push(rest);
    }
    return out;
  }

  // difficulty
  const map = bucket((e) => {
    const d = asDifficulty(e.difficulty);
    return d != null ? { key: `difficulty:${d}`, title: difficultyLabel(d) } : { key: "difficulty:", title: labels.unrated };
  });
  const out: PracticeSection[] = [];
  for (const d of DIFFICULTY_LEVELS) {
    const sec = map.get(`difficulty:${d}`);
    if (sec) out.push(sec);
  }
  const unrated = map.get("difficulty:");
  if (unrated) out.push(unrated);
  for (const sec of out) sec.entries.sort(byActivity);
  return out;
}

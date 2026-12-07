// 训练 → 做题 → 题目 的自动分组 (Phase 11C 第五轮批 3)：零散的题按来源归到一个分节里。
// - 来自题单的题按题单归组；
// - Codeforces / AtCoder 题：同一场在做题里有两题及以上（或已有这场的正式赛分组）时并入该场比赛分组；
// - 其余按平台归组（「洛谷」「Codeforces」…）；
// - 「其他」只剩手动写题名、没有链接的题。
// 判断用全部零散题（不随「待做 / 已完成」筛选变化），分节不会因为切换筛选而跳动。

import type { DerivedContest, PracticeContestGroup, PracticeLogItem } from "./types";

/** A section of loose problems: a sheet, a platform or 「其他」. */
export interface SourceGroup {
  id: string;
  title: string;
  items: PracticeLogItem[];
  updated_at: number;
}

export interface LooseGrouping {
  /** Imported contest groups with the loose problems of the same contest folded in, plus new ones. */
  contests: PracticeContestGroup[];
  /** Where every other loose problem goes, by key. */
  sourceOf: ReadonlyMap<string, { id: string; title: string }>;
}

const isDone = (it: PracticeLogItem) => it.status === "ac" || it.status === "upsolved";

/** Sorts a contest's problems (open first, then by problem key) and recounts it. */
function settle(g: PracticeContestGroup): PracticeContestGroup {
  const problems = [...g.problems].sort((a, b) => Number(isDone(a)) - Number(isDone(b)) || a.problem_key.localeCompare(b.problem_key));
  return {
    ...g,
    problems,
    total: problems.length,
    done: problems.filter(isDone).length,
    updated_at: Math.max(g.updated_at, ...problems.map((p) => Math.max(p.updated_at, p.added_at))),
  };
}

export function groupLoose(opts: {
  /** Every loose problem, open and done. */
  items: readonly PracticeLogItem[];
  contestGroups: readonly PracticeContestGroup[];
  derived: Readonly<Record<string, DerivedContest>>;
  sheetOf: (key: string) => string | undefined;
  platformTitle: (platform: string) => string;
  otherTitle: string;
}): LooseGrouping {
  const contests = new Map<string, PracticeContestGroup>(opts.contestGroups.map((c) => [c.key, { ...c, problems: [...c.problems] }]));
  const perContest = new Map<string, number>();
  for (const it of opts.items) {
    const d = opts.derived[it.key];
    if (d && !opts.sheetOf(it.key)) perContest.set(d.key, (perContest.get(d.key) ?? 0) + 1);
  }
  const sourceOf = new Map<string, { id: string; title: string }>();
  for (const it of opts.items) {
    const sheet = opts.sheetOf(it.key);
    if (sheet) {
      sourceOf.set(it.key, { id: `sheet:${sheet}`, title: sheet });
      continue;
    }
    const d = opts.derived[it.key];
    if (d && (contests.has(d.key) || (perContest.get(d.key) ?? 0) >= 2)) {
      let g = contests.get(d.key);
      if (!g) {
        g = { key: d.key, platform: d.platform, contest_id: d.contest_id, title: d.title, done: 0, total: 0, problems: [], updated_at: 0 };
        contests.set(d.key, g);
      }
      g.problems.push(it);
      continue;
    }
    const platform = it.platform.trim().toLowerCase();
    if (platform && platform !== "local") sourceOf.set(it.key, { id: `platform:${platform}`, title: opts.platformTitle(platform) });
    else sourceOf.set(it.key, { id: "other", title: opts.otherTitle });
  }
  return { contests: [...contests.values()].map(settle), sourceOf };
}

/** Collects `items` into their sections, newest activity first. */
export function sourceGroups(items: readonly PracticeLogItem[], sourceOf: ReadonlyMap<string, { id: string; title: string }>): SourceGroup[] {
  const map = new Map<string, SourceGroup>();
  for (const it of items) {
    const src = sourceOf.get(it.key);
    if (!src) continue;
    let g = map.get(src.id);
    if (!g) {
      g = { id: src.id, title: src.title, items: [], updated_at: 0 };
      map.set(src.id, g);
    }
    g.items.push(it);
    g.updated_at = Math.max(g.updated_at, it.updated_at, it.added_at);
  }
  return [...map.values()];
}

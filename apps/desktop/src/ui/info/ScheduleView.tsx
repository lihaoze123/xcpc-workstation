// 信息 → 赛程 (Phase 10 §1.1): the upcoming OJ contest calendar, moved out of the training space
// because it is about the outside world. It owns its own loading; the view itself is the
// calendar from the training space unchanged.

import { computed, effect, signal } from "nsh";
import { ContestsTab } from "../training/ContestsTab";
import type { ContestCalendarItem } from "../training/types";
import { pluginsRevision, preview, refresh, revision, workspaceVersion } from "../store";

/** Loads the contest calendar (`platform` empty = all), or `[]` when unavailable. */
export function loadContestCalendar(platform: string | null, includeFinished: boolean): ContestCalendarItem[] {
  try {
    const res = preview.trainingContests(platform, includeFinished);
    if (res.ok && res.reportJson) return JSON.parse(res.reportJson) as ContestCalendarItem[];
  } catch {
    // Headless tests have no native sync DB.
  }
  return [];
}

export function ScheduleView(props: {
  active: boolean;
  fetchContests?: (platform: string | null, includeFinished: boolean) => ContestCalendarItem[];
  /** Triggered silently once when entering with an empty local contest cache (Phase 10.5 §1.1). */
  onSilentSync?: () => void;
}) {
  const platform = signal("");
  const includeFinished = signal(false);
  const contests = signal<ContestCalendarItem[]>([]);
  const seenPlatforms = signal<string[]>([]);
  let silentSyncedOnce = false;

  effect(() => {
    void revision();
    void workspaceVersion();
    void pluginsRevision();
    const plat = platform().trim() || null;
    const finished = includeFinished();
    if (!props.active) return;
    const items = (props.fetchContests ?? loadContestCalendar)(plat, finished);
    contests.set(items);
    const prev = seenPlatforms();
    const merged = new Set(prev);
    for (const c of items) if (c.platform) merged.add(c.platform);
    if (merged.size !== prev.length) seenPlatforms.set([...merged].sort());
    if (!silentSyncedOnce && plat === null && !finished && items.length === 0) {
      silentSyncedOnce = true;
      if (props.onSilentSync) {
        props.onSilentSync();
      } else if (!props.fetchContests && typeof preview.syncOj === "function") {
        void preview
          .syncOj(null, false)
          .then((res) => {
            if (!res.error) refresh();
          })
          .catch(() => {});
      }
    }
  });

  const platforms = computed(() => {
    const set = new Set(seenPlatforms());
    const active = platform().trim();
    if (active) set.add(active);
    return [...set].sort();
  });

  return (
    <ContestsTab
      contests={contests()}
      platforms={platforms()}
      platformFilter={platform()}
      includeFinished={includeFinished()}
      onPlatformChange={(p) => platform.set(p)}
      onIncludeFinishedChange={(v) => includeFinished.set(v)}
    />
  );
}

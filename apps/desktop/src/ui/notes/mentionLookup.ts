// Async debounced `@` mention lookup controller with stale-response suppression.

import type { NoteLinkCandidates } from "./types";

export const MENTION_DEBOUNCE_MS = 120;

export interface MentionLookupOptions {
  fetch: (query: string) => Promise<NoteLinkCandidates>;
  onResult: (groups: NoteLinkCandidates["groups"]) => void;
  onPendingChange?: (pending: boolean) => void;
  debounceMs?: number;
}

export interface MentionLookupController {
  /** Schedules a lookup: immediate on initial open or empty query, debounced for non-empty typing. */
  update(query: string): void;
  /** Runs a debounced lookup immediately without waiting for the timer. */
  flush(): void;
  /** Cancels pending timers and invalidates any in-flight responses. */
  dispose(): void;
}

export function createMentionLookup(opts: MentionLookupOptions): MentionLookupController {
  const debounceMs = opts.debounceMs ?? MENTION_DEBOUNCE_MS;
  let reqSeq = 0;
  let disposed = false;
  let hasRequested = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pendingQuery: { query: string; seq: number } | undefined;

  function run(query: string, seq: number) {
    void opts.fetch(query).then(
      (res) => {
        if (disposed || seq !== reqSeq) return;
        opts.onResult(res.groups);
        opts.onPendingChange?.(false);
      },
      () => {
        if (disposed || seq !== reqSeq) return;
        opts.onResult([]);
        opts.onPendingChange?.(false);
      },
    );
  }

  return {
    update(query: string) {
      if (disposed) return;
      if (timer !== undefined) {
        clearTimeout(timer);
        timer = undefined;
      }
      pendingQuery = undefined;
      const seq = ++reqSeq;
      const immediate = !hasRequested || !query.trim();
      hasRequested = true;
      opts.onPendingChange?.(true);
      if (immediate) {
        run(query, seq);
        return;
      }
      pendingQuery = { query, seq };
      timer = setTimeout(() => {
        timer = undefined;
        const next = pendingQuery;
        pendingQuery = undefined;
        if (next && !disposed && next.seq === reqSeq) {
          run(next.query, next.seq);
        }
      }, debounceMs);
    },
    flush() {
      if (disposed || !pendingQuery) return;
      if (timer !== undefined) {
        clearTimeout(timer);
        timer = undefined;
      }
      const next = pendingQuery;
      pendingQuery = undefined;
      if (next.seq === reqSeq) {
        run(next.query, next.seq);
      }
    },
    dispose() {
      disposed = true;
      reqSeq += 1;
      pendingQuery = undefined;
      if (timer !== undefined) {
        clearTimeout(timer);
        timer = undefined;
      }
    },
  };
}

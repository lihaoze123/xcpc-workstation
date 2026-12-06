// Background monotonic clock for an in-progress VP session (Phase 10.5 §1.2).
// Kept outside `VpView` so navigating back to 「做题」 or switching spaces never stops the timer;
// `elapsed_seconds` is throttled and written back to Core every 15 ticks (and on pause/adjust/unmount).

import { computed, signal } from "nsh";
import { preview } from "../store";
import { isVpFinished, parseInfoReport, vpRemainingSeconds } from "../info/infoLogic";
import type { VpSession } from "../info/types";

const PERSIST_EVERY_TICKS = 15;
const DEFAULT_DURATION_SEC = 18000;

export const runningVpSession = signal<VpSession | null>(null);
export const runningVpElapsed = signal<number>(0);
export const runningVpDuration = signal<number>(DEFAULT_DURATION_SEC);
export const runningVpPaused = signal<boolean>(false);
export const runningVpSpeed = signal<number>(1);

export const hasRunningVp = computed(() => {
  const s = runningVpSession();
  return Boolean(s && !isVpFinished(s));
});

export const runningVpRemaining = computed(() =>
  vpRemainingSeconds(runningVpElapsed(), runningVpDuration()),
);

let timerId: ReturnType<typeof setInterval> | undefined;
let lastTickMs = 0;
let ticksSinceSync = 0;
let lastPersistedElapsed = 0;
const tickListeners = new Set<() => void>();

function stopTimer() {
  if (timerId !== undefined) {
    clearInterval(timerId);
    timerId = undefined;
  }
}

function notifyTickListeners() {
  for (const cb of tickListeners) {
    try {
      cb();
    } catch {
      // Listener errors must never break the background clock.
    }
  }
}

export function persistVpElapsed(nextSec?: number): VpSession | null {
  const s = runningVpSession();
  if (!s || isVpFinished(s)) return null;
  const dur = runningVpDuration();
  const clamped = Math.max(0, Math.min(dur, Math.floor(nextSec ?? runningVpElapsed())));
  runningVpElapsed.set(clamped);
  if (clamped !== lastPersistedElapsed) {
    try {
      const res = preview.infoUpdateVpElapsed(s.id, clamped);
      if (res.ok) {
        const updated = parseInfoReport<VpSession | null>(res, null);
        if (updated) runningVpSession.set(updated);
        lastPersistedElapsed = clamped;
        return updated ?? s;
      }
    } catch {
      // Ignore in headless tests without a native info DB.
    }
  }
  return s;
}

function ensureTimer() {
  const s = runningVpSession();
  if (!s || isVpFinished(s) || runningVpPaused()) {
    stopTimer();
    return;
  }
  if (timerId !== undefined) return;
  lastTickMs = Date.now();
  ticksSinceSync = 0;
  timerId = setInterval(() => {
    const cur = runningVpSession();
    if (!cur || isVpFinished(cur) || runningVpPaused()) {
      stopTimer();
      return;
    }
    const now = Date.now();
    const deltaRealSec = Math.max(0, (now - lastTickMs) / 1000);
    lastTickMs = now;
    const step = Math.max(1, Math.round(deltaRealSec * runningVpSpeed()));
    const dur = runningVpDuration();
    const next = Math.min(dur, runningVpElapsed() + step);
    runningVpElapsed.set(next);
    ticksSinceSync += 1;
    if (ticksSinceSync >= PERSIST_EVERY_TICKS || next >= dur) {
      ticksSinceSync = 0;
      persistVpElapsed(next);
      notifyTickListeners();
    }
  }, 1000);
}

/** Attaches an in-progress VP session to the background clock without rewinding an already-running clock. */
export function attachVpSession(session: VpSession, durationSeconds?: number): void {
  if (isVpFinished(session)) {
    if (runningVpSession()?.id === session.id) {
      markVpFinished(session);
    }
    return;
  }
  const prev = runningVpSession();
  if (prev && prev.id === session.id) {
    runningVpSession.set(session);
    if (durationSeconds && durationSeconds > 0) {
      runningVpDuration.set(durationSeconds);
    }
    if (session.elapsed_seconds > runningVpElapsed()) {
      runningVpElapsed.set(session.elapsed_seconds);
      lastPersistedElapsed = session.elapsed_seconds;
    }
    ensureTimer();
    return;
  }
  if (prev && !isVpFinished(prev)) {
    persistVpElapsed();
  }
  stopTimer();
  runningVpSession.set(session);
  runningVpElapsed.set(session.elapsed_seconds);
  lastPersistedElapsed = session.elapsed_seconds;
  runningVpDuration.set(durationSeconds && durationSeconds > 0 ? durationSeconds : DEFAULT_DURATION_SEC);
  runningVpPaused.set(false);
  runningVpSpeed.set(1);
  ensureTimer();
}

export function setVpDuration(sessionId: string, durationSeconds: number): void {
  if (runningVpSession()?.id === sessionId && durationSeconds > 0) {
    runningVpDuration.set(durationSeconds);
  }
}

export function setVpPaused(paused: boolean): void {
  if (!hasRunningVp()) return;
  runningVpPaused.set(paused);
  if (paused) {
    persistVpElapsed(runningVpElapsed());
  }
  ensureTimer();
}

export function setVpSpeed(speed: number): void {
  if (!Number.isFinite(speed) || speed <= 0) return;
  runningVpSpeed.set(speed);
}

export function adjustVpElapsed(sessionId: string, nextSec: number): void {
  if (runningVpSession()?.id !== sessionId) return;
  persistVpElapsed(nextSec);
}

export function markVpFinished(session: VpSession): void {
  if (runningVpSession()?.id === session.id) {
    stopTimer();
    runningVpSession.set(null);
    runningVpPaused.set(false);
    runningVpElapsed.set(session.elapsed_seconds);
    lastPersistedElapsed = session.elapsed_seconds;
  }
}

export function clearRunningVp(): void {
  stopTimer();
  runningVpSession.set(null);
  runningVpElapsed.set(0);
  runningVpDuration.set(DEFAULT_DURATION_SEC);
  runningVpPaused.set(false);
  runningVpSpeed.set(1);
  lastPersistedElapsed = 0;
  ticksSinceSync = 0;
}

export function subscribeVpTick(cb: () => void): () => void {
  tickListeners.add(cb);
  return () => {
    tickListeners.delete(cb);
  };
}

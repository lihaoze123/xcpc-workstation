// Schedule pre-contest reminder preferences and runtime-only NSH Notifications scheduler (S11).
// Reminders fire only while the app is running; nothing is backfilled after exit.

import { Notifications, signal, Storage } from "nsh";
import { t } from "../i18n";
import { showToast } from "../Toast";
import type { ContestCalendarItem } from "../training/types";

export const SCHEDULE_REMINDER_OPTIONS = [10, 15, 30, 60] as const;
export type ScheduleReminderMinutes = (typeof SCHEDULE_REMINDER_OPTIONS)[number];
export const DEFAULT_SCHEDULE_REMINDER_MINUTES: ScheduleReminderMinutes = 15;

const STORAGE_KEY = "xcpc.schedule.reminderMinutes";
const MAX_TIMEOUT_MS = 2_147_483_647;

function parseReminderMinutes(raw: string | null | undefined): ScheduleReminderMinutes {
  const n = Number(raw);
  if ((SCHEDULE_REMINDER_OPTIONS as readonly number[]).includes(n)) {
    return n as ScheduleReminderMinutes;
  }
  return DEFAULT_SCHEDULE_REMINDER_MINUTES;
}

export const scheduleReminderMinutes = signal<ScheduleReminderMinutes>(DEFAULT_SCHEDULE_REMINDER_MINUTES);

// Hydrate persisted reminder lead time asynchronously from NSH Storage.
try {
  const pending = Storage.getItem(STORAGE_KEY);
  if (pending && typeof pending.then === "function") {
    void pending
      .then((raw) => {
        if (raw != null) {
          scheduleReminderMinutes.set(parseReminderMinutes(raw));
        }
      })
      .catch(() => {});
  }
} catch {
  // Headless test environments may not back Storage.
}

/** Contest keys (`platform:contest_id`) with an active in-session reminder. */
export const armedScheduleReminders = signal<ReadonlySet<string>>(new Set());

interface ArmedEntry {
  contest: ContestCalendarItem;
  timer?: ReturnType<typeof setTimeout>;
}

const armedEntries = new Map<string, ArmedEntry>();

export function scheduleContestKey(contest: Pick<ContestCalendarItem, "platform" | "contest_id">): string {
  return `${contest.platform}:${contest.contest_id}`;
}

async function deliverContestNotification(contest: ContestCalendarItem, leadMinutes: number): Promise<void> {
  const key = scheduleContestKey(contest);
  const title = t("info.schedule.notifyTitle", { name: contest.name });
  const body = t("info.schedule.notifyBody", { minutes: leadMinutes });
  try {
    if (typeof Notifications?.show === "function") {
      const perm = await Notifications.permission();
      if (perm === "granted") {
        const shown = await Notifications.show({ id: `schedule:${key}`, title, body });
        if (shown) return;
      }
    }
  } catch {
    // Fall back to in-app toast when notifications capability is unavailable.
  }
  showToast({ tone: "info", text: `${title}  ${body}` });
}

function scheduleEntryTimer(key: string, entry: ArmedEntry): void {
  if (entry.timer !== undefined) {
    clearTimeout(entry.timer);
    entry.timer = undefined;
  }
  const lead = scheduleReminderMinutes();
  const fireAtMs = (entry.contest.start_time - lead * 60) * 1000;
  const nowMs = Date.now();
  const contestStartMs = entry.contest.start_time * 1000;

  if (nowMs >= contestStartMs) {
    disarmScheduleReminder(key);
    return;
  }

  const delayMs = fireAtMs - nowMs;
  if (delayMs <= 0) {
    disarmScheduleReminder(key);
    void deliverContestNotification(entry.contest, lead);
    return;
  }

  if (delayMs > MAX_TIMEOUT_MS) {
    entry.timer = setTimeout(() => {
      const cur = armedEntries.get(key);
      if (cur) scheduleEntryTimer(key, cur);
    }, MAX_TIMEOUT_MS);
    return;
  }

  entry.timer = setTimeout(() => {
    disarmScheduleReminder(key);
    void deliverContestNotification(entry.contest, lead);
  }, delayMs);
}

function syncArmedSignal(): void {
  armedScheduleReminders.set(new Set(armedEntries.keys()));
}

export function setScheduleReminderMinutes(minutes: ScheduleReminderMinutes): void {
  scheduleReminderMinutes.set(minutes);
  try {
    Storage.setItem(STORAGE_KEY, String(minutes));
  } catch {
    // Headless test environments may not back Storage.
  }
  for (const [key, entry] of armedEntries) {
    scheduleEntryTimer(key, entry);
  }
}

export function disarmScheduleReminder(key: string): void {
  const existing = armedEntries.get(key);
  if (!existing) return;
  if (existing.timer !== undefined) clearTimeout(existing.timer);
  armedEntries.delete(key);
  syncArmedSignal();
}

export async function toggleScheduleReminder(contest: ContestCalendarItem): Promise<boolean> {
  const key = scheduleContestKey(contest);
  if (armedEntries.has(key)) {
    disarmScheduleReminder(key);
    return false;
  }
  try {
    if (typeof Notifications?.permission === "function") {
      const perm = await Notifications.permission();
      if (perm === "default" && typeof Notifications.requestPermission === "function") {
        await Notifications.requestPermission();
      }
    }
  } catch {
    // Ignore permission errors in headless tests or unsupported platforms.
  }
  const entry: ArmedEntry = { contest };
  armedEntries.set(key, entry);
  syncArmedSignal();
  scheduleEntryTimer(key, entry);
  return true;
}

/** Clears all in-memory timers (for tests). */
export function clearAllScheduleReminders(): void {
  for (const entry of armedEntries.values()) {
    if (entry.timer !== undefined) clearTimeout(entry.timer);
  }
  armedEntries.clear();
  syncArmedSignal();
}

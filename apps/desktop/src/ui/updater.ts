import { signal, Storage } from "nsh";
import { promptForUpdate, shellInfo } from "nsh/updater";

export type UpdateChannel = "stable" | "preview" | "nightly";

export const DEFAULT_UPDATE_CHANNEL: UpdateChannel = "stable";
export const PREVIEW_CHANNEL = "preview";
export const NIGHTLY_CHANNEL = "nightly";
export const UPDATE_PREFS_STORAGE_KEY = "xcpc.updater.v1";

/** Wait briefly after first mount so startup update checks never contend with initial render. */
export const STARTUP_CHECK_DELAY_MS = 3_000;

/** Minimum interval between automatic startup update checks so repeated launches never nag. */
export const STARTUP_CHECK_COOLDOWN_MS = 12 * 60 * 60 * 1000;

export interface UpdaterStorage {
  getItem(key: string): Promise<string | null>;
  setItem(key: string, value: string): Promise<void>;
}

interface UpdaterPrefs {
  channel?: UpdateChannel;
  /** Legacy v1 preference kept read-only for one-way migration. */
  previewUpdates?: boolean;
  lastStartupCheckAt?: number | null;
}

/** Returns the packaged app version, or null in development / headless runs. */
export function readShellVersion(): string | null {
  try {
    return shellInfo().version ?? null;
  } catch {
    return null;
  }
}

/** True when running from source (`nsh dev`) or in headless tests without a packaged shell. */
export function isDevShell(): boolean {
  return readShellVersion() == null;
}

/** Type guard for supported update channel identifiers. */
export function isUpdateChannel(value: unknown): value is UpdateChannel {
  return value === "stable" || value === "preview" || value === "nightly";
}

/** All unset installations default to the stable channel, including prerelease builds. */
export function defaultUpdateChannel(): UpdateChannel {
  return DEFAULT_UPDATE_CHANNEL;
}

/** Maps a channel selection to the NSH updater channel name (`undefined` selects the default stable source). */
export function resolveUpdateChannel(channel: UpdateChannel): string | undefined {
  if (channel === "preview") return PREVIEW_CHANNEL;
  if (channel === "nightly") return NIGHTLY_CHANNEL;
  return undefined;
}

/** Resolves a persisted preference payload to a channel, with fallback migration from legacy `previewUpdates`. */
export function parsePersistedChannel(parsed: UpdaterPrefs): UpdateChannel | null {
  if (isUpdateChannel(parsed.channel)) return parsed.channel;
  if (typeof parsed.previewUpdates === "boolean") {
    return parsed.previewUpdates ? "preview" : "stable";
  }
  return null;
}

/** True when enough time has elapsed since the previous background startup check. */
export function shouldRunStartupCheck(
  lastCheckAt: number | null,
  now: number,
  cooldownMs: number = STARTUP_CHECK_COOLDOWN_MS,
): boolean {
  if (lastCheckAt == null || !Number.isFinite(lastCheckAt)) return true;
  if (now < lastCheckAt) return true;
  return now - lastCheckAt >= cooldownMs;
}

export const updateChannel = signal<UpdateChannel>(defaultUpdateChannel());
let lastStartupCheckAt: number | null = null;
let hasExplicitChannelPref = false;

function persistUpdaterPrefs(storage: UpdaterStorage = Storage): void {
  const payload: UpdaterPrefs = {
    ...(hasExplicitChannelPref ? { channel: updateChannel() } : {}),
    lastStartupCheckAt,
  };
  try {
    void storage.setItem(UPDATE_PREFS_STORAGE_KEY, JSON.stringify(payload)).catch(() => {});
  } catch {
    // Headless test environments may not expose Storage.
  }
}

/** Restores persisted updater preferences from NSH Storage, migrating legacy `previewUpdates` when needed. */
export async function hydrateUpdaterPrefs(storage: UpdaterStorage = Storage): Promise<void> {
  try {
    const raw = await storage.getItem(UPDATE_PREFS_STORAGE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw) as UpdaterPrefs;
    if (!parsed || typeof parsed !== "object") return;
    const restoredChannel = parsePersistedChannel(parsed);
    if (restoredChannel !== null) {
      hasExplicitChannelPref = true;
      updateChannel.set(restoredChannel);
    }
    if (typeof parsed.lastStartupCheckAt === "number" && Number.isFinite(parsed.lastStartupCheckAt)) {
      lastStartupCheckAt = parsed.lastStartupCheckAt;
    }
  } catch {
    // Ignore corrupt payloads or headless environments without Storage.
  }
}

/** Updates and persists the active update channel, clearing startup cooldown on switch. */
export function setUpdateChannel(channel: UpdateChannel, storage: UpdaterStorage = Storage): void {
  const changed = updateChannel() !== channel;
  hasExplicitChannelPref = true;
  updateChannel.set(channel);
  if (changed) {
    lastStartupCheckAt = null;
  }
  persistUpdaterPrefs(storage);
}

/** Runs an interactive update check initiated by the user from Settings -> About. */
export async function checkForUpdatesInteractive(
  locale: string,
  opts?: { prompt?: typeof promptForUpdate },
): Promise<void> {
  const promptFn = opts?.prompt ?? promptForUpdate;
  await promptFn({
    quiet: false,
    locale,
    channel: resolveUpdateChannel(updateChannel()),
  });
}

/**
 * Schedules a restrained, quiet startup update check after initial mount.
 * Respects dev builds (no-op) and a 12-hour cooldown between background checks.
 */
export function scheduleStartupUpdateCheck(
  getLocale: () => string,
  opts?: {
    delayMs?: number;
    cooldownMs?: number;
    now?: () => number;
    devShell?: boolean;
    prompt?: typeof promptForUpdate;
    storage?: UpdaterStorage;
  },
): () => void {
  const dev = opts?.devShell ?? isDevShell();
  if (dev) return () => {};

  const delayMs = opts?.delayMs ?? STARTUP_CHECK_DELAY_MS;
  const cooldownMs = opts?.cooldownMs ?? STARTUP_CHECK_COOLDOWN_MS;
  const nowFn = opts?.now ?? Date.now;
  const promptFn = opts?.prompt ?? promptForUpdate;
  const storage = opts?.storage ?? Storage;

  const timer = setTimeout(() => {
    const now = nowFn();
    if (!shouldRunStartupCheck(lastStartupCheckAt, now, cooldownMs)) return;
    lastStartupCheckAt = now;
    persistUpdaterPrefs(storage);
    void promptFn({
      quiet: true,
      locale: getLocale(),
      channel: resolveUpdateChannel(updateChannel()),
    }).catch(() => {});
  }, delayMs);

  return () => clearTimeout(timer);
}

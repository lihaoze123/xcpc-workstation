import { describe, expect, test } from "nsh/test";
import type { UpdatePromptOptions } from "nsh/updater";
import {
  checkForUpdatesInteractive,
  DEFAULT_UPDATE_CHANNEL,
  defaultUpdateChannel,
  hydrateUpdaterPrefs,
  isUpdateChannel,
  NIGHTLY_CHANNEL,
  parsePersistedChannel,
  PREVIEW_CHANNEL,
  resolveUpdateChannel,
  scheduleStartupUpdateCheck,
  setUpdateChannel,
  shouldRunStartupCheck,
  STARTUP_CHECK_COOLDOWN_MS,
  UPDATE_PREFS_STORAGE_KEY,
  updateChannel,
  type UpdaterStorage,
} from "./updater";

function createMemoryStorage(initial: Record<string, string> = {}): UpdaterStorage & { data: Record<string, string> } {
  const data: Record<string, string> = { ...initial };
  return {
    data,
    async getItem(key: string): Promise<string | null> {
      return Object.prototype.hasOwnProperty.call(data, key) ? data[key] : null;
    },
    async setItem(key: string, value: string): Promise<void> {
      data[key] = value;
    },
  };
}

describe("updater three-channel & startup check logic", () => {
  test("defaults to stable regardless of build type and validates channel IDs", () => {
    expect(DEFAULT_UPDATE_CHANNEL).toBe("stable");
    expect(defaultUpdateChannel()).toBe("stable");
    expect(updateChannel()).toBe("stable");

    expect(isUpdateChannel("stable")).toBe(true);
    expect(isUpdateChannel("preview")).toBe(true);
    expect(isUpdateChannel("nightly")).toBe(true);
    expect(isUpdateChannel("beta")).toBe(false);
    expect(isUpdateChannel(undefined)).toBe(false);
    expect(isUpdateChannel(null)).toBe(false);
  });

  test("maps all three channels to NSH updater channel names", () => {
    expect(resolveUpdateChannel("stable")).toBeUndefined();
    expect(resolveUpdateChannel("preview")).toBe(PREVIEW_CHANNEL);
    expect(resolveUpdateChannel("nightly")).toBe(NIGHTLY_CHANNEL);
  });

  test("migrates legacy previewUpdates preferences and drops legacy key on write", async () => {
    // Pure parser checks
    expect(parsePersistedChannel({ channel: "nightly", previewUpdates: false })).toBe("nightly");
    expect(parsePersistedChannel({ previewUpdates: true })).toBe("preview");
    expect(parsePersistedChannel({ previewUpdates: false })).toBe("stable");
    expect(parsePersistedChannel({})).toBeNull();

    // Legacy previewUpdates: true -> preview
    const legacyTrueStorage = createMemoryStorage({
      [UPDATE_PREFS_STORAGE_KEY]: JSON.stringify({ previewUpdates: true, lastStartupCheckAt: 1_700_000_000_000 }),
    });
    await hydrateUpdaterPrefs(legacyTrueStorage);
    expect(updateChannel()).toBe("preview");

    // Legacy previewUpdates: false -> stable
    const legacyFalseStorage = createMemoryStorage({
      [UPDATE_PREFS_STORAGE_KEY]: JSON.stringify({ previewUpdates: false }),
    });
    await hydrateUpdaterPrefs(legacyFalseStorage);
    expect(updateChannel()).toBe("stable");

    // Writing back only persists `channel` and drops `previewUpdates`
    setUpdateChannel("nightly", legacyTrueStorage);
    expect(updateChannel()).toBe("nightly");
    const persisted = JSON.parse(legacyTrueStorage.data[UPDATE_PREFS_STORAGE_KEY]);
    expect(persisted.channel).toBe("nightly");
    expect(persisted.previewUpdates).toBeUndefined();
    expect(persisted.lastStartupCheckAt).toBeNull();

    // Hydrating new format restores channel
    const freshStorage = createMemoryStorage({
      [UPDATE_PREFS_STORAGE_KEY]: JSON.stringify({ channel: "preview" }),
    });
    await hydrateUpdaterPrefs(freshStorage);
    expect(updateChannel()).toBe("preview");

    // Reset back to stable for subsequent tests
    setUpdateChannel("stable", createMemoryStorage());
  });

  test("enforces startup check cooldown and handles clock skew", () => {
    const t0 = 1_700_000_000_000;
    expect(shouldRunStartupCheck(null, t0)).toBe(true);
    expect(shouldRunStartupCheck(t0, t0 + 1_000)).toBe(false);
    expect(shouldRunStartupCheck(t0, t0 + STARTUP_CHECK_COOLDOWN_MS - 1)).toBe(false);
    expect(shouldRunStartupCheck(t0, t0 + STARTUP_CHECK_COOLDOWN_MS)).toBe(true);
    // Clock moved backward should not permanently block checks.
    expect(shouldRunStartupCheck(t0, t0 - 60_000)).toBe(true);
  });

  test("checkForUpdatesInteractive passes the active channel", async () => {
    const calls: UpdatePromptOptions[] = [];
    const storage = createMemoryStorage();
    const prompt = async (opts?: UpdatePromptOptions | null) => {
      if (opts) calls.push(opts);
    };

    setUpdateChannel("stable", storage);
    await checkForUpdatesInteractive("zh-CN", { prompt });
    setUpdateChannel("preview", storage);
    await checkForUpdatesInteractive("en", { prompt });
    setUpdateChannel("nightly", storage);
    await checkForUpdatesInteractive("zh-CN", { prompt });

    expect(calls).toEqual([
      { quiet: false, locale: "zh-CN", channel: undefined },
      { quiet: false, locale: "en", channel: "preview" },
      { quiet: false, locale: "zh-CN", channel: "nightly" },
    ]);

    setUpdateChannel("stable", storage);
  });

  test("scheduleStartupUpdateCheck is a no-op in dev builds", async () => {
    const calls: UpdatePromptOptions[] = [];
    const cancel = scheduleStartupUpdateCheck(() => "zh-CN", {
      devShell: true,
      delayMs: 5,
      prompt: async (opts) => {
        if (opts) calls.push(opts);
      },
    });
    await new Promise((r) => setTimeout(r, 25));
    cancel();
    expect(calls.length).toBe(0);
  });

  test("scheduleStartupUpdateCheck runs quietly with current channel, respects cooldown, and resets cooldown on channel switch", async () => {
    const calls: UpdatePromptOptions[] = [];
    const storage = createMemoryStorage();
    let now = 1_800_000_000_000;

    // Ensure clean cooldown state on stable channel
    setUpdateChannel("preview", storage);
    setUpdateChannel("stable", storage);

    const c1 = scheduleStartupUpdateCheck(() => "zh-CN", {
      devShell: false,
      delayMs: 5,
      cooldownMs: 60_000,
      now: () => now,
      storage,
      prompt: async (opts) => {
        if (opts) calls.push(opts);
      },
    });
    await new Promise((r) => setTimeout(r, 25));
    c1();
    expect(calls).toEqual([{ quiet: true, locale: "zh-CN", channel: undefined }]);

    // Within cooldown: second startup check is suppressed.
    now += 10_000;
    const c2 = scheduleStartupUpdateCheck(() => "zh-CN", {
      devShell: false,
      delayMs: 5,
      cooldownMs: 60_000,
      now: () => now,
      storage,
      prompt: async (opts) => {
        if (opts) calls.push(opts);
      },
    });
    await new Promise((r) => setTimeout(r, 25));
    c2();
    expect(calls.length).toBe(1);

    // Switching to preview clears cooldown and passes channel: "preview".
    setUpdateChannel("preview", storage);
    expect(updateChannel()).toBe("preview");
    const c3 = scheduleStartupUpdateCheck(() => "en", {
      devShell: false,
      delayMs: 5,
      cooldownMs: 60_000,
      now: () => now,
      storage,
      prompt: async (opts) => {
        if (opts) calls.push(opts);
      },
    });
    await new Promise((r) => setTimeout(r, 25));
    c3();
    expect(calls.length).toBe(2);
    expect(calls[1]).toEqual({ quiet: true, locale: "en", channel: "preview" });

    // Switching to nightly clears cooldown and passes channel: "nightly".
    setUpdateChannel("nightly", storage);
    expect(updateChannel()).toBe("nightly");
    const c4 = scheduleStartupUpdateCheck(() => "zh-CN", {
      devShell: false,
      delayMs: 5,
      cooldownMs: 60_000,
      now: () => now,
      storage,
      prompt: async (opts) => {
        if (opts) calls.push(opts);
      },
    });
    await new Promise((r) => setTimeout(r, 25));
    c4();
    expect(calls.length).toBe(3);
    expect(calls[2]).toEqual({ quiet: true, locale: "zh-CN", channel: "nightly" });

    // Switching back to stable also clears cooldown.
    setUpdateChannel("stable", storage);
    expect(updateChannel()).toBe("stable");
    const c5 = scheduleStartupUpdateCheck(() => "en", {
      devShell: false,
      delayMs: 5,
      cooldownMs: 60_000,
      now: () => now,
      storage,
      prompt: async (opts) => {
        if (opts) calls.push(opts);
      },
    });
    await new Promise((r) => setTimeout(r, 25));
    c5();
    expect(calls.length).toBe(4);
    expect(calls[3]).toEqual({ quiet: true, locale: "en", channel: undefined });

    // Cleanup before delay prevents firing.
    now += 120_000;
    const c6 = scheduleStartupUpdateCheck(() => "en", {
      devShell: false,
      delayMs: 30,
      cooldownMs: 60_000,
      now: () => now,
      storage,
      prompt: async (opts) => {
        if (opts) calls.push(opts);
      },
    });
    c6();
    await new Promise((r) => setTimeout(r, 50));
    expect(calls.length).toBe(4);
  });
});
